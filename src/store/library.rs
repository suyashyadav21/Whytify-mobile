//! The user's library (`library.json`): playlists, likes, history, recent searches, the last
//! queue and local files. All operations are pure: they take `&self` and return a new `Library`.
pub use super::library_io::cap_queue;
use crate::{
    model::{Id, Playlist, PlaylistFolder, SmartPlaylist, Text, Track, TrackStat},
    player::queue::QueueSnapshot,
};
use serde::{Deserialize, Serialize};

/// The last queue lives in its own small file so the 10-second position saves never rewrite the
/// whole library.
pub const LAST_QUEUE_FILE: &str = "last-queue.json";
/// At most this many queue entries are persisted (a window around the current one).
pub const QUEUE_PERSIST_CAP: usize = 500;
pub const HISTORY_CAP: usize = 200;
pub const SEARCH_CAP: usize = 12;
pub const PLAYLIST_NAME_MAX: usize = 120;
pub const LYRIC_OFFSET_CAP: usize = 300;
pub const LYRIC_OFFSET_MAX_MS: i32 = 30_000;

/// Where an Android local track was discovered. Kept separate from the playback `Track` so the
/// shared model and existing playlist wire format remain unchanged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalSource {
    MediaStore,
    #[default]
    SafFile,
    SafFolder,
}

/// Android-only discovery fields that do not belong in catalog or playlist track metadata.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalTrackDetails {
    pub id: Id,
    /// Hash of the exact MediaStore collection, SAF document or selected SAF tree.
    pub source_group: String,
    pub genre: Option<String>,
    pub track_number: Option<u32>,
    pub year: Option<u16>,
    pub folder: Option<String>,
    pub size_bytes: u64,
    pub modified_ms: u64,
    pub source: LocalSource,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryEntry {
    pub track: Track,
    pub played_at_ms: u64,
    /// How many times the track was played; 0 in files written before plays were counted.
    pub plays: u32,
    /// How many times it was skipped within its first seconds.
    pub skips: u32,
}

impl HistoryEntry {
    /// Plays, counting entries from older files (no count) as one.
    pub fn play_count(&self) -> u32 {
        self.plays.max(1)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub playlists: Vec<Playlist>,
    /// Depth-1 folders for organizing playlists.
    #[serde(default)]
    pub folders: Vec<PlaylistFolder>,
    /// Rule-based playlists evaluated live over saved library tracks.
    #[serde(default)]
    pub smart_playlists: Vec<SmartPlaylist>,
    /// Newest like first.
    pub liked: Vec<Track>,
    /// Most recent play first; one entry per track, capped at [`HISTORY_CAP`].
    pub history: Vec<HistoryEntry>,
    /// Unbounded per-track play counts and last-played timestamps (reused by Smart Playlists & Wrapped).
    #[serde(default)]
    pub track_stats: Vec<TrackStat>,
    /// Merged duplicate map `(duplicate_id, kept_id)` so merged duplicates are never re-added.
    #[serde(default)]
    pub merged_into: Vec<(Id, Id)>,
    /// Local track IDs whose files are currently missing from disk (never stored on `Track`).
    #[serde(default)]
    pub missing_local: Vec<Id>,
    /// Favorite Internet Radio station snapshots (`library.json` v6).
    #[serde(default)]
    pub radio_favorites: Vec<crate::model::RadioStation>,
    /// Most recent search first, case-insensitively unique, capped at [`SEARCH_CAP`].
    pub recent_searches: Vec<String>,
    /// Persisted in [`LAST_QUEUE_FILE`]; still read from `library.json` of older versions.
    #[serde(
        deserialize_with = "super::library_io::lenient_queue",
        skip_serializing
    )]
    pub last_queue: Option<QueueSnapshot>,
    pub local_files: Vec<Track>,
    /// Android local-source metadata keyed by the stable local track id.
    #[serde(default)]
    pub local_details: Vec<LocalTrackDetails>,
    /// Per-track lyrics shift in ms (positive: lines later), most recently set first.
    pub lyric_offsets: Vec<(Id, i32)>,
}

fn clean_name(name: &str) -> Text {
    name.trim()
        .chars()
        .take(PLAYLIST_NAME_MAX)
        .collect::<String>()
        .into()
}

fn with_playlist(lib: &Library, id: &str, f: impl Fn(&Playlist) -> Playlist) -> Library {
    Library {
        playlists: lib
            .playlists
            .iter()
            .map(|p| if p.id == id { f(p) } else { p.clone() })
            .collect(),
        ..lib.clone()
    }
}

impl Library {
    pub fn playlist(&self, id: &str) -> Option<&Playlist> {
        self.playlists.iter().find(|p| p.id == id)
    }

    /// Append an empty playlist. The caller supplies a unique `id` (see [`new_id`]) and the time.
    /// The UI is responsible for passing a non-empty, translated name.
    pub fn create_playlist(&self, id: &str, name: &str, now_ms: u64) -> Library {
        let playlist = Playlist {
            id: id.into(),
            name: clean_name(name),
            tracks: vec![],
            created_ms: now_ms,
            updated_ms: now_ms,
            cover: None,
            fx_preset: None,
            folder_id: None,
        };
        Library {
            playlists: [self.playlists.clone(), vec![playlist]].concat(),
            ..self.clone()
        }
    }

    /// Set (or with `None` remove) the picture of a playlist.
    pub fn set_playlist_cover(&self, id: &str, cover: Option<String>, now_ms: u64) -> Library {
        with_playlist(self, id, |p| Playlist {
            cover: cover.clone(),
            updated_ms: now_ms,
            ..p.clone()
        })
    }

    #[cfg(test)]
    pub fn folder(&self, id: &str) -> Option<&PlaylistFolder> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub fn create_folder(&self, id: &str, name: &str, now_ms: u64) -> Library {
        let folder = PlaylistFolder {
            id: id.into(),
            name: clean_name(name),
            created_ms: now_ms,
            updated_ms: now_ms,
        };
        Library {
            folders: [self.folders.clone(), vec![folder]].concat(),
            ..self.clone()
        }
    }

