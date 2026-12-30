//! "Beğenilenler", "Geçmiş" and "Bilgisayarım" tabs.

use dioxus::prelude::*;
use std::collections::{BTreeMap, HashMap};

use super::actions::{
    add_local_files, add_local_folder, go_to_search, play_all, refresh_local_tags, shuffle_all,
};
use super::logic::{day_label, group_by_day, time_label, DayLabel};
use crate::features::tracks::common::IllustratedEmpty;
use crate::features::tracks::state::{library, update_library};
use crate::features::tracks::TrackList;
use crate::i18n::{t, t_args, t_count};
use crate::model::Track;
use crate::store::library::{now_ms, Library};
use crate::ui::{
    toast, Button, ButtonSize, ButtonVariant, Dialog, DialogSize, GradientPlayButton, PlaySize,
};

/// Gradient play button, Shuffle and the song count; `children` go on the right (desktop).
/// On Android, optional `meta_below` stacks compact status (e.g. "Downloaded") beneath the count.
#[component]
fn PlayBar(
    tracks: Vec<Track>,
    #[props(default)] meta_below: Option<Element>,
    children: Element,
) -> Element {
    let (a, b) = (tracks.clone(), tracks.clone());
    let cls = if cfg!(target_os = "android") {
        "ow-mobile-playbar mb-2 flex flex-wrap items-center gap-2.5"
    } else {
        "mb-5 flex flex-wrap items-center gap-3"
    };
    let count_cls = if cfg!(target_os = "android") {
        "text-sm font-medium text-muted"
    } else {
        "ml-2 text-sm font-medium text-muted"
    };
    rsx! {
        div { class: cls,
            GradientPlayButton { size: PlaySize::Md, label: t("common.play"), onclick: move |_| play_all(&a) }
            Button {
                variant: ButtonVariant::Secondary,
                icon: "shuffle",
                onclick: move |_| shuffle_all(&b),
                {t("common.shuffle")}
            }
            if let Some(below) = meta_below {
                div { class: "ow-mobile-playbar-meta ml-1 flex min-w-0 flex-col justify-center gap-0.5 leading-tight",
                    span { class: count_cls, {t_count("common.songs", tracks.len())} }
                    {below}
                }
            } else {
                span { class: if cfg!(target_os = "android") { "ml-1 text-sm font-medium text-muted" } else { count_cls }, {t_count("common.songs", tracks.len())} }
            }
            if !cfg!(target_os = "android") {
                div { class: "ml-auto flex items-center gap-2", {children} }
            }
        }
    }
}

fn search_button() -> Element {
    rsx! {
        Button { icon: "search", onclick: move |_| go_to_search(), {t("home.action.search")} }
    }
}

#[component]
pub fn LikedTab() -> Element {
    let liked = library().liked.clone();
    let (done, total, busy) = crate::features::downloads::list_progress(&liked);
    let all_downloaded = !busy && total > 0 && done == total;
    let android_meta_below = (cfg!(target_os = "android") && all_downloaded).then(|| {
        rsx! { crate::features::downloads::DownloadedStatus {} }
    });
    let android_dl = (cfg!(target_os = "android") && !liked.is_empty() && !all_downloaded).then(|| {
        rsx! {
            crate::features::downloads::DownloadAllButton { tracks: liked.clone(), compact: true }
        }
    });
    rsx! {
        if !liked.is_empty() {
            PlayBar { tracks: liked.clone(), meta_below: android_meta_below,
                if !cfg!(target_os = "android") {
                    crate::features::downloads::DownloadAllButton { tracks: liked.clone() }
                }
            }
        }
        TrackList {
            sortable: true,
            compact_controls: android_dl,
            tracks: liked,
            label: t("library.tab.liked"),
            empty: rsx! {
                IllustratedEmpty {
                    icon: "heart",
                    title: t("library.empty.liked.title"),
                    text: t("library.empty.liked.body"),
                    {search_button()}
                }
            },
        }
    }
}

