import { invoke as tauriInvoke } from '@tauri-apps/api/core';
import { listen as tauriListen, type UnlistenFn } from '@tauri-apps/api/event';

export const isTauri = () =>
	typeof window !== 'undefined' &&
	('__TAURI_INTERNALS__' in window || '__TAURI_IPC__' in window || '__TAURI__' in window);

function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
	if (!isTauri()) {
		return Promise.reject(new Error(`Tauri IPC unavailable in browser mode (${cmd})`));
	}
	try {
		return tauriInvoke<T>(cmd, args);
	} catch (e) {
		return Promise.reject(e);
	}
}

function listen<T>(event: string, handler: (e: { payload: T }) => void): Promise<UnlistenFn> {
	if (!isTauri()) {
		return Promise.resolve(() => {});
	}
	try {
		return tauriListen<T>(event, handler);
	} catch {
		return Promise.resolve(() => {});
	}
}

/** How the signed-in user rated a track (innertube `Rating`). The three states are mutually
 *  exclusive: liking a disliked track clears the dislike, and vice versa. */
export type Rating = 'like' | 'dislike' | 'indifferent';

/** One run of an artist line: its text, plus a channel id when that run links an artist. */
export interface ArtistRun {
	text: string;
	id?: string;
}

export interface SongItem {
	video_id: string;
	title: string;
	artists: string;
	/** Primary artist's channel browseId (`UC…`), when linked — makes the artist name navigable. */
	artist_id?: string;
	/** The artist line run by run — a collab links each name to its own page. Empty/absent when
	 * nothing is linked; render plain `artists` then. */
	artist_runs?: ArtistRun[];
	album?: string;
	/** The album's browseId (`MPRE…`), when linked — makes the album navigable. */
	album_id?: string;
	duration?: string;
	/** Play count as YouTube abbreviates it ("53M"). Album, artist and search rows. */
	play_count?: string;
	thumbnail?: string;
	/** Item id within a playlist — present only on playlist tracks; needed to remove them. */
	set_video_id?: string;
	/** Collaborative playlists only: who added this track, and their avatar. */
	added_by?: string;
	added_by_avatar?: string;
	/** The signed-in user's rating (absent when the response didn't say — same as 'indifferent'). */
	rating?: Rating;
	/** Listen Together: name of the guest who added this queue item (session adds only). */
	queued_by?: string;
	/** Queued to play next ("Play next", or a guest's session add) — the "Next in queue" block. */
	queued?: boolean;
	/** Appended by "Add to queue" — its own block at the tail of the queue. */
	queued_end?: boolean;
	/** The album/playlist either block was added from, for its heading in the queue panel. */
	queued_from?: string;
	/** Appended by autoplay radio continuation — drives the queue's "Autoplay" divider + badge. */
	autoplay?: boolean;
	/** YouTube flags the track explicit. Browse/search rows only: `/next` carries no badge, so a
	 *  radio- or autoplay-appended track arrives without it. */
	explicit?: boolean;
	live?: boolean;
	/** This row links a music video rather than the audio track. */
	is_video?: boolean;
	/** One of the user's own YouTube Music uploads. Set by Rust and passed straight back on play:
	 *  only an authenticated client can stream one, and the row is where that is known. */
	is_upload?: boolean;
}

export interface NowPlaying {
	videoId: string;
	title: string;
	artists: string;
	artistId?: string;
	/** The artist line run by run — links each artist of a collab separately. */
	artistRuns?: ArtistRun[];
	thumbnail?: string;
	duration?: string;
	album?: string | null;
	streamClient: string;
	/** Human-readable audio quality string, e.g. "OPUS 160 kbps" or "FLAC Lossless". */
	audioQuality?: string;
	/** The user's rating of the track (null if unknown). */
	rating?: Rating | null;
	/** YouTube's `musicVideoType` says this is a video upload, not the generated audio track.
	 *  Gates the player view's music-video mode. */
	isVideo?: boolean;
	explicit?: boolean;
	live?: boolean;
}

export type RepeatMode = 'off' | 'all' | 'one';

export interface QueueState {
	items: SongItem[];
	currentIndex: number;
	/** Start of the previously-played run: `items[playedFrom..currentIndex]` has actually been
	 *  heard. Not `0..currentIndex`: a playlist opened at track 7 has six untouched tracks first. */
	playedFrom?: number;
	shuffle?: boolean;
	repeat?: RepeatMode;
	/** What seeded the queue (playlist/album title, "<song> Radio") — the "Next from" header. */
	sourceName?: string | null;
}

export interface Account {
	signedIn: boolean;
	name?: string | null;
	handle?: string | null;
	email?: string | null;
	thumbnail?: string | null;
	channelId?: string | null;
	canSwitch?: boolean;
	/** The cookie authenticated, but a multi-channel login is not complete until one is chosen. */
	selectionRequired?: boolean;
}

export interface AccountIdentity {
	/** Opaque, process-local selector. Raw delegated/data-sync ids stay in Rust. */
	selectionKey: string;
	name: string;
	handle?: string | null;
	email?: string | null;
	thumbnail?: string | null;
	channelId?: string | null;
	selected: boolean;
}

export interface BrowseItem {
	kind: 'song' | 'playlist' | 'album' | 'artist';
	/** videoId (song) or browseId (playlist/album/artist). */
	id: string;
	title: string;
	subtitle?: string;
	thumbnail?: string;
	/** "3:47" — song items from a list-style shelf only (card shelves don't carry one). */
	duration?: string;
	/** Song cards only: the track's album (`MPRE…`), what puts "Go to album" in its menus. */
	albumId?: string;
	/** Song cards only: the artist line run by run, so a card that gets played keeps its links. */
	artistRuns?: ArtistRun[];
	/** Play count as YouTube abbreviates it ("2.5B") — search song rows only. */
	playCount?: string;
	/** YouTube flags this track/album explicit. */
	explicit?: boolean;
	live?: boolean;
	/** Song cards only: one of the user's own uploads. Carried into the SongItem `asSong` builds,
	 *  because that flag is what picks the login-only client chain when it plays. */
	isUpload?: boolean;
}

export interface HomeSection {
	title: string;
	items: BrowseItem[];
	moreBrowseId?: string;
	moreParams?: string;
}
/** A mood/genre filter chip above the home feed; `params` re-fetches home filtered to it. */
export interface HomeChip {
	title: string;
	params: string;
}
export interface HomePage {
	chips: HomeChip[];
	sections: HomeSection[];
	continuation?: string;
}

/**
 * The On Repeat auto-playlist's synthetic browseId (mirrors `ON_REPEAT_ID` in state.rs). It routes
 * like any other playlist; the only thing the UI does differently is draw an icon cover, because
 * a playlist built from local play counts has no artwork of its own.
 * Note: Preserved as 'LIMUSIC_ON_REPEAT' for seamless backward compatibility with existing databases.
 */
export const ON_REPEAT_ID = 'LIMUSIC_ON_REPEAT';

/**
 * Liked Music's browseId. YouTube edits this one through the rating endpoint, not `edit_playlist`,
 * so it is never an add/remove/rename target: liking the song is the edit.
 */
export const LIKED_MUSIC_ID = 'VLLM';

/**
 * YouTube Music's own Library ▸ Songs, despite the name: the songs saved to the account's library.
 * It browses like a playlist (no header, no sort menu), so `getPlaylist` reads it and the Library
 * page's Songs tab pages through it with `getPlaylistMore`.
 */
export const LIBRARY_SONGS_ID = 'FEmusic_liked_videos';

/**
 * The tracks the signed-in user uploaded to YouTube Music themselves. Browses like the songs grid
 * above, so the same tab component reads it; the rows come back with `is_upload` set, which is what
 * sends them down the login-only fallback chain when they play (issue #71).
 */
export const LIBRARY_UPLOADS_ID = 'FEmusic_library_privately_owned_tracks';

/**
 * Local music (Rust `local.rs`). A file on disk is a song whose `video_id` is `LOCAL:<path>`, and
 * an album of them is a browseId `LOCALALBUM:<key>` — so local items ride every existing surface
 * (cards, queue, Shortcuts, the album page) and play with no network.
 */
export const LOCAL_SONG_PREFIX = 'LOCAL:';
export const LOCAL_ALBUM_PREFIX = 'LOCALALBUM:';
/** An artist on this disk. Renders through the album route: same page, no YouTube channel. */
export const LOCAL_ARTIST_PREFIX = 'LOCALARTIST:';
export const isLocalId = (id: string | undefined | null): boolean =>
	!!id &&
	(id.startsWith(LOCAL_SONG_PREFIX) ||
		id.startsWith(LOCAL_ALBUM_PREFIX) ||
		id.startsWith(LOCAL_ARTIST_PREFIX));

