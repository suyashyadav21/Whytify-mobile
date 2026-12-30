//! Touch-first mini-player expansion and Now Playing view.

use dioxus::prelude::*;

use super::controls::{SeekRow, Transport};
use super::nav_meta::{
    invalidate_pending_nav, open_artist_at, open_release, supports_catalog_detail,
};
use super::state::{
    is_current_liked, toggle_drawer, toggle_like_current, DrawerTab, DRAWER, FULLSCREEN,
};
use crate::features::mobile::{finish_mini_gesture, MiniGesture};
use crate::i18n::t;
use crate::player::controller as ctl;
use crate::player::state::Status;
use crate::routes::Route;
use crate::ui::{Cover, CoverShape, IconButton, IconButtonSize};

const DARK_TOKENS: &str = "--ow-text:#f2f2f2;--ow-muted:#d0d0d0;--ow-bg:#121212;--ow-surface:#1c1c1e;--ow-surface-2:rgba(255,255,255,.12);--ow-border:rgba(255,255,255,.18);--ow-hover:rgba(255,255,255,.12);--ow-press:rgba(255,255,255,.18);--ow-accent-text:var(--ow-at-d);--ow-glass:rgba(26,24,36,.86);color-scheme:dark";

struct PointerRelease {
    pointer_id: i32,
    x: f64,
    y: f64,
    axis: Option<bool>,
    moved: bool,
}

/// Finish a Now Playing artwork gesture, canceling cleanly if the active track changed mid-drag.
fn finish_artwork_gesture(
    pointer: &mut Option<(i32, f64, f64)>,
    start_track_id: &mut Option<String>,
    current_track_id: &str,
    release: PointerRelease,
) -> Option<MiniGesture> {
    let gesture = finish_mini_gesture(
        pointer,
        release.axis,
        release.moved,
        release.pointer_id,
        release.x,
        release.y,
    )?;
    let started_on = start_track_id.take();
    if started_on.as_deref() != Some(current_track_id) {
        return Some(MiniGesture::Cancel);
    }
    match gesture {
        MiniGesture::Next | MiniGesture::Previous | MiniGesture::Tap => Some(gesture),
        // Vertical drag inside Now Playing must scroll naturally, never expand or skip.
        MiniGesture::Expand | MiniGesture::Cancel => Some(MiniGesture::Cancel),
    }
}

const SYNTHETIC_CLICK_MAX_MS: u128 = 250;

/// Single-consumption bounded suppression for the synthetic `click` a WebView may emit right
/// after a completed/canceled swipe:
/// - Synthetic clicks arriving promptly after `pointerup` are swallowed once.
/// - If a WebView omits the synthetic click, subsequent touch (`onpointerdown`), keyboard
///   (`onkeydown`), or late assistive-tech clicks (`>250 ms`) are never blocked.
fn consume_suppressed_click(slot: &mut Option<std::time::Instant>) -> bool {
    slot.take()
        .is_some_and(|at| at.elapsed().as_millis() <= SYNTHETIC_CLICK_MAX_MS)
}

