//! Backup & Restore card (`Settings -> Storage`): versioned `whytify-backup` v2 export/import
//! with validated preview, Merge (default) / Replace confirmation, crash-safe transactional writes,
//! and Android SAF (`ACTION_CREATE_DOCUMENT` / `ACTION_OPEN_DOCUMENT`) streaming support.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use dioxus::prelude::*;

use super::rows::{Card, Row};
use crate::features::library::duplicates::{
    list_pre_merge_backups, load_pre_merge_backup, PreMergeBackup,
};
use crate::features::tracks::state::{
    await_library_commit, notify_library_changed, try_update_library_with_gen,
};
use crate::i18n::{t, t_args};
use crate::player::controller as ctl;
use crate::store::backup::{self, BackupData, BackupError, ImportMode};
use crate::store::{self, backup_tx, versioned::encode, Library};
use crate::ui::{
    toast_error, toast_success, Button, ButtonVariant, Dialog, DialogSize, SegmentedControl,
    TabItem,
};

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
#[derive(Clone, Debug)]
pub struct AndroidBackupEvent {
    pub request_id: u64,
    pub action: String,
    pub path: String,
    pub error: String,
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
const MAX_PENDING_PICKERS: usize = 16;

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
#[derive(Default)]
struct PendingPickers {
    map: HashMap<u64, (String, tokio::sync::oneshot::Sender<AndroidBackupEvent>)>,
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
fn android_pending_pickers() -> &'static Mutex<PendingPickers> {
    static PENDING: OnceLock<Mutex<PendingPickers>> = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(PendingPickers::default()))
}

#[cfg(any(target_os = "android", test))]
fn register_android_picker(
    request_id: u64,
    expected_action: &str,
) -> Result<tokio::sync::oneshot::Receiver<AndroidBackupEvent>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut guard = android_pending_pickers()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if guard.map.len() >= MAX_PENDING_PICKERS {
        return Err("Too many pending backup picker requests.".to_owned());
    }
    guard
        .map
        .insert(request_id, (expected_action.to_owned(), tx));
    Ok(rx)
}

#[cfg(any(target_os = "android", test))]
struct PickerCleanupGuard(u64);

#[cfg(any(target_os = "android", test))]
impl Drop for PickerCleanupGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = android_pending_pickers().lock() {
            guard.map.remove(&self.0);
        }
    }
}

#[cfg(any(target_os = "android", test))]
pub fn deliver_android_result(
    request_id: u64,
    action: String,
    path: String,
    error: String,
) -> bool {
    let sender = {
        let mut guard = android_pending_pickers()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let matches = guard.map.get(&request_id).is_some_and(|(expected, _)| {
            expected.is_empty() || action.is_empty() || expected == &action
        });
        if matches {
            guard.map.remove(&request_id).map(|(_, tx)| tx)
        } else {
            None
        }
    };
    if let Some(tx) = sender {
        let _ = tx.send(AndroidBackupEvent {
            request_id,
            action,
            path,
            error,
        });
        true
    } else {
        false
    }
}

fn now_ms() -> u64 {
    crate::store::library::now_ms()
}

fn suggested_filename(ms: u64) -> String {
    let secs = (ms / 1000) as i64;
    let days = secs.div_euclid(86_400) + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("whytify-backup-{year:04}-{m:02}-{d:02}.json")
}

fn error_text(e: &BackupError) -> String {
    match e {
        BackupError::NotABackup => t("backup.error.not_backup"),
        BackupError::Newer => t("backup.error.newer"),
        BackupError::Damaged => t("backup.error.damaged"),
        BackupError::TooLarge => "Backup file is too large (maximum 64 MiB).".to_owned(),
        BackupError::InvalidQueue => "Backup contains an invalid saved queue.".to_owned(),
        BackupError::LimitExceeded => "Backup exceeds safe record limits.".to_owned(),
    }
}

fn build_export_bytes() -> Result<Vec<u8>, String> {
    // Hold the persistence gate across flush + snapshot so exported JSON represents
    // one consistent state across settings, library, podcasts, and saved queue.
    let _gate = store::lock_persistence();
    store::flush_all_locked().map_err(|e| e.to_string())?;
    let settings = store::settings().get();
    let lib = store::library().get();
    let podcasts = store::podcasts().get();
    let doc = backup::to_backup_v2(
        &settings,
        &lib,
        Some(&podcasts),
        lib.last_queue.as_ref(),
        Some(if cfg!(target_os = "android") {
            "com.suyashyadav21.whytify.poc"
        } else {
            "whytify-desktop"
        }),
        now_ms(),
    );
    serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())
}