export interface LocalLibrary {
	/** Watched folders, as absolute paths. */
	folders: string[];
	albums: BrowseItem[];
	artists: BrowseItem[];
	songs: SongItem[];
	/** Song/album/artist ids that were in the library but are gone from disk since the last scan. */
	removed: string[];
}

/** The orders YouTube itself can put a playlist in — everything in `SortKey` but our own `plays`. */
export type ServerSort = 'default' | 'newest' | 'oldest' | 'title' | 'artist' | 'album' | 'top';

export interface SortMenu {
	/** The order YouTube has this list in right now, when it is one we have a name for. */
	selected?: ServerSort;
	/**
	 * The choice is a write, so storing it makes YouTube Music and every other client follow.
	 * Playlists you own only: elsewhere the menu is view-only (Liked Music remembers the last order
	 * asked for anyway, someone else's playlist does not).
	 */
	editable: boolean;
}

export interface PlaylistPage {
	title?: string;
	subtitle?: string;
	thumbnail?: string;
	/** The playlist's own blurb, which the edit dialog prefills its description with. */
	description?: string;
	/** `PUBLIC` / `PRIVATE` / `UNLISTED`. Only playlists you own report it. */
	privacy?: string;
	/** Custom artwork picked on this machine; falls back to `thumbnail` when unset. */
	cover?: string;
	items: SongItem[];
	continuation?: string;
	/** True only when the signed-in user owns this playlist (rename/delete allowed). */
	owned: boolean;
	/** Collaboration is on: others can add to it, and each person may remove only what they added. */
	collaborative: boolean;
	/** Absent on lists YouTube will not reorder: albums, its own radio mixes, On Repeat. */
	sortMenu?: SortMenu;
}
export interface PlaylistContinuation {
	items: SongItem[];
	continuation?: string;
}

export interface ArtistCarousel {
	title: string;
	items: BrowseItem[];
	moreBrowseId?: string;
	moreParams?: string;
}
export interface SearchResults {
	top: BrowseItem[];
	songs: BrowseItem[];
	albums: BrowseItem[];
	artists: BrowseItem[];
	playlists: BrowseItem[];
}

export interface AlbumPage {
	title?: string;
	artist?: string;
	artistId?: string;
	/** The artist line run by run — links each artist of a collaborative album separately. */
	artistRuns?: ArtistRun[];
	artistThumbnail?: string;
	subtitle?: string;
	secondSubtitle?: string;
	description?: string;
	thumbnail?: string;
	items: SongItem[];
	continuation?: string;
	/** The album itself is flagged explicit (the header wears the badge, not just some tracks). */
	explicit?: boolean;
	live?: boolean;
	/** The album's audio playlist id (`OLAK5uy_…`) — autoplay's radio seed, and the save target. */
	playlistId?: string;
	/** Already saved to the signed-in user's library. */
	inLibrary: boolean;
	/** Card shelves under the tracks: other versions, more from the artist, related releases. */
	sections?: ArtistCarousel[];
}

export interface ArtistPage {
	name?: string;
	thumbnail?: string;
	description?: string;
	subscribers?: string;
	monthlyListeners?: string;
	channelId: string;
	subscribed: boolean;
	topSongs: SongItem[];
	/** `VL…` playlist of all the artist's top songs, behind the shelf's "See all". */
	topSongsId?: string;
	sections: ArtistCarousel[];
}

// --- commands (context/11) -----------------------------------------------------------------
export const search = (query: string) => invoke<SongItem[]>('search', { query });
export const searchVideos = (query: string) => invoke<SongItem[]>('search_videos', { query });
/** Unfiltered search → categorized sections. */
export const searchAll = (query: string) => invoke<SearchResults>('search_all', { query });
/** Filtered "Show more" card search for one category (albums / artists / playlists). */
export const searchCards = (query: string, category: 'albums' | 'artists' | 'playlists') =>
	invoke<BrowseItem[]>('search_cards', { query, category });
export const play = (item: SongItem) => invoke<void>('play', { item });
export const playIndex = (index: number) => invoke<void>('play_index', { index });
/** Remove an upcoming track from the queue (host/local only — guests are add-only). */
export const removeFromQueue = (index: number) => invoke<void>('remove_from_queue', { index });
/** Drag-to-reorder: move the upcoming queue item at `from` to index `to` (both past the playing
 * track — the history and the playing row don't move). */
export const moveInQueue = (from: number, to: number) =>
	invoke<void>('move_in_queue', { from, to });
/**
 * "Play next": insert tracks at the front of the "Next in queue" block, behind any earlier
 * "Play next" adds. `from` is the album/playlist they came from — it heads the block in the panel.
 */
export const playNext = (items: SongItem[], from?: string) =>
	invoke<void>('play_next', { items, from });
/**
 * "Add to queue": the tracks go at the *back* of the same block — after everything already queued
 * by hand, ahead of the playing context and anything the app generated behind it.
 * `continuation` is the source page's next-page token — the backend walks the rest of a long
 * playlist into the queue in the background.
 */
export const addToQueue = (items: SongItem[], from?: string, continuation?: string) =>
	invoke<void>('add_to_queue', { items, from, continuation });
/** Clear every upcoming manually-queued track (the "Next in queue" section). */
export const clearQueued = () => invoke<void>('clear_queued');
export const nextTrack = () => invoke<void>('next_track');
export const prevTrack = () => invoke<void>('prev_track');
export const toggleShuffle = () => invoke<void>('toggle_shuffle');
export const setRepeat = (mode: RepeatMode) => invoke<void>('set_repeat', { mode });
export const togglePause = () => invoke<void>('toggle_pause');
export const seek = (position: number) => invoke<void>('seek', { position });
export const setVolume = (volume: number) => invoke<void>('set_volume', { volume });
/** Tempo (0.25–2.0) + pitch (−12..=12 semitones). Not persisted: resets on restart. */
export const setPlaybackParams = (speed: number, semitones: number) =>
	invoke<void>('set_playback_params', { speed, semitones });

export const setAudioFx = (
	speed: number,
	semitones: number,
	reverb: number,
	vocalReduction: number
) => invoke<void>('set_audio_fx', { speed, semitones, reverb, vocalReduction });
export const getQueue = () => invoke<QueueState>('get_queue');
/** A video stream URL for the track's music video, or null when there isn't one. `maxHeight`
 *  caps the picture at what the box on screen can actually show. The bytes are proxied through
 *  Rust; the webview never sees a googlevideo URL. */
export const videoStream = (videoId: string, maxHeight: number) =>
	invoke<string | null>('video_stream', { videoId, maxHeight });

/** Drop the backend's memory of this track's video URL, after the element failed to load it. */
export const forgetVideoStream = (videoId: string) =>
	invoke<void>('forget_video_stream', { videoId });

/** What the event stream already reported, for a webview that started after it did. */
export interface PlaybackSnapshot {
	now: NowPlaying | null;
	paused: boolean;
	position: number;
	duration: number;
	/** The level restored from last run (or the one another window already set). */
	volume: number;
}
export const getPlayback = () => invoke<PlaybackSnapshot>('get_playback');

// --- settings (context/11) -----------------------------------------------------------------
export interface EqBand {
	freq: number;
	gain: number;
	q: number;
}
export const getSettings = () => invoke<Record<string, string>>('get_settings');
export const setSetting = (key: string, value: string) =>
	invoke<void>('set_setting', { key, value });
export const setEqualizer = (enabled: boolean, preamp_db: number, bands: EqBand[]) =>
	invoke<void>('set_equalizer', { enabled, preampDb: preamp_db, bands });
export interface ClientStats {
	key: string;
	latency_ms: number;
	success_count: number;
	failure_count: number;
	penalty: number;
}

/** Streamable client keys for the "disabled clients" setting. */
export const getStreamClients = () => invoke<string[]>('get_stream_clients');
/** Live latency and performance metrics for stream clients. */
export const getClientLatencies = () => invoke<ClientStats[]>('get_client_latencies');
/** Run an on-demand latency test across all candidate stream clients. */
export const benchmarkStreamClients = () => invoke<ClientStats[]>('benchmark_stream_clients');
/** Wipe both cache tiers (URL cache + mpv on-disk audio cache). */
export const clearCaches = () => invoke<void>('clear_caches');
/** Grant the webview a URL for one font file the user picked, so `@font-face` can load it. */
export const allowFontFile = (path: string) => invoke<void>('allow_font_file', { path });
export const setAppIcon = (path: string | null) => invoke<void>('set_app_icon', { path });
export const appIconPath = () => invoke<string | null>('app_icon_path');

// --- global hotkeys -------------------------------------------------------------------------
export interface HotkeysConfig {
	enabled: boolean;
	bindings: Record<string, string>;
}

export interface HotkeyRegisterResult {
	success: boolean;
	config: HotkeysConfig;
	errors: Record<string, string>;
}

