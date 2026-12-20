//! Things the library screens do: add files from disk, play or shuffle a list.

use dioxus::prelude::*;

#[cfg(not(target_os = "android"))]
use crate::backend::{api, Coded};
use crate::features::tracks::actions::play_shuffled;
#[cfg(not(target_os = "android"))]
use crate::features::tracks::state::update_library;
#[cfg(target_os = "android")]
use crate::i18n::t;
#[cfg(not(target_os = "android"))]
use crate::i18n::{t_args, t_count};
use crate::model::Track;
use crate::player::controller;
use crate::routes::Route;
use crate::ui::toast_error;
#[cfg(target_os = "android")]
use crate::ui::toast_warning;
#[cfg(not(target_os = "android"))]
use crate::ui::{toast, toast_success};

pub static LOCAL_SCAN_STATE: GlobalSignal<std::collections::HashSet<u64>> =
    Signal::global(std::collections::HashSet::new);

pub fn local_scan_active() -> bool {
    !LOCAL_SCAN_STATE.read().is_empty()
}

#[cfg(any(target_os = "android", test))]
fn insert_scan(active: &mut std::collections::HashSet<u64>, request_id: u64) -> bool {
    active.insert(request_id)
}

#[cfg(any(target_os = "android", test))]
fn remove_scan(active: &mut std::collections::HashSet<u64>, request_id: u64) -> bool {
    active.remove(&request_id)
}

#[cfg(target_os = "android")]
fn begin_local_scan(request_id: u64) {
    #[cfg(all(target_os = "android", debug_assertions))]
    eprintln!("R4Scan ui_scan_state_begin request={request_id}");
    let mut active = LOCAL_SCAN_STATE.write();
    insert_scan(&mut active, request_id);
}

#[cfg(target_os = "android")]
pub fn finish_local_scan(request_id: u64) {
    #[cfg(all(target_os = "android", debug_assertions))]
    eprintln!("R4Scan ui_scan_state_clear_begin request={request_id}");
    let mut active = LOCAL_SCAN_STATE.write();
    remove_scan(&mut active, request_id);
    #[cfg(all(target_os = "android", debug_assertions))]
    eprintln!("R4Scan ui_scan_state_clear_end request={request_id}");
}

#[cfg(target_os = "android")]
fn start_android_local_scan(action: &str) {
    if local_scan_active() {
        toast_warning(t("library.local.scan_busy"));
        return;
    }
    let Some(request_id) = crate::android::next_local_library_request() else {
        toast_error(t("library.local.scan_failed"));
        return;
    };
    begin_local_scan(request_id);
    if !crate::android::dispatch_local_library_action(action, request_id) {
        finish_local_scan(request_id);
        toast_error(t("library.local.scan_failed"));
    }
}

/// Pick audio files with the native dialog, store them as local files and show the count.
pub fn add_local_files() {
    #[cfg(target_os = "android")]
    {
        start_android_local_scan("files");
    }
    #[cfg(not(target_os = "android"))]
    {
        let nav = navigator();
        spawn(async move {
            match api::import_audio().await {
                Ok(tracks) if tracks.is_empty() => {}
                Ok(tracks) => {
                    let merged_note =
                        crate::features::tracks::state::library().merged_target_title(&tracks);
                    update_library(|lib| lib.add_local_files(&tracks));
                    if let Some(title) = merged_note {
                        toast(t_args("dup.merged_notice_target", &[("title", &title)]));
                    } else {
                        toast_success(t_count("home.local_added", tracks.len()));
                    }
                    nav.replace(Route::Library {
                        tab: "local".into(),
                    });
                }
                Err(e) => toast_error(e.user_message()),
            }
        });
    }
}

/// Pick a folder and add every audio file under it.
pub fn add_local_folder() {
    #[cfg(target_os = "android")]
    {
        start_android_local_scan("folder");
    }
    #[cfg(not(target_os = "android"))]
    {
        let nav = navigator();
        spawn(async move {
            match api::import_folder().await {
                Ok(tracks) if tracks.is_empty() => {}
                Ok(tracks) => {
                    let merged_note =
                        crate::features::tracks::state::library().merged_target_title(&tracks);
                    update_library(|lib| lib.add_local_files(&tracks));
                    if let Some(title) = merged_note {
                        toast(t_args("dup.merged_notice_target", &[("title", &title)]));
                    } else {
                        toast_success(t_count("home.local_added", tracks.len()));
                    }
                    nav.replace(Route::Library {
                        tab: "local".into(),
                    });
                }
                Err(e) => toast_error(e.user_message()),
            }
        });
    }
}

/// Read the tags of every local track again and update the library.
pub fn refresh_local_tags(tracks: Vec<Track>) {
    #[cfg(target_os = "android")]
    {
        let _ = tracks;
        start_android_local_scan("scan");
        return;
    }
    #[cfg(not(target_os = "android"))]
    spawn(async move {
        match api::refresh_local_tracks(tracks).await {
            Ok(fresh) => {
                update_library(|lib| lib.refresh_local_tracks(&fresh));
                toast_success(t_count("library.local.refreshed", fresh.len()));
            }
            Err(e) => toast_error(e.user_message()),
        }
    });
}

pub fn play_all(tracks: &[Track]) {
    if !tracks.is_empty() {
        controller::play_now(tracks, 0);
    }
}

pub fn shuffle_all(tracks: &[Track]) {
    play_shuffled(tracks);
}

pub fn play_playlist_all(tracks: &[Track], preset: Option<&crate::model::PlaylistFxPreset>) {
    if !tracks.is_empty() {
        controller::play_playlist(tracks, 0, preset);
    }
}

pub fn shuffle_playlist_all(tracks: &[Track], preset: Option<&crate::model::PlaylistFxPreset>) {
    if !tracks.is_empty() {
        play_shuffled(tracks);
        if let Some(p) = preset {
            crate::player::effects::apply_transient_preset(p);
        }
    }
}

pub fn open_import() {
    *crate::features::shell::slots::OPEN_IMPORT.write() = true;
}

pub fn go_to_search() {
    navigator().push(Route::Search { q: String::new() });
}

/// Run `f` once a dropdown menu has closed and handed focus back to its button; opening a dialog
/// or an input earlier would lose focus to that button.
pub fn after_menu_closes(f: impl FnOnce() + 'static) {
    spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(220)).await;
        f();
    });
}

#[cfg(test)]
mod local_scan_state_tests {
    use std::collections::HashSet;

    #[test]
    fn completions_clear_only_their_scan_and_are_idempotent() {
        let mut active = HashSet::new();
        assert!(super::insert_scan(&mut active, 10));
        assert!(super::insert_scan(&mut active, 11));
        assert!(!super::insert_scan(&mut active, 11));
        assert!(super::remove_scan(&mut active, 10));
        assert_eq!(active, HashSet::from([11]));
        assert!(!super::remove_scan(&mut active, 10));
        assert!(super::remove_scan(&mut active, 11));
        assert!(active.is_empty());
    }

    #[test]
    fn cancel_and_error_results_use_the_same_completion_cleanup() {
        for request_id in [21, 22] {
            let mut active = HashSet::from([request_id]);
            assert!(super::remove_scan(&mut active, request_id));
            assert!(active.is_empty());
        }
    }
}
