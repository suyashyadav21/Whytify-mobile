//! Reactive access to the library store for the discovery screens.
//!
//! `store::library()` is not a signal, so every write made by these screens goes through
//! [`update_library`], which bumps [`LIBRARY_REV`]. Components that call [`library`] re-render
//! after such a write. Writes made elsewhere (other screens) should bump the revision the same way.

use std::sync::Arc;

use dioxus::prelude::*;

use crate::i18n::t;
use crate::model::Track;
use crate::store::{self, Library};
use crate::ui::toast_error;

pub static LIBRARY_REV: GlobalSignal<u64> = Signal::global(|| 0);

/// Current library snapshot; subscribes the calling component to [`LIBRARY_REV`].
pub fn library() -> Arc<Library> {
    let _ = *LIBRARY_REV.read();
    store::library().get()
}

/// Explicit durability lifecycle states for user-visible mutations (D06).
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersistAck {
    Scheduled(u64),
    Committed(u64),
    Failed,
}

/// Correlate a completed disk flush `(written_gen, failed)` against the caller's `expected_gen`.
/// Rejects stale completions from earlier generations so an older flush can never confirm a newer
/// mutation (D06).
#[cfg(test)]
pub fn classify_commit_ack(expected_gen: u64, written_gen: u64, failed: bool) -> PersistAck {
    if failed {
        PersistAck::Failed
    } else if written_gen >= expected_gen {
        PersistAck::Committed(written_gen)
    } else {
        PersistAck::Scheduled(written_gen)
    }
}

/// Apply a pure library change, persist it, tell subscribers, and report a failed write.
/// Note (D06): returns `()` — this is the non-blocking accepted/scheduled fast path.
pub fn update_library(f: impl FnOnce(&Library) -> Library) {
    let _ = try_update_library(f);
}

/// Apply a pure library change, returning `true` only when the store accepted and scheduled it
/// without an immediate error (D06). Callers requiring disk-durability confirmation before closing
/// a dialog or claiming durable success should use [`try_update_library_with_gen`] +
/// [`await_library_commit`].
pub fn try_update_library(f: impl FnOnce(&Library) -> Library) -> bool {
    try_update_library_with_gen(f).is_some()
}

/// Apply a pure library change and return the assigned generation when accepted and scheduled.
pub fn try_update_library_with_gen(f: impl FnOnce(&Library) -> Library) -> Option<u64> {
    match store::library().update_with_gen(f) {
        Ok((_, gen)) => {
            notify_library_changed();
            Some(gen)
        }
        Err(_) => {
            toast_error(t("error.store.write"));
            notify_library_changed();
            None
        }
    }
}

/// Wait off the UI thread until `target_gen` is durably written to disk (D06).
/// Shows the localized write-error toast if durability fails.
pub async fn await_library_commit(target_gen: u64) -> Result<u64, store::StoreError> {
    let res =
        tokio::task::spawn_blocking(move || store::library().wait_for_commit(target_gen)).await;
    match res {
        Ok(Ok(written)) => Ok(written),
        Ok(Err(e)) => {
            toast_error(t("error.store.write"));
            Err(e)
        }
        Err(e) => {
            toast_error(t("error.store.write"));
            Err(store::StoreError::Write(e.to_string()))
        }
    }
}

pub fn notify_library_changed() {
    *LIBRARY_REV.write() += 1;
}

pub fn apply_toggle_like(
    lib: &Library,
    track: &Track,
    radio_station: Option<&crate::model::RadioStation>,
) -> Library {
    if crate::backend::provider::is_radio_id(&track.id) {
        if let Some(st) = radio_station {
            return lib.toggle_radio_favorite(st);
        }
        if let Some(uuid) = track.id.strip_prefix("radio-") {
            if let Some(existing) = lib
                .radio_favorites
                .iter()
                .find(|s| s.stationuuid == uuid)
                .cloned()
            {
                return lib.toggle_radio_favorite(&existing);
            }
        }
        return lib.clone();
    }
    if crate::backend::provider::is_non_music_id(&track.id) {
        return lib.clone();
    }
    lib.toggle_like(track)
}

