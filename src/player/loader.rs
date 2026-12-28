//! Getting the current queue entry into the engine: asking the backend for a stream address, the
//! one retry, skipping a song that cannot be played, prefetching the next one and stopping.

use dioxus::core::spawn_forever;
use dioxus::prelude::*;

use super::controller::{advance, set_status, with_core, Status, DURATION, POSITION, QUEUE};
use super::policy::{self, Failure};
use super::queue::Repeat;
use super::{controller::current_track, engine};
use crate::backend::{api, Coded};
use crate::i18n::{t, t_args};
use crate::model::Track;
use crate::store;
use crate::ui::{toast, toast_error};

pub static UNAVAILABLE_RADIO: GlobalSignal<std::collections::HashSet<String>> =
    Signal::global(std::collections::HashSet::new);

static RADIO_FAILS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, u8>>> =
    std::sync::OnceLock::new();

pub fn is_local_or_offline_radio_error(detail: &str) -> bool {
    let lower = detail.to_ascii_lowercase();
    lower.contains("network")
        || lower.contains("connection")
        || lower.contains("offline")
        || lower.contains("dns")
        || lower.contains("proxy")
        || lower.contains("not ready")
}

/// Record a radio failure and return `true` if the station should be marked unavailable
/// (never on local/offline errors; only after >= 2 repeated upstream failures).
pub fn record_radio_failure(track_id: &str, detail: &str) -> bool {
    if is_local_or_offline_radio_error(detail) {
        return false;
    }
    let map = RADIO_FAILS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    let count = guard.entry(track_id.to_owned()).or_insert(0);
    *count = count.saturating_add(1);
    *count >= 2
}

pub fn clear_radio_failure(track_id: &str) {
    if let Some(map) = RADIO_FAILS.get() {
        map.lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(track_id);
    }
}

/// Load the current queue entry into the engine and (optionally) start it.
pub(super) fn start_current(start_secs: f64, autoplay: bool) {
    let Some(track) = current_track() else {
        stop_engine();
        return;
    };
    let generation = with_core(|c| {
        c.generation += 1;
        c.loaded = false;
        c.retried = false;
        c.play_tracker.reset();
        c.scrobble_tracker
            .reset(crate::backend::scrobble::now_secs());
        c.resume_secs = 0.0;
        c.ended = false;
        c.generation
    });
    let mut effective_start = start_secs;
    if crate::backend::provider::is_podcast_id(&track.id) {
        api::podcast_clear_no_range(&track.id);
        let pod = store::podcasts().get();
        if effective_start <= 0.0 {
            if let Some((_, ep)) = pod.find_episode(&track.id) {
                if !ep.played && ep.resume_ms > 0 {
                    effective_start = ep.resume_ms as f64 / 1000.0;
                }
            }
        }
        if let Some(sp) = pod.feed_speed_for_episode(&track.id) {
            if (f64::from(sp) - 1.0).abs() > 0.01 {
                super::effects::apply_transient_speed(f64::from(sp));
            } else {
                super::effects::restore_transient_preset();
            }
        } else {
            super::effects::restore_transient_preset();
        }
    } else {
        super::effects::restore_transient_preset();
    }
    *POSITION.write() = effective_start;
    *DURATION.write() = track.duration_ms as f64 / 1000.0;
    set_status(Status::Loading);
    spawn_forever(load_task(
        generation,
        track,
        effective_start,
        autoplay,
        false,
    ));
}

#[cfg(target_os = "android")]
static ANDROID_URIS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<String, String>>,
> = std::sync::OnceLock::new();

#[cfg(target_os = "android")]
fn android_uris_path() -> std::path::PathBuf {
    crate::backend::api::data_dir().join("android-uris.json")
}

#[cfg(target_os = "android")]
fn android_uri_map() -> &'static std::sync::Mutex<std::collections::HashMap<String, String>> {
    ANDROID_URIS.get_or_init(|| {
        let map = std::fs::read_to_string(android_uris_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        std::sync::Mutex::new(map)
    })
}

#[cfg(target_os = "android")]
pub fn register_android_uri(track_id: &str, uri: &str) {
    register_android_uris(&[(track_id.to_owned(), uri.to_owned())]);
}