#[cfg(target_os = "android")]
async fn wait_android_backup(
    req: u64,
    rx: tokio::sync::oneshot::Receiver<AndroidBackupEvent>,
) -> AndroidBackupEvent {
    let _cleanup = PickerCleanupGuard(req);
    rx.await.unwrap_or_else(|_| AndroidBackupEvent {
        request_id: req,
        action: String::new(),
        path: String::new(),
        error: "cancelled".to_owned(),
    })
}

#[cfg(target_os = "android")]
fn next_backup_req() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

async fn export() -> Result<bool, String> {
    #[cfg(target_os = "android")]
    {
        let bytes = tokio::task::spawn_blocking(build_export_bytes)
            .await
            .map_err(|e| e.to_string())??;
        let req = next_backup_req();
        let filename = suggested_filename(now_ms());
        let staged = crate::backend::api::cache_dir().join(format!("whytify-export-{req}.json"));
        let staged_clone = staged.clone();
        tokio::task::spawn_blocking(move || {
            if let Some(parent) = staged_clone.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::write(&staged_clone, bytes)
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        let rx = register_android_picker(req, "backup_export")?;
        crate::android::launch_backup_picker(
            req,
            "backup_export",
            &staged.to_string_lossy(),
            &filename,
        );
        let ev = wait_android_backup(req, rx).await;
        let _ = std::fs::remove_file(&staged);
        return match ev.error.as_str() {
            "" => Ok(true),
            "cancelled" => Ok(false),
            "too_large" => Err(error_text(&BackupError::TooLarge)),
            "picker_unavailable" => Err("No file picker is available on this device.".to_owned()),
            _ => Err("Could not save the backup file.".to_owned()),
        };
    }
    #[cfg(not(target_os = "android"))]
    {
        let Some(file) = rfd::AsyncFileDialog::new()
            .set_file_name(suggested_filename(now_ms()))
            .add_filter("JSON", &["json"])
            .save_file()
            .await
        else {
            return Ok(false);
        };
        let bytes = tokio::task::spawn_blocking(build_export_bytes)
            .await
            .map_err(|e| e.to_string())??;
        tokio::fs::write(file.path(), bytes)
            .await
            .map_err(|e| e.to_string())?;
        Ok(true)
    }
}

async fn pick_and_parse_backup() -> Result<Option<BackupData>, String> {
    #[cfg(target_os = "android")]
    {
        let req = next_backup_req();
        let rx = register_android_picker(req, "backup_import")?;
        crate::android::launch_backup_picker(req, "backup_import", "", "");
        let ev = wait_android_backup(req, rx).await;
        match ev.error.as_str() {
            "" => {}
            "cancelled" => return Ok(None),
            "too_large" => return Err(error_text(&BackupError::TooLarge)),
            "picker_unavailable" => {
                return Err("No file picker is available on this device.".to_owned())
            }
            _ => return Err("Could not read the selected backup file.".to_owned()),
        }
        let path = std::path::PathBuf::from(ev.path);
        let parsed = tokio::task::spawn_blocking(move || {
            let f = std::fs::File::open(&path).map_err(|e| e.to_string());
            let result = match f {
                Ok(file) => backup::read_bounded(file, backup::MAX_BYTES)
                    .map_err(|_| error_text(&BackupError::TooLarge))
                    .and_then(|bytes| backup::from_backup_v2(&bytes).map_err(|e| error_text(&e))),
                Err(e) => Err(e),
            };
            let _ = std::fs::remove_file(&path);
            result
        })
        .await
        .map_err(|e| e.to_string())??;
        return Ok(Some(parsed));
    }
    #[cfg(not(target_os = "android"))]
    {
        let Some(file) = rfd::AsyncFileDialog::new()
            .add_filter("JSON", &["json"])
            .pick_file()
            .await
        else {
            return Ok(None);
        };
        let path = file.path().to_path_buf();
        let parsed = tokio::task::spawn_blocking(move || {
            let file = std::fs::File::open(&path).map_err(|e| e.to_string())?;
            let bytes = backup::read_bounded(file, backup::MAX_BYTES)
                .map_err(|_| error_text(&BackupError::TooLarge))?;
            backup::from_backup_v2(&bytes).map_err(|e| error_text(&e))
        })
        .await
        .map_err(|e| e.to_string())??;
        Ok(Some(parsed))
    }
}

static BACKUP_RESTORE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static NEXT_BACKUP_OP_ID: AtomicU64 = AtomicU64::new(1);

struct RestoreInFlightGuard;
impl Drop for RestoreInFlightGuard {
    fn drop(&mut self) {
        BACKUP_RESTORE_IN_FLIGHT.store(false, Ordering::Release);
    }
}

async fn run_restore_transaction(data: BackupData, mode: ImportMode) -> Result<(), String> {
    if BACKUP_RESTORE_IN_FLIGHT
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("Another backup restore is already in progress.".to_owned());
    }
    let _in_flight = RestoreInFlightGuard;
    let op_id = NEXT_BACKUP_OP_ID.fetch_add(1, Ordering::Relaxed);

    #[cfg(target_os = "android")]
    {
        let (tx, rx) = tokio::sync::oneshot::channel();
        crate::player::runtime::android_runtime()
            .send(crate::player::runtime::PlaybackCommand::BackupPrepare { op_id, ack: tx });
        match rx.await {
            Ok(true) => {}
            Ok(false) => return Err("Another backup restore is already in progress.".to_owned()),
            Err(e) => return Err(e.to_string()),
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = op_id;
        if ctl::STATUS.read().is_active() {
            ctl::toggle_pause();
        }
    }

    let result = tokio::task::spawn_blocking(move || {
        // This lock covers draining writers, taking snapshots, disk commit, and memory swap.
        // Ordinary Store updates and writer flushes acquire it before their store-local locks.
        let settings = store::settings();
        let library = store::library();
        let podcasts = store::podcasts();
        let _gate = store::lock_persistence();
        settings.flush_locked().map_err(|e| e.to_string())?;
        library.flush_locked().map_err(|e| e.to_string())?;
        podcasts.flush_locked().map_err(|e| e.to_string())?;
        if settings.is_read_only() || library.is_read_only() || podcasts.is_read_only() {
            return Err(t("error.store.write"));
        }
        let ex_settings = (*settings.get()).clone();
        let ex_library = (*library.get()).clone();
        let ex_podcasts = (*podcasts.get()).clone();
        let known_local_ids: HashSet<String> = {
            #[cfg(target_os = "android")]
            {
                crate::player::known_android_uri_ids()
            }
            #[cfg(not(target_os = "android"))]
            {
                ex_library
                    .local_files
                    .iter()
                    .map(|t| t.id.to_string())
                    .collect()
            }
        };
        let (next_settings, next_library, next_podcasts) = backup::apply_backup(
            mode,
            &data,
            &ex_settings,
            &ex_library,
            &ex_podcasts,
            &known_local_ids,
        );
        let dir = crate::backend::data_dir();
        let settings_bytes = encode(&next_settings).map_err(|e| e.to_string())?;
        let library_bytes = encode(&next_library).map_err(|e| e.to_string())?;
        let podcasts_bytes = encode(&next_podcasts).map_err(|e| e.to_string())?;
        let queue_bytes = next_library
            .last_queue
            .as_ref()
            .map(serde_json::to_vec)
            .transpose()
            .map_err(|e| e.to_string())?;
        let files: Vec<(&str, Option<Vec<u8>>)> = vec![
            ("settings.json", Some(settings_bytes.clone())),
            ("library.json", Some(library_bytes.clone())),
            ("podcasts.json", Some(podcasts_bytes.clone())),
            (crate::store::library::LAST_QUEUE_FILE, queue_bytes.clone()),
        ];
        backup_tx::commit_file_ops(&dir, &files, now_ms()).map_err(|e| e.to_string())?;
        settings
            .replace_committed_locked(next_settings, &[("settings.json", Some(settings_bytes))])
            .map_err(|e| e.to_string())?;
        podcasts
            .replace_committed_locked(next_podcasts, &[("podcasts.json", Some(podcasts_bytes))])
            .map_err(|e| e.to_string())?;
        library
            .replace_committed_locked(
                next_library,
                &[
                    ("library.json", Some(library_bytes)),
                    (crate::store::library::LAST_QUEUE_FILE, queue_bytes),
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok::<(), String>(())
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()));

    #[cfg(target_os = "android")]
    {
        let (tx, rx) = tokio::sync::oneshot::channel();
        crate::player::runtime::android_runtime().send(
            crate::player::runtime::PlaybackCommand::BackupFinish {
                op_id,
                committed: result.is_ok(),
                ack: tx,
            },
        );
        let _ = rx.await;
    }
    result
}

async fn commit_backup_restore(data: BackupData, mode: ImportMode) -> Result<(), String> {
    // Run the transaction on a process-owned Tokio task so unmounting BackupCard
    // at any await point can never drop the future before BackupFinish executes.
    let result = tokio::spawn(run_restore_transaction(data, mode))
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
    result?;
    notify_library_changed();
    super::boot::apply_stored();
    let now = store::settings().get();
    crate::player::effects::update(|fx| fx.with_saved(&now));
    Ok(())
}

fn format_backup_date(ms: u64) -> String {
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
    let year = if m <= 2 { y + 1 } else { y };
    let hh = sod / 3600;
    let mm = (sod % 3600) / 60;
    format!("{year:04}-{m:02}-{d:02} {hh:02}:{mm:02} UTC")
}

#[component]
pub fn BackupCard() -> Element {
    let mut confirm_pm: Signal<Option<PreMergeBackup>> = use_signal(|| None);
    let mut pending_import: Signal<Option<BackupData>> = use_signal(|| None);
    let mut import_mode = use_signal(ImportMode::default);
    let mut confirm_replace = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut pm_busy = use_signal(|| false);
    let mut pending_pm: Signal<Option<(u64, String)>> = use_signal(|| None);
    let mut pm_seq = use_signal(|| 0u64);
    let pre_merge = list_pre_merge_backups(&crate::backend::data_dir());

    let mode_items = vec![
        TabItem::new("merge", "Merge (safe default)"),
        TabItem::new("replace", "Replace"),
    ];

    rsx! {
        Card { class: "mt-5",
            Row {
                label: t("backup.title"),
                help: format!(
                    "{} Exported JSON is unencrypted and includes your library and listening history.",
                    t("backup.help")
                ),
                Button {
                    variant: ButtonVariant::Secondary,
                    icon: "upload",
                    disabled: busy(),
                    loading: busy(),
                    onclick: move |_| {
                        if busy() {
                            return;
                        }
                        busy.set(true);
                        spawn(async move {
                            match export().await {
                                Ok(true) => toast_success(t("backup.saved")),
                                Ok(false) => {}
                                Err(e) => toast_error(e),
                            }
                            busy.set(false);
                        });
                    },
                    {t("backup.export")}
                }
                Button {
                    variant: ButtonVariant::Secondary,
                    icon: "download",
                    disabled: busy(),
                    onclick: move |_| {
                        if busy() {
                            return;
                        }
                        busy.set(true);
                        spawn(async move {
                            match pick_and_parse_backup().await {
                                Ok(Some(data)) => {
                                    import_mode.set(ImportMode::Merge);
                                    confirm_replace.set(false);
                                    pending_import.set(Some(data));
                                }
                                Ok(None) => {}
                                Err(e) => toast_error(e),
                            }
                            busy.set(false);
                        });
                    },
                    {t("backup.import")}
                }
            }
            if !pre_merge.is_empty() {
                Row { label: t("backup.pre_merge.title"), help: t("backup.pre_merge.help"), stack: true,
                    div { class: "flex flex-wrap gap-2",
                        for b in pre_merge {
                            {
                                let date = format_backup_date(b.timestamp_ms);
                                let b_clone = b.clone();
                                rsx! {
                                    Button {
                                        key: "{b.filename}",
                                        variant: ButtonVariant::Secondary,
                                        icon: "history",
                                        onclick: move |_| confirm_pm.set(Some(b_clone.clone())),
                                        "{date}"
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(data) = pending_import() {
            {
                let preview = data.preview();
                let mode_val = if import_mode() == ImportMode::Replace {
                    "replace"
                } else {
                    "merge"
                };
                let is_replace = import_mode() == ImportMode::Replace;
                let data_for_commit = data.clone();
                rsx! {
                    Dialog {
                        open: true,
                        on_close: move |()| {
                            if !busy() {
                                pending_import.set(None);
                                confirm_replace.set(false);
                            }
                        },
                        title: format!("Import backup (v{})", preview.version),
                        description: Some(format!("Exported {}", format_backup_date(preview.exported_ms))),
                        size: DialogSize::Md,
                        footer: Some(rsx! {
                            Button {
                                variant: ButtonVariant::Ghost,
                                disabled: busy(),
                                onclick: move |_| {
                                    pending_import.set(None);
                                    confirm_replace.set(false);
                                },
                                {t("common.cancel")}
                            }
                            Button {
                                variant: if is_replace && confirm_replace() { ButtonVariant::Danger } else { ButtonVariant::Primary },
                                icon: "download",
                                loading: busy(),
                                disabled: busy(),
                                onclick: move |_| {
                                    if is_replace && !confirm_replace() {
                                        confirm_replace.set(true);
                                        return;
                                    }
                                    let chosen = import_mode();
                                    let payload = data_for_commit.clone();
                                    busy.set(true);
                                    spawn(async move {
                                        match commit_backup_restore(payload, chosen).await {
                                            Ok(()) => {
                                                pending_import.set(None);
                                                confirm_replace.set(false);
                                                toast_success(t("backup.restored"));
                                            }
                                            Err(e) => toast_error(e),
                                        }
                                        busy.set(false);
                                    });
                                },
                                if is_replace && !confirm_replace() {
                                    "Continue to Replace"
                                } else if is_replace {
                                    "Confirm Replace"
                                } else {
                                    "Merge backup"
                                }
                            }
                        }),
                        div { class: "flex flex-col gap-3 text-sm",
                            div { class: "rounded-lg border border-line bg-surface p-3 text-muted",
                                p { class: "font-semibold text-fg", "Validated contents" }
                                p { class: "mt-1 tabular-nums",
                                    "{preview.playlists} playlists · {preview.folders} folders · {preview.smart_playlists} smart playlists · {preview.likes} likes"
                                }
                                p { class: "tabular-nums",
                                    "{preview.history} history · {preview.track_stats} stats · {preview.local_tracks} local tracks · {preview.radio_favorites} radio favorites"
                                }
                                p { class: "tabular-nums",
                                    "{preview.podcast_feeds} podcasts ({preview.podcast_episodes} episodes) · {preview.queue_tracks} queue tracks"
                                }
                            }
                            SegmentedControl {
                                items: mode_items,
                                value: mode_val,
                                group: "backup-import-mode",
                                class: "ow-seg",
                                aria_label: "Import mode",
                                on_change: move |v: String| {
                                    confirm_replace.set(false);
                                    import_mode.set(if v == "replace" { ImportMode::Replace } else { ImportMode::Merge });
                                },
                            }
                            if is_replace {
                                p { class: "rounded-lg border border-danger/40 bg-danger/10 p-2.5 text-danger-text",
                                    if confirm_replace() {
                                        "Tap Confirm Replace to overwrite settings, library, podcasts (if included), and saved queue. Downloads, audio files, caches, and SAF grants are never deleted."
                                    } else {
                                        "Replace overwrites included logical stores (settings, library, podcasts, queue). Playback will pause and will not autoplay."
                                    }
                                }
                            } else {
                                p { class: "text-xs text-muted",
                                    "Merge keeps your existing settings and non-empty queue, deduplicates history and stats, and preserves conflicting playlists under a new ID."
                                }
                            }
                            p { class: "text-xs text-faint",
                                "Not migrated: downloaded audio binaries, cached artwork/lyrics, credentials/client IDs, and SAF folder permissions. Local tracks appear as Missing until you re-select their folders."
                            }
                        }
                    }
                }
            }
        }
        {
            let target = confirm_pm();
            let date = target
                .as_ref()
                .map(|b| format_backup_date(b.timestamp_ms))
                .unwrap_or_default();
            let date_confirm = date.clone();
            rsx! {
                Dialog {
                    open: target.is_some(),
                    dismissable: !pm_busy(),
                    on_close: move |()| {
                        if *pm_busy.peek() {
                            return;
                        }
                        let next = *pm_seq.peek() + 1;
                        pm_seq.set(next);
                        pending_pm.set(None);
                        confirm_pm.set(None);
                    },
                    title: t_args("backup.pre_merge.confirm", &[("date", &date)]),
                    description: Some(t("backup.pre_merge.confirm_body")),
                    size: DialogSize::Sm,
                    footer: Some(rsx! {
                        Button {
                            variant: ButtonVariant::Ghost,
                            disabled: pm_busy(),
                            onclick: move |_| {
                                if *pm_busy.peek() {
                                    return;
                                }
                                let next = *pm_seq.peek() + 1;
                                pm_seq.set(next);
                                pending_pm.set(None);
                                confirm_pm.set(None);
                            },
                            {t("common.cancel")}
                        }
                        Button {
                            variant: ButtonVariant::Primary,
                            icon: "history",
                            disabled: pm_busy(),
                            loading: pm_busy(),
                            onclick: move |_| {
                                if *pm_busy.peek() {
                                    return;
                                }
                                if let Some((gen, restored_date)) = pending_pm.peek().clone() {
                                    let seq = *pm_seq.peek() + 1;
                                    pm_seq.set(seq);
                                    pm_busy.set(true);
                                    spawn(async move {
                                        let committed = await_library_commit(gen).await.is_ok();
                                        if *pm_seq.peek() != seq {
                                            return;
                                        }
                                        pm_busy.set(false);
                                        if committed {
                                            pending_pm.set(None);
                                            confirm_pm.set(None);
                                            toast_success(t_args("backup.pre_merge.restored", &[("date", &restored_date)]));
                                        }
                                    });
                                    return;
                                }
                                let Some(b) = confirm_pm.peek().clone() else {
                                    return;
                                };
                                let restored_date = date_confirm.clone();
                                let seq = *pm_seq.peek() + 1;
                                pm_seq.set(seq);
                                pm_busy.set(true);
                                spawn(async move {
                                    let path = b.path.clone();
                                    let loaded = tokio::task::spawn_blocking(move || load_pre_merge_backup(&path)).await;
                                    if *pm_seq.peek() != seq {
                                        return;
                                    }
                                    let restored = match loaded {
                                        Ok(Ok(lib)) => lib,
                                        Ok(Err(e)) => {
                                            pm_busy.set(false);
                                            toast_error(e);
                                            return;
                                        }
                                        Err(e) => {
                                            pm_busy.set(false);
                                            toast_error(e.to_string());
                                            return;
                                        }
                                    };
                                    let queue = store::library().get().last_queue.clone();
                                    let Some(gen) = try_update_library_with_gen(|_| Library {
                                        last_queue: queue.clone(),
                                        ..restored.clone()
                                    }) else {
                                        pm_busy.set(false);
                                        return;
                                    };
                                    pending_pm.set(Some((gen, restored_date.clone())));
                                    let committed = await_library_commit(gen).await.is_ok();
                                    if *pm_seq.peek() != seq {
                                        return;
                                    }
                                    pm_busy.set(false);
                                    if committed {
                                        pending_pm.set(None);
                                        confirm_pm.set(None);
                                        toast_success(t_args("backup.pre_merge.restored", &[("date", &restored_date)]));
                                    }
                                });
                            },
                            {t("backup.pre_merge.restore")}
                        }
                    }),
                    span {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn d08_picker_per_request_routing_rejects_stale_and_cleans_up_on_drop() {
        let mut rx1 = register_android_picker(9001, "backup_import").unwrap();
        let rx2 = register_android_picker(9002, "backup_export").unwrap();

        // Stale/unregistered ID and mismatched action are rejected without disturbing active waiters.
        assert!(!deliver_android_result(
            9999,
            "backup_import".into(),
            "x".into(),
            String::new()
        ));
        assert!(!deliver_android_result(
            9001,
            "backup_export".into(),
            "x".into(),
            String::new()
        ));

        // Dropping waiter cleanup guard removes the entry so late results are ignored.
        {
            let _cleanup = PickerCleanupGuard(9002);
            drop(rx2);
        }
        assert!(!deliver_android_result(
            9002,
            "backup_export".into(),
            "y".into(),
            String::new()
        ));

        // Valid delivery reaches only the matching live waiter.
        assert!(deliver_android_result(
            9001,
            "backup_import".into(),
            "/tmp/fake.json".into(),
            String::new()
        ));
        let ev = rx1.try_recv().unwrap();
        assert_eq!(ev.request_id, 9001);
        assert_eq!(ev.path, "/tmp/fake.json");
    }
}
