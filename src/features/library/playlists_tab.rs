//! "Çalma listeleri" tab: a grid of mosaic cards, depth-1 playlist folders, and "Beğenilenler".

use std::collections::HashSet;

use dioxus::prelude::*;

use super::actions::{open_import, play_all};
use super::cover::{NewPlaylistCard, PlaylistCard};
use super::logic::mosaic;
use super::new_dialog::open_new_playlist;
use super::smart::{evaluate_smart_playlist, SmartPlaylistDialog};
use crate::features::tracks::common::IllustratedEmpty;
use crate::features::tracks::state::{library, update_library};
use crate::i18n::{t, t_args, t_count};
use crate::routes::Route;
use crate::store::library::{new_id, now_ms};
use crate::ui::{
    toast, Button, ButtonSize, ButtonVariant, Dialog, DialogSize, DropdownMenu, Icon, MenuAlign,
    MenuItem, TextInput,
};

#[component]
fn FolderNameDialog(
    open: bool,
    title: String,
    initial: String,
    submit_label: String,
    on_close: EventHandler<()>,
    on_submit: EventHandler<String>,
) -> Element {
    let mut name = use_signal(String::new);
    let mut prev_open = use_signal(|| false);
    if open && !*prev_open.peek() {
        name.set(initial);
    }
    prev_open.set(open);
    let trimmed = name().trim().to_owned();
    let can_submit = !trimmed.is_empty();
    let do_submit = {
        let trimmed = trimmed.clone();
        move || {
            if !trimmed.is_empty() {
                on_submit.call(trimmed.clone());
                on_close.call(());
            }
        }
    };
    let submit_click = do_submit.clone();
    rsx! {
        Dialog {
            open,
            on_close,
            title,
            size: DialogSize::Sm,
            footer: Some(rsx! {
                Button { variant: ButtonVariant::Ghost, onclick: move |_| on_close.call(()), {t("common.cancel")} }
                Button {
                    disabled: !can_submit,
                    onclick: move |_| submit_click(),
                    {submit_label}
                }
            }),
            TextInput {
                label: t("folder.name_placeholder"),
                value: name(),
                placeholder: t("folder.name_placeholder"),
                oninput: move |v| name.set(v),
                onsubmit: move |()| do_submit(),
            }
        }
    }
}

#[component]
fn DeleteFolderDialog(folder: Option<(String, String)>, on_close: EventHandler<()>) -> Element {
    let open = folder.is_some();
    let (id, name) = folder.unwrap_or_default();
    let shown = name.clone();
    rsx! {
        Dialog {
            open,
            on_close,
            title: t_args("folder.delete.title", &[("name", &shown)]),
            description: Some(t("folder.delete.body")),
            size: DialogSize::Sm,
            footer: Some(rsx! {
                Button { variant: ButtonVariant::Ghost, onclick: move |_| on_close.call(()), {t("common.cancel")} }
                Button {
                    variant: ButtonVariant::Danger,
                    icon: "trash-2",
                    onclick: move |_| {
                        let fid = id.clone();
                        let fname = name.clone();
                        update_library(move |l| l.delete_folder(&fid, now_ms()));
                        toast(t_args("folder.deleted", &[("name", &fname)]));
                        on_close.call(());
                    },
                    {t("folder.delete")}
                }
            }),
            span {}
        }
    }
}

