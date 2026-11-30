//! Remote Device Playback Sync (Direct IP / Tailscale - Orchard inspired zero-friction pairing).
//!
//! Embedded WebSocket server + UDP LAN discovery that allows Nocturne Mobile to automatically
//! discover, pair, and control desktop playback with instant bidirectional state syncing.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
pub use listen_protocol::handshake::RemotePlaybackAction;
use listen_protocol::handshake::{run_handshake, HandshakeOutcome, SyncWireMessage};
use listen_protocol::pairing::{is_valid_pin, PairingGate, Refusal};
use listen_protocol::{RoomState, Track};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::Emitter;
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{broadcast, Mutex, RwLock};
use tokio_tungstenite::tungstenite::Message;

use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectedClient {
    pub id: String,
    pub name: String,
    pub ip: String,
    pub connected_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    pub original_name: String,
    pub session_token: String,
    pub is_favorite: bool,
    pub paired_at: u64,
    pub last_seen: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteSyncInfo {
    pub is_running: bool,
    pub pairing_pin: String,
    pub port: u16,
    pub local_ip: String,
    pub device_name: String,
    pub connected_clients: Vec<ConnectedClient>,
    pub paired_devices: Vec<PairedDevice>,
}

pub struct RemoteSyncController {
    running: Arc<AtomicBool>,
    broadcast_tx: broadcast::Sender<String>,
    state_ref: Arc<RwLock<Option<Arc<AppState>>>>,
    shutdown_tx: Arc<Mutex<Option<tokio::sync::oneshot::Sender<()>>>>,
    connected_clients: Arc<RwLock<Vec<ConnectedClient>>>,
    connected_client_count: Arc<AtomicUsize>,
    paired_devices: Arc<RwLock<Vec<PairedDevice>>>,
    current_port: Arc<RwLock<u16>>,
    pairing_pin: Arc<RwLock<String>>,
    pairing_gate: Arc<PairingGate>,
}

impl RemoteSyncController {
    pub fn new() -> Self {
        let (broadcast_tx, _) = broadcast::channel(128);
        Self {
            running: Arc::new(AtomicBool::new(false)),
            broadcast_tx,
            state_ref: Arc::new(RwLock::new(None)),
            shutdown_tx: Arc::new(Mutex::new(None)),
            connected_clients: Arc::new(RwLock::new(Vec::new())),
            connected_client_count: Arc::new(AtomicUsize::new(0)),
            paired_devices: Arc::new(RwLock::new(Vec::new())),
            current_port: Arc::new(RwLock::new(8080)),
            pairing_pin: Arc::new(RwLock::new(String::new())),
            pairing_gate: PairingGate::new(),
        }
    }

    pub async fn set_app_state(&self, app_state: Arc<AppState>) {
        if let Some(json) = app_state.db.get_setting("remote_sync_paired_devices") {
            if let Ok(devices) = serde_json::from_str::<Vec<PairedDevice>>(&json) {
                *self.paired_devices.write().await = devices;
            }
        }
        let mut w = self.state_ref.write().await;
        *w = Some(app_state);
    }

    pub fn has_connected_clients(&self) -> bool {
        self.is_running() && self.connected_client_count.load(Ordering::Relaxed) > 0
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub async fn get_info(&self) -> RemoteSyncInfo {
        let port = *self.current_port.read().await;
        let clients = self.connected_clients.read().await.clone();
        let paired = self.paired_devices.read().await.clone();
        let local_ip = get_local_ip();
        let device_name = get_device_name();

        RemoteSyncInfo {
            is_running: self.is_running(),
            pairing_pin: self.pairing_pin.read().await.clone(),
            port,
            local_ip,
            device_name,
            connected_clients: clients,
            paired_devices: paired,
        }
    }

    pub async fn get_paired_devices(&self) -> Vec<PairedDevice> {
        self.paired_devices.read().await.clone()
    }

    pub async fn rename_device(&self, id: &str, new_name: &str) -> Result<(), String> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err("Device name cannot be empty".into());
        }
        {
            let mut devices = self.paired_devices.write().await;
            if let Some(d) = devices.iter_mut().find(|d| d.id == id) {
                d.name = trimmed.to_string();
            } else {
                return Err("Device not found".into());
            }
        }
        self.persist_paired_devices().await;
        Ok(())
    }

    pub async fn set_device_favorite(&self, id: &str, is_favorite: bool) -> Result<(), String> {
        {
            let mut devices = self.paired_devices.write().await;
            if let Some(d) = devices.iter_mut().find(|d| d.id == id) {
                d.is_favorite = is_favorite;
            } else {
                return Err("Device not found".into());
            }
        }
        self.persist_paired_devices().await;
        Ok(())
    }

    pub async fn remove_device(&self, id: &str) -> Result<(), String> {
        {
            let mut devices = self.paired_devices.write().await;
            devices.retain(|d| d.id != id);
        }
        self.persist_paired_devices().await;
        Ok(())
    }

    async fn persist_paired_devices(&self) {
        if let Some(app_state) = self.state_ref.read().await.as_ref() {
            let devices = self.paired_devices.read().await;
            if let Ok(json) = serde_json::to_string(&*devices) {
                app_state.db.set_setting("remote_sync_paired_devices", &json);
            }
        }
    }

    pub async fn set_pairing_pin(&self, pin: String) {
        *self.pairing_pin.write().await = pin;
    }

    pub async fn start(&self, port: u16) -> Result<(), String> {
        if self.is_running() {
            self.stop().await;
        }

        let addr = SocketAddr::from(([0, 0, 0, 0], port));
        let listener = TcpListener::bind(addr).await.map_err(|e| e.to_string())?;
        *self.current_port.write().await = port;

        let (shutdown_tx, mut shutdown_rx) = tokio::sync::oneshot::channel();
        *self.shutdown_tx.lock().await = Some(shutdown_tx);
        self.running.store(true, Ordering::SeqCst);

        let running = self.running.clone();
        let broadcast_tx = self.broadcast_tx.clone();
        let state_ref = self.state_ref.clone();
        let connected_clients = self.connected_clients.clone();
        let client_count = self.connected_client_count.clone();
        let paired_devices = self.paired_devices.clone();
        let pairing_pin = self.pairing_pin.clone();
        let pairing_gate = self.pairing_gate.clone();

        // Spawn UDP Discovery Beacon and Responder (Port 8081)
        tokio::spawn(async move {
            run_udp_discovery(port).await;
        });

        // Spawn WebSocket Server
        tokio::spawn(async move {
            tracing::info!(port, "Remote sync server started on 0.0.0.0:{port}");
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => {
                        break;
                    }
                    accept_res = listener.accept() => {
                        match accept_res {
                            Ok((stream, peer_addr)) => {
                                let b_tx = broadcast_tx.clone();
                                let b_rx = broadcast_tx.subscribe();
                                let st_ref = state_ref.clone();
                                let clients_ref = connected_clients.clone();
                                let count_ref = client_count.clone();
                                let paired_ref = paired_devices.clone();
                                let pin_ref = pairing_pin.clone();
                                let gate_ref = pairing_gate.clone();
                                tokio::spawn(async move {
                                    handle_connection(
                                        stream, peer_addr, b_tx, b_rx, st_ref, clients_ref,
                                        count_ref, paired_ref, pin_ref, gate_ref,
                                    )
                                    .await;
                                });
                            }
                            Err(e) => {
                                tracing::warn!(error = %e, "Accept error in remote sync server");
                            }
                        }
                    }
                }
            }
            running.store(false, Ordering::SeqCst);
            tracing::info!("Remote sync server stopped");
        });

        Ok(())
    }

    pub async fn stop(&self) {
        if let Some(tx) = self.shutdown_tx.lock().await.take() {
            let _ = tx.send(());
        }
        self.connected_clients.write().await.clear();
        self.connected_client_count.store(0, Ordering::Relaxed);
        self.running.store(false, Ordering::SeqCst);
    }

    pub fn broadcast_state(&self, state: RoomState) {
        if !self.has_connected_clients() {
            return;
        }
        let msg = SyncWireMessage::SyncState { state };
        if let Ok(json) = serde_json::to_string(&msg) {
            let _ = self.broadcast_tx.send(json);
        }
    }

    pub fn broadcast_action(&self, action: RemotePlaybackAction) {
        if !self.has_connected_clients() {
            return;
        }
        let msg = SyncWireMessage::PlaybackAction { action };
        if let Ok(json) = serde_json::to_string(&msg) {
            let _ = self.broadcast_tx.send(json);
        }
    }
}