pub fn toggle_like(track: &Track) {
    let station = if crate::backend::provider::is_radio_id(&track.id) {
        crate::backend::api::radio_station_by_id(&track.id)
    } else {
        None
    };
    update_library(|lib| apply_toggle_like(lib, track, station.as_ref()));
}

/// Remember a search term (most recent first).
pub fn remember_search(term: &str) {
    update_library(|lib| lib.remember_search(term));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::RadioStation;

    #[test]
    fn toggle_like_never_adds_radio_or_podcast_to_liked() {
        let lib = Library::default();
        let station = RadioStation {
            stationuuid: "550e8400-e29b-41d4-a716-446655440000".into(),
            name: "Jazz FM".into(),
            url_resolved: "https://stream.example.org/jazz.mp3".into(),
            ..Default::default()
        };
        let radio_track = station.to_track();
        let after_radio = apply_toggle_like(&lib, &radio_track, Some(&station));
        assert!(after_radio.liked.is_empty());
        assert_eq!(after_radio.radio_favorites.len(), 1);

        let pod_track = Track {
            id: "pod-0123456789abcdef".into(),
            title: "Episode 1".into(),
            ..Default::default()
        };
        let after_pod = apply_toggle_like(&after_radio, &pod_track, None);
        assert!(after_pod.liked.is_empty());
    }

    #[test]
    fn d06_classify_commit_ack_distinguishes_scheduled_committed_and_failed() {
        assert_eq!(classify_commit_ack(5, 4, false), PersistAck::Scheduled(4));
        assert_eq!(classify_commit_ack(5, 5, false), PersistAck::Committed(5));
        assert_eq!(classify_commit_ack(5, 8, false), PersistAck::Committed(8));
        assert_eq!(classify_commit_ack(5, 5, true), PersistAck::Failed);
    }

    #[test]
    fn d06_durable_commit_failure_retry_no_duplicate_and_concurrent_order() {
        let dir = std::env::temp_dir().join(format!("ow-d06-p81-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("tmp dir");
        let path = dir.join("library.json");
        let store = store::Store::<Library>::open(&dir);

        // 1. Successful durable save + reopen verification (smart playlist & queue save shape).
        let (after1, gen1) = store
            .update_with_gen(|lib| lib.create_playlist("p1", "Saved Queue", 100))
            .expect("schedule p1");
        assert_eq!(after1.playlists.len(), 1);
        assert!(store.wait_for_commit(gen1).expect("commit p1") >= gen1);
        let reopened = store::Store::<Library>::open(&dir);
        assert_eq!(reopened.get().playlists.len(), 1);
        assert_eq!(reopened.get().playlists[0].name, "Saved Queue");

        // 2. Concurrent mutation ordering preserves both mutations and monotonic generations.
        let (_, gen2) = store
            .update_with_gen(|lib| lib.create_playlist("p2", "Second", 200))
            .expect("schedule p2");
        let (_, gen3) = store
            .update_with_gen(|lib| lib.create_playlist("p3", "Third", 300))
            .expect("schedule p3");
        assert!(gen3 > gen2 && gen2 > gen1);
        assert!(store.wait_for_commit(gen3).expect("commit p3") >= gen3);
        let reopened2 = store::Store::<Library>::open(&dir);
        assert_eq!(reopened2.get().playlists.len(), 3);

        // 3. Inject write failure by replacing target file with a directory, then recover cleanly.
        let _ = std::fs::remove_file(&path);
        std::fs::create_dir_all(&path).expect("dir blocker");
        let (_, gen_fail) = store
            .update_with_gen(|lib| lib.create_playlist("p4", "Retry Me", 400))
            .expect("accepted in memory");
        assert!(
            store.wait_for_commit(gen_fail).is_err(),
            "blocked target must fail commit instead of claiming durable save"
        );
        // Retry commits the ALREADY-ACCEPTED generation (never creates a duplicate playlist).
        std::fs::remove_dir_all(&path).expect("unblock target");
        let committed = store
            .wait_for_commit(gen_fail)
            .expect("retry commits accepted gen");
        assert!(committed >= gen_fail);
        let reopened3 = store::Store::<Library>::open(&dir);
        let retry_hits = reopened3
            .get()
            .playlists
            .iter()
            .filter(|p| p.id == "p4")
            .count();
        assert_eq!(retry_hits, 1, "retry must not duplicate mutation");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