#[component]
pub fn NowPlaying() -> Element {
    let (mounted, closing) = crate::ui::dialog::use_presence(*FULLSCREEN.read(), 280);
    let nav = navigator();
    let route = use_route::<Route>();
    let origin_route = route.to_string();
    let mut pointer = use_signal(|| None::<(i32, f64, f64)>);
    let mut start_track = use_signal(|| None::<String>);
    let mut offset = use_signal(|| 0.0_f64);
    let mut axis = use_signal(|| None::<bool>);
    let mut moved = use_signal(|| false);
    let mut suppress_synthetic_click = use_signal(|| None::<std::time::Instant>);
    let active_track_id_for_effect = ctl::current_track().map(|t| t.id.to_string());
    let fs_open_for_effect = *FULLSCREEN.read();
    use_effect(use_reactive!(|(
        fs_open_for_effect,
        active_track_id_for_effect,
    )| {
        if !fs_open_for_effect {
            invalidate_pending_nav();
        }
        pointer.set(None);
        start_track.set(None);
        offset.set(0.0);
        axis.set(None);
        moved.set(false);
        suppress_synthetic_click.set(None);
        let _ = active_track_id_for_effect;
    }));
    use_drop(invalidate_pending_nav);
    if !mounted {
        return rsx! {};
    }
    let Some(track) = ctl::current_track() else {
        return rsx! {};
    };
    let artist = track.artists_label();
    let title = track.title.to_string();
    let is_radio = crate::backend::provider::is_radio_id(&track.id);
    let track_id = track.id.clone();
    let liked = is_current_liked();
    let like_label = if is_radio {
        t(if liked {
            "radio.unfavorite"
        } else {
            "radio.favorite"
        })
    } else {
        t(if liked {
            "player.unlike"
        } else {
            "player.like"
        })
    };
    let cover = track.cover.as_ref().map(|cover| cover.url.to_string());
    let preblur_req = cover.clone();
    use_effect(use_reactive!(|preblur_req| {
        #[cfg(target_os = "android")]
        if let Some(url) = preblur_req {
            crate::theme::request_preblur_if_missing(&url);
        }
        #[cfg(not(target_os = "android"))]
        let _ = preblur_req;
    }));
    let hi_res_cover = cover.as_deref().map(crate::backend::high_res_cover_url);
    let status = *ctl::STATUS.read();
    let queue_open = DRAWER.read().is_some_and(|tab| tab == DrawerTab::Queue);
    let drag_offset = offset();
    let drag_opacity = (1.0 - (drag_offset.abs() / 360.0)).clamp(0.6, 1.0);
    let gesture_track_id = track.id.to_string();
    let down_track_id = gesture_track_id.clone();
    let up_track_id = gesture_track_id;
    let tap_track = track.clone();
    let subtitle_track = track.clone();
    let art_origin_route = origin_route.clone();
    let subtitle_origin_route = origin_route;

    rsx! {
        section {
            class: "ow-mobile-now-playing fixed inset-0 z-30 overflow-x-hidden overflow-y-auto text-fg",
            "data-closing": closing.then_some("true"),
            "aria-hidden": closing.then_some("true"),
            style: "{DARK_TOKENS}",
            role: "region",
            "aria-label": t("player.fullscreen"),
            if let Some(url) = cover.clone() {
                if cfg!(target_os = "android") {
                    if let Some(burl) = android_preblurred_cover(&url) {
                        div { class: "pointer-events-none fixed inset-0 overflow-hidden", "aria-hidden": "true",
                            img {
                                src: "{burl}",
                                alt: "",
                                "aria-hidden": "true",
                                class: "ow-np-preblur absolute inset-0 h-full w-full object-cover opacity-80",
                            }
                        }
                    } else {
                        div {
                            "aria-hidden": "true",
                            class: "pointer-events-none fixed inset-0",
                            style: "background:radial-gradient(circle at 50% 28%,color-mix(in srgb,var(--ow-accent) 20%,transparent),transparent 70%)",
                        }
                    }
                } else {
                    img {
                        src: "{url}",
                        alt: "",
                        "aria-hidden": "true",
                        class: "absolute inset-0 h-full w-full object-cover opacity-70 blur-3xl",
                    }
                }
            }
            div { class: "pointer-events-none fixed inset-0 bg-[rgba(8,7,12,var(--ow-sa-d,.36))]" }
            div { class: "relative mx-auto flex min-h-full w-full max-w-[960px] flex-col gap-5 px-4 pb-[max(24px,env(safe-area-inset-bottom))] pt-[max(8px,env(safe-area-inset-top))] sm:px-6",
                header { class: "flex h-12 flex-none items-center justify-between",
                    IconButton {
                        icon: "chevron-down",
                        label: t("player.exit_fullscreen"),
                        size: IconButtonSize::Md,
                        onclick: move |_| *FULLSCREEN.write() = false,
                    }
                    span { class: "text-xs font-semibold uppercase tracking-[.14em] text-muted", {t("player.now_playing")} }
                    IconButton {
                        icon: "list-music",
                        label: t("player.queue"),
                        size: IconButtonSize::Md,
                        pressed: Some(queue_open),
                        onclick: move |_| toggle_drawer(DrawerTab::Queue),
                    }
                }
                div { class: "ow-mobile-now-playing-body flex min-h-0 flex-1 flex-col items-center justify-center gap-4",
                    div { class: "w-[min(76vw,360px)] flex-none sm:w-[min(58vw,400px)]",
                        button {
                            r#type: "button",
                            id: "ow-np-art-gesture",
                            class: "ow-np-art-open block w-full rounded-lg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent",
                            "aria-label": format!("Open release for {title}"),
                            onpointerdown: move |e| {
                                // Ignore secondary pointers during an active gesture (multi-touch safety).
                                if pointer.peek().is_some() {
                                    return;
                                }
                                suppress_synthetic_click.set(None);
                                axis.set(None);
                                moved.set(false);
                                start_track.set(Some(down_track_id.clone()));
                                let p = e.client_coordinates();
                                pointer.set(Some((e.pointer_id(), p.x, p.y)));
                                crate::ui::dom::apply(crate::ui::dom::Update::Capture {
                                    id: "ow-np-art-gesture",
                                    pointer: e.pointer_id(),
                                });
                            },
                            onpointermove: move |e| {
                                if let Some((id, x, y)) = pointer() {
                                    if id == e.pointer_id() {
                                        let p = e.client_coordinates();
                                        let dx = p.x - x;
                                        let dy = p.y - y;
                                        if dx.abs() >= 10.0 || dy.abs() >= 10.0 {
                                            moved.set(true);
                                        }
                                        if axis().is_none() {
                                            if dx.abs() >= 10.0 && dx.abs() > dy.abs() * 1.25 {
                                                axis.set(Some(true));
                                            } else if dy.abs() >= 10.0 && dy.abs() > dx.abs() * 1.25 {
                                                axis.set(Some(false));
                                            }
                                        }
                                        offset.set(if axis() == Some(true) {
                                            dx.clamp(-140.0, 140.0)
                                        } else {
                                            0.0
                                        });
                                    }
                                }
                            },
                            onpointerup: move |e| {
                                let mut cur = pointer();
                                let mut started = start_track();
                                let p = e.client_coordinates();
                                if let Some(gesture) = finish_artwork_gesture(
                                    &mut cur,
                                    &mut started,
                                    &up_track_id,
                                    PointerRelease {
                                        pointer_id: e.pointer_id(),
                                        x: p.x,
                                        y: p.y,
                                        axis: axis(),
                                        moved: moved(),
                                    },
                                ) {
                                    pointer.set(cur);
                                    start_track.set(started);
                                    axis.set(None);
                                    moved.set(false);
                                    offset.set(0.0);
                                    if gesture != MiniGesture::Tap {
                                        suppress_synthetic_click
                                            .set(Some(std::time::Instant::now()));
                                    }
                                    match gesture {
                                        MiniGesture::Next => {
                                            invalidate_pending_nav();
                                            #[cfg(feature = "lifecycle-diagnostics")]
                                            crate::lifecycle_diagnostics::event(
                                                "ui_np_next",
                                                *crate::lifecycle_diagnostics::RENDER_REVISION.peek(),
                                                0,
                                            );
                                            ctl::next();
                                            #[cfg(target_os = "android")]
                                            crate::features::player::reconcile_latest_snapshot();
                                        }
                                        MiniGesture::Previous => {
                                            invalidate_pending_nav();
                                            #[cfg(feature = "lifecycle-diagnostics")]
                                            crate::lifecycle_diagnostics::event(
                                                "ui_np_previous",
                                                *crate::lifecycle_diagnostics::RENDER_REVISION.peek(),
                                                0,
                                            );
                                            ctl::previous();
                                            #[cfg(target_os = "android")]
                                            crate::features::player::reconcile_latest_snapshot();
                                        }
                                        MiniGesture::Tap | MiniGesture::Cancel | MiniGesture::Expand => {}
                                    }
                                }
                            },
                            onpointercancel: move |e| {
                                // Only cancel state for the active pointer ID.
                                if pointer.peek().is_some_and(|(id, _, _)| id == e.pointer_id()) {
                                    pointer.set(None);
                                    start_track.set(None);
                                    axis.set(None);
                                    moved.set(false);
                                    offset.set(0.0);
                                    suppress_synthetic_click.set(Some(std::time::Instant::now()));
                                }
                            },
                            onkeydown: move |e| {
                                // Intentional keyboard activation must never be eaten by a prior swipe.
                                if matches!(e.key(), Key::Enter) || e.key().to_string() == " " {
                                    suppress_synthetic_click.set(None);
                                }
                            },
                            onclick: move |_| {
                                let mut suppressed = *suppress_synthetic_click.peek();
                                let skip = consume_suppressed_click(&mut suppressed);
                                suppress_synthetic_click.set(suppressed);
                                if !skip {
                                    open_release(tap_track.clone(), art_origin_route.clone(), nav);
                                }
                            },
                            div {
                                key: "{track.id}",
                                class: "ow-np-art-drag",
                                "data-dragging": pointer().is_some().to_string(),
                                style: format!(
                                    "--ow-np-art-x:{drag_offset}px;opacity:{drag_opacity:.2}"
                                ),
                                Cover {
                                    src: hi_res_cover,
                                    fallback_src: cover,
                                    alt: "Album artwork for {title}",
                                    shape: CoverShape::Card,
                                    class: "ow-cover-glow shadow-[0_16px_48px_rgba(0,0,0,.4)]",
                                }
                            }
                        }
                    }
                    div { class: "ow-np-meta-controls w-[min(76vw,360px)] sm:w-[min(58vw,400px)]",
                        div { class: "mb-4 flex min-w-0 items-center gap-3",
                            div { class: "min-w-0 flex-1",
                                h1 { class: "ow-display line-clamp-2 text-xl font-extrabold leading-tight sm:text-2xl", "{title}" }
                                div { class: "mt-1 flex min-w-0 items-center gap-2",
                                    if is_radio {
                                        span { class: "flex-none rounded bg-accent/20 px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-[var(--ow-at-d)]",
                                            {t("radio.live")}
                                        }
                                    }
                                    NowPlayingSubtitle {
                                        track_id,
                                        artist,
                                        is_radio,
                                        track: subtitle_track,
                                        origin_route: subtitle_origin_route,
                                    }
                                }
                            }
                        }
                        SeekRow {}
                        div { class: "mt-3 flex min-h-16 items-center justify-center",
                            Transport { big: true, modes: true }
                        }
                        div { class: "mt-2 flex items-center justify-center gap-2",
                            IconButton {
                                icon: "heart",
                                label: like_label,
                                size: IconButtonSize::Sm,
                                pressed: Some(liked),
                                filled: liked,
                                onclick: move |_| toggle_like_current(),
                            }
                            IconButton {
                                icon: "mic-vocal",
                                label: t("player.lyrics"),
                                size: IconButtonSize::Sm,
                                pressed: Some(*DRAWER.read() == Some(DrawerTab::Lyrics)),
                                onclick: move |_| toggle_drawer(DrawerTab::Lyrics),
                            }
                            IconButton {
                                icon: "list-music",
                                label: t("player.queue"),
                                size: IconButtonSize::Sm,
                                pressed: Some(queue_open),
                                onclick: move |_| toggle_drawer(DrawerTab::Queue),
                            }
                            super::effects_popover::FxButton {
                                id: "ow-fx-btn-fs".to_string(),
                                size: IconButtonSize::Sm,
                            }
                        }
                        if status == Status::Loading || status == Status::Buffering {
                            p { class: "mt-2 text-center text-sm text-muted", "Loading audio…" }
                        }
                    }
                }
            }
        }
    }
}

