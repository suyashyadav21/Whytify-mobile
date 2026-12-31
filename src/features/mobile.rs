//! Android-first application shell and the real-data More screen.

#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use dioxus::prelude::*;

use crate::features::player::PlayerRoot;
use crate::features::shell::pages::Page;
use crate::i18n::{t, t_count};
use crate::player::controller as ctl;
use crate::routes::Route;
use crate::ui::{Emblem, Icon};

pub static MOBILE_SEARCH_QUERY: GlobalSignal<String> = Signal::global(String::new);
static MOBILE_ROUTE_HISTORY: GlobalSignal<Vec<Route>> = Signal::global(Vec::new);
static SKIP_NEXT_ROUTE_TARGET: GlobalSignal<Option<Route>> = Signal::global(|| None);
pub static CURRENT_MOBILE_ROUTE: GlobalSignal<String> = Signal::global(|| "/".to_owned());
const MAX_MOBILE_HISTORY: usize = 32;

fn record_mobile_route(history: &mut Vec<Route>, route: Route) {
    if let Some(last) = history.last_mut() {
        if same_mobile_page(last, &route) {
            *last = route;
            return;
        }
    }
    history.push(route);
    if history.len() > MAX_MOBILE_HISTORY {
        let excess = history.len() - MAX_MOBILE_HISTORY;
        history.drain(0..excess);
    }
}

fn same_mobile_page(left: &Route, right: &Route) -> bool {
    match (left, right) {
        (Route::Search { .. }, Route::Search { .. }) => true,
        _ => left == right,
    }
}

fn record_mobile_navigation(history: &mut Vec<Route>, source: Route, destination: Route) {
    record_mobile_route(history, source);
    record_mobile_route(history, destination);
}

fn remember_mobile_navigation(source: Route, destination: Route) {
    let mut history = MOBILE_ROUTE_HISTORY.write();
    record_mobile_navigation(&mut history, source, destination);
}

fn pop_route(history: &mut Vec<Route>) -> Option<Route> {
    if history.len() < 2 {
        return None;
    }
    history.pop();
    history.last().cloned()
}

/// Consume any one-shot skip target set by `navigate_mobile_back` using an explicitly
/// short-lived write guard (avoids Rust 2021 `if let` temporary-lifetime `AlreadyBorrowedError`
/// when reading via `.peek()` and then clearing via `.write()`).
fn consume_skip_target(route: &Route) -> bool {
    let expected = {
        let mut slot = SKIP_NEXT_ROUTE_TARGET.write();
        slot.take()
    };
    expected.is_some_and(|exp| same_mobile_page(&exp, route))
}

fn record_mobile_route_changed(history: &mut Vec<Route>, route: Route) -> bool {
    if history.last() == Some(&route) {
        return false;
    }
    record_mobile_route(history, route);
    true
}

fn handle_mobile_route_effect(route: Route) {
    let route_str = route.to_string();
    if *CURRENT_MOBILE_ROUTE.peek() != route_str {
        *CURRENT_MOBILE_ROUTE.write() = route_str;
    }
    if consume_skip_target(&route) {
        return;
    }
    // OPT-5: NavItem's onclick already records `(source, destination)` synchronously before
    // navigation commits; peeking avoids an unconditional write notification (which previously
    // forced a second 36-byte MobileShell edit batch ~20 ms after every tab swap).
    if MOBILE_ROUTE_HISTORY.peek().last() == Some(&route) {
        return;
    }
    let mut history = MOBILE_ROUTE_HISTORY.write();
    record_mobile_route_changed(&mut history, route);
}

pub fn pop_mobile_back_route() -> Option<Route> {
    let mut history = MOBILE_ROUTE_HISTORY.write();
    pop_route(&mut history)
}

