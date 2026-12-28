//! System tray: app icon + menu (Show / Play-Pause / Next / Previous / Quit). Menu actions
//! route into the same [`AppState`] methods the OS media keys use (see media.rs), so the tray
//! can never behave differently from MPRIS.
//!
//! Two backends, because clicking the icon to restore the window is unreachable on Linux
//! otherwise: Tauri's `tray-icon` talks to **libappindicator**, whose D-Bus item exposes no
//! `Activate` method at all (only `SecondaryActivate`/`Scroll`), so a left-click has nothing to
//! call and `TrayIconEvent` never fires — its GTK backend wires up zero signals. Electron apps
//! get click-to-restore by implementing StatusNotifierItem directly and advertising
//! `ItemIsMenu=false`; [`ksni`] does the same for us on Linux. Windows/macOS keep `tray-icon`.
//!
//! Both backends expose the same two entry points — [`init`] and [`set_playing`] — so lib.rs
//! never learns which one is live.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::state::AppState;

pub use imp::{init, set_icon, set_playing};

/// Bumped on every show/hide so background trim loops stop as soon as the user re-opens the window.
static TRAY_HIDE_GEN: AtomicU64 = AtomicU64::new(0);
/// True while "main" was intentionally destroyed on hide-to-tray so RunEvent keeps the app alive.
static MAIN_UNLOADED: AtomicBool = AtomicBool::new(false);

pub fn is_main_unloaded() -> bool {
    MAIN_UNLOADED.load(Ordering::SeqCst)
}

#[cfg(target_os = "windows")]
fn trim_process_working_set() {
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn SetProcessWorkingSetSize(hProcess: isize, min: usize, max: usize) -> i32;
    }
    unsafe {
        let proc = GetCurrentProcess();
        SetProcessWorkingSetSize(proc, usize::MAX, usize::MAX);
    }
}

#[cfg(target_os = "linux")]
fn trim_process_working_set() {
    unsafe {
        libc::malloc_trim(0);
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn trim_process_working_set() {}

/// Apply WebView2 low-memory target + TrySuspend/Resume on Windows when enabled.
#[cfg(target_os = "windows")]
fn set_webview_suspended(w: &WebviewWindow, suspend: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, ICoreWebView2_3, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use webview2_com::TrySuspendCompletedHandler;
    use windows::core::Interface;

    let _ = w.with_webview(move |wv| unsafe {
        let Ok(core) = wv.controller().CoreWebView2() else {
            return;
        };
        if let Ok(core19) = core.cast::<ICoreWebView2_19>() {
            let level = if suspend {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            };
            let _ = core19.SetMemoryUsageTargetLevel(level);
        }
        if let Ok(core3) = core.cast::<ICoreWebView2_3>() {
            if suspend {
                let handler = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
                let _ = core3.TrySuspend(&handler);
            } else {
                let _ = core3.Resume();
            }
        }
    });
}

#[cfg(not(target_os = "windows"))]
fn set_webview_suspended(_w: &WebviewWindow, _suspend: bool) {}

/// Handle hiding the main window into the system tray, optionally destroying its renderer.
pub fn hide_main_to_tray(app: &AppHandle, window: &WebviewWindow) {
    let gen = TRAY_HIDE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let (trim_mode, suspend_webview, destroy_tray) = app
        .try_state::<Arc<AppState>>()
        .map(|s| {
            let mode =
                s.db.get_setting("ram_unload_tray_mode").unwrap_or_else(|| "off".to_string());
            let suspend = s.db.get_setting("ram_webview_suspend").as_deref() == Some("true");
            let destroy = s.db.get_setting("ram_destroy_tray").as_deref() == Some("true");
            (mode, suspend, destroy)
        })
        .unwrap_or_else(|| ("off".to_string(), false, false));

    if destroy_tray {
        let _ = app.emit("ui-visible", false);
        MAIN_UNLOADED.store(true, Ordering::SeqCst);
        let _ = window.destroy();
        trim_process_working_set();
    } else {
        let _ = window.hide();
        let _ = app.emit("ui-visible", false);

        if suspend_webview {
            set_webview_suspended(window, true);
        }

        if trim_mode == "balanced" || trim_mode == "ultra" {
            trim_process_working_set();
        }
    }

    if trim_mode == "ultra" {
        let app_clone = app.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                if TRAY_HIDE_GEN.load(Ordering::SeqCst) != gen {
                    break;
                }
                let hidden = MAIN_UNLOADED.load(Ordering::SeqCst)
                    || app_clone
                        .get_webview_window("main")
                        .map(|w| !w.is_visible().unwrap_or(true))
                        .unwrap_or(false);
                if !hidden {
                    break;
                }
                trim_process_working_set();
            }
        });
    }
}

