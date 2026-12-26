//! Dedicated podcast store (`podcasts.json`, versioned separately from `library.json`).
//!
//! Stores subscribed RSS feeds, up to 200 episodes per feed, per-episode resume positions
//! and played state (>=95% or manual), and per-podcast playback speed.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::versioned::Versioned;
use crate::model::{AlbumRef, ArtistRef, Track};

pub const FILE: &str = "podcasts.json";
pub const MAX_EPISODES_PER_FEED: usize = 200;
pub const PLAYED_RATIO: f64 = 0.95;

/// Compute a stable `pod-<16 lowercase hex>` ID from `(feed_url, guid)`.
pub fn episode_id(feed_url: &str, guid: &str) -> String {
    let mut h = Sha256::new();
    h.update(feed_url.as_bytes());
    h.update([0]);
    h.update(guid.as_bytes());
    let digest = h.finalize();
    let hex: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
    format!("pod-{hex}")
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PodcastEpisode {
    /// Stable `pod-<16 hex>` identifier.
    pub id: String,
    pub guid: String,
    pub title: String,
    pub description: String,
    pub audio_url: String,
    pub published_ms: u64,
    pub duration_ms: u64,
    pub resume_ms: u64,
    pub played: bool,
    pub content_length: Option<u64>,
}

impl PodcastEpisode {
    /// Convert this episode into a playable `Track` (never added to music stats/library).
    pub fn to_track(&self, feed: &PodcastFeed) -> Track {
        Track {
            id: self.id.clone().into(),
            title: self.title.clone().into(),
            artists: vec![ArtistRef {
                id: String::new().into(),
                name: feed.author_or_title().into(),
            }],
            album: Some(AlbumRef {
                id: String::new().into(),
                title: feed.title.clone().into(),
            }),
            duration_ms: self.duration_ms,
            cover: feed.cover_file.as_deref().map(|f| crate::model::Cover {
                url: crate::backend::api::podcast_cover_proxy_url(f).into(),
                width: 0,
                height: 0,
            }),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PodcastFeed {
    pub url: String,
    pub title: String,
    pub author: String,
    pub description: String,
    pub cover_url: Option<String>,
    /// Cached cover file name under `covers/` (e.g. `podcov-<16 hex>.jpg`).
    pub cover_file: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub last_refreshed_ms: u64,
    /// Preferred playback speed for this podcast (0.5..=3.0; 1.0 = normal).
    pub speed: Option<f32>,
    pub episodes: Vec<PodcastEpisode>,
}

impl PodcastFeed {
    pub fn author_or_title(&self) -> &str {
        if self.author.trim().is_empty() {
            &self.title
        } else {
            &self.author
        }
    }

    pub fn unplayed_count(&self) -> usize {
        self.episodes.iter().filter(|e| !e.played).count()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PodcastsStore {
    pub feeds: Vec<PodcastFeed>,
}

impl PodcastsStore {
    /// Subscribe or update an existing feed's metadata & episodes, preserving
    /// `played`, `resume_ms`, and `speed` for existing GUIDs, capped at 200 episodes.
    pub fn upsert_feed(&mut self, mut incoming: PodcastFeed) {
        if incoming.episodes.len() > MAX_EPISODES_PER_FEED {
            incoming.episodes.truncate(MAX_EPISODES_PER_FEED);
        }
        if let Some(existing) = self.feeds.iter_mut().find(|f| f.url == incoming.url) {
            apply_feed_update(existing, incoming);
        } else {
            self.feeds.push(incoming);
        }
    }

    /// Update an *existing* subscribed feed only (N02). Never inserts a feed that was
    /// unsubscribed while a refresh request was in flight. Returns `true` if updated.
    pub fn refresh_feed_if_present(&mut self, mut incoming: PodcastFeed) -> bool {
        if incoming.episodes.len() > MAX_EPISODES_PER_FEED {
            incoming.episodes.truncate(MAX_EPISODES_PER_FEED);
        }
        if let Some(existing) = self.feeds.iter_mut().find(|f| f.url == incoming.url) {
            apply_feed_update(existing, incoming);
            true
        } else {
            false
        }
    }

    pub fn unsubscribe(&mut self, feed_url: &str) {
        self.feeds.retain(|f| f.url != feed_url);
    }

    pub fn find_episode(&self, id: &str) -> Option<(&PodcastFeed, &PodcastEpisode)> {
        for feed in &self.feeds {
            if let Some(ep) = feed.episodes.iter().find(|e| e.id == id) {
                return Some((feed, ep));
            }
        }
        None
    }

    /// Update resume position and auto-mark played at >= 95%. Returns `true` if the episode
    /// transitioned from unplayed to played (so callers can trigger `delete_after_played`).
    pub fn record_progress(&mut self, id: &str, position_ms: u64, duration_ms: u64) -> bool {
        for feed in &mut self.feeds {
            if let Some(ep) = feed.episodes.iter_mut().find(|e| e.id == id) {
                ep.resume_ms = position_ms;
                let dur = duration_ms.max(ep.duration_ms);
                if dur > 0 && (position_ms as f64 / dur as f64) >= PLAYED_RATIO && !ep.played {
                    ep.played = true;
                    ep.resume_ms = 0;
                    return true;
                }
                return false;
            }
        }
        false
    }

    pub fn set_played(&mut self, id: &str, played: bool) {
        for feed in &mut self.feeds {
            if let Some(ep) = feed.episodes.iter_mut().find(|e| e.id == id) {
                ep.played = played;
                if played {
                    ep.resume_ms = 0;
                }
                return;
            }
        }
    }

    pub fn set_feed_speed(&mut self, feed_url: &str, speed: Option<f32>) {
        if let Some(feed) = self.feeds.iter_mut().find(|f| f.url == feed_url) {
            feed.speed = speed.map(|s| s.clamp(0.5, 3.0));
        }
    }

    pub fn feed_speed_for_episode(&self, id: &str) -> Option<f32> {
        self.find_episode(id).and_then(|(f, _)| f.speed)
    }
}

impl Versioned for PodcastsStore {
    const FILE: &'static str = FILE;
    const VERSION: u32 = 1;

    fn migrate(doc: Value, _from: u32) -> Value {
        doc
    }

    fn sanitize(mut self) -> Self {
        let mut seen_urls = HashSet::new();
        self.feeds.retain(|f| {
            let u = f.url.trim();
            !u.is_empty() && seen_urls.insert(u.to_owned())
        });
        for feed in &mut self.feeds {
            if let Some(sp) = feed.speed {
                feed.speed = Some(sp.clamp(0.5, 3.0));
            }
            if feed.episodes.len() > MAX_EPISODES_PER_FEED {
                feed.episodes.truncate(MAX_EPISODES_PER_FEED);
            }
        }
        self
    }
}

fn apply_feed_update(existing: &mut PodcastFeed, mut incoming: PodcastFeed) {
    let prev_by_guid: HashMap<String, (u64, bool)> = existing
        .episodes
        .iter()
        .map(|e| (e.guid.clone(), (e.resume_ms, e.played)))
        .collect();
    for ep in &mut incoming.episodes {
        if let Some(&(resume_ms, played)) = prev_by_guid.get(&ep.guid) {
            ep.resume_ms = resume_ms;
            ep.played = played;
        }
    }
    if incoming.cover_file.is_none() {
        incoming.cover_file = existing.cover_file.clone();
    }
    if incoming.speed.is_none() {
        incoming.speed = existing.speed;
    }
    *existing = incoming;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn episode_id_matches_strict_pod_format() {
        let id = episode_id("https://example.com/feed.xml", "ep-1");
        assert!(crate::backend::provider::is_podcast_id(&id));
        assert_eq!(id.len(), 20);
    }

    #[test]
    fn upsert_preserves_played_and_resume_and_caps_at_200() {
        let mut store = PodcastsStore::default();
        let mut eps = Vec::new();
        for i in 0..250 {
            eps.push(PodcastEpisode {
                id: episode_id("https://f/rss", &format!("g{i}")),
                guid: format!("g{i}"),
                title: format!("Ep {i}"),
                duration_ms: 100_000,
                ..Default::default()
            });
        }
        store.upsert_feed(PodcastFeed {
            url: "https://f/rss".into(),
            title: "Show".into(),
            episodes: eps.clone(),
            ..Default::default()
        });
        assert_eq!(store.feeds[0].episodes.len(), 200);

        let g0_id = store.feeds[0].episodes[0].id.clone();
        assert!(!store.record_progress(&g0_id, 50_000, 100_000));
        assert!(store.record_progress(&g0_id, 95_000, 100_000));
        store.set_feed_speed("https://f/rss", Some(1.5));

        // Refreshing preserves played/resume/speed.
        store.upsert_feed(PodcastFeed {
            url: "https://f/rss".into(),
            title: "Show Updated".into(),
            episodes: eps,
            ..Default::default()
        });
        assert!(store.feeds[0].episodes[0].played);
        assert_eq!(store.feeds[0].speed, Some(1.5));
    }

    #[test]
    fn podcasts_store_round_trips_and_loads_pre_change_empty() {
        let d = std::env::temp_dir().join(format!(
            "whytify-pod-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        let store = Store::<PodcastsStore>::open(&d);
        assert!(store.get().feeds.is_empty());
        store
            .update(|s| {
                let mut next = s.clone();
                next.upsert_feed(PodcastFeed {
                    url: "https://f/rss".into(),
                    title: "Show".into(),
                    episodes: vec![PodcastEpisode {
                        id: episode_id("https://f/rss", "g1"),
                        guid: "g1".into(),
                        title: "One".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                });
                next
            })
            .unwrap();
        store.flush().unwrap();
        let reopened = Store::<PodcastsStore>::open(&d).get();
        assert_eq!(reopened.feeds.len(), 1);
        assert_eq!(reopened.feeds[0].episodes[0].title, "One");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn wipe_and_backup_cover_podcasts_store_and_pod_files() {
        use crate::features::settings::wipe::{is_cache_file, is_cover_file, is_own_file};
        use crate::store::{backup, Library, Settings};

        assert!(is_own_file("podcasts.json"));
        assert!(is_cache_file("pod-0123456789abcdef.audio"));
        assert!(is_cache_file("pod-0123456789abcdef.part"));
        assert!(is_cover_file("podcov-0123456789abcdef.png"));
        assert!(is_cover_file("podcov-0123456789abcdef.webp"));

        let mut pod = PodcastsStore::default();
        pod.upsert_feed(PodcastFeed {
            url: "https://example.com/rss".into(),
            title: "Show".into(),
            speed: Some(1.25),
            ..Default::default()
        });
        let doc = backup::to_backup_with_podcasts(
            &Settings::default(),
            &Library::default(),
            Some(&pod),
            1234,
        );
        let bytes = serde_json::to_vec(&doc).unwrap();
        let (_, _, restored_pod) = backup::from_backup_with_podcasts(&bytes).unwrap();
        let restored_pod = restored_pod.unwrap();
        assert_eq!(restored_pod.feeds.len(), 1);
        assert_eq!(restored_pod.feeds[0].speed, Some(1.25));
    }

    #[test]
    fn n02_refresh_does_not_resurrect_unsubscribed_feed_and_preserves_state() {
        let mut store = PodcastsStore::default();
        store.upsert_feed(PodcastFeed {
            url: "https://example.com/rss".into(),
            title: "Show".into(),
            speed: Some(1.5),
            episodes: vec![PodcastEpisode {
                id: "pod-1".into(),
                guid: "ep-1".into(),
                resume_ms: 42_000,
                played: true,
                ..Default::default()
            }],
            ..Default::default()
        });

        // Refresh while subscribed updates metadata and preserves progress & speed.
        let updated = store.refresh_feed_if_present(PodcastFeed {
            url: "https://example.com/rss".into(),
            title: "Show v2".into(),
            episodes: vec![PodcastEpisode {
                id: "pod-1".into(),
                guid: "ep-1".into(),
                title: "Renamed".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        assert!(updated);
        assert_eq!(store.feeds[0].title, "Show v2");
        assert_eq!(store.feeds[0].speed, Some(1.5));
        assert_eq!(store.feeds[0].episodes[0].resume_ms, 42_000);
        assert!(store.feeds[0].episodes[0].played);

        // Refresh after unsubscribe must NOT recreate the feed.
        store.unsubscribe("https://example.com/rss");
        assert!(store.feeds.is_empty());
        let resurrected = store.refresh_feed_if_present(PodcastFeed {
            url: "https://example.com/rss".into(),
            title: "Ghost".into(),
            ..Default::default()
        });
        assert!(!resurrected);
        assert!(store.feeds.is_empty());
    }
}
