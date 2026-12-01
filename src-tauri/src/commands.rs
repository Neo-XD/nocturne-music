//! Tauri commands — the ONLY API the UI calls. context/11 UI contract. No YouTube shapes leak
//! past here; the UI never sees a stream URL.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use base64::Engine;

use innertube::{
    AlbumPage, ArtistPage, BrowseItem, CommentItem, CommentRepliesResult, CommentsPage, HomePage,
    PlaylistContinuation, PlaylistPage, PlaylistSort, Rating, SearchResults, SongItem,
};
use tauri::{Emitter, Manager, State};

use crate::state::{AppState, ON_REPEAT_ID, ON_REPEAT_LIMIT, ON_REPEAT_WINDOW_SECS};

type St<'a> = State<'a, Arc<AppState>>;

#[tauri::command]
pub async fn search(state: St<'_>, query: String) -> Result<Vec<SongItem>, String> {
    let client = state.clients.get(innertube::METADATA_CLIENT).ok_or("metadata client missing")?;
    let result = state.it.search_songs(client, &query).await.map_err(|e| e.to_string())?;
    Ok(result.items)
}

#[tauri::command]
pub async fn search_videos(state: St<'_>, query: String) -> Result<Vec<SongItem>, String> {
    let client = metadata_client(&state)?;
    let result = state.it.search_videos(client, &query).await.map_err(|e| e.to_string())?;
    Ok(result.items)
}

/// Unfiltered search → categorized sections for the search page.
#[tauri::command]
pub async fn search_all(state: St<'_>, query: String) -> Result<SearchResults, String> {
    let client = metadata_client(&state)?;
    state.it.search_all(client, &query).await.map_err(|e| e.to_string())
}

/// Filtered "Show more" search for one category (albums / artists / playlists).
#[tauri::command]
pub async fn search_cards(
    state: St<'_>,
    query: String,
    category: String,
) -> Result<Vec<BrowseItem>, String> {
    let client = metadata_client(&state)?;
    state.it.search_cards(client, &query, &category).await.map_err(|e| e.to_string())
}

/// Play a track (from a search result). The UI passes the full item so we can seed the queue
/// with its metadata without another round-trip.
#[tauri::command]
pub async fn play(state: St<'_>, item: SongItem) -> Result<(), String> {
    let state = state.inner().clone();
    if state.spotify_connect.is_active() {
        let _ = spotify_play_pause_impl(&state, false).await;
    }
    state.play_song(item).await;
    Ok(())
}

#[tauri::command]
pub async fn play_index(state: St<'_>, index: usize) -> Result<(), String> {
    let state = state.inner().clone();
    if state.spotify_connect.is_active() {
        let _ = spotify_play_pause_impl(&state, false).await;
    }
    state.play_index(index).await;
    Ok(())
}

/// Remove an upcoming track from the queue (not the one playing). Guests are add-only — blocked
/// inside AppState.
#[tauri::command]
pub async fn remove_from_queue(state: St<'_>, index: usize) -> Result<(), String> {
    state.inner().clone().remove_from_queue(index).await;
    Ok(())
}

/// "Play next" from a ⋯ menu: one track or a whole album/playlist, inserted right after the
/// current song (behind any earlier manual adds). `from` is the album/playlist title, which heads
/// the block in the queue panel.
#[tauri::command]
pub async fn play_next(
    state: St<'_>,
    items: Vec<SongItem>,
    from: Option<String>,
) -> Result<(), String> {
    state.inner().clone().play_next(items, from).await;
    Ok(())
}

/// Drag-to-reorder in the queue panel: move the upcoming track at `from` to `to`. Out-of-range or
/// already-played indices are ignored.
#[tauri::command]
pub async fn move_in_queue(state: St<'_>, from: usize, to: usize) -> Result<(), String> {
    state.inner().clone().move_in_queue(from, to).await;
    Ok(())
}

/// "Add to queue": the tracks go at the back of the "Next in queue" block, so they play after
/// everything already queued by hand and ahead of the playing context (and its radio/filler).
/// `from` heads the block in the queue panel; `continuation` is the source page's next-page token —
/// the rest of a long playlist is walked in in the background.
#[tauri::command]
pub async fn add_to_queue(
    state: St<'_>,
    items: Vec<SongItem>,
    from: Option<String>,
    continuation: Option<String>,
) -> Result<(), String> {
    state.inner().clone().add_to_queue(items, from, continuation).await;
    Ok(())
}

/// Clear every upcoming manually-queued track (the queue panel's "Next in queue" section).
#[tauri::command]
pub async fn clear_queued(state: St<'_>) -> Result<(), String> {
    state.inner().clone().clear_queued().await;
    Ok(())
}

#[tauri::command]
pub async fn next_track(state: St<'_>) -> Result<(), String> {
    if state.spotify_connect.is_active() {
        return spotify_next_track_impl(&state).await;
    }
    state.inner().clone().next_in_queue().await;
    Ok(())
}

#[tauri::command]
pub async fn prev_track(state: St<'_>) -> Result<(), String> {
    if state.spotify_connect.is_active() {
        return spotify_previous_track_impl(&state).await;
    }
    state.inner().clone().prev_in_queue().await;
    Ok(())
}

#[tauri::command]
pub async fn toggle_shuffle(state: St<'_>) -> Result<(), String> {
    state.inner().clone().toggle_shuffle().await;
    Ok(())
}

/// `mode` ∈ "off" | "all" | "one".
#[tauri::command]
pub async fn set_repeat(state: St<'_>, mode: String) -> Result<(), String> {
    let mode = match mode.as_str() {
        "off" => crate::state::RepeatMode::Off,
        "all" => crate::state::RepeatMode::All,
        "one" => crate::state::RepeatMode::One,
        other => return Err(format!("unknown repeat mode: {other}")),
    };
    state.inner().clone().set_repeat(mode).await;
    Ok(())
}

#[tauri::command]
pub async fn toggle_pause(state: St<'_>) -> Result<(), String> {
    let state = state.inner().clone();
    if state.spotify_connect.is_active() {
        let is_playing =
            state.spotify_connect.get_current_state().map(|s| s.is_playing).unwrap_or(false);
        return spotify_play_pause_impl(&state, !is_playing).await;
    }
    state.resume_or_toggle().await;
    Ok(())
}

#[tauri::command]
pub async fn seek(state: St<'_>, position: f64) -> Result<(), String> {
    if state.spotify_connect.is_active() {
        return spotify_seek_impl(&state, (position * 1000.0) as u64).await;
    }
    // Routed through AppState so a Listen Together host broadcasts the seek and a guest is blocked.
    state.user_seek(position).await
}

#[tauri::command]
pub async fn set_volume(state: St<'_>, volume: i64) -> Result<(), String> {
    state.player.set_volume(volume).map_err(|e| e.to_string())?;
    if volume > 0 {
        crate::hotkeys::LAST_NONZERO_VOLUME.store(volume, std::sync::atomic::Ordering::Relaxed);
    }
    // There is one volume and there can be two windows (the mini player). Without this the one
    // that didn't move the slider keeps showing the old level and lies about what you're hearing.
    let _ = state.app.emit("volume", volume);
    if state.spotify_connect.is_active() {
        let _ = spotify_set_volume_impl(&state, volume.clamp(0, 100) as u8).await;
    }
    if let Some(rs) = state.app.try_state::<Arc<crate::remotesync::RemoteSyncController>>() {
        rs.broadcast_action(crate::remotesync::RemotePlaybackAction {
            kind: "set_volume".to_string(),
            position_ms: 0,
            track: None,
            queue: None,
            playing: state.is_playing(),
            volume: volume as f64 / 100.0,
        });
        state.broadcast_remote_state().await;
    }
    Ok(())
}

/// Tempo (0.25–2.0) and pitch (−12..=12 semitones), the "Advanced" dialog. Volatile by design:
/// both reset to 1.0 / 0 on restart, so nobody wonders next week why everything sounds wrong.
#[tauri::command]
pub async fn set_playback_params(state: St<'_>, speed: f64, semitones: i32) -> Result<(), String> {
    // Pitch first: it's the one that can fail (no librubberband), and it rolls itself back, so a
    // failure leaves nothing applied and the UI can revert both steppers together.
    state.player.set_pitch(semitones).map_err(|e| e.to_string())?;
    state.player.set_speed(speed).map_err(|e| e.to_string())
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AudioDeviceInfo {
    pub devices: Vec<player::AudioDevice>,
    pub current: String,
}

#[tauri::command]
pub async fn get_audio_devices(state: St<'_>) -> Result<AudioDeviceInfo, String> {
    let devices = state.player.get_audio_devices().map_err(|e| e.to_string())?;
    let current = state.player.get_current_audio_device().unwrap_or_else(|_| "auto".into());
    Ok(AudioDeviceInfo { devices, current })
}

#[tauri::command]
pub async fn set_audio_device(state: St<'_>, device: String) -> Result<(), String> {
    state.player.set_audio_device(&device).map_err(|e| e.to_string())?;
    state.db.set_setting("audio_device", &device);
    let _ = state.app.emit("audio_device_changed", &device);
    Ok(())
}

#[tauri::command]
pub async fn get_desktop_environment() -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        Ok("windows".into())
    }
    #[cfg(target_os = "macos")]
    {
        Ok("macos".into())
    }
    #[cfg(target_os = "linux")]
    {
        let de = std::env::var("XDG_CURRENT_DESKTOP")
            .or_else(|_| std::env::var("XDG_SESSION_DESKTOP"))
            .or_else(|_| std::env::var("DESKTOP_SESSION"))
            .unwrap_or_default()
            .to_lowercase();
        if de.contains("kde") || de.contains("plasma") {
            Ok("kde".into())
        } else {
            Ok("gnome".into())
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        Ok("generic".into())
    }
}

fn mark_frontend_bridge_ok() {
    static ONCE: AtomicBool = AtomicBool::new(false);
    if !ONCE.swap(true, Ordering::Relaxed) {
        tracing::info!("webview bridge OK — main window mounted and round-tripped");
    }
}

#[tauri::command]
pub async fn get_queue(state: St<'_>) -> Result<serde_json::Value, String> {
    mark_frontend_bridge_ok();
    Ok(state.queue_snapshot().await)
}

/// Settings the UI is allowed to read *and write*. Session/auth material (`session_cookie`,
/// `selected_identity_json`, `data_sync_id`, `account_json`, `account_selection_pending`,
/// `visitor_data`) and internal blobs (`queue_json`, `queue_index`, `queue_position`) never cross
/// into the webview: they'd otherwise ship the login credential to the renderer on every open, and
/// the webview can't overwrite them either.
const UI_SETTINGS: &[&str] = &[
    "volume",
    "proxy",
    "quality",
    "enable_history",
    "disabled_stream_clients",
    "discord_rpc",
    "discord_rpc_config",
    "close_to_tray",
    "autostart",
    "start_minimized",
    "track_notifications",
    "autoplay",
    "hide_videos",
    "prevent_duplicates",
    "auto_pause_other_audio",
    "update_banner",
    "lyrics_boidu",
    "lyrics_betterlyrics",
    "lyrics_providers",
    "lyrics_priority",
    "music_videos",
    "lastfm_api_key",
    "lastfm_config",
    "lastfm_primary_artist",
    "lastfm_primary_strict",
    "custom_keybindings",
    "filter_explicit",
    "animated_artwork",
    "remote_sync_enabled",
    "remote_sync_port",
    "remote_sync_pin",
    "hardware_acceleration",
    "audio_device",
    "crossfade_seconds",
    "automix",
    "equalizer_enabled",
    "equalizer_preamp",
    "equalizer_bands",
    "equalizer_preset",
    "discord_rpc_app_id",
    "discord_rpc_details",
    "discord_rpc_state",
    "discord_rpc_show_buttons",
    "discord_rpc_button_label",
    "discord_rpc_show_pause",
    "discord_rpc_show_time",
    "resume_playback_on_startup",
];

/// Resolve the music video for `video_id` and hand back a proxy URL the player view
/// can put in a `<video src>`. `None` when YouTube has no usable video stream for it, which is the
/// ordinary answer for a song and leaves the artwork in place. The real googlevideo URL never
/// leaves Rust (context/11).
#[tauri::command]
pub async fn video_stream(
    state: St<'_>,
    video_id: String,
    max_height: i32,
) -> Result<Option<String>, String> {
    if crate::local::is_local_song(&video_id) {
        return Ok(None);
    }
    // Already resolved and still live: the loopback URL is a pure function of the videoId, so
    // there is nothing left to do. Re-resolving costs up to two `/player` round trips, and the
    // player view pays them on every reopen otherwise.
    if state.video_url(&video_id).is_some() {
        return Ok(crate::videoproxy::url_for(&video_id));
    }
    // The webview picks the height from its own box, so clamp it here rather than trusting it.
    let max_height = max_height.clamp(144, 1080);
    match state.orchestrator.resolve_video(&video_id, max_height).await {
        Some(url) => {
            state.put_video_url(&video_id, url);
            Ok(crate::videoproxy::url_for(&video_id))
        }
        None => Ok(None),
    }
}

/// Forget a resolved music-video URL, so the next `video_stream` for this id resolves a fresh one.
/// The player view calls this when the `<video>` element fails to load, which is what an expired
/// or revoked googlevideo link looks like from the webview.
#[tauri::command]
pub async fn forget_video_stream(state: St<'_>, video_id: String) -> Result<(), String> {
    state.forget_video_url(&video_id);
    Ok(())
}

#[tauri::command]
pub async fn get_settings(state: St<'_>) -> Result<serde_json::Value, String> {
    mark_frontend_bridge_ok();
    let map: serde_json::Map<String, serde_json::Value> = state
        .db
        .all_settings()
        .into_iter()
        .filter(|(k, _)| UI_SETTINGS.contains(&k.as_str()))
        .map(|(k, v)| (k, serde_json::Value::String(v)))
        .collect();
    Ok(serde_json::Value::Object(map))
}

