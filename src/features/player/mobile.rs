//! Touch-first mini-player expansion and Now Playing view.

use dioxus::prelude::*;

use super::controls::{SeekRow, Transport};
use super::state::{
    is_current_liked, toggle_drawer, toggle_like_current, DrawerTab, DRAWER, FULLSCREEN,
};
use crate::i18n::t;
use crate::player::controller as ctl;
use crate::player::state::Status;
use crate::ui::{Banner, BannerKind, Cover, CoverShape, IconButton, IconButtonSize};

const DARK_TOKENS: &str = "--ow-text:#f2f2f2;--ow-muted:#d0d0d0;--ow-bg:#121212;--ow-surface:#1c1c1e;--ow-surface-2:rgba(255,255,255,.12);--ow-border:rgba(255,255,255,.18);--ow-hover:rgba(255,255,255,.12);--ow-press:rgba(255,255,255,.18);--ow-accent-text:var(--ow-at-d);--ow-glass:rgba(26,24,36,.86);color-scheme:dark";

#[component]
pub fn NowPlaying() -> Element {
    let (mounted, closing) = crate::ui::dialog::use_presence(*FULLSCREEN.read(), 280);
    if !mounted {
        return rsx! {};
    }
    let Some(track) = ctl::current_track() else {
        return rsx! {};
    };
    let artist = track.artists_label();
    let title = track.title.to_string();
    let is_radio = crate::backend::provider::is_radio_id(&track.id);
    let icy_title = if is_radio {
        let _ = *ctl::POSITION.read();
        crate::backend::api::radio_now_playing(&track.id)
    } else {
        None
    };
    let subtitle = icy_title.unwrap_or(artist);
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
    let hi_res_cover = cover.as_deref().map(crate::backend::high_res_cover_url);
    let status = *ctl::STATUS.read();
    #[cfg(target_os = "android")]
    let error = crate::player::engine::LAST_MEDIA_ERROR.read().clone();
    #[cfg(not(target_os = "android"))]
    let error: Option<String> = None;
    let queue_open = DRAWER.read().is_some_and(|tab| tab == DrawerTab::Queue);

    rsx! {
        section {
            class: "ow-mobile-now-playing fixed inset-0 z-30 overflow-y-auto text-fg",
            "data-closing": closing.then_some("true"),
            "aria-hidden": closing.then_some("true"),
            style: "{DARK_TOKENS}",
            role: "region",
            "aria-label": t("player.fullscreen"),
            if let Some(url) = cover.clone() {
                img {
                    src: "{url}",
                    alt: "",
                    "aria-hidden": "true",
                    class: "absolute inset-0 h-full w-full object-cover opacity-70 blur-3xl",
                }
            }
            div { class: "absolute inset-0 bg-[rgba(8,7,12,.72)]" }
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
                div { class: "ow-mobile-now-playing-body flex min-h-0 flex-1 flex-col items-center justify-center gap-6",
                    div { class: "w-[min(76vw,360px)] flex-none sm:w-[min(58vw,400px)]",
                        Cover {
                            key: "{track.id}",
                            src: hi_res_cover,
                            fallback_src: cover,
                            alt: "Album artwork for {title}",
                            shape: CoverShape::Card,
                            class: "ow-cover-glow shadow-[0_16px_48px_rgba(0,0,0,.4)]",
                        }
                    }
                    div { class: "w-[min(76vw,360px)] sm:w-[min(58vw,400px)]",
                        div { class: "mb-5 flex min-w-0 items-center gap-3",
                            div { class: "min-w-0 flex-1",
                                h1 { class: "ow-display line-clamp-2 text-xl font-extrabold sm:text-2xl", "{title}" }
                                div { class: "mt-1 flex min-w-0 items-center gap-2",
                                    if is_radio {
                                        span { class: "flex-none rounded bg-accent/20 px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-[var(--ow-at-d)]",
                                            {t("radio.live")}
                                        }
                                    }
                                    p { class: "truncate text-sm text-muted sm:text-base", "{subtitle}" }
                                }
                            }
                        }
                        SeekRow {}
                        div { class: "mt-4 flex min-h-16 items-center justify-center",
                            Transport { big: true, modes: true }
                        }
                        div { class: "mt-1 flex items-center justify-center gap-2",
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
                        if let Some(err) = error {
                            div { class: "mt-3", Banner { kind: BannerKind::Error, "{err}" } }
                        }
                    }
                }
            }
        }
    }
}