export const getGlobalHotkeys = () => invoke<HotkeysConfig>('get_global_hotkeys');
export const globalHotkeysOnWayland = () => invoke<boolean>('global_hotkeys_on_wayland');
export const setGlobalHotkeys = (config: HotkeysConfig) =>
	invoke<HotkeyRegisterResult>('set_global_hotkeys', { config });
export const resetGlobalHotkeys = () => invoke<HotkeyRegisterResult>('reset_global_hotkeys');

/** One published release: the GitHub release description, verbatim markdown. */
export interface ReleaseNote {
	version: string;
	/** `YYYY-MM-DD` */
	date: string;
	body: string;
}
/** Changelog for Settings > About, from the GitHub releases API (cached in Rust per run). */
export const releaseNotes = () => invoke<ReleaseNote[]>('release_notes');
/** False on Linux builds that aren't the AppImage (.rpm, the AUR package): they update through the
 *  package manager, so the UI offers a download link instead of an install button. */
export const canSelfUpdate = () => invoke<boolean>('can_self_update');
/** Open an http(s) link in the real browser, never in the webview itself. */
export const openExternal = (url: string) => invoke<void>('open_external', { url });

// --- auth (context/15) ---------------------------------------------------------------------
export const getAccount = () => invoke<Account>('get_account');
export const getAccountIdentities = () =>
	invoke<AccountIdentity[]>('get_account_identities');
export const switchAccount = (selectionKey: string) =>
	invoke<Account>('switch_account', { selectionKey });
export interface SavedAccount {
	id: string;
	name?: string;
	handle?: string;
	email?: string;
	thumbnail?: string;
	channelId?: string;
	dataSyncId?: string;
	isActive: boolean;
}
export const getSavedAccounts = () => invoke<SavedAccount[]>('get_saved_accounts');
export const switchSavedAccount = (accountId: string) =>
	invoke<Account>('switch_saved_account', { accountId });
export const removeSavedAccount = (accountId: string) =>
	invoke<void>('remove_saved_account', { accountId });
export const signOut = () => invoke<void>('sign_out');
/** Open the in-app Google sign-in webview (context/15 Path A). Result arrives via onAuthChanged. */
export const loginWebview = () => invoke<void>('login_webview');

// --- mini player (Rust mini.rs) ---------------------------------------------------------------
/** Hide the app to the tray and open the floating widget (a second window running this same SPA). */
export const openMini = () => invoke<void>('open_mini');
/** Close the widget and bring the app back. */
export const closeMini = () => invoke<void>('close_mini');

// --- browse / library (context/08) ---------------------------------------------------------
/** `params` is a `HomeChip.params` token — omit for the unfiltered feed. */
export const getHome = (params?: string) => invoke<HomePage>('get_home', { params });
export const getHomeMore = (token: string) => invoke<HomePage>('get_home_more', { token });
export const getLibrary = () => invoke<BrowseItem[]>('get_library');
export const getLibraryAlbums = () => invoke<BrowseItem[]>('get_library_albums');
export const getLibraryArtists = () => invoke<BrowseItem[]>('get_library_artists');
export const getLibrarySubscriptions = () => invoke<BrowseItem[]>('get_library_subscriptions');
/**
 * `sort` asks YouTube to order the tracks; omit it to get whatever order the account already has
 * the list in, which is the one a fresh visit wants (it is what YouTube Music would show).
 */
export const getPlaylist = (id: string, sort?: ServerSort, desc?: boolean) =>
	invoke<PlaylistPage>('get_playlist', { id, sort, desc });
/**
 * Store a sort order on a playlist, so YouTube Music and every other client show it the same way.
 * Only for a list whose `sortMenu.editable` is true.
 */
export const setPlaylistSort = (playlistId: string, sort: ServerSort) =>
	invoke<void>('set_playlist_sort', { playlistId, sort });
export const getPlaylistMore = (token: string) =>
	invoke<PlaylistContinuation>('get_playlist_more', { token });
/**
 * videoId → the ids of the playlists you own that hold it. Read straight from local SQLite, so it
 * answers instantly and is empty until `syncPlaylistIndex` has filled it in at least once.
 */
export const playlistIndex = () => invoke<Record<string, string[]>>('playlist_index');
/**
 * Re-walk your own playlists and answer with the rebuilt map. Skips the crawl while the stored one
 * is still inside its window, so calling this on every launch is cheap.
 */
export const syncPlaylistIndex = () => invoke<Record<string, string[]>>('sync_playlist_index');
/**
 * videoId → times played, from the local listening history. Same trailing window On Repeat uses
 * (a month): the history table is pruned to it, so there is no older data. A videoId that isn't in
 * the map has not been played inside the window.
 */
export const getPlayCounts = () => invoke<Record<string, number>>('play_counts');
/**
 * `start`: the clicked track index, or `null` for "just play it" (random opener under shuffle).
 * `sourceId`: the page's playlist/album playlist id — makes autoplay continue with that
 * context's radio (omit to fall back to song radio seeded from the queue's last track).
 * `sourceName`: the page title, for the queue panel's "Next from" header.
 * `shuffle`: turn shuffle on for this queue — pass items in their real order, Rust shuffles.
 */
export const playPlaylist = (
	items: SongItem[],
	start: number | null,
	sourceId?: string,
	sourceName?: string,
	shuffle?: boolean,
	continuation?: string
) => invoke<void>('play_playlist', { items, start, sourceId, sourceName, shuffle, continuation });
/**
 * Start a radio: an endless YouTube-generated queue seeded on this item. `id` is the videoId
 * (song) or browseId/playlistId (everything else) — Rust resolves it to a radio playlist, so the
 * UI never builds one. `name` titles the queue ("<name> Radio").
 *
 * A song radio on the track that's already playing splices in behind it (no re-buffer); every
 * other case replaces the queue. Rejects when YouTube has no radio for the item.
 */
export const startRadio = (kind: 'song' | 'artist' | 'album' | 'playlist', id: string, name?: string) =>
	invoke<void>('start_radio', { kind, id, name });
export const getAlbum = (id: string) => invoke<AlbumPage>('get_album', { id });
export const getArtist = (id: string) => invoke<ArtistPage>('get_artist', { id });
/** A Moods & Genres tile. `params` browses `MOODS_CATEGORY_ID` into that mood's playlists. */
export interface Mood {
	title: string;
	params: string;
	/** YouTube's own colour for the tile, `#rrggbb`. */
	color: string;
}
export interface MoodSection {
	title: string;
	items: Mood[];
}
export const MOODS_CATEGORY_ID = 'FEmusic_moods_and_genres_category';
export const getMoods = () => invoke<MoodSection[]>('get_moods');
/** A cover per tile (the first playlist in its category), keyed by the tile's `params`. */
export const getMoodArt = (params: string[]) =>
	invoke<Record<string, string>>('get_mood_art', { params });
export const getBrowseGrid = (id: string, params?: string) =>
	invoke<BrowseItem[]>('get_browse_grid', { id, params });

// --- local music (local.rs) ------------------------------------------------------------------
/** Rescan the watched folders. Cheap when nothing changed (one stat per file). */
export const getLocalLibrary = () => invoke<LocalLibrary>('get_local_library');
export const addLocalFolder = (path: string) => invoke<LocalLibrary>('add_local_folder', { path });
export const removeLocalFolder = (path: string) =>
	invoke<LocalLibrary>('remove_local_folder', { path });

// --- write actions (context/01 ✎) ----------------------------------------------------------
/** Like, dislike, or clear the rating. YouTube's three states are mutually exclusive, so a dislike
 *  un-likes in the same call. */
export const rate = (videoId: string, rating: Rating) => invoke<void>('rate', { videoId, rating });
/** `false` = the playlist already had this track, so YouTube added nothing. */
export const addToPlaylist = (playlistId: string, videoId: string) =>
	invoke<boolean>('add_to_playlist', { playlistId, videoId });
export const removeFromPlaylist = (playlistId: string, videoId: string, setVideoId: string) =>
	invoke<void>('remove_from_playlist', { playlistId, videoId, setVideoId });
export const removeManyFromPlaylist = (playlistId: string, tracks: [string, string][]) =>
	invoke<void>('remove_many_from_playlist', { playlistId, tracks });
export const createPlaylist = (
	title: string,
	description?: string,
	publicStatus?: boolean,
	coverPath?: string
) =>
	invoke<string>('create_playlist', {
		title,
		description: description || undefined,
		public: publicStatus,
		coverPath: coverPath || undefined
	});
/** Name / description / visibility, from the "Edit playlist" dialog. Leave a field out and
 *  YouTube is never told about it, so an untouched one can't be overwritten. */