#[cfg(target_os = "android")]
pub fn register_android_uris(entries: &[(String, String)]) {
    let _ = try_register_android_uris(entries);
}

/// Merge validated Android SAF `track_id -> content://` URI mappings and persist atomically to
/// `dir/android-uris.json` before mutating `map` so failures never leave memory ahead of disk (D07).
#[cfg(any(target_os = "android", test))]
pub(crate) fn merge_and_persist_uri_map(
    dir: &std::path::Path,
    map: &std::sync::Mutex<std::collections::HashMap<String, String>>,
    entries: &[(String, String)],
) -> Result<(), String> {
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    let mut next = guard.clone();
    for (track_id, uri) in entries {
        if (track_id.starts_with("local-android-") || track_id.starts_with("android-uri-"))
            && uri.starts_with("content://")
            && uri.len() <= 16_384
            && !uri.bytes().any(|b| b.is_ascii_control())
        {
            next.insert(track_id.clone(), uri.clone());
        }
    }
    let bytes = serde_json::to_vec(&next).map_err(|e| e.to_string())?;
    crate::store::persist::write_atomic(dir, "android-uris.json", &bytes)
        .map_err(|e| e.to_string())?;
    *guard = next;
    Ok(())
}

/// Durably persist verified Android SAF `track_id -> content://` URI mappings using atomic
/// temp+fsync+rename before updating the in-memory lookup map (D07).
#[cfg(target_os = "android")]
pub fn try_register_android_uris(entries: &[(String, String)]) -> Result<(), String> {
    merge_and_persist_uri_map(&crate::backend::api::data_dir(), android_uri_map(), entries)
}

#[cfg(target_os = "android")]
pub(super) fn resolve_android_uri(track_id: &str) -> Option<String> {
    if let Some(raw) = track_id.strip_prefix("android-raw-") {
        return Some(format!(
            "android.resource://com.suyashyadav21.whytify.poc/raw/{raw}"
        ));
    }
    android_uri_map()
        .lock()
        .ok()
        .and_then(|g| crate::backend::android_local::resolve_content_uri(&g, track_id))
}

#[cfg(target_os = "android")]
pub fn known_android_uri_ids() -> std::collections::HashSet<String> {
    android_uri_map()
        .lock()
        .ok()
        .map(|g| g.keys().cloned().collect())
        .unwrap_or_default()
}

async fn load_task(generation: u64, track: Track, start: f64, autoplay: bool, fresh: bool) {
    #[cfg(debug_assertions)]
    let started_at = std::time::Instant::now();
    #[cfg(target_os = "android")]
    if let Some(uri) = resolve_android_uri(track.id.as_str()) {
        with_core(|c| c.loaded = true);
        super::effects::set_track_loudness(super::effects::TrackLoudness::default());
        engine::load(generation, &uri, start, autoplay);
        if !autoplay {
            set_status(Status::Paused);
        }
        return;
    }
    if track.is_local() && store::library().get().is_missing_local(track.id.as_str()) {
        with_core(|c| c.retried = true);
        on_failure(generation, &track, start, t("watched.missing_play_error"));
        return;
    }
    if let Some((ident, file)) = &track.ia_source {
        crate::backend::providers::archive::register_source(&track.id, ident, file);
    }
    let quality = store::settings().get().quality();
    // The retry must not get the address that just failed from the backend's memory.
    let result = if fresh {
        match api::stream_fresh(&track.id, quality).await {
            Err(e)
                if !track.is_local() && !crate::backend::provider::is_non_music_id(&track.id) =>
            {
                api::stream_fallback(&track, quality).await.map_err(|_| e)
            }
            other => other,
        }
    } else {
        api::stream(&track.id, quality).await
    };
    if with_core(|c| c.generation) != generation {
        return;
    }
    match result {
        Ok(stream) => {
            with_core(|c| c.loaded = true);
            if crate::backend::provider::is_radio_id(&track.id) {
                clear_radio_failure(track.id.as_str());
                UNAVAILABLE_RADIO.write().remove(track.id.as_str());
                #[cfg(debug_assertions)]
                eprintln!(
                    "[radio] time-to-stream-url for {}: {} ms",
                    track.id,
                    started_at.elapsed().as_millis()
                );
            }
            if let Some(via) = stream.via.as_deref() {
                if with_core(|c| take_fallback_toast(c, generation)) {
                    toast(t_args("player.playing_via", &[("source", via)]));
                }
            }
            let loudness = if crate::backend::provider::is_non_music_id(&track.id) {
                super::effects::TrackLoudness::default()
            } else if track.is_local() {
                api::local_loudness(&track.id, true)
                    .await
                    .unwrap_or_default()
            } else {
                stream
                    .loudness_lufs
                    .map(|l| super::effects::TrackLoudness::from_lufs(l, None))
                    .unwrap_or_default()
            };
            super::effects::set_track_loudness(loudness);
            engine::load(generation, &stream.url, start, autoplay);
            if autoplay {
                let cfg = (*store::settings().get()).clone();
                if cfg.radio_click_counting {
                    if let Some(uuid) = track.id.strip_prefix("radio-") {
                        api::radio_record_click(uuid.to_owned());
                    }
                }
                api::notify_scrobble_now_playing(&track, cfg);
            }
            if !autoplay {
                set_status(Status::Paused);
            }
            prefetch_next();
        }
        Err(e) => {
            if track.is_local() {
                with_core(|c| c.retried = true);
            }
            on_failure(generation, &track, start, e.user_message());
        }
    }
}

