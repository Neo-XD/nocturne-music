//! Unified Spotifast-derived Spotify stack coordinator for Nocturne desktop.
//! Combines dual-grant PKCE auth, embedded in-process `librespot 0.8` + `Spirc`,
//! official Soloist Lossless manager, Web API v1 client, and session-backed catalog reads.

use std::path::PathBuf;
use std::sync::Arc;

use innertube::{
    AlbumPage, ArtistPage, BrowseItem, HomePage, PlaylistContinuation, PlaylistPage, SearchResults,
    Section, SongItem,
};
use serde_json::{json, Value};
use tokio::sync::{Mutex, RwLock};

use crate::auth::SpotifyAuth;
use crate::models::{
    RepeatMode, SettingsStore, SpotifyAuthStatus, SpotifyConnectDevice, SpotifyEngineMode,
    SpotifyHybridConfig, SpotifyHybridStatus, SpotifyRemotePlayback, SP_ALBUM_PREFIX,
    SP_ARTIST_PREFIX, SP_PLAYLIST_PREFIX,
};
use crate::player::{EngineConfig, LibrespotEngine};
use crate::session_reads;
use crate::soloist::{download_official_soloist, load_installed_build, SoloistEngine};
use crate::web::SpotifyApi;
use crate::zeroconf::{self, Receiver as ZeroConfReceiver, ZeroConfCredentials};

const SETTING_ENGINE_MODE: &str = "spotify_hybrid_mode";
const SETTING_SOLOIST_PATH: &str = "spotify_soloist_path";
const SETTING_LIBRESPOT_PATH: &str = "spotify_librespot_path";
const SETTING_DEVICE_NAME: &str = "spotify_device_name";
const SETTING_API_KEY: &str = "spotify_soloist_api_key";
const SETTING_BITRATE: &str = "spotify_bitrate_kbps";
const SETTING_NORMALISATION: &str = "spotify_normalisation";
const SETTING_GAPLESS: &str = "spotify_gapless";

pub type StatusEmitter = Arc<dyn Fn(SpotifyHybridStatus) + Send + Sync>;

pub struct SpotifyStack {
    store: Arc<dyn SettingsStore>,
    http: reqwest::Client,
    data_dir: PathBuf,
    auth: Arc<SpotifyAuth>,
    api: Arc<SpotifyApi>,
    librespot: Mutex<Option<Arc<LibrespotEngine>>>,
    soloist: Arc<SoloistEngine>,
    status: Arc<RwLock<SpotifyHybridStatus>>,
    zeroconf_receivers: RwLock<Vec<ZeroConfReceiver>>,
    emit_status: StatusEmitter,
}

impl SpotifyStack {
    pub fn new(
        store: Arc<dyn SettingsStore>,
        http: reqwest::Client,
        data_dir: PathBuf,
        emit_status: StatusEmitter,
    ) -> Self {
        let librespot_dir = data_dir.join("librespot");
        let _ = std::fs::create_dir_all(&librespot_dir);
        let auth = Arc::new(SpotifyAuth::new(Arc::clone(&store), http.clone(), librespot_dir));
        let api = Arc::new(SpotifyApi::new(Arc::clone(&auth), http.clone()));
        let soloist = Arc::new(SoloistEngine::new());
        let stack = Self {
            store,
            http,
            data_dir,
            auth,
            api,
            librespot: Mutex::new(None),
            soloist,
            status: Arc::new(RwLock::new(SpotifyHybridStatus::default())),
            zeroconf_receivers: RwLock::new(Vec::new()),
            emit_status,
        };
        stack
    }

    fn soloist_builds_dir(&self) -> PathBuf {
        self.data_dir.join("soloist_builds")
    }

    fn soloist_data_dir(&self) -> PathBuf {
        self.data_dir.join("soloist_data")
    }

    fn detect_soloist_binary(&self, cfg: &SpotifyHybridConfig) -> Option<PathBuf> {
        if let Some(ref custom) = cfg.soloist_path {
            let p = PathBuf::from(custom.trim());
            if p.is_file() {
                return Some(p);
            }
        }
        if let Some(b) = load_installed_build(&self.soloist_builds_dir()) {
            return Some(b.binary_path(&self.soloist_builds_dir()));
        }
        None
    }

