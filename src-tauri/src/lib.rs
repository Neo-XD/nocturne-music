//! Nocturne Music Tauri app. Wires transport + player + db + orchestrator behind the command boundary.

pub mod addons;
mod aifilter;
pub mod appicon;
mod audioproxy;
mod auto_backup;
mod autopause;
mod backup;
pub mod cache;
mod cipher;
mod commands;
mod db;
mod devicelink;
mod discord;
pub mod download;
pub mod hotkeys;
mod http;
#[cfg(target_os = "windows")]
mod inhibit_windows;
mod karaoke;
mod karaoke_model;
mod karaoke_runtime;
mod lastfm;
pub mod limusic;
mod listenbrainz;
mod listentogether;
mod local;
mod lyrics;
mod media;
mod mini;
pub mod notify;
mod orchestrator;
mod potoken;
pub mod recognition;
pub mod romanize;
mod session;
mod state;
#[cfg(target_os = "windows")]
mod taskbar;
mod tray;
mod videoproxy;
pub mod visualizer;
mod webview;
mod windowtitle;

use std::sync::Arc;
use std::time::Duration;

use innertube::{Clients, InnerTube, Locale, Session};
use player::{Player, PlayerEvent};
use tauri::{Emitter, Manager};

use cipher::{CipherDeobfuscator, PlayerConfigStore};
use db::Db;
use orchestrator::Orchestrator;
use potoken::PoTokenGenerator;
use state::AppState;

/// Hand freed-but-retained heap back to the OS.
pub fn trim_memory() {
    #[cfg(target_os = "linux")]
    unsafe {
        libc::malloc_trim(0);
    }

    #[cfg(target_os = "windows")]
    {
        extern "system" {
            fn GetCurrentProcess() -> isize;
            fn SetProcessWorkingSetSize(hProcess: isize, min: usize, max: usize) -> i32;
        }
        unsafe {
            let proc = GetCurrentProcess();
            SetProcessWorkingSetSize(proc, usize::MAX, usize::MAX);
        }
    }
}

/// Periodically hand freed heap back to the OS to keep idle RAM usage minimal.
fn spawn_heap_trimmer(_db: Arc<Db>) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            trim_memory();
        }
    });
}

pub fn should_start_minimized(db: &Db) -> bool {
    let is_autostart = std::env::args().any(|arg| arg == "--autostart");
    let start_minimized = db.get_setting("start_minimized").as_deref() == Some("true");
    is_autostart && start_minimized
}

/// Pull WebKitGTK off its full-browser defaults, which wry never touches.
///
/// **Caches.** WebKitGTK defaults to `WEBKIT_CACHE_MODEL_WEB_BROWSER` ("cache a very large number of
/// resources and previously viewed content"), sized against total system RAM. A music client
/// browsing YTM shelves fills that with thumbnails: measured 627 MiB of on-disk WebKitCache and a
/// web process that would not give the memory back (`malloc_trim` there freed 1 MiB, so it is all
/// live cache). `DocumentBrowser` keeps a working cache but drops dead resources instead of
/// hoarding them. wry also hard-enables the back/forward page cache (`webkitgtk/mod.rs:438`), which
/// keeps whole previous documents alive; this is a SvelteKit SPA doing client-side routing, so it
/// never gets a back/forward navigation to restore and that memory is pure waste.
///
/// **Subsystems.** Audio is libmpv's job and the UI has no `<audio>`, `AudioContext`,
/// `getUserMedia` or WebGL anywhere in it (only 2D canvas, in `theme.svelte.ts`), yet every web
/// process boots the media and 3D stacks regardless: GStreamer, libLLVM and Mesa's gallium are all
/// mapped into it. Measured A/B in `cargo tauri dev`, same build otherwise, home feed loaded:
/// **259 MiB → 247 MiB** PSS at T+180s (236 → 223 at T+60s).
///
/// `media` is the one exception, and only the main window passes `true`: the player view draws a
/// `<video>` for music videos (plan 031). That is a plain `<video src>`, so `mediasource`,
/// `media_stream`, `media_capabilities`, `encrypted_media`, `webaudio`, `webrtc` and `webgl` all
/// stay off. The mini player has no video surface, so it keeps the whole media stack off.
///
/// Applies to one webview, because WebKit settings are per-view: the main window and the mini
/// player each cost their own web process, so each has to be told. The hidden cipher/PoToken
/// webviews are deliberately left at the defaults, since the fingerprinting code they exist to run
/// is entitled to probe whatever it likes.
#[cfg(target_os = "linux")]
fn tune_webview(win: &tauri::WebviewWindow, media: bool) {
    use webkit2gtk::{CacheModel, SettingsExt, WebContextExt, WebViewExt};

    let label = win.label().to_owned();
    let res = win.with_webview(move |wv| {
        let webview = wv.inner();
        // Context-wide, so the second call is a no-op. Set here anyway: whichever window comes up
        // first should not depend on the other existing.
        if let Some(ctx) = WebViewExt::context(&webview) {
            ctx.set_cache_model(CacheModel::DocumentBrowser);
        }
        if let Some(settings) = WebViewExt::settings(&webview) {
            settings.set_enable_page_cache(false);
            settings.set_enable_media(media);
            settings.set_enable_mediasource(media);
            settings.set_enable_media_stream(false);
            settings.set_enable_media_capabilities(media);
            settings.set_enable_encrypted_media(false);
            settings.set_enable_webaudio(false);
            settings.set_enable_webrtc(false);
            settings.set_enable_webgl(true);
            settings.set_enable_html5_database(false); // WebSQL. localStorage is a separate switch.
        }
    });
    match res {
        Ok(()) => {
            tracing::info!(
                label,
                media,
                "webkit: DocumentBrowser cache, page cache off, webgl enabled"
            )
        }
        Err(e) => tracing::warn!(label, error = %e, "webkit tuning failed (continuing)"),
    }
}

