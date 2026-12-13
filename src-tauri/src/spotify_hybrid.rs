//! Tauri bridge to the Spotifast-derived `spotify` crate.

use std::sync::{Arc, Mutex};

use innertube::SongItem;
use tauri::{AppHandle, Emitter, Manager};

pub use spotify::{
    is_active, is_spotify_id, set_mode_active, spotify_track_uri, SettingsStore, SpotifyAuthStatus,
    SpotifyConnectDevice, SpotifyEngineMode, SpotifyHybridConfig, SpotifyHybridStatus,
    SpotifyRemotePlayback, SpotifyStack, SpotifyTrackState,
};

use crate::db::Db;
use crate::state::{AppState, MusicSource};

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

#[derive(Default)]
struct LastSynced {
    uri: String,
    is_playing: bool,
    position_ms: u64,
}

pub fn new_stack(app: AppHandle, app_state: Arc<AppState>) -> Arc<SpotifyStack> {
    let data_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("nocturne"))
        .join("spotify");
    let _ = std::fs::create_dir_all(&data_dir);
    let emitter_app = app.clone();
    let db = app_state.db.clone();
    let last = Arc::new(Mutex::new(LastSynced::default()));

    Arc::new(SpotifyStack::new(
        Arc::new(DbSettingsStore(db)),
        crate::http::client().clone(),
        data_dir,
        Arc::new(move |status| {
            let _ = emitter_app.emit("spotify-hybrid-state", &status);
            if app_state.music_source() != MusicSource::Spotify {
                return;
            }
            let Some(ref t) = status.track else { return };
            if t.uri.is_empty() && t.title.is_empty() {
                return;
            }
            let (track_changed, play_changed, pos_jumped) = {
                let mut prev = last.lock().unwrap_or_else(|p| p.into_inner());
                let tc = prev.uri != t.uri;
                let pc = prev.is_playing != t.is_playing;
                let pj = t.position_ms.abs_diff(prev.position_ms) > 1500;
                if tc {
                    prev.uri = t.uri.clone();
                    prev.is_playing = t.is_playing;
                    prev.position_ms = t.position_ms;
                } else {
                    if pc {
                        prev.is_playing = t.is_playing;
                    }
                    if pj {
                        prev.position_ms = t.position_ms;
                    }
                }
                (tc, pc, pj)
            };

            if track_changed {
                let raw_id = t.uri.strip_prefix("spotify:track:").unwrap_or(&t.uri);
                let item = SongItem {
                    video_id: format!("sp_track:{raw_id}"),
                    title: t.title.clone(),
                    artists: t.artist.clone(),
                    album: (!t.album.is_empty()).then(|| t.album.clone()),
                    duration: (t.duration_ms > 0)
                        .then(|| spotify::models::format_duration_ms(t.duration_ms)),
                    thumbnail: t.artwork_url.clone(),
                    ..SongItem::default()
                };
                let remote = SpotifyRemotePlayback {
                    item,
                    is_playing: t.is_playing,
                    progress_ms: t.position_ms,
                    duration_ms: t.duration_ms,
                    device_name: Some(status.active_backend.clone()),
                };
                let st = app_state.clone();
                tauri::async_runtime::spawn(async move {
                    st.sync_spotify_remote_playback(remote).await;
                });
            } else {
                if play_changed {
                    app_state.set_spotify_playing_state(t.is_playing);
                }
                if pos_jumped {
                    app_state.set_spotify_position(t.position_ms as f64 / 1000.0);
                }
            }
        }),
    ))
}
