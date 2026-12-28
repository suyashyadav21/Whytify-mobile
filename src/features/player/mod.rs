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
mod nav_meta;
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
#[cfg(any(target_os = "android", test))]
static SNAPSHOT_FOREGROUND: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);
#[cfg(any(target_os = "android", test))]
static SNAPSHOT_FG_NOTIFY: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Independently reconcile the latest authoritative actor snapshot on the Dioxus UI thread,
/// without depending on the `watch::Receiver::changed()` future waking up.
#[cfg(target_os = "android")]
pub fn reconcile_latest_snapshot() {
    let snap = crate::player::runtime::android_runtime().snapshot();
    #[cfg(feature = "lifecycle-diagnostics")]
    crate::lifecycle_diagnostics::event("snapshot_reconcile", snap.diagnostic_revision, 0);
    controller::apply_snapshot(&snap);
    #[cfg(feature = "lifecycle-diagnostics")]
    {
        crate::lifecycle_diagnostics::event("signals_applied", snap.diagnostic_revision, 0);
        *crate::lifecycle_diagnostics::RENDER_REVISION.write() = snap.diagnostic_revision;
    }
}

#[cfg(any(target_os = "android", test))]
pub fn set_snapshot_foreground(foreground: bool) {
    let prev = SNAPSHOT_FOREGROUND.swap(foreground, std::sync::atomic::Ordering::AcqRel);
    if foreground && !prev {
        SNAPSHOT_FG_NOTIFY.notify_waiters();
    }
}

#[cfg(test)]
pub(crate) fn is_snapshot_foreground() -> bool {
    SNAPSHOT_FOREGROUND.load(std::sync::atomic::Ordering::Acquire)
}

#[cfg(test)]
pub(crate) fn snapshot_fg_notified() -> tokio::sync::futures::Notified<'static> {
    SNAPSHOT_FG_NOTIFY.notified()
}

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
            crate::android::media3_set_stop_on_task_removed(
                crate::store::settings().get().stop_on_task_removed,
            );
            crate::player::effects::push_current();
        });
        #[cfg(feature = "lifecycle-diagnostics")]
        use_hook(|| crate::lifecycle_diagnostics::event("consumer_hook_create", 0, 0));
        use_future(|| async {
            #[cfg(feature = "lifecycle-diagnostics")]
            let _diagnostic_guard = crate::lifecycle_diagnostics::TaskGuard::new();
            #[cfg(feature = "lifecycle-diagnostics")]
            let mut diagnostic_last: u64;
            let mut rx = crate::player::runtime::android_runtime().subscribe_snapshots();
            {
                let snap = rx.borrow_and_update().clone();
                #[cfg(feature = "lifecycle-diagnostics")]
                {
                    diagnostic_last = snap.diagnostic_revision;
                    crate::lifecycle_diagnostics::event("snapshot_consume", diagnostic_last, 0);
                }
                controller::apply_snapshot(&snap);
                #[cfg(feature = "lifecycle-diagnostics")]
                {
                    crate::lifecycle_diagnostics::event(
                        "signals_applied",
                        snap.diagnostic_revision,
                        0,
                    );
                    *crate::lifecycle_diagnostics::RENDER_REVISION.write() =
                        snap.diagnostic_revision;
                }
            }
            loop {
                let foreground = SNAPSHOT_FOREGROUND.load(std::sync::atomic::Ordering::Acquire);
                let should_apply = if !foreground {
                    let fg_wake = SNAPSHOT_FG_NOTIFY.notified();
                    tokio::pin!(fg_wake);
                    // Register waiter BEFORE checking SNAPSHOT_FOREGROUND so a concurrent
                    // false -> true transition cannot drop notify_waiters() between check and poll.
                    fg_wake.as_mut().enable();
                    if SNAPSHOT_FOREGROUND.load(std::sync::atomic::Ordering::Acquire) {
                        true
                    } else {
                        tokio::select! {
                            changed = rx.changed() => {
                                match changed {
                                    Ok(()) => true,
                                    Err(_) => {
                                        #[cfg(feature = "lifecycle-diagnostics")]
                                        crate::lifecycle_diagnostics::event("snapshot_consumer_rearmed", 0, 0);
                                        rx = crate::player::runtime::android_runtime().subscribe_snapshots();
                                        true
                                    }
                                }
                            }
                            _ = &mut fg_wake => {
                                // Returning to foreground reconciles latest state even if no
                                // new snapshot arrived while hidden.
                                true
                            }
                        }
                    }
                } else {
                    match tokio::time::timeout(std::time::Duration::from_millis(1000), rx.changed())
                        .await
                    {
                        Ok(Ok(())) => true,
                        Ok(Err(_)) => {
                            #[cfg(feature = "lifecycle-diagnostics")]
                            crate::lifecycle_diagnostics::event("snapshot_consumer_rearmed", 0, 0);
                            rx = crate::player::runtime::android_runtime().subscribe_snapshots();
                            true
                        }
                        Err(_) => {
                            // Guard against lost EventLoopProxy wakeups while foregrounded.
                            if rx.has_changed().unwrap_or(false) {
                                #[cfg(feature = "lifecycle-diagnostics")]
                                crate::lifecycle_diagnostics::event(
                                    "snapshot_reconcile",
                                    rx.borrow().diagnostic_revision,
                                    0,
                                );
                                true
                            } else {
                                let latest = crate::player::runtime::android_runtime().snapshot();
                                #[cfg(feature = "lifecycle-diagnostics")]
                                if latest.diagnostic_revision != diagnostic_last {
                                    crate::lifecycle_diagnostics::event(
                                        "snapshot_reconcile",
                                        latest.diagnostic_revision,
                                        0,
                                    );
                                    diagnostic_last = latest.diagnostic_revision;
                                    controller::apply_snapshot(&latest);
                                    crate::lifecycle_diagnostics::event(
                                        "signals_applied",
                                        diagnostic_last,
                                        0,
                                    );
                                    *crate::lifecycle_diagnostics::RENDER_REVISION.write() =
                                        diagnostic_last;
                                }
                                #[cfg(not(feature = "lifecycle-diagnostics"))]
                                controller::apply_snapshot(&latest);
                                false
                            }
                        }
                    }
                };
                if !should_apply {
                    continue;
                }
                let snap = rx.borrow_and_update().clone();
                #[cfg(feature = "lifecycle-diagnostics")]
                let diagnostic_changed = snap.diagnostic_revision != diagnostic_last;
                #[cfg(feature = "lifecycle-diagnostics")]
                if diagnostic_changed {
                    diagnostic_last = snap.diagnostic_revision;
                    crate::lifecycle_diagnostics::event("snapshot_consume", diagnostic_last, 0);
                }
                controller::apply_snapshot(&snap);
                #[cfg(feature = "lifecycle-diagnostics")]
                if diagnostic_changed {
                    crate::lifecycle_diagnostics::event("signals_applied", diagnostic_last, 0);
                    *crate::lifecycle_diagnostics::RENDER_REVISION.write() = diagnostic_last;
                }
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
    #[cfg(feature = "lifecycle-diagnostics")]
    let diagnostic_marker = {
        let revision = *crate::lifecycle_diagnostics::RENDER_REVISION.read();
        Some(
            rsx! { span { id: "ow-diagnostic-revision", hidden: true, "data-revision": "{revision}" } },
        )
    };
    #[cfg(not(feature = "lifecycle-diagnostics"))]
    let diagnostic_marker: Option<Element> = None;
    rsx! {
        {diagnostic_marker}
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
