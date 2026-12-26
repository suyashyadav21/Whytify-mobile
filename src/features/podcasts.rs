//! Podcasts page (`/podcasts`): opt-in RSS subscriptions, iTunes search, OPML import/export,
//! per-podcast playback speed, episode resume/played state, and offline downloads.

use dioxus::prelude::*;

use crate::backend::api::{self, Quality};
use crate::backend::podcasts::{export_opml, parse_opml, OpmlEntry, PodcastSearchResult};
use crate::backend::Coded;
use crate::features::shell::pages::Page;
use crate::i18n::{t, t_args};
use crate::player::controller as ctl;
use crate::store::{self, podcasts::PodcastFeed, SettingsChange};
use crate::ui::{
    toast, toast_error, Button, ButtonVariant, Dialog, DialogSize, EmptyState, IconButton,
    IconButtonSize, Spinner, TextInput,
};
use crate::util::format_time;

const SPEED_OPTIONS: [f32; 5] = [0.8, 1.0, 1.25, 1.5, 2.0];

pub fn should_apply_speed_to_current(current_id: Option<&str>, feed_ep_ids: &[String]) -> bool {
    current_id.is_some_and(|cid| feed_ep_ids.iter().any(|id| id == cid))
}

#[component]
pub fn PodcastsPage() -> Element {
    let mut rev = use_signal(|| 0u64);
    let _r = rev();
    let _pod_rev = *crate::player::session::PODCAST_REV.read();
    let cfg = store::settings().get();
    let enabled = cfg.podcasts_enabled;
    let pods = store::podcasts().get();

    let mut tab = use_signal(|| "subs");
    let mut selected_feed: Signal<Option<String>> = use_signal(|| None);
    let mut rss_input = use_signal(String::new);
    let mut search_input = use_signal(String::new);
    let mut searching = use_signal(|| false);
    let mut subscribing = use_signal(|| false);
    let mut refreshing = use_signal(|| false);
    let mut search_results: Signal<Vec<PodcastSearchResult>> = use_signal(Vec::new);
    let mut pending_opml: Signal<Option<Vec<OpmlEntry>>> = use_signal(|| None);
    let mut importing_opml = use_signal(|| false);

    let mut do_subscribe = move |url: String| {
        let u = url.trim().to_owned();
        if u.is_empty() {
            return;
        }
        subscribing.set(true);
        spawn(async move {
            match api::podcast_subscribe(u).await {
                Ok(feed) => {
                    toast(t_args("podcasts.subscribed", &[("title", &feed.title)]));
                    selected_feed.set(Some(feed.url));
                    tab.set("subs");
                    rss_input.set(String::new());
                    rev += 1;
                }
                Err(e) => toast_error(e.user_message()),
            }
            subscribing.set(false);
        });
    };

    let search_guard = use_signal(crate::features::search::logic::RequestGuard::default);
    let mut do_search = move |q: String| {
        let guard = search_guard.peek().clone();
        let ticket = guard.advance();
        if q.trim().is_empty() {
            searching.set(false);
            search_results.set(Vec::new());
            return;
        }
        searching.set(true);
        spawn(async move {
            let res = api::podcast_search(q).await;
            if !guard.is_current(ticket) {
                return;
            }
            match res {
                Ok(list) => search_results.set(list),
                Err(e) => toast_error(e.user_message()),
            }
            searching.set(false);
        });
    };

    let do_refresh_all = move |_| {
        refreshing.set(true);
        spawn(async move {
            let n = api::podcast_refresh_all().await;
            toast(t_args(
                "podcasts.refreshed_count",
                &[("count", &n.to_string())],
            ));
            refreshing.set(false);
            rev += 1;
        });
    };

    let do_opml_import = move |_| {
        #[cfg(not(target_os = "android"))]
        spawn(async move {
            let Some(file) = rfd::AsyncFileDialog::new()
                .add_filter("OPML", &["opml", "xml"])
                .pick_file()
                .await
            else {
                return;
            };
            match tokio::fs::read(file.path()).await {
                Ok(bytes) => match parse_opml(&bytes) {
                    Ok(entries) if entries.is_empty() => toast(t("podcasts.opml_empty")),
                    Ok(entries) => pending_opml.set(Some(entries)),
                    Err(e) => toast_error(Coded::user_message(&e)),
                },
                Err(e) => toast_error(e.to_string()),
            }
        });
    };

    let do_opml_export = move |_| {
        #[cfg(not(target_os = "android"))]
        {
            let feeds = store::podcasts().get().feeds.clone();
            spawn(async move {
                let Some(file) = rfd::AsyncFileDialog::new()
                    .set_file_name("whytify-podcasts.opml")
                    .add_filter("OPML", &["opml"])
                    .save_file()
                    .await
                else {
                    return;
                };
                let xml = export_opml(&feeds);
                if let Err(e) = tokio::fs::write(file.path(), xml.as_bytes()).await {
                    toast_error(e.to_string());
                } else {
                    toast(t("podcasts.opml_exported"));
                }
            });
        }
    };

    let active_feed: Option<PodcastFeed> = selected_feed()
        .and_then(|u| pods.feeds.iter().find(|f| f.url == u).cloned())
        .or_else(|| pods.feeds.first().cloned());

    rsx! {
        Page { title: t("podcasts.title"),
            if !enabled {
                div { class: "ow-card-glass mb-6 flex flex-wrap items-center justify-between gap-4 p-5",
                    div { class: "min-w-0 flex-1",
                        h2 { class: "text-base font-semibold text-fg", {t("podcasts.opt_in.title")} }
                        p { class: "mt-1 text-sm text-muted", {t("podcasts.opt_in.body")} }
                    }
                    Button {
                        variant: ButtonVariant::Primary,
                        onclick: move |_| {
                            let _ = store::settings().update(|s| s.apply(SettingsChange::PodcastsEnabled(true)));
                            rev += 1;
                        },
                        {t("podcasts.opt_in.enable")}
                    }
                }
            }

            div { class: "mb-4 flex flex-wrap items-center justify-between gap-2",
                div { class: "flex flex-wrap items-center gap-2",
                    Button {
                        variant: if tab() == "subs" { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                        onclick: move |_| tab.set("subs"),
                        {t_args("podcasts.tab.subs", &[("count", &pods.feeds.len().to_string())])}
                    }
                    if enabled {
                        Button {
                            variant: if tab() == "search" { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                            onclick: move |_| tab.set("search"),
                            {t("podcasts.tab.search")}
                        }
                    }
                }
                div { class: "flex flex-wrap items-center gap-2",
                    if enabled && !pods.feeds.is_empty() {
                        Button {
                            variant: ButtonVariant::Secondary,
                            icon: "refresh-cw",
                            disabled: refreshing(),
                            onclick: do_refresh_all,
                            {t("podcasts.refresh_all")}
                        }
                    }
                    if !cfg!(target_os = "android") && enabled {
                        Button {
                            variant: ButtonVariant::Secondary,
                            onclick: do_opml_import,
                            {t("podcasts.opml_import")}
                        }
                    }
                    if !cfg!(target_os = "android") && !pods.feeds.is_empty() {
                        Button {
                            variant: ButtonVariant::Secondary,
                            onclick: do_opml_export,
                            {t("podcasts.opml_export")}
                        }
                    }
                }
            }

            if enabled {
                div { class: "ow-card-glass mb-5 flex flex-wrap items-center gap-6 px-4 py-3 text-xs text-muted",
                    label { class: "flex cursor-pointer items-center gap-2",
                        input {
                            r#type: "checkbox",
                            checked: cfg.podcast_refresh_on_launch,
                            onchange: move |e| {
                                let v = e.checked();
                                let _ = store::settings().update(|s| s.apply(SettingsChange::PodcastRefreshOnLaunch(v)));
                                rev += 1;
                            },
                        }
                        span { {t("podcasts.setting.refresh_on_launch")} }
                    }
                    label { class: "flex cursor-pointer items-center gap-2",
                        input {
                            r#type: "checkbox",
                            checked: cfg.podcast_delete_after_played,
                            onchange: move |e| {
                                let v = e.checked();
                                let _ = store::settings().update(|s| s.apply(SettingsChange::PodcastDeleteAfterPlayed(v)));
                                rev += 1;
                            },
                        }
                        span { {t("podcasts.setting.delete_after_played")} }
                    }
                }
            }

            if enabled && tab() == "search" {
                form {
                    class: "ow-card-glass mb-5 flex flex-wrap items-center gap-3 p-4",
                    onsubmit: move |e| {
                        e.prevent_default();
                        do_search(search_input());
                    },
                    div { class: "min-w-[220px] flex-1",
                        TextInput {
                            aria_label: t("podcasts.search_placeholder"),
                            placeholder: t("podcasts.search_placeholder"),
                            search_policy: true,
                            value: search_input(),
                            oninput: move |v| search_input.set(v),
                        }
                    }
                    Button {
                        variant: ButtonVariant::Primary,
                        icon: "search",
                        disabled: searching(),
                        onclick: move |_| do_search(search_input()),
                        {t("podcasts.search_btn")}
                    }
                }

                if searching() {
                    div { class: "flex items-center gap-2 py-8 text-sm text-muted",
                        Spinner {}
                        span { {t("podcasts.searching")} }
                    }
                } else {
                    div { class: "divide-y divide-line rounded-xl border border-line bg-surface-1",
                        for res in search_results() {
                            {
                                let feed_url = res.feed_url.clone();
                                let already = pods.feeds.iter().any(|f| f.url == feed_url);
                                rsx! {
                                    div {
                                        key: "{feed_url}",
                                        class: "flex items-center justify-between gap-3 px-4 py-3",
                                        div { class: "min-w-0 flex-1",
                                            p { class: "truncate text-sm font-semibold text-fg", "{res.title}" }
                                            p { class: "truncate text-xs text-muted", "{res.author}" }
                                        }
                                        Button {
                                            variant: if already { ButtonVariant::Secondary } else { ButtonVariant::Primary },
                                            disabled: subscribing() || already,
                                            onclick: move |_| do_subscribe(feed_url.clone()),
                                            if already { {t("podcasts.subscribed_badge")} } else { {t("podcasts.subscribe")} }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
                if enabled {
                    form {
                        class: "ow-card-glass mb-5 flex flex-wrap items-center gap-3 p-4",
                        onsubmit: move |e| {
                            e.prevent_default();
                            do_subscribe(rss_input());
                        },
                        div { class: "min-w-[240px] flex-1",
                            TextInput {
                                aria_label: t("podcasts.rss_placeholder"),
                                placeholder: t("podcasts.rss_placeholder"),
                                value: rss_input(),
                                oninput: move |v| rss_input.set(v),
                            }
                        }
                        Button {
                            variant: ButtonVariant::Primary,
                            disabled: subscribing(),
                            onclick: move |_| do_subscribe(rss_input()),
                            {t("podcasts.subscribe")}
                        }
                    }
                }

                if pods.feeds.is_empty() {
                    EmptyState {
                        icon: "mic-vocal",
                        title: t("podcasts.empty.title"),
                        text: t("podcasts.empty.body"),
                    }
                } else {
                    div { class: "grid grid-cols-1 gap-5 lg:grid-cols-3",
                        div { class: "divide-y divide-line self-start overflow-hidden rounded-xl border border-line bg-surface-1",
                            for feed in pods.feeds.iter() {
                                {
                                    let url = feed.url.clone();
                                    let is_sel = active_feed.as_ref().is_some_and(|f| f.url == url);
                                    let unplayed = feed.unplayed_count();
                                    let cov_src = feed.cover_file.as_deref().map(api::podcast_cover_proxy_url);
                                    rsx! {
                                        button {
                                            key: "{url}",
                                            r#type: "button",
                                            class: if is_sel {
                                                "flex w-full items-center gap-3 bg-surface-2 px-3 py-2.5 text-left"
                                            } else {
                                                "flex w-full items-center gap-3 px-3 py-2.5 text-left hover:bg-hover"
                                            },
                                            onclick: move |_| selected_feed.set(Some(url.clone())),
                                            if let Some(src) = cov_src {
                                                img {
                                                    src: "{src}",
                                                    alt: "",
                                                    class: "h-10 w-10 flex-none rounded-md object-cover",
                                                }
                                            }
                                            div { class: "min-w-0 flex-1",
                                                p { class: "truncate text-sm font-semibold text-fg", "{feed.title}" }
                                                p { class: "truncate text-xs text-muted", "{feed.author_or_title()}" }
                                            }
                                            if unplayed > 0 {
                                                span { class: "rounded-full bg-accent/15 px-2 py-0.5 text-[11px] font-semibold text-accent-text",
                                                    "{unplayed}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        if let Some(feed) = active_feed {
                            div { class: "lg:col-span-2",
                                div { class: "ow-card-glass mb-4 flex flex-wrap items-start justify-between gap-4 p-4",
                                    div { class: "min-w-0 flex-1",
                                        h2 { class: "text-base font-bold text-fg", "{feed.title}" }
                                        p { class: "text-xs text-muted", "{feed.author_or_title()}" }
                                        if !feed.description.is_empty() {
                                            p { class: "mt-2 text-xs text-muted line-clamp-3", "{feed.description}" }
                                        }
                                    }
                                    div { class: "flex flex-wrap items-center gap-2",
                                        label { class: "flex items-center gap-1.5 text-xs text-muted",
                                            span { {t("podcasts.speed")} }
                                            select {
                                                class: "rounded-md border border-line bg-surface-1 px-2 py-1 text-xs text-fg",
                                                value: format!("{:.2}", feed.speed.unwrap_or(1.0)),
                                                onchange: {
                                                    let fu = feed.url.clone();
                                                    let ep_ids: Vec<String> = feed.episodes.iter().map(|e| e.id.clone()).collect();
                                                    move |e| {
                                                        if let Ok(sp) = e.value().parse::<f32>() {
                                                            let _ = store::podcasts().update(|s| {
                                                                let mut next = s.clone();
                                                                next.set_feed_speed(&fu, Some(sp));
                                                                next
                                                            });
                                                            let cur = ctl::current_track();
                                                            if should_apply_speed_to_current(
                                                                cur.as_ref().map(|t| t.id.as_ref()),
                                                                &ep_ids,
                                                            ) {
                                                                crate::player::effects::apply_transient_speed(f64::from(sp));
                                                            }
                                                            rev += 1;
                                                        }
                                                    }
                                                },
                                                for sp in SPEED_OPTIONS {
                                                    option {
                                                        value: format!("{sp:.2}"),
                                                        selected: (sp - feed.speed.unwrap_or(1.0)).abs() < 0.01,
                                                        "{sp}x"
                                                    }
                                                }
                                            }
                                        }
                                        Button {
                                            variant: ButtonVariant::Secondary,
                                            icon: "trash-2",
                                            onclick: {
                                                let fu = feed.url.clone();
                                                move |_| {
                                                    let _ = store::podcasts().update(|s| {
                                                        let mut next = s.clone();
                                                        next.unsubscribe(&fu);
                                                        next
                                                    });
                                                    selected_feed.set(None);
                                                    rev += 1;
                                                }
                                            },
                                            {t("podcasts.unsubscribe")}
                                        }
                                    }
                                }

                                div { class: "divide-y divide-line rounded-xl border border-line bg-surface-1",
                                    for ep in feed.episodes.iter() {
                                        {
                                            let track = ep.to_track(&feed);
                                            let track_play = track.clone();
                                            let track_q = track.clone();
                                            let track_dl = track.clone();
                                            let ep_id = ep.id.clone();
                                            let played = ep.played;
                                            let dur_lbl = if ep.duration_ms > 0 {
                                                format_time(ep.duration_ms as f64 / 1000.0)
                                            } else {
                                                String::new()
                                            };
                                            let resume_lbl = if !played && ep.resume_ms > 0 {
                                                format!(" · {} {}", t("podcasts.resume_at"), format_time(ep.resume_ms as f64 / 1000.0))
                                            } else {
                                                String::new()
                                            };
                                            rsx! {
                                                div {
                                                    key: "{ep.id}",
                                                    class: "flex items-center justify-between gap-3 px-4 py-3 hover:bg-hover",
                                                    div { class: "min-w-0 flex-1",
                                                        div { class: "flex items-center gap-2",
                                                            p {
                                                                class: if played {
                                                                    "truncate text-sm font-medium text-muted"
                                                                } else {
                                                                    "truncate text-sm font-semibold text-fg"
                                                                },
                                                                "{ep.title}"
                                                            }
                                                            if played {
                                                                span { class: "rounded bg-surface-2 px-1.5 py-0.5 text-[10px] font-medium text-muted",
                                                                    {t("podcasts.played_badge")}
                                                                }
                                                            }
                                                        }
                                                        if !dur_lbl.is_empty() || !resume_lbl.is_empty() {
                                                            p { class: "text-xs text-muted", "{dur_lbl}{resume_lbl}" }
                                                        }
                                                        if !ep.description.is_empty() {
                                                            p { class: "mt-0.5 truncate text-xs text-faint", "{ep.description}" }
                                                        }
                                                    }
                                                    div { class: "flex flex-none items-center gap-1",
                                                        IconButton {
                                                            icon: "check",
                                                            label: if played { t("podcasts.mark_unplayed") } else { t("podcasts.mark_played") },
                                                            size: IconButtonSize::Sm,
                                                            pressed: Some(played),
                                                            onclick: move |_| {
                                                                let _ = store::podcasts().update(|s| {
                                                                    let mut next = s.clone();
                                                                    next.set_played(&ep_id, !played);
                                                                    next
                                                                });
                                                                rev += 1;
                                                            },
                                                        }
                                                        IconButton {
                                                            icon: "download",
                                                            label: t("podcasts.download"),
                                                            size: IconButtonSize::Sm,
                                                            onclick: move |_| {
                                                                let tr = track_dl.clone();
                                                                spawn(async move {
                                                                    match api::download_track(&tr, Quality::High).await {
                                                                        Ok(_) => toast(t("podcasts.downloaded")),
                                                                        Err(e) => toast_error(e.user_message()),
                                                                    }
                                                                });
                                                            },
                                                        }
                                                        IconButton {
                                                            icon: "list-plus",
                                                            label: t("podcasts.queue_next"),
                                                            size: IconButtonSize::Sm,
                                                            onclick: move |_| ctl::add_next(std::slice::from_ref(&track_q)),
                                                        }
                                                        Button {
                                                            variant: ButtonVariant::Secondary,
                                                            icon: "play",
                                                            onclick: move |_| {
                                                                api::podcast_register_episodes();
                                                                ctl::play_now(std::slice::from_ref(&track_play), 0);
                                                            },
                                                            {t("podcasts.play")}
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

            if let Some(entries) = pending_opml() {
                {
                    let entries_count = entries.len().to_string();
                    rsx! {
                        Dialog {
                            open: true,
                            size: DialogSize::Sm,
                            title: t("podcasts.opml_confirm.title"),
                            on_close: move |_| pending_opml.set(None),
                            footer: rsx! {
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    onclick: move |_| pending_opml.set(None),
                                    {t("common.cancel")}
                                }
                                Button {
                                    variant: ButtonVariant::Primary,
                                    disabled: importing_opml(),
                                    onclick: move |_| {
                                        let list = entries.clone();
                                        importing_opml.set(true);
                                        spawn(async move {
                                            let mut ok = 0usize;
                                            for entry in list {
                                                if api::podcast_subscribe(entry.feed_url).await.is_ok() {
                                                    ok += 1;
                                                }
                                            }
                                            toast(t_args("podcasts.opml_imported", &[("count", &ok.to_string())]));
                                            pending_opml.set(None);
                                            importing_opml.set(false);
                                            rev += 1;
                                        });
                                    },
                                    {t("podcasts.subscribe")}
                                }
                            },
                            p { class: "text-sm text-muted",
                                {t_args("podcasts.opml_confirm.body", &[("count", &entries_count)])}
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
    use super::should_apply_speed_to_current;
    use crate::player::effects::{Fx, TransientPresetState};
    use crate::store::{Settings, Store};

    #[test]
    fn speed_selector_applies_to_playing_episode_without_touching_settings() {
        let ep_ids = vec!["pod-0123456789abcdef".to_owned()];
        assert!(should_apply_speed_to_current(
            Some("pod-0123456789abcdef"),
            &ep_ids
        ));
        assert!(!should_apply_speed_to_current(Some("dQw4w9WgXcQ"), &ep_ids));
        assert!(!should_apply_speed_to_current(None, &ep_ids));

        let d = std::env::temp_dir().join(format!("wt-pod-sp-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        let settings_store = Store::<Settings>::open(&d);
        let initial = Fx::from_settings(&settings_store.get());
        assert!((initial.speed - 1.0).abs() < 1e-6);

        let mut transient = TransientPresetState::default();
        let updated = transient.apply_speed(initial, 1.5);
        assert!((updated.speed - 1.5).abs() < 1e-6);
        assert!((Fx::from_settings(&Store::<Settings>::open(&d).get()).speed - 1.0).abs() < 1e-6);
        assert_eq!(transient.restore(), Some(initial));
        let _ = std::fs::remove_dir_all(&d);
    }
}
