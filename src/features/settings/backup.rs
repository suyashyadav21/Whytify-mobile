//! Backup card (Ayarlar › Depolama): save settings and library to one file, or load one back.

use dioxus::prelude::*;

use super::rows::{Card, Row};
use crate::features::library::duplicates::{
    list_pre_merge_backups, load_pre_merge_backup, PreMergeBackup,
};
use crate::features::tracks::state::update_library;
use crate::i18n::{t, t_args};
use crate::store::backup::{self, BackupError};
use crate::store::{self, Library};
use crate::ui::{toast_error, toast_success, Button, ButtonVariant, Dialog, DialogSize};

fn now_ms() -> u64 {
    crate::store::library::now_ms()
}

async fn export() -> Result<bool, String> {
    #[cfg(target_os = "android")]
    {
        return Ok(false);
    }
    #[cfg(not(target_os = "android"))]
    {
        let Some(file) = rfd::AsyncFileDialog::new()
            .set_file_name("whytify-backup.json")
            .add_filter("JSON", &["json"])
            .save_file()
            .await
        else {
            return Ok(false);
        };
        store::flush_all();
        let doc = backup::to_backup_with_podcasts(
            &store::settings().get(),
            &store::library().get(),
            Some(&store::podcasts().get()),
            now_ms(),
        );
        let bytes = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
        tokio::fs::write(file.path(), bytes)
            .await
            .map_err(|e| e.to_string())?;
        Ok(true)
    }
}

fn error_text(e: &BackupError) -> String {
    match e {
        BackupError::NotABackup => t("backup.error.not_backup"),
        BackupError::Newer => t("backup.error.newer"),
        BackupError::Damaged => t("backup.error.damaged"),
    }
}

async fn import() -> Result<bool, String> {
    #[cfg(target_os = "android")]
    {
        return Ok(false);
    }
    #[cfg(not(target_os = "android"))]
    {
        let Some(file) = rfd::AsyncFileDialog::new()
            .add_filter("JSON", &["json"])
            .pick_file()
            .await
        else {
            return Ok(false);
        };
        let size = tokio::fs::metadata(file.path())
            .await
            .map_err(|e| e.to_string())?
            .len();
        if size > backup::MAX_BYTES {
            return Err(error_text(&BackupError::NotABackup));
        }
        let bytes = tokio::fs::read(file.path())
            .await
            .map_err(|e| e.to_string())?;
        let (settings, library, podcasts) =
            backup::from_backup_with_podcasts(&bytes).map_err(|e| error_text(&e))?;
        if store::settings().update(|_| settings).is_err() {
            return Err(t("error.store.write"));
        }
        if let Some(p) = podcasts {
            let _ = store::podcasts().update(|_| p);
        }
        // The queue that is playing now stays; everything else comes from the backup.
        let queue = store::library().get().last_queue.clone();
        update_library(|_| Library {
            last_queue: queue,
            ..library
        });
        super::boot::apply_stored();
        let now = store::settings().get();
        crate::player::effects::update(|fx| fx.with_saved(&now));
        Ok(true)
    }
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
    let pre_merge = list_pre_merge_backups(&crate::backend::data_dir());

    rsx! {
        Card { class: "mt-5",
            Row { label: t("backup.title"), help: t("backup.help"),
                Button {
                    variant: ButtonVariant::Secondary,
                    icon: "upload",
                    onclick: move |_| {
                        spawn(async {
                            match export().await {
                                Ok(true) => toast_success(t("backup.saved")),
                                Ok(false) => {}
                                Err(e) => toast_error(e),
                            }
                        });
                    },
                    {t("backup.export")}
                }
                Button {
                    variant: ButtonVariant::Secondary,
                    icon: "download",
                    onclick: move |_| {
                        spawn(async {
                            match import().await {
                                Ok(true) => toast_success(t("backup.restored")),
                                Ok(false) => {}
                                Err(e) => toast_error(e),
                            }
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
                    on_close: move |()| confirm_pm.set(None),
                    title: t_args("backup.pre_merge.confirm", &[("date", &date)]),
                    description: Some(t("backup.pre_merge.confirm_body")),
                    size: DialogSize::Sm,
                    footer: Some(rsx! {
                        Button { variant: ButtonVariant::Ghost, onclick: move |_| confirm_pm.set(None), {t("common.cancel")} }
                        Button {
                            variant: ButtonVariant::Primary,
                            icon: "history",
                            onclick: move |_| {
                                if let Some(b) = confirm_pm.take() {
                                    match load_pre_merge_backup(&b.path) {
                                        Ok(restored) => {
                                            let queue = store::library().get().last_queue.clone();
                                            update_library(|_| Library {
                                                last_queue: queue.clone(),
                                                ..restored.clone()
                                            });
                                            toast_success(t_args("backup.pre_merge.restored", &[("date", &date_confirm)]));
                                        }
                                        Err(e) => toast_error(e),
                                    }
                                }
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
