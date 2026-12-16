//! Minimal Android PoC screen reusing existing Whytify components, theme tokens, backend
//! persistence/palette/search, and native Media3 playback via JNI.

use dioxus::prelude::*;

use crate::backend::api::{self, SearchKind};
use crate::backend::error::Coded;
use crate::features::player::PlayerRoot;
use crate::features::tracks::TrackList;
use crate::model::{ArtistRef, Cover, Id, Track};
use crate::player::controller::{self as ctl, DURATION, NOW_PLAYING, POSITION, STATUS};
use crate::player::engine::LAST_MEDIA_ERROR;
use crate::player::queue::{Queue, Repeat};
use crate::store::{self, SettingsChange};
use crate::ui::{
    Accent, Banner, BannerKind, Button, ButtonSize, ButtonVariant, CoverShape, Emblem,
    GradientPlayButton, MediaCard, PlaySize, Slider, Theme, ACCENT, THEME,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum RenderMode {
    DesktopBlur,
    MobileBlur,
    LowPower,
}

fn apply_render_mode(mode: RenderMode) {
    match mode {
        RenderMode::DesktopBlur => {
            crate::features::settings::boot::commit(SettingsChange::LowPower(false));
            crate::ui::dom::apply(crate::ui::dom::Update::Blur { pixels: 56 });
        }
        RenderMode::MobileBlur => {
            crate::features::settings::boot::commit(SettingsChange::LowPower(false));
            crate::ui::dom::apply(crate::ui::dom::Update::Blur { pixels: 18 });
        }
        RenderMode::LowPower => {
            crate::features::settings::boot::commit(SettingsChange::LowPower(true));
        }
    }
}

fn fixture_track_n(id: &str, title: &str, duration_ms: u64) -> Track {
    Track {
        id: Id::from(id),
        title: title.into(),
        artists: vec![ArtistRef {
            id: Id::from(""),
            name: "Local Fixture (44.1 kHz PCM)".into(),
        }],
        album: Some(crate::model::AlbumRef {
            id: Id::from(""),
            title: "Whytify R2.2 Fixtures".into(),
        }),
        duration_ms,
        cover: Some(Cover {
            url: "https://i.ytimg.com/vi/jfKfPfyJRdk/hqdefault.jpg".into(),
            width: 480,
            height: 360,
        }),
        explicit: false,
        license: Some("CC0 / Self-Generated".into()),
        ia_source: None,
    }
}

fn fixture_track() -> Track {
    fixture_track_n(
        "android-raw-poc_fixture",
        "Whytify PoC Chime (Bundled WAV)",
        12_000,
    )
}

fn fixture_queue_tracks() -> Vec<Track> {
    vec![
        fixture_track_n(
            "android-raw-poc_fixture_short",
            "Fixture 1: Short (3s)",
            3_000,
        ),
        fixture_track_n(
            "android-raw-poc_fixture_two",
            "Fixture 2: Mid (20s)",
            20_000,
        ),
        fixture_track_n(
            "android-raw-poc_fixture_three",
            "Fixture 3: Long (20s)",
            20_000,
        ),
    ]
}

fn demo_tracks() -> Vec<Track> {
    (1..=40)
        .map(|i| Track {
            id: Id::from(if i == 1 {
                "android-raw-poc_fixture".to_string()
            } else {
                format!("android-raw-poc_fixture")
            }),
            title: format!("Benchmark Track #{i:02} — Glass Scroll Test").into(),
            artists: vec![ArtistRef {
                id: Id::from(""),
                name: format!("Whytify Artist {}", (i % 7) + 1).into(),
            }],
            album: None,
            duration_ms: 4_000 + (i as u64 * 1_000),
            cover: None,
            explicit: false,
            license: None,
            ia_source: None,
        })
        .collect()
}

fn fmt_time(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

#[component]
pub fn AndroidPoc() -> Element {
    let mut render_mode = use_signal(|| RenderMode::LowPower);
    use_hook(|| apply_render_mode(RenderMode::LowPower));
    let mut validation_log =
        use_signal(|| vec!["Tap 'Run Backend Checks' to validate.".to_string()]);
    let mut running_checks = use_signal(|| false);
    let mut art_flip = use_signal(|| false);
    let tracks = use_hook(demo_tracks);

    let run_checks = move |_| {
        if *running_checks.peek() {
            return;
        }
        running_checks.set(true);
        validation_log.set(vec!["Running shared Rust backend checks...".to_string()]);
        spawn(async move {
            let mut out = Vec::new();

            // 1. Settings R/W in app-private dir
            let prev_theme = store::settings().get().theme;
            let res_set = store::settings().update(|s| s.apply(SettingsChange::Theme(prev_theme)));
            out.push(format!(
                "1. Settings R/W ({}): {}",
                api::data_dir().display(),
                if res_set.is_ok() { "PASS" } else { "FAIL" }
            ));

            // 2. Library persistence
            let lib_count = store::library().get().playlists.len();
            let res_lib = store::library().update(|lib| lib.clone());
            out.push(format!(
                "2. Library store (playlists={lib_count}): {}",
                if res_lib.is_ok() { "PASS" } else { "FAIL" }
            ));

            // 3. Queue state machine (immutable)
            let q = Queue::default()
                .play_now(&[fixture_track(), fixture_track()], 0, 42)
                .cycle_repeat()
                .set_shuffle(true, 99);
            let ok_q = q.len() == 2 && q.repeat() == Repeat::All && q.shuffle();
            out.push(format!(
                "3. Queue state machine: {}",
                if ok_q { "PASS" } else { "FAIL" }
            ));

            // 4. Artwork palette extraction
            const ICON_PNG: &[u8] = include_bytes!("../../assets/branding/whytify-icon-512.png");
            let pal_res = crate::backend::palette::from_image_bytes(ICON_PNG);
            out.push(match pal_res {
                Ok(p) => format!(
                    "4. Palette extraction: PASS (accent=#{:02X}{:02X}{:02X})",
                    p.accent[0], p.accent[1], p.accent[2]
                ),
                Err(e) => format!("4. Palette extraction: FAIL ({e})"),
            });

            // 5. Authorized HTTPS provider request (YouTube Music / InnerTube)
            let net_res = api::search(SearchKind::Track, "lofi").await;
            out.push(match net_res {
                Ok(r) => format!("5. HTTPS provider search: PASS ({} tracks)", r.tracks.len()),
                Err(e) => format!("5. HTTPS provider search: FAIL ({})", e.user_message()),
            });

            validation_log.set(out);
            running_checks.set(false);
        });
    };

    let status = *STATUS.read();
    let playing = status.is_active();
    let pos = *POSITION.read();
    let dur = *DURATION.read();
    let np = NOW_PLAYING.read().clone();
    let current_title = ctl::current_track()
        .map(|t| t.title.to_string())
        .unwrap_or_else(|| "Nothing loaded (no auto-play on launch)".to_string());
    let media_err = LAST_MEDIA_ERROR.read().clone();

    rsx! {
        PlayerRoot {}
        div {
            id: "ow-main",
            class: "relative z-10 h-screen w-full overflow-y-auto px-4 py-6 text-fg",
            style: "height: 100dvh; overflow-y: auto; -webkit-overflow-scrolling: touch; padding-top: max(24px, env(safe-area-inset-top)); padding-bottom: max(32px, env(safe-area-inset-bottom));",
            div { class: "mx-auto flex max-w-[720px] flex-col gap-5",
                // Header
                div { class: "ow-panel flex items-center justify-between rounded-xl border border-line p-4",
                    div { class: "flex items-center gap-3",
                        Emblem { height: 28, class: "text-accent-text" }
                        div {
                            h1 { class: "font-display text-xl font-bold tracking-tight", "Whytify PoC" }
                            p { class: "text-xs text-muted", "Dioxus 0.7 Mobile + Media3 ({status:?})" }
                        }
                    }
                    span { class: "rounded-full bg-accent-tint px-3 py-1 text-xs font-semibold text-accent-text",
                        if playing { "Playing" } else { "{status:?}" }
                    }
                }

                if let Some(err) = media_err {
                    Banner { kind: BannerKind::Error, "{err}" }
                }

                // Native Media3 Playback + SAF Controls
                div { class: "ow-panel flex flex-col gap-3 rounded-xl border border-line p-4",
                    div { class: "flex items-center justify-between gap-3",
                        div { class: "min-w-0 flex-1",
                            p { class: "truncate text-sm font-semibold", "{current_title}" }
                            p { class: "text-xs text-muted tabular-nums",
                                "{fmt_time(pos)} / {fmt_time(dur)} (active={np.playing})"
                            }
                        }
                        GradientPlayButton {
                            playing,
                            label: if playing { "Pause" } else { "Play" },
                            size: PlaySize::Md,
                            disabled: np.track_id.is_none(),
                            onclick: move |_| ctl::toggle_pause(),
                        }
                    }
                    Slider {
                        value: pos,
                        max: dur.max(1.0),
                        disabled: np.track_id.is_none() || dur <= 0.0,
                        label: "Seek",
                        value_text: fmt_time(pos),
                        on_commit: move |v| ctl::seek_to(v),
                    }
                    div { class: "flex flex-wrap gap-2",
                        Button {
                            variant: ButtonVariant::Primary,
                            size: ButtonSize::Md,
                            icon: "play",
                            onclick: move |_| {
                                *LAST_MEDIA_ERROR.write() = None;
                                #[cfg(target_os = "android")]
                                crate::player::runtime::android_runtime().send(
                                    crate::player::runtime::PlaybackCommand::ClearLastMediaError,
                                );
                                ctl::play_now(&[fixture_track()], 0);
                            },
                            "Play Bundled WAV"
                        }
                        Button {
                            variant: ButtonVariant::Secondary,
                            size: ButtonSize::Md,
                            icon: "folder-open",
                            onclick: move |_| crate::android::pick_saf_audio(),
                            "Pick SAF Audio"
                        }
                        Button {
                            variant: ButtonVariant::Secondary,
                            size: ButtonSize::Md,
                            onclick: move |_| {
                                *LAST_MEDIA_ERROR.write() = None;
                                #[cfg(target_os = "android")]
                                crate::player::runtime::android_runtime().send(
                                    crate::player::runtime::PlaybackCommand::ClearLastMediaError,
                                );
                                ctl::play_now(&fixture_queue_tracks(), 0);
                            },
                            "Play 3-Track Queue"
                        }
                    }
                    {
                        let q = ctl::QUEUE.read();
                        let q_len = q.len();
                        let q_idx = q.current_index().map_or("-".to_string(), |i| i.to_string());
                        let q_repeat = match q.repeat() {
                            Repeat::Off => "Off",
                            Repeat::All => "All",
                            Repeat::One => "One",
                        };
                        let q_shuffle = if q.shuffle() { "On" } else { "Off" };
                        let next_uid = q.current_index().and_then(|i| q.entries().get(i + 1)).map(|e| e.uid);
                        let move_uid = q.current_index().and_then(|i| q.entries().get(i + 2)).map(|e| e.uid);
                        let titles = q.entries().iter().map(|e| e.track.title.as_ref()).collect::<Vec<_>>().join(" | ");
                        drop(q);
                        rsx! {
                            div { class: "flex flex-wrap gap-2",
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    size: ButtonSize::Sm,
                                    disabled: q_len == 0,
                                    onclick: move |_| ctl::previous(),
                                    "Prev"
                                }
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    size: ButtonSize::Sm,
                                    disabled: q_len == 0,
                                    onclick: move |_| ctl::next(),
                                    "Next"
                                }
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    size: ButtonSize::Sm,
                                    disabled: q_len == 0,
                                    onclick: move |_| ctl::stop_playback(),
                                    "Stop"
                                }
                                Button {
                                    variant: if q_shuffle == "On" { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                                    size: ButtonSize::Sm,
                                    onclick: move |_| ctl::toggle_shuffle(),
                                    "Shuffle: {q_shuffle}"
                                }
                                Button {
                                    variant: if q_repeat != "Off" { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                                    size: ButtonSize::Sm,
                                    onclick: move |_| ctl::cycle_repeat(),
                                    "Repeat: {q_repeat}"
                                }
                            }
                            div { class: "flex flex-wrap gap-2",
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    size: ButtonSize::Sm,
                                    onclick: move |_| ctl::add_next(&[fixture_track_n("android-raw-poc_fixture_two", "Inserted Next (20s)", 20_000)]),
                                    "Queue Next"
                                }
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    size: ButtonSize::Sm,
                                    onclick: move |_| ctl::add_last(&[fixture_track_n("android-raw-poc_fixture_three", "Appended Last (20s)", 20_000)]),
                                    "Append Track"
                                }
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    size: ButtonSize::Sm,
                                    disabled: next_uid.is_none(),
                                    onclick: move |_| {
                                        if let Some(uid) = next_uid {
                                            ctl::remove_uid(uid);
                                        }
                                    },
                                    "Remove Next"
                                }
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    size: ButtonSize::Sm,
                                    disabled: move_uid.is_none(),
                                    onclick: move |_| {
                                        if let Some(uid) = move_uid {
                                            ctl::move_uid_by(uid, -1);
                                        }
                                    },
                                    "Move +2 Up"
                                }
                            }
                            p { class: "text-xs text-muted font-mono",
                                "Queue: len={q_len} idx={q_idx} shuffle={q_shuffle} repeat={q_repeat} | {titles}"
                            }
                        }
                    }
                }

                // Rendering Benchmark Modes + Theme/Accent Controls
                div { class: "ow-panel flex flex-col gap-3 rounded-xl border border-line p-4",
                    p { class: "text-sm font-semibold", "Rendering Mode Benchmark" }
                    div { class: "flex flex-wrap gap-2",
                        Button {
                            variant: if render_mode() == RenderMode::DesktopBlur { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                            size: ButtonSize::Sm,
                            onclick: move |_| { render_mode.set(RenderMode::DesktopBlur); apply_render_mode(RenderMode::DesktopBlur); },
                            "A: Desktop Blur (56px)"
                        }
                        Button {
                            variant: if render_mode() == RenderMode::MobileBlur { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                            size: ButtonSize::Sm,
                            onclick: move |_| { render_mode.set(RenderMode::MobileBlur); apply_render_mode(RenderMode::MobileBlur); },
                            "B: Mobile Blur (18px)"
                        }
                        Button {
                            variant: if render_mode() == RenderMode::LowPower { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                            size: ButtonSize::Sm,
                            onclick: move |_| { render_mode.set(RenderMode::LowPower); apply_render_mode(RenderMode::LowPower); },
                            "C: Low-Power Flat"
                        }
                    }
                    div { class: "flex flex-wrap items-center gap-2",
                        Button {
                            variant: if *THEME.read() == Theme::Dark { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                            size: ButtonSize::Sm,
                            onclick: move |_| {
                                crate::features::settings::boot::commit(SettingsChange::Theme(crate::store::ThemePref::Dark));
                            },
                            "Dark"
                        }
                        Button {
                            variant: if *THEME.read() == Theme::Light { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                            size: ButtonSize::Sm,
                            onclick: move |_| {
                                crate::features::settings::boot::commit(SettingsChange::Theme(crate::store::ThemePref::Light));
                            },
                            "Light"
                        }
                        Button {
                            variant: ButtonVariant::Secondary,
                            size: ButtonSize::Sm,
                            onclick: move |_| {
                                let next = !art_flip();
                                art_flip.set(next);
                                const ICON_PNG: &[u8] = include_bytes!("../../assets/branding/whytify-icon-512.png");
                                if let Ok(p) = crate::backend::palette::from_image_bytes(ICON_PNG) {
                                    let url = if next {
                                        "https://i.ytimg.com/vi/5qap5aO4i9A/hqdefault.jpg"
                                    } else {
                                        "https://i.ytimg.com/vi/jfKfPfyJRdk/hqdefault.jpg"
                                    };
                                    crate::theme::apply(&p, url);
                                }
                            },
                            "Switch Backdrop"
                        }
                    }
                    div { class: "flex flex-wrap gap-2",
                        for accent in [Accent::Indigo, Accent::Teal, Accent::Blue, Accent::Violet, Accent::Rose, Accent::Orange, Accent::Green] {
                            Button {
                                variant: if *ACCENT.read() == accent { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                                size: ButtonSize::Sm,
                                onclick: move |_| {
                                    crate::features::settings::boot::commit(SettingsChange::Accent(accent.attr().into()));
                                    crate::theme::clear();
                                },
                                "{accent:?}"
                            }
                        }
                    }
                }

                // Shared Backend Validation
                div { class: "ow-panel flex flex-col gap-2 rounded-xl border border-line p-4",
                    div { class: "flex items-center justify-between",
                        p { class: "text-sm font-semibold", "Shared Rust Backend Validation" }
                        Button {
                            variant: ButtonVariant::Secondary,
                            size: ButtonSize::Sm,
                            loading: running_checks(),
                            onclick: run_checks,
                            "Run Backend Checks"
                        }
                    }
                    for line in validation_log() {
                        p { class: "break-all text-xs text-muted font-mono", "{line}" }
                    }
                }

                // Artwork Cards Strip (Scroll Benchmark)
                div { class: "flex flex-col gap-2",
                    h2 { class: "font-display text-lg font-bold", "Artwork Cards" }
                    div { class: "flex gap-3 overflow-x-auto pb-2",
                        for i in 1..=6 {
                            MediaCard {
                                key: "{i}",
                                title: format!("Mix #{i}"),
                                subtitle: Some("Ambient Glass Card".to_string()),
                                shape: CoverShape::Card,
                                play_label: format!("Play Mix #{i}"),
                                on_play: move |_| ctl::play_now(&[fixture_track()], 0),
                            }
                        }
                    }
                }

                // Scrollable Track List (40 items)
                div { class: "ow-panel rounded-xl border border-line p-3",
                    h2 { class: "mb-2 font-display text-lg font-bold", "Scrollable Track List (40)" }
                    TrackList { tracks }
                }
            }
        }
    }
}
