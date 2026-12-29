//! The one small "Yeni çalma listesi" dialog. Mounted once in each shell (`SidebarPlaylists` on
//! desktop, `MobileShell` on Android) and opened from anywhere with [`open_new_playlist`].

use dioxus::prelude::*;

use super::logic::{validate_name, NameError};
use crate::features::tracks::state::notify_library_changed;
use crate::i18n::{t, t_args};
use crate::routes::Route;
use crate::store::{
    self,
    library::{new_id, now_ms},
    Library, Store, StoreError,
};
use crate::ui::{toast_error, toast_success, Button, ButtonVariant, Dialog, DialogSize, TextInput};

pub static OPEN_NEW_PLAYLIST: GlobalSignal<bool> = Signal::global(|| false);
static NEW_PLAYLIST_SAVING: GlobalSignal<bool> = Signal::global(|| false);
static NEW_PLAYLIST_CLOSE_REQ: GlobalSignal<u64> = Signal::global(|| 0);

pub fn open_new_playlist() {
    if !*OPEN_NEW_PLAYLIST.peek() {
        *OPEN_NEW_PLAYLIST.write() = true;
    }
}

/// Called by the authoritative `close_top_overlay()` dispatcher so Android Back closes the
/// playlist creation dialog instead of popping the Library route underneath it.
pub fn handle_android_back() -> bool {
    if !*OPEN_NEW_PLAYLIST.peek() {
        return false;
    }
    if *NEW_PLAYLIST_SAVING.peek() {
        return true;
    }
    *OPEN_NEW_PLAYLIST.write() = false;
    let next = NEW_PLAYLIST_CLOSE_REQ.peek().wrapping_add(1);
    *NEW_PLAYLIST_CLOSE_REQ.write() = next;
    true
}

#[derive(Debug, PartialEq)]
pub(crate) enum CreatePlaylistError {
    Name(NameError),
    Persist {
        /// When set, the playlist was already added in memory at `gen` and only the disk flush
        /// failed; retrying the same cleaned name must flush `gen` rather than duplicating.
        pending: Option<(String, String, u64)>,
        error: StoreError,
    },
}

/// Validate and schedule playlist creation against `store` without duplicating on retry after a
/// transient disk failure (D02 / D06). Returns `(id, clean_name, mutation_gen)`.
pub(crate) fn schedule_new_playlist_in(
    store: &Store<Library>,
    id: &str,
    raw_name: &str,
    timestamp_ms: u64,
    pending: Option<(&str, &str, u64)>,
) -> Result<(String, String, u64), CreatePlaylistError> {
    let trimmed = raw_name.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some((pid, pname, pgen)) = pending {
        if pname == trimmed {
            return Ok((pid.to_owned(), pname.to_owned(), pgen));
        }
    }
    let lib = store.get();
    let others: Vec<&str> = lib.playlists.iter().map(|p| p.name.as_str()).collect();
    let clean = validate_name(raw_name, &others).map_err(CreatePlaylistError::Name)?;
    let created_id = id.to_owned();
    let created_name = clean.clone();
    match store
        .update_with_gen(move |l| l.create_playlist(&created_id, &created_name, timestamp_ms))
    {
        Ok((_, gen)) => Ok((id.to_owned(), clean, gen)),
        Err(error) => {
            let saved_in_mem = store.get().playlists.iter().any(|p| p.id == id);
            let pending = saved_in_mem.then(|| {
                let gen = store.wait_for_commit(0).unwrap_or(0);
                (id.to_owned(), clean.clone(), gen)
            });
            Err(CreatePlaylistError::Persist { pending, error })
        }
    }
}

/// Validate, schedule, and durably commit a playlist creation in `store` (D06).
#[cfg(test)]
pub(crate) fn create_playlist_durable_in(
    store: &Store<Library>,
    id: &str,
    raw_name: &str,
    timestamp_ms: u64,
    pending: Option<(&str, &str, u64)>,
) -> Result<(String, String, u64), CreatePlaylistError> {
    let (pid, clean, gen) = schedule_new_playlist_in(store, id, raw_name, timestamp_ms, pending)?;
    match store.wait_for_commit(gen) {
        Ok(written) => Ok((pid, clean, written)),
        Err(error) => Err(CreatePlaylistError::Persist {
            pending: Some((pid, clean, gen)),
            error,
        }),
    }
}

