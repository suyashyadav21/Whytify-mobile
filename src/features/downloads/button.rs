//! "Tümünü indir" for a list: a pill while idle, a progress ring with "done/total" while its
//! tracks download (click opens the download queue in Library), a quiet "downloaded" pill when done.

use dioxus::prelude::*;

use super::{enqueue, list_progress, list_progress_detail};
use crate::i18n::{t, t_args};
use crate::model::Track;
use crate::routes::Route;
use crate::ui::Icon;

const RING_R: f64 = 20.0;

/// Stroke offset that leaves `done / total` of the ring drawn.
pub fn ring_offset(done: usize, total: usize) -> f64 {
    let circumference = 2.0 * std::f64::consts::PI * RING_R;
    let share = if total == 0 {
        0.0
    } else {
        done as f64 / total as f64
    };
    circumference * (1.0 - share.clamp(0.0, 1.0))
}

/// Quiet non-interactive status indicator shown under the song count on mobile Liked Songs
/// once all tracks in the list are downloaded (`RC5-UI01`).
#[component]
pub fn DownloadedStatus() -> Element {
    let label = t("downloads.all_done");
    rsx! {
        span {
            class: "ow-compact-dl-status inline-flex min-w-0 items-center gap-1 text-xs font-medium leading-tight text-muted",
            role: "status",
            "aria-label": "{label}",
            Icon { name: "download-done", size: 13 }
            span { class: "truncate", "{label}" }
        }
    }
}

/// Compact download state control rendered directly beneath the song count inside `PlayBar`
/// on Android Liked Songs (`P8.2-UI01`), keeping Row 2 strictly `Default order` / `Select`
/// across every download state (none, partial, queued, active, failed/retry, all downloaded).
#[component]
pub fn LikedDownloadMeta(tracks: Vec<Track>) -> Element {
    let nav = use_navigator();
    let progress = list_progress_detail(&tracks);
    if progress.total == 0 {
        return rsx! {};
    }
    if progress.busy() {
        let label = t_args(
            "downloads.ring",
            &[
                ("done", &progress.done.to_string()),
                ("total", &progress.total.to_string()),
            ],
        );
        let text = format!("{}/{}", progress.done, progress.total);
        let title = if progress.paused {
            t("downloads.queue.paused")
        } else {
            t("downloads.queue.title")
        };
        let r = 5.5_f64;
        let circ = 2.0 * std::f64::consts::PI * r;
        let share = (progress.done as f64 / progress.total as f64).clamp(0.0, 1.0);
        let offset = circ * (1.0 - share);
        return rsx! {
            button {
                r#type: "button",
                class: "ow-mobile-dl-meta-btn inline-flex min-w-0 items-center gap-1 text-xs font-semibold leading-tight text-fg tabular-nums transition-opacity duration-(--ow-dur-hover) active:opacity-70",
                "aria-label": "{label}",
                title: "{title}",
                onclick: move |_| {
                    nav.push(Route::Library { tab: "downloads".into() });
                },
                if progress.active && !progress.paused {
                    svg {
                        class: "h-3.5 w-3.5 flex-none -rotate-90",
                        view_box: "0 0 14 14",
                        "aria-hidden": "true",
                        circle { cx: "7", cy: "7", r: "{r}", fill: "none", stroke: "var(--ow-border-strong)", stroke_width: "2" }
                        circle {
                            cx: "7",
                            cy: "7",
                            r: "{r}",
                            fill: "none",
                            stroke: "var(--ow-accent)",
                            stroke_width: "2",
                            stroke_linecap: "round",
                            stroke_dasharray: "{circ}",
                            stroke_dashoffset: "{offset}",
                        }
                    }
                } else {
                    Icon { name: if progress.paused { "pause" } else { "clock" }, size: 13 }
                }
                span { class: "truncate", "{text}" }
            }
        };
    }
    if progress.all_downloaded() {
        return rsx! { DownloadedStatus {} };
    }
    if progress.failed > 0 {
        let retry_label = t("downloads.queue.retry");
        let full_label = format!("{retry_label}: {}", t("downloads.queue.failed"));
        return rsx! {
            button {
                r#type: "button",
                class: "ow-mobile-dl-meta-btn ow-mobile-dl-meta-retry inline-flex min-w-0 items-center gap-1 text-xs font-semibold leading-tight text-danger transition-opacity duration-(--ow-dur-hover) active:opacity-70",
                "aria-label": "{full_label}",
                onclick: move |_| enqueue(&tracks),
                Icon { name: "rotate-ccw", size: 13 }
                span { class: "truncate", "{retry_label}" }
            }
        };
    }
    let full_label = t("downloads.download_all");
    let visible_label = t("downloads.download_short");
    rsx! {
        button {
            r#type: "button",
            class: "ow-mobile-dl-meta-btn inline-flex min-w-0 items-center gap-1 text-xs font-semibold leading-tight text-fg transition-opacity duration-(--ow-dur-hover) active:opacity-70",
            "aria-label": "{full_label}",
            onclick: move |_| enqueue(&tracks),
            Icon { name: "download", size: 13 }
            span { class: "truncate", "{visible_label}" }
        }
    }
}

