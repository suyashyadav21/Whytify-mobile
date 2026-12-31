//! `/`: first-run welcome, the user's own music (recommended, mixes, genres, recent, liked) and
//! what the catalog suggests for their language and country (discover), with an import card.

use dioxus::prelude::*;

use super::discover::DiscoverRows;
use super::logic::{pick_seeds, recent_tracks, MAX_SEEDS, RECENT_MAX};
use super::quick_access::{build_quick_access, library_signature, QuickTarget};
use super::recommend::{GenreRows, Recommended};
use super::row::RowHeading;
use super::sections::{Mixes, TrackCards};
use super::welcome::{finish_onboarding, ActionCards, WelcomeCard};
use crate::features::shell::pages::Page;
use crate::features::shell::slots::OPEN_IMPORT;
use crate::features::tracks::state::library;
use crate::i18n::t;
use crate::routes::Route;
use crate::store;
use crate::ui::{Button, ButtonVariant, Cover, CoverShape, Icon};

/// P76-07: Compact 2-column personalized quick-access grid (max 6 cards; Liked Songs pinned).
/// Recomputes only when `library_signature` changes — never on playback position ticks.
#[component]
fn HomeQuickGrid() -> Element {
    let nav = navigator();
    let liked_label = t("home.quick.liked");
    let sig = use_memo(move || {
        let lib = library();
        library_signature(&lib)
    });
    let cards = use_memo(move || {
        // Gate strictly on `sig()` so unrelated `LIBRARY_REV` bumps (e.g. recent searches or
        // lyric offsets) never re-run ranking.
        let _ = sig();
        let lib = store::library().get();
        build_quick_access(&lib, liked_label.clone(), crate::store::library::now_ms())
    });
    let list = cards();
    if list.is_empty() {
        return rsx! {};
    }
    rsx! {
        section {
            class: "mb-6",
            "aria-label": t("nav.home"),
            div { class: "grid grid-cols-2 gap-2.5",
                for card in list.iter() {
                    {
                        let target = card.target.clone();
                        let title = card.title.clone();
                        let cover = card.cover.clone();
                        let is_liked = matches!(card.target, QuickTarget::Liked);
                        let round_art = card.round_art;
                        rsx! {
                            button {
                                key: "{card.key}",
                                r#type: "button",
                                class: "ow-quick-card flex min-h-14 w-full items-center overflow-hidden rounded-lg border border-line bg-surface text-left transition-colors hover:bg-hover active:bg-press focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent",
                                "aria-label": "{title}",
                                onclick: move |_| match &target {
                                    QuickTarget::Liked => {
                                        nav.push(Route::Library { tab: "liked".into() });
                                    }
                                    QuickTarget::Artist(id) => {
                                        nav.push(Route::Artist { id: id.clone() });
                                    }
                                    QuickTarget::Album(id) => {
                                        nav.push(Route::Album { id: id.clone() });
                                    }
                                    QuickTarget::Playlist(id) => {
                                        nav.push(Route::Playlist { id: id.clone() });
                                    }
                                },
                                if is_liked {
                                    span {
                                        class: "flex h-14 w-14 flex-none items-center justify-center bg-accent/25 text-accent-text",
                                        "aria-hidden": "true",
                                        Icon { name: "heart", size: 22, filled: true }
                                    }
                                } else if round_art {
                                    span {
                                        class: "flex h-14 w-14 flex-none items-center justify-center bg-surface-2 p-1.5",
                                        "aria-hidden": "true",
                                        Cover { src: cover, alt: "", size: 44u32, shape: CoverShape::Round }
                                    }
                                } else {
                                    span {
                                        class: "flex h-14 w-14 flex-none overflow-hidden bg-surface-2",
                                        "aria-hidden": "true",
                                        Cover { src: cover, alt: "", size: 56u32, shape: CoverShape::Square, class: "rounded-none" }
                                    }
                                }
                                span { class: "flex min-w-0 flex-1 items-center px-3 py-1.5",
                                    span { class: "line-clamp-2 text-[13px] font-semibold leading-tight text-fg",
                                        "{title}"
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

#[component]
fn ImportCard() -> Element {
    rsx! {
        section { class: "mb-4", "aria-label": t("home.import_card.title"),
            div { class: "flex items-center gap-4 rounded-xl border border-line bg-surface p-4",
                span { class: "flex h-11 w-11 flex-none items-center justify-center rounded-lg bg-surface-2 text-accent-text",
                    Icon { name: "download", size: 20 }
                }
                div { class: "min-w-0 flex-1",
                    p { class: "text-sm font-semibold text-fg", {t("home.import_card.title")} }
                    p { class: "text-sm text-muted", {t("home.import_card.body")} }
                }
                Button {
                    variant: ButtonVariant::Secondary,
                    onclick: move |_| *OPEN_IMPORT.write() = true,
                    {t("home.import_card.button")}
                }
            }
        }
    }
}

#[component]
fn ExplorePodcastsEntry() -> Element {
    let nav = navigator();
    rsx! {
        section { class: "ow-mobile-podcasts-entry mb-8", "aria-label": t("home.podcasts.title"),
            h2 { class: "ow-display mb-2 text-xl font-extrabold text-fg", {t("home.podcasts.title")} }
            button {
                r#type: "button",
                class: "flex min-h-12 w-full items-center gap-3 rounded-xl border border-line bg-surface px-3.5 py-2.5 text-left text-fg transition-colors hover:bg-hover active:bg-press focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent",
                onclick: move |_| {
                    nav.push(Route::PodcastsPage {});
                },
                span { class: "flex h-8 w-8 flex-none items-center justify-center rounded-lg bg-accent/15 text-accent-text",
                    "aria-hidden": "true",
                    Icon { name: "mic-vocal", size: 18 }
                }
                span { class: "min-w-0 flex-1 text-sm font-semibold leading-snug text-fg",
                    {t("home.podcasts.action")}
                }
                Icon { name: "chevron-right", size: 18, class: "flex-none text-muted" }
            }
        }
    }
}

#[component]
pub fn Home() -> Element {
    let lib = library();
    let mut dismissed = use_signal(|| store::settings().get().onboarding_done);
    let history = &lib.history;
    let has_data = !history.is_empty()
        || !lib.liked.is_empty()
        || !lib.playlists.is_empty()
        || !lib.local_files.is_empty();
    let starter = history.is_empty() && lib.liked.is_empty();
    let mobile_starter = cfg!(target_os = "android") && starter;
    let seeds = pick_seeds(history, &lib.liked, MAX_SEEDS);
    let has_seeds = !seeds.is_empty();
    let recent = recent_tracks(history, RECENT_MAX);
    let liked: Vec<_> = lib.liked.iter().take(RECENT_MAX).cloned().collect();
    let custom = crate::features::settings::boot::CUSTOM.read().clone();
    rsx! {
        Page { title: t("nav.home"),
            if !mobile_starter {
                HomeQuickGrid {}
            }
            if !has_data && !dismissed() {
                WelcomeCard {
                    on_skip: move |_| {
                        finish_onboarding();
                        dismissed.set(true);
                    },
                }
            }
            if starter {
                section { class: if mobile_starter { "mb-5" } else { "mb-10" }, "aria-label": t("home.action.label"),
                    ActionCards {}
                }
            }
            if !seeds.is_empty() {
                if custom.home_recommended {
                    Recommended {}
                }
                if custom.home_mixes {
                    Mixes { seeds }
                }
            }
            if !recent.is_empty() && custom.home_recent {
                section { class: "ow-home-shelf mb-10", "aria-labelledby": "ow-home-recent",
                    RowHeading { title: t("home.recent"), id: "ow-home-recent", row: "ow-row-recent" }
                    TrackCards { tracks: recent, row_id: "ow-row-recent" }
                }
            }
            if custom.home_discover {
                DiscoverRows { compact_moods: mobile_starter }
            }
            if mobile_starter {
                ExplorePodcastsEntry {}
            }
            if has_seeds && custom.home_genres {
                GenreRows {}
            }
            if !liked.is_empty() && custom.home_liked {
                section { class: "ow-home-shelf mb-10", "aria-labelledby": "ow-home-liked",
                    RowHeading { title: t("home.liked"), id: "ow-home-liked", row: "ow-row-liked" }
                    TrackCards { tracks: liked, row_id: "ow-row-liked" }
                }
            }
            if has_data && custom.home_import {
                ImportCard {}
            }
        }
    }
}
