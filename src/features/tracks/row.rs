//! One 56px row of a `TrackList`: index / play, cover, title + artist, album, duration, like, menu.

use dioxus::prelude::*;

use super::actions::{open_album, open_artist};
use super::menu::{MenuExtras, TrackMenuItems};
use super::state::toggle_like;
use crate::backend::provider::{route_id, ProviderId};
use crate::i18n::{t, t_args};
use crate::model::Track;
use crate::ui::{ContextMenu, Cover, DropdownMenu, Icon, IconButton, IconButtonSize, MenuAlign};
use crate::util::format_time;

/// Grid template shared by the rows and the sticky header of a track table.
pub fn columns(show_album: bool, show_extra: bool) -> &'static str {
    match (show_album, show_extra) {
        (false, false) => "grid-cols-[40px_minmax(0,1fr)_56px_40px_40px]",
        (true, false) => "grid-cols-[40px_minmax(0,2fr)_minmax(0,1.3fr)_56px_40px_40px]",
        (false, true) => "grid-cols-[40px_minmax(0,1fr)_72px_56px_40px_40px]",
        (true, true) => "grid-cols-[40px_minmax(0,2fr)_minmax(0,1.3fr)_72px_56px_40px_40px]",
    }
}

/// Equalizer glyph of the playing row (three bars; still while paused).
#[component]
pub fn Equalizer(#[props(default)] paused: bool) -> Element {
    let id = use_hook(|| crate::ui::next_id("eq"));
    let drop_id = id.clone();
    use_drop(move || {
        crate::ui::dom::apply(crate::ui::dom::Update::EqWatch {
            id: &drop_id,
            watch: false,
        })
    });
    rsx! {
        span { id: "{id}", class: "ow-eq", "data-paused": paused.then_some("true"), "aria-hidden": "true",
            onmounted: move |_| crate::ui::dom::apply(crate::ui::dom::Update::EqWatch { id: &id, watch: true }),
            i {}
            i {}
            i {}
        }
    }
}

/// Human-readable source label for a track id. Returns `None` for YouTube when `include_youtube`
/// is `false` (library, playlists, queue) so only search results pill every row.
pub fn source_label(id: &str, include_youtube: bool) -> Option<String> {
    match route_id(id)? {
        ProviderId::YouTube => {
            include_youtube.then(|| ProviderId::YouTube.display_name().to_owned())
        }
        ProviderId::Local => Some(t("source.local")),
        other => Some(other.display_name().to_owned()),
    }
}

#[component]
pub fn SourcePill(id: String, #[props(default)] include_youtube: bool) -> Element {
    let Some(label) = source_label(&id, include_youtube) else {
        return rsx! {};
    };
    rsx! {
        span {
            class: "ow-source-pill max-w-28 flex-none truncate rounded-full border border-line bg-surface-2 px-2 py-0.5 text-[11px] font-medium text-muted",
            title: "{label}",
            "{label}"
        }
    }
}

/// "3:45", or an empty string when the duration is unknown.
pub fn duration_label(ms: u64) -> String {
    if ms == 0 {
        String::new()
    } else {
        format_time(ms as f64 / 1000.0)
    }
}

#[component]
fn ArtistLinks(track: Track) -> Element {
    if track.artists.is_empty() {
        let key = if track.is_local() {
            "common.local_file"
        } else {
            "common.unknown_artist"
        };
        return rsx! { "{t(key)}" };
    }
    let last = track.artists.len() - 1;
    rsx! {
        for (i, a) in track.artists.iter().enumerate() {
            {
                let id = a.id.to_string();
                let sep = if i < last { ", " } else { "" };
                rsx! {
                    if id.is_empty() {
                        span { "{a.name}{sep}" }
                    } else {
                        button {
                            r#type: "button",
                            class: "rounded-sm hover:text-fg hover:underline",
                            onclick: move |_| open_artist(&id),
                            "{a.name}"
                        }
                        "{sep}"
                    }
                }
            }
        }
    }
}