#[component]
pub fn DownloadAllButton(tracks: Vec<Track>, #[props(default)] compact: bool) -> Element {
    let nav = use_navigator();
    let (done, total, busy) = list_progress(&tracks);
    let pill = if compact {
        "ow-compact-dl-btn inline-flex min-h-10 items-center gap-1.5 rounded-md px-3 text-sm font-semibold text-fg ring-1 ring-line-strong transition-[background-color] duration-(--ow-dur-hover) hover:bg-hover active:bg-press disabled:pointer-events-none disabled:opacity-50"
    } else {
        "inline-flex h-10 items-center gap-2 rounded-md px-4 text-sm font-semibold text-fg ring-1 ring-line-strong transition-[background-color] duration-(--ow-dur-hover) hover:bg-hover active:bg-press disabled:pointer-events-none disabled:opacity-50"
    };
    let full_label = t("downloads.download_all");
    let visible_label = if compact {
        t("downloads.download_short")
    } else {
        full_label.clone()
    };
    if busy {
        let circumference = 2.0 * std::f64::consts::PI * RING_R;
        let offset = ring_offset(done, total);
        let label = t_args(
            "downloads.ring",
            &[("done", &done.to_string()), ("total", &total.to_string())],
        );
        return rsx! {
            button {
                r#type: "button",
                class: "group relative inline-flex h-12 w-12 flex-none items-center justify-center rounded-full text-fg",
                "aria-label": "{label}",
                title: t("downloads.queue.title"),
                onclick: move |_| {
                    nav.push(Route::Library { tab: "downloads".into() });
                },
                svg {
                    class: "absolute inset-0 -rotate-90",
                    view_box: "0 0 48 48",
                    "aria-hidden": "true",
                    circle { cx: "24", cy: "24", r: "{RING_R}", fill: "none", stroke: "var(--ow-border-strong)", stroke_width: "3" }
                    circle {
                        cx: "24",
                        cy: "24",
                        r: "{RING_R}",
                        fill: "none",
                        stroke: "var(--ow-accent)",
                        stroke_width: "3",
                        stroke_linecap: "round",
                        stroke_dasharray: "{circumference}",
                        stroke_dashoffset: "{offset}",
                        style: "transition: stroke-dashoffset var(--ow-dur-panel) var(--ow-ease)",
                    }
                }
                span { class: "relative text-[9px] font-bold leading-none tabular-nums", "{done}/{total}" }
            }
        };
    }
    if total > 0 && done == total {
        let label = t("downloads.all_done");
        if compact {
            return rsx! {
                span {
                    class: "ow-compact-dl-status inline-flex min-w-0 items-center gap-1 rounded-md px-2 py-1 text-xs font-medium text-muted",
                    role: "status",
                    "aria-label": "{label}",
                    Icon { name: "download-done", size: 14 }
                    span { class: "truncate", "{label}" }
                }
            };
        }
        return rsx! {
            span { class: "{pill} text-muted", role: "status",
                Icon { name: "download-done", size: 16 }
                "{label}"
            }
        };
    }
    rsx! {
        button {
            r#type: "button",
            class: "{pill}",
            "aria-label": "{full_label}",
            disabled: total == 0,
            onclick: move |_| enqueue(&tracks),
            Icon { name: "download", size: 16 }
            "{visible_label}"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_fills_with_progress() {
        let full = 2.0 * std::f64::consts::PI * RING_R;
        assert!((ring_offset(0, 100) - full).abs() < 1e-9);
        assert!((ring_offset(50, 100) - full / 2.0).abs() < 1e-9);
        assert!(ring_offset(100, 100).abs() < 1e-9);
        assert!(
            (ring_offset(3, 0) - full).abs() < 1e-9,
            "nothing to download draws no arc"
        );
    }
}