export const editPlaylistDetails = (
	playlistId: string,
	changes: { name?: string; description?: string; public?: boolean }
) => invoke<void>('edit_playlist_details', { playlistId, ...changes });
/** Custom playlist artwork. `path` is a file the user picked; `null` drops it. Answers where the
 *  local copy went, and on a removal the thumbnail YouTube rebuilt from the tracks (that one is
 *  worth waiting for: YouTube's own thumbnail is the cover being removed until it lands). */
export const setPlaylistCover = (playlistId: string, path: string | null) =>
	invoke<{ cover?: string; thumbnail?: string }>('set_playlist_cover', { playlistId, path });
export const deletePlaylist = (playlistId: string) =>
	invoke<void>('delete_playlist', { playlistId });
export const subscribe = (channelId: string, subscribed: boolean) =>
	invoke<void>('subscribe', { channelId, subscribed });
/** Save an album to the library (or remove it). `playlistId` is `AlbumPage.playlistId`. */
export const setAlbumSaved = (playlistId: string, saved: boolean) =>
	invoke<void>('set_album_saved', { playlistId, saved });

export interface ConnectedClient {
	id: string;
	name: string;
	ip: string;
	connected_at: number;
}

export interface PairedDevice {
	id: string;
	name: string;
	original_name: string;
	session_token: string;
	is_favorite: boolean;
	paired_at: number;
	last_seen: number;
}

export interface LinkDevice {
	id: string;
	name: string;
	online: boolean;
	playing: boolean;
	share?: boolean | null;
	theyShare?: boolean | null;
}

export interface LinkState {
	status: 'off' | 'connecting' | 'connected' | 'unsupported' | 'unreachable';
	error: string | null;
	server: string;
	selfName: string;
	pairing: { code: string; expiresAt: number } | null;
	devices: LinkDevice[];
	player: { id: string; name: string; online: boolean } | null;
	track: LtTrack | null;
	isPlaying: boolean;
	remote: boolean;
	prompt?: { id: string; name: string } | null;
	matchTheme?: boolean;
}

export const linkState = () => invoke<LinkState>('link_state');
export const linkStartPairing = () => invoke<void>('link_start_pairing');
export const linkClaim = (code: string) => invoke<void>('link_claim', { code });
export const linkCancelPairing = () => invoke<void>('link_cancel_pairing');
export const linkUnlink = (deviceId: string) => invoke<void>('link_unlink', { deviceId });
export const linkForget = () => invoke<void>('link_forget');
export const linkSetSharing = (deviceId: string, on: boolean) =>
	invoke<void>('link_set_sharing', { deviceId, on });
export const linkSetMatchTheme = (on: boolean) => invoke<void>('link_set_match_theme', { on });
export const linkSyncSearches = (searches: unknown) =>
	invoke<void>('link_sync_searches', { searches });
export const linkSyncLook = (look: unknown, user: boolean) =>
	invoke<void>('link_sync_look', { look, user });
export const linkContinueHere = () => invoke<void>('link_continue_here');
export const linkPlayOn = (deviceId: string) => invoke<void>('link_play_on', { deviceId });
export const onLinkState = (cb: (s: LinkState) => void): Promise<UnlistenFn> =>
	listen<LinkState>('link-state', (e) => cb(e.payload));
export const onLinkSearches = (cb: (s: unknown) => void): Promise<UnlistenFn> =>
	listen<unknown>('link-sync-searches', (e) => cb(e.payload));
export const onLinkLook = (cb: (l: unknown) => void): Promise<UnlistenFn> =>
	listen<unknown>('link-sync-theme', (e) => cb(e.payload));
export const onLinkSyncTheme = onLinkLook;
export const onLinkHistory = (cb: () => void): Promise<UnlistenFn> =>
	listen<void>('link-history', () => cb());

// --- events (context/11). Each returns an unlisten fn; call it on component teardown. --------
export const onNowPlaying = (cb: (n: NowPlaying) => void): Promise<UnlistenFn> =>
	listen<NowPlaying>('now-playing', (e) => cb(e.payload));
/**
 * The backend asked YouTube what a track's rating really is and got a different answer than the
 * row we were handed (issue #93). Fires only on a change, at most once per track start.
 */
export const onRating = (cb: (videoId: string, rating: Rating) => void): Promise<UnlistenFn> =>
	listen<{ videoId: string; rating: Rating }>('rating', (e) =>
		cb(e.payload.videoId, e.payload.rating)
	);
export const onQueueChanged = (cb: (q: QueueState) => void): Promise<UnlistenFn> =>
	listen<QueueState>('queue-changed', (e) => cb(e.payload));
/**
 * The queue moved but its track list did not: only the play pointer and the flags changed.
 * Emitted instead of `queue-changed` on every advance and skip, because the full item list is
 * megabytes on a big playlist and a Tauri event delivers its payload as JavaScript *source*.
 * `current` carries the playing row so a metadata backfill (duration, artists) still lands.
 */
export interface QueueIndex {
	currentIndex: number;
	playedFrom?: number;
	shuffle?: boolean;
	repeat?: RepeatMode;
	sourceName?: string | null;
	current: SongItem | null;
}

export const onQueueIndex = (cb: (q: QueueIndex) => void): Promise<UnlistenFn> =>
	listen<QueueIndex>('queue-index', (e) => cb(e.payload));
export const onPosition = (cb: (p: number) => void): Promise<UnlistenFn> =>
	listen<{ position: number }>('position', (e) => cb(e.payload.position));
export const onDuration = (cb: (d: number) => void): Promise<UnlistenFn> =>
	listen<{ duration: number }>('duration', (e) => cb(e.payload.duration));
/** Echo of every `set_volume`, so a second window's slider can't drift from what you hear. */
export const onVolume = (cb: (v: number) => void): Promise<UnlistenFn> =>
	listen<number>('volume', (e) => cb(e.payload));
export const onPlaybackState = (cb: (s: 'playing' | 'paused') => void): Promise<UnlistenFn> =>
	listen<'playing' | 'paused'>('playback-state', (e) => cb(e.payload));
export const onPlaybackError = (cb: (msg: string) => void): Promise<UnlistenFn> =>
	listen<{ message: string }>('playback-error', (e) => cb(e.payload.message));
export const onPlaybackNotice = (cb: (msg: string) => void): Promise<UnlistenFn> =>
	listen<{ message: string }>('playback-notice', (e) => cb(e.payload.message));
/** Custom playlist artwork applied here but refused by YouTube Music (it syncs in the background,
 *  so the failure lands long after the picker closed). */
export const onCoverError = (cb: (msg: string) => void): Promise<UnlistenFn> =>
	listen<{ message: string }>('cover-error', (e) => cb(e.payload.message));
export const onAuthChanged = (cb: (a: Account) => void): Promise<UnlistenFn> =>
	listen<Account>('auth-changed', (e) => cb(e.payload));
export const onAccountSelectionRequired = (cb: () => void): Promise<UnlistenFn> =>
	listen('account-selection-required', () => cb());
/**
 * Local music disappeared from disk. Fired when a play attempt finds nothing there, carrying the
 * song (and album, if that emptied it) so every view holding those ids can drop them at once.
 */
export const onLocalChanged = (cb: (removed: string[]) => void): Promise<UnlistenFn> =>
	listen<{ removed: string[] }>('local-changed', (e) => cb(e.payload.removed));
export const onLoginError = (cb: (msg: string) => void): Promise<UnlistenFn> =>
	listen<string>('login-error', (e) => cb(e.payload));
export const onLoginDone = (cb: () => void): Promise<UnlistenFn> =>
	listen('login-done', () => cb());

// --- lyrics ---------------------------------------------------------------------------------
export type Singers = Record<string, string>;
export interface LyricWord {
	text: string;
	start_ms: number;
	end_ms: number;
	bg?: boolean;
}
export interface LyricLine {
	/** Start cue in milliseconds; present ⇔ the line is synced. */
	time_ms?: number;
	end_time_ms?: number;
	text: string;
	words?: LyricWord[];
	translation?: string;
	romanized?: string;
	romanized_words?: LyricWord[];
	agent?: string;
}
export interface Lyrics {
	/** Attribution for the panel footer ("LRCLIB", "Source: Musixmatch", …). */
	source: string;
	synced: boolean;
	instrumental: boolean;
	lines: LyricLine[];
	provider?: string;
	pinned?: boolean;
	offset_ms?: number;
	revision?: number;
	authors?: string[];
	via?: string;
	singers?: Singers;
	limusic_id?: string;
}
export interface LyricsUpdatedEvent {
	video_id: string;
	lyrics: Lyrics;
}
/** Cached on the Rust side (provider chain: LRCLIB → YT Music). `null` = none found. */
export const getLyrics = (args: {
	videoId: string;
	title: string;
	artists: string;
	album?: string;
	duration?: number;
}) => invoke<Lyrics | null>('get_lyrics', args);

