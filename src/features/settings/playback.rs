//! Oynatma and Sözler sections.

use std::sync::Arc;

use dioxus::prelude::*;

use super::effects::EffectsCard;
use super::rows::{Card, Row, SectionTitle, ToggleRow};
use crate::i18n::t;
use crate::player::{
    ab_loop::AbLoopState,
    controller::{self as ctl, AB_LOOP, OUTPUT_DEVICES},
    engine,
};
use crate::store::{AudioQuality, DoubleClickAction, Settings, SettingsChange};
use crate::ui::{
    Banner, BannerKind, Button, ButtonSize, ButtonVariant, SegmentedControl, Select, SelectOption,
    TabItem,
};
use crate::util::format_time;

pub fn double_click_value(a: DoubleClickAction) -> &'static str {
    match a {
        DoubleClickAction::PlayNow => "play_now",
        DoubleClickAction::AddToQueue => "add_to_queue",
    }
}

pub fn parse_double_click(v: &str) -> DoubleClickAction {
    match v {
        "add_to_queue" => DoubleClickAction::AddToQueue,
        _ => DoubleClickAction::PlayNow,
    }
}

pub fn quality_value(q: AudioQuality) -> &'static str {
    match q {
        AudioQuality::Economy => "economy",
        AudioQuality::High => "high",
    }
}

pub fn parse_quality(v: &str) -> AudioQuality {
    match v {
        "economy" => AudioQuality::Economy,
        _ => AudioQuality::High,
    }
}

#[component]
pub fn Playback(settings: Arc<Settings>, on_change: EventHandler<SettingsChange>) -> Element {
    let clicks = vec![
        TabItem::new("play_now", t("settings.playback.double_click.play_now")),
        TabItem::new(
            "add_to_queue",
            t("settings.playback.double_click.add_to_queue"),
        ),
    ];
    let qualities = vec![
        TabItem::new("economy", t("settings.playback.quality.economy.short")),
        TabItem::new("high", t("settings.playback.quality.high")),
    ];
    rsx! {
        SectionTitle { title: t("settings.section.playback"), icon: "play" }
        Card {
            ToggleRow {
                label: t("settings.playback.autoplay"),
                help: t("settings.playback.autoplay.help"),
                checked: settings.autoplay_similar,
                on_change: move |v| on_change.call(SettingsChange::AutoplaySimilar(v)),
            }
            Row { label: t("settings.playback.double_click"), help: t("settings.playback.double_click.help"),
                SegmentedControl {
                    items: clicks,
                    value: double_click_value(settings.double_click),
                    group: "dblclick",
                    class: "ow-seg",
                    aria_label: t("settings.playback.double_click"),
                    on_change: move |v: String| on_change.call(SettingsChange::DoubleClick(parse_double_click(&v))),
                }
            }
            ToggleRow {
                label: t("settings.playback.resume"),
                help: t("settings.playback.resume.help"),
                checked: settings.resume_queue,
                on_change: move |v| on_change.call(SettingsChange::ResumeQueue(v)),
            }
            ToggleRow {
                label: t("settings.playback.pause_on_device_change"),
                help: t("settings.playback.pause_on_device_change.help"),
                checked: settings.pause_on_device_change,
                on_change: move |v| {
                    crate::player::device_watch::sync_enabled(v);
                    on_change.call(SettingsChange::PauseOnDeviceChange(v));
                },
            }
            Row { label: t("settings.playback.output_device"), help: t("settings.playback.output_device.help"),
                {
                    let devices = OUTPUT_DEVICES.read();
                    if cfg!(target_os = "android") && devices.len() < 2 {
                        rsx! {
                            span { class: "text-sm text-muted",
                                "Android manages audio output routing (speaker, Bluetooth, wired headphones)."
                            }
                        }
                    } else if devices.len() < 2 {
                        rsx! {
                            div { class: "flex flex-wrap items-center gap-3",
                                span { class: "text-sm text-muted", {t("settings.playback.output_device.windows_note")} }
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    size: ButtonSize::Sm,
                                    icon: "external-link",
                                    onclick: move |_| {
                                        #[cfg(not(target_os = "android"))]
                                        let _ = open::that("ms-settings:sound");
                                    },
                                    {t("settings.playback.output_device.open_sound")}
                                }
                            }
                        }
                    } else {
                        let mut opts = vec![SelectOption {
                            value: String::new(),
                            label: t("settings.playback.output_device.default"),
                            icon: Some("audio-lines".into()),
                            image: None,
                        }];
                        for d in devices.iter() {
                            opts.push(SelectOption {
                                value: d.id.clone(),
                                label: d.label.clone(),
                                icon: None,
                                image: None,
                            });
                        }
                        rsx! {
                            Select {
                                options: opts,
                                value: settings.output_device.clone(),
                                aria_label: t("settings.playback.output_device"),
                                on_change: move |v: String| {
                                    engine::set_output_device(&v);
                                    on_change.call(SettingsChange::OutputDevice(v));
                                },
                            }
                        }
                    }
                }
            }
            Row { label: t("settings.playback.quality"), help: t("settings.playback.quality.help"),
                SegmentedControl {
                    items: qualities,
                    value: quality_value(settings.audio_quality),
                    group: "quality",
                    class: "ow-seg",
                    aria_label: t("settings.playback.quality"),
                    on_change: move |v: String| on_change.call(SettingsChange::AudioQuality(parse_quality(&v))),
                }
            }
            if cfg!(target_os = "android") {
                ToggleRow {
                    label: "Stop playback when app is closed",
                    help: "Stop music when Whytify is removed from recent apps.",
                    checked: settings.stop_on_task_removed,
                    on_change: move |v| {
                        #[cfg(target_os = "android")]
                        crate::android::media3_set_stop_on_task_removed(v);
                        on_change.call(SettingsChange::StopOnTaskRemoved(v));
                    },
                }
                AndroidBatteryOptimizationRow {}
            }
            if !cfg!(target_os = "android") {
                Row { label: t("settings.playback.ab_loop"), help: t("settings.playback.ab_loop.help"),
                    {
                        let ab = *AB_LOOP.read();
                        match ab {
                            AbLoopState::Off => rsx! {
                                kbd { class: "rounded border border-line bg-surface-2 px-2 py-0.5 text-xs font-semibold text-muted", "B" }
                            },
                            AbLoopState::PointA(a) => rsx! {
                                div { class: "flex items-center gap-2",
                                    span { class: "text-xs font-semibold tabular-nums text-accent-text", "A {format_time(a)}" }
                                    Button { variant: ButtonVariant::Ghost, size: ButtonSize::Sm, onclick: move |_| ctl::clear_ab_loop(), {t("player.ab_loop.clear")} }
                                }
                            },
                            AbLoopState::Active { a, b } => rsx! {
                                div { class: "flex items-center gap-2",
                                    span { class: "text-xs font-semibold tabular-nums text-accent-text", "{format_time(a)}–{format_time(b)}" }
                                    Button { variant: ButtonVariant::Ghost, size: ButtonSize::Sm, onclick: move |_| ctl::clear_ab_loop(), {t("player.ab_loop.clear")} }
                                }
                            },
                        }
                    }
                }
            }
        }
        EffectsCard { settings: settings.clone(), on_change }
    }
}

