//! Equalizer part of the sound effects popover: built-in and saved curves, then one line per band.

use dioxus::prelude::*;

use super::effects_parts::FxRow;
use crate::features::settings::boot;
use crate::i18n::t;
use crate::player::effects::{self, Fx, EQ_FREQS};
use crate::store::settings::{
    EqMode, EqPreset, PeqBand, PeqPreset, PeqType, EQ_BANDS, EQ_MAX_DB, EQ_NAME_MAX,
    EQ_PRESETS_MAX, PEQ_BANDS_MAX, PEQ_FREQ_MAX, PEQ_FREQ_MIN, PEQ_Q_X10_MAX, PEQ_Q_X10_MIN,
};
use crate::store::{self, SettingsChange};
use crate::ui::{
    Button, ButtonSize, ButtonVariant, IconButton, IconButtonSize, SegmentedControl, TabItem,
    TextInput,
};

/// Built-in curves: (id, i18n key, gains).
pub const EQ_BUILTIN: [(&str, &str, [i8; EQ_BANDS]); 5] = [
    ("flat", "fx.eq.flat", [0; EQ_BANDS]),
    ("bass", "fx.eq.bass", [6, 5, 4, 2, 0, 0, 0, 0, 0, 0]),
    ("vocal", "fx.eq.vocal", [-2, -2, -1, 1, 3, 4, 3, 1, 0, -1]),
    (
        "electronic",
        "fx.eq.electronic",
        [5, 4, 1, 0, -2, 1, 0, 2, 4, 5],
    ),
    ("rock", "fx.eq.rock", [4, 3, 2, 0, -1, -1, 1, 2, 3, 4]),
];

/// "32", "1k", "16k".
pub fn band_label(hz: u32) -> String {
    if hz >= 1000 {
        format!("{}k", hz / 1000)
    } else {
        hz.to_string()
    }
}

/// Map `hz` (20..=20000) to a 0..=1000 logarithmic slider position.
pub fn freq_to_slider(hz: u16) -> f64 {
    let hz = f64::from(hz.clamp(PEQ_FREQ_MIN, PEQ_FREQ_MAX));
    let ratio = f64::from(PEQ_FREQ_MAX) / f64::from(PEQ_FREQ_MIN);
    ((hz / f64::from(PEQ_FREQ_MIN)).ln() / ratio.ln() * 1000.0).round()
}

/// Map a 0..=1000 logarithmic slider position back to 20..=20000 Hz.
pub fn slider_to_freq(pos: f64) -> u16 {
    if !pos.is_finite() {
        return 1000;
    }
    let t = (pos / 1000.0).clamp(0.0, 1.0);
    let ratio = f64::from(PEQ_FREQ_MAX) / f64::from(PEQ_FREQ_MIN);
    let hz = f64::from(PEQ_FREQ_MIN) * ratio.powf(t);
    hz.round()
        .clamp(f64::from(PEQ_FREQ_MIN), f64::from(PEQ_FREQ_MAX)) as u16
}

pub fn parse_peq_type(id: &str) -> PeqType {
    match id {
        "lowshelf" => PeqType::LowShelf,
        "highshelf" => PeqType::HighShelf,
        _ => PeqType::Peaking,
    }
}

pub fn set_peq_band_type(fx: Fx, index: usize, id: &str) -> Fx {
    let mut next = fx.peq_slice().to_vec();
    if let Some(b) = next.get_mut(index) {
        b.filter_type = parse_peq_type(id);
        return fx.with_peq_bands(&next);
    }
    fx
}

/// "+3 dB", "-2 dB", "0 dB".
pub fn db_text(db: i8) -> String {
    if db > 0 {
        format!("+{db} dB")
    } else {
        format!("{db} dB")
    }
}

/// The saved list with `bands` stored under `name` (replacing a preset of the same name).
pub fn with_preset(list: &[EqPreset], name: &str, bands: [i8; EQ_BANDS]) -> Vec<EqPreset> {
    let name: String = name.trim().chars().take(EQ_NAME_MAX).collect();
    let mut out: Vec<EqPreset> = list.iter().filter(|p| p.name != name).cloned().collect();
    out.push(EqPreset { name, bands });
    out
}

