//! Hybrid Spotify playback engine for Nocturne PC:
//! - Primary: **Spotify Soloist** (native Connect engine with Lossless up to 24-bit/44.1 kHz
//!   and official Spotify playback history / Wrapped reporting) controlled over Soloist's local
//!   WebSocket API (`--ws 127.0.0.1:<port>`).
//! - Fallback: **librespot** (320 kbps Ogg Vorbis) + Spotify Web API PKCE session.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::net::TcpListener;
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, Mutex, RwLock};
use tokio_tungstenite::tungstenite::Message;

use crate::db::Db;

const SETTING_ENGINE_MODE: &str = "spotify_hybrid_mode";
const SETTING_SOLOIST_PATH: &str = "spotify_soloist_path";
const SETTING_LIBRESPOT_PATH: &str = "spotify_librespot_path";
const SETTING_DEVICE_NAME: &str = "spotify_device_name";
const SETTING_API_KEY: &str = "spotify_soloist_api_key";
const SETTING_SOLOIST_BUILD_TS: &str = "spotify_soloist_build_ts";
const SOLOIST_LIFETIME_DAYS: i64 = 90;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpotifyEngineMode {
    /// Prefer Soloist (Lossless FLAC) when installed; fall back to librespot (Ogg 320).
    Hybrid,
    /// Require Spotify Soloist (Lossless up to 24-bit/44.1 kHz).
    SoloistOnly,
    /// Use librespot (320 kbps Ogg Vorbis).
    LibrespotOnly,
}

