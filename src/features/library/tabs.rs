//! Library tabs as a pill-shaped segmented control. Still a real `tablist` (roving tabindex,
//! arrow keys, `aria-controls` to the panel); only the look differs from `ui::Tabs`.

use dioxus::prelude::*;

use crate::ui::tabs::{roving_target, tab_id};
use crate::ui::TabItem;

fn tab_fade_script(tablist_id: &str, active_tab_id: &str) -> String {
    let list_json = serde_json::to_string(tablist_id).unwrap_or_else(|_| "\"\"".to_owned());
    let tab_json = serde_json::to_string(active_tab_id).unwrap_or_else(|_| "\"\"".to_owned());
    format!(
        r#"(function(){{
var el=document.getElementById({list_json});
if(!el)return;
var tol=2;
function update(){{
var max=Math.max(0,el.scrollWidth-el.clientWidth);
var rtl=typeof getComputedStyle==='function'&&getComputedStyle(el).direction==='rtl';
var pos=Math.abs(el.scrollLeft);
var hasStart=max>tol&&pos>tol;
var hasEnd=max>tol&&pos<max-tol;
var hasLeft=rtl?hasEnd:hasStart;
var hasRight=rtl?hasStart:hasEnd;
if(hasLeft)el.setAttribute('data-fade-left','true');else el.removeAttribute('data-fade-left');
if(hasRight)el.setAttribute('data-fade-right','true');else el.removeAttribute('data-fade-right');
}}
if(!el.__owTabFade){{
var ro=typeof ResizeObserver==='function'?new ResizeObserver(update):null;
if(ro){{ro.observe(el);for(var i=0;i<el.children.length;i++)ro.observe(el.children[i]);}}
var onScroll=function(){{update();}};
var onResize=function(){{update();}};
el.addEventListener('scroll',onScroll,{{passive:true}});
window.addEventListener('resize',onResize);
el.__owTabFade={{update:update,destroy:function(){{
el.removeEventListener('scroll',onScroll);
window.removeEventListener('resize',onResize);
if(ro)ro.disconnect();
delete el.__owTabFade;
}}}};
}}
var active=document.getElementById({tab_json});
if(active&&active.scrollIntoView)active.scrollIntoView({{block:'nearest',inline:'nearest'}});
el.__owTabFade.update();
if(typeof requestAnimationFrame==='function')requestAnimationFrame(function(){{if(el.__owTabFade)el.__owTabFade.update();}});
}})();"#
    )
}

fn tab_fade_destroy_script(tablist_id: &str) -> String {
    let list_json = serde_json::to_string(tablist_id).unwrap_or_else(|_| "\"\"".to_owned());
    format!("(function(){{var el=document.getElementById({list_json});if(el&&el.__owTabFade)el.__owTabFade.destroy();}})();")
}

#[component]
pub fn LibraryTabs(
    items: Vec<TabItem>,
    #[props(into)] value: String,
    on_change: EventHandler<String>,
    #[props(into)] aria_label: String,
    #[props(into)] group: String,
    #[props(default)] class: String,
) -> Element {
    let values: Vec<String> = items.iter().map(|i| i.value.clone()).collect();
    let current = values.iter().position(|v| *v == value).unwrap_or(0);
    let group_c = group.clone();
    let tablist_id = format!("ow-tablist-{group}");
    let list_id_eff = tablist_id.clone();
    let list_id_drop = tablist_id.clone();
    let active_tab_id = tab_id(&group, &value);
    use_effect(use_reactive!(|active_tab_id| {
        if cfg!(target_os = "android") {
            let js = tab_fade_script(&list_id_eff, &active_tab_id);
            document::eval(&js);
        }
    }));
    use_drop(move || {
        if cfg!(target_os = "android") {
            let js = tab_fade_destroy_script(&list_id_drop);
            document::eval(&js);
        }
    });
    let mobile_class = if cfg!(target_os = "android") {
        "ow-mobile-library-tabs"
    } else {
        ""
    };
    rsx! {
        div {
            id: "{tablist_id}",
            role: "tablist",
            "aria-label": "{aria_label}",
            class: "inline-flex max-w-full items-center gap-1 overflow-x-auto rounded-full border border-line bg-surface p-1 {mobile_class} {class}",
            onkeydown: move |e| {
                if let Some(next) = roving_target(&e.key(), current, values.len()) {
                    e.prevent_default();
                    on_change.call(values[next].clone());
                    document::eval(&format!("window.ow.focusId('{}')", tab_id(&group_c, &values[next])));
                }
            },
            for item in items {
                {
                    let selected = item.value == value;
                    let v = item.value.clone();
                    let tone = if selected {
                        "bg-surface-2 text-fg shadow-[inset_0_0_0_1px_var(--ow-border-strong)]"
                    } else {
                        "text-muted hover:bg-hover hover:text-fg"
                    };
                    rsx! {
                        button {
                            key: "{item.value}",
                            id: tab_id(&group, &item.value),
                            r#type: "button",
                            role: "tab",
                            "aria-selected": "{selected}",
                            "aria-controls": "ow-panel-{group}-{item.value}",
                            tabindex: if selected { "0" } else { "-1" },
                            class: "inline-flex h-9 flex-none items-center rounded-full px-5 text-sm font-semibold transition-[background-color,color] duration-(--ow-dur-hover) ease-ow {tone}",
                            onclick: move |_| on_change.call(v.clone()),
                            "{item.label}"
                        }
                    }
                }
            }
        }
    }
}