    pub fn get_config(&self) -> SpotifyHybridConfig {
        SpotifyHybridConfig {
            mode: self
                .store
                .get(SETTING_ENGINE_MODE)
                .map(|s| SpotifyEngineMode::from_str(&s))
                .unwrap_or(SpotifyEngineMode::Hybrid),
            device_name: self
                .store
                .get(SETTING_DEVICE_NAME)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "Nocturne PC".to_string()),
            soloist_path: self.store.get(SETTING_SOLOIST_PATH).filter(|s| !s.trim().is_empty()),
            librespot_path: self.store.get(SETTING_LIBRESPOT_PATH).filter(|s| !s.trim().is_empty()),
            soloist_api_key: self.store.get(SETTING_API_KEY).unwrap_or_default(),
            bitrate_kbps: self
                .store
                .get(SETTING_BITRATE)
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(320),
            normalisation: self
                .store
                .get(SETTING_NORMALISATION)
                .map(|s| s != "false")
                .unwrap_or(true),
            gapless: self.store.get(SETTING_GAPLESS).map(|s| s != "false").unwrap_or(true),
        }
    }

    pub async fn save_config(&self, cfg: SpotifyHybridConfig) -> SpotifyHybridStatus {
        self.store.set(SETTING_ENGINE_MODE, cfg.mode.as_str());
        let name =
            if cfg.device_name.trim().is_empty() { "Nocturne PC" } else { cfg.device_name.trim() };
        self.store.set(SETTING_DEVICE_NAME, name);
        match cfg.soloist_path.as_deref().map(str::trim) {
            Some(p) if !p.is_empty() => self.store.set(SETTING_SOLOIST_PATH, p),
            _ => self.store.delete(SETTING_SOLOIST_PATH),
        }
        match cfg.librespot_path.as_deref().map(str::trim) {
            Some(p) if !p.is_empty() => self.store.set(SETTING_LIBRESPOT_PATH, p),
            _ => self.store.delete(SETTING_LIBRESPOT_PATH),
        }
        if cfg.soloist_api_key.trim().is_empty() {
            self.store.delete(SETTING_API_KEY);
        } else {
            self.store.set(SETTING_API_KEY, cfg.soloist_api_key.trim());
        }
        self.store.set(SETTING_BITRATE, &cfg.bitrate_kbps.to_string());
        self.store.set(SETTING_NORMALISATION, if cfg.normalisation { "true" } else { "false" });
        self.store.set(SETTING_GAPLESS, if cfg.gapless { "true" } else { "false" });
        self.refresh_detection().await
    }

    pub async fn status(&self) -> SpotifyHybridStatus {
        self.status.read().await.clone()
    }

    pub async fn refresh_detection(&self) -> SpotifyHybridStatus {
        let cfg = self.get_config();
        let soloist_bin = self.detect_soloist_binary(&cfg);
        let installed = load_installed_build(&self.soloist_builds_dir());
        let soloist_paired = self.soloist_data_dir().join("credentials.json").exists()
            || !cfg.soloist_api_key.trim().is_empty();
        let librespot_paired = self.auth.has_playback_credentials();

        let mut st = self.status.write().await;
        st.soloist_detected = soloist_bin.map(|p| p.display().to_string());
        st.librespot_detected = Some(format!("Embedded librespot 0.8 ({} kbps)", cfg.bitrate_kbps));
        st.soloist_key_configured = !cfg.soloist_api_key.trim().is_empty();
        st.soloist_paired = soloist_paired;
        st.librespot_paired = librespot_paired;
        if let Some(ref b) = installed {
            st.expired_binary = b.expired();
            st.soloist_days_left = Some(b.days_left());
        } else {
            st.expired_binary = false;
            st.soloist_days_left = None;
        }
        let snapshot = st.clone();
        drop(st);
        (self.emit_status)(snapshot.clone());
        snapshot
    }

    /// Starts the best available Spotify playback engine according to `SpotifyEngineMode`.
    pub async fn start(&self) -> Result<SpotifyHybridStatus, String> {
        let cfg = self.get_config();
        let _ = self.refresh_detection().await;

        let try_soloist =
            matches!(cfg.mode, SpotifyEngineMode::Hybrid | SpotifyEngineMode::SoloistOnly);
        if try_soloist {
            if let Some(bin) = self.detect_soloist_binary(&cfg) {
                if !cfg.soloist_api_key.trim().is_empty()
                    || self.soloist_data_dir().join("credentials.json").exists()
                {
                    match self.start_soloist(&bin, &cfg).await {
                        Ok(st) => return Ok(st),
                        Err(e) => {
                            if cfg.mode == SpotifyEngineMode::SoloistOnly {
                                return Err(e);
                            }
                            tracing::warn!(error = %e, "Soloist start failed, falling back to embedded librespot");
                        }
                    }
                } else if cfg.mode == SpotifyEngineMode::SoloistOnly {
                    return Err("Soloist requires a Soloist API key or pairing first.".to_string());
                }
            } else if cfg.mode == SpotifyEngineMode::SoloistOnly {
                return Err(
                    "Soloist binary not installed. Click Download Soloist in Settings → Spotify."
                        .to_string(),
                );
            }
        }

        // Embedded in-process librespot 0.8 + Spirc (Spotifast engine).
        self.start_librespot(None, &cfg).await
    }

    fn soloist_device_name(cfg: &SpotifyHybridConfig) -> String {
        let base = cfg.device_name.trim();
        let base = if base.is_empty() { "Nocturne PC" } else { base };
        if base.to_ascii_lowercase().contains("(soloist)") {
            base.to_string()
        } else {
            format!("{base} (Soloist)")
        }
    }

    async fn start_soloist(
        &self,
        binary: &PathBuf,
        cfg: &SpotifyHybridConfig,
    ) -> Result<SpotifyHybridStatus, String> {
        self.stop_librespot().await;
        let status_arc = Arc::clone(&self.status);
        let emitter = Arc::clone(&self.emit_status);
        let soloist_name = Self::soloist_device_name(cfg);
        let port = self
            .soloist
            .start(
                binary,
                &self.soloist_data_dir(),
                &soloist_name,
                &cfg.soloist_api_key,
                Arc::new(move |ss| {
                    if let Ok(mut st) = status_arc.try_write() {
                        st.running = ss.running;
                        st.active_backend =
                            if ss.running { "soloist" } else { "stopped" }.to_string();
                        st.quality_tier =
                            if ss.running { "Lossless (up to 24-bit/44.1 kHz)" } else { "Offline" }
                                .to_string();
                        st.ws_connected = ss.ws_connected;
                        st.ws_port = ss.ws_port;
                        st.volume = ss.volume;
                        st.shuffle = ss.shuffle;
                        st.track = ss.track;
                        st.last_error = ss.last_error;
                        emitter(st.clone());
                    }
                }),
            )
            .await?;

        let mut st = self.status.write().await;
        st.running = true;
        st.active_backend = "soloist".to_string();
        st.quality_tier = "Lossless (up to 24-bit/44.1 kHz)".to_string();
        st.ws_port = Some(port);
        st.last_error = None;
        let snap = st.clone();
        drop(st);
        (self.emit_status)(snap.clone());
        Ok(snap)
    }

    async fn start_librespot(
        &self,
        credentials: Option<librespot_core::authentication::Credentials>,
        cfg: &SpotifyHybridConfig,
    ) -> Result<SpotifyHybridStatus, String> {
        self.soloist.stop().await;
        self.stop_librespot().await;

        let engine_cfg = EngineConfig {
            device_name: cfg.device_name.clone(),
            bitrate_kbps: cfg.bitrate_kbps,
            normalisation: cfg.normalisation,
            autoplay: true,
            gapless: cfg.gapless,
            initial_volume: ((80u32 * u16::MAX as u32) / 100) as u16,
            cache_dir: self.auth.cache_dir().to_path_buf(),
        };
        let quality_label = engine_cfg.quality_label();
        let status_arc = Arc::clone(&self.status);
        let emitter = Arc::clone(&self.emit_status);
        let auth_ref = Arc::clone(&self.auth);

        let engine = LibrespotEngine::connect(
            &engine_cfg,
            credentials,
            Arc::new(move |ls| {
                if !ls.username.is_empty() {
                    auth_ref.set_profile_username(&ls.username);
                }
                if let Ok(mut st) = status_arc.try_write() {
                    st.running = ls.connected;
                    st.active_backend =
                        if ls.connected { "librespot" } else { "stopped" }.to_string();
                    st.quality_tier =
                        if ls.connected { quality_label.clone() } else { "Offline".to_string() };
                    st.librespot_paired = true;
                    st.volume = ((ls.volume as u32 * 100) / u16::MAX as u32).min(100) as u8;
                    st.shuffle = ls.shuffle;
                    st.track = ls.track;
                    emitter(st.clone());
                }
            }),
        )
        .await
        .map_err(|e| format!("{e:#}"))?;

        *self.librespot.lock().await = Some(Arc::new(engine));

        let mut st = self.status.write().await;
        st.running = true;
        st.active_backend = "librespot".to_string();
        st.quality_tier = engine_cfg.quality_label();
        st.librespot_paired = true;
        st.last_error = None;
        let snap = st.clone();
        drop(st);
        (self.emit_status)(snap.clone());
        Ok(snap)
    }

    async fn stop_librespot(&self) {
        if let Some(eng) = self.librespot.lock().await.take() {
            eng.shutdown();
        }
    }

    pub async fn stop(&self) {
        self.soloist.stop().await;
        self.stop_librespot().await;
        let mut st = self.status.write().await;
        st.running = false;
        st.active_backend = "stopped".to_string();
        st.quality_tier = "Offline".to_string();
        st.ws_connected = false;
        st.ws_port = None;
        st.track = None;
        let snap = st.clone();
        drop(st);
        (self.emit_status)(snap);
    }

    /// 1-click Spotifast Playback PKCE login + immediate embedded librespot engine boot.
    pub async fn login_librespot(
        &self,
        open_browser: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<SpotifyHybridStatus, String> {
        let creds = self.auth.start_playback_pkce_login(open_browser).await?;
        let cfg = self.get_config();
        self.start_librespot(Some(creds), &cfg).await
    }

    pub async fn download_soloist(&self) -> Result<SpotifyHybridStatus, String> {
        let _ = std::fs::create_dir_all(self.soloist_builds_dir());
        download_official_soloist(&self.http, &self.soloist_builds_dir()).await?;
        Ok(self.refresh_detection().await)
    }

    pub async fn pair_soloist(&self) -> Result<String, String> {
        let cfg = self.get_config();
        let bin = self.detect_soloist_binary(&cfg).ok_or_else(|| {
            "Soloist binary not installed yet. Click Download Soloist first.".to_string()
        })?;
        self.start_soloist(&bin, &cfg).await?;
        let soloist_name = Self::soloist_device_name(&cfg);
        Ok(format!("Soloist started as \"{soloist_name}\". Select it in Spotify Connect to pair."))
    }

    pub async fn send_command(&self, payload: Value) -> Result<(), String> {
        let cmd = payload.get("command").and_then(Value::as_str).unwrap_or_default();

        if self.soloist.state().ws_connected {
            return self.soloist.send_command(payload).await;
        }

        if let Some(eng) = self.librespot.lock().await.clone() {
            return match cmd {
                "play" => if let Some(uri) = payload.get("uri").and_then(Value::as_str) {
                    eng.load_uris(vec![uri.to_string()], 0, true)
                } else {
                    eng.play()
                }
                .map_err(|e| e.to_string()),
                "resume" => eng.play().map_err(|e| e.to_string()),
                "pause" => eng.pause().map_err(|e| e.to_string()),
                "toggle" => eng.play_pause().map_err(|e| e.to_string()),
                "next" => eng.next().map_err(|e| e.to_string()),
                "previous" | "prev" => eng.prev().map_err(|e| e.to_string()),
                "seek" => {
                    let ms = payload.get("position_ms").and_then(Value::as_u64).unwrap_or(0) as u32;
                    eng.seek(ms).map_err(|e| e.to_string())
                }
                "volume" => {
                    let pct =
                        payload.get("volume").and_then(Value::as_u64).unwrap_or(80).min(100) as u8;
                    eng.set_volume_pct(pct).map_err(|e| e.to_string())
                }
                "shuffle" => {
                    let on = payload
                        .get("shuffle")
                        .or_else(|| payload.get("state"))
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    eng.set_shuffle(on).map_err(|e| e.to_string())
                }
                "repeat" => {
                    let mode = match payload.get("mode").and_then(Value::as_str) {
                        Some("track") | Some("one") => RepeatMode::Track,
                        Some("context") | Some("all") => RepeatMode::Context,
                        _ => RepeatMode::Off,
                    };
                    eng.set_repeat(mode).map_err(|e| e.to_string())
                }
                _ => Err(format!("Unsupported Spotify command: {cmd}")),
            };
        }

        Err("No local Spotify engine running".to_string())
    }

    /// Plays one or more Spotify track URIs with automatic backend priority:
    /// 1. Embedded librespot Spirc (instant, zero Web API 404s)
    /// 2. Soloist WS / Connect device
    /// 3. External active Spotify Connect device via Web API
    pub async fn play_uris(&self, uris: &[String], start_index: usize) -> Result<String, String> {
        let st = self.status().await;

        // 1. If Soloist is active, prefer Web API targeting Soloist or direct WS command.
        if st.active_backend == "soloist" && st.running {
            let cfg = self.get_config();
            let soloist_name = Self::soloist_device_name(&cfg);
            if let Ok(devices) = self.api.connect_devices().await {
                if let Some(dev) = devices.iter().find(|d| {
                    d.name.eq_ignore_ascii_case(&soloist_name)
                        || d.name.eq_ignore_ascii_case(&cfg.device_name)
                }) {
                    let slice = if start_index < uris.len() { &uris[start_index..] } else { uris };
                    if self.api.web_play_uris(slice, Some(&dev.id)).await.is_ok() {
                        return Ok(st.quality_tier);
                    }
                }
            }
            if st.ws_connected {
                if let Some(uri) = uris.get(start_index).or_else(|| uris.first()) {
                    if self
                        .soloist
                        .send_command(json!({ "command": "play", "uri": uri }))
                        .await
                        .is_ok()
                    {
                        return Ok(st.quality_tier);
                    }
                }
            }
        }

        // 2. Embedded in-process librespot 0.8 + Spirc (direct, instant playback).
        if let Some(eng) = self.librespot.lock().await.clone() {
            if eng.load_uris(uris.to_vec(), start_index, true).is_ok() {
                return Ok(st.quality_tier);
            }
        }

        // 3. External Spotify Connect device via Web API.
        let slice = if start_index < uris.len() { &uris[start_index..] } else { uris };
        self.api.web_play_uris(slice, None).await.map_err(|_| {
            "No active Spotify device found. Sign in under Settings → Spotify (1-click Playback Sign-In) or open Spotify Connect.".to_string()
        })?;
        Ok("Spotify Connect".to_string())
    }

    pub async fn pause(&self) -> Result<(), String> {
        if self.soloist.state().ws_connected {
            let _ = self.soloist.send_command(json!({ "command": "pause" })).await;
            return Ok(());
        }
        if let Some(eng) = self.librespot.lock().await.clone() {
            return eng.pause().map_err(|e| e.to_string());
        }
        self.api.web_pause().await
    }

    pub async fn resume(&self) -> Result<(), String> {
        if self.soloist.state().ws_connected {
            let _ = self.soloist.send_command(json!({ "command": "resume" })).await;
            return Ok(());
        }
        if let Some(eng) = self.librespot.lock().await.clone() {
            return eng.play().map_err(|e| e.to_string());
        }
        self.api.web_resume().await
    }

    pub async fn next(&self) -> Result<(), String> {
        if self.soloist.state().ws_connected {
            let _ = self.soloist.send_command(json!({ "command": "next" })).await;
            return Ok(());
        }
        if let Some(eng) = self.librespot.lock().await.clone() {
            return eng.next().map_err(|e| e.to_string());
        }
        self.api.web_next().await
    }

    pub async fn previous(&self) -> Result<(), String> {
        if self.soloist.state().ws_connected {
            let _ = self.soloist.send_command(json!({ "command": "previous" })).await;
            return Ok(());
        }
        if let Some(eng) = self.librespot.lock().await.clone() {
            return eng.prev().map_err(|e| e.to_string());
        }
        self.api.web_previous().await
    }

    pub async fn seek(&self, position_ms: u64) -> Result<(), String> {
        if self.soloist.state().ws_connected {
            let _ = self
                .soloist
                .send_command(json!({ "command": "seek", "position_ms": position_ms }))
                .await;
            return Ok(());
        }
        if let Some(eng) = self.librespot.lock().await.clone() {
            return eng.seek(position_ms as u32).map_err(|e| e.to_string());
        }
        self.api.web_seek(position_ms).await
    }

    pub async fn set_volume(&self, pct: u8) -> Result<(), String> {
        if self.soloist.state().ws_connected {
            let _ = self
                .soloist
                .send_command(json!({ "command": "volume", "volume": pct.min(100) }))
                .await;
            return Ok(());
        }
        if let Some(eng) = self.librespot.lock().await.clone() {
            return eng.set_volume_pct(pct).map_err(|e| e.to_string());
        }
        self.api.web_volume(pct).await
    }

    // --- Auth & Connect -------------------------------------------------------------------------

    pub fn auth_status(&self) -> SpotifyAuthStatus {
        self.auth.auth_status()
    }

    pub fn save_credentials(&self, client_id: &str, sp_dc: Option<&str>) {
        self.auth.save_credentials(client_id, sp_dc);
    }

    pub async fn start_pkce_login(
        &self,
        open_browser: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<SpotifyAuthStatus, String> {
        self.auth.start_web_pkce_login(open_browser).await
    }

    pub async fn logout(&self) -> SpotifyAuthStatus {
        self.stop().await;
        self.auth.logout();
        let _ = self.refresh_detection().await;
        self.auth.auth_status()
    }

    pub async fn valid_access_token(&self) -> Result<String, String> {
        self.auth.valid_web_access_token().await
    }

    pub async fn connect_devices(&self) -> Result<Vec<SpotifyConnectDevice>, String> {
        let mut devices = self.api.connect_devices().await.unwrap_or_default();
        // Ensure our embedded librespot device is always visible even before Web API lists it.
        if let Some(eng) = self.librespot.lock().await.clone() {
            let cfg = self.get_config();
            let id = eng.device_id().to_string();
            if !devices.iter().any(|d| d.id == id || d.name.eq_ignore_ascii_case(&cfg.device_name))
            {
                let ls = eng.state();
                devices.insert(
                    0,
                    SpotifyConnectDevice {
                        id,
                        name: cfg.device_name,
                        device_type: "Computer".to_string(),
                        is_active: ls.active,
                        volume_percent: Some(
                            ((ls.volume as u32 * 100) / u16::MAX as u32).min(100) as u8
                        ),
                    },
                );
            }
        }
        // Discover sleeping LAN Spotify Connect receivers via mDNS `_spotify-connect._tcp.local.`.
        let lan =
            zeroconf::discover_and_resolve(&self.http, std::time::Duration::from_millis(1200))
                .await;
        for r in &lan {
            let Some(ref id) = r.device_id else { continue };
            if !devices.iter().any(|d| d.id == *id || d.name.eq_ignore_ascii_case(&r.name)) {
                devices.push(SpotifyConnectDevice {
                    id: id.clone(),
                    name: r.name.clone(),
                    device_type: r.device_type.clone(),
                    is_active: false,
                    volume_percent: None,
                });
            }
        }
        *self.zeroconf_receivers.write().await = lan;
        Ok(devices)
    }

    pub async fn transfer_playback(&self, device_id: &str, play: bool) -> Result<(), String> {
        if let Some(eng) = self.librespot.lock().await.clone() {
            if eng.device_id() == device_id {
                return eng.transfer_here().map_err(|e| e.to_string());
            }
        }
        // Wake sleeping LAN ZeroConf receiver via Diffie-Hellman `addUser` before transferring.
        let receiver = self
            .zeroconf_receivers
            .read()
            .await
            .iter()
            .find(|r| r.device_id.as_deref() == Some(device_id))
            .cloned();
        if let Some(rx) = receiver {
            let creds = self
                .librespot
                .lock()
                .await
                .as_ref()
                .and_then(|e| e.cached_credentials())
                .and_then(|c| ZeroConfCredentials::from_playback(&c).ok());
            if let Some(zc_creds) = creds {
                let our_name = self.get_config().device_name;
                if zeroconf::add_user(&self.http, &rx, &zc_creds, &our_name).await.is_ok() {
                    tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                }
            }
        }
        self.api.transfer_playback(device_id, play).await
    }

    pub async fn web_current_playback(&self) -> Result<Option<SpotifyRemotePlayback>, String> {
        self.api.web_current_playback().await
    }

    // --- Catalog reads (Web API + automatic librespot session_reads fallback) -------------------

    async fn live_session(&self) -> Option<librespot_core::Session> {
        self.librespot.lock().await.as_ref().map(|e| e.session().clone())
    }

    pub async fn home(&self) -> Result<HomePage, String> {
        if let Ok(page) = self.api.home().await {
            if !page.sections.is_empty() {
                return Ok(page);
            }
        }
        if let Some(sess) = self.live_session().await {
            if let Ok(pls) = session_reads::rootlist_playlists(&sess).await {
                if !pls.is_empty() {
                    return Ok(HomePage {
                        chips: Vec::new(),
                        sections: vec![Section {
                            title: "Your Spotify Playlists".to_string(),
                            kind: None,
                            items: pls,
                            more_browse_id: None,
                            more_params: None,
                        }],
                        continuation: None,
                    });
                }
            }
        }
        Ok(HomePage { chips: Vec::new(), sections: Vec::new(), continuation: None })
    }

    pub async fn search_songs(&self, query: &str) -> Result<Vec<SongItem>, String> {
        self.api.search_songs(query).await
    }

    pub async fn search_all(&self, query: &str) -> Result<SearchResults, String> {
        self.api.search_all(query).await
    }

    pub async fn search_cards(
        &self,
        query: &str,
        category: &str,
    ) -> Result<Vec<BrowseItem>, String> {
        self.api.search_cards(query, category).await
    }

    pub async fn library_playlists(&self) -> Result<Vec<BrowseItem>, String> {
        if let Ok(pls) = self.api.library_playlists().await {
            return Ok(pls);
        }
        if let Some(sess) = self.live_session().await {
            return session_reads::rootlist_playlists(&sess).await;
        }
        Err("Sign in to Spotify under Settings → Spotify to view playlists.".to_string())
    }

    pub async fn rootlist_folders(
        &self,
    ) -> Result<Vec<crate::models::SpotifyRootlistFolder>, String> {
        if let Some(sess) = self.live_session().await {
            return session_reads::rootlist_folders(&sess).await;
        }
        Ok(Vec::new())
    }

    pub async fn library_albums(&self) -> Result<Vec<BrowseItem>, String> {
        self.api.library_albums().await
    }

    pub async fn library_artists(&self) -> Result<Vec<BrowseItem>, String> {
        self.api.library_artists().await
    }

    pub async fn playlist(&self, id: &str) -> Result<PlaylistPage, String> {
        if let Ok(page) = self.api.playlist(id).await {
            return Ok(page);
        }
        if let Some(sess) = self.live_session().await {
            let raw = id
                .strip_prefix(SP_PLAYLIST_PREFIX)
                .or_else(|| id.strip_prefix("spotify:playlist:"))
                .unwrap_or(id);
            return session_reads::playlist_page(&sess, raw).await;
        }
        self.api.playlist(id).await
    }

    pub async fn playlist_more(&self, token: &str) -> Result<PlaylistContinuation, String> {
        self.api.playlist_more(token).await
    }

    pub async fn album(&self, id: &str) -> Result<AlbumPage, String> {
        if let Ok(page) = self.api.album(id).await {
            return Ok(page);
        }
        if let Some(sess) = self.live_session().await {
            let raw = id
                .strip_prefix(SP_ALBUM_PREFIX)
                .or_else(|| id.strip_prefix("spotify:album:"))
                .unwrap_or(id);
            return session_reads::album_page(&sess, raw).await;
        }
        self.api.album(id).await
    }

    pub async fn artist(&self, id: &str) -> Result<ArtistPage, String> {
        if let Ok(page) = self.api.artist(id).await {
            return Ok(page);
        }
        if let Some(sess) = self.live_session().await {
            let raw = id
                .strip_prefix(SP_ARTIST_PREFIX)
                .or_else(|| id.strip_prefix("spotify:artist:"))
                .unwrap_or(id);
            return session_reads::artist_page(&sess, raw).await;
        }
        self.api.artist(id).await
    }
}
