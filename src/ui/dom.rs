//! Scoped DOM updates. Dynamic strings cross the native boundary only as JSON data.
use serde::Serialize;

#[cfg(any(not(target_os = "android"), test))]
const SCRIPT: &str = include_str!("../../android/src/main/assets/whytify-dom.js");

#[derive(Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub(crate) enum Update<'a> {
    Theme {
        theme: &'a str,
        system_bars_theme: &'a str,
        accent: &'a str,
        low_power: bool,
    },
    #[cfg(target_os = "android")]
    Blur {
        pixels: u8,
    },
    Palette {
        palette: serde_json::Value,
    },
    ClearPalette,
    Custom {
        css: String,
        flags: Vec<(&'static str, bool)>,
    },
    UserCss {
        css: &'a str,
    },
    Capture {
        id: &'a str,
        pointer: i32,
    },
    MenuOpen {
        id: &'a str,
        placement: serde_json::Value,
    },
    MenuClose {
        id: &'a str,
    },
    EqWatch {
        id: &'a str,
        watch: bool,
    },
    MiniObserve {
        id: &'a str,
        watch: bool,
    },
    SetInputValue {
        id: &'a str,
        value: &'a str,
    },
    TabScroll {
        tab: &'a str,
    },
    #[cfg(feature = "lifecycle-diagnostics")]
    DiagExp {
        mode: u8,
    },
}

pub(crate) fn apply(update: Update<'_>) {
    let payload = serde_json::to_string(&update).expect("DOM update serialization");
    #[cfg(target_os = "android")]
    crate::android::apply_dom(&payload);
    #[cfg(not(target_os = "android"))]
    {
        let script = script(&payload);
        dioxus::prelude::spawn(async move {
            let _ = dioxus::prelude::document::eval(&script).await;
        });
    }
}

#[cfg(any(not(target_os = "android"), test))]
fn script(payload: &str) -> String {
    format!(
        "({SCRIPT})({});",
        serde_json::to_string(payload).expect("JSON string")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malicious_strings_remain_json_data() {
        for value in [
            "');globalThis.pwned=true;//",
            "</script><script>alert(1)</script>",
            "\u{2028}\u{2029}\n\"\\",
            "javascript:alert(1)",
        ] {
            let payload = serde_json::to_string(&Update::UserCss { css: value }).unwrap();
            let output = script(&payload);
            let argument = output
                .strip_prefix(&format!("({SCRIPT})("))
                .unwrap()
                .strip_suffix(");")
                .unwrap();
            let decoded: String = serde_json::from_str(argument).unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&decoded).unwrap()["css"],
                value
            );
        }
    }
}