#[component]
pub fn NewPlaylistDialog() -> Element {
    let open = *OPEN_NEW_PLAYLIST.read();
    let saving = *NEW_PLAYLIST_SAVING.read();
    let mut name = use_signal(String::new);
    let mut error = use_signal(|| None::<NameError>);
    let mut pending_create: Signal<Option<(String, String, u64)>> = use_signal(|| None);
    let mut last_close_req = use_signal(|| *NEW_PLAYLIST_CLOSE_REQ.peek());
    let nav = navigator();

    use_effect(move || {
        let req = *NEW_PLAYLIST_CLOSE_REQ.read();
        if req != *last_close_req.peek() {
            last_close_req.set(req);
            name.set(String::new());
            error.set(None);
            pending_create.set(None);
        }
    });

    let close = Callback::new(move |()| {
        if *NEW_PLAYLIST_SAVING.peek() {
            return;
        }
        *OPEN_NEW_PLAYLIST.write() = false;
        name.set(String::new());
        error.set(None);
        pending_create.set(None);
    });
    let create = Callback::new(move |()| {
        if *NEW_PLAYLIST_SAVING.peek() {
            return;
        }
        let raw = name.peek().clone();
        let prev = pending_create.peek().clone();
        let pending_ref = prev
            .as_ref()
            .map(|(id, n, g)| (id.as_str(), n.as_str(), *g));
        let candidate_id = new_id();
        let scheduled =
            schedule_new_playlist_in(store::library(), &candidate_id, &raw, now_ms(), pending_ref);
        match scheduled {
            Ok((id, clean, gen)) => {
                notify_library_changed();
                pending_create.set(Some((id.clone(), clean.clone(), gen)));
                error.set(None);
                *NEW_PLAYLIST_SAVING.write() = true;
                spawn(async move {
                    let res =
                        tokio::task::spawn_blocking(move || store::library().wait_for_commit(gen))
                            .await;
                    *NEW_PLAYLIST_SAVING.write() = false;
                    match res {
                        Ok(Ok(_)) => {
                            pending_create.set(None);
                            *OPEN_NEW_PLAYLIST.write() = false;
                            name.set(String::new());
                            error.set(None);
                            toast_success(t_args("toast.playlist_created", &[("name", &clean)]));
                            nav.push(Route::Playlist { id });
                        }
                        Ok(Err(_)) | Err(_) => {
                            toast_error(t("error.store.write"));
                        }
                    }
                });
            }
            Err(CreatePlaylistError::Name(e)) => {
                error.set(Some(e));
            }
            Err(CreatePlaylistError::Persist { pending, .. }) => {
                if let Some(p) = pending {
                    pending_create.set(Some(p));
                }
                notify_library_changed();
                toast_error(t("error.store.write"));
            }
        }
    });
    rsx! {
        Dialog {
            open,
            dismissable: !saving,
            on_close: move |()| close.call(()),
            title: t("playlist.new.title"),
            size: DialogSize::Sm,
            footer: Some(rsx! {
                Button {
                    variant: ButtonVariant::Ghost,
                    disabled: saving,
                    onclick: move |_| close.call(()),
                    {t("common.cancel")}
                }
                Button {
                    variant: ButtonVariant::Primary,
                    icon: "plus",
                    disabled: saving,
                    onclick: move |_| create.call(()),
                    {t("playlist.new.create")}
                }
            }),
            TextInput {
                label: t("playlist.name_label"),
                value: name(),
                placeholder: t("playlist.default_name"),
                error: error().map(|e| t(e.key())),
                oninput: move |v: String| {
                    name.set(v);
                    error.set(None);
                },
                onsubmit: move |()| create.call(()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("ow-newpl-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn durable_playlist_create_persists_reloads_and_preserves_existing() {
        let dir = temp_dir("ok");
        let store = Store::<Library>::open(&dir);
        store
            .update(|l| l.create_playlist("existing-1", "Existing", 1))
            .expect("seed existing");
        store.flush().expect("flush seed");

        let (id, clean, written_gen) =
            create_playlist_durable_in(&store, "pl-2", "  Road Trip  ", 2, None).expect("create");
        assert_eq!(id, "pl-2");
        assert_eq!(clean, "Road Trip");
        assert!(written_gen >= 2);

        let reopened = Store::<Library>::open(&dir);
        let names: Vec<String> = reopened
            .get()
            .playlists
            .iter()
            .map(|p| p.name.to_string())
            .collect();
        assert_eq!(names, vec!["Existing", "Road Trip"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_and_empty_names_are_rejected_without_mutating_store() {
        let dir = temp_dir("val");
        let store = Store::<Library>::open(&dir);
        store
            .update(|l| l.create_playlist("existing-1", "Gym Mix", 1))
            .expect("seed");
        assert_eq!(
            create_playlist_durable_in(&store, "p2", "   ", 2, None),
            Err(CreatePlaylistError::Name(NameError::Empty))
        );
        assert_eq!(
            create_playlist_durable_in(&store, "p2", "gym   mix", 2, None),
            Err(CreatePlaylistError::Name(NameError::Duplicate))
        );
        assert_eq!(store.get().playlists.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn persistence_failure_reports_error_and_retry_creates_exactly_one_playlist() {
        let dir = temp_dir("fail");
        let store = Store::<Library>::open(&dir);
        store
            .update(|l| l.create_playlist("existing-1", "Saved", 1))
            .expect("seed");
        store.flush().expect("flush seed");

        // Block writing `library.json` by replacing it with a directory.
        let lib_path = dir.join("library.json");
        std::fs::remove_file(&lib_path).expect("rm file");
        std::fs::create_dir(&lib_path).expect("mkdir blocker");

        let err = create_playlist_durable_in(&store, "pl-new", "Retry Me", 2, None)
            .expect_err("must report write failure");
        let pending = match err {
            CreatePlaylistError::Persist {
                pending: Some(p), ..
            } => p,
            other => panic!("expected persist error with pending retry token, got {other:?}"),
        };
        assert_eq!(pending.0, "pl-new");

        // Remove blocker and retry with the pending token: must NOT duplicate or hit Duplicate.
        std::fs::remove_dir(&lib_path).expect("rm blocker");
        let (id, clean, _) = create_playlist_durable_in(
            &store,
            "unused-id",
            "Retry Me",
            3,
            Some((&pending.0, &pending.1, pending.2)),
        )
        .expect("retry succeeds");
        assert_eq!(id, "pl-new");
        assert_eq!(clean, "Retry Me");

        let reopened = Store::<Library>::open(&dir);
        let names: Vec<String> = reopened
            .get()
            .playlists
            .iter()
            .map(|p| p.name.to_string())
            .collect();
        assert_eq!(names, vec!["Saved", "Retry Me"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_only_store_refuses_playlist_creation() {
        let dir = temp_dir("ro");
        // Replacing `library.json` with a directory makes it unreadable (READ_ONLY mode),
        // unlike invalid JSON which `versioned::load` quarantines aside.
        std::fs::create_dir(dir.join("library.json")).expect("unreadable dir");
        let store = Store::<Library>::open(&dir);
        assert!(store.is_read_only());
        assert!(matches!(
            create_playlist_durable_in(&store, "pl-ro", "Nope", 1, None),
            Err(CreatePlaylistError::Persist { pending: None, .. })
        ));
        assert!(store.get().playlists.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn android_back_closes_open_dialog_and_respects_saving_guard() {
        fn app() -> Element {
            use_hook(|| {
                *OPEN_NEW_PLAYLIST.write() = false;
                *NEW_PLAYLIST_SAVING.write() = false;
                assert!(!handle_android_back());

                open_new_playlist();
                assert!(*OPEN_NEW_PLAYLIST.peek());
                // Calling open twice is idempotent.
                open_new_playlist();
                assert!(*OPEN_NEW_PLAYLIST.peek());

                // While saving, Back is consumed without tearing down the dialog mid-flush.
                *NEW_PLAYLIST_SAVING.write() = true;
                assert!(handle_android_back());
                assert!(*OPEN_NEW_PLAYLIST.peek());

                // Once not saving, Back closes the dialog and bumps close nonce via close_top_overlay().
                let before = *NEW_PLAYLIST_CLOSE_REQ.peek();
                *NEW_PLAYLIST_SAVING.write() = false;
                assert!(crate::features::player::state::close_top_overlay());
                assert!(!*OPEN_NEW_PLAYLIST.peek());
                assert_eq!(*NEW_PLAYLIST_CLOSE_REQ.peek(), before.wrapping_add(1));
            });
            rsx! { div {} }
        }
        let mut dom = VirtualDom::new(app);
        dom.rebuild_in_place();
    }
}