export interface LyricsProvider {
	id: string;
	name: string;
	on: boolean;
}
export const lyricsProviders = () => invoke<LyricsProvider[]>('lyrics_providers');

// --- Limusic Lyrics account (`limusic.rs`) ---
export interface LimusicAccount {
	/** Null while the account is anonymous: it has no public name. */
	handle: string | null;
	anonymous: boolean;
	avatar_url: string | null;
	score: number;
	joined_at: number;
	role: 'user' | 'reviewer' | 'lead' | 'admin' | '';
	trusted: boolean;
	can_review: boolean;
	/** Reviewers' notes on this account's lyrics not read yet. */
	unread_notes: number;
}
export interface LimusicAccountState {
	/** There is a session: an anonymous one counts. */
	signed_in: boolean;
	handle: string | null;
	/** The session is an anonymous account (no handle). */
	anonymous: boolean;
	/** A code (`expired`, `banned`, `failed`, `session_ended`) when a sign-in or a session ended badly. */
	error?: string | null;
}
export interface AiArtistEntry {
	id: string | null;
	name: string;
}
export interface AiSnapshot {
	hideEnabled: boolean;
	channelHideHashes: string[];
	channelMarkHashes: string[];
	nameHideHashes: string[];
	nameMarkHashes: string[];
	marked: AiArtistEntry[];
	allowed: AiArtistEntry[];
	loaded: boolean;
}
export const aiFilterSnapshot = () => invoke<AiSnapshot>('ai_filter_snapshot');
export const aiFilterRefresh = (force = false) => invoke<AiSnapshot>('ai_filter_refresh', { force });
export const aiFilterSetHide = (enabled: boolean) => invoke<AiSnapshot>('ai_filter_set_hide', { enabled });
export const aiFilterSetOverride = (id: string | null, name: string, mode: 'ai' | 'human' | 'reset') =>
	invoke<AiSnapshot>('ai_filter_set_override', { id, name, mode });
export const getWebviewRamFlags = () => invoke<boolean>('get_webview_ram_flags');
export const setWebviewRamFlags = (enabled: boolean) => invoke<boolean>('set_webview_ram_flags', { enabled });

export interface LimusicProviders {
	/** The identities that can be linked. May be empty. */
	providers: string[];
	/** The service has anonymous accounts: the gate for contributing at all. False for an older
	 *  service, a 404 or no connection. */
	anonymous: boolean;
}
export const limusicProviders = () => invoke<LimusicProviders>('limusic_providers');
export const limusicStatus = () => invoke<LimusicAccountState>('limusic_status');
/** Opens the browser; resolves with the code to compare with the confirm page. With an anonymous
 *  session the identity is linked to it, with none a linked account is made. The outcome arrives
 *  through `onLimusicAccount`. Rejects with a code (`rate_limited`, `unavailable`, ...). */
export const limusicSignIn = (provider: string) => invoke<string>('limusic_sign_in', { provider });
export const limusicCancel = () => invoke<void>('limusic_cancel');
export const limusicSignOut = () => invoke<void>('limusic_sign_out');
export const limusicMe = () => invoke<LimusicAccount | null>('limusic_me');
/** Rejects with the service's code: `taken`, `invalid`, `rate_limited`, `unauthorized`. */
export const limusicRename = (handle: string) => invoke<LimusicAccount>('limusic_rename', { handle });
export interface LyricsTrack {
	videoId: string;
	title: string;
	artists: string;
	album?: string;
	duration?: number;
}
export interface LyricsEditorStart {
	lyrics: Lyrics | null;
	base_revision: number | null;
}
export const lyricsEditorStart = (track: LyricsTrack) =>
	invoke<LyricsEditorStart>('lyrics_editor_start', { track });
export const lyricsEditorSource = (track: LyricsTrack, provider: string) =>
	invoke<Lyrics | null>('lyrics_editor_source', { track, provider });
export const lyricsRomanize = (lyrics: Lyrics) =>
	invoke<Lyrics>('lyrics_romanize', { lyrics });
export const lyricsWordReadings = (lines: string[][]) =>
	invoke<(string | null)[][]>('lyrics_word_readings', { lines });
export const song = (videoId: string) =>
	invoke<SongItem | null>('get_song_item', { videoId }).catch(() => null);
export const setCrossfadeHold = (on: boolean) =>
	invoke<void>('set_crossfade_hold', { on }).catch(() => {});
export const onUiVisible = (cb: (visible: boolean) => void): Promise<UnlistenFn> =>
	listen<boolean>('ui-visible', (e) => cb(e.payload));
/** The lyric Limusic has live for a song: its votes, mine, and whether it is my own work. */
export interface LimusicLyricState {
	revision: number;
	up: number;
	down: number;
	my_vote: -1 | 0 | 1;
	own: boolean;
}
/** `null` when the song has no live lyric. Rejects with a code when the service can't say. */
export const limusicLyricState = (videoId: string) =>
	invoke<LimusicLyricState | null>('limusic_lyric_state', { videoId });
/** 1, -1, or 0 to take the vote back. The first one makes an anonymous account, silently.
 *  Rejects with the service's code: `own`, `not_found`, `rate_limited`, `banned`, `unavailable`. */
export const limusicVote = (videoId: string, value: -1 | 0 | 1) =>
	invoke<Pick<LimusicLyricState, 'up' | 'down' | 'my_vote'>>('limusic_vote', { videoId, value });
export type LimusicReportReason = 'wrong_song' | 'timing' | 'text' | 'abuse';
/** Rejects with the service's code, as a vote does. */
export const limusicReport = (videoId: string, reason: LimusicReportReason, note?: string) =>
	invoke<void>('limusic_report', { videoId, reason, note: note || null });
export const onLimusicAccount = (cb: (s: LimusicAccountState) => void): Promise<UnlistenFn> =>
	listen<LimusicAccountState>('limusic-account', (e) => cb(e.payload));
export interface LimusicSubmission {
	video_id: string;
	lines: LyricLine[];
	title: string;
	artist: string;
	album?: string;
	duration?: number;
	base_revision: number | null;
	/** `{}` for no names. Absent (a draft from before names) keeps the live lyric's. */
	singers?: Singers;
	/** Marks the song as having no lyrics; `lines` is empty then. */
	instrumental?: boolean;
}
export type LimusicSubmitted =
	| { kind: 'published'; revision: number }
	| { kind: 'pending'; revision: number }
	| { kind: 'failed'; code: string; detail: string | null };
export const limusicSubmit = (submission: LimusicSubmission) =>
	invoke<LimusicSubmitted>('limusic_submit', { submission });
/** The song's live revision on the service now, null when it has no live lyric. Rejects when the
 *  service can't be asked. */
export const limusicLiveRevision = (videoId: string) =>
	invoke<number | null>('limusic_live_revision', { videoId });
// Review (reviewers only). Every call rejects with the service's code: `forbidden`,
// `unauthorized`, `not_found`, `not_reviewable`, `stale`, `rate_limited`, `unavailable`.
export interface LimusicQueueItem {
	revision: number;
	video_id: string;
	title: string;
	artist: string;
	duration: number | null;
	/** Null when the sender is anonymous. */
	author: string | null;
	/** `new`, `edit`, or `reported` (a live lyric with enough open reports). */
	kind: string;
	created_at: number;
	reports: number;
	/** Another reviewer who has it open. */
	reviewing?: string | null;
}
export interface LimusicQueue {
	items: LimusicQueueItem[];
	/** Pass as `after` for the next page, null on the last. */
	next: number | null;
}
export interface LimusicRevision {
	revision: number;
	video_id: string;
	status: string;
	kind: string;
	author: string | null;
	title: string;
	artist: string;
	album: string | null;
	duration: number | null;
	base_revision: number | null;
	note: string | null;
	created_at: number;
	/** The submitted lines, ready for `LyricsView`'s `preview`. */
	lyrics: Lyrics | null;
	/** It marks the song as having no lyrics (`lyrics` is null then). */
	instrumental: boolean;
	/** The author's revisions that went live, and those a reviewer rejected. Absent for mirrored ones. */
	author_record: { approved: number; rejected: number } | null;
}
/** Oldest first, 50 a page. */
export const limusicReviewQueue = (after?: number) =>
	invoke<LimusicQueue>('limusic_review_queue', { after: after ?? null });
/** Mark the submission this reviewer has open, null to let go. Resolves with another reviewer who
 *  has it already (this one then holds nothing), else null. */
export const limusicReviewClaim = (revision: number | null) =>
	invoke<{ by: string; since: number } | null>('limusic_review_claim', { revision });
export const limusicReviewRevision = (revision: number) =>
	invoke<LimusicRevision>('limusic_review_revision', { revision });
