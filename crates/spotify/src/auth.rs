//! Spotify dual-grant PKCE authentication ported from Spotifast (`src/auth.rs`).
//! - Playback grant: Spotify desktop client ID (`65b708073fc0480ea92a077233ca87bd`), zero setup.
//! - Personal Web API grant: user's own Spotify app Client ID for full Web API catalog & Connect.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use librespot_core::authentication::Credentials;
use rand::RngCore;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

use crate::models::{SettingsStore, SpotifyAuthStatus};

/// Spotify's own desktop client identity, used by librespot for streaming & Spirc Connect.
pub const PLAYBACK_CLIENT_ID: &str = "65b708073fc0480ea92a077233ca87bd";
pub const PLAYBACK_REDIRECT_URI: &str = "http://127.0.0.1:8898/login";
pub const PLAYBACK_PORT: u16 = 8898;

/// Personal Web API redirect URI (kept on 8888/callback so existing Nocturne Spotify apps keep working).
pub const WEB_REDIRECT_URI: &str = "http://127.0.0.1:8888/callback";
pub const WEB_PORT: u16 = 8888;

const WEB_SCOPES: &str = concat!(
    "user-read-private user-read-email user-library-read user-library-modify ",
    "playlist-read-private playlist-read-collaborative playlist-modify-public ",
    "playlist-modify-private user-follow-read user-follow-modify ",
    "user-read-recently-played user-top-read user-read-playback-state ",
    "user-modify-playback-state user-read-currently-playing"
);

pub const SETTING_CLIENT_ID: &str = "spotify_client_id";
pub const SETTING_SP_DC: &str = "spotify_sp_dc";
pub const SETTING_ACCESS_TOKEN: &str = "spotify_access_token";
pub const SETTING_REFRESH_TOKEN: &str = "spotify_refresh_token";
pub const SETTING_TOKEN_EXPIRES_AT: &str = "spotify_token_expires_at";
pub const SETTING_USER_NAME: &str = "spotify_user_name";
pub const SETTING_USER_AVATAR: &str = "spotify_user_avatar";
pub const SETTING_USER_ID: &str = "spotify_user_id";

pub struct SpotifyAuth {
    store: Arc<dyn SettingsStore>,
    http: reqwest::Client,
    cache_dir: std::path::PathBuf,
    refresh_lock: Mutex<()>,
    login_cancel: std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    login_lock: Mutex<()>,
}

impl SpotifyAuth {
    pub fn new(
        store: Arc<dyn SettingsStore>,
        http: reqwest::Client,
        cache_dir: std::path::PathBuf,
    ) -> Self {
        Self {
            store,
            http,
            cache_dir,
            refresh_lock: Mutex::new(()),
            login_cancel: std::sync::Mutex::new(None),
            login_lock: Mutex::new(()),
        }
    }

    pub fn cache_dir(&self) -> &std::path::Path {
        &self.cache_dir
    }

    pub fn has_playback_credentials(&self) -> bool {
        self.cache_dir.join("credentials.json").exists()
    }

    pub fn auth_status(&self) -> SpotifyAuthStatus {
        let client_id = self.store.get(SETTING_CLIENT_ID).unwrap_or_default();
        let sp_dc = self.store.get(SETTING_SP_DC).unwrap_or_default();
        let token = self.store.get(SETTING_ACCESS_TOKEN).unwrap_or_default();
        let refresh = self.store.get(SETTING_REFRESH_TOKEN).unwrap_or_default();
        let playback_logged_in = self.has_playback_credentials();
        let web_logged_in = !token.is_empty() || !refresh.is_empty();
        SpotifyAuthStatus {
            logged_in: web_logged_in || playback_logged_in,
            playback_logged_in,
            client_id_configured: !client_id.trim().is_empty(),
            sp_dc_configured: !sp_dc.trim().is_empty(),
            display_name: self.store.get(SETTING_USER_NAME).filter(|s| !s.is_empty()),
            avatar_url: self.store.get(SETTING_USER_AVATAR).filter(|s| !s.is_empty()),
            user_id: self.store.get(SETTING_USER_ID).filter(|s| !s.is_empty()),
        }
    }

    pub fn save_credentials(&self, client_id: &str, sp_dc: Option<&str>) {
        let trimmed = client_id.trim();
        if trimmed.is_empty() {
            self.store.delete(SETTING_CLIENT_ID);
        } else {
            self.store.set(SETTING_CLIENT_ID, trimmed);
        }
        if let Some(cookie) = sp_dc {
            let c = cookie.trim();
            if c.is_empty() {
                self.store.delete(SETTING_SP_DC);
            } else {
                self.store.set(SETTING_SP_DC, c);
            }
        }
    }

    pub fn logout(&self) {
        for key in [
            SETTING_ACCESS_TOKEN,
            SETTING_REFRESH_TOKEN,
            SETTING_TOKEN_EXPIRES_AT,
            SETTING_USER_NAME,
            SETTING_USER_AVATAR,
            SETTING_USER_ID,
        ] {
            self.store.delete(key);
        }
        let _ = std::fs::remove_file(self.cache_dir.join("credentials.json"));
    }

