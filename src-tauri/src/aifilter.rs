//! AI-generated music detection (AiSList + SoundProof via Limusic's `/v1/ai/*.bin` lists).
//! Tags matching artists even when "Hide AI-generated music" is off; only hides when opted in.

use std::path::Path;
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager};

use crate::state::AppState;

const SETTING_HIDE: &str = "ai_hide_enabled";
const SETTING_MARKED: &str = "ai_marked_artists";
const SETTING_ALLOWED: &str = "ai_allowed_artists";
const SETTING_CHECKED: &str = "ai_checked_at";
const REFRESH_SECS: i64 = 12 * 3600;
const BASE_URL: &str = "https://lyrics.limusic.app/v1/ai";
pub const CHANGED_EVENT: &str = "ai-filter-changed";

#[derive(Clone, Copy)]
enum ListKind {
    Channels = 1,
    Names = 2,
}

impl ListKind {
    fn file(self) -> &'static str {
        match self {
            ListKind::Channels => "channels.bin",
            ListKind::Names => "names.bin",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AiArtistEntry {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
}

#[derive(Debug, Default, Clone)]
struct AiFile {
    hide: Vec<u64>,
    mark: Vec<u64>,
}

impl AiFile {
    fn decode(kind: u8, b: &[u8]) -> Option<Self> {
        if b.len() < 24 || &b[..4] != b"LMAI" || b[4] != 1 || b[5] != kind {
            return None;
        }
        let u32_at = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        let (n_hide, n_mark) = (u32_at(16), u32_at(20));
        if b.len() != 24 + 8 * (n_hide + n_mark) {
            return None;
        }
        let mut keys = b[24..].chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap()));
        let mut take_sorted = |n: usize| {
            let mut v: Vec<u64> = keys.by_ref().take(n).collect();
            v.sort_unstable();
            v
        };
        Some(Self { hide: take_sorted(n_hide), mark: take_sorted(n_mark) })
    }

    fn contains_hide(&self, key: u64) -> bool {
        self.hide.binary_search(&key).is_ok()
    }

    fn contains_mark(&self, key: u64) -> bool {
        self.mark.binary_search(&key).is_ok()
    }
}

/// FNV-1a 64-bit hash matching Limusic's `/v1/ai/*.bin` format.
fn fnv64(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn norm_name(s: &str) -> String {
    s.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSnapshot {
    pub hide_enabled: bool,
    pub channel_hide_hashes: Vec<String>,
    pub channel_mark_hashes: Vec<String>,
    pub name_hide_hashes: Vec<String>,
    pub name_mark_hashes: Vec<String>,
    pub marked: Vec<AiArtistEntry>,
    pub allowed: Vec<AiArtistEntry>,
    pub loaded: bool,
}

#[derive(Default)]
struct Cache {
    channels: AiFile,
    names: AiFile,
    loaded: bool,
}

static CACHE: OnceLock<RwLock<Cache>> = OnceLock::new();

fn cache() -> &'static RwLock<Cache> {
    CACHE.get_or_init(|| RwLock::new(Cache::default()))
}

fn dir(state: &AppState) -> std::path::PathBuf {
    state
        .app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("nocturne"))
        .join("ai-filter")
}

