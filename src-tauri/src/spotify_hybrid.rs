//! Tauri bridge to the Spotifast-derived `spotify` crate.

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager};

pub use spotify::{
    is_active, is_spotify_id, set_mode_active, spotify_track_uri, SettingsStore, SpotifyAuthStatus,
    SpotifyConnectDevice, SpotifyEngineMode, SpotifyHybridConfig, SpotifyHybridStatus,
    SpotifyRemotePlayback, SpotifyStack, SpotifyTrackState,
};

use crate::db::Db;

struct DbSettingsStore(Arc<Db>);

impl SettingsStore for DbSettingsStore {
    fn get(&self, key: &str) -> Option<String> {
        self.0.get_setting(key)
    }

    fn set(&self, key: &str, value: &str) {
        self.0.set_setting(key, value);
    }

    fn delete(&self, key: &str) {
        self.0.delete_setting(key);
    }
}

pub fn new_stack(app: AppHandle, db: Arc<Db>) -> Arc<SpotifyStack> {
    let data_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("nocturne"))
        .join("spotify");
    let _ = std::fs::create_dir_all(&data_dir);
    let emitter_app = app.clone();
    Arc::new(SpotifyStack::new(
        Arc::new(DbSettingsStore(db)),
        crate::http::client().clone(),
        data_dir,
        Arc::new(move |status| {
            let _ = emitter_app.emit("spotify-hybrid-state", &status);
        }),
    ))
}
