//! Session-backed Spotify catalog reads ported directly from Spotifast (`src/session_reads.rs`).
//! Uses batched `extended_metadata` protobuf requests (`ExtensionKind::TRACK_V4`), `playlist4`
//! rootlist reads, and `collection` v2 paging so playlists, albums, artists, and Liked Songs load
//! fast over `librespot`'s session with zero Web API quota.

use std::collections::{BTreeSet, HashMap};

use innertube::{
    AlbumPage, ArtistCarousel, ArtistPage, ArtistRun, BrowseItem, PlaylistPage, SongItem,
};
use librespot_core::{Session, SpotifyUri};
use librespot_metadata::{
    Album as SessionAlbum, Artist as SessionArtist, Metadata, Playlist as SessionPlaylist,
    Track as SessionTrack,
};
use librespot_protocol::extended_metadata::{BatchedEntityRequest, EntityRequest, ExtensionQuery};
use librespot_protocol::extension_kind::ExtensionKind;
use librespot_protocol::playlist4_external::SelectedListContent;
use protobuf::{EnumOrUnknown, Message as _};

use crate::models::{
    format_duration_ms, SpotifyRootlistFolder, SP_ALBUM_PREFIX, SP_ARTIST_PREFIX, SP_LIKED_ID,
    SP_PLAYLIST_PREFIX, SP_TRACK_PREFIX,
};

const IMAGE_HOST: &str = "https://i.scdn.co/image/";
const BATCH_CHUNK: usize = 200;

fn cover_url(id: &librespot_core::FileId) -> Option<String> {
    id.to_base16().ok().map(|hex| format!("{IMAGE_HOST}{hex}"))
}

fn picture_bytes_url(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    Some(format!("{IMAGE_HOST}{hex}"))
}

/// Fetches full `SongItem` metadata for up to thousands of track URIs using Spotifast's batched
/// `extended_metadata` RPC (`ExtensionKind::TRACK_V4`) instead of sequential per-track calls.
pub async fn fetch_tracks_batched(
    session: &Session,
    uris: &[SpotifyUri],
) -> HashMap<String, SongItem> {
    let mut out = HashMap::new();
    for chunk in uris.chunks(BATCH_CHUNK) {
        let mut request = BatchedEntityRequest::new();
        let mut asked = BTreeSet::new();
        for uri in chunk {
            if !matches!(uri, SpotifyUri::Track { .. }) {
                continue;
            }
            let Ok(text) = uri.to_uri() else { continue };
            if !asked.insert(text.clone()) {
                continue;
            }
            request.entity_request.push(EntityRequest {
                entity_uri: text,
                query: vec![ExtensionQuery {
                    extension_kind: EnumOrUnknown::new(ExtensionKind::TRACK_V4),
                    ..Default::default()
                }],
                ..Default::default()
            });
        }
        if asked.is_empty() {
            continue;
        }
        let Ok(response) = session.spclient().get_extended_metadata(request).await else {
            continue;
        };
        for array in response.extended_metadata {
            if array.extension_kind.enum_value() != Ok(ExtensionKind::TRACK_V4) {
                continue;
            }
            for data in array.extension_data {
                let code = data.header.status_code;
                if code != 0 && code != 200 {
                    continue;
                }
                let Some(any) = data.extension_data.as_ref() else {
                    continue;
                };
                let Ok(proto) = librespot_protocol::metadata::Track::parse_from_bytes(&any.value)
                else {
                    continue;
                };
                if let Ok(track) = SessionTrack::try_from(&proto) {
                    out.insert(data.entity_uri, session_track_to_song(&track));
                }
            }
        }
    }
    out
}