/// Bring the main window back from close-to-tray, minimize, or the mini player.
pub fn show_main(app: &AppHandle) {
    TRAY_HIDE_GEN.fetch_add(1, Ordering::SeqCst);
    crate::mini::close(app);
    if let Some(w) = app.get_webview_window("main") {
        MAIN_UNLOADED.store(false, Ordering::SeqCst);
        set_webview_suspended(&w, false);
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        let _ = app.emit("ui-visible", true);
        return;
    }

    let app_clone = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(w) = app_clone.get_webview_window("main") {
            MAIN_UNLOADED.store(false, Ordering::SeqCst);
            set_webview_suspended(&w, false);
            let _ = w.show();
            let _ = w.unminimize();
            let _ = w.set_focus();
            let _ = app_clone.emit("ui-visible", true);
            return;
        }
        MAIN_UNLOADED.store(false, Ordering::SeqCst);
        let built =
            WebviewWindowBuilder::new(&app_clone, "main", WebviewUrl::App("index.html".into()))
                .title("Nocturne")
                .inner_size(1200.0, 800.0)
                .min_inner_size(640.0, 620.0)
                .resizable(true)
                .fullscreen(false)
                .visible(false)
                .decorations(false)
                .transparent(true)
                .disable_drag_drop_handler()
                .build();
        match built {
            Ok(w) => {
                #[cfg(target_os = "linux")]
                crate::tune_webview_labelled(&app_clone, "main", true);
                if crate::appicon::custom_path(&app_clone).is_some() {
                    crate::appicon::apply(&app_clone);
                }
                #[cfg(target_os = "windows")]
                crate::taskbar::init(&app_clone);
                crate::media::reattach();
                let _ = w.show();
                let _ = w.unminimize();
                let _ = w.set_focus();
                let _ = app_clone.emit("ui-visible", true);
            }
            Err(e) => {
                tracing::error!(error = %e, "tray: failed to recreate main window");
            }
        }
    });
}

