//! Crash-safe transactional multi-store backup restoration.
//!
//! Uses a private `.backup-tx/` directory next to the JSON stores:
//! 1. Acquire `BACKUP_TX_LOCK` to serialize against concurrent backup transactions.
//! 2. Snapshot every existing target file into `.backup-tx/prev/<file>` with `sync_all()`.
//! 3. Write durable marker `.backup-tx/tx.json` with `phase = "committing"`.
//! 4. Atomically write each target file via `persist::write_atomic()`.
//! 5. On any failure (or on next launch if the process died mid-commit), restore every file from
//!    `.backup-tx/prev/` (removing newly created files that had no prior copy) and clear `.backup-tx/`.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use super::persist;

pub const TX_DIR: &str = ".backup-tx";
const PREV_DIR: &str = "prev";
const MARKER_FILE: &str = "tx.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TxPhase {
    Prepared,
    Committing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TxFile {
    name: String,
    existed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TxMarker {
    phase: TxPhase,
    created_ms: u64,
    files: Vec<TxFile>,
}

fn tx_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn tx_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(TX_DIR)
}

fn sync_copy(src: &Path, dst: &Path) -> std::io::Result<()> {
    let bytes = fs::read(src)?;
    let mut f = File::create(dst)?;
    f.write_all(&bytes)?;
    f.sync_all()?;
    Ok(())
}

fn restore_from_marker(data_dir: &Path, tx_root: &Path, marker: &TxMarker) -> std::io::Result<()> {
    let prev = tx_root.join(PREV_DIR);
    for entry in &marker.files {
        let target = data_dir.join(&entry.name);
        if entry.existed {
            let backup = prev.join(&entry.name);
            if !backup.is_file() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("missing recovery snapshot for {}", entry.name),
                ));
            }
            let bytes = fs::read(&backup)?;
            persist::write_atomic(data_dir, &entry.name, &bytes)?;
        } else if target.exists() {
            if let Err(e) = fs::remove_file(&target) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    return Err(e);
                }
            }
        }
    }
    Ok(())
}

/// Recover any interrupted backup transaction on startup.
/// Returns `Ok(true)` if a mid-commit transaction was rolled back, `Ok(false)` if clean.
pub fn recover_pending_tx(data_dir: &Path) -> std::io::Result<bool> {
    let _guard = tx_lock().lock().unwrap_or_else(|e| e.into_inner());
    let root = tx_dir(data_dir);
    if !root.exists() {
        return Ok(false);
    }
    let marker_path = root.join(MARKER_FILE);
    let rolled_back = match fs::read(&marker_path) {
        Ok(bytes) => match serde_json::from_slice::<TxMarker>(&bytes) {
            Ok(marker) if marker.phase == TxPhase::Committing => {
                restore_from_marker(data_dir, &root, &marker)?;
                true
            }
            _ => false,
        },
        Err(_) => false,
    };
    let _ = fs::remove_dir_all(&root);
    Ok(rolled_back)
}

/// Commit a batch of `(filename, bytes)` store files transactionally.
/// If any write fails, every modified store file is restored to its pre-transaction contents.
pub fn commit_files(
    data_dir: &Path,
    files: &[(&str, Vec<u8>)],
    created_ms: u64,
) -> std::io::Result<()> {
    commit_files_with_hook(data_dir, files, created_ms, |_, _| Ok(()))
}

