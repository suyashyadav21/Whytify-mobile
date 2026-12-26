//! TextInput, SearchInput and Select.
//!
//! * `TextInput { label, value, oninput, placeholder, error, hint }`: visible label, error is
//!   announced (`aria-invalid` + `aria-describedby`).
//! * `SearchInput { value, oninput, onsubmit, placeholder, aria_label }`: search icon, clear
//!   button, Enter submits. Give it `id: "ow-global-search"` to join `/` and Ctrl+K focus.
//! * `Select { options, value, on_change, aria_label }`: a `DropdownMenu` of the options, the
//!   current one ticked.

use dioxus::prelude::*;

use super::cls::next_id;
use super::icon::Icon;
use super::menu::{DropdownMenu, MenuAlign, MenuItem};

const FIELD: &str = "w-full border text-sm text-fg placeholder:text-placeholder \
transition-colors duration-(--ow-dur-hover) hover:border-line-strong focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-accent-text \
disabled:opacity-50";

#[component]
pub fn TextInput(
    #[props(into, default)] label: Option<String>,
    #[props(into, default)] aria_label: Option<String>,
    #[props(into)] value: String,
    oninput: EventHandler<String>,
    #[props(into, default)] placeholder: Option<String>,
    #[props(into, default)] hint: Option<String>,
    #[props(into, default)] error: Option<String>,
    #[props(into, default)] icon: Option<String>,
    #[props(into, default = "text".to_string())] kind: String,
    #[props(default)] disabled: bool,
    #[props(into, default)] id: Option<String>,
    #[props(default)] search_policy: bool,
    #[props(default)] onsubmit: EventHandler<()>,
    #[props(default)] class: String,
) -> Element {
    let auto = use_hook(|| next_id("input"));
    let id = id.unwrap_or(auto);
    let msg_id = format!("{id}-msg");
    let border = if error.is_some() {
        "border-danger-text"
    } else {
        "border-line-strong"
    };
    let pad = if icon.is_some() { "pl-10 pr-3" } else { "px-3" };
    let described = (error.is_some() || hint.is_some()).then(|| msg_id.clone());
    rsx! {
        div { class: "flex flex-col gap-1.5 {class}",
            if let Some(l) = label {
                label { r#for: "{id}", class: "text-sm font-semibold text-fg", "{l}" }
            }
            div { class: "relative",
                if let Some(name) = icon {
                    Icon { name, size: 18, class: "pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-muted" }
                }
                input {
                    id: "{id}",
                    r#type: "{kind}",
                    class: "{FIELD} h-10 rounded-md bg-surface-2 {border} {pad}",
                    value: "{value}",
                    placeholder,
                    disabled,
                    autocomplete: search_policy.then_some("off"),
                    "autocorrect": search_policy.then_some("off"),
                    "autocapitalize": search_policy.then_some("none"),
                    spellcheck: search_policy.then_some("false"),
                    "aria-label": aria_label,
                    "aria-invalid": error.is_some().then_some("true"),
                    "aria-describedby": described,
                    oninput: move |e| oninput.call(e.value()),
                    onkeydown: move |e| {
                        if e.key() == Key::Enter {
                            onsubmit.call(());
                        }
                    },
                }
            }
            if let Some(err) = error.clone() {
                p { id: "{msg_id}", class: "flex items-center gap-1.5 text-sm text-danger-text", role: "alert",
                    Icon { name: "circle-alert", size: 16 }
                    "{err}"
                }
            } else if let Some(h) = hint {
                p { id: "{msg_id}", class: "text-sm text-muted", "{h}" }
            }
        }
    }
}

#[component]
pub fn SearchInput(
    #[props(into)] value: String,
    oninput: EventHandler<String>,
    #[props(default)] onsubmit: EventHandler<String>,
    #[props(default)] onfocus: EventHandler<()>,
    #[props(into, default)] placeholder: Option<String>,
    #[props(into)] aria_label: String,
    #[props(into, default)] id: Option<String>,
    #[props(into, default)] clear_label: Option<String>,
    #[props(default)] class: String,
) -> Element {
    let auto = use_hook(|| next_id("search"));
    let id = id.unwrap_or(auto);
    let clear_label = clear_label.unwrap_or_else(|| crate::i18n::t("common.clear"));
    // Seed DOM `defaultValue` once on mount so VirtualDom diffs NEVER send `setAttributeInner("value", ...)`
    // during typing or IME composition (mathematically prevents delayed overwrite -> HHello/YYellow/ThiThis).
    let initial_seed = use_hook(|| value.clone());
    let mut draft = use_signal(|| value.clone());
    let mut focused = use_signal(|| false);
    let mut composing = use_signal(|| false);
    let mut last_prop = use_signal(|| value.clone());
    // Intentional external value changes (e.g. clicking history/suggestion or navigation restore)
    // update the DOM explicitly through the scoped `SetInputValue` bridge, never via reactive `value:`.
    if *last_prop.peek() != value {
        let prev = last_prop.peek().clone();
        last_prop.set(value.clone());
        let matches_prev_draft = *draft.peek() == prev;
        if (!*focused.peek() && !*composing.peek()) || matches_prev_draft {
            draft.set(value.clone());
            super::dom::apply(super::dom::Update::SetInputValue {
                id: &id,
                value: &value,
            });
        }
    }
    let id_for_esc = id.clone();
    let id_for_clear = id.clone();
    let has_value = !draft.read().is_empty();
    rsx! {
        div { class: "relative {class}", role: "search",
            Icon { name: "search", size: 18, class: "pointer-events-none absolute left-4 top-1/2 -translate-y-1/2 text-muted" }
            input {
                id: "{id}",
                r#type: "search",
                autocomplete: "off",
                "autocorrect": "off",
                "autocapitalize": "none",
                spellcheck: "false",
                class: "{FIELD} ow-panel h-11 rounded-full border-line pl-11 pr-10 [&::-webkit-search-cancel-button]:hidden",
                initial_value: "{initial_seed}",
                placeholder,
                "aria-label": "{aria_label}",
                oncompositionstart: move |_| composing.set(true),
                oncompositionend: move |_| composing.set(false),
                oninput: move |e| {
                    let next = e.value();
                    draft.set(next.clone());
                    oninput.call(next);
                },
                onfocus: move |_| {
                    focused.set(true);
                    onfocus.call(());
                },
                onblur: move |_| {
                    focused.set(false);
                    composing.set(false);
                },
                onkeydown: move |e| match e.key() {
                    Key::Enter => {
                        if *composing.peek() {
                            return;
                        }
                        onsubmit.call(draft.peek().clone());
                    }
                    Key::Escape if has_value => {
                        e.stop_propagation();
                        composing.set(false);
                        draft.set(String::new());
                        super::dom::apply(super::dom::Update::SetInputValue {
                            id: &id_for_esc,
                            value: "",
                        });
                        oninput.call(String::new());
                    }
                    _ => {}
                },
            }
            if has_value {
                button {
                    r#type: "button",
                    "aria-label": "{clear_label}",
                    class: "absolute right-0.5 top-1/2 flex h-9 w-9 -translate-y-1/2 items-center justify-center rounded-full text-muted hover:bg-hover hover:text-fg",
                    onclick: move |_| {
                        composing.set(false);
                        draft.set(String::new());
                        super::dom::apply(super::dom::Update::SetInputValue {
                            id: &id_for_clear,
                            value: "",
                        });
                        oninput.call(String::new());
                    },
                    Icon { name: "x", size: 16 }
                }
            }
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct SelectOption {
    pub value: String,
    pub label: String,
    /// Lucide icon name or picture (`src`) shown before the label in the menu.
    pub icon: Option<String>,
    pub image: Option<String>,
}

/// A value picker in the app's own menu style: the trigger shows the current choice, the open menu
/// ticks it.
#[component]
pub fn Select(
    options: Vec<SelectOption>,
    #[props(into)] value: String,
    on_change: EventHandler<String>,
    #[props(into, default)] aria_label: Option<String>,
    #[props(default)] class: String,
) -> Element {
    let current = options
        .iter()
        .find(|o| o.value == value)
        .map(|o| o.label.clone())
        .unwrap_or_default();
    rsx! {
        div { class: "{class}",
            DropdownMenu { label: current, aria_label, align: MenuAlign::End,
                for o in options {
                    MenuItem {
                        key: "{o.value}",
                        label: o.label.clone(),
                        icon: o.icon.clone(),
                        image: o.image.clone(),
                        checked: o.value == value,
                        onselect: move |_| on_change.call(o.value.clone()),
                    }
                }
            }
        }
    }
}