#[component]
pub fn LocalTab() -> Element {
    let lib = library();
    let files = lib.local_files.clone();
    let list = files.clone();
    let to_refresh = files.clone();
    let play_files = files.clone();
    let shuffle_files = files.clone();
    let mut view = use_signal(|| "songs".to_owned());
    let scanning = super::actions::local_scan_active();
    let shown_tracks = if view() == "songs" {
        let mut sorted = files.clone();
        crate::backend::android_local::sort_tracks(&mut sorted);
        Some(sorted)
    } else {
        None
    };
    let groups = if view() == "songs" {
        Vec::new()
    } else {
        local_groups(&lib, &files, view().as_str())
    };
    let android = cfg!(target_os = "android");
    let songs_toolbar = if android && view() == "songs" && !files.is_empty() {
        let a = files.clone();
        let b = files.clone();
        Some(rsx! {
            GradientPlayButton { size: PlaySize::Md, label: t("common.play"), onclick: move |_| play_all(&a) }
            Button { size: ButtonSize::Sm, variant: ButtonVariant::Secondary, icon: "shuffle", onclick: move |_| shuffle_all(&b), {t("common.shuffle")} }
        })
    } else {
        None
    };
    let songs_refresh = if android && view() == "songs" && files.len() > 1 {
        let refresh = files.clone();
        Some(rsx! {
            crate::ui::IconButton { icon: "refresh-cw", label: t("library.local.refresh"), size: crate::ui::IconButtonSize::Sm, class: "ow-row-icon-btn", disabled: scanning, onclick: move |_| refresh_local_tags(refresh.clone()) }
        })
    } else {
        None
    };
    rsx! {
        div { class: "mb-3 flex flex-nowrap items-center gap-1 overflow-x-auto rounded-lg border border-line bg-surface p-1", role: "toolbar", "aria-label": crate::features::library::local_tab_label(),
            for (key , label) in [
                ("songs", t("search.tab.songs")),
                ("albums", t("search.tab.albums")),
                ("artists", t("search.tab.artists")),
                ("folders", t("library.local.view.folders")),
            ] {
                button {
                    r#type: "button",
                    class: if view() == key { "ow-compact-tab min-h-10 flex-1 whitespace-nowrap rounded-md bg-surface-2 px-3 text-sm font-semibold text-fg" } else { "ow-compact-tab min-h-10 flex-1 whitespace-nowrap rounded-md px-3 text-sm font-medium text-muted hover:bg-hover hover:text-fg" },
                    "aria-pressed": view() == key,
                    onclick: move |_| view.set(key.to_owned()),
                    "{label}"
                }
            }
        }
        if android {
            if !files.is_empty() && (view() != "songs" || files.len() == 1) {
                div { class: "mb-3 flex items-center gap-2", role: "toolbar", "aria-label": crate::features::library::local_tab_label(),
                    GradientPlayButton { size: PlaySize::Md, label: t("common.play"), onclick: move |_| play_all(&play_files) }
                    Button {
                        size: ButtonSize::Sm,
                        variant: ButtonVariant::Secondary,
                        icon: "shuffle",
                        onclick: move |_| shuffle_all(&shuffle_files),
                        {t("common.shuffle")}
                    }
                    div { class: "ml-auto flex items-center gap-1",
                        crate::ui::IconButton {
                            icon: "refresh-cw",
                            label: t("library.local.refresh"),
                            size: crate::ui::IconButtonSize::Sm,
                            class: "ow-row-icon-btn",
                            disabled: scanning,
                            onclick: move |_| refresh_local_tags(to_refresh.clone()),
                        }
                    }
                }
            }
        } else {
            if !files.is_empty() {
                div { class: "mb-3 flex flex-wrap items-center gap-2",
                    GradientPlayButton { size: PlaySize::Md, label: t("common.play"), onclick: move |_| play_all(&play_files) }
                    Button { variant: ButtonVariant::Secondary, icon: "shuffle", onclick: move |_| shuffle_all(&shuffle_files), {t("common.shuffle")} }
                }
            }
            div { class: "mb-4 flex flex-wrap items-center gap-2", role: "toolbar", "aria-label": crate::features::library::local_tab_label(),
                Button {
                    size: ButtonSize::Md,
                    variant: ButtonVariant::Secondary,
                    icon: "plus",
                    disabled: scanning,
                    onclick: move |_| add_local_files(),
                    {t("library.local.add_file")}
                }
                Button {
                    size: ButtonSize::Md,
                    variant: ButtonVariant::Secondary,
                    icon: "folder-open",
                    disabled: scanning,
                    onclick: move |_| add_local_folder(),
                    {t("library.local.add_folder")}
                }
                Button {
                    size: ButtonSize::Md,
                    variant: ButtonVariant::Ghost,
                    icon: "refresh-cw",
                    loading: scanning,
                    disabled: scanning,
                    onclick: move |_| refresh_local_tags(to_refresh.clone()),
                    {t("library.local.refresh")}
                }
            }
        }
        if scanning {
            div { class: "mb-3 text-sm text-muted", role: "status", {t("library.local.scanning")} }
        }
        if view() == "songs" {
            TrackList {
                sortable: true,
                toolbar_leading: if files.len() > 1 { songs_toolbar } else { None },
                selection_leading: songs_refresh,
                tracks: shown_tracks.unwrap_or_default(),
                show_album: false,
                label: crate::features::library::local_tab_label(),
                on_remove: move |i: usize| {
                    if let Some(track) = list.get(i) {
                        update_library(|l| l.remove_local_file(&track.id));
                        toast(t("library.local.removed"));
                    }
                },
                empty: rsx! {
                    IllustratedEmpty {
                        compact: android,
                        icon: "hard-drive",
                        title: crate::features::library::local_empty_title(),
                        text: t("library.empty.local.body"),
                        if android {
                            div { class: "flex flex-wrap items-center justify-center gap-2",
                                Button {
                                    size: ButtonSize::Sm,
                                    variant: ButtonVariant::Primary,
                                    icon: "plus",
                                    disabled: scanning,
                                    onclick: move |_| add_local_files(),
                                    {t("library.local.add_file")}
                                }
                                Button {
                                    size: ButtonSize::Sm,
                                    variant: ButtonVariant::Secondary,
                                    icon: "folder-open",
                                    disabled: scanning,
                                    onclick: move |_| add_local_folder(),
                                    {t("library.local.add_folder")}
                                }
                            }
                        }
                    }
                }
            }
        } else if groups.is_empty() {
            IllustratedEmpty {
                compact: android,
                icon: if view() == "albums" { "disc-3" } else if view() == "artists" { "users" } else { "folder-open" },
                title: crate::features::library::local_empty_title(),
                text: t("library.empty.local.body"),
            }
        } else {
            for (name , tracks) in groups {
                {
                    let play_tracks = tracks.clone();
                    rsx! {
                section { key: "{view()}-{name}", class: "mb-5",
                    div { class: "mb-2 flex min-h-12 items-center justify-between gap-2",
                        h2 { class: "min-w-0 truncate text-base font-semibold text-fg", "{name}" }
                        Button { variant: ButtonVariant::Ghost, icon: "play", onclick: move |_| play_all(&play_tracks), {t("common.play")} }
                    }
                    TrackList { tracks: tracks.clone(), label: name.clone(), show_album: view() != "albums" }
                }
                    }
                }
            }
        }
    }
}