/// Unified Android back dispatcher (U02): closes top overlay first, then pops the
/// single authoritative `MOBILE_ROUTE_HISTORY` stack without re-recording the popped route.
pub fn navigate_mobile_back(nav: dioxus::router::Navigator) {
    if crate::features::player::state::close_top_overlay() {
        return;
    }
    if let Some(target) = pop_mobile_back_route() {
        *SKIP_NEXT_ROUTE_TARGET.write() = Some(target.clone());
        nav.replace(target);
    } else {
        nav.go_back();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Home,
    Search,
    Library,
    More,
}

impl Tab {
    const ALL: [Self; 4] = [Self::Home, Self::Search, Self::Library, Self::More];

    fn route(self) -> Route {
        match self {
            Self::Home => Route::Home {},
            Self::Search => Route::search_route(&MOBILE_SEARCH_QUERY.peek()),
            Self::Library => Route::Library {
                tab: "playlists".into(),
            },
            Self::More => Route::More {},
        }
    }

    fn label(self) -> String {
        match self {
            Self::Home => t("nav.home"),
            Self::Search => t("search.title"),
            Self::Library => t("library.title"),
            Self::More => t(if cfg!(target_os = "android") {
                "nav.more"
            } else {
                "common.more"
            }),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Search => "search",
            Self::Library => "library",
            Self::More => "more",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Home => "house",
            Self::Search => "search",
            Self::Library => "library",
            Self::More => "ellipsis",
        }
    }

    fn matches(self, route: &Route) -> bool {
        match self {
            Self::Home => matches!(route, Route::Home {}),
            Self::Search => matches!(route, Route::Search { .. }),
            Self::Library => matches!(
                route,
                Route::Library { .. }
                    | Route::Playlist { .. }
                    | Route::SmartPlaylist { .. }
                    | Route::DuplicatesPage {}
                    | Route::Album { .. }
                    | Route::Artist { .. }
            ),
            Self::More => matches!(
                route,
                Route::More {}
                    | Route::Settings { .. }
                    | Route::Stats {}
                    | Route::RadioPage {}
                    | Route::PodcastsPage {}
            ),
        }
    }
}

#[component]
pub fn MobileShell() -> Element {
    let route = use_route::<Route>();
    let nav = navigator();
    let active = Tab::ALL
        .into_iter()
        .find(|tab| tab.matches(&route))
        .unwrap_or(Tab::Home);
    use_effect(use_reactive!(|route| {
        handle_mobile_route_effect(route);
    }));
    let has_history = use_memo(|| MOBILE_ROUTE_HISTORY.read().len() > 1);
    let can_handle_back = !matches!(&route, Route::Home {})
        || has_history()
        || *crate::features::shell::slots::OPEN_IMPORT.read()
        || *crate::features::library::new_dialog::OPEN_NEW_PLAYLIST.read()
        || crate::features::player::state::DRAWER.read().is_some()
        || *crate::features::player::state::FULLSCREEN.read()
        || *crate::features::player::state::SHORTCUTS_OPEN.read();
    use_effect(use_reactive!(|route| {
        if let Route::Search { q } = route {
            if *MOBILE_SEARCH_QUERY.peek() != q {
                *MOBILE_SEARCH_QUERY.write() = q;
            }
        }
    }));
    use_effect(use_reactive!(|active| {
        crate::ui::dom::apply(crate::ui::dom::Update::TabScroll { tab: active.key() });
    }));
    // B3 closure: Memoize `has_track` to a boolean so `MobileShell` only rerenders when track
    // presence actually flips (`false <-> true`), not on `playing` toggles or metadata ticks.
    let has_track_memo = use_memo(move || ctl::NOW_PLAYING.read().track_id.is_some());
    let has_track = has_track_memo();
    let home_link_source = route.clone();
    let settings_link_source = route.clone();
    let home_link_destination = Route::Home {};
    let settings_link_destination = settings_entry_route();
    let back_nav = nav;

    rsx! {
        div {
            class: "ow-mobile-shell relative z-10 flex h-[100dvh] min-h-0 w-full overflow-hidden text-fg",
            "data-mobile-can-back": if can_handle_back { "true" } else { "false" },
            button {
                r#type: "button",
                class: "hidden",
                tabindex: "-1",
                "aria-hidden": "true",
                "data-mobile-back-dispatch": "true",
                onclick: move |_| {
                    navigate_mobile_back(back_nav);
                }
            }
            NavigationRail { active }
            div { class: "flex min-h-0 min-w-0 flex-1 flex-col",
                header { class: "ow-mobile-header flex h-14 flex-none items-center justify-between gap-3 px-4",
                    if route.shows_mobile_header_back() {
                        button {
                            r#type: "button",
                            class: "flex h-12 w-12 flex-none items-center justify-center rounded-full text-muted hover:bg-hover hover:text-fg",
                            "aria-label": t("common.back"),
                            onclick: move |_| navigate_mobile_back(nav),
                            Icon { name: "arrow-left", size: 21 }
                        }
                    }
                    Link {
                        to: home_link_destination.clone(),
                        class: "flex min-h-11 min-w-0 items-center gap-2.5 rounded-lg text-fg",
                        "aria-label": t("nav.home"),
                        onclick: move |_| remember_mobile_navigation(home_link_source.clone(), home_link_destination.clone()),
                        Emblem { height: 16, class: "flex-none text-accent-text" }
                        span { class: "ow-display truncate py-0.5 text-lg font-extrabold leading-[1.25] tracking-tight", "Whytify" }
                    }
                    Link {
                        to: settings_link_destination.clone(),
                        class: "flex h-12 w-12 flex-none items-center justify-center rounded-full text-muted hover:bg-hover hover:text-fg",
                        "aria-label": t("settings.title"),
                        onclick: move |_| remember_mobile_navigation(settings_link_source.clone(), settings_link_destination.clone()),
                        Icon { name: "settings", size: 21 }
                    }
                }
                main {
                    id: "ow-main",
                    class: if has_track { "ow-mobile-main min-h-0 flex-1 overflow-x-hidden overflow-y-auto pb-[calc(11rem+env(safe-area-inset-bottom,0px))]" } else { "ow-mobile-main min-h-0 flex-1 overflow-x-hidden overflow-y-auto pb-24" },
                    "data-has-mini-player": if has_track { "true" } else { "false" },
                    "data-mobile-content": "true",
                    div { class: "ow-enter min-h-full",
                        Outlet::<Route> {}
                    }
                }
                BottomNavigation { active }
            }
            if has_track {
                MiniPlayer {}
            }
            crate::features::import::ImportDialog {}
            crate::features::library::new_dialog::NewPlaylistDialog {}
            crate::features::share::ShareDialog {}
            PlayerRoot {}
        }
    }
}

#[component]
fn NavigationRail(active: Tab) -> Element {
    let current_route = use_route::<Route>();
    let settings_route = settings_entry_route();
    rsx! {
        nav {
            class: "ow-mobile-nav-rail hidden flex-none flex-col items-center gap-2 border-r border-line px-2 py-3",
            "aria-label": "Primary navigation",
            for tab in Tab::ALL {
                NavItem { tab, active: tab == active, rail: true }
            }
            div { class: "flex-1" }
            Link {
                to: settings_route.clone(),
                class: "flex min-h-12 w-16 flex-col items-center justify-center gap-1 rounded-xl text-muted hover:bg-hover hover:text-fg",
                "aria-label": t("settings.title"),
                onclick: move |_| remember_mobile_navigation(current_route.clone(), settings_route.clone()),
                Icon { name: "settings", size: 21 }
                span { class: "max-w-full truncate text-[11px]", {t("settings.title")} }
            }
        }
    }
}

#[component]
fn BottomNavigation(active: Tab) -> Element {
    rsx! {
        nav {
            class: "ow-mobile-nav-bottom flex flex-none items-stretch justify-around border-t border-line px-2 pt-1",
            "aria-label": "Primary navigation",
            for tab in Tab::ALL {
                NavItem { tab, active: tab == active, rail: false }
            }
        }
    }
}

#[component]
fn NavItem(tab: Tab, active: bool, rail: bool) -> Element {
    let current_route = use_route::<Route>();
    let target_route = tab.route();
    let classes = if active {
        "ow-mobile-nav-item ow-nav-active text-accent-text"
    } else {
        "ow-mobile-nav-item text-muted hover:bg-hover hover:text-fg"
    };
    let layout = if rail {
        "flex min-h-14 w-16 flex-col items-center justify-center gap-1 rounded-xl"
    } else {
        "flex min-h-14 min-w-16 flex-1 flex-col items-center justify-center gap-1 rounded-xl"
    };
    rsx! {
        Link {
            to: target_route.clone(),
            class: "{classes} {layout}",
            "aria-label": tab.label(),
            "aria-current": active.then_some("page"),
            "data-mobile-tab": true,
            "data-nav-key": tab.key(),
            onclick: move |_| {
                remember_mobile_navigation(current_route.clone(), target_route.clone());
            },
            Icon { name: tab.icon(), size: 22 }
            span { class: "max-w-full whitespace-normal px-1 text-center text-[11px] font-semibold leading-tight", {tab.label()} }
        }
    }
}

/// Mobile More hub. Only routes backed by existing application features are shown.
#[component]
pub fn More() -> Element {
    let settings = crate::store::settings().get();
    let queue_len = crate::player::controller::QUEUE.read().len();
    rsx! {
        Page { title: t(if cfg!(target_os = "android") { "nav.more" } else { "common.more" }),
            div { class: "flex flex-col gap-3",
                MoreLink {
                    source: Route::More {},
                    to: settings_entry_route(),
                    icon: "settings",
                    title: t("settings.title"),
                    detail: t("settings.section.general"),
                }
                MoreLink {
                    source: Route::More {},
                    to: Route::Stats {},
                    icon: "chart-column",
                    title: t("stats.title"),
                    detail: t("library.tab.history"),
                }
                button {
                    r#type: "button",
                    class: "ow-mobile-more-row flex min-h-16 w-full items-center gap-4 rounded-xl border border-line bg-surface px-4 py-2.5 text-left text-fg hover:bg-hover",
                    onclick: move |_| *crate::features::shell::slots::OPEN_IMPORT.write() = true,
                    span { class: "flex h-11 w-11 flex-none items-center justify-center rounded-xl bg-accent-tint text-accent-text",
                        Icon { name: "download", size: 21 }
                    }
                    span { class: "min-w-0 flex-1",
                        span { class: "block text-sm font-semibold leading-snug", {t("home.import_card.title")} }
                        span { class: "block text-xs leading-snug text-muted", {t("home.import_card.body")} }
                    }
                    Icon { name: "chevron-right", size: 19, class: "text-muted" }
                }
                if settings.radio_enabled {
                    MoreLink {
                        source: Route::More {},
                        to: Route::RadioPage {},
                        icon: "radio",
                        title: t("radio.title"),
                        detail: "Enabled stations and favorites",
                    }
                }
                if settings.podcasts_enabled {
                    MoreLink {
                        source: Route::More {},
                        to: Route::PodcastsPage {},
                        icon: "podcast",
                        title: t("podcasts.title"),
                        detail: "Saved podcast feeds and episodes",
                    }
                }
                button {
                    r#type: "button",
                    class: "ow-mobile-more-row flex min-h-16 w-full items-center gap-4 rounded-xl border border-line bg-surface px-4 text-left hover:bg-hover",
                    onclick: move |_| crate::features::player::state::toggle_drawer(crate::features::player::state::DrawerTab::Queue),
                    span { class: "flex h-11 w-11 flex-none items-center justify-center rounded-xl bg-accent-tint text-accent-text",
                        Icon { name: "list-music", size: 21 }
                    }
                    span { class: "min-w-0 flex-1",
                        span { class: "block truncate text-sm font-semibold", {t("queue.title")} }
                        span { class: "block truncate text-xs text-muted", {t_count("common.songs", queue_len)} }
                    }
                    Icon { name: "chevron-right", size: 19, class: "text-muted" }
                }
            }
        }
    }
}

fn settings_entry_route() -> Route {
    Route::Settings {
        section: if cfg!(target_os = "android") {
            "index"
        } else {
            "general"
        }
        .into(),
    }
}

#[component]
fn MoreLink(
    source: Route,
    to: Route,
    icon: &'static str,
    title: String,
    detail: String,
) -> Element {
    let target_route = to.clone();
    rsx! {
        Link {
            to,
            class: "ow-mobile-more-row ow-press flex min-h-16 items-center gap-4 rounded-xl border border-line bg-surface px-4 text-fg hover:bg-hover",
            onclick: move |_| remember_mobile_navigation(source.clone(), target_route.clone()),
            span { class: "flex h-11 w-11 flex-none items-center justify-center rounded-xl bg-accent-tint text-accent-text",
                Icon { name: icon, size: 21 }
            }
            span { class: "min-w-0 flex-1",
                span { class: "block truncate text-sm font-semibold", "{title}" }
                span { class: "block truncate text-xs text-muted", "{detail}" }
            }
            Icon { name: "chevron-right", size: 19, class: "text-muted" }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mini_gesture_requires_a_clear_direction_and_threshold() {
        assert_eq!(mini_gesture(2.0, -3.0), MiniGesture::Tap);
        assert_eq!(mini_gesture(-70.0, 5.0), MiniGesture::Next);
        assert_eq!(mini_gesture(70.0, 5.0), MiniGesture::Previous);
        assert_eq!(mini_gesture(3.0, -70.0), MiniGesture::Expand);
        assert_eq!(mini_gesture(-30.0, 1.0), MiniGesture::Cancel);
        assert_eq!(mini_gesture(-60.0, -58.0), MiniGesture::Cancel);
        assert_eq!(mini_gesture(0.0, 70.0), MiniGesture::Cancel);
        let mut active = Some((7, 100.0, 100.0));
        assert_eq!(
            finish_mini_gesture(&mut active, Some(true), true, 8, 20.0, 100.0),
            None
        );
        assert_eq!(
            finish_mini_gesture(&mut active, Some(true), true, 7, 20.0, 100.0),
            Some(MiniGesture::Next)
        );
        assert_eq!(
            finish_mini_gesture(&mut active, Some(true), true, 7, 20.0, 100.0),
            None
        );
        let mut moved_back = Some((7, 100.0, 100.0));
        assert_eq!(
            finish_mini_gesture(&mut moved_back, Some(true), true, 7, 100.0, 100.0),
            Some(MiniGesture::Cancel)
        );
    }

    #[test]
    fn android_back_from_settings_returns_to_more() {
        let home = Route::Home {};
        let more = Route::More {};
        let settings = Route::Settings {
            section: "index".into(),
        };
        let mut history = Vec::new();

        record_mobile_navigation(&mut history, home.clone(), more.clone());
        record_mobile_navigation(&mut history, more.clone(), settings);

        assert_eq!(pop_route(&mut history), Some(more));
        assert_eq!(pop_route(&mut history), Some(home));
    }

    #[test]
    fn android_back_from_appearance_returns_through_settings_to_more() {
        let home = Route::Home {};
        let more = Route::More {};
        let general = Route::Settings {
            section: "index".into(),
        };
        let appearance = Route::Settings {
            section: "customize".into(),
        };
        let mut history = Vec::new();

        record_mobile_navigation(&mut history, home, more.clone());
        record_mobile_navigation(&mut history, more.clone(), general.clone());
        record_mobile_navigation(&mut history, general.clone(), appearance);

        assert_eq!(pop_route(&mut history), Some(general));
        assert_eq!(pop_route(&mut history), Some(more));
    }

    #[test]
    fn android_back_from_settings_opened_on_home_returns_home() {
        let home = Route::Home {};
        let settings = Route::Settings {
            section: "index".into(),
        };
        let mut history = Vec::new();

        record_mobile_navigation(&mut history, home.clone(), settings);

        assert_eq!(pop_route(&mut history), Some(home));
    }

    #[test]
    fn search_query_replacements_keep_one_back_history_entry() {
        let home = Route::Home {};
        let initial_search = Route::Search { q: String::new() };
        let mut history = Vec::new();

        record_mobile_navigation(&mut history, home.clone(), initial_search);
        for query in ["d", "da", "daf", "daft", "daft punk"] {
            record_mobile_route(&mut history, Route::Search { q: query.into() });
        }

        assert_eq!(history.len(), 2);
        assert_eq!(
            history.last(),
            Some(&Route::Search {
                q: "daft punk".into()
            })
        );
        assert_eq!(pop_route(&mut history), Some(home));
    }

    #[test]
    fn android_back_from_search_returns_to_previous_tab_after_tab_switches() {
        let home = Route::Home {};
        let library_liked = Route::Library {
            tab: "liked".into(),
        };
        let more = Route::More {};
        let search = Route::Search { q: String::new() };
        let mut history = Vec::new();

        for (source, destination) in [
            (home, library_liked.clone()),
            (library_liked.clone(), more.clone()),
            (more.clone(), library_liked.clone()),
            (library_liked.clone(), search.clone()),
        ] {
            record_mobile_navigation(&mut history, source, destination.clone());
            // MobileShell also observes each router change; this must not add a second entry.
            record_mobile_route(&mut history, destination);
        }

        assert_eq!(pop_route(&mut history), Some(library_liked));
        assert_eq!(pop_route(&mut history), Some(more));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MiniGesture {
    Tap,
    Cancel,
    Previous,
    Next,
    Expand,
}

pub(crate) fn mini_gesture(dx: f64, dy: f64) -> MiniGesture {
    if dx.abs() < 10.0 && dy.abs() < 10.0 {
        MiniGesture::Tap
    } else if dx.abs() >= 50.0 && dx.abs() > dy.abs() * 1.25 {
        if dx < 0.0 {
            MiniGesture::Next
        } else {
            MiniGesture::Previous
        }
    } else if dy <= -50.0 && dy.abs() > dx.abs() * 1.25 {
        MiniGesture::Expand
    } else {
        MiniGesture::Cancel
    }
}

pub(crate) fn finish_mini_gesture(
    pointer: &mut Option<(i32, f64, f64)>,
    axis: Option<bool>,
    moved: bool,
    id: i32,
    x: f64,
    y: f64,
) -> Option<MiniGesture> {
    let (active, start_x, start_y) = (*pointer)?;
    if active != id {
        return None;
    }
    *pointer = None;
    let gesture = mini_gesture(x - start_x, y - start_y);
    if (gesture == MiniGesture::Tap && moved)
        || (axis == Some(true) && gesture == MiniGesture::Expand)
        || (axis == Some(false) && matches!(gesture, MiniGesture::Next | MiniGesture::Previous))
    {
        Some(MiniGesture::Cancel)
    } else {
        Some(gesture)
    }
}

/// Isolated progress strip (B3 + B5): subscribes to 4 Hz `ctl::POSITION` ticks alone so the
/// rest of `MiniPlayer` (artwork, title, controls, gestures) never rerenders on position updates,
/// and uses compositor-only `scaleX` instead of layout-triggering `width`.
#[component]
fn MiniPlayerProgress() -> Element {
    let pos = *ctl::POSITION.read();
    let duration = ctl::display_duration();
    let ratio = if duration > 0.0 {
        (pos / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    rsx! {
        div { class: "absolute inset-x-2 bottom-0 h-[2px] overflow-hidden rounded-full bg-surface-2", "aria-hidden": "true",
            div {
                class: "h-full w-full origin-left bg-accent transition-transform duration-150 ease-linear",
                style: format!("transform:scaleX({ratio:.4})"),
            }
        }
    }
}

#[component]
fn MiniPlayer() -> Element {
    let mini_id = use_hook(|| crate::ui::next_id("mini"));
    let drop_id = mini_id.clone();
    use_drop(move || {
        crate::ui::dom::apply(crate::ui::dom::Update::MiniObserve {
            id: &drop_id,
            watch: false,
        })
    });
    let mount_id = mini_id.clone();
    let mut pointer = use_signal(|| None::<(i32, f64, f64)>);
    let mut offset = use_signal(|| 0.0_f64);
    let mut suppress_click = use_signal(|| None::<std::time::Instant>);
    let mut axis = use_signal(|| None::<bool>); // true = horizontal, false = vertical
    let mut moved = use_signal(|| false);
    let Some(track) = ctl::current_track() else {
        return rsx! {};
    };
    let playing = ctl::STATUS.read().is_active();
    let liked = crate::features::player::state::is_current_liked();
    let is_radio = crate::backend::provider::is_radio_id(&track.id);
    let like_label = if is_radio {
        t(if liked {
            "radio.unfavorite"
        } else {
            "radio.favorite"
        })
    } else {
        t(if liked {
            "player.unlike"
        } else {
            "player.like"
        })
    };
    let title = track.title.to_string();
    let artist = track.artists_label();
    let cover = track.cover.as_ref().map(|cover| cover.url.to_string());
    let drag_offset = offset();
    rsx! {
        section {
            id: "{mini_id}",
            class: "ow-mobile-mini fixed z-20 flex items-center gap-1 rounded-xl border border-line px-2",
            onmounted: move |_| crate::ui::dom::apply(crate::ui::dom::Update::MiniObserve { id: &mount_id, watch: true }),
            role: "region",
            "aria-label": t("player.mini"),
            MiniPlayerProgress {}
            button {
                r#type: "button",
                id: "ow-mobile-mini-gesture",
                class: "ow-mini-open flex min-w-0 min-h-12 flex-1 items-center gap-2.5 rounded-lg px-1 text-left",
                "aria-label": format!("{}: {} — {}", t("player.fullscreen"), title, artist),
                onpointerdown: move |e| {
                    suppress_click.set(None);
                    axis.set(None);
                    moved.set(false);
                    let p = e.client_coordinates();
                    pointer.set(Some((e.pointer_id(), p.x, p.y)));
                    crate::ui::dom::apply(crate::ui::dom::Update::Capture { id: "ow-mobile-mini-gesture", pointer: e.pointer_id() });
                },
                onpointermove: move |e| {
                    if let Some((id, x, y)) = pointer() {
                        if id == e.pointer_id() {
                            let p = e.client_coordinates();
                            let dx = p.x - x;
                            let dy = p.y - y;
                            if dx.abs() >= 10.0 || dy.abs() >= 10.0 { moved.set(true); }
                            if axis().is_none() {
                                if dx.abs() >= 10.0 && dx.abs() > dy.abs() * 1.25 { axis.set(Some(true)); }
                                else if dy.abs() >= 10.0 && dy.abs() > dx.abs() * 1.25 { axis.set(Some(false)); }
                            }
                            offset.set(if axis() == Some(true) { dx.clamp(-100.0, 100.0) } else { 0.0 });
                        }
                    }
                },
                onpointerup: move |e| {
                    let mut current = pointer();
                    let p = e.client_coordinates();
                    if let Some(gesture) = finish_mini_gesture(&mut current, axis(), moved(), e.pointer_id(), p.x, p.y) {
                            pointer.set(current);
                            offset.set(0.0);
                            if gesture != MiniGesture::Tap { suppress_click.set(Some(std::time::Instant::now())); }
                            match gesture {
                                MiniGesture::Next => {
                                    #[cfg(feature = "lifecycle-diagnostics")]
                                    crate::lifecycle_diagnostics::event("ui_mini_next", *crate::lifecycle_diagnostics::RENDER_REVISION.peek(), 0);
                                    ctl::next();
                                    #[cfg(target_os = "android")]
                                    crate::features::player::reconcile_latest_snapshot();
                                }
                                MiniGesture::Previous => {
                                    #[cfg(feature = "lifecycle-diagnostics")]
                                    crate::lifecycle_diagnostics::event("ui_mini_previous", *crate::lifecycle_diagnostics::RENDER_REVISION.peek(), 0);
                                    ctl::previous();
                                }
                                MiniGesture::Expand => *crate::features::player::state::FULLSCREEN.write() = true,
                                MiniGesture::Tap | MiniGesture::Cancel => {}
                            }
                    }
                },
                onpointercancel: move |_| { pointer.set(None); offset.set(0.0); suppress_click.set(Some(std::time::Instant::now())); },
                onclick: move |_| {
                    let suppressed = suppress_click().is_some_and(|at| at.elapsed().as_millis() < 500);
                    suppress_click.set(None);
                    if !suppressed { *crate::features::player::state::FULLSCREEN.write() = true; }
                },
                span {
                    key: "{track.id}",
                    class: "ow-mini-content flex min-w-0 w-full items-center gap-2.5",
                    "data-dragging": pointer().is_some().to_string(),
                    style: format!(
                        "--ow-mini-x:{drag_offset}px;opacity:{:.2}",
                        (1.0 - (drag_offset.abs() / 220.0)).clamp(0.55, 1.0)
                    ),
                    crate::ui::CoverThumb { src: cover, size: 42u32 }
                    span { class: "min-w-0 flex-1",
                        span { class: "block truncate text-sm font-semibold leading-tight", "{title}" }
                        span { class: "block truncate text-xs leading-tight text-muted", "{artist}" }
                    }
                }
            }
            div { class: "ow-mini-controls flex flex-none items-center gap-0.5",
                button {
                    r#type: "button",
                    class: "ow-mini-btn flex h-10 w-10 flex-none items-center justify-center rounded-full text-muted hover:bg-hover hover:text-fg active:scale-95 transition-[transform,colors] duration-(--ow-dur-press)",
                    "aria-label": like_label,
                    "aria-pressed": liked.to_string(),
                    onclick: move |_| crate::features::player::state::toggle_like_current(),
                    Icon {
                        name: "heart",
                        size: 18,
                        filled: liked,
                        class: if liked { "text-accent-text" } else { "" },
                    }
                }
                button {
                    r#type: "button",
                    class: "ow-mini-btn ow-mini-play flex h-10 w-10 flex-none items-center justify-center rounded-full bg-accent text-on-accent active:scale-95 transition-transform duration-(--ow-dur-press)",
                    "aria-label": if playing { t("player.pause") } else { t("player.play") },
                    onclick: move |_| {
                        #[cfg(feature = "lifecycle-diagnostics")]
                        crate::lifecycle_diagnostics::event("ui_mini_toggle", *crate::lifecycle_diagnostics::RENDER_REVISION.peek(), 0);
                        ctl::toggle_pause();
                        #[cfg(target_os = "android")]
                        crate::features::player::reconcile_latest_snapshot();
                    },
                    Icon { name: if playing { "pause" } else { "play" }, size: 18, filled: true }
                }
            }
        }
    }
}

#[cfg(test)]
mod u02_tests {
    use super::*;

    #[test]
    fn history_collapses_search_edits_dedups_tabs_and_bounds_length() {
        let mut h = Vec::new();
        record_mobile_route(&mut h, Route::Home {});
        record_mobile_route(&mut h, Route::Home {});
        assert_eq!(h.len(), 1);

        record_mobile_route(&mut h, Route::Search { q: "H".into() });
        record_mobile_route(&mut h, Route::Search { q: "He".into() });
        record_mobile_route(&mut h, Route::Search { q: "Hello".into() });
        assert_eq!(h.len(), 2);
        assert_eq!(h.last(), Some(&Route::Search { q: "Hello".into() }));

        // Push detail page and pop cleanly back to Search (no loop).
        record_mobile_route(&mut h, Route::Album { id: "a1".into() });
        assert_eq!(pop_route(&mut h), Some(Route::Search { q: "Hello".into() }));
        assert_eq!(pop_route(&mut h), Some(Route::Home {}));
        assert_eq!(pop_route(&mut h), None);

        // Alternating tab switches stay bounded by MAX_MOBILE_HISTORY.
        for i in 0..100 {
            let r = if i % 2 == 0 {
                Route::Home {}
            } else {
                Route::More {}
            };
            record_mobile_route(&mut h, r);
        }
        assert!(h.len() <= MAX_MOBILE_HISTORY);
    }

    #[test]
    fn u02_repro_if_let_peek_clone_then_write_panics_on_real_global_signal() {
        fn app() -> Element {
            let mut ran = use_signal(|| false);
            use_effect(move || {
                if !ran() {
                    ran.set(true);
                    *SKIP_NEXT_ROUTE_TARGET.write() = Some(Route::Library {
                        tab: "playlists".into(),
                    });
                    // Exact pre-fix pattern from MobileShell (Rust 2021 if-let temp lifetime).
                    if let Some(expected) = SKIP_NEXT_ROUTE_TARGET.peek().clone() {
                        *SKIP_NEXT_ROUTE_TARGET.write() = None;
                        let _ = same_mobile_page(&expected, &Route::Search { q: String::new() });
                    }
                }
            });
            rsx! { div {} }
        }
        let err = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut dom = VirtualDom::new(app);
            dom.rebuild_in_place();
            dom.render_immediate(&mut dioxus_core::NoOpMutations);
        }));
        let msg = err
            .expect_err("pre-fix if-let peek().clone() + write() must panic with AlreadyBorrowed")
            .downcast_ref::<String>()
            .cloned()
            .unwrap_or_default();
        assert!(
            msg.contains("AlreadyBorrowed"),
            "unexpected panic message: {msg}"
        );
    }

    #[test]
    fn u02_back_navigation_and_skip_target_never_panic_on_real_global_signal() {
        fn app() -> Element {
            let mut ran = use_signal(|| false);
            use_effect(move || {
                if !ran() {
                    ran.set(true);
                    *MOBILE_ROUTE_HISTORY.write() = Vec::new();
                    *SKIP_NEXT_ROUTE_TARGET.write() = None;

                    // Search -> Library -> More
                    handle_mobile_route_effect(Route::Search { q: "He".into() });
                    handle_mobile_route_effect(Route::Search { q: "Hello".into() });
                    handle_mobile_route_effect(Route::Library {
                        tab: "playlists".into(),
                    });
                    handle_mobile_route_effect(Route::More {});
                    assert_eq!(MOBILE_ROUTE_HISTORY.peek().len(), 3);

                    // Back: More -> Library (skip target matches)
                    let target1 = pop_mobile_back_route().expect("library");
                    assert_eq!(
                        target1,
                        Route::Library {
                            tab: "playlists".into()
                        }
                    );
                    *SKIP_NEXT_ROUTE_TARGET.write() = Some(target1.clone());
                    handle_mobile_route_effect(target1);
                    assert!(SKIP_NEXT_ROUTE_TARGET.peek().is_none());
                    assert_eq!(MOBILE_ROUTE_HISTORY.peek().len(), 2);

                    // Back: Library -> Search (skip target matches — exact live crash path)
                    let target2 = pop_mobile_back_route().expect("search");
                    assert_eq!(target2, Route::Search { q: "Hello".into() });
                    *SKIP_NEXT_ROUTE_TARGET.write() = Some(target2.clone());
                    handle_mobile_route_effect(target2);
                    assert!(SKIP_NEXT_ROUTE_TARGET.peek().is_none());
                    assert_eq!(MOBILE_ROUTE_HISTORY.peek().len(), 1);

                    // Repeated Back on single-entry / empty history
                    assert_eq!(pop_mobile_back_route(), None);
                    *MOBILE_ROUTE_HISTORY.write() = Vec::new();
                    assert_eq!(pop_mobile_back_route(), None);

                    // Mismatched skip target clears cleanly and records the real route
                    *SKIP_NEXT_ROUTE_TARGET.write() = Some(Route::More {});
                    handle_mobile_route_effect(Route::Album { id: "a1".into() });
                    assert!(SKIP_NEXT_ROUTE_TARGET.peek().is_none());
                    assert_eq!(
                        MOBILE_ROUTE_HISTORY.peek().last(),
                        Some(&Route::Album { id: "a1".into() })
                    );

                    // Same-page Search skip ignores differing query
                    *SKIP_NEXT_ROUTE_TARGET.write() = Some(Route::Search { q: "a".into() });
                    handle_mobile_route_effect(Route::Search { q: "b".into() });
                    assert!(SKIP_NEXT_ROUTE_TARGET.peek().is_none());
                    assert_eq!(MOBILE_ROUTE_HISTORY.peek().len(), 1);

                    // Rapid A -> B -> A and nested detail pages
                    handle_mobile_route_effect(Route::Home {});
                    handle_mobile_route_effect(Route::Search { q: String::new() });
                    handle_mobile_route_effect(Route::Home {});
                    handle_mobile_route_effect(Route::Artist { id: "ar1".into() });
                    assert_eq!(pop_mobile_back_route(), Some(Route::Home {}));

                    // Overlay dismissal clears overlay before touching route history
                    let hist_len = MOBILE_ROUTE_HISTORY.peek().len();
                    *crate::features::player::state::FULLSCREEN.write() = true;
                    assert!(crate::features::player::state::close_top_overlay());
                    assert!(!*crate::features::player::state::FULLSCREEN.peek());
                    assert_eq!(MOBILE_ROUTE_HISTORY.peek().len(), hist_len);

                    // Renderer recovery / rapid cycling remains bounded
                    *SKIP_NEXT_ROUTE_TARGET.write() = None;
                    for i in 0..80 {
                        let r = if i % 2 == 0 {
                            Route::Home {}
                        } else {
                            Route::More {}
                        };
                        handle_mobile_route_effect(r);
                    }
                    assert!(MOBILE_ROUTE_HISTORY.peek().len() <= MAX_MOBILE_HISTORY);
                }
            });
            rsx! { div {} }
        }
        let mut dom = VirtualDom::new(app);
        dom.rebuild_in_place();
        dom.render_immediate(&mut dioxus_core::NoOpMutations);
    }

    #[test]
    fn opt5_record_mobile_route_changed_skips_exact_duplicates_and_updates_queries() {
        let mut history = Vec::new();
        assert!(record_mobile_route_changed(&mut history, Route::Home {}));
        assert!(!record_mobile_route_changed(&mut history, Route::Home {}));
        assert_eq!(history.len(), 1);

        assert!(record_mobile_route_changed(
            &mut history,
            Route::Search { q: "hi".into() }
        ));
        assert!(!record_mobile_route_changed(
            &mut history,
            Route::Search { q: "hi".into() }
        ));
        // Updated search query still replaces the top Search entry in place.
        assert!(record_mobile_route_changed(
            &mut history,
            Route::Search { q: "hello".into() }
        ));
        assert_eq!(history.len(), 2);
        assert_eq!(history.last(), Some(&Route::Search { q: "hello".into() }));
        // Back still pops back to Home cleanly.
        assert_eq!(pop_route(&mut history), Some(Route::Home {}));
    }
}
