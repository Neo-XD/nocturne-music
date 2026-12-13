//! Spotify Web API v1 client ported from Spotifast (`src/api/client.rs`) with `innertube::*`
//! DTO mapping so Nocturne's Svelte views stay completely source-agnostic.

use std::sync::Arc;

use innertube::{
    AlbumPage, ArtistCarousel, ArtistPage, ArtistRun, BrowseItem, HomePage, PlaylistContinuation,
    PlaylistPage, SearchResults, Section, SongItem,
};
use serde_json::{json, Value};

use crate::auth::SpotifyAuth;
use crate::models::{
    format_duration_ms, SpotifyConnectDevice, SpotifyRemotePlayback, SP_ALBUM_PREFIX,
    SP_ARTIST_PREFIX, SP_CONT_PREFIX, SP_LIKED_ID, SP_PLAYLIST_PREFIX, SP_TRACK_PREFIX,
};

const API_BASE: &str = "https://api.spotify.com/v1";

pub struct SpotifyApi {
    auth: Arc<SpotifyAuth>,
    http: reqwest::Client,
}

impl SpotifyApi {
    pub fn new(auth: Arc<SpotifyAuth>, http: reqwest::Client) -> Self {
        Self { auth, http }
    }

    async fn get_json(&self, url: &str) -> Result<Value, String> {
        let token = self.auth.valid_web_access_token().await?;
        for attempt in 0..2 {
            let resp = self
                .http
                .get(url)
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|e| format!("Spotify request failed: {e}"))?;
            if resp.status().as_u16() == 429 && attempt == 0 {
                let wait = resp
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(1)
                    .min(5);
                tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
                continue;
            }
            if resp.status().as_u16() == 204 {
                return Ok(Value::Null);
            }
            if !resp.status().is_success() {
                let status = resp.status();
                let text = resp.text().await.unwrap_or_default();
                return Err(format!("Spotify API {status}: {text}"));
            }
            return resp
                .json::<Value>()
                .await
                .map_err(|e| format!("Invalid Spotify API JSON: {e}"));
        }
        Err("Spotify API rate limited (429)".to_string())
    }

    async fn send_empty(
        &self,
        method: reqwest::Method,
        url: &str,
        body: Option<Value>,
    ) -> Result<(), String> {
        let token = self.auth.valid_web_access_token().await?;
        let mut req = self.http.request(method, url).bearer_auth(&token);
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req.send().await.map_err(|e| format!("Spotify command failed: {e}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(format!("Spotify API {status}: {text}"));
        }
        Ok(())
    }

    pub async fn home(&self) -> Result<HomePage, String> {
        let mut sections = Vec::new();

        if let Ok(recent) =
            self.get_json(&format!("{API_BASE}/me/player/recently-played?limit=20")).await
        {
            let mut seen = std::collections::HashSet::new();
            let items: Vec<BrowseItem> = recent
                .get("items")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|e| e.get("track"))
                .filter_map(|t| {
                    let id = t.get("id")?.as_str()?;
                    if !seen.insert(id.to_string()) {
                        return None;
                    }
                    Some(track_to_browse(t))
                })
                .collect();
            if !items.is_empty() {
                sections.push(Section {
                    title: "Recently played".to_string(),
                    kind: None,
                    items,
                    more_browse_id: None,
                    more_params: None,
                });
            }
        }

        if let Ok(top) =
            self.get_json(&format!("{API_BASE}/me/top/tracks?limit=20&time_range=short_term")).await
        {
            let items: Vec<BrowseItem> = top
                .get("items")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(track_to_browse)
                .collect();
            if !items.is_empty() {
                sections.push(Section {
                    title: "Your top tracks".to_string(),
                    kind: None,
                    items,
                    more_browse_id: None,
                    more_params: None,
                });
            }
        }

        if let Ok(pls) = self.get_json(&format!("{API_BASE}/me/playlists?limit=20")).await {
            let items: Vec<BrowseItem> = pls
                .get("items")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(playlist_to_browse)
                .collect();
            if !items.is_empty() {
                sections.push(Section {
                    title: "Your playlists".to_string(),
                    kind: None,
                    items,
                    more_browse_id: None,
                    more_params: None,
                });
            }
        }

        if let Ok(top_artists) = self
            .get_json(&format!("{API_BASE}/me/top/artists?limit=16&time_range=medium_term"))
            .await
        {
            let items: Vec<BrowseItem> = top_artists
                .get("items")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(artist_to_browse)
                .collect();
            if !items.is_empty() {
                sections.push(Section {
                    title: "Your top artists".to_string(),
                    kind: None,
                    items,
                    more_browse_id: None,
                    more_params: None,
                });
            }
        }

        Ok(HomePage { chips: Vec::new(), sections, continuation: None })
    }

    pub async fn search_songs(&self, query: &str) -> Result<Vec<SongItem>, String> {
        let q = urlencoding::encode(query);
        let data = self.get_json(&format!("{API_BASE}/search?q={q}&type=track&limit=25")).await?;
        Ok(data
            .pointer("/tracks/items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(track_to_song)
            .collect())
    }

    pub async fn search_all(&self, query: &str) -> Result<SearchResults, String> {
        let q = urlencoding::encode(query);
        let data = self
            .get_json(&format!("{API_BASE}/search?q={q}&type=track,album,artist,playlist&limit=12"))
            .await?;

        let songs: Vec<BrowseItem> = data
            .pointer("/tracks/items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(track_to_browse)
            .collect();
        let albums: Vec<BrowseItem> = data
            .pointer("/albums/items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(album_to_browse)
            .collect();
        let artists: Vec<BrowseItem> = data
            .pointer("/artists/items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(artist_to_browse)
            .collect();
        let playlists: Vec<BrowseItem> = data
            .pointer("/playlists/items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(playlist_to_browse)
            .collect();

        let top =
            artists.first().cloned().or_else(|| albums.first().cloned()).into_iter().collect();

        Ok(SearchResults { top, songs, albums, artists, playlists })
    }

    pub async fn search_cards(
        &self,
        query: &str,
        category: &str,
    ) -> Result<Vec<BrowseItem>, String> {
        let q = urlencoding::encode(query);
        let kind = match category {
            "albums" => "album",
            "artists" => "artist",
            "playlists" => "playlist",
            _ => "album",
        };
        let data = self.get_json(&format!("{API_BASE}/search?q={q}&type={kind}&limit=25")).await?;
        let key = format!("/{kind}s/items");
        Ok(data
            .pointer(&key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| match kind {
                "album" => album_to_browse(v),
                "artist" => artist_to_browse(v),
                "playlist" => playlist_to_browse(v),
                _ => None,
            })
            .collect())
    }

    pub async fn library_playlists(&self) -> Result<Vec<BrowseItem>, String> {
        let mut out = vec![BrowseItem {
            kind: "playlist",
            id: SP_LIKED_ID.to_string(),
            title: "Liked Songs".to_string(),
            subtitle: Some("Spotify".to_string()),
            thumbnail: None,
            duration: None,
            artist_runs: Vec::new(),
            play_count: None,
            is_video: false,
            is_upload: false,
            explicit: false,
        }];
        let data = self.get_json(&format!("{API_BASE}/me/playlists?limit=50")).await?;
        if let Some(arr) = data.get("items").and_then(Value::as_array) {
            out.extend(arr.iter().filter_map(playlist_to_browse));
        }
        Ok(out)
    }

    pub async fn library_albums(&self) -> Result<Vec<BrowseItem>, String> {
        let data = self.get_json(&format!("{API_BASE}/me/albums?limit=50")).await?;
        Ok(data
            .get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|e| e.get("album").and_then(album_to_browse))
            .collect())
    }

    pub async fn library_artists(&self) -> Result<Vec<BrowseItem>, String> {
        let data = self.get_json(&format!("{API_BASE}/me/following?type=artist&limit=50")).await?;
        Ok(data
            .pointer("/artists/items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(artist_to_browse)
            .collect())
    }

    pub async fn playlist(&self, id: &str) -> Result<PlaylistPage, String> {
        if id == SP_LIKED_ID {
            let data = self.get_json(&format!("{API_BASE}/me/tracks?limit=50")).await?;
            let items: Vec<SongItem> = data
                .get("items")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|e| e.get("track").and_then(track_to_song))
                .collect();
            let continuation =
                data.get("next").and_then(Value::as_str).map(|u| format!("{SP_CONT_PREFIX}{u}"));
            return Ok(PlaylistPage {
                title: Some("Liked Songs".to_string()),
                subtitle: Some("Spotify Library".to_string()),
                thumbnail: None,
                description: None,
                privacy: None,
                cover: None,
                items,
                continuation,
                owned: false,
                collaborative: false,
                sort_menu: None,
            });
        }

        let raw_id = id
            .strip_prefix(SP_PLAYLIST_PREFIX)
            .or_else(|| id.strip_prefix("spotify:playlist:"))
            .unwrap_or(id);
        let data = self.get_json(&format!("{API_BASE}/playlists/{raw_id}")).await?;
        let title = data.get("name").and_then(Value::as_str).unwrap_or("Playlist").to_string();
        let description = data
            .get("description")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let thumbnail = first_image(&data);
        let items: Vec<SongItem> = data
            .pointer("/tracks/items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|e| e.get("track").and_then(track_to_song))
            .collect();
        let continuation = data
            .pointer("/tracks/next")
            .and_then(Value::as_str)
            .map(|u| format!("{SP_CONT_PREFIX}{u}"));

        Ok(PlaylistPage {
            title: Some(title),
            subtitle: description.clone(),
            thumbnail,
            description,
            privacy: None,
            cover: None,
            items,
            continuation,
            owned: false,
            collaborative: data.get("collaborative").and_then(Value::as_bool).unwrap_or(false),
            sort_menu: None,
        })
    }

    pub async fn playlist_more(&self, token: &str) -> Result<PlaylistContinuation, String> {
        let url = token
            .strip_prefix(SP_CONT_PREFIX)
            .ok_or_else(|| "Invalid Spotify continuation token".to_string())?;
        let data = self.get_json(url).await?;
        let items: Vec<SongItem> = data
            .get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|e| e.get("track").and_then(track_to_song))
            .collect();
        let continuation =
            data.get("next").and_then(Value::as_str).map(|u| format!("{SP_CONT_PREFIX}{u}"));
        Ok(PlaylistContinuation { items, continuation })
    }

    pub async fn album(&self, id: &str) -> Result<AlbumPage, String> {
        let raw_id = id
            .strip_prefix(SP_ALBUM_PREFIX)
            .or_else(|| id.strip_prefix("spotify:album:"))
            .unwrap_or(id);
        let data = self.get_json(&format!("{API_BASE}/albums/{raw_id}")).await?;
        let title = data.get("name").and_then(Value::as_str).unwrap_or("Album").to_string();
        let cover = first_image(&data);
        let artist_runs = extract_artist_runs(&data);
        let artist = artist_runs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join(", ");
        let artist_id = artist_runs.first().and_then(|r| r.id.clone());
        let year = data
            .get("release_date")
            .and_then(Value::as_str)
            .map(|s| s.chars().take(4).collect::<String>());
        let items: Vec<SongItem> = data
            .pointer("/tracks/items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|t| {
                let mut s = track_to_song(t)?;
                if s.thumbnail.is_none() {
                    s.thumbnail = cover.clone();
                }
                if s.album.is_none() {
                    s.album = Some(title.clone());
                }
                if s.album_id.is_none() {
                    s.album_id = Some(format!("{SP_ALBUM_PREFIX}{raw_id}"));
                }
                Some(s)
            })
            .collect();

        Ok(AlbumPage {
            title: Some(title),
            artist: Some(artist),
            artist_id,
            artist_runs,
            artist_thumbnail: None,
            subtitle: year.map(|y| format!("Album • {y}")),
            second_subtitle: Some(format!("{} songs", items.len())),
            description: None,
            thumbnail: cover,
            items,
            continuation: None,
            explicit: false,
            playlist_id: None,
            in_library: false,
            sections: Vec::new(),
        })
    }

    pub async fn artist(&self, id: &str) -> Result<ArtistPage, String> {
        let raw_id = id
            .strip_prefix(SP_ARTIST_PREFIX)
            .or_else(|| id.strip_prefix("spotify:artist:"))
            .unwrap_or(id);
        let artist_data = self.get_json(&format!("{API_BASE}/artists/{raw_id}")).await?;
        let name = artist_data.get("name").and_then(Value::as_str).unwrap_or("Artist").to_string();
        let thumbnail = first_image(&artist_data);
        let followers = artist_data
            .pointer("/followers/total")
            .and_then(Value::as_u64)
            .map(|n| format!("{n} followers"));

        let top_songs: Vec<SongItem> = self
            .get_json(&format!("{API_BASE}/artists/{raw_id}/top-tracks?market=from_token"))
            .await
            .ok()
            .and_then(|d| {
                d.get("tracks")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(track_to_song).collect())
            })
            .unwrap_or_default();

        let albums: Vec<BrowseItem> = self
            .get_json(&format!(
                "{API_BASE}/artists/{raw_id}/albums?include_groups=album,single&limit=24"
            ))
            .await
            .ok()
            .and_then(|d| {
                d.get("items")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(album_to_browse).collect())
            })
            .unwrap_or_default();

        let mut sections = Vec::new();
        if !albums.is_empty() {
            sections.push(ArtistCarousel {
                title: "Discography".to_string(),
                items: albums,
                more_browse_id: None,
                more_params: None,
            });
        }

        Ok(ArtistPage {
            name: Some(name),
            thumbnail,
            description: None,
            subscribers: followers,
            monthly_listeners: None,
            channel_id: format!("{SP_ARTIST_PREFIX}{raw_id}"),
            subscribed: false,
            radio_playlist_id: None,
            top_songs,
            top_songs_id: None,
            sections,
        })
    }

    pub async fn connect_devices(&self) -> Result<Vec<SpotifyConnectDevice>, String> {
        let data = self.get_json(&format!("{API_BASE}/me/player/devices")).await?;
        Ok(data
            .get("devices")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|d| {
                Some(SpotifyConnectDevice {
                    id: d.get("id")?.as_str()?.to_string(),
                    name: d.get("name")?.as_str()?.to_string(),
                    device_type: d
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or("Computer")
                        .to_string(),
                    is_active: d.get("is_active").and_then(Value::as_bool).unwrap_or(false),
                    volume_percent: d
                        .get("volume_percent")
                        .and_then(Value::as_u64)
                        .map(|v| v.min(100) as u8),
                })
            })
            .collect())
    }

    pub async fn transfer_playback(&self, device_id: &str, play: bool) -> Result<(), String> {
        self.send_empty(
            reqwest::Method::PUT,
            &format!("{API_BASE}/me/player"),
            Some(json!({ "device_ids": [device_id], "play": play })),
        )
        .await
    }

    pub async fn web_play_uris(
        &self,
        uris: &[String],
        device_id: Option<&str>,
    ) -> Result<(), String> {
        let mut url = format!("{API_BASE}/me/player/play");
        if let Some(dev) = device_id {
            url.push_str(&format!("?device_id={}", urlencoding::encode(dev)));
        }
        self.send_empty(reqwest::Method::PUT, &url, Some(json!({ "uris": uris }))).await
    }

    pub async fn web_pause(&self) -> Result<(), String> {
        self.send_empty(reqwest::Method::PUT, &format!("{API_BASE}/me/player/pause"), None).await
    }

    pub async fn web_resume(&self) -> Result<(), String> {
        self.send_empty(reqwest::Method::PUT, &format!("{API_BASE}/me/player/play"), None).await
    }

    pub async fn web_next(&self) -> Result<(), String> {
        self.send_empty(reqwest::Method::POST, &format!("{API_BASE}/me/player/next"), None).await
    }

    pub async fn web_previous(&self) -> Result<(), String> {
        self.send_empty(reqwest::Method::POST, &format!("{API_BASE}/me/player/previous"), None)
            .await
    }

    pub async fn web_seek(&self, position_ms: u64) -> Result<(), String> {
        self.send_empty(
            reqwest::Method::PUT,
            &format!("{API_BASE}/me/player/seek?position_ms={position_ms}"),
            None,
        )
        .await
    }

    pub async fn web_volume(&self, pct: u8) -> Result<(), String> {
        self.send_empty(
            reqwest::Method::PUT,
            &format!("{API_BASE}/me/player/volume?volume_percent={}", pct.min(100)),
            None,
        )
        .await
    }

    pub async fn web_current_playback(&self) -> Result<Option<SpotifyRemotePlayback>, String> {
        let data = self.get_json(&format!("{API_BASE}/me/player")).await?;
        if data.is_null() {
            return Ok(None);
        }
        let Some(track) = data.get("item").and_then(track_to_song) else {
            return Ok(None);
        };
        let is_playing = data.get("is_playing").and_then(Value::as_bool).unwrap_or(false);
        let progress_ms = data.get("progress_ms").and_then(Value::as_u64).unwrap_or(0);
        let duration_ms = data.pointer("/item/duration_ms").and_then(Value::as_u64).unwrap_or(0);
        let device_name =
            data.pointer("/device/name").and_then(Value::as_str).map(ToString::to_string);
        Ok(Some(SpotifyRemotePlayback {
            item: track,
            is_playing,
            progress_ms,
            duration_ms,
            device_name,
        }))
    }
}

