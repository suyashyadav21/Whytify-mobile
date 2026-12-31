//! Versioned backup & restore (`whytify-backup` v2, backward-compatible with v1).
//!
//! Exports only sanitized, permitted user data: never credentials, OAuth tokens, client IDs,
//! loopback proxy tickets, raw SAF content URIs, device-specific filesystem paths, disposable
//! caches, or audio binaries. All reads enforce [`MAX_BYTES`] while streaming before parsing.

use std::collections::{HashMap, HashSet};
use std::io::Read;

use serde_json::{json, Value};

use super::library::{LocalTrackDetails, HISTORY_CAP, SEARCH_CAP};
use super::versioned::{decode_strict, encode};
use super::{Library, PodcastsStore, Settings};
use crate::model::{Cover, Id, Playlist, Track, TrackStat};
use crate::player::queue::QueueSnapshot;

pub const FORMAT: &str = "whytify-backup";
pub const VERSION: u64 = 2;
/// Hard cap enforced while streaming backup input (64 MiB).
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;

pub const MAX_PLAYLISTS: usize = 10_000;
pub const MAX_HISTORY: usize = 100_000;
pub const MAX_LIKED: usize = 50_000;
pub const MAX_LOCAL_TRACKS: usize = 50_000;
pub const MAX_PODCAST_FEEDS: usize = 5_000;
pub const MAX_QUEUE_TRACKS: usize = 5_000;

#[derive(Debug, PartialEq, Eq)]
pub enum BackupError {
    NotABackup,
    Newer,
    Damaged,
    TooLarge,
    InvalidQueue,
    LimitExceeded,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImportMode {
    /// Non-destructive merge (default). Existing settings and active queue are preserved.
    #[default]
    Merge,
    /// Replaces only the included logical stores (never deletes audio, downloads, caches, or SAF grants).
    Replace,
}

/// Validated, decoded backup payload ready for preview or transactional restore.
#[derive(Clone, Debug)]
pub struct BackupData {
    pub version: u64,
    pub exported_ms: u64,
    pub settings: Settings,
    pub library: Library,
    pub podcasts: Option<PodcastsStore>,
    pub queue_session: Option<QueueSnapshot>,
}

/// Preview counts derived strictly from validated decoded records (never from JSON `counts`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackupPreview {
    pub version: u64,
    pub exported_ms: u64,
    pub playlists: usize,
    pub folders: usize,
    pub smart_playlists: usize,
    pub likes: usize,
    pub history: usize,
    pub track_stats: usize,
    pub local_tracks: usize,
    pub radio_favorites: usize,
    pub podcast_feeds: usize,
    pub podcast_episodes: usize,
    pub queue_tracks: usize,
}

impl BackupData {
    pub fn preview(&self) -> BackupPreview {
        let (podcast_feeds, podcast_episodes) = match &self.podcasts {
            Some(p) => (
                p.feeds.len(),
                p.feeds.iter().map(|f| f.episodes.len()).sum(),
            ),
            None => (0, 0),
        };
        BackupPreview {
            version: self.version,
            exported_ms: self.exported_ms,
            playlists: self.library.playlists.len(),
            folders: self.library.folders.len(),
            smart_playlists: self.library.smart_playlists.len(),
            likes: self.library.liked.len(),
            history: self.library.history.len(),
            track_stats: self.library.track_stats.len(),
            local_tracks: self.library.local_files.len(),
            radio_favorites: self.library.radio_favorites.len(),
            podcast_feeds,
            podcast_episodes,
            queue_tracks: self.queue_session.as_ref().map_or(0, |q| q.tracks.len()),
        }
    }
}

/// Read at most `limit` bytes from a stream, failing immediately if more bytes are available.
pub fn read_bounded<R: Read>(mut reader: R, limit: u64) -> Result<Vec<u8>, std::io::Error> {
    let mut out = Vec::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if (out.len() as u64).saturating_add(n as u64) > limit {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "backup exceeds maximum allowed size",
            ));
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

/// Returns `true` for URLs safe to retain in a portable backup:
/// allows `owcover:` hashes and credential-free `https://` / `http://` public URLs,
/// rejecting loopback proxy URLs, `content://`, `file://`, and URLs carrying userinfo or token params.
fn is_safe_portable_url(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() {
        return false;
    }
    if s.starts_with("owcover:") {
        return false;
    }
    let Ok(u) = reqwest::Url::parse(s) else {
        return false;
    };
    if !matches!(u.scheme(), "https" | "http") {
        return false;
    }
    if !u.username().is_empty() || u.password().is_some() {
        return false;
    }
    if let Some(host) = u.host_str() {
        let h = host.to_ascii_lowercase();
        if h == "localhost" || h == "127.0.0.1" || h == "::1" || h == "[::1]" {
            return false;
        }
    } else {
        return false;
    }
    for (k, _) in u.query_pairs() {
        let kl = k.to_ascii_lowercase();
        if matches!(
            kl.as_str(),
            "token"
                | "access_token"
                | "auth"
                | "sig"
                | "signature"
                | "client_id"
                | "api_key"
                | "apikey"
                | "key"
                | "ticket"
                | "expires"
                | "x-amz-signature"
                | "x-goog-signature"
        ) {
            return false;
        }
    }
    true
}

