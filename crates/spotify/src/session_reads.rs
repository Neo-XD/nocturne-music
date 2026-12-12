//! Session-backed Spotify catalog reads ported from Spotifast (`src/session_reads.rs`).
//! Reads rootlist playlists, playlist tracks, albums, and artists over `librespot`'s streaming
//! session with zero Web API quota.

use innertube::{
    AlbumPage, ArtistCarousel, ArtistPage, ArtistRun, BrowseItem, PlaylistPage, SongItem,
};
use librespot_core::{Session, SpotifyUri};
use librespot_metadata::{
    Album as SessionAlbum, Artist as SessionArtist, Metadata, Playlist as SessionPlaylist,
    Track as SessionTrack,
};
use librespot_protocol::playlist4_external::SelectedListContent;
use protobuf::Message as _;

use crate::models::{
    format_duration_ms, SP_ALBUM_PREFIX, SP_ARTIST_PREFIX, SP_PLAYLIST_PREFIX, SP_TRACK_PREFIX,
};

const IMAGE_HOST: &str = "https://i.scdn.co/image/";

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

/// Reads the user's Spotify playlist rootlist directly from the active librespot session.
pub async fn rootlist_playlists(session: &Session) -> Result<Vec<BrowseItem>, String> {
    let bytes = session
        .spclient()
        .get_rootlist(0, None)
        .await
        .map_err(|e| format!("Spotify rootlist read failed: {e}"))?;
    let content = SelectedListContent::parse_from_bytes(&bytes)
        .map_err(|e| format!("Invalid rootlist protobuf: {e}"))?;

    let mut out = Vec::new();
    let items = content.contents.as_ref().map(|c| c.items.as_slice()).unwrap_or(&[]);
    for item in items.iter().take(60) {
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
    let uri_str = format!("spotify:playlist:{raw_id}");
    let uri = SpotifyUri::from_uri(&uri_str).map_err(|e| format!("Invalid playlist URI: {e}"))?;
    let pl = SessionPlaylist::get(session, &uri)
        .await
        .map_err(|e| format!("Spotify session playlist read failed: {e}"))?;

    let mut items = Vec::new();
    for item in pl.contents.items.iter().take(100) {
        if let Ok(t) = SessionTrack::get(session, &item.id).await {
            items.push(session_track_to_song(&t));
        }
    }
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
    let mut items = Vec::new();
    for disc in &alb.discs.0 {
        for track_uri in &disc.tracks.0 {
            if let Ok(t) = SessionTrack::get(session, track_uri).await {
                let mut s = session_track_to_song(&t);
                if s.thumbnail.is_none() {
                    s.thumbnail = cover.clone();
                }
                items.push(s);
            }
        }
    }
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

    let mut top_songs = Vec::new();
    if let Some(country) = art.top_tracks.0.first() {
        for track_uri in country.tracks.0.iter().take(10) {
            if let Ok(t) = SessionTrack::get(session, track_uri).await {
                top_songs.push(session_track_to_song(&t));
            }
        }
    }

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