/** The song's live community lyric from the service itself (never a lyrics provider), or null. */
export const limusicLiveLyrics = (videoId: string) =>
	invoke<Lyrics | null>('limusic_live_lyrics', { videoId });
/** Resolves with the service's status: `published`, `rejected`, or `reverted` (a live lyric taken
 *  down). An approval also replaces the song's cached lyric here. */
export const limusicReview = (
	revision: number,
	videoId: string,
	verdict: 'approve' | 'reject',
	reason?: string,
	/** With an approval of a pending revision: the reviewer's fix, live in place of what was sent. */
	lines?: LyricLine[],
	/** The fix's names, with `lines` only. Absent keeps the author's. */
	singers?: Singers
) =>
	invoke<string>('limusic_review', {
		revision,
		videoId,
		verdict,
		reason: reason ?? null,
		lines: lines ?? null,
		singers: singers ?? null
	});
/** A reviewer turned down my latest version of a song, and nothing went live after it. */
export interface LimusicRejection {
	/** That version, which `limusicReviewRevision` still returns to its author. */
	revision: number;
	reason: string | null;
	at: number | null;
}
export const limusicMyRejection = (videoId: string) =>
	invoke<LimusicRejection | null>('limusic_my_rejection', { videoId });
/** One linked account on the lyrics team page (admins only). */
export interface LimusicMember {
	handle: string;
	avatar_url: string | null;
	role: 'user' | 'reviewer' | 'lead' | 'admin';
	banned: boolean;
	score: number;
	approved: number;
	rejected: number;
	joined_at: number;
	/** This is the admin looking: no controls on it. */
	you: boolean;
	/** How this account reviews. Null from an older service. */
	reviews: LimusicReviewStats | null;
}
export interface LimusicReviewStats {
	total: number;
	approved: number;
	fixed: number;
	rejected: number;
	taken_down: number;
	/** Its approvals that were taken down since. */
	overturned: number;
	last_30_days: number;
	last_at: number | null;
}
/** What a reviewer decided about my lyrics, never who. */
export interface LimusicNote {
	id: number;
	revision: number;
	video_id: string;
	title: string;
	artist: string;
	verdict: 'approve' | 'reject' | 'takedown';
	fixed: boolean;
	reason: string | null;
	at: number;
	unread: boolean;
}
export const limusicNotes = () => invoke<LimusicNote[]>('limusic_notes');
export const limusicNotesSeen = (last: number) => invoke<void>('limusic_notes_seen', { last });
/** Staff then contributors with points for an empty `q`, else the handles holding it. */
export const limusicAdminAccounts = (q: string) => invoke<LimusicMember[]>('limusic_admin_accounts', { q });
export const limusicAdminUpdate = (handle: string, change: { role?: LimusicMember['role']; banned?: boolean }) =>
	invoke<LimusicMember>('limusic_admin_update', { handle, role: change.role ?? null, banned: change.banned ?? null });
/** Puts an earlier revision of the song back, or `null` for no lyric. Resolves with the live one. */
export const limusicRevert = (videoId: string, toRevision: number | null, reason?: string) =>
	invoke<number | null>('limusic_revert', { videoId, toRevision, reason: reason ?? null });
/** A pasted or picked lyric file (TTML, eLRC, LRC) as lines, by the parsers the providers use.
 *  Empty for plain text. Rejects with `too_large` over 1 MB. */
export const lyricsParse = (text: string) => invoke<LyricLine[]>('lyrics_parse', { text });
/** Word-synced lines as an Enhanced LRC file, through a save dialog that offers
 *  "Artist - Title.lrc". `false` when the dialog was cancelled and nothing was written. */
export const saveSyncedLyrics = (title: string, artists: string, lines: LyricLine[]) =>
	invoke<boolean>('save_synced_lyrics', { title, artists, lines });
/** A position read from the player this instant and the wall-clock time (Unix ms) of the read:
 *  what the lyric editor places a tap with (`stampTap`). `null` with nothing loaded. */
export interface PlaybackClock {
	position: number;
	atMs: number;
	speed: number;
	paused: boolean;
}
export const playbackClock = () => invoke<PlaybackClock | null>('playback_clock');
export interface LyricsProvider {
	id: string;
	name: string;
	on: boolean;
}
/** Every provider in the user's order (setting `lyrics_providers`: ids, `-id` switched off). */

// --- Last.fm scrobbling ---------------------------------------------------------------------
export interface LastfmState {
	connected: boolean;
	username?: string | null;
	/** Set when a connect attempt failed (timeout, network, rejected) — show it as a toast. */
	error?: string | null;
}
export const lastfmStatus = () => invoke<LastfmState>('lastfm_status');

export interface ListenBrainzState {
	connected: boolean;
	username: string | null;
	url: string;
	problem: string | null;
}

export const listenbrainzConnect = (token: string, url?: string) =>
	invoke<void>('listenbrainz_connect', { token, url });
export const listenbrainzDisconnect = () => invoke<void>('listenbrainz_disconnect');
export const listenbrainzStatus = () => invoke<ListenBrainzState>('listenbrainz_status');
/** Opens the browser auth flow; the outcome arrives via onLastfmState, not this promise. */
export const lastfmConnect = () => invoke<void>('lastfm_connect');
/** Also cancels an in-flight connect (the auth poll checks and bails). */
export const lastfmDisconnect = () => invoke<void>('lastfm_disconnect');
export const onLastfmState = (cb: (s: LastfmState) => void): Promise<UnlistenFn> =>
	listen<LastfmState>('lastfm-state', (e) => cb(e.payload));

export interface LastfmProfile {
	image: string | null;
	url: string | null;
	scrobbles: number;
	artists: number;
	tracks: number;
	since: number;
}
export const lastfmProfile = () => invoke<LastfmProfile | null>('lastfm_profile');

export interface ScrobbleTrack {
	video_id: string;
	title: string;
	artists: string;
	album?: string | null;
	is_video?: boolean;
}

export interface ScrobblePreview {
	artist: string;
	title: string;
	album: string;
	skip: 'edit' | 'incomplete' | null;
	edit: number | null;
	split: boolean;
	rules: number[];
	errors: [number, string][];
}

export const lastfmPreview = (config: string, track: ScrobbleTrack) =>
	invoke<ScrobblePreview>('lastfm_preview', { config, track });

// --- Listen Together (context/19) -----------------------------------------------------------
export interface LtUser {
	user_id: string;
	username: string;
	is_host: boolean;
	is_connected: boolean;
}
export interface LtTrack {
	id: string;
	title: string;
	artist: string;
	thumbnail?: string | null;
	duration_ms: number;
	/** Name of the guest who added this track to the session queue. */
	queued_by?: string | null;
}
export interface LtPendingJoin {
	userId: string;
	username: string;
}
export interface LtSuggestion {
	id: string;
	from_user_id: string;
	from_username: string;
	track: LtTrack;
}
export interface LtState {
	status: 'disconnected' | 'connecting' | 'connected';
	role: 'none' | 'host' | 'guest';
	/** Asked to create/join and awaiting the room (host approval) — show a waiting state. */
	requesting: boolean;
	roomCode: string | null;
	myId: string | null;
	serverUrl: string;
	users: LtUser[];
	currentTrack: LtTrack | null;
	queue: LtTrack[];
	pendingJoins: LtPendingJoin[];
	suggestions: LtSuggestion[];
	guestControlsEnabled: boolean;
}

export const ltGetState = () => invoke<LtState>('lt_get_state');
export const ltSetServerUrl = (url: string) => invoke<void>('lt_set_server_url', { url });
export const ltCreateRoom = (username: string) => invoke<void>('lt_create_room', { username });
export const ltJoinRoom = (code: string, username: string) =>
	invoke<void>('lt_join_room', { code, username });
export const ltLeave = () => invoke<void>('lt_leave');
export const ltApproveJoin = (userId: string) => invoke<void>('lt_approve_join', { userId });
export const ltRejectJoin = (userId: string) => invoke<void>('lt_reject_join', { userId });
export const ltKick = (userId: string) => invoke<void>('lt_kick', { userId });
export const ltTransferHost = (userId: string) => invoke<void>('lt_transfer_host', { userId });
export const ltSetGuestControls = (enabled: boolean) =>
	invoke<void>('lt_set_guest_controls', { enabled });
export const ltApproveSuggestion = (id: string) => invoke<void>('lt_approve_suggestion', { id });
export const ltRejectSuggestion = (id: string) => invoke<void>('lt_reject_suggestion', { id });
export const ltRequestSync = () => invoke<void>('lt_request_sync');
export const triggerLtJoinRequest = (username?: string) =>
	invoke<void>('trigger_lt_join_request', { username });

export const onLtState = (cb: (s: LtState) => void): Promise<UnlistenFn> =>
	listen<LtState>('lt-state', (e) => cb(e.payload));