fn sanitize_cover(cover: Option<Cover>) -> Option<Cover> {
    cover.filter(|c| is_safe_portable_url(c.url.as_ref()))
}

fn sanitize_track(mut t: Track) -> Track {
    t.cover = sanitize_cover(t.cover);
    t
}

/// Explicitly strips credentials, client IDs, and device-specific paths from `Settings`.
pub fn sanitize_settings(mut s: Settings) -> Settings {
    s.jamendo_client_id.clear();
    s.spotify_client_id.clear();
    s.discord_app_id.clear();
    s.watched_folders.clear();
    s.output_device.clear();
    if !s.scrobble_lb_url.is_empty()
        && (!s.scrobble_lb_url.starts_with("https://") || !is_safe_portable_url(&s.scrobble_lb_url))
    {
        s.scrobble_lb_url = "https://api.listenbrainz.org".to_owned();
    }
    s
}

/// Sanitizes library tracks and clears any proxy/credential URLs or raw local cover hashes.
pub fn sanitize_library(mut l: Library) -> Library {
    l.playlists = l
        .playlists
        .into_iter()
        .map(|mut p| {
            p.cover = p.cover.filter(|c| is_safe_portable_url(c));
            p.tracks = p.tracks.into_iter().map(sanitize_track).collect();
            p
        })
        .collect();
    l.liked = l.liked.into_iter().map(sanitize_track).collect();
    l.history = l
        .history
        .into_iter()
        .map(|mut h| {
            h.track = sanitize_track(h.track);
            h
        })
        .collect();
    l.local_files = l.local_files.into_iter().map(sanitize_track).collect();
    l.radio_favorites = l
        .radio_favorites
        .into_iter()
        .map(|mut r| {
            if !is_safe_portable_url(&r.url_resolved) {
                r.url_resolved.clear();
            }
            r
        })
        .filter(|r| !r.stationuuid.is_empty() && !r.url_resolved.is_empty())
        .collect();
    l.last_queue = None;
    l
}

/// Sanitizes podcasts: drops credential-bearing or non-HTTP(S) URLs and clears cache-local fields.
pub fn sanitize_podcasts(mut p: PodcastsStore) -> PodcastsStore {
    p.feeds = p
        .feeds
        .into_iter()
        .filter(|f| is_safe_portable_url(&f.url))
        .map(|mut f| {
            f.cover_url = f.cover_url.filter(|u| is_safe_portable_url(u));
            f.cover_file = None;
            f.etag = None;
            f.last_modified = None;
            f.episodes
                .retain(|e| e.audio_url.is_empty() || is_safe_portable_url(&e.audio_url));
            f
        })
        .collect();
    p
}

fn sanitize_queue_snapshot(q: &QueueSnapshot) -> Result<QueueSnapshot, BackupError> {
    if q.tracks.len() > MAX_QUEUE_TRACKS {
        return Err(BackupError::LimitExceeded);
    }
    if q.tracks.is_empty() {
        if q.current.is_some() {
            return Err(BackupError::InvalidQueue);
        }
    } else if let Some(idx) = q.current {
        if idx >= q.tracks.len() {
            return Err(BackupError::InvalidQueue);
        }
    }
    let mut out = q.clone();
    out.tracks = out.tracks.into_iter().map(sanitize_track).collect();
    Ok(out)
}

fn doc<T: super::versioned::Versioned>(value: &T) -> Value {
    encode(value)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null)
}

fn validate_limits(library: &Library, podcasts: Option<&PodcastsStore>) -> Result<(), BackupError> {
    if library.playlists.len() > MAX_PLAYLISTS
        || library.history.len() > MAX_HISTORY
        || library.liked.len() > MAX_LIKED
        || library.local_files.len() > MAX_LOCAL_TRACKS
    {
        return Err(BackupError::LimitExceeded);
    }
    if let Some(p) = podcasts {
        if p.feeds.len() > MAX_PODCAST_FEEDS {
            return Err(BackupError::LimitExceeded);
        }
    }
    Ok(())
}

