//! Generalized provider fallback when a track's primary stream fails.
//!
//! - Never runs for local files or tracks with an offline download.
//! - SoundCloud gets the first slot (unless already `sc-`), followed by enabled providers.
//! - Capped at 2 providers total, searched concurrently under a single 4-second deadline.
//! - Matches are scored with separate title/artist thresholds, a 5s duration tolerance (or
//!   stricter 0.85 threshold when duration is unknown), and a variant-marker guard.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use futures_util::future::join_all;

use super::api::enabled_search_providers;
use super::error::MediaError;
use super::media::Media;
use super::provider::{route_id, ProviderId, ProviderRegistry};
use crate::model::Track;
use crate::store::Settings;

pub const MAX_FALLBACK_PROVIDERS: usize = 2;
pub const SEARCH_DEADLINE: Duration = Duration::from_secs(4);
pub const FAILURE_CACHE_TTL: Duration = Duration::from_secs(60);
pub const FAILURE_CACHE_CAP: usize = 256;
const DURATION_TOLERANCE_MS: u64 = 5_000;
const MIN_TITLE_SIM: f64 = 0.60;
const MIN_ARTIST_SIM: f64 = 0.50;
const STRICT_UNKNOWN_DUR_SIM: f64 = 0.85;

const VARIANT_MARKERS: [&str; 11] = [
    "remix",
    "live",
    "cover",
    "karaoke",
    "instrumental",
    "slowed",
    "sped up",
    "nightcore",
    "reverb",
    "remaster",
    "remastered",
];

#[derive(Default)]
pub struct FallbackCache {
    entries: Mutex<HashMap<String, Instant>>,
}

impl FallbackCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_failed(&self, key: &str, now: Instant) -> bool {
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, exp| *exp > now);
        map.contains_key(key)
    }

    pub fn record_failure(&self, key: String, now: Instant) {
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, exp| *exp > now);
        if map.len() >= FAILURE_CACHE_CAP && !map.contains_key(&key) {
            if let Some(oldest) = map
                .iter()
                .min_by_key(|(_, exp)| *exp)
                .map(|(k, _)| k.clone())
            {
                map.remove(&oldest);
            }
        }
        map.insert(key, now + FAILURE_CACHE_TTL);
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

/// Ordered fallback providers for `track` (SoundCloud first on desktop unless already `sc-`,
/// capped at 2). On Android, SoundCloud is deferred because `yt-dlp` is unavailable.
pub fn fallback_providers(track: &Track, settings: &Settings) -> Vec<(ProviderId, &'static str)> {
    fallback_providers_for(track, settings, !cfg!(target_os = "android"))
}

pub(crate) fn fallback_providers_for(
    track: &Track,
    settings: &Settings,
    allow_soundcloud: bool,
) -> Vec<(ProviderId, &'static str)> {
    let origin = route_id(&track.id);
    if origin == Some(ProviderId::Local) {
        return Vec::new();
    }
    let mut out = Vec::new();
    if allow_soundcloud && origin != Some(ProviderId::SoundCloud) {
        out.push((
            ProviderId::SoundCloud,
            ProviderId::SoundCloud.display_name(),
        ));
    }
    for (pid, label) in enabled_search_providers(settings) {
        if out.len() >= MAX_FALLBACK_PROVIDERS {
            break;
        }
        if Some(pid) != origin && !out.iter().any(|(id, _)| *id == pid) {
            out.push((pid, label));
        }
    }
    out.truncate(MAX_FALLBACK_PROVIDERS);
    out
}

pub(crate) fn normalize_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_owned()
}

fn has_marker(normalized_title: &str, marker: &str) -> bool {
    let padded = format!(" {normalized_title} ");
    padded.contains(&format!(" {marker} "))
}

/// Reject candidates that introduce variant markers (remix, live, cover, etc.) absent from original.
pub(crate) fn markers_compatible(orig_title: &str, cand_title: &str) -> bool {
    let orig = normalize_text(orig_title);
    let cand = normalize_text(cand_title);
    VARIANT_MARKERS
        .iter()
        .all(|m| !has_marker(&cand, m) || has_marker(&orig, m))
}