export const onLtNotice = (cb: (msg: string) => void): Promise<UnlistenFn> =>
	listen<string>('lt-notice', (e) => cb(e.payload));

// --- Download & cache & update & custom lyrics -----------------------------------------------

export interface DownloadProgress {
	video_id: string;
	title: string;
	artist: string;
	downloaded_bytes: number;
	total_bytes: number | null;
	percent: number;
	status: 'downloading' | 'complete' | 'error';
	path: string | null;
}

export const downloadSong = (args: {
	videoId: string;
	title: string;
	artist: string;
	album?: string;

	thumbnail?: string;
	customDir?: string;
	duration?: string | number;
	quality?: string;
}) => invoke<string>('download_song', args);
/*
}) => invoke<string>('download_song', args);

	videoId: string;
	title: string;
	artist: string;
	album?: string;

	thumbnail?: string;
	customDir?: string;
}) => invoke<string>('download_song', args);

*/

export interface DownloadedSong {
	video_id: string;
	videoId?: string;
	title: string;
	artist: string;
	album?: string | null;
	duration?: string | number | null;
	duration_secs?: number;
	durationSecs?: number;
	path: string;
	file_path?: string;
	filePath?: string;
	thumbnail?: string | null;
	cover_path?: string | null;
	coverPath?: string | null;
	file_size: number;
	fileSize?: number;
	downloaded_at: number;
	downloadedAt?: number;
}

export const getDownloadedSongs = () => invoke<DownloadedSong[]>('get_downloaded_songs');
export const scanDownloadedSongs = () => invoke<DownloadedSong[]>('scan_downloaded_songs');
export const deleteDownloadedSong = (videoId: string) =>
	invoke<void>('delete_downloaded_song', { videoId });
export const getOfflineMode = () => invoke<boolean>('get_offline_mode');
export const setOfflineMode = (enabled: boolean) => invoke<void>('set_offline_mode', { enabled });
export const onDownloadedSongsChanged = (cb: () => void): Promise<UnlistenFn> =>
	listen('downloaded-songs-changed', () => cb());

export interface PlaylistDownloadProgress {
	playlist_name: string;
	total_tracks: number;
	completed_tracks: number;
	current_track: string | null;
	status: string;
	error: string | null;
	destination_dir: string;
}

export const downloadPlaylist = (args: {
	items: SongItem[];
	playlistName?: string;
	customDir?: string;
	quality?: string;
}) => invoke<string>('download_playlist', {
	items: args.items,
	playlistName: args.playlistName || 'Playlist',
	customDir: args.customDir,
	quality: args.quality
});
/*
	items: SongItem[];
	playlistName?: string;
	customDir?: string;
}) => invoke<string>('download_playlist', {
	items: args.items,
	playlistName: args.playlistName || 'Playlist',
	customDir: args.customDir
});

*/

export const onPlaylistDownloadProgress = (
	cb: (p: PlaylistDownloadProgress) => void
): Promise<UnlistenFn> =>
	listen<PlaylistDownloadProgress>('download-playlist-progress', (e) => cb(e.payload));

export const showDownloadedFile = (path: string) =>
	invoke<void>('show_downloaded_file', { path });

export const onDownloadProgress = (cb: (p: DownloadProgress) => void): Promise<UnlistenFn> =>
	listen<DownloadProgress>('download-progress', (e) => cb(e.payload));

export interface AppleArtistArt {
	heroUrl: string;
	logoUrl: string | null;
	logoAspect: number;
	videoUrl: string | null;
	background: string | null;
	accent: string | null;
	keyColor: string | null;
}

export const getAppleArtistArt = (artistName: string, knownTitles: string[] = []) =>
	invoke<AppleArtistArt | null>('get_apple_artist_art', { artistName, knownTitles });

export interface CustomLyricProvider {
	id: string;
	name: string;
	url: string;
	format: 'lrclib' | 'ttml' | 'lrc' | 'json';
	enabled: boolean;
}

export const getCustomLyricProviders = () =>
	invoke<CustomLyricProvider[]>('get_custom_lyric_providers');

export const saveCustomLyricProviders = (providers: CustomLyricProvider[]) =>
	invoke<void>('save_custom_lyric_providers', { providers });

export interface LyricCandidate {
	id: string;
	source: string;
	/** Canonical provider metadata; null when the provider did not supply it. */
	title: string | null;
	artist: string | null;
	album: string | null;
	/** Track duration in seconds. */
	duration: number | null;
	synced: boolean;
	has_words: boolean;
	lyrics: Lyrics;
}

export const searchLyricsCandidates = (args: {
	title: string;
	artist: string;
	album?: string;
	duration?: number;
	videoId?: string;
}) => invoke<LyricCandidate[]>('search_lyrics_candidates', args);

export const applySelectedLyric = (args: { videoId: string; lyrics: Lyrics }) =>
	invoke<void>('apply_selected_lyric', args);

export const onLyricsUpdated = (cb: (event: LyricsUpdatedEvent) => void): Promise<UnlistenFn> =>
	listen<LyricsUpdatedEvent>('lyrics-updated', (e) => cb(e.payload));

export interface CacheStats {
	total_bytes: number;
	audio_cache_bytes: number;
	cipher_cache_bytes: number;
	covers_cache_bytes: number;
	limit_mb: number | null;
}

export const getCacheStats = () => invoke<CacheStats>('get_cache_stats');

export const setCacheLimit = (limitMb: number | null) =>
	invoke<void>('set_cache_limit', { limitMb });

export const clearCacheData = (which?: 'audio' | 'cipher' | 'covers' | 'all') =>
	invoke<void>('clear_cache_data', { which });

export interface UpdateDownloadProgress {
	downloaded_bytes: number;
	total_bytes: number | null;
	percent: number;
	status: string;
}

export const onUpdateDownloadProgress = (
	cb: (p: UpdateDownloadProgress) => void
): Promise<UnlistenFn> =>
	listen<UpdateDownloadProgress>('update-download-progress', (e) => cb(e.payload));

// --- Audio Output Devices -------------------------------------------------------------------
export interface AudioDevice {
	name: string;
	description: string;
}

export interface AudioDeviceInfo {
	devices: AudioDevice[];
	current: string;
}

export const getAudioDevices = () => invoke<AudioDeviceInfo>('get_audio_devices');
export const setAudioDevice = (device: string) => invoke<void>('set_audio_device', { device });
export const getDesktopEnvironment = () => invoke<string>('get_desktop_environment');

// --- PC Audio Music Recognition (Shazam / SongRec) ------------------------------------------
export interface RecognizedSong {
	found: boolean;
	title?: string | null;
	artist?: string | null;
	album?: string | null;
	cover?: string | null;
	query?: string | null;
}

export const recognizeSongSignature = (signatureUri: string, sampleMs?: number) =>
	invoke<RecognizedSong>('recognize_song_signature', { signatureUri, sampleMs });

export const capturePcAudio = (sampleMs?: number) =>
	invoke<number[]>('capture_pc_audio', { sampleMs });

// --- Community Streaming Addons -----------------------------------------------------------
export interface CommunityAddon {
	id: string;
	name: string;
	baseUrl: string;
	enabled: boolean;
}

export const getCommunityAddons = () =>
	invoke<CommunityAddon[]>('get_community_addons');
export const addCommunityAddon = (url: string) =>
	invoke<CommunityAddon>('add_community_addon', { url });
export const reverifyCommunityAddon = (id: string) =>
	invoke<CommunityAddon>('reverify_community_addon', { id });
export const removeCommunityAddon = (id: string) =>
	invoke<void>('remove_community_addon', { id });
export const toggleCommunityAddon = (id: string, enabled: boolean) =>
	invoke<void>('toggle_community_addon', { id, enabled });
export const setCommunityAddonsEnabled = (enabled: boolean) =>
	invoke<void>('set_community_addons_enabled', { enabled });
export const getCommunityAddonsEnabled = () =>
	invoke<boolean>('get_community_addons_enabled');

export const upgradePlaybackQuality = (targetTier: string) =>
	invoke<string>('upgrade_playback_quality', { targetTier });

// --- YouTube Comments ---------------------------------------------------------------------
export interface CommentItem {
	id: string;
	author: string;
	authorAvatar?: string;
	authorChannelId?: string;
	text: string;
	publishedTime?: string;
	likeCount?: string;
	replyCount: number;
	isPinned: boolean;
	isChannelOwner: boolean;
	isLiked: boolean;
	repliesToken?: string;
	likeAction?: string;
	unlikeAction?: string;
	replyAction?: string;
}

export interface CommentsPage {
	comments: CommentItem[];
	continuation?: string;
	totalCount?: string;
	sortTokenTop?: string;
	sortTokenNewest?: string;
	createParams?: string;
}

export interface CommentRepliesResult {
	replies: CommentItem[];
	continuation?: string;
}

