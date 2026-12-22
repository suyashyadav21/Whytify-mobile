#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(target_os = "android")]
mod android;
mod app;
mod backend;
mod features;
mod i18n;
#[cfg(feature = "lifecycle-diagnostics")]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
mod lifecycle_diagnostics;
mod model;
mod player;
mod routes;
mod startup;
mod store;
mod theme;
mod ui;
mod util;

#[cfg(not(target_os = "android"))]
use dioxus::desktop::tao::dpi::LogicalSize;
#[cfg(not(target_os = "android"))]
use dioxus::desktop::{Config, WindowBuilder};

#[cfg(not(target_os = "android"))]
pub(crate) const MIN_SIZE: (f64, f64) = (960.0, 640.0);
#[cfg(not(target_os = "android"))]
const START_SIZE: (f64, f64) = (1200.0, 800.0);

/// Debug builds only: `WHYTIFY_SIZE=960x640` for reproducible screenshots.
#[cfg(not(target_os = "android"))]
fn start_size() -> (f64, f64) {
    #[cfg(debug_assertions)]
    if let Ok(v) = std::env::var("WHYTIFY_SIZE") {
        if let Some((w, h)) = v.split_once('x') {
            if let (Ok(w), Ok(h)) = (w.parse(), h.parse()) {
                return (w, h);
            }
        }
    }
    START_SIZE
}

