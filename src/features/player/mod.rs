//! The player feature: bar, queue/lyrics drawer, fullscreen player and keyboard wiring.
//! `PlayerRoot` is mounted once by the shell (inside `PlayerBarSlot`).

mod bar;
mod controls;
mod drawer;
mod effects_eq;
mod effects_parts;
pub mod effects_popover;
mod fullscreen;
mod lyric_logic;
mod lyrics;
mod lyrics_state;
mod lyrics_tools;
mod mini;
mod mobile;
mod queue_list;
mod save_dialog;
mod shortcuts_popover;
mod sleep_popover;
pub mod state;

pub use drawer::DockedPanel;
pub use state::docked_panel_open;

#[cfg(not(target_os = "android"))]
use dioxus::desktop::use_window;
use dioxus::prelude::*;

use crate::features::shell::shortcuts::use_shortcuts;
use crate::player::{controller, engine, media_keys, session};

/// Starts the audio bridge, restores the last session, connects media keys and renders every
/// player surface.
#[component]
pub fn PlayerRoot() -> Element {
    #[cfg(not(target_os = "android"))]
    let window = use_window();
    #[cfg(not(target_os = "android"))]
    let w_mini = window.clone();
    #[cfg(not(target_os = "android"))]
    {
        use_hook(session::restore);
        use_future(|| async {
            engine::run_events(controller::handle_event).await;
        });
    }
    #[cfg(target_os = "android")]
    {
        use_hook(|| {
            let _ = crate::player::runtime::android_runtime();
            crate::android::media3_connect();
            crate::player::effects::push_current();
        });
        use_future(|| async {
            let mut rx = crate::player::runtime::android_runtime().subscribe_snapshots();
            {
                let snap = rx.borrow_and_update().clone();
                controller::apply_snapshot(&snap);
            }
            while rx.changed().await.is_ok() {
                let snap = rx.borrow_and_update().clone();
                controller::apply_snapshot(&snap);
            }
        });
        use_future(|| async {
            let effects_rx = crate::player::runtime::android_runtime().effects_rx();
            loop {
                let next = {
                    let mut guard = effects_rx.lock().await;
                    guard.recv().await
                };
                let Some(effect) = next else {
                    break;
                };
                #[cfg(all(target_os = "android", debug_assertions))]
                if let crate::player::state::UiEffect::LocalLibraryBatch {
                    request_id,
                    complete,
                    ..
                } = &effect
                {
                    eprintln!(
                        "R4Scan ui_effect_receive request={request_id} complete={complete} thread={:?}",
                        std::thread::current().id()
                    );
                }
                controller::apply_ui_effect(effect).await;
            }
        });
    }
    use_future(move || {
        // Media keys need the native window handle on Windows; elsewhere `run` simply returns.
        #[cfg(windows)]
        let hwnd = {
            use dioxus::desktop::tao::platform::windows::WindowExtWindows;
            window.hwnd()
        };
        #[cfg(not(windows))]
        let hwnd = 0isize;
        async move { media_keys::run(hwnd).await }
    });
    use_shortcuts(move |action| match action {
        crate::features::shell::shortcuts::Action::Mini => {
            #[cfg(not(target_os = "android"))]
            crate::features::shell::window::toggle_mini(&w_mini);
        }
        other => state::handle_shortcut(other),
    });
    use_future(|| async {
        let mut ev = document::eval(
            "var q=window.matchMedia('(min-width: 1280px)');dioxus.send(q.matches);q.addEventListener('change',function(e){dioxus.send(e.matches)});",
        );
        while let Ok(wide) = ev.recv::<bool>().await {
            if *state::WIDE.peek() != wide {
                *state::WIDE.write() = wide;
            }
        }
    });
    #[cfg(debug_assertions)]
    debug_autoplay();
    rsx! {
        if !cfg!(target_os = "android") {
            bar::PlayerBar {}
        }
        drawer::Drawer {}
        effects_popover::FxPopover {}
        fullscreen::FullscreenPlayer {}
        mini::MiniPlayer {}
    }
}

/// Debug builds only: `WHYTIFY_PLAY="daft punk one more time"` searches and plays the first
/// hit; `WHYTIFY_PLAY_ALL=1` queues every hit, `WHYTIFY_PLAY_BAD=1` puts an unplayable song first. Makes UI tests independent of the search page.
#[cfg(debug_assertions)]
fn debug_autoplay() {
    use_future(|| async {
        let Ok(term) = std::env::var("WHYTIFY_PLAY") else {
            return;
        };
        let found =
            crate::backend::api::search(crate::backend::api::SearchKind::Track, &term).await;
        match found {
            Ok(r) if !r.tracks.is_empty() => {
                let all = std::env::var("WHYTIFY_PLAY_ALL").is_ok();
                let mut tracks = if all {
                    r.tracks
                } else {
                    r.tracks[..1].to_vec()
                };
                if std::env::var("WHYTIFY_PLAY_BAD").is_ok() {
                    // An unplayable song first, to exercise retry -> toast -> skip.
                    let bad = crate::model::Track {
                        id: "aaaaaaaaaaa".into(),
                        title: "Broken".into(),
                        ..Default::default()
                    };
                    tracks.insert(0, bad);
                }
                controller::play_now(&tracks, 0);
            }
            other => eprintln!("WHYTIFY_PLAY: nothing to play: {other:?}"),
        }
    });
}