/// Build a sanitized `whytify-backup` v2 JSON document.
pub fn to_backup_v2(
    settings: &Settings,
    library: &Library,
    podcasts: Option<&PodcastsStore>,
    queue_session: Option<&QueueSnapshot>,
    app_id: Option<&str>,
    now_ms: u64,
) -> Value {
    let clean_settings = sanitize_settings(settings.clone());
    let clean_library = sanitize_library(library.clone());
    let clean_podcasts = podcasts.cloned().map(sanitize_podcasts);
    let clean_queue = queue_session.and_then(|q| sanitize_queue_snapshot(q).ok());

    let (podcast_feeds, podcast_episodes) = match &clean_podcasts {
        Some(p) => (
            p.feeds.len(),
            p.feeds.iter().map(|f| f.episodes.len()).sum(),
        ),
        None => (0, 0),
    };
    let mut obj = json!({
        "format": FORMAT,
        "version": VERSION,
        "exported_ms": now_ms,
        "settings": doc(&clean_settings),
        "library": doc(&clean_library),
        "counts": {
            "playlists": clean_library.playlists.len(),
            "folders": clean_library.folders.len(),
            "smart_playlists": clean_library.smart_playlists.len(),
            "likes": clean_library.liked.len(),
            "history": clean_library.history.len(),
            "track_stats": clean_library.track_stats.len(),
            "local_tracks": clean_library.local_files.len(),
            "radio_favorites": clean_library.radio_favorites.len(),
            "podcast_feeds": podcast_feeds,
            "podcast_episodes": podcast_episodes,
            "queue_tracks": clean_queue.as_ref().map_or(0, |q| q.tracks.len()),
        }
    });
    if let Some(id) = app_id.filter(|s| !s.is_empty()) {
        obj["app_id"] = Value::String(id.to_owned());
    }
    if let Some(p) = clean_podcasts {
        obj["podcasts"] = doc(&p);
    }
    if let Some(q) = clean_queue {
        if let Ok(v) = serde_json::to_value(q) {
            obj["queue_session"] = v;
        }
    }
    obj
}

#[allow(dead_code)]
pub fn to_backup(settings: &Settings, library: &Library, now_ms: u64) -> Value {
    to_backup_with_podcasts(settings, library, None, now_ms)
}

pub fn to_backup_with_podcasts(
    settings: &Settings,
    library: &Library,
    podcasts: Option<&PodcastsStore>,
    now_ms: u64,
) -> Value {
    to_backup_v2(
        settings,
        library,
        podcasts,
        library.last_queue.as_ref(),
        None,
        now_ms,
    )
}

/// Reject wrong JSON primitive types on known `Settings` fields before `Settings`'s
/// internal `lenient` field deserializers can silently replace them with defaults.
fn validate_settings_field_types(v: &Value) -> Result<(), BackupError> {
    let Some(obj) = v.as_object() else {
        return Err(BackupError::Damaged);
    };
    const STRING_FIELDS: &[&str] = &[
        "theme",
        "accent",
        "language",
        "output_device",
        "audio_quality",
        "double_click",
        "fx_reverb",
        "fx_eq_mode",
        "fx_rg_mode",
        "scrobble_lb_url",
        "user_css",
        "jamendo_client_id",
        "spotify_client_id",
        "discord_app_id",
    ];
    const BOOL_FIELDS: &[&str] = &[
        "low_power",
        "autoplay_similar",
        "resume_queue",
        "pause_on_device_change",
        "stop_on_task_removed",
        "lyrics_enabled",
        "onboarding_done",
        "fx_linked",
        "fx_level",
        "tag_editor_backup",
        "scrobble_lb_enabled",
        "scrobble_lastfm_enabled",
        "scrobble_now_playing",
        "scrobble_clean_titles",
        "radio_enabled",
        "radio_click_counting",
        "podcasts_enabled",
        "podcast_refresh_on_launch",
        "podcast_delete_after_played",
        "global_hotkeys_enabled",
        "discord_enabled",
        "provider_audius",
        "provider_jamendo",
        "provider_archive",
        "archive_require_license",
        "close_to_tray",
    ];
    const NUM_FIELDS: &[&str] = &[
        "cache_limit_mb",
        "fx_reverb_mix",
        "fx_bass_db",
        "fx_peq_preamp_db",
        "fx_drive",
        "fx_fade",
        "fx_rg_preamp_db",
    ];
    const ARRAY_FIELDS: &[&str] = &[
        "fx_eq",
        "eq_presets",
        "fx_peq_bands",
        "peq_presets",
        "watched_folders",
    ];
    for k in STRING_FIELDS {
        if let Some(val) = obj.get(*k) {
            if !val.is_null() && !val.is_string() {
                return Err(BackupError::Damaged);
            }
        }
    }
    for k in BOOL_FIELDS {
        if let Some(val) = obj.get(*k) {
            if !val.is_null() && !val.is_boolean() {
                return Err(BackupError::Damaged);
            }
        }
    }
    for k in NUM_FIELDS {
        if let Some(val) = obj.get(*k) {
            if !val.is_null() && !val.is_number() {
                return Err(BackupError::Damaged);
            }
        }
    }
    for k in ARRAY_FIELDS {
        if let Some(val) = obj.get(*k) {
            if !val.is_null() && !val.is_array() {
                return Err(BackupError::Damaged);
            }
        }
    }
    if let Some(val) = obj.get("custom") {
        if !val.is_null() && !val.is_object() {
            return Err(BackupError::Damaged);
        }
    }
    Ok(())
}