impl SpotifyEngineMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hybrid => "hybrid",
            Self::SoloistOnly => "soloist_only",
            Self::LibrespotOnly => "librespot_only",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "soloist_only" => Self::SoloistOnly,
            "librespot_only" => Self::LibrespotOnly,
            _ => Self::Hybrid,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyHybridConfig {
    pub mode: SpotifyEngineMode,
    pub device_name: String,
    pub soloist_path: Option<String>,
    pub librespot_path: Option<String>,
    pub soloist_api_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyTrackState {
    pub uri: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artwork_url: Option<String>,
    pub duration_ms: u64,
    pub position_ms: u64,
    pub is_playing: bool,
    pub quality_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyHybridStatus {
    pub running: bool,
    pub active_backend: String, // "soloist" | "librespot" | "stopped"
    pub quality_tier: String, // "Lossless (up to 24-bit/44.1 kHz)" | "Ogg Vorbis 320 kbps" | "Offline"
    pub soloist_detected: Option<String>,
    pub librespot_detected: Option<String>,
    pub ws_connected: bool,
    pub ws_port: Option<u16>,
    pub expired_binary: bool,
    pub soloist_days_left: Option<i64>,
    pub soloist_key_configured: bool,
    pub last_error: Option<String>,
    pub volume: u8,
    pub shuffle: bool,
    pub track: Option<SpotifyTrackState>,
}

impl Default for SpotifyHybridStatus {
    fn default() -> Self {
        Self {
            running: false,
            active_backend: "stopped".to_string(),
            quality_tier: "Offline".to_string(),
            soloist_detected: None,
            librespot_detected: None,
            ws_connected: false,
            ws_port: None,
            expired_binary: false,
            soloist_days_left: None,
            soloist_key_configured: false,
            last_error: None,
            volume: 80,
            shuffle: false,
            track: None,
        }
    }
}

pub struct SpotifyHybridManager {
    app: AppHandle,
    db: Arc<Db>,
    status: Arc<RwLock<SpotifyHybridStatus>>,
    child: Arc<Mutex<Option<Child>>>,
    ws_tx: Arc<Mutex<Option<mpsc::UnboundedSender<String>>>>,
}

impl SpotifyHybridManager {
    pub fn new(app: AppHandle, db: Arc<Db>) -> Self {
        let mut initial = SpotifyHybridStatus::default();
        initial.soloist_detected = detect_binary(&app, &db, "soloist", SETTING_SOLOIST_PATH);
        initial.librespot_detected = detect_binary(&app, &db, "librespot", SETTING_LIBRESPOT_PATH);
        initial.soloist_days_left =
            compute_soloist_days_left(&db, initial.soloist_detected.as_deref());
        initial.soloist_key_configured =
            db.get_setting(SETTING_API_KEY).map(|k| !k.trim().is_empty()).unwrap_or(false);
        Self {
            app,
            db,
            status: Arc::new(RwLock::new(initial)),
            child: Arc::new(Mutex::new(None)),
            ws_tx: Arc::new(Mutex::new(None)),
        }
    }

    pub fn get_config(&self) -> SpotifyHybridConfig {
        let mode = self
            .db
            .get_setting(SETTING_ENGINE_MODE)
            .as_deref()
            .map(SpotifyEngineMode::from_str)
            .unwrap_or(SpotifyEngineMode::Hybrid);
        let device_name = self
            .db
            .get_setting(SETTING_DEVICE_NAME)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Nocturne PC".to_string());
        let soloist_path =
            self.db.get_setting(SETTING_SOLOIST_PATH).filter(|s| !s.trim().is_empty());
        let librespot_path =
            self.db.get_setting(SETTING_LIBRESPOT_PATH).filter(|s| !s.trim().is_empty());
        let soloist_api_key = self.db.get_setting(SETTING_API_KEY).unwrap_or_default();
        SpotifyHybridConfig { mode, device_name, soloist_path, librespot_path, soloist_api_key }
    }

    pub async fn save_config(&self, cfg: SpotifyHybridConfig) -> SpotifyHybridStatus {
        self.db.set_setting(SETTING_ENGINE_MODE, cfg.mode.as_str());
        self.db.set_setting(SETTING_DEVICE_NAME, cfg.device_name.trim());
        self.db.set_setting(SETTING_SOLOIST_PATH, cfg.soloist_path.as_deref().unwrap_or(""));
        self.db.set_setting(SETTING_LIBRESPOT_PATH, cfg.librespot_path.as_deref().unwrap_or(""));
        self.db.set_setting(SETTING_API_KEY, cfg.soloist_api_key.trim());
        let snap = self.refresh_detection().await;

        // If the engine is currently running and the active backend no longer matches
        // the user's chosen engine mode, switch immediately so the choice is strictly honored.
        if snap.running {
            let wants_soloist = match cfg.mode {
                SpotifyEngineMode::SoloistOnly => true,
                SpotifyEngineMode::LibrespotOnly => false,
                SpotifyEngineMode::Hybrid => snap.soloist_detected.is_some(),
            };
            let target_backend = if wants_soloist { "soloist" } else { "librespot" };
            if snap.active_backend != target_backend {
                match self.start().await {
                    Ok(restarted) => return restarted,
                    Err(e) => {
                        self.stop().await;
                        let mut st = self.status.write().await;
                        st.last_error = Some(e);
                        let err_snap = st.clone();
                        drop(st);
                        self.emit_status(&err_snap);
                        return err_snap;
                    }
                }
            }
        }
        snap
    }

    pub async fn refresh_detection(&self) -> SpotifyHybridStatus {
        let soloist = detect_binary(&self.app, &self.db, "soloist", SETTING_SOLOIST_PATH);
        let librespot = detect_binary(&self.app, &self.db, "librespot", SETTING_LIBRESPOT_PATH);
        let days_left = compute_soloist_days_left(&self.db, soloist.as_deref());
        let key_configured =
            self.db.get_setting(SETTING_API_KEY).map(|k| !k.trim().is_empty()).unwrap_or(false);
        let snap = {
            let mut st = self.status.write().await;
            st.soloist_detected = soloist;
            st.librespot_detected = librespot;
            st.soloist_days_left = days_left;
            st.soloist_key_configured = key_configured;
            st.clone()
        };
        self.emit_status(&snap);
        snap
    }

    pub async fn status(&self) -> SpotifyHybridStatus {
        self.status.read().await.clone()
    }

    /// Downloads and extracts the latest official Spotify Soloist build from Spotify's CDN
    /// (`soloist-builds.spotifycdn.com`) into `<app_data_dir>/bin/`.
    pub async fn download_soloist(&self) -> Result<SpotifyHybridStatus, String> {
        let url = soloist_download_url()?;
        let data_dir = self
            .app
            .path()
            .app_data_dir()
            .map_err(|e| format!("Failed to resolve app data dir: {e}"))?;
        let bin_dir = data_dir.join("bin");
        let stage_dir = bin_dir.join("soloist_extract");
        let _ = std::fs::remove_dir_all(&stage_dir);
        std::fs::create_dir_all(&stage_dir)
            .map_err(|e| format!("Failed to create bin directory: {e}"))?;

        let client = reqwest::Client::builder()
            .user_agent("Nocturne-Music/1.0")
            .build()
            .map_err(|e| format!("HTTP client error: {e}"))?;
        let resp = client
            .get(url)
            .send()
            .await
            .map_err(|e| format!("Failed to fetch Soloist build from Spotify CDN: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Spotify CDN returned HTTP {} for {}", resp.status(), url));
        }
        // Soloist builds expire 90 days from their original build date (HTTP Last-Modified),
        // not from the date the user downloaded or first ran the binary.
        let last_modified_ts = resp
            .headers()
            .get(reqwest::header::LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_http_date_unix_secs);
        let bytes =
            resp.bytes().await.map_err(|e| format!("Failed to read Soloist archive: {e}"))?;

        let archive_name =
            if url.ends_with(".zip") { "soloist_release.zip" } else { "soloist_release.tar.gz" };
        let archive_path = stage_dir.join(archive_name);
        std::fs::write(&archive_path, &bytes)
            .map_err(|e| format!("Failed to write Soloist archive: {e}"))?;

        // Extract archive using built-in OS tools (zero extra crate overhead).
        if archive_name.ends_with(".zip") {
            let status = Command::new("tar")
                .arg("-xf")
                .arg(&archive_path)
                .arg("-C")
                .arg(&stage_dir)
                .status()
                .await;
            let ok = status.map(|s| s.success()).unwrap_or(false);
            if !ok {
                let ps = Command::new("powershell")
                    .args([
                        "-NoProfile",
                        "-Command",
                        &format!(
                            "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
                            archive_path.display(),
                            stage_dir.display()
                        ),
                    ])
                    .status()
                    .await
                    .map_err(|e| format!("Failed to extract zip: {e}"))?;
                if !ps.success() {
                    return Err("Failed to extract Soloist zip archive.".to_string());
                }
            }
        } else {
            let tar = Command::new("tar")
                .arg("-xzf")
                .arg(&archive_path)
                .arg("-C")
                .arg(&stage_dir)
                .status()
                .await
                .map_err(|e| format!("Failed to extract tar.gz: {e}"))?;
            if !tar.success() {
                return Err("Failed to extract Soloist tar.gz archive.".to_string());
            }
        }

        let target_name = if cfg!(target_os = "windows") { "soloist.exe" } else { "soloist" };
        let found = find_file_recursive(&stage_dir, target_name)
            .ok_or_else(|| format!("Downloaded archive did not contain `{target_name}`."))?;

        let dest = bin_dir.join(target_name);
        // Stop running instance first so Windows doesn't lock the executable on replace.
        self.stop().await;
        std::fs::copy(&found, &dest)
            .map_err(|e| format!("Failed to install Soloist binary to {}: {e}", dest.display()))?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755));
        }

        let _ = std::fs::remove_dir_all(&stage_dir);
        let dest_str = dest.to_string_lossy().to_string();
        self.db.set_setting(SETTING_SOLOIST_PATH, &dest_str);
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let build_ts = last_modified_ts.unwrap_or(now_secs);
        self.db.set_setting(SETTING_SOLOIST_BUILD_TS, &build_ts.to_string());
        let days_left =
            Some((SOLOIST_LIFETIME_DAYS - ((now_secs - build_ts).max(0) / 86_400)).max(0));

        let snap = {
            let mut st = self.status.write().await;
            st.soloist_detected = Some(dest_str);
            st.soloist_days_left = days_left;
            st.expired_binary = days_left == Some(0);
            st.last_error = None;
            st.clone()
        };
        self.emit_status(&snap);
        Ok(snap)
    }

    /// Launches `soloist --pair` to authenticate and persist credentials locally.
    pub async fn pair_soloist(&self) -> Result<String, String> {
        let soloist_bin = detect_binary(&self.app, &self.db, "soloist", SETTING_SOLOIST_PATH)
            .ok_or_else(|| {
                "Spotify Soloist binary not found. Set its path in Settings → Spotify.".to_string()
            })?;
        let cfg = self.get_config();
        let mut cmd = Command::new(&soloist_bin);
        cmd.arg("--pair").arg("--device-name").arg(&cfg.device_name);
        if !cfg.soloist_api_key.trim().is_empty() {
            cmd.arg("--api-key").arg(cfg.soloist_api_key.trim());
        }
        let output = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|e| format!("Failed to launch soloist --pair: {e}"))?;

        if output.status.code() == Some(10) {
            let mut st = self.status.write().await;
            st.expired_binary = true;
            st.last_error = Some(
                "Soloist build expired (exit code 10). Download a newer Soloist binary."
                    .to_string(),
            );
            let snap = st.clone();
            drop(st);
            self.emit_status(&snap);
            return Err("Soloist build expired (exit code 10). Please update your Soloist binary."
                .to_string());
        }
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(if err.is_empty() {
                format!("soloist --pair exited with {}", output.status)
            } else {
                err
            });
        }
        Ok("Paired with Spotify Soloist! Credentials saved locally.".to_string())
    }

    /// Starts the hybrid engine: prefers Soloist (Lossless), falls back to librespot (320 kbps Ogg).
    pub async fn start(&self) -> Result<SpotifyHybridStatus, String> {
        self.stop().await;
        let cfg = self.get_config();
        let soloist_bin = detect_binary(&self.app, &self.db, "soloist", SETTING_SOLOIST_PATH);
        let librespot_bin = detect_binary(&self.app, &self.db, "librespot", SETTING_LIBRESPOT_PATH);

        let use_soloist = match cfg.mode {
            SpotifyEngineMode::SoloistOnly => true,
            SpotifyEngineMode::LibrespotOnly => false,
            SpotifyEngineMode::Hybrid => soloist_bin.is_some(),
        };

        if use_soloist {
            let bin = soloist_bin.ok_or_else(|| {
                "Spotify Soloist binary not found. Install Soloist or switch to Hybrid/librespot mode.".to_string()
            })?;
            self.start_soloist(&bin, &cfg).await
        } else {
            let bin = librespot_bin.ok_or_else(|| {
                "Neither Spotify Soloist nor librespot binary was found. Set a binary path in Settings → Spotify.".to_string()
            })?;
            self.start_librespot(&bin, &cfg).await
        }
    }

    async fn start_soloist(
        &self,
        bin: &str,
        cfg: &SpotifyHybridConfig,
    ) -> Result<SpotifyHybridStatus, String> {
        let port =
            pick_free_port().await.map_err(|e| format!("Failed to pick WebSocket port: {e}"))?;
        let ws_addr = format!("127.0.0.1:{port}");

        let mut cmd = Command::new(bin);
        cmd.arg("--device-name")
            .arg(&cfg.device_name)
            .arg("--ws")
            .arg(&ws_addr)
            .arg("--initial-volume")
            .arg("80")
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if !cfg.soloist_api_key.trim().is_empty() {
            cmd.arg("--api-key").arg(cfg.soloist_api_key.trim());
        }
        #[cfg(target_os = "windows")]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let child = cmd.spawn().map_err(|e| format!("Failed to start Spotify Soloist: {e}"))?;

        *self.child.lock().await = Some(child);

        let snap = {
            let mut st = self.status.write().await;
            st.running = true;
            st.active_backend = "soloist".to_string();
            st.quality_tier = "Lossless (up to 24-bit/44.1 kHz)".to_string();
            st.ws_port = Some(port);
            st.ws_connected = false;
            st.expired_binary = false;
            st.last_error = None;
            st.clone()
        };
        self.emit_status(&snap);

        // Spawn WebSocket client loop talking to Soloist's local WS API.
        let status_arc = Arc::clone(&self.status);
        let ws_tx_arc = Arc::clone(&self.ws_tx);
        let app = self.app.clone();
        let ws_url = format!("ws://{ws_addr}");

        tauri::async_runtime::spawn(async move {
            let mut connected_stream = None;
            for _ in 0..20 {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                if let Ok((stream, _)) = tokio_tungstenite::connect_async(&ws_url).await {
                    connected_stream = Some(stream);
                    break;
                }
            }
            let Some(stream) = connected_stream else {
                let mut st = status_arc.write().await;
                st.last_error =
                    Some("Soloist started, but WebSocket API did not respond.".to_string());
                let snap = st.clone();
                drop(st);
                let _ = app.emit("spotify-hybrid-state", &snap);
                return;
            };

            let (mut write, mut read) = stream.split();
            let (tx, mut rx) = mpsc::unbounded_channel::<String>();
            *ws_tx_arc.lock().await = Some(tx);

            {
                let mut st = status_arc.write().await;
                st.ws_connected = true;
                st.last_error = None;
                let snap = st.clone();
                drop(st);
                let _ = app.emit("spotify-hybrid-state", &snap);
            }

            let writer = tauri::async_runtime::spawn(async move {
                while let Some(payload) = rx.recv().await {
                    if write.send(Message::Text(payload)).await.is_err() {
                        break;
                    }
                }
            });

            while let Some(msg) = read.next().await {
                let Ok(Message::Text(text)) = msg else { continue };
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                    apply_soloist_event(&status_arc, &app, &val).await;
                }
            }

            writer.abort();
            *ws_tx_arc.lock().await = None;
            let mut st = status_arc.write().await;
            st.ws_connected = false;
            let snap = st.clone();
            drop(st);
            let _ = app.emit("spotify-hybrid-state", &snap);
        });

        Ok(snap)
    }

    async fn start_librespot(
        &self,
        bin: &str,
        cfg: &SpotifyHybridConfig,
    ) -> Result<SpotifyHybridStatus, String> {
        let mut cmd = Command::new(bin);
        cmd.arg("--name")
            .arg(&cfg.device_name)
            .arg("--bitrate")
            .arg("320")
            .arg("--device-type")
            .arg("computer")
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(target_os = "windows")]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let child = cmd.spawn().map_err(|e| format!("Failed to start librespot: {e}"))?;

        *self.child.lock().await = Some(child);

        let snap = {
            let mut st = self.status.write().await;
            st.running = true;
            st.active_backend = "librespot".to_string();
            st.quality_tier = "Ogg Vorbis 320 kbps".to_string();
            st.ws_port = None;
            st.ws_connected = false;
            st.expired_binary = false;
            st.last_error = None;
            st.clone()
        };
        self.emit_status(&snap);
        Ok(snap)
    }

    pub async fn stop(&self) {
        *self.ws_tx.lock().await = None;
        if let Some(mut child) = self.child.lock().await.take() {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        let snap = {
            let mut st = self.status.write().await;
            st.running = false;
            st.active_backend = "stopped".to_string();
            st.quality_tier = "Offline".to_string();
            st.ws_connected = false;
            st.ws_port = None;
            st.track = None;
            st.clone()
        };
        self.emit_status(&snap);
    }

    /// Sends a documented Soloist WebSocket command (`play`, `pause`, `seek`, `volume`, `skip_next`, `skip_prev`, `set_shuffle`).
    pub async fn send_command(&self, payload: serde_json::Value) -> Result<(), String> {
        let guard = self.ws_tx.lock().await;
        let tx = guard.as_ref().ok_or_else(|| "Soloist WebSocket is not connected.".to_string())?;
        tx.send(payload.to_string()).map_err(|e| format!("Failed to send Soloist command: {e}"))
    }

    fn emit_status(&self, snap: &SpotifyHybridStatus) {
        SPOTIFY_MODE_ACTIVE.store(snap.running, std::sync::atomic::Ordering::SeqCst);
        let _ = self.app.emit("spotify-hybrid-state", snap);
    }
}