    pub fn rename_folder(&self, id: &str, name: &str, now_ms: u64) -> Library {
        let name = clean_name(name);
        if name.is_empty() {
            return self.clone();
        }
        Library {
            folders: self
                .folders
                .iter()
                .map(|f| {
                    if f.id == id {
                        PlaylistFolder {
                            name: name.clone(),
                            updated_ms: now_ms,
                            ..f.clone()
                        }
                    } else {
                        f.clone()
                    }
                })
                .collect(),
            ..self.clone()
        }
    }

    /// Delete a folder without deleting any playlists inside it (they become ungrouped).
    pub fn delete_folder(&self, id: &str, now_ms: u64) -> Library {
        Library {
            folders: self
                .folders
                .iter()
                .filter(|f| f.id != id)
                .cloned()
                .collect(),
            playlists: self
                .playlists
                .iter()
                .map(|p| {
                    if p.folder_id.as_deref() == Some(id) {
                        Playlist {
                            folder_id: None,
                            updated_ms: now_ms,
                            ..p.clone()
                        }
                    } else {
                        p.clone()
                    }
                })
                .collect(),
            ..self.clone()
        }
    }

    /// Move `playlist_id` into `folder_id` (or out to root with `None`).
    pub fn move_playlist_to_folder(
        &self,
        playlist_id: &str,
        folder_id: Option<&str>,
        now_ms: u64,
    ) -> Library {
        let valid_folder = folder_id.filter(|fid| self.folders.iter().any(|f| f.id == *fid));
        with_playlist(self, playlist_id, |p| Playlist {
            folder_id: valid_folder.map(Into::into),
            updated_ms: now_ms,
            ..p.clone()
        })
    }

    pub fn smart_playlist(&self, id: &str) -> Option<&SmartPlaylist> {
        self.smart_playlists.iter().find(|s| s.id == id)
    }

    pub fn create_smart_playlist(&self, mut sp: SmartPlaylist) -> Library {
        sp.name = clean_name(&sp.name);
        Library {
            smart_playlists: [self.smart_playlists.clone(), vec![sp]].concat(),
            ..self.clone()
        }
    }

    pub fn update_smart_playlist(&self, mut sp: SmartPlaylist) -> Library {
        sp.name = clean_name(&sp.name);
        Library {
            smart_playlists: self
                .smart_playlists
                .iter()
                .map(|existing| {
                    if existing.id == sp.id {
                        sp.clone()
                    } else {
                        existing.clone()
                    }
                })
                .collect(),
            ..self.clone()
        }
    }

    pub fn delete_smart_playlist(&self, id: &str) -> Library {
        Library {
            smart_playlists: self
                .smart_playlists
                .iter()
                .filter(|s| s.id != id)
                .cloned()
                .collect(),
            ..self.clone()
        }
    }

    pub fn set_playlist_fx_preset(
        &self,
        id: &str,
        fx_preset: Option<crate::model::PlaylistFxPreset>,
        now_ms: u64,
    ) -> Library {
        with_playlist(self, id, |p| Playlist {
            fx_preset: fx_preset.clone(),
            updated_ms: now_ms,
            ..p.clone()
        })
    }

    pub fn rename_playlist(&self, id: &str, name: &str, now_ms: u64) -> Library {
        let name = clean_name(name);
        if name.is_empty() {
            return self.clone();
        }
        with_playlist(self, id, |p| Playlist {
            name: name.clone(),
            updated_ms: now_ms,
            ..p.clone()
        })
    }

    pub fn delete_playlist(&self, id: &str) -> Library {
        Library {
            playlists: self
                .playlists
                .iter()
                .filter(|p| p.id != id)
                .cloned()
                .collect(),
            ..self.clone()
        }
    }

    pub fn resolve_merged_id<'a>(&'a self, mut id: &'a str) -> &'a str {
        for _ in 0..8 {
            if let Some((_, kept)) = self.merged_into.iter().find(|(dup, _)| dup == id) {
                id = kept.as_str();
            } else {
                break;
            }
        }
        id
    }

    pub fn is_merged_duplicate(&self, id: &str) -> bool {
        self.merged_into.iter().any(|(dup, _)| dup == id)
    }

    /// If any track in `tracks` was merged into another track, return the kept track's title.
    pub fn merged_target_title(&self, tracks: &[Track]) -> Option<String> {
        for t in tracks {
            if self.is_merged_duplicate(&t.id) {
                let kept_id = self.resolve_merged_id(&t.id);
                let title = self
                    .find_saved_track(kept_id)
                    .map(|k| k.title.to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| kept_id.to_owned());
                return Some(title);
            }
        }
        None
    }

    pub fn find_saved_track(&self, id: &str) -> Option<&Track> {
        self.liked
            .iter()
            .chain(self.local_files.iter())
            .chain(self.playlists.iter().flat_map(|p| p.tracks.iter()))
            .find(|t| t.id == id)
    }

    /// Append tracks that are not already in the playlist (a track appears once per playlist).
    /// Respects `merged_into` so merged duplicates resolve to the kept track.
    pub fn add_to_playlist(&self, id: &str, tracks: &[Track], now_ms: u64) -> Library {
        with_playlist(self, id, |p| {
            let mut next = p.tracks.clone();
            for t in tracks {
                let resolved_id = self.resolve_merged_id(&t.id);
                let effective = if resolved_id != t.id.as_str() {
                    self.find_saved_track(resolved_id)
                        .cloned()
                        .unwrap_or_else(|| Track {
                            id: resolved_id.into(),
                            ..t.clone()
                        })
                } else {
                    t.clone()
                };
                if !next.iter().any(|x| x.id == effective.id) {
                    next.push(effective);
                }
            }
            Playlist {
                tracks: next,
                updated_ms: now_ms,
                ..p.clone()
            }
        })
    }

    pub fn remove_from_playlist(&self, id: &str, track_id: &str, now_ms: u64) -> Library {
        with_playlist(self, id, |p| Playlist {
            tracks: p
                .tracks
                .iter()
                .filter(|t| t.id != track_id)
                .cloned()
                .collect(),
            updated_ms: now_ms,
            ..p.clone()
        })
    }