/// [`tune_webview`] for a window looked up by label. No-op if it isn't up.
#[cfg(target_os = "linux")]
pub(crate) fn tune_webview_labelled(app: &tauri::AppHandle, label: &str, media: bool) {
    if let Some(win) = app.get_webview_window(label) {
        tune_webview(&win, media);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("__NV_DISABLE_EXPLICIT_SYNC").is_none() {
            std::env::set_var("__NV_DISABLE_EXPLICIT_SYNC", "1");
        }
        if std::path::Path::new("/dev/nvidiactl").exists()
            && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none()
            && std::env::var_os("NOCTURNE_FORCE_GPU").is_none()
            && std::env::var_os("LIMUSIC_FORCE_GPU").is_none()
        {
            std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
    }

    #[cfg(target_os = "windows")]
    {
        if std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
            let mut args = concat!(
                "--disable-features=CalculateNativeWinOcclusion,",
                "ResourceSuspension,TranslateUI ",
                "--enable-features=",
                "ThrottleDisplayNoneAndVisibilityHiddenCrossOriginIframes,",
                "CanvasOOMHandling ",
                "--enable-gpu-rasterization ",
                "--disable-backgrounding-occluded-windows ",
                "--disable-background-networking ",
                "--disable-component-update",
            )
            .to_owned();
            // Opt-in experimental flags stored in app_data_dir so WebView2 applies them identically to every window.
            let experimental = std::env::var_os("APPDATA")
                .map(|d| {
                    std::path::PathBuf::from(d)
                        .join("com.nocturne.music")
                        .join("experimental_webview_ram.flag")
                })
                .is_some_and(|p| p.exists());
            if experimental {
                args.push_str(
                    " --js-flags=--max-old-space-size=256 --disable-gpu-shader-disk-cache --renderer-process-limit=2",
                );
            }
            std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", args);
        }
    }

    tauri::Builder::default()
        // Must be the first plugin registered (its documented requirement). A second launch —
        // e.g. clicking the app icon while we're hidden in the tray — re-shows this instance
        // instead of spawning a second one (which would fight over SQLite and mpv).
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            tray::show_main(app);
            for arg in &args {
                if arg.contains("listen-together") || arg.contains("join-lt") {
                    let _ = app.emit(
                        "incoming-lt-request",
                        serde_json::json!({
                            "username": "Discord Friend",
                            "userId": null
                        }),
                    );
                    break;
                }
            }
        }))
        // The hidden cipher webview's document (webview.rs). A registered scheme, because a
        // `data:` URL is not a document WebView2 will navigate to.
        .register_uri_scheme_protocol(webview::SCHEME, |_ctx, _req| {
            tauri::http::Response::builder()
                .header(tauri::http::header::CONTENT_TYPE, "text/html")
                .body(webview::HARNESS_HTML.as_bytes())
                .expect("static harness response")
        })
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        // Folder picker for the local-music library (local.rs).
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        // Reopen at the size/position the window was left at. Only "main": the mini widget is
        // fixed-size and the login/cipher/PoToken webviews are windows too. Size, position and
        // maximized only — VISIBLE would restore a window hidden to the tray as invisible, and
        // DECORATIONS would fight the custom titlebar.
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::SIZE
                        | tauri_plugin_window_state::StateFlags::POSITION
                        | tauri_plugin_window_state::StateFlags::MAXIMIZED,
                )
                .with_filter(|label| label == "main")
                .build(),
        )
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if let Some(mgr) = app.try_state::<Arc<hotkeys::HotkeysManager>>() {
                        mgr.handle_event(app, shortcut, event.state());
                    }
                })
                .build(),
        )
        .setup(|app| {
            #[cfg(windows)]
            if app.get_webview_window("main").is_none_or(|w| w.hwnd().is_err()) {
                use windows::core::HSTRING;
                use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
                let text = HSTRING::from(
                    "Nocturne Music could not open its window because Microsoft Edge WebView2 failed to start.\n\n\
                     To repair it: open Settings > Apps > Installed apps, find \"Microsoft Edge WebView2 Runtime\", \
                     choose Modify, then Repair, and start Nocturne Music again.",
                );
                unsafe {
                    MessageBoxW(None, &text, &HSTRING::from("Nocturne Music"), MB_OK | MB_ICONERROR);
                }
                std::process::exit(1);
            }
            let handle = app.handle().clone();

            // App data dir for the SQLite file and mpv's on-disk audio cache.
            let data_dir = app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir());
            std::fs::create_dir_all(&data_dir).ok();
            init_logging(&data_dir);
            let cache_dir = data_dir.join("audio-cache");
            std::fs::create_dir_all(&cache_dir).ok();

            // Shared: the PoToken generator persists its session token through the same file,
            // and it is built before AppState takes ownership of everything else.
            let db_file = data_dir.join("nocturne.sqlite");
            let old_db = data_dir.join("limusic.sqlite");
            if !db_file.exists() && old_db.exists() {
                let _ = std::fs::copy(&old_db, &db_file);
            }
            let db = Arc::new(Db::open(&db_file).expect("open sqlite"));

            // Session bootstrap (context/15 startup ordering): load the persisted login session
            // (cookie/dataSyncId/visitorData) from settings; fetch visitorData anonymously
            // (context/04 §A) only if we've never stored one.
            let proxy = db.get_setting("proxy");
            http::set_proxy(proxy.as_deref());
            let cookie = db.get_setting("session_cookie").filter(|s| !s.is_empty());
            let data_sync_id = state::persisted_data_sync_id(&db);
            let visitor_data = db.get_setting("visitor_data").filter(|s| !s.is_empty());
            if cookie.is_some() {
                tracing::info!("loaded persisted login session");
            }

            let visitor_for_prewarm = visitor_data.clone();
            let session = Session { locale: Locale::default(), visitor_data, data_sync_id, cookie };
            let it = InnerTube::new(session, proxy.as_deref()).expect("build InnerTube");
            it.set_hide_videos(db.get_setting("hide_videos").as_deref() == Some("true"));
            let clients = Clients::bundled();

            let mut player = Player::new(cache_dir.to_str().unwrap()).expect("init libmpv");
            // Before anything can play: the first track of a restored queue has to come out at the
            // level the user left, not at 100.
            let _ = player.set_volume(state::saved_volume(&db));
            if let Some(dev) = db.get_setting("audio_device") {
                if !dev.is_empty() {
                    let _ = player.set_audio_device(&dev);
                }
            }
            if let Some(cf_str) = db.get_setting("crossfade_seconds") {
                if let Ok(secs) = cf_str.parse::<f64>() {
                    let _ = player.set_crossfade(secs);
                }
            }
            let automix_enabled = db.get_setting("automix").as_deref() == Some("true");
            let _ = player.set_automix(automix_enabled);
            let eq_enabled = db.get_setting("equalizer_enabled").as_deref() == Some("true");
            let preamp = db
                .get_setting("equalizer_preamp")
                .and_then(|p| p.parse::<f64>().ok())
                .unwrap_or(0.0);
            if let Some(bands_json) = db.get_setting("equalizer_bands") {
                if let Ok(bands) = serde_json::from_str::<Vec<player::EqBand>>(&bands_json) {
                    let _ = player.set_equalizer(eq_enabled, preamp, bands);
                }
            }
            if db.get_setting("bit_perfect").as_deref() == Some("true") {
                let _ = player.set_bit_perfect(true);
            }
            let events = player.take_events().expect("player events");

            // Phase 2 extraction stack: cipher + PoToken hidden webviews behind the orchestrator.
            let config = Arc::new(PlayerConfigStore::new(&data_dir));
            let cipher = Arc::new(CipherDeobfuscator::new(handle.clone(), &data_dir, config));
            let potoken = Arc::new(PoTokenGenerator::new(db.clone()));
            let orchestrator = Arc::new(Orchestrator::new(
                it.clone(),
                clients.clone(),
                cipher.clone(),
                potoken.clone(),
            ));

            // OS media controls (MPRIS/SMTC/NowPlaying). Its callback resolves AppState lazily, so
            // it's fine to spawn before AppState is managed. context/16, D11.
            let media = media::spawn(handle.clone());
            // Taskbar preview buttons (#47). Windows-only, and a different API from the SMTC
            // session above.
            #[cfg(target_os = "windows")]
            taskbar::init(&handle);

            // Discord rich presence — off unless the user opted in; parks on its channel until then.
            let discord_cfg = discord::load_discord_config(&db);
            let discord = discord::spawn(
                db.get_setting("discord_rpc").as_deref() == Some("true"),
                discord_cfg,
            );

            // Last.fm + ListenBrainz multi-scrobbler — parks until a session key or token exists.
            let lastfm = lastfm::spawn(&db);

            // Listen Together session (context/19). Server URL is a DB setting so "home PC → VPS" is
            // config, not a rebuild. The sync channel feeds the guest-playback bridge below.
            let lt_url = listentogether::stored_url(
                db.get_setting("lt_server_url").unwrap_or_default(),
            );
            let lt_auto_admit = db.get_setting("lt_auto_admit").as_deref() == Some("true");
            let lt_allow_guests = db.get_setting("lt_allow_guests").as_deref() == Some("true");
            let (lt, lt_sync_rx) =
                listentogether::LtSession::new(handle.clone(), lt_url, lt_auto_admit, lt_allow_guests);
            let (link, link_rx) = devicelink::LinkSession::new(handle.clone(), db.clone());

            let app_state = Arc::new(AppState::new(
                it,
                clients,
                player,
                db,
                handle.clone(),
                orchestrator.clone(),
                lt,
                link,
                cache_dir.clone(),
                media,
                discord,
                lastfm,
            ));
            app.manage(app_state.clone());
            app_state.set_auto_pause_enabled(
                app_state.db.get_setting("auto_pause_other_audio").as_deref() == Some("true"),
            );
            autopause::spawn(app_state.clone());
            spawn_heap_trimmer(app_state.db.clone());

            // The player view's <video> pulls its bytes from Rust over loopback, so the webview
            // never sees a googlevideo URL (context/11). videoproxy.rs explains why a socket and
            // not a custom scheme.
            videoproxy::start(app_state.clone());

            // mpv's audio goes through a second loopback socket so the open-ended range ffmpeg
            // sends becomes bounded ranges upstream, which is the difference between 32 KB/s and
            // several MB/s on the same URL. audioproxy.rs has the measurements.
            audioproxy::start();

            // Local music artwork reaches the webview over the asset protocol, whose configured
            // scope is empty — the folders it may read are the ones the user picked (local.rs).
            local::allow_music_paths(&handle, &app_state.db);

            // System tray: playback controls + show/quit while running in the background.
            if let Err(e) = tray::init(&handle) {
                tracing::warn!(error = %e, "tray init failed (continuing without tray)");
            }

            // System-wide global hotkeys for playback control
            let hotkeys_cfg = hotkeys::load_config(&app_state.db);
            let hotkeys_mgr = Arc::new(hotkeys::HotkeysManager::new(hotkeys_cfg.clone()));
            app.manage(hotkeys_mgr.clone());
            let reg_res = hotkeys_mgr.apply_config(&handle, hotkeys_cfg);
            if !reg_res.success {
                tracing::warn!(errors = ?reg_res.errors, "some global hotkeys could not be registered on startup");
            }

            // Custom app icon (#173)
            if appicon::custom_path(&handle).is_some() {
                appicon::apply(&handle);
            }

            // Bridge: apply Listen Together sync commands (guest playback / host seed) to AppState.
            {
                let st = app_state.clone();
                let mut rx = lt_sync_rx;
                tauri::async_runtime::spawn(async move {
                    while let Some(cmd) = rx.recv().await {
                        st.apply_sync(cmd).await;
                    }
                });
            }

            // Bridge: apply what the device link asks of the player (remote controls, pause on a
            // takeover by another device).
            {
                let st = app_state.clone();
                let mut rx = link_rx;
                tauri::async_runtime::spawn(async move {
                    while let Some(cmd) = rx.recv().await {
                        st.apply_link(cmd).await;
                    }
                });
            }

            // Restore the last session's queue (paused, not autoplaying). context/11 §state.
            {
                let st = app_state.clone();
                tauri::async_runtime::spawn(async move {
                    st.restore_queue().await;
                });
            }

            // VisitorData bootstrap and refresh, off the startup path. `set_visitor_data` writes
            // through the shared session (Arc<RwLock>), so the orchestrator's InnerTube clone sees
            // it; resolves degrade gracefully (no PoToken) until it lands. context/04 §A.
            {
                let st = app_state.clone();
                let potoken = potoken.clone();
                tauri::async_runtime::spawn(async move {
                    match st.it.fetch_visitor_data().await {
                        Ok(vd) => {
                            st.it.set_visitor_data(Some(vd.clone()));
                            st.db.set_setting("visitor_data", &vd);
                            tracing::info!("visitorData bootstrapped/refreshed (background)");
                            potoken.prewarm(&vd).await;
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "visitorData bootstrap/refresh failed (continuing)")
                        }
                    }
                });
            }

            // Pump mpv events → UI events + queue advance. context/11 events, context/14 §TrackEnded.
            spawn_event_pump(app_state.clone(), handle.clone(), events);

            // Karaoke AI separation model manager & engine
            let karaoke_model_mgr = Arc::new(karaoke_model::ModelManager::new(&data_dir));
            app.manage(karaoke_model_mgr.clone());
            let karaoke_engine = karaoke::KaraokeEngine::new(
                handle.clone(),
                &data_dir,
                karaoke_model_mgr.clone(),
            );
            app.manage(karaoke_engine);
            app_state.spawn_karaoke_listener();

            // Automatic interval-based backups
            let automatic_backup = Arc::new(auto_backup::AutoBackup::new(&app_state.db));
            app.manage(automatic_backup.clone());
            auto_backup::start(handle.clone(), automatic_backup, app_state.db.clone());

            // Prewarm the webviews off the first-play path (context/04 §startup). The delays let
            // the event loop come up first (run_on_main_thread needs it pumping).
            {
                let cipher = cipher.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    cipher.prewarm().await;
                });
            }
            if let Some(vd) = visitor_for_prewarm {
                let potoken = potoken.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    potoken.prewarm(&vd).await;
                });
            }
            {
                let orchestrator = orchestrator.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    orchestrator.benchmark_boot().await;
                });
            }
            // Mint-and-destroy policy (Phase-0 decision), now applied to the BotGuard V8 isolate
            // rather than a webview. Measured: the live isolate costs ~92 MB RSS, of which a
            // teardown returns ~39 MB (the rest is V8 platform + arenas, retained for the life of
            // the process once BotGuard has run at all).
            //
            // The idle window has to outlast a track, not a track gap. The gapless lookahead mints
            // for the next track seconds after the current one starts, so the runtime then sits
            // idle for the whole song: at 60s it was torn down and rebuilt once per track, and a
            // cold bootstrap (~0.8-2.3s) landed on the critical path whenever a track started from
            // a stop. 10 minutes covers any normal song, so continuous playback keeps one isolate,
            // and the memory still comes back ten minutes after the user stops listening.
            {
                let potoken = potoken.clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        tokio::time::sleep(Duration::from_secs(30)).await;
                        potoken.teardown_if_idle(Duration::from_secs(600)).await;
                    }
                });
            }

            // The window starts hidden and the SPA shows it once it has mounted, so the saved size
            // is already applied by then (#45). Safety net: if the frontend never gets that far,
            // show it anyway rather than leaving the app with no window at all.
            if let Some(w) = app.get_webview_window("main") {
                if !should_start_minimized(&app_state.db) {
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(Duration::from_secs(5)).await;
                        if !w.is_visible().unwrap_or(true) {
                            let _ = w.show();
                        }
                    });
                }
            }

            // Cookie rotation absorption: when InnerTube absorbs rotated cookies from responses,
            // persist them into SQLite settings so restart / session keeps them.
            {
                let it_cookie = app_state.it.cookie_changed();
                let it_clone = app_state.it.clone();
                let db_clone = app_state.db.clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        it_cookie.notified().await;
                        if let Some(cookie) = it_clone.cookie() {
                            db_clone.set_setting("session_cookie", &cookie);
                            tracing::info!("persisted rotated session cookie");
                        }
                    }
                });
            }

            // Session rejection: when YouTube indicates the session expired or failed,
            // attempt transparent re-minting via hidden webview refresh if possible.
            {
                let it_reject = app_state.it.session_rejected();
                let handle_clone = handle.clone();
                let st_clone = app_state.clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        it_reject.notified().await;
                        tracing::warn!("InnerTube session rejected - attempting session refresh");
                        session::refresh_session(handle_clone.clone(), st_clone.clone()).await;
                    }
                });
            }

            #[cfg(target_os = "linux")]
            tune_webview_labelled(app.handle(), "main", true);
            spawn_heap_trimmer(app_state.db.clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::search,
            commands::search_videos,
            commands::search_all,
            commands::search_cards,
            commands::play,
            commands::play_index,
            commands::remove_from_queue,
            commands::clear_queued,
            commands::add_to_queue,
            commands::move_in_queue,
            commands::play_next,
            commands::next_track,
            commands::prev_track,
            commands::toggle_shuffle,
            commands::set_repeat,
            commands::toggle_pause,
            commands::seek,
            commands::set_volume,
            commands::set_playback_params,
            commands::set_audio_fx,
            commands::get_queue,
            commands::get_playback,
            commands::video_stream,
            commands::forget_video_stream,
            commands::get_settings,
            commands::set_setting,
            commands::set_equalizer,
            commands::get_stream_clients,
            commands::get_client_latencies,
            commands::benchmark_stream_clients,
            commands::link_state,
            commands::link_start_pairing,
            commands::link_claim,
            commands::link_cancel_pairing,
            commands::link_unlink,
            commands::link_forget,
            commands::link_set_sharing,
            commands::link_set_match_theme,
            commands::link_sync_searches,
            commands::link_sync_look,
            commands::link_continue_here,
            commands::link_play_on,
            commands::clear_caches,
            commands::get_account,
            commands::get_account_identities,
            commands::switch_account,
            commands::get_saved_accounts,
            commands::switch_saved_account,
            commands::remove_saved_account,
            commands::sign_out,
            commands::login_webview,
            commands::open_mini,
            commands::close_mini,
            commands::show_main,
            commands::get_home,
            commands::get_home_more,
            commands::get_library,
            commands::get_library_albums,
            commands::get_library_artists,
            commands::get_library_subscriptions,
            commands::get_playlist,
            commands::get_playlist_more,
            commands::playlist_index,
            commands::sync_playlist_index,
            commands::play_counts,
            commands::get_album,
            commands::get_local_library,
            commands::add_local_folder,
            commands::remove_local_folder,
            commands::allow_font_file,
            commands::get_artist,
            commands::get_moods,
            commands::get_mood_art,
            commands::get_browse_grid,
            commands::play_playlist,
            commands::start_radio,
            commands::rate,
            commands::set_album_saved,
            commands::add_to_playlist,
            commands::remove_from_playlist,
            commands::remove_many_from_playlist,
            commands::create_playlist,
            commands::edit_playlist_details,
            commands::set_playlist_cover,
            commands::set_playlist_sort,
            commands::delete_playlist,
            commands::subscribe,
            commands::lt_get_state,
            commands::lt_set_server_url,
            commands::lt_create_room,
            commands::lt_join_room,
            commands::lt_leave,
            commands::lt_approve_join,
            commands::lt_reject_join,
            commands::lt_kick,
            commands::lt_transfer_host,
            commands::lt_set_guest_controls,
            commands::lt_suggest,
            commands::lt_approve_suggestion,
            commands::lt_reject_suggestion,
            commands::lt_request_sync,
            commands::trigger_lt_join_request,
            commands::get_lyrics,
            commands::lyrics_providers,
            commands::lyrics_editor_start,
            commands::lyrics_editor_source,
            commands::lyrics_romanize,
            commands::lyrics_word_readings,
            commands::lyrics_parse,
            commands::save_synced_lyrics,
            commands::playback_clock,
            commands::set_crossfade_hold,
            commands::limusic_providers,
            commands::ai_filter_snapshot,
            commands::ai_filter_refresh,
            commands::ai_filter_set_hide,
            commands::ai_filter_set_override,
            commands::limusic_status,
            commands::limusic_sign_in,
            commands::limusic_cancel,
            commands::limusic_sign_out,
            commands::limusic_me,
            commands::limusic_rename,
            commands::limusic_live_revision,
            commands::limusic_lyric_state,
            commands::limusic_vote,
            commands::limusic_report,
            commands::limusic_review_queue,
            commands::limusic_review_claim,
            commands::limusic_review_revision,
            commands::limusic_live_lyrics,
            commands::limusic_review,
            commands::limusic_my_rejection,
            commands::limusic_notes,
            commands::limusic_notes_seen,
            commands::limusic_admin_accounts,
            commands::limusic_admin_update,
            commands::limusic_revert,
            commands::limusic_submit,
            commands::get_webview_ram_flags,
            commands::set_webview_ram_flags,
            commands::lastfm_connect,
            commands::lastfm_disconnect,
            commands::lastfm_status,
            commands::listenbrainz_connect,
            commands::listenbrainz_disconnect,
            commands::listenbrainz_status,
            commands::listenbrainz_profile,
            commands::lastfm_profile,
            commands::lastfm_preview,
            commands::release_notes,
            commands::can_self_update,
            commands::download_and_run_installer,
            commands::open_external,
            commands::download_song,
            commands::get_downloaded_songs,
            commands::scan_downloaded_songs,
            commands::delete_downloaded_song,
            commands::get_offline_mode,
            commands::set_offline_mode,
            commands::download_playlist,
            commands::show_downloaded_file,
            commands::get_custom_lyric_providers,
            commands::save_custom_lyric_providers,
            commands::search_lyrics_candidates,
            commands::apply_selected_lyric,
            commands::get_cache_stats,
            commands::set_cache_limit,
            commands::clear_cache_data,
            commands::get_audio_devices,
            commands::set_audio_device,
            commands::get_desktop_environment,
            recognition::recognize_song_signature,
            recognition::capture_pc_audio,
            commands::get_global_hotkeys,
            commands::global_hotkeys_on_wayland,
            commands::set_global_hotkeys,
            commands::reset_global_hotkeys,
            commands::set_app_icon,
            commands::app_icon_path,
            commands::get_community_addons,
            commands::add_community_addon,
            commands::reverify_community_addon,
            commands::remove_community_addon,
            commands::toggle_community_addon,
            commands::set_community_addons_enabled,
            commands::get_community_addons_enabled,
            commands::upgrade_playback_quality,
            commands::get_comments,
            commands::get_comment_replies,
            commands::perform_comment_action,
            commands::create_comment,
            commands::create_comment_reply,
            commands::get_local_stats,
            commands::lastfm_stats,
            commands::fetch_image_data_url,
            commands::get_app_logs,
            commands::set_karaoke,
            commands::karaoke_model_status,
            commands::karaoke_model_download,
            commands::karaoke_model_cancel,
            commands::karaoke_model_delete,
            commands::karaoke_model_get,
            commands::karaoke_model_set,
            commands::karaoke_device_get,
            commands::karaoke_device_set,
            commands::karaoke_engine_status,
            commands::karaoke_clear_cache,
            commands::karaoke_retry_failed,
            commands::karaoke_cache_limit_mb,
            commands::karaoke_set_cache_limit_mb,
            commands::karaoke_unload_model,
            commands::get_audio_stream_info,
            commands::get_apple_artist_art,
            auto_backup::auto_backup_status,
            auto_backup::set_auto_backup,
            auto_backup::sync_auto_backup_web_prefs,
            visualizer::set_visualizer_active,
        ])
        .on_window_event(|window, event| {
            // Close-to-tray: ✕ hides the main window and playback keeps running; real quit is
            // the tray's Quit item (or the "close_to_tray=false" setting). Label-gated: the
            // hidden cipher/PoToken webviews are windows too and must close normally.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                match window.label() {
                    "main" => {
                        let hide = window
                            .app_handle()
                            .try_state::<Arc<AppState>>()
                            .map(|s| close_hides(s.db.get_setting("close_to_tray").as_deref()))
                            .unwrap_or(true);
                        if hide {
                            api.prevent_close();
                            if let Some(main_win) = window.app_handle().get_webview_window("main") {
                                tray::hide_main_to_tray(window.app_handle(), &main_win);
                            } else {
                                let _ = window.hide();
                                let _ = window.app_handle().emit("ui-visible", false);
                            }
                            #[cfg(target_os = "windows")]
                            {
                                extern "system" {
                                    fn GetCurrentProcess() -> isize;
                                    fn SetProcessWorkingSetSize(
                                        hProcess: isize,
                                        min: usize,
                                        max: usize,
                                    ) -> i32;
                                }
                                unsafe {
                                    let proc = GetCurrentProcess();
                                    SetProcessWorkingSetSize(proc, usize::MAX, usize::MAX);
                                }
                            }
                        }
                    }
                    // Nothing in the widget closes it, but a WM shortcut still can. Turn that into
                    // the ordinary "back to the app" path — closing it on its own would leave the
                    // app running with no window at all.
                    mini::LABEL => {
                        api.prevent_close();
                        tray::show_main(window.app_handle());
                    }
                    _ => {}
                }
            }
            #[cfg(target_os = "windows")]
            if let tauri::WindowEvent::Focused(false) = event {
                if window.is_minimized().unwrap_or(false) {
                    extern "system" {
                        fn GetCurrentProcess() -> isize;
                        fn SetProcessWorkingSetSize(hProcess: isize, min: usize, max: usize)
                            -> i32;
                    }
                    unsafe {
                        let proc = GetCurrentProcess();
                        SetProcessWorkingSetSize(proc, usize::MAX, usize::MAX);
                    }
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|handle, event| {
            // macOS: Clicking the Dock icon when close-to-tray hid the window brings it back.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = &event {
                tray::show_main(handle);
            }

            // The hidden cipher/PoToken webviews are windows too, so closing the main window no
            // longer auto-exits the app. Quit when the main window is destroyed.
            if let tauri::RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::Destroyed,
                ..
            } = &event
            {
                if label == "main" {
                    for (name, win) in handle.webview_windows() {
                        if name != "main" {
                            let _ = win.destroy();
                        }
                    }
                    handle.exit(0);
                }
            }
        });
}