static SPOTIFY_MODE_ACTIVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// True while the Spotify Hybrid engine (Soloist or librespot) is running.
pub fn is_active() -> bool {
    SPOTIFY_MODE_ACTIVE.load(std::sync::atomic::Ordering::SeqCst)
}

async fn apply_soloist_event(
    status: &Arc<RwLock<SpotifyHybridStatus>>,
    app: &AppHandle,
    val: &serde_json::Value,
) {
    let ev_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let mut changed = false;
    let mut st = status.write().await;
    match ev_type {
        "playback_state" => {
            let is_playing = val.get("is_playing").and_then(|v| v.as_bool()).unwrap_or(false);
            let pos = val.get("position_ms").and_then(|v| v.as_u64()).unwrap_or(0);
            if let Some(t) = val.get("track") {
                let uri = t.get("uri").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let title = t
                    .get("name")
                    .or_else(|| t.get("title"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let artist = t.get("artist").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let album = t.get("album").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let artwork_url = t
                    .get("artwork_url")
                    .or_else(|| t.get("image_url"))
                    .and_then(|v| v.as_str())
                    .map(String::from);
                let duration_ms = t.get("duration_ms").and_then(|v| v.as_u64()).unwrap_or(0);
                let quality = val
                    .get("quality")
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .unwrap_or_else(|| "Lossless (FLAC)".to_string());
                st.track = Some(SpotifyTrackState {
                    uri,
                    title,
                    artist,
                    album,
                    artwork_url,
                    duration_ms,
                    position_ms: pos,
                    is_playing,
                    quality_label: quality,
                });
            } else if let Some(track) = st.track.as_mut() {
                track.is_playing = is_playing;
                track.position_ms = pos;
            }
            if let Some(shuf) = val.get("shuffle").and_then(|v| v.as_bool()) {
                st.shuffle = shuf;
            }
            changed = true;
        }
        "position_sync" => {
            if let Some(pos) = val.get("position_ms").and_then(|v| v.as_u64()) {
                if let Some(track) = st.track.as_mut() {
                    track.position_ms = pos;
                    changed = true;
                }
            }
        }
        "volume_changed" => {
            if let Some(vol) = val.get("volume").and_then(|v| v.as_u64()) {
                st.volume = vol.min(100) as u8;
                changed = true;
            }
        }
        _ => {}
    }
    if changed {
        let snap = st.clone();
        drop(st);
        let _ = app.emit("spotify-hybrid-state", &snap);
    }
}

async fn pick_free_port() -> std::io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    Ok(listener.local_addr()?.port())
}

fn detect_binary(app: &AppHandle, db: &Db, name: &str, setting_key: &str) -> Option<String> {
    // 1. User-configured explicit path
    if let Some(custom) = db.get_setting(setting_key) {
        let trimmed = custom.trim();
        if !trimmed.is_empty() && Path::new(trimmed).is_file() {
            return Some(trimmed.to_string());
        }
    }

    let exe_name =
        if cfg!(target_os = "windows") { format!("{name}.exe") } else { name.to_string() };

    // 2. Bundled beside the Nocturne executable or inside Tauri's resource dir (bundled librespot/soloist)
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for candidate in [dir.join(&exe_name), dir.join("bin").join(&exe_name)] {
                if candidate.is_file() {
                    return Some(candidate.to_string_lossy().to_string());
                }
            }
        }
    }
    if let Ok(res_dir) = app.path().resource_dir() {
        for candidate in [res_dir.join(&exe_name), res_dir.join("bin").join(&exe_name)] {
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().to_string());
            }
        }
    }

    // 3. App data bin directory
    if let Ok(data_dir) = app.path().app_data_dir() {
        let candidate = data_dir.join("bin").join(&exe_name);
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().to_string());
        }
    }

    // 4. System PATH
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate: PathBuf = dir.join(&exe_name);
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().to_string());
            }
        }
    }

    None
}

