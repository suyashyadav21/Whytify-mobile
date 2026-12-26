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

/// Apply a pure library change, persist it, tell subscribers, and report a failed write.
pub fn update_library(f: impl FnOnce(&Library) -> Library) {
    let _ = try_update_library(f);
}

/// Apply a pure library change, returning `true` only when the store accepted it without error (D06).
pub fn try_update_library(f: impl FnOnce(&Library) -> Library) -> bool {
    let ok = store::library().update(f).is_ok();
    if !ok {
        toast_error(t("error.store.write"));
    }
    notify_library_changed();
    ok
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
}