pub(super) fn take_fallback_toast(core: &mut super::controller::Core, generation: u64) -> bool {
    let first = core.fallback_toasted_gen != generation;
    core.fallback_toasted_gen = generation;
    first
}

pub(super) fn on_failure(generation: u64, track: &Track, start: f64, detail: String) {
    if with_core(|c| c.generation) != generation {
        return;
    }
    let (retried, streak) = with_core(|c| (c.retried, c.fail_streak));
    let step = policy::failure_step(retried, streak);
    if step == Failure::Retry {
        with_core(|c| c.retried = true);
        spawn_forever(load_task(generation, track.clone(), start, true, true));
        return;
    }
    with_core(|c| c.fail_streak += 1);
    let skipping = step == Failure::Skip && {
        let queue = QUEUE.peek();
        !queue.upcoming().is_empty() || (queue.repeat() == Repeat::All && queue.len() > 1)
    };
    let mut msg = format!("\"{}\": {detail}", track.title);
    if skipping {
        msg = format!("{msg} {}", t("player.skipping"));
    }
    toast_error(msg);
    // The source that just failed is dead: a "restart" of this song (repeat-one) must reload it.
    mark_source_dead();
    if crate::backend::provider::is_radio_id(&track.id)
        && record_radio_failure(track.id.as_str(), &detail)
    {
        UNAVAILABLE_RADIO.write().insert(track.id.to_string());
    }
    if skipping {
        // Not `auto`: repeat-one would reload the same dead song.
        advance(false);
    } else {
        set_status(Status::Paused);
    }
}

/// The engine no longer holds a usable source for the current song.
pub(super) fn mark_source_dead() {
    with_core(|c| c.loaded = false);
}

/// Upcoming songs whose stream address is looked up ahead of time.
pub(super) const PREFETCH_AHEAD: usize = 2;
/// Home candidates (the "continue" song, the first cards) that are looked up ahead of time.
pub const PREFETCH_HOME: usize = 3;

/// Online ids of the first `limit` tracks that are not local files.
pub(super) fn online_ids<'a>(tracks: impl Iterator<Item = &'a Track>, limit: usize) -> Vec<String> {
    tracks
        .filter(|t| !t.is_local())
        .take(limit)
        .map(|t| t.id.to_string())
        .collect()
}

pub(super) fn prefetch_next() {
    let queue = QUEUE.peek();
    if queue.repeat() == Repeat::One {
        return;
    }
    let near_end = queue.upcoming().len() <= 1;
    let ids = online_ids(queue.upcoming().iter().map(|e| &e.track), PREFETCH_AHEAD);
    let local_next: Vec<String> = queue
        .upcoming()
        .iter()
        .filter(|e| e.track.is_local())
        .take(PREFETCH_AHEAD)
        .map(|e| e.track.id.to_string())
        .collect();
    drop(queue);
    if !ids.is_empty() {
        api::prefetch(&ids, store::settings().get().quality());
    }
    for id in local_next {
        api::prefetch_local_loudness(&id);
    }
    if near_end {
        super::radio::prefetch_radio();
    }
}

