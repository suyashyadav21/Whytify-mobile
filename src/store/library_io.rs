//! Reading and writing `library.json`: item-by-item salvage of damaged files, the v0 migration, the
//! separate `last-queue.json` and the caps applied after loading.
use super::library::{
    HistoryEntry, Library, LocalTrackDetails, HISTORY_CAP, LAST_QUEUE_FILE, QUEUE_PERSIST_CAP,
    SEARCH_CAP,
};
use super::persist::{self, Read};
use super::versioned::{LoadReport, Sidecar, Versioned};
use crate::{
    model::{Id, Playlist, PlaylistFolder, SmartPlaylist, Track, TrackStat},
    player::queue::QueueSnapshot,
};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::Value;
use std::path::Path;

/// A damaged queue snapshot must not cost the user their playlists: drop it instead.
pub(super) fn lenient_queue<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<QueueSnapshot>, D::Error> {
    Ok(QueueSnapshot::deserialize(Value::deserialize(d)?).ok())
}

/// Keep at most [`QUEUE_PERSIST_CAP`] entries, as a window that contains the current one.
pub fn cap_queue(snapshot: QueueSnapshot) -> QueueSnapshot {
    let len = snapshot.tracks.len();
    if len <= QUEUE_PERSIST_CAP {
        return snapshot;
    }
    let current = snapshot.current.unwrap_or(0).min(len - 1);
    let start = current
        .saturating_sub(QUEUE_PERSIST_CAP / 5)
        .min(len - QUEUE_PERSIST_CAP);
    QueueSnapshot {
        tracks: snapshot.tracks[start..start + QUEUE_PERSIST_CAP].to_vec(),
        current: snapshot
            .current
            .map(|c| c.saturating_sub(start).min(QUEUE_PERSIST_CAP - 1)),
        ..snapshot
    }
}

/// Decode `value` item by item; undecodable items go to `dropped`.
fn salvage_items<T: DeserializeOwned>(
    value: Option<&Value>,
    dropped: &mut Vec<Value>,
    keep: impl Fn(&T) -> bool,
) -> Vec<T> {
    match value {
        None | Some(Value::Null) => vec![],
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|raw| match serde_json::from_value::<T>(raw.clone()) {
                Ok(item) if keep(&item) => Some(item),
                _ => {
                    dropped.push(raw.clone());
                    None
                }
            })
            .collect(),
        Some(other) => {
            dropped.push(other.clone());
            vec![]
        }
    }
}

fn has_id(t: &Track) -> bool {
    !t.id.is_empty()
}

