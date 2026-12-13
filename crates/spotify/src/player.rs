//! Embedded in-process Spotify Connect player ported from Spotifast (`src/player.rs`).
//! Owns one `librespot 0.8` `Session`, `Player`, cubic `softvol` `Mixer`, and `Spirc` state machine.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use librespot_connect::{
    ConnectConfig, LoadContextOptions, LoadRequest, LoadRequestOptions, Options, PlayingTrack,
    Spirc,
};
use librespot_core::authentication::Credentials;
use librespot_core::cache::Cache;
use librespot_core::config::{DeviceType, SessionConfig};
use librespot_core::dealer::manager::BoxedStreamResult;
use librespot_core::dealer::protocol::Message as DealerMessage;
use librespot_core::session::Session;
use librespot_metadata::{Metadata, Track as MetadataTrack};
use librespot_playback::audio_backend;
use librespot_playback::config::{
    AudioFormat, Bitrate, NormalisationType, PlayerConfig, VolumeCtrl,
};
use librespot_playback::mixer::{self, Mixer, MixerConfig};
use librespot_playback::player::{Player, PlayerEvent};
use librespot_protocol::connect::{Cluster, ClusterUpdate};
use sha1::{Digest, Sha1};

use crate::models::{RepeatMode, SpotifyTrackState};

#[derive(Clone, Debug)]
pub struct EngineConfig {
    pub device_name: String,
    pub bitrate_kbps: u16,
    pub normalisation: bool,
    pub autoplay: bool,
    pub gapless: bool,
    pub initial_volume: u16,
    pub cache_dir: PathBuf,
}

impl EngineConfig {
    pub fn bitrate(&self) -> Bitrate {
        match self.bitrate_kbps {
            96 => Bitrate::Bitrate96,
            160 => Bitrate::Bitrate160,
            _ => Bitrate::Bitrate320,
        }
    }

