//! Settings > General: ListenBrainz and Last.fm scrobbling cards.

use std::sync::Arc;
use std::time::Duration;

use dioxus::prelude::*;

use super::rows::{Card, Row, ToggleRow};
use crate::backend::scrobble::ScrobbleService;
use crate::backend::{api, secrets};
use crate::i18n::{t, t_args};
use crate::store::settings::validate_lb_url;
use crate::store::{Settings, SettingsChange};
use crate::ui::{toast_error, toast_success, Button, ButtonVariant, Dialog, DialogSize, TextInput};

#[component]
pub fn ScrobbleCards(settings: Arc<Settings>, on_change: EventHandler<SettingsChange>) -> Element {
    let mut status = use_signal(api::scrobble_status);
    let mut status_rev = use_signal(|| 0u64);

    use_effect(move || {
        spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                let st = api::scrobble_status();
                if *status.peek() != st {
                    status.set(st);
                }
            }
        });
    });

    let mut lb_url = use_signal(|| settings.scrobble_lb_url.clone());
    let mut lb_token = use_signal(String::new);
    let mut lb_busy = use_signal(|| false);
    let mut confirm_lb_disconnect = use_signal(|| false);

    let mut lfm_key = use_signal(|| secrets::get(secrets::LFM_API_KEY).unwrap_or_default());
    let mut lfm_secret = use_signal(|| secrets::get(secrets::LFM_API_SECRET).unwrap_or_default());
    let mut lfm_pending_token: Signal<Option<String>> = use_signal(|| None);
    let mut lfm_busy = use_signal(|| false);
    let mut confirm_lfm_disconnect = use_signal(|| false);

    let _rev = status_rev();
    let st = status();
    let lb_enabled = settings.scrobble_lb_enabled;
    let lfm_enabled = settings.scrobble_lastfm_enabled;

    let save_lb = move |_| {
        let raw_url = lb_url();
        let validated = match validate_lb_url(&raw_url) {
            Ok(u) => u,
            Err(key) => {
                toast_error(t(key));
                return;
            }
        };
        let tok = lb_token();
        if !tok.trim().is_empty() {
            if let Err(e) = secrets::set(secrets::LB_TOKEN, &tok) {
                toast_error(e);
                return;
            }
            lb_token.set(String::new());
            on_change.call(SettingsChange::ScrobbleLbEnabled(true));
        }
        on_change.call(SettingsChange::ScrobbleLbUrl(validated.clone()));
        lb_url.set(validated);
        status.set(api::scrobble_status());
        status_rev += 1;
        toast_success(t("scrobble.saved_toast"));
    };

    let test_lb = move |_| {
        let raw_url = lb_url();
        let validated = match validate_lb_url(&raw_url) {
            Ok(u) => u,
            Err(key) => {
                toast_error(t(key));
                return;
            }
        };
        let typed = lb_token();
        let tok = if typed.trim().is_empty() {
            secrets::get(secrets::LB_TOKEN).unwrap_or_default()
        } else {
            typed
        };
        if tok.trim().is_empty() {
            toast_error(t("scrobble.err.missing_token"));
            return;
        }
        lb_busy.set(true);
        spawn(async move {
            match api::validate_listenbrainz(validated, tok).await {
                Ok(user) => {
                    status.set(api::scrobble_status());
                    status_rev += 1;
                    toast_success(t_args("scrobble.lb.test_ok", &[("user", &user)]));
                }
                Err(e) => toast_error(e),
            }
            lb_busy.set(false);
        });
    };

    let start_lfm = move |_| {
        let key = lfm_key();
        let sec = lfm_secret();
        if key.trim().is_empty() || sec.trim().is_empty() {
            toast_error(t("scrobble.lfm.err_keys"));
            return;
        }
        if let Err(e) = secrets::set(secrets::LFM_API_KEY, &key) {
            toast_error(e);
            return;
        }
        if let Err(e) = secrets::set(secrets::LFM_API_SECRET, &sec) {
            toast_error(e);
            return;
        }
        lfm_busy.set(true);
        spawn(async move {
            match api::lfm_start_auth(key.clone()).await {
                Ok(tok) => {
                    let auth_url = format!(
                        "https://www.last.fm/api/auth/?api_key={}&token={tok}",
                        key.trim()
                    );
                    #[cfg(not(target_os = "android"))]
                    let _ = open::that(&auth_url);
                    #[cfg(target_os = "android")]
                    let _ = auth_url;
                    lfm_pending_token.set(Some(tok));
                }
                Err(e) => toast_error(e),
            }
            lfm_busy.set(false);
        });
    };

    let finish_lfm = move |_| {
        let Some(tok) = lfm_pending_token() else {
            return;
        };
        let key = lfm_key();
        let sec = lfm_secret();
        lfm_busy.set(true);
        spawn(async move {
            match api::lfm_finish_auth(key, sec, tok).await {
                Ok(name) => {
                    lfm_pending_token.set(None);
                    on_change.call(SettingsChange::ScrobbleLastfmEnabled(true));
                    status.set(api::scrobble_status());
                    status_rev += 1;
                    toast_success(t_args("scrobble.lfm.connected_toast", &[("user", &name)]));
                }
                Err(e) => toast_error(e),
            }
            lfm_busy.set(false);
        });
    };

    rsx! {
        Card { class: "mt-5",
            ToggleRow {
                label: t("scrobble.now_playing.label"),
                help: t("scrobble.now_playing.help"),
                checked: settings.scrobble_now_playing,
                on_change: move |v| on_change.call(SettingsChange::ScrobbleNowPlaying(v)),
            }
            ToggleRow {
                label: t("scrobble.clean_titles.label"),
                help: t("scrobble.clean_titles.help"),
                checked: settings.scrobble_clean_titles,
                on_change: move |v| on_change.call(SettingsChange::ScrobbleCleanTitles(v)),
            }
            div { class: "px-3 py-2.5 text-xs text-muted",
                {t("scrobble.disclosure")}
            }
        }

        Card { class: "mt-5",
            ToggleRow {
                label: t("scrobble.lb.title"),
                help: t("scrobble.lb.help"),
                checked: lb_enabled,
                on_change: move |v| {
                    on_change.call(SettingsChange::ScrobbleLbEnabled(v));
                    if v {
                        let mut next = (*crate::store::settings().get()).clone();
                        next.scrobble_lb_enabled = true;
                        api::flush_scrobbles(next);
                    }
                },
            }
            Row { label: t("scrobble.lb.server_url"), stack: true,
                TextInput {
                    aria_label: t("scrobble.lb.server_url"),
                    value: lb_url(),
                    oninput: move |v: String| lb_url.set(v),
                }
            }
            Row {
                label: t("scrobble.lb.token"),
                help: if st.lb_connected { Some(t("scrobble.token_stored")) } else { None },
                stack: true,
                TextInput {
                    aria_label: t("scrobble.lb.token"),
                    value: lb_token(),
                    placeholder: if st.lb_connected { t("scrobble.token_placeholder_saved") } else { t("scrobble.lb.token_placeholder") },
                    oninput: move |v: String| lb_token.set(v),
                }
            }
            Row {
                label: t_args("scrobble.queue_count", &[("count", &st.lb.queue_len.to_string())]),
                help: None,
                div { class: "flex flex-wrap items-center gap-2",
                    if st.lb.needs_reconnect {
                        span { class: "rounded-full border border-amber-500/40 bg-amber-500/15 px-2 py-0.5 text-xs font-medium text-amber-400",
                            {t("scrobble.needs_reconnect")}
                        }
                    }
                    Button {
                        variant: ButtonVariant::Primary,
                        disabled: lb_busy(),
                        onclick: save_lb,
                        {t("scrobble.save")}
                    }
                    Button {
                        variant: ButtonVariant::Secondary,
                        disabled: lb_busy(),
                        onclick: test_lb,
                        {t("scrobble.test_connection")}
                    }
                    if st.lb_connected {
                        Button {
                            variant: ButtonVariant::Danger,
                            disabled: lb_busy(),
                            onclick: move |_| confirm_lb_disconnect.set(true),
                            {t("scrobble.disconnect")}
                        }
                    }
                }
            }
            if let Some(err) = st.lb.last_error.as_deref() {
                div {
                    class: "px-3 pb-2 text-xs text-muted whitespace-normal break-words",
                    title: "{err}",
                    "{err}"
                }
            }
            if st.lb.dropped_count > 0 {
                div { class: "px-3 py-2 text-xs text-amber-400",
                    {t_args("scrobble.dropped_notice", &[("count", &st.lb.dropped_count.to_string())])}
                }
            }
        }

        Card { class: "mt-5",
            ToggleRow {
                label: t("scrobble.lfm.title"),
                help: t("scrobble.lfm.help"),
                checked: lfm_enabled,
                on_change: move |v| {
                    on_change.call(SettingsChange::ScrobbleLastfmEnabled(v));
                    if v {
                        let mut next = (*crate::store::settings().get()).clone();
                        next.scrobble_lastfm_enabled = true;
                        api::flush_scrobbles(next);
                    }
                },
            }
            Row { label: t("scrobble.lfm.api_key"), stack: true,
                TextInput {
                    aria_label: t("scrobble.lfm.api_key"),
                    value: lfm_key(),
                    oninput: move |v: String| lfm_key.set(v),
                }
            }
            Row { label: t("scrobble.lfm.api_secret"), stack: true,
                TextInput {
                    aria_label: t("scrobble.lfm.api_secret"),
                    value: lfm_secret(),
                    oninput: move |v: String| lfm_secret.set(v),
                }
            }
            Row {
                label: t_args("scrobble.queue_count", &[("count", &st.lfm.queue_len.to_string())]),
                help: st.lfm.last_error.clone(),
                div { class: "flex flex-wrap items-center gap-2",
                    if st.lfm.needs_reconnect {
                        span { class: "rounded-full border border-amber-500/40 bg-amber-500/15 px-2 py-0.5 text-xs font-medium text-amber-400",
                            {t("scrobble.needs_reconnect")}
                        }
                    }
                    Button {
                        variant: ButtonVariant::Secondary,
                        disabled: lfm_busy(),
                        onclick: start_lfm,
                        {t("scrobble.lfm.authorize")}
                    }
                    if lfm_pending_token().is_some() {
                        Button {
                            variant: ButtonVariant::Primary,
                            disabled: lfm_busy(),
                            onclick: finish_lfm,
                            {t("scrobble.lfm.confirm_authorized")}
                        }
                    }
                    if st.lfm_connected {
                        Button {
                            variant: ButtonVariant::Danger,
                            disabled: lfm_busy(),
                            onclick: move |_| confirm_lfm_disconnect.set(true),
                            {t("scrobble.disconnect")}
                        }
                    }
                }
            }
            if st.lfm.dropped_count > 0 {
                div { class: "px-3 py-2 text-xs text-amber-400",
                    {t_args("scrobble.dropped_notice", &[("count", &st.lfm.dropped_count.to_string())])}
                }
            }
        }

        Dialog {
            open: confirm_lb_disconnect(),
            on_close: move |_| confirm_lb_disconnect.set(false),
            size: DialogSize::Sm,
            title: t("scrobble.disconnect_confirm_title"),
            description: t("scrobble.disconnect_confirm_body"),
            footer: rsx! {
                Button { variant: ButtonVariant::Ghost, onclick: move |_| confirm_lb_disconnect.set(false), {t("common.cancel")} }
                Button {
                    variant: ButtonVariant::Danger,
                    onclick: move |_| {
                        api::disconnect_scrobble(ScrobbleService::ListenBrainz);
                        on_change.call(SettingsChange::ScrobbleLbEnabled(false));
                        confirm_lb_disconnect.set(false);
                        status.set(api::scrobble_status());
                        status_rev += 1;
                    },
                    {t("scrobble.disconnect")}
                }
            },
            div {}
        }

        Dialog {
            open: confirm_lfm_disconnect(),
            on_close: move |_| confirm_lfm_disconnect.set(false),
            size: DialogSize::Sm,
            title: t("scrobble.disconnect_confirm_title"),
            description: t("scrobble.disconnect_confirm_body"),
            footer: rsx! {
                Button { variant: ButtonVariant::Ghost, onclick: move |_| confirm_lfm_disconnect.set(false), {t("common.cancel")} }
                Button {
                    variant: ButtonVariant::Danger,
                    onclick: move |_| {
                        api::disconnect_scrobble(ScrobbleService::LastFm);
                        on_change.call(SettingsChange::ScrobbleLastfmEnabled(false));
                        confirm_lfm_disconnect.set(false);
                        status.set(api::scrobble_status());
                        status_rev += 1;
                    },
                    {t("scrobble.disconnect")}
                }
            },
            div {}
        }
    }
}
