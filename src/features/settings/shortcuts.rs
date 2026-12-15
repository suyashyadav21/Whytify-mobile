//! Klavye kısayolları: in-app shortcuts + opt-in system-wide global hotkeys.

#[cfg(not(target_os = "android"))]
use dioxus::desktop::{use_window, DesktopContext};
use dioxus::html::input_data::keyboard_types::{Code as HtmlCode, Key, Modifiers};
#[cfg(target_os = "android")]
use dioxus::mobile::{use_window, DesktopContext};
use dioxus::prelude::*;

use super::rows::{Card, SectionTitle, ToggleRow};
use crate::features::shell::global_hotkeys::{
    action_label_key, apply_to_window, default_combo, from_browser_key_event, set_recording,
    suggested_defaults, HOTKEY_ERRORS,
};
use crate::features::shell::shortcut_list::SHORTCUTS;
use crate::i18n::t;
use crate::store::{self, GlobalHotkeyAction, SettingsChange};
use crate::ui::{Button, ButtonSize, ButtonVariant, Kbd};

fn html_code_to_str(code: HtmlCode) -> String {
    format!("{code:?}")
}

fn apply_bindings(
    win: &DesktopContext,
    mut rev: Signal<u64>,
    next_map: std::collections::HashMap<GlobalHotkeyAction, String>,
) {
    let _ = store::settings().update(|s| s.apply(SettingsChange::GlobalHotkeys(next_map)));
    apply_to_window(win);
    rev += 1;
}