fn save_presets(list: Vec<EqPreset>) {
    boot::commit(SettingsChange::EqPresets(list));
}

pub fn with_peq_preset(
    list: &[PeqPreset],
    name: &str,
    preamp_db: i8,
    bands: &[PeqBand],
) -> Vec<PeqPreset> {
    let name: String = name.trim().chars().take(EQ_NAME_MAX).collect();
    let mut out: Vec<PeqPreset> = list.iter().filter(|p| p.name != name).cloned().collect();
    out.push(PeqPreset {
        name,
        preamp_db,
        bands: bands.to_vec(),
    });
    out
}

fn peq_type_label(ty: PeqType) -> String {
    match ty {
        PeqType::LowShelf => t("fx.peq.low_shelf"),
        PeqType::Peaking => t("fx.peq.peaking"),
        PeqType::HighShelf => t("fx.peq.high_shelf"),
    }
}

#[component]
fn ParametricEqBody(fx: Fx) -> Element {
    let mut naming = use_signal(|| None::<String>);
    let saved = store::settings().get().peq_presets.clone();
    let full = saved.len() >= EQ_PRESETS_MAX;
    let bands = fx.peq_slice().to_vec();
    let peq_neutral = fx.peq_preamp == 0 && bands.iter().all(|b| b.gain_db == 0);
    rsx! {
        div { class: "flex flex-col gap-2",
            if !saved.is_empty() {
                div { class: "flex flex-wrap gap-1.5",
                    for p in saved.iter().cloned() {
                        div { key: "peq-{p.name}", class: "flex items-center",
                            Button {
                                variant: if fx.peq_preamp == p.preamp_db && bands == p.bands { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                                size: ButtonSize::Sm,
                                onclick: move |_| {
                                    let pre = f64::from(p.preamp_db);
                                    let b = p.bands.clone();
                                    effects::update(move |f| f.with_peq_preamp(pre).with_peq_bands(&b));
                                },
                                "{p.name}"
                            }
                            IconButton {
                                icon: "x",
                                label: format!("{} {}", t("common.delete"), p.name),
                                size: IconButtonSize::Sm,
                                onclick: {
                                    let name = p.name.clone();
                                    move |_| {
                                        let list = store::settings().get().peq_presets.clone();
                                        boot::commit(SettingsChange::PeqPresets(
                                            list.into_iter().filter(|q| q.name != name).collect(),
                                        ));
                                    }
                                },
                            }
                        }
                    }
                }
            }
            if let Some(name) = naming() {
                div { class: "flex items-center gap-1.5",
                    TextInput {
                        id: "ow-peq-name",
                        aria_label: t("fx.eq.name"),
                        placeholder: t("fx.eq.name"),
                        value: name.clone(),
                        class: "min-w-0 flex-1",
                        oninput: move |v: String| naming.set(Some(v)),
                        onsubmit: move |_| {
                            let name = naming().unwrap_or_default();
                            if !name.trim().is_empty() {
                                let list = store::settings().get().peq_presets.clone();
                                let cur = *effects::FX.peek();
                                boot::commit(SettingsChange::PeqPresets(with_peq_preset(
                                    &list,
                                    &name,
                                    cur.peq_preamp,
                                    cur.peq_slice(),
                                )));
                            }
                            naming.set(None);
                        },
                    }
                    IconButton {
                        icon: "x",
                        label: t("common.cancel"),
                        size: IconButtonSize::Sm,
                        onclick: move |_| naming.set(None),
                    }
                }
            } else if !full {
                div { class: "flex items-center gap-2",
                    Button {
                        variant: ButtonVariant::Ghost,
                        size: ButtonSize::Sm,
                        disabled: peq_neutral,
                        onclick: move |_| {
                            naming.set(Some(String::new()));
                            document::eval("setTimeout(function(){var e=document.getElementById('ow-peq-name');if(e)e.focus();},30)");
                        },
                        {t("fx.eq.save")}
                    }
                    if bands.len() < PEQ_BANDS_MAX {
                        Button {
                            variant: ButtonVariant::Secondary,
                            size: ButtonSize::Sm,
                            icon: "plus",
                            onclick: move |_| {
                                let mut next = effects::FX.peek().peq_slice().to_vec();
                                if next.len() < PEQ_BANDS_MAX {
                                    next.push(PeqBand::default());
                                    effects::update(move |f| f.with_peq_bands(&next));
                                }
                            },
                            {t("fx.peq.add_band")}
                        }
                    }
                }
            }
            FxRow {
                label: t("fx.peq.preamp"),
                readout: db_text(fx.peq_preamp),
                value: f64::from(fx.peq_preamp),
                min: -f64::from(EQ_MAX_DB),
                max: f64::from(EQ_MAX_DB),
                step: 1.0,
                big_step: 3.0,
                on_input: move |v| effects::update(|f| f.with_peq_preamp(v)),
            }
            for (i, band) in bands.iter().copied().enumerate() {
                div { key: "pb-{i}", class: "flex flex-col gap-1 rounded-md border border-line bg-surface-2/50 p-2",
                    div { class: "flex items-center justify-between gap-1.5",
                        div { class: "flex items-center gap-1", role: "group", "aria-label": t("fx.peq.type"),
                            for ty in PeqType::ALL {
                                {
                                    let active = band.filter_type == ty;
                                    let tid = ty.id();
                                    rsx! {
                                        Button {
                                            key: "{tid}",
                                            variant: if active { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                                            size: ButtonSize::Sm,
                                            pressed: Some(active),
                                            onclick: move |_| {
                                                effects::update(|f| set_peq_band_type(f, i, tid));
                                            },
                                            {peq_type_label(ty)}
                                        }
                                    }
                                }
                            }
                        }
                        IconButton {
                            icon: "x",
                            label: t("common.delete"),
                            size: IconButtonSize::Sm,
                            onclick: move |_| {
                                let mut next = effects::FX.peek().peq_slice().to_vec();
                                if i < next.len() {
                                    next.remove(i);
                                    effects::update(move |f| f.with_peq_bands(&next));
                                }
                            },
                        }
                    }
                    FxRow {
                        label: t("fx.peq.freq"),
                        readout: format!("{} Hz", band.freq_hz),
                        value: freq_to_slider(band.freq_hz),
                        min: 0.0,
                        max: 1000.0,
                        step: 1.0,
                        big_step: 25.0,
                        on_input: move |v: f64| {
                            let mut next = effects::FX.peek().peq_slice().to_vec();
                            if let Some(b) = next.get_mut(i) {
                                b.freq_hz = slider_to_freq(v);
                                effects::update(move |f| f.with_peq_bands(&next));
                            }
                        },
                    }
                    FxRow {
                        label: t("fx.peq.gain"),
                        readout: db_text(band.gain_db),
                        value: f64::from(band.gain_db),
                        min: -f64::from(EQ_MAX_DB),
                        max: f64::from(EQ_MAX_DB),
                        step: 1.0,
                        big_step: 3.0,
                        on_input: move |v: f64| {
                            let mut next = effects::FX.peek().peq_slice().to_vec();
                            if let Some(b) = next.get_mut(i) {
                                b.gain_db = v.round().clamp(-f64::from(EQ_MAX_DB), f64::from(EQ_MAX_DB)) as i8;
                                effects::update(move |f| f.with_peq_bands(&next));
                            }
                        },
                    }
                    FxRow {
                        label: "Q".to_owned(),
                        readout: format!("{:.1}", f64::from(band.q_x10) / 10.0),
                        value: f64::from(band.q_x10),
                        min: f64::from(PEQ_Q_X10_MIN),
                        max: f64::from(PEQ_Q_X10_MAX),
                        step: 1.0,
                        big_step: 5.0,
                        on_input: move |v: f64| {
                            let mut next = effects::FX.peek().peq_slice().to_vec();
                            if let Some(b) = next.get_mut(i) {
                                b.q_x10 = v.round().clamp(f64::from(PEQ_Q_X10_MIN), f64::from(PEQ_Q_X10_MAX)) as u8;
                                effects::update(move |f| f.with_peq_bands(&next));
                            }
                        },
                    }
                }
            }
        }
    }
}

#[component]
pub fn EqSection(fx: Fx) -> Element {
    let peq_active = fx.eq_mode == EqMode::Parametric;
    let mut open = use_signal(|| fx.eq != [0; EQ_BANDS] || peq_active);
    let mut naming = use_signal(|| None::<String>);
    let saved = store::settings().get().eq_presets.clone();
    let full = saved.len() >= EQ_PRESETS_MAX;
    let modes = vec![
        TabItem::new("graphic", t("fx.eq.mode.graphic")),
        TabItem::new("parametric", t("fx.eq.mode.parametric")),
    ];
    let mode_val = if peq_active { "parametric" } else { "graphic" };
    rsx! {
        div { class: "flex flex-col gap-2",
            button {
                r#type: "button",
                class: "flex items-center justify-between text-sm font-semibold text-fg",
                "aria-expanded": "{open()}",
                onclick: move |_| open.toggle(),
                {t("fx.eq")}
                span { class: "text-xs text-muted", if open() { "−" } else { "+" } }
            }
            if open() {
                if !cfg!(target_os = "android") {
                    SegmentedControl {
                        items: modes,
                        value: mode_val.to_owned(),
                        group: "eq-mode",
                        class: "ow-seg self-start",
                        aria_label: t("fx.eq"),
                        on_change: move |v: String| {
                            let m = if v == "parametric" { EqMode::Parametric } else { EqMode::Graphic };
                            effects::update(|f| f.with_eq_mode(m));
                        },
                    }
                }
                if !cfg!(target_os = "android") && peq_active {
                    ParametricEqBody { fx }
                } else {
                if cfg!(target_os = "android") {
                    p { class: "text-[11px] text-muted", "Mapped to your device's native EQ bands." }
                }
                div { class: "flex flex-wrap gap-1.5", role: "group", "aria-label": t("fx.eq"),
                    for (id, key, bands) in EQ_BUILTIN {
                        Button {
                            key: "{id}",
                            variant: if fx.eq == bands { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                            size: ButtonSize::Sm,
                            pressed: Some(fx.eq == bands),
                            onclick: move |_| effects::update(|f| f.with_eq(bands)),
                            {t(key)}
                        }
                    }
                    for p in saved.iter().cloned() {
                        div { key: "u-{p.name}", class: "flex items-center",
                            Button {
                                variant: if fx.eq == p.bands { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                                size: ButtonSize::Sm,
                                pressed: Some(fx.eq == p.bands),
                                onclick: move |_| effects::update(|f| f.with_eq(p.bands)),
                                "{p.name}"
                            }
                            IconButton {
                                icon: "x",
                                label: format!("{} {}", t("common.delete"), p.name),
                                size: IconButtonSize::Sm,
                                onclick: {
                                    let name = p.name.clone();
                                    move |_| {
                                        let list = store::settings().get().eq_presets.clone();
                                        save_presets(list.into_iter().filter(|q| q.name != name).collect());
                                    }
                                },
                            }
                        }
                    }
                }
                if let Some(name) = naming() {
                    div { class: "flex items-center gap-1.5",
                        TextInput {
                            id: "ow-eq-name",
                            aria_label: t("fx.eq.name"),
                            placeholder: t("fx.eq.name"),
                            value: name.clone(),
                            class: "min-w-0 flex-1",
                            oninput: move |v: String| naming.set(Some(v)),
                            onsubmit: move |_| {
                                let name = naming().unwrap_or_default();
                                if !name.trim().is_empty() {
                                    let list = store::settings().get().eq_presets.clone();
                                    save_presets(with_preset(&list, &name, effects::FX.peek().eq));
                                }
                                naming.set(None);
                            },
                        }
                        IconButton {
                            icon: "check",
                            label: t("fx.eq.save"),
                            size: IconButtonSize::Sm,
                            onclick: move |_| {
                                let name = naming().unwrap_or_default();
                                if !name.trim().is_empty() {
                                    let list = store::settings().get().peq_presets.clone();
                                    let cur = *effects::FX.peek();
                                    boot::commit(SettingsChange::PeqPresets(with_peq_preset(
                                        &list,
                                        &name,
                                        cur.peq_preamp,
                                        cur.peq_slice(),
                                    )));
                                }
                                naming.set(None);
                            },
                        }
                        IconButton {
                            icon: "x",
                            label: t("common.cancel"),
                            size: IconButtonSize::Sm,
                            onclick: move |_| naming.set(None),
                        }
                    }
                } else if !full {
                    Button {
                        variant: ButtonVariant::Ghost,
                        size: ButtonSize::Sm,
                        class: "self-start",
                        disabled: fx.eq == [0; EQ_BANDS],
                        onclick: move |_| {
                            naming.set(Some(String::new()));
                            document::eval("setTimeout(function(){var e=document.getElementById('ow-eq-name');if(e)e.focus();},30)");
                        },
                        {t("fx.eq.save")}
                    }
                }
                div { class: "flex flex-col",
                    for (i, hz) in EQ_FREQS.into_iter().enumerate() {
                        FxRow {
                            key: "{hz}",
                            label: band_label(hz),
                            readout: db_text(fx.eq[i]),
                            value: f64::from(fx.eq[i]),
                            min: -f64::from(EQ_MAX_DB),
                            max: f64::from(EQ_MAX_DB),
                            step: 1.0,
                            big_step: 3.0,
                            on_input: move |v| effects::update(|f| f.with_band(i, v)),
                        }
                    }
                }
                }
            }
        }
    }
}

// Local-only tests (see build.rs); `include!` keeps rustfmt from looking for the file.
#[cfg(all(test, private_tests))]
mod tests {
    include!("effects_eq_tests.rs");
}

#[cfg(test)]
mod peq_ui_tests {
    use super::*;
    use crate::store::versioned::Store;

    #[test]
    fn freq_slider_is_logarithmic_and_preserves_saved_bounds() {
        assert_eq!(freq_to_slider(20), 0.0);
        assert_eq!(freq_to_slider(20_000), 1000.0);
        let mid = freq_to_slider(1000);
        assert!(
            mid > 500.0 && mid < 600.0,
            "1000 Hz should sit near middle, got {mid}"
        );
        assert_eq!(slider_to_freq(0.0), 20);
        assert_eq!(slider_to_freq(1000.0), 20_000);
        let back = slider_to_freq(mid);
        assert!(
            (i32::from(back) - 1000).abs() <= 5,
            "round-trip 1000 Hz -> {back}"
        );
    }

    #[test]
    fn peq_band_type_and_saved_curve_persist_across_restart() {
        let dir = std::env::temp_dir().join(format!("wt-peq-ui-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::<crate::store::Settings>::open(&dir);

        let fx0 = Fx::default()
            .with_eq_mode(EqMode::Parametric)
            .with_peq_bands(&[PeqBand {
                filter_type: PeqType::Peaking,
                freq_hz: 120,
                gain_db: 4,
                q_x10: 10,
            }]);
        let fx1 = set_peq_band_type(fx0, 0, "lowshelf");
        assert_eq!(fx1.peq_slice()[0].filter_type, PeqType::LowShelf);
        assert_eq!(fx1.to_message()["peqBands"][0]["type"], "lowshelf");

        let presets = with_peq_preset(&[], "Warm", fx1.peq_preamp, fx1.peq_slice());
        store
            .update(|s| {
                s.apply(SettingsChange::FxEqMode(fx1.eq_mode))
                    .apply(SettingsChange::FxPeqPreampDb(fx1.peq_preamp))
                    .apply(SettingsChange::FxPeqBands(fx1.peq_slice().to_vec()))
                    .apply(SettingsChange::PeqPresets(presets.clone()))
            })
            .unwrap();
        store.flush().unwrap();

        let reopened = Store::<crate::store::Settings>::open(&dir).get();
        assert_eq!(reopened.fx_eq_mode, EqMode::Parametric);
        assert_eq!(reopened.fx_peq_bands.len(), 1);
        assert_eq!(reopened.fx_peq_bands[0].filter_type, PeqType::LowShelf);
        assert_eq!(reopened.peq_presets.len(), 1);
        assert_eq!(reopened.peq_presets[0].name, "Warm");
        assert_eq!(
            reopened.peq_presets[0].bands[0].filter_type,
            PeqType::LowShelf
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