/// Isolated subtitle component (B3): reads `ctl::POSITION` (4 Hz) on live radio streams only so
/// playback ticks never rebuild the full `NowPlaying` overlay, artwork, or backdrop blur.
/// On catalog tracks, each artist name links cleanly to its existing Artist page (P76-05).
#[component]
fn NowPlayingSubtitle(
    track_id: crate::model::Id,
    artist: String,
    is_radio: bool,
    track: crate::model::Track,
    origin_route: String,
) -> Element {
    let nav = navigator();
    if is_radio {
        let _ = *ctl::POSITION.read();
        let subtitle = crate::backend::api::radio_now_playing(&track_id).unwrap_or(artist);
        return rsx! { p { class: "truncate text-sm text-muted sm:text-base", "{subtitle}" } };
    }
    if !supports_catalog_detail(&track) || track.artists.is_empty() {
        return rsx! { p { class: "truncate text-sm text-muted sm:text-base", "{artist}" } };
    }
    let last_idx = track.artists.len().saturating_sub(1);
    rsx! {
        p { class: "truncate py-1 -my-1 text-sm text-muted sm:text-base",
            for (idx, a) in track.artists.iter().enumerate() {
                {
                    let name = a.name.to_string();
                    let click_track = track.clone();
                    let route_copy = origin_route.clone();
                    rsx! {
                        button {
                            key: "{idx}:{a.id}:{name}",
                            r#type: "button",
                            class: "ow-np-artist-btn inline rounded-sm text-left text-muted transition-colors hover:text-fg hover:underline focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent active:opacity-75",
                            "aria-label": format!("Open artist {name}"),
                            onclick: move |_| open_artist_at(click_track.clone(), idx, route_copy.clone(), nav),
                            "{name}"
                        }
                        if idx < last_idx {
                            span { ", " }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "android")]
fn android_preblurred_cover(url: &str) -> Option<String> {
    crate::theme::current_preblur_for(url)
}

#[cfg(not(target_os = "android"))]
fn android_preblurred_cover(_url: &str) -> Option<String> {
    None
}

#[cfg(test)]
mod p76_gesture_tests {
    use super::*;

    fn rel(pointer_id: i32, x: f64, y: f64, axis: Option<bool>, moved: bool) -> PointerRelease {
        PointerRelease {
            pointer_id,
            x,
            y,
            axis,
            moved,
        }
    }

    #[test]
    fn left_and_right_swipes_emit_single_next_or_previous() {
        let mut ptr = Some((1, 200.0, 300.0));
        let mut trk = Some("t1".to_string());
        assert_eq!(
            finish_artwork_gesture(
                &mut ptr,
                &mut trk,
                "t1",
                rel(1, 100.0, 305.0, Some(true), true)
            ),
            Some(MiniGesture::Next)
        );
        assert!(ptr.is_none());
        assert!(trk.is_none());

        let mut ptr = Some((2, 100.0, 300.0));
        let mut trk = Some("t1".to_string());
        assert_eq!(
            finish_artwork_gesture(
                &mut ptr,
                &mut trk,
                "t1",
                rel(2, 200.0, 295.0, Some(true), true)
            ),
            Some(MiniGesture::Previous)
        );
    }

    #[test]
    fn short_vertical_and_mismatched_pointer_or_track_change_never_skip() {
        // Short swipe -> Cancel (moved=true prevents tap).
        let mut ptr = Some((1, 200.0, 300.0));
        let mut trk = Some("t1".to_string());
        assert_eq!(
            finish_artwork_gesture(&mut ptr, &mut trk, "t1", rel(1, 175.0, 300.0, None, true)),
            Some(MiniGesture::Cancel)
        );

        // Vertical swipe up -> Cancel (no expand or track change inside Now Playing).
        let mut ptr = Some((1, 200.0, 300.0));
        let mut trk = Some("t1".to_string());
        assert_eq!(
            finish_artwork_gesture(
                &mut ptr,
                &mut trk,
                "t1",
                rel(1, 200.0, 180.0, Some(false), true)
            ),
            Some(MiniGesture::Cancel)
        );

        // Track changed mid-gesture -> Cancel (prevents skipping the wrong track).
        let mut ptr = Some((1, 200.0, 300.0));
        let mut trk = Some("t1".to_string());
        assert_eq!(
            finish_artwork_gesture(
                &mut ptr,
                &mut trk,
                "t2",
                rel(1, 80.0, 300.0, Some(true), true)
            ),
            Some(MiniGesture::Cancel)
        );

        // Mismatched pointer ID -> ignored completely.
        let mut ptr = Some((1, 200.0, 300.0));
        let mut trk = Some("t1".to_string());
        assert_eq!(
            finish_artwork_gesture(
                &mut ptr,
                &mut trk,
                "t1",
                rel(99, 80.0, 300.0, Some(true), true)
            ),
            None
        );
        assert!(ptr.is_some());

        // Clean tap -> Tap (opens release page).
        let mut ptr = Some((1, 200.0, 300.0));
        let mut trk = Some("t1".to_string());
        assert_eq!(
            finish_artwork_gesture(&mut ptr, &mut trk, "t1", rel(1, 202.0, 301.0, None, false)),
            Some(MiniGesture::Tap)
        );
    }

    #[test]
    fn gesture_specific_click_suppression_consumes_once_and_expires() {
        let mut suppress = None;
        assert!(!consume_suppressed_click(&mut suppress));

        // Prompt synthetic click immediately after swipe is suppressed once.
        suppress = Some(std::time::Instant::now());
        assert!(consume_suppressed_click(&mut suppress));
        assert!(suppress.is_none());
        // Subsequent intentional tap is never blocked.
        assert!(!consume_suppressed_click(&mut suppress));

        // If WebView omits the synthetic click, a late click (>250ms) is not swallowed.
        suppress = Some(
            std::time::Instant::now()
                .checked_sub(std::time::Duration::from_millis(300))
                .unwrap(),
        );
        assert!(!consume_suppressed_click(&mut suppress));
        assert!(suppress.is_none());
    }
}