#[component]
pub fn TrackRow(
    track: Track,
    index: usize,
    count: usize,
    liked: bool,
    current: bool,
    playing: bool,
    #[props(default = true)] show_album: bool,
    /// Text for the optional extra column (e.g. the time a song was played).
    #[props(default)]
    extra: Option<String>,
    #[props(default)] show_all_sources: bool,
    #[props(default)] reorderable: bool,
    #[props(default)] removable: bool,
    /// Saved for offline listening: a small mark after the title.
    #[props(default)]
    downloaded: bool,
    /// Bulk selection mode: a checkbox replaces the number and a click toggles the row.
    #[props(default)]
    selecting: bool,
    #[props(default)] selected: bool,
    #[props(default)] on_select: EventHandler<usize>,
    #[props(default)] dragging: bool,
    #[props(default)] drop_target: bool,
    #[props(default)] drop_below: bool,
    on_play: EventHandler<usize>,
    on_double: EventHandler<usize>,
    on_add_to_playlist: EventHandler<Track>,
    on_remove: EventHandler<usize>,
    on_move: EventHandler<(usize, isize)>,
    on_drag_start: EventHandler<usize>,
    on_drag_over: EventHandler<usize>,
) -> Element {
    let extras = MenuExtras {
        can_move_up: reorderable && index > 0,
        can_move_down: reorderable && index + 1 < count,
        removable,
    };
    let show_extra = extra.is_some();
    let cols = columns(show_album, show_extra);
    let tone = "";
    let mark = match (drop_target, drop_below) {
        (true, true) => "shadow-[inset_0_-2px_0_var(--ow-accent)]",
        (true, false) => "shadow-[inset_0_2px_0_var(--ow-accent)]",
        _ => "",
    };
    let pad = if reorderable { "pl-6 pr-2" } else { "px-2" };
    let local_row = if track.is_local() {
        "ow-track-row-local"
    } else {
        ""
    };
    let faded = if dragging { "opacity-40" } else { "" };
    let title_tone = if current {
        "text-accent-text"
    } else {
        "text-fg"
    };
    let pause_now = current && playing;
    let play_label = if pause_now {
        t("common.pause")
    } else {
        t_args("home.play_card", &[("title", track.title.as_str())])
    };
    let hover_icon = if pause_now { "pause" } else { "play" };
    let like_label = if liked {
        t("track.unlike")
    } else {
        t("track.like")
    };
    let menu_label = t("common.more");
    let album = track.album.clone();
    let album_title = album.as_ref().map(|a| a.title.to_string());
    let like_track = track.clone();
    let cover = track.cover.as_ref().map(|c| c.url.to_string());
    let duration = duration_label(track.duration_ms);
    let items = move || {
        rsx! {
            TrackMenuItems {
                track: track.clone(),
                liked,
                extras,
                on_add_to_playlist,
                on_move: move |d| on_move.call((index, d)),
                on_remove: move |_| on_remove.call(index),
            }
        }
    };
    let (title, artist_track, license) = (
        like_track.title.clone(),
        like_track.clone(),
        like_track.license.clone(),
    );
    let artist_names = like_track.artists_label();
    if cfg!(target_os = "android") {
        let meta_provider = source_label(like_track.id.as_str(), show_all_sources);
        let mut meta_parts: Vec<String> = Vec::new();
        if let Some(p) = meta_provider {
            meta_parts.push(p);
        }
        if let Some(x) = extra.as_deref().filter(|s| !s.is_empty()) {
            meta_parts.push(x.to_owned());
        }
        if !duration.is_empty() {
            meta_parts.push(duration.clone());
        }
        if let Some(lic) = license.as_deref().filter(|s| !s.is_empty()) {
            meta_parts.push(lic.to_owned());
        }
        let meta_line = meta_parts.join(" · ");
        let artist_display = if artist_names.is_empty() {
            if like_track.is_local() {
                t("common.local_file")
            } else {
                t("common.unknown_artist")
            }
        } else {
            artist_names.clone()
        };
        let is_missing = crate::store::library()
            .get()
            .is_missing_local(like_track.id.as_str());
        return rsx! {
            div {
                role: "listitem",
                "data-index": "{index}",
                "aria-current": current.then_some("true"),
                class: "ow-trow ow-mobile-track-row {local_row} relative flex min-h-[68px] w-full min-w-0 items-center gap-2 rounded-xl px-2 py-2 {mark} {faded}",
                if selecting {
                    button {
                        r#type: "button",
                        role: "checkbox",
                        "aria-checked": "{selected}",
                        "aria-label": "{title}",
                        class: "ow-row-icon-btn flex h-10 w-10 flex-none items-center justify-center rounded-full",
                        onclick: move |e| {
                            e.stop_propagation();
                            on_select.call(index);
                        },
                        Icon {
                            name: if selected { "checkbox-checked" } else { "checkbox" },
                            size: 22,
                            class: if selected { "text-accent-text" } else { "text-muted" },
                        }
                    }
                }
                button {
                    r#type: "button",
                    "aria-label": "{play_label}",
                    class: "ow-mobile-track-main flex min-w-0 flex-1 items-center gap-3 rounded-lg text-left active:scale-[0.99] transition-transform duration-(--ow-dur-press)",
                    onclick: move |_| {
                        if selecting {
                            on_select.call(index);
                        } else {
                            on_play.call(index);
                        }
                    },
                    div { class: "relative flex-none",
                        Cover { src: cover, size: 48, alt: "" }
                        if current {
                            span {
                                class: "absolute inset-0 flex items-center justify-center rounded-md bg-black/55 text-white",
                                Equalizer { paused: !playing }
                            }
                        }
                    }
                    div { class: "min-w-0 flex-1",
                        div { class: "flex min-w-0 items-center gap-1.5",
                            span { class: "truncate text-[15px] font-semibold leading-snug {title_tone}", "{title}" }
                            if downloaded {
                                span { class: "flex-none text-accent-text", title: t("downloads.mark"),
                                    Icon { name: "download", size: 13 }
                                }
                            }
                            if is_missing {
                                span {
                                    class: "flex-none rounded-full border border-amber-500/40 bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-medium text-amber-400",
                                    {t("watched.missing_badge")}
                                }
                            }
                        }
                        p { class: "truncate text-[13px] leading-snug text-muted", "{artist_display}" }
                        if !meta_line.is_empty() {
                            p { class: "truncate text-[12px] leading-tight tabular-nums text-faint", "{meta_line}" }
                        }
                    }
                }
                div { class: "ow-mobile-track-actions flex flex-none items-center gap-0",
                    IconButton {
                        icon: "heart",
                        label: like_label,
                        size: IconButtonSize::Sm,
                        class: "ow-row-icon-btn",
                        pressed: Some(liked),
                        filled: liked,
                        onclick: move |_| toggle_like(&like_track),
                    }
                    DropdownMenu {
                        icon: "ellipsis",
                        aria_label: menu_label,
                        align: MenuAlign::End,
                        trigger_class: "ow-row-icon-btn",
                        {items()}
                    }
                }
            }
        };
    }
    rsx! {
        ContextMenu { class: "block", label: menu_label.clone(), menu: items(),
            div {
                role: "listitem",
                "data-index": "{index}",
                "aria-current": current.then_some("true"),
                class: "ow-trow {local_row} group relative grid h-14 items-center gap-3 rounded-lg {pad} {cols} {tone} {mark} {faded}",
                onclick: move |_| {
                    if selecting {
                        on_select.call(index);
                    }
                },
                ondoubleclick: move |_| {
                    if !selecting {
                        on_double.call(index);
                    }
                },
                onmouseenter: move |_| on_drag_over.call(index),
                onkeydown: move |e| {
                    if reorderable && e.modifiers().alt() {
                        match e.key() {
                            Key::ArrowUp => {
                                e.prevent_default();
                                on_move.call((index, -1));
                            }
                            Key::ArrowDown => {
                                e.prevent_default();
                                on_move.call((index, 1));
                            }
                            _ => {}
                        }
                    }
                },
                if reorderable {
                    div {
                        "aria-hidden": "true",
                        title: t("playlist.drag_hint"),
                        class: "absolute -left-0.5 top-1/2 flex h-8 w-4 -translate-y-1/2 cursor-grab items-center justify-center text-muted opacity-0 hover:text-fg group-focus-within:opacity-100 group-hover:opacity-100",
                        onmousedown: move |e| {
                            e.prevent_default();
                            on_drag_start.call(index);
                        },
                        Icon { name: "grip-vertical", size: 16 }
                    }
                }
                if selecting {
                    button {
                        r#type: "button",
                        role: "checkbox",
                        "aria-checked": "{selected}",
                        "aria-label": "{title}",
                        class: "flex h-10 w-10 items-center justify-center rounded-full",
                        onclick: move |e| {
                            e.stop_propagation();
                            on_select.call(index);
                        },
                        Icon {
                            name: if selected { "checkbox-checked" } else { "checkbox" },
                            size: 22,
                            class: "text-muted",
                        }
                    }
                } else {
                button {
                    r#type: "button",
                    "aria-label": "{play_label}",
                    class: "flex h-10 w-10 items-center justify-center rounded-full text-sm tabular-nums text-muted hover:text-fg",
                    onclick: move |_| on_play.call(index),
                    span { class: "group-focus-within:hidden group-hover:hidden",
                        if current {
                            span { class: "text-accent-text", Equalizer { paused: !playing } }
                        } else {
                            span { class: if current { "font-semibold text-accent-text" } else { "" }, "{index + 1}" }
                        }
                    }
                    span { class: "hidden text-fg group-focus-within:inline-flex group-hover:inline-flex",
                        Icon { name: hover_icon, size: 18, filled: true }
                    }
                }
                }
                div { class: "flex min-w-0 items-center gap-3",
                    Cover { src: cover, size: 40, alt: "" }
                    div { class: "min-w-0",
                        p { class: "flex min-w-0 items-center gap-1.5 text-sm font-semibold {title_tone}", title: "{title}",
                            span { class: "truncate", "{title}" }
                            if downloaded {
                                span { class: "flex-none text-accent-text", title: t("downloads.mark"),
                                    Icon { name: "download", size: 13 }
                                }
                            }
                            SourcePill { id: like_track.id.to_string(), include_youtube: show_all_sources }
                            if crate::store::library().get().is_missing_local(like_track.id.as_str()) {
                                span {
                                    class: "flex-none rounded-full border border-amber-500/40 bg-amber-500/15 px-2 py-0.5 text-[11px] font-medium text-amber-400",
                                    title: t("watched.missing_badge"),
                                    {t("watched.missing_badge")}
                                }
                            }
                        }
                        p { class: "truncate text-sm text-muted", title: "{artist_names}",
                            ArtistLinks { track: artist_track }
                            if let Some(lic) = license.as_deref() {
                                span { class: "ml-1.5 text-xs text-faint", "· {lic}" }
                            }
                        }
                    }
                }
                if show_album {
                    div {
                        class: "ow-track-album-column min-w-0 truncate text-sm text-muted",
                        title: album_title,
                        if let Some(a) = album {
                            if a.id.is_empty() {
                                "{a.title}"
                            } else {
                                button {
                                    r#type: "button",
                                    class: "max-w-full truncate rounded-sm hover:text-fg hover:underline",
                                    onclick: move |_| open_album(&a.id),
                                    "{a.title}"
                                }
                            }
                        }
                    }
                }
                if let Some(x) = extra {
                    span { class: "text-sm tabular-nums text-muted", "{x}" }
                }
                span { class: "text-right text-sm tabular-nums text-muted", "{duration}" }
                IconButton {
                    icon: "heart",
                    label: like_label,
                    size: IconButtonSize::Sm,
                    pressed: Some(liked),
                    filled: liked,
                    onclick: move |_| toggle_like(&like_track),
                }
                DropdownMenu {
                    icon: "ellipsis",
                    aria_label: menu_label,
                    align: MenuAlign::End,
                    {items()}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{duration_label, source_label};

    #[test]
    fn duration_label_formats_or_hides() {
        assert_eq!(duration_label(0), "");
        assert_eq!(duration_label(225_000), "3:45");
        assert_eq!(duration_label(3_725_000), "1:02:05");
    }

    #[test]
    fn source_label_shows_youtube_only_when_requested() {
        assert_eq!(source_label("dQw4w9WgXcQ", false), None);
        assert_eq!(
            source_label("dQw4w9WgXcQ", true).as_deref(),
            Some("YouTube Music")
        );
        assert_eq!(
            source_label("sc-12345", false).as_deref(),
            Some("SoundCloud")
        );
        assert_eq!(source_label("audius-abc", false).as_deref(), Some("Audius"));
        assert_eq!(
            source_label("jamendo-42", false).as_deref(),
            Some("Jamendo")
        );
        assert_eq!(
            source_label("ia-item_1", false).as_deref(),
            Some("Internet Archive")
        );
        assert_eq!(source_label("local-abc", false).as_deref(), Some("Local"));
    }
}
