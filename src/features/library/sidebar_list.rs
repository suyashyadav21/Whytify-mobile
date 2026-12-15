//! Body of the sidebar slot "Çalma listelerim": depth-1 playlist folders and recent playlists,
//! each with a cover thumb, its name and "N şarkı". In the 76px rail only the thumbs remain.

use std::collections::HashSet;

use dioxus::prelude::*;

use super::logic::recent_playlists;
use super::new_dialog::NewPlaylistDialog;
use crate::features::tracks::state::{library, update_library};
use crate::i18n::{t, t_count};
use crate::routes::Route;
use crate::store::library::now_ms;
use crate::ui::{CoverThumb, Icon};

const MAX_ROWS: usize = 8;
const ROW: &str = "ow-trow flex h-14 items-center gap-3 rounded-md px-2 hover:bg-hover max-[1099px]:justify-center max-[1099px]:px-0";

#[component]
fn SidebarPlaylistRow(p: crate::model::Playlist, is_active: bool, indented: bool) -> Element {
    let cover = p.cover.clone().filter(|c| !c.is_empty()).or_else(|| {
        p.tracks
            .iter()
            .find_map(|t| t.cover.as_ref().map(|c| c.url.to_string()))
    });
    let count = t_count("common.songs", p.tracks.len());
    let cls = if indented {
        "ow-trow flex h-14 items-center gap-3 rounded-md pl-5 pr-2 hover:bg-hover max-[1099px]:justify-center max-[1099px]:px-0"
    } else {
        ROW
    };
    rsx! {
        Link {
            to: Route::Playlist { id: p.id.to_string() },
            title: "{p.name}",
            "aria-label": "{p.name}",
            "aria-current": is_active.then_some("page"),
            class: cls,
            CoverThumb { src: cover, size: 44 }
            div { class: "min-w-0 flex-1 max-[1099px]:hidden",
                p { class: "truncate text-sm font-semibold text-fg", "{p.name}" }
                p { class: "truncate text-xs text-muted", "{count}" }
            }
        }
    }
}