    /// 1-click Spotifast Playback PKCE login (no Spotify Developer Client ID required).
    /// Returns a `librespot` `Credentials` ready to connect `Session` + `Spirc`.
    pub async fn start_playback_pkce_login(
        &self,
        open_browser: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<Credentials, String> {
        let token = self
            .run_pkce_flow(
                PLAYBACK_CLIENT_ID,
                PLAYBACK_PORT,
                PLAYBACK_REDIRECT_URI,
                "streaming",
                open_browser,
            )
            .await?;
        Ok(Credentials::with_access_token(token.access_token))
    }

    /// Personal Spotify Web API PKCE login using the user's configured Client ID.
    pub async fn start_web_pkce_login(
        &self,
        open_browser: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<SpotifyAuthStatus, String> {
        let client_id = self
            .store
            .get(SETTING_CLIENT_ID)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                "Enter your Spotify Client ID first (from developer.spotify.com/dashboard)"
                    .to_string()
            })?;

        let tokens = self
            .run_pkce_flow(&client_id, WEB_PORT, WEB_REDIRECT_URI, WEB_SCOPES, open_browser)
            .await?;

        self.store.set(SETTING_ACCESS_TOKEN, &tokens.access_token);
        if let Some(ref rt) = tokens.refresh_token {
            self.store.set(SETTING_REFRESH_TOKEN, rt);
        }
        self.store.set(SETTING_TOKEN_EXPIRES_AT, &tokens.expires_at.to_string());

        let _ = self.fetch_and_store_profile(&tokens.access_token).await;
        Ok(self.auth_status())
    }

    pub async fn valid_web_access_token(&self) -> Result<String, String> {
        let now = now_secs();
        let expires_at = self
            .store
            .get(SETTING_TOKEN_EXPIRES_AT)
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        if let Some(token) = self.store.get(SETTING_ACCESS_TOKEN).filter(|s| !s.is_empty()) {
            if now + 60 < expires_at {
                return Ok(token);
            }
        }

        let _guard = self.refresh_lock.lock().await;
        let expires_at = self
            .store
            .get(SETTING_TOKEN_EXPIRES_AT)
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        if let Some(token) = self.store.get(SETTING_ACCESS_TOKEN).filter(|s| !s.is_empty()) {
            if now_secs() + 60 < expires_at {
                return Ok(token);
            }
        }

        let refresh_token = self
            .store
            .get(SETTING_REFRESH_TOKEN)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Spotify Web API not signed in".to_string())?;
        let client_id = self
            .store
            .get(SETTING_CLIENT_ID)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Spotify Client ID missing".to_string())?;

        let resp = self
            .http
            .post("https://accounts.spotify.com/api/token")
            .form(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token.as_str()),
                ("client_id", client_id.as_str()),
            ])
            .send()
            .await
            .map_err(|e| format!("Spotify token refresh failed: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(format!("Spotify token refresh rejected ({status}): {text}"));
        }

        let body: Value =
            resp.json().await.map_err(|e| format!("Invalid Spotify refresh JSON: {e}"))?;
        let access = body
            .get("access_token")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing access_token in refresh response".to_string())?
            .to_string();
        let expires_in = body.get("expires_in").and_then(Value::as_u64).unwrap_or(3600);
        self.store.set(SETTING_ACCESS_TOKEN, &access);
        self.store.set(SETTING_TOKEN_EXPIRES_AT, &(now_secs() + expires_in).to_string());
        if let Some(new_rt) = body.get("refresh_token").and_then(Value::as_str) {
            if !new_rt.is_empty() {
                self.store.set(SETTING_REFRESH_TOKEN, new_rt);
            }
        }
        Ok(access)
    }

    pub fn set_profile_username(&self, username: &str) {
        if !username.trim().is_empty() && self.store.get(SETTING_USER_NAME).is_none() {
            self.store.set(SETTING_USER_NAME, username.trim());
        }
    }

    async fn fetch_and_store_profile(&self, access_token: &str) -> Result<(), String> {
        let resp = self
            .http
            .get("https://api.spotify.com/v1/me")
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Ok(());
        }
        let me: Value = resp.json().await.map_err(|e| e.to_string())?;
        if let Some(name) = me.get("display_name").and_then(Value::as_str) {
            if !name.trim().is_empty() {
                self.store.set(SETTING_USER_NAME, name.trim());
            }
        }
        if let Some(id) = me.get("id").and_then(Value::as_str) {
            if !id.trim().is_empty() {
                self.store.set(SETTING_USER_ID, id.trim());
            }
        }
        if let Some(url) =
            me.pointer("/images/0/url").and_then(Value::as_str).filter(|s| !s.is_empty())
        {
            self.store.set(SETTING_USER_AVATAR, url);
        }
        Ok(())
    }

    async fn run_pkce_flow(
        &self,
        client_id: &str,
        port: u16,
        redirect_uri: &str,
        scopes: &str,
        open_browser: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<TokenSet, String> {
        if let Some(prev) = self.login_cancel.lock().unwrap().take() {
            let _ = prev.send(());
        }
        let _login_guard = self.login_lock.lock().await;
        let (cancel_tx, mut cancel_rx) = tokio::sync::oneshot::channel::<()>();
        *self.login_cancel.lock().unwrap() = Some(cancel_tx);

        let verifier = random_pkce_verifier();
        let challenge = pkce_challenge(&verifier);
        let state_nonce = random_nonce();

        let listener = TcpListener::bind(("127.0.0.1", port))
            .await
            .map_err(|e| format!("Could not bind loopback callback port {port}: {e}"))?;

        let auth_url = format!(
            "https://accounts.spotify.com/authorize?response_type=code&client_id={}&scope={}&redirect_uri={}&state={}&code_challenge_method=S256&code_challenge={}",
            urlencoding::encode(client_id),
            urlencoding::encode(scopes),
            urlencoding::encode(redirect_uri),
            urlencoding::encode(&state_nonce),
            urlencoding::encode(&challenge),
        );
        open_browser(&auth_url)?;

        let code = tokio::select! {
            _ = &mut cancel_rx => return Err("Spotify sign-in cancelled".to_string()),
            _ = tokio::time::sleep(Duration::from_secs(180)) => {
                return Err("Spotify sign-in timed out after 3 minutes".to_string());
            }
            res = accept_oauth_callback(&listener, &state_nonce) => res?,
        };

        let resp = self
            .http
            .post("https://accounts.spotify.com/api/token")
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("redirect_uri", redirect_uri),
                ("client_id", client_id),
                ("code_verifier", verifier.as_str()),
            ])
            .send()
            .await
            .map_err(|e| format!("Spotify token exchange failed: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(format!("Spotify token exchange rejected ({status}): {text}"));
        }

        let body: Value =
            resp.json().await.map_err(|e| format!("Invalid Spotify token JSON: {e}"))?;
        let access_token = body
            .get("access_token")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing access_token in Spotify response".to_string())?
            .to_string();
        let refresh_token =
            body.get("refresh_token").and_then(Value::as_str).map(ToString::to_string);
        let expires_in = body.get("expires_in").and_then(Value::as_u64).unwrap_or(3600);

        Ok(TokenSet { access_token, refresh_token, expires_at: now_secs() + expires_in })
    }
}