fn commit_files_with_hook<F>(
    data_dir: &Path,
    files: &[(&str, Vec<u8>)],
    created_ms: u64,
    mut write_hook: F,
) -> std::io::Result<()>
where
    F: FnMut(usize, &str) -> std::io::Result<()>,
{
    let _guard = tx_lock().lock().unwrap_or_else(|e| e.into_inner());
    let root = tx_dir(data_dir);
    if root.exists() {
        // Recover any stale marker before starting a new transaction.
        let marker_path = root.join(MARKER_FILE);
        if let Ok(bytes) = fs::read(&marker_path) {
            if let Ok(marker) = serde_json::from_slice::<TxMarker>(&bytes) {
                if marker.phase == TxPhase::Committing {
                    restore_from_marker(data_dir, &root, &marker)?;
                }
            }
        }
        let _ = fs::remove_dir_all(&root);
    }
    let prev = root.join(PREV_DIR);
    fs::create_dir_all(&prev)?;

    // Stage pre-transaction snapshots for every file we will touch.
    let mut tx_files = Vec::with_capacity(files.len());
    for (name, _) in files {
        let target = data_dir.join(name);
        let existed = target.is_file();
        if existed {
            sync_copy(&target, &prev.join(name))?;
        }
        tx_files.push(TxFile {
            name: (*name).to_owned(),
            existed,
        });
    }

    let marker = TxMarker {
        phase: TxPhase::Committing,
        created_ms,
        files: tx_files,
    };
    let marker_bytes = serde_json::to_vec(&marker)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    persist::write_atomic(&root, MARKER_FILE, &marker_bytes)?;

    // Commit each file atomically; rollback everything if any step fails.
    // Keep `.backup-tx/` intact if rollback itself fails so startup recovery can retry.
    for (idx, (name, bytes)) in files.iter().enumerate() {
        if let Err(err) =
            write_hook(idx, name).and_then(|()| persist::write_atomic(data_dir, name, bytes))
        {
            if restore_from_marker(data_dir, &root, &marker).is_ok() {
                let _ = fs::remove_dir_all(&root);
            }
            return Err(err);
        }
    }

    // All target files committed durably; clean up private recovery directory.
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("wt-backup-tx-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn commit_writes_all_files_and_cleans_tx_dir() {
        let dir = temp_dir();
        fs::write(dir.join("settings.json"), br#"{"old":1}"#).unwrap();
        commit_files(
            &dir,
            &[
                ("settings.json", br#"{"new":2}"#.to_vec()),
                ("library.json", br#"{"lib":true}"#.to_vec()),
            ],
            123,
        )
        .unwrap();
        assert_eq!(
            fs::read(dir.join("settings.json")).unwrap(),
            br#"{"new":2}"#
        );
        assert_eq!(
            fs::read(dir.join("library.json")).unwrap(),
            br#"{"lib":true}"#
        );
        assert!(!tx_dir(&dir).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn injected_write_failure_rolls_back_all_modified_and_created_files() {
        let dir = temp_dir();
        fs::write(dir.join("settings.json"), br#"{"orig":"s"}"#).unwrap();
        fs::write(dir.join("library.json"), br#"{"orig":"l"}"#).unwrap();

        let err = commit_files_with_hook(
            &dir,
            &[
                ("settings.json", br#"{"new":"s"}"#.to_vec()),
                ("library.json", br#"{"new":"l"}"#.to_vec()),
                ("podcasts.json", br#"{"new":"p"}"#.to_vec()),
            ],
            456,
            |idx, _| {
                if idx == 2 {
                    Err(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "injected failure",
                    ))
                } else {
                    Ok(())
                }
            },
        )
        .unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(
            fs::read(dir.join("settings.json")).unwrap(),
            br#"{"orig":"s"}"#
        );
        assert_eq!(
            fs::read(dir.join("library.json")).unwrap(),
            br#"{"orig":"l"}"#
        );
        assert!(!dir.join("podcasts.json").exists());
        assert!(!tx_dir(&dir).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn startup_recovery_rolls_back_interrupted_committing_transaction() {
        let dir = temp_dir();
        fs::write(dir.join("settings.json"), br#"{"half":"written"}"#).unwrap();
        let root = tx_dir(&dir);
        let prev = root.join(PREV_DIR);
        fs::create_dir_all(&prev).unwrap();
        fs::write(prev.join("settings.json"), br#"{"good":"original"}"#).unwrap();
        fs::write(dir.join("podcasts.json"), br#"{"created":"partial"}"#).unwrap();

        let marker = TxMarker {
            phase: TxPhase::Committing,
            created_ms: 789,
            files: vec![
                TxFile {
                    name: "settings.json".into(),
                    existed: true,
                },
                TxFile {
                    name: "podcasts.json".into(),
                    existed: false,
                },
            ],
        };
        persist::write_atomic(&root, MARKER_FILE, &serde_json::to_vec(&marker).unwrap()).unwrap();

        assert!(recover_pending_tx(&dir).unwrap());
        assert_eq!(
            fs::read(dir.join("settings.json")).unwrap(),
            br#"{"good":"original"}"#
        );
        assert!(!dir.join("podcasts.json").exists());
        assert!(!root.exists());
        // Calling recovery again is a clean no-op.
        assert!(!recover_pending_tx(&dir).unwrap());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_rollback_preserves_recovery_marker_and_snapshots() {
        let dir = temp_dir();
        let root = tx_dir(&dir);
        let prev = root.join(PREV_DIR);
        fs::create_dir_all(&prev).unwrap();
        // Snapshot intentionally missing while marker claims existed=true -> rollback must fail
        // and leave `.backup-tx/` intact instead of deleting the marker.
        let marker = TxMarker {
            phase: TxPhase::Committing,
            created_ms: 999,
            files: vec![TxFile {
                name: "settings.json".into(),
                existed: true,
            }],
        };
        persist::write_atomic(&root, MARKER_FILE, &serde_json::to_vec(&marker).unwrap()).unwrap();

        assert!(recover_pending_tx(&dir).is_err());
        assert!(root.join(MARKER_FILE).is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}