/// ✕ hides to tray unless the user explicitly set close_to_tray=false (unset → default on).
fn close_hides(setting: Option<&str>) -> bool {
    setting != Some("false")
}

/// Decide whether a position tick is worth forwarding to the UI. Passes ~4 Hz of steady
/// playback through, plus any discontinuity (seek/track change) immediately so the slider
/// never lags a jump. Pure so it's testable; the pump owns the state.
// ponytail: fixed 250ms cadence; make it adaptive only if someone ever wants sub-second UI time.
struct PositionThrottle {
    last_emit: std::time::Instant,
    last_pos: f64,
}

impl PositionThrottle {
    fn new() -> Self {
        Self {
            last_emit: std::time::Instant::now() - std::time::Duration::from_secs(1),
            last_pos: f64::NAN,
        }
    }
    fn should_emit(&mut self, pos: f64, now: std::time::Instant) -> bool {
        let dt = now.duration_since(self.last_emit);
        // A jump is any move that couldn't be normal playback since the last emit (+0.75s slack).
        let jumped =
            self.last_pos.is_nan() || (pos - self.last_pos).abs() > dt.as_secs_f64() + 0.75;
        if jumped || dt >= std::time::Duration::from_millis(250) {
            self.last_emit = now;
            self.last_pos = pos;
            return true;
        }
        false
    }
}