#[component]
fn AndroidBatteryOptimizationRow() -> Element {
    #[cfg(target_os = "android")]
    let (mut ignoring, mut can_open) = {
        let initial_ignoring = crate::android::is_ignoring_battery_optimizations();
        let initial_can_open = crate::android::can_open_battery_settings();
        (
            use_signal(move || initial_ignoring),
            use_signal(move || initial_can_open),
        )
    };
    #[cfg(not(target_os = "android"))]
    let (ignoring, can_open) = (use_signal(|| false), use_signal(|| false));

    let status_label = if ignoring() {
        "Unrestricted"
    } else {
        "Restricted (default)"
    };
    rsx! {
        Row {
            label: "Background battery access",
            help: "Android idle restrictions can pause online track transitions when the screen is off. Allowing unrestricted background use may increase battery consumption. Local and foreground playback work without this change.",
            div { class: "flex flex-wrap items-center gap-2",
                span { class: "text-sm font-medium text-fg", "{status_label}" }
                if can_open() {
                    Button {
                        variant: ButtonVariant::Secondary,
                        size: ButtonSize::Sm,
                        icon: "external-link",
                        onclick: move |_| {
                            #[cfg(target_os = "android")]
                            {
                                let _ = crate::android::open_battery_settings();
                            }
                        },
                        "Battery settings"
                    }
                    Button {
                        variant: ButtonVariant::Ghost,
                        size: ButtonSize::Sm,
                        onclick: move |_| {
                            #[cfg(target_os = "android")]
                            {
                                ignoring.set(crate::android::is_ignoring_battery_optimizations());
                                can_open.set(crate::android::can_open_battery_settings());
                            }
                        },
                        "Refresh"
                    }
                } else {
                    span { class: "text-xs text-muted",
                        "This device does not expose a compatible battery settings shortcut."
                    }
                }
            }
        }
    }
}

#[component]
pub fn Lyrics(settings: Arc<Settings>, on_change: EventHandler<SettingsChange>) -> Element {
    rsx! {
        SectionTitle { title: t("settings.section.lyrics"), intro: t("settings.lyrics.intro"), icon: "mic-vocal" }
        Card {
            ToggleRow {
                label: t("settings.lyrics.optin"),
                help: t("settings.lyrics.optin.help"),
                checked: settings.lyrics_enabled,
                on_change: move |v| on_change.call(SettingsChange::LyricsEnabled(v)),
            }
        }
        Banner { class: "mt-4", kind: BannerKind::Info, title: t("settings.lyrics.what_title"),
            p { {t("settings.lyrics.explain")} }
            p { class: "mt-2", {t("settings.lyrics.sent")} }
            p { class: "mt-1", {t("settings.lyrics.youtube")} }
            p { class: "mt-1", {t("settings.lyrics.not_sent")} }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enum_values_round_trip() {
        for a in [DoubleClickAction::PlayNow, DoubleClickAction::AddToQueue] {
            assert_eq!(parse_double_click(double_click_value(a)), a);
        }
        for q in [AudioQuality::Economy, AudioQuality::High] {
            assert_eq!(parse_quality(quality_value(q)), q);
        }
    }

    #[test]
    fn lyrics_change_is_off_by_default_and_toggles() {
        let s = Settings::default();
        assert!(!s.lyrics_enabled);
        assert!(s.apply(SettingsChange::LyricsEnabled(true)).lyrics_enabled);
    }
}