fn first_image(v: &Value) -> Option<String> {
    v.pointer("/images/0/url")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn extract_artist_runs(v: &Value) -> Vec<ArtistRun> {
    v.get("artists")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let name = a.get("name")?.as_str()?.to_string();
            let id =
                a.get("id").and_then(Value::as_str).map(|raw| format!("{SP_ARTIST_PREFIX}{raw}"));
            Some(ArtistRun { text: name, id })
        })
        .collect()
}

fn track_to_song(t: &Value) -> Option<SongItem> {
    let raw_id = t.get("id")?.as_str()?;
    if raw_id.is_empty() {
        return None;
    }
    let title = t.get("name")?.as_str()?.to_string();
    let artist_runs = extract_artist_runs(t);
    let artists = artist_runs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join(", ");
    let artist_id = artist_runs.first().and_then(|r| r.id.clone());
    let album_obj = t.get("album");
    let album =
        album_obj.and_then(|a| a.get("name")).and_then(Value::as_str).map(ToString::to_string);
    let album_id = album_obj
        .and_then(|a| a.get("id"))
        .and_then(Value::as_str)
        .map(|raw| format!("{SP_ALBUM_PREFIX}{raw}"));
    let thumbnail = album_obj.and_then(first_image);
    let duration = t.get("duration_ms").and_then(Value::as_u64).map(format_duration_ms);
    let explicit = t.get("explicit").and_then(Value::as_bool).unwrap_or(false);

    Some(SongItem {
        video_id: format!("{SP_TRACK_PREFIX}{raw_id}"),
        title,
        artists,
        artist_id,
        artist_runs,
        album,
        album_id,
        duration,
        thumbnail,
        explicit,
        ..SongItem::default()
    })
}