/// Shared by both backends: menu ids are the contract between them.
fn handle_menu(app: &AppHandle, id: &str) {
    match id {
        "show" => show_main(app),
        "quit" => {
            // Users now quit mid-song from the tray; persist the exact resume position first.
            if let Some(state) = app.try_state::<Arc<AppState>>() {
                state.flush_position();
            }
            // Same for the widget's own position, if that's what they were quitting from.
            crate::mini::save_position(app);
            app.exit(0);
        }
        other => {
            let Some(state) = app.try_state::<Arc<AppState>>() else { return };
            let state = state.inner().clone();
            let id = other.to_string();
            tauri::async_runtime::spawn(async move {
                match id.as_str() {
                    "play_pause" => state.resume_or_toggle().await,
                    "next" => state.next_in_queue().await,
                    "prev" => state.prev_in_queue().await,
                    _ => {}
                }
            });
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::sync::OnceLock;

    use ksni::menu::{MenuItem, StandardItem};
    use ksni::{Handle, Icon, Tray, TrayMethods};
    use tauri::AppHandle;

    use super::{handle_menu, show_main};

    /// `Handle` isn't `Clone`, so it lives here rather than in Tauri's managed state — that also
    /// keeps [`set_playing`] callable without borrowing across an await.
    static HANDLE: OnceLock<Handle<NocturneTray>> = OnceLock::new();

    struct NocturneTray {
        app: AppHandle,
        playing: bool,
        icon: Vec<Icon>,
    }

    impl Tray for NocturneTray {
        fn id(&self) -> String {
            "nocturne".into()
        }

        fn title(&self) -> String {
            "Nocturne".into()
        }

        fn icon_pixmap(&self) -> Vec<Icon> {
            self.icon.clone()
        }

        /// The entire reason this backend exists: Plasma dispatches a left-click here.
        fn activate(&mut self, _x: i32, _y: i32) {
            show_main(&self.app);
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            let item = |label: &str, id: &'static str| {
                MenuItem::from(StandardItem {
                    label: label.into(),
                    activate: Box::new(move |t: &mut Self| handle_menu(&t.app, id)),
                    ..Default::default()
                })
            };
            vec![
                item("Show Nocturne", "show"),
                MenuItem::Separator,
                item(if self.playing { "Pause" } else { "Play" }, "play_pause"),
                item("Next", "next"),
                item("Previous", "prev"),
                MenuItem::Separator,
                item("Quit", "quit"),
            ]
        }
    }

    /// Tauri hands us RGBA; StatusNotifierItem wants ARGB32 in network byte order.
    fn icon_pixmap(app: &AppHandle) -> Vec<Icon> {
        let Some(img) = app.default_window_icon() else { return Vec::new() };
        let mut data = img.rgba().to_vec();
        for px in data.chunks_exact_mut(4) {
            px.rotate_right(1); // [R,G,B,A] -> [A,R,G,B]
        }
        vec![Icon { width: img.width() as i32, height: img.height() as i32, data }]
    }

    pub fn init(app: &AppHandle) -> tauri::Result<()> {
        let tray = NocturneTray { app: app.clone(), playing: false, icon: icon_pixmap(app) };
        // Registering with the StatusNotifierWatcher is async and can outlive setup(); a failure
        // here costs the tray, not the app, so it's logged rather than propagated.
        tauri::async_runtime::spawn(async move {
            match tray.spawn().await {
                Ok(handle) => {
                    let _ = HANDLE.set(handle);
                }
                Err(e) => tracing::error!("tray: StatusNotifierItem registration failed: {e}"),
            }
        });
        Ok(())
    }

    pub fn set_playing(_app: &AppHandle, playing: bool) {
        let Some(handle) = HANDLE.get() else { return };
        tauri::async_runtime::spawn(async move {
            handle.update(|t| t.playing = playing).await;
        });
    }

    pub fn set_icon(_app: &AppHandle, icon: &tauri::image::Image<'_>) {
        let Some(handle) = HANDLE.get() else { return };
        let mut data = icon.rgba().to_vec();
        for px in data.chunks_exact_mut(4) {
            px.rotate_right(1);
        }
        let pixmap = vec![Icon { width: icon.width() as i32, height: icon.height() as i32, data }];
        tauri::async_runtime::spawn(async move {
            handle.update(|t| t.icon = pixmap).await;
        });
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
    use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
    use tauri::{AppHandle, Manager, Wry};

    use super::{handle_menu, show_main};

    /// Managed handle to the live-label item so the mpv event pump can flip "Play"/"Pause".
    struct TrayState {
        play_pause: MenuItem<Wry>,
    }

    pub fn init(app: &AppHandle) -> tauri::Result<()> {
        let show = MenuItem::with_id(app, "show", "Show Nocturne", true, None::<&str>)?;
        let play_pause = MenuItem::with_id(app, "play_pause", "Play", true, None::<&str>)?;
        let next = MenuItem::with_id(app, "next", "Next", true, None::<&str>)?;
        let prev = MenuItem::with_id(app, "prev", "Previous", true, None::<&str>)?;
        let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
        let menu = Menu::with_items(
            app,
            &[
                &show,
                &PredefinedMenuItem::separator(app)?,
                &play_pause,
                &next,
                &prev,
                &PredefinedMenuItem::separator(app)?,
                &quit,
            ],
        )?;

        // Menu on right-click only, so a left double-click can't also pop it open behind the
        // window it just restored.
        let mut builder = TrayIconBuilder::with_id("main")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .tooltip("Nocturne")
            .on_menu_event(|app, event| handle_menu(app, event.id.as_ref()))
            .on_tray_icon_event(|tray, event| {
                #[cfg(target_os = "macos")]
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: tauri::tray::MouseButtonState::Up,
                    ..
                } = event
                {
                    show_main(tray.app_handle());
                }

                #[cfg(not(target_os = "macos"))]
                if let TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } = event {
                    show_main(tray.app_handle());
                }
            });
        if let Some(icon) = app.default_window_icon() {
            builder = builder.icon(icon.clone());
        }
        builder.build(app)?;

        app.manage(TrayState { play_pause });
        Ok(())
    }

    pub fn set_playing(app: &AppHandle, playing: bool) {
        if let Some(t) = app.try_state::<TrayState>() {
            let _ = t.play_pause.set_text(if playing { "Pause" } else { "Play" });
        }
    }

    pub fn set_icon(app: &AppHandle, icon: &tauri::image::Image<'_>) {
        if let Some(tray) = app.tray_by_id("main") {
            let _ = tray.set_icon(Some(icon.clone().to_owned()));
        }
    }
}