struct TokenSet {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: u64,
}

async fn accept_oauth_callback(
    listener: &TcpListener,
    expected_state: &str,
) -> Result<String, String> {
    loop {
        let (mut stream, _) =
            listener.accept().await.map_err(|e| format!("Callback accept failed: {e}"))?;
        let mut buf = [0u8; 4096];
        let n = stream.read(&mut buf).await.unwrap_or(0);
        if n == 0 {
            continue;
        }
        let req = String::from_utf8_lossy(&buf[..n]);
        let first_line = req.lines().next().unwrap_or("");
        let path = first_line.split_whitespace().nth(1).unwrap_or("");
        if !path.contains('?') {
            let _ = stream
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
            continue;
        }
        let query = path.split_once('?').map(|(_, q)| q).unwrap_or("");
        let mut code = None;
        let mut state = None;
        let mut err = None;
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                let decoded = urlencoding::decode(v).unwrap_or_default().into_owned();
                match k {
                    "code" => code = Some(decoded),
                    "state" => state = Some(decoded),
                    "error" => err = Some(decoded),
                    _ => {}
                }
            }
        }

        let html = if let Some(ref e) = err {
            format!(
                "<!doctype html><html><body style='font-family:system-ui;background:#0a0a0a;color:#fff;display:grid;place-items:center;height:100vh'><div><h2>Spotify sign-in failed</h2><p>{e}</p><p>You can close this tab.</p></div></body></html>"
            )
        } else {
            "<!doctype html><html><body style='font-family:system-ui;background:#0a0a0a;color:#fff;display:grid;place-items:center;height:100vh'><div><h2>Connected to Nocturne</h2><p>You can close this tab and return to Nocturne.</p></div></body></html>".to_string()
        };
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            html.len(),
            html
        );
        let _ = stream.write_all(response.as_bytes()).await;
        let _ = stream.shutdown().await;

        if let Some(e) = err {
            return Err(format!("Spotify authorization denied: {e}"));
        }
        if state.as_deref() != Some(expected_state) {
            return Err("Spotify OAuth state mismatch".to_string());
        }
        if let Some(c) = code {
            return Ok(c);
        }
    }
}

fn random_pkce_verifier() -> String {
    let mut bytes = [0u8; 48];
    rand::thread_rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn pkce_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

fn random_nonce() -> String {
    let mut bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}