    /// Move the track at index `from` so that it ends up at index `to` (drag-reorder).
    /// Out-of-range indexes leave the playlist unchanged.
    pub fn move_in_playlist(&self, id: &str, from: usize, to: usize, now_ms: u64) -> Library {
        with_playlist(self, id, |p| {
            if from >= p.tracks.len() || to >= p.tracks.len() || from == to {
                return p.clone();
            }
            let mut tracks = p.tracks.clone();
            let item = tracks.remove(from);
            tracks.insert(to, item);
            Playlist {
                tracks,
                updated_ms: now_ms,
                ..p.clone()
            }
        })
    }

    pub fn is_liked(&self, track_id: &str) -> bool {
        self.liked.iter().any(|t| t.id == track_id)
    }

    /// Like the track (newest first) or remove the like if it was already liked.
    pub fn toggle_like(&self, track: &Track) -> Library {
        let liked = if self.is_liked(&track.id) {
            self.liked
                .iter()
                .filter(|t| t.id != track.id)
                .cloned()
                .collect()
        } else {
            [vec![track.clone()], self.liked.clone()].concat()
        };
        Library {
            liked,
            ..self.clone()
        }
    }

    /// Put the track at the top of the history and update unbounded `track_stats`.
    /// Radio stations and podcasts are excluded from music history and stats.
    pub fn record_play(&self, track: &Track, now_ms: u64) -> Library {
        if crate::backend::provider::is_non_music_id(&track.id) {
            return self.clone();
        }
        let earlier = self.history.iter().find(|h| h.track.id == track.id);
        let prev_plays = self
            .track_stats
            .iter()
            .find(|s| s.id == track.id)
            .map(|s| s.plays)
            .unwrap_or_else(|| earlier.map_or(0, HistoryEntry::play_count));
        let next_plays = prev_plays + 1;
        let entry = HistoryEntry {
            track: track.clone(),
            played_at_ms: now_ms,
            plays: next_plays,
            skips: earlier.map_or(0, |h| h.skips),
        };
        let history = std::iter::once(entry)
            .chain(
                self.history
                    .iter()
                    .filter(|h| h.track.id != track.id)
                    .cloned(),
            )
            .take(HISTORY_CAP)
            .collect();
        let mut track_stats = self.track_stats.clone();
        if let Some(stat) = track_stats.iter_mut().find(|s| s.id == track.id) {
            stat.plays = next_plays;
            stat.last_played_ms = stat.last_played_ms.max(now_ms);
        } else {
            track_stats.push(TrackStat {
                id: track.id.clone(),
                plays: next_plays,
                last_played_ms: now_ms,
            });
        }
        Library {
            history,
            track_stats,
            ..self.clone()
        }
    }

    /// Count a skip for the track's history entry (no entry: nothing to count against).
    pub fn record_skip(&self, track_id: &str) -> Library {
        if crate::backend::provider::is_non_music_id(track_id) {
            return self.clone();
        }
        let history = self
            .history
            .iter()
            .map(|h| HistoryEntry {
                skips: h.skips + u32::from(h.track.id == track_id),
                ..h.clone()
            })
            .collect();
        Library {
            history,
            ..self.clone()
        }
    }

    pub fn is_missing_local(&self, id: &str) -> bool {
        self.missing_local.iter().any(|m| m == id)
    }

    pub fn set_missing_local(&self, missing: Vec<Id>) -> Library {
        Library {
            missing_local: missing,
            ..self.clone()
        }
    }

    pub fn is_radio_favorite(&self, stationuuid: &str) -> bool {
        self.radio_favorites
            .iter()
            .any(|s| s.stationuuid == stationuuid)
    }

    pub fn toggle_radio_favorite(&self, station: &crate::model::RadioStation) -> Library {
        let mut favs = self.radio_favorites.clone();
        if let Some(pos) = favs
            .iter()
            .position(|s| s.stationuuid == station.stationuuid)
        {
            favs.remove(pos);
        } else {
            favs.insert(0, station.clone());
        }
        Library {
            radio_favorites: favs,
            ..self.clone()
        }
    }

    /// Count how many missing tracks exist in `local_files` and across `playlists` entries.
    pub fn missing_counts(&self) -> (usize, usize) {
        let miss: std::collections::HashSet<&str> =
            self.missing_local.iter().map(Id::as_str).collect();
        let local = self
            .local_files
            .iter()
            .filter(|t| miss.contains(t.id.as_str()))
            .count();
        let playlist_entries = self
            .playlists
            .iter()
            .flat_map(|p| p.tracks.iter())
            .filter(|t| miss.contains(t.id.as_str()))
            .count();
        (local, playlist_entries)
    }

    /// Remove tracks listed in `missing_local` from `local_files` (and optionally from `playlists`),
    /// always preserving `liked` and `track_stats`, and clear `missing_local`.
    pub fn remove_missing_tracks(&self, also_playlists: bool) -> Library {
        let miss: std::collections::HashSet<&str> =
            self.missing_local.iter().map(Id::as_str).collect();
        let playlists = if also_playlists {
            self.playlists
                .iter()
                .map(|p| Playlist {
                    tracks: p
                        .tracks
                        .iter()
                        .filter(|t| !miss.contains(t.id.as_str()))
                        .cloned()
                        .collect(),
                    ..p.clone()
                })
                .collect()
        } else {
            self.playlists.clone()
        };
        Library {
            local_files: self
                .local_files
                .iter()
                .filter(|t| !miss.contains(t.id.as_str()))
                .cloned()
                .collect(),
            local_details: self
                .local_details
                .iter()
                .filter(|d| !miss.contains(d.id.as_str()))
                .cloned()
                .collect(),
            playlists,
            missing_local: Vec::new(),
            ..self.clone()
        }
    }

    /// Relink a moved/renamed local file, preserving `old_id` across likes, playlists, and stats.
    pub fn relink_local_track(&self, old_id: &str, fresh: &Track) -> Library {
        let updated = Track {
            id: old_id.into(),
            ..fresh.clone()
        };
        let replace = |list: &[Track]| -> Vec<Track> {
            list.iter()
                .map(|t| {
                    if t.id == old_id {
                        updated.clone()
                    } else {
                        t.clone()
                    }
                })
                .collect()
        };
        Library {
            local_files: replace(&self.local_files),
            liked: replace(&self.liked),
            playlists: self
                .playlists
                .iter()
                .map(|p| Playlist {
                    tracks: replace(&p.tracks),
                    ..p.clone()
                })
                .collect(),
            missing_local: self
                .missing_local
                .iter()
                .filter(|m| *m != old_id)
                .cloned()
                .collect(),
            ..self.clone()
        }
    }