#[tauri::command]
pub async fn set_setting(
    app: tauri::AppHandle,
    state: St<'_>,
    key: String,
    value: String,
) -> Result<(), String> {
    if !UI_SETTINGS.contains(&key.as_str()) {
        return Err(format!("unknown setting: {key}"));
    }
    state.db.set_setting(&key, &value);
    // Presence connects/clears the moment it's toggled — the user shouldn't have to skip a track
    // to see it take effect.
    if key == "discord_rpc" {
        state.set_discord_enabled(value == "true");
    }
    if key == "discord_rpc_config" {
        state.set_discord_config(&value);
    } else if key.starts_with("discord_rpc") {
        state.reload_discord_config();
    }
    if key == "crossfade_seconds" {
        if let Ok(secs) = value.parse::<f64>() {
            let _ = state.player.set_crossfade(secs);
        }
    }
    if key == "automix" {
        let _ = state.player.set_automix(value == "true");
    }
    if key == "auto_pause_other_audio" {
        state.inner().set_auto_pause_enabled(value == "true");
    }
    if key == "equalizer_enabled" || key == "equalizer_preamp" || key == "equalizer_bands" {
        let enabled = state.db.get_setting("equalizer_enabled").as_deref() == Some("true");
        let preamp = state
            .db
            .get_setting("equalizer_preamp")
            .and_then(|p| p.parse::<f64>().ok())
            .unwrap_or(0.0);
        let bands = state
            .db
            .get_setting("equalizer_bands")
            .and_then(|b| serde_json::from_str::<Vec<player::EqBand>>(&b).ok())
            .unwrap_or_default();
        let _ = state.player.set_equalizer(enabled, preamp, bands);
    }
    // Update active Last.fm keys dynamically when changed in settings.
    if key == "lastfm_api_key" || key == "lastfm_api_secret" {
        let k = crate::lastfm::resolve_api_key(&state.db);
        let s = crate::lastfm::resolve_api_secret(&state.db);
        state.lastfm.set_keys(k, s);
    }
    if matches!(key.as_str(), "lastfm_config" | "lastfm_primary_artist" | "lastfm_primary_strict") {
        state.lastfm.set_config(crate::lastfm::ScrobbleConfig::load(&state.db));
    }
    // Applies to what's fetched from here on: the live queue keeps whatever is already in it.
    if key == "hide_videos" {
        state.it.set_hide_videos(value == "true");
    }
    // Cached lyrics outlive the setting that produced them, so changing provider preferences clears cache.
    if key == "lyrics_boidu"
        || key == "lyrics_betterlyrics"
        || key == "lyrics_providers"
        || key == "lyrics_priority"
    {
        state.db.clear_lyrics_cache();
    }
    // Registers/removes the login autostart entry on toggle; the OS persists it from there.
    // ponytail: no startup re-sync against the OS state — add reconciliation only if drift is
    // ever reported.
    if key == "autostart" {
        use tauri_plugin_autostart::ManagerExt;
        let al = app.autolaunch();
        let res = if value == "true" {
            al.enable()
        } else if al.is_enabled().unwrap_or(false) {
            al.disable()
        } else {
            Ok(())
        };
        res.map_err(|e| format!("autostart: {e}"))?;
    }
    if key == "remote_sync_enabled" || key == "remote_sync_port" || key == "remote_sync_pin" {
        use tauri::Manager;
        if let Some(rs) = app.try_state::<std::sync::Arc<crate::remotesync::RemoteSyncController>>()
        {
            let enabled = state.db.get_setting("remote_sync_enabled").as_deref() != Some("false");
            let port = state
                .db
                .get_setting("remote_sync_port")
                .and_then(|p| p.parse::<u16>().ok())
                .unwrap_or(8080);
            let rs = rs.inner().clone();
            rs.set_pairing_pin(crate::remotesync::ensure_pairing_pin(&state.db)).await;
            // A PIN edit takes effect on the next handshake; restarting here would drop a paired phone to change a value it already sent.
            if key != "remote_sync_pin" {
                if enabled {
                    let _ = rs.start(port).await;
                } else {
                    rs.stop().await;
                }
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn regenerate_remote_sync_pin(
    app: tauri::AppHandle,
    state: St<'_>,
) -> Result<String, String> {
    use tauri::Manager;
    // Minted here rather than in the webview, so the pairing PIN always comes from a CSPRNG.
    let pin = format!("{:06}", rand::random::<u32>() % 1_000_000);
    state.db.set_setting("remote_sync_pin", &pin);
    if let Some(rs) = app.try_state::<std::sync::Arc<crate::remotesync::RemoteSyncController>>() {
        rs.inner().clone().set_pairing_pin(pin.clone()).await;
    }
    Ok(pin)
}

#[tauri::command]
pub async fn get_remote_sync_status(
    app: tauri::AppHandle,
) -> Result<crate::remotesync::RemoteSyncInfo, String> {
    use tauri::Manager;
    if let Some(rs) = app.try_state::<std::sync::Arc<crate::remotesync::RemoteSyncController>>() {
        Ok(rs.get_info().await)
    } else {
        Err("Remote sync controller unavailable".into())
    }
}

#[tauri::command]
pub async fn get_remote_sync_paired_devices(
    app: tauri::AppHandle,
) -> Result<Vec<crate::remotesync::PairedDevice>, String> {
    use tauri::Manager;
    if let Some(rs) = app.try_state::<std::sync::Arc<crate::remotesync::RemoteSyncController>>() {
        Ok(rs.get_paired_devices().await)
    } else {
        Err("Remote sync controller unavailable".into())
    }
}

#[tauri::command]
pub async fn rename_remote_sync_device(
    app: tauri::AppHandle,
    id: String,
    name: String,
) -> Result<(), String> {
    use tauri::Manager;
    if let Some(rs) = app.try_state::<std::sync::Arc<crate::remotesync::RemoteSyncController>>() {
        rs.rename_device(&id, &name).await
    } else {
        Err("Remote sync controller unavailable".into())
    }
}

#[tauri::command]
pub async fn set_remote_sync_device_favorite(
    app: tauri::AppHandle,
    id: String,
    is_favorite: bool,
) -> Result<(), String> {
    use tauri::Manager;
    if let Some(rs) = app.try_state::<std::sync::Arc<crate::remotesync::RemoteSyncController>>() {
        rs.set_device_favorite(&id, is_favorite).await
    } else {
        Err("Remote sync controller unavailable".into())
    }
}

#[tauri::command]
pub async fn remove_remote_sync_device(app: tauri::AppHandle, id: String) -> Result<(), String> {
    use tauri::Manager;
    if let Some(rs) = app.try_state::<std::sync::Arc<crate::remotesync::RemoteSyncController>>() {
        rs.remove_device(&id).await
    } else {
        Err("Remote sync controller unavailable".into())
    }
}

/// The streamable client keys the orchestrator tries, for the "disabled clients" setting. Names
/// come from the innertube crate so the UI stays free of YouTube-shaped identity strings.
#[tauri::command]
pub async fn get_stream_clients() -> Result<Vec<String>, String> {
    let mut v = vec![innertube::MAIN_CLIENT.to_string()];
    v.extend(innertube::STREAM_FALLBACK_ORDER.iter().map(|s| s.to_string()));
    Ok(v)
}

/// Retrieve live auto-ranked latency stats for all stream clients
#[tauri::command]
pub async fn get_client_latencies(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<Vec<crate::orchestrator::ClientStats>, String> {
    Ok(state.orchestrator.get_client_stats().await)
}

/// Trigger an on-demand latency & health benchmark across all stream clients
#[tauri::command]
pub async fn benchmark_stream_clients(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<Vec<crate::orchestrator::ClientStats>, String> {
    state.orchestrator.benchmark_boot().await;
    Ok(state.orchestrator.get_client_stats().await)
}

/// Let the webview fetch one font file the user picked in the Themes tab, so a `@font-face` can
/// point at it.
///
/// Same runtime-scope trick as local artwork (`local::allow_covers`): the static asset scope stays
/// empty, and only the exact file gets a URL. The extension check keeps the command from being a
/// general "give the page a URL for any path on this machine" — today only the main window holds a
/// capability to call commands at all, and this stays safe if that ever widens.
#[tauri::command]
pub async fn allow_font_file(app: tauri::AppHandle, path: String) -> Result<(), String> {
    use tauri::Manager;
    const FONT_EXTS: [&str; 4] = ["ttf", "otf", "woff", "woff2"];
    let p = std::path::Path::new(&path);
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    if !FONT_EXTS.contains(&ext.as_str()) {
        return Err(format!("not a font file: {path}"));
    }
    // Scope grants succeed for paths that don't exist, so check here: this failing is how the UI
    // learns a loaded font was deleted or moved, and drops it instead of listing a dead entry.
    if !p.is_file() {
        return Err(format!("font file not found: {path}"));
    }
    // Verify font header magic bytes before granting asset protocol access.
    let mut header = [0u8; 4];
    {
        use std::io::Read;
        let mut f = std::fs::File::open(p).map_err(|e| e.to_string())?;
        f.read_exact(&mut header).map_err(|_| "not a valid font file".to_string())?;
    }
    let valid_magic =
        matches!(&header, b"\x00\x01\x00\x00" | b"OTTO" | b"wOFF" | b"wOF2" | b"true" | b"ttcf");
    if !valid_magic {
        return Err(format!("invalid font file header: {path}"));
    }
    let scope = app.asset_protocol_scope();
    scope.allow_file(&path).map_err(|e| e.to_string())?;
    // The scope check canonicalizes what it is asked about, so a font reached through a symlinked
    // folder needs the real path allowed too (see local::allow_covers).
    if let Ok(real) = p.canonicalize() {
        let _ = scope.allow_file(real);
    }
    Ok(())
}

/// Wipe both cache tiers (URL cache + mpv on-disk audio cache). context/14.
#[tauri::command]
pub async fn clear_caches(state: St<'_>) -> Result<(), String> {
    state.clear_caches();
    Ok(())
}

// --- auth (context/15) ---------------------------------------------------------------------

#[tauri::command]
pub async fn get_account(state: St<'_>) -> Result<serde_json::Value, String> {
    Ok(state.account_snapshot())
}

#[tauri::command]
pub async fn get_account_identities(state: St<'_>) -> Result<Vec<serde_json::Value>, String> {
    state.account_identities().await
}

#[tauri::command]
pub async fn switch_account(
    state: St<'_>,
    selection_key: String,
) -> Result<serde_json::Value, String> {
    state.switch_account(&selection_key).await
}

#[tauri::command]
pub async fn sign_out(state: St<'_>) -> Result<(), String> {
    let state = state.inner().clone();
    state.sign_out().await;
    Ok(())
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedAccountPublic {
    pub id: String,
    pub name: Option<String>,
    pub handle: Option<String>,
    pub email: Option<String>,
    pub thumbnail: Option<String>,
    pub channel_id: Option<String>,
    pub is_active: bool,
}

#[tauri::command]
pub async fn get_saved_accounts(state: St<'_>) -> Result<Vec<SavedAccountPublic>, String> {
    Ok(state
        .get_saved_accounts()
        .into_iter()
        .map(|a| SavedAccountPublic {
            id: a.id,
            name: a.name,
            handle: a.handle,
            email: a.email,
            thumbnail: a.thumbnail,
            channel_id: a.channel_id,
            is_active: a.is_active,
        })
        .collect())
}

#[tauri::command]
pub async fn switch_saved_account(
    state: St<'_>,
    account_id: String,
) -> Result<serde_json::Value, String> {
    state.switch_saved_account(&account_id).await
}

#[tauri::command]
pub async fn remove_saved_account(state: St<'_>, account_id: String) -> Result<(), String> {
    state.remove_saved_account(&account_id).await
}

/// Open the in-app Google sign-in webview (context/15 Path A). Completes asynchronously; the UI
/// hears back via `auth-changed` (success) or `login-error`.
#[tauri::command]
pub async fn login_webview(state: St<'_>) -> Result<(), String> {
    let state = state.inner().clone();
    let app = state.app.clone();
    crate::session::open_login(app, state);
    Ok(())
}

/// The current track, play state, position and duration in one shot. Events are the normal
/// channel; this is for a webview that started after them (the mini player, or the main window
/// on a cold start, where the queue is restored before the UI subscribes).
#[tauri::command]
pub async fn get_playback(state: St<'_>) -> Result<serde_json::Value, String> {
    mark_frontend_bridge_ok();
    Ok(state.playback_snapshot().await)
}

// --- mini player (mini.rs) ------------------------------------------------------------------

/// Swap the app for the floating widget: the main window hides to the tray behind it.
#[tauri::command]
pub async fn open_mini(app: tauri::AppHandle) -> Result<(), String> {
    // GTK wants window creation on the main thread, so hop and post the result back rather than
    // logging a failure the user would only see as a click that did nothing.
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let _ = tx.send(crate::mini::open(&handle));
    })
    .map_err(|e| e.to_string())?;
    rx.await.map_err(|_| "the mini player never answered".to_string())?
}

/// Swap back. Same path as the tray, so the widget and the tray can't disagree about what
/// "show Nocturne" means.
#[tauri::command]
pub async fn close_mini(app: tauri::AppHandle) -> Result<(), String> {
    crate::tray::show_main(&app);
    Ok(())
}

#[tauri::command]
pub async fn show_main(state: St<'_>, window: tauri::WebviewWindow) -> Result<bool, String> {
    if crate::should_start_minimized(&state.db) {
        return Ok(false);
    }
    window.show().map_err(|e| e.to_string())?;
    window.unminimize().map_err(|e| e.to_string())?;
    window.set_focus().map_err(|e| e.to_string())?;
    Ok(true)
}

// --- browse / library (context/08) ---------------------------------------------------------

fn metadata_client(state: &Arc<AppState>) -> Result<&innertube::YouTubeClient, String> {
    state.clients.get(innertube::METADATA_CLIENT).ok_or_else(|| "metadata client missing".into())
}

#[tauri::command]
pub async fn get_home(state: St<'_>, params: Option<String>) -> Result<HomePage, String> {
    let client = metadata_client(&state)?;
    state.it.home(client, params.as_deref()).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_home_more(state: St<'_>, token: String) -> Result<HomePage, String> {
    let client = metadata_client(&state)?;
    state.it.home_continuation(client, &token).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_library(state: St<'_>) -> Result<Vec<BrowseItem>, String> {
    let client = metadata_client(&state)?;
    // Signed out there is no YouTube library to ask for (the browse would come back as a sign-in
    // shell), but On Repeat is built from this machine's play history and is still real.
    let mut items = if state.it.is_logged_in() {
        state.it.library_playlists(client).await.map_err(|e| e.to_string())?
    } else {
        Vec::new()
    };
    // On Repeat leads the library once there's anything in it. Hidden while empty rather than
    // shown as a dead tile on a fresh install.
    let songs = on_repeat_songs(&state);
    if !songs.is_empty() {
        items.insert(
            0,
            BrowseItem {
                kind: "playlist",
                id: ON_REPEAT_ID.into(),
                title: "On Repeat".into(),
                subtitle: Some(format!("{} songs", songs.len())),
                thumbnail: None, // the UI draws an icon cover for this one
                duration: None,
                artist_runs: Vec::new(),
                play_count: None,
                is_video: false,
                is_upload: false,
                explicit: false,
            },
        );
    }
    // A card has nowhere to put two images, so a custom cover simply is the artwork here.
    for item in &mut items {
        if let Some(cover) = custom_cover(&state, &item.id) {
            item.thumbnail = Some(cover);
        }
    }
    Ok(items)
}

/// Empty rather than an error when signed out: the Library page merges the user's local saves into
/// these grids, so "nothing of yours on YouTube" is an answer, not a failure.
#[tauri::command]
pub async fn get_library_albums(state: St<'_>) -> Result<Vec<BrowseItem>, String> {
    if !state.it.is_logged_in() {
        return Ok(Vec::new());
    }
    let client = metadata_client(&state)?;
    state.it.library_albums(client).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_library_artists(state: St<'_>) -> Result<Vec<BrowseItem>, String> {
    if !state.it.is_logged_in() {
        return Ok(Vec::new());
    }
    let client = metadata_client(&state)?;
    state.it.library_artists(client).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_library_subscriptions(state: St<'_>) -> Result<Vec<BrowseItem>, String> {
    if !state.it.is_logged_in() {
        return Ok(Vec::new());
    }
    let client = metadata_client(&state)?;
    state.it.library_subscriptions(client).await.map_err(|e| e.to_string())
}

/// A playlist or album page. `id` is the browseId (`VL…` / `MPRE…`); Liked Songs is `VLLM`, and
/// `ON_REPEAT_ID` is the local auto-playlist rather than anything YouTube knows about.
///
/// `sort` asks YouTube for the tracks in a given order; `None` gets whatever order the account
/// already has the list in, which is what a fresh visit wants (it matches YouTube Music).
#[tauri::command]
pub async fn get_playlist(
    state: St<'_>,
    id: String,
    sort: Option<PlaylistSort>,
    desc: Option<bool>,
) -> Result<PlaylistPage, String> {
    if let Some(sp_id) = id.strip_prefix("sp_") {
        return get_spotify_playlist_page(&state, sp_id).await;
    }
    if id == ON_REPEAT_ID {
        let items = on_repeat_songs(&state);
        return Ok(PlaylistPage {
            title: Some("On Repeat".into()),
            subtitle: Some(format!("{} songs you've played most this month", items.len())),
            thumbnail: None,
            description: None,
            privacy: None,
            cover: None,
            items,
            continuation: None,
            owned: false, // nothing to rename or delete; it rebuilds itself from what you play
            collaborative: false,
            sort_menu: None, // built from local history, so YouTube has no order to give
        });
    }
    let client = metadata_client(&state)?;
    let sort = sort.map(|s| (s, desc.unwrap_or(false)));
    let mut page = state.it.playlist(client, &id, sort).await.map_err(|e| e.to_string())?;
    // Alongside YouTube's own thumbnail, not over it: the dialog offers to drop the custom one.
    page.cover = custom_cover(&state, &id);
    Ok(page)
}

/// Store a sort order on a playlist, so YouTube Music and every other client show it the same way.
///
/// Only for a playlist whose `sortMenu.editable` said the options are writes. Everywhere else the
/// order is view-only and this would 400.
#[tauri::command]
pub async fn set_playlist_sort(
    state: St<'_>,
    playlist_id: String,
    sort: PlaylistSort,
) -> Result<(), String> {
    let client = editable_playlist(&state, &playlist_id)?;
    state.it.playlist_set_sort(client, &playlist_id, sort).await.map_err(|e| e.to_string())
}

/// videoId → how many times it was played, over the same trailing window On Repeat is built from
/// (the history table is pruned to it, so there is no older data to offer). Feeds the playlist
/// page's "Most played" sort; a track the map doesn't mention has not been played this month.
#[tauri::command]
pub fn play_counts(state: St<'_>) -> std::collections::HashMap<String, i64> {
    state.db.play_counts(now_secs() - ON_REPEAT_WINDOW_SECS).into_iter().collect()
}

/// The On Repeat track list: most-played first, over the trailing window. Rows whose stored JSON
/// no longer parses (a `SongItem` shape change) are dropped rather than failing the whole page.
fn on_repeat_songs(state: &Arc<AppState>) -> Vec<SongItem> {
    let since = now_secs() - ON_REPEAT_WINDOW_SECS;
    let limit = state
        .db
        .get_setting("on_repeat_limit")
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(ON_REPEAT_LIMIT);
    state
        .db
        .top_plays(since, limit)
        .into_iter()
        .filter_map(|(json, _plays)| serde_json::from_str(&json).ok())
        .map(shed_queue_context)
        .collect()
}

/// A play record is the whole `SongItem` as it sat in the queue, so it carries that slot's queue
/// metadata: `queued`/`queued_by` when the track was "added to queue" (in a Listen Together session,
/// stamped with who added it), `autoplay` when radio appended it, `set_video_id` from whatever
/// playlist it was played from. None of that describes the song, so On Repeat sheds it: otherwise
/// the row wears a session member's name forever, and playing On Repeat drops it into "Next in
/// queue" instead of the playlist. Strips on read so rows already stored this way are fixed too.
fn shed_queue_context(s: SongItem) -> SongItem {
    SongItem {
        queued: false,
        queued_end: false,
        queued_from: None,
        queued_by: None,
        autoplay: false,
        set_video_id: None,
        added_by: None,
        added_by_avatar: None,
        ..s
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[tauri::command]
pub async fn get_playlist_more(
    state: St<'_>,
    token: String,
) -> Result<PlaylistContinuation, String> {
    let client = metadata_client(&state)?;
    state.it.playlist_continuation(client, &token).await.map_err(|e| e.to_string())
}

/// An album page. `id` is the album browseId (`MPRE…`).
#[tauri::command]
pub async fn get_album(state: St<'_>, id: String) -> Result<AlbumPage, String> {
    // A local album is built from SQLite, so it opens the same page while offline (local.rs).
    if let Some(key) = id.strip_prefix(crate::local::ALBUM_PREFIX) {
        return Ok(crate::local::album_page(&state.db, key));
    }
    // A local artist rides this route too: same page shape, and none of the artist route's
    // YouTube furniture applies to files on disk (see `local::artist_page`).
    if let Some(name) = id.strip_prefix(crate::local::ARTIST_PREFIX) {
        return Ok(crate::local::artist_page(&state.db, name));
    }
    let client = metadata_client(&state)?;
    state.it.album(client, &id).await.map_err(|e| e.to_string())
}

/// An artist page. `id` is the channel browseId (`UC…`).
#[tauri::command]
pub async fn get_artist(state: St<'_>, id: String) -> Result<ArtistPage, String> {
    let client = metadata_client(&state)?;
    state.it.artist(client, &id).await.map_err(|e| e.to_string())
}

/// Moods & Genres, the tiles the search page opens on.
#[tauri::command]
pub async fn get_moods(state: St<'_>) -> Result<Vec<innertube::MoodSection>, String> {
    let client = metadata_client(&state)?;
    state.it.moods(client).await.map_err(|e| e.to_string())
}

const MOODS_CATEGORY_ID: &str = "FEmusic_moods_and_genres_category";

/// A cover for each Moods & Genres tile, which YouTube draws as a coloured button with no art: the
/// first playlist in that tile's category. Six categories at a time. A tile whose category fails
/// or comes back empty is left out, and the page draws it without art. The page keeps what comes
/// back, so this runs once per tile, not once per visit.
#[tauri::command]
pub async fn get_mood_art(
    state: St<'_>,
    params: Vec<String>,
) -> Result<std::collections::HashMap<String, String>, String> {
    use futures_util::StreamExt;
    let client = metadata_client(&state)?;
    let it = &state.it;
    Ok(futures_util::stream::iter(params)
        .map(|p| async move {
            let items = it.browse_grid(client, MOODS_CATEGORY_ID, Some(&p)).await.ok()?;
            Some((p, items.into_iter().find_map(|i| i.thumbnail)?))
        })
        .buffer_unordered(6)
        .filter_map(|art| async move { art })
        .collect()
        .await)
}

/// A card grid reached from a carousel's "More" button (e.g. an artist's full albums list).
#[tauri::command]
pub async fn get_browse_grid(
    state: St<'_>,
    id: String,
    params: Option<String>,
) -> Result<Vec<BrowseItem>, String> {
    let client = metadata_client(&state)?;
    state.it.browse_grid(client, &id, params.as_deref()).await.map_err(|e| e.to_string())
}

/// Play a playlist/album: the given items become the queue (no radio). `start` is the clicked
/// track index; `None`/omitted means "just play it" (random opener when shuffle is on).
/// `source_id` (the page's playlist/album playlist id) makes autoplay continue with that
/// context's radio when the queue runs out. `source_name` (the page title) feeds the queue
/// panel's "Next from" header; `shuffle: true` (page Shuffle buttons) turns shuffle on for
/// this queue — pass the items in their real order, the backend shuffles. `continuation` is the
/// page's next-page token when it has one: pass the tracks that are loaded and the backend walks
/// the rest into the queue in the background, so playback starts on page 1.
#[tauri::command]
pub async fn play_playlist(
    state: St<'_>,
    items: Vec<SongItem>,
    start: Option<usize>,
    source_id: Option<String>,
    source_name: Option<String>,
    shuffle: Option<bool>,
    continuation: Option<String>,
) -> Result<(), String> {
    let state = state.inner().clone();
    if state.spotify_connect.is_active() {
        let _ = spotify_play_pause_impl(&state, false).await;
    }
    state
        .play_tracks(items, start, source_id, source_name, shuffle.unwrap_or(false), continuation)
        .await;
    Ok(())
}

/// Start a radio seeded on a song, artist, album or playlist (context/08). `kind` is
/// `song` | `artist` | `album` | `playlist`; `id` is the videoId (song) or browseId/playlistId
/// (everything else) — the backend resolves it to a radio playlist. `name` titles the queue.
///
/// Starting a song radio on the track that's already playing keeps it playing and replaces only
/// what comes after it; every other case replaces the queue.
#[tauri::command]
pub async fn start_radio(
    state: St<'_>,
    kind: String,
    id: String,
    name: Option<String>,
) -> Result<(), String> {
    let state = state.inner().clone();
    state.start_radio(&kind, &id, name).await
}

// --- write actions (context/01 ✎, context/15) ----------------------------------------------

fn require_login(state: &Arc<AppState>) -> Result<&innertube::YouTubeClient, String> {
    if !state.it.is_logged_in() {
        return Err("Sign in first to use this.".into());
    }
    metadata_client(state)
}

/// Like, dislike, or clear a track's rating. One command for all three: YouTube's states are
/// mutually exclusive, so a dislike un-likes in the same call and the UI never has to send two.
#[tauri::command]
pub async fn rate(state: St<'_>, video_id: String, rating: Rating) -> Result<(), String> {
    if video_id.starts_with("SP:") || !state.it.is_logged_in() {
        if !state.db.get_setting("spotify_token").unwrap_or_default().is_empty()
            || !state.db.get_setting("spotify_refresh_token").unwrap_or_default().is_empty()
        {
            let track_id = if video_id.starts_with("SP:") {
                let parts: Vec<&str> = video_id.split(':').collect();
                parts.get(1).copied().unwrap_or(video_id.as_str()).to_string()
            } else {
                let mut query = String::new();
                if let Some(dl) = state.db.get_downloaded_track(&video_id) {
                    query = format!("{} {}", dl.title, dl.artist);
                } else if let Ok(ytm_client) = metadata_client(&state) {
                    if let Ok(next) = state.it.next(ytm_client, Some(&video_id), None).await {
                        if let Some(curr) = next.items.iter().find(|i| i.video_id == video_id) {
                            query = format!("{} {}", curr.title, curr.artists);
                        }
                    }
                }
                if query.is_empty() {
                    query = video_id.clone();
                }
                let mut token = get_spotify_token(&state).await?;
                let http_client = crate::http::client();
                let mut search_res = http_client
                    .get("https://api.spotify.com/v1/search")
                    .query(&[("q", query.as_str()), ("type", "track"), ("limit", "1")])
                    .header("Authorization", format!("Bearer {token}"))
                    .send()
                    .await
                    .map_err(|e| format!("Spotify search error: {e}"))?;
                if search_res.status() == reqwest::StatusCode::UNAUTHORIZED {
                    if let Ok(new_tok) = refresh_spotify_dev_token(&state).await {
                        token = new_tok;
                        search_res = http_client
                            .get("https://api.spotify.com/v1/search")
                            .query(&[("q", query.as_str()), ("type", "track"), ("limit", "1")])
                            .header("Authorization", format!("Bearer {token}"))
                            .send()
                            .await
                            .map_err(|e| format!("Spotify search error: {e}"))?;
                    }
                }
                let s_json: serde_json::Value =
                    search_res.json().await.map_err(|e| e.to_string())?;
                let matched =
                    s_json["tracks"]["items"].as_array().and_then(|a| a.first()).ok_or_else(
                        || format!("Could not find matching track for \"{query}\" on Spotify"),
                    )?;
                matched["id"].as_str().unwrap_or_default().to_string()
            };

            let mut token = get_spotify_token(&state).await?;
            let http_client = crate::http::client();
            let put_or_delete_url = format!("https://api.spotify.com/v1/me/tracks?ids={track_id}");

            let mut res = match rating {
                Rating::Like => {
                    http_client
                        .put(&put_or_delete_url)
                        .header("Authorization", format!("Bearer {token}"))
                        .header("Content-Length", "0")
                        .send()
                        .await
                }
                Rating::Dislike | Rating::Indifferent => {
                    http_client
                        .delete(&put_or_delete_url)
                        .header("Authorization", format!("Bearer {token}"))
                        .header("Content-Length", "0")
                        .send()
                        .await
                }
            }
            .map_err(|e| format!("Spotify rating request error: {e}"))?;

            if res.status() == reqwest::StatusCode::UNAUTHORIZED {
                if let Ok(new_tok) = refresh_spotify_dev_token(&state).await {
                    token = new_tok;
                    res = match rating {
                        Rating::Like => {
                            http_client
                                .put(&put_or_delete_url)
                                .header("Authorization", format!("Bearer {token}"))
                                .header("Content-Length", "0")
                                .send()
                                .await
                        }
                        Rating::Dislike | Rating::Indifferent => {
                            http_client
                                .delete(&put_or_delete_url)
                                .header("Authorization", format!("Bearer {token}"))
                                .header("Content-Length", "0")
                                .send()
                                .await
                        }
                    }
                    .map_err(|e| format!("Spotify rating request error: {e}"))?;
                }
            }

            if !res.status().is_success() {
                let err_txt = res.text().await.unwrap_or_default();
                return Err(format!("Spotify rating failed: {err_txt}"));
            }
            return Ok(());
        }
    }

    let client = require_login(&state)?;
    // Before the write, not after: a `refresh_rating` round trip already in flight was asked
    // before this rating existed, so its answer is stale from here on either way (issue #93).
    state.rate_epoch.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    state.it.rate(client, &video_id, rating).await.map_err(|e| e.to_string())
}

/// Save an album to the library, or remove it. `playlist_id` is the album's `OLAK5uy_…`
/// (`AlbumPage.playlistId`).
#[tauri::command]
pub async fn set_album_saved(
    state: St<'_>,
    playlist_id: String,
    saved: bool,
) -> Result<(), String> {
    let client = require_login(&state)?;
    state.it.like_playlist(client, &playlist_id, saved).await.map_err(|e| e.to_string())
}

/// Login, plus the guard every playlist edit needs. Two ids never reach `edit_playlist`: On Repeat
/// has no YouTube playlist behind it, and Liked Music is an auto-playlist YouTube edits through the
/// rating endpoint instead. Both answer 400 there.
fn editable_playlist<'a>(
    state: &'a Arc<AppState>,
    playlist_id: &str,
) -> Result<&'a innertube::YouTubeClient, String> {
    if playlist_id == ON_REPEAT_ID {
        return Err("On Repeat builds itself from what you play.".into());
    }
    if playlist_id == LIKED_MUSIC_ID {
        return Err("Liked Music follows your likes; like the song instead.".into());
    }
    require_login(state)
}

/// Liked Music is a library playlist like any other, but the row already carries its thumbs-up
/// state, so a second mark saying the same thing is noise. It is also the one list that runs to
/// thousands of tracks, which would double the crawl on its own.
const LIKED_MUSIC_ID: &str = "VLLM";
/// How long the membership index is trusted before a re-crawl. Adds and removes made in this app
/// patch it as they happen, so this window only ever covers edits made somewhere else.
const PLAYLIST_INDEX_TTL_SECS: i64 = 6 * 3600;
/// Continuation pages per playlist. YouTube hands back 100 tracks a page, so this covers 5000 of
/// them. ponytail: a hard stop, not paging state. A playlist past it marks its first 5000 tracks
/// and no more, which beats one pathological list turning a sync into hundreds of requests.
const PLAYLIST_INDEX_MAX_PAGES: usize = 50;

/// videoId → the ids of your playlists holding it, straight from SQLite with no network at all,
/// so a track list can draw the "saved" mark on its first paint. Empty until the first sync.
#[tauri::command]
pub fn playlist_index(state: St<'_>) -> std::collections::HashMap<String, Vec<String>> {
    state.db.playlist_memberships()
}

/// Rebuild that index by walking the playlists you own, then answer with it.
///
/// Nothing else knows playlist membership: the library browse gives cards, a playlist browse gives
/// one list's tracks, and InnerTube's per-video add-to-playlist dialog would be a request per row.
/// So the crawl is the price, and it is paid at most once every `PLAYLIST_INDEX_TTL_SECS`, on a
/// launch or a sign-in. Playlists you merely saved are skipped: they are someone else's, so "you
/// saved this song to it" would be a lie, and their long mixes would double the walk.
#[tauri::command]
pub async fn sync_playlist_index(
    state: St<'_>,
) -> Result<std::collections::HashMap<String, Vec<String>>, String> {
    if !state.it.is_logged_in() {
        state.db.clear_playlist_index();
        return Ok(std::collections::HashMap::new());
    }
    let fresh_until = state
        .db
        .get_setting("playlist_index_synced_at")
        .and_then(|at| at.parse::<i64>().ok())
        .map(|at| at + PLAYLIST_INDEX_TTL_SECS);
    if fresh_until.is_some_and(|until| now_secs() < until) {
        return Ok(state.db.playlist_memberships());
    }
    let client = metadata_client(&state)?;
    let library = state.it.library_playlists(client).await.map_err(|e| e.to_string())?;
    // A degraded response that parses as an empty library would otherwise wipe every mark and
    // then call the wipe fresh for six hours. Nothing to index is nothing to trust: keep what is
    // stored and try again on the next launch.
    if library.is_empty() {
        return Ok(state.db.playlist_memberships());
    }
    let mut indexed: Vec<String> = Vec::new();
    for item in library {
        if item.id == ON_REPEAT_ID || item.id == LIKED_MUSIC_ID {
            continue;
        }
        // One playlist failing (a deleted id, a hiccup) must not abandon the rest of the crawl,
        // and must not drop what is already indexed for it either: leaving it out of `indexed`
        // would have `retain_playlists` forget the tracks we do know about.
        let Ok(page) = state.it.playlist(client, &item.id, None).await else {
            indexed.push(item.id);
            continue;
        };
        // A collaborative playlist reads `owned: false` (YouTube drops the editable header on it)
        // but is one you add to and remove from, so the membership index has to cover it too.
        if !page.owned && !page.collaborative {
            continue;
        }
        let mut video_ids: Vec<String> = page.items.into_iter().map(|song| song.video_id).collect();
        let mut token = page.continuation;
        for _ in 0..PLAYLIST_INDEX_MAX_PAGES {
            let Some(next) = token.take() else { break };
            let Ok(more) = state.it.playlist_continuation(client, &next).await else { break };
            video_ids.extend(more.items.into_iter().map(|song| song.video_id));
            token = more.continuation;
        }
        state.db.set_playlist_tracks(&item.id, &video_ids);
        indexed.push(item.id);
    }
    state.db.retain_playlists(&indexed);
    state.db.set_setting("playlist_index_synced_at", &now_secs().to_string());
    Ok(state.db.playlist_memberships())
}

/// `false` means the playlist already had the track and YouTube added nothing — not an error, but
/// the UI must not draw an optimistic row for it (there is no real row to remove later).
#[tauri::command]
pub async fn add_to_playlist(
    state: St<'_>,
    playlist_id: String,
    video_id: String,
) -> Result<bool, String> {
    if let Some(sp_id) = playlist_id.strip_prefix("sp_") {
        return spotify_add_to_playlist(&state, sp_id, &video_id).await;
    }
    let client = editable_playlist(&state, &playlist_id)?;
    let added =
        state.it.playlist_add(client, &playlist_id, &video_id).await.map_err(|e| e.to_string())?;
    // Also on `false`: YouTube refusing a duplicate means the playlist holds the track, which is
    // exactly what the index should say. A stale index is how it got asked in the first place.
    state.db.add_playlist_track(&playlist_id, &video_id);
    Ok(added)
}

#[tauri::command]
pub async fn remove_from_playlist(
    state: St<'_>,
    playlist_id: String,
    video_id: String,
    set_video_id: String,
) -> Result<(), String> {
    if let Some(sp_id) = playlist_id.strip_prefix("sp_") {
        return spotify_remove_from_playlist(&state, sp_id, &video_id).await;
    }
    let client = editable_playlist(&state, &playlist_id)?;
    state
        .it
        .playlist_remove(client, &playlist_id, &video_id, &set_video_id)
        .await
        .map_err(|e| e.to_string())?;
    state.db.remove_playlist_track(&playlist_id, &video_id);
    Ok(())
}

/// Remove several tracks from one playlist in a single request (the bulk bar's Remove).
#[tauri::command]
pub async fn remove_many_from_playlist(
    state: St<'_>,
    playlist_id: String,
    tracks: Vec<(String, String)>,
) -> Result<(), String> {
    if let Some(sp_id) = playlist_id.strip_prefix("sp_") {
        return spotify_remove_many_from_playlist(&state, sp_id, &tracks).await;
    }
    let client = editable_playlist(&state, &playlist_id)?;
    state
        .it
        .playlist_remove_many(client, &playlist_id, &tracks)
        .await
        .map_err(|e| e.to_string())?;
    for (video_id, _) in &tracks {
        state.db.remove_playlist_track(&playlist_id, video_id);
    }
    Ok(())
}

#[tauri::command]
pub async fn create_playlist(
    app: tauri::AppHandle,
    state: St<'_>,
    title: String,
    description: Option<String>,
    public: Option<bool>,
    cover_path: Option<String>,
    platform: Option<String>,
) -> Result<String, String> {
    if platform.as_deref() == Some("spotify") {
        let mut token = get_spotify_token(&state).await?;
        let http_client = crate::http::client();
        let is_public = public.unwrap_or(false);
        let create_body = serde_json::json!({
            "name": title,
            "description": description.as_deref().unwrap_or("Created via Nocturne"),
            "public": is_public
        });

        let mut create_res = http_client
            .post("https://api.spotify.com/v1/me/playlists")
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .json(&create_body)
            .send()
            .await
            .map_err(|e| format!("Failed to create playlist on Spotify: {e}"))?;

        if create_res.status() == reqwest::StatusCode::UNAUTHORIZED {
            if let Ok(new_tok) = refresh_spotify_dev_token(&state).await {
                token = new_tok;
                create_res = http_client
                    .post("https://api.spotify.com/v1/me/playlists")
                    .header("Authorization", format!("Bearer {token}"))
                    .header("Content-Type", "application/json")
                    .json(&create_body)
                    .send()
                    .await
                    .map_err(|e| format!("Failed to create playlist on Spotify: {e}"))?;
            }
        }

        if !create_res.status().is_success() {
            let err_txt = create_res.text().await.unwrap_or_default();
            return Err(format!("Spotify playlist creation failed: {err_txt}"));
        }

        let created_json: serde_json::Value =
            create_res.json().await.map_err(|e| format!("Failed to parse response: {e}"))?;
        let sp_id = created_json["id"]
            .as_str()
            .ok_or_else(|| "Missing id in created Spotify playlist response".to_string())?;

        return Ok(format!("sp_{sp_id}"));
    }

    let client = require_login(&state)?;
    let privacy = if public.unwrap_or(false) { "PUBLIC" } else { "PRIVATE" };
    let playlist_id = state
        .it
        .create_playlist(
            client,
            &title,
            description.as_deref().filter(|d| !d.trim().is_empty()),
            Some(privacy),
        )
        .await
        .map_err(|e| e.to_string())?;

    if let Some(path) = cover_path {
        if !path.trim().is_empty() {
            let _ = set_playlist_cover(app, state.clone(), playlist_id.clone(), Some(path)).await;
        }
    }

    Ok(playlist_id)
}

/// Edit a playlist you own, from the "Edit playlist" dialog: name, description, visibility.
///
/// Each field is `None` when the user left it alone, and only what changed is sent: an edit of
/// the name must not blank a description we failed to read back off the page.
#[tauri::command]
pub async fn edit_playlist_details(
    state: St<'_>,
    playlist_id: String,
    name: Option<String>,
    description: Option<String>,
    public: Option<bool>,
) -> Result<(), String> {
    if let Some(sp_id) = playlist_id.strip_prefix("sp_") {
        return spotify_edit_playlist_details(&state, sp_id, name, description).await;
    }
    let client = editable_playlist(&state, &playlist_id)?;
    // The switch is two-state; YouTube's third value (UNLISTED) is only ever left as it was.
    let privacy = public.map(|p| if p { "PUBLIC" } else { "PRIVATE" });
    state
        .it
        .playlist_edit_details(
            client,
            &playlist_id,
            name.as_deref(),
            description.as_deref(),
            privacy,
        )
        .await
        .map_err(|e| e.to_string())
}

/// Custom playlist artwork, in both places it lives.
///
/// Setting one is local-first: the picked image is copied in beside the local-music covers and
/// answered straight back, then pushed to YouTube Music in the background (`sync_cover`), because
/// the upload is three round trips and nobody should watch a spinner for their own file.
///
/// Dropping one waits, and that is deliberate. Once a cover has been up there, YouTube's own
/// thumbnail *is* that cover, so a local-first removal would fall back to the very image being
/// removed and only reach the rebuilt collage a beat later: two swaps, the first of them pointless.
/// The clear is a single small call, so it answers with the thumbnail YouTube rebuilt and the UI
/// changes once.
#[tauri::command]
pub async fn set_playlist_cover(
    app: tauri::AppHandle,
    state: St<'_>,
    playlist_id: String,
    path: Option<String>,
) -> Result<CoverResult, String> {
    use tauri::Manager;
    // What YouTube's uploader will take. WebP is not on the list: it answers 415 for one, and a
    // cover that only works on this machine is worse than one the picker never offered.
    const IMAGE_EXTS: [&str; 3] = ["jpg", "jpeg", "png"];

    let key = cover_key(&playlist_id);
    let stored = state.db.get_setting(&key);
    let Some(src) = path else {
        // YouTube first, so the local copy is still on screen while it answers. Its refusal is
        // never fatal though: dropping the cover from this machine is what the user clicked, and
        // an account that was not allowed to set one up there has nothing to clear anyway.
        let thumbnail = match clear_cover_on_youtube(&state, &playlist_id).await {
            Ok(t) => {
                state.db.delete_setting(&synced_key(&playlist_id));
                t
            }
            Err(e) => {
                tracing::warn!(playlist_id, error = %e, "custom cover not cleared on YouTube Music");
                // Only worth saying when a cover of ours actually reached the account: otherwise
                // there was nothing up there to keep, and the warning would be a lie.
                if state.db.get_setting(&synced_key(&playlist_id)).is_some() {
                    let _ = state.app.emit(
                        "cover-error",
                        serde_json::json!({
                            "message": "Removed here, but YouTube Music kept its copy.",
                        }),
                    );
                }
                None
            }
        };
        state.db.delete_setting(&key);
        if let Some(old) = stored {
            let _ = std::fs::remove_file(old);
        }
        return Ok(CoverResult { cover: None, thumbnail });
    };
    let src = std::path::Path::new(&src);
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    if !IMAGE_EXTS.contains(&ext.as_str()) {
        return Err("Pick a JPEG or PNG image: YouTube Music won't take anything else.".into());
    }
    // ponytail: a flat size cap instead of downscaling. It keeps a 40px sidebar thumb from
    // decoding a camera raw in the webview and the upload from swallowing one; reach for the
    // `image` crate and a real resize only if 8 MB turns out to bother anyone.
    const MAX_BYTES: u64 = 8 * 1024 * 1024;
    if src.metadata().map(|m| m.len()).unwrap_or(0) > MAX_BYTES {
        return Err("That image is over 8 MB. Pick a smaller one.".into());
    }
    // Verify JPEG/PNG magic bytes so non-image files with spoofed extensions are rejected.
    let mut magic = [0u8; 8];
    {
        use std::io::Read;
        let mut f = std::fs::File::open(src).map_err(|e| e.to_string())?;
        let n = f.read(&mut magic).map_err(|e| e.to_string())?;
        let is_jpeg = n >= 3 && magic[..3] == [0xFF, 0xD8, 0xFF];
        let is_png = n >= 8 && magic == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        if !is_jpeg && !is_png {
            return Err("File is not a valid JPEG or PNG image.".into());
        }
    }
    let dir = crate::local::covers_dir(&app).join("playlists");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Timestamped, so replacing a cover can't be served out of the webview's cache under the name
    // it already has. The id is filtered to filename characters rather than trusted: it arrives
    // from the UI, and a `..` in it would write outside this directory.
    let stem: String = playlist_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let dest = dir.join(format!("{stem}-{}.{ext}", crate::db::now_secs()));
    std::fs::copy(src, &dest).map_err(|e| e.to_string())?;
    // Only now is the cover it replaces safe to unlink. Dropping it any earlier means a picked
    // file this command goes on to refuse (wrong format, too big, unreadable) takes the artwork
    // already on screen down with it, and the toast talks about the new file while the old one is
    // the thing that just disappeared.
    if let Some(old) = stored {
        let _ = std::fs::remove_file(old);
    }
    let dest = dest.to_string_lossy().to_string();
    // The covers directory is allowed recursively at startup, but the first cover on a fresh
    // install is written after that ran, so name this file explicitly too.
    let _ = app.asset_protocol_scope().allow_file(&dest);
    state.db.set_setting(&key, &dest);
    sync_cover(&state, &playlist_id, dest.clone());
    Ok(CoverResult { cover: Some(dest), thumbnail: None })
}

/// What the UI needs to draw after a cover changed: where the local copy is, and (on a removal)
/// the thumbnail YouTube rebuilt in its place.
#[derive(serde::Serialize)]
pub struct CoverResult {
    cover: Option<String>,
    thumbnail: Option<String>,
}

/// Send the cover on to YouTube Music behind the picker's back: the local copy is already on
/// screen, and the upload is a three-call round trip nobody should wait through.
///
/// A failure is a toast, not a rollback: the artwork is still right here, and it is still this
/// playlist's cover on this machine. Signed out (or On Repeat, which YouTube has never heard of),
/// there is nothing to sync and local is all there ever was.
fn sync_cover(state: &Arc<AppState>, playlist_id: &str, path: String) {
    if playlist_id == ON_REPEAT_ID || !state.it.is_logged_in() {
        return;
    }
    let state = Arc::clone(state);
    let playlist_id = playlist_id.to_owned();
    tauri::async_runtime::spawn(async move {
        let Some(client) = state.clients.get(innertube::METADATA_CLIENT) else {
            return;
        };
        // Read here, not on the command's thread: the file was just written and the caller has its
        // answer already.
        let result = match std::fs::read(&path) {
            Ok(image) => state.it.playlist_set_cover(client, &playlist_id, image).await,
            Err(e) => Err(innertube::Error::Other(e.to_string())),
        };
        match result {
            // Remembered so a later removal knows whether YouTube has anything of ours to drop.
            Ok(()) => state.db.set_setting(&synced_key(&playlist_id), "1"),
            Err(e) => {
                tracing::warn!(playlist_id, error = %e, "playlist cover didn't reach YouTube Music");
                let message = match e {
                    // The one refusal with a known cause and no fix inside this app. Say it once,
                    // plainly, and leave the cover where it already is: on this machine.
                    innertube::Error::CoverRefused => format!("Artwork saved on this device. {e}"),
                    e => format!("Artwork saved here, but the upload to YouTube Music failed: {e}"),
                };
                let _ = state.app.emit("cover-error", serde_json::json!({ "message": message }));
            }
        }
    });
}

/// Drop the custom thumbnail from the account, answering the one YouTube rebuilt from the tracks.
/// Nothing to do (and nothing to answer with) when there is no account behind the playlist.
async fn clear_cover_on_youtube(
    state: &Arc<AppState>,
    playlist_id: &str,
) -> Result<Option<String>, String> {
    if playlist_id == ON_REPEAT_ID || !state.it.is_logged_in() {
        return Ok(None);
    }
    let client = metadata_client(state)?;
    state.it.playlist_clear_cover(client, playlist_id).await.map_err(|e| e.to_string())
}

fn cover_key(playlist_id: &str) -> String {
    // Browse ids arrive `VL`-prefixed and playlist ids don't; one playlist, one key either way.
    format!("playlist_cover:{}", playlist_id.strip_prefix("VL").unwrap_or(playlist_id))
}

/// Set once a cover of ours has actually landed on the account, so a removal knows whether there
/// is anything up there to warn about failing to clear.
fn synced_key(playlist_id: &str) -> String {
    format!("{}:synced", cover_key(playlist_id))
}

/// The custom artwork stored for a playlist, if the file is still there. The user owns that
/// directory and can empty it, and a dead path renders as a broken image.
fn custom_cover(state: &Arc<AppState>, playlist_id: &str) -> Option<String> {
    let path = state.db.get_setting(&cover_key(playlist_id))?;
    std::path::Path::new(&path).is_file().then_some(path)
}

#[tauri::command]
pub async fn delete_playlist(state: St<'_>, playlist_id: String) -> Result<(), String> {
    if let Some(sp_id) = playlist_id.strip_prefix("sp_") {
        return spotify_delete_playlist(&state, sp_id).await;
    }
    let client = editable_playlist(&state, &playlist_id)?;
    state.it.delete_playlist(client, &playlist_id).await.map_err(|e| e.to_string())?;
    state.db.forget_playlist(&playlist_id);
    Ok(())
}

#[tauri::command]
pub async fn subscribe(state: St<'_>, channel_id: String, subscribed: bool) -> Result<(), String> {
    let client = require_login(&state)?;
    state.it.subscribe(client, &channel_id, subscribed).await.map_err(|e| e.to_string())
}

// --- local music (local.rs) ------------------------------------------------------------------

/// Rescan the watched folders and return the library. The scan is the deletion check too: its
/// `removed` list is every id that was on screen but is gone from disk, so the UI can drop those
/// tiles without waiting for anyone to click a dead one.
#[tauri::command]
pub async fn get_local_library(state: St<'_>) -> Result<crate::local::LocalLibrary, String> {
    scan_local(&state).await
}

#[tauri::command]
pub async fn add_local_folder(
    state: St<'_>,
    path: String,
) -> Result<crate::local::LocalLibrary, String> {
    crate::local::add_folder(&state.db, path);
    scan_local(&state).await
}

/// Stop watching a folder. Its tracks disappear from the library on the rescan that follows (they
/// come back untouched if the folder is added again — nothing on disk is modified).
#[tauri::command]
pub async fn remove_local_folder(
    state: St<'_>,
    path: String,
) -> Result<crate::local::LocalLibrary, String> {
    crate::local::remove_folder(&state.db, &path);
    scan_local(&state).await
}

/// Disk IO + tag parsing off the async runtime's worker threads.
async fn scan_local(state: &Arc<AppState>) -> Result<crate::local::LocalLibrary, String> {
    let app = state.app.clone();
    let state = state.clone();
    let covers = crate::local::covers_dir(&state.app);
    let lib = tauri::async_runtime::spawn_blocking(move || crate::local::scan(&state.db, &covers))
        .await
        .map_err(|e| e.to_string())?;
    // Artwork reaches the page over the asset protocol, which starts out allowing nothing.
    crate::local::allow_covers(&app, &lib.songs);
    Ok(lib)
}

// --- Listen Together (context/19) ----------------------------------------------------------

/// Current client-side LT state (status, role, room, participants, pending joins, suggestions).
#[tauri::command]
pub async fn lt_get_state(state: St<'_>) -> Result<serde_json::Value, String> {
    Ok(state.lt.snapshot().await)
}

/// Set + persist the sync server URL (e.g. the Tailscale Funnel `wss://…` address).
#[tauri::command]
pub async fn lt_set_server_url(state: St<'_>, url: String) -> Result<(), String> {
    let url = url.trim().to_string();
    if !url.is_empty() {
        let parsed = reqwest::Url::parse(&url).map_err(|_| "Invalid server URL".to_string())?;
        let is_local = matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "::1"));
        if parsed.scheme() != "wss" && !(parsed.scheme() == "ws" && is_local) {
            return Err("Listen Together server URL must use wss:// (or ws:// on localhost)".into());
        }
    }
    state.db.set_setting("lt_server_url", &url);
    state.lt.set_server_url(url).await;
    Ok(())
}

#[tauri::command]
pub async fn lt_create_room(state: St<'_>, username: String) -> Result<(), String> {
    state.lt.create_room(username).await;
    Ok(())
}

#[tauri::command]
pub async fn lt_join_room(state: St<'_>, code: String, username: String) -> Result<(), String> {
    state.lt.join_room(code, username).await;
    Ok(())
}

#[tauri::command]
pub async fn lt_leave(state: St<'_>) -> Result<(), String> {
    state.lt.leave().await;
    Ok(())
}

#[tauri::command]
pub async fn lt_approve_join(state: St<'_>, user_id: String) -> Result<(), String> {
    state.lt.approve_join(user_id).await;
    Ok(())
}

#[tauri::command]
pub async fn lt_reject_join(state: St<'_>, user_id: String) -> Result<(), String> {
    state.lt.reject_join(user_id).await;
    Ok(())
}

#[tauri::command]
pub async fn lt_kick(state: St<'_>, user_id: String) -> Result<(), String> {
    state.lt.kick(user_id).await;
    Ok(())
}

#[tauri::command]
pub async fn lt_transfer_host(state: St<'_>, user_id: String) -> Result<(), String> {
    state.lt.transfer_host(user_id).await;
    Ok(())
}

#[tauri::command]
pub async fn lt_set_guest_controls(state: St<'_>, enabled: bool) -> Result<(), String> {
    state.lt.set_guest_controls(enabled).await;
    Ok(())
}

/// Guest: send a track to the session queue (auto-approved by the host client, which stamps
/// who added it).
#[tauri::command]
pub async fn lt_suggest(state: St<'_>, item: SongItem) -> Result<(), String> {
    state.lt.suggest(crate::state::song_to_track(&item)).await;
    Ok(())
}

/// Host: approve a suggestion — add it to the real queue and notify the suggester. (Unused since
/// guest adds auto-approve, kept for a future "require approval" setting.)
#[tauri::command]
pub async fn lt_approve_suggestion(state: St<'_>, id: String) -> Result<(), String> {
    if let Some(track) = state.lt.approve_suggestion(id).await {
        state.inner().clone().lt_enqueue_track(track).await;
    }
    Ok(())
}

#[tauri::command]
pub async fn lt_reject_suggestion(state: St<'_>, id: String) -> Result<(), String> {
    state.lt.reject_suggestion(id).await;
    Ok(())
}

/// Guest: force a re-sync with the room (drift correction).
#[tauri::command]
pub async fn lt_request_sync(state: St<'_>) -> Result<(), String> {
    state.lt.request_sync().await;
    Ok(())
}

/// Trigger or simulate an incoming Listen Together join request popup.
#[tauri::command]
pub async fn trigger_lt_join_request(
    app: tauri::AppHandle,
    username: Option<String>,
) -> Result<(), String> {
    use tauri::Emitter;
    let name = username.unwrap_or_else(|| "Friend".to_string());
    let user_id = format!(
        "user_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
    );
    app.emit(
        "incoming-lt-request",
        serde_json::json!({
            "username": name,
            "userId": user_id,
        }),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

// --- lyrics ---------------------------------------------------------------------------------

/// Lyrics for a track (cached). The UI passes the metadata it already has from `now-playing`;
/// `duration` is mpv's length in seconds. `None` = no lyrics found anywhere.
#[tauri::command]
pub async fn get_lyrics(
    state: St<'_>,
    video_id: String,
    title: String,
    artists: String,
    album: Option<String>,
    duration: Option<f64>,
) -> Result<Option<crate::lyrics::Lyrics>, String> {
    Ok(crate::lyrics::get_lyrics(
        state.inner(),
        crate::lyrics::LyricsRequest { video_id, title, artists, album, duration },
    )
    .await)
}

/// Every lyrics provider in the user's order, for Settings and the source picker.
#[tauri::command]
pub fn lyrics_providers(state: St<'_>) -> Vec<crate::lyrics::ProviderInfo> {
    crate::lyrics::providers(state.inner())
}

// --- Changelog ------------------------------------------------------------------------------

#[derive(Clone, serde::Serialize)]
pub struct ReleaseNote {
    version: String,
    /// `YYYY-MM-DD`, or empty for an unpublished tag.
    date: String,
    /// The release description, verbatim markdown. The About tab renders it.
    body: String,
}

/// What's new, read straight from the GitHub releases API so the release description is the only
/// place the changelog is written. Cached for the process: the list only changes when a release
/// is cut, and unauthenticated GitHub allows 60 requests an hour.
#[tauri::command]
pub async fn release_notes() -> Result<Vec<ReleaseNote>, String> {
    static CACHE: std::sync::OnceLock<Vec<ReleaseNote>> = std::sync::OnceLock::new();
    if let Some(cached) = CACHE.get() {
        return Ok(cached.clone());
    }

    let v100_beta2_note = ReleaseNote {
        version: "1.0.0-beta.2".to_string(),
        date: "2026-11-05".to_string(),
        body: r#"### Nocturne Music v1.0.0-beta.2

#### 🚀 Graphics & Blur Engine Fixes
- **WebView2 DirectComposition & Blur Shader Rendering**: Tuned Chromium compositor flags (`--enable-gpu-rasterization`, `--disable-backgrounding-occluded-windows`) and disabled `ResourceSuspension` and `CalculateNativeWinOcclusion` to eliminate graphics freezing and ensure smooth backdrop and filter blurs in installed release builds.
- **CORS Bypass for WebGL Fluid Art Blurs**: Added local data URL streaming for remote artwork, preventing WebGL cross-origin security errors under `https://tauri.localhost`.

#### 🎧 Audio & Community Addon Enhancements
- **BitChord Dolby Atmos Protocol Compatibility**: Updated community streaming addon requests to use `&atmos=auto` with support for EAC-3, JOC, and spatial audio codecs.
- **Multi-Candidate Catalog Resolution**: Increased candidate evaluation budget and Atmos prioritization so separate Tidal Atmos track IDs are resolved without falling back to stereo.
- **Waterfall Quality Hierarchy**: Enforced clean cascading: Dolby Atmos → Hi-Res Lossless → Lossless → High (YouTube Music)."#.to_string(),
    };

    let v100_beta1_note = ReleaseNote {
        version: "1.0.0-beta.1".to_string(),
        date: "2026-10-27".to_string(),
        body: r#"### Nocturne Music v1.0.0-beta.1

#### 🚀 Milestones & Major Highlights
- **Nocturne Music v1.0 Beta 1 Release**: Complete desktop music client featuring dual-deck gapless audio, community addons, and local library integration.
- **Instant Audio Caching for Repeat Listening**: Background audio caching automatically caches listened songs locally into high-speed audio buffers, enabling instant 0ms startup without network latency or buffering delays when re-listening.
- **Lossless & Hi-Res Playback Engine**: Seamless playback for downloaded FLAC, ALAC, WAV, and high-bitrate AAC/OPUS files with native Windows libmpv file routing and audioproxy bypass for external lossless CDNs.
- **Accurate Audio Quality Inspection**: Real-time Lofty file inspection accurately reads bit depth, sample rate, and bitrate, presenting dynamic LOSSLESS and HI-RES badges in the bottom player bar.
- **Community Streaming Addons**: Direct BitChord and Stremio streaming addon integration with FLAC, Hi-Res 24-bit/96kHz, and Dolby Atmos resolution.
- **Parametric 10-Band Equalizer**: Studio-grade parametric EQ with custom preamp controls, real-time gain adjustment, and persistent profiles.
- **Expanded Sidebar Listening Stats**: Listening stats shortcut cleanly integrates into the expanded sidebar alongside the library view."#.to_string(),
    };

    let v090_note = ReleaseNote {
        version: "0.9.0".to_string(),
        date: "2026-10-10".to_string(),
        body: r#"### Nocturne Music v0.9.0

#### 🚀 New Features & Enhancements
- **Persistent Theme Preview**: Theme preview mockup is now persistent on the right side of the Appearance customization list with real-time hover previews and reset controls.
- **Unified Accent Color System**: Curated color swatches with one-click theme default reset and custom color picker popover. Switching themes now applies each palette's native colors cleanly.
- **Home Customization Quick Pill**: Added an inline customize pill button next to the vibe pills bar on the home screen.
- **Now Playing Artwork Navigation**: Clicking album art in the info sidebar opens the album page.
- **Refined Corner Radius & Dark Mode**: Default corner radius set to 0.33rem, accompanied by Light / Dark / System segmented picker.

#### 🐛 Bug Fixes
- **Audio Download Stream Error**: Fixed song download failure with chunked audioproxy streaming, robust duration deserialization, and lock safety.
- **Accent Theme Overrides**: Fixed accent color not updating properly across sidebar items, rings, and components after choosing a theme."#.to_string(),
    };

    let v087_note = ReleaseNote {
        version: "0.8.7".to_string(),
        date: "2026-09-26".to_string(),
        body: r#"### Nocturne Music v0.8.7

#### 🚀 New Features
- **Offline Mode**: Full-featured offline playback engine and UI toggle. Disables remote network calls and allows seamless listening to downloaded tracks and local library music with zero network latency.
- **Dedicated Downloaded Music Tab**: A dedicated "Downloaded" tab in the Library alongside "Local" music, giving downloaded songs their own separate management hub with track filtering, sorting, total storage calculation, one-click "Play all", and "Shuffle".
- **Comprehensive Download Metadata Preservation**: Downloaded tracks now preserve full metadata including high-resolution cover artwork, album name, artist, duration, file size, and audio quality tags with offline asset caching.

#### ⚡ Improvements
- **Local vs Downloaded Music Segregation**: Local audio file scanning completely excludes downloaded tracks, ensuring your custom local audio directories and Nocturne downloads remain cleanly segregated.
- **Fast Offline Fallback**: In offline mode or when network drops, playback immediately resolves to downloaded files or fails fast without hanging on network timeouts.

#### 🐛 Bug Fixes
- **Metadata Loss on Song Download**: Fixed missing artist, album, and thumbnail metadata when saving downloaded songs by persisting complete song records to the local database and caching offline artwork.
- **Download Duplication in Local Library**: Prevented Nocturne downloads directory from polluting the local files tab during local directory rescans."#.to_string(),
    };

    let v086_note = ReleaseNote {
        version: "0.8.6".to_string(),
        date: "2026-09-24".to_string(),
        body: r#"### Nocturne Music v0.8.6

#### Upstream Features & Fixes (v0.8.1 & v0.8.2)
- **Gapless Transition & Playback Stability**: Fixed lookahead prefetching, latency compensation, and exact WebM padding using lavf.
- **Audio Device Management**: Clean mpv playback pausing on audio device disconnection and queue state preservation without skipping.
- **Upstream Network & Stream Resiliency**: Restored `TVHTML5_SIMPLY` fallback leg for signed-out streaming, stream validation with tail range check, and graceful error messages instead of raw network dumps.
- **Podcast Episodes & Music Video Segregation**: Preserved podcast episodes on show pages and properly categorized tracks under music video filtering.
- **Volume Normalization & Limiter**: Full-scale limiter headroom and volume normalization support.
- **Update Fetching Fix**: Hardened Tauri updater and release notes lookup with fallback mechanism and informative diagnostics."#.to_string(),
    };

    let v085_note = ReleaseNote {
        version: "0.8.5".to_string(),
        date: "2026-09-21".to_string(),
        body: r#"### Nocturne Music v0.8.5

#### New Features
- **Dedicated Discord RPC Settings Tab & Live Preview**: Moved Discord Rich Presence into its own dedicated tab on the settings sidebar with responsive textbox template editing (`{title}`, `{artist}`, `{album}`), quick insertion chips, live token evaluation, authentic Nocturne app icon/branding, and an interactive real-time visual card preview.
- **Title Bar Refresh**: Dedicated quick refresh button (`Refresh03Icon`) in the window titlebar beside the navigation controls with global `F5` keyboard shortcut support to immediately reload views and caches without interrupting playback.
- **Play All on Song Shelves**: Added a one-click "Play all" action directly on song shelves across Home and Browse feeds to queue and play the entire shelf seamlessly.
- **MiniPlayer Dislike Rating**: Added a dedicated Dislike button (`ThumbsDownIcon`) alongside the Like button (`ThumbsUpIcon`) in the MiniPlayer with immediate rating updates.
- **Search Videos Integration**: Dedicated video search endpoint (`search_videos`) and category display for browsing music videos directly within Search and Search More views.

#### Improvements
- **Queue Hydration & Duplicate Radio Prevention**: Robust queue generation tracking (`hydrating`) prevents duplicate tracks and race conditions when fast-skipping or autoplaying radio feeds.
- **Sticky Context Tracking**: Carries and restores playlist `source_id` across queue snapshot, emission, and persistent session restore for accurate playlist-continuation autoplay.
- **Pointer Cursor Restoration**: Restored native pointer cursor across buttons and interactive elements under Tailwind v4.
- **Bulk Playlist Track Removal**: Backend command (`remove_many_from_playlist`) and API methods for efficient batch track removals.
- **Familiar Artists Navigation**: Ensured Familiar Artists reliably navigate to artist channel pages using persistent `browseId` resolution.

#### Bug Fixes
- **Library Duplicate Key Crashes**: Added deduplication when paging through library card grids to prevent Svelte 5 duplicate key runtime crashes.
- **Autoplay Race Conditions**: Fixed duplicate tracks appearing at the queue tail when fast-skipping while background radio hydration was in flight.
- **Discord IPC Rate-Limiting & Branding**: Hardened Discord IPC connection loop, resolved official registered Nocturne application ID, and removed clutter from General settings."#.to_string(),
    };

    let v084_note = ReleaseNote {
        version: "0.8.4".to_string(),
        date: "2026-09-20".to_string(),
        body: r#"### Nocturne Music v0.8.4

#### New Features
- **Direct PC System Audio Recognition (Shazam)**: Identify songs playing directly on your PC from any browser, game, or application without needing a microphone. Powered by native WASAPI loopback capture on Windows, PulseAudio/PipeWire monitor capture on Linux, and loopback virtual device capture on macOS with direct Shazam signature matching.
- **Enhanced Song Recognition Dialog**: Added "Listen for next song" to keep listening without reopening the modal and "Clear previous recognition" to reset results instantly.
- **Spotify Developer App Integration (OAuth PKCE)**: Connect your Spotify account securely via Spotify Developer App with single-click PKCE authorization, local callback listener (`http://127.0.0.1:8888/callback`), and automatic token refresh.
- **In-App Spotify Playlist Browsing & Playback**: View, search, and browse your Spotify playlists natively in the sidebar and in-app playlist views with live track count extraction.
- **Spotify to YouTube Music Playlist Transfer**: One-click transfer of Spotify playlists into your YouTube Music library with automatic track matching.
- **Dual-Path Spotify Track Resolution**: Support for Spotify's updated `/v1/playlists/{id}/items` API with seamless web embed fallback for external, followed, and curated playlists.
- **Audio Stream Switching & History Routing**: Configure your audio stream source (YouTube Music vs Spotify) and listening history logging targets in Settings.
- **Interactive Audio Waveform Seekbar**: Real-time interactive SVG waveform seekbar for the bottom PlayerBar and FullscreenPlayer with hover scrub preview.
- **Settings Dialog Maximization & Header Double-Click**: Full maximize/restore button and header double-click support on the Settings dialog for comfortable navigation on large displays.
- **Theme Visual Preview Mockups**: Interactive theme selection cards now feature illustrated mini UI mockups representing each theme visually above theme titles.
- **Search Reset Button**: Dedicated clear button in Search views to instantly reset queries, clear cached results, and restore recommendations.
- **Spotlight Search & Smooth Typing Animations**: Compact, shrunk top search bar (`340px`) with smooth typing glow feedback, reactive search icon pulse, and a centered frosted glass Spotlight-style suggestion popup.

#### Improvements
- **Natural Crossfade with Instant Manual Skip**: Automatic gapless crossfading when songs transition naturally, while manual track skips immediately bypass the fade-in delay for instant responsiveness.
- **Very High Audio Quality Profile**: Added dedicated Very High audio quality preset in Playback Settings prioritizing maximum bitrate streams.
- **Settings Dialog Navigation & Layout**: Reorganized Appearance categories into collapsible accordions with a dedicated Nocturne Sync section and independent scrolling.
- **Instant External Link Opening**: Bypassed Windows shell spawn bottlenecks using native `ShellExecuteW` for instant browser launch when clicking external links.

#### Bug Fixes
- **Spotify Playlist Track Fetching & 403 Errors**: Fixed empty playlist views and failed transfers caused by Spotify API endpoint deprecations by supporting the `/items` endpoint and web embed fallback.
- **Spotify Playlist ID Sanitization**: Properly clean and sanitize playlist IDs from route parameters, `sp_` prefixes, and raw Spotify URLs.
- **Recognition Dialog UI**: Removed redundant duplicate close button from the PC audio recognition dialog.
- **Theme Corner Radius Consistency**: Ensured buttons, inputs, queue controls, and lyrics interfaces strictly conform to the user-selected theme corner radius.
- **Linux AppImage Packaging**: Bundled `libva` and `libwayland-cursor` in AppImage builds so minimal host distros can load Nocturne without missing shared libraries."#.to_string(),
    };

    let v083_note = ReleaseNote {
        version: "0.8.3".to_string(),
        date: "2026-09-15".to_string(),
        body: r#"### Nocturne Music v0.8.3

- **Spotify Account Linking (psst-style Direct Authentication)**: Direct Spotify account linking support using persistent `sp_dc` cookie auth. Link and view your Spotify profile, sync library, and connect your Spotify streaming identity without extra developer apps.
- **Audio Quality Indicator**: Added configurable audio quality indicator badge below artist info in the bottom PlayerBar with customizable toggle in Settings.
- **Clean Cross-Platform Handoff (Nocturne Sync)**: Seamless Spotify-Connect-style audio handoffs between Desktop and Mobile with instant timestamp and track state transfer.
- **Listen Together Decoupling**: Fully decoupled Listen Together shared sessions and Nocturne Sync audio routing, allowing concurrent shared room listening and custom audio output target control.
- **Refined MiniPlayer**: Streamlined miniplayer layout keeping dedicated shuffle and essential playback controls."#.to_string(),
    };

    let v082_note = ReleaseNote {
        version: "0.8.2".to_string(),
        date: "2026-09-13".to_string(),
        body: r#"### Nocturne Music v0.8.2

- **Motion Album Art for Playlists & Albums**: Looping dynamic motion video artwork for playlists and albums ported from mobile, integrating Nocturne Canvas and Apple Music motion artwork with multi-directional smooth gradient masking and fast-path LRU caching.
- **Mobile Lyric Animations & Wave Sweep**: Ported lyric animation fidelity from mobile including 180ms sentence lingering on line transition, distance-based progressive blur, curved inactive line alpha falloff, active line scale and Y-lift physics, and syllable/word wave sweep with trailing feather gradient.
- **Window Dragging & Top Bar Redesign**: Restored full window drag regions across the top title bar. Relocated Home button next to navigation arrows (with option to keep in sidebar) and moved Quick Settings adjacent to Account Switcher.
- **Settings Shortcut**: Added `Ctrl+;` global keyboard shortcut to instantly open and toggle Settings dialog from anywhere in the app.
- **Fullscreen Now Playing Edge-to-Edge Wash**: Now playing background wash expands fully under top bar, bottom bar, and left sidebar. Lyrics and queue switches feature acrylic translucency with backdrop blur, and lyric background obstruction removed for clean typography over art.
- **Resizable Left Sidebar Rail**: Drag-to-resize left sidebar rail (200px to 420px) with persistent width saving and repositioned "See full library" navigation at the bottom.
- **Translucent Frosted Search Bar**: Smooth full-width expansion on search bar hover/focus and frosted glass backdrop blur on search suggestions and typeahead dropdowns."#.to_string(),
    };

    let v081_note = ReleaseNote {
        version: "0.8.1".to_string(),
        date: "2026-09-11".to_string(),
        body: r#"### Nocturne Music v0.8.1

- **10-Band Parametric Equalizer**: Studio-grade parametric audio equalizer powered by FFmpeg peaking filter chains with configurable preamp (-12 dB to +6 dB), real-time SVG frequency response curve visualization, and 12 built-in presets (Flat, Bass Boost, Bass Reducer, Treble Boost, Treble Reducer, Vocal Boost, Electronic, Rock, Classical, Pop, Acoustic, Hip Hop) with instant custom curve tuning.
- **Glassy Theme & Liquid Warp Polish**: Optimized GPU domain warping WebGL shader with fluid caustics, CORS cache-safe texture streaming, and enhanced background visibility in the Glassy theme.
- **Backdrop Blur & Acrylic Polish**: Added rich frosted glass backdrop blur and ambient album art wash to MiniPlayer and search preview popups.
- **Artist Blocking**: Block artists directly from track context menus to automatically skip and exclude their songs from auto-generated mixes and radio queues.
- **Multi-Account Switcher**: Seamlessly switch between multiple YouTube Music profiles with per-account caching, persistent credentials, and avatar badging.
- **Remote Sync Device Favorites**: Star and pin preferred synchronization targets with persistent reconnect prioritization for smooth cross-device playback control."#.to_string(),
    };

    let v080_note = ReleaseNote {
        version: "0.8.0".to_string(),
        date: "2026-09-10".to_string(),
        body: r#"### Nocturne Music v0.8.0

- **Liquid Glass & Translucent Floating Panels**: Translucent acrylic floating panels with rich backdrop blur (`backdrop-blur-xl`) across Top Titlebar, Bottom Player Bar, Left Navigation Sidebar, and Right Sidebars in the Glassy theme.
- **Floating Player Bar**: Dedicated floating bottom player bar option with rounded corners, subtle drop shadows, and uniform spacing matching modern desktop aesthetics.
- **Granular Customization Checkboxes**: Converted icon visibility settings and floating panel toggles to independent, granular checkboxes in Settings (Appearance & Customization).
- **Smooth Right Sidebar Docking & Animation**: Completely overhauled right sidebar switching (Now Playing, Queue, Lyrics, Devices). Panels glide in place with smooth fly-in animation and fade transitions without pushing content or duplicating flex width.
- **Dynamic Width Transitions & Zero-Lag Drag Resizing**: Outer docking slot smoothly animates width when switching between panels of different widths (Now Playing 384px, Queue 320px, Devices 352px), while maintaining instant 1:1 mouse tracking when dragging the Now Playing resize handle.
- **Auto-Resized Height & Consistent Spacing**: Fixed height calculations to ensure exact 8px uniform spacing between floating sidebars, the floating bottom player bar, and window borders.
- **Clean Sidebar Lifecycle**: Completely eliminated unwanted older sidebar popups when closing a panel — closing properly closes the active panel without resurrecting previous states.
- **Collapsed Sidebar Playlist Quick Navigation**: Display playlist buttons with artwork/icons directly on the collapsed left sidebar rail, with auto-collapse in the fullscreen now playing view for distraction-free navigation.
- **Confined Top Bar Scroll Bounds**: Confined home feed scrollbar track and thumb strictly below the floating top bar.
- **Smooth Audio Crossfade**: Seamless audio crossfading between consecutive tracks with configurable duration (0–12s) in Playback Settings utilizing native mpv `lavfi=[afade=...]` audio filtering.
- **Discord Rich Presence Customization**: Fully customize your Discord activity card including custom application ID, title/artist/album templates, button toggles & custom labels, pause state display, and time elapsed/remaining visibility.
- **Word-by-Word Lyric Sources**: Expanded rich karaoke syllable support with YouLyPlus (multi-server mirror network) and Paxsenix Apple Music syllable-level timing parser.
- **Automatic Lyrics Top Scroll**: Lyrics automatically reset to top on each song change before line cues commence.
- **Device Icon Harmony & Mobile Sync**: Updated output device selector icon to match Nocturne Mobile's speaker graphic (`SpeakerIcon.svelte`), alongside seamless bidirectional queue synchronization and sub-second millisecond timestamp tracking."#.to_string(),
    };

    let v072_note = ReleaseNote {
        version: "0.7.2".to_string(),
        date: "2026-09-08".to_string(),
        body: r#"### Nocturne Music v0.7.2

- **Song Downloader**: Download songs directly to your device from any track context menu. Downloads audio with metadata and allows immediate access in your system file explorer.
- **Custom Lyric Providers**: Add, configure, and manage custom lyric providers with template URL endpoints and formats (LRCLIB, TTML, LRC, and JSON).
- **BetterLyrics Fix & Lyric Selector**: Restored BetterLyrics integration with dual-endpoint TTML fallbacks and added an interactive BetterLyrics-style Lyric Selector to search, preview, and apply lyrics from multiple sources.
- **Upstream Features & Fixes**: Merged upstream 0.6.10–0.7.0 improvements including signed-in radio queue fixes, 3-second smart rewind on Previous button, and auto-scroll stabilization.
- **Cache Limit & Storage Management**: View detailed cache storage breakdown (audio buffers, cipher cache, covers) and configure custom storage limits with automatic pruning.
- **In-App Updater**: Direct in-app update downloading and seamless installation.
- **Quality Presets**: Balanced quality profile as default, plus an enhanced High Quality preset enabling Glassy themes, animated artwork backgrounds, and dynamic background wash."#.to_string(),
    };

    let v071_note = ReleaseNote {
        version: "0.7.1".to_string(),
        date: "2026-09-06".to_string(),
        body: r#"### Nocturne Music v0.7.1

- **Glassy Turbo Syllable Karaoke Sweeps**: High-performance real-time word and syllable sweep animations with glowing focal sweep, soft blur depth, and smooth inertia scroll across Fullscreen Player, Info Sidebar, and Lyrics Panel.
- **Millisecond-Precision Lyrics Sync Dock**: Interactive BetterLyrics-style sync timing dock with single-millisecond and 25ms/100ms stepper buttons, press-and-hold repeat, wheel scrubbing, click-to-reset, and a compact mini mode for sidebars.
- **Appearance Translucency & Opacity Controls**: Fine-grained sliders in Settings (Appearance) for Dialog Content Opacity (80%), Sidebar Rail Opacity (60%), Card Opacity (80%), and Dialog Scrim Dimming (25%), with an instant reset button.
- **Collapsible Settings Categories & Section Dot Navigation**: Collapsible accordion categories with expand/collapse-all controls and a vertical dot navigation rail on the Appearance page for instant section jumping.
- **Rich Playlist Creation**: Create playlists with custom Title, Description, Public/Private visibility toggles, and local cover image file uploads with live preview.
- **Sidebar Playlist Folders & Drag-and-Drop**: Organize playlists into nested, collapsible folders directly in the left sidebar with drag-and-drop filing/unfiling.
- **Stream Client Prioritization & Latency Benchmark**: Custom client ordering, automatic latency ranking, and an on-demand benchmark runner in Settings ▸ Playback."#.to_string(),
    };

    let v07d_note = ReleaseNote {
        version: "0.7d".to_string(),
        date: "2026-09-02".to_string(),
        body: r#"### Nocturne Music v0.7d

- **Instant Cold Playback & Latency Optimization**: Reordered the fallback stream resolver to prioritize high-speed Android VR audio clients (~130ms resolution vs 1,050ms) and bounded BotGuard V8 VM isolate solver retries to completely eliminate cold playback freezes on Linux and unplayed tracks.
- **Hardware Acceleration Setting**: Added a dedicated Hardware Acceleration toggle in Settings ▸ Performance for granular control over GPU compositing vs CPU software rendering, including automatic NVIDIA Wayland explicit sync stability workarounds.
- **Streamlined Last.fm OAuth Web Login**: Removed manual API Key and Secret input forms in favor of 1-click web OAuth authorization using GitHub Actions CI/CD environment secrets.
- **Listen Together Polish**: Shortened room invite codes to clean, typable `CODE@host` links (e.g. `AF7SDLML@fedora-1.tail9c4985.ts.net`) and cleaned up orphan pending joiners on participant disconnect.
- **Thumbnail Invalidation & Memory Refinements**: Keyed failed thumbnails by image URL instead of tile ID so refreshed library covers load immediately, bounded playback failure memory to a 30-minute TTL, and stopped idle drag-and-drop auto-scroll timers."#.to_string(),
    };

    let v067_note = ReleaseNote {
        version: "0.6.7".to_string(),
        date: "2026-08-30".to_string(),
        body: r#"### Nocturne Music v0.6.7

- **Zero-Friction Zero-PIN Remote Device Sync**: Replaced manual PIN pairing with seamless UDP discovery and instant WebSocket pairing. Mobile and desktop Nocturne clients on the same Wi-Fi or Tailscale network automatically discover each other with zero friction.
- **Dedicated Output Devices Sidebar**: Added a clean Spotify-Connect-style Output Devices sidebar opened directly from the speaker icon in the bottom player bar to switch playback between Desktop PC and connected mobile devices.
- **LAN Host Details & Masked IP in Settings**: Moved the local network host information (Host Device Name, Local IP, WebSocket Port 8080, UDP Discovery Port 8081, and Connected Clients) into Settings under Remote Device Sync, with an eye toggle to mask/reveal private IP addresses.
- **Real-Time Live Position & Queue Synchronization**: Broadcaster now pushes continuous playback position and full active queue snapshots to connected mobile devices.
- **Bidirectional Playback Handoff**: Full support for seamless playback session transfer (`transfer_to_phone` and `transfer_to_desktop`), allowing you to hand off songs and queue position between your PC and phone on the fly."#.to_string(),
    };

    let v066_note = ReleaseNote {
        version: "0.6.6".to_string(),
        date: "2026-08-29".to_string(),
        body: r#"### Nocturne Music v0.6.6

- **Embedded Remote Playback Server (Mobile Control Hub)**: Added a built-in local WebSocket remote sync server with secure PIN authentication and pairing QR code in Settings, allowing you to control desktop playback from any mobile device or browser on your local network.
- **Discord Rich Presence Update**: Configured official Nocturne Discord application credentials so Discord activity displays "Listening to Nocturne" with high-resolution artwork and time tracking.
- **Save to Library from Context Menus (YouTube Account Sync)**: Added "Save to library" and "Remove from library" options to the ⋯ context menu on every song, album, artist, and playlist card or row. Changes automatically sync to your YouTube Music account when signed in, or save locally when signed out.
- **Frosted Glass Context Menus (Glassy Theme)**: Context menus and dropdown popovers now render with real-time backdrop blur in the Glassy theme while remaining completely opaque in standard themes.
- **Playlist Banner Gradient Masking**: Replaced harsh banner borders with a smooth multi-stop cubic gradient alpha mask fading seamlessly into the page background.
- **Background Shader Animation Speed Sliders**: Added independent animation speed controls (0.1x–3.0x) in Settings (Appearance tab) for both the Glassy Theme Background and the Fullscreen Player Background."#.to_string(),
    };

    let v065_note = ReleaseNote {
        version: "0.6.5".to_string(),
        date: "2026-08-28".to_string(),
        body: r#"### Nocturne Music v0.6.5

- **Glassy Ambient Theme & Background Customization**: Added the Glassy ambient theme with fluid GPU domain warping and independent sliders in Settings for warping intensity, brightness, blur radius, and saturation (configured separately for the Glassy app background and the Fullscreen player).
- **Persistent Floating Tab Bars with Navigation Arrows**: Unified modern floating pill tab bars on Home and Library with sticky scrolling, dynamic corner radius matching user settings, and overflow navigation arrow buttons.
- **Performance Settings & Impact Labels**: Added a dedicated Performance tab in Settings with Reduce Transparency, Reduce Motion, hardware impact badges (High GPU, Saves CPU, etc.), and quick 1-click optimization presets.
- **Animated Fullscreen & Glassy Backgrounds**: Added real-time fluid WebGL animated album artwork with GPU shaders and domain-warped blur.
- **Translucent Lyrics Scrollbars & Info Sidebar Overflow Protection**: Styled subtle translucent scrollbars for lyrics views and strictly eliminated any horizontal scrollbar on the info sidebar.
- **Fullscreen Lyrics Fix**: Fixed word-by-word synced lyrics becoming invisible for the active line in fullscreen mode."#.to_string(),
    };

    let v064_note = ReleaseNote {
        version: "0.6.4".to_string(),
        date: "2026-08-28".to_string(),
        body: r#"### Nocturne Music v0.6.4

- **Nested Playlist Folders**: Organize your library with recursive subfolders, collapsible folder trees, and folder count badges.
- **Library Drag & Drop**: Drop playlists onto each other to instantly make folders, drop playlists/folders into folder cards to nest them, or drag back out to unfile.
- **Save Queue to Playlist**: Save your active playback queue directly to any playlist or create a new playlist on the fly from the queue panel.
- **Customizable Shortcuts Editor**: Search is now bound to Ctrl+Space by default, with a keybind manager in Settings (General) to rebind or reset your shortcuts.
- **Explicit Content Filter & Badges**: Added an explicit content filter toggle in Playback Settings, relocated the explicit song badge to the left of the artist's name across all views, and added the badge to the bottom player bar.
- **Search Context Menus**: Added three-dot context menus to search suggestions and song results so you can save, queue, and manage songs right from search.
- **Sidebar Folder Creation**: Quick "New folder" button next to "New playlist" in the sidebar."#.to_string(),
    };

    let v063_note = ReleaseNote {
        version: "0.6.3".to_string(),
        date: "2026-08-27".to_string(),
        body: r#"### Nocturne Music v0.6.3

- **Instant Window Startup**: Resolved launch permission delay so the window displays immediately on startup.
- **Upstream v0.6.0-v0.6.2 Merges**: BotGuard PoToken background minting worker, YouTube uploads tab in Library, dislike skip purging, and persistent queue shuffle."#.to_string(),
    };

    let v062_note = ReleaseNote {
        version: "0.6.2".to_string(),
        date: "2026-08-26".to_string(),
        body: r#"### Nocturne Music v0.6.2

- **Fullscreen Player**: F11 opens a borderless fullscreen player with refined spacing, a compact Exit control, bottom-anchored transport controls, and live lyrics.
- **Keyboard & Playlist Polish**: Ctrl+F advances to the next track, and playlist headers now use their own artwork as a blurred backdrop.
- **Music Videos**: Added resilient music-video playback with stream caching, smoother synchronization, and reliable background/visibility handling.
- **Playlist Improvements**: Search your playlists when adding tracks, and use improved album-artist metadata for local music.
- **Home Playback**: Playing from a home shelf now starts only the selected song."#.to_string(),
    };

    let v061_note = ReleaseNote {
        version: "0.6.1".to_string(),
        date: "2026-08-25".to_string(),
        body: r#"### Nocturne Music v0.6.1

- **Fixed Last.fm Connecting**: Fixed Last.fm authentication flow with direct in-app API Key and Shared Secret configuration.
- **Dedicated Fullscreen Player**: Enhanced fullscreen music view with ambient art backdrop, transport controls, and live synchronized lyrics.
- **Lyrics Auto-Scroll Improvements**: Isolated lyrics scrolling and reliable start-of-track reset in the Now Playing info sidebar.
- **Check for Updates**: Fixed updater integration and release feed directed to Nocturne repository."#.to_string(),
    };

    let v06_note = ReleaseNote {
        version: "0.6.0".to_string(),
        date: "2026-08-25".to_string(),
        body: r#"### Nocturne Music v0.6.0

- **Rebrand to Nocturne Music**: Full brand identity overhaul with modern assets, updated system tray, window controls, and Discord Rich Presence.
- **Docked Now Playing Sidebar**: Added a Spotify-style in-flow right sidebar displaying artwork, video playback, artist profiles, listener stats, and next track preview.
- **Live Synced Lyrics**: Real-time synchronized lyrics with word-by-word karaoke highlighting and interactive click-to-seek inside the Now Playing sidebar.
- **Single Sidebar Focus**: Clean workspace layout where only one sidebar (Now Playing, Queue, or Lyrics) is displayed at a time, smoothly reflowing the content.
- **Clean Monochrome Theme**: Sleek, distraction-free neutral monochrome color scheme configured as the new default.
- **Immersive Full-Screen Player**: Automatically hides the left navigation bar and provides an auto-hiding bottom controls bar on hover.
- **Enhanced Last.fm Support**: Dynamic API credential configuration and robust background scrobbler sync.

> *Note: Nocturne Music is a fork of Limusic. Official releases prior to v0.6.0 are available on the upstream repository: https://github.com/SimoHypers/limusic*"#.to_string(),
    };

    #[derive(serde::Deserialize)]
    struct GhRelease {
        tag_name: String,
        published_at: Option<String>,
        body: Option<String>,
        draft: bool,
        prerelease: bool,
    }

    let mut notes = vec![
        v100_beta2_note,
        v100_beta1_note,
        v090_note,
        v087_note,
        v086_note,
        v085_note,
        v084_note,
        v083_note,
        v082_note,
        v081_note,
        v080_note,
        v072_note,
        v071_note,
        v07d_note,
        v067_note,
        v066_note,
        v065_note,
        v064_note,
        v063_note,
        v062_note,
        v061_note,
        v06_note,
    ];

    let known_versions: std::collections::HashSet<String> = notes
        .iter()
        .map(|n| n.version.clone())
        .chain([
            "1.0.0-beta.2".to_string(),
            "1.0.0-beta.1".to_string(),
            "1.0.0-alpha.1".to_string(),
            "1.0.0".to_string(),
            "1.0".to_string(),
            "0.9.1".to_string(),
            "0.9.0".to_string(),
            "0.9".to_string(),
            "0.8.7".to_string(),
            "0.8.6".to_string(),
            "0.8.5".to_string(),
            "0.8.4".to_string(),
            "0.8.3".to_string(),
            "0.8.2".to_string(),
            "0.8.1".to_string(),
            "0.8".to_string(),
            "0.8.0".to_string(),
            "0.7.3".to_string(),
            "0.7".to_string(),
            "0.7.0".to_string(),
            "0.7.0-d".to_string(),
            "0.7d".to_string(),
            "0.6".to_string(),
            "0.6.0".to_string(),
        ])
        .collect();

    let res = crate::http::client()
        .get("https://api.github.com/repos/Neo-XD/nocturne-music/releases?per_page=20")
        .header("User-Agent", concat!("Nocturne/", env!("CARGO_PKG_VERSION")))
        .header("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await;

    if let Ok(resp) = res {
        if let Ok(releases) = resp.json::<Vec<GhRelease>>().await {
            for r in releases.into_iter().filter(|r| !r.draft && !r.prerelease) {
                let ver = r.tag_name.trim_start_matches('v').to_string();
                let is_redundant = ver == "0.7.3"
                    || ver == "0.7.0-d"
                    || ver == "0.7.0"
                    || ver == "0.7d"
                    || ver == "0.6"
                    || ver == "0.6.0"
                    || ver.starts_with("upstream")
                    || ver.starts_with("0.5")
                    || ver.starts_with("0.4")
                    || ver.starts_with("0.3")
                    || ver.starts_with("0.2")
                    || ver.starts_with("0.1");
                if !is_redundant && !known_versions.contains(&ver) {
                    notes.push(ReleaseNote {
                        version: ver,
                        date: r
                            .published_at
                            .and_then(|d| d.split('T').next().map(str::to_string))
                            .unwrap_or_default(),
                        body: r.body.unwrap_or_default(),
                    });
                }
            }
        }
    }

    Ok(CACHE.get_or_init(|| notes).clone())
}

/// Whether this build can install an update itself, or only point the user at the download.
///
/// Tauri's Linux updater knows one trick: rewrite an AppImage in place. It takes the path from
/// `Env::appimage` and, when that is unset, falls back to `current_exe()` and writes the downloaded
/// AppImage bytes over whatever it finds there. On the `.rpm` and on distro packages (the AUR's
/// `nocturne-bin`) that is a package-manager-owned `/usr/bin/nocturne-app`: it fails on permissions
/// rather than doing damage, but offering the button at all is a lie. Those users update through
/// their package manager, so the UI shows them a download link instead.
///
/// Reads the same `Env::appimage` the updater plugin decides on, so the two cannot disagree.
#[tauri::command]
pub fn can_self_update(app: tauri::AppHandle) -> bool {
    #[cfg(target_os = "linux")]
    {
        use tauri::Manager;
        app.env().appimage.is_some()
    }
    // Windows runs the NSIS installer and macOS swaps the .app bundle; both work however the app
    // was installed.
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        true
    }
}

/// Open a link from the UI in the real browser. An `<a href>` inside the webview would navigate
/// the app itself off the SPA, with no way back.
#[tauri::command]
pub async fn open_external(url: String) -> Result<(), String> {
    crate::lastfm::open_browser(&url)
}

// --- Last.fm scrobbling ---------------------------------------------------------------------

/// Start the browser auth flow. Returns once the authorize page is open; the outcome (session
/// stored, or an error) arrives via the `lastfm-state` event.
#[tauri::command]
pub async fn lastfm_connect(state: St<'_>) -> Result<(), String> {
    crate::lastfm::connect(state.inner().clone()).await
}

#[tauri::command]
pub async fn lastfm_disconnect(state: St<'_>) -> Result<(), String> {
    crate::lastfm::disconnect(&state);
    Ok(())
}

/// `{ connected, username }` from the persisted session — seeds the titlebar button on mount.
#[tauri::command]
pub async fn lastfm_status(state: St<'_>) -> Result<serde_json::Value, String> {
    Ok(crate::lastfm::status(&state))
}

/// Avatar and counts for the Scrobbling tab's account card. One Last.fm call per tab open.
#[tauri::command]
pub async fn lastfm_profile(state: St<'_>) -> Result<Option<crate::lastfm::Profile>, String> {
    Ok(crate::lastfm::profile(&state).await)
}

#[tauri::command]
pub async fn lastfm_stats(
    state: St<'_>,
    period: Option<String>,
) -> Result<Option<crate::lastfm::LastfmStats>, String> {
    Ok(crate::lastfm::stats(&state, period.as_deref()).await)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalStats {
    pub total_plays: u64,
    pub total_duration_secs: u64,
    pub unique_tracks: usize,
    pub unique_artists: usize,
    pub top_songs: Vec<TopSongStat>,
    pub top_artists: Vec<TopArtistStat>,
    pub top_albums: Vec<TopAlbumStat>,
    pub hourly_plays: Vec<u64>,
    pub recent_plays: Vec<RecentPlayItem>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopSongStat {
    pub song: innertube::SongItem,
    pub play_count: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopArtistStat {
    pub name: String,
    pub play_count: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopAlbumStat {
    pub name: String,
    pub artist: String,
    pub thumbnail: Option<String>,
    pub play_count: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentPlayItem {
    pub played_at: i64,
    pub song: innertube::SongItem,
}

#[tauri::command]
pub async fn get_local_stats(state: St<'_>, days: Option<u32>) -> Result<LocalStats, String> {
    let now = now_secs();
    let window_secs = match days {
        Some(d) if d > 0 => d as i64 * 86400,
        _ => ON_REPEAT_WINDOW_SECS,
    };
    let since = now - window_secs;
    let rows = state.db.raw_plays(since);

    let mut total_plays = 0u64;
    let mut total_duration_secs = 0u64;
    let mut hourly_plays = vec![0u64; 24];
    let mut song_counts: std::collections::HashMap<String, (innertube::SongItem, u64)> =
        std::collections::HashMap::new();
    let mut artist_counts: std::collections::HashMap<String, u64> =
        std::collections::HashMap::new();
    let mut album_counts: std::collections::HashMap<String, (String, Option<String>, u64)> =
        std::collections::HashMap::new();
    let mut recent_plays = Vec::new();

    for (played_at, song_json) in rows {
        let Ok(song) = serde_json::from_str::<innertube::SongItem>(&song_json) else {
            continue;
        };
        let clean_song = shed_queue_context(song);
        total_plays += 1;

        let dur = clean_song
            .duration
            .as_deref()
            .and_then(|d| {
                let parts: Vec<&str> = d.split(':').collect();
                if parts.len() == 2 {
                    let m: u64 = parts[0].parse().ok()?;
                    let s: u64 = parts[1].parse().ok()?;
                    Some(m * 60 + s)
                } else if parts.len() == 3 {
                    let h: u64 = parts[0].parse().ok()?;
                    let m: u64 = parts[1].parse().ok()?;
                    let s: u64 = parts[2].parse().ok()?;
                    Some(h * 3600 + m * 60 + s)
                } else {
                    None
                }
            })
            .unwrap_or(180);
        total_duration_secs += dur;

        let hour = ((played_at % 86400) / 3600).clamp(0, 23) as usize;
        hourly_plays[hour] += 1;

        song_counts
            .entry(clean_song.video_id.clone())
            .and_modify(|(_, c)| *c += 1)
            .or_insert((clean_song.clone(), 1));

        for a in clean_song.artists.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            *artist_counts.entry(a.to_owned()).or_insert(0) += 1;
        }

        if let Some(alb) = &clean_song.album {
            if !alb.trim().is_empty() {
                album_counts.entry(alb.clone()).and_modify(|(_, _, c)| *c += 1).or_insert((
                    clean_song.artists.clone(),
                    clean_song.thumbnail.clone(),
                    1,
                ));
            }
        }

        if recent_plays.len() < 30 {
            recent_plays.push(RecentPlayItem { played_at, song: clean_song });
        }
    }

    let unique_tracks = song_counts.len();
    let unique_artists = artist_counts.len();

    let mut top_songs: Vec<_> = song_counts
        .into_values()
        .map(|(song, play_count)| TopSongStat { song, play_count })
        .collect();
    top_songs.sort_by(|a, b| b.play_count.cmp(&a.play_count));
    top_songs.truncate(50);

    let mut top_artists: Vec<_> = artist_counts
        .into_iter()
        .map(|(name, play_count)| TopArtistStat { name, play_count })
        .collect();
    top_artists.sort_by(|a, b| b.play_count.cmp(&a.play_count));
    top_artists.truncate(30);

    let mut top_albums: Vec<_> = album_counts
        .into_iter()
        .map(|(name, (artist, thumbnail, play_count))| TopAlbumStat {
            name,
            artist,
            thumbnail,
            play_count,
        })
        .collect();
    top_albums.sort_by(|a, b| b.play_count.cmp(&a.play_count));
    top_albums.truncate(30);

    Ok(LocalStats {
        total_plays,
        total_duration_secs,
        unique_tracks,
        unique_artists,
        top_songs,
        top_artists,
        top_albums,
        hourly_plays,
        recent_plays,
    })
}

/// What `track` would scrobble as under `config` (the Scrobbling tab's unsaved state, as JSON).
#[tauri::command]
pub async fn lastfm_preview(
    config: String,
    track: crate::lastfm::Track,
) -> crate::lastfm::Resolved {
    crate::lastfm::resolve(&track, &crate::lastfm::ScrobbleConfig::parse(&config))
}

// --- Spotify account linking (Developer API & psst-style) -----------------------------------

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct SpotifyAccountStatus {
    pub linked: bool,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub product: Option<String>,
    pub avatar_url: Option<String>,
    pub auth_type: Option<String>,
}

fn extract_query_param(req: &str, key: &str) -> Option<String> {
    let line = req.lines().next()?;
    let path = line.split_whitespace().nth(1)?;
    let query = path.split_once('?')?;
    for pair in query.1.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(urlencoding::decode(v).unwrap_or_else(|_| v.into()).to_string());
            }
        }
    }
    None
}

fn extract_code_from_query(req: &str) -> Option<String> {
    extract_query_param(req, "code")
}

fn generate_pkce_pair() -> (String, String) {
    use base64::Engine;
    use sha2::{Digest, Sha256};

    let mut bytes = [0u8; 48];
    for b in &mut bytes {
        *b = rand::random::<u8>();
    }
    let verifier = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);

    let mut hasher = Sha256::new();
    hasher.update(verifier.as_bytes());
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(hasher.finalize());

    (verifier, challenge)
}

async fn exchange_spotify_code(
    client_id: &str,
    client_secret: Option<&str>,
    code: &str,
    redirect_uri: &str,
    code_verifier: Option<&str>,
) -> Result<(String, String, u64), String> {
    let client = crate::http::client();
    let mut params = vec![
        ("grant_type", "authorization_code".to_string()),
        ("code", code.to_string()),
        ("redirect_uri", redirect_uri.to_string()),
        ("client_id", client_id.to_string()),
    ];
    if let Some(verifier) = code_verifier.filter(|v| !v.trim().is_empty()) {
        params.push(("code_verifier", verifier.trim().to_string()));
    }

    let mut req = client.post("https://accounts.spotify.com/api/token").form(&params);

    if let Some(secret) = client_secret.filter(|s| !s.trim().is_empty()) {
        req = req.basic_auth(client_id, Some(secret.trim()));
    }

    let res =
        req.send().await.map_err(|e| format!("Network error exchanging Spotify code: {e}"))?;

    if !res.status().is_success() {
        let err_body = res.text().await.unwrap_or_default();
        return Err(format!("Spotify token exchange failed: {err_body}"));
    }

    let json: serde_json::Value =
        res.json().await.map_err(|e| format!("Failed to parse token response: {e}"))?;

    let access_token = json["access_token"]
        .as_str()
        .ok_or_else(|| "Missing access_token in Spotify response".to_string())?
        .to_string();

    let refresh_token = json["refresh_token"]
        .as_str()
        .ok_or_else(|| "Missing refresh_token in Spotify response".to_string())?
        .to_string();

    let expires_in = json["expires_in"].as_u64().unwrap_or(3600);

    Ok((access_token, refresh_token, expires_in))
}

async fn fetch_and_save_spotify_profile(
    state: &AppState,
    access_token: &str,
    refresh_token: &str,
    expires_in: u64,
    client_id: &str,
    client_secret: &str,
) -> Result<SpotifyAccountStatus, String> {
    let client = crate::http::client();
    let me_res = client
        .get("https://api.spotify.com/v1/me")
        .header("Authorization", format!("Bearer {access_token}"))
        .send()
        .await
        .map_err(|e| format!("Failed to fetch Spotify profile: {e}"))?;

    let (username, display_name, product, avatar_url) = if me_res.status().is_success() {
        let me_json: serde_json::Value = me_res.json().await.unwrap_or_default();
        let user_id = me_json["id"].as_str().map(|s| s.to_string());
        let name = me_json["display_name"].as_str().map(|s| s.to_string());
        let prod = me_json["product"].as_str().map(|s| s.to_string());
        let avatar = me_json["images"]
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|img| img["url"].as_str())
            .map(|s| s.to_string());
        (user_id, name, prod, avatar)
    } else {
        (Some("Spotify User".to_string()), Some("Spotify User".to_string()), None, None)
    };

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let _ = state.db.set_setting("spotify_auth_type", "dev_api");
    let _ = state.db.set_setting("spotify_client_id", client_id);
    let _ = state.db.set_setting("spotify_client_secret", client_secret);
    let _ = state.db.set_setting("spotify_access_token", access_token);
    let _ = state.db.set_setting("spotify_refresh_token", refresh_token);
    let _ = state.db.set_setting("spotify_token_expires_at", &(now + expires_in).to_string());
    let _ = state.db.set_setting("spotify_user", &username.clone().unwrap_or_default());
    let _ = state.db.set_setting("spotify_display_name", &display_name.clone().unwrap_or_default());
    if let Some(ref av) = avatar_url {
        let _ = state.db.set_setting("spotify_avatar", av);
    }
    if let Some(ref pr) = product {
        let _ = state.db.set_setting("spotify_product", pr);
    }

    Ok(SpotifyAccountStatus {
        linked: true,
        username,
        display_name,
        product,
        avatar_url,
        auth_type: Some("dev_api".to_string()),
    })
}

#[tauri::command]
pub async fn spotify_start_dev_auth(
    app: tauri::AppHandle,
    state: St<'_>,
    client_id: String,
    client_secret: Option<String>,
) -> Result<String, String> {
    let clean_id = client_id.trim().to_string();
    let clean_secret = client_secret.as_deref().unwrap_or("").trim().to_string();
    if clean_id.is_empty() {
        return Err("Client ID cannot be empty".to_string());
    }

    let (code_verifier, code_challenge) = generate_pkce_pair();
    let oauth_state = {
        use base64::Engine;
        let mut bytes = [0u8; 24];
        for b in &mut bytes {
            *b = rand::random::<u8>();
        }
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
    };
    let redirect_uri = "http://127.0.0.1:8888/callback";
    let scopes = "user-read-private user-read-email user-library-read user-library-modify playlist-read-private playlist-read-collaborative playlist-modify-public playlist-modify-private streaming user-read-playback-state user-modify-playback-state user-read-currently-playing";
    let auth_url = format!(
        "https://accounts.spotify.com/authorize?client_id={}&response_type=code&redirect_uri={}&code_challenge_method=S256&code_challenge={}&scope={}&state={}&show_dialog=true",
        urlencoding::encode(&clean_id),
        urlencoding::encode(redirect_uri),
        urlencoding::encode(&code_challenge),
        urlencoding::encode(scopes),
        urlencoding::encode(&oauth_state)
    );

    let _ = state.db.set_setting("spotify_pending_client_id", &clean_id);
    let _ = state.db.set_setting("spotify_pending_client_secret", &clean_secret);
    let _ = state.db.set_setting("spotify_pending_code_verifier", &code_verifier);

    let cid = clean_id.clone();
    let csec = clean_secret.clone();
    let cver = code_verifier.clone();
    let expected_state = oauth_state;
    let app_clone = app.clone();
    let state_clone = state.inner().clone();

    tokio::spawn(async move {
        let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:8888").await else {
            tracing::warn!("Could not bind to 127.0.0.1:8888 for Spotify OAuth callback");
            return;
        };

        if let Ok(Ok((mut stream, _))) =
            tokio::time::timeout(std::time::Duration::from_secs(300), listener.accept()).await
        {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);

            let received_state = extract_query_param(&req, "state");
            let state_ok = received_state.as_deref() == Some(expected_state.as_str());
            if let (true, Some(code)) = (state_ok, extract_code_from_query(&req)) {
                let html = "<!DOCTYPE html><html><body style=\"font-family:system-ui,-apple-system,sans-serif;background:#0d0d11;color:#fff;display:flex;align-items:center;justify-content:center;height:100vh;margin:0;\"><div style=\"text-align:center;padding:2.5rem;background:#18181f;border-radius:16px;border:1px solid rgba(255,255,255,0.1);max-width:400px;\"><div style=\"font-size:44px;margin-bottom:12px;\">✨</div><h1 style=\"color:#1ed760;margin:0 0 8px 0;font-size:22px;\">Linked with Nocturne!</h1><p style=\"color:#a1a1aa;margin:0;font-size:14px;line-height:1.5;\">Spotify authorization succeeded. You can safely close this tab and head back to Nocturne.</p></div><script>setTimeout(function(){ window.close(); }, 1200);</script></body></html>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    html.len(),
                    html
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.flush().await;

                if let Ok((access_token, refresh_token, expires_in)) =
                    exchange_spotify_code(&cid, Some(&csec), &code, redirect_uri, Some(&cver)).await
                {
                    if let Ok(status) = fetch_and_save_spotify_profile(
                        &state_clone,
                        &access_token,
                        &refresh_token,
                        expires_in,
                        &cid,
                        &csec,
                    )
                    .await
                    {
                        let _ = app_clone.emit("spotify-linked", status);
                    }
                }
            } else {
                let html = "<!DOCTYPE html><html><body style=\"background:#0d0d11;color:#fff;padding:2rem;\"><h2>Authorization failed or cancelled</h2></body></html>";
                let resp = format!(
                    "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    html.len(),
                    html
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.flush().await;
            }
        }
    });

    let _ = crate::lastfm::open_browser(&auth_url);
    Ok(auth_url)
}

#[tauri::command]
pub async fn spotify_complete_dev_auth(
    app: tauri::AppHandle,
    state: St<'_>,
    client_id: String,
    client_secret: Option<String>,
    code_or_url: String,
) -> Result<SpotifyAccountStatus, String> {
    let mut clean_id = client_id.trim().to_string();
    if clean_id.is_empty() {
        clean_id = state.db.get_setting("spotify_pending_client_id").unwrap_or_default();
    }
    if clean_id.is_empty() {
        return Err("Client ID cannot be empty".to_string());
    }

    let mut clean_secret = client_secret.as_deref().unwrap_or("").trim().to_string();
    if clean_secret.is_empty() {
        clean_secret = state.db.get_setting("spotify_pending_client_secret").unwrap_or_default();
    }

    let pending_verifier = state.db.get_setting("spotify_pending_code_verifier");

    let input = code_or_url.trim();
    let code = if input.contains("code=") {
        input.split("code=").nth(1).and_then(|c| c.split('&').next()).unwrap_or(input)
    } else {
        input
    };

    let redirect_uri = "http://127.0.0.1:8888/callback";
    let (access_token, refresh_token, expires_in) = exchange_spotify_code(
        &clean_id,
        Some(&clean_secret),
        code,
        redirect_uri,
        pending_verifier.as_deref(),
    )
    .await?;

    let status = fetch_and_save_spotify_profile(
        &state,
        &access_token,
        &refresh_token,
        expires_in,
        &clean_id,
        &clean_secret,
    )
    .await?;

    let _ = app.emit("spotify-linked", status.clone());
    Ok(status)
}

#[tauri::command]
pub async fn spotify_link(state: St<'_>, sp_dc: String) -> Result<SpotifyAccountStatus, String> {
    let clean_sp_dc = sp_dc.trim().to_string();
    if clean_sp_dc.is_empty() {
        return Err("sp_dc cookie cannot be empty".to_string());
    }

    let client = crate::http::client();
    let token_res = client
        .get("https://open.spotify.com/get_access_token?reason=transport&productType=web_player")
        .header("Cookie", format!("sp_dc={clean_sp_dc}"))
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .send()
        .await
        .map_err(|e| format!("Failed to connect to Spotify: {e}"))?;

    if !token_res.status().is_success() {
        return Err(
            "Spotify has blocked legacy cookie access (HTTP 403 Forbidden). Please use the Spotify Developer API tab with your Client ID to link your account."
                .to_string(),
        );
    }

    let token_json: serde_json::Value = token_res
        .json()
        .await
        .map_err(|e| format!("Failed to parse Spotify token response: {e}"))?;

    let access_token = token_json["accessToken"]
        .as_str()
        .or_else(|| token_json["token"].as_str())
        .ok_or_else(|| "Could not extract access token from Spotify response".to_string())?;

    let me_res = client
        .get("https://api.spotify.com/v1/me")
        .header("Authorization", format!("Bearer {access_token}"))
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .send()
        .await
        .map_err(|e| format!("Failed to fetch Spotify profile: {e}"))?;

    let (username, display_name, product, avatar_url) = if me_res.status().is_success() {
        let me_json: serde_json::Value = me_res.json().await.unwrap_or_default();
        let user_id = me_json["id"].as_str().map(|s| s.to_string());
        let name = me_json["display_name"].as_str().map(|s| s.to_string());
        let prod = me_json["product"].as_str().map(|s| s.to_string());
        let avatar = me_json["images"]
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|img| img["url"].as_str())
            .map(|s| s.to_string());
        (user_id, name, prod, avatar)
    } else {
        (Some("Spotify User".to_string()), Some("Spotify User".to_string()), None, None)
    };

    let _ = state.db.set_setting("spotify_auth_type", "sp_dc");
    let _ = state.db.set_setting("spotify_sp_dc", &clean_sp_dc);
    let _ = state.db.set_setting("spotify_user", &username.clone().unwrap_or_default());
    let _ = state.db.set_setting("spotify_display_name", &display_name.clone().unwrap_or_default());
    if let Some(ref av) = avatar_url {
        let _ = state.db.set_setting("spotify_avatar", av);
    }
    if let Some(ref pr) = product {
        let _ = state.db.set_setting("spotify_product", pr);
    }

    Ok(SpotifyAccountStatus {
        linked: true,
        username,
        display_name,
        product,
        avatar_url,
        auth_type: Some("sp_dc".to_string()),
    })
}

#[tauri::command]
pub async fn spotify_status(state: St<'_>) -> Result<SpotifyAccountStatus, String> {
    let auth_type = state.db.get_setting("spotify_auth_type");
    let is_dev_linked = auth_type.as_deref() == Some("dev_api")
        && state
            .db
            .get_setting("spotify_refresh_token")
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);

    let sp_dc = state.db.get_setting("spotify_sp_dc");
    let is_sp_dc_linked = sp_dc.map(|s| !s.trim().is_empty()).unwrap_or(false);

    if is_dev_linked || is_sp_dc_linked {
        return Ok(SpotifyAccountStatus {
            linked: true,
            username: state.db.get_setting("spotify_user"),
            display_name: state.db.get_setting("spotify_display_name"),
            product: state.db.get_setting("spotify_product"),
            avatar_url: state.db.get_setting("spotify_avatar"),
            auth_type: if is_dev_linked {
                Some("dev_api".to_string())
            } else {
                Some("sp_dc".to_string())
            },
        });
    }

    Ok(SpotifyAccountStatus {
        linked: false,
        username: None,
        display_name: None,
        product: None,
        avatar_url: None,
        auth_type: None,
    })
}

#[tauri::command]
pub async fn spotify_unlink(state: St<'_>) -> Result<(), String> {
    let _ = state.db.set_setting("spotify_auth_type", "");
    let _ = state.db.set_setting("spotify_client_id", "");
    let _ = state.db.set_setting("spotify_client_secret", "");
    let _ = state.db.set_setting("spotify_access_token", "");
    let _ = state.db.set_setting("spotify_refresh_token", "");
    let _ = state.db.set_setting("spotify_token_expires_at", "");
    let _ = state.db.set_setting("spotify_sp_dc", "");
    let _ = state.db.set_setting("spotify_user", "");
    let _ = state.db.set_setting("spotify_display_name", "");
    let _ = state.db.set_setting("spotify_avatar", "");
    let _ = state.db.set_setting("spotify_product", "");
    let _ = state.db.set_setting("spotify_pending_client_id", "");
    let _ = state.db.set_setting("spotify_pending_client_secret", "");
    let _ = state.db.set_setting("spotify_pending_code_verifier", "");
    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct SpotifyPlaylistSummary {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub thumbnail: Option<String>,
    pub track_count: Option<u32>,
    pub url: String,
}

pub(crate) async fn refresh_spotify_dev_token_from_db(
    db: &crate::db::Db,
) -> Result<String, String> {
    let client_id = db.get_setting("spotify_client_id").unwrap_or_default();
    let client_secret = db.get_setting("spotify_client_secret").unwrap_or_default();
    let refresh_token = db.get_setting("spotify_refresh_token").unwrap_or_default();

    if refresh_token.is_empty() || client_id.is_empty() {
        return Err("Spotify Developer credentials missing or expired. Please re-link in profile."
            .to_string());
    }

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let client = crate::http::client();
    let params = [
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token.as_str()),
        ("client_id", client_id.as_str()),
    ];

    let mut req = client.post("https://accounts.spotify.com/api/token").form(&params);

    if !client_secret.trim().is_empty() {
        req = req.basic_auth(&client_id, Some(&client_secret));
    }

    let res =
        req.send().await.map_err(|e| format!("Network error refreshing Spotify token: {e}"))?;

    if !res.status().is_success() {
        let err_txt = res.text().await.unwrap_or_default();
        return Err(format!("Spotify token refresh failed: {err_txt}"));
    }

    let json: serde_json::Value =
        res.json().await.map_err(|e| format!("Failed to parse token response: {e}"))?;
    let new_access = json["access_token"]
        .as_str()
        .ok_or("Missing access_token in refresh response")?
        .to_string();
    let expires_in = json["expires_in"].as_u64().unwrap_or(3600);

    let _ = db.set_setting("spotify_access_token", &new_access);
    let _ = db.set_setting("spotify_token_expires_at", &(now + expires_in).to_string());
    if let Some(new_refresh) = json["refresh_token"].as_str() {
        let _ = db.set_setting("spotify_refresh_token", new_refresh);
    }

    Ok(new_access)
}

async fn refresh_spotify_dev_token(state: &AppState) -> Result<String, String> {
    refresh_spotify_dev_token_from_db(&state.db).await
}

pub(crate) async fn get_spotify_token_from_db(db: &crate::db::Db) -> Result<String, String> {
    let auth_type = db.get_setting("spotify_auth_type").unwrap_or_default();
    if auth_type == "dev_api" {
        let access_token = db.get_setting("spotify_access_token").unwrap_or_default();
        let expires_at: u64 =
            db.get_setting("spotify_token_expires_at").and_then(|s| s.parse().ok()).unwrap_or(0);

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        if !access_token.is_empty() && expires_at > now + 60 {
            return Ok(access_token);
        }

        return refresh_spotify_dev_token_from_db(db).await;
    }

    let cookie = db.get_setting("spotify_sp_dc").unwrap_or_default();
    let clean = cookie.trim();
    if clean.is_empty() {
        return Err(
            "Spotify account is not linked. Please connect via Spotify Developer App or sp_dc."
                .to_string(),
        );
    }
    let client = crate::http::client();
    let token_res = client
        .get("https://open.spotify.com/get_access_token?reason=transport&productType=web_player")
        .header("Cookie", format!("sp_dc={clean}"))
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .send()
        .await
        .map_err(|e| format!("Spotify token network error: {e}"))?;

    if !token_res.status().is_success() {
        return Err("Spotify token request rejected. Your sp_dc cookie may be expired.".to_string());
    }

    let token_json: serde_json::Value = token_res
        .json()
        .await
        .map_err(|e| format!("Failed to parse Spotify token response: {e}"))?;

    let access_token = token_json["accessToken"]
        .as_str()
        .or_else(|| token_json["token"].as_str())
        .ok_or_else(|| "Could not extract access token from Spotify response".to_string())?;

    Ok(access_token.to_string())
}

async fn get_spotify_token(state: &AppState) -> Result<String, String> {
    get_spotify_token_from_db(&state.db).await
}

#[tauri::command]
pub async fn spotify_get_playlists(state: St<'_>) -> Result<Vec<SpotifyPlaylistSummary>, String> {
    let token = get_spotify_token(&state).await?;
    let client = crate::http::client();
    let mut res = client
        .get("https://api.spotify.com/v1/me/playlists?limit=50")
        .header("Authorization", format!("Bearer {token}"))
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .send()
        .await
        .map_err(|e| format!("Failed to fetch Spotify playlists: {e}"))?;

    if res.status() == reqwest::StatusCode::UNAUTHORIZED {
        if let Ok(new_token) = refresh_spotify_dev_token(&state).await {
            if let Ok(retry_res) = client
                .get("https://api.spotify.com/v1/me/playlists?limit=50")
                .header("Authorization", format!("Bearer {new_token}"))
                .header(
                    "User-Agent",
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
                )
                .send()
                .await
            {
                res = retry_res;
            }
        }
    }

    if !res.status().is_success() {
        return Err(format!("Spotify API returned status {}", res.status()));
    }

    let json: serde_json::Value =
        res.json().await.map_err(|e| format!("Failed to parse Spotify playlists: {e}"))?;

    let mut playlists = Vec::new();
    if let Some(items) = json["items"].as_array() {
        for item in items {
            let id = match item["id"].as_str() {
                Some(id) if !id.is_empty() => id.to_string(),
                _ => continue,
            };
            let title = item["name"].as_str().unwrap_or("Untitled Playlist").to_string();
            let track_count = item["items"]["total"]
                .as_u64()
                .or_else(|| item["items"]["total"].as_str().and_then(|s| s.parse::<u64>().ok()))
                .or_else(|| item["tracks"]["total"].as_u64())
                .or_else(|| item["tracks"]["total"].as_str().and_then(|s| s.parse::<u64>().ok()))
                .or_else(|| item["total_tracks"].as_u64())
                .or_else(|| item["total_tracks"].as_str().and_then(|s| s.parse::<u64>().ok()))
                .or_else(|| item["tracks_total"].as_u64())
                .or_else(|| item["item_count"].as_u64())
                .or_else(|| item["tracks"]["items"].as_array().map(|a| a.len() as u64))
                .or_else(|| item["items"]["items"].as_array().map(|a| a.len() as u64))
                .map(|c| c as u32);

            let owner = item["owner"]["display_name"]
                .as_str()
                .or_else(|| item["owner"]["id"].as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Spotify");

            let subtitle = match track_count {
                Some(count) if count > 0 => Some(format!(
                    "{count} {} • {owner}",
                    if count == 1 { "track" } else { "tracks" }
                )),
                _ => Some(owner.to_string()),
            };
            let thumbnail = item["images"]
                .as_array()
                .and_then(|arr| arr.first())
                .and_then(|img| img["url"].as_str())
                .map(|u| u.to_string());
            let url = item["external_urls"]["spotify"].as_str().unwrap_or_default().to_string();

            playlists.push(SpotifyPlaylistSummary {
                id,
                title,
                subtitle,
                thumbnail,
                track_count,
                url,
            });
        }
    }

    Ok(playlists)
}

pub fn clean_spotify_id(raw: &str) -> String {
    let mut s = raw.trim();
    if let Some(rest) = s.strip_prefix("sp_") {
        s = rest;
    }
    if let Some(rest) = s.strip_prefix("spotify:playlist:") {
        s = rest;
    }
    if let Some(pos) = s.find("open.spotify.com") {
        let path = &s[pos..];
        if let Some(pl_pos) = path.find("/playlist/") {
            s = &path[pl_pos + "/playlist/".len()..];
        }
    }
    if let Some(q_pos) = s.find('?') {
        s = &s[..q_pos];
    }
    if let Some(slash_pos) = s.find('/') {
        s = &s[..slash_pos];
    }
    s.trim().to_string()
}

#[derive(Debug, Clone)]
pub struct ExtractedSpotifyTrack {
    pub id: String,
    pub name: String,
    pub artists: String,
    pub album: Option<String>,
    pub duration_ms: u64,
    pub thumbnail: Option<String>,
    pub preview_url: String,
    pub explicit: bool,
}

#[derive(Debug, Clone)]
pub struct ExtractedSpotifyPlaylist {
    pub title: String,
    pub subtitle: Option<String>,
    pub description: Option<String>,
    pub thumbnail: Option<String>,
    pub collaborative: bool,
    pub tracks: Vec<ExtractedSpotifyTrack>,
    pub owner_id: Option<String>,
}

pub async fn fetch_spotify_liked_tracks(
    state: &Arc<AppState>,
    offset: u32,
    limit: u32,
) -> Result<ExtractedSpotifyPlaylist, String> {
    let client = crate::http::client();
    let mut token = get_spotify_token(state).await?;
    let lim = limit.min(50).max(1);

    let mut res = client
        .get(format!("https://api.spotify.com/v1/me/tracks?limit={lim}&offset={offset}"))
        .header("Authorization", format!("Bearer {token}"))
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .send()
        .await
        .map_err(|e| format!("Failed to request Spotify liked songs: {e}"))?;

    if res.status() == reqwest::StatusCode::UNAUTHORIZED {
        if let Ok(new_tok) = refresh_spotify_dev_token(state).await {
            token = new_tok;
            res = client
                .get(format!("https://api.spotify.com/v1/me/tracks?limit={lim}&offset={offset}"))
                .header("Authorization", format!("Bearer {token}"))
                .header(
                    "User-Agent",
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
                )
                .send()
                .await
                .map_err(|e| format!("Failed to request Spotify liked songs: {e}"))?;
        }
    }

    if !res.status().is_success() {
        let err_txt = res.text().await.unwrap_or_default();
        return Err(format!("Spotify returned error for liked songs: {err_txt}"));
    }

    let json: serde_json::Value =
        res.json().await.map_err(|e| format!("Failed to parse Spotify liked songs: {e}"))?;

    let total = json["total"].as_u64().unwrap_or(0);
    let mut tracks = Vec::new();
    let mut first_thumb = None;

    if let Some(items) = json["items"].as_array() {
        for item in items {
            let t = &item["track"];
            let id = t["id"].as_str().unwrap_or_default().to_string();
            if id.is_empty() {
                continue;
            }
            let name = t["name"].as_str().unwrap_or("Unknown Title").to_string();
            let artists = t["artists"]
                .as_array()
                .map(|arr| {
                    arr.iter().filter_map(|a| a["name"].as_str()).collect::<Vec<_>>().join(", ")
                })
                .unwrap_or_else(|| "Unknown Artist".to_string());
            let album = t["album"]["name"].as_str().map(|s| s.to_string());
            let thumbnail = t["album"]["images"]
                .as_array()
                .and_then(|arr| arr.first())
                .and_then(|img| img["url"].as_str())
                .map(|s| s.to_string());
            if first_thumb.is_none() && thumbnail.is_some() {
                first_thumb = thumbnail.clone();
            }
            let duration_ms = t["duration_ms"].as_u64().unwrap_or(0);
            let preview_url = t["preview_url"].as_str().unwrap_or_default().to_string();
            let explicit = t["explicit"].as_bool().unwrap_or(false);

            tracks.push(ExtractedSpotifyTrack {
                id,
                name,
                artists,
                album,
                duration_ms,
                thumbnail,
                preview_url,
                explicit,
            });
        }
    }

    let my_user = state.db.get_setting("spotify_user").unwrap_or_default();
    let subtitle = Some(format!("{total} {} • Spotify", if total == 1 { "song" } else { "songs" }));

    Ok(ExtractedSpotifyPlaylist {
        title: "Liked Songs".to_string(),
        subtitle,
        description: Some("Your saved and liked tracks on Spotify".to_string()),
        thumbnail: first_thumb,
        collaborative: false,
        tracks,
        owner_id: Some(my_user),
    })
}

pub async fn fetch_spotify_playlist_info(
    state: &Arc<AppState>,
    raw_id: &str,
) -> Result<ExtractedSpotifyPlaylist, String> {
    let clean_id = clean_spotify_id(raw_id);
    if clean_id.is_empty() {
        return Err("Invalid Spotify playlist ID".to_string());
    }
    if clean_id == "liked"
        || clean_id == "sp_liked"
        || clean_id == "spotify:liked"
        || clean_id == "saved"
    {
        return fetch_spotify_liked_tracks(state, 0, 50).await;
    }

    let client = crate::http::client();

    // 1. Try Spotify Web API first if token is available
    if let Ok(mut token) = get_spotify_token(state).await {
        let mut pl_res = client
            .get(format!("https://api.spotify.com/v1/playlists/{clean_id}"))
            .header("Authorization", format!("Bearer {token}"))
            .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
            .send()
            .await;

        if let Ok(ref res) = pl_res {
            if res.status() == reqwest::StatusCode::UNAUTHORIZED {
                if let Ok(new_tok) = refresh_spotify_dev_token(state).await {
                    token = new_tok;
                    pl_res = client
                        .get(format!("https://api.spotify.com/v1/playlists/{clean_id}"))
                        .header("Authorization", format!("Bearer {token}"))
                        .header(
                            "User-Agent",
                            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
                        )
                        .send()
                        .await;
                }
            }
        }

        if let Ok(res) = pl_res {
            if res.status().is_success() {
                if let Ok(pl_json) = res.json::<serde_json::Value>().await {
                    let title = pl_json["name"].as_str().unwrap_or("Spotify Playlist").to_string();
                    let description = pl_json["description"].as_str().map(|s| s.to_string());
                    let owner_id = pl_json["owner"]["id"].as_str().map(|s| s.to_string());
                    let owner =
                        pl_json["owner"]["display_name"].as_str().unwrap_or("Spotify").to_string();
                    let thumbnail = pl_json["images"]
                        .as_array()
                        .and_then(|arr| arr.first())
                        .and_then(|img| img["url"].as_str())
                        .map(|u| u.to_string());
                    let collaborative = pl_json["collaborative"].as_bool().unwrap_or(false);

                    // Fetch playlist items via /items (Spotify's current endpoint)
                    let mut items_res = client
                        .get(format!(
                            "https://api.spotify.com/v1/playlists/{clean_id}/items?limit=100"
                        ))
                        .header("Authorization", format!("Bearer {token}"))
                        .header(
                            "User-Agent",
                            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
                        )
                        .send()
                        .await;

                    if let Ok(ref ir) = items_res {
                        if ir.status() == reqwest::StatusCode::UNAUTHORIZED {
                            if let Ok(new_tok) = refresh_spotify_dev_token(state).await {
                                token = new_tok;
                                items_res = client
                                    .get(format!("https://api.spotify.com/v1/playlists/{clean_id}/items?limit=100"))
                                    .header("Authorization", format!("Bearer {token}"))
                                    .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
                                    .send()
                                    .await;
                            }
                        }
                    }

                    let mut tracks = Vec::new();
                    if let Ok(ir) = items_res {
                        if ir.status().is_success() {
                            if let Ok(items_json) = ir.json::<serde_json::Value>().await {
                                if let Some(items_arr) = items_json["items"].as_array() {
                                    for entry in items_arr {
                                        let track = if entry["item"].is_object() {
                                            &entry["item"]
                                        } else {
                                            &entry["track"]
                                        };
                                        let track_id =
                                            track["id"].as_str().unwrap_or_default().to_string();
                                        let name =
                                            track["name"].as_str().unwrap_or_default().to_string();
                                        if name.is_empty() {
                                            continue;
                                        }
                                        let mut artists_vec = Vec::new();
                                        if let Some(arr) = track["artists"].as_array() {
                                            for a in arr {
                                                if let Some(aname) = a["name"].as_str() {
                                                    artists_vec.push(aname);
                                                }
                                            }
                                        }
                                        let artists = artists_vec.join(", ");
                                        let album =
                                            track["album"]["name"].as_str().map(|s| s.to_string());
                                        let duration_ms =
                                            track["duration_ms"].as_u64().unwrap_or(0);
                                        let track_thumb = track["album"]["images"]
                                            .as_array()
                                            .and_then(|arr| arr.first())
                                            .and_then(|img| img["url"].as_str())
                                            .map(|u| u.to_string());
                                        let preview_url = track["preview_url"]
                                            .as_str()
                                            .unwrap_or_default()
                                            .to_string();
                                        let explicit = track["explicit"].as_bool().unwrap_or(false);

                                        tracks.push(ExtractedSpotifyTrack {
                                            id: track_id,
                                            name,
                                            artists,
                                            album,
                                            duration_ms,
                                            thumbnail: track_thumb,
                                            preview_url,
                                            explicit,
                                        });
                                    }
                                }
                            }
                        }
                    }

                    if !tracks.is_empty() {
                        let subtitle = Some(format!("{} songs • {owner} (Spotify)", tracks.len()));
                        return Ok(ExtractedSpotifyPlaylist {
                            title,
                            subtitle,
                            description,
                            thumbnail,
                            collaborative,
                            tracks,
                            owner_id,
                        });
                    }
                }
            }
        }
    }

    // 2. Fallback: Fetch via Spotify embed scraper (works for public, editorial, followed, & shared playlists without API 403 restrictions)
    let embed_url = format!("https://open.spotify.com/embed/playlist/{clean_id}");
    let embed_res = client
        .get(&embed_url)
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36")
        .send()
        .await;

    if let Ok(res) = embed_res {
        if res.status().is_success() {
            if let Ok(html) = res.text().await {
                if let Some(start) =
                    html.find("<script id=\"__NEXT_DATA__\" type=\"application/json\">")
                {
                    let json_start =
                        start + "<script id=\"__NEXT_DATA__\" type=\"application/json\">".len();
                    if let Some(end) = html[json_start..].find("</script>") {
                        let json_str = &html[json_start..json_start + end];
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(json_str) {
                            let entity = &json["props"]["pageProps"]["state"]["data"]["entity"];
                            let title = entity["name"]
                                .as_str()
                                .or_else(|| entity["title"].as_str())
                                .unwrap_or("Spotify Playlist")
                                .to_string();
                            let subtitle = entity["subtitle"].as_str().map(|s| s.to_string());
                            let thumbnail = entity["coverArt"]["sources"]
                                .as_array()
                                .and_then(|arr| arr.first())
                                .and_then(|img| img["url"].as_str())
                                .map(|u| u.to_string());

                            let mut tracks = Vec::new();
                            if let Some(track_list) = entity["trackList"].as_array() {
                                for t in track_list {
                                    let uri = t["uri"].as_str().unwrap_or_default();
                                    let track_id = uri
                                        .strip_prefix("spotify:track:")
                                        .unwrap_or(uri)
                                        .to_string();
                                    let name = t["title"].as_str().unwrap_or_default().to_string();
                                    if name.is_empty() {
                                        continue;
                                    }
                                    let artists =
                                        t["subtitle"].as_str().unwrap_or_default().to_string();
                                    let duration_ms = t["duration"].as_u64().unwrap_or(0);
                                    let preview_url = t["audioPreview"]["url"]
                                        .as_str()
                                        .unwrap_or_default()
                                        .to_string();
                                    let explicit = t["isExplicit"].as_bool().unwrap_or(false);

                                    tracks.push(ExtractedSpotifyTrack {
                                        id: track_id,
                                        name,
                                        artists,
                                        album: None,
                                        duration_ms,
                                        thumbnail: thumbnail.clone(),
                                        preview_url,
                                        explicit,
                                    });
                                }
                            }

                            if !tracks.is_empty() || !title.is_empty() {
                                let subtitle_text = subtitle
                                    .map(|s| format!("{} songs • {s} (Spotify)", tracks.len()))
                                    .unwrap_or_else(|| format!("{} songs • Spotify", tracks.len()));
                                return Ok(ExtractedSpotifyPlaylist {
                                    title,
                                    subtitle: Some(subtitle_text),
                                    description: None,
                                    thumbnail,
                                    collaborative: false,
                                    tracks,
                                    owner_id: None,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    Err(format!(
        "Unable to fetch Spotify playlist '{clean_id}'. Please make sure the playlist is public or your Spotify account is connected."
    ))
}

pub async fn get_spotify_playlist_page(
    state: &Arc<AppState>,
    spotify_playlist_id: &str,
) -> Result<PlaylistPage, String> {
    let playlist_info = fetch_spotify_playlist_info(state, spotify_playlist_id).await?;

    let mut items = Vec::new();
    for t in playlist_info.tracks {
        let duration = if t.duration_ms > 0 {
            let total_secs = t.duration_ms / 1000;
            let mins = total_secs / 60;
            let secs = total_secs % 60;
            Some(format!("{mins}:{secs:02}"))
        } else {
            None
        };

        let search_query = format!("{} {}", t.name, t.artists);
        let video_id = format!(
            "SP:{}:{}:{}",
            t.id,
            urlencoding::encode(&search_query),
            urlencoding::encode(&t.preview_url)
        );

        items.push(SongItem {
            video_id,
            title: t.name,
            artists: t.artists,
            artist_id: None,
            artist_runs: Vec::new(),
            album: t.album,
            album_id: None,
            duration,
            play_count: None,
            thumbnail: t.thumbnail,
            set_video_id: None,
            added_by: None,
            added_by_avatar: None,
            rating: None,
            queued_by: None,
            queued: false,
            queued_end: false,
            queued_from: None,
            autoplay: false,
            is_video: false,
            is_upload: false,
            explicit: t.explicit,
        });
    }

    let clean_id = clean_spotify_id(spotify_playlist_id);
    let is_liked = clean_id == "liked" || clean_id == "sp_liked";
    let my_user = state.db.get_setting("spotify_user").unwrap_or_default();
    let is_owned = is_liked
        || (!my_user.is_empty() && playlist_info.owner_id.as_deref() == Some(&my_user))
        || playlist_info.collaborative;

    Ok(PlaylistPage {
        title: Some(playlist_info.title),
        subtitle: playlist_info.subtitle,
        thumbnail: playlist_info.thumbnail.clone(),
        description: playlist_info.description,
        privacy: Some(if is_liked { "PRIVATE".into() } else { "PUBLIC".into() }),
        cover: playlist_info.thumbnail,
        items,
        continuation: None,
        owned: is_owned,
        collaborative: playlist_info.collaborative,
        sort_menu: None,
    })
}

#[tauri::command]
pub async fn spotify_get_playlist(
    state: St<'_>,
    spotify_playlist_id: String,
) -> Result<PlaylistPage, String> {
    get_spotify_playlist_page(&state, &spotify_playlist_id).await
}

#[tauri::command]
pub async fn spotify_get_liked_songs(
    state: St<'_>,
    _offset: Option<u32>,
    _limit: Option<u32>,
) -> Result<PlaylistPage, String> {
    get_spotify_playlist_page(&state, "liked").await
}

#[tauri::command]
pub async fn spotify_transfer_to_ytm(
    app: tauri::AppHandle,
    state: St<'_>,
    spotify_playlist_id: String,
) -> Result<String, String> {
    let playlist_info = fetch_spotify_playlist_info(&state, &spotify_playlist_id).await?;

    let title = if playlist_info.title.is_empty() {
        "Imported Spotify Playlist".to_string()
    } else {
        playlist_info.title
    };
    let desc = playlist_info
        .description
        .unwrap_or_else(|| "Transferred from Spotify to Nocturne / YouTube Music".to_string());

    if playlist_info.tracks.is_empty() {
        return Err(format!("No tracks could be found in Spotify playlist \"{}\"", title));
    }

    let ytm_client = require_login(&state)?;
    let new_ytm_playlist_id = state
        .it
        .create_playlist(ytm_client, &format!("{} (Spotify)", title), Some(&desc), Some("PRIVATE"))
        .await
        .map_err(|e| format!("Failed to create playlist on YouTube Music: {e}"))?;

    let mut added_count = 0;
    for t in playlist_info.tracks {
        let search_query = format!("{} {}", t.name, t.artists);
        if let Ok(results) = state.it.search_songs(ytm_client, &search_query).await {
            if let Some(first) = results.items.first() {
                let _ =
                    state.it.playlist_add(ytm_client, &new_ytm_playlist_id, &first.video_id).await;
                state.db.add_playlist_track(&new_ytm_playlist_id, &first.video_id);
                added_count += 1;
            }
        }
    }

    let _ = app.emit("library-changed", ());
    Ok(format!(
        "Successfully created \"{} (Spotify)\" with {} tracks transferred!",
        title, added_count
    ))
}

pub async fn spotify_add_to_playlist(
    state: &Arc<AppState>,
    spotify_playlist_id: &str,
    video_id: &str,
) -> Result<bool, String> {
    let mut token = get_spotify_token(state).await?;
    let http_client = crate::http::client();
    let clean_id = clean_spotify_id(spotify_playlist_id);

    let (uri, track_id) = if video_id.starts_with("SP:") {
        let parts: Vec<&str> = video_id.split(':').collect();
        let track_id = parts.get(1).copied().unwrap_or(video_id);
        (format!("spotify:track:{track_id}"), track_id.to_string())
    } else {
        let mut query = String::new();
        if let Some(dl) = state.db.get_downloaded_track(video_id) {
            query = format!("{} {}", dl.title, dl.artist);
        } else if let Ok(ytm_client) = metadata_client(state) {
            if let Ok(next) = state.it.next(ytm_client, Some(video_id), None).await {
                if let Some(curr) = next.items.iter().find(|i| i.video_id == video_id) {
                    query = format!("{} {}", curr.title, curr.artists);
                }
            }
        }
        if query.is_empty() {
            query = video_id.to_string();
        }

        let mut search_res = http_client
            .get("https://api.spotify.com/v1/search")
            .query(&[("q", query.as_str()), ("type", "track"), ("limit", "1")])
            .header("Authorization", format!("Bearer {token}"))
            .send()
            .await
            .map_err(|e| format!("Spotify search error: {e}"))?;

        if search_res.status() == reqwest::StatusCode::UNAUTHORIZED {
            if let Ok(new_tok) = refresh_spotify_dev_token(state).await {
                token = new_tok;
                search_res = http_client
                    .get("https://api.spotify.com/v1/search")
                    .query(&[("q", query.as_str()), ("type", "track"), ("limit", "1")])
                    .header("Authorization", format!("Bearer {token}"))
                    .send()
                    .await
                    .map_err(|e| format!("Spotify search error: {e}"))?;
            }
        }

        let s_json: serde_json::Value = search_res.json().await.map_err(|e| e.to_string())?;
        let matched = s_json["tracks"]["items"]
            .as_array()
            .and_then(|a| a.first())
            .ok_or_else(|| format!("Could not find matching track for \"{query}\" on Spotify"))?;
        let u = matched["uri"].as_str().unwrap_or_default().to_string();
        let tid = matched["id"].as_str().unwrap_or_default().to_string();
        (u, tid)
    };

    if clean_id == "liked" || clean_id == "sp_liked" || clean_id == "spotify:liked" {
        let put_url = format!("https://api.spotify.com/v1/me/tracks?ids={track_id}");
        let mut res = http_client
            .put(&put_url)
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Length", "0")
            .send()
            .await
            .map_err(|e| format!("Network error saving track to Spotify Liked Songs: {e}"))?;

        if res.status() == reqwest::StatusCode::UNAUTHORIZED {
            if let Ok(new_tok) = refresh_spotify_dev_token(state).await {
                token = new_tok;
                res = http_client
                    .put(&put_url)
                    .header("Authorization", format!("Bearer {token}"))
                    .header("Content-Length", "0")
                    .send()
                    .await
                    .map_err(|e| {
                        format!("Network error saving track to Spotify Liked Songs: {e}")
                    })?;
            }
        }
        if !res.status().is_success() {
            let err_txt = res.text().await.unwrap_or_default();
            return Err(format!("Spotify rejected saving to Liked Songs: {err_txt}"));
        }
        return Ok(true);
    }

    let body = serde_json::json!({ "uris": [uri] });
    let mut res = http_client
        .post(format!("https://api.spotify.com/v1/playlists/{clean_id}/tracks"))
        .header("Authorization", format!("Bearer {token}"))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Failed to add track to Spotify: {e}"))?;

    if res.status() == reqwest::StatusCode::UNAUTHORIZED {
        if let Ok(new_tok) = refresh_spotify_dev_token(state).await {
            token = new_tok;
            res = http_client
                .post(format!("https://api.spotify.com/v1/playlists/{clean_id}/tracks"))
                .header("Authorization", format!("Bearer {token}"))
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Failed to add track to Spotify: {e}"))?;
        }
    }

    if res.status() == reqwest::StatusCode::FORBIDDEN {
        let err_txt = res.text().await.unwrap_or_default();
        return Err(format!(
            "Spotify rejected write permission (403). Make sure you own this playlist and are linked via Spotify Developer API: {err_txt}"
        ));
    }

    if !res.status().is_success() {
        let err_txt = res.text().await.unwrap_or_default();
        return Err(format!("Spotify add track failed: {err_txt}"));
    }

    Ok(true)
}

pub async fn spotify_remove_from_playlist(
    state: &Arc<AppState>,
    spotify_playlist_id: &str,
    video_id: &str,
) -> Result<(), String> {
    let mut token = get_spotify_token(state).await?;
    let http_client = crate::http::client();
    let clean_id = clean_spotify_id(spotify_playlist_id);

    let (uri, track_id) = if video_id.starts_with("SP:") {
        let parts: Vec<&str> = video_id.split(':').collect();
        let track_id = parts.get(1).copied().unwrap_or(video_id);
        (format!("spotify:track:{track_id}"), track_id.to_string())
    } else {
        (format!("spotify:track:{video_id}"), video_id.to_string())
    };

    if clean_id == "liked" || clean_id == "sp_liked" || clean_id == "spotify:liked" {
        let del_url = format!("https://api.spotify.com/v1/me/tracks?ids={track_id}");
        let mut res = http_client
            .delete(&del_url)
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Length", "0")
            .send()
            .await
            .map_err(|e| format!("Network error removing track from Spotify Liked Songs: {e}"))?;

        if res.status() == reqwest::StatusCode::UNAUTHORIZED {
            if let Ok(new_tok) = refresh_spotify_dev_token(state).await {
                token = new_tok;
                res = http_client
                    .delete(&del_url)
                    .header("Authorization", format!("Bearer {token}"))
                    .header("Content-Length", "0")
                    .send()
                    .await
                    .map_err(|e| {
                        format!("Network error removing track from Spotify Liked Songs: {e}")
                    })?;
            }
        }
        if !res.status().is_success() {
            let err_txt = res.text().await.unwrap_or_default();
            return Err(format!("Spotify rejected removing from Liked Songs: {err_txt}"));
        }
        return Ok(());
    }

    let body = serde_json::json!({
        "tracks": [{ "uri": uri }]
    });

    let mut res = http_client
        .delete(format!("https://api.spotify.com/v1/playlists/{clean_id}/tracks"))
        .header("Authorization", format!("Bearer {token}"))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Failed to remove track from Spotify: {e}"))?;

    if res.status() == reqwest::StatusCode::UNAUTHORIZED {
        if let Ok(new_tok) = refresh_spotify_dev_token(state).await {
            token = new_tok;
            res = http_client
                .delete(format!("https://api.spotify.com/v1/playlists/{clean_id}/tracks"))
                .header("Authorization", format!("Bearer {token}"))
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Failed to remove track from Spotify: {e}"))?;
        }
    }

    if res.status() == reqwest::StatusCode::FORBIDDEN {
        let err_txt = res.text().await.unwrap_or_default();
        return Err(format!("Spotify rejected track removal (403): {err_txt}"));
    }

    if !res.status().is_success() {
        let err_txt = res.text().await.unwrap_or_default();
        return Err(format!("Spotify track removal failed: {err_txt}"));
    }

    Ok(())
}

pub async fn spotify_remove_many_from_playlist(
    state: &Arc<AppState>,
    spotify_playlist_id: &str,
    tracks: &[(String, String)],
) -> Result<(), String> {
    let mut token = get_spotify_token(state).await?;
    let http_client = crate::http::client();
    let clean_id = clean_spotify_id(spotify_playlist_id);

    if clean_id == "liked" || clean_id == "sp_liked" || clean_id == "spotify:liked" {
        let ids: Vec<String> = tracks
            .iter()
            .map(|(video_id, _)| {
                if video_id.starts_with("SP:") {
                    let parts: Vec<&str> = video_id.split(':').collect();
                    parts.get(1).copied().unwrap_or(video_id.as_str()).to_string()
                } else {
                    video_id.clone()
                }
            })
            .collect();

        for chunk in ids.chunks(50) {
            let ids_param = chunk.join(",");
            let del_url = format!("https://api.spotify.com/v1/me/tracks?ids={ids_param}");
            let mut res = http_client
                .delete(&del_url)
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Length", "0")
                .send()
                .await
                .map_err(|e| format!("Failed to remove tracks from Spotify Liked Songs: {e}"))?;
            if res.status() == reqwest::StatusCode::UNAUTHORIZED {
                if let Ok(new_tok) = refresh_spotify_dev_token(state).await {
                    token = new_tok;
                    res = http_client
                        .delete(&del_url)
                        .header("Authorization", format!("Bearer {token}"))
                        .header("Content-Length", "0")
                        .send()
                        .await
                        .map_err(|e| {
                            format!("Failed to remove tracks from Spotify Liked Songs: {e}")
                        })?;
                }
            }
            if !res.status().is_success() {
                let err_txt = res.text().await.unwrap_or_default();
                return Err(format!("Spotify batch removal from Liked Songs failed: {err_txt}"));
            }
        }
        return Ok(());
    }

    let uris: Vec<serde_json::Value> = tracks
        .iter()
        .map(|(video_id, _)| {
            let uri = if video_id.starts_with("SP:") {
                let parts: Vec<&str> = video_id.split(':').collect();
                let track_id = parts.get(1).copied().unwrap_or(video_id.as_str());
                format!("spotify:track:{track_id}")
            } else {
                format!("spotify:track:{video_id}")
            };
            serde_json::json!({ "uri": uri })
        })
        .collect();

    for chunk in uris.chunks(100) {
        let body = serde_json::json!({ "tracks": chunk });
        let mut res = http_client
            .delete(format!("https://api.spotify.com/v1/playlists/{clean_id}/tracks"))
            .header("Authorization", format!("Bearer {token}"))
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Failed to remove tracks from Spotify: {e}"))?;

        if res.status() == reqwest::StatusCode::UNAUTHORIZED {
            if let Ok(new_tok) = refresh_spotify_dev_token(state).await {
                token = new_tok;
                res = http_client
                    .delete(format!("https://api.spotify.com/v1/playlists/{clean_id}/tracks"))
                    .header("Authorization", format!("Bearer {token}"))
                    .json(&body)
                    .send()
                    .await
                    .map_err(|e| format!("Failed to remove tracks from Spotify: {e}"))?;
            }
        }

        if !res.status().is_success() {
            let err_txt = res.text().await.unwrap_or_default();
            return Err(format!("Spotify batch removal failed: {err_txt}"));
        }
    }

    Ok(())
}

pub async fn spotify_edit_playlist_details(
    state: &Arc<AppState>,
    spotify_playlist_id: &str,
    name: Option<String>,
    description: Option<String>,
) -> Result<(), String> {
    let clean_id = clean_spotify_id(spotify_playlist_id);
    if clean_id == "liked" || clean_id == "sp_liked" || clean_id == "spotify:liked" {
        return Err("Cannot edit details of Liked Songs collection".to_string());
    }

    let mut token = get_spotify_token(state).await?;
    let http_client = crate::http::client();
    let clean_id = clean_spotify_id(spotify_playlist_id);

    let mut body = serde_json::Map::new();
    if let Some(n) = name {
        body.insert("name".to_string(), serde_json::Value::String(n));
    }
    if let Some(d) = description {
        body.insert("description".to_string(), serde_json::Value::String(d));
    }

    let mut res = http_client
        .put(format!("https://api.spotify.com/v1/playlists/{clean_id}"))
        .header("Authorization", format!("Bearer {token}"))
        .json(&serde_json::Value::Object(body.clone()))
        .send()
        .await
        .map_err(|e| format!("Failed to edit Spotify playlist: {e}"))?;

    if res.status() == reqwest::StatusCode::UNAUTHORIZED {
        if let Ok(new_tok) = refresh_spotify_dev_token(state).await {
            token = new_tok;
            res = http_client
                .put(format!("https://api.spotify.com/v1/playlists/{clean_id}"))
                .header("Authorization", format!("Bearer {token}"))
                .json(&serde_json::Value::Object(body))
                .send()
                .await
                .map_err(|e| format!("Failed to edit Spotify playlist: {e}"))?;
        }
    }

    if res.status() == reqwest::StatusCode::FORBIDDEN {
        let err_txt = res.text().await.unwrap_or_default();
        return Err(format!(
            "Spotify rejected playlist edit (403). Make sure you own this playlist and are linked via Developer API: {err_txt}"
        ));
    }

    if !res.status().is_success() {
        let err_txt = res.text().await.unwrap_or_default();
        return Err(format!("Spotify playlist edit failed: {err_txt}"));
    }

    Ok(())
}

pub async fn spotify_delete_playlist(
    state: &Arc<AppState>,
    spotify_playlist_id: &str,
) -> Result<(), String> {
    let clean_id = clean_spotify_id(spotify_playlist_id);
    if clean_id == "liked" || clean_id == "sp_liked" || clean_id == "spotify:liked" {
        return Err("Cannot delete Liked Songs collection".to_string());
    }

    let mut token = get_spotify_token(state).await?;
    let http_client = crate::http::client();

    let mut res = http_client
        .delete(format!("https://api.spotify.com/v1/playlists/{clean_id}/followers"))
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await
        .map_err(|e| format!("Failed to delete/unfollow Spotify playlist: {e}"))?;

    if res.status() == reqwest::StatusCode::UNAUTHORIZED {
        if let Ok(new_tok) = refresh_spotify_dev_token(state).await {
            token = new_tok;
            res = http_client
                .delete(format!("https://api.spotify.com/v1/playlists/{clean_id}/followers"))
                .header("Authorization", format!("Bearer {token}"))
                .send()
                .await
                .map_err(|e| format!("Failed to delete/unfollow Spotify playlist: {e}"))?;
        }
    }

    if res.status() == reqwest::StatusCode::FORBIDDEN {
        let err_txt = res.text().await.unwrap_or_default();
        return Err(format!("Spotify rejected playlist deletion (403): {err_txt}"));
    }

    if !res.status().is_success() {
        let err_txt = res.text().await.unwrap_or_default();
        return Err(format!("Spotify playlist delete failed: {err_txt}"));
    }

    Ok(())
}

#[tauri::command]
pub async fn ytm_transfer_to_spotify(
    state: St<'_>,
    ytm_playlist_id: String,
) -> Result<String, String> {
    let mut token = get_spotify_token(&state).await?;
    let http_client = crate::http::client();
    let ytm_client = metadata_client(&state)?;

    let page = state
        .it
        .playlist(ytm_client, &ytm_playlist_id, None)
        .await
        .map_err(|e| format!("Failed to fetch YouTube Music playlist: {e}"))?;

    let title = page.title.as_deref().unwrap_or("Playlist");

    let create_body = serde_json::json!({
        "name": format!("{} (YTM)", title),
        "description": "Transferred from YouTube Music to Spotify via Nocturne",
        "public": false
    });

    let mut create_res = http_client
        .post("https://api.spotify.com/v1/me/playlists")
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .json(&create_body)
        .send()
        .await
        .map_err(|e| format!("Failed to create playlist on Spotify: {e}"))?;

    if create_res.status() == reqwest::StatusCode::UNAUTHORIZED {
        if let Ok(new_tok) = refresh_spotify_dev_token(&state).await {
            token = new_tok;
            create_res = http_client
                .post("https://api.spotify.com/v1/me/playlists")
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json")
                .json(&create_body)
                .send()
                .await
                .map_err(|e| format!("Failed to create playlist on Spotify: {e}"))?;
        }
    }

    if !create_res.status().is_success() {
        let err_txt = create_res.text().await.unwrap_or_default();
        return Err(format!("Spotify create playlist failed: {err_txt}"));
    }

    let created_json: serde_json::Value = create_res
        .json()
        .await
        .map_err(|e| format!("Failed to parse created Spotify playlist: {e}"))?;

    let spotify_pl_id = created_json["id"].as_str().ok_or("Missing created playlist id")?;

    let mut uris = Vec::new();
    let mut matched_count = 0;
    for track in &page.items {
        let query = format!("{} {}", track.title, track.artists);

        let search_res = http_client
            .get("https://api.spotify.com/v1/search")
            .query(&[("q", query.as_str()), ("type", "track"), ("limit", "1")])
            .header("Authorization", format!("Bearer {token}"))
            .send()
            .await;

        if let Ok(s_res) = search_res {
            if let Ok(s_json) = s_res.json::<serde_json::Value>().await {
                if let Some(uri) = s_json["tracks"]["items"]
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|t| t["uri"].as_str())
                {
                    uris.push(uri.to_string());
                    matched_count += 1;
                }
            }
        }

        if uris.len() >= 100 {
            let add_body = serde_json::json!({ "uris": uris });
            let _ = http_client
                .post(format!("https://api.spotify.com/v1/playlists/{spotify_pl_id}/tracks"))
                .header("Authorization", format!("Bearer {token}"))
                .json(&add_body)
                .send()
                .await;
            uris.clear();
        }
    }

    if !uris.is_empty() {
        let add_body = serde_json::json!({ "uris": uris });
        let _ = http_client
            .post(format!("https://api.spotify.com/v1/playlists/{spotify_pl_id}/tracks"))
            .header("Authorization", format!("Bearer {token}"))
            .json(&add_body)
            .send()
            .await;
    }

    Ok(format!(
        "Successfully transferred \"{}\" to Spotify ({matched_count}/{} tracks matched)!",
        title,
        page.items.len()
    ))
}

#[tauri::command]
pub async fn spotify_get_sync_mode(state: St<'_>) -> Result<String, String> {
    let mode = state
        .db
        .get_setting("spotify_playlist_sync_mode")
        .unwrap_or_else(|| "seperate".to_string());
    if mode.is_empty() {
        Ok("seperate".to_string())
    } else {
        Ok(mode)
    }
}

#[tauri::command]
pub async fn spotify_set_sync_mode(
    app: tauri::AppHandle,
    state: St<'_>,
    mode: String,
) -> Result<(), String> {
    let valid_mode = match mode.as_str() {
        "sync" => "sync",
        "transfer" => "transfer",
        _ => "seperate",
    };
    let _ = state.db.set_setting("spotify_playlist_sync_mode", valid_mode);
    let _ = app.emit("spotify-sync-mode-changed", valid_mode);
    Ok(())
}

#[tauri::command]
pub async fn spotify_connect_status(
    state: St<'_>,
) -> Result<crate::spotify_connect::SpotifyConnectStatus, String> {
    let enabled = state.db.get_setting("spotify_connect_enabled").as_deref() != Some("false");
    let scrobble_enabled =
        state.db.get_setting("spotify_scrobble_enabled").as_deref() != Some("false");
    let device_name = state
        .db
        .get_setting("spotify_connect_device_name")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Nocturne".to_string());
    let device_id = state.db.get_setting("spotify_connect_device_id").unwrap_or_default();
    let total_scrobbles = state.db.get_spotify_scrobble_count();
    let active = state.spotify_connect.is_active();

    Ok(crate::spotify_connect::SpotifyConnectStatus {
        enabled,
        device_name,
        device_id,
        active,
        scrobble_enabled,
        total_scrobbles,
    })
}

#[tauri::command]
pub async fn spotify_connect_set_enabled(state: St<'_>, enabled: bool) -> Result<(), String> {
    state.spotify_connect.set_enabled(enabled);
    Ok(())
}

#[tauri::command]
pub async fn spotify_connect_set_device_name(state: St<'_>, name: String) -> Result<(), String> {
    state.spotify_connect.set_device_name(name);
    Ok(())
}

#[tauri::command]
pub async fn spotify_connect_set_scrobble_enabled(
    state: St<'_>,
    enabled: bool,
) -> Result<(), String> {
    state.spotify_connect.set_scrobble_enabled(enabled);
    Ok(())
}

#[tauri::command]
pub async fn spotify_connect_get_scrobbles(
    state: St<'_>,
    limit: Option<u32>,
) -> Result<Vec<crate::db::SpotifyScrobbleRecord>, String> {
    let lim = limit.unwrap_or(50).clamp(1, 200);
    state
        .db
        .get_spotify_scrobbles(lim)
        .map_err(|e| format!("Failed to read Spotify scrobbles: {e}"))
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct SpotifyDevice {
    pub id: Option<String>,
    pub is_active: bool,
    pub is_private_session: bool,
    pub is_restricted: bool,
    pub name: String,
    pub device_type: String,
    pub volume_percent: Option<u32>,
    pub supports_volume: bool,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct SpotifyPlaybackTrack {
    pub id: Option<String>,
    pub name: String,
    pub artists: String,
    pub album_name: Option<String>,
    pub album_cover_url: Option<String>,
    pub duration_ms: u64,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct SpotifyPlaybackState {
    pub is_playing: bool,
    pub progress_ms: Option<u64>,
    pub device: Option<SpotifyDevice>,
    pub item: Option<SpotifyPlaybackTrack>,
    pub shuffle_state: bool,
    pub repeat_state: String,
}

#[tauri::command]
pub async fn spotify_get_devices(state: St<'_>) -> Result<Vec<SpotifyDevice>, String> {
    let mut devices = Vec::new();

    if let Ok(token) = get_spotify_token(&state).await {
        let client = crate::http::client();
        let mut res = client
            .get("https://api.spotify.com/v1/me/player/devices")
            .header("Authorization", format!("Bearer {token}"))
            .send()
            .await;

        if let Ok(r) = &res {
            if r.status() == reqwest::StatusCode::UNAUTHORIZED {
                if let Ok(new_token) = refresh_spotify_dev_token(&state).await {
                    res = client
                        .get("https://api.spotify.com/v1/me/player/devices")
                        .header("Authorization", format!("Bearer {new_token}"))
                        .send()
                        .await;
                }
            }
        }

        if let Ok(r) = res {
            if r.status().is_success() {
                if let Ok(json) = r.json::<serde_json::Value>().await {
                    if let Some(devs) = json["devices"].as_array() {
                        for d in devs {
                            devices.push(SpotifyDevice {
                                id: d["id"].as_str().map(String::from),
                                is_active: d["is_active"].as_bool().unwrap_or(false),
                                is_private_session: d["is_private_session"]
                                    .as_bool()
                                    .unwrap_or(false),
                                is_restricted: d["is_restricted"].as_bool().unwrap_or(false),
                                name: d["name"].as_str().unwrap_or("Unknown").to_string(),
                                device_type: d["type"].as_str().unwrap_or("Speaker").to_string(),
                                volume_percent: d["volume_percent"].as_u64().map(|v| v as u32),
                                supports_volume: d["supports_volume"].as_bool().unwrap_or(true),
                            });
                        }
                    }
                }
            }
        }
    }

    let local_name = state
        .db
        .get_setting("spotify_connect_device_name")
        .unwrap_or_else(|| "Nocturne".to_string());
    let local_id = state.db.get_setting("spotify_connect_device_id");
    let is_active = state.spotify_connect.is_active();

    let has_local = devices
        .iter()
        .any(|d| d.name.eq_ignore_ascii_case(&local_name) || (d.id.is_some() && d.id == local_id));

    if !has_local {
        let enabled = state.db.get_setting("spotify_connect_enabled").as_deref() != Some("false");
        if enabled || is_active {
            devices.insert(
                0,
                SpotifyDevice {
                    id: local_id,
                    is_active,
                    is_private_session: false,
                    is_restricted: false,
                    name: format!("{local_name} (This PC)"),
                    device_type: "Computer".to_string(),
                    volume_percent: Some(100),
                    supports_volume: true,
                },
            );
        }
    }

    Ok(devices)
}

#[tauri::command]
pub async fn spotify_get_playback(state: St<'_>) -> Result<Option<SpotifyPlaybackState>, String> {
    if let Ok(token) = get_spotify_token(&state).await {
        let client = crate::http::client();
        let mut res = client
            .get("https://api.spotify.com/v1/me/player")
            .header("Authorization", format!("Bearer {token}"))
            .send()
            .await;

        if let Ok(r) = &res {
            if r.status() == reqwest::StatusCode::UNAUTHORIZED {
                if let Ok(new_token) = refresh_spotify_dev_token(&state).await {
                    res = client
                        .get("https://api.spotify.com/v1/me/player")
                        .header("Authorization", format!("Bearer {new_token}"))
                        .send()
                        .await;
                }
            }
        }

        if let Ok(r) = res {
            if r.status() == reqwest::StatusCode::OK {
                if let Ok(json) = r.json::<serde_json::Value>().await {
                    let is_playing = json["is_playing"].as_bool().unwrap_or(false);
                    let progress_ms = json["progress_ms"].as_u64();
                    let shuffle_state = json["shuffle_state"].as_bool().unwrap_or(false);
                    let repeat_state = json["repeat_state"].as_str().unwrap_or("off").to_string();

                    let device = if json["device"].is_object() {
                        let d = &json["device"];
                        Some(SpotifyDevice {
                            id: d["id"].as_str().map(String::from),
                            is_active: d["is_active"].as_bool().unwrap_or(false),
                            is_private_session: d["is_private_session"].as_bool().unwrap_or(false),
                            is_restricted: d["is_restricted"].as_bool().unwrap_or(false),
                            name: d["name"].as_str().unwrap_or("Unknown").to_string(),
                            device_type: d["type"].as_str().unwrap_or("Speaker").to_string(),
                            volume_percent: d["volume_percent"].as_u64().map(|v| v as u32),
                            supports_volume: d["supports_volume"].as_bool().unwrap_or(true),
                        })
                    } else {
                        None
                    };

                    let item = if json["item"].is_object() {
                        let it = &json["item"];
                        let artists = it["artists"]
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|a| a["name"].as_str())
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            })
                            .unwrap_or_default();

                        let cover_url = it["album"]["images"]
                            .as_array()
                            .and_then(|imgs| imgs.first())
                            .and_then(|img| img["url"].as_str())
                            .map(String::from);

                        Some(SpotifyPlaybackTrack {
                            id: it["id"].as_str().map(String::from),
                            name: it["name"].as_str().unwrap_or("Unknown Track").to_string(),
                            artists,
                            album_name: it["album"]["name"].as_str().map(String::from),
                            album_cover_url: cover_url,
                            duration_ms: it["duration_ms"].as_u64().unwrap_or(0),
                        })
                    } else {
                        None
                    };

                    return Ok(Some(SpotifyPlaybackState {
                        is_playing,
                        progress_ms,
                        device,
                        item,
                        shuffle_state,
                        repeat_state,
                    }));
                }
            }
        }
    }

    if let Some(connect_state) = state.spotify_connect.get_current_state() {
        if connect_state.active {
            let local_name = state
                .db
                .get_setting("spotify_connect_device_name")
                .unwrap_or_else(|| "Nocturne".to_string());
            let local_id = state.db.get_setting("spotify_connect_device_id");

            return Ok(Some(SpotifyPlaybackState {
                is_playing: connect_state.is_playing,
                progress_ms: Some(connect_state.position_ms),
                device: Some(SpotifyDevice {
                    id: local_id,
                    is_active: true,
                    is_private_session: false,
                    is_restricted: false,
                    name: format!("{local_name} (This PC)"),
                    device_type: "Computer".to_string(),
                    volume_percent: Some(100),
                    supports_volume: true,
                }),
                item: connect_state.title.map(|t| SpotifyPlaybackTrack {
                    id: None,
                    name: t,
                    artists: connect_state.artist.unwrap_or_default(),
                    album_name: connect_state.album,
                    album_cover_url: connect_state.cover_url,
                    duration_ms: connect_state.duration_ms,
                }),
                shuffle_state: false,
                repeat_state: "off".to_string(),
            }));
        }
    }

    Ok(None)
}

#[tauri::command]
pub async fn spotify_transfer_playback(
    state: St<'_>,
    device_id: String,
    play: Option<bool>,
) -> Result<(), String> {
    let token = get_spotify_token(&state).await?;
    let local_id = state.db.get_setting("spotify_connect_device_id");
    let is_local = local_id.as_deref() == Some(&device_id);

    if is_local && !state.spotify_connect.is_active() {
        state.spotify_connect.start_with_token(token.clone());
        for _ in 0..15 {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            if state.spotify_connect.is_active() {
                break;
            }
        }
    }

    let mut target_id = device_id;
    if is_local {
        let local_name = state
            .db
            .get_setting("spotify_connect_device_name")
            .unwrap_or_else(|| "Nocturne".to_string());
        if let Ok(devs) = spotify_get_devices(state.clone()).await {
            if let Some(matched) = devs
                .iter()
                .find(|d| d.is_active && (d.name.contains(&local_name) || d.id == local_id))
            {
                if let Some(ref mid) = matched.id {
                    target_id = mid.clone();
                }
            }
        }
    }

    let client = crate::http::client();
    let body = serde_json::json!({
        "device_ids": [target_id],
        "play": play.unwrap_or(true),
    });

    let mut res = client
        .put("https://api.spotify.com/v1/me/player")
        .header("Authorization", format!("Bearer {token}"))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Spotify transfer error: {e}"))?;

    if res.status() == reqwest::StatusCode::UNAUTHORIZED {
        if let Ok(new_token) = refresh_spotify_dev_token(&state).await {
            res = client
                .put("https://api.spotify.com/v1/me/player")
                .header("Authorization", format!("Bearer {new_token}"))
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Spotify transfer error: {e}"))?;
        }
    }

    if res.status().is_success() || res.status() == reqwest::StatusCode::NO_CONTENT {
        Ok(())
    } else {
        Err(format!("Spotify transfer failed: status {}", res.status()))
    }
}

#[tauri::command]
pub async fn spotify_play_pause(state: St<'_>, play: bool) -> Result<(), String> {
    spotify_play_pause_impl(&state, play).await
}

pub async fn spotify_play_pause_impl(state: &AppState, play: bool) -> Result<(), String> {
    let token = get_spotify_token(state).await?;
    let client = crate::http::client();
    let endpoint = if play { "play" } else { "pause" };
    let url = format!("https://api.spotify.com/v1/me/player/{endpoint}");

    let mut res = client
        .put(&url)
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await
        .map_err(|e| format!("Spotify play/pause error: {e}"))?;

    if res.status() == reqwest::StatusCode::UNAUTHORIZED {
        if let Ok(new_token) = refresh_spotify_dev_token(state).await {
            res = client
                .put(&url)
                .header("Authorization", format!("Bearer {new_token}"))
                .send()
                .await
                .map_err(|e| format!("Spotify play/pause error: {e}"))?;
        }
    }

    if res.status().is_success() || res.status() == reqwest::StatusCode::NO_CONTENT {
        state.media_set_playing(play);
        crate::tray::set_playing(&state.app, play);
        let _ = state.app.emit("playback-state", if play { "playing" } else { "paused" });
        if let Some(rs) = state.app.try_state::<Arc<crate::remotesync::RemoteSyncController>>() {
            rs.broadcast_action(crate::remotesync::RemotePlaybackAction {
                kind: if play { "play".to_string() } else { "pause".to_string() },
                playing: play,
                position_ms: 0,
                track: None,
                queue: None,
                volume: 0.0,
            });
            let snapshot = state.playback_snapshot().await;
            let st = crate::remotesync::room_state_from_snapshot(&snapshot);
            rs.broadcast_state(st);
        }
        Ok(())
    } else {
        Err(format!("Spotify control error: status {}", res.status()))
    }
}

#[tauri::command]
pub async fn spotify_next_track(state: St<'_>) -> Result<(), String> {
    spotify_next_track_impl(&state).await
}

pub async fn spotify_next_track_impl(state: &AppState) -> Result<(), String> {
    let token = get_spotify_token(state).await?;
    let client = crate::http::client();
    let url = "https://api.spotify.com/v1/me/player/next";

    let mut res = client
        .post(url)
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await
        .map_err(|e| format!("Spotify next track error: {e}"))?;

    if res.status() == reqwest::StatusCode::UNAUTHORIZED {
        if let Ok(new_token) = refresh_spotify_dev_token(state).await {
            res = client
                .post(url)
                .header("Authorization", format!("Bearer {new_token}"))
                .send()
                .await
                .map_err(|e| format!("Spotify next track error: {e}"))?;
        }
    }

    if res.status().is_success() || res.status() == reqwest::StatusCode::NO_CONTENT {
        if let Some(rs) = state.app.try_state::<Arc<crate::remotesync::RemoteSyncController>>() {
            rs.broadcast_action(crate::remotesync::RemotePlaybackAction {
                kind: "next".to_string(),
                playing: true,
                position_ms: 0,
                track: None,
                queue: None,
                volume: 0.0,
            });
        }
        Ok(())
    } else {
        Err(format!("Spotify next error: status {}", res.status()))
    }
}

#[tauri::command]
pub async fn spotify_previous_track(state: St<'_>) -> Result<(), String> {
    spotify_previous_track_impl(&state).await
}

pub async fn spotify_previous_track_impl(state: &AppState) -> Result<(), String> {
    let token = get_spotify_token(state).await?;
    let client = crate::http::client();
    let url = "https://api.spotify.com/v1/me/player/previous";

    let mut res = client
        .post(url)
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await
        .map_err(|e| format!("Spotify previous track error: {e}"))?;

    if res.status() == reqwest::StatusCode::UNAUTHORIZED {
        if let Ok(new_token) = refresh_spotify_dev_token(state).await {
            res = client
                .post(url)
                .header("Authorization", format!("Bearer {new_token}"))
                .send()
                .await
                .map_err(|e| format!("Spotify previous track error: {e}"))?;
        }
    }

    if res.status().is_success() || res.status() == reqwest::StatusCode::NO_CONTENT {
        if let Some(rs) = state.app.try_state::<Arc<crate::remotesync::RemoteSyncController>>() {
            rs.broadcast_action(crate::remotesync::RemotePlaybackAction {
                kind: "previous".to_string(),
                playing: true,
                position_ms: 0,
                track: None,
                queue: None,
                volume: 0.0,
            });
        }
        Ok(())
    } else {
        Err(format!("Spotify previous error: status {}", res.status()))
    }
}

#[tauri::command]
pub async fn spotify_seek(state: St<'_>, position_ms: u64) -> Result<(), String> {
    spotify_seek_impl(&state, position_ms).await
}

pub async fn spotify_seek_impl(state: &AppState, position_ms: u64) -> Result<(), String> {
    let token = get_spotify_token(state).await?;
    let client = crate::http::client();
    let url = format!("https://api.spotify.com/v1/me/player/seek?position_ms={position_ms}");

    let mut res = client
        .put(&url)
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await
        .map_err(|e| format!("Spotify seek error: {e}"))?;

    if res.status() == reqwest::StatusCode::UNAUTHORIZED {
        if let Ok(new_token) = refresh_spotify_dev_token(state).await {
            res = client
                .put(&url)
                .header("Authorization", format!("Bearer {new_token}"))
                .send()
                .await
                .map_err(|e| format!("Spotify seek error: {e}"))?;
        }
    }

    if res.status().is_success() || res.status() == reqwest::StatusCode::NO_CONTENT {
        let _ = state
            .app
            .emit("position", serde_json::json!({ "position": position_ms as f64 / 1000.0 }));
        if let Some(rs) = state.app.try_state::<Arc<crate::remotesync::RemoteSyncController>>() {
            rs.broadcast_action(crate::remotesync::RemotePlaybackAction {
                kind: "seek".to_string(),
                playing: true,
                position_ms: position_ms as i64,
                track: None,
                queue: None,
                volume: 0.0,
            });
            let snapshot = state.playback_snapshot().await;
            let st = crate::remotesync::room_state_from_snapshot(&snapshot);
            rs.broadcast_state(st);
        }
        Ok(())
    } else {
        Err(format!("Spotify seek error: status {}", res.status()))
    }
}

pub async fn spotify_set_volume_impl(state: &AppState, volume_percent: u8) -> Result<(), String> {
    let token = match get_spotify_token(state).await {
        Ok(t) => t,
        Err(_) => return Ok(()),
    };
    let client = crate::http::client();
    let url =
        format!("https://api.spotify.com/v1/me/player/volume?volume_percent={volume_percent}");

    let res = match client.put(&url).header("Authorization", format!("Bearer {token}")).send().await
    {
        Ok(r) => r,
        Err(_) => return Ok(()),
    };

    if res.status() == reqwest::StatusCode::UNAUTHORIZED {
        if let Ok(new_token) = refresh_spotify_dev_token(state).await {
            let _ = client
                .put(&url)
                .header("Authorization", format!("Bearer {new_token}"))
                .send()
                .await;
        }
    }
    Ok(())
}

// --- Song downloader ------------------------------------------------------------------------

#[tauri::command]
pub async fn download_song(
    app: tauri::AppHandle,
    state: St<'_>,
    video_id: String,
    title: String,
    artist: String,
    album: Option<String>,
    duration: Option<serde_json::Value>,
    thumbnail: Option<String>,
    custom_dir: Option<String>,
    quality: Option<String>,
) -> Result<String, String> {
    let duration_str = duration.and_then(|v| match v {
        serde_json::Value::String(s) => Some(s),
        serde_json::Value::Number(n) => {
            if let Some(secs) = n.as_i64() {
                let m = secs / 60;
                let s = secs % 60;
                Some(format!("{m}:{s:02}"))
            } else if let Some(secs) = n.as_f64() {
                let secs = secs as i64;
                let m = secs / 60;
                let s = secs % 60;
                Some(format!("{m}:{s:02}"))
            } else {
                None
            }
        }
        _ => None,
    });

    crate::download::download_song_track(
        app,
        state.inner().clone(),
        video_id,
        title,
        artist,
        album,
        duration_str,
        thumbnail,
        custom_dir,
        quality,
    )
    .await
}

#[tauri::command]
pub async fn get_downloaded_songs(
    state: St<'_>,
) -> Result<Vec<crate::db::DownloadedTrack>, String> {
    Ok(state.db.get_all_downloaded_tracks())
}

#[tauri::command]
pub async fn scan_downloaded_songs(
    app: tauri::AppHandle,
    state: St<'_>,
) -> Result<Vec<crate::db::DownloadedTrack>, String> {
    let app_handle = app.clone();
    let db = state.db.clone();
    let songs = tauri::async_runtime::spawn_blocking(move || {
        crate::download::scan_downloaded_songs(&app_handle, &db)
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(songs)
}

#[tauri::command]
pub async fn delete_downloaded_song(
    app: tauri::AppHandle,
    state: St<'_>,
    video_id: String,
) -> Result<(), String> {
    crate::download::delete_downloaded_song(&app, &state.db, &video_id)
}

#[tauri::command]
pub fn get_offline_mode(state: St<'_>) -> Result<bool, String> {
    Ok(state.is_offline_mode())
}

#[tauri::command]
pub fn set_offline_mode(app: tauri::AppHandle, state: St<'_>, enabled: bool) -> Result<(), String> {
    state.set_offline_mode(enabled);
    let _ = app.emit("offline-mode-changed", enabled);
    Ok(())
}

#[tauri::command]
pub async fn download_playlist(
    app: tauri::AppHandle,
    state: St<'_>,
    items: Vec<innertube::SongItem>,
    playlist_name: String,
    custom_dir: Option<String>,
    quality: Option<String>,
) -> Result<String, String> {
    crate::download::download_full_playlist(
        app,
        state.inner().clone(),
        items,
        playlist_name,
        custom_dir,
        quality,
    )
    .await
}

#[tauri::command]
pub fn show_downloaded_file(
    app: tauri::AppHandle,
    state: St<'_>,
    path: String,
) -> Result<(), String> {
    let canon = std::path::Path::new(&path)
        .canonicalize()
        .map_err(|_| "Downloaded file does not exist".to_string())?;
    let cache_dir = crate::download::get_offline_cache_dir(&app);
    let in_cache = cache_dir.canonicalize().map(|d| canon.starts_with(&d)).unwrap_or(false);
    let is_tracked = state.db.get_all_downloaded_tracks().iter().any(|t| {
        std::path::Path::new(&t.path)
            .canonicalize()
            .map(|p| p == canon || p.parent() == Some(canon.as_path()))
            .unwrap_or(false)
    });
    if !in_cache && !is_tracked {
        return Err("Path is not a tracked download".into());
    }
    crate::download::show_in_folder(&canon.to_string_lossy())
}

// --- Custom lyrics & Lyric Selector ---------------------------------------------------------

#[tauri::command]
pub async fn get_custom_lyric_providers(
    state: St<'_>,
) -> Result<Vec<crate::lyrics::CustomLyricProvider>, String> {
    Ok(crate::lyrics::get_custom_providers(&state.db))
}

#[tauri::command]
pub async fn save_custom_lyric_providers(
    state: St<'_>,
    providers: Vec<crate::lyrics::CustomLyricProvider>,
) -> Result<(), String> {
    crate::lyrics::save_custom_providers(&state.db, &providers);
    Ok(())
}

#[tauri::command]
pub async fn search_lyrics_candidates(
    state: St<'_>,
    title: String,
    artist: String,
    album: Option<String>,
    duration: Option<f64>,
    video_id: Option<String>,
) -> Result<Vec<crate::lyrics::LyricCandidate>, String> {
    Ok(crate::lyrics::search_all_lyrics(&state, title, artist, album, duration, video_id).await)
}

#[tauri::command]
pub async fn apply_selected_lyric(
    state: St<'_>,
    video_id: String,
    lyrics: crate::lyrics::Lyrics,
) -> Result<(), String> {
    crate::lyrics::apply_selected_lyrics(&state, video_id, lyrics);
    Ok(())
}

// --- Cache management -----------------------------------------------------------------------

#[tauri::command]
pub fn get_cache_stats(
    app: tauri::AppHandle,
    state: St<'_>,
) -> Result<crate::cache::CacheStats, String> {
    Ok(crate::cache::get_cache_stats(&app, &state.db))
}

#[tauri::command]
pub fn set_cache_limit(
    app: tauri::AppHandle,
    state: St<'_>,
    limit_mb: Option<u64>,
) -> Result<(), String> {
    crate::cache::set_cache_limit(&app, &state.db, limit_mb)
}

#[tauri::command]
pub fn clear_cache_data(app: tauri::AppHandle, which: Option<String>) -> Result<(), String> {
    crate::cache::clear_cache(&app, which.as_deref())
}

#[tauri::command]
pub async fn set_equalizer(
    state: St<'_>,
    enabled: bool,
    preamp_db: f64,
    bands: Vec<player::EqBand>,
) -> Result<(), String> {
    state.db.set_setting("equalizer_enabled", if enabled { "true" } else { "false" });
    state.db.set_setting("equalizer_preamp", &preamp_db.to_string());
    if let Ok(bands_json) = serde_json::to_string(&bands) {
        state.db.set_setting("equalizer_bands", &bands_json);
    }
    state.player.set_equalizer(enabled, preamp_db, bands).map_err(|e| e.to_string())
}

// --- App icon -------------------------------------------------------------------------------

#[tauri::command]
pub async fn app_icon_path(app: tauri::AppHandle) -> Result<Option<String>, String> {
    use tauri::Manager;
    let Some(p) = crate::appicon::custom_path(&app) else { return Ok(None) };
    let scope = app.asset_protocol_scope();
    scope.allow_file(&p).map_err(|e| e.to_string())?;
    if let Ok(real) = p.canonicalize() {
        let _ = scope.allow_file(real);
    }
    Ok(Some(p.to_string_lossy().into_owned()))
}

#[tauri::command]
pub async fn set_app_icon(app: tauri::AppHandle, path: Option<String>) -> Result<(), String> {
    let dest = crate::appicon::path(&app).ok_or("no app data directory")?;
    match path {
        Some(src) => {
            let len =
                std::fs::metadata(&src).map_err(|e| format!("couldn't read that PNG: {e}"))?.len();
            if len > 16 * 1024 * 1024 {
                return Err("that file is too big; use a PNG under 16 MB".into());
            }
            let mut head = [0u8; 24];
            {
                use std::io::Read;
                std::fs::File::open(&src)
                    .and_then(|mut f| f.read_exact(&mut head))
                    .map_err(|e| format!("couldn't read that PNG: {e}"))?;
            }
            if head[..8] != *b"\x89PNG\r\n\x1a\n" {
                return Err("that file isn't a PNG".into());
            }
            let width = u32::from_be_bytes([head[16], head[17], head[18], head[19]]);
            let height = u32::from_be_bytes([head[20], head[21], head[22], head[23]]);
            if width > 1024 || height > 1024 {
                return Err(format!(
                    "that image is {width}x{height}; use one no larger than 1024x1024"
                ));
            }
            tauri::image::Image::from_path(&src)
                .map_err(|e| format!("couldn't read that PNG: {e}"))?;
            if let Some(dir) = dest.parent() {
                std::fs::create_dir_all(dir).map_err(|e| format!("couldn't save the icon: {e}"))?;
            }
            let tmp = dest.with_extension("png.tmp");
            std::fs::copy(&src, &tmp).and_then(|_| std::fs::rename(&tmp, &dest)).map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                format!("couldn't save the icon: {e}")
            })?;
        }
        None => match std::fs::remove_file(&dest) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("couldn't remove the icon: {e}")),
        },
    }
    crate::appicon::apply(&app);
    Ok(())
}

// --- Global Hotkeys -------------------------------------------------------------------------

#[tauri::command]
pub async fn get_global_hotkeys(
    hotkeys: tauri::State<'_, std::sync::Arc<crate::hotkeys::HotkeysManager>>,
) -> Result<crate::hotkeys::HotkeysConfig, String> {
    Ok(hotkeys.get_config())
}

#[tauri::command]
pub fn global_hotkeys_on_wayland() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some()
}

#[tauri::command]
pub async fn set_global_hotkeys(
    app: tauri::AppHandle,
    state: St<'_>,
    hotkeys: tauri::State<'_, std::sync::Arc<crate::hotkeys::HotkeysManager>>,
    config: crate::hotkeys::HotkeysConfig,
) -> Result<crate::hotkeys::HotkeyRegisterResult, String> {
    let result = hotkeys.apply_config(&app, config);
    crate::hotkeys::save_config(&state.db, &result.config);
    Ok(result)
}

#[tauri::command]
pub async fn reset_global_hotkeys(
    app: tauri::AppHandle,
    state: St<'_>,
    hotkeys: tauri::State<'_, std::sync::Arc<crate::hotkeys::HotkeysManager>>,
) -> Result<crate::hotkeys::HotkeyRegisterResult, String> {
    let default_config = crate::hotkeys::HotkeysConfig {
        enabled: hotkeys.get_config().enabled,
        ..Default::default()
    };
    let result = hotkeys.apply_config(&app, default_config);
    crate::hotkeys::save_config(&state.db, &result.config);
    Ok(result)
}

#[tauri::command]
pub async fn get_community_addons(
    state: St<'_>,
) -> Result<Vec<crate::addons::CommunityAddon>, String> {
    Ok(crate::addons::get_addons(&state.db))
}

#[tauri::command]
pub async fn add_community_addon(
    state: St<'_>,
    url: String,
) -> Result<crate::addons::CommunityAddon, String> {
    let manifest = crate::addons::test_addon_manifest(&url).await?;
    let mut addons = crate::addons::get_addons(&state.db);
    let base_url = crate::addons::normalize_base_url(&url);

    if let Some(existing) =
        addons.iter_mut().find(|a| a.id == manifest.id || a.base_url == base_url)
    {
        existing.name = if !manifest.name.is_empty() { manifest.name } else { manifest.id.clone() };
        existing.base_url = base_url;
        existing.enabled = true;
        let ret = existing.clone();
        crate::addons::save_addons(&state.db, &addons);
        return Ok(ret);
    }

    let new_addon = crate::addons::CommunityAddon {
        id: manifest.id.clone(),
        name: if !manifest.name.is_empty() { manifest.name } else { manifest.id },
        base_url,
        enabled: true,
    };
    addons.push(new_addon.clone());
    crate::addons::save_addons(&state.db, &addons);
    Ok(new_addon)
}

#[tauri::command]
pub async fn reverify_community_addon(
    state: St<'_>,
    id: String,
) -> Result<crate::addons::CommunityAddon, String> {
    let mut addons = crate::addons::get_addons(&state.db);
    let addon =
        addons.iter_mut().find(|a| a.id == id).ok_or_else(|| "Addon not found".to_string())?;

    let manifest = crate::addons::test_addon_manifest(&addon.base_url).await?;
    if !manifest.name.is_empty() {
        addon.name = manifest.name;
    }
    let updated = addon.clone();
    crate::addons::save_addons(&state.db, &addons);
    Ok(updated)
}

#[tauri::command]
pub async fn remove_community_addon(state: St<'_>, id: String) -> Result<(), String> {
    let mut addons = crate::addons::get_addons(&state.db);
    addons.retain(|a| a.id != id);
    crate::addons::save_addons(&state.db, &addons);
    Ok(())
}

#[tauri::command]
pub async fn toggle_community_addon(
    state: St<'_>,
    id: String,
    enabled: bool,
) -> Result<(), String> {
    let mut addons = crate::addons::get_addons(&state.db);
    if let Some(a) = addons.iter_mut().find(|a| a.id == id) {
        a.enabled = enabled;
        crate::addons::save_addons(&state.db, &addons);
    }
    Ok(())
}

#[tauri::command]
pub async fn set_community_addons_enabled(state: St<'_>, enabled: bool) -> Result<(), String> {
    crate::addons::set_addons_enabled(&state.db, enabled);
    Ok(())
}

#[tauri::command]
pub async fn get_community_addons_enabled(state: St<'_>) -> Result<bool, String> {
    Ok(crate::addons::is_addons_enabled(&state.db))
}

#[tauri::command]
pub async fn upgrade_playback_quality(
    state: St<'_>,
    target_tier: String,
) -> Result<String, String> {
    state.upgrade_playback_quality(&target_tier).await
}

fn comments_client<'a>(state: &'a St<'_>) -> Result<&'a innertube::YouTubeClient, String> {
    // WEB_REMIX /next returns the Comments tab reload token cleanly with isAudioOnly.
    state
        .clients
        .get(innertube::METADATA_CLIENT)
        .or_else(|| state.clients.get(innertube::COMMENTS_CLIENT))
        .ok_or_else(|| "comments client missing".into())
}

#[tauri::command]
pub async fn get_comments(
    state: St<'_>,
    video_id: String,
    continuation: Option<String>,
) -> Result<CommentsPage, String> {
    let client = comments_client(&state)?;
    state.it.comments(client, &video_id, continuation.as_deref()).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_comment_replies(
    state: St<'_>,
    continuation: String,
) -> Result<CommentRepliesResult, String> {
    let client = comments_client(&state)?;
    state.it.comment_replies(client, &continuation).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn perform_comment_action(state: St<'_>, action: String) -> Result<(), String> {
    let client = comments_client(&state)?;
    state.it.perform_comment_action(client, &action).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_comment(
    state: St<'_>,
    create_params: String,
    text: String,
) -> Result<Option<CommentItem>, String> {
    let client = comments_client(&state)?;
    state.it.create_comment(client, &create_params, &text).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_comment_reply(
    state: St<'_>,
    reply_params: String,
    text: String,
) -> Result<Option<CommentItem>, String> {
    let client = comments_client(&state)?;
    state.it.create_comment_reply(client, &reply_params, &text).await.map_err(|e| e.to_string())
}

fn is_public_image_host(parsed: &reqwest::Url) -> bool {
    let Some(host) = parsed.host_str() else { return false };
    let trimmed = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = trimmed.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v4) => {
                !(v4.is_private()
                    || v4.is_loopback()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_broadcast()
                    || v4.is_multicast())
            }
            std::net::IpAddr::V6(v6) => {
                !(v6.is_loopback()
                    || v6.is_unspecified()
                    || v6.is_multicast()
                    || (v6.segments()[0] & 0xfe00) == 0xfc00
                    || (v6.segments()[0] & 0xffc0) == 0xfe80)
            }
        };
    }
    let lower = host.to_ascii_lowercase();
    lower != "localhost" && !lower.ends_with(".localhost") && !lower.ends_with(".local")
}

#[tauri::command]
pub async fn fetch_image_data_url(url: String) -> Result<String, String> {
    const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
    let parsed = reqwest::Url::parse(&url).map_err(|_| "Invalid URL".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") || !is_public_image_host(&parsed) {
        return Err("Invalid or disallowed image URL".to_string());
    }
    let client = crate::http::client();
    let mut res = client.get(parsed).send().await.map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("Image fetch failed with HTTP {}", res.status()));
    }
    if res.content_length().is_some_and(|len| len > MAX_IMAGE_BYTES as u64) {
        return Err("Image exceeds 10 MiB limit".to_string());
    }
    let raw_ct = res
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let content_type = match raw_ct.as_str() {
        "image/jpeg" | "image/jpg" => "image/jpeg",
        "image/png" => "image/png",
        "image/webp" => "image/webp",
        "image/gif" => "image/gif",
        _ => return Err("Unsupported image content type".to_string()),
    };
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| e.to_string())? {
        if bytes.len() + chunk.len() > MAX_IMAGE_BYTES {
            return Err("Image exceeds 10 MiB limit".to_string());
        }
        bytes.extend_from_slice(&chunk);
    }
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:{};base64,{}", content_type, b64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_repeat_rows_shed_the_queue_slot_they_were_played_from() {
        let played = SongItem {
            video_id: "abc".into(),
            title: "Grace".into(),
            queued: true,
            queued_by: Some("simohypers".into()),
            autoplay: true,
            set_video_id: Some("SVI".into()),
            ..Default::default()
        };
        let row = shed_queue_context(played.clone());
        assert_eq!(
            row,
            SongItem { video_id: "abc".into(), title: "Grace".into(), ..Default::default() }
        );
        assert_eq!(row.title, played.title, "the song itself survives");
    }
}