fn local_groups(lib: &Library, files: &[Track], view: &str) -> Vec<(String, Vec<Track>)> {
    let details: HashMap<&str, _> = lib
        .local_details
        .iter()
        .map(|detail| (detail.id.as_str(), detail))
        .collect();
    let mut groups: BTreeMap<String, Vec<Track>> = BTreeMap::new();
    for track in files {
        let keys: Vec<String> = match view {
            "albums" => track
                .album
                .as_ref()
                .map(|album| vec![album.title.to_string()])
                .unwrap_or_default(),
            "artists" => track
                .artists
                .iter()
                .map(|artist| artist.name.to_string())
                .collect(),
            "folders" => details
                .get(track.id.as_str())
                .and_then(|detail| detail.folder.clone())
                .map(|folder| vec![folder])
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        for key in keys {
            let entries = groups.entry(key).or_default();
            if !entries.iter().any(|entry| entry.id == track.id) {
                entries.push(track.clone());
            }
        }
    }
    groups
        .into_iter()
        .map(|(name, mut tracks)| {
            crate::backend::android_local::sort_tracks(&mut tracks);
            (name, tracks)
        })
        .collect()
}

fn day_text(day: i64, today: i64) -> String {
    match day_label(day, today) {
        DayLabel::Today => t("library.day.today"),
        DayLabel::Yesterday => t("library.day.yesterday"),
        DayLabel::Date { year, month, day } => {
            let now_year = super::logic::civil_from_days(today).0;
            let args = [
                ("day", day.to_string()),
                ("month", t(&format!("library.month.{month}"))),
                ("year", year.to_string()),
            ];
            let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
            let key = if year == now_year {
                "library.date"
            } else {
                "library.date_year"
            };
            t_args(key, &args)
        }
    }
}

#[component]
fn ClearHistoryDialog(open: bool, on_close: EventHandler<()>) -> Element {
    rsx! {
        Dialog {
            open,
            on_close,
            title: t("library.history.confirm_title"),
            description: Some(t("library.history.confirm_body")),
            size: DialogSize::Sm,
            footer: Some(rsx! {
                Button { variant: ButtonVariant::Ghost, onclick: move |_| on_close.call(()), {t("common.cancel")} }
                Button {
                    variant: ButtonVariant::Danger,
                    icon: "trash-2",
                    onclick: move |_| {
                        update_library(|l| l.clear_history());
                        toast(t("library.history.cleared"));
                        on_close.call(());
                    },
                    {t("library.history.clear")}
                }
            }),
            span {}
        }
    }
}

#[component]
pub fn HistoryTab() -> Element {
    let lib = library();
    let mut confirm = use_signal(|| false);
    // C06: Never block non-empty history rendering on async `document::eval("dioxus.send(...)")`
    // (which left Android's History tab completely blank). Read DST-aware UTC offset synchronously
    // on Android via JNI; on desktop start immediately at 0 and refine asynchronously when available.
    #[cfg(target_os = "android")]
    let east = crate::android::local_tz_offset_minutes();
    #[cfg(not(target_os = "android"))]
    let east = {
        let mut tz = use_signal(|| 0i32);
        let offset = use_resource(|| async {
            let mut eval = document::eval("dioxus.send(-new Date().getTimezoneOffset())");
            eval.recv::<i32>().await.ok()
        });
        if let Some(Some(mins)) = *offset.read() {
            if *tz.peek() != mins {
                tz.set(mins);
            }
        }
        let mins = *tz.read();
        mins
    };
    if lib.history.is_empty() {
        return rsx! {
            IllustratedEmpty {
                icon: "history",
                title: t("library.empty.history.title"),
                text: t("library.empty.history.body"),
                {search_button()}
            }
        };
    }
    let groups = group_by_day(&lib.history, east);
    let today = super::logic::local_day(now_ms(), east);
    let times: Vec<String> = lib
        .history
        .iter()
        .map(|h| time_label(h.played_at_ms, east))
        .collect();
    let mut taken = 0usize;
    let rows: Vec<(usize, super::logic::DayGroup, Vec<String>)> = groups
        .into_iter()
        .enumerate()
        .map(|(n, g)| {
            let count = g.tracks.len();
            let slice = times[taken..taken + count].to_vec();
            taken += count;
            (n, g, slice)
        })
        .collect();
    rsx! {
        div { class: "mb-1 flex items-center justify-between gap-2",
            span { class: "text-sm font-medium text-muted", {t_count("common.songs", lib.history.len())} }
            Button {
                variant: ButtonVariant::Secondary,
                icon: "trash-2",
                onclick: move |_| confirm.set(true),
                {t("library.history.clear")}
            }
        }
        for (n , g , group_times) in rows {
            {
                let count = g.tracks.len();
                let heading = day_text(g.day, today);
                let merge_select = cfg!(target_os = "android") && count > 1;
                let group_header = rsx! {
                    div { class: "flex min-w-0 flex-wrap items-baseline gap-x-2.5 gap-y-0.5",
                        h2 { id: "ow-day-{g.day}", class: "ow-display text-2xl font-extrabold tracking-tight text-fg", "{heading}" }
                        span { class: "text-sm text-muted", {t_count("common.songs", count)} }
                    }
                };
                rsx! {
                    section {
                        key: "{g.day}",
                        class: if n > 0 {
                            if cfg!(target_os = "android") { "ow-history-group mb-2 mt-5" } else { "ow-history-group mb-2" }
                        } else if cfg!(target_os = "android") {
                            "mb-2 mt-3"
                        } else {
                            "mb-2"
                        },
                        "aria-labelledby": "ow-day-{g.day}",
                        if !merge_select {
                            div { class: if cfg!(target_os = "android") { "mb-2 flex items-baseline gap-2.5" } else { "mb-3 mt-8 flex items-baseline gap-3" },
                                {group_header.clone()}
                            }
                        }
                        TrackList {
                            tracks: g.tracks,
                            label: heading.clone(),
                            header: n == 0,
                            header_title: merge_select.then_some(group_header),
                            extra: group_times,
                            extra_label: t("tracks.col.played"),
                        }
                    }
                }
            }
        }
        ClearHistoryDialog { open: confirm(), on_close: move |()| confirm.set(false) }
    }
}

#[cfg(test)]
mod history_tests {
    use super::*;
    use crate::model::{ArtistRef, Track};

    fn sample_track(id: &str, title: &str) -> Track {
        Track {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef {
                id: "ar1".into(),
                name: "Artist".into(),
            }],
            cover: None, // Missing artwork must never hide valid history entries.
            duration_ms: 180_000,
            ..Default::default()
        }
    }

    #[test]
    fn history_records_dedupes_orders_and_persists_without_artwork() {
        let mut lib = Library::default();
        let t1 = sample_track("yt-1", "First");
        let t2 = sample_track("yt-2", "Second");
        lib = lib.record_play(&t1, 1_000_000);
        lib = lib.record_play(&t2, 2_000_000);
        lib = lib.record_play(&t1, 3_000_000);
        assert_eq!(lib.history.len(), 2);
        assert_eq!(lib.history[0].track.id.as_str(), "yt-1");
        assert_eq!(lib.history[0].plays, 2);
        assert!(lib.history[0].track.cover.is_none());
        assert_eq!(lib.history[1].track.id.as_str(), "yt-2");
        assert_eq!(lib.history[1].plays, 1);

        // Non-music radio/podcast IDs are excluded.
        let radio = sample_track("radio-12345678-1234-1234-1234-1234567890ab", "Live");
        lib = lib.record_play(&radio, 4_000_000);
        assert_eq!(lib.history.len(), 2);

        // Day grouping works immediately with offset 0 (no blank wait on async eval).
        let groups = group_by_day(&lib.history, 0);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].tracks.len(), 2);
    }
}
