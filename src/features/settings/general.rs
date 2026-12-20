//! Genel: language, theme, accent colour, low-power mode. Everything applies instantly.

use std::sync::Arc;

use dioxus::prelude::*;

use super::integrations::{DiscordCard, JamendoCard, SpotifyCard};
use super::rows::{Card, Row, SectionTitle, ToggleRow};
use crate::backend::{api, health::ProviderHealthEntry};
use crate::i18n::{t, Lang};
use crate::store::{LanguagePref, Settings, SettingsChange, ThemePref, ACCENT_IDS};
use crate::ui::tabs::roving_target;
use crate::ui::{Icon, SegmentedControl, Select, SelectOption, TabItem};

pub fn language_value(p: LanguagePref) -> &'static str {
    p.lang().map_or("system", Lang::code)
}

pub fn parse_language(v: &str) -> LanguagePref {
    Lang::from_code(v).map_or(LanguagePref::System, LanguagePref::from_lang)
}

/// "Sistem" first, then every language under its own name.
fn language_options() -> Vec<SelectOption> {
    std::iter::once(SelectOption {
        value: "system".into(),
        label: t("settings.general.language.system"),
        icon: Some("globe".into()),
        image: None,
    })
    .chain(Lang::ALL.into_iter().map(|l| SelectOption {
        value: l.code().into(),
        label: l.native_name().into(),
        icon: None,
        // `#` starts a fragment in a URL; the SVGs have no `%` but escape it anyway.
        image: Some(format!(
            "data:image/svg+xml;utf8,{}",
            l.flag_svg().replace('%', "%25").replace('#', "%23")
        )),
    }))
    .collect()
}

pub fn theme_value(p: ThemePref) -> &'static str {
    match p {
        ThemePref::Light => "light",
        ThemePref::Dark => "dark",
        ThemePref::System => "system",
    }
}

pub fn parse_theme(v: &str) -> ThemePref {
    match v {
        "light" => ThemePref::Light,
        "dark" => ThemePref::Dark,
        _ => ThemePref::System,
    }
}

/// Preset colour pairs (gradient stops, mirroring the `data-accent` presets in the CSS). The real
/// accent of the app still comes from CSS; these only paint the chips and the live preview.
fn swatch(id: &str) -> (&'static str, &'static str) {
    match id {
        "teal" => ("#2dd4bf", "#8a7cff"),
        "blue" => ("#5aa2ff", "#a08bff"),
        "violet" => ("#a78bfa", "#f28ad8"),
        "pink" => ("#fb7185", "#ffa15c"),
        "orange" => ("#fb923c", "#ffd25a"),
        "green" => ("#4ade80", "#2dd4bf"),
        _ => ("#6366f1", "#8b5cf6"),
    }
}

fn accent_name(id: &str) -> String {
    if id == "indigo" {
        "Indigo".to_string()
    } else {
        t(&format!("settings.general.accent.{id}"))
    }
}

/// What the selected preset looks like on the things that carry the accent: the round play
/// button, the seek fill and a pill. Painted from the preset itself, so it updates at once.
#[component]
fn AccentPreview(id: String) -> Element {
    let (a, b) = swatch(&id);
    let name = accent_name(&id);
    rsx! {
        div {
            class: "flex items-center gap-4 rounded-lg border border-line bg-surface px-4 py-3",
            style: "--pa:{a};--pb:{b}",
            "aria-hidden": "true",
            span { class: "ow-prev-fill ow-prev-glow inline-flex h-10 w-10 flex-none items-center justify-center rounded-full",
                Icon { name: "play", size: 18 }
            }
            div { class: "relative h-1.5 min-w-0 flex-1 rounded-full bg-press",
                div { class: "ow-prev-bar h-full w-3/5 rounded-full" }
                span { class: "absolute left-3/5 top-1/2 h-3 w-3 -translate-x-1/2 -translate-y-1/2 rounded-full bg-fg" }
            }
            span { class: "ow-prev-fill flex-none rounded-full px-3 py-1 text-xs font-bold", "{name}" }
        }
    }
}