fn token_similarity(a: &str, b: &str) -> f64 {
    let na = normalize_text(a);
    let nb = normalize_text(b);
    if na.is_empty() || nb.is_empty() {
        return 0.0;
    }
    if na == nb {
        return 1.0;
    }
    let ta: HashSet<&str> = na.split_whitespace().collect();
    let tb: HashSet<&str> = nb.split_whitespace().collect();
    let inter = ta.intersection(&tb).count() as f64;
    let union = ta.union(&tb).count() as f64;
    if union == 0.0 {
        0.0
    } else {
        inter / union
    }
}

/// Score a fallback candidate against `target`; returns `None` if any threshold fails.
pub fn score_candidate(target: &Track, candidate: &Track) -> Option<f64> {
    if !markers_compatible(&target.title, &candidate.title) {
        return None;
    }
    let unknown_duration = target.duration_ms == 0 || candidate.duration_ms == 0;
    if !unknown_duration
        && target.duration_ms.abs_diff(candidate.duration_ms) > DURATION_TOLERANCE_MS
    {
        return None;
    }

    let title_sim = token_similarity(&target.title, &candidate.title);
    let target_artist = target.artists_label();
    let cand_artist = candidate.artists_label();
    let has_artist = !normalize_text(&target_artist).is_empty();
    let artist_sim = if has_artist {
        token_similarity(&target_artist, &cand_artist)
    } else {
        1.0
    };

    let (min_title, min_artist) = if unknown_duration {
        (STRICT_UNKNOWN_DUR_SIM, STRICT_UNKNOWN_DUR_SIM)
    } else {
        (MIN_TITLE_SIM, MIN_ARTIST_SIM)
    };

    if title_sim < min_title || (has_artist && artist_sim < min_artist) {
        return None;
    }
    Some(title_sim * 0.65 + artist_sim * 0.35)
}

pub struct FallbackMatch {
    pub track: Track,
    #[cfg_attr(not(test), allow(dead_code))]
    pub provider: ProviderId,
    pub label: &'static str,
    pub score: f64,
}