#[component]
pub fn Shortcuts() -> Element {
    let window = use_window();
    let mut rev = use_signal(|| 0u64);
    let _r = rev();
    let cfg = store::settings().get();
    let mut recording_for: Signal<Option<GlobalHotkeyAction>> = use_signal(|| None);
    let mut local_errors: Signal<std::collections::HashMap<GlobalHotkeyAction, String>> =
        use_signal(std::collections::HashMap::new);

    let os_errors = HOTKEY_ERRORS.read();

    rsx! {
        SectionTitle { title: t("settings.section.shortcuts"), intro: t("settings.shortcuts.intro"), icon: "keyboard" }
        Card {
            for def in SHORTCUTS {
                div { key: "{def.label}", class: "flex flex-nowrap items-center justify-between gap-4 border-b border-line py-3",
                    span { class: "min-w-0 flex-1 text-sm text-fg", {t(def.label)} }
                    Kbd { class: "h-7 shrink-0 whitespace-nowrap px-2 text-sm", {t(def.keys)} }
                }
            }
        }

        div { class: "mt-8" }
        SectionTitle {
            title: t("shortcuts.global.title"),
            intro: t("shortcuts.global.intro"),
            icon: "keyboard",
        }
        Card {
            ToggleRow {
                label: t("shortcuts.global.enable"),
                help: t("shortcuts.global.enable.help"),
                checked: cfg.global_hotkeys_enabled,
                on_change: {
                    let win = use_window();
                    move |v| {
                        set_recording(false);
                        recording_for.set(None);
                        local_errors.write().clear();
                        let _ = store::settings().update(|s| s.apply(SettingsChange::GlobalHotkeysEnabled(v)));
                        apply_to_window(&win);
                        rev += 1;
                    }
                },
            }

            if cfg.global_hotkeys_enabled {
                div { class: "flex flex-wrap items-center justify-between gap-3 border-t border-line py-3",
                    p { class: "text-xs text-muted", {t("shortcuts.global.altgr_note")} }
                    Button {
                        variant: ButtonVariant::Secondary,
                        size: ButtonSize::Sm,
                        onclick: {
                            let win = window.clone();
                            move |_| {
                                local_errors.write().clear();
                                apply_bindings(&win, rev, suggested_defaults());
                            }
                        },
                        {t("shortcuts.global.use_suggested")}
                    }
                }

                for action in GlobalHotkeyAction::ALL {
                    {
                        let current = cfg.global_hotkeys.get(&action).cloned().unwrap_or_default();
                        let is_rec = recording_for() == Some(action);
                        let err = local_errors
                            .read()
                            .get(&action)
                            .cloned()
                            .or_else(|| os_errors.get(&action).cloned());
                        let map_clear = cfg.global_hotkeys.clone();
                        let map_reset = cfg.global_hotkeys.clone();
                        let map_rec = cfg.global_hotkeys.clone();
                        let win_rec = window.clone();
                        let win_clear = window.clone();
                        let win_reset = window.clone();
                        rsx! {
                            div {
                                key: "{action_label_key(action)}",
                                class: "border-t border-line py-3",
                                div { class: "flex flex-nowrap items-center justify-between gap-4",
                                    span { class: "min-w-0 flex-1 text-sm font-medium text-fg", {t(action_label_key(action))} }
                                    div { class: "flex shrink-0 flex-nowrap items-center gap-2",
                                        button {
                                            r#type: "button",
                                            class: if is_rec {
                                                "w-[180px] shrink-0 truncate rounded-md border border-accent bg-accent/15 px-3 py-1.5 text-center text-xs font-semibold text-accent-text"
                                            } else {
                                                "w-[180px] shrink-0 truncate rounded-md border border-line bg-surface-1 px-3 py-1.5 text-center text-xs font-mono text-fg hover:bg-hover"
                                            },
                                            onclick: move |_| {
                                                set_recording(!is_rec);
                                                recording_for.set(if is_rec { None } else { Some(action) });
                                            },
                                            onblur: move |_| {
                                                if recording_for() == Some(action) {
                                                    set_recording(false);
                                                    recording_for.set(None);
                                                }
                                            },
                                            onkeydown: move |e| {
                                                if recording_for() != Some(action) {
                                                    return;
                                                }
                                                e.prevent_default();
                                                e.stop_propagation();
                                                if e.key() == Key::Escape && e.modifiers().is_empty() {
                                                    set_recording(false);
                                                    recording_for.set(None);
                                                    return;
                                                }
                                                let mods = e.modifiers();
                                                let code_str = html_code_to_str(e.code());
                                                if let Some(res) = from_browser_key_event(
                                                    mods.contains(Modifiers::CONTROL),
                                                    mods.contains(Modifiers::ALT),
                                                    mods.contains(Modifiers::SHIFT),
                                                    mods.contains(Modifiers::META),
                                                    &code_str,
                                                ) {
                                                    set_recording(false);
                                                    recording_for.set(None);
                                                    match res {
                                                        Ok(combo) => {
                                                            local_errors.write().remove(&action);
                                                            let mut next = map_rec.clone();
                                                            next.insert(action, combo);
                                                            apply_bindings(&win_rec, rev, next);
                                                        }
                                                        Err(err) => {
                                                            local_errors.write().insert(action, err.user_message());
                                                        }
                                                    }
                                                }
                                            },
                                            if is_rec {
                                                {t("shortcuts.global.press_keys")}
                                            } else if current.is_empty() {
                                                {t("shortcuts.global.unassigned")}
                                            } else {
                                                "{current}"
                                            }
                                        }
                                        Button {
                                            variant: ButtonVariant::Secondary,
                                            size: ButtonSize::Sm,
                                            disabled: current.is_empty(),
                                            onclick: move |_| {
                                                local_errors.write().remove(&action);
                                                let mut next = map_clear.clone();
                                                next.remove(&action);
                                                apply_bindings(&win_clear, rev, next);
                                            },
                                            {t("shortcuts.global.clear")}
                                        }
                                        Button {
                                            variant: ButtonVariant::Secondary,
                                            size: ButtonSize::Sm,
                                            onclick: move |_| {
                                                local_errors.write().remove(&action);
                                                let mut next = map_reset.clone();
                                                next.insert(action, default_combo(action).to_owned());
                                                apply_bindings(&win_reset, rev, next);
                                            },
                                            {t("shortcuts.global.reset")}
                                        }
                                    }
                                }
                                if let Some(msg) = err {
                                    p { class: "mt-1 text-xs text-danger-text", "{msg}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
