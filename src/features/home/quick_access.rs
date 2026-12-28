//! Personalized six-card Home quick-access grid (P76-07).
//!
//! Deterministic, local-only ranking derived from persisted `Library` (`history`, `track_stats`,
//! `playlists`, `liked`) with zero network requests, zero fabricated playlist attribution, and
//! zero new storage schema.
//!
//! Ranking formula for each eligible online artist/album observed in `history`:
//! - Skip accidental/unplayed entries (`plays == 0 && skips > 0`).
//! - Aggregate `total_plays = sum(plays across distinct tracks)` and `last_played_ms = max(ts)`.
//! - `age_days = max(0, now_ms - last_played_ms) / 86_400_000.0`.
//! - `recency_weight = 1.0 / (1.0 + age_days / 14.0)` (smooth 14-day half-life decay).
//! - `freq_weight = 1.0 + ln(total_plays as f64)`.
//! - `score = freq_weight * (0.45 + 0.55 * recency_weight)`.
//! - Deterministic ordering: `score DESC`, `last_played_ms DESC`, `total_plays DESC`, `key ASC`.
//! - Slot 1 is permanently pinned to `Liked Songs`. Remaining slots fill from ranked history
//!   candidates, then sparse fallback (saved non-empty playlists by `updated_ms DESC, id ASC`,
//!   then valid liked-song artists/albums newest-first). Fewer than 6 cards are returned when
//!   insufficient valid items exist.

use std::collections::{HashMap, HashSet};

use crate::backend::provider::{is_non_music_id, route_id, ProviderId};
use crate::model::Track;
use crate::store::library::{Library, HISTORY_CAP};

pub const QUICK_ACCESS_MAX: usize = 6;
const DAY_MS: f64 = 86_400_000.0;
const HALF_LIFE_DAYS: f64 = 14.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickTarget {
    Liked,
    Artist(String),
    Album(String),
    Playlist(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickAccessCard {
    pub key: String,
    pub title: String,
    pub cover: Option<String>,
    pub round_art: bool,
    pub target: QuickTarget,
}

#[derive(Clone, Debug)]
struct Candidate {
    key: String,
    title: String,
    cover: Option<String>,
    round_art: bool,
    target: QuickTarget,
    total_plays: u64,
    last_played_ms: u64,
    seen_tracks: HashSet<String>,
}

fn cover_of(t: &Track) -> Option<String> {
    t.cover
        .as_ref()
        .map(|c| c.url.trim().to_owned())
        .filter(|u| !u.is_empty())
}

fn youtube_provider(track: &Track) -> Option<ProviderId> {
    if track.is_local() || is_non_music_id(&track.id) {
        return None;
    }
    match route_id(&track.id) {
        Some(ProviderId::YouTube) => Some(ProviderId::YouTube),
        _ => None,
    }
}

fn recency_score(total_plays: u64, last_played_ms: u64, now_ms: u64) -> f64 {
    let plays = total_plays.max(1) as f64;
    let age_days = (now_ms.saturating_sub(last_played_ms) as f64 / DAY_MS).max(0.0);
    let recency = 1.0 / (1.0 + age_days / HALF_LIFE_DAYS);
    let freq = 1.0 + plays.ln();
    freq * (0.45 + 0.55 * recency)
}

struct CandidateSeed<'a> {
    key: String,
    title: String,
    cover: Option<String>,
    round_art: bool,
    target: QuickTarget,
    track_id: &'a str,
    plays: u64,
    last_played_ms: u64,
}

fn upsert_candidate(map: &mut HashMap<String, Candidate>, seed: CandidateSeed<'_>) {
    let entry = map.entry(seed.key.clone()).or_insert_with(|| Candidate {
        key: seed.key,
        title: seed.title.clone(),
        cover: seed.cover.clone(),
        round_art: seed.round_art,
        target: seed.target,
        total_plays: 0,
        last_played_ms: 0,
        seen_tracks: HashSet::new(),
    });
    if entry.seen_tracks.insert(seed.track_id.to_owned()) {
        entry.total_plays = entry.total_plays.saturating_add(seed.plays);
    }
    if seed.last_played_ms >= entry.last_played_ms {
        entry.last_played_ms = seed.last_played_ms;
        if seed.cover.is_some() {
            entry.cover = seed.cover;
        }
        if !seed.title.is_empty() {
            entry.title = seed.title;
        }
    }
}

/// Lightweight signature so `Home` only recomputes when relevant library fields change
/// (never on 4 Hz playback position ticks, recent searches, or lyric offsets).
pub fn library_signature(lib: &Library) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    lib.history.len().hash(&mut h);
    let mut history_ids = HashSet::with_capacity(lib.history.len().min(HISTORY_CAP));
    for entry in lib.history.iter().take(HISTORY_CAP) {
        history_ids.insert(entry.track.id.as_str());
        entry.track.id.hash(&mut h);
        entry.played_at_ms.hash(&mut h);
        entry.plays.hash(&mut h);
        entry.skips.hash(&mut h);
    }
    lib.track_stats.len().hash(&mut h);
    // Only fold stats for tracks currently present in the bounded history window so signature
    // sensitivity matches ranking inputs accurately without hashing unrelated fields.
    let mut stat_plays: u64 = 0;
    let mut stat_ts: u64 = 0;
    for s in &lib.track_stats {
        if history_ids.contains(s.id.as_str()) {
            stat_plays = stat_plays.saturating_add(u64::from(s.plays));
            stat_ts = stat_ts.wrapping_add(s.last_played_ms);
        }
    }
    stat_plays.hash(&mut h);
    stat_ts.hash(&mut h);
    lib.liked.len().hash(&mut h);
    for t in lib.liked.iter().take(QUICK_ACCESS_MAX * 2) {
        t.id.hash(&mut h);
    }
    lib.playlists.len().hash(&mut h);
    for p in &lib.playlists {
        p.id.hash(&mut h);
        p.name.hash(&mut h);
        p.updated_ms.hash(&mut h);
        p.tracks.len().hash(&mut h);
    }
    h.finish()
}

