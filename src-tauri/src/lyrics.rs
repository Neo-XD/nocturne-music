//! Lyrics fetching. Provider chain (plan `graceful-kindling`):
//!
//! 1. **Better Lyrics** (`api.betterlyrics.org` / `lyrics-api.boidu.dev`) → syllable-by-syllable
//!    and word-level timings in TTML/AAML/JSON/eLRC, giving high-precision karaoke sweeps.
//! 2. **LRCLIB** `/api/get` (exact match) → synced LRC lyrics. Free, no key, best coverage.
//! 3. **YouTube Music timed** — `next(videoId)` → lyrics browseId → mobile-client browse
//!    (`timedLyricsData`). The same real-time lyrics the YTM app shows.
//! 4. **QQ Music / Kugou** → synced LRC. Search hits matched on length (`best_by_duration`).
//! 5. Plain fallbacks: LRCLIB fuzzy search → LRCLIB plain (from step 2's response) → YT plain
//!    (WEB_REMIX browse) → the fuzzy search's plain text.
//!
//! Eligible hits are cached in SQLite (`lyrics_cache`); "no lyrics" verdicts last 24h.
//! A run where every provider merely *errored* (offline) caches nothing, so lyrics come back
//! when the network does. Everything is best-effort — a lyrics failure is never a user error.

use std::time::Duration;

use futures_util::{stream::FuturesUnordered, StreamExt};
use quick_xml::{
    events::{BytesStart, Event},
    name::{NamespaceResolver, ResolveResult},
    reader::NsReader,
};
use serde::{Deserialize, Serialize};
use tauri::Emitter;

use crate::state::AppState;

/// How long a cached "no lyrics found" verdict suppresses refetching.
const MISS_TTL_SECS: i64 = 24 * 3600;

/// Bump when a parser change makes previously serialized positive lyrics unsafe to reuse.
const LYRICS_CACHE_VERSION: u32 = 5;

const LRCLIB_ROOT: &str = "https://lrclib.net/api";
const UNISON_ENDPOINT: &str = "https://unison.betterlyrics.org/lyrics";
const UNISON_SOURCE: &str = "Unison";
const AMLL_ROOT: &str = "https://api.amll.dev";
const AMLL_SOURCE: &str = "AMLL TTML DB";
const AMLL_SEARCH_LIMIT: usize = 10;
const AMLL_CANDIDATE_LIMIT: usize = 3;
const KARAOKE_MUGEN_ROOT: &str = "https://kara.moe/api";
const KARAOKE_MUGEN_SOURCE: &str = "Karaoke Mugen / kara.moe";
const KARAOKE_MUGEN_SEARCH_LIMIT: usize = 10;
const KARAOKE_MUGEN_CANDIDATE_LIMIT: usize = 3;
const UNISON_SEARCH_LIMIT: usize = 10;
const UNISON_CANDIDATE_LIMIT: usize = 3;
const MANUAL_PROVIDER_CANDIDATE_LIMIT: usize = 3;

/// Every provider, in the order a fresh install asks them.
pub const PROVIDERS: [&str; 9] =
    ["limusic", "boidu", "lyricsplus", "lrclib", "youtube", "simpmusic", "netease", "qq", "kugou"];

pub fn provider_name(id: &str) -> &'static str {
    match id {
        "limusic" => "Limusic",
        "boidu" => "Boidu",
        "lyricsplus" => "LyricsPlus",
        "lrclib" => "LRCLIB",
        "youtube" => "YouTube Music",
        "simpmusic" => "SimpMusic",
        "netease" => "Netease Cloud Music",
        "qq" => "QQ Music",
        "kugou" => "Kugou",
        _ => "",
    }
}