fn compute_soloist_days_left(db: &Db, binary_path: Option<&str>) -> Option<i64> {
    let path = binary_path?;
    let now_secs =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    let build_ts = db
        .get_setting(SETTING_SOLOIST_BUILD_TS)
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|&ts| ts > 0)
        .or_else(|| {
            std::fs::metadata(path)
                .ok()?
                .modified()
                .ok()?
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .map(|d| d.as_secs() as i64)
        })?;
    let elapsed_days = ((now_secs - build_ts).max(0)) / 86_400;
    Some((SOLOIST_LIFETIME_DAYS - elapsed_days).max(0))
}

/// Parses an RFC 7231 / IMF-fixdate HTTP `Last-Modified` header (e.g. `Mon, 02 Feb 2026 12:34:56 GMT`)
/// into Unix epoch seconds without pulling in an extra date-time crate.
fn parse_http_date_unix_secs(s: &str) -> Option<i64> {
    // Format: "Day, DD Mon YYYY HH:MM:SS GMT"
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.len() < 5 {
        return None;
    }
    let day: i64 = parts[1].parse().ok()?;
    let month: i64 = match parts[2] {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let year: i64 = parts[3].parse().ok()?;
    let hms: Vec<&str> = parts[4].split(':').collect();
    if hms.len() != 3 {
        return None;
    }
    let hour: i64 = hms[0].parse().ok()?;
    let min: i64 = hms[1].parse().ok()?;
    let sec: i64 = hms[2].parse().ok()?;
    // Civil date to days since 1970-01-01 (Howard Hinnant's algorithm).
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3600 + min * 60 + sec)
}

fn soloist_download_url() -> Result<&'static str, String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => {
            Ok("https://soloist-builds.spotifycdn.com/soloist_release_windows_x86_64.zip")
        }
        ("macos", "aarch64") => {
            Ok("https://soloist-builds.spotifycdn.com/soloist_release_osx_arm64.tar.gz")
        }
        ("linux", "x86_64") => {
            Ok("https://soloist-builds.spotifycdn.com/soloist_release_x86_64.tar.gz")
        }
        ("linux", "aarch64") => {
            Ok("https://soloist-builds.spotifycdn.com/soloist_release_arm64.tar.gz")
        }
        ("linux", "arm") => {
            Ok("https://soloist-builds.spotifycdn.com/soloist_release_arm32.tar.gz")
        }
        (os, arch) => Err(format!("No prebuilt Spotify Soloist binary available for {os}/{arch}.")),
    }
}

fn find_file_recursive(dir: &Path, filename: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case(filename))
                .unwrap_or(false)
            {
                return Some(path);
            }
        } else if path.is_dir() {
            if let Some(found) = find_file_recursive(&path, filename) {
                return Some(found);
            }
        }
    }
    None
}
