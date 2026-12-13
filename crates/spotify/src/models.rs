use innertube::SongItem;
use serde::{Deserialize, Serialize};

pub const SP_LIKED_ID: &str = "sp_liked";
pub const SP_TRACK_PREFIX: &str = "sp_track:";
pub const SP_PLAYLIST_PREFIX: &str = "sp_playlist:";
pub const SP_ALBUM_PREFIX: &str = "sp_album:";
pub const SP_ARTIST_PREFIX: &str = "sp_artist:";
pub const SP_CONT_PREFIX: &str = "sp_next:";

pub fn is_spotify_id(id: &str) -> bool {
    id == SP_LIKED_ID
        || id.starts_with(SP_TRACK_PREFIX)
        || id.starts_with(SP_PLAYLIST_PREFIX)
        || id.starts_with(SP_ALBUM_PREFIX)
        || id.starts_with(SP_ARTIST_PREFIX)
        || id.starts_with("spotify:")
}

pub fn spotify_track_uri(id: &str) -> Option<String> {
    if let Some(raw) = id.strip_prefix(SP_TRACK_PREFIX) {
        Some(format!("spotify:track:{raw}"))
    } else if id.starts_with("spotify:track:") {
        Some(id.to_string())
    } else {
        None
    }
}

pub fn format_duration_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins}:{secs:02}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpotifyEngineMode {
    Hybrid,
    SoloistOnly,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepeatMode {
    Off,
    Context,
    Track,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyHybridConfig {
    pub mode: SpotifyEngineMode,
    pub device_name: String,
    pub soloist_path: Option<String>,
    pub librespot_path: Option<String>,
    pub soloist_api_key: String,
    #[serde(default = "default_bitrate")]
    pub bitrate_kbps: u16,
    #[serde(default = "default_true")]
    pub normalisation: bool,
    #[serde(default = "default_true")]
    pub gapless: bool,
}

fn default_bitrate() -> u16 {
    320
}

fn default_true() -> bool {
    true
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
    pub active_backend: String,
    pub quality_tier: String,
    pub soloist_detected: Option<String>,
    pub librespot_detected: Option<String>,
    pub ws_connected: bool,
    pub ws_port: Option<u16>,
    pub expired_binary: bool,
    pub soloist_days_left: Option<i64>,
    pub soloist_key_configured: bool,
    pub soloist_paired: bool,
    pub librespot_paired: bool,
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
            librespot_detected: Some("Embedded librespot 0.8".to_string()),
            ws_connected: false,
            ws_port: None,
            expired_binary: false,
            soloist_days_left: None,
            soloist_key_configured: false,
            soloist_paired: false,
            librespot_paired: false,
            last_error: None,
            volume: 80,
            shuffle: false,
            track: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyAuthStatus {
    pub logged_in: bool,
    pub playback_logged_in: bool,
    pub client_id_configured: bool,
    pub sp_dc_configured: bool,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub user_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyConnectDevice {
    pub id: String,
    pub name: String,
    pub device_type: String,
    pub is_active: bool,
    pub volume_percent: Option<u8>,
}

/// Spotify playlist folder parsed from `rootlist` `start-group`/`end-group` markers (Spotifast `parse_rootlist`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyRootlistFolder {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub playlist_ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct SpotifyRemotePlayback {
    pub item: SongItem,
    pub is_playing: bool,
    pub progress_ms: u64,
    pub duration_ms: u64,
    pub device_name: Option<String>,
}

/// Key-value persistence bridge implemented by `nocturne-app`'s SQLite `Db`.
pub trait SettingsStore: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str);
    fn delete(&self, key: &str);
}