/// Reads the user's Spotify Liked Songs (`spotify:user:<user>:collection` context) directly from
/// the librespot session, then resolves all track metadata via batched `extended_metadata`.
pub async fn liked_songs_page(session: &Session) -> Result<PlaylistPage, String> {
    let user = session.username();
    if user.is_empty() {
        return Err("Spotify session has no username".to_string());
    }
    let ctx = session
        .spclient()
        .get_context(&format!("spotify:user:{user}:collection"))
        .await
        .map_err(|e| format!("Spotify session Liked Songs read failed: {e}"))?;

    let mut uris = Vec::new();
    for page in &ctx.pages {
        for track in &page.tracks {
            if let Some(uri_str) = track.uri.as_deref() {
                if let Ok(uri) = SpotifyUri::from_uri(uri_str) {
                    if matches!(uri, SpotifyUri::Track { .. }) {
                        uris.push(uri);
                    }
                }
            }
        }
    }

    let map = fetch_tracks_batched(session, &uris).await;
    let items: Vec<SongItem> =
        uris.iter().filter_map(|u| u.to_uri().ok().and_then(|s| map.get(&s).cloned())).collect();

    Ok(PlaylistPage {
        title: Some("Liked Songs".to_string()),
        subtitle: Some(format!("{} songs · Spotify Library", items.len())),
        thumbnail: None,
        description: None,
        privacy: None,
        cover: None,
        items,
        continuation: None,
        owned: false,
        collaborative: false,
        sort_menu: None,
    })
}

/// Parses Spotify's `rootlist` `spotify:start-group:<id>:<name>` / `spotify:end-group:<id>`
/// markers verbatim (ported from Spotifast `player.rs:parse_rootlist`) into nested folders.
pub async fn rootlist_folders(session: &Session) -> Result<Vec<SpotifyRootlistFolder>, String> {
    let bytes = session
        .spclient()
        .get_rootlist(0, Some(500))
        .await
        .map_err(|e| format!("Spotify rootlist read failed: {e}"))?;
    let content = SelectedListContent::parse_from_bytes(&bytes)
        .map_err(|e| format!("Invalid rootlist protobuf: {e}"))?;

    let items = content.contents.as_ref().map(|c| c.items.as_slice()).unwrap_or(&[]);
    let mut folders: Vec<SpotifyRootlistFolder> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();

    for item in items {
        let uri = item.uri();
        if let Some(rest) = uri.strip_prefix("spotify:start-group:") {
            let (raw_id, name) = match rest.split_once(':') {
                Some((id, name)) => (id.to_string(), decode_folder_name(name)),
                None => (rest.to_string(), "Folder".to_string()),
            };
            let parent_id = stack.last().map(|&idx| folders[idx].id.clone());
            let idx = folders.len();
            folders.push(SpotifyRootlistFolder {
                id: format!("sp_folder:{raw_id}"),
                name: if name.trim().is_empty() { "Folder".to_string() } else { name },
                parent_id,
                playlist_ids: Vec::new(),
            });
            stack.push(idx);
        } else if uri.starts_with("spotify:end-group:") {
            stack.pop();
        } else if let Some(raw_pl) = uri.strip_prefix("spotify:playlist:") {
            if let Some(&idx) = stack.last() {
                folders[idx].playlist_ids.push(format!("{SP_PLAYLIST_PREFIX}{raw_pl}"));
            }
        }
    }
    Ok(folders)
}