export const getComments = (videoId: string, continuation?: string) =>
	invoke<CommentsPage>('get_comments', { videoId, continuation });

export const getCommentReplies = (continuation: string) =>
	invoke<CommentRepliesResult>('get_comment_replies', { continuation });

export const performCommentAction = (action: string) =>
	invoke<void>('perform_comment_action', { action });

export const createComment = (createParams: string, text: string) =>
	invoke<CommentItem | null>('create_comment', { createParams, text });

export const createCommentReply = (replyParams: string, text: string) =>
	invoke<CommentItem | null>('create_comment_reply', { replyParams, text });

// --- Listening Stats (Local & Last.fm) -----------------------------------------------------

export interface TopSongStat {
	song: SongItem;
	playCount: number;
}

export interface TopArtistStat {
	name: string;
	playCount: number;
}

export interface TopAlbumStat {
	name: string;
	artist: string;
	thumbnail?: string;
	playCount: number;
}

export interface RecentPlayItem {
	playedAt: number;
	song: SongItem;
}

export interface LocalStats {
	totalPlays: number;
	totalDurationSecs: number;
	uniqueTracks: number;
	uniqueArtists: number;
	topSongs: TopSongStat[];
	topArtists: TopArtistStat[];
	topAlbums: TopAlbumStat[];
	hourlyPlays: number[];
	recentPlays: RecentPlayItem[];
}

export interface LastfmStatItem {
	name: string;
	artist?: string;
	playCount: number;
	url?: string;
	image?: string;
}

export interface LastfmStats {
	username: string;
	profile?: LastfmProfile;
	topArtists: LastfmStatItem[];
	topTracks: LastfmStatItem[];
	topAlbums: LastfmStatItem[];
}

export const getLocalStats = (days?: number) =>
	invoke<LocalStats>('get_local_stats', { days });

export const getLastfmStats = (period?: string) =>
	invoke<LastfmStats | null>('lastfm_stats', { period });

export const fetchImageDataUrl = (url: string) =>
	invoke<string>('fetch_image_data_url', { url });


export interface AppLogsPayload {
	path: string;
	content: string;
}

export const getAppLogs = (maxLines = 400) =>
	invoke<AppLogsPayload>('get_app_logs', { maxLines });

// --- AI Karaoke (ONNX/MDX local vocal separation) ---
export const setKaraoke = (enabled: boolean) => invoke<void>('set_karaoke', { enabled });
export const VC_REDIST_URL = 'https://aka.ms/vc14/vc_redist.x64.exe';
export type KaraokeDevice = 'auto' | 'cpu' | 'gpu';
export type KaraokeModelId = 'light' | 'balanced' | 'best';

export interface ModelStatus {
	installed: boolean;
	downloading: boolean;
	sizeBytes: number;
	path?: string;
	model?: KaraokeModelId;
}
export type KaraokeUnavailableReason =
	| 'not_installed'
	| 'corrupt'
	| 'vc_runtime'
	| 'load_failed'
	| 'proxy'
	| 'stopped';
export type KaraokeErrorCode = 'incomplete_download' | 'failed';
export interface KaraokeEngineStatus {
	enabled: boolean;
	modelInstalled: boolean;
	cacheBytes: number;
	availability: 'ready' | 'needs-model' | 'unavailable';
	reason?: KaraokeUnavailableReason;
	processor?: 'gpu' | 'cpu';
	device: KaraokeDevice;
	gpuSupported: boolean;
	autoSupported: boolean;
	model?: KaraokeModelId;
}
export interface KaraokeStatusEvent {
	videoId: string;
	state: 'off' | 'needs-model' | 'preparing' | 'ready' | 'error' | 'too-long';
	progress?: number;
	code?: KaraokeErrorCode;
	message?: string;
	model?: KaraokeModelId;
}
export interface KaraokeQueueSlot {
	videoId: string;
	state: 'ready' | 'preparing' | 'queued' | 'error';
	progress?: number;
}
export interface KaraokeQueueEvent {
	slots: KaraokeQueueSlot[];
}
export type KaraokeModelErrorCode = 'network' | 'verify' | 'disk' | 'failed';
export type KaraokeModelEvent =
	| { model: KaraokeModelId; state: 'downloading'; downloaded: number; total: number }
	| { model: KaraokeModelId; state: 'ready' }
	| { model: KaraokeModelId; state: 'cancelled' }
	| { model: KaraokeModelId; state: 'error'; code: KaraokeModelErrorCode }
	| { model: KaraokeModelId; state: 'deleted' };

export const karaokeModelStatus = (model?: KaraokeModelId) =>
	invoke<ModelStatus>('karaoke_model_status', model ? { model } : {});
export const karaokeModelDownload = (model: KaraokeModelId) =>
	invoke<void>('karaoke_model_download', { model });
export const karaokeModelCancel = () => invoke<void>('karaoke_model_cancel');
export const karaokeModelDelete = (model: KaraokeModelId) =>
	invoke<void>('karaoke_model_delete', { model });
export const karaokeModelGet = () => invoke<KaraokeModelId>('karaoke_model_get');
export const karaokeModelSet = (model: KaraokeModelId) =>
	invoke<KaraokeModelId>('karaoke_model_set', { model });
export const karaokeDeviceGet = () => invoke<KaraokeDevice>('karaoke_device_get');
export const karaokeDeviceSet = (device: KaraokeDevice) =>
	invoke<KaraokeDevice>('karaoke_device_set', { device });
export const karaokeEngineStatus = () => invoke<KaraokeEngineStatus>('karaoke_engine_status');
export const karaokeClearCache = () => invoke<void>('karaoke_clear_cache');
export const karaokeCacheLimitMb = () => invoke<number>('karaoke_cache_limit_mb');
export const karaokeSetCacheLimitMb = (mb: number) =>
	invoke<number>('karaoke_set_cache_limit_mb', { mb });
export const karaokeUnloadModel = () => invoke<boolean>('karaoke_unload_model');

export interface AudioStreamDetails {
	codec: string | null;
	sampleRate: number | null;
	bitDepth: number | null;
	bitrateKbps: number | null;
	channels: number | null;
	qualityLabel: string | null;
	source: string | null;
	bitPerfect: boolean;
}

export const getAudioStreamInfo = () => invoke<AudioStreamDetails>('get_audio_stream_info');
export const karaokeRetryFailed = (): Promise<void> => invoke<void>('karaoke_retry_failed');

export const onKaraoke = (cb: (v: boolean) => void): Promise<UnlistenFn> =>
	listen<boolean>('karaoke', (e) => cb(e.payload));
export const onKaraokeStatus = (cb: (s: KaraokeStatusEvent) => void): Promise<UnlistenFn> =>
	listen<KaraokeStatusEvent>('karaoke-status', (e) => cb(e.payload));
export const onKaraokeQueue = (cb: (e: KaraokeQueueEvent) => void): Promise<UnlistenFn> =>
	listen<KaraokeQueueEvent>('karaoke-queue', (e) => cb(e.payload));
export const onKaraokeStreaming = (
	cb: (e: { videoId: string; on: boolean }) => void
): Promise<UnlistenFn> =>
	listen<{ videoId: string; on: boolean }>('karaoke-streaming', (e) => cb(e.payload));
export const onKaraokeModel = (cb: (m: KaraokeModelEvent) => void): Promise<UnlistenFn> =>
	listen<KaraokeModelEvent>('karaoke-model', (e) => cb(e.payload));

// --- Automatic Backups ---
export interface AutomaticBackupSchedule {
	enabled: boolean;
	folder: string;
	intervalHours: number;
}

export interface AutomaticBackupStatus {
	schedule: AutomaticBackupSchedule;
	lastSuccess: number | null;
	error: string | null;
	pausedForRestore: boolean;
	retainedBackups: number;
}

export const autoBackupStatus = () => invoke<AutomaticBackupStatus>('auto_backup_status');
export const setAutoBackup = (schedule: AutomaticBackupSchedule) =>
	invoke<void>('set_auto_backup', { schedule });
export const syncAutoBackupWebPrefs = (web: Record<string, string>, restored: boolean) =>
	invoke<void>('sync_auto_backup_web_prefs', { web, restored });

// --- Beat-Reactive Visualizer ---
export interface BeatFrame {
	bass: number;
	beat: number;
	energy: number;
}

export const setVisualizerActive = (active: boolean) =>
	invoke<void>('set_visualizer_active', { active });

export const onAudioBeat = (cb: (frame: BeatFrame) => void): Promise<UnlistenFn> =>
	listen<BeatFrame>('audio-beat', (e) => cb(e.payload));

// --- Fallback Direct Installer Download ---
export const downloadAndRunInstaller = (url: string, fileName: string) =>
	invoke<void>('download_and_run_installer', { url, fileName });




