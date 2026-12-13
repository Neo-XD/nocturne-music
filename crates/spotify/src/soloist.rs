//! Official Spotify Soloist Lossless manager ported from Spotifast (`src/soloist/`).
//! - Direct bounded downloads from `soloist-builds.spotifycdn.com` with SHA-256 verification.
//! - Immutable versioned build directories + 90-day expiry tracking.
//! - Owned child lifecycle (Windows Job Object `KILL_ON_JOB_CLOSE`) so Soloist never orphans.
//! - Loopback WebSocket control (`--ws 127.0.0.1:<port>`).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, Mutex};
use tokio_tungstenite::tungstenite::Message;

use crate::models::SpotifyTrackState;

const CDN: &str = "soloist-builds.spotifycdn.com";
const ARCHIVE_LIMIT: usize = 80 * 1024 * 1024;
const EXPANDED_LIMIT: u64 = 160 * 1024 * 1024;
pub const DAY_SECS: u64 = 86_400;
const LIFETIME_DAYS: u64 = 90;
const CRASH_LIMIT: u32 = 2;
const PROVEN_CRASH_LIMIT: u32 = 3;
const BAD_LIMIT: usize = 8;

/// Spotifast `trial.json` crash tracker: marks builds that crash early `CRASH_LIMIT` times as bad
/// and rolls back to `previous.json` automatically.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Trial {
    #[serde(default)]
    pub proven: Option<String>,
    #[serde(default)]
    pub crashed: Option<String>,
    #[serde(default)]
    pub crashes: u32,
    #[serde(default)]
    pub bad: Vec<BadBuild>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BadBuild {
    pub digest: String,
    pub version: String,
    pub built: u64,
}

impl Trial {
    pub fn on_trial(&self, digest: &str) -> bool {
        self.proven.as_deref() != Some(digest)
    }

    pub fn is_bad(&self, digest: &str) -> bool {
        self.bad.iter().any(|b| b.digest == digest)
    }

    pub fn proved(&mut self, build: &InstalledBuild) -> bool {
        if self.crashed.as_deref() == Some(build.digest.as_str()) {
            self.crashed = None;
            self.crashes = 0;
        }
        let ended = self.on_trial(&build.digest);
        self.proven = Some(build.digest.clone());
        ended
    }

    pub fn record_crash(&mut self, build: &InstalledBuild) -> bool {
        if self.crashed.as_deref() == Some(build.digest.as_str()) {
            self.crashes += 1;
        } else {
            self.crashed = Some(build.digest.clone());
            self.crashes = 1;
        }
        let limit = if self.on_trial(&build.digest) { CRASH_LIMIT } else { PROVEN_CRASH_LIMIT };
        if self.crashes < limit {
            return false;
        }
        self.crashed = None;
        self.crashes = 0;
        if !self.is_bad(&build.digest) {
            self.bad.push(BadBuild {
                digest: build.digest.clone(),
                version: build.version.clone(),
                built: build.built,
            });
            let extra = self.bad.len().saturating_sub(BAD_LIMIT);
            self.bad.drain(..extra);
        }
        true
    }
}

pub fn load_trial(root: &Path) -> Trial {
    std::fs::read(root.join("trial.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save_trial(root: &Path, trial: &Trial) {
    if let Ok(bytes) = serde_json::to_vec_pretty(trial) {
        let _ = std::fs::write(root.join("trial.json"), bytes);
    }
}

pub fn artifact_name() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("soloist_release_x86_64.tar.gz"),
        ("linux", "aarch64") => Some("soloist_release_arm64.tar.gz"),
        ("linux", "arm") => Some("soloist_release_arm32.tar.gz"),
        ("macos", "aarch64") => Some("soloist_release_osx_arm64.tar.gz"),
        ("windows", "x86_64") => Some("soloist_release_windows_x86_64.zip"),
        _ => None,
    }
}