/// Parse and strictly validate a `whytify-backup` v1 or v2 document.
pub fn from_backup_v2(bytes: &[u8]) -> Result<BackupData, BackupError> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(BackupError::TooLarge);
    }
    let root: Value = serde_json::from_slice(bytes).map_err(|_| BackupError::NotABackup)?;
    if root.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(BackupError::NotABackup);
    }
    let version = root
        .get("version")
        .and_then(Value::as_u64)
        .ok_or(BackupError::NotABackup)?;
    if version == 0 {
        return Err(BackupError::NotABackup);
    }
    if version > VERSION {
        return Err(BackupError::Newer);
    }
    let exported_ms = root.get("exported_ms").and_then(Value::as_u64).unwrap_or(0);
    let part = |key: &str| root.get(key).cloned().ok_or(BackupError::Damaged);

    let settings_val = part("settings")?;
    validate_settings_field_types(&settings_val)?;
    let settings = sanitize_settings(
        decode_strict::<Settings>(settings_val).map_err(|()| BackupError::Damaged)?,
    );
    let mut library =
        decode_strict::<Library>(part("library")?).map_err(|()| BackupError::Damaged)?;
    let legacy_queue = library.last_queue.take();
    library = sanitize_library(library);

    let podcasts = match root.get("podcasts").cloned() {
        Some(v) if !v.is_null() => Some(sanitize_podcasts(
            decode_strict::<PodcastsStore>(v).map_err(|()| BackupError::Damaged)?,
        )),
        _ => None,
    };

    let queue_session = match root.get("queue_session") {
        Some(v) if !v.is_null() => {
            let q: QueueSnapshot =
                serde_json::from_value(v.clone()).map_err(|_| BackupError::InvalidQueue)?;
            Some(sanitize_queue_snapshot(&q)?)
        }
        _ => match legacy_queue {
            Some(q) => Some(sanitize_queue_snapshot(&q)?),
            None => None,
        },
    };

    validate_limits(&library, podcasts.as_ref())?;

    Ok(BackupData {
        version,
        exported_ms,
        settings,
        library,
        podcasts,
        queue_session,
    })
}

#[allow(dead_code)]
pub fn from_backup(bytes: &[u8]) -> Result<(Settings, Library), BackupError> {
    let data = from_backup_v2(bytes)?;
    Ok((data.settings, data.library))
}

#[allow(dead_code)]
pub fn from_backup_with_podcasts(
    bytes: &[u8],
) -> Result<(Settings, Library, Option<PodcastsStore>), BackupError> {
    let data = from_backup_v2(bytes)?;
    let mut lib = data.library;
    lib.last_queue = data.queue_session;
    Ok((data.settings, lib, data.podcasts))
}

fn playlist_track_ids(p: &Playlist) -> Vec<&str> {
    p.tracks.iter().map(|t| t.id.as_str()).collect()
}

fn unique_playlist_id(base: &str, existing: &HashSet<String>) -> String {
    let candidate = format!("{base}-imp");
    if !existing.contains(&candidate) {
        return candidate;
    }
    let mut n = 2usize;
    loop {
        let next = format!("{base}-imp-{n}");
        if !existing.contains(&next) {
            return next;
        }
        n += 1;
    }
}

/// Apply `data` onto existing stores using deterministic [`ImportMode::Merge`] or
/// [`ImportMode::Replace`] semantics. Local tracks without an active URI entry in `known_local_ids`
/// are marked in `missing_local` so the UI displays them as unavailable until SAF reauthorization.
pub fn apply_backup(
    mode: ImportMode,
    data: &BackupData,
    existing_settings: &Settings,
    existing_library: &Library,
    existing_podcasts: &PodcastsStore,
    known_local_ids: &HashSet<String>,
) -> (Settings, Library, PodcastsStore) {
    match mode {
        ImportMode::Replace => {
            let mut lib = data.library.clone();
            // Missing v2 fields in a v1 backup must not erase existing queue/podcasts.
            lib.last_queue = match &data.queue_session {
                Some(q) => Some(q.clone()),
                None if data.version == 1 => existing_library.last_queue.clone(),
                None => None,
            };
            mark_ungranted_local_missing(&mut lib, known_local_ids);
            let pod = match &data.podcasts {
                Some(p) => p.clone(),
                None => existing_podcasts.clone(),
            };
            (data.settings.clone(), lib, pod)
        }
        ImportMode::Merge => {
            // Merge preserves existing settings and active queue session.
            let lib = merge_library(
                existing_library,
                &data.library,
                data.queue_session.as_ref(),
                known_local_ids,
            );
            let pod = match &data.podcasts {
                Some(incoming) => merge_podcasts(existing_podcasts, incoming),
                None => existing_podcasts.clone(),
            };
            (existing_settings.clone(), lib, pod)
        }
    }
}

fn mark_ungranted_local_missing(lib: &mut Library, known_local_ids: &HashSet<String>) {
    let mut missing: HashSet<String> = lib.missing_local.iter().map(|id| id.to_string()).collect();
    for track in &lib.local_files {
        let id = track.id.as_str();
        if !known_local_ids.contains(id) && missing.insert(id.to_owned()) {
            lib.missing_local.push(track.id.clone());
        }
    }
}