fn track_to_browse(t: &Value) -> BrowseItem {
    let raw_id = t.get("id").and_then(Value::as_str).unwrap_or_default();
    let title = t.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
    let artist_runs = extract_artist_runs(t);
    let subtitle = artist_runs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join(", ");
    let thumbnail = t.get("album").and_then(first_image);
    let duration = t.get("duration_ms").and_then(Value::as_u64).map(format_duration_ms);
    let explicit = t.get("explicit").and_then(Value::as_bool).unwrap_or(false);
    BrowseItem {
        kind: "song",
        id: format!("{SP_TRACK_PREFIX}{raw_id}"),
        title,
        subtitle: Some(subtitle),
        thumbnail,
        duration,
        artist_runs,
        play_count: None,
        is_video: false,
        is_upload: false,
        explicit,
    }
}

fn album_to_browse(a: &Value) -> Option<BrowseItem> {
    let raw_id = a.get("id")?.as_str()?;
    let title = a.get("name")?.as_str()?.to_string();
    let artist_runs = extract_artist_runs(a);
    let subtitle = artist_runs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join(", ");
    Some(BrowseItem {
        kind: "album",
        id: format!("{SP_ALBUM_PREFIX}{raw_id}"),
        title,
        subtitle: Some(subtitle),
        thumbnail: first_image(a),
        duration: None,
        artist_runs,
        play_count: None,
        is_video: false,
        is_upload: false,
        explicit: false,
    })
}

fn artist_to_browse(a: &Value) -> Option<BrowseItem> {
    let raw_id = a.get("id")?.as_str()?;
    let title = a.get("name")?.as_str()?.to_string();
    Some(BrowseItem {
        kind: "artist",
        id: format!("{SP_ARTIST_PREFIX}{raw_id}"),
        title,
        subtitle: Some("Artist".to_string()),
        thumbnail: first_image(a),
        duration: None,
        artist_runs: Vec::new(),
        play_count: None,
        is_video: false,
        is_upload: false,
        explicit: false,
    })
}

fn playlist_to_browse(p: &Value) -> Option<BrowseItem> {
    let raw_id = p.get("id")?.as_str()?;
    let title = p.get("name")?.as_str()?.to_string();
    let owner = p.pointer("/owner/display_name").and_then(Value::as_str).unwrap_or("Spotify");
    Some(BrowseItem {
        kind: "playlist",
        id: format!("{SP_PLAYLIST_PREFIX}{raw_id}"),
        title,
        subtitle: Some(owner.to_string()),
        thumbnail: first_image(p),
        duration: None,
        artist_runs: Vec::new(),
        play_count: None,
        is_video: false,
        is_upload: false,
        explicit: false,
    })
}