    pub fn clear_history(&self) -> Library {
        Library {
            history: vec![],
            ..self.clone()
        }
    }

    pub fn remember_search(&self, term: &str) -> Library {
        let term = term.trim();
        if term.is_empty() {
            return self.clone();
        }
        let same = |s: &str| s.to_lowercase() == term.to_lowercase();
        let searches = std::iter::once(term.to_owned())
            .chain(self.recent_searches.iter().filter(|s| !same(s)).cloned())
            .take(SEARCH_CAP)
            .collect();
        Library {
            recent_searches: searches,
            ..self.clone()
        }
    }

    pub fn forget_search(&self, term: &str) -> Library {
        Library {
            recent_searches: self
                .recent_searches
                .iter()
                .filter(|s| *s != term)
                .cloned()
                .collect(),
            ..self.clone()
        }
    }

    pub fn clear_searches(&self) -> Library {
        Library {
            recent_searches: vec![],
            ..self.clone()
        }
    }

    pub fn lyric_offset(&self, track_id: &str) -> i32 {
        self.lyric_offsets
            .iter()
            .find(|(id, _)| *id == track_id)
            .map_or(0, |(_, ms)| *ms)
    }

    /// Remember the lyrics shift of a track (0 forgets it); bounded to [`LYRIC_OFFSET_CAP`].
    pub fn set_lyric_offset(&self, track_id: &str, ms: i32) -> Library {
        let ms = ms.clamp(-LYRIC_OFFSET_MAX_MS, LYRIC_OFFSET_MAX_MS);
        let rest = self.lyric_offsets.iter().filter(|(id, _)| *id != track_id);
        let lyric_offsets = (ms != 0)
            .then(|| (Id::from(track_id), ms))
            .into_iter()
            .chain(rest.cloned())
            .take(LYRIC_OFFSET_CAP)
            .collect();
        Library {
            lyric_offsets,
            ..self.clone()
        }
    }

    pub fn set_last_queue(&self, snapshot: Option<QueueSnapshot>) -> Library {
        Library {
            last_queue: snapshot.map(cap_queue),
            ..self.clone()
        }
    }

    pub fn add_local_files(&self, tracks: &[Track]) -> Library {
        let mut files = self.local_files.clone();
        for t in tracks {
            if self.is_merged_duplicate(&t.id) {
                continue;
            }
            if !files.iter().any(|f| f.id == t.id) {
                files.push(t.clone());
            }
        }
        Library {
            local_files: files,
            ..self.clone()
        }
    }

    /// Add or refresh tracks discovered through Android storage, preserving updated metadata in
    /// likes, history and playlists and clearing their missing marker when they reappear.
    #[cfg(any(target_os = "android", test))]
    pub fn upsert_android_local(&self, tracks: &[Track], details: &[LocalTrackDetails]) -> Library {
        let tracks: Vec<Track> = tracks
            .iter()
            .map(|track| {
                if track.cover.is_some() {
                    return track.clone();
                }
                let old = self
                    .local_files
                    .iter()
                    .chain(self.liked.iter())
                    .find(|old| old.id == track.id)
                    .or_else(|| {
                        self.playlists
                            .iter()
                            .flat_map(|playlist| playlist.tracks.iter())
                            .find(|old| old.id == track.id)
                    });
                match old.and_then(|old| old.cover.clone()) {
                    Some(cover) => Track {
                        cover: Some(cover),
                        ..track.clone()
                    },
                    None => track.clone(),
                }
            })
            .collect();
        let mut next = self.refresh_local_tracks(&tracks).add_local_files(&tracks);
        let ids: std::collections::HashSet<&str> = tracks.iter().map(|t| t.id.as_str()).collect();
        next.local_details.retain(|d| !ids.contains(d.id.as_str()));
        next.local_details.extend(
            details
                .iter()
                .filter(|d| ids.contains(d.id.as_str()))
                .cloned(),
        );
        next.missing_local.retain(|id| !ids.contains(id.as_str()));
        next
    }