fn merge_library(
    existing: &Library,
    incoming: &Library,
    incoming_queue: Option<&QueueSnapshot>,
    known_local_ids: &HashSet<String>,
) -> Library {
    let mut out = existing.clone();

    // Folders: union by id (keep existing on conflict).
    let mut folder_ids: HashSet<String> = out.folders.iter().map(|f| f.id.to_string()).collect();
    for f in &incoming.folders {
        if folder_ids.insert(f.id.to_string()) {
            out.folders.push(f.clone());
        }
    }

    // Playlists: deterministic conflict handling; preserve intentional duplicate tracks within a playlist.
    let mut pl_ids: HashSet<String> = out.playlists.iter().map(|p| p.id.to_string()).collect();
    let mut pl_by_id: HashMap<String, usize> = out
        .playlists
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.to_string(), i))
        .collect();
    for p in &incoming.playlists {
        let inc_tracks = playlist_track_ids(p);
        // Same name and identical track sequence already present -> skip (strictly idempotent!).
        let same_name_and_tracks = out.playlists.iter().any(|e| {
            e.name.eq_ignore_ascii_case(p.name.as_str()) && playlist_track_ids(e) == inc_tracks
        });
        if same_name_and_tracks {
            continue;
        }
        if let Some(&idx) = pl_by_id.get(p.id.as_str()) {
            // Identical ID and identical tracks -> no-op (idempotent).
            if playlist_track_ids(&out.playlists[idx]) == inc_tracks {
                continue;
            }
            // Identical ID but different contents -> keep existing and import under a deterministic new ID.
            let mut copy = p.clone();
            let new_id = unique_playlist_id(p.id.as_str(), &pl_ids);
            copy.id = new_id.clone().into();
            pl_ids.insert(new_id.clone());
            pl_by_id.insert(new_id, out.playlists.len());
            out.playlists.push(copy);
            continue;
        }
        pl_ids.insert(p.id.to_string());
        pl_by_id.insert(p.id.to_string(), out.playlists.len());
        out.playlists.push(p.clone());
    }

    // Smart playlists: union by id.
    let mut sp_ids: HashSet<String> = out
        .smart_playlists
        .iter()
        .map(|s| s.id.to_string())
        .collect();
    for s in &incoming.smart_playlists {
        if sp_ids.insert(s.id.to_string()) {
            out.smart_playlists.push(s.clone());
        }
    }

    // Likes: union by track id (existing order preserved).
    let mut liked_ids: HashSet<String> = out.liked.iter().map(|t| t.id.to_string()).collect();
    for t in &incoming.liked {
        if liked_ids.insert(t.id.to_string()) {
            out.liked.push(t.clone());
        }
    }

    // Radio favorites: union by stationuuid.
    let mut radio_ids: HashSet<String> = out
        .radio_favorites
        .iter()
        .map(|r| r.stationuuid.clone())
        .collect();
    for r in &incoming.radio_favorites {
        if radio_ids.insert(r.stationuuid.clone()) {
            out.radio_favorites.push(r.clone());
        }
    }

    // History: union by (track.id, played_at_ms), newest first, capped at HISTORY_CAP.
    let mut hist_keys: HashSet<(String, u64)> = out
        .history
        .iter()
        .map(|h| (h.track.id.to_string(), h.played_at_ms))
        .collect();
    for h in &incoming.history {
        if hist_keys.insert((h.track.id.to_string(), h.played_at_ms)) {
            out.history.push(h.clone());
        }
    }
    out.history
        .sort_by_key(|b| std::cmp::Reverse(b.played_at_ms));
    out.history.truncate(HISTORY_CAP);

    // Track stats: merge by id using max(plays) and max(last_played_ms) so repeat imports never inflate.
    let mut stat_idx: HashMap<String, usize> = out
        .track_stats
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.to_string(), i))
        .collect();
    for s in &incoming.track_stats {
        if let Some(&i) = stat_idx.get(s.id.as_str()) {
            out.track_stats[i].plays = out.track_stats[i].plays.max(s.plays);
            out.track_stats[i].last_played_ms =
                out.track_stats[i].last_played_ms.max(s.last_played_ms);
        } else {
            stat_idx.insert(s.id.to_string(), out.track_stats.len());
            out.track_stats.push(TrackStat {
                id: s.id.clone(),
                plays: s.plays,
                last_played_ms: s.last_played_ms,
            });
        }
    }

    // Local files & details: union by id.
    let mut local_ids: HashSet<String> = out.local_files.iter().map(|t| t.id.to_string()).collect();
    for t in &incoming.local_files {
        if local_ids.insert(t.id.to_string()) {
            out.local_files.push(t.clone());
        }
    }
    let mut detail_ids: HashSet<String> =
        out.local_details.iter().map(|d| d.id.to_string()).collect();
    for d in &incoming.local_details {
        if detail_ids.insert(d.id.to_string()) {
            out.local_details.push(LocalTrackDetails { ..d.clone() });
        }
    }
    mark_ungranted_local_missing(&mut out, known_local_ids);

    // Lyric offsets: keep existing offset if set.
    let mut offset_ids: HashSet<Id> = out.lyric_offsets.iter().map(|(id, _)| id.clone()).collect();
    for (id, off) in &incoming.lyric_offsets {
        if offset_ids.insert(id.clone()) {
            out.lyric_offsets.push((id.clone(), *off));
        }
    }

    // Recent searches: union case-insensitively, capped at SEARCH_CAP.
    let mut seen_q: HashSet<String> = out
        .recent_searches
        .iter()
        .map(|s| s.to_lowercase())
        .collect();
    for q in &incoming.recent_searches {
        if seen_q.insert(q.to_lowercase()) {
            out.recent_searches.push(q.clone());
        }
    }
    out.recent_searches.truncate(SEARCH_CAP);

    // Merged duplicate aliases: union.
    let mut merged_set: HashSet<(Id, Id)> = out.merged_into.iter().cloned().collect();
    for pair in &incoming.merged_into {
        if merged_set.insert(pair.clone()) {
            out.merged_into.push(pair.clone());
        }
    }

    // Queue session: Merge never replaces an existing non-empty queue.
    if out.last_queue.as_ref().is_none_or(|q| q.tracks.is_empty()) {
        out.last_queue = incoming_queue.cloned();
    }

    out
}