async fn run_udp_discovery(ws_port: u16) {
    let socket = match UdpSocket::bind("0.0.0.0:8081").await {
        Ok(s) => s,
        Err(e) => {
            tracing::debug!("UDP discovery bind on 8081 skipped/busy: {e}");
            return;
        }
    };
    let _ = socket.set_broadcast(true);

    let mut buf = [0u8; 1024];
    let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(3));

    loop {
        tokio::select! {
            _ = interval.tick() => {
                let local_ip = get_local_ip();
                let device_name = get_device_name();
                let beacon = serde_json::json!({
                    "service": "nocturne-sync",
                    "device_name": device_name,
                    "port": ws_port,
                    "ip": local_ip
                });
                let bytes = beacon.to_string().into_bytes();
                let broadcast_addr: SocketAddr = "255.255.255.255:8081".parse().unwrap();
                let _ = socket.send_to(&bytes, broadcast_addr).await;
            }
            recv_res = socket.recv_from(&mut buf) => {
                if let Ok((len, peer)) = recv_res {
                    let msg = String::from_utf8_lossy(&buf[..len]);
                    if msg.contains("nocturne-discover") || msg.contains("discover") {
                        let local_ip = get_local_ip();
                        let device_name = get_device_name();
                        let response = serde_json::json!({
                            "service": "nocturne-sync",
                            "device_name": device_name,
                            "port": ws_port,
                            "ip": local_ip
                        });
                        let bytes = response.to_string().into_bytes();
                        let _ = socket.send_to(&bytes, peer).await;
                    }
                }
            }
        }
    }
}