    pub fn device_id(&self) -> String {
        let digest = Sha1::digest(format!("nocturne-spotify:{}", self.device_name).as_bytes());
        digest.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn quality_label(&self) -> String {
        format!("Ogg Vorbis {} kbps", self.bitrate_kbps)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClusterSnapshot {
    pub active_device_id: String,
    pub track_uri: String,
    pub is_playing: bool,
    pub is_paused: bool,
    pub volume: Option<u32>,
}

impl ClusterSnapshot {
    fn of(cluster: &Cluster) -> Self {
        let active_device_id = cluster.active_device_id.clone();
        let volume = cluster.device.get(&active_device_id).map(|d| d.volume);
        let ps = &cluster.player_state;
        let track_uri = ps.track.as_ref().map(|t| t.uri.clone()).unwrap_or_default();
        Self {
            active_device_id,
            track_uri,
            is_playing: ps.is_playing,
            is_paused: ps.is_paused,
            volume,
        }
    }

    fn changed_elsewhere(&self, next: &Self, own_device: &str) -> bool {
        let ours = self.active_device_id == own_device && next.active_device_id == own_device;
        self != next && !ours
    }
}

#[derive(Clone, Copy, Debug)]
struct ClusterPosition {
    at_ms: f64,
    position_ms: f64,
    rate: f64,
}

impl ClusterPosition {
    fn of(cluster: &Cluster) -> Self {
        let ps = &cluster.player_state;
        let rate = if !ps.is_playing || ps.is_paused {
            0.0
        } else if ps.playback_speed > 0.0 {
            ps.playback_speed
        } else {
            1.0
        };
        Self { at_ms: ps.timestamp as f64, position_ms: ps.position_as_of_timestamp as f64, rate }
    }

    fn jumped_to(&self, next: &Self) -> bool {
        let expected = self.position_ms + (next.at_ms - self.at_ms) * self.rate;
        (next.position_ms - expected).abs() > 2_000.0
    }
}

#[derive(Clone, Debug, Default)]
pub struct LocalState {
    pub connected: bool,
    pub active: bool,
    pub username: String,
    pub volume: u16,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub track: Option<SpotifyTrackState>,
    pub remote_cluster: Option<ClusterSnapshot>,
    pub updated_at: Option<Instant>,
}

impl Default for RepeatMode {
    fn default() -> Self {
        Self::Off
    }
}

pub type StateNotify = Arc<dyn Fn(LocalState) + Send + Sync>;

pub struct LibrespotEngine {
    player: Arc<Player>,
    spirc: Arc<Spirc>,
    session: Session,
    mixer: Arc<dyn Mixer>,
    device_id: String,
    state: Arc<Mutex<LocalState>>,
    shutting_down: Arc<AtomicBool>,
    notify: StateNotify,
}

impl LibrespotEngine {
    /// Connects to Spotify using `credentials` (or cached `credentials.json` inside `config.cache_dir`).
    pub async fn connect(
        config: &EngineConfig,
        credentials: Option<Credentials>,
        notify: StateNotify,
    ) -> Result<Self> {
        let _ = std::fs::create_dir_all(&config.cache_dir);
        let audio_dir = config.cache_dir.join("audio");
        let _ = std::fs::create_dir_all(&audio_dir);
        let cache = Cache::new(
            Some(config.cache_dir.clone()),
            None,
            Some(audio_dir),
            Some(512 * 1024 * 1024),
        )
        .context("failed to open librespot cache")?;

        let creds = match credentials {
            Some(c) => c,
            None => cache
                .credentials()
                .ok_or_else(|| anyhow!("Not signed in to Spotify Playback yet"))?,
        };

        let device_id = config.device_id();
        let session_config = SessionConfig {
            device_id: device_id.clone(),
            autoplay: Some(config.autoplay),
            ..SessionConfig::default()
        };
        let session = Session::new(session_config, Some(cache));

        let player_config = PlayerConfig {
            bitrate: config.bitrate(),
            gapless: config.gapless,
            normalisation: config.normalisation,
            normalisation_type: NormalisationType::Auto,
            position_update_interval: Some(Duration::from_secs(1)),
            ..PlayerConfig::default()
        };

        let mixer_builder =
            mixer::find(Some("softvol")).ok_or_else(|| anyhow!("softvol mixer unavailable"))?;
        let mixer = mixer_builder(MixerConfig {
            volume_ctrl: VolumeCtrl::Cubic(VolumeCtrl::DEFAULT_DB_RANGE),
            ..MixerConfig::default()
        })
        .context("failed to create softvol mixer")?;
        mixer.set_volume(config.initial_volume);

        let backend = audio_backend::find(Some("rodio".to_string()))
            .or_else(|| audio_backend::find(None))
            .ok_or_else(|| anyhow!("no rodio audio backend available"))?;

        let player =
            Player::new(player_config, session.clone(), mixer.get_soft_volume(), move || {
                (backend)(None, AudioFormat::default())
            });

        let state = Arc::new(Mutex::new(LocalState {
            volume: config.initial_volume,
            ..LocalState::default()
        }));

        let connect_config = ConnectConfig {
            name: config.device_name.clone(),
            device_type: DeviceType::Computer,
            initial_volume: config.initial_volume,
            disable_volume: false,
            volume_steps: 64,
            ..ConnectConfig::default()
        };

        let (spirc, spirc_task) = Spirc::new(
            connect_config,
            session.clone(),
            creds,
            Arc::clone(&player),
            Arc::clone(&mixer),
        )
        .await
        .context("unable to connect librespot Spirc session")?;

        // Subscribe to Spotify Connect cluster pushes (Spotifast `watch_cluster`) for instant
        // remote device/track/seek/volume updates without polling.
        match session.dealer().listen_for("hm://connect-state/v1/cluster", DealerMessage::from_raw)
        {
            Ok(updates) => {
                tokio::spawn(watch_cluster(
                    updates,
                    session.clone(),
                    device_id.clone(),
                    Arc::clone(&state),
                    Arc::clone(&notify),
                ));
            }
            Err(error) => tracing::warn!(%error, "Spotify Connect cluster updates unavailable"),
        }

        {
            let mut s = state.lock().unwrap_or_else(|p| p.into_inner());
            s.connected = true;
            s.username = session.username();
            s.updated_at = Some(Instant::now());
            notify(s.clone());
        }

        let events = player.get_player_event_channel();
        let ev_state = Arc::clone(&state);
        let ev_notify = Arc::clone(&notify);
        let ev_session = session.clone();
        let quality_label = config.quality_label();
        tokio::spawn(async move {
            run_player_events(events, ev_session, ev_state, ev_notify, quality_label).await;
        });

        let shutting_down = Arc::new(AtomicBool::new(false));
        let ended_flag = Arc::clone(&shutting_down);
        let ended_state = Arc::clone(&state);
        let ended_notify = Arc::clone(&notify);
        tokio::spawn(async move {
            spirc_task.await;
            let mut s = ended_state.lock().unwrap_or_else(|p| p.into_inner());
            s.connected = false;
            s.active = false;
            if let Some(ref mut t) = s.track {
                t.is_playing = false;
            }
            s.updated_at = Some(Instant::now());
            ended_notify(s.clone());
            if !ended_flag.load(Ordering::SeqCst) {
                tracing::warn!("embedded librespot Spirc session ended unexpectedly");
            }
        });

        Ok(Self {
            player,
            spirc: Arc::new(spirc),
            session,
            mixer,
            device_id,
            state,
            shutting_down,
            notify,
        })
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn cached_credentials(&self) -> Option<Credentials> {
        self.session.cache().and_then(|c| c.credentials())
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn state(&self) -> LocalState {
        self.state.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn load_uris(&self, uris: Vec<String>, start_index: usize, play: bool) -> Result<()> {
        if uris.is_empty() {
            return Err(anyhow!("no Spotify track URIs to play"));
        }
        let repeat = self.state.lock().unwrap_or_else(|p| p.into_inner()).repeat;
        let shuffle = self.state.lock().unwrap_or_else(|p| p.into_inner()).shuffle;
        let options = LoadRequestOptions {
            start_playing: play,
            seek_to: 0,
            playing_track: Some(PlayingTrack::Index(start_index as u32)),
            context_options: Some(LoadContextOptions::Options(Options {
                shuffle,
                repeat: repeat == RepeatMode::Context,
                repeat_track: repeat == RepeatMode::Track,
            })),
        };
        let req = LoadRequest::from_tracks(uris, options);
        self.spirc.load(req).map_err(|e| anyhow!("Spirc load failed: {e}"))
    }

    pub fn play(&self) -> Result<()> {
        self.spirc.play().map_err(|e| anyhow!("Spirc play failed: {e}"))
    }

    pub fn pause(&self) -> Result<()> {
        self.spirc.pause().map_err(|e| anyhow!("Spirc pause failed: {e}"))
    }

    pub fn play_pause(&self) -> Result<()> {
        self.spirc.play_pause().map_err(|e| anyhow!("Spirc toggle failed: {e}"))
    }

    pub fn next(&self) -> Result<()> {
        self.spirc.next().map_err(|e| anyhow!("Spirc next failed: {e}"))
    }

    pub fn prev(&self) -> Result<()> {
        self.spirc.prev().map_err(|e| anyhow!("Spirc prev failed: {e}"))
    }

    pub fn seek(&self, position_ms: u32) -> Result<()> {
        self.spirc.set_position_ms(position_ms).map_err(|e| anyhow!("Spirc seek failed: {e}"))
    }

    pub fn set_volume_pct(&self, pct: u8) -> Result<()> {
        let clamped = pct.min(100);
        let vol = ((clamped as u32 * u16::MAX as u32) / 100) as u16;
        self.mixer.set_volume(vol);
        {
            let mut s = self.state.lock().unwrap_or_else(|p| p.into_inner());
            s.volume = vol;
            (self.notify)(s.clone());
        }
        self.spirc.set_volume(vol).map_err(|e| anyhow!("Spirc volume failed: {e}"))
    }

    pub fn set_shuffle(&self, enabled: bool) -> Result<()> {
        {
            let mut s = self.state.lock().unwrap_or_else(|p| p.into_inner());
            s.shuffle = enabled;
            (self.notify)(s.clone());
        }
        self.spirc.shuffle(enabled).map_err(|e| anyhow!("Spirc shuffle failed: {e}"))
    }

    pub fn set_repeat(&self, mode: RepeatMode) -> Result<()> {
        {
            let mut s = self.state.lock().unwrap_or_else(|p| p.into_inner());
            s.repeat = mode;
            (self.notify)(s.clone());
        }
        match mode {
            RepeatMode::Off => {
                let _ = self.spirc.repeat_track(false);
                self.spirc.repeat(false)?;
            }
            RepeatMode::Context => {
                let _ = self.spirc.repeat_track(false);
                self.spirc.repeat(true)?;
            }
            RepeatMode::Track => {
                let _ = self.spirc.repeat(false);
                self.spirc.repeat_track(true)?;
            }
        }
        Ok(())
    }

    pub fn transfer_here(&self) -> Result<()> {
        self.spirc.transfer(None).map_err(|e| anyhow!("Spirc transfer failed: {e}"))
    }

    pub fn shutdown(&self) {
        self.shutting_down.store(true, Ordering::SeqCst);
        let _ = self.spirc.shutdown();
        self.player.stop();
    }
}

async fn run_player_events(
    mut rx: tokio::sync::mpsc::UnboundedReceiver<PlayerEvent>,
    session: Session,
    state: Arc<Mutex<LocalState>>,
    notify: StateNotify,
    quality_label: String,
) {
    while let Some(ev) = rx.recv().await {
        match ev {
            PlayerEvent::TrackChanged { audio_item } => {
                let uri = audio_item.track_id.to_uri().unwrap_or_default();
                let mut artist = String::new();
                let mut album = String::new();
                if let Ok(meta) = MetadataTrack::get(&session, &audio_item.track_id).await {
                    artist = meta
                        .artists
                        .0
                        .iter()
                        .map(|a| a.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    album = meta.album.name.clone();
                }
                let artwork_url = audio_item.covers.first().map(|c| c.url.clone());
                let mut s = state.lock().unwrap_or_else(|p| p.into_inner());
                s.active = true;
                s.track = Some(SpotifyTrackState {
                    uri,
                    title: audio_item.name,
                    artist,
                    album,
                    artwork_url,
                    duration_ms: audio_item.duration_ms as u64,
                    position_ms: 0,
                    is_playing: true,
                    quality_label: quality_label.clone(),
                });
                s.updated_at = Some(Instant::now());
                notify(s.clone());
            }
            PlayerEvent::Playing { position_ms, .. } => {
                let mut s = state.lock().unwrap_or_else(|p| p.into_inner());
                s.active = true;
                if let Some(ref mut t) = s.track {
                    t.is_playing = true;
                    t.position_ms = position_ms as u64;
                }
                s.updated_at = Some(Instant::now());
                notify(s.clone());
            }
            PlayerEvent::Paused { position_ms, .. } => {
                let mut s = state.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(ref mut t) = s.track {
                    t.is_playing = false;
                    t.position_ms = position_ms as u64;
                }
                s.updated_at = Some(Instant::now());
                notify(s.clone());
            }
            PlayerEvent::PositionChanged { position_ms, .. }
            | PlayerEvent::PositionCorrection { position_ms, .. } => {
                let mut s = state.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(ref mut t) = s.track {
                    t.position_ms = position_ms as u64;
                }
                s.updated_at = Some(Instant::now());
                notify(s.clone());
            }
            PlayerEvent::Stopped { .. } => {
                let mut s = state.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(ref mut t) = s.track {
                    t.is_playing = false;
                }
                s.updated_at = Some(Instant::now());
                notify(s.clone());
            }
            PlayerEvent::VolumeChanged { volume } => {
                let mut s = state.lock().unwrap_or_else(|p| p.into_inner());
                s.volume = volume;
                s.updated_at = Some(Instant::now());
                notify(s.clone());
            }
            PlayerEvent::ShuffleChanged { shuffle } => {
                let mut s = state.lock().unwrap_or_else(|p| p.into_inner());
                s.shuffle = shuffle;
                s.updated_at = Some(Instant::now());
                notify(s.clone());
            }
            PlayerEvent::RepeatChanged { context, track } => {
                let mut s = state.lock().unwrap_or_else(|p| p.into_inner());
                s.repeat = if track {
                    RepeatMode::Track
                } else if context {
                    RepeatMode::Context
                } else {
                    RepeatMode::Off
                };
                s.updated_at = Some(Instant::now());
                notify(s.clone());
            }
            PlayerEvent::SessionConnected { user_name, .. } => {
                let mut s = state.lock().unwrap_or_else(|p| p.into_inner());
                s.connected = true;
                s.username = user_name;
                s.updated_at = Some(Instant::now());
                notify(s.clone());
            }
            PlayerEvent::SessionDisconnected { .. } => {
                let mut s = state.lock().unwrap_or_else(|p| p.into_inner());
                s.connected = false;
                s.active = false;
                s.updated_at = Some(Instant::now());
                notify(s.clone());
            }
            _ => {}
        }
    }
}

async fn watch_cluster(
    mut updates: BoxedStreamResult<ClusterUpdate>,
    session: Session,
    own_device: String,
    state: Arc<Mutex<LocalState>>,
    notify: StateNotify,
) {
    use futures_util::StreamExt as _;
    let mut shown = ClusterSnapshot::default();
    let mut position: Option<ClusterPosition> = None;
    while let Some(update) = updates.next().await {
        let Some(cluster) = update.ok().and_then(|u| u.cluster.into_option()) else {
            continue;
        };
        let view = ClusterSnapshot::of(&cluster);
        let now = ClusterPosition::of(&cluster);
        let sought = view.active_device_id != own_device
            && position.is_some_and(|before| before.jumped_to(&now));
        if shown.changed_elsewhere(&view, &own_device) || sought {
            let mut remote_track = None;
            if !view.track_uri.is_empty() && view.track_uri != shown.track_uri {
                if let Ok(parsed) = librespot_core::SpotifyUri::from_uri(&view.track_uri) {
                    if let Ok(meta) = MetadataTrack::get(&session, &parsed).await {
                        let artist = meta
                            .artists
                            .0
                            .iter()
                            .map(|a| a.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ");
                        let artwork_url = meta
                            .album
                            .covers
                            .first()
                            .and_then(|c| c.id.to_base16().ok())
                            .map(|hex| format!("https://i.scdn.co/image/{hex}"));
                        remote_track = Some(SpotifyTrackState {
                            uri: view.track_uri.clone(),
                            title: meta.name,
                            artist,
                            album: meta.album.name,
                            artwork_url,
                            duration_ms: meta.duration as u64,
                            position_ms: now.position_ms.max(0.0) as u64,
                            is_playing: view.is_playing && !view.is_paused,
                            quality_label: "Spotify Connect".to_string(),
                        });
                    }
                }
            }
            let mut s = state.lock().unwrap_or_else(|p| p.into_inner());
            s.active = view.active_device_id == own_device;
            s.remote_cluster = Some(view.clone());
            if let Some(t) = remote_track {
                s.track = Some(t);
            } else if let Some(ref mut t) = s.track {
                if t.uri == view.track_uri {
                    t.is_playing = view.is_playing && !view.is_paused;
                    t.position_ms = now.position_ms.max(0.0) as u64;
                }
            }
            s.updated_at = Some(Instant::now());
            notify(s.clone());
        }
        shown = view;
        position = Some(now);
    }
}