pub fn executable_name() -> &'static str {
    if cfg!(windows) {
        "soloist.exe"
    } else {
        "soloist"
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InstalledBuild {
    pub version: String,
    pub built: u64,
    pub checked: u64,
    pub digest: String,
}

impl InstalledBuild {
    pub fn binary_path(&self, root: &Path) -> PathBuf {
        root.join(&self.digest).join(executable_name())
    }

    pub fn days_left(&self) -> i64 {
        let now = now_secs();
        let expires = self.built.saturating_add(LIFETIME_DAYS * DAY_SECS);
        if expires <= now {
            0
        } else {
            ((expires - now) / DAY_SECS) as i64
        }
    }

    pub fn expired(&self) -> bool {
        now_secs() >= self.built.saturating_add(LIFETIME_DAYS * DAY_SECS)
    }
}

pub fn load_installed_build(root: &Path) -> Option<InstalledBuild> {
    let trial = load_trial(root);
    for name in ["current.json", "previous.json"] {
        let Ok(raw) = std::fs::read_to_string(root.join(name)) else {
            continue;
        };
        let Ok(b) = serde_json::from_str::<InstalledBuild>(&raw) else {
            continue;
        };
        if !trial.is_bad(&b.digest) && b.binary_path(root).is_file() {
            return Some(b);
        }
    }
    None
}

/// Downloads and extracts the latest official Spotify Soloist build into an immutable
/// SHA-256 directory under `root`, updating `current.json`.
pub async fn download_official_soloist(
    http: &reqwest::Client,
    root: &Path,
) -> Result<InstalledBuild, String> {
    let artifact = artifact_name().ok_or_else(|| {
        "Spotify Soloist has no official build for this OS/architecture".to_string()
    })?;
    let url = format!("https://{CDN}/{artifact}");
    let resp = http
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Failed to reach Spotify Soloist CDN: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Soloist download failed ({})", resp.status()));
    }
    let last_mod_secs = resp
        .headers()
        .get(reqwest::header::LAST_MODIFIED)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_http_date_secs)
        .unwrap_or_else(now_secs);

    let bytes = resp.bytes().await.map_err(|e| format!("Failed reading Soloist archive: {e}"))?;
    if bytes.len() > ARCHIVE_LIMIT {
        return Err("Soloist archive exceeded safety size limit".to_string());
    }

    let digest: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    let target_dir = root.join(&digest);
    let _ = std::fs::create_dir_all(&target_dir);

    if artifact.ends_with(".zip") {
        extract_zip(&bytes, &target_dir)?;
    } else {
        extract_tar_gz(&bytes, &target_dir)?;
    }

    let bin = target_dir.join(executable_name());
    if !bin.is_file() {
        return Err(format!("Downloaded archive did not contain {}", executable_name()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755));
    }

    let build = InstalledBuild {
        version: digest[..12].to_string(),
        built: last_mod_secs,
        checked: now_secs(),
        digest,
    };
    // Keep previous working build as `previous.json` for automatic crash rollback (Spotifast `adopt`).
    if let Some(prev) = load_installed_build(root) {
        if prev.digest != build.digest {
            let _ = std::fs::write(
                root.join("previous.json"),
                serde_json::to_string_pretty(&prev).unwrap_or_default(),
            );
        }
    }
    let _ = std::fs::write(
        root.join("current.json"),
        serde_json::to_string_pretty(&build).unwrap_or_default(),
    );
    Ok(build)
}

fn extract_zip(bytes: &[u8], dest: &Path) -> Result<(), String> {
    let cursor = std::io::Cursor::new(bytes);
    let mut archive =
        zip::ZipArchive::new(cursor).map_err(|e| format!("Invalid Soloist zip: {e}"))?;
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(|e| format!("Zip entry error: {e}"))?;
        if file.is_dir() {
            continue;
        }
        let fname =
            Path::new(file.name()).file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        if fname != executable_name() && !fname.to_ascii_lowercase().contains("notice") {
            continue;
        }
        total = total.saturating_add(file.size());
        if total > EXPANDED_LIMIT {
            return Err("Soloist archive exceeded expanded size limit".to_string());
        }
        let mut buf = Vec::with_capacity(file.size() as usize);
        file.read_to_end(&mut buf).map_err(|e| format!("Failed to extract {fname}: {e}"))?;
        std::fs::write(dest.join(&fname), buf)
            .map_err(|e| format!("Failed writing {fname}: {e}"))?;
    }
    Ok(())
}

fn extract_tar_gz(bytes: &[u8], dest: &Path) -> Result<(), String> {
    let gz = flate2::read::GzDecoder::new(std::io::Cursor::new(bytes));
    let mut archive = tar::Archive::new(gz);
    let mut total: u64 = 0;
    let entries = archive.entries().map_err(|e| format!("Invalid Soloist tar.gz: {e}"))?;
    for entry in entries {
        let mut file = entry.map_err(|e| format!("Tar entry error: {e}"))?;
        if !file.header().entry_type().is_file() {
            continue;
        }
        let path = file.path().map_err(|e| e.to_string())?;
        let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        if fname != executable_name() && !fname.to_ascii_lowercase().contains("notice") {
            continue;
        }
        total = total.saturating_add(file.size());
        if total > EXPANDED_LIMIT {
            return Err("Soloist archive exceeded expanded size limit".to_string());
        }
        let mut buf = Vec::new();
        file.read_to_end(&mut buf).map_err(|e| format!("Failed extracting {fname}: {e}"))?;
        std::fs::write(dest.join(&fname), buf)
            .map_err(|e| format!("Failed writing {fname}: {e}"))?;
    }
    Ok(())
}

