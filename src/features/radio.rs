//! Internet Radio page (`/radio`): opt-in Radio Browser directory + saved station snapshots.

use dioxus::prelude::*;

use crate::backend::api;
use crate::features::shell::pages::Page;
use crate::features::tracks::state::{library, update_library};
use crate::i18n::{t, t_args};
use crate::model::{RadioStation, Track};
use crate::player::{
    controller::{self as ctl, Status, QUEUE, STATUS},
    UNAVAILABLE_RADIO,
};
use crate::store::{self, SettingsChange};
use crate::ui::{
    toast_error, Button, ButtonVariant, EmptyState, IconButton, IconButtonSize, Spinner, TextInput,
    TooltipSide,
};

/// Heart button visual state for a radio station (`(pressed, filled, class)`).
pub fn heart_props(is_fav: bool) -> (Option<bool>, bool, &'static str) {
    if is_fav {
        (Some(true), true, "text-accent-text")
    } else {
        (Some(false), false, "text-muted")
    }
}

#[component]
pub fn RadioPage() -> Element {
    let mut rev = use_signal(|| 0u64);
    let _r = rev();
    let enabled = store::settings().get().radio_enabled;
    let mut tab = use_signal(|| if enabled { "top" } else { "favorites" });
    let mut loading = use_signal(|| false);
    let mut stations: Signal<Vec<RadioStation>> = use_signal(Vec::new);
    let mut loaded_top = use_signal(|| false);
    let mut name = use_signal(String::new);
    let mut tag = use_signal(String::new);
    let mut country = use_signal(String::new);
    let mut language = use_signal(String::new);
    let search_guard = use_signal(crate::features::search::logic::RequestGuard::default);

    let mut run_search = move |n: String, tg: String, c: String, lang: String| {
        let guard = search_guard.peek().clone();
        let ticket = guard.advance();
        loading.set(true);
        spawn(async move {
            let res = api::radio_search(n, tg, c, lang).await;
            if !guard.is_current(ticket) {
                return;
            }
            match res {
                Ok(list) => stations.set(list),
                Err(e) => toast_error(e),
            }
            loading.set(false);
        });
    };

    if enabled && tab() == "top" && !*loaded_top.peek() {
        loaded_top.set(true);
        run_search(String::new(), String::new(), String::new(), String::new());
    }

    let favs = library().radio_favorites.clone();
    let showing: Vec<RadioStation> = if tab() == "favorites" {
        favs.clone()
    } else {
        stations()
    };

    let play_station = move |list: Vec<RadioStation>, idx: usize| {
        api::radio_register_stations(&list);
        let tracks: Vec<Track> = list.iter().map(RadioStation::to_track).collect();
        ctl::play_now(&tracks, idx);
    };

    rsx! {
        Page { title: t("radio.title"),
            if !enabled {
                div { class: "ow-card-glass mb-6 flex flex-wrap items-center justify-between gap-4 p-5",
                    div { class: "min-w-0 flex-1",
                        h2 { class: "text-base font-semibold text-fg", {t("radio.opt_in.title")} }
                        p { class: "mt-1 text-sm text-muted", {t("radio.opt_in.body")} }
                    }
                    Button {
                        variant: ButtonVariant::Primary,
                        onclick: move |_| {
                            let _ = store::settings().update(|s| s.apply(SettingsChange::RadioEnabled(true)));
                            tab.set("top");
                            loaded_top.set(false);
                            rev += 1;
                        },
                        {t("radio.opt_in.enable")}
                    }
                }
            }

            div { class: "mb-4 flex flex-wrap items-center gap-2",
                if enabled {
                    Button {
                        variant: if tab() == "top" { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                        onclick: move |_| {
                            tab.set("top");
                            loaded_top.set(true);
                            run_search(String::new(), String::new(), String::new(), String::new());
                        },
                        {t("radio.tab.top")}
                    }
                    Button {
                        variant: if tab() == "search" { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                        onclick: move |_| {
                            let _ = search_guard.peek().advance();
                            loading.set(false);
                            tab.set("search");
                        },
                        {t("radio.tab.search")}
                    }
                }
                Button {
                    variant: if tab() == "favorites" { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                    onclick: move |_| {
                        let _ = search_guard.peek().advance();
                        loading.set(false);
                        tab.set("favorites");
                    },
                    {t_args("radio.tab.favorites", &[("count", &favs.len().to_string())])}
                }
            }

            if enabled && tab() == "search" {
                form {
                    class: "ow-card-glass mb-5 grid grid-cols-1 gap-3 p-4 sm:grid-cols-2 lg:grid-cols-5",
                    onsubmit: move |e| {
                        e.prevent_default();
                        run_search(name(), tag(), country(), language());
                    },
                    TextInput {
                        aria_label: t("radio.filter.name"),
                        placeholder: t("radio.filter.name"),
                        search_policy: true,
                        value: name(),
                        oninput: move |v| name.set(v),
                    }
                    TextInput {
                        aria_label: t("radio.filter.tag"),
                        placeholder: t("radio.filter.tag"),
                        search_policy: true,
                        value: tag(),
                        oninput: move |v| tag.set(v),
                    }
                    TextInput {
                        aria_label: t("radio.filter.country"),
                        placeholder: t("radio.filter.country"),
                        search_policy: true,
                        value: country(),
                        oninput: move |v| country.set(v),
                    }
                    TextInput {
                        aria_label: t("radio.filter.language"),
                        placeholder: t("radio.filter.language"),
                        search_policy: true,
                        value: language(),
                        oninput: move |v| language.set(v),
                    }
                    Button {
                        variant: ButtonVariant::Primary,
                        icon: "search",
                        disabled: loading(),
                        onclick: move |_| run_search(name(), tag(), country(), language()),
                        {t("radio.search_btn")}
                    }
                }
            }

            if loading() {
                div { class: "flex items-center gap-2 py-8 text-sm text-muted",
                    Spinner { accent: true }
                    span { {t("radio.loading")} }
                }
            } else if showing.is_empty() {
                EmptyState {
                    icon: "globe",
                    title: t("radio.empty.title"),
                    text: t("radio.empty.body"),
                }
            } else {
                {
                    let current_id = QUEUE.read().current().map(|e| e.track.id.to_string());
                    let is_connecting_status = STATUS() == Status::Loading;
                    let unavailable = UNAVAILABLE_RADIO.read().clone();
                    rsx! {
                        div { class: "divide-y divide-line rounded-xl border border-line bg-surface-1",
                    for (idx, st) in showing.iter().enumerate() {
                        {
                            let list_for_play = showing.clone();
                            let st_fav = st.clone();
                            let is_fav = library().is_radio_favorite(&st.stationuuid);
                            let (heart_pressed, heart_filled, heart_cls) = heart_props(is_fav);
                            let track_id = format!("radio-{}", st.stationuuid);
                            let is_connecting = is_connecting_status
                                && current_id.as_deref() == Some(track_id.as_str());
                            let is_unavailable = unavailable.contains(&track_id);
                            let tooltip_side = if idx == 0 {
                                TooltipSide::Bottom
                            } else {
                                TooltipSide::Top
                            };
                            let meta = [
                                st.country.as_str(),
                                st.codec.as_str(),
                            ]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · ");
                            let bitrate = if st.bitrate > 0 {
                                format!(" · {} kbps", st.bitrate)
                            } else {
                                String::new()
                            };
                            rsx! {
                                div {
                                    key: "{st.stationuuid}",
                                    class: "flex items-center justify-between gap-3 px-4 py-3 hover:bg-hover",
                                    div { class: "min-w-0 flex-1",
                                        div { class: "flex items-center gap-2",
                                            p { class: "truncate text-sm font-semibold text-fg", "{st.name}" }
                                            if is_unavailable {
                                                span { class: "rounded bg-danger/15 px-1.5 py-0.5 text-[11px] font-medium text-danger",
                                                    {t("radio.unavailable")}
                                                }
                                            }
                                            if is_connecting {
                                                span { class: "flex items-center gap-1 rounded bg-accent/15 px-1.5 py-0.5 text-[11px] font-medium text-accent-text",
                                                    Spinner { accent: true }
                                                    {t("radio.connecting")}
                                                }
                                            }
                                        }
                                        p { class: "truncate text-xs text-muted",
                                            "{meta}{bitrate}"
                                            if !st.tags.is_empty() {
                                                span { class: "ml-2 text-faint", "· {st.tags}" }
                                            }
                                        }
                                    }
                                    div { class: "flex flex-none items-center gap-1",
                                        IconButton {
                                            icon: "heart",
                                            label: if is_fav { t("radio.unfavorite") } else { t("radio.favorite") },
                                            size: IconButtonSize::Sm,
                                            pressed: heart_pressed,
                                            filled: heart_filled,
                                            tooltip_side,
                                            class: heart_cls,
                                            onclick: move |_| update_library(|l| l.toggle_radio_favorite(&st_fav)),
                                        }
                                        Button {
                                            variant: ButtonVariant::Secondary,
                                            icon: "play",
                                            onclick: move |_| play_station(list_for_play.clone(), idx),
                                            if is_connecting {
                                                {t("radio.connecting")}
                                            } else {
                                                {t("radio.play")}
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
        }
    }
}

#[cfg(test)]
mod tests {
    use super::heart_props;

    #[test]
    fn heart_props_match_favorite_state() {
        assert_eq!(heart_props(true), (Some(true), true, "text-accent-text"));
        assert_eq!(heart_props(false), (Some(false), false, "text-muted"));
    }
}