pub fn provider_order(setting: Option<&str>) -> Vec<(&'static str, bool)> {
    let mut out: Vec<(&'static str, bool)> = Vec::new();
    for tok in setting.unwrap_or_default().split(',').map(str::trim) {
        let (id, on) = tok.strip_prefix('-').map_or((tok, true), |id| (id, false));
        if let Some(&p) = PROVIDERS.iter().find(|p| **p == id) {
            if !out.iter().any(|(q, _)| *q == p) {
                out.push((p, on));
            }
        }
    }
    for p in PROVIDERS {
        if !out.iter().any(|(q, _)| *q == p) {
            out.push((p, true));
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub on: bool,
}

pub fn providers(state: &AppState) -> Vec<ProviderInfo> {
    provider_order(state.db.get_setting("lyrics_providers").as_deref())
        .into_iter()
        .map(|(id, on)| ProviderInfo { id, name: provider_name(id), on })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricWord {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

/// One display line. `time_ms` present ⇔ the line is synced (a plain-lyrics response has none).
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct LyricLine {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_time_ms: Option<u64>,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<Vec<LyricWord>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub romanized: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub romanized_words: Option<Vec<LyricWord>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

impl LyricLine {
    pub fn simple(time_ms: Option<u64>, text: String) -> Self {
        Self {
            time_ms,
            end_time_ms: None,
            text,
            words: None,
            translation: None,
            romanized: None,
            romanized_words: None,
            agent: None,
        }
    }
}

/// What the UI gets (and what the private `lyrics_cache` envelope contains).
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Lyrics {
    /// Attribution shown in the panel footer ("LRCLIB", "Better Lyrics", "YouTube Music", …).
    pub source: String,
    pub synced: bool,
    #[serde(default)]
    pub instrumental: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    pub lines: Vec<LyricLine>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct ProviderWordQuality {
    valid_tokens: usize,
    timed_lines: usize,
    multi_token_lines: usize,
    non_empty_lines: usize,
    timed_text_chars: usize,
    lyric_text_chars: usize,
}

impl ProviderWordQuality {
    fn is_genuine(self) -> bool {
        if self.valid_tokens == 0 || self.lyric_text_chars == 0 {
            return false;
        }

        let covers_half_the_lines = self.timed_lines * 2 >= self.non_empty_lines;
        let covers_half_the_text = self.timed_text_chars * 2 >= self.lyric_text_chars;
        if self.valid_tokens >= 2
            && self.multi_token_lines > 0
            && (covers_half_the_lines || covers_half_the_text)
        {
            return true;
        }

        // One-line lyrics can legitimately contain only one usable interval (for example a
        // two-word eLRC whose final word has no closing boundary). Keep that narrow case only
        // when the lyric is short, the valid timed text covers at least half of it, and an
        // unclosed portion remains. Requiring partial coverage prevents a single whole-line
        // token from masquerading as word-by-word timing.
        self.non_empty_lines == 1
            && self.lyric_text_chars <= 32
            && covers_half_the_text
            && self.timed_text_chars < self.lyric_text_chars
    }
}

fn meaningful_chars(text: &str) -> usize {
    text.chars().filter(|character| !character.is_whitespace()).count()
}

fn provider_word_quality(lyrics: &Lyrics) -> ProviderWordQuality {
    let mut quality = ProviderWordQuality::default();

    for line in &lyrics.lines {
        let line_text_chars = meaningful_chars(&line.text);
        let all_word_chars = line
            .words
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|word| meaningful_chars(&word.text))
            .sum::<usize>();
        let lyric_chars = if line_text_chars > 0 { line_text_chars } else { all_word_chars };
        if lyric_chars > 0 {
            quality.non_empty_lines += 1;
            quality.lyric_text_chars += lyric_chars;
        }

        let mut line_valid_tokens = 0;
        for word in line.words.as_deref().unwrap_or_default() {
            let text_chars = meaningful_chars(&word.text);
            if text_chars > 0 && word.end_ms > word.start_ms {
                quality.valid_tokens += 1;
                quality.timed_text_chars += text_chars;
                line_valid_tokens += 1;
            }
        }
        if line_valid_tokens > 0 {
            quality.timed_lines += 1;
        }
        if line_valid_tokens >= 2 {
            quality.multi_token_lines += 1;
        }
    }

    quality
}

fn has_genuine_word_timings(lyrics: &Lyrics) -> bool {
    provider_word_quality(lyrics).is_genuine()
}

#[derive(Serialize, Deserialize)]
struct CachedLyrics {
    version: u32,
    lyrics: Lyrics,
}

fn serialize_cached_lyrics(lyrics: &Lyrics) -> Option<String> {
    serde_json::to_string(&CachedLyrics { version: LYRICS_CACHE_VERSION, lyrics: lyrics.clone() })
        .ok()
}

fn deserialize_cached_lyrics(json: &str) -> Option<Lyrics> {
    let cached: CachedLyrics = serde_json::from_str(json).ok()?;
    (cached.version == LYRICS_CACHE_VERSION).then(|| decode_cached(cached.lyrics))
}

/// Lyrics cached before TTML entities were decoded (#695) keep `&apos;` forever otherwise.
pub fn decode_cached(mut l: Lyrics) -> Lyrics {
    let fix = |t: &mut String| {
        if t.contains('&') {
            *t = decode_xml_entities(t);
        }
    };
    for line in &mut l.lines {
        fix(&mut line.text);
        if let Some(translation) = &mut line.translation {
            fix(translation);
        }
        for w in line.words.iter_mut().flatten() {
            fix(&mut w.text);
        }
    }
    l
}

/// `&apos;` and friends back into text (#695): Apple's TTML escapes every apostrophe. The five
/// XML names plus numeric references; anything else stays as written.
pub fn decode_xml_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let decoded = rest.bytes().take(11).position(|b| b == b';').and_then(|end| {
            let c = match &rest[1..end] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                n => {
                    let n = n.strip_prefix('#')?;
                    let code = match n.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => n.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, end))
        });
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Keep Unison and Karaoke Mugen results out of persistent positive lyrics caching. Kara.moe's
/// metadata and synchronization licenses do not clearly cover stored third-party full lyrics.
/// Negative cache entries remain governed by the normal whole-chain policy.
fn positive_lyrics_cache_allowed(lyrics: &Lyrics) -> bool {
    lyrics.source != UNISON_SOURCE && lyrics.source != KARAOKE_MUGEN_SOURCE
}

pub struct LyricsRequest {
    pub video_id: String,
    pub title: String,
    pub artists: String,
    pub album: Option<String>,
    /// Track length in seconds (mpv's), tightens LRCLIB matching. `None`/0 when unknown yet.
    pub duration: Option<f64>,
}

/// `NOCTURNE_LYRICS_ONLY` / `LIMUSIC_LYRICS_ONLY=<betterlyrics|qq|kugou>` pins the chain to that one provider and bypasses
/// the cache both ways.
///
/// Unset (the default) leaves the chain exactly as it ships. Testing aid, not a user setting.
fn forced_provider() -> Option<String> {
    std::env::var("NOCTURNE_LYRICS_ONLY")
        .or_else(|_| std::env::var("LIMUSIC_LYRICS_ONLY"))
        .ok()
        .filter(|s| !s.is_empty())
}

pub const DEFAULT_PROVIDERS: [&str; 11] = [
    "limusic",
    "betterlyrics",
    "amll",
    "karaokemugen",
    "youlyplus",
    "unison",
    "paxsenix",
    "lrclib",
    "ytm",
    "qq",
    "kugou",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomLyricProvider {
    pub id: String,
    pub name: String,
    pub url: String,
    pub format: String, // "lrclib", "ttml", "lrc", "json"
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

pub fn get_custom_providers(db: &crate::db::Db) -> Vec<CustomLyricProvider> {
    db.get_setting("custom_lyric_providers")
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_custom_providers(db: &crate::db::Db, list: &[CustomLyricProvider]) {
    if let Ok(json) = serde_json::to_string(list) {
        let _ = db.set_setting("custom_lyric_providers", &json);
    }
}

pub fn resolve_providers(db: &crate::db::Db) -> Vec<String> {
    if let Some(s) =
        db.get_setting("lyrics_providers").or_else(|| db.get_setting("lyrics_priority"))
    {
        let raw: Vec<String> = if s.trim().starts_with('[') {
            serde_json::from_str(&s).unwrap_or_default()
        } else {
            s.split(',').map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()).collect()
        };
        let limusic_disabled = raw.iter().any(|p| p == "-limusic");
        let mut list: Vec<String> = raw.into_iter().filter(|p| !p.starts_with('-')).collect();
        if !list.is_empty() {
            if !limusic_disabled && !list.iter().any(|p| p == "limusic") {
                list.insert(0, "limusic".to_string());
            }
            return list;
        }
    }
    DEFAULT_PROVIDERS.iter().map(|s| s.to_string()).collect()
}

/// Cache-through entry point for the `get_lyrics` command.
pub async fn get_lyrics(state: &AppState, req: LyricsRequest) -> Option<Lyrics> {
    let now = now_secs();
    let video_id = req.video_id.clone();
    let forced = forced_provider();
    if forced.is_none() {
        if let Some(cached) = state.db.get_lyrics(&video_id, now, MISS_TTL_SECS) {
            match cached {
                None => return None,
                Some(json) => {
                    if let Some(lyrics) = deserialize_cached_lyrics(&json) {
                        return Some(lyrics);
                    }
                }
            }
        }
    }
    let (lyrics, cacheable) = fetch(state, req).await;
    if cacheable && forced.is_none() {
        match lyrics.as_ref() {
            Some(lyrics) if positive_lyrics_cache_allowed(lyrics) => {
                if let Some(json) = serialize_cached_lyrics(lyrics) {
                    state.db.put_lyrics(&video_id, Some(&json), now);
                }
            }
            Some(_) => {}
            None => state.db.put_lyrics(&video_id, None, now),
        }
    }
    lyrics
}

fn whole_chain_miss_cacheable(
    definitive: bool,
    amll_error: bool,
    karaoke_mugen_error: bool,
) -> bool {
    definitive && !amll_error && !karaoke_mugen_error
}

/// Run the provider chain in user-configured priority order.
async fn fetch(state: &AppState, mut req: LyricsRequest) -> (Option<Lyrics>, bool) {
    let mut definitive = false;

    // 0. `next()` up front: it carries the lyrics browseId AND — via its seed item — the exact
    //    length of the cut this videoId plays.
    let next = if crate::local::is_local_song(&req.video_id) {
        None
    } else {
        match state
            .it
            .next(state.clients.get(innertube::METADATA_CLIENT).unwrap(), Some(&req.video_id), None)
            .await
        {
            Ok(n) => Some(n),
            Err(e) => {
                tracing::debug!(error = %e, "lyrics: next() failed");
                None
            }
        }
    };
    let browse_id = next.as_ref().and_then(|n| n.lyrics_browse_id.clone());
    if req.duration.is_none() {
        req.duration = next.as_ref().and_then(|n| {
            let item = n.items.iter().find(|i| i.video_id == req.video_id)?;
            duration_str_secs(item.duration.as_deref()?)
        });
    }
    let req = &req;

    // Pinned to one provider: run it alone and report whatever it says, hit or miss.
    if let Some(only) = forced_provider() {
        let hit = match only.as_str() {
            "limusic" => limusic_get(req).await,
            "betterlyrics" | "boidu" => betterlyrics_get(req).await,
            "youlyplus" | "lyricsplus" => youlyplus_get(req).await,
            "unison" => unison_get(req).await,
            "amll" => {
                return match amll_get(req).await {
                    Ok(hit) => (hit, false),
                    Err(error) => {
                        tracing::warn!(%error, "pinned: AMLL failed");
                        (None, false)
                    }
                }
            }
            "karaokemugen" => {
                return match karaoke_mugen_get(req).await {
                    Ok(hit) => (hit, false),
                    Err(error) => {
                        tracing::warn!(%error, "pinned: Karaoke Mugen failed");
                        (None, false)
                    }
                }
            }
            "paxsenix" => paxsenix_get(req).await,
            "qq" => qqmusic_get(req).await,
            "kugou" => kugou_get(req).await,
            other => {
                tracing::warn!(provider = other, "NOCTURNE_LYRICS_ONLY: unknown provider");
                Ok(None)
            }
        };
        match &hit {
            Ok(Some(l)) => tracing::info!(provider = only, lines = l.lines.len(), "pinned: hit"),
            Ok(None) => tracing::info!(provider = only, "pinned: no lyrics"),
            Err(e) => tracing::warn!(provider = only, error = %e, "pinned: failed"),
        }
        return (hit.ok().flatten(), false);
    }

    let providers = resolve_providers(&state.db);
    let mut lr: Option<Result<Option<LrclibTrack>, reqwest::Error>> = None;

    fn is_line_synced(l: &Lyrics) -> bool {
        l.synced || l.instrumental || l.lines.iter().any(|line| line.time_ms.is_some())
    }

    // Cache of already-fetched candidate responses so no provider is hit twice.
    let mut fetched_limusic: Option<Option<Lyrics>> = None;
    let mut fetched_betterlyrics: Option<Option<Lyrics>> = None;
    let mut fetched_youlyplus: Option<Option<Lyrics>> = None;
    let mut fetched_unison: Option<Option<Lyrics>> = None;
    let mut fetched_amll: Option<Option<Lyrics>> = None;
    let mut amll_error = false;
    let mut fetched_karaoke_mugen: Option<Option<Lyrics>> = None;
    let mut karaoke_mugen_error = false;
    let mut fetched_paxsenix: Option<Option<Lyrics>> = None;
    let mut fetched_customs: std::collections::HashMap<String, Option<Lyrics>> =
        std::collections::HashMap::new();

    // =========================================================================
    // Phase 1: Try ALL word-by-word sources first (in provider priority order)
    // =========================================================================
    for provider in &providers {
        match provider.as_str() {
            "limusic" => {
                if fetched_limusic.is_none() {
                    let hit = limusic_get(req).await;
                    if hit.is_ok() {
                        definitive = true;
                    }
                    fetched_limusic = Some(hit.ok().flatten());
                }
                if let Some(Some(l)) = &fetched_limusic {
                    if has_genuine_word_timings(l) {
                        return (Some(l.clone()), true);
                    }
                }
            }
            "betterlyrics" | "boidu" => {
                if state.db.get_setting("lyrics_boidu").as_deref() != Some("false")
                    && state.db.get_setting("lyrics_betterlyrics").as_deref() != Some("false")
                {
                    if fetched_betterlyrics.is_none() {
                        fetched_betterlyrics = Some(betterlyrics_get(req).await.ok().flatten());
                    }
                    if let Some(Some(l)) = &fetched_betterlyrics {
                        if has_genuine_word_timings(l) {
                            return (Some(l.clone()), req.duration.is_some());
                        }
                    }
                }
            }
            "youlyplus" | "lyricsplus" => {
                if fetched_youlyplus.is_none() {
                    fetched_youlyplus = Some(youlyplus_get(req).await.ok().flatten());
                }
                if let Some(Some(l)) = &fetched_youlyplus {
                    if has_genuine_word_timings(l) {
                        return (Some(l.clone()), req.duration.is_some());
                    }
                }
            }
            "unison" => {
                if fetched_unison.is_none() {
                    let hit = unison_get(req).await;
                    if hit.is_ok() {
                        definitive = true;
                    }
                    fetched_unison = Some(hit.ok().flatten());
                }
                if let Some(Some(l)) = &fetched_unison {
                    if has_genuine_word_timings(l) {
                        return (Some(l.clone()), false);
                    }
                }
            }
            "amll" => {
                if fetched_amll.is_none() {
                    match amll_get(req).await {
                        Ok(hit) => {
                            if amll_search_params(req, true).is_some() {
                                definitive = true;
                            }
                            fetched_amll = Some(hit);
                        }
                        Err(error) => {
                            tracing::warn!(%error, "lyrics: AMLL failed");
                            amll_error = true;
                            fetched_amll = Some(None);
                        }
                    }
                }
                if let Some(Some(lyrics)) = &fetched_amll {
                    if has_genuine_word_timings(lyrics) {
                        return (Some(lyrics.clone()), true);
                    }
                }
            }
            "karaokemugen" => {
                if fetched_karaoke_mugen.is_none() {
                    match karaoke_mugen_get(req).await {
                        Ok(hit) => {
                            if karaoke_mugen_search_filter(req, true).is_some() {
                                definitive = true;
                            }
                            fetched_karaoke_mugen = Some(hit);
                        }
                        Err(error) => {
                            tracing::warn!(%error, "lyrics: Karaoke Mugen failed");
                            karaoke_mugen_error = true;
                            fetched_karaoke_mugen = Some(None);
                        }
                    }
                }
                if let Some(Some(lyrics)) = &fetched_karaoke_mugen {
                    if has_genuine_word_timings(lyrics) {
                        return (Some(lyrics.clone()), false);
                    }
                }
            }
            "paxsenix" => {
                if fetched_paxsenix.is_none() {
                    fetched_paxsenix = Some(paxsenix_get(req).await.ok().flatten());
                }
                if let Some(Some(l)) = &fetched_paxsenix {
                    if has_genuine_word_timings(l) {
                        return (Some(l.clone()), req.duration.is_some());
                    }
                }
            }
            other => {
                let customs = get_custom_providers(&state.db);
                if let Some(c) =
                    customs.iter().find(|c| c.id == other || c.name.to_lowercase() == other)
                {
                    if c.enabled {
                        let hit = if let Some(cached) = fetched_customs.get(&c.id) {
                            cached.clone()
                        } else {
                            let res = custom_provider_get(c, req).await.ok().flatten();
                            fetched_customs.insert(c.id.clone(), res.clone());
                            res
                        };
                        if let Some(l) = hit {
                            if has_genuine_word_timings(&l) {
                                return (Some(l), req.duration.is_some());
                            }
                        }
                    }
                }
            }
        }
    }

    // Check any remaining custom providers for word timings
    let customs = get_custom_providers(&state.db);
    for c in &customs {
        if c.enabled
            && !providers.iter().any(|p| p == &c.id || p.to_lowercase() == c.name.to_lowercase())
        {
            let hit = if let Some(cached) = fetched_customs.get(&c.id) {
                cached.clone()
            } else {
                let res = custom_provider_get(c, req).await.ok().flatten();
                fetched_customs.insert(c.id.clone(), res.clone());
                res
            };
            if let Some(l) = hit {
                if has_genuine_word_timings(&l) {
                    return (Some(l), req.duration.is_some());
                }
            }
        }
    }

    // =========================================================================
    // Phase 2: If no word timings found, try ALL line-by-line synced sources
    // =========================================================================
    for provider in &providers {
        match provider.as_str() {
            "limusic" => {
                if fetched_limusic.is_none() {
                    let hit = limusic_get(req).await;
                    if hit.is_ok() {
                        definitive = true;
                    }
                    fetched_limusic = Some(hit.ok().flatten());
                }
                if let Some(Some(l)) = &fetched_limusic {
                    if is_line_synced(l) {
                        return (Some(l.clone()), true);
                    }
                }
            }
            "betterlyrics" | "boidu" => {
                if state.db.get_setting("lyrics_boidu").as_deref() != Some("false")
                    && state.db.get_setting("lyrics_betterlyrics").as_deref() != Some("false")
                {
                    if fetched_betterlyrics.is_none() {
                        fetched_betterlyrics = Some(betterlyrics_get(req).await.ok().flatten());
                    }
                    if let Some(Some(l)) = &fetched_betterlyrics {
                        if is_line_synced(l) {
                            return (Some(l.clone()), req.duration.is_some());
                        }
                    }
                }
            }
            "youlyplus" | "lyricsplus" => {
                if fetched_youlyplus.is_none() {
                    fetched_youlyplus = Some(youlyplus_get(req).await.ok().flatten());
                }
                if let Some(Some(l)) = &fetched_youlyplus {
                    if is_line_synced(l) {
                        return (Some(l.clone()), req.duration.is_some());
                    }
                }
            }
            "unison" => {
                if fetched_unison.is_none() {
                    let hit = unison_get(req).await;
                    if hit.is_ok() {
                        definitive = true;
                    }
                    fetched_unison = Some(hit.ok().flatten());
                }
                if let Some(Some(l)) = &fetched_unison {
                    if is_line_synced(l) {
                        return (Some(l.clone()), false);
                    }
                }
            }
            "amll" => {
                if let Some(Some(lyrics)) = &fetched_amll {
                    if is_line_synced(lyrics) {
                        return (Some(lyrics.clone()), true);
                    }
                }
            }
            "karaokemugen" => {
                if let Some(Some(lyrics)) = &fetched_karaoke_mugen {
                    if is_line_synced(lyrics) {
                        return (Some(lyrics.clone()), false);
                    }
                }
            }
            "paxsenix" => {
                if fetched_paxsenix.is_none() {
                    fetched_paxsenix = Some(paxsenix_get(req).await.ok().flatten());
                }
                if let Some(Some(l)) = &fetched_paxsenix {
                    if is_line_synced(l) {
                        return (Some(l.clone()), req.duration.is_some());
                    }
                }
            }
            "lrclib" => {
                let res = lrclib_get(req).await;
                if let Ok(hit) = &res {
                    definitive = true;
                    if let Some(l) = hit.as_ref().and_then(lrclib_to_lyrics) {
                        if l.synced || l.instrumental {
                            return (Some(l), req.duration.is_some());
                        }
                    }
                }
                lr = Some(res);
            }
            "ytm" | "youtube" | "youtubemusic" => {
                if next.is_some() {
                    definitive = true;
                }
                if let (Some(bid), Some(client)) =
                    (&browse_id, state.clients.get(innertube::LYRICS_TIMED_CLIENT))
                {
                    match state.it.lyrics_timed(client, bid).await {
                        Ok(lines) if !lines.is_empty() => {
                            return (
                                Some(Lyrics {
                                    source: "YouTube Music".into(),
                                    synced: true,
                                    instrumental: false,
                                    lines: lines
                                        .into_iter()
                                        .map(|l| LyricLine::simple(Some(l.time_ms), l.text))
                                        .collect(),
                                    ..Default::default()
                                }),
                                true,
                            );
                        }
                        Ok(_) => {}
                        Err(e) => tracing::debug!(error = %e, "lyrics: timed browse failed"),
                    }
                }
            }
            "qq" | "qqmusic" => {
                if let Ok(Some(l)) = qqmusic_get(req).await {
                    if is_line_synced(&l) {
                        return (Some(l), req.duration.is_some());
                    }
                }
            }
            "kugou" => {
                if let Ok(Some(l)) = kugou_get(req).await {
                    if is_line_synced(&l) {
                        return (Some(l), req.duration.is_some());
                    }
                }
            }
            other => {
                let customs = get_custom_providers(&state.db);
                if let Some(c) =
                    customs.iter().find(|c| c.id == other || c.name.to_lowercase() == other)
                {
                    if c.enabled {
                        let hit = if let Some(cached) = fetched_customs.get(&c.id) {
                            cached.clone()
                        } else {
                            let res = custom_provider_get(c, req).await.ok().flatten();
                            fetched_customs.insert(c.id.clone(), res.clone());
                            res
                        };
                        if let Some(l) = hit {
                            if is_line_synced(&l) {
                                return (Some(l), req.duration.is_some());
                            }
                        }
                    }
                }
            }
        }
    }

    // Check remaining custom providers for line sync
    for c in &customs {
        if c.enabled
            && !providers.iter().any(|p| p == &c.id || p.to_lowercase() == c.name.to_lowercase())
        {
            let hit = if let Some(cached) = fetched_customs.get(&c.id) {
                cached.clone()
            } else {
                let res = custom_provider_get(c, req).await.ok().flatten();
                fetched_customs.insert(c.id.clone(), res.clone());
                res
            };
            if let Some(l) = hit {
                if is_line_synced(&l) {
                    return (Some(l), req.duration.is_some());
                }
            }
        }
    }

    // Fuzzy search for synced lyrics on LRCLIB
    let allows_lrclib = providers.iter().any(|p| p == "lrclib");
    let allows_ytm = providers.iter().any(|p| p == "ytm" || p == "youtube" || p == "youtubemusic");

    let mut searched: Option<Result<Option<LrclibTrack>, reqwest::Error>> = None;
    if allows_lrclib {
        let s = lrclib_search(req).await;
        if let Ok(hit) = &s {
            definitive = true;
            if let Some(l) = hit.as_ref().and_then(lrclib_to_lyrics).filter(|l| l.synced) {
                return (Some(l), req.duration.is_some());
            }
        }
        searched = Some(s);
    }

    // =========================================================================
    // Phase 3: If no synced lyrics anywhere, try ALL unsynced (plain) sources
    // =========================================================================
    // 1. Any unsynced hit from earlier fetched word/line providers in priority order
    for provider in &providers {
        match provider.as_str() {
            "limusic" => {
                if let Some(Some(l)) = fetched_limusic.take() {
                    return (Some(l), true);
                }
            }
            "betterlyrics" | "boidu" => {
                if let Some(Some(l)) = fetched_betterlyrics.take() {
                    return (Some(l), req.duration.is_some());
                }
            }
            "youlyplus" | "lyricsplus" => {
                if let Some(Some(l)) = fetched_youlyplus.take() {
                    return (Some(l), req.duration.is_some());
                }
            }
            "unison" => {
                if let Some(Some(l)) = fetched_unison.take() {
                    return (Some(l), false);
                }
            }
            "amll" => {
                if let Some(Some(lyrics)) = fetched_amll.take() {
                    return (Some(lyrics), true);
                }
            }
            "karaokemugen" => {
                if let Some(Some(lyrics)) = fetched_karaoke_mugen.take() {
                    return (Some(lyrics), false);
                }
            }
            "paxsenix" => {
                if let Some(Some(l)) = fetched_paxsenix.take() {
                    return (Some(l), req.duration.is_some());
                }
            }
            "lrclib" => {
                if let Some(Ok(Some(hit))) = &lr {
                    if let Some(l) = plain_from_text(hit.plain_lyrics.as_deref(), "LRCLIB") {
                        return (Some(l), req.duration.is_some());
                    }
                }
            }
            "ytm" | "youtube" | "youtubemusic" => {
                if let Some(bid) = &browse_id {
                    if let Some(client) = state.clients.get(innertube::METADATA_CLIENT) {
                        match state.it.lyrics_plain(client, bid).await {
                            Ok(Some(p)) => {
                                let source = p.footer.unwrap_or_else(|| "YouTube Music".into());
                                if let Some(l) = plain_from_text(Some(&p.text), &source) {
                                    return (Some(l), true);
                                }
                            }
                            Ok(None) => {}
                            Err(e) => tracing::debug!(error = %e, "lyrics: plain browse failed"),
                        }
                    }
                }
            }
            other => {
                if let Some(Some(l)) = fetched_customs.remove(other) {
                    return (Some(l), req.duration.is_some());
                }
            }
        }
    }

    // Plain from LRCLIB exact match (if not returned yet)
    if allows_lrclib {
        if let Some(Ok(Some(hit))) = &lr {
            if let Some(l) = plain_from_text(hit.plain_lyrics.as_deref(), "LRCLIB") {
                return (Some(l), req.duration.is_some());
            }
        }
    }

    // Plain from YouTube Music (WEB_REMIX) (if not returned yet)
    if allows_ytm {
        if let Some(bid) = &browse_id {
            if let Some(client) = state.clients.get(innertube::METADATA_CLIENT) {
                match state.it.lyrics_plain(client, bid).await {
                    Ok(Some(p)) => {
                        let source = p.footer.unwrap_or_else(|| "YouTube Music".into());
                        if let Some(l) = plain_from_text(Some(&p.text), &source) {
                            return (Some(l), true);
                        }
                    }
                    Ok(None) => {}
                    Err(e) => tracing::debug!(error = %e, "lyrics: plain browse failed"),
                }
            }
        }
    }

    // Plain from LRCLIB fuzzy search
    if allows_lrclib {
        if let Some(Ok(Some(hit))) = &searched {
            if let Some(l) = lrclib_to_lyrics(hit) {
                return (Some(l), req.duration.is_some());
            }
        }
    }

    (None, whole_chain_miss_cacheable(definitive, amll_error, karaoke_mugen_error))
}

// --- LRCLIB (https://lrclib.net/docs) -------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrclibTrack {
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    track_name: Option<String>,
    #[serde(default)]
    artist_name: Option<String>,
    #[serde(default)]
    album_name: Option<String>,
    #[serde(default)]
    instrumental: bool,
    #[serde(default)]
    plain_lyrics: Option<String>,
    #[serde(default)]
    synced_lyrics: Option<String>,
    #[serde(default)]
    duration: Option<f64>,
}

/// LRCLIB asks integrations to identify themselves via User-Agent.
const LIMUSIC_URL: &str = "https://lyrics.limusic.app";

pub(crate) fn limusic_root() -> String {
    std::env::var("LIMUSIC_LYRICS_URL").unwrap_or_else(|_| LIMUSIC_URL.into())
}

#[allow(dead_code)]
#[derive(Debug, Default, Deserialize)]
pub(crate) struct LimusicAnswer {
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub revision: Option<i64>,
    #[serde(default)]
    pub authors: Vec<String>,
    pub lines: Vec<LyricLine>,
    #[serde(default)]
    pub video_id: String,
    #[serde(default)]
    pub singers: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub instrumental: bool,
}

pub(crate) fn limusic_to_lyrics(a: LimusicAnswer) -> Option<Lyrics> {
    // Only use Limusic for community-synced lyrics; other providers are queried directly.
    if !a.origin.eq_ignore_ascii_case("community") {
        return None;
    }
    let authors: Vec<String> =
        a.authors.into_iter().filter(|h| !h.trim().is_empty()).take(5).collect();
    if a.instrumental {
        return Some(Lyrics {
            source: "Limusic".into(),
            synced: false,
            instrumental: true,
            authors,
            via: None,
            lines: Vec::new(),
        });
    }
    from_parsed("Limusic", a.lines).map(|l| Lyrics { authors, via: None, ..l })
}

pub(crate) fn filed_id(_state: &AppState, video_id: &str) -> String {
    video_id.to_owned()
}

async fn limusic_get(req: &LyricsRequest) -> Result<Option<Lyrics>, reqwest::Error> {
    let vid = req.video_id.trim();
    if vid.is_empty() || vid.starts_with("LOCAL:") {
        return Ok(None);
    }
    let url = format!("{}/v1/lyrics/{}", limusic_root(), vid);
    let mut query: Vec<(&str, String)> = Vec::new();
    if !req.title.trim().is_empty() && !req.artists.trim().is_empty() {
        if let Some(d) = req.duration {
            query.push(("title", req.title.trim().to_string()));
            query.push(("artist", req.artists.trim().to_string()));
            query.push(("duration", format!("{}", d.round() as u64)));
        }
    }
    let mut rb = crate::http::client()
        .get(&url)
        .header("User-Agent", LRCLIB_UA)
        .timeout(Duration::from_secs(5));
    if !query.is_empty() {
        rb = rb.query(&query);
    }
    let resp = rb.send().await?;
    if resp.status().as_u16() == 404 {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Ok(None);
    }
    let answer: LimusicAnswer = match resp.json().await {
        Ok(a) => a,
        Err(_) => return Ok(None),
    };
    Ok(limusic_to_lyrics(answer))
}

#[derive(Debug, Clone, Serialize)]
pub struct EditorStart {
    pub lyrics: Option<Lyrics>,
    pub base_revision: Option<i64>,
}

pub async fn editor_start(state: &AppState, req: LyricsRequest) -> EditorStart {
    let base_revision = crate::limusic::live_revision(&req.video_id).await.ok().flatten();
    let live = crate::limusic::live_lyrics(&req.video_id).await;
    let lyrics = match live {
        Some(l) => Some(l),
        None => get_lyrics(state, req).await,
    };
    EditorStart { lyrics, base_revision }
}

pub async fn editor_source(
    state: &AppState,
    req: LyricsRequest,
    provider: &str,
) -> Result<Option<Lyrics>, String> {
    let p = provider.trim().to_ascii_lowercase();
    let hit = match p.as_str() {
        "limusic" => limusic_get(&req).await.map_err(|e| e.to_string())?,
        "betterlyrics" | "boidu" => betterlyrics_get(&req).await.map_err(|e| e.to_string())?,
        "youlyplus" | "lyricsplus" => youlyplus_get(&req).await.map_err(|e| e.to_string())?,
        "unison" => unison_get(&req).await.map_err(|e| e.to_string())?,
        "amll" => amll_get(&req).await.map_err(|e| e.to_string())?,
        "karaokemugen" => karaoke_mugen_get(&req).await.map_err(|e| e.to_string())?,
        "paxsenix" => paxsenix_get(&req).await.map_err(|e| e.to_string())?,
        "lrclib" => {
            lrclib_get(&req).await.map_err(|e| e.to_string())?.as_ref().and_then(lrclib_to_lyrics)
        }
        "qq" => qqmusic_get(&req).await.map_err(|e| e.to_string())?,
        "kugou" => kugou_get(&req).await.map_err(|e| e.to_string())?,
        "ytm" | "youtube" => youtube_music_manual_lyrics(state, &req.video_id).await,
        _ => None,
    };
    Ok(hit)
}

pub fn parse_file(text: &str) -> Result<Vec<LyricLine>, String> {
    if text.len() > 1024 * 1024 {
        return Err("too_large".into());
    }
    Ok(parse_lrc_or_ttml(text))
}

pub fn to_elrc(lines: &[LyricLine]) -> String {
    let fmt = |ms: u64| {
        let mins = ms / 60_000;
        let secs = (ms % 60_000) / 1000;
        let cs = (ms % 1000) / 10;
        format!("{mins:02}:{secs:02}.{cs:02}")
    };
    lines
        .iter()
        .map(|l| match l.time_ms {
            Some(t) => match &l.words {
                Some(ws) if !ws.is_empty() => {
                    let body: String =
                        ws.iter().map(|w| format!("<{}>{}", fmt(w.start_ms), w.text)).collect();
                    format!("[{}]{}", fmt(t), body)
                }
                _ => format!("[{}]{}", fmt(t), l.text),
            },
            None => l.text.clone(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) const LRCLIB_UA: &str =
    concat!("Nocturne v", env!("CARGO_PKG_VERSION"), " (https://github.com/Neo-XD/nocturne-music)");

/// A GET to LRCLIB, carrying the two things this API wants from us: who we are, and a bound on how
/// long we will wait. Both used to be baked into a client of our own.
fn get(url: String) -> reqwest::RequestBuilder {
    crate::http::client().get(url).header("User-Agent", LRCLIB_UA).timeout(Duration::from_secs(15))
}

/// `/api/get`: exact signature match. `Ok(None)` = definitive "not in LRCLIB" (404);
/// `Err` = transport trouble (don't cache a negative off it).
async fn lrclib_get(req: &LyricsRequest) -> Result<Option<LrclibTrack>, reqwest::Error> {
    let mut q: Vec<(&str, String)> =
        vec![("track_name", req.title.clone()), ("artist_name", req.artists.clone())];
    if let Some(album) = &req.album {
        q.push(("album_name", album.clone()));
    }
    if let Some(d) = req.duration.filter(|d| *d > 0.0) {
        q.push(("duration", format!("{}", d.round() as i64)));
    }
    let resp = get(format!("{LRCLIB_ROOT}/get")).query(&q).send().await?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    Ok(Some(resp.error_for_status()?.json().await?))
}

/// `/api/search`: fuzzy fallback. Prefers a synced candidate whose duration is within ±5s of
/// ours (when known); returns the best or `Ok(None)`.
async fn lrclib_search(req: &LyricsRequest) -> Result<Option<LrclibTrack>, reqwest::Error> {
    let q = [("track_name", req.title.as_str()), ("artist_name", req.artists.as_str())];
    let list: Vec<LrclibTrack> = get(format!("{LRCLIB_ROOT}/search"))
        .query(&q)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let ours = req.duration.filter(|d| *d > 0.0);
    // Distance from our track's length; unknown-length candidates rank last but aren't excluded.
    let dist = |t: &LrclibTrack| match (ours, t.duration) {
        (Some(a), Some(b)) => (a - b).abs(),
        _ => f64::INFINITY,
    };
    let close = |t: &LrclibTrack| ours.is_none() || dist(t) <= 5.0;
    let synced = |t: &LrclibTrack| t.synced_lyrics.as_deref().is_some_and(|s| !s.trim().is_empty());
    // Prefer the synced candidate whose duration is CLOSEST to ours — LRCLIB carries multiple
    // cuts of popular tracks, and a 4s-different cut plays lyrics 4s off the audio.
    let mut best_synced: Option<(f64, LrclibTrack)> = None;
    let mut best_plain: Option<LrclibTrack> = None;
    for t in list {
        if !close(&t) {
            continue;
        }
        if synced(&t) {
            let d = dist(&t);
            if best_synced.as_ref().map_or(true, |(bd, _)| d < *bd) {
                best_synced = Some((d, t));
            }
        } else if best_plain.is_none() {
            best_plain = Some(t);
        }
    }
    Ok(best_synced.map(|(_, t)| t).or(best_plain))
}

/// Manual discovery keeps LRCLIB's full canonical search rows instead of collapsing them to the
/// single automatic fallback. The API accepts structured title/artist search, while artist-only
/// discovery must use its broad `q` parameter.
async fn lrclib_manual_search(req: &LyricsRequest) -> Result<Vec<LrclibTrack>, reqwest::Error> {
    let title = req.title.trim();
    let artist = req.artists.trim();
    let mut query = Vec::new();
    if !title.is_empty() {
        query.push(("track_name", title.to_owned()));
        if !artist.is_empty() {
            query.push(("artist_name", artist.to_owned()));
        }
    } else if !artist.is_empty() {
        query.push(("q", artist.to_owned()));
    } else {
        return Ok(Vec::new());
    }
    get(format!("{LRCLIB_ROOT}/search"))
        .query(&query)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await
}

/// Best `Lyrics` an LRCLIB track yields: instrumental > synced > plain > nothing.
fn lrclib_to_lyrics(t: &LrclibTrack) -> Option<Lyrics> {
    if t.instrumental {
        return Some(Lyrics {
            source: "LRCLIB".into(),
            synced: false,
            instrumental: true,
            lines: Vec::new(),
            ..Default::default()
        });
    }
    if let Some(lrc) = t.synced_lyrics.as_deref().filter(|s| !s.trim().is_empty()) {
        let lines = parse_lrc(lrc);
        if !lines.is_empty() {
            return Some(Lyrics {
                source: "LRCLIB".into(),
                synced: true,
                instrumental: false,
                lines,
                ..Default::default()
            });
        }
    }
    plain_from_text(t.plain_lyrics.as_deref(), "LRCLIB")
}

/// Plain text → un-timed lines (blank lines kept as stanza breaks).
fn plain_from_text(text: Option<&str>, source: &str) -> Option<Lyrics> {
    let text = text?.trim();
    if text.is_empty() {
        return None;
    }
    Some(Lyrics {
        source: source.to_owned(),
        synced: false,
        instrumental: false,
        lines: text.lines().map(|l| LyricLine::simple(None, l.trim_end().to_owned())).collect(),
        ..Default::default()
    })
}

/// A provider's parsed lines as a result, or `None` when there was nothing to show.
///
/// `synced` is derived from the lines rather than asserted by the caller. TTML without `begin`
/// attributes, and JSON items carrying text but no time, both parse to real lines with no cue.
/// Declaring those synced puts the UI in its synced view, where no line ever highlights (none has
/// a cue to pass) and clicking one to seek does nothing: lyrics that look broken, rather than
/// lyrics that read as plain text.
fn from_parsed(source: &str, lines: Vec<LyricLine>) -> Option<Lyrics> {
    if lines.is_empty() {
        return None;
    }
    Some(Lyrics {
        source: source.to_owned(),
        // Any cue at all: an LRC with untimed credit or stanza lines is still a synced lyric.
        synced: lines.iter().any(|l| l.time_ms.is_some()),
        instrumental: false,
        lines,
        ..Default::default()
    })
}

// Kara.moe's per-song API returns parsed ASS Dialogue lines, not raw ASS text.
#[derive(Debug, Deserialize)]
struct KaraokeMugenParsedSong {
    lyrics: Vec<KaraokeMugenParsedLine>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct KaraokeMugenParsedLine {
    start: f64,
    end: f64,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    full_text: Option<Vec<serde_json::Value>>,
    #[serde(default, alias = "type")]
    event_type: Option<String>,
    #[serde(default)]
    comment: bool,
    #[serde(default)]
    instrumental: bool,
}

fn karaoke_mugen_seconds_to_ms(seconds: f64) -> Option<u64> {
    // A bad API value must not saturate a lyric timestamp or make a huge interval.
    (seconds.is_finite() && (0.0..=86_400.0).contains(&seconds))
        .then_some((seconds * 1000.0).round() as u64)
}

fn karaoke_mugen_segment_words(
    parts: &[serde_json::Value],
    line_start_ms: u64,
    line_end_ms: u64,
) -> Option<Vec<LyricWord>> {
    let mut cursor = line_start_ms;
    let mut words = Vec::new();
    for part in parts {
        let text = part.get("text")?.as_str()?;
        if part
            .get("drawing")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|drawing| !drawing.is_empty())
        {
            return None;
        }
        let Some(tags) = part.get("tags").and_then(serde_json::Value::as_array) else {
            if text.is_empty() {
                continue;
            }
            return None;
        };
        let mut duration_cs = None;
        for tag in tags {
            let tag = tag.as_object()?;
            if tag.contains_key("kt") {
                return None; // Absolute ASS offsets need different timing semantics.
            }
            for key in ["k", "K", "kf", "ko"] {
                if let Some(value) = tag.get(key) {
                    if duration_cs.replace(value.as_u64()?).is_some() {
                        return None;
                    }
                }
            }
        }
        let Some(duration_cs) = duration_cs else {
            if text.is_empty() {
                continue; // A style-only segment has no lyric or elapsed time.
            }
            return None;
        };
        let end_ms = cursor.checked_add(duration_cs.checked_mul(10)?)?;
        if end_ms > line_end_ms {
            return None;
        }
        if !text.is_empty() {
            if end_ms == cursor && !text.trim().is_empty() {
                return None;
            }
            words.push(LyricWord { text: text.to_owned(), start_ms: cursor, end_ms });
        }
        cursor = end_ms;
    }
    (!words.is_empty()).then_some(words)
}

fn convert_karaoke_mugen_lyrics(song: KaraokeMugenParsedSong) -> Option<Lyrics> {
    let mut lines = Vec::new();
    for line in song.lyrics {
        if line.comment
            || line
                .event_type
                .as_deref()
                .is_some_and(|event_type| !event_type.eq_ignore_ascii_case("dialogue"))
        {
            continue;
        }
        let segmented_text = line.full_text.as_ref().and_then(|parts| {
            parts
                .iter()
                .map(|part| part.get("text")?.as_str())
                .collect::<Option<Vec<_>>>()
                .map(|parts| parts.concat())
        });
        let use_segments = segmented_text.as_ref().is_some_and(|text| !text.trim().is_empty());
        let text = if use_segments { segmented_text } else { line.text.clone() }?;
        if text.trim().is_empty() {
            continue;
        }
        let start_ms = karaoke_mugen_seconds_to_ms(line.start);
        let end_ms = start_ms
            .and_then(|start| karaoke_mugen_seconds_to_ms(line.end).filter(|end| *end > start));
        let words = if use_segments && !line.instrumental {
            line.full_text
                .as_deref()
                .and_then(|parts| karaoke_mugen_segment_words(parts, start_ms?, end_ms?))
        } else {
            None
        };
        lines.push(LyricLine {
            time_ms: start_ms,
            end_time_ms: end_ms,
            text,
            words,
            translation: None,
            romanized: None,
            romanized_words: None,
            agent: None,
        });
    }
    from_parsed(KARAOKE_MUGEN_SOURCE, lines)
}

// --- LRC parsing ----------------------------------------------------------------------------

/// Parse LRC text (`[mm:ss.xx] line`) into sorted lines. Handles multiple timestamps per line
/// (`[t1][t2]text` — the line repeats at both cues) and skips metadata tags (`[ar:…]`).
/// Timestamped empty lines are kept: they're instrumental gaps the UI can show as such.
fn parse_lrc(lrc: &str) -> Vec<LyricLine> {
    let mut out = Vec::new();
    for raw in lrc.lines() {
        let mut rest = raw.trim();
        let mut times = Vec::new();
        while let Some(after) = rest.strip_prefix('[') {
            let Some(end) = after.find(']') else { break };
            match parse_lrc_time(&after[..end]) {
                Some(ms) => {
                    times.push(ms);
                    rest = after[end + 1..].trim_start();
                }
                // Not a timestamp: a metadata tag ([ar:…] — no times yet, line skipped) or
                // bracketed lyric text ("[Chorus]" — keep it as the line's text).
                None => break,
            }
        }
        for &ms in &times {
            out.push(LyricLine::simple(Some(ms), rest.to_owned()));
        }
    }
    out.sort_by_key(|l| l.time_ms);
    out
}

/// `mm:ss`, `mm:ss.xx`, or `mm:ss.xxx` → milliseconds.
fn parse_lrc_time(tag: &str) -> Option<u64> {
    let (m, rest) = tag.split_once(':')?;
    let m: u64 = m.trim().parse().ok()?;
    let (s, frac) = match rest.split_once('.') {
        Some((s, f)) => (s, Some(f)),
        None => (rest, None),
    };
    let s: u64 = s.trim().parse().ok()?;
    let ms = match frac {
        Some(f) => {
            let digits: String = f.chars().filter(char::is_ascii_digit).take(3).collect();
            let val: u64 = digits.parse().ok()?;
            match digits.len() {
                1 => val * 100,
                2 => val * 10,
                _ => val,
            }
        }
        None => 0,
    };
    Some((m * 60 + s) * 1000 + ms)
}

/// `"3:21"` / `"1:02:03"` → seconds.
fn duration_str_secs(s: &str) -> Option<f64> {
    let mut total: u64 = 0;
    for part in s.split(':') {
        total = total * 60 + part.trim().parse::<u64>().ok()?;
    }
    (total > 0).then_some(total as f64)
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
/// Clean song titles of noisy YouTube metadata like (Official Video), (feat. ...), [Audio], etc.
fn clean_lyrics_title(title: &str) -> String {
    let mut s = title.to_string();
    let noise_patterns = [
        "(official music video)",
        "(official video)",
        "(official audio)",
        "(official visualizer)",
        "(official lyric video)",
        "(official hd video)",
        "(official 4k video)",
        "(music video)",
        "(lyric video)",
        "(lyrics video)",
        "(visualizer)",
        "(audio visualizer)",
        "(audio)",
        "(lyrics)",
        "(official)",
        "[official music video]",
        "[official video]",
        "[official audio]",
        "[official visualizer]",
        "[official lyric video]",
        "[music video]",
        "[lyric video]",
        "[visualizer]",
        "[audio]",
        "[lyrics]",
        "[official]",
        "(remastered)",
        "[remastered]",
        "(deluxe edition)",
        "[deluxe edition]",
        "(explicit)",
        "[explicit]",
        "(clean)",
        "[clean]",
    ];

    let mut lower = s.to_lowercase();
    for pat in noise_patterns {
        if let Some(pos) = lower.find(pat) {
            s.replace_range(pos..pos + pat.len(), "");
            lower = s.to_lowercase();
        }
    }

    // Strip feat / ft / with inside parentheses: e.g. "(feat. Drake)" or "(with Daft Punk)"
    for prefix in
        ["(feat.", "(feat ", "(ft.", "(ft ", "(with ", "[feat.", "[feat ", "[ft.", "[ft ", "[with "]
    {
        if let Some(pos) = lower.find(prefix) {
            let closer = if prefix.starts_with('(') { ')' } else { ']' };
            if let Some(end_rel) = s[pos..].find(closer) {
                s.replace_range(pos..pos + end_rel + 1, "");
                lower = s.to_lowercase();
            }
        }
    }

    // Strip trailing feat / ft / with outside parentheses if at the end
    for prefix in [" feat. ", " feat ", " ft. ", " ft ", " with "] {
        if let Some(pos) = lower.find(prefix) {
            s.truncate(pos);
            lower = s.to_lowercase();
        }
    }

    s.trim().trim_matches(|c| c == '"' || c == '\'' || c == '-' || c == ':').trim().to_string()
}

/// Clean artist names of collaborations or delimiters (e.g. "The Weeknd, Daft Punk" -> "The Weeknd")
fn clean_lyrics_artist(artist: &str) -> String {
    let cut = artist.find(';').or_else(|| artist.find(',')).unwrap_or(artist.len());
    let mut a = artist[..cut].trim().to_string();
    let lower = a.to_lowercase();
    for marker in [" feat.", " feat ", " ft.", " ft ", " featuring ", " with "] {
        if let Some(i) = lower.find(marker) {
            a.truncate(i);
            break;
        }
    }
    a.trim().to_string()
}

// --- Additional Providers (Better Lyrics & Asian Catalogues) ------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
struct UnisonQuery {
    video_id: Option<String>,
    song: String,
    artist: String,
    duration: Option<i64>,
    album: Option<String>,
}

impl UnisonQuery {
    fn from_request(req: &LyricsRequest) -> Self {
        Self {
            video_id: (!req.video_id.is_empty()).then(|| req.video_id.clone()),
            song: req.title.clone(),
            artist: req.artists.clone(),
            duration: req
                .duration
                .filter(|duration| *duration > 0.0)
                .map(|duration| duration.round() as i64),
            album: req.album.clone().filter(|album| !album.trim().is_empty()),
        }
    }

    fn params(&self) -> Vec<(&'static str, String)> {
        let mut params = Vec::new();
        if let Some(video_id) = self.video_id.as_deref().and_then(public_video_id) {
            params.push(("v", video_id.to_string()));
        }
        params.push(("song", self.song.clone()));
        params.push(("artist", self.artist.clone()));
        if let Some(duration) = self.duration {
            params.push(("duration", duration.to_string()));
        }
        if let Some(album) = &self.album {
            params.push(("album", album.clone()));
        }
        params
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum UnisonSearchQuery {
    Metadata { song: String, artist: String, limit: usize },
    Broad { query: String, limit: usize },
}

impl UnisonSearchQuery {
    fn from_request(req: &LyricsRequest) -> Option<Self> {
        let song = req.title.trim();
        let artist = req.artists.trim();
        match (song.is_empty(), artist.is_empty()) {
            (false, false) => Some(Self::Metadata {
                song: song.to_owned(),
                artist: artist.to_owned(),
                limit: UNISON_SEARCH_LIMIT,
            }),
            (false, true) => {
                Some(Self::Broad { query: song.to_owned(), limit: UNISON_SEARCH_LIMIT })
            }
            (true, false) => {
                Some(Self::Broad { query: artist.to_owned(), limit: UNISON_SEARCH_LIMIT })
            }
            (true, true) => None,
        }
    }

    fn params(&self) -> Vec<(&'static str, String)> {
        match self {
            Self::Metadata { song, artist, limit } => vec![
                ("song", song.clone()),
                ("artist", artist.clone()),
                ("limit", limit.to_string()),
            ],
            Self::Broad { query, limit } => {
                vec![("q", query.clone()), ("limit", limit.to_string())]
            }
        }
    }
}

#[derive(Debug, Deserialize)]
struct UnisonResponse {
    success: bool,
    data: Option<UnisonData>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UnisonData {
    lyrics: String,
    format: String,
    sync_type: String,
}

#[derive(Debug, Deserialize)]
struct UnisonSearchResponse {
    success: bool,
    #[serde(default)]
    data: Vec<UnisonSearchItem>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UnisonSearchItem {
    id: i64,
    song: String,
    artist: String,
    #[serde(default)]
    album: Option<String>,
    #[serde(default)]
    duration: Option<f64>,
    format: String,
    sync_type: String,
    #[serde(default)]
    match_score: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct AmllResponse<T> {
    status: u16,
    data: Option<T>,
}

#[derive(Debug, Deserialize)]
struct AmllSearchData {
    items: Vec<AmllSongItem>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AmllSongItem {
    id: i64,
    #[serde(default)]
    music_names: Vec<String>,
    #[serde(default)]
    artist_names: Vec<String>,
    #[serde(default)]
    album_names: Vec<String>,
    #[serde(default)]
    lyrics: Option<String>,
    format: Option<String>,
}

fn amll_search_params(req: &LyricsRequest, automatic: bool) -> Option<Vec<(&'static str, String)>> {
    let title = req.title.trim();
    let artist = req.artists.trim();
    if (title.is_empty() && artist.is_empty())
        || (automatic && (title.is_empty() || artist.is_empty()))
    {
        return None;
    }
    let mut params = Vec::new();
    if !title.is_empty() {
        params.push(("musicName", title.to_owned()));
    }
    if !artist.is_empty() {
        params.push(("artistName", artist.to_owned()));
    }
    if automatic {
        if let Some(album) = req.album.as_deref().map(str::trim).filter(|album| {
            !album.is_empty()
                && !matches!(normalize_search_text(album).as_str(), "unknown album" | "single")
        }) {
            params.push(("albumName", album.to_owned()));
        }
    }
    params.push(("page", "1".into()));
    params.push(("pageSize", AMLL_SEARCH_LIMIT.to_string()));
    Some(params)
}

fn amll_display_alias(query: &str, aliases: &[String]) -> Option<String> {
    if query.trim().is_empty() {
        return aliases.iter().find(|alias| !alias.trim().is_empty()).cloned();
    }
    aliases
        .iter()
        .filter(|alias| !alias.trim().is_empty())
        .max_by(|left, right| {
            let left = compare_metadata_field(query, Some(left));
            let right = compare_metadata_field(query, Some(right));
            (left.exact, left.contains_all, left.coverage.to_bits(), left.similarity.to_bits()).cmp(
                &(
                    right.exact,
                    right.contains_all,
                    right.coverage.to_bits(),
                    right.similarity.to_bits(),
                ),
            )
        })
        .cloned()
}

fn amll_metadata(req: &LyricsRequest, item: &AmllSongItem) -> CandidateMetadata {
    let artist_aliases: Vec<String> = if item.artist_names.len() > 1 {
        item.artist_names
            .iter()
            .cloned()
            .chain(std::iter::once(item.artist_names.join(", ")))
            .collect()
    } else {
        item.artist_names.clone()
    };
    CandidateMetadata::canonical(
        amll_display_alias(&req.title, &item.music_names),
        amll_display_alias(&req.artists, &artist_aliases),
        item.album_names.iter().find(|album| !album.trim().is_empty()).cloned(),
        None,
    )
}

fn amll_artist_credit_matches(requested: &str, alias: &str) -> bool {
    let requested = normalize_search_text(requested);
    if requested.is_empty() {
        return false;
    }
    if requested == normalize_search_text(alias) {
        return true;
    }

    // Compare whole credited components, never substrings or fuzzy token overlaps. Comma,
    // ampersand, and semicolon are credit separators; feat/ft/featuring and spaced x/× are
    // common collaboration separators. A marker at the start remains part of an artist name.
    let mut component = Vec::new();
    for part in alias.split([',', '&', ';', '×']) {
        for word in part.split_whitespace() {
            let marker = word.trim_end_matches('.').to_ascii_lowercase();
            if !component.is_empty() && matches!(marker.as_str(), "feat" | "ft" | "featuring" | "x")
            {
                if normalize_search_text(&component.join(" ")) == requested {
                    return true;
                }
                component.clear();
            } else {
                component.push(word);
            }
        }
        if normalize_search_text(&component.join(" ")) == requested {
            return true;
        }
        component.clear();
    }
    false
}

fn amll_automatic_matches(req: &LyricsRequest, item: &AmllSongItem) -> bool {
    let title = normalize_search_text(&req.title);
    !title.is_empty()
        && item.music_names.iter().any(|alias| normalize_search_text(alias) == title)
        && item.artist_names.iter().any(|alias| amll_artist_credit_matches(&req.artists, alias))
}

fn amll_rank(
    req: &LyricsRequest,
    item: &AmllSongItem,
) -> Option<(MetadataRank, CandidateMetadata)> {
    let metadata = amll_metadata(req, item);
    let mut rank = rank_candidate_metadata(req, &metadata)?;
    if item.format.as_deref().is_some_and(|format| format != "ttml") {
        return None;
    }
    // The shared fuzzy tiers rank manual results; automatic admission is checked separately.
    if rank.tier == 4 && !req.title.trim().is_empty() && !req.artists.trim().is_empty() {
        rank.score += 1.0;
    }
    Some((rank, metadata))
}

fn amll_ranked_items(
    req: &LyricsRequest,
    items: Vec<AmllSongItem>,
) -> Vec<(AmllSongItem, CandidateMetadata, MetadataRank)> {
    let mut ranked: Vec<_> = items
        .into_iter()
        .filter_map(|item| amll_rank(req, &item).map(|(rank, metadata)| (item, metadata, rank)))
        .collect();
    ranked.sort_by(|left, right| {
        right
            .2
            .tier
            .cmp(&left.2.tier)
            .then_with(|| right.2.score.total_cmp(&left.2.score))
            .then_with(|| left.0.id.cmp(&right.0.id))
    });
    ranked
}

fn amll_lyrics(item: &AmllSongItem) -> anyhow::Result<Lyrics> {
    anyhow::ensure!(item.format.as_deref() == Some("ttml"), "AMLL returned incompatible format");
    let xml = item
        .lyrics
        .as_deref()
        .filter(|xml| !xml.trim().is_empty())
        .ok_or_else(|| anyhow::anyhow!("AMLL get response omitted TTML"))?;
    from_parsed(AMLL_SOURCE, parse_ttml_aaml(xml))
        .ok_or_else(|| anyhow::anyhow!("AMLL returned malformed or empty TTML"))
}

async fn amll_search_at(
    base: &str,
    req: &LyricsRequest,
    automatic: bool,
) -> anyhow::Result<Vec<AmllSongItem>> {
    let Some(params) = amll_search_params(req, automatic) else { return Ok(Vec::new()) };
    let response = crate::http::client()
        .get(format!("{base}/v1/lyrics/search"))
        .query(&params)
        .header("User-Agent", LRCLIB_UA)
        .timeout(Duration::from_secs(6))
        .send()
        .await?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Vec::new());
    }
    let response = response.error_for_status()?;
    let payload: AmllResponse<AmllSearchData> = response.json().await?;
    anyhow::ensure!(payload.status == 200, "AMLL search returned status {}", payload.status);
    Ok(payload.data.ok_or_else(|| anyhow::anyhow!("AMLL search omitted data"))?.items)
}

async fn amll_get_at(base: &str, id: i64) -> anyhow::Result<Option<AmllSongItem>> {
    let response = crate::http::client()
        .get(format!("{base}/v1/lyrics/get"))
        .query(&[("id", id)])
        .header("User-Agent", LRCLIB_UA)
        .timeout(Duration::from_secs(6))
        .send()
        .await?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let response = response.error_for_status()?;
    let payload: AmllResponse<AmllSongItem> = response.json().await?;
    anyhow::ensure!(payload.status == 200, "AMLL get returned status {}", payload.status);
    let item = payload.data.ok_or_else(|| anyhow::anyhow!("AMLL get omitted data"))?;
    anyhow::ensure!(item.id == id, "AMLL get returned a different ID");
    Ok(Some(item))
}

async fn amll_get(req: &LyricsRequest) -> anyhow::Result<Option<Lyrics>> {
    let items = amll_search_at(AMLL_ROOT, req, true).await?;
    let Some(id) = amll_automatic_id(req, items) else { return Ok(None) };
    let Some(item) = amll_get_at(AMLL_ROOT, id).await? else { return Ok(None) };
    // Verify the resolved record as well as the search row before accepting its lyrics.
    if !amll_automatic_matches(req, &item) {
        return Ok(None);
    }
    Ok(Some(amll_lyrics(&item)?))
}

fn amll_automatic_id(req: &LyricsRequest, items: Vec<AmllSongItem>) -> Option<i64> {
    let ranked: Vec<_> = amll_ranked_items(req, items)
        .into_iter()
        .filter(|(item, _, _)| amll_automatic_matches(req, item))
        .collect();
    let (best, _, rank) = ranked.first()?;
    // Different albums tied at the top leave the version ambiguous without duration metadata.
    if ranked.iter().skip(1).any(|(_, metadata, other_rank)| {
        other_rank.tier == 4
            && other_rank.score == rank.score
            && metadata.album != ranked[0].1.album
    }) {
        return None;
    }
    Some(best.id)
}

fn amll_manual_items(req: &LyricsRequest, items: Vec<AmllSongItem>) -> Vec<AmllSongItem> {
    amll_ranked_items(req, items)
        .into_iter()
        .take(AMLL_CANDIDATE_LIMIT)
        .map(|(item, _, _)| item)
        .collect()
}

fn karaoke_mugen_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Deserialize)]
struct KaraokeMugenSearchResponse {
    content: Vec<KaraokeMugenCatalogItem>,
}

#[derive(Debug, Clone, Deserialize)]
struct KaraokeMugenTag {
    name: String,
    #[serde(default, deserialize_with = "karaoke_mugen_null_default")]
    aliases: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct KaraokeMugenCatalogItem {
    kid: String,
    titles: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    titles_default_language: Option<String>,
    #[serde(default, deserialize_with = "karaoke_mugen_null_default")]
    titles_aliases: Vec<String>,
    #[serde(default, deserialize_with = "karaoke_mugen_null_default")]
    singers: Vec<KaraokeMugenTag>,
    #[serde(default, deserialize_with = "karaoke_mugen_null_default")]
    series: Vec<KaraokeMugenTag>,
    #[serde(default, deserialize_with = "karaoke_mugen_null_default")]
    franchises: Vec<KaraokeMugenTag>,
    #[serde(default)]
    duration: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct KaraokeMugenGetResponse {
    #[serde(flatten)]
    metadata: KaraokeMugenCatalogItem,
    lyrics: Vec<KaraokeMugenParsedLine>,
}

fn karaoke_mugen_valid_kid(kid: &str) -> bool {
    let bytes = kid.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                *byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

fn karaoke_mugen_validate_metadata(item: &KaraokeMugenCatalogItem) -> anyhow::Result<()> {
    anyhow::ensure!(karaoke_mugen_valid_kid(&item.kid), "Karaoke Mugen returned an invalid KID");
    anyhow::ensure!(
        item.titles.values().chain(&item.titles_aliases).any(|title| !title.trim().is_empty()),
        "Karaoke Mugen returned no title"
    );
    Ok(())
}

fn karaoke_mugen_search_filter(req: &LyricsRequest, automatic: bool) -> Option<&str> {
    let title = req.title.trim();
    let artist = req.artists.trim();
    if automatic && (title.is_empty() || artist.is_empty()) {
        None
    } else if !title.is_empty() {
        Some(title)
    } else if !artist.is_empty() {
        Some(artist)
    } else {
        None
    }
}

fn karaoke_mugen_title_aliases(item: &KaraokeMugenCatalogItem) -> Vec<&str> {
    item.titles
        .values()
        .map(String::as_str)
        .chain(item.titles_aliases.iter().map(String::as_str))
        .filter(|title| !title.trim().is_empty())
        .collect()
}

fn karaoke_mugen_tag_names(tags: &[KaraokeMugenTag]) -> Vec<&str> {
    tags.iter()
        .flat_map(|tag| {
            std::iter::once(tag.name.as_str()).chain(tag.aliases.iter().map(String::as_str))
        })
        .filter(|name| !name.trim().is_empty())
        .collect()
}

fn karaoke_mugen_metadata(
    req: &LyricsRequest,
    item: &KaraokeMugenCatalogItem,
) -> CandidateMetadata {
    let title = karaoke_mugen_title_aliases(item)
        .into_iter()
        .find(|title| normalize_search_text(title) == normalize_search_text(&req.title))
        .or_else(|| {
            item.titles.get("eng").map(String::as_str).filter(|title| !title.trim().is_empty())
        })
        .or_else(|| {
            item.titles_default_language
                .as_deref()
                .and_then(|language| item.titles.get(language))
                .map(String::as_str)
                .filter(|title| !title.trim().is_empty())
        })
        .or_else(|| item.titles.values().map(String::as_str).find(|title| !title.trim().is_empty()))
        .or_else(|| {
            item.titles_aliases.iter().map(String::as_str).find(|title| !title.trim().is_empty())
        })
        .map(str::to_owned);
    let singer = item
        .singers
        .iter()
        .map(|singer| singer.name.trim())
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    CandidateMetadata::canonical(title, (!singer.is_empty()).then_some(singer), None, item.duration)
}

fn karaoke_mugen_manual_rank(
    req: &LyricsRequest,
    item: &KaraokeMugenCatalogItem,
) -> Option<MetadataRank> {
    let titles = karaoke_mugen_title_aliases(item);
    let singers = karaoke_mugen_tag_names(&item.singers);
    let contexts = karaoke_mugen_tag_names(&item.series)
        .into_iter()
        .chain(karaoke_mugen_tag_names(&item.franchises))
        .collect::<Vec<_>>();
    let mut best: Option<MetadataRank> = None;
    let mut consider = |rank: Option<MetadataRank>, max_tier: u8| {
        if let Some(mut rank) = rank {
            if rank.tier > max_tier {
                rank.score -= (rank.tier - max_tier) as f64 * 100.0;
                rank.tier = max_tier;
            }
            if best.is_none_or(|current| {
                (rank.tier, rank.score.to_bits()) > (current.tier, current.score.to_bits())
            }) {
                best = Some(rank);
            }
        }
    };

    for title in &titles {
        if req.artists.trim().is_empty() {
            consider(rank_provider_metadata(req, Some(title), None), 4);
        } else {
            for singer in &singers {
                consider(rank_provider_metadata(req, Some(title), Some(singer)), 4);
            }
            for context in &contexts {
                consider(rank_provider_metadata(req, Some(title), Some(context)), 2);
            }
        }
    }
    for context in &contexts {
        if req.artists.trim().is_empty() {
            consider(rank_provider_metadata(req, Some(context), None), 2);
        } else {
            for singer in &singers {
                consider(rank_provider_metadata(req, Some(context), Some(singer)), 2);
            }
            if req.title.trim().is_empty() {
                consider(rank_provider_metadata(req, None, Some(context)), 2);
            }
        }
    }
    if req.title.trim().is_empty() {
        for singer in &singers {
            consider(rank_provider_metadata(req, None, Some(singer)), 4);
        }
    }
    best
}

fn karaoke_mugen_manual_items(
    req: &LyricsRequest,
    items: Vec<KaraokeMugenCatalogItem>,
) -> Vec<KaraokeMugenCatalogItem> {
    let mut ranked: Vec<_> = items
        .into_iter()
        .filter_map(|item| karaoke_mugen_manual_rank(req, &item).map(|rank| (item, rank)))
        .collect();
    ranked.sort_by(|(left, left_rank), (right, right_rank)| {
        right_rank
            .tier
            .cmp(&left_rank.tier)
            .then_with(|| right_rank.score.total_cmp(&left_rank.score))
            .then_with(|| {
                let distance = |item: &KaraokeMugenCatalogItem| match (req.duration, item.duration)
                {
                    (Some(query), Some(duration)) if query.is_finite() && duration.is_finite() => {
                        (query - duration).abs()
                    }
                    _ => f64::INFINITY,
                };
                distance(left).total_cmp(&distance(right))
            })
            .then_with(|| left.kid.cmp(&right.kid))
    });
    let mut seen = std::collections::HashSet::new();
    ranked
        .into_iter()
        .filter_map(|(item, _)| seen.insert(item.kid.clone()).then_some(item))
        .take(KARAOKE_MUGEN_CANDIDATE_LIMIT)
        .collect()
}

fn karaoke_mugen_automatic_matches(req: &LyricsRequest, item: &KaraokeMugenCatalogItem) -> bool {
    let title = normalize_search_text(&req.title);
    !title.is_empty()
        && karaoke_mugen_title_aliases(item)
            .iter()
            .any(|alias| normalize_search_text(alias) == title)
        && (karaoke_mugen_singer_matches(req, item) || karaoke_mugen_context_supports(req, item))
}

fn karaoke_mugen_singer_matches(req: &LyricsRequest, item: &KaraokeMugenCatalogItem) -> bool {
    karaoke_mugen_tag_names(&item.singers).iter().any(|singer| {
        // The shared AMLL credit matcher compares complete components, not substrings.
        // Check both directions because either side may list several credited artists.
        amll_artist_credit_matches(singer, &req.artists)
            || amll_artist_credit_matches(&req.artists, singer)
    })
}

fn karaoke_mugen_context_supports(req: &LyricsRequest, item: &KaraokeMugenCatalogItem) -> bool {
    // A franchise credit can stand in for a vocalist in track metadata only with an
    // independent, close duration match. Never admit a row on series alone.
    let Some(duration) = req.duration.filter(|duration| duration.is_finite() && *duration > 0.0)
    else {
        return false;
    };
    if !item.duration.is_some_and(|candidate| {
        candidate.is_finite() && candidate > 0.0 && (candidate - duration).abs() <= 5.0
    }) || karaoke_mugen_tag_names(&item.singers).is_empty()
    {
        return false;
    }
    karaoke_mugen_tag_names(&item.series)
        .into_iter()
        .chain(karaoke_mugen_tag_names(&item.franchises))
        .any(|name| {
            amll_artist_credit_matches(name, &req.artists)
                || amll_artist_credit_matches(&req.artists, name)
        })
}

fn karaoke_mugen_automatic_id(
    req: &LyricsRequest,
    items: Vec<KaraokeMugenCatalogItem>,
) -> Option<String> {
    let mut seen = std::collections::HashSet::new();
    let mut matches: Vec<_> = items
        .into_iter()
        .filter(|item| karaoke_mugen_automatic_matches(req, item) && seen.insert(item.kid.clone()))
        .collect();
    let has_singer_match = matches.iter().any(|item| karaoke_mugen_singer_matches(req, item));
    if has_singer_match {
        matches.retain(|item| karaoke_mugen_singer_matches(req, item));
    } else if matches.len() > 1 {
        // Contextual evidence is weaker than a singer credit; never guess among variants.
        return None;
    }
    if matches.len() == 1 {
        return matches.pop().map(|item| item.kid);
    }
    // A matching series or franchise can resolve a tie only after title and singer both match.
    if let Some(album) =
        req.album.as_deref().map(normalize_search_text).filter(|album| {
            !album.is_empty() && !matches!(album.as_str(), "unknown album" | "single")
        })
    {
        let supporting: Vec<_> = matches
            .iter()
            .filter(|item| {
                karaoke_mugen_tag_names(&item.series)
                    .into_iter()
                    .chain(karaoke_mugen_tag_names(&item.franchises))
                    .any(|name| normalize_search_text(name) == album)
            })
            .collect();
        if supporting.len() == 1 {
            return Some(supporting[0].kid.clone());
        }
    }
    let duration = req.duration.filter(|duration| duration.is_finite() && *duration > 0.0)?;
    if matches
        .iter()
        .any(|item| !item.duration.is_some_and(|value| value.is_finite() && value > 0.0))
    {
        return None;
    }
    matches.sort_by(|left, right| {
        let distance = |item: &KaraokeMugenCatalogItem| {
            item.duration
                .filter(|value| value.is_finite() && *value > 0.0)
                .map_or(f64::INFINITY, |value| (duration - value).abs())
        };
        distance(left).total_cmp(&distance(right))
    });
    let best = matches.first()?;
    let best_distance = best.duration.map(|value| (duration - value).abs())?;
    let next_distance = matches.get(1)?.duration.map(|value| (duration - value).abs())?;
    (best_distance <= 5.0 && next_distance >= 15.0).then(|| best.kid.clone())
}

fn karaoke_mugen_lyrics(response: KaraokeMugenGetResponse) -> anyhow::Result<Lyrics> {
    let lyrics = convert_karaoke_mugen_lyrics(KaraokeMugenParsedSong { lyrics: response.lyrics })
        .ok_or_else(|| anyhow::anyhow!("Karaoke Mugen returned empty lyrics"))?;
    anyhow::ensure!(
        lyrics.lines.iter().any(|line| {
            matches!((line.time_ms, line.end_time_ms), (Some(start), Some(end)) if end > start)
        }),
        "Karaoke Mugen returned no usable timing"
    );
    Ok(lyrics)
}

async fn karaoke_mugen_search_at(
    base: &str,
    filter: &str,
) -> anyhow::Result<Vec<KaraokeMugenCatalogItem>> {
    let response = crate::http::client()
        .get(format!("{base}/karas/search"))
        .query(&[
            ("filter", filter.to_owned()),
            ("from", "0".into()),
            ("size", KARAOKE_MUGEN_SEARCH_LIMIT.to_string()),
        ])
        .header("User-Agent", LRCLIB_UA)
        .timeout(Duration::from_secs(6))
        .send()
        .await?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Vec::new());
    }
    let payload: KaraokeMugenSearchResponse = response.error_for_status()?.json().await?;
    for item in &payload.content {
        karaoke_mugen_validate_metadata(item)?;
    }
    Ok(payload.content.into_iter().take(KARAOKE_MUGEN_SEARCH_LIMIT).collect())
}

async fn karaoke_mugen_get_at(
    base: &str,
    kid: &str,
) -> anyhow::Result<Option<KaraokeMugenGetResponse>> {
    anyhow::ensure!(karaoke_mugen_valid_kid(kid), "Karaoke Mugen KID is invalid");
    let response = crate::http::client()
        .get(format!("{base}/karas/{kid}"))
        .header("User-Agent", LRCLIB_UA)
        .timeout(Duration::from_secs(6))
        .send()
        .await?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let response: KaraokeMugenGetResponse = response.error_for_status()?.json().await?;
    anyhow::ensure!(response.metadata.kid == kid, "Karaoke Mugen get returned a different KID");
    karaoke_mugen_validate_metadata(&response.metadata)?;
    Ok(Some(response))
}

async fn karaoke_mugen_get_from(base: &str, req: &LyricsRequest) -> anyhow::Result<Option<Lyrics>> {
    let Some(filter) = karaoke_mugen_search_filter(req, true) else { return Ok(None) };
    let items = karaoke_mugen_search_at(base, filter).await?;
    let Some(kid) = karaoke_mugen_automatic_id(req, items) else { return Ok(None) };
    let Some(response) = karaoke_mugen_get_at(base, &kid).await? else {
        return Ok(None);
    };
    if !karaoke_mugen_automatic_matches(req, &response.metadata) {
        return Ok(None);
    }
    Ok(Some(karaoke_mugen_lyrics(response)?))
}

async fn karaoke_mugen_get(req: &LyricsRequest) -> anyhow::Result<Option<Lyrics>> {
    karaoke_mugen_get_from(KARAOKE_MUGEN_ROOT, req).await
}

fn karaoke_mugen_candidate(
    req: &LyricsRequest,
    item: &KaraokeMugenCatalogItem,
    rank: MetadataRank,
    lyrics: Lyrics,
    priority: usize,
) -> RankedCandidate {
    let metadata = karaoke_mugen_metadata(req, item);
    let duration_distance = match (req.duration, metadata.duration) {
        (Some(query), Some(candidate)) if query.is_finite() && query > 0.0 => {
            (query - candidate).abs()
        }
        (Some(query), None) if query.is_finite() && query > 0.0 => f64::INFINITY,
        _ => 0.0,
    };
    let quality = lyrics_quality(&lyrics);
    RankedCandidate {
        candidate: LyricCandidate {
            id: format!("karaokemugen-{}", item.kid),
            source: KARAOKE_MUGEN_SOURCE.into(),
            title: metadata.title,
            artist: metadata.artist,
            album: None,
            duration: metadata.duration,
            synced: lyrics.synced,
            has_words: quality == LyricsQuality::WordSynced,
            lyrics,
        },
        metadata_rank: rank,
        duration_distance,
        quality,
        provider_priority: priority,
        // The global deduper uses provider_key; Kara.moe variants must dedupe by KID.
        provider_key: format!("karaokemugen-{}", item.kid),
    }
}

#[derive(Debug, Clone, Copy)]
struct MetadataRank {
    tier: u8,
    score: f64,
}

#[derive(Debug)]
struct MetadataFieldMatch {
    requested: bool,
    meaningful: bool,
    exact: bool,
    contains_all: bool,
    matched_tokens: usize,
    token_count: usize,
    coverage: f64,
    similarity: f64,
}

fn normalize_search_text(text: &str) -> String {
    let mut normalized = String::new();
    let mut pending_space = false;
    for character in text.trim().chars().flat_map(char::to_lowercase) {
        if character.is_alphanumeric() {
            if pending_space && !normalized.is_empty() {
                normalized.push(' ');
            }
            normalized.push(character);
            pending_space = false;
        } else {
            pending_space = true;
        }
    }
    normalized
}

fn is_common_search_token(token: &str) -> bool {
    matches!(
        token,
        "a" | "an"
            | "and"
            | "the"
            | "of"
            | "to"
            | "in"
            | "on"
            | "for"
            | "with"
            | "feat"
            | "featuring"
            | "ft"
            | "version"
            | "remix"
    )
}

fn bigram_similarity(left: &str, right: &str) -> f64 {
    let left: Vec<char> = left.chars().filter(|character| !character.is_whitespace()).collect();
    let right: Vec<char> = right.chars().filter(|character| !character.is_whitespace()).collect();
    if left == right {
        return 1.0;
    }
    if left.len() < 2 || right.len() < 2 {
        return 0.0;
    }

    let mut right_bigrams: Vec<(char, char)> =
        right.windows(2).map(|pair| (pair[0], pair[1])).collect();
    let mut matches = 0usize;
    for pair in left.windows(2).map(|pair| (pair[0], pair[1])) {
        if let Some(index) = right_bigrams.iter().position(|candidate| *candidate == pair) {
            matches += 1;
            right_bigrams.swap_remove(index);
        }
    }
    (2 * matches) as f64 / (left.len() + right.len() - 2) as f64
}

fn compare_metadata_field(query: &str, candidate: Option<&str>) -> MetadataFieldMatch {
    let query = normalize_search_text(query);
    let candidate = normalize_search_text(candidate.unwrap_or_default());
    if query.is_empty() {
        return MetadataFieldMatch {
            requested: false,
            meaningful: false,
            exact: true,
            contains_all: true,
            matched_tokens: 0,
            token_count: 0,
            coverage: 1.0,
            similarity: 1.0,
        };
    }

    let query_tokens: Vec<&str> =
        query.split_whitespace().filter(|token| !is_common_search_token(token)).collect();
    let candidate_tokens: Vec<&str> = candidate.split_whitespace().collect();
    let matched_tokens = query_tokens
        .iter()
        .filter(|query_token| {
            candidate_tokens.iter().any(|candidate_token| {
                query_token == &candidate_token
                    || (query_token.chars().count() >= 4
                        && candidate_token.chars().count() >= 4
                        && bigram_similarity(query_token, candidate_token) >= 0.65)
            })
        })
        .count();
    let token_count = query_tokens.len();
    let coverage = if token_count == 0 { 0.0 } else { matched_tokens as f64 / token_count as f64 };

    MetadataFieldMatch {
        requested: true,
        meaningful: token_count > 0,
        exact: query == candidate,
        contains_all: token_count > 0 && matched_tokens == token_count,
        matched_tokens,
        token_count,
        coverage,
        similarity: bigram_similarity(&query, &candidate),
    }
}

fn rank_provider_metadata(
    req: &LyricsRequest,
    title: Option<&str>,
    artist: Option<&str>,
) -> Option<MetadataRank> {
    let title = compare_metadata_field(&req.title, title);
    let artist = compare_metadata_field(&req.artists, artist);
    let fields = [&title, &artist];
    let requested: Vec<_> = fields.into_iter().filter(|field| field.requested).collect();
    if requested.is_empty() || requested.iter().all(|field| !field.meaningful) {
        return None;
    }
    if requested.iter().any(|field| !field.meaningful) {
        return None;
    }

    let substantial = |field: &&MetadataFieldMatch| {
        field.matched_tokens >= 2 || (field.token_count == 1 && field.coverage == 1.0)
    };
    let tier = if requested.iter().all(|field| field.exact) {
        4
    } else if requested.iter().all(|field| field.contains_all && substantial(field)) {
        3
    } else if requested.iter().all(|field| field.coverage >= 0.6 && substantial(field)) {
        2
    } else if requested.iter().all(|field| field.similarity >= 0.45) {
        1
    } else {
        return None;
    };
    let field_count = requested.len() as f64;
    let score = tier as f64 * 100.0
        + requested.iter().map(|field| field.coverage).sum::<f64>() * 20.0 / field_count
        + requested.iter().map(|field| field.similarity).sum::<f64>() * 10.0 / field_count;
    Some(MetadataRank { tier, score })
}

fn rank_unison_search_item(req: &LyricsRequest, item: &UnisonSearchItem) -> Option<MetadataRank> {
    let mut rank = rank_provider_metadata(req, Some(&item.song), Some(&item.artist))?;
    if let (Some(query_album), Some(candidate_album)) = (&req.album, &item.album) {
        let album = compare_metadata_field(query_album, Some(candidate_album));
        rank.score += if album.exact {
            4.0
        } else if album.contains_all {
            2.0
        } else {
            0.0
        };
    }
    if let (Some(query_duration), Some(candidate_duration)) = (req.duration, item.duration) {
        let difference = (query_duration - candidate_duration).abs();
        rank.score += if difference <= 2.0 {
            5.0
        } else if difference <= 5.0 {
            3.0
        } else if difference <= 10.0 {
            1.0
        } else {
            0.0
        };
    }
    rank.score += item.match_score.unwrap_or_default().clamp(0.0, 1.0);
    Some(rank)
}

fn rank_unison_search_results(
    req: &LyricsRequest,
    items: Vec<UnisonSearchItem>,
) -> Vec<UnisonSearchItem> {
    let mut ranked: Vec<(MetadataRank, UnisonSearchItem)> = items
        .into_iter()
        .filter_map(|item| rank_unison_search_item(req, &item).map(|rank| (rank, item)))
        .collect();
    ranked.sort_by(|(left_rank, left), (right_rank, right)| {
        right_rank
            .tier
            .cmp(&left_rank.tier)
            .then_with(|| right_rank.score.total_cmp(&left_rank.score))
            .then_with(|| left.id.cmp(&right.id))
    });

    let mut seen = std::collections::HashSet::new();
    ranked
        .into_iter()
        .filter_map(|(_, item)| {
            let key = format!(
                "{}\u{1f}|{}\u{1f}|{}\u{1f}|{}\u{1f}|{}",
                normalize_search_text(&item.song),
                normalize_search_text(&item.artist),
                normalize_search_text(item.album.as_deref().unwrap_or_default()),
                item.format.to_ascii_lowercase(),
                item.sync_type.to_ascii_lowercase()
            );
            seen.insert(key).then_some(item)
        })
        .take(UNISON_CANDIDATE_LIMIT)
        .collect()
}

fn unison_response_to_lyrics(response: UnisonResponse) -> Option<Lyrics> {
    if !response.success {
        return None;
    }
    let data = response.data?;
    if data.lyrics.trim().is_empty()
        || !matches!(
            data.sync_type.to_ascii_lowercase().as_str(),
            "richsync" | "linesync" | "plain"
        )
    {
        return None;
    }

    match data.format.to_ascii_lowercase().as_str() {
        "ttml" | "lrc" => from_parsed(UNISON_SOURCE, parse_lrc_or_ttml(&data.lyrics)),
        "plain" => plain_from_text(Some(&data.lyrics), UNISON_SOURCE),
        _ => None,
    }
}

/// Unison's public endpoint returns one best result for the exact metadata request. There are no
/// retries here: the surrounding provider chain supplies the fallback behavior.
async fn unison_get(req: &LyricsRequest) -> Result<Option<Lyrics>, reqwest::Error> {
    let response = crate::http::client()
        .get(UNISON_ENDPOINT)
        .query(&UnisonQuery::from_request(req).params())
        .header("User-Agent", LRCLIB_UA)
        .timeout(Duration::from_secs(6))
        .send()
        .await?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let payload: UnisonResponse = response.error_for_status()?.json().await?;
    Ok(unison_response_to_lyrics(payload))
}

async fn unison_get_by_id(id: i64) -> Result<Option<Lyrics>, reqwest::Error> {
    let response = crate::http::client()
        .get(format!("{UNISON_ENDPOINT}/{id}"))
        .header("User-Agent", LRCLIB_UA)
        .timeout(Duration::from_secs(6))
        .send()
        .await?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let payload: UnisonResponse = response.error_for_status()?.json().await?;
    Ok(unison_response_to_lyrics(payload))
}

fn unison_manual_candidate(item: UnisonSearchItem, lyrics: Lyrics) -> LyricCandidate {
    let has_words = has_genuine_word_timings(&lyrics);
    LyricCandidate {
        id: format!("unison-{}", item.id),
        source: UNISON_SOURCE.into(),
        title: Some(item.song),
        artist: Some(item.artist),
        album: item.album,
        duration: item.duration,
        synced: lyrics.synced,
        has_words,
        lyrics,
    }
}

/// Manual Find Lyrics uses Unison's fuzzy metadata search rather than the automatic video-ID
/// lookup. Search results contain metadata only, so resolve just the top bounded IDs afterward.
async fn unison_search_candidates(
    req: &LyricsRequest,
) -> Result<Vec<LyricCandidate>, reqwest::Error> {
    let Some(query) = UnisonSearchQuery::from_request(req) else {
        return Ok(Vec::new());
    };
    let response = crate::http::client()
        .get(format!("{UNISON_ENDPOINT}/search"))
        .query(&query.params())
        .header("User-Agent", LRCLIB_UA)
        .timeout(Duration::from_secs(6))
        .send()
        .await?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Vec::new());
    }
    let payload: UnisonSearchResponse = response.error_for_status()?.json().await?;
    if !payload.success {
        return Ok(Vec::new());
    }

    let ranked = rank_unison_search_results(req, payload.data);
    let mut requests = FuturesUnordered::new();
    for (index, item) in ranked.into_iter().enumerate() {
        requests.push(async move {
            let lyrics = unison_get_by_id(item.id).await;
            (index, item, lyrics)
        });
    }

    let mut candidates = Vec::new();
    while let Some((index, item, lyrics)) = requests.next().await {
        if let Some(lyrics) = lyrics? {
            candidates.push((index, unison_manual_candidate(item, lyrics)));
        }
    }
    candidates.sort_by_key(|(index, _)| *index);
    Ok(candidates.into_iter().map(|(_, candidate)| candidate).collect())
}

/// Better Lyrics provider (Better Lyrics API / Boidu) - syllable-by-syllable & word-level sync
async fn betterlyrics_get(req: &LyricsRequest) -> Result<Option<Lyrics>, reqwest::Error> {
    let clean_title = clean_lyrics_title(&req.title);
    let clean_artist = clean_lyrics_artist(&req.artists);

    // Try queries in order of highest cache hit probability:
    // 1. Cleaned title + cleaned artist
    // 2. Raw title + raw artist (if different)
    let mut query_variants: Vec<(String, String)> = Vec::new();
    query_variants.push((
        if clean_title.is_empty() { req.title.clone() } else { clean_title.clone() },
        if clean_artist.is_empty() { req.artists.clone() } else { clean_artist.clone() },
    ));
    if clean_title != req.title || clean_artist != req.artists {
        query_variants.push((req.title.clone(), req.artists.clone()));
    }

    const ENDPOINTS: [&str; 2] =
        ["https://lyrics-api.boidu.dev/getLyrics", "https://lyrics-api.boidu.dev/ttml/getLyrics"];
    const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";

    for endpoint in ENDPOINTS {
        for (title, artist) in &query_variants {
            let dur_opts = if req.duration.filter(|d| *d > 0.0).is_some() {
                vec![req.duration, None]
            } else {
                vec![None]
            };

            for dur in dur_opts {
                let mut q: Vec<(&str, String)> = vec![("s", title.clone()), ("a", artist.clone())];
                if let Some(vid) = public_video_id(&req.video_id) {
                    q.push(("v", vid.to_string()));
                }
                if let Some(album) = &req.album {
                    q.push(("al", album.clone()));
                }
                if let Some(d) = dur.filter(|d| *d > 0.0) {
                    q.push(("d", format!("{}", d.round() as i64)));
                }

                tracing::debug!(title = %title, artist = %artist, url = %endpoint, "lyrics: querying Better Lyrics provider");
                let resp_opt: Option<serde_json::Value> = match crate::http::client()
                    .get(endpoint)
                    .query(&q)
                    .header("User-Agent", BROWSER_UA)
                    .timeout(Duration::from_secs(12))
                    .send()
                    .await
                {
                    Ok(r) => r.json().await.ok(),
                    Err(e) => {
                        tracing::debug!(url = %endpoint, error = %e, "lyrics: Better Lyrics request failed");
                        None
                    }
                };

                let Some(resp) = resp_opt else {
                    continue;
                };

                let lrc_str = resp
                    .get("ttml")
                    .or_else(|| resp.get("syncedLyrics"))
                    .or_else(|| resp.get("lyrics"))
                    .or_else(|| resp.get("lrc"))
                    .and_then(|v| {
                        if let Some(s) = v.as_str() {
                            if !s.trim().is_empty() {
                                return Some(s.to_string());
                            }
                        }
                        if v.is_array() {
                            return serde_json::to_string(v).ok();
                        }
                        None
                    });

                if let Some(lrc) = lrc_str {
                    let hit = from_parsed("Better Lyrics", parse_lrc_or_ttml(&lrc));
                    if let Some(l) = hit {
                        tracing::debug!(
                            count = l.lines.len(),
                            synced = l.synced,
                            "lyrics: Better Lyrics hit"
                        );
                        return Ok(Some(l));
                    }
                }
            }
        }
    }

    Ok(None)
}

const YOULYPLUS_SERVERS: [&str; 6] = [
    "https://lyricsplus.prjktla.my.id",
    "https://lyricsplus.atomix.one",
    "https://lyricsplus.binimum.org",
    "https://lyricsplus.prjktla.workers.dev",
    "https://lyricsplus-seven.vercel.app",
    "https://lyrics-plus-backend.vercel.app",
];
const YOULYPLUS_WORD_FALLBACK_MS: u64 = 400;

#[derive(Clone)]
struct YoulyPlusQuery {
    title: String,
    artist: String,
    duration: Option<i64>,
    album: Option<String>,
    video_id: Option<String>,
}

impl YoulyPlusQuery {
    fn params(&self) -> Vec<(&'static str, String)> {
        let mut params = vec![("title", self.title.clone()), ("artist", self.artist.clone())];
        if let Some(duration) = self.duration {
            params.push(("duration", duration.to_string()));
        }
        if let Some(album) = &self.album {
            params.push(("album", album.clone()));
        }
        if let Some(video_id) = self.video_id.as_deref().and_then(public_video_id) {
            params.push(("id", video_id.to_string()));
        }
        params
    }
}

#[derive(Debug, Deserialize)]
struct YoulyPlusCatalogResponse {
    #[serde(default)]
    results: Vec<YoulyPlusCatalogItem>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct YoulyPlusCatalogItem {
    title: String,
    artist: String,
    #[serde(default)]
    album: Option<String>,
    #[serde(default)]
    duration_ms: Option<f64>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    isrc: Option<String>,
}

impl YoulyPlusCatalogItem {
    fn duration_seconds(&self) -> Option<f64> {
        self.duration_ms
            .filter(|duration| *duration > 0.0)
            .map(|duration| duration / 1000.0)
            .or_else(|| self.duration.filter(|duration| *duration > 0.0))
    }
}

async fn fetch_youlyplus_catalog(
    server: &'static str,
    query: &str,
) -> Option<Vec<YoulyPlusCatalogItem>> {
    let response = crate::http::client()
        .get(format!("{server}/v1/songlist/search"))
        .query(&[("q", query)])
        .header("User-Agent", "Nocturne/0.8.3")
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let payload: YoulyPlusCatalogResponse = response.json().await.ok()?;
    (!payload.results.is_empty()).then_some(payload.results)
}

async fn search_youlyplus_catalog(req: &LyricsRequest) -> Vec<YoulyPlusCatalogItem> {
    let query = format!("{} {}", req.title.trim(), req.artists.trim()).trim().to_owned();
    if query.is_empty() {
        return Vec::new();
    }

    // A few mirrors expose the documented catalogue route. Stop at the first useful response;
    // lyrics resolution itself retains the existing all-mirror quality race.
    let mut requests = FuturesUnordered::new();
    for server in YOULYPLUS_SERVERS.into_iter().take(3) {
        requests.push(fetch_youlyplus_catalog(server, &query));
    }
    while let Some(result) = requests.next().await {
        if let Some(items) = result {
            return items;
        }
    }
    Vec::new()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum LyricsQuality {
    Plain,
    LineSynced,
    WordSynced,
}

fn lyrics_quality(lyrics: &Lyrics) -> LyricsQuality {
    if has_genuine_word_timings(lyrics) {
        LyricsQuality::WordSynced
    } else if lyrics.synced
        || lyrics.instrumental
        || lyrics.lines.iter().any(|line| line.time_ms.is_some())
    {
        LyricsQuality::LineSynced
    } else {
        LyricsQuality::Plain
    }
}

fn prefer_richer_lyrics(current: Option<Lyrics>, candidate: Lyrics) -> Option<Lyrics> {
    match current {
        Some(current) if lyrics_quality(&current) >= lyrics_quality(&candidate) => Some(current),
        _ => Some(candidate),
    }
}

fn json_millis(value: Option<&serde_json::Value>) -> Option<u64> {
    let value = value?;
    if let Some(value) = value.as_u64() {
        return Some(value);
    }
    let value =
        value.as_f64().or_else(|| value.as_str().and_then(|value| value.parse::<f64>().ok()))?;
    (value.is_finite() && value >= 0.0 && value <= u64::MAX as f64).then(|| value.round() as u64)
}

fn parse_youlyplus_structured(response: &serde_json::Value) -> Option<Lyrics> {
    let items = response.get("lyrics")?.as_array()?;
    let mut lines = Vec::new();

    for (item_index, item) in items.iter().enumerate() {
        let declared_time = json_millis(item.get("time"));
        let line_duration = json_millis(item.get("duration")).filter(|duration| *duration > 0);
        let next_line_start =
            items.get(item_index + 1).and_then(|next| json_millis(next.get("time")));
        let mut syllables = Vec::new();
        if let Some(items) = item.get("syllabus").and_then(|value| value.as_array()) {
            for syllable in items {
                let Some(start_ms) = json_millis(syllable.get("time")) else {
                    continue;
                };
                let text =
                    syllable.get("text").and_then(|value| value.as_str()).unwrap_or("").to_string();
                if text.is_empty() {
                    continue;
                }
                let duration_ms =
                    json_millis(syllable.get("duration")).filter(|duration| *duration > 0);
                syllables.push((text, start_ms, duration_ms));
            }
        }

        let time_ms = declared_time.or_else(|| syllables.first().map(|(_, start, _)| *start));
        let duration_end =
            time_ms.zip(line_duration).and_then(|(start, duration)| start.checked_add(duration));
        let end_time_ms = duration_end
            .or_else(|| time_ms.and_then(|start| next_line_start.filter(|next| *next > start)));
        let mut words = Vec::new();
        for (i, (text, start_ms, duration_ms)) in syllables.iter().enumerate() {
            let duration_end = duration_ms.and_then(|duration| start_ms.checked_add(duration));
            let next_start = syllables.get(i + 1).map(|(_, start, _)| *start);
            let end_ms = duration_end
                .filter(|end| *end > *start_ms)
                .or_else(|| next_start.filter(|end| *end > *start_ms))
                .or_else(|| end_time_ms.filter(|end| *end > *start_ms))
                .unwrap_or_else(|| start_ms.saturating_add(YOULYPLUS_WORD_FALLBACK_MS));
            words.push(LyricWord { text: text.clone(), start_ms: *start_ms, end_ms });
        }

        let text = item
            .get("text")
            .and_then(|value| value.as_str())
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| syllables.iter().map(|(text, _, _)| text.as_str()).collect());
        if text.is_empty() && time_ms.is_none() && words.is_empty() {
            continue;
        }
        let agent = item
            .get("element")
            .and_then(|e| e.get("singer"))
            .and_then(|v| v.as_str())
            .or_else(|| item.get("agent").and_then(|v| v.as_str()))
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                item.get("element")
                    .and_then(|e| e.get("isOpposite"))
                    .and_then(|v| v.as_bool())
                    .map(|opp| if opp { "v2".to_owned() } else { "v1".to_owned() })
            });
        lines.push(LyricLine {
            time_ms,
            end_time_ms,
            text,
            words: (!words.is_empty()).then_some(words),
            translation: None,
            romanized: None,
            romanized_words: None,
            agent,
        });
    }

    if lines.is_empty() {
        return None;
    }
    lines.sort_by_key(|line| line.time_ms);
    let synced = lines.iter().any(|line| line.time_ms.is_some() || line.words.is_some());
    Some(Lyrics {
        source: "YouLyPlus".into(),
        synced,
        instrumental: false,
        lines,
        ..Default::default()
    })
}

fn parse_youlyplus_response(response: &serde_json::Value) -> Option<Lyrics> {
    let structured = parse_youlyplus_structured(response);
    if structured.as_ref().is_some_and(|lyrics| lyrics_quality(lyrics) == LyricsQuality::WordSynced)
    {
        return structured;
    }

    let synced = response
        .get("syncedLyrics")
        .and_then(|value| value.as_str())
        .filter(|text| !text.trim().is_empty())
        .and_then(|text| from_parsed("YouLyPlus", parse_lrc_or_ttml(text)));
    if synced.is_some() {
        return synced;
    }
    if structured.is_some() {
        return structured;
    }

    response
        .get("plainLyrics")
        .and_then(|value| value.as_str())
        .and_then(|text| plain_from_text(Some(text), "YouLyPlus"))
}

async fn fetch_youlyplus_mirror(server: &'static str, query: &YoulyPlusQuery) -> Option<Lyrics> {
    let url = format!("{server}/v2/lyrics/get");
    let response = crate::http::client()
        .get(&url)
        .query(&query.params())
        .header("User-Agent", "Nocturne/0.8.3")
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    parse_youlyplus_response(&response.json().await.ok()?)
}

async fn fetch_youlyplus_query(query: &YoulyPlusQuery) -> Option<Lyrics> {
    let mut requests = FuturesUnordered::new();
    for server in YOULYPLUS_SERVERS {
        requests.push(fetch_youlyplus_mirror(server, query));
    }

    let mut best = None;
    while let Some(result) = requests.next().await {
        if let Some(lyrics) = result {
            if lyrics_quality(&lyrics) == LyricsQuality::WordSynced {
                return Some(lyrics);
            }
            best = prefer_richer_lyrics(best, lyrics);
        }
    }
    best
}

async fn fetch_youlyplus_manual_query(query: &YoulyPlusQuery) -> Option<Lyrics> {
    let mut requests = FuturesUnordered::new();
    for server in YOULYPLUS_SERVERS.into_iter().take(3) {
        requests.push(fetch_youlyplus_mirror(server, query));
    }
    let mut best = None;
    while let Some(result) = requests.next().await {
        if let Some(lyrics) = result {
            if lyrics_quality(&lyrics) == LyricsQuality::WordSynced {
                return Some(lyrics);
            }
            best = prefer_richer_lyrics(best, lyrics);
        }
    }
    best
}

/// YouLyPlus KPoe API client. Mirrors race concurrently and the richest usable response wins.
async fn youlyplus_get(req: &LyricsRequest) -> Result<Option<Lyrics>, reqwest::Error> {
    let duration =
        req.duration.filter(|duration| *duration > 0.0).map(|duration| duration.round() as i64);
    let exact = YoulyPlusQuery {
        title: req.title.clone(),
        artist: req.artists.clone(),
        duration,
        album: req.album.clone(),
        video_id: (!req.video_id.is_empty()).then(|| req.video_id.clone()),
    };
    if let Some(lyrics) = fetch_youlyplus_query(&exact).await {
        return Ok(Some(lyrics));
    }

    let cleaned = YoulyPlusQuery {
        title: clean_lyrics_title(&req.title),
        artist: clean_lyrics_artist(&req.artists),
        ..exact.clone()
    };
    if (cleaned.title != exact.title || cleaned.artist != exact.artist)
        && !cleaned.title.is_empty()
        && !cleaned.artist.is_empty()
    {
        return Ok(fetch_youlyplus_query(&cleaned).await);
    }
    Ok(None)
}

/// Paxsenix provider (Apple Music TTML / Syllable-level word timings)
async fn itunes_song_search(req: &LyricsRequest, limit: usize) -> Vec<serde_json::Value> {
    let clean_title = clean_lyrics_title(&req.title);
    let clean_artist = clean_lyrics_artist(&req.artists);
    let term = format!("{clean_title} {clean_artist}");
    let search_url = format!(
        "https://itunes.apple.com/search?term={}&entity=song&limit={limit}",
        urlencoding::encode(term.trim())
    );
    let response: Option<serde_json::Value> = match crate::http::client()
        .get(&search_url)
        .header("User-Agent", "Mozilla/5.0")
        .timeout(Duration::from_secs(6))
        .send()
        .await
    {
        Ok(r) => r.json().await.ok(),
        _ => None,
    };

    response
        .and_then(|response| response.get("results").and_then(|value| value.as_array()).cloned())
        .unwrap_or_default()
}

fn json_id(value: Option<&serde_json::Value>) -> Option<String> {
    value.and_then(|value| {
        value
            .as_str()
            .map(str::to_owned)
            .or_else(|| value.as_i64().map(|number| number.to_string()))
            .or_else(|| value.as_u64().map(|number| number.to_string()))
    })
}

async fn paxsenix_lyrics_for_track(track_id: &str) -> Option<Lyrics> {
    let lyrics_url = format!("https://lyrics.paxsenix.org/apple-music/lyrics?id={track_id}");
    let lyrics: serde_json::Value = crate::http::client()
        .get(&lyrics_url)
        .header("User-Agent", "Nocturne/0.7.3")
        .timeout(Duration::from_secs(6))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;

    if let Some(ttml) = lyrics
        .get("ttmlContent")
        .and_then(|value| value.as_str())
        .filter(|text| !text.trim().is_empty())
    {
        if let Some(hit) = from_parsed("Paxsenix", parse_lrc_or_ttml(ttml)) {
            return Some(hit);
        }
    }
    if let Some(elrc) = lyrics
        .get("elrcMultiPerson")
        .or_else(|| lyrics.get("elrc"))
        .and_then(|value| value.as_str())
        .filter(|text| !text.trim().is_empty())
    {
        if let Some(hit) = from_parsed("Paxsenix", parse_lrc_or_ttml(elrc)) {
            return Some(hit);
        }
    }
    lyrics
        .get("plain")
        .and_then(|value| value.as_str())
        .filter(|text| !text.trim().is_empty())
        .and_then(|text| from_parsed("Paxsenix", parse_lrc_or_ttml(text)))
}

async fn paxsenix_get(req: &LyricsRequest) -> Result<Option<Lyrics>, reqwest::Error> {
    let results = itunes_song_search(req, 5).await;
    let hit = best_by_duration(req.duration, &results, |song| {
        song.get("trackTimeMillis").and_then(|value| value.as_f64()).map(|ms| ms / 1000.0)
    });
    let Some(track_id) = hit.and_then(|hit| json_id(hit.get("trackId"))) else {
        return Ok(None);
    };
    Ok(paxsenix_lyrics_for_track(&track_id).await)
}

struct CustomProviderHit {
    lyrics: Lyrics,
    metadata: CandidateMetadata,
}

fn custom_json_metadata(value: &serde_json::Value) -> CandidateMetadata {
    let value = value.get("data").filter(|data| data.is_object()).unwrap_or(value);
    let text = |keys: &[&str]| {
        keys.iter()
            .find_map(|key| value.get(*key).and_then(|value| value.as_str()))
            .map(str::to_owned)
    };
    let duration = value
        .get("duration")
        .or_else(|| value.get("durationSeconds"))
        .and_then(|value| value.as_f64())
        .or_else(|| value.get("durationMs").and_then(|value| value.as_f64()).map(|ms| ms / 1000.0));
    CandidateMetadata::canonical(
        text(&["trackName", "title", "song"]),
        text(&["artistName", "artist"]),
        text(&["albumName", "album"]),
        duration,
    )
}

/// Strips synthetic LOCAL:/SP: track IDs so local file paths are never sent to external lyrics servers.
fn public_video_id(id: &str) -> Option<&str> {
    let trimmed = id.trim();
    if trimmed.is_empty() || trimmed.starts_with("LOCAL:") || trimmed.starts_with("SP:") {
        None
    } else {
        Some(trimmed)
    }
}

async fn custom_provider_hit(
    provider: &CustomLyricProvider,
    req: &LyricsRequest,
) -> Result<Option<CustomProviderHit>, reqwest::Error> {
    let clean_title = clean_lyrics_title(&req.title);
    let clean_artist = clean_lyrics_artist(&req.artists);
    let dur_str = req.duration.map(|d| format!("{}", d.round() as i64)).unwrap_or_default();
    let encoded_vid = public_video_id(&req.video_id)
        .map(|v| urlencoding::encode(v).into_owned())
        .unwrap_or_default();

    let mut target_url = provider.url.clone();
    target_url = target_url.replace("{title}", &urlencoding::encode(&clean_title));
    target_url = target_url.replace("{artist}", &urlencoding::encode(&clean_artist));
    target_url = target_url.replace("{raw_title}", &urlencoding::encode(&req.title));
    target_url = target_url.replace("{raw_artist}", &urlencoding::encode(&req.artists));
    target_url = target_url.replace("{duration}", &dur_str);
    target_url = target_url.replace("{videoId}", &encoded_vid);
    target_url = target_url.replace("{video_id}", &encoded_vid);
    if let Some(alb) = &req.album {
        target_url = target_url.replace("{album}", &urlencoding::encode(alb));
    } else {
        target_url = target_url.replace("{album}", "");
    }

    let parsed = match reqwest::Url::parse(&target_url) {
        Ok(u) if matches!(u.scheme(), "http" | "https") && u.host_str().is_some() => u,
        _ => return Ok(None),
    };

    const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";
    let resp = match crate::http::client()
        .get(parsed)
        .header("User-Agent", BROWSER_UA)
        .timeout(Duration::from_secs(10))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r.text().await.unwrap_or_default(),
        _ => return Ok(None),
    };

    if resp.trim().is_empty() {
        return Ok(None);
    }

    match provider.format.to_lowercase().as_str() {
        "lrclib" | "json" => {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&resp) {
                let lrc_str = v
                    .get("syncedLyrics")
                    .or_else(|| v.get("ttml"))
                    .or_else(|| v.get("lyrics"))
                    .or_else(|| v.get("plainLyrics"))
                    .or_else(|| v.get("lrc"))
                    .and_then(|x| x.as_str());
                if let Some(lrc) = lrc_str {
                    return Ok(from_parsed(&provider.name, parse_lrc_or_ttml(lrc)).map(|lyrics| {
                        CustomProviderHit { lyrics, metadata: custom_json_metadata(&v) }
                    }));
                }
                return Ok(from_parsed(&provider.name, parse_lrc_or_ttml(&resp)).map(|lyrics| {
                    CustomProviderHit { lyrics, metadata: custom_json_metadata(&v) }
                }));
            }
        }
        "ttml" | "xml" => {
            return Ok(from_parsed(&provider.name, parse_ttml_aaml(&resp)).map(|lyrics| {
                CustomProviderHit { lyrics, metadata: CandidateMetadata::default() }
            }));
        }
        _ => {
            return Ok(from_parsed(&provider.name, parse_lrc_or_ttml(&resp)).map(|lyrics| {
                CustomProviderHit { lyrics, metadata: CandidateMetadata::default() }
            }));
        }
    }
    Ok(None)
}

pub async fn custom_provider_get(
    provider: &CustomLyricProvider,
    req: &LyricsRequest,
) -> Result<Option<Lyrics>, reqwest::Error> {
    Ok(custom_provider_hit(provider, req).await?.map(|hit| hit.lyrics))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricCandidate {
    pub id: String,
    pub source: String,
    /// Canonical title supplied by the provider. `None` means the provider did not return it.
    pub title: Option<String>,
    /// Canonical artist supplied by the provider. `None` means the provider did not return it.
    pub artist: Option<String>,
    pub album: Option<String>,
    /// Track duration in seconds.
    pub duration: Option<f64>,
    pub synced: bool,
    pub has_words: bool,
    pub lyrics: Lyrics,
}

#[derive(Debug, Clone, Default)]
struct CandidateMetadata {
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    duration: Option<f64>,
}

impl CandidateMetadata {
    fn canonical(
        title: Option<String>,
        artist: Option<String>,
        album: Option<String>,
        duration: Option<f64>,
    ) -> Self {
        let present = |value: Option<String>| value.filter(|value| !value.trim().is_empty());
        Self {
            title: present(title),
            artist: present(artist),
            album: present(album),
            duration: duration.filter(|duration| duration.is_finite() && *duration > 0.0),
        }
    }
}

fn rank_candidate_metadata(
    req: &LyricsRequest,
    metadata: &CandidateMetadata,
) -> Option<MetadataRank> {
    let mut rank =
        rank_provider_metadata(req, metadata.title.as_deref(), metadata.artist.as_deref())?;
    if let (Some(query_album), Some(candidate_album)) = (&req.album, &metadata.album) {
        let album = compare_metadata_field(query_album, Some(candidate_album));
        rank.score += if album.exact {
            4.0
        } else if album.contains_all {
            2.0
        } else {
            0.0
        };
    }
    Some(rank)
}

fn select_relevant_metadata<T>(
    req: &LyricsRequest,
    items: Vec<T>,
    limit: usize,
    metadata: impl Fn(&T) -> CandidateMetadata,
) -> Vec<(T, CandidateMetadata)> {
    let mut ranked: Vec<_> = items
        .into_iter()
        .filter_map(|item| {
            let metadata = metadata(&item);
            rank_candidate_metadata(req, &metadata).map(|rank| {
                let distance = match (req.duration, metadata.duration) {
                    (Some(query), Some(candidate)) if query > 0.0 => (query - candidate).abs(),
                    (Some(query), None) if query > 0.0 => f64::INFINITY,
                    _ => 0.0,
                };
                (rank, distance, item, metadata)
            })
        })
        .collect();
    ranked.sort_by(|(left, left_distance, _, _), (right, right_distance, _, _)| {
        right
            .tier
            .cmp(&left.tier)
            .then_with(|| right.score.total_cmp(&left.score))
            .then_with(|| left_distance.total_cmp(right_distance))
    });

    let mut seen = std::collections::HashSet::new();
    ranked
        .into_iter()
        .filter_map(|(_, _, item, metadata)| {
            let key = format!(
                "{}\u{1f}|{}\u{1f}|{}\u{1f}|{:?}",
                normalize_search_text(metadata.title.as_deref().unwrap_or_default()),
                normalize_search_text(metadata.artist.as_deref().unwrap_or_default()),
                normalize_search_text(metadata.album.as_deref().unwrap_or_default()),
                metadata.duration
            );
            seen.insert(key).then_some((item, metadata))
        })
        .take(limit)
        .collect()
}

#[derive(Debug)]
struct RankedCandidate {
    candidate: LyricCandidate,
    metadata_rank: MetadataRank,
    duration_distance: f64,
    quality: LyricsQuality,
    provider_priority: usize,
    provider_key: String,
}

fn rank_candidate(
    req: &LyricsRequest,
    id: String,
    source: String,
    provider_key: String,
    provider_priority: usize,
    metadata: CandidateMetadata,
    lyrics: Lyrics,
) -> Option<RankedCandidate> {
    let has_metadata = metadata.title.is_some() || metadata.artist.is_some();
    let metadata_rank = if has_metadata {
        rank_candidate_metadata(req, &metadata)?
    } else {
        MetadataRank { tier: 0, score: 0.0 }
    };
    let duration_distance = match (req.duration, metadata.duration) {
        (Some(query), Some(candidate)) if query > 0.0 => (query - candidate).abs(),
        (Some(query), None) if query > 0.0 => f64::INFINITY,
        _ => 0.0,
    };
    let quality = lyrics_quality(&lyrics);
    let has_words = quality == LyricsQuality::WordSynced;
    Some(RankedCandidate {
        candidate: LyricCandidate {
            id,
            source,
            title: metadata.title,
            artist: metadata.artist,
            album: metadata.album,
            duration: metadata.duration,
            synced: lyrics.synced,
            has_words,
            lyrics,
        },
        metadata_rank,
        duration_distance,
        quality,
        provider_priority,
        provider_key,
    })
}

fn finish_ranked_candidates(mut candidates: Vec<RankedCandidate>) -> Vec<LyricCandidate> {
    // A two-point score band treats tiny fuzzy-match differences as equivalent while
    // preserving relevance tiers and meaningful album/version evidence.
    let metadata_confidence = |rank: &MetadataRank| (rank.score / 2.0).floor() as i64;
    let duration_confidence = |distance: f64| {
        if distance <= 2.0 {
            3
        } else if distance <= 5.0 {
            2
        } else if distance <= 10.0 {
            1
        } else {
            0
        }
    };
    candidates.sort_by(|left, right| {
        right
            .metadata_rank
            .tier
            .cmp(&left.metadata_rank.tier)
            .then_with(|| {
                metadata_confidence(&right.metadata_rank)
                    .cmp(&metadata_confidence(&left.metadata_rank))
            })
            .then_with(|| {
                duration_confidence(right.duration_distance)
                    .cmp(&duration_confidence(left.duration_distance))
            })
            .then_with(|| right.quality.cmp(&left.quality))
            .then_with(|| right.metadata_rank.score.total_cmp(&left.metadata_rank.score))
            .then_with(|| left.duration_distance.total_cmp(&right.duration_distance))
            .then_with(|| left.provider_priority.cmp(&right.provider_priority))
            .then_with(|| left.candidate.id.cmp(&right.candidate.id))
    });

    let mut seen = std::collections::HashSet::new();
    candidates
        .into_iter()
        .filter_map(|ranked| {
            let candidate = ranked.candidate;
            let key = format!(
                "{}\u{1f}|{}\u{1f}|{}\u{1f}|{}\u{1f}|{:?}",
                ranked.provider_key,
                normalize_search_text(candidate.title.as_deref().unwrap_or_default()),
                normalize_search_text(candidate.artist.as_deref().unwrap_or_default()),
                normalize_search_text(candidate.album.as_deref().unwrap_or_default()),
                candidate.duration
            );
            seen.insert(key).then_some(candidate)
        })
        .collect()
}

fn lrclib_metadata(track: &LrclibTrack) -> CandidateMetadata {
    CandidateMetadata::canonical(
        track.track_name.clone(),
        track.artist_name.clone(),
        track.album_name.clone(),
        track.duration,
    )
}

fn itunes_metadata(item: &serde_json::Value) -> CandidateMetadata {
    CandidateMetadata::canonical(
        item.get("trackName").and_then(|value| value.as_str()).map(str::to_owned),
        item.get("artistName").and_then(|value| value.as_str()).map(str::to_owned),
        item.get("collectionName").and_then(|value| value.as_str()).map(str::to_owned),
        item.get("trackTimeMillis").and_then(|value| value.as_f64()).map(|ms| ms / 1000.0),
    )
}

fn qqmusic_metadata(item: &serde_json::Value) -> CandidateMetadata {
    let artist = item.get("singer").and_then(|value| value.as_array()).map(|singers| {
        singers
            .iter()
            .filter_map(|singer| singer.get("name").and_then(|value| value.as_str()))
            .collect::<Vec<_>>()
            .join(", ")
    });
    CandidateMetadata::canonical(
        item.get("songname").and_then(|value| value.as_str()).map(str::to_owned),
        artist,
        item.get("albumname").and_then(|value| value.as_str()).map(str::to_owned),
        item.get("interval").and_then(|value| value.as_f64()),
    )
}

fn kugou_metadata(item: &serde_json::Value) -> CandidateMetadata {
    CandidateMetadata::canonical(
        item.get("SongName").and_then(|value| value.as_str()).map(str::to_owned),
        item.get("SingerName").and_then(|value| value.as_str()).map(str::to_owned),
        item.get("AlbumName").and_then(|value| value.as_str()).map(str::to_owned),
        item.get("Duration").and_then(|value| value.as_f64()),
    )
}

fn youlyplus_metadata(item: &YoulyPlusCatalogItem) -> CandidateMetadata {
    CandidateMetadata::canonical(
        Some(item.title.clone()),
        Some(item.artist.clone()),
        item.album.clone(),
        item.duration_seconds(),
    )
}

fn youtube_music_metadata(item: &innertube::SongItem) -> CandidateMetadata {
    CandidateMetadata::canonical(
        Some(item.title.clone()),
        Some(item.artists.clone()),
        item.album.clone(),
        item.duration.as_deref().and_then(duration_str_secs),
    )
}

async fn youtube_music_manual_lyrics(state: &AppState, video_id: &str) -> Option<Lyrics> {
    let metadata_client = state.clients.get(innertube::METADATA_CLIENT)?;
    let next = state.it.next(metadata_client, Some(video_id), None).await.ok()?;
    let browse_id = next.lyrics_browse_id?;
    if let Some(client) = state.clients.get(innertube::LYRICS_TIMED_CLIENT) {
        if let Ok(lines) = state.it.lyrics_timed(client, &browse_id).await {
            if !lines.is_empty() {
                return Some(Lyrics {
                    source: "YouTube Music".into(),
                    synced: true,
                    instrumental: false,
                    lines: lines
                        .into_iter()
                        .map(|line| LyricLine::simple(Some(line.time_ms), line.text))
                        .collect(),
                    ..Default::default()
                });
            }
        }
    }
    let plain = state.it.lyrics_plain(metadata_client, &browse_id).await.ok()??;
    plain_from_text(Some(&plain.text), "YouTube Music")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricsUpdatedEvent {
    pub video_id: String,
    pub lyrics: Lyrics,
}

fn manual_search_request(
    title: String,
    artist: String,
    album: Option<String>,
    duration: Option<f64>,
) -> LyricsRequest {
    LyricsRequest { video_id: String::new(), title, artists: artist, album, duration }
}

#[derive(Debug, Clone)]
enum ManualSearchProvider {
    Limusic,
    BetterLyrics,
    YouLyPlus,
    Unison,
    Amll,
    KaraokeMugen,
    Paxsenix,
    Lrclib,
    YouTubeMusic,
    Qq,
    Kugou,
    Custom(CustomLyricProvider),
}

impl ManualSearchProvider {
    #[cfg(test)]
    fn key(&self) -> &str {
        match self {
            Self::Limusic => "limusic",
            Self::BetterLyrics => "betterlyrics",
            Self::YouLyPlus => "youlyplus",
            Self::Unison => "unison",
            Self::Amll => "amll",
            Self::KaraokeMugen => "karaokemugen",
            Self::Paxsenix => "paxsenix",
            Self::Lrclib => "lrclib",
            Self::YouTubeMusic => "ytm",
            Self::Qq => "qq",
            Self::Kugou => "kugou",
            Self::Custom(provider) => &provider.id,
        }
    }
}

fn manual_search_providers(
    provider_order: &[String],
    custom_providers: Vec<CustomLyricProvider>,
) -> Vec<(ManualSearchProvider, usize)> {
    let mut providers = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut customs: Vec<_> =
        custom_providers.into_iter().filter(|provider| provider.enabled).collect();

    for (priority, configured) in provider_order.iter().enumerate() {
        let key = configured.trim().to_ascii_lowercase();
        if key.is_empty() || !seen.insert(key.clone()) {
            continue;
        }
        let provider = match key.as_str() {
            "limusic" => Some(ManualSearchProvider::Limusic),
            "betterlyrics" => Some(ManualSearchProvider::BetterLyrics),
            "youlyplus" => Some(ManualSearchProvider::YouLyPlus),
            "unison" => Some(ManualSearchProvider::Unison),
            "amll" => Some(ManualSearchProvider::Amll),
            "karaokemugen" => Some(ManualSearchProvider::KaraokeMugen),
            "paxsenix" => Some(ManualSearchProvider::Paxsenix),
            "lrclib" => Some(ManualSearchProvider::Lrclib),
            "ytm" => Some(ManualSearchProvider::YouTubeMusic),
            "qq" => Some(ManualSearchProvider::Qq),
            "kugou" => Some(ManualSearchProvider::Kugou),
            _ => customs
                .iter()
                .position(|provider| provider.id.eq_ignore_ascii_case(&key))
                .map(|index| ManualSearchProvider::Custom(customs.remove(index))),
        };
        if let Some(provider) = provider {
            providers.push((provider, priority));
        }
    }

    let custom_priority = provider_order.len();
    for (offset, provider) in customs.into_iter().enumerate() {
        providers.push((ManualSearchProvider::Custom(provider), custom_priority + offset));
    }
    providers
}

async fn search_manual_provider(
    state: &AppState,
    req: &LyricsRequest,
    provider: ManualSearchProvider,
    provider_priority: usize,
) -> Vec<RankedCandidate> {
    let mut candidates = Vec::new();

    match provider {
        ManualSearchProvider::Limusic => {
            if let Ok(Some(lyrics)) = limusic_get(req).await {
                if let Some(candidate) = rank_candidate(
                    req,
                    "limusic-community".into(),
                    "Limusic".into(),
                    "limusic".into(),
                    provider_priority,
                    CandidateMetadata::default(),
                    lyrics,
                ) {
                    candidates.push(candidate);
                }
            }
        }
        ManualSearchProvider::BetterLyrics => {
            if !req.title.trim().is_empty() && !req.artists.trim().is_empty() {
                if let Ok(Some(lyrics)) = betterlyrics_get(req).await {
                    if let Some(candidate) = rank_candidate(
                        req,
                        "betterlyrics-exact".into(),
                        "Better Lyrics".into(),
                        "betterlyrics".into(),
                        provider_priority,
                        CandidateMetadata::default(),
                        lyrics,
                    ) {
                        candidates.push(candidate);
                    }
                }
            }
        }
        ManualSearchProvider::YouLyPlus => {
            let youly_items = search_youlyplus_catalog(req).await;
            let mut added_catalogue = false;
            for (index, (item, metadata)) in
                select_relevant_metadata(req, youly_items, 2, youlyplus_metadata)
                    .into_iter()
                    .enumerate()
            {
                let query = YoulyPlusQuery {
                    title: item.title.clone(),
                    artist: item.artist.clone(),
                    duration: item.duration_seconds().map(|duration| duration.round() as i64),
                    album: item.album.clone(),
                    video_id: None,
                };
                if let Some(lyrics) = fetch_youlyplus_manual_query(&query).await {
                    let suffix = item.isrc.clone().unwrap_or_else(|| index.to_string());
                    if let Some(candidate) = rank_candidate(
                        req,
                        format!("youlyplus-{suffix}"),
                        "YouLyPlus".into(),
                        "youlyplus".into(),
                        provider_priority,
                        metadata,
                        lyrics,
                    ) {
                        candidates.push(candidate);
                        added_catalogue = true;
                    }
                }
            }
            if !added_catalogue && !req.title.trim().is_empty() && !req.artists.trim().is_empty() {
                if let Ok(Some(lyrics)) = youlyplus_get(req).await {
                    if let Some(candidate) = rank_candidate(
                        req,
                        "youlyplus-exact".into(),
                        "YouLyPlus".into(),
                        "youlyplus".into(),
                        provider_priority,
                        CandidateMetadata::default(),
                        lyrics,
                    ) {
                        candidates.push(candidate);
                    }
                }
            }
        }
        ManualSearchProvider::Unison => {
            if let Ok(hits) = unison_search_candidates(req).await {
                for hit in hits {
                    let metadata = CandidateMetadata::canonical(
                        hit.title,
                        hit.artist,
                        hit.album,
                        hit.duration,
                    );
                    if let Some(candidate) = rank_candidate(
                        req,
                        hit.id,
                        hit.source,
                        "unison".into(),
                        provider_priority,
                        metadata,
                        hit.lyrics,
                    ) {
                        candidates.push(candidate);
                    }
                }
            }
        }
        ManualSearchProvider::Amll => match amll_search_at(AMLL_ROOT, req, false).await {
            Ok(items) => {
                for item in amll_manual_items(req, items) {
                    match amll_get_at(AMLL_ROOT, item.id).await {
                        Ok(Some(resolved)) => match amll_lyrics(&resolved) {
                            Ok(lyrics) => {
                                let metadata = amll_metadata(req, &resolved);
                                if let Some(candidate) = rank_candidate(
                                    req,
                                    format!("amll-{}", resolved.id),
                                    AMLL_SOURCE.into(),
                                    "amll".into(),
                                    provider_priority,
                                    metadata,
                                    lyrics,
                                ) {
                                    candidates.push(candidate);
                                }
                            }
                            Err(error) => tracing::warn!(%error, "manual AMLL TTML failed"),
                        },
                        Ok(None) => {}
                        Err(error) => tracing::warn!(%error, "manual AMLL get failed"),
                    }
                }
            }
            Err(error) => tracing::warn!(%error, "manual AMLL search failed"),
        },
        ManualSearchProvider::KaraokeMugen => {
            if let Some(filter) = karaoke_mugen_search_filter(req, false) {
                match karaoke_mugen_search_at(KARAOKE_MUGEN_ROOT, filter).await {
                    Ok(items) => {
                        let mut gets = FuturesUnordered::new();
                        for item in karaoke_mugen_manual_items(req, items) {
                            gets.push(async move {
                                karaoke_mugen_get_at(KARAOKE_MUGEN_ROOT, &item.kid).await
                            });
                        }
                        while let Some(result) = gets.next().await {
                            match result {
                                Ok(Some(response)) => {
                                    if let Some(rank) =
                                        karaoke_mugen_manual_rank(req, &response.metadata)
                                    {
                                        let item = response.metadata.clone();
                                        match karaoke_mugen_lyrics(response) {
                                            Ok(lyrics) => candidates.push(karaoke_mugen_candidate(
                                                req,
                                                &item,
                                                rank,
                                                lyrics,
                                                provider_priority,
                                            )),
                                            Err(error) => {
                                                tracing::warn!(%error, "manual Karaoke Mugen lyrics failed")
                                            }
                                        }
                                    }
                                }
                                Ok(None) => {}
                                Err(error) => {
                                    tracing::warn!(%error, "manual Karaoke Mugen get failed")
                                }
                            }
                        }
                    }
                    Err(error) => tracing::warn!(%error, "manual Karaoke Mugen search failed"),
                }
            }
        }
        ManualSearchProvider::Paxsenix => {
            for (item, metadata) in
                select_relevant_metadata(req, itunes_song_search(req, 10).await, 2, itunes_metadata)
            {
                let Some(track_id) = json_id(item.get("trackId")) else {
                    continue;
                };
                let Some(lyrics) = paxsenix_lyrics_for_track(&track_id).await else {
                    continue;
                };
                if let Some(candidate) = rank_candidate(
                    req,
                    format!("paxsenix-{track_id}"),
                    "Paxsenix".into(),
                    "paxsenix".into(),
                    provider_priority,
                    metadata,
                    lyrics,
                ) {
                    candidates.push(candidate);
                }
            }
        }
        ManualSearchProvider::Lrclib => {
            if let Ok(items) = lrclib_manual_search(req).await {
                for (item, metadata) in select_relevant_metadata(
                    req,
                    items,
                    MANUAL_PROVIDER_CANDIDATE_LIMIT,
                    lrclib_metadata,
                ) {
                    let id = item.id.unwrap_or_default();
                    if let Some(lyrics) = lrclib_to_lyrics(&item) {
                        if let Some(candidate) = rank_candidate(
                            req,
                            format!("lrclib-{id}"),
                            "LRCLIB".into(),
                            "lrclib".into(),
                            provider_priority,
                            metadata,
                            lyrics,
                        ) {
                            candidates.push(candidate);
                        }
                    }
                }
            }
        }
        ManualSearchProvider::Qq => {
            for (item, metadata) in
                select_relevant_metadata(req, qqmusic_search(req).await, 2, qqmusic_metadata)
            {
                let Some(mid) = item.get("songmid").and_then(|value| value.as_str()) else {
                    continue;
                };
                let Some(lyrics) = qqmusic_lyrics_for_mid(mid).await else {
                    continue;
                };
                if let Some(candidate) = rank_candidate(
                    req,
                    format!("qq-{mid}"),
                    "QQ Music".into(),
                    "qq".into(),
                    provider_priority,
                    metadata,
                    lyrics,
                ) {
                    candidates.push(candidate);
                }
            }
        }
        ManualSearchProvider::Kugou => {
            for (item, metadata) in
                select_relevant_metadata(req, kugou_search(req).await, 2, kugou_metadata)
            {
                let Some(hash) = item.get("FileHash").and_then(|value| value.as_str()) else {
                    continue;
                };
                let Some(lyrics) = kugou_lyrics_for_hash(hash).await else {
                    continue;
                };
                if let Some(candidate) = rank_candidate(
                    req,
                    format!("kugou-{hash}"),
                    "Kugou".into(),
                    "kugou".into(),
                    provider_priority,
                    metadata,
                    lyrics,
                ) {
                    candidates.push(candidate);
                }
            }
        }
        ManualSearchProvider::YouTubeMusic => {
            if let Some(client) = state.clients.get(innertube::METADATA_CLIENT) {
                let query =
                    format!("{} {}", req.title.trim(), req.artists.trim()).trim().to_owned();
                if let Ok(search) = state.it.search_songs(client, &query).await {
                    for (item, metadata) in
                        select_relevant_metadata(req, search.items, 2, youtube_music_metadata)
                    {
                        let Some(lyrics) = youtube_music_manual_lyrics(state, &item.video_id).await
                        else {
                            continue;
                        };
                        if let Some(candidate) = rank_candidate(
                            req,
                            format!("ytm-{}", item.video_id),
                            "YouTube Music".into(),
                            "ytm".into(),
                            provider_priority,
                            metadata,
                            lyrics,
                        ) {
                            candidates.push(candidate);
                        }
                    }
                }
            }
        }
        ManualSearchProvider::Custom(provider) => {
            if !req.title.trim().is_empty() && !req.artists.trim().is_empty() {
                if let Ok(Some(hit)) = custom_provider_hit(&provider, req).await {
                    if let Some(candidate) = rank_candidate(
                        req,
                        format!("custom-{}", provider.id),
                        provider.name,
                        provider.id,
                        provider_priority,
                        hit.metadata,
                        hit.lyrics,
                    ) {
                        candidates.push(candidate);
                    }
                }
            }
        }
    }

    candidates
}

pub async fn search_all_lyrics(
    state: &AppState,
    title: String,
    artist: String,
    album: Option<String>,
    duration: Option<f64>,
    video_id: Option<String>,
) -> Vec<LyricCandidate> {
    let mut req = manual_search_request(title, artist, album, duration);
    if let Some(vid) = video_id.filter(|v| !v.trim().is_empty()) {
        req.video_id = vid;
    }
    if req.title.trim().is_empty() && req.artists.trim().is_empty() {
        return Vec::new();
    }

    // The saved provider order is also the enabled-provider list. Build tasks only for those
    // providers, then poll every provider concurrently so one slow catalogue cannot serialize the
    // entire discovery request.
    let provider_order = resolve_providers(&state.db);
    let providers = manual_search_providers(&provider_order, get_custom_providers(&state.db));
    let mut searches = FuturesUnordered::new();
    for (provider, priority) in providers {
        searches.push(search_manual_provider(state, &req, provider, priority));
    }

    let mut candidates = Vec::new();
    while let Some(mut provider_candidates) = searches.next().await {
        candidates.append(&mut provider_candidates);
    }
    finish_ranked_candidates(candidates)
}

fn persist_selected_lyrics(db: &crate::db::Db, video_id: &str, lyrics: &Lyrics) -> bool {
    if !positive_lyrics_cache_allowed(lyrics) {
        return false;
    }
    let Some(json) = serialize_cached_lyrics(lyrics) else {
        return false;
    };
    db.put_lyrics(video_id, Some(&json), now_secs());
    true
}

pub fn apply_selected_lyrics(state: &AppState, video_id: String, lyrics: Lyrics) {
    if positive_lyrics_cache_allowed(&lyrics)
        && !persist_selected_lyrics(&state.db, &video_id, &lyrics)
    {
        return;
    }
    let payload = LyricsUpdatedEvent { video_id, lyrics };
    let _ = state.app.emit("lyrics-updated", &payload);
}

/// How far a search hit's length may sit from the track we're actually playing. Same tolerance the
/// LRCLIB search above uses, for the same reason.
const MATCH_TOLERANCE_SECS: f64 = 5.0;

/// Pick the search hit closest in length to what we're playing, rejecting anything further off than
/// `MATCH_TOLERANCE_SECS`.
///
/// The providers below rank remixes, live cuts and radio edits right next to the original
/// (Kugou's top hit for "Shape of You" is a 263s edit of a 233s song), so taking whatever came back
/// first plays lyrics seconds out of step with the audio. Closest-match rather than
/// first-within-tolerance matters: the remix is often inside the window too, and only the distance
/// separates it from the real cut.
///
/// With no length on our side there is nothing to check, so the first hit stands. A candidate whose
/// own length is missing ranks last but is not dropped — if a provider renames the field we want
/// degraded matching, not a provider that silently returns nothing.
fn best_by_duration<T>(
    ours: Option<f64>,
    cands: &[T],
    secs: impl Fn(&T) -> Option<f64>,
) -> Option<&T> {
    let Some(ours) = ours.filter(|d| *d > 0.0) else {
        return cands.first();
    };
    cands
        .iter()
        .map(|c| (secs(c).map_or(f64::INFINITY, |d| (d - ours).abs()), c))
        .filter(|(d, _)| *d <= MATCH_TOLERANCE_SECS || d.is_infinite())
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, c)| c)
}

/// QQ Music provider
async fn qqmusic_search(req: &LyricsRequest) -> Vec<serde_json::Value> {
    let query = format!("{} {}", req.title, req.artists);
    let search_url = format!(
        "https://c.y.qq.com/soso/fcgi-bin/client_search_cp?w={}&format=json",
        urlencoding::encode(&query)
    );
    let resp: serde_json::Value = match crate::http::client()
        .get(&search_url)
        .header("User-Agent", LRCLIB_UA)
        .header("Referer", "https://y.qq.com/")
        .timeout(Duration::from_secs(8))
        .send()
        .await
    {
        Ok(r) => match r.json().await {
            Ok(j) => j,
            Err(_) => return Vec::new(),
        },
        Err(_) => return Vec::new(),
    };
    resp.pointer("/data/song/list").and_then(|v| v.as_array()).cloned().unwrap_or_default()
}

async fn qqmusic_lyrics_for_mid(mid: &str) -> Option<Lyrics> {
    let lyric_url = format!(
        "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg?songmid={mid}&format=json&nobase64=1"
    );
    let response: serde_json::Value = crate::http::client()
        .get(&lyric_url)
        .header("User-Agent", LRCLIB_UA)
        .header("Referer", "https://y.qq.com/")
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;

    let mut lyric_raw = response.get("lyric").and_then(|value| value.as_str()).unwrap_or("");
    let decoded;
    if let Ok(bytes) = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, lyric_raw)
    {
        if let Ok(text) = String::from_utf8(bytes) {
            decoded = text;
            lyric_raw = &decoded;
        }
    }
    from_parsed("QQ Music", parse_lrc_or_ttml(lyric_raw))
}

async fn qqmusic_get(req: &LyricsRequest) -> Result<Option<Lyrics>, reqwest::Error> {
    let songs = qqmusic_search(req).await;
    // QQ reports track length in whole seconds, as `interval`.
    let hit = best_by_duration(req.duration, &songs, |song| song.get("interval")?.as_f64());
    let Some(mid) = hit.and_then(|s| s.get("songmid")).and_then(|v| v.as_str()) else {
        return Ok(None);
    };
    Ok(qqmusic_lyrics_for_mid(mid).await)
}

/// Kugou provider
async fn kugou_search(req: &LyricsRequest) -> Vec<serde_json::Value> {
    let query = format!("{} {}", req.title, req.artists);
    let search_url = format!(
        "https://songsearch.kugou.com/song_search_v2?keyword={}&page=1&pagesize=5",
        urlencoding::encode(&query)
    );
    let resp: serde_json::Value =
        match crate::http::client().get(&search_url).timeout(Duration::from_secs(8)).send().await {
            Ok(r) => match r.json().await {
                Ok(j) => j,
                Err(_) => return Vec::new(),
            },
            Err(_) => return Vec::new(),
        };
    resp.pointer("/data/lists").and_then(|v| v.as_array()).cloned().unwrap_or_default()
}

async fn kugou_lyrics_for_hash(hash: &str) -> Option<Lyrics> {
    let krc_url = format!("https://krcs.kugou.com/search?ver=1&man=yes&client=mobi&hash={hash}");
    let search: serde_json::Value = crate::http::client()
        .get(&krc_url)
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    let id = search.pointer("/candidates/0/id").and_then(|value| value.as_str())?;
    let access_key = search.pointer("/candidates/0/accesskey").and_then(|value| value.as_str())?;
    let download_url = format!(
        "https://lyrics.kugou.com/download?ver=1&client=pc&id={id}&accesskey={access_key}&fmt=lrc"
    );
    let download: serde_json::Value = crate::http::client()
        .get(&download_url)
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    let content = download.get("content").and_then(|value| value.as_str()).unwrap_or("");
    let bytes = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, content).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    from_parsed("Kugou", parse_lrc_or_ttml(&text))
}

async fn kugou_get(req: &LyricsRequest) -> Result<Option<Lyrics>, reqwest::Error> {
    let songs = kugou_search(req).await;
    // Kugou reports track length in whole seconds, as `Duration`.
    let hit = best_by_duration(req.duration, &songs, |song| song.get("Duration")?.as_f64());
    let Some(h) = hit.and_then(|s| s.get("FileHash")).and_then(|v| v.as_str()) else {
        return Ok(None);
    };
    Ok(kugou_lyrics_for_hash(h).await)
}

// --- TTML / AAML / eLRC Parsing & LRCMux ----------------------------------------------------

fn parse_time_val(v: &serde_json::Value) -> Option<u64> {
    if let Some(f) = v.as_f64() {
        if f < 500.0 {
            Some((f * 1000.0) as u64)
        } else {
            Some(f as u64)
        }
    } else if let Some(u) = v.as_u64() {
        if u < 500 {
            Some(u * 1000)
        } else {
            Some(u)
        }
    } else if let Some(s) = v.as_str() {
        if let Ok(f) = s.parse::<f64>() {
            if f < 500.0 {
                Some((f * 1000.0) as u64)
            } else {
                Some(f as u64)
            }
        } else {
            None
        }
    } else {
        None
    }
}

fn parse_lrc_or_ttml(text: &str) -> Vec<LyricLine> {
    let trimmed = text.trim();

    // 1. JSON Array / KPOE / LyricsPlus format
    if (trimmed.starts_with('[') || trimmed.starts_with('{'))
        && (trimmed.contains("\"text\"")
            || trimmed.contains("\"time\"")
            || trimmed.contains("\"words\"")
            || trimmed.contains("\"start\"")
            || trimmed.contains("\"startTime\""))
    {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
            let mut out = Vec::new();
            let arr_opt = val
                .as_array()
                .or_else(|| val.get("lyrics").and_then(|v| v.as_array()))
                .or_else(|| val.get("lines").and_then(|v| v.as_array()))
                .or_else(|| val.get("element").and_then(|v| v.as_array()));
            if let Some(arr) = arr_opt {
                for item in arr {
                    let line_text = item
                        .get("text")
                        .or_else(|| item.get("words"))
                        .or_else(|| item.get("line"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let time_val = item
                        .get("time")
                        .or_else(|| item.get("startTime"))
                        .or_else(|| item.get("start"))
                        .or_else(|| item.get("t"))
                        .and_then(parse_time_val);

                    // Parse inner word array if present
                    let mut words = Vec::new();
                    if let Some(w_arr) = item.get("words").and_then(|v| v.as_array()) {
                        for w in w_arr {
                            let w_text = w
                                .get("text")
                                .or_else(|| w.get("word"))
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            let w_start = w
                                .get("startTime")
                                .or_else(|| w.get("start"))
                                .or_else(|| w.get("time"))
                                .and_then(parse_time_val)
                                .or(time_val);
                            let w_end = w
                                .get("endTime")
                                .or_else(|| w.get("end"))
                                .and_then(parse_time_val)
                                .or_else(|| w_start.map(|s| s + 500));
                            if let (Some(b), Some(e)) = (w_start, w_end) {
                                words.push(LyricWord { text: w_text, start_ms: b, end_ms: e });
                            }
                        }
                    }

                    if !line_text.is_empty() || time_val.is_some() {
                        out.push(LyricLine {
                            time_ms: time_val,
                            end_time_ms: None,
                            text: line_text,
                            words: if !words.is_empty() { Some(words) } else { None },
                            translation: None,
                            romanized: None,
                            romanized_words: None,
                            agent: item
                                .get("agent")
                                .and_then(|v| v.as_str())
                                .map(|s| s.trim().to_owned())
                                .filter(|s| !s.is_empty()),
                        });
                    }
                }
                if !out.is_empty() {
                    out.sort_by_key(|l| l.time_ms);
                    return out;
                }
            }
        }
    }

    // 2. TTML / AAML XML
    if trimmed.starts_with('<') || trimmed.contains("<p ") || trimmed.contains("<tt") {
        let ttml_lines = parse_ttml_aaml(trimmed);
        if !ttml_lines.is_empty() {
            return ttml_lines;
        }
    }

    // 3. LRC / eLRC
    let lrc_lines = parse_elrc(text);
    if !lrc_lines.is_empty() {
        return lrc_lines;
    }

    // A leading bracketed phrase is ordinary text when it cannot be an XML opening tag.
    // Do not turn valid-looking HTML/XML error documents into plain lyrics.
    if let Some((opening, _)) = trimmed.strip_prefix('<').and_then(|rest| rest.split_once('>')) {
        let opening_name = opening.split_whitespace().next().unwrap_or_default();
        let opening_local_name = opening_name.rsplit(':').next().unwrap_or_default();
        if opening.split_whitespace().count() > 1
            && !opening.contains(['=', '/', '<'])
            && !opening.starts_with(['!', '?'])
            && !matches!(
                opening_local_name.to_ascii_lowercase().as_str(),
                "tt" | "html" | "head" | "body" | "p" | "div" | "span" | "error" | "response"
            )
        {
            return text
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(|line| LyricLine::simple(None, line.to_owned()))
                .collect();
        }
    }
    Vec::new()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TtmlAuxRole {
    Translation,
    Romanization,
    Background,
    RubyAnnotation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TtmlSpanKind {
    Main,
    Auxiliary { role: TtmlAuxRole, root: bool },
}

#[derive(Debug)]
struct TtmlSpanFrame {
    kind: TtmlSpanKind,
    start_ms: Option<u64>,
    end_ms: Option<u64>,
    duration_ms: Option<u64>,
    order: usize,
    has_timed_descendant: bool,
    text_start: usize,
    text: String,
}

#[derive(Debug)]
struct TtmlPendingWord {
    text: String,
    start_ms: Option<u64>,
    end_ms: Option<u64>,
    duration_ms: Option<u64>,
    order: usize,
}

#[derive(Debug)]
struct TtmlLineBuilder {
    start_ms: Option<u64>,
    end_ms: Option<u64>,
    text: String,
    words: Vec<TtmlPendingWord>,
    translations: Vec<String>,
    agent: Option<String>,
}

fn ttml_attribute(element: &BytesStart<'_>, local_name: &[u8]) -> Option<String> {
    element
        .attributes()
        .with_checks(false)
        .filter_map(Result::ok)
        .find(|attribute| attribute.key.local_name().as_ref() == local_name)
        .and_then(|attribute| attribute.unescape_value().ok().map(|value| value.into_owned()))
}

fn valid_ttml_element(element: &BytesStart<'_>, resolver: &NamespaceResolver) -> bool {
    if matches!(resolver.resolve_element(element.name()).0, ResolveResult::Unknown(_)) {
        return false;
    }
    for attribute in element.attributes() {
        let Ok(attribute) = attribute else { return false };
        if attribute.unescape_value().is_err() {
            return false;
        }
        if attribute.key.as_ref() != b"xmlns"
            && !attribute.key.as_ref().starts_with(b"xmlns:")
            && matches!(resolver.resolve_attribute(attribute.key).0, ResolveResult::Unknown(_))
        {
            return false;
        }
    }
    true
}

fn ttml_namespaced_attribute(
    element: &BytesStart<'_>,
    resolver: &NamespaceResolver,
    namespace: &[u8],
    local_name: &[u8],
) -> Option<String> {
    element.attributes().with_checks(false).filter_map(Result::ok).find_map(|attribute| {
        let (resolved, local) = resolver.resolve_attribute(attribute.key);
        (local.as_ref() == local_name
            && matches!(resolved, ResolveResult::Bound(uri) if uri.as_ref() == namespace))
        .then(|| attribute.unescape_value().ok().map(|value| value.into_owned()))
        .flatten()
    })
}

fn ttml_aux_role(element: &BytesStart<'_>, resolver: &NamespaceResolver) -> Option<TtmlAuxRole> {
    const TTM_NAMESPACE: &[u8] = b"http://www.w3.org/ns/ttml#metadata";
    const TTS_NAMESPACE: &[u8] = b"http://www.w3.org/ns/ttml#styling";
    let role = ttml_namespaced_attribute(element, resolver, TTM_NAMESPACE, b"role")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let auxiliary = match role.as_str() {
        "x-translation" | "translation" => Some(TtmlAuxRole::Translation),
        "x-roman" | "x-romanization" | "roman" | "romanization" => Some(TtmlAuxRole::Romanization),
        "x-bg" | "x-background" | "background" => Some(TtmlAuxRole::Background),
        _ => None,
    };
    auxiliary.or_else(|| {
        let ruby = ttml_namespaced_attribute(element, resolver, TTS_NAMESPACE, b"ruby")?;
        matches!(ruby.as_str(), "text" | "textContainer").then_some(TtmlAuxRole::RubyAnnotation)
    })
}

fn append_ttml_text(target: &mut String, text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    if text.chars().all(char::is_whitespace) {
        // A literal inline space separates adjacent spans. Formatting indentation does not.
        if text.contains(['\n', '\r', '\t']) {
            return false;
        }
        target.push_str(text);
        return true;
    }
    if text.contains(['\n', '\r', '\t']) {
        let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
        target.push_str(&normalized);
    } else {
        target.push_str(text);
    }
    true
}

fn decoded_ttml_text(text: &quick_xml::events::BytesText<'_>) -> Option<String> {
    let decoded = text.xml_content().ok()?;
    quick_xml::escape::unescape(&decoded).ok().map(|value| value.into_owned())
}

fn decoded_ttml_reference(reference: &quick_xml::events::BytesRef<'_>) -> Option<String> {
    if let Some(value) = reference.resolve_char_ref().ok().flatten() {
        return Some(value.to_string());
    }

    match reference.decode().ok()?.as_ref() {
        "amp" => Some("&".to_owned()),
        "lt" => Some("<".to_owned()),
        "gt" => Some(">".to_owned()),
        "quot" => Some("\"".to_owned()),
        "apos" => Some("'".to_owned()),
        _ => None,
    }
}

fn append_ttml_content(
    text: &str,
    line: &mut TtmlLineBuilder,
    spans: &mut [TtmlSpanFrame],
    current_role: Option<TtmlAuxRole>,
) {
    match current_role {
        Some(TtmlAuxRole::Translation) => {
            if let Some(translation) = spans.iter_mut().rev().find(|span| {
                matches!(
                    span.kind,
                    TtmlSpanKind::Auxiliary { role: TtmlAuxRole::Translation, root: true }
                )
            }) {
                append_ttml_text(&mut translation.text, text);
            }
        }
        Some(_) => {}
        None => {
            let appended = append_ttml_text(&mut line.text, text);
            if !appended {
                return;
            }
            if text.chars().all(char::is_whitespace)
                && (spans.is_empty() || spans.last().is_some_and(|span| span.has_timed_descendant))
            {
                // TTML permits the separator between two spans to live outside both spans. Keep
                // that space on the preceding token so the existing renderer preserves it.
                if let Some(word) = line.words.last_mut() {
                    word.text.push_str(text);
                }
            }
        }
    }
}

fn resolved_ttml_words(
    mut words: Vec<TtmlPendingWord>,
    line_end: Option<u64>,
    line_text: &str,
) -> Option<Vec<LyricWord>> {
    words.sort_by_key(|word| word.order);
    let mut resolved = Vec::new();
    for (index, word) in words.iter().enumerate() {
        let start = word.start_ms?;
        let end = word
            .end_ms
            .filter(|end| *end > start)
            .or_else(|| {
                word.duration_ms
                    .and_then(|duration| start.checked_add(duration))
                    .filter(|end| *end > start)
            })
            .or_else(|| {
                words.get(index + 1).and_then(|next| next.start_ms).filter(|next| *next > start)
            })
            .or_else(|| {
                (index + 1 == words.len()).then_some(line_end).flatten().filter(|end| *end > start)
            });
        let Some(end_ms) = end else {
            // The renderer displays words instead of line text whenever any words exist. A
            // partly timed line would hide its untimed token, so retain the whole line as text.
            return None;
        };
        resolved.push(LyricWord { text: word.text.clone(), start_ms: start, end_ms });
    }
    if resolved.iter().map(|word| word.text.as_str()).collect::<String>().trim() != line_text {
        return None;
    }
    (!resolved.is_empty()).then_some(resolved)
}

/// Structurally parse TTML / Apple Music AAML into the current main-vocal lyric model.
///
/// Auxiliary translation spans are mapped to `LyricLine::translation`; romanization,
/// background-vocal, and Ruby-annotation structures are intentionally ignored until the public
/// model can represent them. Unknown roles remain main lyrics.
fn parse_ttml_aaml(xml: &str) -> Vec<LyricLine> {
    const TTML_NAMESPACE: &[u8] = b"http://www.w3.org/ns/ttml";
    let mut reader = NsReader::from_str(xml);
    reader.config_mut().trim_text(false);

    let mut lines = Vec::new();
    let mut element_names: Vec<Vec<u8>> = Vec::new();
    let mut element_roles: Vec<Option<TtmlAuxRole>> = Vec::new();
    let mut span_frames: Vec<TtmlSpanFrame> = Vec::new();
    let mut line: Option<TtmlLineBuilder> = None;
    let mut head_depth = 0usize;
    let mut span_order = 0usize;
    let mut root_seen = false;
    let mut root_closed = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) => {
                if !valid_ttml_element(&element, reader.resolver()) {
                    return Vec::new();
                }
                let name = element.local_name();
                let name = name.as_ref();
                if element_names.is_empty() {
                    let root_namespace = match reader.resolver().resolve_element(element.name()).0 {
                        ResolveResult::Unbound => true,
                        ResolveResult::Bound(uri) => uri.as_ref() == TTML_NAMESPACE,
                        ResolveResult::Unknown(_) => false,
                    };
                    if root_seen || name != b"tt" || !root_namespace {
                        return Vec::new();
                    }
                    root_seen = true;
                }
                let parent_role = element_roles.last().copied().flatten();
                let role = parent_role.or_else(|| ttml_aux_role(&element, reader.resolver()));

                if name == b"head" {
                    head_depth += 1;
                } else if name == b"p" && line.is_some() {
                    return Vec::new();
                } else if name == b"p" && head_depth == 0 && line.is_none() && role.is_none() {
                    line = Some(TtmlLineBuilder {
                        start_ms: ttml_attribute(&element, b"begin")
                            .as_deref()
                            .and_then(parse_ttml_time),
                        end_ms: ttml_attribute(&element, b"end")
                            .as_deref()
                            .and_then(parse_ttml_time),
                        text: String::new(),
                        words: Vec::new(),
                        translations: Vec::new(),
                        agent: ttml_attribute(&element, b"agent")
                            .map(|s| s.trim().to_owned())
                            .filter(|s| !s.is_empty()),
                    });
                    span_frames.clear();
                    span_order = 0;
                } else if name == b"span" {
                    if line.is_some() {
                        let kind = if let Some(role) = role {
                            TtmlSpanKind::Auxiliary { role, root: parent_role != Some(role) }
                        } else {
                            TtmlSpanKind::Main
                        };
                        span_frames.push(TtmlSpanFrame {
                            kind,
                            start_ms: ttml_attribute(&element, b"begin")
                                .as_deref()
                                .and_then(parse_ttml_time),
                            end_ms: ttml_attribute(&element, b"end")
                                .as_deref()
                                .and_then(parse_ttml_time),
                            duration_ms: ttml_attribute(&element, b"dur")
                                .as_deref()
                                .and_then(parse_ttml_time),
                            order: span_order,
                            has_timed_descendant: false,
                            text_start: line.as_ref().map_or(0, |line| line.text.len()),
                            text: String::new(),
                        });
                        span_order += 1;
                    }
                } else if name == b"br" {
                    if let Some(line) = line.as_mut() {
                        append_ttml_content(" ", line, &mut span_frames, role);
                    }
                }
                element_names.push(element.name().as_ref().to_vec());
                element_roles.push(role);
            }
            Ok(Event::Empty(element)) => {
                if !valid_ttml_element(&element, reader.resolver()) {
                    return Vec::new();
                }
                if element_names.is_empty() {
                    let root_namespace = match reader.resolver().resolve_element(element.name()).0 {
                        ResolveResult::Unbound => true,
                        ResolveResult::Bound(uri) => uri.as_ref() == TTML_NAMESPACE,
                        ResolveResult::Unknown(_) => false,
                    };
                    if root_seen || element.local_name().as_ref() != b"tt" || !root_namespace {
                        return Vec::new();
                    }
                    root_seen = true;
                    root_closed = true;
                }
                if element.local_name().as_ref() == b"p" && line.is_some() {
                    return Vec::new();
                }
                if element.local_name().as_ref() == b"br" {
                    if let Some(line) = line.as_mut() {
                        let parent_role = element_roles.last().copied().flatten();
                        let role =
                            parent_role.or_else(|| ttml_aux_role(&element, reader.resolver()));
                        append_ttml_content(" ", line, &mut span_frames, role);
                    }
                }
            }
            Ok(Event::Text(text)) => {
                let Some(text) = decoded_ttml_text(&text) else { return Vec::new() };
                if element_names.is_empty() && !text.trim().is_empty() {
                    return Vec::new();
                }
                if let Some(line) = line.as_mut() {
                    let role = element_roles.last().copied().flatten();
                    append_ttml_content(&text, line, &mut span_frames, role);
                }
            }
            Ok(Event::GeneralRef(reference)) => {
                let Some(text) = decoded_ttml_reference(&reference) else { return Vec::new() };
                if element_names.is_empty() && !text.trim().is_empty() {
                    return Vec::new();
                }
                if let Some(line) = line.as_mut() {
                    let role = element_roles.last().copied().flatten();
                    append_ttml_content(&text, line, &mut span_frames, role);
                }
            }
            Ok(Event::CData(text)) => {
                let Ok(text) = text.xml_content() else { return Vec::new() };
                if element_names.is_empty() && !text.trim().is_empty() {
                    return Vec::new();
                }
                if let Some(line) = line.as_mut() {
                    let role = element_roles.last().copied().flatten();
                    append_ttml_content(&text, line, &mut span_frames, role);
                }
            }
            Ok(Event::End(element)) => {
                if element_names.pop().as_deref() != Some(element.name().as_ref()) {
                    return Vec::new();
                }
                let name = element.local_name();
                let name = name.as_ref();
                if name == b"span" {
                    if let (Some(line), Some(span)) = (line.as_mut(), span_frames.pop()) {
                        match span.kind {
                            TtmlSpanKind::Main => {
                                let main_text =
                                    line.text.get(span.text_start..).unwrap_or_default();
                                let timed_main = span.has_timed_descendant
                                    || (span.start_ms.is_some() && !main_text.trim().is_empty());
                                if timed_main {
                                    for parent in span_frames
                                        .iter_mut()
                                        .filter(|parent| parent.kind == TtmlSpanKind::Main)
                                    {
                                        parent.has_timed_descendant = true;
                                    }
                                }
                                if !span.has_timed_descendant && !main_text.trim().is_empty() {
                                    if span.start_ms.is_some()
                                        || !span_frames.iter().any(|parent| {
                                            parent.kind == TtmlSpanKind::Main
                                                && parent.start_ms.is_some()
                                        })
                                    {
                                        line.words.push(TtmlPendingWord {
                                            text: main_text.to_owned(),
                                            start_ms: span.start_ms,
                                            end_ms: span.end_ms,
                                            duration_ms: span.duration_ms,
                                            order: span.order,
                                        });
                                    }
                                }
                            }
                            TtmlSpanKind::Auxiliary {
                                role: TtmlAuxRole::Translation,
                                root: true,
                            } => {
                                let translation = span.text.trim().to_owned();
                                if !translation.is_empty() {
                                    line.translations.push(translation);
                                }
                            }
                            _ => {}
                        }
                    }
                } else if name == b"p" {
                    span_frames.clear();
                    if let Some(line) = line.take() {
                        let text = line.text.trim().to_owned();
                        if !text.is_empty() || line.start_ms.is_some() {
                            let words = resolved_ttml_words(line.words, line.end_ms, &text);
                            lines.push(LyricLine {
                                time_ms: line.start_ms,
                                end_time_ms: line.end_ms,
                                text,
                                words,
                                translation: line.translations.into_iter().next(),
                                romanized: None,
                                romanized_words: None,
                                agent: line.agent,
                            });
                        }
                    }
                } else if name == b"head" {
                    head_depth = head_depth.saturating_sub(1);
                }
                element_roles.pop();
                if element_names.is_empty() {
                    root_closed = true;
                }
            }
            Ok(Event::Eof) => {
                if !root_seen
                    || !root_closed
                    || !element_names.is_empty()
                    || line.is_some()
                    || !span_frames.is_empty()
                {
                    return Vec::new();
                }
                break;
            }
            Err(_) => return Vec::new(),
            _ => {}
        }
    }

    lines.sort_by_key(|line| line.time_ms);
    lines
}

/// Enhanced LRC parser (line timestamps + word inline timestamp tags)
fn parse_elrc(lrc: &str) -> Vec<LyricLine> {
    let mut base_lines = parse_lrc(lrc);
    for i in 0..base_lines.len() {
        let next_line_start = base_lines.get(i + 1).and_then(|line| line.time_ms);
        let line = &mut base_lines[i];
        if line.text.contains('<') {
            let mut words = Vec::new();
            let mut text_buf = String::new();
            let mut current_word: Option<(u64, String)> = None;

            let mut pos = 0;
            let text_bytes = line.text.as_bytes();
            while pos < text_bytes.len() {
                if text_bytes[pos] == b'<' {
                    if let Some(end_idx) = line.text[pos..].find('>') {
                        let tag = &line.text[pos + 1..pos + end_idx];
                        if let Some(w_ms) = parse_lrc_time(tag) {
                            // An inline timestamp starts the text after it, so it also supplies the
                            // deterministic end boundary for the preceding token.
                            if let Some((start_ms, text)) = current_word.take() {
                                if !text.is_empty() {
                                    words.push(LyricWord {
                                        text,
                                        start_ms,
                                        end_ms: w_ms.max(start_ms),
                                    });
                                }
                            }
                            current_word = Some((w_ms, String::new()));
                            pos += end_idx + 1;
                            continue;
                        }
                    }
                }
                // `pos` is a BYTE offset, so step by the character's own width. Indexing it as a
                // char offset silently mangles every non-ASCII line (and the CJK providers below
                // are where word timings mostly come from). Every other jump above lands on an
                // ASCII `<`/`>`, so slicing here is always on a char boundary.
                let ch = line.text[pos..].chars().next().unwrap_or(' ');
                text_buf.push(ch);
                if let Some((_, text)) = &mut current_word {
                    text.push(ch);
                }
                pos += ch.len_utf8();
            }

            if let Some((start_ms, text)) = current_word {
                if !text.is_empty() {
                    // eLRC has no closing tag for the final token. Use only a real boundary the
                    // parsed line set already supplies; otherwise keep a safe zero-length tail.
                    let end_ms = line
                        .end_time_ms
                        .filter(|end| *end >= start_ms)
                        .or_else(|| next_line_start.filter(|end| *end >= start_ms))
                        .unwrap_or(start_ms);
                    words.push(LyricWord { text, start_ms, end_ms });
                }
            }

            if !words.is_empty() {
                line.text = text_buf.trim().to_string();
                line.words = Some(words);
            }
        }
    }
    base_lines
}

/// LRCMux multiplexer: merges line lyrics with word timing or translations
#[cfg(test)]
fn lrc_mux(mut primary: Vec<LyricLine>, word_source: Vec<LyricLine>) -> Vec<LyricLine> {
    if word_source.is_empty() {
        return primary;
    }
    for p in &mut primary {
        let Some(p_time) = p.time_ms else {
            continue;
        };
        let best = word_source.iter().find(|ws| {
            if let Some(ws_time) = ws.time_ms {
                (p_time as i64 - ws_time as i64).abs() <= 800
            } else {
                false
            }
        });
        if let Some(ws) = best {
            if p.words.is_none() && ws.words.is_some() {
                p.words = ws.words.clone();
            }
            if p.translation.is_none() && ws.translation.is_some() {
                p.translation = ws.translation.clone();
            }
            if p.end_time_ms.is_none() && ws.end_time_ms.is_some() {
                p.end_time_ms = ws.end_time_ms;
            }
        }
    }
    primary
}

fn parse_ttml_time(s: &str) -> Option<u64> {
    let s = s.trim();
    if let Some(rest) = s.strip_suffix("ms") {
        return rest.parse::<u64>().ok();
    }
    if let Some(rest) = s.strip_suffix('s') {
        let secs: f64 = rest.parse().ok()?;
        return ttml_seconds_to_ms(secs);
    }
    if s.contains(':') {
        let parts: Vec<&str> = s.split(':').collect();
        if parts.len() == 3 {
            let h: u64 = parts[0].parse().ok()?;
            let m: u64 = parts[1].parse().ok()?;
            let secs: f64 = parts[2].parse().ok()?;
            let base = h.checked_mul(3600)?.checked_add(m.checked_mul(60)?)?;
            return ttml_seconds_to_ms(base as f64 + secs);
        } else if parts.len() == 2 {
            let m: u64 = parts[0].parse().ok()?;
            let secs: f64 = parts[1].parse().ok()?;
            let base = m.checked_mul(60)?;
            return ttml_seconds_to_ms(base as f64 + secs);
        }
    }
    let secs: f64 = s.parse().ok()?;
    ttml_seconds_to_ms(secs)
}

fn ttml_seconds_to_ms(seconds: f64) -> Option<u64> {
    let milliseconds = seconds * 1000.0;
    (milliseconds.is_finite() && milliseconds >= 0.0 && milliseconds <= u64::MAX as f64)
        .then_some(milliseconds as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn karaoke_mugen_fixture(lines: serde_json::Value) -> Lyrics {
        // The live GET has an array of parsed lines; legacy `subfile` is not required.
        let song: KaraokeMugenParsedSong = serde_json::from_value(serde_json::json!({
            "kid": "synthetic-kid", "lyrics_infos": [{"filename": "synthetic.ass"}],
            "lyrics": lines
        }))
        .unwrap();
        convert_karaoke_mugen_lyrics(song).unwrap()
    }

    #[test]
    fn karaoke_mugen_parsed_k_syllables_preserve_text_and_centiseconds() {
        // Small synthetic counterpart of the observed array/fullText/{k} GET shape.
        let lyrics = karaoke_mugen_fixture(serde_json::json!([{
            "start": 10.0, "end": 10.9, "text": "Bright stars shine!",
            "fullText": [
                {"text": "Bright ", "tags": [{"k": 40}], "drawing": []},
                {"text": "stars", "tags": [{"k": 30}], "drawing": []},
                {"text": " shine!", "tags": [{"k": 20}], "drawing": []}
            ]
        }]));
        let line = &lyrics.lines[0];
        assert_eq!((line.time_ms, line.end_time_ms), (Some(10_000), Some(10_900)));
        assert_eq!(line.text, "Bright stars shine!"); // `text` and `fullText` are not doubled.
        let words = line.words.as_ref().unwrap();
        assert_eq!(words.len(), 3);
        assert_eq!((words[0].start_ms, words[0].end_ms), (10_000, 10_400));
        assert_eq!((words[1].start_ms, words[1].end_ms), (10_400, 10_700));
        assert_eq!((words[2].start_ms, words[2].end_ms), (10_700, 10_900));
        assert_eq!(words.iter().map(|word| word.text.as_str()).collect::<String>(), line.text);
        assert!(lyrics.synced);
        assert!(has_genuine_word_timings(&lyrics));
    }

    #[test]
    fn karaoke_mugen_parsed_kf_upper_k_and_ko_keep_unicode_and_punctuation() {
        let lyrics = karaoke_mugen_fixture(serde_json::json!([{
            "start": 12.25, "end": 13.25, "text": "unused fallback",
            "fullText": [
                {"text": "日", "tags": [{"kf": 20}]},
                {"text": "本 ", "tags": [{"K": 30}]},
                {"text": "語！", "tags": [{"ko": 25}]},
                {"text": "안녕", "tags": [{"k": 25}]}
            ]
        }]));
        let line = &lyrics.lines[0];
        assert_eq!(line.text, "日本 語！안녕");
        assert_eq!((line.time_ms, line.end_time_ms), (Some(12_250), Some(13_250)));
        let words = line.words.as_ref().unwrap();
        assert_eq!(
            words.iter().map(|word| (word.start_ms, word.end_ms)).collect::<Vec<_>>(),
            vec![(12_250, 12_450), (12_450, 12_750), (12_750, 13_000), (13_000, 13_250)]
        );
        assert_eq!(words.iter().map(|word| word.text.as_str()).collect::<String>(), line.text);
        assert!(has_genuine_word_timings(&lyrics));
    }

    #[test]
    fn karaoke_mugen_whitespace_segments_preserve_display_text_without_quality_credit() {
        let lyrics = karaoke_mugen_fixture(serde_json::json!([{
            "start": 1.0, "end": 1.7, "text": "A B",
            "fullText": [
                {"text": "", "tags": [{"k": 10}]},
                {"text": "", "tags": [{"c": "red"}]},
                {"text": "A", "tags": [{"k": 20}]},
                {"text": " ", "tags": [{"k": 0}]},
                {"text": "B", "tags": [{"kf": 40}]}
            ]
        }]));
        let line = &lyrics.lines[0];
        assert_eq!(line.text, "A B");
        let words = line.words.as_ref().unwrap();
        assert_eq!(words.len(), 3);
        assert_eq!(words.iter().map(|word| word.text.as_str()).collect::<String>(), "A B");
        assert_eq!((words[0].start_ms, words[0].end_ms), (1_100, 1_300));
        assert_eq!((words[1].start_ms, words[1].end_ms), (1_300, 1_300));
        assert_eq!((words[2].start_ms, words[2].end_ms), (1_300, 1_700));
        let quality = provider_word_quality(&lyrics);
        assert_eq!(quality.valid_tokens, 2);
        assert_eq!(quality.timed_text_chars, 2);
        assert!(has_genuine_word_timings(&lyrics));
    }

    #[test]
    fn karaoke_mugen_whitespace_does_not_promote_a_single_timed_token() {
        let lyrics = karaoke_mugen_fixture(serde_json::json!([{
            "start": 1.0, "end": 1.4, "text": "A ",
            "fullText": [
                {"text": "A", "tags": [{"k": 20}]},
                {"text": " ", "tags": [{"k": 20}]}
            ]
        }]));
        let line = &lyrics.lines[0];
        assert_eq!(line.text, "A ");
        assert_eq!(
            line.words.as_ref().unwrap().iter().map(|word| word.text.as_str()).collect::<String>(),
            "A "
        );
        assert_eq!(provider_word_quality(&lyrics).valid_tokens, 1);
        assert!(!has_genuine_word_timings(&lyrics));
    }

    #[test]
    fn karaoke_mugen_mixed_timed_and_untimed_text_falls_back_as_a_whole_line() {
        let lyrics = karaoke_mugen_fixture(serde_json::json!([{
            "start": 2.0, "end": 3.0, "text": "A and B",
            "fullText": [
                {"text": "A", "tags": [{"k": 20}]},
                {"text": " and ", "tags": []},
                {"text": "B", "tags": [{"k": 20}]}
            ]
        }]));
        let line = &lyrics.lines[0];
        assert_eq!(line.text, "A and B");
        assert_eq!((line.time_ms, line.end_time_ms), (Some(2_000), Some(3_000)));
        assert!(line.words.is_none());
        assert!(!has_genuine_word_timings(&lyrics));
    }

    #[test]
    fn karaoke_mugen_unreliable_segments_fall_back_to_line_sync() {
        let bad_parts = [
            serde_json::json!([{"text":"A","tags":[{"k":0}]}]),
            serde_json::json!([{"text":"A","tags":[{"k":-2}]}]),
            serde_json::json!([{"text":"A","tags":[{"k":"bad"}]}]),
            serde_json::json!([{"text":"A","tags":[{"unknown":40}]}]),
            serde_json::json!([{"text":"A","tags":[]}]),
            serde_json::json!([{"text":"A"}]),
            serde_json::json!([{"text":"A","tags":[{"k":101}]}]),
            serde_json::json!([{"text":"A","tags":[{"kt":10},{"k":20}]}]),
            serde_json::json!([{"text":"A","tags":[{"k":20}],"drawing":["shape"]}]),
            serde_json::json!([{"tags":[{"k":20}]}]),
        ];
        for (index, full_text) in bad_parts.into_iter().enumerate() {
            let lyrics = karaoke_mugen_fixture(serde_json::json!([{
                "start": 2.0, "end": 3.0, "text": "Fallback line", "fullText": full_text
            }]));
            let line = &lyrics.lines[0];
            assert_eq!(line.text, if index == 9 { "Fallback line" } else { "A" });
            assert_eq!((line.time_ms, line.end_time_ms), (Some(2_000), Some(3_000)));
            assert!(line.words.is_none());
            assert!(!has_genuine_word_timings(&lyrics));
        }
    }

    #[test]
    fn karaoke_mugen_line_only_overlap_comments_and_markers() {
        let lyrics = karaoke_mugen_fixture(serde_json::json!([
            {"start": 3.0, "end": 5.0, "text": "First line"},
            {"start": 4.0, "end": 6.0, "text": "Second line", "fullText": []},
            {"start": 4.0, "end": 5.0, "text": "hidden", "comment": true},
            {"start": 4.0, "end": 5.0, "text": "hidden", "eventType": "Comment"},
            {"start": 6.0, "end": 7.0, "text": "[Instrumental]", "instrumental": true, "fullText": [
                {"text": "[Instru", "tags": [{"k": 50}]},
                {"text": "mental]", "tags": [{"k": 50}]}
            ]}
        ]));
        assert_eq!(lyrics.lines.len(), 3);
        assert_eq!(
            (lyrics.lines[0].time_ms, lyrics.lines[0].end_time_ms),
            (Some(3_000), Some(5_000))
        );
        assert_eq!(
            (lyrics.lines[1].time_ms, lyrics.lines[1].end_time_ms),
            (Some(4_000), Some(6_000))
        );
        assert!(lyrics.lines.iter().all(|line| line.words.is_none()));
        assert!(!has_genuine_word_timings(&lyrics));
    }

    #[test]
    fn karaoke_mugen_literal_instrumental_text_keeps_structured_timing() {
        let lyrics = karaoke_mugen_fixture(serde_json::json!([{
            "start": 1.0, "end": 2.0, "text": "instrumental",
            "fullText": [
                {"text": "instru", "tags": [{"k": 50}]},
                {"text": "mental", "tags": [{"k": 50}]}
            ]
        }]));
        assert_eq!(lyrics.lines[0].text, "instrumental");
        assert_eq!(lyrics.lines[0].words.as_ref().unwrap().len(), 2);
        assert!(has_genuine_word_timings(&lyrics));
    }

    #[test]
    fn karaoke_mugen_bad_line_bounds_never_make_invalid_words() {
        let lyrics = karaoke_mugen_fixture(serde_json::json!([
            {"start": 8.0, "end": 7.0, "text": "Backwards", "fullText": [
                {"text": "Back", "tags": [{"k": 40}]}, {"text": "wards", "tags": [{"k": 40}]}
            ]},
            {"start": -1.0, "end": 2.0, "text": "Bad start"},
            {"start": 1000000.0, "end": 1000001.0, "text": "Huge start"}
        ]));
        assert_eq!(lyrics.lines[0].time_ms, Some(8_000));
        assert_eq!(lyrics.lines[0].end_time_ms, None);
        assert!(lyrics.lines[0].words.is_none());
        assert!(lyrics.lines[1].time_ms.is_none());
        assert!(lyrics.lines[2].time_ms.is_none());
        assert!(lyrics.lines.iter().all(|line| line.words.is_none()));
    }

    const KARAOKE_MUGEN_TEST_KID: &str = "c970d6d1-f485-4001-8d89-7bdd8f06a294";

    fn karaoke_mugen_request(title: &str, artist: &str) -> LyricsRequest {
        LyricsRequest {
            video_id: String::new(),
            title: title.into(),
            artists: artist.into(),
            album: None,
            duration: None,
        }
    }

    fn karaoke_mugen_test_item(kid: &str, title: &str, singer: &str) -> KaraokeMugenCatalogItem {
        serde_json::from_value(serde_json::json!({
            "kid": kid,
            "titles": {"eng": title},
            "singers": [{"name": singer}],
            "duration": 232,
            "lyrics_infos": [{"filename": "song.ass"}]
        }))
        .unwrap()
    }

    #[test]
    fn karaoke_mugen_live_style_search_schema_and_metadata() {
        let payload: KaraokeMugenSearchResponse = serde_json::from_value(serde_json::json!({
            "infos": {"count": 1, "from": 0, "to": 1},
            "i18n": {},
            "content": [{
                "kid": KARAOKE_MUGEN_TEST_KID,
                "titles": {"eng": "With Glory I Shall Fall", "jpn": "栄光の歌"},
                "titles_default_language": "eng",
                "titles_aliases": ["Glory Shall Fall"],
                "singers": [{"name": "Thena A"}],
                "series": [{"name": "Wuthering Waves"}],
                "franchises": [{"name": "Wuthering"}],
                "langs": [{"name": "eng"}],
                "songtypes": [{"name": "IN"}],
                "origins": [{"name": "Video Game"}],
                "platforms": null,
                "authors": [{"name": "Evolto"}],
                "versions": null,
                "year": 2025,
                "duration": 232,
                "lyrics_infos": [{"default": true, "version": "Default", "filename": "song.ass"}]
            }]
        }))
        .unwrap();
        let item = &payload.content[0];
        assert_eq!(item.kid, KARAOKE_MUGEN_TEST_KID);
        assert_eq!(item.titles["eng"], "With Glory I Shall Fall");
        assert_eq!(item.titles_aliases, ["Glory Shall Fall"]);
        assert_eq!(item.singers[0].name, "Thena A");
        assert_eq!(item.series[0].name, "Wuthering Waves");
        assert_eq!(item.franchises[0].name, "Wuthering");
        assert_eq!(item.duration, Some(232.0));
        let metadata = karaoke_mugen_metadata(
            &karaoke_mugen_request("With Glory I Shall Fall", "Thena A"),
            item,
        );
        assert_eq!(metadata.title.as_deref(), Some("With Glory I Shall Fall"));
        assert_eq!(metadata.artist.as_deref(), Some("Thena A"));
        assert_eq!(metadata.album, None);
        assert_eq!(metadata.duration, Some(232.0));
        let omitted: KaraokeMugenSearchResponse = serde_json::from_value(serde_json::json!({
            "content": [{"kid": KARAOKE_MUGEN_TEST_KID, "titles": {"eng": "Title"},
                "titles_aliases": null, "series": null, "singers": null, "lyrics_infos": null}]
        }))
        .unwrap();
        assert!(omitted.content[0].singers.is_empty());
        assert!(karaoke_mugen_validate_metadata(&omitted.content[0]).is_ok());
    }

    #[test]
    fn karaoke_mugen_automatic_requires_exact_title_alias_and_singer() {
        let req = karaoke_mugen_request("With Glory I Shall Fall", "Thena A");
        let mut exact =
            karaoke_mugen_test_item(KARAOKE_MUGEN_TEST_KID, "With Glory I Shall Fall", "Thena A");
        exact.series = vec![KaraokeMugenTag { name: "Wuthering Waves".into(), aliases: vec![] }];
        assert_eq!(karaoke_mugen_automatic_id(&req, vec![exact.clone()]), Some(exact.kid.clone()));
        let mut alias = exact.clone();
        alias.titles = [("jpn".into(), "栄光の歌".into())].into();
        alias.titles_aliases = vec!["With Glory I Shall Fall".into()];
        assert_eq!(karaoke_mugen_automatic_id(&req, vec![alias]), Some(exact.kid.clone()));
        let mut weak = exact.clone();
        weak.titles = [("eng".into(), "With Glory".into())].into();
        assert_eq!(karaoke_mugen_automatic_id(&req, vec![weak]), None);
        let mut same_series = exact.clone();
        same_series.titles = [("eng".into(), "Different song".into())].into();
        assert_eq!(karaoke_mugen_automatic_id(&req, vec![same_series]), None);
        let mut wrong_singer = exact.clone();
        wrong_singer.singers =
            vec![KaraokeMugenTag { name: "Other Singer".into(), aliases: vec![] }];
        assert_eq!(karaoke_mugen_automatic_id(&req, vec![wrong_singer]), None);
        assert_eq!(
            karaoke_mugen_automatic_id(
                &karaoke_mugen_request("With Glory", "Wuthering Waves"),
                vec![exact]
            ),
            None
        );
    }

    #[test]
    fn karaoke_mugen_automatic_matches_complete_artist_components() {
        let item =
            karaoke_mugen_test_item(KARAOKE_MUGEN_TEST_KID, "With Glory I Shall Fall", "Thena A");
        for artists in [
            "Thena A, Another Artist & Third Singer",
            "Thena A feat. Another Artist",
            "Thena A featuring Another Artist",
            "Thena A ft. Another Artist",
            "Thena A x Another Artist",
            "Thena A × Another Artist",
            "Thena A; Another Artist",
        ] {
            let req = karaoke_mugen_request("With Glory I Shall Fall", artists);
            assert!(karaoke_mugen_automatic_matches(&req, &item), "{artists}");
            assert_eq!(
                karaoke_mugen_automatic_id(&req, vec![item.clone()]),
                Some(item.kid.clone())
            );
        }

        let waves = karaoke_mugen_test_item(KARAOKE_MUGEN_TEST_KID, "Song", "Wuthering Waves");
        assert!(!karaoke_mugen_automatic_matches(&karaoke_mugen_request("Song", "Wave"), &waves));
        let vision = karaoke_mugen_test_item(KARAOKE_MUGEN_TEST_KID, "Song", "VISION SOUND");
        assert!(!karaoke_mugen_automatic_matches(
            &karaoke_mugen_request("Song", "Vision"),
            &vision
        ));
    }

    #[test]
    fn karaoke_mugen_context_requires_title_duration_and_unique_row() {
        let mut item =
            karaoke_mugen_test_item(KARAOKE_MUGEN_TEST_KID, "With Glory I Shall Fall", "Thena A");
        item.series = vec![KaraokeMugenTag { name: "Wuthering Waves".into(), aliases: vec![] }];
        item.franchises = vec![KaraokeMugenTag { name: "Wuthering".into(), aliases: vec![] }];

        let mut req = karaoke_mugen_request("With Glory I Shall Fall", "Wuthering Waves");
        assert_eq!(karaoke_mugen_automatic_id(&req, vec![item.clone()]), None);
        req.duration = Some(232.0);
        assert_eq!(karaoke_mugen_automatic_id(&req, vec![item.clone()]), Some(item.kid.clone()));
        assert_eq!(karaoke_mugen_metadata(&req, &item).artist.as_deref(), Some("Thena A"));

        req.title = "Another song".into();
        assert_eq!(karaoke_mugen_automatic_id(&req, vec![item.clone()]), None);
        req.title = "With Glory I Shall Fall".into();
        req.artists = "Unrelated studio".into();
        assert_eq!(karaoke_mugen_automatic_id(&req, vec![item.clone()]), None);
        req.artists = "Wuthering Waves".into();
        req.duration = Some(250.0);
        assert_eq!(karaoke_mugen_automatic_id(&req, vec![item.clone()]), None);
        req.duration = Some(232.0);

        let mut another = item.clone();
        another.kid = "00000000-0000-0000-0000-000000000002".into();
        assert_eq!(karaoke_mugen_automatic_id(&req, vec![item, another]), None);
    }

    #[test]
    fn karaoke_mugen_automatic_rejects_ambiguous_versions_without_distinct_duration() {
        let req = karaoke_mugen_request("WHITE NIGHT", "Jake Miller");
        let first = karaoke_mugen_test_item(
            "00000000-0000-0000-0000-000000000001",
            "WHITE NIGHT",
            "Jake Miller",
        );
        let mut second = karaoke_mugen_test_item(
            "00000000-0000-0000-0000-000000000002",
            "WHITE NIGHT",
            "Jake Miller",
        );
        assert_eq!(karaoke_mugen_automatic_id(&req, vec![first.clone(), second.clone()]), None);
        assert_eq!(
            karaoke_mugen_automatic_id(&req, vec![first.clone(), first.clone()]),
            Some(first.kid.clone())
        );
        let mut context_req = karaoke_mugen_request("WHITE NIGHT", "Jake Miller");
        context_req.album = Some("Wuthering Waves".into());
        let mut contextual = first.clone();
        contextual.series =
            vec![KaraokeMugenTag { name: "Wuthering Waves".into(), aliases: vec![] }];
        assert_eq!(
            karaoke_mugen_automatic_id(&context_req, vec![contextual, second.clone()]),
            Some(first.kid.clone())
        );
        let mut timed = req;
        timed.duration = Some(232.0);
        second.duration = None;
        assert_eq!(karaoke_mugen_automatic_id(&timed, vec![first.clone(), second.clone()]), None);
        second.duration = Some(260.0);
        assert_eq!(
            karaoke_mugen_automatic_id(&timed, vec![first, second]),
            Some("00000000-0000-0000-0000-000000000001".into())
        );
    }

    #[test]
    fn karaoke_mugen_manual_partial_artist_series_and_kid_dedupe() {
        let mut item =
            karaoke_mugen_test_item(KARAOKE_MUGEN_TEST_KID, "With Glory I Shall Fall", "Thena A");
        item.series = vec![KaraokeMugenTag { name: "Wuthering Waves".into(), aliases: vec![] }];
        item.franchises = vec![KaraokeMugenTag { name: "Wuthering".into(), aliases: vec![] }];
        assert!(karaoke_mugen_manual_rank(&karaoke_mugen_request("Glory", ""), &item).is_some());
        assert!(karaoke_mugen_manual_rank(&karaoke_mugen_request("", "Thena A"), &item).is_some());
        assert!(karaoke_mugen_manual_rank(&karaoke_mugen_request("Wuthering Waves", ""), &item)
            .is_some());
        let req = karaoke_mugen_request("With Glory I Shall Fall", "Wuthering Waves");
        let rank = karaoke_mugen_manual_rank(&req, &item).unwrap();
        assert_eq!(rank.tier, 2); // Series supports manual discovery, never automatic admission.
        assert!(!karaoke_mugen_automatic_matches(&req, &item));
        let rows = vec![item.clone(), item.clone(), item.clone(), item.clone()];
        assert_eq!(karaoke_mugen_manual_items(&req, rows).len(), 1);
        let more: Vec<_> = (1..=5)
            .map(|index| {
                let mut row = item.clone();
                row.kid = format!("00000000-0000-0000-0000-{index:012}");
                row
            })
            .collect();
        assert_eq!(karaoke_mugen_manual_items(&req, more).len(), KARAOKE_MUGEN_CANDIDATE_LIMIT);
        let lyrics =
            from_parsed(KARAOKE_MUGEN_SOURCE, vec![LyricLine::simple(Some(1000), "Line".into())])
                .unwrap();
        let mut second = item.clone();
        second.kid = "00000000-0000-0000-0000-000000000002".into();
        let candidates = finish_ranked_candidates(vec![
            karaoke_mugen_candidate(&req, &item, rank, lyrics.clone(), 1),
            karaoke_mugen_candidate(&req, &item, rank, lyrics.clone(), 1),
            karaoke_mugen_candidate(&req, &second, rank, lyrics, 1),
        ]);
        assert_eq!(candidates.len(), 2);
    }

    #[test]
    fn karaoke_mugen_get_uses_existing_converter_and_global_candidate_ranking() {
        let response: KaraokeMugenGetResponse = serde_json::from_value(serde_json::json!({
            "kid": KARAOKE_MUGEN_TEST_KID,
            "titles": {"eng": "With Glory I Shall Fall"},
            "singers": [{"name": "Thena A"}],
            "series": [{"name": "Wuthering Waves"}],
            "lyrics_infos": [{"filename": "song.ass"}],
            "lyrics": [{"start": 1.0, "end": 2.0, "text": "A B", "fullText": [
                {"text": "A ", "tags": [{"k": 50}], "drawing": []},
                {"text": "B", "tags": [{"kf": 50}], "drawing": []}
            ]}]
        }))
        .unwrap();
        let req = karaoke_mugen_request("With Glory I Shall Fall", "Thena A");
        let rank = karaoke_mugen_manual_rank(&req, &response.metadata).unwrap();
        let item = response.metadata.clone();
        let lyrics = karaoke_mugen_lyrics(response).unwrap();
        assert_eq!(lyrics.source, KARAOKE_MUGEN_SOURCE);
        assert!(has_genuine_word_timings(&lyrics));
        assert!(!positive_lyrics_cache_allowed(&lyrics));
        let candidate = karaoke_mugen_candidate(&req, &item, rank, lyrics, 2);
        let ranked = finish_ranked_candidates(vec![candidate]);
        assert_eq!(ranked[0].id, format!("karaokemugen-{KARAOKE_MUGEN_TEST_KID}"));
        assert_eq!(ranked[0].title.as_deref(), Some("With Glory I Shall Fall"));
        assert_eq!(ranked[0].artist.as_deref(), Some("Thena A"));
        assert_eq!(ranked[0].album, None);
        assert!(ranked[0].has_words);
        assert_eq!(ranked[0].lyrics.lines[0].text, "A B");
        let line_only: KaraokeMugenGetResponse = serde_json::from_value(serde_json::json!({
            "kid": KARAOKE_MUGEN_TEST_KID, "titles": {"eng": "Title"},
            "lyrics": [{"start": 1.0, "end": 2.0, "text": "Line only"}]
        }))
        .unwrap();
        let line_lyrics = karaoke_mugen_lyrics(line_only).unwrap();
        assert!(line_lyrics.synced);
        assert!(!has_genuine_word_timings(&line_lyrics));
        let malformed: KaraokeMugenGetResponse = serde_json::from_value(serde_json::json!({
            "kid": KARAOKE_MUGEN_TEST_KID, "titles": {"eng": "Title"},
            "lyrics": [{"start": -1.0, "end": 2.0, "text": "Bad timing"}]
        }))
        .unwrap();
        assert!(karaoke_mugen_lyrics(malformed).is_err());
        let bad_end: KaraokeMugenGetResponse = serde_json::from_value(serde_json::json!({
            "kid": KARAOKE_MUGEN_TEST_KID, "titles": {"eng": "Title"},
            "lyrics": [{"start": 2.0, "end": 1.0, "text": "Bad end"}]
        }))
        .unwrap();
        assert!(karaoke_mugen_lyrics(bad_end).is_err());
    }

    #[test]
    fn lyric_candidate_serialization_matches_ui_contract() {
        let candidate = LyricCandidate {
            id: "test-candidate".into(),
            source: "Test Provider".into(),
            title: Some("Test Title".into()),
            artist: Some("Test Artist".into()),
            album: Some("Test Album".into()),
            duration: Some(123.5),
            synced: true,
            has_words: false,
            lyrics: Lyrics {
                source: "Test Provider".into(),
                synced: true,
                instrumental: false,
                lines: vec![LyricLine::simple(Some(1000), "Test line".into())],
                authors: Vec::new(),
                via: None,
            },
        };

        let value = serde_json::to_value(candidate).unwrap();
        assert_eq!(value.get("source").and_then(|v| v.as_str()), Some("Test Provider"));
        assert_eq!(value.get("title").and_then(|v| v.as_str()), Some("Test Title"));
        assert_eq!(value.get("artist").and_then(|v| v.as_str()), Some("Test Artist"));
        assert_eq!(value.get("duration").and_then(|v| v.as_f64()), Some(123.5));
        assert!(value.get("provider").is_none());
        assert!(value.get("duration_seconds").is_none());
    }

    #[test]
    fn lyrics_updated_event_serialization_includes_video_id() {
        let event = LyricsUpdatedEvent {
            video_id: "test-video".into(),
            lyrics: Lyrics {
                source: "Test Provider".into(),
                synced: false,
                instrumental: false,
                lines: vec![LyricLine::simple(None, "Test line".into())],
                authors: Vec::new(),
                via: None,
            },
        };

        let value = serde_json::to_value(event).unwrap();
        assert_eq!(value.get("video_id").and_then(|v| v.as_str()), Some("test-video"));
        assert_eq!(
            value
                .get("lyrics")
                .and_then(|lyrics| lyrics.get("source"))
                .and_then(|source| source.as_str()),
            Some("Test Provider")
        );
        assert!(value.get("videoId").is_none());
    }

    #[test]
    fn parses_basic_lrc() {
        let lrc = "[ar:Fleetwood Mac]\n[00:27.93] Listen to the wind blow\n[00:31.16] Watch the sun rise\n";
        let lines = parse_lrc(lrc);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].time_ms, Some(27930));
        assert_eq!(lines[0].text, "Listen to the wind blow");
        assert_eq!(lines[1].time_ms, Some(31160));
    }

    #[test]
    fn multi_timestamp_line_repeats() {
        let lines = parse_lrc("[00:10.00][01:10.00]la la la");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].time_ms, Some(10000));
        assert_eq!(lines[1].time_ms, Some(70000));
        assert!(lines.iter().all(|l| l.text == "la la la"));
    }

    #[test]
    fn keeps_bracketed_lyric_text_and_gap_lines() {
        let lines = parse_lrc("[00:05.5][Chorus] yeah\n[00:20.123]\n[00:30] plain seconds");
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].time_ms, Some(5500));
        assert_eq!(lines[0].text, "[Chorus] yeah");
        assert_eq!(lines[1].time_ms, Some(20123));
        assert_eq!(lines[1].text, "");
        assert_eq!(lines[2].time_ms, Some(30000));
    }

    #[test]
    fn plain_text_splits_lines() {
        let l = plain_from_text(Some("one\ntwo\n\nthree"), "LRCLIB").unwrap();
        assert!(!l.synced);
        assert_eq!(l.lines.len(), 4);
        assert_eq!(l.lines[2].text, "");
    }

    fn unison_body(format: &str, sync_type: &str, lyrics: &str) -> String {
        serde_json::json!({
            "success": true,
            "data": {
                "lyrics": lyrics,
                "format": format,
                "syncType": sync_type
            }
        })
        .to_string()
    }

    fn unison_search_item(id: i64, song: &str, artist: &str) -> UnisonSearchItem {
        UnisonSearchItem {
            id,
            song: song.into(),
            artist: artist.into(),
            album: Some("Provider Album".into()),
            duration: Some(123.0),
            format: "lrc".into(),
            sync_type: "linesync".into(),
            match_score: Some(0.8),
        }
    }

    fn amll_request(title: &str, artist: &str) -> LyricsRequest {
        LyricsRequest {
            video_id: "test-video".into(),
            title: title.into(),
            artists: artist.into(),
            album: None,
            duration: Some(185.0),
        }
    }

    fn amll_item(id: i64, titles: &[&str], artists: &[&str], xml: Option<&str>) -> AmllSongItem {
        AmllSongItem {
            id,
            music_names: titles.iter().map(|s| (*s).into()).collect(),
            artist_names: artists.iter().map(|s| (*s).into()).collect(),
            album_names: vec!["Provider Album".into()],
            lyrics: xml.map(str::to_owned),
            format: Some("ttml".into()),
        }
    }

    const AMLL_WORD_XML: &str = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="00:10.000" end="00:12.000"><span begin="00:10.000" end="00:10.500">Hello</span> <span begin="00:10.500" end="00:11.000">world</span></p></div></body></tt>"#;
    const AMLL_LINE_XML: &str = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="00:10.000" end="00:12.000">Hello world</p></div></body></tt>"#;

    #[test]
    fn amll_search_json_preserves_aliases_and_provider_metadata() {
        let body = serde_json::json!({"status":200,"data":{"items":[{
            "id":123,"filename":"123.ttml","musicNames":["Other title","Provider Title"],
            "artistNames":["Other Artist","Provider Artist"],"albumNames":["Provider Album"],
            "format":"ttml"}],"pagination":{"page":1,"pageSize":10,"total":1,"totalPages":1,"hasMore":false}}});
        let parsed: AmllResponse<AmllSearchData> = serde_json::from_value(body).unwrap();
        let item = &parsed.data.unwrap().items[0];
        assert!(item.lyrics.is_none());
        let metadata = amll_metadata(&amll_request("Provider Title", "Provider Artist"), item);
        assert_eq!(metadata.title.as_deref(), Some("Provider Title"));
        assert_eq!(metadata.artist.as_deref(), Some("Provider Artist"));
        assert_eq!(metadata.album.as_deref(), Some("Provider Album"));
        assert_eq!(metadata.duration, None);
    }

    #[test]
    fn amll_live_search_row_without_format_can_resolve_full_id() {
        let id = 6_351_002_043_908_500;
        let body = serde_json::json!({"status":200,"data":{"items":[{
            "id":id,"musicNames":["Voyaging Star's Farewell"],
            "artistNames":["Wuthering Waves"],"albumNames":["Provider Album"]
        }]}});
        let parsed: AmllResponse<AmllSearchData> = serde_json::from_value(body).unwrap();
        let item = parsed.data.unwrap().items.pop().unwrap();
        let req = amll_request("Voyaging Star's Farewell", "Wuthering Waves");

        assert_eq!(item.id, id);
        assert!(item.format.is_none());
        assert!(amll_rank(&req, &item).is_some());
        assert_eq!(amll_manual_items(&req, vec![item.clone()])[0].id, id);
        assert_eq!(amll_automatic_id(&req, vec![item.clone()]), Some(id));

        let mut unsupported = item;
        unsupported.format = Some("lrc".into());
        assert!(amll_rank(&req, &unsupported).is_none());
    }

    #[test]
    fn amll_queries_are_structured_and_bounded() {
        for (title, artist, expected) in [
            ("Title", "Artist", vec!["musicName", "artistName"]),
            ("Title", "", vec!["musicName"]),
            ("", "Artist", vec!["artistName"]),
        ] {
            let params = amll_search_params(&amll_request(title, artist), false).unwrap();
            let keys: Vec<_> = params.iter().map(|(key, _)| *key).collect();
            for key in expected {
                assert!(keys.contains(&key));
            }
            assert!(!keys.contains(&"q"));
            assert_eq!(params.iter().find(|(key, _)| *key == "pageSize").unwrap().1, "10");
            assert_eq!(params.iter().find(|(key, _)| *key == "page").unwrap().1, "1");
        }
        let mut automatic = amll_request("Title", "Artist");
        automatic.album = Some("Trusted Album".into());
        let params = amll_search_params(&automatic, true).unwrap();
        assert!(params.iter().any(|(key, value)| *key == "albumName" && value == "Trusted Album"));
        assert!(!params.iter().any(|(key, _)| *key == "q"));
        assert!(amll_search_params(&amll_request("Title", ""), true).is_none());
    }

    #[test]
    fn amll_automatic_requires_exact_aliases_and_unambiguous_album() {
        let req = amll_request("Voyaging", "Wuthering Waves");
        let partial = amll_item(1, &["Voyaging Star's Farewell"], &["Wuthering Waves"], None);
        assert_eq!(amll_automatic_id(&req, vec![partial]), None);
        let exact = amll_item(
            2,
            &["Different Title", "Voyaging"],
            &["Other Artist", "Wuthering Waves"],
            None,
        );
        assert_eq!(amll_automatic_id(&req, vec![exact.clone()]), Some(2));
        let mut other_album = exact.clone();
        other_album.id = 3;
        other_album.album_names = vec!["Another Album".into()];
        assert_eq!(amll_automatic_id(&req, vec![exact, other_album]), None);
    }

    #[test]
    fn amll_automatic_accepts_complete_richer_artist_credits() {
        let title = "Voyaging Star's Farewell";
        let req = amll_request(title, "Wuthering Waves");
        let richer = amll_item(11, &[title], &["Wuthering Waves, jixwang & VISION SOUND"], None);
        assert_eq!(amll_automatic_id(&req, vec![richer.clone()]), Some(11));
        assert_eq!(
            amll_automatic_id(&req, vec![amll_item(12, &[title], &["Wuthering Waves"], None)]),
            Some(12)
        );

        let wrong_title =
            amll_item(13, &["Voyaging"], &["Wuthering Waves, jixwang & VISION SOUND"], None);
        assert_eq!(amll_automatic_id(&req, vec![wrong_title]), None);

        let other_first = amll_item(
            14,
            &["Different title", title],
            &["Different Artist", "Wuthering Waves feat. jixwang"],
            None,
        );
        assert_eq!(amll_automatic_id(&req, vec![other_first]), Some(14));
        assert!(amll_artist_credit_matches("Wuthering Waves", "Wuthering Waves x jixwang"));
        assert!(amll_artist_credit_matches("Wuthering Waves", "jixwang; Wuthering Waves"));
    }

    #[test]
    fn amll_automatic_rejects_weak_artist_substrings() {
        let title = "Exact Title";
        for (requested, alias) in
            [("Wave", "Wuthering Waves"), ("Vision", "VISION SOUND"), ("Star", "Starset")]
        {
            let req = amll_request(title, requested);
            assert_eq!(amll_automatic_id(&req, vec![amll_item(1, &[title], &[alias], None)]), None);
        }
    }

    #[test]
    fn amll_get_json_uses_structured_ttml_and_canonical_word_quality() {
        let body = serde_json::json!({"status":200,"data":{
            "id":42,"musicNames":["Provider Title"],"artistNames":["Provider Artist"],
            "albumNames":["Provider Album"],"format":"ttml","lyrics":AMLL_WORD_XML}});
        let parsed: AmllResponse<AmllSongItem> = serde_json::from_value(body).unwrap();
        let lyrics = amll_lyrics(&parsed.data.unwrap()).unwrap();
        assert_eq!(lyrics.source, AMLL_SOURCE);
        assert!(has_genuine_word_timings(&lyrics));
        assert!(positive_lyrics_cache_allowed(&lyrics));
        let db = crate::db::Db::open(std::path::Path::new(":memory:")).unwrap();
        assert!(persist_selected_lyrics(&db, "amll-test", &lyrics));
        assert!(db.get_lyrics("amll-test", now_secs(), MISS_TTL_SECS).is_some());
        let line =
            amll_lyrics(&amll_item(43, &["Title"], &["Artist"], Some(AMLL_LINE_XML))).unwrap();
        assert!(line.synced);
        assert!(!has_genuine_word_timings(&line));
        let rich = r#"<tt xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><p begin="1s" end="2s"><span begin="1s" end="1.5s">Hello </span><span begin="1.5s" end="2s">world</span><span ttm:role="x-translation" begin="1s" end="2s">Halo dunia</span><span ttm:role="x-roman" begin="1s" end="2s">he-lo</span><span ttm:role="x-bg" begin="1s" end="2s">echo</span></p></body></tt>"#;
        let rich = amll_lyrics(&amll_item(45, &["Title"], &["Artist"], Some(rich))).unwrap();
        assert_eq!(rich.lines[0].text, "Hello world");
        assert_eq!(rich.lines[0].translation.as_deref(), Some("Halo dunia"));
        assert!(has_genuine_word_timings(&rich));
        assert!(
            amll_lyrics(&amll_item(44, &["Title"], &["Artist"], Some("<tt><p>broken"))).is_err()
        );

        let mut unsupported = amll_item(46, &["Title"], &["Artist"], Some(AMLL_WORD_XML));
        unsupported.format = Some("lrc".into());
        assert!(amll_lyrics(&unsupported).is_err());
        unsupported.format = None;
        assert!(amll_lyrics(&unsupported).is_err());
    }

    #[test]
    fn amll_manual_candidates_keep_provider_values_and_global_ranking() {
        let req = amll_request("Provider Title", "Provider Artist");
        let items: Vec<_> = (1..=5)
            .map(|id| amll_item(id, &["Provider Title"], &["Provider Artist"], None))
            .collect();
        assert_eq!(amll_manual_items(&req, items).len(), AMLL_CANDIDATE_LIMIT);
        let item = amll_item(
            9,
            &["Other title", "Provider Title"],
            &["Other Artist", "Provider Artist"],
            Some(AMLL_WORD_XML),
        );
        let metadata = amll_metadata(&req, &item);
        let candidate = rank_candidate(
            &req,
            "amll-9".into(),
            AMLL_SOURCE.into(),
            "amll".into(),
            1,
            metadata,
            amll_lyrics(&item).unwrap(),
        )
        .unwrap();
        let selected = finish_ranked_candidates(vec![candidate]);
        assert_eq!(selected[0].title.as_deref(), Some("Provider Title"));
        assert_eq!(selected[0].artist.as_deref(), Some("Provider Artist"));
        assert_eq!(selected[0].album.as_deref(), Some("Provider Album"));
        assert_eq!(selected[0].duration, None);
        assert!(selected[0].has_words);
        let partial_req = amll_request("Provider", "Artist");
        let provider_item =
            amll_item(10, &["Provider Title"], &["Provider Artist"], Some(AMLL_LINE_XML));
        let metadata = amll_metadata(&partial_req, &provider_item);
        assert_eq!(metadata.title.as_deref(), Some("Provider Title"));
        assert_eq!(metadata.artist.as_deref(), Some("Provider Artist"));
        let artist_only = amll_metadata(&amll_request("", "Provider Artist"), &provider_item);
        assert_eq!(artist_only.title.as_deref(), Some("Provider Title"));
    }

    fn amll_mock(status: &str, body: &str) -> (String, std::sync::mpsc::Receiver<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (sender, receiver) = std::sync::mpsc::channel();
        let status = status.to_owned();
        let body = body.to_owned();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            let mut buffer = [0u8; 8192];
            let count = stream.read(&mut buffer).unwrap();
            let _ = sender.send(String::from_utf8_lossy(&buffer[..count]).into_owned());
            write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        (base, receiver)
    }

    #[tokio::test]
    async fn karaoke_mugen_http_search_has_bounded_filter_and_error_semantics() {
        let body = serde_json::json!({"infos": {"count": 1}, "content": [{
            "kid": KARAOKE_MUGEN_TEST_KID,
            "titles": {"eng": "With Glory I Shall Fall"},
            "singers": [{"name": "Thena A"}],
            "lyrics_infos": [{"filename": "song.ass"}]
        }]})
        .to_string();
        let (base, request) = amll_mock("200 OK", &body);
        let items = karaoke_mugen_search_at(&base, "With Glory I Shall Fall").await.unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kid, KARAOKE_MUGEN_TEST_KID);
        let request = request.recv().unwrap();
        assert!(request.contains("/karas/search?"));
        assert!(request.contains("filter=With+Glory+I+Shall+Fall"));
        assert!(request.contains("from=0"));
        assert!(request.contains("size=10"));
        assert!(!request.contains("artistName="));
        assert_eq!(
            karaoke_mugen_search_filter(&karaoke_mugen_request("Title", "Artist"), true),
            Some("Title")
        );
        assert_eq!(
            karaoke_mugen_search_filter(&karaoke_mugen_request("", "Artist"), false),
            Some("Artist")
        );
        assert_eq!(karaoke_mugen_search_filter(&karaoke_mugen_request("", "Artist"), true), None);
        assert_eq!(karaoke_mugen_search_filter(&karaoke_mugen_request("", ""), false), None);

        for (status, body, error) in [
            ("200 OK", r#"{"infos":{"count":0},"content":[]}"#, false),
            ("404 Not Found", "{}", false),
            ("429 Too Many Requests", "{}", true),
            ("500 Internal Server Error", "{}", true),
            ("200 OK", "not json", true),
            ("200 OK", r#"{"content":[{"kid":"bad","titles":{"eng":"Title"}}]}"#, true),
            ("200 OK", r#"{"content":[{"kid":"00000000-0000-0000-0000-000000000001"}]}"#, true),
        ] {
            let (base, _) = amll_mock(status, body);
            let result = karaoke_mugen_search_at(&base, "Title").await;
            assert_eq!(result.is_err(), error, "status {status}, body {body}");
            if !error {
                assert!(result.unwrap().is_empty());
            }
        }
        assert!(whole_chain_miss_cacheable(true, false, false));
        assert!(!whole_chain_miss_cacheable(true, false, true));
    }

    #[tokio::test]
    async fn karaoke_mugen_http_get_uses_exact_kid_and_rejects_unusable_lyrics() {
        let body = serde_json::json!({
            "kid": KARAOKE_MUGEN_TEST_KID,
            "titles": {"eng": "With Glory I Shall Fall"},
            "singers": [{"name": "Thena A"}],
            "lyrics_infos": [{"filename": "song.ass"}],
            "lyrics": [{"start": 1.0, "end": 2.0, "text": "A B", "fullText": [
                {"text": "A ", "tags": [{"k": 50}]},
                {"text": "B", "tags": [{"k": 50}]}
            ]}]
        })
        .to_string();
        let (base, request) = amll_mock("200 OK", &body);
        let response = karaoke_mugen_get_at(&base, KARAOKE_MUGEN_TEST_KID).await.unwrap().unwrap();
        assert_eq!(response.metadata.kid, KARAOKE_MUGEN_TEST_KID);
        assert!(has_genuine_word_timings(&karaoke_mugen_lyrics(response).unwrap()));
        assert!(request.recv().unwrap().contains(&format!("/karas/{KARAOKE_MUGEN_TEST_KID}")));
        let (base, _) = amll_mock("404 Not Found", "{}");
        assert!(karaoke_mugen_get_at(&base, KARAOKE_MUGEN_TEST_KID).await.unwrap().is_none());
        let (base, _) = amll_mock("200 OK", "not json");
        assert!(karaoke_mugen_get_at(&base, KARAOKE_MUGEN_TEST_KID).await.is_err());
        let mismatch = body.replace(KARAOKE_MUGEN_TEST_KID, "00000000-0000-0000-0000-000000000001");
        let (base, _) = amll_mock("200 OK", &mismatch);
        assert!(karaoke_mugen_get_at(&base, KARAOKE_MUGEN_TEST_KID).await.is_err());
        assert!(karaoke_mugen_get_at(&base, "../bad").await.is_err());
    }

    #[tokio::test]
    async fn karaoke_mugen_automatic_http_resolves_only_the_selected_kid() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let search = serde_json::json!({"content": [{
            "kid": KARAOKE_MUGEN_TEST_KID,
            "titles": {"eng": "With Glory I Shall Fall"},
            "singers": [{"name": "Thena A"}],
            "series": [{"name": "Wuthering Waves"}]
        }]})
        .to_string();
        let get = serde_json::json!({
            "kid": KARAOKE_MUGEN_TEST_KID,
            "titles": {"eng": "With Glory I Shall Fall"},
            "singers": [{"name": "Thena A"}],
            "lyrics_infos": [{"filename": "song.ass"}],
            "lyrics": [{"start": 1.0, "end": 2.0, "text": "A B", "fullText": [
                {"text": "A ", "tags": [{"k": 50}]},
                {"text": "B", "tags": [{"k": 50}]}
            ]}]
        })
        .to_string();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for body in [search, get] {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
                let mut buffer = [0u8; 8192];
                let count = stream.read(&mut buffer).unwrap();
                sender.send(String::from_utf8_lossy(&buffer[..count]).into_owned()).unwrap();
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        let req = karaoke_mugen_request("With Glory I Shall Fall", "Thena A");
        let lyrics = karaoke_mugen_get_from(&base, &req).await.unwrap().unwrap();
        assert!(has_genuine_word_timings(&lyrics));
        assert!(!positive_lyrics_cache_allowed(&lyrics));
        assert!(receiver.recv().unwrap().contains("/karas/search?"));
        assert!(receiver.recv().unwrap().contains(&format!("/karas/{KARAOKE_MUGEN_TEST_KID}")));
    }

    #[tokio::test]
    async fn amll_http_search_distinguishes_misses_from_provider_errors() {
        let req = amll_request("Provider Title", "Provider Artist");
        let empty = r#"{"status":200,"data":{"items":[],"pagination":{"page":1,"pageSize":10,"total":0,"totalPages":0,"hasMore":false}}}"#;
        let (base, request) = amll_mock("200 OK", empty);
        assert!(amll_search_at(&base, &req, true).await.unwrap().is_empty());
        let request = request.recv().unwrap();
        assert!(request.contains("musicName=Provider+Title"));
        assert!(request.contains("artistName=Provider+Artist"));
        assert!(request.contains("pageSize=10"));
        assert!(!request.contains("?q="));
        for (status, body, error) in [
            ("404 Not Found", r#"{"status":404,"error":"Not Found","message":"none"}"#, false),
            (
                "429 Too Many Requests",
                r#"{"status":429,"error":"Too Many Requests","message":"slow"}"#,
                true,
            ),
            (
                "500 Internal Server Error",
                r#"{"status":500,"error":"Internal Server Error","message":"failed"}"#,
                true,
            ),
            ("200 OK", "not json", true),
        ] {
            let (base, _) = amll_mock(status, body);
            assert_eq!(amll_search_at(&base, &req, false).await.is_err(), error);
        }
    }

    #[tokio::test]
    async fn amll_http_get_resolves_only_the_requested_id() {
        let body = serde_json::json!({"status":200,"data":{
            "id":42,"musicNames":["Provider Title"],"artistNames":["Provider Artist"],
            "albumNames":[],"format":"ttml","lyrics":AMLL_LINE_XML}})
        .to_string();
        let (base, request) = amll_mock("200 OK", &body);
        let item = amll_get_at(&base, 42).await.unwrap().unwrap();
        assert!(amll_lyrics(&item).is_ok());
        assert!(request.recv().unwrap().contains("/v1/lyrics/get?id=42"));
        let (base, _) =
            amll_mock("404 Not Found", r#"{"status":404,"error":"Not Found","message":"none"}"#);
        assert!(amll_get_at(&base, 42).await.unwrap().is_none());
        let (base, _) = amll_mock("200 OK", &body);
        assert!(amll_get_at(&base, 43).await.is_err());
    }

    fn unison_manual_request(title: &str, artist: &str) -> LyricsRequest {
        LyricsRequest {
            video_id: "automatic-video-id-must-not-be-searched".into(),
            title: title.into(),
            artists: artist.into(),
            album: Some("Provider Album".into()),
            duration: Some(123.0),
        }
    }

    fn decode_unison_response(body: &str) -> Result<Option<Lyrics>, serde_json::Error> {
        serde_json::from_str(body).map(unison_response_to_lyrics)
    }

    #[test]
    fn unison_accepts_ttml_through_the_existing_parser() {
        let ttml = r#"<tt><body><div><p begin="00:10.000" end="00:11.000"><span begin="00:10.000" end="00:10.500">Hello </span><span begin="00:10.500" end="00:11.000">world</span></p></div></body></tt>"#;
        let lyrics =
            decode_unison_response(&unison_body("ttml", "richsync", ttml)).unwrap().unwrap();

        assert_eq!(lyrics.source, UNISON_SOURCE);
        assert!(lyrics.synced);
        assert_eq!(lyrics.lines[0].text, "Hello world");
        assert!(has_genuine_word_timings(&lyrics));
    }

    #[test]
    fn unison_lrc_preserves_real_word_and_line_quality() {
        let rich = decode_unison_response(&unison_body(
            "lrc",
            "richsync",
            "[00:10.00]<00:10.00>Hello <00:10.50>world\n[00:11.00]Next line",
        ))
        .unwrap()
        .unwrap();
        assert!(has_genuine_word_timings(&rich));

        let line = decode_unison_response(&unison_body(
            "lrc",
            "linesync",
            "[00:10.00]Hello world\n[00:11.00]Next line",
        ))
        .unwrap()
        .unwrap();
        assert!(line.synced);
        assert!(!has_genuine_word_timings(&line));
    }

    #[test]
    fn unison_plain_stays_plain() {
        let lyrics =
            decode_unison_response(&unison_body("plain", "plain", "Hello world\nSecond line"))
                .unwrap()
                .unwrap();
        assert!(!lyrics.synced);
        assert!(!has_genuine_word_timings(&lyrics));
        assert!(lyrics.lines.iter().all(|line| line.time_ms.is_none()));
    }

    #[test]
    fn unison_distinguishes_malformed_json_from_valid_no_result() {
        assert!(decode_unison_response("not json").is_err());
        assert!(decode_unison_response(r#"{"success":false}"#).unwrap().is_none());
        assert!(decode_unison_response(r#"{"success":true}"#).unwrap().is_none());
        assert!(decode_unison_response(&unison_body("lrc", "linesync", "   ")).unwrap().is_none());
        assert!(decode_unison_response(&unison_body("unknown", "linesync", "lyrics"))
            .unwrap()
            .is_none());
        assert!(decode_unison_response(&unison_body("plain", "unknown", "lyrics"))
            .unwrap()
            .is_none());
    }

    #[test]
    fn unison_query_uses_the_public_metadata_contract() {
        let query = UnisonQuery::from_request(&LyricsRequest {
            video_id: "video-id".into(),
            title: "Song title".into(),
            artists: "Artist name".into(),
            album: Some("Album name".into()),
            duration: Some(123.6),
        });

        assert_eq!(
            query.params(),
            vec![
                ("v", "video-id".into()),
                ("song", "Song title".into()),
                ("artist", "Artist name".into()),
                ("duration", "124".into()),
                ("album", "Album name".into()),
            ]
        );

        let without_optional = UnisonQuery::from_request(&LyricsRequest {
            video_id: String::new(),
            title: "Song".into(),
            artists: "Artist".into(),
            album: None,
            duration: None,
        });
        assert_eq!(
            without_optional.params(),
            vec![("song", "Song".into()), ("artist", "Artist".into())]
        );
    }

    #[test]
    fn unison_manual_search_query_uses_fuzzy_text_without_video_id() {
        let req = unison_manual_request("With Glory", "Wuthering Waves");
        let query = UnisonSearchQuery::from_request(&req).unwrap();

        assert_eq!(
            query.params(),
            vec![
                ("song", "With Glory".into()),
                ("artist", "Wuthering Waves".into()),
                ("limit", UNISON_SEARCH_LIMIT.to_string())
            ]
        );
        assert!(query.params().iter().all(|(key, _)| *key != "v"));

        let automatic = UnisonQuery::from_request(&req);
        assert!(automatic.params().iter().any(|(key, value)| {
            *key == "v" && value == "automatic-video-id-must-not-be-searched"
        }));

        let title_only = unison_manual_request("Voyaging", "");
        assert_eq!(
            UnisonSearchQuery::from_request(&title_only).unwrap().params(),
            vec![("q", "Voyaging".into()), ("limit", UNISON_SEARCH_LIMIT.to_string())]
        );
        let artist_only = unison_manual_request("", "Wuthering Waves");
        assert_eq!(
            UnisonSearchQuery::from_request(&artist_only).unwrap().params(),
            vec![("q", "Wuthering Waves".into()), ("limit", UNISON_SEARCH_LIMIT.to_string())]
        );
    }

    #[test]
    fn manual_discovery_drops_the_current_video_hint_but_automatic_queries_keep_it() {
        let manual =
            manual_search_request("Edited title".into(), "Edited artist".into(), None, None);
        assert!(manual.video_id.is_empty());

        let automatic = YoulyPlusQuery {
            title: "Playing title".into(),
            artist: "Playing artist".into(),
            duration: None,
            album: None,
            video_id: Some("playing-video-id".into()),
        };
        assert!(automatic
            .params()
            .iter()
            .any(|(key, value)| *key == "id" && value == "playing-video-id"));
    }

    #[test]
    fn manual_metadata_matching_supports_discovery_without_overmatching() {
        let reported_partial = unison_manual_request("Voyage", "Wuthering Waves");
        let rank = rank_provider_metadata(
            &reported_partial,
            Some("Voyaging Star's Farewell"),
            Some("Wuthering Waves, jixwang & VISION SOUND"),
        )
        .unwrap();
        assert_eq!(rank.tier, 3);

        let partial = unison_manual_request("Voyaging", "Wuthering Waves");
        let rank = rank_provider_metadata(
            &partial,
            Some("Voyaging Star's Farewell"),
            Some("Wuthering Waves, jixwang & VISION SOUND"),
        )
        .unwrap();
        assert_eq!(rank.tier, 3);

        let case_and_punctuation =
            unison_manual_request("VOYAGING STARS FAREWELL!", "wuthering waves / jixwang");
        assert!(rank_provider_metadata(
            &case_and_punctuation,
            Some("Voyaging Star's Farewell"),
            Some("Wuthering Waves, jixwang & VISION SOUND"),
        )
        .is_some());

        let common_only = unison_manual_request("with", "");
        assert!(rank_provider_metadata(&common_only, Some("With You Tonight"), None).is_none());

        let unrelated = unison_manual_request("Voyaging", "Wuthering Waves");
        assert!(rank_provider_metadata(&unrelated, Some("Midnight Drive"), Some("Ocean Avenue"),)
            .is_none());
    }

    #[test]
    fn exact_metadata_outranks_partial_metadata_before_lyrics_quality() {
        let req = unison_manual_request("Voyaging Star's Farewell", "Wuthering Waves");
        let exact_rank =
            rank_provider_metadata(&req, Some("Voyaging Star's Farewell"), Some("Wuthering Waves"))
                .unwrap();
        let partial_rank = rank_provider_metadata(
            &req,
            Some("Voyaging Star's Farewell (Live)"),
            Some("Wuthering Waves, jixwang"),
        )
        .unwrap();
        assert!(exact_rank.tier > partial_rank.tier);

        let line = from_parsed("Exact Provider", parse_lrc("[00:01.00]Exact line")).unwrap();
        let word = decode_unison_response(&unison_body(
            "lrc",
            "richsync",
            "[00:01.00]<00:01.00>Wrong <00:01.50>version\n[00:02.00]Next line",
        ))
        .unwrap()
        .unwrap();
        let exact = rank_candidate(
            &req,
            "exact-line".into(),
            "Exact Provider".into(),
            "exact".into(),
            9,
            CandidateMetadata::canonical(
                Some("Voyaging Star's Farewell".into()),
                Some("Wuthering Waves".into()),
                None,
                Some(123.0),
            ),
            line,
        )
        .unwrap();
        let partial = rank_candidate(
            &req,
            "partial-word".into(),
            "Word Provider".into(),
            "word".into(),
            0,
            CandidateMetadata::canonical(
                Some("Voyaging Star's Farewell (Live)".into()),
                Some("Wuthering Waves, jixwang".into()),
                None,
                Some(123.0),
            ),
            word,
        )
        .unwrap();
        let ranked = finish_ranked_candidates(vec![partial, exact]);
        assert_eq!(ranked[0].id, "exact-line");
        assert!(!ranked[0].has_words);
        assert!(ranked[1].has_words);
    }

    #[test]
    fn manual_ranking_prefers_genuine_timing_within_same_duration_confidence() {
        let mut req = karaoke_mugen_request("With Glory I Shall Fall", "Thena A");
        req.duration = Some(232.0);
        let metadata = |duration| {
            CandidateMetadata::canonical(
                Some("With Glory I Shall Fall".into()),
                Some("Thena A".into()),
                None,
                Some(duration),
            )
        };
        let words = karaoke_mugen_fixture(serde_json::json!([{
            "start": 1.0, "end": 2.0, "text": "A B", "fullText": [
                {"text": "A ", "tags": [{"k": 50}]},
                {"text": "B", "tags": [{"k": 50}]}
            ]
        }]));
        assert!(has_genuine_word_timings(&words));
        let line = from_parsed("Line Provider", parse_lrc("[00:01.00]A B")).unwrap();
        let plain = plain_from_text(Some("A B"), "Plain Provider").unwrap();

        let word_candidate = rank_candidate(
            &req,
            "word".into(),
            "Word Provider".into(),
            "word".into(),
            9,
            metadata(233.4),
            words.clone(),
        )
        .unwrap();
        let line_candidate = rank_candidate(
            &req,
            "line".into(),
            "Line Provider".into(),
            "line".into(),
            0,
            metadata(232.1),
            line.clone(),
        )
        .unwrap();
        let ranked = finish_ranked_candidates(vec![line_candidate, word_candidate]);
        assert_eq!(ranked[0].id, "word");
        assert!(ranked[0].has_words);

        let line_candidate = rank_candidate(
            &req,
            "line".into(),
            "Line Provider".into(),
            "line".into(),
            9,
            metadata(232.1),
            line.clone(),
        )
        .unwrap();
        let plain_candidate = rank_candidate(
            &req,
            "plain".into(),
            "Plain Provider".into(),
            "plain".into(),
            0,
            metadata(232.0),
            plain,
        )
        .unwrap();
        let ranked = finish_ranked_candidates(vec![plain_candidate, line_candidate]);
        assert_eq!(ranked[0].id, "line");
        assert!(!ranked[0].has_words);

        let distant_word = rank_candidate(
            &req,
            "distant-word".into(),
            "Word Provider".into(),
            "word".into(),
            0,
            metadata(240.0),
            words,
        )
        .unwrap();
        let close_line = rank_candidate(
            &req,
            "close-line".into(),
            "Line Provider".into(),
            "line".into(),
            9,
            metadata(232.1),
            line,
        )
        .unwrap();
        let ranked = finish_ranked_candidates(vec![distant_word, close_line]);
        assert_eq!(ranked[0].id, "close-line");
    }

    #[test]
    fn metadata_less_candidate_never_serializes_query_as_provider_metadata() {
        let req = unison_manual_request("Secret Query Title", "Secret Query Artist");
        let lyrics = plain_from_text(Some("Lyrics only"), "Exact-only Provider").unwrap();
        let candidate = rank_candidate(
            &req,
            "metadata-less".into(),
            "Exact-only Provider".into(),
            "exact-only".into(),
            0,
            CandidateMetadata::default(),
            lyrics,
        )
        .unwrap()
        .candidate;

        assert_eq!(candidate.title, None);
        assert_eq!(candidate.artist, None);
        let serialized = serde_json::to_string(&candidate).unwrap();
        assert!(!serialized.contains("Secret Query Title"));
        assert!(!serialized.contains("Secret Query Artist"));
    }

    #[test]
    fn custom_json_metadata_uses_only_fields_returned_by_the_provider() {
        let metadata = custom_json_metadata(&serde_json::json!({
            "trackName": "Provider Title",
            "artistName": "Provider Artist",
            "albumName": "Provider Album",
            "duration": 234.5,
            "syncedLyrics": "[00:01.00]Line"
        }));
        assert_eq!(metadata.title.as_deref(), Some("Provider Title"));
        assert_eq!(metadata.artist.as_deref(), Some("Provider Artist"));
        assert_eq!(metadata.album.as_deref(), Some("Provider Album"));
        assert_eq!(metadata.duration, Some(234.5));

        let absent = custom_json_metadata(&serde_json::json!({
            "syncedLyrics": "[00:01.00]Line"
        }));
        assert_eq!(absent.title, None);
        assert_eq!(absent.artist, None);
    }

    #[test]
    fn unison_manual_ranking_prefers_exact_normalized_metadata() {
        let req = unison_manual_request("With Glory I Shall Fall", "Wuthering Waves");
        let exact = unison_search_item(1, "With Glory I Shall Fall", "Wuthering Waves");
        let richer_artist = unison_search_item(
            2,
            "With Glory I Shall Fall",
            "Wuthering Waves, jixwang & VISION SOUND",
        );

        let ranked = rank_unison_search_results(&req, vec![richer_artist, exact]);
        assert_eq!(ranked.iter().map(|item| item.id).collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn unison_manual_ranking_accepts_partial_title_and_richer_artist() {
        let req = unison_manual_request("With Glory", "Wuthering Waves");
        let richer = unison_search_item(
            1,
            "With Glory I Shall Fall",
            "Wuthering Waves, jixwang & VISION SOUND",
        );

        let rank = rank_unison_search_item(&req, &richer).unwrap();
        assert_eq!(rank.tier, 3);
        assert_eq!(rank_unison_search_results(&req, vec![richer]).len(), 1);
    }

    #[test]
    fn unison_manual_ranking_is_case_and_punctuation_insensitive() {
        let req = unison_manual_request("WITH GLORY!", "wuthering-waves");
        let candidate = unison_search_item(
            1,
            "With Glory I Shall Fall",
            "Wuthering Waves, jixwang & VISION SOUND",
        );

        assert!(rank_unison_search_item(&req, &candidate).is_some());
    }

    #[test]
    fn unison_manual_ranking_rejects_an_unrelated_common_token_match() {
        let req = unison_manual_request("With Glory", "Wuthering Waves");
        let unrelated = unison_search_item(1, "With You Tonight", "Ocean Avenue");

        assert!(rank_unison_search_item(&req, &unrelated).is_none());
        assert!(rank_unison_search_results(&req, vec![unrelated]).is_empty());
    }

    #[test]
    fn unison_manual_ranking_deduplicates_identical_results() {
        let req = unison_manual_request("With Glory", "Wuthering Waves");
        let first = unison_search_item(1, "With Glory I Shall Fall", "Wuthering Waves");
        let duplicate = unison_search_item(2, "With Glory I Shall Fall", "Wuthering Waves");

        let ranked = rank_unison_search_results(&req, vec![duplicate, first]);
        assert_eq!(ranked.iter().map(|item| item.id).collect::<Vec<_>>(), vec![1]);
    }

    #[test]
    fn unison_manual_candidate_preserves_provider_metadata() {
        let item = unison_search_item(
            42,
            "With Glory I Shall Fall",
            "Wuthering Waves, jixwang & VISION SOUND",
        );
        let lyrics = plain_from_text(Some("Provider lyrics"), UNISON_SOURCE).unwrap();
        let candidate = unison_manual_candidate(item, lyrics);

        assert_eq!(candidate.id, "unison-42");
        assert_eq!(candidate.title.as_deref(), Some("With Glory I Shall Fall"));
        assert_eq!(candidate.artist.as_deref(), Some("Wuthering Waves, jixwang & VISION SOUND"));
        assert_eq!(candidate.album.as_deref(), Some("Provider Album"));
        assert_eq!(candidate.duration, Some(123.0));
    }

    #[test]
    fn parses_ttml_aaml_word_timestamps() {
        let xml = r#"<tt><p begin="00:10.500" end="00:14.200"><span begin="00:10.500" end="00:11.200">Hello </span><span begin="00:11.200" end="00:12.100">world </span></p></tt>"#;
        let lines = parse_ttml_aaml(xml);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].time_ms, Some(10500));
        assert_eq!(lines[0].end_time_ms, Some(14200));
        assert_eq!(lines[0].text, "Hello world");
        let words = lines[0].words.as_ref().unwrap();
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].text, "Hello ");
        assert_eq!(words[0].start_ms, 10500);
        assert_eq!(words[0].end_ms, 11200);
    }

    #[test]
    fn parses_structured_ttml_line_timing_and_entities() {
        let xml = r#"<?xml version="1.0"?><tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="1.25s" end="2.75s">Hello &amp; goodbye</p></div></body></tt>"#;
        let lines = parse_ttml_aaml(xml);

        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].time_ms, Some(1250));
        assert_eq!(lines[0].end_time_ms, Some(2750));
        assert_eq!(lines[0].text, "Hello & goodbye");
        assert!(lines[0].words.is_none());
    }

    #[test]
    fn structured_ttml_preserves_explicit_syllable_intervals_and_spaces() {
        let xml = r#"<tt><body><p begin="10s" end="12s"><span begin="10s" end="10.4s">Hel</span><span begin="10.4s" end="10.8s">lo</span> <span begin="10.8s" end="11.4s">world</span></p></body></tt>"#;
        let lines = parse_ttml_aaml(xml);
        let words = lines[0].words.as_ref().unwrap();

        assert_eq!(lines[0].text, "Hello world");
        assert_eq!(words.len(), 3);
        assert_eq!(words[1].text, "lo ");
        assert_eq!((words[0].start_ms, words[0].end_ms), (10000, 10400));
        assert_eq!((words[2].start_ms, words[2].end_ms), (10800, 11400));
    }

    #[test]
    fn structured_ttml_maps_translation_without_mixing_main_content() {
        let xml = r#"<tt xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><p begin="1s" end="2s"><span begin="1s" end="1.4s">Hello </span><span begin="1.4s" end="2s">world</span><span ttm:role="x-translation" xml:lang="id">Halo dunia</span></p></body></tt>"#;
        let lines = parse_ttml_aaml(xml);

        assert_eq!(lines[0].text, "Hello world");
        assert_eq!(lines[0].translation.as_deref(), Some("Halo dunia"));
        assert_eq!(lines[0].words.as_ref().unwrap().len(), 2);
    }

    #[test]
    fn structured_ttml_romanization_never_contaminates_main_content() {
        let xml = r#"<tt xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><p begin="1s" end="2s"><span begin="1s" end="1.5s">君</span><span begin="1.5s" end="2s">の</span><span ttm:role="x-roman">kimi no</span></p></body></tt>"#;
        let lines = parse_ttml_aaml(xml);

        assert_eq!(lines[0].text, "君の");
        assert_eq!(lines[0].words.as_ref().unwrap().len(), 2);
        assert!(lines[0].translation.is_none());
    }

    #[test]
    fn structured_ttml_nested_background_vocals_are_not_main_words() {
        let xml = r#"<tt xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><p begin="1s" end="3s"><span begin="1s" end="1.5s">Main </span><span ttm:role="x-bg" begin="1.2s" end="2s"><span begin="1.2s" end="1.5s">background </span><span begin="1.5s" end="2s">vocal</span></span><span begin="2s" end="3s">line</span></p></body></tt>"#;
        let lines = parse_ttml_aaml(xml);
        let words = lines[0].words.as_ref().unwrap();

        assert_eq!(lines[0].text, "Main line");
        assert_eq!(
            words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>(),
            ["Main ", "line"]
        );
    }

    #[test]
    fn structured_ttml_agent_metadata_does_not_enter_lyrics() {
        let xml = r#"<tt xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><head><metadata><ttm:agent type="person" xml:id="v1"><ttm:name>Singer One</ttm:name></ttm:agent><ttm:agent type="person" xml:id="v2"><ttm:name>Singer Two</ttm:name></ttm:agent></metadata></head><body><p begin="1s" end="2s" ttm:agent="v1">First</p><p begin="2s" end="3s" ttm:agent="v2">Second</p></body></tt>"#;
        let lines = parse_ttml_aaml(xml);

        assert_eq!(
            lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>(),
            ["First", "Second"]
        );
    }

    #[test]
    fn structured_ttml_preserves_overlapping_main_lines() {
        let xml = r#"<tt><body><div><p begin="1s" end="3s">First voice</p><p begin="2s" end="4s">Second voice</p></div></body></tt>"#;
        let lines = parse_ttml_aaml(xml);

        assert_eq!(lines.len(), 2);
        assert_eq!((lines[0].time_ms, lines[0].end_time_ms), (Some(1000), Some(3000)));
        assert_eq!((lines[1].time_ms, lines[1].end_time_ms), (Some(2000), Some(4000)));
    }

    #[test]
    fn structured_ttml_tolerates_unknown_namespaced_attributes() {
        let xml = r#"<tt xmlns:itunes="http://itunes.apple.com/lyric-ttml-extensions" xmlns:custom="urn:test" itunes:timing="Word"><body><div itunes:song-part="Verse" custom:flag="yes"><p begin="1s" end="2s" itunes:key="L1" custom:value="ignored">Line</p></div></body></tt>"#;
        let lines = parse_ttml_aaml(xml);

        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Line");
    }

    #[test]
    fn structured_ttml_ignores_unknown_auxiliary_roles_and_invalid_intervals() {
        let xml = r#"<tt xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><p begin="1s" end="2s">Main<span ttm:role="x-roman"><span begin="1s" end="2s">noise</span></span><span begin="bad" end="999999999999999999999999s"> visible</span></p></body></tt>"#;
        let lines = parse_ttml_aaml(xml);

        assert_eq!(lines[0].text, "Main visible");
        assert!(lines[0].words.is_none());
    }

    #[test]
    fn structured_ttml_malformed_tail_rejects_the_whole_document() {
        let xml = r#"<tt><body><p begin="1s" end="2s">Complete</p><p begin="2s"><span>broken</p></body></tt>"#;
        let lines = parse_ttml_aaml(xml);

        assert!(lines.is_empty());
        assert!(parse_lrc_or_ttml(xml).is_empty());
    }

    #[test]
    fn structured_ttml_unclosed_document_rejects_a_complete_prefix() {
        let xml = r#"<tt><body><p begin="1s" end="2s">Complete</p><p begin="2s">unfinished"#;
        assert!(parse_ttml_aaml(xml).is_empty());
    }

    #[test]
    fn structured_ttml_untimed_wrapper_keeps_timed_main_children() {
        let xml = r#"<tt><body><p begin="1s" end="2s"><span><span begin="1s" end="1.5s">Hel</span><span begin="1.5s" end="2s">lo</span></span></p></body></tt>"#;
        let lines = parse_ttml_aaml(xml);
        let words = lines[0].words.as_ref().unwrap();
        assert_eq!(lines[0].text, "Hello");
        assert_eq!(words.len(), 2);
        assert_eq!((words[0].start_ms, words[0].end_ms), (1000, 1500));
        assert_eq!((words[1].start_ms, words[1].end_ms), (1500, 2000));
    }

    #[test]
    fn structured_ttml_timed_wrapper_does_not_duplicate_timed_children() {
        let xml = r#"<tt><body><p begin="1s" end="2s"><span begin="1s" end="2s"><span begin="1s" end="1.5s">Hel</span><span begin="1.5s" end="2s">lo</span></span></p></body></tt>"#;
        let lines = parse_ttml_aaml(xml);
        let words = lines[0].words.as_ref().unwrap();
        assert_eq!(lines[0].text, "Hello");
        assert_eq!(words.len(), 2);
        assert_eq!((words[0].start_ms, words[0].end_ms), (1000, 1500));
        assert_eq!((words[1].start_ms, words[1].end_ms), (1500, 2000));
    }

    #[test]
    fn structured_ttml_ruby_base_is_main_but_annotation_is_not() {
        let xml = r#"<tt xmlns:tts="http://www.w3.org/ns/ttml#styling"><body><p begin="1s" end="2s"><span tts:ruby="container"><span tts:ruby="base" begin="1s" end="1.5s">漢</span><span tts:ruby="textContainer"><span tts:ruby="text" begin="1s" end="1.5s">kan</span></span></span><span begin="1.5s" end="2s">字</span></p></body></tt>"#;
        let lyrics = from_parsed("TTML Test", parse_ttml_aaml(xml)).unwrap();
        assert_eq!(lyrics.lines[0].text, "漢字");
        assert_eq!(lyrics.lines[0].words.as_ref().unwrap().len(), 2);
        assert!(has_genuine_word_timings(&lyrics));
    }

    #[test]
    fn structured_ttml_unknown_roles_and_unrelated_role_namespace_stay_main() {
        let xml = r#"<tt xmlns:ttm="http://www.w3.org/ns/ttml#metadata" xmlns:custom="urn:custom"><body><p begin="1s" end="2s" ttm:role="dialog"><span begin="1s" end="1.5s" ttm:role="future-main">Hello </span><span begin="1.5s" end="2s" custom:role="x-bg">world</span></p></body></tt>"#;
        let lines = parse_ttml_aaml(xml);
        assert_eq!(lines[0].text, "Hello world");
        assert_eq!(lines[0].words.as_ref().unwrap().len(), 2);
    }

    #[test]
    fn structured_ttml_auxiliary_role_uses_namespace_not_prefix_spelling() {
        let xml = r#"<tt xmlns:meta="http://www.w3.org/ns/ttml#metadata"><body><p begin="1s" end="2s">Main<span meta:role="x-translation">Translated</span></p></body></tt>"#;
        let lines = parse_ttml_aaml(xml);
        assert_eq!(lines[0].text, "Main");
        assert_eq!(lines[0].translation.as_deref(), Some("Translated"));
    }

    #[test]
    fn structured_ttml_known_auxiliary_roles_stay_out_of_main_timing() {
        let xml = r#"<tt xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><p begin="1s" end="2s"><span begin="1s" end="1.5s">Hello </span><span begin="1.5s" end="2s">world</span><span ttm:role="x-translation" begin="1s" end="2s">Halo dunia</span><span ttm:role="x-roman" begin="1s" end="2s">he-lo</span><span ttm:role="x-bg" begin="1s" end="2s">echo</span></p></body></tt>"#;
        let lines = parse_ttml_aaml(xml);
        assert_eq!(lines[0].text, "Hello world");
        assert_eq!(lines[0].translation.as_deref(), Some("Halo dunia"));
        assert_eq!(lines[0].words.as_ref().unwrap().len(), 2);
    }

    #[test]
    fn structured_ttml_begin_plus_duration_resolves_word_end() {
        let xml = r#"<tt><body><p begin="1s" end="2s"><span begin="1s" dur="400ms">Hello </span><span begin="1.4s" end="2s">world</span></p></body></tt>"#;
        let words = parse_ttml_aaml(xml)[0].words.clone().unwrap();
        assert_eq!((words[0].start_ms, words[0].end_ms), (1000, 1400));
    }

    #[test]
    fn structured_ttml_explicit_end_precedes_duration_fallback() {
        let xml = r#"<tt><body><p begin="1s" end="2s"><span begin="1s" end="1.25s" dur="500ms">Hello </span><span begin="1.25s" end="2s">world</span></p></body></tt>"#;
        let words = parse_ttml_aaml(xml)[0].words.clone().unwrap();
        assert_eq!(words[0].end_ms, 1250);
    }

    #[test]
    fn structured_ttml_begin_only_uses_next_main_start_then_final_line_end() {
        let xml = r#"<tt><body><p begin="1s" end="3s"><span begin="1s">Hello </span><span begin="2s">world</span></p></body></tt>"#;
        let words = parse_ttml_aaml(xml)[0].words.clone().unwrap();
        assert_eq!((words[0].start_ms, words[0].end_ms), (1000, 2000));
        assert_eq!((words[1].start_ms, words[1].end_ms), (2000, 3000));
    }

    #[test]
    fn structured_ttml_unresolved_begin_only_keeps_text_without_fake_timing() {
        let xml =
            r#"<tt><body><p begin="1s"><span begin="1s" dur="bad">Hello</span></p></body></tt>"#;
        let lines = parse_ttml_aaml(xml);
        assert_eq!(lines[0].text, "Hello");
        assert!(lines[0].words.is_none());
    }

    #[test]
    fn structured_ttml_partial_word_timing_falls_back_to_readable_line() {
        let xml = r#"<tt><body><p begin="1s"><span begin="1s" end="1.5s">Hello </span><span begin="1.5s">world</span></p></body></tt>"#;
        let lines = parse_ttml_aaml(xml);
        assert_eq!(lines[0].text, "Hello world");
        assert!(lines[0].words.is_none());
    }

    #[test]
    fn structured_ttml_auxiliary_timing_cannot_close_a_main_word() {
        let xml = r#"<tt xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><p begin="1s" end="4s"><span begin="1s">Hello </span><span ttm:role="x-translation" begin="1.5s" end="2s">Halo </span><span begin="3s" end="4s">world</span></p></body></tt>"#;
        let lines = parse_ttml_aaml(xml);
        let words = lines[0].words.as_ref().unwrap();
        assert_eq!((words[0].start_ms, words[0].end_ms), (1000, 3000));
        assert_eq!(lines[0].translation.as_deref(), Some("Halo"));
    }

    #[test]
    fn structured_ttml_break_separates_text_without_creating_timing() {
        let xml = r#"<tt><body><p begin="1s" end="2s">Hello<br/>world</p><p begin="2s" end="3s">Good<br></br>bye</p></body></tt>"#;
        let lines = parse_ttml_aaml(xml);
        assert_eq!(lines[0].text, "Hello world");
        assert_eq!(lines[1].text, "Good bye");
        assert!(lines.iter().all(|line| line.words.is_none()));
    }

    #[test]
    fn ttml_detection_does_not_consume_lrc_with_a_literal_ttml_fragment() {
        let lines = parse_lrc_or_ttml("[00:01.00]Hello <tt world");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Hello <tt world");
    }

    #[test]
    fn structured_ttml_requires_a_tt_root_and_keeps_literal_angle_text() {
        for xml in [
            "<html><body><p>Server error</p></body></html>",
            "<response><p>Server error</p></response>",
            "<x:tt xmlns:x=\"urn:not-ttml\"><p>Wrong namespace</p></x:tt>",
            "<tt bogus><p>Malformed TTML</p></tt>",
        ] {
            assert!(parse_ttml_aaml(xml).is_empty());
            assert!(parse_lrc_or_ttml(xml).is_empty());
        }

        let minimal = parse_lrc_or_ttml("<tt><p>Hello</p></tt>");
        assert_eq!(minimal.len(), 1);
        assert_eq!(minimal[0].text, "Hello");

        let prefixed = parse_lrc_or_ttml(
            "<t:tt xmlns:t=\"http://www.w3.org/ns/ttml\"><t:p>Prefixed</t:p></t:tt>",
        );
        assert_eq!(prefixed[0].text, "Prefixed");

        let literal = parse_lrc_or_ttml("<I love you> tonight");
        assert_eq!(literal.len(), 1);
        assert_eq!(literal[0].text, "<I love you> tonight");
        assert!(literal[0].time_ms.is_none());
    }

    #[test]
    fn structured_ttml_rejects_decode_attribute_and_namespace_errors_without_partial_lines() {
        for xml in [
            "<tt><p>Good</p><p>Bad &undefined;</p></tt>",
            "<tt><p>Good</p><p><span begin=1s>Bad</span></p></tt>",
            "<tt><p>Good</p><p><span begin=\"1s\" custom=\"&undefined;\">Bad</span></p></tt>",
            "<tt><p>Good</p><p><unknown:span>Bad</unknown:span></p></tt>",
            "<tt><p>Good</p></tt><tt><p>Second root</p></tt>",
        ] {
            assert!(parse_ttml_aaml(xml).is_empty());
            assert!(parse_lrc_or_ttml(xml).is_empty());
        }
    }

    #[test]
    fn structured_ttml_only_uses_namespaced_metadata_roles() {
        let xml = r#"<tt xmlns:ttm="http://www.w3.org/ns/ttml#metadata" xmlns:meta="http://www.w3.org/ns/ttml#metadata" xmlns:custom="urn:custom"><p>One<span role="x-bg">bare</span><span custom:role="x-bg">custom</span><span ttm:role="x-bg">ignored</span><span meta:role="x-translation">Translated</span></p></tt>"#;
        let lines = parse_ttml_aaml(xml);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Onebarecustom");
        assert_eq!(lines[0].translation.as_deref(), Some("Translated"));

        let bare_paragraph = parse_ttml_aaml("<tt><p role=\"x-bg\">Still main</p></tt>");
        assert_eq!(bare_paragraph[0].text, "Still main");
        let auxiliary_paragraph = parse_ttml_aaml(
            "<tt xmlns:ttm=\"http://www.w3.org/ns/ttml#metadata\"><p ttm:role=\"x-bg\">Not main</p></tt>",
        );
        assert!(auxiliary_paragraph.is_empty());
    }

    #[test]
    fn structured_ttml_never_skips_an_invalid_immediate_next_word_for_end_inference() {
        for xml in [
            r#"<tt><p begin="1s" end="3s"><span begin="1s">A</span><span begin="1s" end="2s">B</span></p></tt>"#,
            r#"<tt><p begin="1s" end="3s"><span begin="1s">A</span><span begin="0.5s" end="2s">B</span></p></tt>"#,
            r#"<tt><p begin="1s" end="1001s"><span begin="1s">A</span><span begin="0.5s">B</span><span begin="1000s" end="1001s">C</span></p></tt>"#,
            r#"<tt><p begin="1s" end="1001s"><span begin="1s">A</span><span begin="bad">B</span><span begin="1000s" end="1001s">C</span></p></tt>"#,
        ] {
            let lines = parse_ttml_aaml(xml);
            assert_eq!(lines.len(), 1);
            assert!(lines[0].words.is_none());
            assert!(matches!(lines[0].text.as_str(), "AB" | "ABC"));
        }
    }

    #[test]
    fn structured_ttml_unresolved_middle_token_keeps_complete_line_without_word_badge() {
        let xml = r#"<tt><p begin="1s" end="4s"><span begin="1s" end="1.5s">A</span><span begin="bad">B</span><span begin="3s" end="4s">C</span></p></tt>"#;
        let lyrics = from_parsed("TTML Test", parse_ttml_aaml(xml)).unwrap();
        assert_eq!(lyrics.lines[0].text, "ABC");
        assert!(lyrics.lines[0].words.is_none());
        assert!(!has_genuine_word_timings(&lyrics));
    }

    #[test]
    fn structured_ttml_rejects_nested_paragraphs_without_leaking_an_outer_line() {
        let xml = "<tt><p begin=\"1s\">Outer<p begin=\"2s\">Inner</p>tail</p></tt>";
        assert!(parse_ttml_aaml(xml).is_empty());
        assert!(parse_lrc_or_ttml(xml).is_empty());
    }

    #[test]
    fn structured_ttml_ruby_annotation_cannot_create_false_word_timing() {
        let xml = r#"<tt xmlns:tts="http://www.w3.org/ns/ttml#styling"><body><p begin="1s" end="2s">Hello world<span tts:ruby="textContainer"><span tts:ruby="text" begin="1s" end="1.5s">hel</span><span tts:ruby="text" begin="1.5s" end="2s">lo</span></span></p></body></tt>"#;
        let lyrics = from_parsed("TTML Test", parse_ttml_aaml(xml)).unwrap();
        assert_eq!(lyrics.lines[0].text, "Hello world");
        assert!(lyrics.lines[0].words.is_none());
        assert!(!has_genuine_word_timings(&lyrics));
    }

    #[test]
    fn structured_ttml_real_words_still_pass_genuine_timing_detection() {
        let lines = parse_ttml_aaml(
            r#"<tt><body><p begin="10s" end="11s"><span begin="10s" end="10.5s">Hello </span><span begin="10.5s" end="11s">world</span></p></body></tt>"#,
        );
        let lyrics = from_parsed("TTML Test", lines).unwrap();

        assert!(has_genuine_word_timings(&lyrics));
    }

    #[test]
    fn structured_ttml_auxiliary_spans_cannot_create_false_word_timing() {
        let lines = parse_ttml_aaml(
            r#"<tt xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><p begin="10s" end="11s">Hello world<span ttm:role="x-translation" begin="10s" end="10.5s"><span begin="10s" end="10.25s">Halo </span><span begin="10.25s" end="10.5s">dunia</span></span></p></body></tt>"#,
        );
        let lyrics = from_parsed("TTML Test", lines).unwrap();

        assert_eq!(lyrics.lines[0].text, "Hello world");
        assert_eq!(lyrics.lines[0].translation.as_deref(), Some("Halo dunia"));
        assert!(lyrics.lines[0].words.is_none());
        assert!(!has_genuine_word_timings(&lyrics));
    }

    #[test]
    fn parses_elrc_inline_word_timestamps() {
        let lrc = "[00:10.00]<00:10.00>Hello <00:10.50>world";
        let lines = parse_elrc(lrc);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].time_ms, Some(10000));
        assert_eq!(lines[0].text, "Hello world");
        let words = lines[0].words.as_ref().unwrap();
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].text, "Hello ");
        assert_eq!(words[0].start_ms, 10000);
        assert_eq!(words[0].end_ms, 10500);
        assert_eq!(words[1].text, "world");
        assert_eq!(words[1].start_ms, 10500);
        assert!(words[1].end_ms >= words[1].start_ms);
    }

    #[test]
    fn elrc_each_token_ends_when_the_next_one_starts() {
        let lines = parse_elrc("[00:12.00]<00:12.00>I <00:12.30>see <00:12.65>trees");
        let words = lines[0].words.as_ref().unwrap();
        assert_eq!(words.len(), 3);
        assert_eq!((words[0].start_ms, words[0].end_ms), (12000, 12300));
        assert_eq!((words[1].start_ms, words[1].end_ms), (12300, 12650));
        assert_eq!(words[2].start_ms, 12650);
        assert!(words[2].end_ms >= words[2].start_ms);
    }

    #[test]
    fn elrc_final_token_uses_the_next_line_as_its_boundary() {
        let lines = parse_elrc("[00:10.00]<00:10.00>Hello <00:10.50>world\n[00:12.00]Next line");
        let words = lines[0].words.as_ref().unwrap();
        assert_eq!(words[1].end_ms, 12000);
    }

    #[test]
    fn standard_lrc_remains_line_synced_only() {
        let lines = parse_elrc("[00:10.00]Hello world");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].time_ms, Some(10000));
        assert_eq!(lines[0].text, "Hello world");
        assert!(lines[0].words.is_none());
    }

    #[test]
    fn whole_line_token_is_not_genuine_word_sync() {
        let lyrics = Lyrics {
            source: "Line Token Provider".into(),
            synced: true,
            instrumental: false,
            lines: vec![LyricLine {
                time_ms: Some(10_000),
                end_time_ms: Some(11_000),
                text: "Hello world".into(),
                words: Some(vec![LyricWord {
                    text: "Hello world".into(),
                    start_ms: 10_000,
                    end_ms: 11_000,
                }]),
                translation: None,
                romanized: None,
                romanized_words: None,
                agent: None,
            }],
            authors: Vec::new(),
            via: None,
        };

        let quality = provider_word_quality(&lyrics);
        assert_eq!(quality.valid_tokens, 1);
        assert_eq!(quality.multi_token_lines, 0);
        assert!(!has_genuine_word_timings(&lyrics));
    }

    #[test]
    fn whole_line_tokens_on_multiple_lines_are_not_genuine_word_sync() {
        let lines = [(10_000, 11_000, "Hello world"), (12_000, 13_000, "Second line")]
            .into_iter()
            .map(|(start_ms, end_ms, text)| LyricLine {
                time_ms: Some(start_ms),
                end_time_ms: Some(end_ms),
                text: text.into(),
                words: Some(vec![LyricWord { text: text.into(), start_ms, end_ms }]),
                translation: None,
                romanized: None,
                romanized_words: None,
                agent: None,
            })
            .collect();
        let lyrics = Lyrics {
            source: "Line Token Provider".into(),
            synced: true,
            instrumental: false,
            lines,
            authors: Vec::new(),
            via: None,
        };

        let quality = provider_word_quality(&lyrics);
        assert_eq!(quality.valid_tokens, 2);
        assert_eq!(quality.timed_lines, 2);
        assert_eq!(quality.multi_token_lines, 0);
        assert!(!has_genuine_word_timings(&lyrics));
    }

    #[test]
    fn isolated_word_interval_does_not_make_a_full_lyric_word_synced() {
        let mut lines = (0..8)
            .map(|index| {
                LyricLine::simple(Some(index * 2_000), format!("Ordinary line number {index}"))
            })
            .collect::<Vec<_>>();
        lines[3].words =
            Some(vec![LyricWord { text: "accidental".into(), start_ms: 6_000, end_ms: 6_300 }]);
        let lyrics = Lyrics {
            source: "Malformed Provider".into(),
            synced: true,
            instrumental: false,
            lines,
            authors: Vec::new(),
            via: None,
        };

        let quality = provider_word_quality(&lyrics);
        assert_eq!(quality.valid_tokens, 1);
        assert_eq!(quality.timed_lines, 1);
        assert_eq!(quality.non_empty_lines, 8);
        assert!(!has_genuine_word_timings(&lyrics));
        assert_eq!(lyrics_quality(&lyrics), LyricsQuality::LineSynced);
    }

    #[test]
    fn two_timed_words_on_one_line_are_genuine_word_sync() {
        let lyrics = Lyrics {
            source: "Timed Provider".into(),
            synced: true,
            instrumental: false,
            lines: vec![LyricLine {
                time_ms: Some(10_000),
                end_time_ms: Some(11_000),
                text: "Hello world".into(),
                words: Some(vec![
                    LyricWord { text: "Hello ".into(), start_ms: 10_000, end_ms: 10_500 },
                    LyricWord { text: "world".into(), start_ms: 10_500, end_ms: 11_000 },
                ]),
                translation: None,
                romanized: None,
                romanized_words: None,
                agent: None,
            }],
            authors: Vec::new(),
            via: None,
        };

        let quality = provider_word_quality(&lyrics);
        assert_eq!(quality.valid_tokens, 2);
        assert_eq!(quality.timed_lines, 1);
        assert_eq!(quality.multi_token_lines, 1);
        assert!(has_genuine_word_timings(&lyrics));
        assert_eq!(lyrics_quality(&lyrics), LyricsQuality::WordSynced);
    }

    #[test]
    fn short_one_line_partial_timing_remains_genuine_word_sync() {
        let lyrics =
            from_parsed("eLRC Provider", parse_elrc("[00:10.00]<00:10.00>Hello <00:10.50>world"))
                .unwrap();

        let quality = provider_word_quality(&lyrics);
        assert_eq!(quality.valid_tokens, 1);
        assert_eq!(quality.multi_token_lines, 0);
        assert!(quality.timed_text_chars < quality.lyric_text_chars);
        assert!(has_genuine_word_timings(&lyrics));
    }

    #[test]
    fn canonical_word_quality_drives_ranking_and_candidate_flags() {
        let cases = [
            from_parsed("Line Provider", parse_lrc("[00:10.00]Line only")).unwrap(),
            parse_youlyplus_response(&serde_json::json!({
                "lyrics": [{
                    "time": 10000,
                    "text": "Word timing",
                    "syllabus": [
                        { "time": 10000, "duration": 300, "text": "Word " },
                        { "time": 10300, "duration": 400, "text": "timing" }
                    ]
                }]
            }))
            .unwrap(),
        ];

        for lyrics in cases {
            let canonical = has_genuine_word_timings(&lyrics);
            let auto_ranks_as_words = lyrics_quality(&lyrics) == LyricsQuality::WordSynced;
            let candidate_has_words = has_genuine_word_timings(&lyrics);
            assert_eq!(auto_ranks_as_words, canonical);
            assert_eq!(candidate_has_words, canonical);
        }
    }

    #[test]
    fn youlyplus_prefers_structured_words_over_synced_lrc_and_preserves_duration() {
        let response = serde_json::json!({
            "syncedLyrics": "[00:10.00]Hello world",
            "lyrics": [{
                "time": 10000,
                "duration": 1200,
                "text": "Hello world",
                "syllabus": [
                    { "time": 10000, "duration": 200, "text": "Hello " },
                    { "time": 10500, "duration": 700, "text": "world" }
                ]
            }]
        });

        let lyrics = parse_youlyplus_response(&response).unwrap();
        assert_eq!(lyrics_quality(&lyrics), LyricsQuality::WordSynced);
        let words = lyrics.lines[0].words.as_ref().unwrap();
        assert_eq!(words.len(), 2);
        assert_eq!((words[0].start_ms, words[0].end_ms), (10000, 10200));
        assert_eq!((words[1].start_ms, words[1].end_ms), (10500, 11200));
    }

    #[test]
    fn youlyplus_missing_syllable_duration_uses_real_boundaries() {
        let response = serde_json::json!({
            "lyrics": [{
                "time": 12000,
                "duration": 1000,
                "text": "I see",
                "syllabus": [
                    { "time": 12000, "text": "I " },
                    { "time": 12300, "text": "see" }
                ]
            }]
        });

        let lyrics = parse_youlyplus_response(&response).unwrap();
        let words = lyrics.lines[0].words.as_ref().unwrap();
        assert_eq!((words[0].start_ms, words[0].end_ms), (12000, 12300));
        assert_eq!((words[1].start_ms, words[1].end_ms), (12300, 13000));
    }

    #[test]
    fn youlyplus_line_sync_is_a_valid_fallback() {
        let lyrics = parse_youlyplus_response(&serde_json::json!({
            "syncedLyrics": "[00:10.00]Hello\n[00:12.00]world"
        }))
        .unwrap();
        assert_eq!(lyrics_quality(&lyrics), LyricsQuality::LineSynced);
        assert_eq!(lyrics.lines.len(), 2);
        assert!(lyrics.lines.iter().all(|line| line.words.is_none()));
    }

    #[test]
    fn youlyplus_synced_elrc_keeps_word_timing() {
        let lyrics = parse_youlyplus_response(&serde_json::json!({
            "syncedLyrics": "[00:10.00]<00:10.00>Hello <00:10.50>world"
        }))
        .unwrap();
        assert_eq!(lyrics_quality(&lyrics), LyricsQuality::WordSynced);
        let words = lyrics.lines[0].words.as_ref().unwrap();
        assert_eq!((words[0].start_ms, words[0].end_ms), (10000, 10500));
        assert_eq!(words[1].start_ms, 10500);
    }

    #[test]
    fn youlyplus_synced_lyrics_rank_above_plain_lyrics() {
        let lyrics = parse_youlyplus_response(&serde_json::json!({
            "syncedLyrics": "[00:10.00]Synced line",
            "plainLyrics": "Plain line"
        }))
        .unwrap();
        assert_eq!(lyrics_quality(&lyrics), LyricsQuality::LineSynced);
        assert_eq!(lyrics.lines[0].text, "Synced line");
    }

    #[test]
    fn youlyplus_quality_orders_words_then_lines_then_plain() {
        let plain = plain_from_text(Some("Plain line"), "YouLyPlus").unwrap();
        let line = from_parsed("YouLyPlus", parse_lrc("[00:10.00]Synced line")).unwrap();
        let words = parse_youlyplus_response(&serde_json::json!({
            "lyrics": [{
                "time": 10000,
                "text": "Word sync",
                "syllabus": [
                    { "time": 10000, "duration": 300, "text": "Word " },
                    { "time": 10300, "duration": 400, "text": "sync" }
                ]
            }]
        }))
        .unwrap();

        assert!(lyrics_quality(&words) > lyrics_quality(&line));
        assert!(lyrics_quality(&line) > lyrics_quality(&plain));
    }

    #[test]
    fn youlyplus_mirror_ranking_replaces_an_early_line_result_with_words() {
        let line = parse_youlyplus_response(&serde_json::json!({
            "syncedLyrics": "[00:10.00]Line only"
        }))
        .unwrap();
        let words = parse_youlyplus_response(&serde_json::json!({
            "lyrics": [{
                "time": 10000,
                "text": "Word sync",
                "syllabus": [
                    { "time": 10000, "duration": 300, "text": "Word " },
                    { "time": 10300, "duration": 400, "text": "sync" }
                ]
            }]
        }))
        .unwrap();

        let selected = [line, words].into_iter().fold(None, prefer_richer_lyrics).unwrap();
        assert_eq!(lyrics_quality(&selected), LyricsQuality::WordSynced);
        assert!(has_genuine_word_timings(&selected));
    }

    #[test]
    fn resolve_providers_handles_custom_priority_and_fallbacks() {
        let db = crate::db::Db::open(std::path::Path::new(":memory:")).unwrap();
        // Default when unset
        assert_eq!(
            resolve_providers(&db),
            vec![
                "betterlyrics",
                "amll",
                "karaokemugen",
                "youlyplus",
                "unison",
                "paxsenix",
                "lrclib",
                "ytm",
                "qq",
                "kugou"
            ]
        );

        // Comma separated list
        db.set_setting("lyrics_providers", "lrclib, betterlyrics, kugou");
        assert_eq!(resolve_providers(&db), vec!["lrclib", "betterlyrics", "kugou"]);
        assert!(!resolve_providers(&db).iter().any(|provider| provider == "amll"));
        assert!(!resolve_providers(&db).iter().any(|provider| provider == "karaokemugen"));

        db.set_setting("lyrics_providers", "karaokemugen, amll, lrclib");
        assert_eq!(resolve_providers(&db), vec!["karaokemugen", "amll", "lrclib"]);

        // JSON list
        db.set_setting("lyrics_providers", "[\"ytm\", \"qq\"]");
        assert_eq!(resolve_providers(&db), vec!["ytm", "qq"]);
    }

    #[test]
    fn manual_discovery_builds_tasks_only_for_enabled_providers() {
        let custom_enabled = CustomLyricProvider {
            id: "custom-enabled".into(),
            name: "Enabled custom".into(),
            url: "https://example.test/{title}".into(),
            format: "lrc".into(),
            enabled: true,
        };
        let custom_disabled = CustomLyricProvider {
            id: "custom-disabled".into(),
            name: "Disabled custom".into(),
            url: "https://example.test/{title}".into(),
            format: "lrc".into(),
            enabled: false,
        };
        let configured =
            vec!["lrclib".into(), "karaokemugen".into(), "amll".into(), "unison".into()];

        let providers = manual_search_providers(&configured, vec![custom_enabled, custom_disabled]);
        let keys: Vec<_> = providers.iter().map(|(provider, _)| provider.key()).collect();

        assert_eq!(keys, vec!["lrclib", "karaokemugen", "amll", "unison", "custom-enabled"]);
        assert_eq!(providers[1].1, 1);
        let disabled = manual_search_providers(&["lrclib".into()], Vec::new());
        assert!(!disabled.iter().any(|(provider, _)| provider.key() == "amll"));
        assert!(!disabled.iter().any(|(provider, _)| provider.key() == "karaokemugen"));
        assert!(!keys.contains(&"qq"));
        assert!(!keys.contains(&"custom-disabled"));
    }

    #[test]
    fn elrc_keeps_non_ascii_text_intact() {
        // Text before the first word tag goes through the char-by-char path, which used to walk
        // byte offsets as if they were char offsets and shredded anything multi-byte.
        let lines = parse_elrc("[00:12.00]私は<00:12.50>歌う");
        assert_eq!(lines[0].text, "私は歌う");
        let words = lines[0].words.as_ref().unwrap();
        assert_eq!(words.len(), 1);
        assert_eq!(words[0].text, "歌う");
        assert_eq!(words[0].start_ms, 12500);
        assert_eq!(words[0].end_ms, 12500);
    }

    #[test]
    fn lyrics_cache_rejects_v1_entries_and_round_trips_v2() {
        let lyrics = Lyrics {
            source: "Test Provider".into(),
            synced: true,
            instrumental: false,
            lines: vec![LyricLine::simple(Some(10000), "Hello world".into())],
            authors: Vec::new(),
            via: None,
        };

        let legacy = serde_json::to_string(&lyrics).unwrap();
        assert!(deserialize_cached_lyrics(&legacy).is_none());

        let v1 = serde_json::json!({ "version": 1, "lyrics": lyrics.clone() });
        assert!(deserialize_cached_lyrics(&v1.to_string()).is_none());

        let encoded = serialize_cached_lyrics(&lyrics).unwrap();
        let value: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        assert_eq!(value.get("version").and_then(|v| v.as_u64()), Some(2));
        let decoded = deserialize_cached_lyrics(&encoded).unwrap();
        assert_eq!(decoded.source, lyrics.source);
        assert_eq!(decoded.lines[0].text, lyrics.lines[0].text);

        let mut future = value;
        future["version"] = serde_json::json!(LYRICS_CACHE_VERSION + 1);
        assert!(deserialize_cached_lyrics(&future.to_string()).is_none());
    }

    #[test]
    fn unison_positive_cache_policy_does_not_change_other_providers() {
        let unison = Lyrics {
            source: UNISON_SOURCE.into(),
            synced: false,
            instrumental: false,
            lines: vec![LyricLine::simple(None, "Unison lyric".into())],
            authors: Vec::new(),
            via: None,
        };
        let existing = Lyrics { source: "LRCLIB".into(), ..unison.clone() };

        assert!(!positive_lyrics_cache_allowed(&unison));
        assert!(positive_lyrics_cache_allowed(&existing));
    }

    #[test]
    fn manual_unison_apply_skips_persistence_while_existing_providers_persist() {
        let db = crate::db::Db::open(std::path::Path::new(":memory:")).unwrap();
        let unison = Lyrics {
            source: UNISON_SOURCE.into(),
            synced: false,
            instrumental: false,
            lines: vec![LyricLine::simple(None, "Unison lyric".into())],
            authors: Vec::new(),
            via: None,
        };
        let existing = Lyrics { source: "LRCLIB".into(), ..unison.clone() };

        assert!(!persist_selected_lyrics(&db, "unison-track", &unison));
        assert!(db.get_lyrics("unison-track", now_secs(), MISS_TTL_SECS).is_none());

        assert!(persist_selected_lyrics(&db, "existing-track", &existing));
        let stored = db
            .get_lyrics("existing-track", now_secs(), MISS_TTL_SECS)
            .and_then(|entry| entry)
            .and_then(|json| deserialize_cached_lyrics(&json));
        assert_eq!(stored.map(|lyrics| lyrics.source), Some("LRCLIB".into()));
    }

    #[test]
    fn karaoke_mugen_positive_result_is_not_persisted() {
        let db = crate::db::Db::open(std::path::Path::new(":memory:")).unwrap();
        let lyrics = from_parsed(
            KARAOKE_MUGEN_SOURCE,
            vec![LyricLine::simple(Some(1000), "Provider lyric".into())],
        )
        .unwrap();
        assert!(!positive_lyrics_cache_allowed(&lyrics));
        assert!(!persist_selected_lyrics(&db, "karaoke-track", &lyrics));
        assert!(db.get_lyrics("karaoke-track", now_secs(), MISS_TTL_SECS).is_none());
    }

    #[test]
    fn unison_candidate_word_badge_uses_canonical_timing_quality() {
        let genuine = decode_unison_response(&unison_body(
            "lrc",
            "richsync",
            "[00:10.00]<00:10.00>Hello <00:10.50>world\n[00:11.00]Next line",
        ))
        .unwrap()
        .unwrap();
        let line_only = decode_unison_response(&unison_body(
            "lrc",
            "linesync",
            "[00:10.00]Hello world\n[00:11.00]Next line",
        ))
        .unwrap()
        .unwrap();

        assert!(has_genuine_word_timings(&genuine));
        assert!(!has_genuine_word_timings(&line_only));
    }

    #[test]
    fn lyrics_cache_versioning_does_not_change_negative_cache_ttl() {
        let db = crate::db::Db::open(std::path::Path::new(":memory:")).unwrap();
        let fetched_at = 1_000;
        db.put_lyrics("missing", None, fetched_at);

        assert!(matches!(
            db.get_lyrics("missing", fetched_at + MISS_TTL_SECS, MISS_TTL_SECS),
            Some(None)
        ));
        assert!(db.get_lyrics("missing", fetched_at + MISS_TTL_SECS + 1, MISS_TTL_SECS).is_none());
    }

    #[test]
    fn from_parsed_derives_synced_from_the_lines() {
        // TTML with no `begin` parses to real lines carrying no cue. Declaring those synced is
        // what put the UI in a synced view whose highlight could never move.
        let untimed = parse_lrc_or_ttml("<tt><body><div><p>no timing here</p></div></body></tt>");
        assert!(!untimed.is_empty());
        assert!(!from_parsed("X", untimed).unwrap().synced);

        // Same for a JSON payload whose items carry text but no time.
        let json = parse_lrc_or_ttml(r#"[{"text":"one"},{"text":"two"}]"#);
        assert!(!json.is_empty());
        assert!(!from_parsed("X", json).unwrap().synced);

        let timed = parse_lrc_or_ttml("[00:01.00]one\n[00:02.00]two");
        assert!(from_parsed("X", timed).unwrap().synced);

        assert!(from_parsed("X", Vec::new()).is_none());
    }

    /// Real search shapes: the original is not first, and a remix sits inside the
    /// tolerance window, so only closest-match picks the right cut.
    #[test]
    fn best_by_duration_skips_remixes_and_wrong_cuts() {
        let secs = |t: &(f64, &str)| Some(t.0);
        // Kugou's actual top hit for "Shape of You" is a 263s edit of a 233s song.
        let kugou = [(263.0, "wrong cut"), (251.0, "dj edit"), (233.0, "original")];
        assert_eq!(best_by_duration(Some(233.0), &kugou, secs).unwrap().1, "original");
        // Ranked remix second: both inside 5s window, closest distance breaks the tie.
        let remix_cands = [(233.7, "original"), (231.2, "club remix")];
        assert_eq!(best_by_duration(Some(233.0), &remix_cands, secs).unwrap().1, "original");
        // Nothing close enough beats a wrong answer.
        assert!(best_by_duration(Some(233.0), &kugou[..2], secs).is_none());
        // No length on our side: nothing to check, first hit stands.
        assert_eq!(best_by_duration(None, &kugou, secs).unwrap().1, "wrong cut");
        // A hit with no length of its own still gets used rather than silently dropped.
        let unknown = [(0.0, "no duration")];
        let none = |_: &(f64, &str)| None;
        assert_eq!(best_by_duration(Some(233.0), &unknown, none).unwrap().1, "no duration");
    }

    #[test]
    fn lrc_mux_combines_lines_and_word_sources() {
        let primary = vec![LyricLine::simple(Some(10000), "Hello world".into())];
        let word_source = vec![LyricLine {
            time_ms: Some(10100),
            end_time_ms: Some(14000),
            text: "Hello world".into(),
            words: Some(vec![LyricWord { text: "Hello ".into(), start_ms: 10100, end_ms: 12000 }]),
            translation: Some("Halo dunia".into()),
            romanized: None,
            romanized_words: None,
            agent: None,
        }];
        let muxed = lrc_mux(primary, word_source);
        assert_eq!(muxed.len(), 1);
        assert!(muxed[0].words.is_some());
        assert_eq!(muxed[0].translation.as_deref(), Some("Halo dunia"));
    }

    /// Are the external providers still alive? Hits all three for real, so it is NOT in the default
    /// run (context/17: network tests are opt-in, or `cargo test` fails offline):
    ///   cargo test -p nocturne-app --lib -- --ignored --nocapture
    #[tokio::test]
    #[ignore = "hits live lyrics APIs"]
    async fn providers_are_alive() {
        let req = LyricsRequest {
            video_id: "test".into(),
            title: "Shape of You".into(),
            artists: "Ed Sheeran".into(),
            album: None,
            duration: Some(233.0),
        };
        let mut alive = 0;
        for (name, hit) in [
            ("Better Lyrics", betterlyrics_get(&req).await),
            ("QQ Music", qqmusic_get(&req).await),
            ("Kugou", kugou_get(&req).await),
        ] {
            match hit {
                Ok(Some(l)) => {
                    println!("{name}: {} lines, synced={}", l.lines.len(), l.synced);
                    assert_eq!(l.source, name);
                    assert!(!l.lines.is_empty());
                    alive += 1;
                }
                // Transport errors never reach here: the providers collapse them into Ok(None),
                // which is exactly why a dead one is invisible in normal use.
                Ok(None) => println!("{name}: NO HIT"),
                Err(e) => println!("{name}: ERROR {e}"),
            }
        }
        assert!(alive > 0, "no lyrics from any provider (offline?)");

        // Better Lyrics carries syllable/per-word timings, which the karaoke sweep renders.
        let bl = betterlyrics_get(&req).await.unwrap().expect("Better Lyrics hit");
        assert!(bl.lines.iter().any(|l| l.words.is_some()));
    }
}
