//! Modal tag editor for local audio files (MP3, M4A, FLAC only).

use dioxus::prelude::*;

use super::state::update_library;
use crate::backend::api;
use crate::backend::tag_editor::{CoverEdit, TagEditInput, TagEditorError, MAX_COVER_BYTES};
use crate::i18n::{t, t_args};
use crate::model::Track;
use crate::player::controller;
use crate::store;
use crate::ui::{toast_success, Button, ButtonVariant, Dialog, DialogSize, Spinner, TextInput};

static TAG_EDITOR_TRACK: GlobalSignal<Option<Track>> = Signal::global(|| None);

/// Open the tag editor modal for a local track.
pub fn open_tag_editor(track: Track) {
    *TAG_EDITOR_TRACK.write() = Some(track);
}

fn format_err(err: &TagEditorError) -> String {
    match err {
        TagEditorError::UnsupportedFormat(ext) => {
            t_args("tag_editor.err.unsupported", &[("ext", ext)])
        }
        TagEditorError::InvalidYear => t("tag_editor.err.year"),
        TagEditorError::InvalidTrackNumber => t("tag_editor.err.track_number"),
        TagEditorError::CoverTooLarge => t("tag_editor.err.cover_size"),
        TagEditorError::UnsupportedCoverFormat => t("tag_editor.err.cover_format"),
        TagEditorError::InvalidCoverImage => t("tag_editor.err.cover_invalid"),
        TagEditorError::InsufficientSpace { path, needed_mb } => t_args(
            "tag_editor.err.space",
            &[("path", path), ("mb", &needed_mb.to_string())],
        ),
        TagEditorError::FileLocked(_) => t("tag_editor.err.locked"),
        TagEditorError::VerifyFailed(_) | TagEditorError::Io(_) => err.to_string(),
    }
}