/// Bounded deduplication cache for speculative `prefetch_tracks` requests (B2).
const MAX_PREFETCH_SEEN: usize = 128;
const PREFETCH_TTL: std::time::Duration = std::time::Duration::from_secs(120);
static PREFETCH_SEEN: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<(String, String), std::time::Instant>>,
> = std::sync::OnceLock::new();

fn select_prefetch_ids(
    cache: &mut std::collections::HashMap<(String, String), std::time::Instant>,
    ids: Vec<String>,
    quality: &str,
    now: std::time::Instant,
    ttl: std::time::Duration,
    cap: usize,
) -> Vec<String> {
    cache.retain(|_, at| now.saturating_duration_since(*at) < ttl);
    let mut fresh = Vec::new();
    for id in ids {
        let key = (quality.to_owned(), id.clone());
        if cache.contains_key(&key) {
            continue;
        }
        while cache.len() >= cap.max(1) {
            let oldest = cache
                .iter()
                .min_by_key(|(_, at)| *at)
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => {
                    cache.remove(&k);
                }
                None => break,
            }
        }
        cache.insert(key, now);
        fresh.push(id);
    }
    fresh
}

/// Look up stream addresses for songs the user is likely to play next (Home "continue" and the
/// first cards). Only the address is fetched, never audio; at most [`PREFETCH_HOME`] songs.
/// Deduplicated across Home remounts within [`PREFETCH_TTL`] (B2).
pub fn prefetch_tracks(tracks: &[Track]) {
    let ids = online_ids(tracks.iter(), PREFETCH_HOME);
    if ids.is_empty() {
        return;
    }
    let quality = store::settings().get().quality();
    let quality_key = format!("{quality:?}");
    let fresh = {
        let lock =
            PREFETCH_SEEN.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
        let mut cache = lock.lock().unwrap_or_else(|e| e.into_inner());
        select_prefetch_ids(
            &mut cache,
            ids,
            &quality_key,
            std::time::Instant::now(),
            PREFETCH_TTL,
            MAX_PREFETCH_SEEN,
        )
    };
    if !fresh.is_empty() {
        api::prefetch(&fresh, quality);
    }
}

