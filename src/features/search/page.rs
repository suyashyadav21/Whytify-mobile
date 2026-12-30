//! `/search?q=`: debounced catalog search with tabs, recent searches and suggestions.

use std::sync::Arc;
use std::time::Duration;

use dioxus::dioxus_core::Task;
use dioxus::prelude::*;

use super::idle::IdleView;
use super::logic::{normalize_query, should_remember_query, Phase, RequestGuard, Tab, DEBOUNCE_MS};
use super::results::{SearchResultsView, SearchStatus};
use crate::backend::import::youtube_video_id;
use crate::backend::{api, Coded};
use crate::features::shell::pages::Page;
use crate::features::tracks::state::remember_search;
use crate::features::tracks::TrackList;
use crate::i18n::t;
use crate::player::controller;
use crate::ui::{SearchInput, TabItem, TabPanel, Tabs};

const GROUP: &str = "search";
static SUBMITTED_QUERY: GlobalSignal<String> = Signal::global(String::new);

/// Bounded 1-slot search cache (B1) so switching away from Search and returning shows the
/// matching completed results immediately without refetching or flashing `Loading`.
/// Keyed by `(term, tab, lang, providers)` so language or provider changes never serve stale
/// results. Never touches `SearchInput` DOM ownership (`S01`).
#[derive(Clone)]
struct CachedSearch {
    term: String,
    tab: Tab,
    lang: crate::i18n::Lang,
    providers: u8,
    results: Arc<crate::model::SearchResults>,
}

fn search_provider_key() -> u8 {
    let s = crate::store::settings().get();
    u8::from(s.provider_audius)
        | (u8::from(s.provider_jamendo) << 1)
        | (u8::from(!s.jamendo_client_id.trim().is_empty()) << 2)
        | (u8::from(s.provider_archive) << 3)
        | (u8::from(s.archive_require_license) << 4)
}

static LAST_SEARCH_CACHE: GlobalSignal<Option<CachedSearch>> = Signal::global(|| None);

fn cached_search_for(
    cache: Option<&CachedSearch>,
    term: &str,
    tab: Tab,
    lang: crate::i18n::Lang,
    providers: u8,
) -> Option<Arc<crate::model::SearchResults>> {
    cache
        .filter(|c| {
            !term.is_empty()
                && c.term == term
                && c.tab == tab
                && c.lang == lang
                && c.providers == providers
        })
        .map(|c| c.results.clone())
}

pub(super) fn request_search_commit(query: &str) {
    *SUBMITTED_QUERY.write() = normalize_query(query);
}

/// Runs the debounced, cancellable search; returns the phase the page should show.
fn use_search(q: String, tab: Tab, nonce: u64) -> Signal<Phase> {
    let term = normalize_query(&q);
    let lang = crate::i18n::language();
    let providers = search_provider_key();
    let link = youtube_video_id(&term).is_some();
    let mut phase = use_signal(|| {
        if term.is_empty() {
            Phase::Idle
        } else if let Some(cached) = cached_search_for(
            LAST_SEARCH_CACHE.peek().as_ref(),
            &term,
            tab,
            lang,
            providers,
        ) {
            Phase::Done(cached)
        } else {
            Phase::Loading
        }
    });
    let guard = use_hook(RequestGuard::default);
    let mut task = use_signal(|| None::<Task>);
    use_effect(use_reactive!(|term, tab, lang, providers, nonce, link| {
        let ticket = guard.advance();
        let old = { task.write().take() };
        if let Some(old) = old {
            old.cancel();
        }
        if term.is_empty() {
            *LAST_SEARCH_CACHE.write() = None;
            phase.set(Phase::Idle);
            return;
        }
        if nonce == 0 {
            if let Some(cached) = cached_search_for(
                LAST_SEARCH_CACHE.peek().as_ref(),
                &term,
                tab,
                lang,
                providers,
            ) {
                phase.set(Phase::Done(cached));
                return;
            }
        } else {
            *LAST_SEARCH_CACHE.write() = None;
        }
        phase.set(Phase::Loading);
        let guard = guard.clone();
        let handle = spawn(async move {
            tokio::time::sleep(Duration::from_millis(DEBOUNCE_MS)).await;
            if !guard.is_current(ticket) {
                return;
            }
            let result = api::search(tab.kind(), &term).await;
            if !guard.is_current(ticket) {
                return;
            }
            match result {
                Ok(r) => {
                    let found = tab.count(&r) > 0;
                    let arc = Arc::new(r);
                    if link && found {
                        controller::play_now(&arc.tracks, 0);
                    }
                    *LAST_SEARCH_CACHE.write() = Some(CachedSearch {
                        term: term.clone(),
                        tab,
                        lang,
                        providers,
                        results: arc.clone(),
                    });
                    phase.set(Phase::Done(arc));
                    if SUBMITTED_QUERY.peek().as_str() == term.as_str() {
                        if should_remember_query(
                            SUBMITTED_QUERY.peek().as_str(),
                            &term,
                            found,
                            link,
                        ) {
                            remember_search(&term);
                        }
                        SUBMITTED_QUERY.write().clear();
                    }
                }
                Err(e) => phase.set(Phase::Failed(e.user_message())),
            }
        });
        task.set(Some(handle));
    }));
    phase
}