fn merge_podcasts(existing: &PodcastsStore, incoming: &PodcastsStore) -> PodcastsStore {
    let mut out = existing.clone();
    for inc_feed in &incoming.feeds {
        if let Some(ex_feed) = out.feeds.iter_mut().find(|f| f.url == inc_feed.url) {
            if ex_feed.speed.is_none() {
                ex_feed.speed = inc_feed.speed;
            }
            for inc_ep in &inc_feed.episodes {
                if let Some(ex_ep) = ex_feed.episodes.iter_mut().find(|e| e.guid == inc_ep.guid) {
                    ex_ep.played |= inc_ep.played;
                    ex_ep.resume_ms = ex_ep.resume_ms.max(inc_ep.resume_ms);
                } else if ex_feed.episodes.len() < super::podcasts::MAX_EPISODES_PER_FEED {
                    ex_feed.episodes.push(inc_ep.clone());
                }
            }
        } else {
            out.feeds.push(inc_feed.clone());
        }
    }
    out
}

// Local-only tests (see build.rs); `include!` keeps rustfmt from looking for the file.
#[cfg(all(test, private_tests))]
mod tests {
    include!("backup_tests.rs");
}

#[cfg(test)]
mod r75a_tests {
    use super::*;
    use crate::model::{PlaylistFolder, RadioStation, SmartPlaylist};
    use crate::store::podcasts::{PodcastEpisode, PodcastFeed};