    /// Migrate old URI-derived local IDs only when the current Android scan proved that the old
    /// URI and a canonical location ID refer to the same storage location.
    #[cfg(any(target_os = "android", test))]
    pub fn merge_android_local_aliases(
        &self,
        fresh_tracks: &[Track],
        aliases: &[(Id, Id)],
    ) -> Library {
        use std::collections::{HashMap, HashSet};

        let mut canonical_tracks: HashMap<Id, Track> = fresh_tracks
            .iter()
            .map(|track| (track.id.clone(), track.clone()))
            .collect();
        let fresh_ids: HashSet<Id> = canonical_tracks.keys().cloned().collect();
        let mut remap = HashMap::<Id, Id>::new();

        for (legacy_id, canonical_id) in aliases {
            if legacy_id == canonical_id
                || !is_android_local_id(legacy_id)
                || !is_android_local_id(canonical_id)
                || !fresh_ids.contains(canonical_id)
                || !self.contains_local_reference(legacy_id)
            {
                continue;
            }
            let Some(target) = canonical_tracks.get_mut(canonical_id) else {
                continue;
            };
            if let Some(old) = self
                .find_saved_track(legacy_id)
                .or_else(|| {
                    self.history
                        .iter()
                        .find(|entry| entry.track.id == *legacy_id)
                        .map(|entry| &entry.track)
                })
                .or_else(|| {
                    self.last_queue
                        .as_ref()?
                        .tracks
                        .iter()
                        .find(|track| track.id == *legacy_id)
                })
            {
                preserve_missing_track_metadata(target, old);
            }
            remap
                .entry(legacy_id.clone())
                .or_insert_with(|| canonical_id.clone());
        }

        if remap.is_empty() {
            return self.clone();
        }

        let targets: Vec<Track> = canonical_tracks.into_values().collect();
        let refreshed = self.refresh_local_tracks(&targets);
        let target_by_id: HashMap<Id, Track> = targets
            .into_iter()
            .map(|track| (track.id.clone(), track))
            .collect();
        let remap_track = |track: &Track| {
            let id = remap.get(&track.id).unwrap_or(&track.id);
            target_by_id.get(id).cloned().unwrap_or_else(|| Track {
                id: id.clone(),
                ..track.clone()
            })
        };

        let mut local_seen = HashSet::new();
        let local_files = refreshed
            .local_files
            .iter()
            .map(remap_track)
            .filter(|track| local_seen.insert(track.id.clone()))
            .collect();
        let mut liked_seen = HashSet::new();
        let liked = refreshed
            .liked
            .iter()
            .map(remap_track)
            .filter(|track| liked_seen.insert(track.id.clone()))
            .collect();
        let playlists = refreshed
            .playlists
            .iter()
            .map(|playlist| crate::model::Playlist {
                tracks: playlist.tracks.iter().map(remap_track).collect(),
                ..playlist.clone()
            })
            .collect();

        let mut history = Vec::with_capacity(refreshed.history.len());
        let mut history_indices = HashMap::<Id, usize>::new();
        for entry in &refreshed.history {
            let track = remap_track(&entry.track);
            if let Some(index) = history_indices.get(&track.id).copied() {
                let existing: &mut HistoryEntry = &mut history[index];
                existing.played_at_ms = existing.played_at_ms.max(entry.played_at_ms);
                existing.plays = existing.plays.saturating_add(entry.play_count());
                existing.skips = existing.skips.saturating_add(entry.skips);
            } else {
                history_indices.insert(track.id.clone(), history.len());
                history.push(HistoryEntry {
                    track,
                    plays: entry.play_count(),
                    ..entry.clone()
                });
            }
        }
        history.truncate(HISTORY_CAP);

        let mut track_stats = Vec::with_capacity(refreshed.track_stats.len());
        let mut stats_indices = HashMap::<Id, usize>::new();
        for stat in &refreshed.track_stats {
            let id = remap.get(&stat.id).unwrap_or(&stat.id).clone();
            if let Some(index) = stats_indices.get(&id).copied() {
                let existing: &mut TrackStat = &mut track_stats[index];
                existing.plays = existing.plays.saturating_add(stat.plays);
                existing.last_played_ms = existing.last_played_ms.max(stat.last_played_ms);
            } else {
                stats_indices.insert(id.clone(), track_stats.len());
                track_stats.push(TrackStat { id, ..stat.clone() });
            }
        }

        let canonical_ids: HashSet<Id> = target_by_id.keys().cloned().collect();
        let mut missing_seen = HashSet::new();
        let missing_local = refreshed
            .missing_local
            .iter()
            .filter(|id| !remap.contains_key(*id) && !canonical_ids.contains(*id))
            .filter(|id| missing_seen.insert((*id).clone()))
            .cloned()
            .collect();
        let mut local_details: Vec<LocalTrackDetails> = refreshed
            .local_details
            .iter()
            .filter(|detail| !remap.contains_key(&detail.id))
            .cloned()
            .collect();
        for detail in &refreshed.local_details {
            let Some(canonical_id) = remap.get(&detail.id) else {
                continue;
            };
            if let Some(canonical_detail) = local_details
                .iter_mut()
                .find(|candidate| candidate.id == *canonical_id)
            {
                preserve_missing_local_details(canonical_detail, detail);
            }
        }
        let mut lyric_offsets = Vec::with_capacity(refreshed.lyric_offsets.len());
        let mut lyric_seen = HashSet::new();
        for (id, offset) in &refreshed.lyric_offsets {
            let target = remap.get(id).unwrap_or(id).clone();
            if lyric_seen.insert(target.clone()) {
                lyric_offsets.push((target, *offset));
            }
        }
        let last_queue = refreshed.last_queue.as_ref().map(|snapshot| {
            let tracks = snapshot.tracks.iter().map(remap_track).collect();
            QueueSnapshot {
                tracks,
                ..snapshot.clone()
            }
        });

        let mut merged_into = refreshed.merged_into.clone();
        for (_duplicate, target) in &mut merged_into {
            if let Some(canonical) = remap.get(target) {
                *target = canonical.clone();
            }
        }
        for (legacy_id, canonical_id) in remap {
            if let Some(existing) = merged_into.iter_mut().find(|(id, _)| id == &legacy_id) {
                existing.1 = canonical_id;
            } else {
                merged_into.push((legacy_id, canonical_id));
            }
        }

        Library {
            local_files,
            liked,
            playlists,
            history,
            track_stats,
            missing_local,
            local_details,
            lyric_offsets,
            last_queue,
            merged_into,
            ..refreshed
        }
    }

    #[cfg(any(target_os = "android", test))]
    fn contains_local_reference(&self, id: &str) -> bool {
        self.find_saved_track(id).is_some()
            || self.local_details.iter().any(|detail| detail.id == id)
            || self.missing_local.iter().any(|missing| missing == id)
            || self.track_stats.iter().any(|stat| stat.id == id)
            || self
                .last_queue
                .as_ref()
                .is_some_and(|queue| queue.tracks.iter().any(|track| track.id == id))
            || self
                .lyric_offsets
                .iter()
                .any(|(track_id, _)| track_id == id)
    }

    /// Reconcile only the source groups that completed successfully. Permission denial must never
    /// make an entire MediaStore collection appear missing.
    #[cfg(any(target_os = "android", test))]
    pub fn reconcile_android_sources(
        &self,
        seen: &std::collections::HashSet<Id>,
        scanned_groups: &[String],
    ) -> Library {
        let mut missing: std::collections::HashSet<Id> =
            self.missing_local.iter().cloned().collect();
        for detail in &self.local_details {
            if scanned_groups.contains(&detail.source_group) {
                if seen.contains(&detail.id) {
                    missing.remove(&detail.id);
                } else {
                    missing.insert(detail.id.clone());
                }
            }
        }
        Library {
            missing_local: missing.into_iter().collect(),
            ..self.clone()
        }
    }

