//! "Discover" rows of Home: what the catalog suggests for the user's language and country (quick
//! picks, new releases, trending songs, charts, top artists) plus its mood chips. Works for any
//! country: the language follows the app, the country the OS region (or, when the OS names none,
//! the connection's country as the server sees it, with world charts). Rows paint from a disk
//! cache first and refresh in the background.

use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

use super::row::{RowHeading, RowSkeleton, ScrollRow};
use super::sections::TrackCards;
use super::taste_cache::{self as cache};
use crate::backend::api;
use crate::features::tracks::actions::{open_album, open_artist, play_artist, play_collection};
use crate::i18n::{language, t, t_args, Lang};
use crate::model::{Discover, Shelf, ShelfItems};
use crate::store::library::now_ms;
use crate::ui::{Button, ButtonSize, ButtonVariant, CoverShape, Icon, MediaCard};

pub const DISCOVER_FILE: &str = "home_discover.json";
/// Rows older than this are fetched again (they still paint while the refresh runs).
const MAX_AGE_MS: u64 = 6 * 60 * 60 * 1000;

/// Language and country the catalog is asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Region {
    pub hl: String,
    pub gl: Option<String>,
}

/// The app language as the catalog spells it, and the OS region's country.
pub fn region() -> Region {
    Region {
        hl: catalog_language(language()).into(),
        gl: os_locale().and_then(|l| country_of(&l)),
    }
}

/// Debug builds only: `WHYTIFY_LOCALE=ja-JP` stands in for the OS locale (to check other regions).
fn os_locale() -> Option<String> {
    #[cfg(debug_assertions)]
    if let Ok(l) = std::env::var("WHYTIFY_LOCALE") {
        return Some(l);
    }
    sys_locale::get_locale()
}

fn catalog_language(lang: Lang) -> &'static str {
    match lang {
        Lang::Pt => "pt-BR",
        Lang::Zh => "zh-CN",
        other => other.code(),
    }
}

/// `tr-TR`, `en_US`, `zh-Hans-CN`, `sr-Latn-RS.UTF-8` → the two-letter country; `None` when the
/// locale names no country (`en`, `C`).
pub fn country_of(locale: &str) -> Option<String> {
    let base = locale.split(['.', '@']).next().unwrap_or("");
    base.split(['-', '_'])
        .skip(1)
        .find(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_alphabetic()))
        .map(str::to_ascii_uppercase)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiscoverCache {
    pub saved_ms: u64,
    pub region: Region,
    pub feed: Discover,
}

impl DiscoverCache {
    fn is_fresh(&self, region: &Region, now_ms: u64) -> bool {
        &self.region == region
            && !self.feed.shelves.is_empty()
            && now_ms.saturating_sub(self.saved_ms) < MAX_AGE_MS
    }
}

fn discover_feed_for_region(cache: Option<&DiscoverCache>, wanted: &Region) -> Option<Discover> {
    cache
        .filter(|c| &c.region == wanted)
        .map(|c| c.feed.clone())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Loading,
    Ready,
    Failed,
}

/// The main feed, kept while Home is left and reopened.
static FEED: GlobalSignal<Option<DiscoverCache>> = Signal::global(|| None);

