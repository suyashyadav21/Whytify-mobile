//! "Listeye kaydet": turns the current queue into a playlist.

use dioxus::prelude::*;

use crate::features::tracks::state::{await_library_commit, try_update_library_with_gen};
use crate::i18n::{t, t_args};
use crate::player::controller as ctl;
use crate::store::library;
use crate::ui::{toast_success, Button, ButtonVariant, Dialog, DialogSize, TextInput};

fn schedule_save(name: &str) -> Option<(u64, String)> {
    let name = name.trim().to_owned();
    if name.is_empty() {
        return None;
    }
    let tracks = ctl::QUEUE.peek().tracks();
    if tracks.is_empty() {
        return None;
    }
    let (id, now) = (library::new_id(), library::now_ms());
    let gen = try_update_library_with_gen(|lib| {
        lib.create_playlist(&id, &name, now)
            .add_to_playlist(&id, &tracks, now)
    })?;
    Some((gen, name))
}

#[component]
pub fn SaveDialog(open: bool, on_close: EventHandler<()>) -> Element {
    let mut name = use_signal(String::new);
    let mut saving = use_signal(|| false);
    let mut pending_commit = use_signal(|| None::<(u64, String)>);
    let mut save_seq = use_signal(|| 0u64);
    use_effect(use_reactive!(|open| {
        if open {
            name.set(t("playlist.default_name"));
            saving.set(false);
            pending_commit.set(None);
        } else {
            let next = *save_seq.peek() + 1;
            save_seq.set(next);
            saving.set(false);
            pending_commit.set(None);
        }
    }));
    let empty = name().trim().is_empty();
    let dismiss = Callback::new(move |()| {
        if *saving.peek() {
            return;
        }
        let next = *save_seq.peek() + 1;
        save_seq.set(next);
        pending_commit.set(None);
        on_close.call(());
    });
    let submit = Callback::new(move |()| {
        if *saving.peek() {
            return;
        }
        let Some((gen, saved_name)) = pending_commit
            .peek()
            .clone()
            .or_else(|| schedule_save(&name.peek()))
        else {
            return;
        };
        pending_commit.set(Some((gen, saved_name.clone())));
        let seq = *save_seq.peek() + 1;
        save_seq.set(seq);
        saving.set(true);
        spawn(async move {
            let committed = await_library_commit(gen).await.is_ok();
            if *save_seq.peek() != seq {
                return;
            }
            saving.set(false);
            if committed {
                pending_commit.set(None);
                toast_success(t_args("queue.saved", &[("name", &saved_name)]));
                on_close.call(());
            }
        });
    });
    rsx! {
        Dialog {
            open,
            dismissable: !saving(),
            on_close: dismiss,
            size: DialogSize::Sm,
            title: t("queue.save"),
            footer: rsx! {
                Button { variant: ButtonVariant::Ghost, disabled: saving(), onclick: move |_| dismiss.call(()), {t("common.cancel")} }
                Button { disabled: empty || saving(), loading: saving(), onclick: move |_| submit.call(()), {t("playlist.new.create")} }
            },
            TextInput {
                label: t("playlist.name_label"),
                value: name(),
                oninput: move |v| {
                    name.set(v);
                    // Editing after a failed commit starts a new playlist mutation on next submit.
                    if pending_commit.peek().is_some() {
                        pending_commit.set(None);
                    }
                },
                onsubmit: move |_| submit.call(()),
            }
        }
    }
}