    /// Replace the stored copies of these local tracks (new tags) wherever they appear: the local
    /// list, likes, playlists and history.
    pub fn refresh_local_tracks(&self, fresh: &[Track]) -> Library {
        let pick = |t: &Track| {
            fresh
                .iter()
                .find(|f| f.id == t.id)
                .cloned()
                .unwrap_or_else(|| t.clone())
        };
        Library {
            local_files: self.local_files.iter().map(pick).collect(),
            liked: self.liked.iter().map(pick).collect(),
            playlists: self
                .playlists
                .iter()
                .map(|p| crate::model::Playlist {
                    tracks: p.tracks.iter().map(pick).collect(),
                    ..p.clone()
                })
                .collect(),
            history: self
                .history
                .iter()
                .map(|h| HistoryEntry {
                    track: pick(&h.track),
                    ..h.clone()
                })
                .collect(),
            ..self.clone()
        }
    }

    pub fn remove_local_file(&self, track_id: &str) -> Library {
        Library {
            local_files: self
                .local_files
                .iter()
                .filter(|t| t.id != track_id)
                .cloned()
                .collect(),
            local_details: self
                .local_details
                .iter()
                .filter(|d| d.id != track_id)
                .cloned()
                .collect(),
            ..self.clone()
        }
    }
}

#[cfg(any(target_os = "android", test))]
fn is_android_local_id(id: &str) -> bool {
    id.strip_prefix("local-android-").is_some_and(|suffix| {
        suffix.len() == 32 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
    })
}

#[cfg(any(target_os = "android", test))]
fn preserve_missing_track_metadata(target: &mut Track, old: &Track) {
    if target.title.trim().is_empty() {
        target.title = old.title.clone();
    }
    if target.artists.is_empty() {
        target.artists = old.artists.clone();
    }
    if target.album.is_none() {
        target.album = old.album.clone();
    }
    if target.duration_ms == 0 {
        target.duration_ms = old.duration_ms;
    }
    if target.cover.is_none() {
        target.cover = old.cover.clone();
    }
    if target.license.is_none() {
        target.license = old.license.clone();
    }
    target.explicit |= old.explicit;
}

#[cfg(any(target_os = "android", test))]
fn preserve_missing_local_details(target: &mut LocalTrackDetails, old: &LocalTrackDetails) {
    if target.genre.is_none() {
        target.genre = old.genre.clone();
    }
    if target.track_number.is_none() {
        target.track_number = old.track_number;
    }
    if target.year.is_none() {
        target.year = old.year;
    }
    if target.folder.is_none() {
        target.folder = old.folder.clone();
    }
    if target.size_bytes == 0 {
        target.size_bytes = old.size_bytes;
    }
    if target.modified_ms == 0 {
        target.modified_ms = old.modified_ms;
    }
}

/// Fresh random id for a user playlist.
pub fn new_id() -> Id {
    uuid::Uuid::new_v4().to_string().into()
}

/// Unix time in milliseconds.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

// Local-only tests (see build.rs); `include!` keeps rustfmt from looking for the file.
#[cfg(all(test, private_tests))]
mod skip_tests {
    include!("library_skip_tests.rs");
}

// Local-only tests (see build.rs).
#[cfg(all(test, private_tests))]
mod offset_tests {
    include!("library_offset_tests.rs");
}

#[cfg(test)]
mod ia_persistence_tests {
    use super::*;
    use crate::store::{backup, versioned::Store, Settings};

