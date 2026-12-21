//! "Ses efektleri" defaults inside Oynatma: the reverb, reverb amount, bass boost and the linked
//! speed/pitch switch that the player remembers between runs. Speed and pitch are not here: they
//! always start neutral (see `store::settings`).

use std::sync::Arc;

use dioxus::prelude::*;

use super::rows::{Card, Row, ToggleRow};
use crate::i18n::t;
use crate::store::settings::{FX_BASS_MAX_DB, FX_FADE_MAX, FX_MIX_MAX};
use crate::store::{ReverbPreset, Settings, SettingsChange};
use crate::ui::{SegmentedControl, Slider, TabItem};

fn reverb_items() -> Vec<TabItem> {
    ReverbPreset::ALL
        .into_iter()
        .map(|p| TabItem::new(p.id(), t(&format!("fx.reverb.{}", p.id()))))
        .collect()
}

#[component]
fn SliderRow(
    #[props(into)] label: String,
    #[props(into)] readout: String,
    value: f64,
    #[props(default = 0.0)] min: f64,
    max: f64,
    step: f64,
    big_step: f64,
    on_commit: EventHandler<f64>,
) -> Element {
    let text = format!("{label} {readout}");
    rsx! {
        div { class: "flex items-center gap-4",
            Slider {
                value,
                min,
                max,
                step,
                big_step,
                label,
                value_text: text,
                class: "min-w-0 flex-1",
                on_commit: move |v| on_commit.call(v),
            }
            span { class: "w-16 flex-none text-right text-sm font-semibold tabular-nums text-fg", "{readout}" }
        }
    }
}

#[component]
pub fn EffectsCard(settings: Arc<Settings>, on_change: EventHandler<SettingsChange>) -> Element {
    let mix = f64::from(settings.fx_reverb_mix);
    let bass = f64::from(settings.fx_bass_db);
    rsx! {
        div { class: "ow-keep-next mb-2 mt-7 px-1",
            h3 { class: "ow-display text-lg font-bold text-fg", {t("fx.title")} }
            p { class: "mt-0.5 text-sm text-muted", {t("settings.fx.help")} }
        }
        Card {
            if !cfg!(target_os = "android") {
                Row { label: t("fx.reverb"), stack: true,
                    div { class: "flex w-full flex-wrap",
                        SegmentedControl {
                            items: reverb_items(),
                            value: settings.fx_reverb.id(),
                            group: "fx-reverb",
                            class: "ow-seg flex-wrap",
                            aria_label: t("fx.reverb"),
                            on_change: move |v: String| {
                                if let Some(p) = ReverbPreset::from_id(&v) {
                                    on_change.call(SettingsChange::FxReverb(p));
                                }
                            },
                        }
                    }
                }
                Row { label: t("fx.mix"), stack: true,
                    div { class: "w-full",
                        SliderRow {
                            label: t("fx.mix"),
                            readout: format!("{}%", settings.fx_reverb_mix),
                            value: mix,
                            max: f64::from(FX_MIX_MAX),
                            step: 5.0,
                            big_step: 10.0,
                            on_commit: move |v: f64| on_change.call(SettingsChange::FxReverbMix(v.round() as u8)),
                        }
                    }
                }
            }
            Row { label: t("fx.bass"), stack: true,
                div { class: "w-full",
                    SliderRow {
                        label: t("fx.bass"),
                        readout: format!("+{} dB", settings.fx_bass_db),
                        value: bass,
                        max: f64::from(FX_BASS_MAX_DB),
                        step: 1.0,
                        big_step: 3.0,
                        on_commit: move |v: f64| on_change.call(SettingsChange::FxBassDb(v.round() as u8)),
                    }
                }
            }
            if !cfg!(target_os = "android") {
                Row { label: t("fx.eq"),
                    SegmentedControl {
                        items: vec![
                            TabItem::new("graphic", t("fx.eq.mode.graphic")),
                            TabItem::new("parametric", t("fx.eq.mode.parametric")),
                        ],
                        value: match settings.fx_eq_mode {
                            crate::store::settings::EqMode::Graphic => "graphic",
                            crate::store::settings::EqMode::Parametric => "parametric",
                        },
                        group: "settings-eq-mode",
                        class: "ow-seg",
                        aria_label: t("fx.eq"),
                        on_change: move |v: String| {
                            let m = if v == "parametric" {
                                crate::store::settings::EqMode::Parametric
                            } else {
                                crate::store::settings::EqMode::Graphic
                            };
                            on_change.call(SettingsChange::FxEqMode(m));
                        },
                    }
                }
                Row { label: t("fx.fade"), stack: true,
                    div { class: "w-full",
                        SliderRow {
                            label: t("fx.fade"),
                            readout: if settings.fx_fade == 0 { t("fx.off") } else { format!("{} s", settings.fx_fade) },
                            value: f64::from(settings.fx_fade),
                            max: f64::from(FX_FADE_MAX),
                            step: 1.0,
                            big_step: 4.0,
                            on_commit: move |v: f64| on_change.call(SettingsChange::FxFade(v.round() as u8)),
                        }
                    }
                }
            }
            ToggleRow {
                label: t("fx.level"),
                help: t("settings.fx.level_rg_note"),
                checked: settings.fx_level,
                on_change: move |v| on_change.call(SettingsChange::FxLevel(v)),
            }
            Row { label: t("settings.fx.replaygain"), help: t("settings.fx.replaygain.help"),
                SegmentedControl {
                    items: vec![
                        TabItem::new("off", t("fx.off")),
                        TabItem::new("track", t("settings.fx.replaygain.track")),
                        TabItem::new("album", t("settings.fx.replaygain.album")),
                    ],
                    value: settings.fx_rg_mode.id().to_owned(),
                    group: "settings-rg-mode",
                    class: "ow-seg",
                    aria_label: t("settings.fx.replaygain"),
                    on_change: move |v: String| {
                        let m = crate::store::settings::ReplayGainMode::from_id(&v);
                        on_change.call(SettingsChange::FxRgMode(m));
                    },
                }
            }
            Row { label: t("settings.fx.replaygain.preamp"), stack: true,
                div { class: "w-full",
                    SliderRow {
                        label: t("settings.fx.replaygain.preamp"),
                        readout: if settings.fx_rg_preamp_db > 0 {
                            format!("+{} dB", settings.fx_rg_preamp_db)
                        } else {
                            format!("{} dB", settings.fx_rg_preamp_db)
                        },
                        value: f64::from(settings.fx_rg_preamp_db),
                        min: -f64::from(crate::store::settings::EQ_MAX_DB),
                        max: f64::from(crate::store::settings::EQ_MAX_DB),
                        step: 1.0,
                        big_step: 3.0,
                        on_commit: move |v: f64| on_change.call(SettingsChange::FxRgPreampDb(v.round() as i8)),
                    }
                }
            }
            ToggleRow {
                label: t("fx.linked"),
                help: t("fx.linked.hint"),
                checked: settings.fx_linked,
                on_change: move |v| on_change.call(SettingsChange::FxLinked(v)),
            }
        }
    }
}
