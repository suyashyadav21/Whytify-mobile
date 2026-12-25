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
    Committed,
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
    let rolled_back = if marker_path.exists() {
        let bytes = fs::read(&marker_path)?;
        let marker: TxMarker = serde_json::from_slice(&bytes)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        if marker.phase == TxPhase::Committing {
            restore_from_marker(data_dir, &root, &marker)?;
            true
        } else {
            false
        }
    } else {
        false
    };
    fs::remove_dir_all(&root)?;
    Ok(rolled_back)
}

/// Same transaction, including files that must be removed (for example an absent saved queue).
pub fn commit_file_ops(
    data_dir: &Path,
    files: &[(&str, Option<Vec<u8>>)],
    created_ms: u64,
) -> std::io::Result<()> {
    commit_ops_with_hook(data_dir, files, created_ms, |_, _| Ok(()))
}

fn commit_ops_with_hook<F>(
    data_dir: &Path,
    files: &[(&str, Option<Vec<u8>>)],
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
        if marker_path.exists() {
            let bytes = fs::read(&marker_path)?;
            let marker: TxMarker = serde_json::from_slice(&bytes)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            if marker.phase == TxPhase::Committing {
                restore_from_marker(data_dir, &root, &marker)?;
            }
        }
        fs::remove_dir_all(&root)?;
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
        let result = write_hook(idx, name).and_then(|()| match bytes {
            Some(bytes) => persist::write_atomic(data_dir, name, bytes),
            None => match fs::remove_file(data_dir.join(name)) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e),
            },
        });
        if let Err(err) = result {
            if restore_from_marker(data_dir, &root, &marker).is_ok() {
                let _ = fs::remove_dir_all(&root);
            }
            return Err(err);
        }
    }

    // Mark the durable commit complete before cleanup. A crash during cleanup must not
    // roll a successful restore back on the next launch.
    let completed = TxMarker {
        phase: TxPhase::Committed,
        ..marker.clone()
    };
    if let Err(err) = serde_json::to_vec(&completed)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
        .and_then(|bytes| persist::write_atomic(&root, MARKER_FILE, &bytes))
    {
        if restore_from_marker(data_dir, &root, &marker).is_ok() {
            let _ = fs::remove_dir_all(&root);
        }
        return Err(err);
    }
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{handle::lock_persistence, settings::Settings, versioned, Store};
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    fn temp_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("wt-backup-tx-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn commit_writes_all_files_and_cleans_tx_dir() {
        let dir = temp_dir();
        fs::write(dir.join("settings.json"), br#"{"old":1}"#).unwrap();
        commit_file_ops(
            &dir,
            &[
                ("settings.json", Some(br#"{"new":2}"#.to_vec())),
                ("library.json", Some(br#"{"lib":true}"#.to_vec())),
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

        let err = commit_ops_with_hook(
            &dir,
            &[
                ("settings.json", Some(br#"{"new":"s"}"#.to_vec())),
                ("library.json", Some(br#"{"new":"l"}"#.to_vec())),
                ("podcasts.json", Some(br#"{"new":"p"}"#.to_vec())),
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

    #[test]
    fn unreadable_marker_preserves_recovery_files() {
        let dir = temp_dir();
        let root = tx_dir(&dir);
        fs::create_dir_all(root.join(PREV_DIR)).unwrap();
        fs::write(root.join(MARKER_FILE), b"invalid marker").unwrap();
        fs::write(root.join(PREV_DIR).join("settings.json"), b"snapshot").unwrap();
        assert!(recover_pending_tx(&dir).is_err());
        assert!(root.join(MARKER_FILE).is_file());
        assert!(root.join(PREV_DIR).join("settings.json").is_file());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn restore_removes_absent_queue_sidecar_atomically() {
        let dir = temp_dir();
        fs::write(dir.join("last-queue.json"), b"stale queue").unwrap();
        commit_file_ops(&dir, &[("last-queue.json", None)], 1).unwrap();
        assert!(!dir.join("last-queue.json").exists());
        assert!(!tx_dir(&dir).exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn restore_drains_delayed_save_and_serializes_concurrent_update() {
        let dir = temp_dir();
        let store = Arc::new(Store::<Settings>::open(&dir));
        store
            .update(|s| {
                let mut s = s.clone();
                s.low_power = false;
                s
            })
            .unwrap();
        let gate = lock_persistence();
        store.flush_locked().unwrap();
        let (started_tx, started_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let other = store.clone();
        let worker = std::thread::spawn(move || {
            started_tx.send(()).unwrap();
            other
                .update(|s| {
                    let mut s = s.clone();
                    s.resume_queue = false;
                    s
                })
                .unwrap();
            done_tx.send(()).unwrap();
        });
        started_rx.recv().unwrap();
        assert!(done_rx.recv_timeout(Duration::from_millis(30)).is_err());
        let mut restored = (*store.get()).clone();
        restored.low_power = true;
        let bytes = versioned::encode(&restored).unwrap();
        commit_file_ops(&dir, &[("settings.json", Some(bytes))], 1).unwrap();
        store.update_locked(|_| restored).unwrap();
        drop(gate);
        worker.join().unwrap();
        std::thread::sleep(Duration::from_millis(400));
        store.flush().unwrap();
        let (saved, _) = versioned::load::<Settings>(&dir);
        assert!(saved.low_power);
        assert!(!saved.resume_queue);
        drop(store);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn rollback_precedes_waiting_store_write() {
        let dir = temp_dir();
        let store = Arc::new(Store::<Settings>::open(&dir));
        let gate = lock_persistence();
        store.flush_locked().unwrap();
        let (done_tx, done_rx) = mpsc::channel();
        let other = store.clone();
        let worker = std::thread::spawn(move || {
            other
                .update(|s| {
                    let mut s = s.clone();
                    s.low_power = true;
                    s
                })
                .unwrap();
            done_tx.send(()).unwrap();
        });
        let err = commit_ops_with_hook(
            &dir,
            &[
                ("settings.json", Some(b"{}".to_vec())),
                ("last-queue.json", None),
            ],
            1,
            |idx, _| {
                if idx == 1 {
                    Err(std::io::Error::other("injected"))
                } else {
                    Ok(())
                }
            },
        )
        .unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::Other);
        assert!(done_rx.recv_timeout(Duration::from_millis(30)).is_err());
        drop(gate);
        worker.join().unwrap();
        store.flush().unwrap();
        let (saved, _) = versioned::load::<Settings>(&dir);
        assert!(saved.low_power);
        assert!(!tx_dir(&dir).exists());
        drop(store);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn d01_post_restore_revert_to_pre_restore_value_is_persisted_on_disk() {
        let dir = temp_dir();
        let store = Store::<Settings>::open(&dir);
        // State A: low_power = false
        store
            .update(|s| {
                let mut s = s.clone();
                s.low_power = false;
                s
            })
            .unwrap();
        let gate = lock_persistence();
        store.flush_locked().unwrap();

        // Restore state B: low_power = true
        let mut restored = (*store.get()).clone();
        restored.low_power = true;
        let bytes = versioned::encode(&restored).unwrap();
        commit_file_ops(&dir, &[("settings.json", Some(bytes.clone()))], 1).unwrap();
        store
            .replace_committed_locked(restored, &[("settings.json", Some(bytes))])
            .unwrap();

        // Immediately revert back to A before debounce and flush.
        store
            .update_locked(|s| {
                let mut s = s.clone();
                s.low_power = false;
                s
            })
            .unwrap();
        store.flush_locked().unwrap();
        drop(gate);

        let memory = store.get().low_power;
        drop(store);
        let (reopened, _) = versioned::load::<Settings>(&dir);
        assert!(!memory);
        assert!(
            !reopened.low_power,
            "D01 regression: disk retained stale restored value"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn d01_removed_sidecar_recreated_after_restore_is_persisted() {
        use crate::store::Library;
        let dir = temp_dir();
        let store = Store::<Library>::open(&dir);
        let q = crate::player::queue::QueueSnapshot {
            tracks: vec![crate::model::Track {
                id: "t1".into(),
                title: "One".into(),
                ..Default::default()
            }],
            current: Some(0),
            ..Default::default()
        };
        store
            .update(|l| {
                let mut l = l.clone();
                l.last_queue = Some(q.clone());
                l
            })
            .unwrap();
        let gate = lock_persistence();
        store.flush_locked().unwrap();
        assert!(dir.join(crate::store::library::LAST_QUEUE_FILE).is_file());

        // Restore removes the queue sidecar.
        let mut restored = (*store.get()).clone();
        restored.last_queue = None;
        let lib_bytes = versioned::encode(&restored).unwrap();
        commit_file_ops(
            &dir,
            &[
                ("library.json", Some(lib_bytes.clone())),
                (crate::store::library::LAST_QUEUE_FILE, None),
            ],
            2,
        )
        .unwrap();
        store
            .replace_committed_locked(
                restored,
                &[
                    ("library.json", Some(lib_bytes)),
                    (crate::store::library::LAST_QUEUE_FILE, None),
                ],
            )
            .unwrap();
        assert!(!dir.join(crate::store::library::LAST_QUEUE_FILE).exists());

        // Recreate the exact same queue sidecar after restore -> must write back to disk!
        store
            .update_locked(|l| {
                let mut l = l.clone();
                l.last_queue = Some(q);
                l
            })
            .unwrap();
        store.flush_locked().unwrap();
        drop(gate);
        assert!(dir.join(crate::store::library::LAST_QUEUE_FILE).is_file());
        drop(store);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn d03_podcasts_restore_preserves_subscriptions_progress_and_subsequent_saves() {
        use crate::store::podcasts::{episode_id, PodcastEpisode, PodcastFeed, PodcastsStore};
        let dir = temp_dir();
        let store = Store::<PodcastsStore>::open(&dir);
        let ep_id = episode_id("https://example.com/rss", "ep1");
        let mut restored = PodcastsStore::default();
        restored.upsert_feed(PodcastFeed {
            url: "https://example.com/rss".into(),
            title: "Show".into(),
            speed: Some(1.5),
            episodes: vec![PodcastEpisode {
                id: ep_id.clone(),
                guid: "ep1".into(),
                title: "Ep 1".into(),
                duration_ms: 100_000,
                resume_ms: 25_000,
                ..Default::default()
            }],
            ..Default::default()
        });
        let gate = lock_persistence();
        let bytes = versioned::encode(&restored).unwrap();
        commit_file_ops(&dir, &[("podcasts.json", Some(bytes.clone()))], 1).unwrap();
        store
            .replace_committed_locked(restored, &[("podcasts.json", Some(bytes))])
            .unwrap();

        // Post-restore progress mutation must persist cleanly.
        store
            .update_locked(|p| {
                let mut p = p.clone();
                p.record_progress(&ep_id, 60_000, 100_000);
                p
            })
            .unwrap();
        store.flush_locked().unwrap();
        drop(gate);
        drop(store);

        let (reopened, _) = versioned::load::<PodcastsStore>(&dir);
        assert_eq!(reopened.feeds.len(), 1);
        assert_eq!(reopened.feeds[0].speed, Some(1.5));
        assert_eq!(reopened.feeds[0].episodes[0].resume_ms, 60_000);
        let _ = fs::remove_dir_all(dir);
    }
}