/// Debug builds only: Dioxus restores the last window position from `window-state.json` in the
/// temp folder. A window closed while minimized is saved at (-32000, -32000), so the next start
/// opens off screen (taskbar entry, nothing visible). Such a file is dropped before launch.
#[cfg(debug_assertions)]
fn drop_offscreen_window_state() {
    const OFFSCREEN: i64 = -10_000;
    let path = std::env::temp_dir().join("window-state.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let Ok(state) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    let coord = |k: &str| state[k].as_i64().unwrap_or(0);
    if coord("x") <= OFFSCREEN || coord("y") <= OFFSCREEN {
        // Best effort: if it cannot be removed the window is only misplaced, as before.
        let _ = std::fs::remove_file(&path);
    }
}

/// The app icon for the window and the taskbar (the exe icon only covers Explorer, and only in
/// builds that embed it).
#[cfg(not(target_os = "android"))]
fn window_icon() -> Option<dioxus::desktop::tao::window::Icon> {
    const PNG: &[u8] = include_bytes!("../assets/branding/whytify-icon-512.png");
    let img =
        image::load_from_memory(PNG)
            .ok()?
            .resize(256, 256, image::imageops::FilterType::Lanczos3);
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    dioxus::desktop::tao::window::Icon::from_rgba(rgba.into_raw(), w, h).ok()
}

#[cfg(not(target_os = "android"))]
fn window_config() -> Config {
    #[cfg(debug_assertions)]
    drop_offscreen_window_state();
    let (width, height) = start_size();
    let window = WindowBuilder::new()
        .with_title("Whytify")
        .with_decorations(false)
        // Transparent so the page can round the window corners itself (Windows 10 has no
        // rounded corners for frameless windows); see `html { clip-path }` in the stylesheet.
        .with_transparent(true)
        .with_inner_size(LogicalSize::new(width, height))
        .with_min_inner_size(LogicalSize::new(MIN_SIZE.0, MIN_SIZE.1));
    // The "undecorated shadow" makes Windows 10 draw a square 1px frame around the window, which
    // shows outside the rounded corners. Without it tao still handles resizing on every edge.
    #[cfg(windows)]
    let window = {
        use dioxus::desktop::tao::platform::windows::WindowBuilderExtWindows;
        window.with_undecorated_shadow(false)
    };
    let window = window.with_window_icon(window_icon());
    let config = Config::new()
        .with_window(window)
        .with_menu(None)
        .with_background_color((0, 0, 0, 0))
        .with_custom_head(app::head_html())
        .with_windows_browser_args(app::browser_args())
        // macOS hands clicked `whytify://` links to the app as an event, not as arguments.
        .with_custom_event_handler(|event, _| {
            if let dioxus::desktop::tao::event::Event::Opened { urls } = event {
                features::share::hand_over(
                    &backend::data_dir(),
                    urls.iter().map(|u| u.to_string()),
                );
            }
        });
    with_debug_cdp(config)
}

/// Debug builds only: `WHYTIFY_CDP=9333` opens the WebView2 DevTools port so
/// a local DevTools client can drive real input and capture screenshots.
#[cfg(not(target_os = "android"))]
fn with_debug_cdp(config: Config) -> Config {
    #[cfg(debug_assertions)]
    if let Ok(port) = std::env::var("WHYTIFY_CDP") {
        let args = format!("{} --remote-debugging-port={port}", app::browser_args());
        return config.with_windows_browser_args(args);
    }
    config
}

#[cfg(not(target_os = "android"))]
fn main() {
    let dir = backend::data_dir();
    startup::install_panic_hook(dir.clone());
    if !startup::webview2_installed() {
        startup::report_missing_webview2();
        std::process::exit(1);
    }
    // Mark the folder as ours before anything else is created in it (the wipe checks this).
    store::datadir::ensure_marker(&dir, std::env::var_os("WHYTIFY_DATA_DIR").is_none());
    // A clicked share link (`whytify://s/<id>`) is picked up by the window, this one or the running one.
    features::share::hand_over(&dir, std::env::args().skip(1));
    // Two instances must never write the same files. Held until the process exits.
    let _instance = match startup::try_lock(&dir) {
        startup::Instance::First(guard) => guard,
        startup::Instance::Running => {
            startup::focus_running_window();
            return;
        }
    };
    // Runtime, media proxy and catalog client must exist before any screen calls the API.
    if let Err(e) = backend::init() {
        startup::report_init_failure(&dir, &e);
        std::process::exit(2);
    }
    dioxus::LaunchBuilder::desktop()
        .with_cfg(window_config())
        .launch(app::App);
    // Never reached: the window loop ends the process. Saving happens on close (see `WindowControls`).
}

#[cfg(target_os = "android")]
fn main() {
    let dir = backend::data_dir();
    startup::install_panic_hook(dir.clone());
    store::datadir::ensure_marker(&dir, true);
    if let Err(e) = backend::init() {
        startup::report_init_failure(&dir, &e);
    }
    let _ = player::runtime::android_runtime();
    let config = dioxus::mobile::Config::new().with_custom_head(app::head_html());
    dioxus::LaunchBuilder::mobile()
        .with_cfg(config)
        .launch(app::App);
}

#[cfg(test)]
mod native_host_regression {
    use dioxus::dioxus_core::{
        AttributeValue, Mutation, Mutations, Template, TemplateAttribute, TemplateNode,
    };
    use dioxus::prelude::*;
    use std::{cell::Cell, rc::Rc};

    thread_local! {
        static CLICKS: Rc<Cell<usize>> = Rc::new(Cell::new(0));
        static INITIALIZATIONS: Cell<usize> = const { Cell::new(0) };
    }

    fn stateful_view() -> Element {
        let count = use_hook(|| {
            INITIALIZATIONS.with(|n| n.set(n.get() + 1));
            CLICKS.with(Clone::clone)
        });
        Ok(VNode::new(
            None,
            Template {
                roots: &[TemplateNode::Element {
                    tag: "button",
                    namespace: None,
                    attrs: &[TemplateAttribute::Dynamic { id: 0 }],
                    children: &[],
                }],
                node_paths: &[],
                attr_paths: &[&[0]],
            },
            Box::new([]),
            Box::new([Box::new([Attribute::new(
                "onclick",
                AttributeValue::listener(move |_: Event<()>| count.set(count.get() + 1)),
                None,
                false,
            )])]),
        ))
    }

    #[test]
    fn repeated_native_host_remount_keeps_callbacks_state_and_scope_count() {
        CLICKS.with(|n| n.set(0));
        INITIALIZATIONS.with(|n| n.set(0));
        let mut dom = VirtualDom::new(stateful_view);
        dom.rebuild_in_place();
        let scopes = (0..1024)
            .filter(|id| dom.get_scope(ScopeId(*id)).is_some())
            .count();
        for expected in 1..=20 {
            let mut edits = Mutations::default();
            dom.remount_in_empty_renderer(&mut edits);
            let element = edits
                .edits
                .iter()
                .find_map(|edit| match edit {
                    Mutation::NewEventListener { name, id } if name == "click" => Some(*id),
                    _ => None,
                })
                .expect("remounted button listener");
            dom.runtime()
                .handle_event("click", Event::new(Rc::new(()), true).into_any(), element);
            CLICKS.with(|n| assert_eq!(n.get(), expected, "one callback per event"));
            INITIALIZATIONS.with(|n| assert_eq!(n.get(), 1, "component hooks retained"));
            assert_eq!(
                (0..1024)
                    .filter(|id| dom.get_scope(ScopeId(*id)).is_some())
                    .count(),
                scopes
            );
        }
    }
}
