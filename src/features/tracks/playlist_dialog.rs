//! "Çalma listesine ekle": pick an existing playlist or create a new one inline.

use dioxus::prelude::*;

use super::state::{await_library_commit, library, try_update_library_with_gen};
use crate::i18n::{t, t_args};
use crate::model::Track;
use crate::store::library::{new_id, now_ms};
use crate::ui::{
    toast, toast_success, Button, ButtonSize, ButtonVariant, Dialog, DialogSize, Icon, TextInput,
};

/// Schedule creating a playlist with `name` holding `tracks` and return `(gen, merged_note, name)`.
/// Callers must await [`await_library_commit`] before emitting durable-success feedback (D06).
pub fn schedule_playlist_with(
    name: &str,
    tracks: &[Track],
) -> Option<(u64, Option<String>, String)> {
    let id = new_id();
    let trimmed = name.trim().to_owned();
    if trimmed.is_empty() {
        return None;
    }
    let merged_note = library().merged_target_title(tracks);
    let gen = try_update_library_with_gen(|lib| {
        lib.create_playlist(&id, &trimmed, now_ms())
            .add_to_playlist(&id, tracks, now_ms())
    })?;
    Some((gen, merged_note, trimmed))
}

/// Emit the localized confirmation toast after a playlist creation generation commits durably.
pub fn notify_playlist_created(merged_note: Option<&str>, name: &str) {
    if let Some(title) = merged_note {
        toast(t_args("dup.merged_notice_target", &[("title", title)]));
    } else {
        toast_success(t_args("playlist.added", &[("name", name.trim())]));
    }
}

/// Open when `tracks` is `Some`; closes through `on_close` only after durable disk commit (D06)
/// or explicit cancel/Esc. Retries after a disk write failure reuse the already-scheduled mutation
/// generation so playlist creation/addition is never duplicated.
#[component]
pub fn AddToPlaylistDialog(tracks: Option<Vec<Track>>, on_close: EventHandler<()>) -> Element {
    let mut name = use_signal(String::new);
    let mut saving = use_signal(|| false);
    // `(target_gen, success_message, is_create)` retained on write failure so retry only flushes.
    let mut pending_commit = use_signal(|| None::<(u64, Option<String>, String, bool)>);
    let lib = library();
    let open = tracks.is_some();
    let items = tracks.clone().unwrap_or_default();
    let create_items = items.clone();
    let create = Callback::new(move |()| {
        if *saving.peek() {
            return;
        }
        let existing_pending = pending_commit.peek().clone();
        let (gen, merged_note, trimmed) = match existing_pending {
            Some((g, note, msg, _)) => (g, note, msg),
            None => {
                let n = name();
                if n.trim().is_empty() {
                    return;
                }
                let id = new_id();
                let merged_note = library().merged_target_title(&create_items);
                let list = create_items.clone();
                let trimmed = n.trim().to_owned();
                let Some(g) = try_update_library_with_gen(|lib| {
                    lib.create_playlist(&id, &n, now_ms())
                        .add_to_playlist(&id, &list, now_ms())
                }) else {
                    return;
                };
                pending_commit.set(Some((g, merged_note.clone(), trimmed.clone(), true)));
                (g, merged_note, trimmed)
            }
        };
        saving.set(true);
        spawn(async move {
            let committed = await_library_commit(gen).await.is_ok();
            saving.set(false);
            if committed {
                pending_commit.set(None);
                if let Some(title) = merged_note {
                    toast(t_args("dup.merged_notice_target", &[("title", &title)]));
                } else {
                    toast_success(t_args("playlist.added", &[("name", &trimmed)]));
                }
                name.set(String::new());
                on_close.call(());
            }
        });
    });
    let can_create = (!name().trim().is_empty() || pending_commit().is_some()) && !saving();
    rsx! {
        Dialog {
            open,
            on_close: move |_| {
                pending_commit.set(None);
                on_close.call(());
            },
            title: t("playlist.pick.title"),
            size: DialogSize::Sm,
            footer: Some(rsx! {
                Button {
                    variant: ButtonVariant::Ghost,
                    disabled: saving(),
                    onclick: move |_| {
                        pending_commit.set(None);
                        on_close.call(());
                    },
                    {t("common.cancel")}
                }
            }),
            div { class: "flex flex-col gap-4",
                if !lib.playlists.is_empty() {
                    ul { class: "flex max-h-[240px] flex-col gap-1 overflow-y-auto", "aria-label": t("nav.playlists"),
                        for p in lib.playlists.iter() {
                            {
                                let (id, pname, list) = (p.id.to_string(), p.name.to_string(), items.clone());
                                rsx! {
                                    li { key: "{p.id}",
                                        button {
                                            r#type: "button",
                                            disabled: saving(),
                                            class: "flex h-10 w-full items-center gap-3 rounded-md px-3 text-left text-sm text-fg hover:bg-hover disabled:opacity-60",
                                            onclick: move |_| {
                                                if *saving.peek() {
                                                    return;
                                                }
                                                let existing_pending = pending_commit.peek().clone();
                                                let (gen, merged_note, display_name) = match existing_pending {
                                                    Some((g, note, msg, false)) => (g, note, msg),
                                                    _ => {
                                                        let merged_note = library().merged_target_title(&list);
                                                        let add_list = list.clone();
                                                        let target_id = id.clone();
                                                        let display_name = pname.clone();
                                                        let Some(g) = try_update_library_with_gen(|lib| {
                                                            lib.add_to_playlist(&target_id, &add_list, now_ms())
                                                        }) else {
                                                            return;
                                                        };
                                                        pending_commit.set(Some((g, merged_note.clone(), display_name.clone(), false)));
                                                        (g, merged_note, display_name)
                                                    }
                                                };
                                                saving.set(true);
                                                spawn(async move {
                                                    let committed = await_library_commit(gen).await.is_ok();
                                                    saving.set(false);
                                                    if committed {
                                                        pending_commit.set(None);
                                                        if let Some(title) = merged_note {
                                                            toast(t_args("dup.merged_notice_target", &[("title", &title)]));
                                                        } else {
                                                            toast_success(t_args("playlist.added", &[("name", &display_name)]));
                                                        }
                                                        on_close.call(());
                                                    }
                                                });
                                            },
                                            Icon { name: "list-music", size: 18, class: "text-muted" }
                                            span { class: "min-w-0 flex-1 truncate", "{p.name}" }
                                            span { class: "text-muted", {crate::i18n::t_count("common.songs", p.tracks.len())} }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "flex flex-col gap-2",
                    TextInput {
                        label: t("playlist.pick.new"),
                        value: name(),
                        placeholder: t("playlist.name_label"),
                        oninput: move |v: String| name.set(v),
                        onsubmit: move |_| create.call(()),
                    }
                    Button {
                        variant: ButtonVariant::Primary,
                        size: ButtonSize::Sm,
                        icon: "plus",
                        loading: saving(),
                        disabled: !can_create,
                        onclick: move |_| create.call(()),
                        {t("playlist.new.create")}
                    }
                }
            }
        }
    }
}