    #[test]
    fn track_ia_source_survives_library_playlist_and_backup_round_trips() {
        let track = Track {
            id: "ia-h-0123456789abcdef01234567".into(),
            title: "Long Live Track".into(),
            ia_source: Some((
                "gd1977-05-08.shure".into(),
                "very_long_live_recording_filename_1234567890.mp3".into(),
            )),
            ..Default::default()
        };
        let dir = std::env::temp_dir().join(format!("wt-lib-ia-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let store = Store::<Library>::open(&dir);
        let pid = new_id();
        store
            .update(|l| {
                l.toggle_like(&track)
                    .create_playlist(&pid, "Live Shows", 100)
                    .add_to_playlist(&pid, std::slice::from_ref(&track), 100)
            })
            .unwrap();
        store.flush().unwrap();

        // Reload library.json from disk and verify liked + playlist track keep ia_source.
        let reloaded = Store::<Library>::open(&dir);
        let lib = reloaded.get();
        assert_eq!(lib.liked[0].ia_source, track.ia_source);
        assert_eq!(lib.playlists[0].tracks[0].ia_source, track.ia_source);

        // Verify backup/restore round-trip preserves ia_source.
        let bytes =
            serde_json::to_vec(&backup::to_backup(&Settings::default(), &lib, 200)).unwrap();
        let (_s, restored) = backup::from_backup(&bytes).unwrap();
        assert_eq!(restored.liked[0].ia_source, track.ia_source);
        assert_eq!(restored.playlists[0].tracks[0].ia_source, track.ia_source);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn playlist_fx_preset_round_trips_and_old_playlists_load() {
        let legacy: Playlist = serde_json::from_str(
            r#"{"id":"p1","name":"Old","tracks":[],"created_ms":1,"updated_ms":1}"#,
        )
        .unwrap();
        assert_eq!(legacy.fx_preset, None);

        let lib = Library::default().create_playlist("p2", "Chill", 10);
        let preset = crate::model::PlaylistFxPreset {
            bass: 5,
            level: true,
            ..Default::default()
        };
        let updated = lib.set_playlist_fx_preset("p2", Some(preset.clone()), 20);
        let json = serde_json::to_string(&updated).unwrap();
        let back: Library = serde_json::from_str(&json).unwrap();
        assert_eq!(back.playlist("p2").unwrap().fx_preset, Some(preset));
    }

    #[test]
    fn create_rename_move_and_delete_folder_preserves_playlists_and_backup() {
        let mut lib = Library::default()
            .create_playlist("p1", "Morning", 10)
            .create_playlist("p2", "Night", 11)
            .create_folder("f1", "Moods", 12);
        assert_eq!(lib.folders.len(), 1);
        assert_eq!(lib.folder("f1").unwrap().name.as_str(), "Moods");

        lib = lib
            .rename_folder("f1", "Vibes", 15)
            .move_playlist_to_folder("p1", Some("f1"), 16);
        assert_eq!(lib.folder("f1").unwrap().name.as_str(), "Vibes");
        assert_eq!(lib.playlist("p1").unwrap().folder_id.as_deref(), Some("f1"));
        assert_eq!(lib.playlist("p2").unwrap().folder_id, None);

        // Backup/restore preserves folders and playlist folder_id.
        let bytes =
            serde_json::to_vec(&backup::to_backup(&Settings::default(), &lib, 200)).unwrap();
        let (_s, restored) = backup::from_backup(&bytes).unwrap();
        assert_eq!(restored.folders, lib.folders);
        assert_eq!(
            restored.playlist("p1").unwrap().folder_id.as_deref(),
            Some("f1")
        );

        // Deleting the folder ungroups p1 without deleting it.
        let after_del = restored.delete_folder("f1", 25);
        assert!(after_del.folders.is_empty());
        assert_eq!(after_del.playlists.len(), 2);
        assert_eq!(after_del.playlist("p1").unwrap().folder_id, None);
    }

    #[test]
    fn record_play_updates_track_stats_beyond_history_cap_and_survives_backup() {
        let mut lib = Library::default();
        for i in 0..205u32 {
            let t = Track {
                id: format!("yt-{i:08}").into(),
                title: format!("Song {i}").into(),
                ..Default::default()
            };
            lib = lib.record_play(&t, 1_000 + u64::from(i));
        }
        assert_eq!(lib.history.len(), HISTORY_CAP);
        assert_eq!(lib.track_stats.len(), 205);
        let oldest = lib
            .track_stats
            .iter()
            .find(|s| s.id == "yt-00000000")
            .unwrap();
        assert_eq!(oldest.plays, 1);
        assert_eq!(oldest.last_played_ms, 1_000);

        let sp = SmartPlaylist {
            id: "sp-1".into(),
            name: "Top Played".into(),
            rules: vec![crate::model::SmartRule::Liked { value: true }],
            match_all: true,
            sort: None,
            limit: Some(25),
            created_ms: 10,
            updated_ms: 10,
            fx_preset: None,
        };
        lib = lib.create_smart_playlist(sp.clone());
        let bytes =
            serde_json::to_vec(&backup::to_backup(&Settings::default(), &lib, 500)).unwrap();
        let (_s, restored) = backup::from_backup(&bytes).unwrap();
        assert_eq!(restored.track_stats.len(), 205);
        assert_eq!(restored.smart_playlist("sp-1"), Some(&sp));
    }

    #[test]
    fn android_upsert_updates_playlist_metadata_preserves_cached_art_and_clears_missing() {
        let cover = crate::model::Cover {
            url: "owcover:0123456789abcdef".into(),
            width: 320,
            height: 320,
        };
        let old = Track {
            id: "local-android-one".into(),
            title: "Old title".into(),
            cover: Some(cover.clone()),
            ..Default::default()
        };
        let lib = Library::default()
            .add_local_files(std::slice::from_ref(&old))
            .create_playlist("p-local", "Saved", 1)
            .add_to_playlist("p-local", std::slice::from_ref(&old), 2)
            .set_missing_local(vec![old.id.clone()]);
        let fresh = Track {
            title: "New title".into(),
            ..old.clone()
        };
        let detail = LocalTrackDetails {
            id: old.id.clone(),
            genre: Some("Jazz".into()),
            track_number: Some(4),
            source: LocalSource::SafFolder,
            ..Default::default()
        };
        let updated = lib.upsert_android_local(&[fresh], std::slice::from_ref(&detail));
        assert_eq!(updated.local_files.len(), 1);
        assert_eq!(updated.local_files[0].title.as_str(), "New title");
        assert_eq!(updated.local_files[0].cover, Some(cover));
        assert_eq!(updated.playlists[0].tracks[0].title.as_str(), "New title");
        assert_eq!(updated.local_details, [detail]);
        assert!(!updated.is_missing_local("local-android-one"));
    }

    #[test]
    fn reconciliation_marks_only_successfully_scanned_sources_missing() {
        let media = LocalTrackDetails {
            id: "local-media".into(),
            source_group: "media_store".into(),
            source: LocalSource::MediaStore,
            ..Default::default()
        };
        let saf = LocalTrackDetails {
            id: "local-saf".into(),
            source_group: "saf-tree-a".into(),
            source: LocalSource::SafFolder,
            ..Default::default()
        };
        let lib = Library {
            local_details: vec![media.clone(), saf.clone()],
            ..Default::default()
        };
        let seen = std::collections::HashSet::from([saf.id.clone()]);
        let next = lib.reconcile_android_sources(&seen, &["saf-tree-a".into()]);
        assert!(!next.is_missing_local("local-media"));
        assert!(!next.is_missing_local("local-saf"));

        let next = next.reconcile_android_sources(&seen, &["media_store".into()]);
        assert!(next.is_missing_local("local-media"));
        assert!(!next.is_missing_local("local-saf"));
    }

    #[test]
    fn android_location_alias_migration_repairs_existing_references_without_dropping_missing_tracks(
    ) {
        use crate::player::queue::{QueueSnapshot, Repeat};

        let old_id: Id = format!("local-android-{}", "1".repeat(32)).into();
        let canonical_id: Id = format!("local-android-{}", "2".repeat(32)).into();
        let unrelated_missing_id: Id = format!("local-android-{}", "3".repeat(32)).into();
        let cover = crate::model::Cover {
            url: "owcover:0123456789abcdef".into(),
            width: 320,
            height: 320,
        };
        let old = Track {
            id: old_id.clone(),
            title: "Legacy title".into(),
            artists: vec![crate::model::ArtistRef {
                id: "artist".into(),
                name: "Whytify QA".into(),
            }],
            cover: Some(cover.clone()),
            duration_ms: 5_200,
            ..Default::default()
        };
        let canonical = Track {
            id: canonical_id.clone(),
            title: "Current title".into(),
            ..Default::default()
        };
        let unrelated_missing = Track {
            id: unrelated_missing_id.clone(),
            title: "Actually missing".into(),
            ..Default::default()
        };
        let playlist = Library::default()
            .create_playlist("p-local", "Saved", 1)
            .add_to_playlist("p-local", std::slice::from_ref(&old), 2);
        let lib = Library {
            local_files: vec![old.clone(), canonical.clone(), unrelated_missing.clone()],
            liked: vec![old.clone(), canonical.clone()],
            playlists: playlist.playlists,
            history: vec![
                HistoryEntry {
                    track: old.clone(),
                    played_at_ms: 10,
                    plays: 2,
                    skips: 1,
                },
                HistoryEntry {
                    track: canonical.clone(),
                    played_at_ms: 20,
                    plays: 3,
                    skips: 2,
                },
            ],
            track_stats: vec![
                TrackStat {
                    id: old_id.clone(),
                    plays: 4,
                    last_played_ms: 10,
                },
                TrackStat {
                    id: canonical_id.clone(),
                    plays: 5,
                    last_played_ms: 20,
                },
            ],
            local_details: vec![
                LocalTrackDetails {
                    id: old_id.clone(),
                    source_group: "old-tree".into(),
                    genre: Some("Jazz".into()),
                    folder: Some("Music/Jazz".into()),
                    ..Default::default()
                },
                LocalTrackDetails {
                    id: canonical_id.clone(),
                    source_group: "media_store".into(),
                    folder: Some("Music".into()),
                    ..Default::default()
                },
            ],
            missing_local: vec![old_id.clone(), unrelated_missing_id.clone()],
            lyric_offsets: vec![(old_id.clone(), 125), (canonical_id.clone(), 250)],
            last_queue: Some(QueueSnapshot {
                tracks: vec![old.clone(), canonical.clone()],
                current: Some(1),
                repeat: Repeat::All,
                shuffle: true,
                position_ms: 1_500,
            }),
            ..Default::default()
        };
        let fresh = Track {
            cover: None,
            ..canonical.clone()
        };
        let fresh_details = LocalTrackDetails {
            id: canonical_id.clone(),
            source_group: "media_store".into(),
            folder: Some("Music".into()),
            ..Default::default()
        };
        let updated = lib
            .upsert_android_local(
                std::slice::from_ref(&fresh),
                std::slice::from_ref(&fresh_details),
            )
            .merge_android_local_aliases(
                std::slice::from_ref(&fresh),
                &[(old_id.clone(), canonical_id.clone())],
            );

        assert_eq!(updated.local_files.len(), 2);
        assert_eq!(updated.local_files[0].id, canonical_id);
        assert!(updated
            .local_files
            .iter()
            .any(|track| track.id == unrelated_missing_id));
        assert_eq!(updated.liked.len(), 1);
        assert_eq!(updated.liked[0].id, canonical_id);
        assert_eq!(updated.playlists[0].tracks[0].id, canonical_id);
        assert_eq!(updated.playlists[0].tracks[0].cover, Some(cover.clone()));
        assert_eq!(updated.history.len(), 1);
        assert_eq!(updated.history[0].track.id, canonical_id);
        assert_eq!(updated.history[0].plays, 5);
        assert_eq!(updated.history[0].skips, 3);
        assert_eq!(updated.track_stats.len(), 1);
        assert_eq!(updated.track_stats[0].id, canonical_id);
        assert_eq!(updated.track_stats[0].plays, 9);
        assert_eq!(updated.local_details.len(), 1);
        assert_eq!(updated.local_details[0].genre.as_deref(), Some("Jazz"));
        assert!(!updated.is_missing_local(&old_id));
        assert!(updated.is_missing_local(&unrelated_missing_id));
        assert_eq!(updated.lyric_offsets, [(canonical_id.clone(), 125)]);
        let queue = updated.last_queue.as_ref().unwrap();
        assert_eq!(queue.tracks[0].id, canonical_id);
        assert_eq!(queue.tracks[1].id, canonical_id);
        assert_eq!(queue.current, Some(1));
        assert_eq!(queue.position_ms, 1_500);
        assert_eq!(updated.resolve_merged_id(&old_id), canonical_id.as_str());

        let repeated = updated
            .merge_android_local_aliases(std::slice::from_ref(&fresh), &[(old_id, canonical_id)]);
        assert_eq!(repeated.local_files, updated.local_files);
        assert_eq!(repeated.liked, updated.liked);
        assert_eq!(repeated.playlists, updated.playlists);
        assert_eq!(repeated.history, updated.history);
        assert_eq!(repeated.track_stats, updated.track_stats);
        assert_eq!(repeated.missing_local, updated.missing_local);
        assert_eq!(repeated.local_details, updated.local_details);
        assert_eq!(repeated.lyric_offsets, updated.lyric_offsets);
        assert_eq!(repeated.last_queue, updated.last_queue);
        assert_eq!(repeated.merged_into, updated.merged_into);
    }

    #[test]
    fn android_alias_migration_preserves_distinct_same_artist_track_and_requires_scanned_target() {
        let old_id: Id = format!("local-android-{}", "4".repeat(32)).into();
        let unrelated_id: Id = format!("local-android-{}", "5".repeat(32)).into();
        let fresh_id: Id = format!("local-android-{}", "6".repeat(32)).into();
        let old = Track {
            id: old_id.clone(),
            title: "Same artist".into(),
            ..Default::default()
        };
        let distinct = Track {
            id: unrelated_id.clone(),
            title: "Same artist".into(),
            ..Default::default()
        };
        let fresh = Track {
            id: fresh_id.clone(),
            title: "Same artist".into(),
            ..Default::default()
        };
        let lib = Library {
            local_files: vec![old.clone(), distinct.clone()],
            missing_local: vec![unrelated_id.clone()],
            ..Default::default()
        };
        let upserted = lib.upsert_android_local(std::slice::from_ref(&fresh), &[]);
        let invalid = upserted.merge_android_local_aliases(
            std::slice::from_ref(&fresh),
            &[(old_id.clone(), unrelated_id.clone())],
        );
        assert_eq!(invalid.local_files.len(), 3);
        assert!(invalid.local_files.iter().any(|track| track.id == old_id));

        let next = upserted.merge_android_local_aliases(
            std::slice::from_ref(&fresh),
            &[(old_id.clone(), fresh_id.clone())],
        );
        assert_eq!(next.local_files.len(), 2);
        assert!(!next.local_files.iter().any(|track| track.id == old_id));
        assert!(next
            .local_files
            .iter()
            .any(|track| track.id == unrelated_id));
        assert!(next.local_files.iter().any(|track| track.id == fresh_id));
        assert!(next.is_missing_local(&unrelated_id));
    }
}
