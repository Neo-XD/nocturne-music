//! Embedded Spotify stack for Nocturne desktop, ported from `crmne/spotifast` (MIT).

pub mod auth;
pub mod manager;
pub mod models;
pub mod player;
pub mod session_reads;
pub mod soloist;
pub mod web;
pub mod zeroconf;

use std::sync::atomic::{AtomicBool, Ordering};

pub use manager::{SpotifyStack, StatusEmitter};
pub use models::{
    is_spotify_id, spotify_track_uri, RepeatMode, SettingsStore, SpotifyAuthStatus,
    SpotifyConnectDevice, SpotifyEngineMode, SpotifyHybridConfig, SpotifyHybridStatus,
    SpotifyRemotePlayback, SpotifyRootlistFolder, SpotifyTrackState, SP_ALBUM_PREFIX,
    SP_ARTIST_PREFIX, SP_CONT_PREFIX, SP_LIKED_ID, SP_PLAYLIST_PREFIX, SP_TRACK_PREFIX,
};

static SPOTIFY_MODE_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn is_active() -> bool {
    SPOTIFY_MODE_ACTIVE.load(Ordering::Relaxed)
}

pub fn set_mode_active(active: bool) {
    SPOTIFY_MODE_ACTIVE.store(active, Ordering::Relaxed);
}