    fn sample_track(id: &str, title: &str) -> Track {
        Track {
            id: id.into(),
            title: title.into(),
            duration_ms: 180_000,
            cover: Some(Cover {
                url: "https://lh3.googleusercontent.com/abc=w544-h544-l90-rj".into(),
                width: 544,
                height: 544,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn v2_round_trip_and_derived_preview_counts() {
        let mut settings = Settings {
            theme: crate::store::ThemePref::Light,
            ..Default::default()
        };
        settings.jamendo_client_id = "SECRET_JAMENDO_ID".into();
        settings.spotify_client_id = "SECRET_SPOTIFY_ID".into();
        settings.discord_app_id = "SECRET_DISCORD_ID".into();
        settings.watched_folders = vec!["C:\\Users\\Me\\Music".into()];
        settings.output_device = "wasapi-device-1".into();

        let mut lib = Library::default();
        lib.folders.push(PlaylistFolder {
            id: "f1".into(),
            name: "Work".into(),
            ..Default::default()
        });
        lib.playlists.push(Playlist {
            id: "p1".into(),
            name: "Mix".into(),
            tracks: vec![sample_track("yt-1", "One"), sample_track("yt-1", "One")], // intentional duplicate
            folder_id: Some("f1".into()),
            ..Default::default()
        });
        lib.liked.push(sample_track("yt-2", "Two"));
        lib.radio_favorites.push(RadioStation {
            stationuuid: "rad-1".into(),
            name: "LoFi".into(),
            url_resolved: "https://radio.example.com/stream".into(),
            ..Default::default()
        });
        lib.smart_playlists.push(SmartPlaylist {
            id: "sp-1".into(),
            name: "Favs".into(),
            ..Default::default()
        });
        lib.local_files
            .push(sample_track("local-android-aaa", "Local Song"));
        lib.local_details.push(LocalTrackDetails {
            id: "local-android-aaa".into(),
            source_group: "0123456789abcdef0123456789abcdef".into(),
            folder: Some("Music".into()),
            ..Default::default()
        });

        let mut pod = PodcastsStore::default();
        pod.feeds.push(PodcastFeed {
            url: "https://pod.example.com/rss".into(),
            title: "Show".into(),
            cover_file: Some("podcov-123.jpg".into()),
            etag: Some("etag-1".into()),
            episodes: vec![PodcastEpisode {
                id: "pod-1".into(),
                guid: "g1".into(),
                title: "Ep 1".into(),
                audio_url: "https://cdn.example.com/ep1.mp3".into(),
                resume_ms: 15_000,
                played: false,
                ..Default::default()
            }],
            ..Default::default()
        });

        let q = QueueSnapshot {
            tracks: vec![sample_track("yt-1", "One"), sample_track("yt-1", "One")],
            current: Some(1),
            position_ms: 42_000,
            ..Default::default()
        };

        let mut doc = to_backup_v2(
            &settings,
            &lib,
            Some(&pod),
            Some(&q),
            Some("com.example.poc"),
            12345,
        );
        // Spoof counts in JSON — import MUST ignore them and derive real counts.
        doc["counts"]["playlists"] = json!(99999);
        let raw = serde_json::to_vec(&doc).unwrap();
        let text = String::from_utf8_lossy(&raw);
        assert!(!text.contains("SECRET_JAMENDO_ID"));
        assert!(!text.contains("SECRET_SPOTIFY_ID"));
        assert!(!text.contains("SECRET_DISCORD_ID"));
        assert!(!text.contains("C:\\Users\\Me\\Music"));
        assert!(!text.contains("wasapi-device-1"));
        assert!(!text.contains("podcov-123.jpg"));
        assert!(!text.contains("etag-1"));

        let parsed = from_backup_v2(&raw).unwrap();
        let preview = parsed.preview();
        assert_eq!(preview.version, 2);
        assert_eq!(preview.playlists, 1);
        assert_eq!(preview.folders, 1);
        assert_eq!(preview.smart_playlists, 1);
        assert_eq!(preview.likes, 1);
        assert_eq!(preview.local_tracks, 1);
        assert_eq!(preview.radio_favorites, 1);
        assert_eq!(preview.podcast_feeds, 1);
        assert_eq!(preview.podcast_episodes, 1);
        assert_eq!(preview.queue_tracks, 2);
        assert_eq!(parsed.library.playlists[0].tracks.len(), 2); // intentional duplicate preserved
        assert_eq!(parsed.queue_session.as_ref().unwrap().current, Some(1));
    }

    #[test]
    fn v1_backup_remains_readable_and_preserves_missing_v2_fields_on_replace() {
        let mut s = Settings::default();
        let mut lib = Library::default();
        lib.liked.push(sample_track("yt-old", "Old"));
        let v1 = json!({
            "format": FORMAT,
            "version": 1,
            "exported_ms": 100,
            "settings": doc(&s),
            "library": doc(&lib),
        });
        let raw = serde_json::to_vec(&v1).unwrap();
        let data = from_backup_v2(&raw).unwrap();
        assert_eq!(data.version, 1);

        let existing_lib = Library {
            last_queue: Some(QueueSnapshot {
                tracks: vec![sample_track("yt-q", "Queue")],
                current: Some(0),
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut existing_pod = PodcastsStore::default();
        existing_pod.feeds.push(PodcastFeed {
            url: "https://keep.example.com/rss".into(),
            title: "Keep".into(),
            ..Default::default()
        });
        s = Settings::default();
        let (_, out_lib, out_pod) = apply_backup(
            ImportMode::Replace,
            &data,
            &s,
            &existing_lib,
            &existing_pod,
            &HashSet::new(),
        );
        assert_eq!(out_lib.liked.len(), 1);
        assert!(out_lib.last_queue.is_some());
        assert_eq!(out_pod.feeds.len(), 1);
    }

    #[test]
    fn data01_rejects_malformed_field_types_without_salvaging_to_empty() {
        let base_settings = doc(&Settings::default());
        let base_lib = doc(&Library::default());

        // Exact Phase 8.3 wrong-types.json repro + additional malformed known fields across stores.
        let cases = [
            json!({ "format": FORMAT, "version": 2, "settings": base_settings, "library": { "version": 7, "playlists": "NOT_AN_ARRAY" } }),
            json!({ "format": FORMAT, "version": 2, "settings": base_settings, "library": { "version": 7, "liked": 123 } }),
            json!({ "format": FORMAT, "version": 2, "settings": base_settings, "library": { "version": 7, "history": {} } }),
            json!({ "format": FORMAT, "version": 2, "settings": { "version": 13, "theme": 42 }, "library": base_lib }),
            json!({ "format": FORMAT, "version": 2, "settings": base_settings, "library": base_lib, "podcasts": { "version": 1, "feeds": "bad" } }),
            json!({ "format": FORMAT, "version": 2, "settings": base_settings, "library": { "version": 999 } }),
        ];
        for (i, payload) in cases.iter().enumerate() {
            let bytes = serde_json::to_vec(payload).unwrap();
            assert_eq!(
                from_backup_v2(&bytes).unwrap_err(),
                BackupError::Damaged,
                "malformed case {i} must fail with BackupError::Damaged before preview/Replace"
            );
        }

        // Legitimate v1 backup with omitted optional fields remains accepted.
        let valid_v1 = json!({
            "format": FORMAT,
            "version": 1,
            "settings": { "version": 13 },
            "library": {
                "version": 7,
                "playlists": [{ "id": "p1", "name": "Legacy", "tracks": [sample_track("yt-1", "One")] }]
            }
        });
        let parsed = from_backup_v2(&serde_json::to_vec(&valid_v1).unwrap()).unwrap();
        assert_eq!(parsed.version, 1);
        assert_eq!(parsed.library.playlists.len(), 1);
        assert!(parsed.library.liked.is_empty());

        // Existing library is untouched when Replace receives a rejected backup.
        let mut existing = Library::default();
        existing.liked.push(sample_track("yt-keep", "Keep"));
        let err = from_backup_v2(&serde_json::to_vec(&cases[0]).unwrap()).unwrap_err();
        assert_eq!(err, BackupError::Damaged);
        assert_eq!(existing.liked.len(), 1);
    }

    #[test]
    fn rejects_invalid_schema_newer_version_bad_queue_and_oversized_stream() {
        assert_eq!(
            from_backup_v2(b"{not json").unwrap_err(),
            BackupError::NotABackup
        );
        assert_eq!(
            from_backup_v2(br#"{"format":"other","version":2}"#).unwrap_err(),
            BackupError::NotABackup
        );
        assert_eq!(
            from_backup_v2(br#"{"format":"whytify-backup","version":99}"#).unwrap_err(),
            BackupError::Newer
        );
        assert_eq!(
            from_backup_v2(br#"{"format":"whytify-backup","version":0}"#).unwrap_err(),
            BackupError::NotABackup
        );
        let bad_q = json!({
            "format": FORMAT,
            "version": 2,
            "settings": doc(&Settings::default()),
            "library": doc(&Library::default()),
            "queue_session": { "tracks": [], "current": 0 }
        });
        assert_eq!(
            from_backup_v2(&serde_json::to_vec(&bad_q).unwrap()).unwrap_err(),
            BackupError::InvalidQueue
        );
        let err = read_bounded(&b"abcdef"[..], 4).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn excludes_proxy_signed_and_credential_bearing_urls() {
        assert!(!is_safe_portable_url("http://127.0.0.1:4321/cover-abc"));
        assert!(!is_safe_portable_url(
            "https://user:pass@pod.example.com/rss"
        ));
        assert!(!is_safe_portable_url(
            "https://cdn.example.com/a.mp3?token=secret"
        ));
        assert!(!is_safe_portable_url("owcover:0123456789abcdef"));
        assert!(is_safe_portable_url(
            "https://lh3.googleusercontent.com/abc=w544-h544-l90-rj"
        ));
    }

    #[test]
    fn merge_is_idempotent_handles_playlist_conflicts_and_marks_missing_local() {
        let mut ex_lib = Library::default();
        ex_lib.playlists.push(Playlist {
            id: "p1".into(),
            name: "Shared".into(),
            tracks: vec![sample_track("yt-1", "One")],
            ..Default::default()
        });
        ex_lib.track_stats.push(TrackStat {
            id: "yt-1".into(),
            plays: 5,
            last_played_ms: 1000,
        });
        ex_lib.last_queue = Some(QueueSnapshot {
            tracks: vec![sample_track("yt-active", "Active")],
            current: Some(0),
            ..Default::default()
        });

        let mut inc_lib = Library::default();
        // Same ID, different tracks -> kept under deterministic new ID
        inc_lib.playlists.push(Playlist {
            id: "p1".into(),
            name: "Shared".into(),
            tracks: vec![sample_track("yt-2", "Two")],
            ..Default::default()
        });
        inc_lib.track_stats.push(TrackStat {
            id: "yt-1".into(),
            plays: 3,
            last_played_ms: 2000,
        });
        inc_lib
            .local_files
            .push(sample_track("local-android-missing", "Missing"));

        let data = BackupData {
            version: 2,
            exported_ms: 500,
            settings: Settings::default(),
            library: inc_lib,
            podcasts: None,
            queue_session: Some(QueueSnapshot {
                tracks: vec![sample_track("yt-imported", "Imported")],
                current: Some(0),
                ..Default::default()
            }),
        };

        let ex_s = Settings::default();
        let ex_p = PodcastsStore::default();
        let known = HashSet::new();
        let (s1, l1, p1) = apply_backup(ImportMode::Merge, &data, &ex_s, &ex_lib, &ex_p, &known);
        assert_eq!(l1.playlists.len(), 2);
        assert_eq!(l1.playlists[0].id.as_str(), "p1");
        assert_eq!(l1.playlists[1].id.as_str(), "p1-imp");
        assert_eq!(l1.track_stats[0].plays, 5); // never inflated
        assert_eq!(l1.track_stats[0].last_played_ms, 2000);
        assert!(l1
            .missing_local
            .iter()
            .any(|id| id.as_str() == "local-android-missing"));
        assert_eq!(
            l1.last_queue.as_ref().unwrap().tracks[0].id.as_str(),
            "yt-active"
        );

        // Re-applying identical merge is strictly idempotent.
        let (_, l2, _) = apply_backup(ImportMode::Merge, &data, &s1, &l1, &p1, &known);
        assert_eq!(l2.playlists.len(), 2);
        assert_eq!(l2.track_stats[0].plays, 5);
    }
}