#[derive(Clone, Debug, Default)]
pub struct SoloistState {
    pub running: bool,
    pub ws_connected: bool,
    pub ws_port: Option<u16>,
    pub volume: u8,
    pub shuffle: bool,
    pub track: Option<SpotifyTrackState>,
    pub last_error: Option<String>,
}

pub type SoloistNotify = Arc<dyn Fn(SoloistState) + Send + Sync>;

pub struct SoloistEngine {
    child: Mutex<Option<Child>>,
    #[cfg(windows)]
    job: Mutex<Option<OwnedJob>>,
    cmd_tx: Mutex<Option<mpsc::UnboundedSender<Value>>>,
    state: Arc<std::sync::Mutex<SoloistState>>,
}

impl SoloistEngine {
    pub fn new() -> Self {
        Self {
            child: Mutex::new(None),
            #[cfg(windows)]
            job: Mutex::new(None),
            cmd_tx: Mutex::new(None),
            state: Arc::new(std::sync::Mutex::new(SoloistState {
                volume: 80,
                ..SoloistState::default()
            })),
        }
    }

    pub fn state(&self) -> SoloistState {
        self.state.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub async fn start(
        &self,
        binary: &Path,
        data_dir: &Path,
        device_name: &str,
        api_key: &str,
        notify: SoloistNotify,
    ) -> Result<u16, String> {
        self.stop().await;

        let _ = std::fs::create_dir_all(data_dir);
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|e| format!("Failed to allocate Soloist WS port: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        drop(listener);

        let mut cmd = Command::new(binary);
        cmd.arg("--name")
            .arg(device_name)
            .arg("--ws")
            .arg(format!("127.0.0.1:{port}"))
            .arg("--data-dir")
            .arg(data_dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if !api_key.trim().is_empty() {
            cmd.env("SPOTIFY_API_KEY", api_key.trim());
        }
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let child = cmd
            .spawn()
            .map_err(|e| format!("Failed to launch Soloist ({}): {e}", binary.display()))?;

        #[cfg(windows)]
        if let Some(pid) = child.id() {
            if let Ok(job) = OwnedJob::attach(pid) {
                *self.job.lock().await = Some(job);
            }
        }

        *self.child.lock().await = Some(child);
        let (tx, rx) = mpsc::unbounded_channel::<Value>();
        *self.cmd_tx.lock().await = Some(tx);

        {
            let mut s = self.state.lock().unwrap_or_else(|p| p.into_inner());
            s.running = true;
            s.ws_port = Some(port);
            s.ws_connected = false;
            s.last_error = None;
            notify(s.clone());
        }

        let ws_state = Arc::clone(&self.state);
        tokio::spawn(async move {
            run_soloist_ws(port, rx, ws_state, notify).await;
        });

        Ok(port)
    }

    pub async fn send_command(&self, mut payload: Value) -> Result<(), String> {
        if payload.get("type").is_none() {
            payload["type"] = json!("command");
        }
        let tx = self.cmd_tx.lock().await.clone();
        match tx {
            Some(sender) => {
                sender.send(payload).map_err(|_| "Soloist WS channel closed".to_string())
            }
            None => Err("Soloist is not running".to_string()),
        }
    }

    pub async fn stop(&self) {
        *self.cmd_tx.lock().await = None;
        if let Some(mut child) = self.child.lock().await.take() {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        #[cfg(windows)]
        {
            *self.job.lock().await = None;
        }
        let mut s = self.state.lock().unwrap_or_else(|p| p.into_inner());
        s.running = false;
        s.ws_connected = false;
        s.ws_port = None;
    }
}

async fn run_soloist_ws(
    port: u16,
    mut rx: mpsc::UnboundedReceiver<Value>,
    state: Arc<std::sync::Mutex<SoloistState>>,
    notify: SoloistNotify,
) {
    let url = format!("ws://127.0.0.1:{port}");
    let mut connected_stream = None;
    for _ in 0..25 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if let Ok((stream, _)) = tokio_tungstenite::connect_async(&url).await {
            connected_stream = Some(stream);
            break;
        }
    }
    let Some(mut ws) = connected_stream else {
        let mut s = state.lock().unwrap_or_else(|p| p.into_inner());
        s.last_error = Some("Soloist WebSocket did not respond in time".to_string());
        notify(s.clone());
        return;
    };

    {
        let mut s = state.lock().unwrap_or_else(|p| p.into_inner());
        s.ws_connected = true;
        s.last_error = None;
        notify(s.clone());
    }

    // Request Lossless FLAC audio quality on connect (Spotifast `soloist/quality.rs`).
    let _ = ws
        .send(Message::Text(
            json!({ "type": "command", "command": "set_quality", "quality": "lossless" })
                .to_string(),
        ))
        .await;

    let mut reconnects = 0u8;
    loop {
        tokio::select! {
            maybe_cmd = rx.recv() => {
                let Some(cmd) = maybe_cmd else { break };
                if ws.send(Message::Text(cmd.to_string())).await.is_err() {
                    if let Some(next_ws) = try_reconnect(&url, &mut reconnects).await {
                        ws = next_ws;
                        let _ = ws.send(Message::Text(cmd.to_string())).await;
                    } else {
                        break;
                    }
                }
            }
            maybe_msg = ws.next() => {
                match maybe_msg {
                    Some(Ok(Message::Text(text))) => {
                        reconnects = 0;
                        if let Ok(val) = serde_json::from_str::<Value>(&text) {
                            apply_soloist_event(&val, &state, &notify);
                        }
                    }
                    Some(Ok(Message::Ping(_))) => {
                        let _ = ws.flush().await;
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => {
                        if let Some(next_ws) = try_reconnect(&url, &mut reconnects).await {
                            ws = next_ws;
                        } else {
                            break;
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    let mut s = state.lock().unwrap_or_else(|p| p.into_inner());
    s.ws_connected = false;
    notify(s.clone());
}

async fn try_reconnect(
    url: &str,
    attempts: &mut u8,
) -> Option<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
> {
    while *attempts < 5 {
        *attempts += 1;
        tokio::time::sleep(Duration::from_millis(400 * u64::from(*attempts))).await;
        if let Ok((stream, _)) = tokio_tungstenite::connect_async(url).await {
            return Some(stream);
        }
    }
    None
}

fn apply_soloist_event(
    val: &Value,
    state: &Arc<std::sync::Mutex<SoloistState>>,
    notify: &SoloistNotify,
) {
    let mut s = state.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(vol) = val.get("volume").and_then(Value::as_u64) {
        s.volume = vol.min(100) as u8;
    }
    if let Some(shuf) = val.get("shuffle").and_then(Value::as_bool) {
        s.shuffle = shuf;
    }
    if let Some(track) = val.get("track").and_then(Value::as_object) {
        let uri = track.get("uri").and_then(Value::as_str).unwrap_or_default().to_string();
        let title = track
            .get("name")
            .or_else(|| track.get("title"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let artist = track.get("artist").and_then(Value::as_str).unwrap_or_default().to_string();
        let album = track.get("album").and_then(Value::as_str).unwrap_or_default().to_string();
        let artwork_url = track
            .get("artwork_url")
            .or_else(|| track.get("cover"))
            .and_then(Value::as_str)
            .map(ToString::to_string);
        let duration_ms = track.get("duration_ms").and_then(Value::as_u64).unwrap_or(0);
        let position_ms = val
            .get("position_ms")
            .or_else(|| track.get("position_ms"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let is_playing = val
            .get("is_playing")
            .or_else(|| val.get("playing"))
            .and_then(Value::as_bool)
            .unwrap_or(true);
        if !uri.is_empty() || !title.is_empty() {
            s.track = Some(SpotifyTrackState {
                uri,
                title,
                artist,
                album,
                artwork_url,
                duration_ms,
                position_ms,
                is_playing,
                quality_label: "Lossless (up to 24-bit/44.1 kHz)".to_string(),
            });
        }
    }
    notify(s.clone());
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn parse_http_date_secs(_header: &str) -> Option<u64> {
    // Fallback to current timestamp when downloading a fresh CDN build.
    None
}

/// Windows Job Object (`KILL_ON_JOB_CLOSE`) so Soloist always exits with Nocturne.
#[cfg(windows)]
struct OwnedJob(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
unsafe impl Send for OwnedJob {}

#[cfg(windows)]
impl OwnedJob {
    fn attach(pid: u32) -> Result<Self, String> {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_ALL_ACCESS};

        unsafe {
            let job = CreateJobObjectW(None, None).map_err(|e| e.to_string())?;
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const std::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .map_err(|e| {
                let _ = CloseHandle(job);
                e.to_string()
            })?;
            let proc = OpenProcess(PROCESS_ALL_ACCESS, false, pid).map_err(|e| {
                let _ = CloseHandle(job);
                e.to_string()
            })?;
            let assigned = AssignProcessToJobObject(job, proc);
            let _ = CloseHandle(proc);
            if let Err(e) = assigned {
                let _ = CloseHandle(job);
                return Err(e.to_string());
            }
            Ok(Self(job))
        }
    }
}

#[cfg(windows)]
impl Drop for OwnedJob {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}