fn read_entries(state: &AppState, key: &str) -> Vec<AiArtistEntry> {
    state.db.get_setting(key).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn write_entries(state: &AppState, key: &str, entries: &[AiArtistEntry]) {
    state.db.set_setting(key, &serde_json::to_string(entries).unwrap_or_else(|_| "[]".into()));
}

fn same_entry(a: &AiArtistEntry, b: &AiArtistEntry) -> bool {
    match (&a.id, &b.id) {
        (Some(x), Some(y)) => x == y,
        _ => norm_name(&a.name) == norm_name(&b.name),
    }
}

pub fn hide_enabled(state: &AppState) -> bool {
    state.db.get_setting(SETTING_HIDE).as_deref() == Some("true")
}

pub fn set_hide_enabled(state: &AppState, on: bool) {
    state.db.set_setting(SETTING_HIDE, if on { "true" } else { "false" });
    let _ = state.app.emit(CHANGED_EVENT, ());
}

pub fn set_override(state: &AppState, entry: AiArtistEntry, mode: &str) {
    let mut marked = read_entries(state, SETTING_MARKED);
    let mut allowed = read_entries(state, SETTING_ALLOWED);
    marked.retain(|e| !same_entry(e, &entry));
    allowed.retain(|e| !same_entry(e, &entry));
    match mode {
        "ai" => marked.push(entry),
        "human" => allowed.push(entry),
        _ => {}
    }
    write_entries(state, SETTING_MARKED, &marked);
    write_entries(state, SETTING_ALLOWED, &allowed);
    let _ = state.app.emit(CHANGED_EVENT, ());
}

fn load_from_disk(folder: &Path) {
    let ch = std::fs::read(folder.join(ListKind::Channels.file()))
        .ok()
        .and_then(|b| AiFile::decode(ListKind::Channels as u8, &b));
    let nm = std::fs::read(folder.join(ListKind::Names.file()))
        .ok()
        .and_then(|b| AiFile::decode(ListKind::Names as u8, &b));
    if let Ok(mut g) = cache().write() {
        if let Some(c) = ch {
            g.channels = c;
            g.loaded = true;
        }
        if let Some(n) = nm {
            g.names = n;
            g.loaded = true;
        }
    }
}

pub fn snapshot(state: &AppState) -> AiSnapshot {
    if let Ok(g) = cache().read() {
        if !g.loaded {
            drop(g);
            load_from_disk(&dir(state));
        }
    }
    let g = cache().read().ok();
    let (channels, names, loaded) = match g.as_deref() {
        Some(c) => (&c.channels, &c.names, c.loaded),
        None => {
            return AiSnapshot {
                hide_enabled: hide_enabled(state),
                channel_hide_hashes: vec![],
                channel_mark_hashes: vec![],
                name_hide_hashes: vec![],
                name_mark_hashes: vec![],
                marked: read_entries(state, SETTING_MARKED),
                allowed: read_entries(state, SETTING_ALLOWED),
                loaded: false,
            }
        }
    };
    let fmt = |v: &[u64]| v.iter().map(|h| format!("{h:016x}")).collect::<Vec<_>>();
    AiSnapshot {
        hide_enabled: hide_enabled(state),
        channel_hide_hashes: fmt(&channels.hide),
        channel_mark_hashes: fmt(&channels.mark),
        name_hide_hashes: fmt(&names.hide),
        name_mark_hashes: fmt(&names.mark),
        marked: read_entries(state, SETTING_MARKED),
        allowed: read_entries(state, SETTING_ALLOWED),
        loaded,
    }
}

pub fn classify(channel_id: Option<&str>, name: &str, state: &AppState) -> &'static str {
    let entry = AiArtistEntry { id: channel_id.map(str::to_owned), name: name.to_owned() };
    if read_entries(state, SETTING_ALLOWED).iter().any(|e| same_entry(e, &entry)) {
        return "clean";
    }
    if read_entries(state, SETTING_MARKED).iter().any(|e| same_entry(e, &entry)) {
        return "hide";
    }
    let Ok(g) = cache().read() else { return "clean" };
    if let Some(cid) = channel_id {
        let h = fnv64(cid);
        if g.channels.contains_hide(h) {
            return "hide";
        }
        if g.channels.contains_mark(h) {
            return "mark";
        }
    }
    let nn = norm_name(name);
    if !nn.is_empty() {
        let h = fnv64(&nn);
        if g.names.contains_hide(h) {
            return "hide";
        }
        if g.names.contains_mark(h) {
            return "mark";
        }
    }
    "clean"
}

pub async fn refresh(state: std::sync::Arc<AppState>, force: bool) -> bool {
    let folder = dir(&state);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let last =
        state.db.get_setting(SETTING_CHECKED).and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
    if !force && now - last < REFRESH_SECS && folder.join("channels.bin").is_file() {
        load_from_disk(&folder);
        return false;
    }
    let _ = std::fs::create_dir_all(&folder);
    let mut updated = false;
    for kind in [ListKind::Channels, ListKind::Names] {
        let url = format!("{BASE_URL}/{}", kind.file());
        let resp = crate::http::client()
            .get(url)
            .header("User-Agent", crate::lyrics::LRCLIB_UA)
            .timeout(Duration::from_secs(12))
            .send()
            .await;
        let Ok(resp) = resp else { continue };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(bytes) = resp.bytes().await else { continue };
        if AiFile::decode(kind as u8, &bytes).is_some() {
            let _ = std::fs::write(folder.join(kind.file()), &bytes);
            updated = true;
        }
    }
    state.db.set_setting(SETTING_CHECKED, &now.to_string());
    load_from_disk(&folder);
    if updated {
        let _ = state.app.emit(CHANGED_EVENT, ());
    }
    updated
}