#[component]
pub fn TagEditorDialog() -> Element {
    let target = TAG_EDITOR_TRACK();
    let mut loaded_id = use_signal(String::new);
    let mut loading = use_signal(|| false);
    let mut saving = use_signal(|| false);
    let mut writable = use_signal(|| true);
    let mut format_label = use_signal(String::new);
    let mut title = use_signal(String::new);
    let mut artist = use_signal(String::new);
    let mut album = use_signal(String::new);
    let mut year = use_signal(String::new);
    let mut track_number = use_signal(String::new);
    let mut has_cover = use_signal(|| false);
    let mut cover_edit = use_signal(|| CoverEdit::Keep);
    let mut downscale = use_signal(|| true);
    let mut error_msg: Signal<Option<String>> = use_signal(|| None);
    let mut locked_error = use_signal(|| false);

    let current_target_id = target
        .as_ref()
        .map(|t| t.id.to_string())
        .unwrap_or_default();
    if !current_target_id.is_empty() && *loaded_id.peek() != current_target_id {
        let tid = current_target_id.clone();
        loaded_id.set(tid.clone());
        loading.set(true);
        error_msg.set(None);
        locked_error.set(false);
        cover_edit.set(CoverEdit::Keep);
        spawn(async move {
            match api::read_local_tags(&tid).await {
                Ok(tags) => {
                    writable.set(tags.writable);
                    format_label.set(tags.format_label);
                    title.set(tags.title);
                    artist.set(tags.artist);
                    album.set(tags.album);
                    year.set(tags.year);
                    track_number.set(tags.track_number);
                    has_cover.set(tags.has_cover);
                }
                Err(e) => {
                    writable.set(false);
                    error_msg.set(Some(format_err(&e)));
                }
            }
            loading.set(false);
        });
    } else if current_target_id.is_empty() && !loaded_id.peek().is_empty() {
        loaded_id.set(String::new());
    }

    let is_playing = target
        .as_ref()
        .is_some_and(|tr| controller::current_track().is_some_and(|c| c.id == tr.id));

    let pick_cover = move |_| {
        #[cfg(not(target_os = "android"))]
        spawn(async move {
            let Some(file) = rfd::AsyncFileDialog::new()
                .add_filter("Images", &["jpg", "jpeg", "png"])
                .pick_file()
                .await
            else {
                return;
            };
            let bytes = match tokio::fs::read(file.path()).await {
                Ok(b) => b,
                Err(e) => {
                    error_msg.set(Some(e.to_string()));
                    return;
                }
            };
            if bytes.len() > MAX_COVER_BYTES {
                error_msg.set(Some(t("tag_editor.err.cover_size")));
                return;
            }
            error_msg.set(None);
            has_cover.set(true);
            cover_edit.set(CoverEdit::Set {
                bytes,
                downscale: downscale(),
            });
        });
        #[cfg(target_os = "android")]
        let _ = (error_msg, has_cover, cover_edit, downscale);
    };

    let mut trigger_save = move |stop_first: bool| {
        let Some(tr) = TAG_EDITOR_TRACK() else {
            return;
        };
        let tid = tr.id.to_string();
        let make_backup = store::settings().get().tag_editor_backup;
        let cover_val = match cover_edit() {
            CoverEdit::Set { bytes, .. } => CoverEdit::Set {
                bytes,
                downscale: downscale(),
            },
            other => other,
        };
        let input = TagEditInput {
            title: title(),
            artist: artist(),
            album: album(),
            year: year(),
            track_number: track_number(),
            cover: cover_val,
        };
        saving.set(true);
        error_msg.set(None);
        locked_error.set(false);
        if stop_first {
            controller::stop_playback();
        }
        spawn(async move {
            if stop_first {
                tokio::time::sleep(std::time::Duration::from_millis(120)).await;
            }
            match api::save_local_tags(&tid, input, make_backup).await {
                Ok(updated) => {
                    update_library(|l| l.refresh_local_tracks(std::slice::from_ref(&updated)));
                    *TAG_EDITOR_TRACK.write() = None;
                    toast_success(t("tag_editor.saved_toast"));
                }
                Err(e) => {
                    locked_error.set(matches!(e, TagEditorError::FileLocked(_)));
                    error_msg.set(Some(format_err(&e)));
                }
            }
            saving.set(false);
        });
    };

    let cover_status = match cover_edit() {
        CoverEdit::Keep if has_cover() => t("tag_editor.cover.present"),
        CoverEdit::Keep => t("tag_editor.cover.none"),
        CoverEdit::Remove => t("tag_editor.cover.removed"),
        CoverEdit::Set { .. } => t("tag_editor.cover.pending"),
    };

    rsx! {
        Dialog {
            open: target.is_some(),
            on_close: move |_| {
                if !saving() {
                    *TAG_EDITOR_TRACK.write() = None;
                }
            },
            size: DialogSize::Md,
            title: t("tag_editor.title"),
            description: Some(t("tag_editor.subtitle")),
            footer: rsx! {
                Button {
                    variant: ButtonVariant::Ghost,
                    disabled: saving(),
                    onclick: move |_| *TAG_EDITOR_TRACK.write() = None,
                    {t("common.cancel")}
                }
                if locked_error() {
                    Button {
                        variant: ButtonVariant::Primary,
                        disabled: saving() || loading() || !writable(),
                        onclick: move |_| trigger_save(false),
                        {t("tag_editor.retry")}
                    }
                } else if is_playing {
                    Button {
                        variant: ButtonVariant::Primary,
                        disabled: saving() || loading() || !writable(),
                        onclick: move |_| trigger_save(true),
                        {t("tag_editor.stop_and_save")}
                    }
                } else {
                    Button {
                        variant: ButtonVariant::Primary,
                        disabled: saving() || loading() || !writable(),
                        onclick: move |_| trigger_save(false),
                        {t("tag_editor.save")}
                    }
                }
            },
            if loading() {
                div { class: "flex items-center gap-2 py-6 text-sm text-muted",
                    Spinner {}
                    span { {t("tag_editor.loading")} }
                }
            } else {
                div { class: "flex flex-col gap-3",
                    if !writable() {
                        div { class: "rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-300",
                            {t_args("tag_editor.err.unsupported", &[("ext", &format_label())])}
                        }
                    }
                    if writable() && format_label().eq_ignore_ascii_case("m4a") {
                        div { class: "rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-300",
                            {t("tag_editor.m4a_experimental")}
                        }
                    }
                    if is_playing && writable() {
                        div { class: "rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-300",
                            {t("tag_editor.playing_warning")}
                        }
                    }
                    if let Some(err) = error_msg() {
                        div { class: "rounded-lg border border-red-500/40 bg-red-500/10 px-3 py-2 text-xs text-red-300",
                            "{err}"
                        }
                    }

                    label { class: "flex flex-col gap-1 text-xs font-medium text-muted",
                        {t("tag_editor.field.title")}
                        TextInput {
                            value: title(),
                            disabled: !writable() || saving(),
                            oninput: move |v| title.set(v),
                        }
                    }
                    label { class: "flex flex-col gap-1 text-xs font-medium text-muted",
                        {t("tag_editor.field.artist")}
                        TextInput {
                            value: artist(),
                            disabled: !writable() || saving(),
                            oninput: move |v| artist.set(v),
                        }
                    }
                    label { class: "flex flex-col gap-1 text-xs font-medium text-muted",
                        {t("tag_editor.field.album")}
                        TextInput {
                            value: album(),
                            disabled: !writable() || saving(),
                            oninput: move |v| album.set(v),
                        }
                    }
                    div { class: "grid grid-cols-2 gap-3",
                        label { class: "flex flex-col gap-1 text-xs font-medium text-muted",
                            {t("tag_editor.field.year")}
                            TextInput {
                                value: year(),
                                disabled: !writable() || saving(),
                                oninput: move |v| year.set(v),
                            }
                        }
                        label { class: "flex flex-col gap-1 text-xs font-medium text-muted",
                            {t("tag_editor.field.track_number")}
                            TextInput {
                                value: track_number(),
                                disabled: !writable() || saving(),
                                oninput: move |v| track_number.set(v),
                            }
                        }
                    }

                    div { class: "mt-1 flex flex-col gap-2 rounded-lg border border-line bg-surface-2 px-3 py-2.5",
                        div { class: "flex flex-wrap items-center justify-between gap-2",
                            div { class: "text-xs text-muted",
                                span { class: "font-medium text-fg", {t("tag_editor.field.cover")} }
                                span { class: "ml-2", "{cover_status}" }
                            }
                            div { class: "flex items-center gap-2",
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    disabled: !writable() || saving(),
                                    onclick: pick_cover,
                                    {t("tag_editor.cover.choose")}
                                }
                                if has_cover() {
                                    Button {
                                        variant: ButtonVariant::Ghost,
                                        disabled: !writable() || saving(),
                                        onclick: move |_| {
                                            has_cover.set(false);
                                            cover_edit.set(CoverEdit::Remove);
                                        },
                                        {t("tag_editor.cover.remove")}
                                    }
                                }
                            }
                        }
                        label { class: "flex cursor-pointer items-center gap-2 text-xs text-muted",
                            input {
                                r#type: "checkbox",
                                checked: downscale(),
                                disabled: !writable() || saving(),
                                onchange: move |e| downscale.set(e.checked()),
                            }
                            span { {t("tag_editor.cover.downscale")} }
                        }
                    }
                }
            }
        }
    }
}