/// Folder names in Spotify rootlist URIs are percent-encoded with `+` for spaces (Spotifast).
fn decode_folder_name(encoded: &str) -> String {
    let bytes = encoded.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let digit = |b: u8| (b as char).to_digit(16);
                match (digit(bytes[i + 1]), digit(bytes[i + 2])) {
                    (Some(hi), Some(lo)) => {
                        out.push((hi << 4 | lo) as u8);
                        i += 3;
                    }
                    _ => {
                        out.push(b'%');
                        i += 1;
                    }
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Reads the user's Spotify playlist rootlist directly from the active librespot session.
pub async fn rootlist_playlists(session: &Session) -> Result<Vec<BrowseItem>, String> {
    let bytes = session
        .spclient()
        .get_rootlist(0, None)
        .await
        .map_err(|e| format!("Spotify rootlist read failed: {e}"))?;
    let content = SelectedListContent::parse_from_bytes(&bytes)
        .map_err(|e| format!("Invalid rootlist protobuf: {e}"))?;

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

    let items = content.contents.as_ref().map(|c| c.items.as_slice()).unwrap_or(&[]);
    for item in items.iter().take(120) {
        let uri = item.uri();
        if !uri.starts_with("spotify:playlist:") {
            continue;
        }
        let Ok(parsed) = SpotifyUri::from_uri(uri) else {
            continue;
        };
        if let Ok(pl) = SessionPlaylist::get(session, &parsed).await {
            let raw_id = uri.trim_start_matches("spotify:playlist:");
            let thumb = picture_bytes_url(&pl.attributes.picture);
            out.push(BrowseItem {
                kind: "playlist",
                id: format!("{SP_PLAYLIST_PREFIX}{raw_id}"),
                title: pl.name().to_string(),
                subtitle: Some(format!("{} tracks", pl.contents.items.len())),
                thumbnail: thumb,
                duration: None,
                artist_runs: Vec::new(),
                play_count: None,
                is_video: false,
                is_upload: false,
                explicit: false,
            });
        }
    }
    Ok(out)
}

pub async fn playlist_page(session: &Session, raw_id: &str) -> Result<PlaylistPage, String> {
    if raw_id == SP_LIKED_ID {
        return liked_songs_page(session).await;
    }
    let uri_str = format!("spotify:playlist:{raw_id}");
    let uri = SpotifyUri::from_uri(&uri_str).map_err(|e| format!("Invalid playlist URI: {e}"))?;
    let pl = SessionPlaylist::get(session, &uri)
        .await
        .map_err(|e| format!("Spotify session playlist read failed: {e}"))?;

    let uris: Vec<SpotifyUri> = pl.contents.items.iter().map(|i| i.id.clone()).collect();
    let map = fetch_tracks_batched(session, &uris).await;
    let items: Vec<SongItem> =
        uris.iter().filter_map(|u| u.to_uri().ok().and_then(|s| map.get(&s).cloned())).collect();

    let title = pl.name().to_string();
    let thumbnail = picture_bytes_url(&pl.attributes.picture);
    let desc = (!pl.attributes.description.is_empty()).then_some(pl.attributes.description);
    Ok(PlaylistPage {
        title: Some(title),
        subtitle: desc.clone(),
        thumbnail,
        description: desc,
        privacy: None,
        cover: None,
        items,
        continuation: None,
        owned: false,
        collaborative: false,
        sort_menu: None,
    })
}

pub async fn album_page(session: &Session, raw_id: &str) -> Result<AlbumPage, String> {
    let uri_str = format!("spotify:album:{raw_id}");
    let uri = SpotifyUri::from_uri(&uri_str).map_err(|e| format!("Invalid album URI: {e}"))?;
    let alb = SessionAlbum::get(session, &uri)
        .await
        .map_err(|e| format!("Spotify session album read failed: {e}"))?;

    let cover = alb.covers.first().and_then(|c| cover_url(&c.id));
    let uris: Vec<SpotifyUri> =
        alb.discs.0.iter().flat_map(|d| d.tracks.0.iter().cloned()).collect();
    let map = fetch_tracks_batched(session, &uris).await;
    let items: Vec<SongItem> = uris
        .iter()
        .filter_map(|u| {
            let mut s = u.to_uri().ok().and_then(|k| map.get(&k).cloned())?;
            if s.thumbnail.is_none() {
                s.thumbnail = cover.clone();
            }
            Some(s)
        })
        .collect();

    let artist_runs: Vec<ArtistRun> = alb
        .artists
        .0
        .iter()
        .map(|a| ArtistRun {
            text: a.name.clone(),
            id: a.id.to_id().ok().map(|id| format!("{SP_ARTIST_PREFIX}{id}")),
        })
        .collect();
    let artist = artist_runs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join(", ");
    let artist_id = artist_runs.first().and_then(|r| r.id.clone());

    Ok(AlbumPage {
        title: Some(alb.name),
        artist: Some(artist),
        artist_id,
        artist_runs,
        artist_thumbnail: None,
        subtitle: Some(format!("Album • {}", alb.date.year())),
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

pub async fn artist_page(session: &Session, raw_id: &str) -> Result<ArtistPage, String> {
    let uri_str = format!("spotify:artist:{raw_id}");
    let uri = SpotifyUri::from_uri(&uri_str).map_err(|e| format!("Invalid artist URI: {e}"))?;
    let art = SessionArtist::get(session, &uri)
        .await
        .map_err(|e| format!("Spotify session artist read failed: {e}"))?;

    let top_uris: Vec<SpotifyUri> = art
        .top_tracks
        .0
        .first()
        .map(|c| c.tracks.0.iter().take(10).cloned().collect())
        .unwrap_or_default();
    let top_map = fetch_tracks_batched(session, &top_uris).await;
    let top_songs: Vec<SongItem> = top_uris
        .iter()
        .filter_map(|u| u.to_uri().ok().and_then(|k| top_map.get(&k).cloned()))
        .collect();

    let mut albums = Vec::new();
    for group in art.albums.0.iter().take(16) {
        if let Some(alb_uri) = group.0.first() {
            if let Ok(alb) = SessionAlbum::get(session, alb_uri).await {
                if let Ok(alb_id) = alb_uri.to_id() {
                    albums.push(BrowseItem {
                        kind: "album",
                        id: format!("{SP_ALBUM_PREFIX}{alb_id}"),
                        title: alb.name,
                        subtitle: Some(alb.date.year().to_string()),
                        thumbnail: alb.covers.first().and_then(|c| cover_url(&c.id)),
                        duration: None,
                        artist_runs: Vec::new(),
                        play_count: None,
                        is_video: false,
                        is_upload: false,
                        explicit: false,
                    });
                }
            }
        }
    }

    let mut sections = Vec::new();
    if !albums.is_empty() {
        sections.push(ArtistCarousel {
            title: "Albums".to_string(),
            items: albums,
            more_browse_id: None,
            more_params: None,
        });
    }

    let thumb = art.portraits.0.first().and_then(|p| cover_url(&p.id));

    Ok(ArtistPage {
        name: Some(art.name),
        thumbnail: thumb,
        description: None,
        subscribers: None,
        monthly_listeners: None,
        channel_id: format!("{SP_ARTIST_PREFIX}{raw_id}"),
        subscribed: false,
        radio_playlist_id: None,
        top_songs,
        top_songs_id: None,
        sections,
    })
}

fn session_track_to_song(t: &SessionTrack) -> SongItem {
    let raw_id = t.id.to_id().unwrap_or_default();
    let artist_runs: Vec<ArtistRun> = t
        .artists
        .0
        .iter()
        .map(|a| ArtistRun {
            text: a.name.clone(),
            id: a.id.to_id().ok().map(|id| format!("{SP_ARTIST_PREFIX}{id}")),
        })
        .collect();
    let artists = artist_runs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join(", ");
    let artist_id = artist_runs.first().and_then(|r| r.id.clone());
    let album_id = t.album.id.to_id().ok().map(|id| format!("{SP_ALBUM_PREFIX}{id}"));

    SongItem {
        video_id: format!("{SP_TRACK_PREFIX}{raw_id}"),
        title: t.name.clone(),
        artists,
        artist_id,
        artist_runs,
        album: Some(t.album.name.clone()),
        album_id,
        duration: Some(format_duration_ms(t.duration as u64)),
        thumbnail: t.album.covers.first().and_then(|c| cover_url(&c.id)),
        explicit: t.is_explicit,
        ..SongItem::default()
    }
}
