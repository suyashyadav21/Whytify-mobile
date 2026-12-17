//! Theme, accent and low-power state. Settings screens write the global signals;
//! `use_theme_sync` (called once in `App`) mirrors them onto `<html>` attributes.

use dioxus::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Theme {
    /// Follow the OS (prefers-color-scheme).
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    /// Value of `data-theme`, or `None` to follow the system.
    pub fn attr(self) -> Option<&'static str> {
        match self {
            Theme::System => None,
            Theme::Light => Some("light"),
            Theme::Dark => Some("dark"),
        }
    }

    #[cfg(debug_assertions)]
    pub fn parse(s: &str) -> Self {
        match s {
            "light" => Theme::Light,
            "dark" => Theme::Dark,
            _ => Theme::System,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Accent {
    #[default]
    Indigo,
    Teal,
    Blue,
    Violet,
    Rose,
    Orange,
    Green,
}

impl Accent {
    pub const ALL: [Accent; 7] = [
        Accent::Indigo,
        Accent::Teal,
        Accent::Blue,
        Accent::Violet,
        Accent::Rose,
        Accent::Orange,
        Accent::Green,
    ];

    pub fn attr(self) -> &'static str {
        match self {
            Accent::Indigo => "indigo",
            Accent::Teal => "teal",
            Accent::Blue => "blue",
            Accent::Violet => "violet",
            Accent::Rose => "rose",
            Accent::Orange => "orange",
            Accent::Green => "green",
        }
    }

    pub fn parse(s: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|a| a.attr() == s)
            .unwrap_or_default()
    }
}

pub static THEME: GlobalSignal<Theme> = Signal::global(Theme::default);
pub static ACCENT: GlobalSignal<Accent> = Signal::global(Accent::default);
/// "Düşük güç modu": removes decorative motion (`html[data-low-power]`).
pub static LOW_POWER: GlobalSignal<bool> = Signal::global(|| false);

/// Call once near the root: keeps the document appearance in sync.
pub fn use_theme_sync() {
    use_effect(move || {
        let theme = THEME();
        #[cfg(target_os = "android")]
        let fullscreen = crate::features::player::state::FULLSCREEN();
        #[cfg(not(target_os = "android"))]
        let fullscreen = false;
        let system_bars_theme = system_bars_theme(theme, fullscreen);
        super::dom::apply(super::dom::Update::Theme {
            theme: theme.attr().unwrap_or("system"),
            system_bars_theme,
            accent: ACCENT().attr(),
            low_power: LOW_POWER(),
        });
    });
}

/// Duration (ms) to keep an exiting overlay mounted so its exit animation can play.
pub fn exit_ms(base: u64) -> u64 {
    if *LOW_POWER.peek() {
        0
    } else {
        base
    }
}

fn system_bars_theme(theme: Theme, fullscreen: bool) -> &'static str {
    if fullscreen {
        "dark"
    } else {
        theme.attr().unwrap_or("system")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_round_trips() {
        for a in Accent::ALL {
            assert_eq!(Accent::parse(a.attr()), a);
        }
        assert_eq!(Theme::parse("dark"), Theme::Dark);
        assert_eq!(Theme::parse("x"), Theme::System);
    }

    #[test]
    fn fullscreen_player_keeps_system_bars_dark_and_restores_the_app_theme() {
        assert_eq!(system_bars_theme(Theme::Light, true), "dark");
        assert_eq!(system_bars_theme(Theme::System, true), "dark");
        assert_eq!(system_bars_theme(Theme::Light, false), "light");
        assert_eq!(system_bars_theme(Theme::Dark, false), "dark");
        assert_eq!(system_bars_theme(Theme::System, false), "system");
    }
}