/// What a refused client is told, kept distinct so a busy desktop does not read as a wrong PIN.
fn refusal_message(refusal: &Refusal) -> &'static str {
    match refusal {
        Refusal::LockedOut => "Too many incorrect PINs. Try again in 15 minutes.",
        Refusal::Busy => "The desktop is busy pairing another device. Try again in a moment.",
    }
}

/// The persisted pairing PIN, generating a six-digit one when absent or unusable, because a
/// constant default would ship every install the same PIN.
pub fn ensure_pairing_pin(db: &crate::db::Db) -> String {
    match db.get_setting("remote_sync_pin").filter(|p| is_valid_pin(p)) {
        Some(pin) => pin,
        None => {
            let pin = format!("{:06}", rand::random::<u32>() % 1_000_000);
            db.set_setting("remote_sync_pin", &pin);
            pin
        }
    }
}

async fn handle_connection(
    stream: TcpStream,
    peer_addr: SocketAddr,
    b_tx: broadcast::Sender<String>,
    mut b_rx: broadcast::Receiver<String>,
    state_ref: Arc<RwLock<Option<Arc<AppState>>>>,
    connected_clients: Arc<RwLock<Vec<ConnectedClient>>>,
    connected_client_count: Arc<AtomicUsize>,
    paired_devices: Arc<RwLock<Vec<PairedDevice>>>,
    pairing_pin: Arc<RwLock<String>>,
    pairing_gate: Arc<PairingGate>,
) {
    let ws_stream = match tokio_tungstenite::accept_async(stream).await {
        Ok(ws) => ws,
        Err(e) => {
            tracing::debug!(error = %e, "WS handshake failed for {peer_addr}");
            return;
        }
    };

    let (mut ws_sender, mut ws_receiver) = ws_stream.split();
    let client_id = format!("{peer_addr}");
    let client_ip = peer_addr.ip().to_string();

    let ticket = match pairing_gate.admit(peer_addr.ip(), Instant::now()) {
        Ok(ticket) => ticket,
        Err(refusal) => {
            tracing::warn!(%client_ip, ?refusal, "remote sync: handshake refused");
            let msg = SyncWireMessage::AuthResult {
                success: false,
                session_token: None,
                message: Some(refusal_message(&refusal).into()),
            };
            if let Ok(json) = serde_json::to_string(&msg) {
                let _ = ws_sender.send(Message::Text(json.into())).await;
            }
            return;
        }
    };

    let now_secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();

    let mut client_info = ConnectedClient {
        id: client_id.clone(),
        name: format!("Mobile ({client_ip})"),
        ip: client_ip.clone(),
        connected_at: now_secs,
    };

    let nonce = format!("{:032x}", rand::random::<u128>());
    let session_token = format!("{:032x}", rand::random::<u128>());

    let valid_tokens: std::collections::HashSet<String> = {
        let devices = paired_devices.read().await;
        devices.iter().map(|d| d.session_token.clone()).collect()
    };

    let authed = {
        let mut tx = (&mut ws_sender).with(|text: String| {
            std::future::ready(Ok::<_, tokio_tungstenite::tungstenite::Error>(Message::Text(
                text.into(),
            )))
        });
        // Stopping at the first transport error ends the stream, which run_handshake reads as an
        // abandoned handshake; text frames pass through and every other kind becomes None to skip.
        let mut rx =
            (&mut ws_receiver).take_while(|frame| std::future::ready(frame.is_ok())).map(|frame| {
                match frame {
                    Ok(Message::Text(text)) => Some(text.to_string()),
                    _ => None,
                }
            });
        let is_trusted = move |tok: &str| valid_tokens.contains(tok);
        // Bounded so an unauthenticated peer cannot hold a socket open indefinitely.
        tokio::time::timeout(
            std::time::Duration::from_secs(30),
            run_handshake(
                &mut rx,
                &mut tx,
                &nonce,
                &get_device_name(),
                || async { pairing_pin.read().await.clone() },
                &session_token,
                is_trusted,
            ),
        )
        .await
    };

    let (client_name_raw, used_token) = match authed {
        Ok(HandshakeOutcome::Authenticated { client_device_name, session_token: tok }) => {
            ticket.succeeded();
            (client_device_name, tok)
        }
        Ok(HandshakeOutcome::WrongPin) => {
            ticket.wrong_pin();
            tracing::warn!("remote sync: wrong PIN from {client_ip}");
            return;
        }
        // Dropping the ticket unsettled refunds the guess, so a Wi-Fi flap locks nobody out.
        _ => {
            tracing::debug!("remote sync: handshake abandoned by {client_ip}");
            return;
        }
    };

    let assigned_name = {
        let mut devices = paired_devices.write().await;
        let matched = devices.iter_mut().find(|d| {
            if let Some(ref tok) = used_token {
                d.session_token == *tok
            } else {
                d.original_name == client_name_raw
            }
        });

        if let Some(d) = matched {
            d.last_seen = now_secs;
            if let Some(ref tok) = used_token {
                d.session_token = tok.clone();
            }
            d.name.clone()
        } else {
            let tok = used_token.unwrap_or_else(|| session_token.clone());
            let new_device = PairedDevice {
                id: format!("{:016x}", rand::random::<u64>()),
                name: client_name_raw.clone(),
                original_name: client_name_raw.clone(),
                session_token: tok,
                is_favorite: false,
                paired_at: now_secs,
                last_seen: now_secs,
            };
            let name = new_device.name.clone();
            devices.push(new_device);
            name
        }
    };

    if let Some(app_state) = state_ref.read().await.as_ref() {
        let devices = paired_devices.read().await;
        if let Ok(json) = serde_json::to_string(&*devices) {
            app_state.db.set_setting("remote_sync_paired_devices", &json);
        }
    }

    client_info.name = assigned_name;
    connected_client_count.fetch_add(1, Ordering::Relaxed);
    {
        let mut clients = connected_clients.write().await;
        clients.push(client_info.clone());
    }

    if let Some(app_state) = state_ref.read().await.as_ref() {
        let snapshot = app_state.playback_snapshot().await;
        let state = room_state_from_snapshot(&snapshot);
        let state_msg = SyncWireMessage::SyncState { state };
        let _ =
            ws_sender.send(Message::Text(serde_json::to_string(&state_msg).unwrap().into())).await;
    }

    // Active session loop
    loop {
        tokio::select! {
            broadcast_msg = b_rx.recv() => {
                if let Ok(text) = broadcast_msg {
                    if ws_sender.send(Message::Text(text.into())).await.is_err() {
                        break;
                    }
                }
            }
            client_msg = ws_receiver.next() => {
                match client_msg {
                    Some(Ok(Message::Text(t))) => {
                        if let Ok(wire_msg) = serde_json::from_str::<SyncWireMessage>(&t) {
                            match wire_msg {
                                SyncWireMessage::PlaybackAction { action } => {
                                    if let Some(app_state) = state_ref.read().await.as_ref() {
                                        let is_track_change = matches!(
                                            action.kind.as_str(),
                                            "change_track" | "transfer_to_desktop" | "sync_queue_from_mobile" | "next_track" | "next" | "previous_track" | "prev" | "previous"
                                        );
                                        apply_remote_action(app_state, action).await;
                                        // Broadcast updated state immediately for control actions.
                                        // (Track changes broadcast the true loaded track from emit_now_playing once resolved)
                                        if !is_track_change {
                                            let snapshot = app_state.playback_snapshot().await;
                                            let state = room_state_from_snapshot(&snapshot);
                                            let msg = SyncWireMessage::SyncState { state };
                                            if let Ok(json) = serde_json::to_string(&msg) {
                                                let _ = b_tx.send(json);
                                            }
                                        }
                                    }
                                }
                                SyncWireMessage::Ping => {
                                    let _ = ws_sender.send(Message::Text(r#"{"type":"pong"}"#.into())).await;
                                }
                                _ => {}
                            }
                        }
                    }
                    Some(Ok(Message::Ping(d))) => {
                        let _ = ws_sender.send(Message::Pong(d)).await;
                    }
                    _ => break,
                }
            }
        }
    }

    // Cleanup client on disconnect
    connected_client_count.fetch_sub(1, Ordering::Relaxed);
    {
        let mut clients = connected_clients.write().await;
        clients.retain(|c| c.id != client_id);
    }
}

async fn apply_remote_action(state: &Arc<AppState>, action: RemotePlaybackAction) {
    if state.spotify_connect.is_active() {
        match action.kind.as_str() {
            "play" => {
                let _ = crate::commands::spotify_play_pause_impl(state, true).await;
            }
            "pause" | "transfer_to_phone" => {
                let _ = crate::commands::spotify_play_pause_impl(state, false).await;
            }
            "toggle" => {
                let is_playing = state
                    .spotify_connect
                    .get_current_state()
                    .map(|s| s.is_playing)
                    .unwrap_or(false);
                let _ = crate::commands::spotify_play_pause_impl(state, !is_playing).await;
            }
            "seek" => {
                let _ = crate::commands::spotify_seek_impl(state, action.position_ms as u64).await;
            }
            "next_track" | "next" => {
                let _ = crate::commands::spotify_next_track_impl(state).await;
            }
            "previous_track" | "prev" | "previous" => {
                let _ = crate::commands::spotify_previous_track_impl(state).await;
            }
            "set_volume" => {
                let vol = (action.volume * 100.0).clamp(0.0, 100.0) as i64;
                let _ = state.player.set_volume(vol);
                let _ = state.app.emit("volume", vol);
                let _ = crate::commands::spotify_set_volume_impl(state, vol as u8).await;
            }
            _ => {}
        }
        if !matches!(
            action.kind.as_str(),
            "change_track" | "transfer_to_desktop" | "sync_queue_from_mobile"
        ) {
            return;
        }
    }

    match action.kind.as_str() {
        "play" => {
            let _ = state.player.play();
            state.media_set_playing(true);
            crate::tray::set_playing(&state.app, true);
            let _ = state.app.emit("playback-state", "playing");
        }
        "toggle" => {
            state.resume_or_toggle().await;
        }
        "pause" | "transfer_to_phone" => {
            let _ = state.player.pause();
            state.media_set_playing(false);
            crate::tray::set_playing(&state.app, false);
            let _ = state.app.emit("playback-state", "paused");
        }
        "seek" => {
            let pos = action.position_ms as f64 / 1000.0;
            let _ = state.user_seek(pos).await;
            let _ = state.app.emit("position", serde_json::json!({ "position": pos }));
        }
        "next_track" | "next" => {
            state.next_in_queue().await;
        }
        "previous_track" | "prev" | "previous" => {
            state.prev_in_queue().await;
        }
        "change_track" | "transfer_to_desktop" | "sync_queue_from_mobile" => {
            if state.spotify_connect.is_active() {
                let _ = crate::commands::spotify_play_pause_impl(state, false).await;
            }
            if let Some(queue) = action.queue.filter(|q| !q.is_empty()) {
                let items: Vec<innertube::SongItem> = queue
                    .into_iter()
                    .map(|t| innertube::SongItem {
                        video_id: t.id,
                        title: t.title,
                        artists: t.artist,
                        thumbnail: t.thumbnail,
                        duration: if t.duration_ms > 0 {
                            Some(((t.duration_ms / 1000) as i64).to_string())
                        } else {
                            None
                        },
                        ..Default::default()
                    })
                    .collect();

                let start_idx = action
                    .track
                    .as_ref()
                    .and_then(|t| items.iter().position(|item| item.video_id == t.id))
                    .unwrap_or(0);

                state
                    .play_tracks(
                        items,
                        Some(start_idx),
                        None,
                        Some("Nocturne Mobile".to_string()),
                        false,
                        None,
                    )
                    .await;
            } else if let Some(track) = action.track {
                let queue_idx = state.find_in_queue(&track.id).await;
                if let Some(idx) = queue_idx {
                    state.play_index(idx).await;
                } else {
                    let song = innertube::SongItem {
                        video_id: track.id,
                        title: track.title,
                        artists: track.artist,
                        thumbnail: track.thumbnail,
                        duration: None,
                        ..Default::default()
                    };
                    state.play_song(song).await;
                }
            }

            if action.position_ms > 0 {
                let pos = action.position_ms as f64 / 1000.0;
                let _ = state.user_seek(pos).await;
                let _ = state.app.emit("position", serde_json::json!({ "position": pos }));
            }

            if action.kind == "sync_queue_from_mobile" && !action.playing {
                let _ = state.player.pause();
                state.media_set_playing(false);
                crate::tray::set_playing(&state.app, false);
                let _ = state.app.emit("playback-state", "paused");
            }
        }
        "set_volume" => {
            let vol = (action.volume * 100.0).clamp(0.0, 100.0) as i64;
            let _ = state.player.set_volume(vol);
            let _ = state.app.emit("volume", vol);
        }
        _ => {}
    }
}

pub fn room_state_from_snapshot(v: &Value) -> RoomState {
    let now_obj = v.get("now").filter(|n| !n.is_null());
    let (video_id, title, artists, thumbnail, duration_ms) = if let Some(n) = now_obj {
        let dur_ms = n
            .get("duration_ms")
            .and_then(Value::as_i64)
            .or_else(|| {
                n.get("duration")
                    .and_then(Value::as_str)
                    .map(|s| crate::state::parse_duration_ms(Some(s)))
            })
            .or_else(|| n.get("duration").and_then(Value::as_f64).map(|d| (d * 1000.0) as i64))
            .or_else(|| v.get("duration_ms").and_then(Value::as_i64))
            .or_else(|| v.get("duration").and_then(Value::as_f64).map(|d| (d * 1000.0) as i64))
            .unwrap_or(0);
        (
            n.get("videoId").and_then(Value::as_str).unwrap_or_default().to_string(),
            n.get("title").and_then(Value::as_str).unwrap_or_default().to_string(),
            n.get("artists").and_then(Value::as_str).unwrap_or_default().to_string(),
            n.get("thumbnail").and_then(Value::as_str).map(str::to_string),
            dur_ms,
        )
    } else {
        let dur_ms = v
            .get("duration_ms")
            .and_then(Value::as_i64)
            .or_else(|| {
                v.get("duration")
                    .and_then(Value::as_str)
                    .map(|s| crate::state::parse_duration_ms(Some(s)))
            })
            .or_else(|| v.get("duration").and_then(Value::as_f64).map(|d| (d * 1000.0) as i64))
            .unwrap_or(0);
        (
            v.get("videoId").and_then(Value::as_str).unwrap_or_default().to_string(),
            v.get("title").and_then(Value::as_str).unwrap_or_default().to_string(),
            v.get("artists").and_then(Value::as_str).unwrap_or_default().to_string(),
            v.get("thumbnail").and_then(Value::as_str).map(str::to_string),
            dur_ms,
        )
    };

    let paused = v.get("paused").and_then(Value::as_bool).unwrap_or(false);
    let playing = v.get("playing").and_then(Value::as_bool).unwrap_or(!paused);
    let position = v.get("position").and_then(Value::as_f64).unwrap_or(0.0);
    let volume = v.get("volume").and_then(Value::as_f64).unwrap_or(100.0) / 100.0;

    let track = if !video_id.is_empty() {
        Some(Track {
            id: video_id,
            title,
            artist: artists,
            thumbnail,
            duration_ms,
            queued_by: None,
        })
    } else {
        None
    };

    let queue: Vec<Track> = v
        .get("queue")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let id = item.get("id").and_then(Value::as_str)?.to_string();
                    let title =
                        item.get("title").and_then(Value::as_str).unwrap_or_default().to_string();
                    let artist =
                        item.get("artist").and_then(Value::as_str).unwrap_or_default().to_string();
                    let thumbnail =
                        item.get("thumbnail").and_then(Value::as_str).map(str::to_string);
                    let duration_ms = item.get("duration_ms").and_then(Value::as_i64).unwrap_or(0);
                    Some(Track { id, title, artist, thumbnail, duration_ms, queued_by: None })
                })
                .collect()
        })
        .unwrap_or_default();

    let now_ms =
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64;

    RoomState {
        room_code: "DIRECT".into(),
        host_id: "desktop".into(),
        users: vec![],
        current_track: track,
        is_playing: playing,
        position_ms: (position * 1000.0) as i64,
        last_update_ms: now_ms,
        volume,
        queue,
        guest_controls_enabled: false,
    }
}

pub fn get_local_ip() -> String {
    use std::net::UdpSocket as StdUdpSocket;
    if let Ok(socket) = StdUdpSocket::bind("0.0.0.0:0") {
        if socket.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = socket.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".into()
}

pub fn get_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "Nocturne PC".into())
}