#[component]
pub(super) fn AccentPicker(current: String, on_change: EventHandler<String>) -> Element {
    let ids: Vec<String> = ACCENT_IDS.iter().map(|s| s.to_string()).collect();
    let at = ids.iter().position(|i| *i == current).unwrap_or(0);
    let group = ids.clone();
    rsx! {
        div { class: "flex flex-col gap-3",
            div {
                role: "radiogroup",
                "aria-label": t("settings.general.accent"),
                class: "flex flex-wrap items-center gap-3",
                onkeydown: move |e| {
                    if let Some(n) = roving_target(&e.key(), at, group.len()) {
                        e.prevent_default();
                        on_change.call(group[n].clone());
                        document::eval(&format!("window.ow.focusId('ow-accent-{}')", group[n]));
                    }
                },
                for id in ids {
                    {
                        let selected = id == current;
                        let name = accent_name(&id);
                        let pick = id.clone();
                        let (a, b) = swatch(&id);
                        let ring = if selected {
                            "outline-2 outline-offset-[3px] outline-fg scale-105"
                        } else {
                            "hover:scale-110"
                        };
                        rsx! {
                            button {
                                key: "{id}",
                                id: "ow-accent-{id}",
                                r#type: "button",
                                role: "radio",
                                title: "{name}",
                                "aria-label": "{name}",
                                "aria-checked": "{selected}",
                                tabindex: if selected { "0" } else { "-1" },
                                class: "ow-prev-glow flex h-10 w-10 items-center justify-center rounded-full text-[#0c0a12] transition-transform duration-(--ow-dur-hover) {ring}",
                                style: "--pa:{a};--pb:{b};background:{a}",
                                onclick: move |_| on_change.call(pick.clone()),
                                if selected {
                                    Icon { name: "check", size: 18 }
                                }
                            }
                        }
                    }
                }
            }
            AccentPreview { id: current.clone() }
        }
    }
}

#[component]
pub fn General(settings: Arc<Settings>, on_change: EventHandler<SettingsChange>) -> Element {
    let themes = vec![
        TabItem::new("light", t("settings.general.theme.light")).icon("sun"),
        TabItem::new("dark", t("settings.general.theme.dark")).icon("moon"),
        TabItem::new("system", t("settings.general.theme.system")).icon("monitor"),
    ];
    rsx! {
        SectionTitle { title: t("settings.section.general"), icon: "sliders-horizontal" }
        Card {
            Row { label: t("settings.general.language"), help: t("settings.general.language.help"),
                Select {
                    options: language_options(),
                    value: language_value(settings.language),
                    aria_label: t("settings.general.language"),
                    on_change: move |v: String| on_change.call(SettingsChange::Language(parse_language(&v))),
                }
            }
            if !cfg!(target_os = "android") {
                Row { label: t("settings.general.theme"), help: t("settings.general.theme.help"),
                    SegmentedControl {
                        items: themes,
                        value: theme_value(settings.theme),
                        group: "theme",
                        class: "ow-seg",
                        aria_label: t("settings.general.theme"),
                        on_change: move |v: String| on_change.call(SettingsChange::Theme(parse_theme(&v))),
                    }
                }
                Row { label: t("settings.general.accent"), help: t("settings.general.accent.help"), stack: true,
                    AccentPicker {
                        current: settings.accent.clone(),
                        on_change: move |id: String| on_change.call(SettingsChange::Accent(id)),
                    }
                }
            }
            if !cfg!(target_os = "android") {
                ToggleRow {
                    label: t("settings.general.low_power"),
                    help: t("settings.general.low_power.help"),
                    checked: settings.low_power,
                    on_change: move |v| on_change.call(SettingsChange::LowPower(v)),
                }
            }
        }
        if !cfg!(target_os = "android") {
            Card { class: "mt-5",
                ToggleRow {
                    label: t("settings.general.close_to_tray"),
                    checked: settings.close_to_tray,
                    on_change: move |v| on_change.call(SettingsChange::CloseToTray(v)),
                }
            }
        }
        Card { class: "mt-5",
            ToggleRow {
                label: "Audius",
                help: "Search and stream tracks from Audius (off by default; sends search terms to api.audius.co).",
                checked: settings.provider_audius,
                on_change: move |v| on_change.call(SettingsChange::ProviderAudius(v)),
            }
            ToggleRow {
                label: "Internet Archive",
                help: "Search and stream audio from archive.org (off by default; sends search terms to archive.org).",
                checked: settings.provider_archive,
                on_change: move |v| on_change.call(SettingsChange::ProviderArchive(v)),
            }
            ToggleRow {
                label: "Only show items with a license",
                help: "Filter Internet Archive results to items with a license URL or open collection.",
                checked: settings.archive_require_license,
                on_change: move |v| on_change.call(SettingsChange::ArchiveRequireLicense(v)),
            }
            ToggleRow {
                label: t("radio.setting.enable"),
                help: t("radio.setting.enable_help"),
                checked: settings.radio_enabled,
                on_change: move |v| on_change.call(SettingsChange::RadioEnabled(v)),
            }
            ToggleRow {
                label: t("radio.setting.clicks"),
                help: t("radio.setting.clicks_help"),
                checked: settings.radio_click_counting,
                on_change: move |v| on_change.call(SettingsChange::RadioClickCounting(v)),
            }
        }
        h3 { class: "mb-2 mt-6 text-base font-semibold text-fg", "Integrations & Scrobbling" }
        if !cfg!(target_os = "android") {
            DiscordCard { settings: settings.clone(), on_change }
        }
        JamendoCard { settings: settings.clone(), on_change }
        if !cfg!(target_os = "android") {
            SpotifyCard { settings: settings.clone(), on_change }
        }
        super::scrobble::ScrobbleCards { settings: settings.clone(), on_change }
        ProviderHealthCard {}
    }
}