fn spawn_event_pump(
    state: Arc<AppState>,
    app: tauri::AppHandle,
    mut events: tokio::sync::mpsc::UnboundedReceiver<PlayerEvent>,
) {
    tauri::async_runtime::spawn(async move {
        let mut throttle = PositionThrottle::new();
        while let Some(ev) = events.recv().await {
            match ev {
                PlayerEvent::Position(p) => {
                    if throttle.should_emit(p, std::time::Instant::now()) {
                        let _ = app.emit("position", serde_json::json!({ "position": p }));
                    }
                    state.on_position(p).await;
                }
                PlayerEvent::Duration(d) => {
                    let _ = app.emit("duration", serde_json::json!({ "duration": d }));
                    state.on_duration(d).await;
                }
                PlayerEvent::Playing(playing) => {
                    let _ = app.emit("playback-state", if playing { "playing" } else { "paused" });
                    if !playing {
                        state.flush_position(); // persist exact resume position on pause
                        let _ = app.emit(
                            "position",
                            serde_json::json!({ "position": state.current_position() }),
                        );
                    }
                    state.media_set_playing(playing);
                    // Keep the tray's toggle label honest — this arm is the same chokepoint
                    // MPRIS uses, so tray state can't drift from media-key state.
                    tray::set_playing(&app, playing);
                    state.lt_on_play_state(playing).await; // Listen Together host → broadcast
                }
                PlayerEvent::TrackEnded => {
                    state.on_track_ended().await;
                }
                PlayerEvent::CrossfadeCompleted => {
                    state.on_crossfade_completed().await;
                }
                PlayerEvent::AudioStreamInfo(info) => {
                    state.on_audio_stream_info(info).await;
                }
                PlayerEvent::TrackFailed(msg) => {
                    // The track died (dead/403 URL etc). on_track_failed records a WEB_REMIX 403
                    // (context/06 §2), evicts the poisoned cache, and retries the track once via
                    // the fallback clients — only toast the error if it gave up and advanced.
                    //
                    // Read the client before the retry: it advances the queue when it gives up,
                    // and which client served the dead URL is the one fact a bug report has to
                    // carry. Nobody can read the log on Windows (no console, no log file), so it
                    // goes in the message the user can see and copy. Issue #71.
                    let client = state.current_stream_client().await;
                    tracing::warn!(error = %msg, client = ?client, "track failed");
                    if !state.on_track_failed().await {
                        let msg = match client {
                            Some(c) => format!("{msg} ({c})"),
                            None => msg,
                        };
                        let _ = app.emit("playback-error", serde_json::json!({ "message": msg }));
                    }
                }
                PlayerEvent::Error(msg) => {
                    tracing::error!(error = %msg, "player error");
                    let _ = app.emit("playback-error", serde_json::json!({ "message": msg }));
                }
            }
        }
    });
}