#[component]
fn LocalSearchResults(query: String) -> Element {
    let lib = crate::features::tracks::state::library();
    let details: std::collections::HashMap<&str, _> = lib
        .local_details
        .iter()
        .map(|detail| (detail.id.as_str(), detail))
        .collect();
    let mut tracks: Vec<_> = lib
        .local_files
        .iter()
        .filter(|track| {
            crate::backend::android_local::matches_search(
                track,
                details.get(track.id.as_str()).copied(),
                &query,
            )
        })
        .cloned()
        .collect();
    crate::backend::android_local::sort_tracks(&mut tracks);
    if tracks.is_empty() {
        return rsx! {};
    }
    rsx! {
        section { class: "mb-5", "aria-label": crate::features::library::local_tab_label(),
            h2 { class: "mb-2 text-lg font-semibold text-fg", {crate::features::library::local_tab_label()} }
            TrackList { tracks, label: crate::features::library::local_tab_label() }
        }
    }
}

#[component]
pub fn Search(q: String) -> Element {
    let mut picked = use_signal(Tab::default);
    let mut raw_draft = use_signal(|| q.clone());
    let mut last_route_q = use_signal(|| q.clone());
    if *last_route_q.peek() != q {
        last_route_q.set(q.clone());
        raw_draft.set(q.clone());
    }
    let active_q = if cfg!(target_os = "android") {
        raw_draft()
    } else {
        q.clone()
    };
    // A pasted video link finds one song, so it always shows the Songs tab.
    let link = youtube_video_id(&normalize_query(&active_q)).is_some();
    let tab = move || if link { Tab::Songs } else { picked() };
    let mut nonce = use_signal(|| 0u64);
    let phase = use_search(active_q.clone(), tab(), nonce());
    let submit_tab = tab();
    let idle = normalize_query(&active_q).is_empty();
    let items: Vec<TabItem> = Tab::visible_for(cfg!(target_os = "android"))
        .iter()
        .map(|t_| TabItem::new(t_.value(), t(t_.label_key())))
        .collect();
    let page_cls = if cfg!(target_os = "android") {
        "ow-mobile-search-page"
    } else {
        ""
    };
    let input_cls = if cfg!(target_os = "android") {
        "ow-mobile-search-input mb-2.5"
    } else {
        "mb-4"
    };
    let tabs_cls = if cfg!(target_os = "android") {
        "ow-seg ow-mobile-search-tabs mb-2"
    } else {
        "ow-seg mb-6"
    };
    rsx! {
        Page { title: t("search.title"),
            div { class: "{page_cls} flex min-w-0 flex-col",
            if cfg!(target_os = "android") {
                SearchInput {
                    id: "ow-mobile-search",
                    class: input_cls,
                    value: raw_draft(),
                    aria_label: t("search.aria_label"),
                    placeholder: t("search.placeholder"),
                    oninput: move |value: String| {
                        let normalized = normalize_query(&value);
                        if SUBMITTED_QUERY.peek().as_str() != normalized {
                            SUBMITTED_QUERY.write().clear();
                        }
                        raw_draft.set(value.clone());
                        *crate::features::mobile::MOBILE_SEARCH_QUERY.write() = value;
                    },
                    onsubmit: move |value: String| {
                        let term = normalize_query(&value);
                        if term.is_empty() {
                            return;
                        }
                        *SUBMITTED_QUERY.write() = term.clone();
                        let completed = match &*phase.peek() {
                            Phase::Done(results) => submit_tab.count(results) > 0,
                            _ => false,
                        };
                        if completed {
                            let is_link = youtube_video_id(&term).is_some();
                            if should_remember_query(&term, &term, true, is_link) {
                                remember_search(&term);
                            }
                            SUBMITTED_QUERY.write().clear();
                        }
                    },
                }
            }
            SearchStatus { tab: tab(), phase: phase() }
        if !idle {
            LocalSearchResults { query: active_q.clone() }
        }
            if idle {
                IdleView {}
            } else {
                div { class: "ow-enter min-w-0",
                Tabs {
                    items,
                    value: tab().value(),
                    group: GROUP,
                    aria_label: t("search.title"),
                    class: tabs_cls,
                    on_change: move |v: String| picked.set(Tab::parse(&v)),
                }
                TabPanel { value: tab().value(), group: GROUP, focusable: false,
                    crate::ui::LoadingReveal {
                        SearchResultsView {
                            tab: tab(),
                            phase: phase(),
                            on_retry: move |_| nonce += 1,
                        }
                    }
                }
                }
            }
            }
        }
    }
}

#[cfg(test)]
mod b1_tests {
    use super::*;

    #[test]
    fn b1_search_cache_matches_exact_term_tab_language_and_providers() {
        let en = crate::i18n::Lang::En;
        let tr = crate::i18n::Lang::Tr;
        let entry = CachedSearch {
            term: "hello".into(),
            tab: Tab::Songs,
            lang: en,
            providers: 0b001,
            results: Arc::new(crate::model::SearchResults::default()),
        };
        assert!(cached_search_for(Some(&entry), "hello", Tab::Songs, en, 0b001).is_some());
        assert!(cached_search_for(Some(&entry), "hello", Tab::Songs, en, 0b011).is_none());
        assert!(cached_search_for(Some(&entry), "hello", Tab::Songs, tr, 0b001).is_none());
        assert!(cached_search_for(Some(&entry), "hello", Tab::Albums, en, 0b001).is_none());
        assert!(cached_search_for(Some(&entry), "yellow", Tab::Songs, en, 0b001).is_none());
        assert!(cached_search_for(Some(&entry), "", Tab::Songs, en, 0b001).is_none());
    }
}