#[component]
pub fn SidebarPlaylists() -> Element {
    let lib = library();
    let route = use_route::<Route>();
    let mut collapsed: Signal<HashSet<String>> = use_signal(HashSet::new);
    let mut dragged: Signal<Option<String>> = use_signal(|| None);
    let active = match &route {
        Route::Playlist { id } => Some(id.clone()),
        _ => None,
    };
    let liked_active = matches!(&route, Route::Library { tab } if tab == "liked");
    let active_smart = match &route {
        Route::SmartPlaylist { id } => Some(id.clone()),
        _ => None,
    };
    let liked_count = lib.liked.len();
    let liked_name = t("library.tab.liked");
    let folders = lib.folders.clone();
    let folder_ids: HashSet<String> = folders.iter().map(|f| f.id.to_string()).collect();
    let ungrouped: Vec<_> = lib
        .playlists
        .iter()
        .filter(|p| {
            !p.folder_id
                .as_deref()
                .is_some_and(|fid| folder_ids.contains(fid))
        })
        .cloned()
        .collect();
    let items = recent_playlists(&ungrouped, MAX_ROWS);
    let smart_lists = lib.smart_playlists.clone();

    rsx! {
        if items.is_empty() && liked_count == 0 && folders.is_empty() && smart_lists.is_empty() {
            p { class: "px-3 py-2 text-sm text-muted max-[1099px]:hidden", "data-slot": "sidebar-playlists",
                {t("sidebar.playlists_empty")}
            }
        } else {
            ul {
                "data-slot": "sidebar-playlists",
                class: "flex flex-col gap-1",
                ondragover: move |ev| ev.prevent_default(),
                ondrop: move |ev| {
                    ev.prevent_default();
                    if let Some(pid) = dragged.take() {
                        update_library(move |l| l.move_playlist_to_folder(&pid, None, now_ms()));
                    }
                },
                if liked_count > 0 {
                    li {
                        Link {
                            to: Route::Library { tab: "liked".into() },
                            title: "{liked_name}",
                            "aria-label": "{liked_name}",
                            "aria-current": liked_active.then_some("page"),
                            class: ROW,
                            div {
                                class: "ow-accent-fill flex h-11 w-11 flex-none items-center justify-center rounded-md",
                                "aria-hidden": "true",
                                Icon { name: "heart", size: 20, filled: true }
                            }
                            div { class: "min-w-0 flex-1 max-[1099px]:hidden",
                                p { class: "truncate text-sm font-semibold text-fg", "{liked_name}" }
                                p { class: "truncate text-xs text-muted", {t_count("common.songs", liked_count)} }
                            }
                        }
                    }
                }
                for sp in smart_lists.iter() {
                    {
                        let is_active = active_smart.as_deref() == Some(sp.id.as_str());
                        let sp_name = sp.name.to_string();
                        rsx! {
                            li { key: "sp-{sp.id}",
                                Link {
                                    to: Route::SmartPlaylist { id: sp.id.to_string() },
                                    title: "{sp_name}",
                                    "aria-label": "{sp_name}",
                                    "aria-current": is_active.then_some("page"),
                                    class: ROW,
                                    div {
                                        class: "flex h-11 w-11 flex-none items-center justify-center rounded-md bg-surface text-muted",
                                        "aria-hidden": "true",
                                        Icon { name: "sliders-horizontal", size: 20 }
                                    }
                                    div { class: "min-w-0 flex-1 max-[1099px]:hidden",
                                        p { class: "truncate text-sm font-semibold text-fg", "{sp_name}" }
                                        p { class: "truncate text-xs text-muted", {t("smart.badge")} }
                                    }
                                }
                            }
                        }
                    }
                }
                for folder in folders.iter() {
                    {
                        let fid = folder.id.to_string();
                        let fname = folder.name.to_string();
                        let is_collapsed = collapsed().contains(&fid);
                        let members: Vec<_> = lib
                            .playlists
                            .iter()
                            .filter(|p| p.folder_id.as_deref() == Some(fid.as_str()))
                            .cloned()
                            .collect();
                        let toggle_id = fid.clone();
                        let drop_id = fid.clone();
                        rsx! {
                            li {
                                key: "sf-{fid}",
                                ondragover: move |ev| ev.prevent_default(),
                                ondrop: move |ev| {
                                    ev.stop_propagation();
                                    ev.prevent_default();
                                    if let Some(pid) = dragged.take() {
                                        let target = drop_id.clone();
                                        update_library(move |l| l.move_playlist_to_folder(&pid, Some(&target), now_ms()));
                                    }
                                },
                                button {
                                    r#type: "button",
                                    title: "{fname}",
                                    "aria-label": "{fname}",
                                    class: "ow-trow flex h-11 w-full items-center gap-2.5 rounded-md px-2 text-left hover:bg-hover max-[1099px]:justify-center max-[1099px]:px-0",
                                    onclick: move |_| {
                                        let mut set = collapsed.write();
                                        if !set.remove(&toggle_id) {
                                            set.insert(toggle_id.clone());
                                        }
                                    },
                                    Icon { name: if is_collapsed { "folder" } else { "folder-open" }, size: 18 }
                                    span { class: "min-w-0 flex-1 truncate text-sm font-semibold text-fg max-[1099px]:hidden", "{fname}" }
                                    span { class: "text-xs text-muted max-[1099px]:hidden", "{members.len()}" }
                                }
                                if !is_collapsed {
                                    for p in members {
                                        {
                                            let is_active = active.as_deref() == Some(p.id.as_str());
                                            let drag_id = p.id.to_string();
                                            rsx! {
                                                div {
                                                    key: "{p.id}",
                                                    draggable: true,
                                                    ondragstart: move |_| dragged.set(Some(drag_id.clone())),
                                                    ondragend: move |_| dragged.set(None),
                                                    SidebarPlaylistRow { p, is_active, indented: true }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                for p in items {
                    {
                        let is_active = active.as_deref() == Some(p.id.as_str());
                        let drag_id = p.id.to_string();
                        rsx! {
                            li {
                                key: "{p.id}",
                                draggable: true,
                                ondragstart: move |_| dragged.set(Some(drag_id.clone())),
                                ondragend: move |_| dragged.set(None),
                                SidebarPlaylistRow { p, is_active, indented: false }
                            }
                        }
                    }
                }
            }
        }
        NewPlaylistDialog {}
    }
}
