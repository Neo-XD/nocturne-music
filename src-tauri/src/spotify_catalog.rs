//! Spotify catalog, OAuth PKCE authentication, and Connect Web API client.
//! Maps Spotify API responses into shared `innertube::*` DTOs so Svelte views stay source-agnostic.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use innertube::{
    AlbumPage, ArtistCarousel, ArtistPage, ArtistRun, BrowseItem, HomePage, PlaylistContinuation,
    PlaylistPage, SearchResults, Section, SongItem,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

use crate::db::Db;

const SETTING_CLIENT_ID: &str = "spotify_client_id";
const SETTING_SP_DC: &str = "spotify_sp_dc";
const SETTING_ACCESS_TOKEN: &str = "spotify_access_token";
const SETTING_REFRESH_TOKEN: &str = "spotify_refresh_token";
const SETTING_TOKEN_EXPIRES_AT: &str = "spotify_token_expires_at";
const SETTING_USER_NAME: &str = "spotify_user_name";
const SETTING_USER_AVATAR: &str = "spotify_user_avatar";
const SETTING_USER_ID: &str = "spotify_user_id";

const REDIRECT_URI: &str = "http://127.0.0.1:8888/callback";
const OAUTH_SCOPES: &str = concat!(
    "user-read-private user-read-email user-library-read user-library-modify ",
    "playlist-read-private playlist-read-collaborative playlist-modify-public ",
    "playlist-modify-private user-follow-read user-follow-modify ",
    "user-read-recently-played user-top-read user-read-playback-state ",
    "user-modify-playback-state user-read-currently-playing"
);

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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyAuthStatus {
    pub logged_in: bool,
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

pub struct SpotifyCatalog {
    db: Arc<Db>,
    http: reqwest::Client,
    // Serializes token refresh so parallel requests never race on Spotify's rotating refresh token.
    refresh_lock: Mutex<()>,
    // Cancels and serializes in-flight loopback OAuth listeners so retries never collide on port 8888.
    login_cancel: std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    login_lock: Mutex<()>,
}

impl SpotifyCatalog {
    pub fn new(db: Arc<Db>) -> Self {
        Self {
            db,
            http: crate::http::client().clone(),
            refresh_lock: Mutex::new(()),
            login_cancel: std::sync::Mutex::new(None),
            login_lock: Mutex::new(()),
        }
    }

    pub fn auth_status(&self) -> SpotifyAuthStatus {
        let client_id = self.db.get_setting(SETTING_CLIENT_ID).unwrap_or_default();
        let sp_dc = self.db.get_setting(SETTING_SP_DC).unwrap_or_default();
        let token = self.db.get_setting(SETTING_ACCESS_TOKEN).unwrap_or_default();
        let refresh = self.db.get_setting(SETTING_REFRESH_TOKEN).unwrap_or_default();
        let logged_in = !token.is_empty() || !refresh.is_empty();
        SpotifyAuthStatus {
            logged_in,
            client_id_configured: !client_id.trim().is_empty(),
            sp_dc_configured: !sp_dc.trim().is_empty(),
            display_name: self.db.get_setting(SETTING_USER_NAME).filter(|s| !s.is_empty()),
            avatar_url: self.db.get_setting(SETTING_USER_AVATAR).filter(|s| !s.is_empty()),
            user_id: self.db.get_setting(SETTING_USER_ID).filter(|s| !s.is_empty()),
        }
    }

    pub fn save_credentials(&self, client_id: &str, sp_dc: Option<&str>) {
        self.db.set_setting(SETTING_CLIENT_ID, client_id.trim());
        if let Some(cookie) = sp_dc {
            self.db.set_setting(SETTING_SP_DC, cookie.trim());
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
            self.db.set_setting(key, "");
        }
    }

    /// Runs Spotify OAuth PKCE login via a loopback listener on `127.0.0.1:8888/callback`.
    pub async fn start_pkce_login<F>(&self, open_url: F) -> Result<SpotifyAuthStatus, String>
    where
        F: FnOnce(&str) -> Result<(), String>,
    {
        let client_id = self
            .db
            .get_setting(SETTING_CLIENT_ID)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                "Set your Spotify Developer App Client ID in Settings → Spotify first.".to_string()
            })?;

        if let Some(prev) = self.login_cancel.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = prev.send(());
        }
        let _login_guard = self.login_lock.lock().await;

        let verifier = random_pkce_verifier();
        let challenge = pkce_challenge(&verifier);
        let state_nonce = random_pkce_verifier();

        let listener = TcpListener::bind("127.0.0.1:8888").await.map_err(|e| {
            if e.kind() == std::io::ErrorKind::AddrInUse {
                format!(
                    "Port 8888 on 127.0.0.1 is already in use by another app. Close the app using port 8888 and try again. ({e})"
                )
            } else {
                format!("Failed to bind OAuth callback on 127.0.0.1:8888: {e}")
            }
        })?;

        let (cancel_tx, mut cancel_rx) = tokio::sync::oneshot::channel::<()>();
        *self.login_cancel.lock().unwrap_or_else(|e| e.into_inner()) = Some(cancel_tx);

        let auth_url = format!(
            "https://accounts.spotify.com/authorize?response_type=code&client_id={}&scope={}&redirect_uri={}&state={}&code_challenge_method=S256&code_challenge={}",
            urlencoding::encode(&client_id),
            urlencoding::encode(OAUTH_SCOPES),
            urlencoding::encode(REDIRECT_URI),
            urlencoding::encode(&state_nonce),
            urlencoding::encode(&challenge),
        );
        if let Err(err) = open_url(&auth_url) {
            let _ = self.login_cancel.lock().unwrap_or_else(|e| e.into_inner()).take();
            return Err(err);
        }

        let code_res = tokio::time::timeout(std::time::Duration::from_secs(180), async move {
            loop {
                let accept = tokio::select! {
                    biased;
                    _ = &mut cancel_rx => {
                        return Err("Spotify sign-in cancelled by a newer attempt".to_string());
                    }
                    res = listener.accept() => res,
                };
                let (mut stream, _) =
                    accept.map_err(|e| format!("Callback accept failed: {e}"))?;
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let path = first_line.split_whitespace().nth(1).unwrap_or("");
                if !path.starts_with("/callback") {
                    let _ = stream
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .await;
                    continue;
                }
                let query = path.split_once('?').map(|(_, q)| q).unwrap_or("");

                let mut code = None;
                let mut returned_state = None;
                let mut error = None;
                for pair in query.split('&') {
                    if let Some((k, v)) = pair.split_once('=') {
                        let dec = urlencoding::decode(v).map(|c| c.into_owned()).unwrap_or_default();
                        match k {
                            "code" => code = Some(dec),
                            "state" => returned_state = Some(dec),
                            "error" => error = Some(dec),
                            _ => {}
                        }
                    }
                }

                let html = if error.is_some() || code.is_none() {
                    "<html><body style='font-family:sans-serif;background:#111;color:#fff;padding:32px'><h2>Spotify Sign-In Failed</h2><p>You can close this tab and return to Nocturne.</p></body></html>"
                } else {
                    "<html><body style='font-family:sans-serif;background:#111;color:#1DB954;padding:32px'><h2>Connected to Nocturne</h2><p>You can close this tab and return to Nocturne Music.</p></body></html>"
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    html.len(),
                    html
                );
                let _ = stream.write_all(resp.as_bytes()).await;

                if let Some(err) = error {
                    return Err(format!("Spotify authorization declined: {err}"));
                }
                if returned_state.as_deref() != Some(state_nonce.as_str()) {
                    return Err("OAuth state mismatch".to_string());
                }
                return code.ok_or_else(|| "Missing authorization code".to_string());
            }
        })
        .await;
        let _ = self.login_cancel.lock().unwrap_or_else(|e| e.into_inner()).take();
        let code = code_res
            .map_err(|_| "Timed out waiting for Spotify sign-in callback (3 min)".to_string())??;

        let resp = self
            .http
            .post("https://accounts.spotify.com/api/token")
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("redirect_uri", REDIRECT_URI),
                ("client_id", client_id.as_str()),
                ("code_verifier", verifier.as_str()),
            ])
            .send()
            .await
            .map_err(|e| format!("Token exchange failed: {e}"))?;

        if !resp.status().is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(format!("Spotify token exchange failed: {text}"));
        }
        let body: Value = resp.json().await.map_err(|e| format!("Invalid token JSON: {e}"))?;
        self.store_token_response(&body)?;
        let _ = self.refresh_profile().await;
        Ok(self.auth_status())
    }

    fn store_token_response(&self, body: &Value) -> Result<String, String> {
        let access = body
            .get("access_token")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Spotify response missing access_token".to_string())?;
        let expires_in = body.get("expires_in").and_then(Value::as_u64).unwrap_or(3600);
        let expires_at = now_secs() + expires_in.saturating_sub(60);

        self.db.set_setting(SETTING_ACCESS_TOKEN, access);
        self.db.set_setting(SETTING_TOKEN_EXPIRES_AT, &expires_at.to_string());
        if let Some(refresh) =
            body.get("refresh_token").and_then(Value::as_str).filter(|s| !s.is_empty())
        {
            self.db.set_setting(SETTING_REFRESH_TOKEN, refresh);
        }
        Ok(access.to_string())
    }

    pub async fn valid_access_token(&self) -> Result<String, String> {
        let current = self.db.get_setting(SETTING_ACCESS_TOKEN).unwrap_or_default();
        let expires_at = self
            .db
            .get_setting(SETTING_TOKEN_EXPIRES_AT)
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        if !current.is_empty() && now_secs() < expires_at {
            return Ok(current);
        }

        let _guard = self.refresh_lock.lock().await;
        // Re-check inside lock so concurrent callers reuse the freshly refreshed token.
        let current = self.db.get_setting(SETTING_ACCESS_TOKEN).unwrap_or_default();
        let expires_at = self
            .db
            .get_setting(SETTING_TOKEN_EXPIRES_AT)
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        if !current.is_empty() && now_secs() < expires_at {
            return Ok(current);
        }

        let refresh = self.db.get_setting(SETTING_REFRESH_TOKEN).unwrap_or_default();
        let client_id = self.db.get_setting(SETTING_CLIENT_ID).unwrap_or_default();
        if !refresh.is_empty() && !client_id.trim().is_empty() {
            let resp = self
                .http
                .post("https://accounts.spotify.com/api/token")
                .form(&[
                    ("grant_type", "refresh_token"),
                    ("refresh_token", refresh.as_str()),
                    ("client_id", client_id.trim()),
                ])
                .send()
                .await
                .map_err(|e| format!("Spotify token refresh failed: {e}"))?;
            if resp.status().is_success() {
                let body: Value = resp.json().await.map_err(|e| e.to_string())?;
                return self.store_token_response(&body);
            }
        }

        Err("Spotify account is not connected. Sign in under Settings → Spotify.".to_string())
    }

    async fn api_get(&self, path_and_query: &str) -> Result<Value, String> {
        let token = self.valid_access_token().await?;
        let url = if path_and_query.starts_with("http") {
            path_and_query.to_string()
        } else {
            format!("https://api.spotify.com/v1{path_and_query}")
        };
        let resp = self
            .http
            .get(&url)
            .bearer_auth(&token)
            .send()
            .await
            .map_err(|e| format!("Spotify API request failed: {e}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(format!("Spotify API HTTP {status}: {body}"));
        }
        resp.json::<Value>().await.map_err(|e| format!("Spotify JSON parse failed: {e}"))
    }

    async fn api_send(
        &self,
        method: reqwest::Method,
        path_and_query: &str,
        body: Option<Value>,
    ) -> Result<Option<Value>, String> {
        let token = self.valid_access_token().await?;
        let url = format!("https://api.spotify.com/v1{path_and_query}");
        let mut req = self.http.request(method, &url).bearer_auth(&token);
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req.send().await.map_err(|e| format!("Spotify API write failed: {e}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(format!("Spotify API HTTP {status}: {text}"));
        }
        let text = resp.text().await.unwrap_or_default();
        if text.trim().is_empty() {
            Ok(None)
        } else {
            Ok(serde_json::from_str(&text).ok())
        }
    }

    pub async fn refresh_profile(&self) -> Result<SpotifyAuthStatus, String> {
        let me = self.api_get("/me").await?;
        if let Some(name) = me.get("display_name").and_then(Value::as_str) {
            self.db.set_setting(SETTING_USER_NAME, name);
        }
        if let Some(id) = me.get("id").and_then(Value::as_str) {
            self.db.set_setting(SETTING_USER_ID, id);
        }
        if let Some(url) = best_image(me.get("images")) {
            self.db.set_setting(SETTING_USER_AVATAR, &url);
        }
        Ok(self.auth_status())
    }

    pub async fn home(&self) -> Result<HomePage, String> {
        let mut sections = Vec::new();

        if let Ok(recent) = self.api_get("/me/player/recently-played?limit=20").await {
            let mut seen = std::collections::HashSet::new();
            let items: Vec<BrowseItem> = recent
                .get("items")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|row| row.get("track"))
                .filter_map(track_to_browse_item)
                .filter(|item| seen.insert(item.id.clone()))
                .collect();
            if !items.is_empty() {
                sections.push(Section {
                    title: "Recently Played".into(),
                    kind: Some("songs"),
                    items,
                    more_browse_id: None,
                    more_params: None,
                });
            }
        }

        if let Ok(top_tracks) = self.api_get("/me/top/tracks?limit=15&time_range=short_term").await
        {
            let items: Vec<BrowseItem> = top_tracks
                .get("items")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(track_to_browse_item)
                .collect();
            if !items.is_empty() {
                sections.push(Section {
                    title: "Your Top Tracks".into(),
                    kind: Some("songs"),
                    items,
                    more_browse_id: None,
                    more_params: None,
                });
            }
        }

        if let Ok(playlists) = self.library_playlists().await {
            if !playlists.is_empty() {
                sections.push(Section {
                    title: "Your Playlists".into(),
                    kind: Some("playlists"),
                    items: playlists.into_iter().take(15).collect(),
                    more_browse_id: None,
                    more_params: None,
                });
            }
        }

        if let Ok(top_artists) =
            self.api_get("/me/top/artists?limit=12&time_range=medium_term").await
        {
            let items: Vec<BrowseItem> = top_artists
                .get("items")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(artist_to_browse_item)
                .collect();
            if !items.is_empty() {
                sections.push(Section {
                    title: "Your Top Artists".into(),
                    kind: Some("artists"),
                    items,
                    more_browse_id: None,
                    more_params: None,
                });
            }
        }

        if let Ok(releases) = self.api_get("/browse/new-releases?limit=15").await {
            let items: Vec<BrowseItem> = releases
                .get("albums")
                .and_then(|a| a.get("items"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(album_to_browse_item)
                .collect();
            if !items.is_empty() {
                sections.push(Section {
                    title: "New Releases".into(),
                    kind: Some("albums"),
                    items,
                    more_browse_id: None,
                    more_params: None,
                });
            }
        }

        Ok(HomePage { chips: Vec::new(), sections, continuation: None })
    }

    pub async fn search_songs(&self, query: &str) -> Result<Vec<SongItem>, String> {
        let q = format!("/search?q={}&type=track&limit=25", urlencoding::encode(query.trim()));
        let val = self.api_get(&q).await?;
        Ok(val
            .get("tracks")
            .and_then(|t| t.get("items"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(track_to_song_item)
            .collect())
    }

    pub async fn search_all(&self, query: &str) -> Result<SearchResults, String> {
        let q = format!(
            "/search?q={}&type=track,album,artist,playlist&limit=15",
            urlencoding::encode(query.trim())
        );
        let val = self.api_get(&q).await?;
        let songs: Vec<BrowseItem> = val
            .get("tracks")
            .and_then(|t| t.get("items"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(track_to_browse_item)
            .collect();
        let albums: Vec<BrowseItem> = val
            .get("albums")
            .and_then(|a| a.get("items"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(album_to_browse_item)
            .collect();
        let artists: Vec<BrowseItem> = val
            .get("artists")
            .and_then(|a| a.get("items"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(artist_to_browse_item)
            .collect();
        let playlists: Vec<BrowseItem> = val
            .get("playlists")
            .and_then(|p| p.get("items"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(playlist_to_browse_item)
            .collect();
        let mut top = Vec::new();
        if let Some(first) = songs.first().or_else(|| artists.first()) {
            top.push(first.clone());
        }
        Ok(SearchResults { top, songs, albums, artists, playlists })
    }

    pub async fn search_cards(
        &self,
        query: &str,
        category: &str,
    ) -> Result<Vec<BrowseItem>, String> {
        let sp_type = match category.to_lowercase().as_str() {
            "albums" | "album" => "album",
            "artists" | "artist" => "artist",
            "playlists" | "playlist" => "playlist",
            _ => "track",
        };
        let q =
            format!("/search?q={}&type={}&limit=30", urlencoding::encode(query.trim()), sp_type);
        let val = self.api_get(&q).await?;
        let items = match sp_type {
            "album" => val
                .get("albums")
                .and_then(|a| a.get("items"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(album_to_browse_item)
                .collect(),
            "artist" => val
                .get("artists")
                .and_then(|a| a.get("items"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(artist_to_browse_item)
                .collect(),
            "playlist" => val
                .get("playlists")
                .and_then(|p| p.get("items"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(playlist_to_browse_item)
                .collect(),
            _ => val
                .get("tracks")
                .and_then(|t| t.get("items"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(track_to_browse_item)
                .collect(),
        };
        Ok(items)
    }

    pub async fn library_playlists(&self) -> Result<Vec<BrowseItem>, String> {
        let mut out = vec![BrowseItem {
            kind: "playlist",
            id: SP_LIKED_ID.to_string(),
            title: "Liked Songs".to_string(),
            subtitle: Some("Spotify Library".to_string()),
            thumbnail: None,
            duration: None,
            artist_runs: Vec::new(),
            play_count: None,
            is_video: false,
            is_upload: false,
            explicit: false,
        }];
        let val = self.api_get("/me/playlists?limit=50").await?;
        out.extend(
            val.get("items")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(playlist_to_browse_item),
        );
        Ok(out)
    }

    pub async fn library_albums(&self) -> Result<Vec<BrowseItem>, String> {
        let val = self.api_get("/me/albums?limit=50").await?;
        Ok(val
            .get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|row| row.get("album"))
            .filter_map(album_to_browse_item)
            .collect())
    }

    pub async fn library_artists(&self) -> Result<Vec<BrowseItem>, String> {
        let val = self.api_get("/me/following?type=artist&limit=50").await?;
        Ok(val
            .get("artists")
            .and_then(|a| a.get("items"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(artist_to_browse_item)
            .collect())
    }

    pub async fn playlist(&self, raw_id: &str) -> Result<PlaylistPage, String> {
        if raw_id == SP_LIKED_ID {
            let val = self.api_get("/me/tracks?limit=50").await?;
            let items: Vec<SongItem> = val
                .get("items")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|row| row.get("track"))
                .filter_map(track_to_song_item)
                .collect();
            let total = val.get("total").and_then(Value::as_u64).unwrap_or(items.len() as u64);
            let continuation = val
                .get("next")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(|u| format!("{SP_CONT_PREFIX}{u}"));
            return Ok(PlaylistPage {
                title: Some("Liked Songs".into()),
                subtitle: Some(format!("{total} songs")),
                thumbnail: None,
                description: None,
                privacy: Some("PRIVATE".into()),
                cover: None,
                items,
                continuation,
                owned: true,
                collaborative: false,
                sort_menu: None,
            });
        }

        let clean_id = raw_id
            .strip_prefix(SP_PLAYLIST_PREFIX)
            .or_else(|| raw_id.strip_prefix("spotify:playlist:"))
            .unwrap_or(raw_id);
        let meta = self.api_get(&format!("/playlists/{clean_id}")).await?;

        // Prefer Spotify's /items endpoint with /tracks fallback for compatibility.
        let rows_val = match self.api_get(&format!("/playlists/{clean_id}/items?limit=100")).await {
            Ok(v) => v,
            Err(_) => self
                .api_get(&format!("/playlists/{clean_id}/tracks?limit=100"))
                .await
                .unwrap_or_else(|_| meta.get("tracks").cloned().unwrap_or(Value::Null)),
        };

        let items: Vec<SongItem> = rows_val
            .get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|row| row.get("track").or_else(|| row.get("item")))
            .filter_map(track_to_song_item)
            .collect();

        let owner_id =
            meta.get("owner").and_then(|o| o.get("id")).and_then(Value::as_str).unwrap_or_default();
        let my_id = self.db.get_setting(SETTING_USER_ID).unwrap_or_default();
        let continuation = rows_val
            .get("next")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(|u| format!("{SP_CONT_PREFIX}{u}"));

        Ok(PlaylistPage {
            title: meta.get("name").and_then(Value::as_str).map(String::from),
            subtitle: meta
                .get("owner")
                .and_then(|o| o.get("display_name"))
                .and_then(Value::as_str)
                .map(|o| format!("{o} • {} songs", items.len())),
            thumbnail: best_image(meta.get("images")),
            description: meta
                .get("description")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(String::from),
            privacy: meta.get("public").and_then(Value::as_bool).map(|p| {
                if p {
                    "PUBLIC".into()
                } else {
                    "PRIVATE".into()
                }
            }),
            cover: None,
            items,
            continuation,
            owned: !my_id.is_empty() && my_id == owner_id,
            collaborative: meta.get("collaborative").and_then(Value::as_bool).unwrap_or(false),
            sort_menu: None,
        })
    }

    pub async fn playlist_more(&self, token: &str) -> Result<PlaylistContinuation, String> {
        let next_url = token.strip_prefix(SP_CONT_PREFIX).unwrap_or(token);
        let val = self.api_get(next_url).await?;
        let items: Vec<SongItem> = val
            .get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|row| row.get("track").or_else(|| row.get("item")))
            .filter_map(track_to_song_item)
            .collect();
        let continuation = val
            .get("next")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(|u| format!("{SP_CONT_PREFIX}{u}"));
        Ok(PlaylistContinuation { items, continuation })
    }

    pub async fn album(&self, raw_id: &str) -> Result<AlbumPage, String> {
        let clean_id = raw_id
            .strip_prefix(SP_ALBUM_PREFIX)
            .or_else(|| raw_id.strip_prefix("spotify:album:"))
            .unwrap_or(raw_id);
        let val = self.api_get(&format!("/albums/{clean_id}")).await?;
        let album_title = val.get("name").and_then(Value::as_str).map(String::from);
        let album_thumb = best_image(val.get("images"));
        let (artist_str, artist_id, artist_runs) = parse_artists(val.get("artists"));
        let release_year = val
            .get("release_date")
            .and_then(Value::as_str)
            .map(|d| d.split('-').next().unwrap_or(d));
        let subtitle = match release_year {
            Some(y) => Some(format!("Album • {y}")),
            None => Some("Album".into()),
        };

        let items: Vec<SongItem> = val
            .get("tracks")
            .and_then(|t| t.get("items"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|t| {
                let mut song = track_to_song_item(t)?;
                if song.album.is_none() {
                    song.album = album_title.clone();
                }
                if song.album_id.is_none() {
                    song.album_id = Some(format!("{SP_ALBUM_PREFIX}{clean_id}"));
                }
                if song.thumbnail.is_none() {
                    song.thumbnail = album_thumb.clone();
                }
                Some(song)
            })
            .collect();

        Ok(AlbumPage {
            title: album_title,
            artist: if artist_str.is_empty() { None } else { Some(artist_str) },
            artist_id,
            artist_runs,
            artist_thumbnail: None,
            subtitle,
            second_subtitle: Some(format!("{} songs", items.len())),
            description: None,
            thumbnail: album_thumb,
            items,
            continuation: None,
            explicit: false,
            playlist_id: None,
            in_library: false,
            sections: Vec::new(),
        })
    }

    pub async fn artist(&self, raw_id: &str) -> Result<ArtistPage, String> {
        let clean_id = raw_id
            .strip_prefix(SP_ARTIST_PREFIX)
            .or_else(|| raw_id.strip_prefix("spotify:artist:"))
            .unwrap_or(raw_id);
        let meta = self.api_get(&format!("/artists/{clean_id}")).await?;
        let top_songs = self
            .api_get(&format!("/artists/{clean_id}/top-tracks"))
            .await
            .ok()
            .and_then(|v| v.get("tracks").and_then(Value::as_array).cloned())
            .into_iter()
            .flatten()
            .filter_map(|t| track_to_song_item(&t))
            .collect();

        let albums: Vec<BrowseItem> = self
            .api_get(&format!("/artists/{clean_id}/albums?limit=20&include_groups=album,single"))
            .await
            .ok()
            .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
            .into_iter()
            .flatten()
            .filter_map(|a| album_to_browse_item(&a))
            .collect();

        let followers = meta
            .get("followers")
            .and_then(|f| f.get("total"))
            .and_then(Value::as_u64)
            .map(|n| format!("{n} followers"));

        let sections = if albums.is_empty() {
            Vec::new()
        } else {
            vec![ArtistCarousel {
                title: "Albums & Singles".into(),
                items: albums,
                more_browse_id: None,
                more_params: None,
            }]
        };

        Ok(ArtistPage {
            name: meta.get("name").and_then(Value::as_str).map(String::from),
            thumbnail: best_image(meta.get("images")),
            description: None,
            subscribers: followers,
            monthly_listeners: None,
            channel_id: format!("{SP_ARTIST_PREFIX}{clean_id}"),
            subscribed: false,
            radio_playlist_id: None,
            top_songs,
            top_songs_id: None,
            sections,
        })
    }

    pub async fn connect_devices(&self) -> Result<Vec<SpotifyConnectDevice>, String> {
        let val = self.api_get("/me/player/devices").await?;
        Ok(val
            .get("devices")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|d| {
                let id = d.get("id").and_then(Value::as_str)?.to_string();
                let name = d.get("name").and_then(Value::as_str)?.to_string();
                let device_type =
                    d.get("type").and_then(Value::as_str).unwrap_or("Computer").to_string();
                let is_active = d.get("is_active").and_then(Value::as_bool).unwrap_or(false);
                let volume_percent =
                    d.get("volume_percent").and_then(Value::as_u64).map(|v| v.min(100) as u8);
                Some(SpotifyConnectDevice { id, name, device_type, is_active, volume_percent })
            })
            .collect())
    }

    pub async fn transfer_playback(&self, device_id: &str, play: bool) -> Result<(), String> {
        let body = serde_json::json!({ "device_ids": [device_id], "play": play });
        self.api_send(reqwest::Method::PUT, "/me/player", Some(body)).await?;
        Ok(())
    }

    pub async fn web_play_uris(
        &self,
        uris: &[String],
        device_id: Option<&str>,
    ) -> Result<(), String> {
        let path = match device_id {
            Some(id) if !id.is_empty() => {
                format!("/me/player/play?device_id={}", urlencoding::encode(id))
            }
            _ => "/me/player/play".to_string(),
        };
        let body = serde_json::json!({ "uris": uris });
        self.api_send(reqwest::Method::PUT, &path, Some(body)).await?;
        Ok(())
    }

    pub async fn web_pause(&self) -> Result<(), String> {
        self.api_send(reqwest::Method::PUT, "/me/player/pause", None).await?;
        Ok(())
    }

    pub async fn web_resume(&self) -> Result<(), String> {
        self.api_send(reqwest::Method::PUT, "/me/player/play", None).await?;
        Ok(())
    }

    pub async fn web_next(&self) -> Result<(), String> {
        self.api_send(reqwest::Method::POST, "/me/player/next", None).await?;
        Ok(())
    }

    pub async fn web_previous(&self) -> Result<(), String> {
        self.api_send(reqwest::Method::POST, "/me/player/previous", None).await?;
        Ok(())
    }

    pub async fn web_seek(&self, position_ms: u64) -> Result<(), String> {
        self.api_send(
            reqwest::Method::PUT,
            &format!("/me/player/seek?position_ms={position_ms}"),
            None,
        )
        .await?;
        Ok(())
    }

    pub async fn web_volume(&self, volume_percent: u8) -> Result<(), String> {
        let v = volume_percent.min(100);
        self.api_send(reqwest::Method::PUT, &format!("/me/player/volume?volume_percent={v}"), None)
            .await?;
        Ok(())
    }

    /// Queries `/v1/me/player` for audio already playing/paused on another Spotify Connect device.
    pub async fn web_current_playback(&self) -> Result<Option<SpotifyRemotePlayback>, String> {
        let token = self.valid_access_token().await?;
        let resp = crate::http::client()
            .get("https://api.spotify.com/v1/me/player")
            .bearer_auth(&token)
            .send()
            .await
            .map_err(|e| format!("Spotify player state request failed: {e}"))?;
        if resp.status() == reqwest::StatusCode::NO_CONTENT {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Ok(None);
        }
        let val: Value =
            resp.json().await.map_err(|e| format!("Invalid Spotify player JSON: {e}"))?;
        let Some(track_val) = val.get("item").filter(|v| !v.is_null()) else {
            return Ok(None);
        };
        let Some(item) = track_to_song_item(track_val) else {
            return Ok(None);
        };
        let is_playing = val.get("is_playing").and_then(Value::as_bool).unwrap_or(false);
        let progress_ms = val.get("progress_ms").and_then(Value::as_u64).unwrap_or(0);
        let duration_ms = track_val.get("duration_ms").and_then(Value::as_u64).unwrap_or(0);
        let device_name =
            val.get("device").and_then(|d| d.get("name")).and_then(Value::as_str).map(String::from);
        Ok(Some(SpotifyRemotePlayback { item, is_playing, progress_ms, duration_ms, device_name }))
    }
}

#[derive(Debug, Clone)]
pub struct SpotifyRemotePlayback {
    pub item: SongItem,
    pub is_playing: bool,
    pub progress_ms: u64,
    pub duration_ms: u64,
    pub device_name: Option<String>,
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn best_image(images: Option<&Value>) -> Option<String> {
    images?
        .as_array()?
        .first()
        .and_then(|img| img.get("url"))
        .and_then(Value::as_str)
        .map(String::from)
}

fn format_ms(ms: u64) -> String {
    let total = ms / 1000;
    format!("{}:{:02}", total / 60, total % 60)
}

fn parse_artists(artists: Option<&Value>) -> (String, Option<String>, Vec<ArtistRun>) {
    let list = match artists.and_then(Value::as_array) {
        Some(a) => a,
        None => return (String::new(), None, Vec::new()),
    };
    let mut names = Vec::new();
    let mut runs = Vec::new();
    let mut primary_id = None;
    for (idx, a) in list.iter().enumerate() {
        let Some(name) = a.get("name").and_then(Value::as_str) else { continue };
        let id = a.get("id").and_then(Value::as_str).map(|s| format!("{SP_ARTIST_PREFIX}{s}"));
        if primary_id.is_none() {
            primary_id = id.clone();
        }
        if idx > 0 {
            runs.push(ArtistRun { text: ", ".to_string(), id: None });
        }
        runs.push(ArtistRun { text: name.to_string(), id });
        names.push(name);
    }
    (names.join(", "), primary_id, runs)
}

fn track_to_song_item(t: &Value) -> Option<SongItem> {
    let id = t.get("id").and_then(Value::as_str)?;
    let title = t.get("name").and_then(Value::as_str)?.to_string();
    let (artists, artist_id, artist_runs) = parse_artists(t.get("artists"));
    let album_obj = t.get("album");
    let album = album_obj.and_then(|a| a.get("name")).and_then(Value::as_str).map(String::from);
    let album_id = album_obj
        .and_then(|a| a.get("id"))
        .and_then(Value::as_str)
        .map(|s| format!("{SP_ALBUM_PREFIX}{s}"));
    let thumbnail = best_image(album_obj.and_then(|a| a.get("images")));
    let duration = t.get("duration_ms").and_then(Value::as_u64).map(format_ms);
    let explicit = t.get("explicit").and_then(Value::as_bool).unwrap_or(false);
    Some(SongItem {
        video_id: format!("{SP_TRACK_PREFIX}{id}"),
        title,
        artists,
        artist_id,
        artist_runs,
        album,
        album_id,
        duration,
        thumbnail,
        explicit,
        ..Default::default()
    })
}

fn track_to_browse_item(t: &Value) -> Option<BrowseItem> {
    let song = track_to_song_item(t)?;
    Some(BrowseItem {
        kind: "song",
        id: song.video_id,
        title: song.title,
        subtitle: Some(song.artists),
        thumbnail: song.thumbnail,
        duration: song.duration,
        artist_runs: song.artist_runs,
        play_count: None,
        is_video: false,
        is_upload: false,
        explicit: song.explicit,
    })
}

fn album_to_browse_item(a: &Value) -> Option<BrowseItem> {
    let id = a.get("id").and_then(Value::as_str)?;
    let title = a.get("name").and_then(Value::as_str)?.to_string();
    let (artists, _, artist_runs) = parse_artists(a.get("artists"));
    Some(BrowseItem {
        kind: "album",
        id: format!("{SP_ALBUM_PREFIX}{id}"),
        title,
        subtitle: if artists.is_empty() { None } else { Some(artists) },
        thumbnail: best_image(a.get("images")),
        duration: None,
        artist_runs,
        play_count: None,
        is_video: false,
        is_upload: false,
        explicit: false,
    })
}

fn artist_to_browse_item(a: &Value) -> Option<BrowseItem> {
    let id = a.get("id").and_then(Value::as_str)?;
    let title = a.get("name").and_then(Value::as_str)?.to_string();
    Some(BrowseItem {
        kind: "artist",
        id: format!("{SP_ARTIST_PREFIX}{id}"),
        title,
        subtitle: Some("Artist".into()),
        thumbnail: best_image(a.get("images")),
        duration: None,
        artist_runs: Vec::new(),
        play_count: None,
        is_video: false,
        is_upload: false,
        explicit: false,
    })
}

fn playlist_to_browse_item(p: &Value) -> Option<BrowseItem> {
    let id = p.get("id").and_then(Value::as_str)?;
    let title = p.get("name").and_then(Value::as_str)?.to_string();
    let owner = p.get("owner").and_then(|o| o.get("display_name")).and_then(Value::as_str);
    let total = p.get("tracks").and_then(|t| t.get("total")).and_then(Value::as_u64);
    let subtitle = match (owner, total) {
        (Some(o), Some(n)) => Some(format!("{o} • {n} songs")),
        (Some(o), None) => Some(o.to_string()),
        (None, Some(n)) => Some(format!("{n} songs")),
        (None, None) => None,
    };
    Some(BrowseItem {
        kind: "playlist",
        id: format!("{SP_PLAYLIST_PREFIX}{id}"),
        title,
        subtitle,
        thumbnail: best_image(p.get("images")),
        duration: None,
        artist_runs: Vec::new(),
        play_count: None,
        is_video: false,
        is_upload: false,
        explicit: false,
    })
}

fn random_pkce_verifier() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 48];
    rand::thread_rng().fill_bytes(&mut bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn pkce_challenge(verifier: &str) -> String {
    let digest = sha256(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

/// Self-contained FIPS 180-4 SHA-256 for PKCE S256 without adding a new crate dependency.
fn sha256(input: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (input.len() as u64) * 8;
    let mut msg = input.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_sha256_matches_rfc7636_vector() {
        // RFC 7636 Appendix B test vector.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(pkce_challenge(verifier), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn spotify_uri_helpers_recognize_prefixed_ids() {
        assert_eq!(
            spotify_track_uri("sp_track:4cOdK2wGLETKBW3PvgPWqT").as_deref(),
            Some("spotify:track:4cOdK2wGLETKBW3PvgPWqT")
        );
        assert!(is_spotify_id("sp_liked"));
        assert!(is_spotify_id("sp_playlist:37i9dQZF1DXcBWIGoYBM5M"));
        assert!(!is_spotify_id("dQw4w9WgXcQ"));
    }

    #[tokio::test]
    async fn cancelling_in_flight_pkce_login_releases_port_for_retry() {
        let path = std::env::temp_dir()
            .join(format!("nocturne-spotify-oauth-cancel-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let db = Arc::new(Db::open(&path).unwrap());
        let catalog = Arc::new(SpotifyCatalog::new(db));
        catalog.save_credentials("test-client-id", None);

        let (first_bound_tx, first_bound_rx) = tokio::sync::oneshot::channel();
        let c1 = catalog.clone();
        let first = tokio::spawn(async move {
            c1.start_pkce_login(|_| {
                let _ = first_bound_tx.send(());
                Ok(())
            })
            .await
        });
        first_bound_rx.await.unwrap();

        let (second_bound_tx, second_bound_rx) = tokio::sync::oneshot::channel();
        let c2 = catalog.clone();
        let second = tokio::spawn(async move {
            c2.start_pkce_login(|_| {
                let _ = second_bound_tx.send(());
                Ok(())
            })
            .await
        });

        let first_err = first.await.unwrap().unwrap_err();
        assert!(first_err.contains("cancelled"), "unexpected first error: {first_err}");
        second_bound_rx.await.unwrap();

        if let Some(tx) = catalog.login_cancel.lock().unwrap().take() {
            let _ = tx.send(());
        }
        let _ = second.await;
        let _ = std::fs::remove_file(&path);
    }
}