/// Search `providers` concurrently under `SEARCH_DEADLINE` and return scored matches best-first.
#[cfg(test)]
pub async fn find_matches(
    registry: &ProviderRegistry,
    providers: &[(ProviderId, &'static str)],
    target: &Track,
) -> Vec<FallbackMatch> {
    find_matches_with_health(registry, providers, target, None).await
}

pub async fn find_matches_with_health(
    registry: &ProviderRegistry,
    providers: &[(ProviderId, &'static str)],
    target: &Track,
    health: Option<&super::health::ProviderHealth>,
) -> Vec<FallbackMatch> {
    if providers.is_empty() || target.title.trim().is_empty() {
        return Vec::new();
    }
    let query = {
        let artist = target.artists_label();
        if artist.trim().is_empty() {
            target.title.to_string()
        } else {
            format!("{artist} {}", target.title)
        }
    };
    let search_all = join_all(providers.iter().enumerate().map(|(order, &(pid, label))| {
        let q = query.clone();
        async move {
            let p = registry.get(pid)?;
            match p.search(&q).await {
                Ok(tracks) => {
                    if let Some(h) = health {
                        h.record_success(pid);
                    }
                    Some((order, pid, label, tracks))
                }
                Err(e) => {
                    if let Some(h) = health {
                        h.record_error(pid, e.to_string());
                    }
                    None
                }
            }
        }
    }));
    let Ok(results) = tokio::time::timeout(SEARCH_DEADLINE, search_all).await else {
        return Vec::new();
    };

    let mut matches = Vec::new();
    for (order, pid, label, tracks) in results.into_iter().flatten() {
        if let Some((best_track, best_score)) = tracks
            .into_iter()
            .filter_map(|c| {
                let s = score_candidate(target, &c)?;
                Some((c, s))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
        {
            matches.push((
                order,
                FallbackMatch {
                    track: best_track,
                    provider: pid,
                    label,
                    score: best_score,
                },
            ));
        }
    }
    matches.sort_by(|a, b| b.1.score.total_cmp(&a.1.score).then_with(|| a.0.cmp(&b.0)));
    matches.into_iter().map(|(_, m)| m).collect()
}

/// Returns `true` if `track` is eligible for fallback (non-local and not downloaded offline).
pub async fn is_eligible(media: &Media, track: &Track) -> bool {
    if track.is_local() || route_id(&track.id) == Some(ProviderId::Local) {
        return false;
    }
    media.downloaded_file(&track.id).await.is_none()
}

/// Resolve a fallback stream for `track` without modifying `track.id`.
pub async fn resolve_fallback(
    media: &Media,
    registry: &ProviderRegistry,
    cache: &FallbackCache,
    health: &super::health::ProviderHealth,
    settings: &Settings,
    track: &Track,
    quality: &str,
) -> Result<(super::media::Resolved, &'static str), MediaError> {
    if !is_eligible(media, track).await {
        return Err(MediaError::Unavailable);
    }
    let cache_key = format!("{quality}/{}", track.id);
    let now = Instant::now();
    if cache.is_failed(&cache_key, now) {
        return Err(MediaError::Unavailable);
    }
    let providers = fallback_providers(track, settings);
    let matches = find_matches_with_health(registry, &providers, track, Some(health)).await;
    for m in matches {
        if let Ok(resolved) = media.resolve(&m.track.id, quality).await {
            return Ok((resolved, m.label));
        }
    }
    cache.record_failure(cache_key, Instant::now());
    Err(MediaError::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::error::ApiResult;
    use crate::backend::provider::{
        BoxFuture, MusicProvider, ProviderCapabilities, ProviderStream,
    };
    use crate::model::ArtistRef;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn mk_track(id: &str, title: &str, artist: &str, duration_ms: u64) -> Track {
        Track {
            id: id.into(),
            title: title.into(),
            artists: if artist.is_empty() {
                vec![]
            } else {
                vec![ArtistRef {
                    id: "".into(),
                    name: artist.into(),
                }]
            },
            duration_ms,
            ..Default::default()
        }
    }

    struct FakeProvider {
        id: ProviderId,
        results: Vec<Track>,
        calls: Arc<AtomicUsize>,
    }

    impl MusicProvider for FakeProvider {
        fn id(&self) -> ProviderId {
            self.id
        }
        fn name(&self) -> &'static str {
            self.id.display_name()
        }
        fn capabilities(&self) -> ProviderCapabilities {
            ProviderCapabilities {
                search: true,
                stream: true,
                ..Default::default()
            }
        }
        fn search<'a>(&'a self, _term: &'a str) -> BoxFuture<'a, ApiResult<Vec<Track>>> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(self.results.clone())
            })
        }
        fn resolve_stream<'a>(
            &'a self,
            _id: &'a str,
            _quality: &'a str,
        ) -> BoxFuture<'a, Result<ProviderStream, MediaError>> {
            Box::pin(async { Err(MediaError::Unavailable) })
        }
    }

    #[test]
    fn fallback_order_puts_soundcloud_first_and_caps_at_two() {
        let s = Settings {
            provider_audius: true,
            provider_jamendo: true,
            jamendo_client_id: "cid".into(),
            provider_archive: true,
            ..Default::default()
        };
        let yt = mk_track("dQw4w9WgXcQ", "Song", "Artist", 200_000);
        let list = fallback_providers(&yt, &s);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].0, ProviderId::SoundCloud);
        assert_eq!(list[1].0, ProviderId::Audius);

        let sc = mk_track("sc-123", "Song", "Artist", 200_000);
        let list_sc = fallback_providers(&sc, &s);
        assert_eq!(list_sc.len(), 2);
        assert_eq!(list_sc[0].0, ProviderId::Audius);
        assert_eq!(list_sc[1].0, ProviderId::Jamendo);

        let local = mk_track("local-abc", "Song", "Artist", 200_000);
        assert!(fallback_providers(&local, &s).is_empty());
    }

    #[test]
    fn similarity_rejects_variant_markers_and_bad_matches() {
        let orig = mk_track("dQw4w9WgXcQ", "Midnight City", "M83", 243_000);
        // Exact match passes
        assert!(
            score_candidate(&orig, &mk_track("sc-1", "Midnight City", "M83", 244_000)).is_some()
        );
        // Variant markers rejected unless original has them
        for marker in [
            "Remix",
            "Live",
            "Cover",
            "Karaoke",
            "Instrumental",
            "Slowed",
            "Sped Up",
            "Nightcore",
            "Reverb",
        ] {
            let bad = mk_track("sc-2", &format!("Midnight City ({marker})"), "M83", 243_000);
            assert!(
                score_candidate(&orig, &bad).is_none(),
                "expected {marker} to be rejected"
            );
        }
        // Matching marker in original is allowed
        let orig_remix = mk_track("dQw4w9WgXcQ", "Midnight City Remix", "M83", 243_000);
        assert!(score_candidate(
            &orig_remix,
            &mk_track("sc-3", "Midnight City (Remix)", "M83", 243_000)
        )
        .is_some());

        // Separate title & artist thresholds: matching title with wrong artist fails
        assert!(score_candidate(
            &orig,
            &mk_track("sc-4", "Midnight City", "Completely Different", 243_000)
        )
        .is_none());

        // Duration difference > 5s fails
        assert!(
            score_candidate(&orig, &mk_track("sc-5", "Midnight City", "M83", 260_000)).is_none()
        );
    }

    #[test]
    fn unknown_duration_requires_stricter_threshold() {
        let orig = mk_track("dQw4w9WgXcQ", "Midnight City", "M83", 243_000);
        // Unknown duration requires >= 0.85 similarity on both title and artist.
        let partial = mk_track("sc-6", "Midnight City Extended", "M83", 0);
        assert!(score_candidate(&orig, &partial).is_none());
        let exact_unknown = mk_track("sc-7", "Midnight City", "M83", 0);
        assert!(score_candidate(&orig, &exact_unknown).is_some());
    }

    #[tokio::test]
    async fn disabled_providers_are_skipped_and_best_score_wins() {
        let sc_calls = Arc::new(AtomicUsize::new(0));
        let audius_calls = Arc::new(AtomicUsize::new(0));
        let jamendo_calls = Arc::new(AtomicUsize::new(0));

        let registry = ProviderRegistry::new(vec![
            Arc::new(FakeProvider {
                id: ProviderId::SoundCloud,
                results: vec![mk_track("sc-99", "Midnight City", "M83", 244_000)],
                calls: sc_calls.clone(),
            }),
            Arc::new(FakeProvider {
                id: ProviderId::Audius,
                results: vec![mk_track("audius-1", "Midnight City", "M83", 243_000)],
                calls: audius_calls.clone(),
            }),
            Arc::new(FakeProvider {
                id: ProviderId::Jamendo,
                results: vec![mk_track("jamendo-1", "Midnight City", "M83", 243_000)],
                calls: jamendo_calls.clone(),
            }),
        ]);

        let settings = Settings {
            provider_audius: true,
            provider_jamendo: false,
            ..Default::default()
        };
        let target = mk_track("dQw4w9WgXcQ", "Midnight City", "M83", 243_000);
        let providers = fallback_providers(&target, &settings);
        let matches = find_matches(&registry, &providers, &target).await;

        assert_eq!(sc_calls.load(Ordering::SeqCst), 1);
        assert_eq!(audius_calls.load(Ordering::SeqCst), 1);
        assert_eq!(jamendo_calls.load(Ordering::SeqCst), 0);
        assert_eq!(matches.len(), 2);
        // Both have score 1.0, so SoundCloud (order 0) comes first
        assert_eq!(matches[0].provider, ProviderId::SoundCloud);
        assert_eq!(target.id, "dQw4w9WgXcQ");
    }

    #[tokio::test]
    async fn local_and_downloaded_tracks_never_fall_back_and_cache_isolated() {
        let root = std::env::temp_dir().join(format!("wt-fb-{}", uuid::Uuid::new_v4()));
        let media = Media::open(root.clone()).await.unwrap();
        let dir = root.join("downloads");
        std::fs::create_dir_all(&dir).unwrap();

        let local = mk_track("local-123", "Song", "Artist", 120_000);
        assert!(!is_eligible(&media, &local).await);

        let dl_track = mk_track("dQw4w9WgXcQ", "Song", "Artist", 120_000);
        std::fs::write(dir.join("dQw4w9WgXcQ.audio"), b"data").unwrap();
        std::fs::write(
            dir.join("dQw4w9WgXcQ.json"),
            br#"{"mime":"audio/mp4","bytes":4,"saved_ms":1,"track":{"id":"dQw4w9WgXcQ"}}"#,
        )
        .unwrap();
        assert!(!is_eligible(&media, &dl_track).await);

        // Downloading an unplayable/unsupported id fails without falling back.
        assert!(media
            .download("audius-not-yt", "high", serde_json::json!({}))
            .await
            .is_err());
        assert!(!root.join("cache").join("audius-not-yt.audio").exists());
        assert!(!root.join("downloads").join("audius-not-yt.audio").exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn fallback_cache_evicts_expired_and_caps_at_256() {
        let cache = FallbackCache::new();
        let t0 = Instant::now();
        for i in 0..300 {
            cache.record_failure(format!("high/k{i}"), t0 + Duration::from_millis(i as u64));
        }
        assert!(cache.len() <= FAILURE_CACHE_CAP);
        assert!(cache.is_failed("high/k299", t0 + Duration::from_secs(1)));
        assert!(!cache.is_failed("high/k299", t0 + FAILURE_CACHE_TTL + Duration::from_secs(2)));
        assert_eq!(cache.len(), 0);
    }

    #[tokio::test]
    async fn fallback_never_writes_cache_or_downloads_under_original_id() {
        let root = std::env::temp_dir().join(format!("wt-fb-orig-{}", uuid::Uuid::new_v4()));
        let media = Media::open(root.clone()).await.unwrap();
        let cache = FallbackCache::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let registry = ProviderRegistry::new(vec![Arc::new(FakeProvider {
            id: ProviderId::Audius,
            results: vec![mk_track("audius-999", "Midnight City", "M83", 243_000)],
            calls: calls.clone(),
        })]);
        let settings = Settings {
            provider_audius: true,
            ..Default::default()
        };
        let orig = mk_track("dQw4w9WgXcQ", "Midnight City", "M83", 243_000);
        let health = super::super::health::ProviderHealth::new();
        let _ =
            resolve_fallback(&media, &registry, &cache, &health, &settings, &orig, "high").await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(orig.id, "dQw4w9WgXcQ");
        assert!(!root.join("cache").join("dQw4w9WgXcQ.audio").exists());
        assert!(!root.join("downloads").join("dQw4w9WgXcQ.audio").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn android_fallback_excludes_soundcloud_and_preserves_enabled_providers() {
        let track = mk_track("dQw4w9WgXcQ", "Midnight City", "M83", 243_000);
        let settings = Settings {
            provider_audius: true,
            ..Default::default()
        };
        let desktop = fallback_providers_for(&track, &settings, true);
        assert_eq!(desktop[0].0, ProviderId::SoundCloud);
        assert_eq!(desktop[1].0, ProviderId::Audius);

        let android = fallback_providers_for(&track, &settings, false);
        assert_eq!(android.len(), 1);
        assert_eq!(android[0].0, ProviderId::Audius);
    }
}