fn salvage_playlists(value: Option<&Value>, dropped: &mut Vec<Value>) -> Vec<Playlist> {
    let Some(Value::Array(items)) = value else {
        return salvage_items(value, dropped, |_: &Playlist| true);
    };
    items
        .iter()
        .filter_map(|raw| {
            if let Ok(p) = serde_json::from_value::<Playlist>(raw.clone()) {
                return Some(p);
            }
            // Keep the playlist itself when only some of its tracks are bad.
            let o = raw.as_object()?;
            let id = o
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let Some(id) = id else {
                dropped.push(raw.clone());
                return None;
            };
            let text = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or_default();
            let num = |k: &str| o.get(k).and_then(Value::as_u64).unwrap_or_default();
            Some(Playlist {
                id: id.into(),
                name: text("name").into(),
                tracks: salvage_items(o.get("tracks"), dropped, has_id),
                created_ms: num("created_ms"),
                updated_ms: num("updated_ms"),
                cover: Some(text("cover").to_owned()).filter(|c| !c.is_empty()),
                fx_preset: o
                    .get("fx_preset")
                    .and_then(|v| serde_json::from_value(v.clone()).ok()),
                folder_id: o
                    .get("folder_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(Into::into),
            })
        })
        .collect()
}

impl Versioned for Library {
    const FILE: &'static str = "library.json";
    const VERSION: u32 = 7;

    /// v0 files called the liked list `likes` and the history `recent`.
    /// v1 files predate `folders` and `Playlist.folder_id`.
    /// v2 files predate `smart_playlists` and `track_stats` (seeded from `history`).
    /// v3 files predate `merged_into`.
    /// v4 files predate `missing_local`.
    fn migrate(mut doc: Value, from: u32) -> Value {
        let Some(o) = doc.as_object_mut() else {
            return doc;
        };
        if from == 0 {
            for (old, new) in [("likes", "liked"), ("recent", "history")] {
                if let Some(v) = o.remove(old) {
                    o.entry(new).or_insert(v);
                }
            }
        }
        if from <= 1 {
            o.entry("folders").or_insert(Value::Array(Vec::new()));
        }
        if from <= 2 {
            o.entry("smart_playlists")
                .or_insert(Value::Array(Vec::new()));
            let seeded: Vec<Value> = o
                .get("history")
                .and_then(Value::as_array)
                .map(|hist| {
                    hist.iter()
                        .filter_map(|h| {
                            let id = h.get("track")?.get("id")?.as_str()?;
                            if id.is_empty() {
                                return None;
                            }
                            let plays = h.get("plays").and_then(Value::as_u64).unwrap_or(0).max(1);
                            let last_played_ms =
                                h.get("played_at_ms").and_then(Value::as_u64).unwrap_or(0);
                            Some(serde_json::json!({
                                "id": id,
                                "plays": plays,
                                "last_played_ms": last_played_ms,
                            }))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let missing_stats = o
                .get("track_stats")
                .and_then(Value::as_array)
                .is_none_or(Vec::is_empty);
            if missing_stats {
                o.insert("track_stats".into(), Value::Array(seeded));
            }
        }
        if from <= 3 {
            o.entry("merged_into").or_insert(Value::Array(Vec::new()));
        }
        if from <= 4 {
            o.entry("missing_local").or_insert(Value::Array(Vec::new()));
        }
        if from <= 5 {
            o.entry("radio_favorites")
                .or_insert(Value::Array(Vec::new()));
        }
        if from <= 6 {
            o.entry("local_details").or_insert(Value::Array(Vec::new()));
        }
        doc
    }

    /// One bad playlist, track, like or history entry must not cost the user everything else.
    fn salvage(doc: &Value, dropped: &mut Vec<Value>) -> Option<Self> {
        let o = doc.as_object()?;
        let history: Vec<HistoryEntry> =
            salvage_items(o.get("history"), dropped, |h: &HistoryEntry| {
                has_id(&h.track)
            });
        let mut track_stats = salvage_items(o.get("track_stats"), dropped, |s: &TrackStat| {
            !s.id.is_empty()
        });
        if track_stats.is_empty() && !history.is_empty() {
            track_stats = history
                .iter()
                .map(|h| TrackStat {
                    id: h.track.id.clone(),
                    plays: h.play_count(),
                    last_played_ms: h.played_at_ms,
                })
                .collect();
        }
        Some(Self {
            playlists: salvage_playlists(o.get("playlists"), dropped),
            folders: salvage_items(o.get("folders"), dropped, |f: &PlaylistFolder| {
                !f.id.is_empty()
            }),
            smart_playlists: salvage_items(
                o.get("smart_playlists"),
                dropped,
                |s: &SmartPlaylist| !s.id.is_empty(),
            ),
            liked: salvage_items(o.get("liked"), dropped, has_id),
            history,
            track_stats,
            merged_into: salvage_items(o.get("merged_into"), dropped, |(dup, kept): &(Id, Id)| {
                !dup.is_empty() && !kept.is_empty()
            }),
            missing_local: salvage_items(o.get("missing_local"), dropped, |id: &Id| !id.is_empty()),
            radio_favorites: salvage_items(
                o.get("radio_favorites"),
                dropped,
                |s: &crate::model::RadioStation| !s.stationuuid.is_empty(),
            ),
            recent_searches: salvage_items(o.get("recent_searches"), dropped, |_: &String| true),
            last_queue: o
                .get("last_queue")
                .and_then(|v| QueueSnapshot::deserialize(v).ok()),
            local_files: salvage_items(o.get("local_files"), dropped, has_id),
            local_details: salvage_items(
                o.get("local_details"),
                dropped,
                |d: &LocalTrackDetails| !d.id.is_empty(),
            ),
            lyric_offsets: salvage_items(o.get("lyric_offsets"), dropped, |_: &(Id, i32)| true),
        })
    }

    fn sidecars(&self) -> Vec<Sidecar> {
        vec![Sidecar {
            file: LAST_QUEUE_FILE,
            value: self
                .last_queue
                .as_ref()
                .and_then(|q| serde_json::to_value(q).ok()),
        }]
    }

    /// `last-queue.json` wins over the old `last_queue` field of `library.json` (migration).
    fn with_sidecars(self, dir: &Path, report: &mut LoadReport) -> Self {
        match persist::read_json(dir, LAST_QUEUE_FILE) {
            Read::Value(v) => Self {
                last_queue: QueueSnapshot::deserialize(v).ok(),
                ..self
            },
            Read::Unreadable { .. } => {
                // Writing would replace a queue we could not read.
                report.read_only = true;
                self
            }
            Read::Missing | Read::Corrupt { .. } => self,
        }
    }

    fn sanitize(mut self) -> Self {
        let folder_ids: std::collections::HashSet<&str> =
            self.folders.iter().map(|f| f.id.as_str()).collect();
        for p in &mut self.playlists {
            if let Some(fid) = &p.folder_id {
                if !folder_ids.contains(fid.as_str()) {
                    p.folder_id = None;
                }
            }
        }
        self.last_queue = self.last_queue.map(cap_queue);
        self.history.truncate(HISTORY_CAP);
        self.recent_searches.truncate(SEARCH_CAP);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn v1_library_migrates_to_v2_with_empty_folders_and_preserves_fields() {
        let dir = std::env::temp_dir().join(format!("wt-lib-v2-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("library.json"),
            br#"{"version":1,"playlists":[{"id":"p1","name":"Chill","tracks":[{"id":"ia-x","title":"Song","artists":[],"duration_ms":1000,"license":"cc0","ia_source":["ident","file.mp3"]}],"created_ms":1,"updated_ms":2,"fx_preset":{"bass":4}}],"liked":[],"history":[],"recent_searches":[],"local_files":[],"lyric_offsets":[]}"#,
        )
        .unwrap();
        let lib = Store::<Library>::open(&dir).get();
        assert!(lib.folders.is_empty());
        assert_eq!(lib.playlists.len(), 1);
        assert_eq!(lib.playlists[0].folder_id, None);
        assert_eq!(lib.playlists[0].fx_preset.as_ref().unwrap().bass, 4);
        assert_eq!(lib.playlists[0].tracks[0].license.as_deref(), Some("cc0"));
        assert!(lib.playlists[0].tracks[0].ia_source.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn v2_library_migrates_to_v3_seeding_track_stats_from_history() {
        let dir = std::env::temp_dir().join(format!("wt-lib-v3-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("library.json"),
            br#"{"version":2,"folders":[{"id":"f1","name":"Favs","created_ms":1,"updated_ms":1}],"playlists":[{"id":"p1","name":"Chill","tracks":[],"created_ms":1,"updated_ms":2,"folder_id":"f1"}],"liked":[],"history":[{"track":{"id":"yt-1","title":"One","artists":[],"duration_ms":1000},"played_at_ms":999000,"plays":4,"skips":1}],"recent_searches":[],"local_files":[],"lyric_offsets":[]}"#,
        )
        .unwrap();
        let lib = Store::<Library>::open(&dir).get();
        assert!(lib.smart_playlists.is_empty());
        assert_eq!(lib.track_stats.len(), 1);
        assert_eq!(lib.track_stats[0].id.as_str(), "yt-1");
        assert_eq!(lib.track_stats[0].plays, 4);
        assert_eq!(lib.track_stats[0].last_played_ms, 999_000);
        assert_eq!(lib.folders.len(), 1);
        assert_eq!(lib.playlists[0].folder_id.as_deref(), Some("f1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn v3_library_migrates_to_v4_with_empty_merged_into() {
        let dir = std::env::temp_dir().join(format!("wt-lib-v4-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("library.json"),
            br#"{"version":3,"folders":[],"smart_playlists":[],"playlists":[],"liked":[],"history":[],"track_stats":[],"recent_searches":[],"local_files":[],"lyric_offsets":[]}"#,
        )
        .unwrap();
        let lib = Store::<Library>::open(&dir).get();
        assert!(lib.merged_into.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn v4_library_migrates_to_v5_with_empty_missing_local() {
        let dir = std::env::temp_dir().join(format!("wt-lib-v5-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("library.json"),
            br#"{"version":4,"folders":[],"smart_playlists":[],"playlists":[],"liked":[],"history":[],"track_stats":[],"merged_into":[],"recent_searches":[],"local_files":[],"lyric_offsets":[]}"#,
        )
        .unwrap();
        let lib = Store::<Library>::open(&dir).get();
        assert!(lib.missing_local.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn v5_library_migrates_to_v6_with_empty_radio_favorites() {
        let dir = std::env::temp_dir().join(format!("wt-lib-v6-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("library.json"),
            br#"{"version":5,"folders":[],"smart_playlists":[],"playlists":[],"liked":[],"history":[],"track_stats":[],"merged_into":[],"missing_local":[],"recent_searches":[],"local_files":[],"lyric_offsets":[]}"#,
        )
        .unwrap();
        let lib = Store::<Library>::open(&dir).get();
        assert!(lib.radio_favorites.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn v6_library_migrates_and_preserves_android_local_details() {
        let dir = std::env::temp_dir().join(format!("wt-lib-v7-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("library.json"),
            br#"{"version":6,"playlists":[],"folders":[],"smart_playlists":[],"liked":[],"history":[],"track_stats":[],"merged_into":[],"missing_local":[],"radio_favorites":[],"recent_searches":[],"local_files":[],"local_details":[{"id":"local-android-a","source_group":"tree-a","genre":"Jazz","track_number":2,"year":2020,"folder":"Music/Jazz","source":"saf_folder"}],"lyric_offsets":[]}"#,
        )
        .unwrap();
        let lib = Store::<Library>::open(&dir).get();
        assert_eq!(lib.local_details.len(), 1);
        assert_eq!(lib.local_details[0].source_group, "tree-a");
        assert_eq!(lib.local_details[0].genre.as_deref(), Some("Jazz"));
        assert_eq!(
            lib.local_details[0].source,
            super::super::library::LocalSource::SafFolder
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