/// Build up to 6 personalized shortcut cards for Home.
/// Slot 1 is always `Liked Songs`, even when the library is empty.
pub fn build_quick_access(lib: &Library, liked_label: String, now_ms: u64) -> Vec<QuickAccessCard> {
    let mut cards = Vec::with_capacity(QUICK_ACCESS_MAX);
    cards.push(QuickAccessCard {
        key: "liked".into(),
        title: liked_label,
        cover: None,
        round_art: false,
        target: QuickTarget::Liked,
    });
    let mut used_keys: HashSet<String> = HashSet::new();
    used_keys.insert("liked".into());

    // Bound `stats_by_id` to at most `HISTORY_CAP` entries instead of indexing unbounded
    // `lib.track_stats` into memory.
    let needed_ids: HashSet<&str> = lib
        .history
        .iter()
        .take(HISTORY_CAP)
        .map(|e| e.track.id.as_str())
        .collect();
    let mut stats_by_id: HashMap<&str, (u32, u64)> = HashMap::with_capacity(needed_ids.len());
    if !needed_ids.is_empty() {
        for s in &lib.track_stats {
            if needed_ids.contains(s.id.as_str()) {
                stats_by_id.insert(s.id.as_str(), (s.plays, s.last_played_ms));
            }
        }
    }

    let mut ranked_map: HashMap<String, Candidate> = HashMap::new();
    for entry in lib.history.iter().take(HISTORY_CAP) {
        // Ignore skipped-only accidental taps.
        if entry.plays == 0 && entry.skips > 0 {
            continue;
        }
        let Some(provider) = youtube_provider(&entry.track) else {
            continue;
        };
        let (stat_plays, stat_ts) = stats_by_id
            .get(entry.track.id.as_str())
            .copied()
            .unwrap_or((0, 0));
        let plays = u64::from(entry.play_count().max(stat_plays));
        let last_ts = entry.played_at_ms.max(stat_ts);
        let cover = cover_of(&entry.track);

        if let Some(artist) = entry.track.artists.first() {
            let aid = artist.id.trim();
            let aname = artist.name.trim();
            if !aid.is_empty()
                && !aname.is_empty()
                && !aid.starts_with("local-")
                && !is_non_music_id(aid)
            {
                let key = format!("{}:artist:{aid}", provider.as_str());
                upsert_candidate(
                    &mut ranked_map,
                    CandidateSeed {
                        key,
                        title: aname.to_owned(),
                        cover: cover.clone(),
                        round_art: true,
                        target: QuickTarget::Artist(aid.to_owned()),
                        track_id: &entry.track.id,
                        plays,
                        last_played_ms: last_ts,
                    },
                );
            }
        }
        if let Some(album) = entry.track.album.as_ref() {
            let alid = album.id.trim();
            let altitle = album.title.trim();
            if !alid.is_empty()
                && !altitle.is_empty()
                && !alid.starts_with("local-")
                && !is_non_music_id(alid)
            {
                let key = format!("{}:album:{alid}", provider.as_str());
                upsert_candidate(
                    &mut ranked_map,
                    CandidateSeed {
                        key,
                        title: altitle.to_owned(),
                        cover: cover.clone(),
                        round_art: false,
                        target: QuickTarget::Album(alid.to_owned()),
                        track_id: &entry.track.id,
                        plays,
                        last_played_ms: last_ts,
                    },
                );
            }
        }
    }

    let mut ranked: Vec<Candidate> = ranked_map.into_values().collect();
    ranked.sort_by(|a, b| {
        let sa = recency_score(a.total_plays, a.last_played_ms, now_ms);
        let sb = recency_score(b.total_plays, b.last_played_ms, now_ms);
        sb.total_cmp(&sa)
            .then_with(|| b.last_played_ms.cmp(&a.last_played_ms))
            .then_with(|| b.total_plays.cmp(&a.total_plays))
            .then_with(|| a.key.cmp(&b.key))
    });

    for c in ranked {
        if cards.len() >= QUICK_ACCESS_MAX {
            break;
        }
        if used_keys.insert(c.key.clone()) {
            cards.push(QuickAccessCard {
                key: c.key,
                title: c.title,
                cover: c.cover,
                round_art: c.round_art,
                target: c.target,
            });
        }
    }

    // Sparse-history fallback 1: saved non-empty user playlists (newest updated first).
    if cards.len() < QUICK_ACCESS_MAX {
        let mut pls: Vec<_> = lib
            .playlists
            .iter()
            .filter(|p| {
                !p.id.trim().is_empty() && !p.name.trim().is_empty() && !p.tracks.is_empty()
            })
            .collect();
        pls.sort_by(|a, b| {
            b.updated_ms
                .cmp(&a.updated_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        for p in pls {
            if cards.len() >= QUICK_ACCESS_MAX {
                break;
            }
            let key = format!("playlist:{}", p.id);
            if used_keys.insert(key.clone()) {
                let cover = p
                    .cover
                    .as_ref()
                    .map(|c| c.trim().to_owned())
                    .filter(|u| !u.is_empty())
                    .or_else(|| p.tracks.iter().find_map(cover_of));
                cards.push(QuickAccessCard {
                    key,
                    title: p.name.trim().to_owned(),
                    cover,
                    round_art: false,
                    target: QuickTarget::Playlist(p.id.to_string()),
                });
            }
        }
    }

    // Sparse-history fallback 2: valid liked-song artists & albums (newest like first).
    if cards.len() < QUICK_ACCESS_MAX {
        for t in &lib.liked {
            if cards.len() >= QUICK_ACCESS_MAX {
                break;
            }
            let Some(provider) = youtube_provider(t) else {
                continue;
            };
            let cover = cover_of(t);
            if let Some(a) = t.artists.first() {
                let aid = a.id.trim();
                let aname = a.name.trim();
                if !aid.is_empty()
                    && !aname.is_empty()
                    && !aid.starts_with("local-")
                    && !is_non_music_id(aid)
                {
                    let key = format!("{}:artist:{aid}", provider.as_str());
                    if used_keys.insert(key.clone()) {
                        cards.push(QuickAccessCard {
                            key,
                            title: aname.to_owned(),
                            cover: cover.clone(),
                            round_art: true,
                            target: QuickTarget::Artist(aid.to_owned()),
                        });
                    }
                }
            }
            if cards.len() >= QUICK_ACCESS_MAX {
                break;
            }
            if let Some(al) = t.album.as_ref() {
                let alid = al.id.trim();
                let altitle = al.title.trim();
                if !alid.is_empty()
                    && !altitle.is_empty()
                    && !alid.starts_with("local-")
                    && !is_non_music_id(alid)
                {
                    let key = format!("{}:album:{alid}", provider.as_str());
                    if used_keys.insert(key.clone()) {
                        cards.push(QuickAccessCard {
                            key,
                            title: altitle.to_owned(),
                            cover,
                            round_art: false,
                            target: QuickTarget::Album(alid.to_owned()),
                        });
                    }
                }
            }
        }
    }

    cards
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AlbumRef, ArtistRef, Cover, Playlist, TrackStat};
    use crate::store::library::HistoryEntry;

    fn yt(
        id: &str,
        artist_id: &str,
        artist_name: &str,
        album_id: &str,
        album_title: &str,
    ) -> Track {
        Track {
            id: id.into(),
            title: id.into(),
            artists: if artist_name.is_empty() {
                vec![]
            } else {
                vec![ArtistRef {
                    id: artist_id.into(),
                    name: artist_name.into(),
                }]
            },
            album: if album_id.is_empty() && album_title.is_empty() {
                None
            } else {
                Some(AlbumRef {
                    id: album_id.into(),
                    title: album_title.into(),
                })
            },
            cover: Some(Cover {
                url: format!("https://example.com/{id}.jpg").into(),
                width: 200,
                height: 200,
            }),
            ..Default::default()
        }
    }

    fn entry(track: Track, played_at_ms: u64, plays: u32, skips: u32) -> HistoryEntry {
        HistoryEntry {
            track,
            played_at_ms,
            plays,
            skips,
        }
    }

    #[test]
    fn empty_history_keeps_liked_songs_pinned_alone() {
        let lib = Library::default();
        let cards = build_quick_access(&lib, "Liked Songs".into(), 10_000);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].target, QuickTarget::Liked);
        assert_eq!(cards[0].title, "Liked Songs");
    }

    #[test]
    fn ranks_by_frequency_and_recency_caps_at_six_and_skips_accidental_taps() {
        let now = 30 * 86_400_000u64;
        let lib = Library {
            history: vec![
                // Accidental skip-only tap — must be ignored.
                entry(
                    yt("AAAAAAAAAAA", "UCskip", "Skipped", "MPskip", "SkipAlb"),
                    now,
                    0,
                    1,
                ),
                // Frequent & recent artist/album.
                entry(
                    yt("BBBBBBBBBBB", "UCtop1", "TopArt", "MPtop1", "TopAlb"),
                    now - 86_400_000,
                    15,
                    0,
                ),
                // Moderate plays, very old.
                entry(
                    yt("CCCCCCCCCCC", "UCold1", "OldArt", "MPold1", "OldAlb"),
                    1_000,
                    3,
                    0,
                ),
                // Moderate plays, recent.
                entry(
                    yt("DDDDDDDDDDD", "UCmid1", "MidArt", "MPmid1", "MidAlb"),
                    now - 86_400_000,
                    3,
                    0,
                ),
                // Local file — must not produce broken catalog routes.
                entry(
                    yt("local-12345", "UCloc", "Loc", "MPloc", "LocAlb"),
                    now,
                    50,
                    0,
                ),
            ],
            ..Default::default()
        };
        let cards = build_quick_access(&lib, "Liked Songs".into(), now);
        assert_eq!(cards.len(), QUICK_ACCESS_MAX);
        assert_eq!(cards[0].target, QuickTarget::Liked);
        // Top artist/album outrank MidArt/MidAlb, and no skipped/local items appear.
        assert!(cards
            .iter()
            .all(|c| c.title != "Skipped" && c.title != "Loc"));
        let top_idx = cards.iter().position(|c| c.title == "TopArt").unwrap();
        let mid_idx = cards.iter().position(|c| c.title == "MidArt").unwrap();
        assert!(top_idx < mid_idx);
        // Unique keys (no duplicates).
        let unique: HashSet<_> = cards.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(unique.len(), cards.len());
    }

    #[test]
    fn sparse_history_falls_back_to_saved_playlists_and_liked_without_duplicating() {
        let mut lib = Library::default();
        lib.playlists.push(Playlist {
            id: "pl-1".into(),
            name: "Roadtrip".into(),
            tracks: vec![yt("EEEEEEEEEEE", "UCe", "ArtE", "MPe", "AlbE")],
            updated_ms: 500,
            ..Default::default()
        });
        // Empty playlist must NOT appear as a dead shortcut.
        lib.playlists.push(Playlist {
            id: "pl-empty".into(),
            name: "Empty".into(),
            tracks: vec![],
            updated_ms: 999,
            ..Default::default()
        });
        lib.liked
            .push(yt("EEEEEEEEEEE", "UCe", "ArtE", "MPe", "AlbE"));
        let cards = build_quick_access(&lib, "Liked Songs".into(), 1000);
        assert_eq!(cards[0].target, QuickTarget::Liked);
        assert!(cards
            .iter()
            .any(|c| c.target == QuickTarget::Playlist("pl-1".into())));
        assert!(cards.iter().all(|c| c.title != "Empty"));
        assert!(cards
            .iter()
            .any(|c| c.target == QuickTarget::Artist("UCe".into())));
        assert!(cards
            .iter()
            .any(|c| c.target == QuickTarget::Album("MPe".into())));
        assert_eq!(cards.len(), 4);
    }

    #[test]
    fn deterministic_tie_breaking_and_signature_ignores_unrelated_ticks() {
        let mut lib = Library {
            history: vec![
                entry(yt("11111111111", "UCa", "Alpha", "", ""), 5000, 2, 0),
                entry(yt("22222222222", "UCb", "Beta", "", ""), 5000, 2, 0),
            ],
            ..Default::default()
        };
        let c1 = build_quick_access(&lib, "Liked Songs".into(), 5000);
        let c2 = build_quick_access(&lib, "Liked Songs".into(), 5000);
        assert_eq!(c1, c2);
        assert_eq!(c1[1].title, "Alpha");
        assert_eq!(c1[2].title, "Beta");

        let sig1 = library_signature(&lib);
        lib.track_stats.push(TrackStat {
            id: "11111111111".into(),
            plays: 5,
            last_played_ms: 6000,
        });
        assert_ne!(sig1, library_signature(&lib));

        // Round-trip persistence compatibility: existing Library JSON still deserializes cleanly.
        let json = serde_json::to_string(&lib).unwrap();
        let restored: Library = serde_json::from_str(&json).unwrap();
        assert_eq!(
            build_quick_access(&restored, "Liked Songs".into(), 6000),
            build_quick_access(&lib, "Liked Songs".into(), 6000)
        );
    }

    #[test]
    fn signature_tracks_mid_history_edits_and_ignores_unrelated_library_fields() {
        let mut lib = Library {
            history: vec![
                entry(yt("11111111111", "UCa", "Alpha", "", ""), 5000, 2, 0),
                entry(yt("22222222222", "UCb", "Beta", "", ""), 4000, 1, 0),
            ],
            ..Default::default()
        };
        let base = library_signature(&lib);
        // Unrelated field (recent searches) does not invalidate Home quick-access memo.
        lib.recent_searches.push("ignored query".into());
        assert_eq!(base, library_signature(&lib));

        // Mid-history mutation (index 1) DOES invalidate Home quick-access memo.
        lib.history[1].plays = 10;
        assert_ne!(base, library_signature(&lib));
    }

    #[test]
    fn synthetic_benchmark_signature_and_ranking_100_1000_10000() {
        let now = 100 * 86_400_000u64;
        for count in [100usize, 1_000, 10_000] {
            let mut lib = Library::default();
            for i in 0..count {
                // Realistic 11-char YouTube-style synthetic track IDs.
                let id = format!("t{i:010}");
                let artist_id = format!("UC{:06}", i % 40);
                let album_id = format!("MP{:06}", i % 60);
                if i < HISTORY_CAP {
                    lib.history.push(entry(
                        yt(
                            &id,
                            &artist_id,
                            &format!("Artist {}", i % 40),
                            &album_id,
                            &format!("Album {}", i % 60),
                        ),
                        now.saturating_sub((i as u64) * 3_600_000),
                        ((i % 9) + 1) as u32,
                        0,
                    ));
                }
                lib.track_stats.push(TrackStat {
                    id: id.into(),
                    plays: ((i % 15) + 1) as u32,
                    last_played_ms: now.saturating_sub((i as u64) * 1_800_000),
                });
            }
            let t0 = std::time::Instant::now();
            let sig = library_signature(&lib);
            let sig_us = t0.elapsed().as_micros();

            let t1 = std::time::Instant::now();
            let cards = build_quick_access(&lib, "Liked Songs".into(), now);
            let rank_us = t1.elapsed().as_micros();

            assert_ne!(sig, 0);
            assert_eq!(cards.len(), QUICK_ACCESS_MAX);
            assert_eq!(cards[0].target, QuickTarget::Liked);
            eprintln!(
                "P76_BENCH records={count} history={} stats={} sig_us={sig_us} rank_us={rank_us}",
                lib.history.len(),
                lib.track_stats.len()
            );
        }
    }
}
