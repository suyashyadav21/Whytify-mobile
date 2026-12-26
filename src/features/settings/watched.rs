//! Watched local music folders card (Settings › Storage): add/remove folders, scan/cancel with
//! live progress, offline badges, missing-track cleanup, and 10s-delayed startup scan helper.

use std::path::PathBuf;
use std::time::Duration;

use dioxus::prelude::*;

use super::rows::{Card, Row};
use crate::backend::api;
use crate::backend::watched::{normalize_path_key, ScanPlan};
use crate::features::tracks::state::update_library;
use crate::i18n::{t, t_args, t_count};
use crate::model::Track;
use crate::store::{self, Library, SettingsChange};
use crate::ui::{toast_success, Button, ButtonVariant, Dialog, DialogSize, Spinner, Switch};

/// Apply a finished watched-folder scan plan to a `Library` snapshot.
pub(crate) fn apply_scan_plan(lib: &Library, plan: &ScanPlan) -> Library {
    let mut next = lib.clone();
    for r in &plan.relinked {
        next = next.relink_local_track(&r.old_id, &r.track);
    }
    if !plan.new_files.is_empty() {
        let added: Vec<Track> = plan.new_files.iter().map(|(_, t)| t.clone()).collect();
        next = next.add_local_files(&added);
    }
    if !plan.updated_tracks.is_empty() {
        next = next.refresh_local_tracks(&plan.updated_tracks);
    }
    next = next.set_missing_local(plan.missing_ids.clone());
    next
}

/// Start a watched-folder scan in the background and apply its results on the Dioxus UI thread.
pub(crate) fn run_watched_scan_ui(quiet: bool) {
    let folders: Vec<PathBuf> = store::settings()
        .get()
        .watched_folders
        .iter()
        .map(PathBuf::from)
        .collect();
    if folders.is_empty() {
        return;
    }
    let lib = (*store::library().get()).clone();
    let (tx, rx) = tokio::sync::oneshot::channel::<ScanPlan>();
    if !api::start_watched_scan(folders, lib, move |plan| {
        let _ = tx.send(plan);
    }) {
        return;
    }
    spawn(async move {
        if let Ok(plan) = rx.await {
            update_library(|l| apply_scan_plan(l, &plan));
            if !quiet && !plan.cancelled {
                toast_success(t_args(
                    "watched.scan_done_toast",
                    &[
                        (
                            "new",
                            &(plan.new_files.len() + plan.relinked.len()).to_string(),
                        ),
                        ("missing", &plan.missing_ids.len().to_string()),
                    ],
                ));
            }
        }
    });
}

fn format_scan_time(ms: u64) -> String {
    let secs = (ms / 1000) as i64;
    let days = secs.div_euclid(86_400) + 719_468;
    let sod = secs.rem_euclid(86_400);
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    let hh = sod / 3600;
    let mm = (sod % 3600) / 60;
    format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02} UTC")
}