fn init_logging(dir: &std::path::Path) {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    use tracing_subscriber::Layer;

    let filter = || {
        tracing_subscriber::EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| "info,app_lib=debug,nocturne_app=debug".into())
    };
    let path = dir.join("nocturne.log");
    let _ = std::fs::rename(&path, dir.join("nocturne.log.1"));
    let file = std::fs::File::create(&path).ok().map(std::sync::Mutex::new);
    let file_layer = file.map(|f| {
        tracing_subscriber::fmt::layer().with_ansi(false).with_writer(f).with_filter(filter())
    });
    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_filter(filter()))
        .with(file_layer)
        .init();
}

#[cfg(test)]
mod tests {
    use super::{close_hides, PositionThrottle};
    use std::time::{Duration, Instant};

    #[test]
    fn close_hides_unless_explicitly_disabled() {
        assert!(close_hides(None)); // fresh install → tray on
        assert!(close_hides(Some("true")));
        assert!(close_hides(Some("garbage")));
        assert!(!close_hides(Some("false")));
    }

    #[test]
    fn steady_playback_throttles_to_250ms() {
        let mut t = PositionThrottle::new();
        let base = Instant::now();
        // First tick ever → emitted regardless of cadence.
        assert!(t.should_emit(0.0, base));
        // 100ms later, small forward move → still within the 250ms window, suppressed.
        assert!(!t.should_emit(0.1, base + Duration::from_millis(100)));
        assert!(!t.should_emit(0.2, base + Duration::from_millis(200)));
        // 250ms accumulated since last emit → emitted again.
        assert!(t.should_emit(0.25, base + Duration::from_millis(250)));
    }

    #[test]
    fn forward_jump_emits_immediately() {
        let mut t = PositionThrottle::new();
        let base = Instant::now();
        assert!(t.should_emit(10.0, base));
        // 50ms later but position jumped +30s (e.g. media-key seek) → emit despite short dt.
        assert!(t.should_emit(40.0, base + Duration::from_millis(50)));
    }

    #[test]
    fn backward_jump_emits_immediately() {
        let mut t = PositionThrottle::new();
        let base = Instant::now();
        assert!(t.should_emit(60.0, base));
        // 50ms later but position jumped -30s → emit despite short dt.
        assert!(t.should_emit(30.0, base + Duration::from_millis(50)));
    }

    #[test]
    fn first_tick_ever_emits() {
        let mut t = PositionThrottle::new();
        // NaN last_pos (fresh throttle) → always emits on the very first tick, even at t=now.
        assert!(t.should_emit(5.0, Instant::now()));
    }
}