pub(super) fn stop_engine() {
    with_core(|c| {
        c.generation += 1;
        c.loaded = false;
        c.resume_secs = 0.0;
    });
    engine::stop();
    *POSITION.write() = 0.0;
    *DURATION.write() = 0.0;
    set_status(Status::Idle);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str) -> Track {
        Track {
            id: id.into(),
            title: id.into(),
            ..Track::default()
        }
    }

    #[test]
    fn online_ids_skip_local_files_and_respect_the_limit() {
        let tracks = [
            track("local-1"),
            track("aaaaaaaaaaa"),
            track("bbbbbbbbbbb"),
            track("ccccccccccc"),
        ];
        assert_eq!(
            online_ids(tracks.iter(), 2),
            vec!["aaaaaaaaaaa".to_owned(), "bbbbbbbbbbb".to_owned()]
        );
        assert!(online_ids(tracks[..1].iter(), 3).is_empty());
    }

    #[test]
    fn b2_prefetch_deduplicates_respects_quality_ttl_and_capacity() {
        let mut cache = std::collections::HashMap::new();
        let t0 = std::time::Instant::now();
        let ttl = std::time::Duration::from_secs(60);

        let first =
            select_prefetch_ids(&mut cache, vec!["a".into(), "b".into()], "high", t0, ttl, 2);
        assert_eq!(first, vec!["a", "b"]);
        // Immediate remount skips identical requests.
        let dup = select_prefetch_ids(
            &mut cache,
            vec!["a".into(), "b".into()],
            "high",
            t0 + std::time::Duration::from_secs(1),
            ttl,
            2,
        );
        assert!(dup.is_empty());
        // Quality change is not suppressed (and evicts oldest to stay bounded at cap=2).
        let qual = select_prefetch_ids(
            &mut cache,
            vec!["a".into()],
            "economy",
            t0 + std::time::Duration::from_secs(2),
            ttl,
            2,
        );
        assert_eq!(qual, vec!["a"]);
        assert_eq!(cache.len(), 2);
        // After TTL expires, retry is allowed.
        let after_ttl = select_prefetch_ids(
            &mut cache,
            vec!["a".into()],
            "high",
            t0 + std::time::Duration::from_secs(65),
            ttl,
            2,
        );
        assert_eq!(after_ttl, vec!["a"]);
    }

    #[test]
    fn a_failed_source_is_marked_not_loaded() {
        with_core(|c| c.loaded = true);
        mark_source_dead();
        assert!(!with_core(|c| c.loaded));
    }

    #[test]
    fn fallback_toast_fires_once_per_generation() {
        let mut core = super::super::controller::Core::default();
        assert!(take_fallback_toast(&mut core, 1));
        assert!(!take_fallback_toast(&mut core, 1));
        assert!(take_fallback_toast(&mut core, 2));
        assert!(!take_fallback_toast(&mut core, 2));
    }

    #[test]
    fn radio_unavailable_ignores_offline_and_requires_repeated_failures() {
        let id = "radio-99999999-1111-2222-3333-444444444444";
        clear_radio_failure(id);
        // Offline / local errors never mark a station unavailable.
        assert!(!record_radio_failure(
            id,
            "Network error: check your connection."
        ));
        assert!(!record_radio_failure(id, "proxy timeout"));
        // Single upstream error does not mark unavailable yet.
        assert!(!record_radio_failure(
            id,
            "The server sent an unexpected answer."
        ));
        // Repeated upstream failure marks unavailable.
        assert!(record_radio_failure(
            id,
            "The server sent an unexpected answer."
        ));
        // Successful play clears failure count.
        clear_radio_failure(id);
        assert!(!record_radio_failure(
            id,
            "The server sent an unexpected answer."
        ));
    }

    #[test]
    fn d07_uri_map_persists_atomically_rejects_bad_uris_and_rolls_back_on_error() {
        use std::collections::HashMap;
        use std::sync::{Arc, Mutex};

        let dir = std::env::temp_dir().join(format!("ow-d07-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let map = Arc::new(Mutex::new(HashMap::new()));

        // Valid entry persists; invalid/control/non-content entries are rejected cleanly.
        merge_and_persist_uri_map(
            &dir,
            &map,
            &[
                (
                    "local-android-1".to_owned(),
                    "content://com.android.externalstorage.documents/tree/1".to_owned(),
                ),
                ("bad-id".to_owned(), "content://x".to_owned()),
                (
                    "local-android-2".to_owned(),
                    "file:///sdcard/evil.mp3".to_owned(),
                ),
                (
                    "local-android-3".to_owned(),
                    "content://ok\nctrl".to_owned(),
                ),
            ],
        )
        .expect("persist valid");
        let persisted: HashMap<String, String> =
            serde_json::from_slice(&std::fs::read(dir.join("android-uris.json")).unwrap()).unwrap();
        assert_eq!(persisted.len(), 1);
        assert!(persisted.contains_key("local-android-1"));

        // Concurrent registrations never drop unrelated entries.
        let mut handles = Vec::new();
        for i in 0..8 {
            let m = Arc::clone(&map);
            let d = dir.clone();
            handles.push(std::thread::spawn(move || {
                merge_and_persist_uri_map(
                    &d,
                    &m,
                    &[(
                        format!("android-uri-{i}"),
                        format!("content://provider/doc/{i}"),
                    )],
                )
                .unwrap();
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(map.lock().unwrap().len(), 9);

        // Simulated disk write failure leaves the in-memory map unchanged.
        std::fs::remove_file(dir.join("android-uris.json")).unwrap();
        std::fs::create_dir_all(dir.join("android-uris.json")).unwrap();
        let res = merge_and_persist_uri_map(
            &dir,
            &map,
            &[(
                "local-android-fail".to_owned(),
                "content://provider/fail".to_owned(),
            )],
        );
        assert!(res.is_err());
        assert!(!map.lock().unwrap().contains_key("local-android-fail"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