fn format_health_status(entry: &ProviderHealthEntry, now_ms: u64) -> (bool, String) {
    if let Some((_, err)) = &entry.last_error {
        return (true, format!("Error: {err}"));
    }
    let Some(ok_ms) = entry.last_success_ms else {
        return (false, "Idle".to_owned());
    };
    let secs = now_ms.saturating_sub(ok_ms) / 1000;
    let age = if secs < 60 {
        "just now".to_owned()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else {
        format!("{}h ago", secs / 3600)
    };
    (false, format!("Healthy ({age})"))
}

#[component]
fn ProviderHealthCard() -> Element {
    let entries = api::provider_health();
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    rsx! {
        Card { class: "mt-5",
            for (pid, entry) in entries {
                {
                    let (is_err, text) = format_health_status(&entry, now_ms);
                    let tone = if is_err {
                        "text-sm font-medium text-danger-text truncate max-w-xs"
                    } else if entry.is_healthy() {
                        "text-sm font-medium text-fg"
                    } else {
                        "text-sm text-muted"
                    };
                    rsx! {
                        Row { label: pid.display_name(),
                            span { class: "{tone}", title: "{text}", "{text}" }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segmented_values_round_trip() {
        assert_eq!(
            parse_language(language_value(LanguagePref::System)),
            LanguagePref::System
        );
        for lang in Lang::ALL {
            let p = LanguagePref::from_lang(lang);
            assert_eq!(parse_language(language_value(p)), p);
            assert_eq!(p.lang(), Some(lang));
        }
        assert_eq!(language_options().len(), Lang::ALL.len() + 1);
        for p in [ThemePref::Light, ThemePref::Dark, ThemePref::System] {
            assert_eq!(parse_theme(theme_value(p)), p);
        }
        assert_eq!(parse_theme("neon"), ThemePref::System);
    }

    #[test]
    fn every_language_has_a_flag_that_is_a_valid_data_uri() {
        for o in language_options().into_iter().skip(1) {
            let src = o.image.expect("flag");
            assert!(
                src.starts_with("data:image/svg+xml;utf8,<svg"),
                "{}",
                o.value
            );
            assert!(!src.contains('#'), "{}", o.value);
        }
    }

    #[test]
    fn every_accent_has_a_swatch() {
        for id in ACCENT_IDS {
            let (a, b) = swatch(id);
            assert!(a.starts_with('#') && b.starts_with('#') && a != b, "{id}");
        }
        assert_ne!(swatch("pink"), swatch("teal"));
    }

    #[test]
    fn health_status_formats_idle_healthy_and_error() {
        let idle = ProviderHealthEntry::default();
        assert_eq!(format_health_status(&idle, 10_000), (false, "Idle".into()));

        let ok = ProviderHealthEntry {
            last_success_ms: Some(10_000),
            last_error: None,
        };
        assert_eq!(
            format_health_status(&ok, 15_000),
            (false, "Healthy (just now)".into())
        );
        assert_eq!(
            format_health_status(&ok, 130_000),
            (false, "Healthy (2m ago)".into())
        );

        let err = ProviderHealthEntry {
            last_success_ms: Some(10_000),
            last_error: Some((20_000, "timeout".into())),
        };
        assert_eq!(
            format_health_status(&err, 25_000),
            (true, "Error: timeout".into())
        );
    }
}