#[component]
pub fn DiscoverRows(#[props(default)] compact_moods: bool) -> Element {
    let mut status = use_signal(|| Status::Loading);
    let mut nonce = use_signal(|| 0u32);
    // The picked mood: its label and rows (None = the main feed).
    let mut mood = use_signal(|| None::<(String, Option<Discover>)>);
    let feed_guard = use_signal(crate::features::search::logic::RequestGuard::default);
    let mood_guard = use_signal(crate::features::search::logic::RequestGuard::default);
    let wanted = region();
    let effect_wanted = wanted.clone();
    use_effect(use_reactive!(|effect_wanted| {
        let wanted = effect_wanted.clone();
        let _ = nonce();
        let guard = feed_guard.peek().clone();
        let ticket = guard.advance();
        // Reset mood state when region changes so old-region chips/rows cannot linger.
        mood_guard.peek().advance();
        if mood.peek().is_some() {
            mood.set(None);
        }
        let dir = api::data_dir();
        if FEED.peek().as_ref().is_none_or(|c| c.region != wanted) {
            let saved: DiscoverCache = cache::load(&dir, DISCOVER_FILE);
            if saved.region == wanted && !saved.feed.shelves.is_empty() {
                *FEED.write() = Some(saved);
            }
        }
        let fresh = FEED
            .peek()
            .as_ref()
            .is_some_and(|c| c.is_fresh(&wanted, now_ms()));
        if fresh && *nonce.peek() == 0 {
            status.set(Status::Ready);
            return;
        }
        status.set(Status::Loading);
        spawn(async move {
            let res = api::discover(wanted.hl.clone(), wanted.gl.clone(), None).await;
            if !guard.is_current(ticket) {
                return;
            }
            match res {
                Ok(feed) if !feed.shelves.is_empty() => {
                    let c = DiscoverCache {
                        saved_ms: now_ms(),
                        region: wanted,
                        feed,
                    };
                    cache::save(&dir, DISCOVER_FILE, &c);
                    *FEED.write() = Some(c);
                    status.set(Status::Ready);
                }
                _ => status.set(Status::Failed),
            }
        });
    }));
    let feed = discover_feed_for_region(FEED.read().as_ref(), &wanted);
    let failed_empty = status() == Status::Failed && feed.is_none();
    if failed_empty {
        return rsx! {
            section { class: "mb-8",
                RowHeading { title: t("home.discover"), id: "ow-home-discover",
                    Button {
                        variant: ButtonVariant::Ghost,
                        size: ButtonSize::Sm,
                        icon: "refresh-cw",
                        onclick: move |_| nonce += 1,
                        {t("common.retry")}
                    }
                }
                div { class: "ow-mobile-discover-notice flex items-start gap-2.5 rounded-xl border border-line bg-surface px-3.5 py-3 text-sm text-muted",
                    role: "status",
                    Icon { name: "circle-alert", size: 18, class: "mt-0.5 flex-none text-muted" }
                    span { class: "min-w-0 leading-snug", {t("home.discover.offline")} }
                }
            }
        };
    }
    let Some(feed) = feed else {
        return rsx! {
            section { class: "mb-8", "aria-busy": "true",
                RowHeading { title: t("home.discover"), id: "ow-home-discover" }
                RowSkeleton { count: 6 }
            }
        };
    };
    let stale_cached = status() == Status::Failed;
    let picked = mood();
    let shelves = match &picked {
        Some((_, Some(rows))) => rows.shelves.clone(),
        Some((_, None)) => vec![],
        None => feed.shelves.clone(),
    };
    let region = wanted.clone();
    rsx! {
        if stale_cached {
            div { class: "ow-mobile-discover-notice mb-4 flex items-center justify-between gap-2 rounded-xl border border-line bg-surface px-3 py-2 text-xs text-muted",
                role: "status",
                span { class: "min-w-0 leading-snug", {t("home.discover.cached_offline")} }
                Button {
                    variant: ButtonVariant::Ghost,
                    size: ButtonSize::Sm,
                    icon: "refresh-cw",
                    onclick: move |_| nonce += 1,
                    {t("common.retry")}
                }
            }
        }
        if !feed.chips.is_empty() {
            if compact_moods {
                section { class: "mb-5", "aria-label": t("home.moods"),
                    h2 { class: "ow-display mb-2 text-xl font-extrabold text-fg", {t("home.moods")} }
                    div { class: "ow-mobile-mood-grid grid grid-cols-2 gap-2.5", role: "group", "aria-label": t("home.moods"),
                        for (idx, chip) in feed.chips.iter().take(6).enumerate() {
                            {
                                let on = picked.as_ref().is_some_and(|(l, _)| *l == chip.label);
                                let (label, params, region) = (chip.label.clone(), chip.params.clone(), region.clone());
                                let tone = mood_card_tone(idx, on);
                                rsx! {
                                    button {
                                        key: "{chip.label}",
                                        r#type: "button",
                                        "aria-pressed": "{on}",
                                        class: "ow-mobile-mood-card flex min-h-12 w-full items-center rounded-xl border px-3.5 py-2.5 text-left text-sm font-semibold leading-tight transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent {tone}",
                                        onclick: move |_| {
                                            let guard = mood_guard.peek().clone();
                                            let ticket = guard.advance();
                                            if on {
                                                mood.set(None);
                                                return;
                                            }
                                            mood.set(Some((label.clone(), None)));
                                            let (label, params, region) = (label.clone(), params.clone(), region.clone());
                                            spawn(async move {
                                                let rows = api::discover(region.hl, region.gl, Some(params)).await;
                                                if guard.is_current(ticket) {
                                                    mood.set(rows.ok().map(|r| (label, Some(r))));
                                                }
                                            });
                                        },
                                        span { class: "min-w-0 line-clamp-2", "{chip.label}" }
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
                div { class: "mb-6 flex gap-2 overflow-x-auto pb-1 [scrollbar-width:none]", role: "group", "aria-label": t("home.moods"),
                    for chip in feed.chips.iter() {
                        {
                            let on = picked.as_ref().is_some_and(|(l, _)| *l == chip.label);
                            let (label, params, region) = (chip.label.clone(), chip.params.clone(), region.clone());
                            rsx! {
                                button {
                                    key: "{chip.label}",
                                    r#type: "button",
                                    "aria-pressed": "{on}",
                                    class: "inline-flex h-9 flex-none items-center rounded-full px-4 text-sm font-semibold transition-colors duration-(--ow-dur-hover) {chip_tone(on)}",
                                    onclick: move |_| {
                                        let guard = mood_guard.peek().clone();
                                        let ticket = guard.advance();
                                        if on {
                                            mood.set(None);
                                            return;
                                        }
                                        mood.set(Some((label.clone(), None)));
                                        let (label, params, region) = (label.clone(), params.clone(), region.clone());
                                        spawn(async move {
                                            let rows = api::discover(region.hl, region.gl, Some(params)).await;
                                            // U04: Bind completion to the exact request ticket (guards A->B->A).
                                            if guard.is_current(ticket) {
                                                mood.set(rows.ok().map(|r| (label, Some(r))));
                                            }
                                        });
                                    },
                                    "{chip.label}"
                                }
                            }
                        }
                    }
                }
            }
        }
        if matches!(picked, Some((_, None))) {
            section { class: "mb-10", "aria-busy": "true", RowSkeleton { count: 6 } }
        }
        for (i , shelf) in shelves.into_iter().enumerate() {
            ShelfRow { key: "{i}-{shelf.title}", index: i, shelf }
        }
    }
}

fn mood_card_tone(idx: usize, on: bool) -> &'static str {
    if on {
        return "ow-accent-fill border-transparent";
    }
    match idx % 4 {
        0 => "ow-mood-tint-0 border-line text-fg hover:bg-hover",
        1 => "ow-mood-tint-1 border-line text-fg hover:bg-hover",
        2 => "ow-mood-tint-2 border-line text-fg hover:bg-hover",
        _ => "ow-mood-tint-3 border-line text-fg hover:bg-hover",
    }
}

fn chip_tone(on: bool) -> &'static str {
    // Same look as the genre chips of "Türlerin".
    if on {
        "ow-accent-fill"
    } else {
        "border border-line text-muted hover:bg-hover hover:text-fg"
    }
}

fn play_label(title: &str) -> String {
    t_args("home.play_card", &[("title", title)])
}

#[component]
fn ShelfRow(index: usize, shelf: Shelf) -> Element {
    let is_empty = match &shelf.items {
        ShelfItems::Tracks(v) => v.is_empty(),
        ShelfItems::Albums(v) => v.is_empty(),
        ShelfItems::Playlists(v) => v.is_empty(),
        ShelfItems::Artists(v) => v.is_empty(),
    };
    if is_empty {
        return rsx! {};
    }
    let (heading, row) = (
        format!("ow-home-disc-{index}"),
        format!("ow-row-disc-{index}"),
    );
    rsx! {
        section { class: "ow-home-shelf mb-10", "aria-labelledby": "{heading}",
            RowHeading { title: shelf.title, id: heading.clone(), row: row.clone() }
            match shelf.items {
                ShelfItems::Tracks(tracks) => rsx! { TrackCards { tracks, row_id: row } },
                ShelfItems::Albums(albums) => rsx! {
                    ScrollRow { id: row,
                        for a in albums {
                            {
                                let (open, play) = (a.id.to_string(), a.id.to_string());
                                let by = a.artists.iter().map(|r| r.name.to_string()).collect::<Vec<_>>().join(", ");
                                rsx! {
                                    MediaCard {
                                        key: "{a.id}",
                                        title: a.title.to_string(),
                                        subtitle: by,
                                        cover: a.cover.as_ref().map(|c| c.url.to_string()),
                                        play_label: play_label(&a.title),
                                        on_open: move |_| open_album(&open),
                                        on_play: move |_| play_collection(play.clone()),
                                    }
                                }
                            }
                        }
                    }
                },
                ShelfItems::Playlists(lists) => rsx! {
                    ScrollRow { id: row,
                        for p in lists {
                            {
                                let (open, play) = (p.id.to_string(), p.id.to_string());
                                rsx! {
                                    MediaCard {
                                        key: "{p.id}",
                                        title: p.title.to_string(),
                                        subtitle: p.author.as_ref().map(|a| a.to_string()),
                                        cover: p.cover.as_ref().map(|c| c.url.to_string()),
                                        play_label: play_label(&p.title),
                                        on_open: move |_| open_album(&open),
                                        on_play: move |_| play_collection(play.clone()),
                                    }
                                }
                            }
                        }
                    }
                },
                ShelfItems::Artists(artists) => rsx! {
                    ScrollRow { id: row,
                        for a in artists {
                            {
                                let (open, play) = (a.id.to_string(), a.id.to_string());
                                rsx! {
                                    MediaCard {
                                        key: "{a.id}",
                                        title: a.name.to_string(),
                                        subtitle: t("detail.artist"),
                                        cover: a.cover.as_ref().map(|c| c.url.to_string()),
                                        shape: CoverShape::Round,
                                        play_label: play_label(&a.name),
                                        on_open: move |_| open_artist(&open),
                                        on_play: move |_| play_artist(play.clone()),
                                    }
                                }
                            }
                        }
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn country_comes_from_any_locale_spelling() {
        assert_eq!(country_of("tr-TR").as_deref(), Some("TR"));
        assert_eq!(country_of("en_US").as_deref(), Some("US"));
        assert_eq!(country_of("zh-Hans-CN").as_deref(), Some("CN"));
        assert_eq!(country_of("pt_BR.UTF-8").as_deref(), Some("BR"));
        assert_eq!(country_of("sr-Latn-RS@latin").as_deref(), Some("RS"));
        assert_eq!(country_of("en"), None);
        assert_eq!(country_of("C"), None);
        assert_eq!(country_of("es-419"), None);
    }

    #[test]
    fn catalog_languages_are_spelled_as_the_catalog_expects() {
        assert_eq!(catalog_language(Lang::Pt), "pt-BR");
        assert_eq!(catalog_language(Lang::Zh), "zh-CN");
        assert_eq!(catalog_language(Lang::Tr), "tr");
    }

    #[test]
    fn cache_is_fresh_only_for_the_same_region_and_recent() {
        let tr = Region {
            hl: "tr".into(),
            gl: Some("TR".into()),
        };
        let shelf = Shelf {
            title: "x".into(),
            items: ShelfItems::Tracks(vec![]),
        };
        let c = DiscoverCache {
            saved_ms: 1_000,
            region: tr.clone(),
            feed: Discover {
                chips: vec![],
                shelves: vec![shelf],
            },
        };
        assert!(c.is_fresh(&tr, 1_000 + MAX_AGE_MS - 1));
        assert!(!c.is_fresh(&tr, 1_000 + MAX_AGE_MS));
        assert!(!c.is_fresh(
            &Region {
                hl: "en".into(),
                gl: Some("TR".into())
            },
            1_001
        ));
        assert!(!DiscoverCache::default().is_fresh(&Region::default(), 0));
    }

    #[test]
    fn u04_discover_cache_is_never_exposed_for_a_different_region() {
        let us = Region {
            hl: "en".into(),
            gl: Some("US".into()),
        };
        let tr = Region {
            hl: "tr".into(),
            gl: Some("TR".into()),
        };
        let c = DiscoverCache {
            saved_ms: 1_000,
            region: us.clone(),
            feed: Discover {
                chips: vec![],
                shelves: vec![Shelf {
                    title: "US Top".into(),
                    items: ShelfItems::Tracks(vec![]),
                }],
            },
        };
        assert!(discover_feed_for_region(Some(&c), &us).is_some());
        assert!(discover_feed_for_region(Some(&c), &tr).is_none());
    }
}