#[component]
pub fn PlaylistsTab() -> Element {
    let lib = library();
    let nav = navigator();
    let mut new_folder_open = use_signal(|| false);
    let mut new_smart_open = use_signal(|| false);
    let mut rename_target: Signal<Option<(String, String)>> = use_signal(|| None);
    let mut delete_target: Signal<Option<(String, String)>> = use_signal(|| None);
    let mut collapsed: Signal<HashSet<String>> = use_signal(HashSet::new);
    let mut dragged: Signal<Option<String>> = use_signal(|| None);

    if lib.playlists.is_empty()
        && lib.liked.is_empty()
        && lib.folders.is_empty()
        && lib.smart_playlists.is_empty()
    {
        return rsx! {
            div { class: "ow-mobile-library-empty",
                IllustratedEmpty {
                    icon: "list-music",
                    title: t("library.empty.playlists.title"),
                    text: t("library.empty.playlists.body"),
                    Button { icon: "plus", onclick: move |_| open_new_playlist(), {t("library.empty.playlists.create")} }
                    div { class: "ow-mobile-library-secondary flex flex-wrap items-center justify-center gap-2",
                        Button {
                            size: ButtonSize::Sm,
                            variant: ButtonVariant::Secondary,
                            icon: "sliders-horizontal",
                            onclick: move |_| new_smart_open.set(true),
                            {t("smart.new")}
                        }
                        Button {
                            size: ButtonSize::Sm,
                            variant: ButtonVariant::Secondary,
                            icon: "copy",
                            onclick: move |_| {
                                nav.push(Route::DuplicatesPage {});
                            },
                            {t("dup.find")}
                        }
                        Button {
                            size: ButtonSize::Sm,
                            variant: ButtonVariant::Secondary,
                            icon: "download",
                            onclick: move |_| open_import(),
                            {t("library.empty.import")}
                        }
                    }
                }
            }
            SmartPlaylistDialog {
                open: new_smart_open(),
                initial: None,
                on_close: move |()| new_smart_open.set(false),
                on_saved: move |id: String| {
                    nav.push(Route::SmartPlaylist { id });
                },
            }
        };
    }

    let liked = lib.liked.clone();
    let liked_play = liked.clone();
    let folders = lib.folders.clone();
    let playlists = lib.playlists.clone();
    let folder_ids: HashSet<String> = folders.iter().map(|f| f.id.to_string()).collect();

    rsx! {
        div { class: "flex flex-col gap-5",
            div { class: "flex flex-wrap items-center gap-2",
                Button {
                    variant: ButtonVariant::Secondary,
                    icon: "folder",
                    onclick: move |_| new_folder_open.set(true),
                    {t("folder.new")}
                }
                Button {
                    variant: ButtonVariant::Secondary,
                    icon: "sliders-horizontal",
                    onclick: move |_| new_smart_open.set(true),
                    {t("smart.new")}
                }
                Button {
                    variant: ButtonVariant::Secondary,
                    icon: "copy",
                    onclick: move |_| {
                        nav.push(Route::DuplicatesPage {});
                    },
                    {t("dup.find")}
                }
            }
            for folder in folders.iter() {
                {
                    let fid = folder.id.to_string();
                    let fname = folder.name.to_string();
                    let is_collapsed = collapsed().contains(&fid);
                    let members: Vec<_> = playlists
                        .iter()
                        .filter(|p| p.folder_id.as_deref() == Some(fid.as_str()))
                        .cloned()
                        .collect();
                    let toggle_id = fid.clone();
                    let drop_id = fid.clone();
                    let rename_id = fid.clone();
                    let rename_name = fname.clone();
                    let del_id = fid.clone();
                    let del_name = fname.clone();
                    rsx! {
                        section {
                            key: "folder-{fid}",
                            class: "rounded-xl border border-hairline bg-surface/40 p-3",
                            ondragover: move |ev| ev.prevent_default(),
                            ondrop: move |ev| {
                                ev.prevent_default();
                                if let Some(pid) = dragged.take() {
                                    let target = drop_id.clone();
                                    update_library(move |l| l.move_playlist_to_folder(&pid, Some(&target), now_ms()));
                                }
                            },
                            div { class: "flex items-center gap-2",
                                button {
                                    r#type: "button",
                                    class: "flex min-w-0 flex-1 items-center gap-2 rounded-lg px-2 py-1.5 text-left hover:bg-hover",
                                    onclick: move |_| {
                                        let mut set = collapsed.write();
                                        if !set.remove(&toggle_id) {
                                            set.insert(toggle_id.clone());
                                        }
                                    },
                                    Icon { name: if is_collapsed { "chevron-right" } else { "chevron-down" }, size: 16 }
                                    Icon { name: if is_collapsed { "folder" } else { "folder-open" }, size: 18 }
                                    span { class: "truncate text-sm font-semibold text-fg", "{fname}" }
                                    span { class: "text-xs text-muted", "({members.len()})" }
                                }
                                DropdownMenu { aria_label: t("common.more"), icon: "ellipsis", align: MenuAlign::End,
                                    MenuItem {
                                        icon: "pencil",
                                        label: t("folder.rename"),
                                        onselect: move |()| rename_target.set(Some((rename_id.clone(), rename_name.clone()))),
                                    }
                                    MenuItem {
                                        icon: "trash-2",
                                        label: t("folder.delete"),
                                        danger: true,
                                        onselect: move |()| delete_target.set(Some((del_id.clone(), del_name.clone()))),
                                    }
                                }
                            }
                            if !is_collapsed && !members.is_empty() {
                                div { class: "mt-3 grid grid-cols-[repeat(auto-fill,minmax(var(--ow-card-w),1fr))] items-start gap-3",
                                    for p in members {
                                        {
                                            let (id, tracks) = (p.id.to_string(), p.tracks.clone());
                                            let art = super::logic::playlist_art(&p);
                                            let name = p.name.to_string();
                                            let drag_id = id.clone();
                                            rsx! {
                                                div {
                                                    key: "{p.id}",
                                                    draggable: true,
                                                    ondragstart: move |_| dragged.set(Some(drag_id.clone())),
                                                    ondragend: move |_| dragged.set(None),
                                                    PlaylistCard {
                                                        title: name.clone(),
                                                        subtitle: t_count("common.songs", tracks.len()),
                                                        mosaic: art,
                                                        can_play: !tracks.is_empty(),
                                                        play_label: t_args("library.play_named", &[("name", &name)]),
                                                        on_open: move |()| {
                                                            nav.push(Route::Playlist { id: id.clone() });
                                                        },
                                                        on_play: move |()| play_all(&tracks),
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            div {
                class: "grid grid-cols-[repeat(auto-fill,minmax(var(--ow-card-w),1fr))] items-start gap-3",
                ondragover: move |ev| ev.prevent_default(),
                ondrop: move |ev| {
                    ev.prevent_default();
                    if let Some(pid) = dragged.take() {
                        update_library(move |l| l.move_playlist_to_folder(&pid, None, now_ms()));
                    }
                },
                if !liked.is_empty() {
                    PlaylistCard {
                        title: t("library.tab.liked"),
                        subtitle: t_count("common.songs", liked.len()),
                        mosaic: mosaic(&liked),
                        icon: "heart",
                        liked: true,
                        play_label: t_args("library.play_named", &[("name", &t("library.tab.liked"))]),
                        on_open: move |()| {
                            nav.push(Route::Library { tab: "liked".into() });
                        },
                        on_play: move |()| play_all(&liked_play),
                    }
                }
                for sp in lib.smart_playlists.iter() {
                    {
                        let sp_id = sp.id.to_string();
                        let sp_name = sp.name.to_string();
                        let evaluated = evaluate_smart_playlist(&lib, sp, now_ms());
                        let art = mosaic(&evaluated);
                        let play_set = evaluated.clone();
                        rsx! {
                            PlaylistCard {
                                key: "sp-{sp.id}",
                                title: sp_name.clone(),
                                subtitle: format!("{} · {}", t("smart.badge"), t_count("common.songs", evaluated.len())),
                                mosaic: art,
                                icon: "sliders-horizontal",
                                can_play: !evaluated.is_empty(),
                                play_label: t_args("library.play_named", &[("name", &sp_name)]),
                                on_open: move |()| {
                                    nav.push(Route::SmartPlaylist { id: sp_id.clone() });
                                },
                                on_play: move |()| play_all(&play_set),
                            }
                        }
                    }
                }
                for p in playlists.iter().filter(|p| {
                    !p.folder_id
                        .as_deref()
                        .is_some_and(|fid| folder_ids.contains(fid))
                }) {
                    {
                        let (id, tracks) = (p.id.to_string(), p.tracks.clone());
                        let art = super::logic::playlist_art(p);
                        let name = p.name.to_string();
                        let drag_id = id.clone();
                        rsx! {
                            div {
                                key: "{p.id}",
                                draggable: true,
                                ondragstart: move |_| dragged.set(Some(drag_id.clone())),
                                ondragend: move |_| dragged.set(None),
                                PlaylistCard {
                                    title: name.clone(),
                                    subtitle: t_count("common.songs", tracks.len()),
                                    mosaic: art,
                                    can_play: !tracks.is_empty(),
                                    play_label: t_args("library.play_named", &[("name", &name)]),
                                    on_open: move |()| {
                                        nav.push(Route::Playlist { id: id.clone() });
                                    },
                                    on_play: move |()| play_all(&tracks),
                                }
                            }
                        }
                    }
                }
                NewPlaylistCard { on_click: move |()| open_new_playlist() }
            }
        }
        FolderNameDialog {
            open: new_folder_open(),
            title: t("folder.new"),
            initial: String::new(),
            submit_label: t("folder.create"),
            on_close: move |()| new_folder_open.set(false),
            on_submit: move |name: String| {
                let fid = new_id();
                update_library(move |l| l.create_folder(&fid, &name, now_ms()));
            },
        }
        {
            let rt = rename_target();
            let (rid, rname) = rt.clone().unwrap_or_default();
            rsx! {
                FolderNameDialog {
                    open: rt.is_some(),
                    title: t("folder.rename"),
                    initial: rname,
                    submit_label: t("common.save"),
                    on_close: move |()| rename_target.set(None),
                    on_submit: move |name: String| {
                        let fid = rid.clone();
                        update_library(move |l| l.rename_folder(&fid, &name, now_ms()));
                    },
                }
            }
        }
        DeleteFolderDialog {
            folder: delete_target(),
            on_close: move |()| delete_target.set(None),
        }
        SmartPlaylistDialog {
            open: new_smart_open(),
            initial: None,
            on_close: move |()| new_smart_open.set(false),
            on_saved: move |id: String| {
                nav.push(Route::SmartPlaylist { id });
            },
        }
    }
}