#[component]
pub fn WatchedFoldersCard() -> Element {
    let mut status = use_signal(api::watched_scan_status);
    let mut confirm_remove_missing = use_signal(|| false);
    let mut also_remove_playlists = use_signal(|| false);
    let mut confirm_remove_folder: Signal<Option<String>> = use_signal(|| None);
    let mut folder_rev = use_signal(|| 0u64);

    use_effect(move || {
        // U01: Desktop watched-folder scanning does not exist on Android; avoid idle 250ms polling.
        if cfg!(target_os = "android") {
            return;
        }
        spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(250)).await;
                let st = api::watched_scan_status();
                if *status.peek() != st {
                    status.set(st);
                }
            }
        });
    });

    let _rev = folder_rev();
    let folders = store::settings().get().watched_folders.clone();
    let lib_snap = store::library().get();
    let missing_count = lib_snap.missing_local.len();
    let (local_missing_count, playlist_missing_count) = lib_snap.missing_counts();
    let st = status();

    let add_folder = move |_| {
        #[cfg(not(target_os = "android"))]
        spawn(async move {
            let Some(picked) = rfd::AsyncFileDialog::new().pick_folder().await else {
                return;
            };
            let new_path = picked.path().to_string_lossy().into_owned();
            let new_key = normalize_path_key(picked.path());
            let mut list = store::settings().get().watched_folders.clone();
            if list
                .iter()
                .any(|existing| normalize_path_key(std::path::Path::new(existing)) == new_key)
            {
                return;
            }
            list.push(new_path);
            let _ = store::settings().update(|s| s.apply(SettingsChange::WatchedFolders(list)));
            run_watched_scan_ui(false);
        });
    };

    let last_scan_label = match st.last_scan_ms {
        Some(ms) => t_args("watched.last_scan", &[("time", &format_scan_time(ms))]),
        None => t("watched.never_scanned"),
    };

    if cfg!(target_os = "android") && missing_count == 0 {
        return rsx! {};
    }

    rsx! {
        Card {
            if !cfg!(target_os = "android") {
            Row {
                label: t("watched.title"),
                help: Some(t("watched.hint")),
                div { class: "flex flex-wrap items-center gap-2",
                    Button {
                        variant: ButtonVariant::Secondary,
                        icon: "plus",
                        onclick: add_folder,
                        {t("watched.add_folder")}
                    }
                    if st.running {
                        Button {
                            variant: ButtonVariant::Ghost,
                            icon: "x",
                            onclick: move |_| api::cancel_watched_scan(),
                            {t("watched.cancel")}
                        }
                    } else {
                        Button {
                            variant: ButtonVariant::Primary,
                            icon: "refresh-cw",
                            disabled: folders.is_empty(),
                            onclick: move |_| run_watched_scan_ui(false),
                            {t("watched.scan_now")}
                        }
                    }
                }
            }

            if st.running {
                div { class: "flex items-center gap-2.5 border-t border-line px-4 py-3 text-xs text-muted",
                    Spinner {}
                    span { class: "truncate",
                        {t_args(
                            "watched.scanning",
                            &[
                                ("files", &st.scanned_files.to_string()),
                                ("done", &st.done_folders.to_string()),
                                ("total", &st.total_folders.to_string()),
                                ("folder", &st.current_folder),
                            ],
                        )}
                    }
                }
            }

            if folders.is_empty() {
                div { class: "border-t border-line px-4 py-3 text-xs text-muted",
                    {t("watched.empty")}
                }
            } else {
                div { class: "divide-y divide-line border-t border-line",
                    for folder in folders.iter() {
                        {
                            let path_str = folder.clone();
                            let remove_path = folder.clone();
                            let is_offline = st.offline_folders.iter().any(|o| o == &path_str);
                            rsx! {
                                div {
                                    key: "{path_str}",
                                    class: "flex items-center justify-between gap-3 px-4 py-2.5",
                                    div { class: "flex min-w-0 items-center gap-2",
                                        span { class: "truncate font-mono text-xs text-fg", title: "{path_str}",
                                            "{path_str}"
                                        }
                                        if is_offline {
                                            span {
                                                class: "flex-none rounded-full border border-amber-500/40 bg-amber-500/15 px-2 py-0.5 text-[11px] font-medium text-amber-400",
                                                title: t("watched.offline_hint"),
                                                {t("watched.offline")}
                                            }
                                        }
                                    }
                                    Button {
                                        variant: ButtonVariant::Ghost,
                                        onclick: move |_| confirm_remove_folder.set(Some(remove_path.clone())),
                                        {t("watched.remove")}
                                    }
                                }
                            }
                        }
                    }
                }
            }

            div { class: "flex flex-wrap items-center justify-between gap-2 border-t border-line px-4 py-2.5 text-xs text-muted",
                span { "{last_scan_label}" }
                if st.last_scan_ms.is_some() || missing_count > 0 {
                    span {
                        {t_args(
                            "watched.summary",
                            &[
                                ("new", &(st.new_count + st.relinked_count).to_string()),
                                ("missing", &missing_count.to_string()),
                                ("warnings", &st.warnings.to_string()),
                            ],
                        )}
                    }
                }
            }
            }

            if missing_count > 0 {
                Row {
                    label: t_count("watched.missing_count", missing_count),
                    help: Some(t("watched.missing_hint")),
                    Button {
                        variant: ButtonVariant::Danger,
                        onclick: move |_| {
                            also_remove_playlists.set(false);
                            confirm_remove_missing.set(true);
                        },
                        {t("watched.remove_missing")}
                    }
                }
            }
            if !cfg!(target_os = "android") {
            Row {
                label: t("tag_editor.backup_setting_label"),
                help: Some(t("tag_editor.backup_setting_help")),
                Switch {
                    checked: store::settings().get().tag_editor_backup,
                    on_change: move |v| {
                        let _ = store::settings()
                            .update(|s| s.apply(SettingsChange::TagEditorBackup(v)));
                    },
                }
            }
            }
        }

        Dialog {
            open: confirm_remove_folder().is_some(),
            on_close: move |_| confirm_remove_folder.set(None),
            size: DialogSize::Sm,
            title: t("watched.remove_folder_confirm_title"),
            description: t_args(
                "watched.remove_folder_confirm_body",
                &[("folder", confirm_remove_folder().as_deref().unwrap_or(""))],
            ),
            footer: rsx! {
                Button {
                    variant: ButtonVariant::Ghost,
                    onclick: move |_| confirm_remove_folder.set(None),
                    {t("common.cancel")}
                }
                Button {
                    variant: ButtonVariant::Danger,
                    onclick: move |_| {
                        let Some(target) = confirm_remove_folder.take() else {
                            return;
                        };
                        spawn(async move {
                            let res = tokio::task::spawn_blocking(move || {
                                let key = normalize_path_key(std::path::Path::new(&target));
                                let next: Vec<String> = store::settings()
                                    .get()
                                    .watched_folders
                                    .iter()
                                    .filter(|p| normalize_path_key(std::path::Path::new(p)) != key)
                                    .cloned()
                                    .collect();
                                store::settings().update(|s| s.apply(SettingsChange::WatchedFolders(next)))
                            })
                            .await;
                            if matches!(res, Ok(Ok(_))) {
                                folder_rev += 1;
                                toast_success(t("watched.removed_folder_toast"));
                            }
                        });
                    },
                    {t("watched.remove")}
                }
            },
            div {}
        }

        Dialog {
            open: confirm_remove_missing(),
            on_close: move |_| confirm_remove_missing.set(false),
            size: DialogSize::Sm,
            title: t("watched.remove_missing_confirm_title"),
            description: t_args(
                "watched.remove_missing_counts_body",
                &[
                    ("local", &local_missing_count.to_string()),
                    ("playlists", &playlist_missing_count.to_string()),
                ],
            ),
            footer: rsx! {
                Button {
                    variant: ButtonVariant::Ghost,
                    onclick: move |_| confirm_remove_missing.set(false),
                    {t("common.cancel")}
                }
                Button {
                    variant: ButtonVariant::Danger,
                    onclick: move |_| {
                        let also = also_remove_playlists();
                        update_library(|l| l.remove_missing_tracks(also));
                        confirm_remove_missing.set(false);
                        toast_success(t("watched.removed_missing_toast"));
                    },
                    {t("watched.remove_missing")}
                }
            },
            label { class: "mt-2 flex cursor-pointer items-center gap-2 text-sm text-fg",
                input {
                    r#type: "checkbox",
                    checked: also_remove_playlists(),
                    onchange: move |e| also_remove_playlists.set(e.checked()),
                }
                span {
                    {t_args(
                        "watched.also_remove_playlists",
                        &[("count", &playlist_missing_count.to_string())],
                    )}
                }
            }
        }
    }
}
