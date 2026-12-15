//! Watched local music folders: background low-priority scanner with caps, Windows/UNC path
//! normalization, symlink/hidden/temp skipping, offline-folder safety, and moved/renamed relinking.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use lofty::probe::Probe;

use serde::{Deserialize, Serialize};

use super::fallback::normalize_text;
use super::local_tags;
use super::media::LOCAL_EXTENSIONS;
use crate::model::{Id, Track};
use crate::store::library::{now_ms, Library};

pub const MAX_SCAN_FILES: usize = 50_000;
pub const MAX_SCAN_DEPTH: usize = 12;
pub const STARTUP_SCAN_DELAY_SECS: u64 = 10;

/// Temp file suffix used by the tag editor (Group 5e) and ignored by the watched-folder scanner.
pub const TAG_TEMP_SUFFIX: &str = ".whytify-tmp";
/// Folder inside the data dir for tag-editor backups (never loose `.bak` files next to music).
pub const TAG_BACKUP_DIR: &str = "tag-backups";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanStatus {
    pub running: bool,
    pub scanned_files: usize,
    pub total_folders: usize,
    pub done_folders: usize,
    pub current_folder: String,
    pub new_count: usize,
    pub relinked_count: usize,
    pub missing_count: usize,
    pub warnings: usize,
    pub offline_folders: Vec<String>,
    pub last_scan_ms: Option<u64>,
    pub cancelled: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FileStamp {
    pub size: u64,
    pub mtime_ms: u64,
}

#[derive(Clone, Debug)]
pub struct DiscoveredFile {
    pub path: PathBuf,
    pub norm_key: String,
    pub size: u64,
    pub mtime_ms: u64,
}

#[derive(Clone, Debug)]
pub struct RelinkedTrack {
    pub old_id: Id,
    pub new_path: PathBuf,
    pub track: Track,
}

#[derive(Clone, Debug, Default)]
pub struct ScanPlan {
    pub offline_folders: Vec<String>,
    pub scanned_files: usize,
    pub tag_reads: usize,
    pub warnings: usize,
    pub cancelled: bool,
    pub new_files: Vec<(DiscoveredFile, Track)>,
    pub updated_tracks: Vec<Track>,
    pub relinked: Vec<RelinkedTrack>,
    pub missing_ids: Vec<Id>,
    pub new_stamps: HashMap<String, FileStamp>,
}

pub const STAMPS_FILE: &str = "watched-stamps.json";

fn load_stamps(data_dir: &Path) -> HashMap<String, FileStamp> {
    let path = data_dir.join(STAMPS_FILE);
    std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_stamps(data_dir: &Path, stamps: &HashMap<String, FileStamp>) {
    let path = data_dir.join(STAMPS_FILE);
    if let Ok(bytes) = serde_json::to_vec(stamps) {
        let tmp = data_dir.join(format!("{STAMPS_FILE}.tmp"));
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

/// Update the cached file fingerprint for a single file (e.g. after saving tags).
pub fn update_stamp_for_path(data_dir: &Path, path: &Path) {
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    let st = stamp_from_meta(&meta);
    let key = normalize_path_key(path);
    if let Ok(mut guard) = stamps_lock().lock() {
        if guard.is_empty() {
            *guard = load_stamps(data_dir);
        }
        guard.insert(key, st);
        save_stamps(data_dir, &guard);
    }
}

/// Normalize a path for deduplication and comparison (handles Windows case-insensitivity, `/` vs `\`,
/// and `\\?\` verbatim prefixes).
pub fn normalize_path_key(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let trimmed = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let mut norm = if cfg!(windows) {
        trimmed.replace('/', "\\").to_ascii_lowercase()
    } else {
        trimmed.replace('\\', "/")
    };
    while norm.len() > 3 && norm.ends_with(['\\', '/']) {
        norm.pop();
    }
    norm
}

fn is_under_dir(file_key: &str, dir_key: &str) -> bool {
    if file_key == dir_key {
        return true;
    }
    let sep = if cfg!(windows) { '\\' } else { '/' };
    let prefix = if dir_key.ends_with(sep) {
        dir_key.to_owned()
    } else {
        format!("{dir_key}{sep}")
    };
    file_key.starts_with(&prefix)
}

pub fn is_temp_or_backup_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(TAG_TEMP_SUFFIX)
        || lower.ends_with(".tmp")
        || lower.ends_with(".bak")
        || lower.ends_with(".part")
}

fn is_supported_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| LOCAL_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

fn is_hidden_or_system(name: &str, meta: &std::fs::Metadata) -> bool {
    if name.starts_with('.') {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let attrs = meta.file_attributes();
        if (attrs & 0x02) != 0 || (attrs & 0x04) != 0 {
            return true;
        }
    }
    #[cfg(not(windows))]
    let _ = meta;
    false
}

fn is_symlink_or_reparse(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if (meta.file_attributes() & 0x0400) != 0 {
            return true;
        }
    }
    false
}

fn stamp_from_meta(meta: &std::fs::Metadata) -> FileStamp {
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    FileStamp {
        size: meta.len(),
        mtime_ms,
    }
}

fn try_read_audio(path: &Path, covers_dir: &Path) -> Result<(local_tags::LocalMeta, u64), ()> {
    // Probe with lofty first so corrupt files are caught and counted as warnings.
    if Probe::open(path).and_then(|p| p.read()).is_err() {
        return Err(());
    }
    let meta = local_tags::read_meta(path, covers_dir);
    let dur = meta.duration_ms;
    Ok((meta, dur))
}

fn walk_folder(
    root: &Path,
    skip_dirs: &[String],
    cancel: &AtomicBool,
    seen_files: &mut HashSet<String>,
    discovered: &mut Vec<DiscoveredFile>,
    total_seen: &mut usize,
    on_progress: &mut impl FnMut(usize),
) {
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) || *total_seen >= MAX_SCAN_FILES {
            break;
        }
        let dir_key = normalize_path_key(&dir);
        if skip_dirs.iter().any(|s| is_under_dir(&dir_key, s)) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if cancel.load(Ordering::Relaxed) || *total_seen >= MAX_SCAN_FILES {
                break;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if is_symlink_or_reparse(&meta) || is_hidden_or_system(&name, &meta) {
                continue;
            }
            if meta.is_dir() {
                if depth < MAX_SCAN_DEPTH {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if !meta.is_file() || is_temp_or_backup_file(&name) || !is_supported_audio(&path) {
                continue;
            }
            let key = normalize_path_key(&path);
            if !seen_files.insert(key.clone()) {
                continue;
            }
            let st = stamp_from_meta(&meta);
            discovered.push(DiscoveredFile {
                path,
                norm_key: key,
                size: st.size,
                mtime_ms: st.mtime_ms,
            });
            *total_seen += 1;
            if (*total_seen).is_multiple_of(128) {
                on_progress(*total_seen);
                std::thread::yield_now();
            }
        }
    }
}

/// Pure blocking scan over `folders` against existing `registered` (`id -> path`) and `lib`.
/// Never modifies or deletes audio files on disk; respects caps, offline folders, and `merged_into`.
#[allow(clippy::too_many_arguments)]
pub fn scan_folders_blocking(
    folders: &[PathBuf],
    data_dir: &Path,
    covers_dir: &Path,
    registered: &HashMap<String, PathBuf>,
    prev_stamps: &HashMap<String, FileStamp>,
    lib: &Library,
    cancel: &AtomicBool,
    mut on_folder: impl FnMut(usize, &str, usize),
) -> ScanPlan {
    let mut plan = ScanPlan::default();
    let skip_dirs = vec![
        normalize_path_key(data_dir),
        normalize_path_key(&data_dir.join("downloads")),
        normalize_path_key(&data_dir.join(TAG_BACKUP_DIR)),
        normalize_path_key(&data_dir.join("backups")),
    ];

    let mut online_roots: Vec<String> = Vec::new();
    let mut seen_files: HashSet<String> = HashSet::new();
    let mut discovered: Vec<DiscoveredFile> = Vec::new();
    let mut total_seen = 0usize;

    for (idx, folder) in folders.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            plan.cancelled = true;
            return plan;
        }
        let label = folder.to_string_lossy().into_owned();
        on_folder(idx, &label, total_seen);
        let available = folder.is_dir() && std::fs::read_dir(folder).is_ok();
        if !available {
            plan.offline_folders.push(label);
            continue;
        }
        online_roots.push(normalize_path_key(folder));
        walk_folder(
            folder,
            &skip_dirs,
            cancel,
            &mut seen_files,
            &mut discovered,
            &mut total_seen,
            &mut |count| on_folder(idx, &label, count),
        );
    }

    if cancel.load(Ordering::Relaxed) {
        plan.cancelled = true;
        return plan;
    }

    plan.scanned_files = discovered.len();
    let offline_keys: Vec<String> = plan
        .offline_folders
        .iter()
        .map(|s| normalize_path_key(Path::new(s)))
        .collect();

    let mut reg_by_key: HashMap<String, (String, PathBuf)> =
        HashMap::with_capacity(registered.len());
    for (id, p) in registered {
        reg_by_key.insert(normalize_path_key(p), (id.clone(), p.clone()));
    }

    // Track missing local IDs (only when their folder is NOT offline).
    let mut missing_candidates: Vec<(String, Track, u64)> = Vec::new();
    let local_by_id: HashMap<&str, &Track> =
        lib.local_files.iter().map(|t| (t.id.as_str(), t)).collect();

    for (id, path) in registered {
        if lib.is_merged_duplicate(id) {
            continue;
        }
        let key = normalize_path_key(path);
        let under_offline = offline_keys.iter().any(|ok| is_under_dir(&key, ok));
        if under_offline {
            // Keep existing missing state untouched for offline folders; never mark offline files missing.
            if lib.is_missing_local(id) {
                plan.missing_ids.push(id.clone().into());
            }
            continue;
        }
        let exists = seen_files.contains(&key) || path.is_file();
        if !exists {
            plan.missing_ids.push(id.clone().into());
            if let Some(tr) = local_by_id.get(id.as_str()) {
                let prev_size = prev_stamps.get(&key).map_or(0, |s| s.size);
                missing_candidates.push((id.clone(), (*tr).clone(), prev_size));
            }
        }
    }

    // Process discovered files: unchanged, tag-updated, or new/relinked.
    let mut truly_new: Vec<(DiscoveredFile, Track)> = Vec::new();
    for file in discovered {
        if cancel.load(Ordering::Relaxed) {
            plan.cancelled = true;
            return plan;
        }
        plan.new_stamps.insert(
            file.norm_key.clone(),
            FileStamp {
                size: file.size,
                mtime_ms: file.mtime_ms,
            },
        );
        if let Some((existing_id, _)) = reg_by_key.get(&file.norm_key) {
            if lib.is_merged_duplicate(existing_id) {
                continue;
            }
            let stamp_changed = prev_stamps
                .get(&file.norm_key)
                .is_none_or(|s| s.size != file.size || s.mtime_ms != file.mtime_ms);
            if stamp_changed || !local_by_id.contains_key(existing_id.as_str()) {
                plan.tag_reads += 1;
                match try_read_audio(&file.path, covers_dir) {
                    Ok((meta, _)) => {
                        plan.updated_tracks.push(local_tags::to_track(
                            existing_id,
                            &file.path,
                            meta,
                        ));
                    }
                    Err(()) => plan.warnings += 1,
                }
            }
            continue;
        }

        plan.tag_reads += 1;
        match try_read_audio(&file.path, covers_dir) {
            Ok((meta, _)) => {
                let temp_track = local_tags::to_track("local-pending", &file.path, meta);
                truly_new.push((file, temp_track));
            }
            Err(()) => plan.warnings += 1,
        }
    }

    // Attempt moved/renamed relinking: only when EXACTLY ONE missing track matches
    // (size, duration_ms, normalized title, normalized artist).
    let mut relinked_missing_ids: HashSet<String> = HashSet::new();
    for (file, fresh_track) in truly_new {
        let f_title = normalize_text(&fresh_track.title);
        let f_artist = normalize_text(&fresh_track.artists_label());
        let matches: Vec<&(String, Track, u64)> = missing_candidates
            .iter()
            .filter(|(mid, mtr, msize)| {
                !relinked_missing_ids.contains(mid)
                    && (*msize == 0 || *msize == file.size)
                    && mtr.duration_ms == fresh_track.duration_ms
                    && normalize_text(&mtr.title) == f_title
                    && normalize_text(&mtr.artists_label()) == f_artist
            })
            .collect();
        if matches.len() == 1 {
            let (old_id, _, _) = matches[0];
            relinked_missing_ids.insert(old_id.clone());
            plan.relinked.push(RelinkedTrack {
                old_id: old_id.clone().into(),
                new_path: file.path,
                track: Track {
                    id: old_id.clone().into(),
                    ..fresh_track
                },
            });
        } else {
            plan.new_files.push((file, fresh_track));
        }
    }
    plan.missing_ids
        .retain(|id| !relinked_missing_ids.contains(id.as_str()));

    plan
}

// ---- Global background scan coordinator -------------------------------------------------------

static STATUS: OnceLock<Mutex<ScanStatus>> = OnceLock::new();
static STAMPS: OnceLock<Mutex<HashMap<String, FileStamp>>> = OnceLock::new();
static CANCEL: OnceLock<Arc<AtomicBool>> = OnceLock::new();

fn status_lock() -> &'static Mutex<ScanStatus> {
    STATUS.get_or_init(|| Mutex::new(ScanStatus::default()))
}

fn stamps_lock() -> &'static Mutex<HashMap<String, FileStamp>> {
    STAMPS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cancel_flag() -> &'static Arc<AtomicBool> {
    CANCEL.get_or_init(|| Arc::new(AtomicBool::new(false)))
}

pub fn scan_status() -> ScanStatus {
    status_lock()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub fn cancel_scan() {
    cancel_flag().store(true, Ordering::SeqCst);
}

/// Start a background scan of `settings.watched_folders` (no-op if already running or empty).
pub fn start_scan_async(
    media: Arc<super::media::Media>,
    data_dir: PathBuf,
    folders: Vec<PathBuf>,
    lib: Library,
    apply_result: impl FnOnce(ScanPlan) + Send + 'static,
) -> bool {
    if folders.is_empty() {
        return false;
    }
    {
        let mut st = status_lock().lock().unwrap_or_else(|e| e.into_inner());
        if st.running {
            return false;
        }
        *st = ScanStatus {
            running: true,
            total_folders: folders.len(),
            ..Default::default()
        };
    }
    cancel_flag().store(false, Ordering::SeqCst);
    let cancel = cancel_flag().clone();
    let registered = media.local_paths_snapshot();
    let prev_stamps = {
        let mut guard = stamps_lock().lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_empty() {
            *guard = load_stamps(&data_dir);
        }
        guard.clone()
    };
    let covers = media.covers_dir();

    let stamps_dir = data_dir.clone();
    tokio::spawn(async move {
        let plan = tokio::task::spawn_blocking(move || {
            scan_folders_blocking(
                &folders,
                &data_dir,
                &covers,
                &registered,
                &prev_stamps,
                &lib,
                &cancel,
                |done_idx, folder_name, count| {
                    if let Ok(mut st) = status_lock().lock() {
                        st.done_folders = done_idx;
                        st.current_folder = folder_name.to_owned();
                        st.scanned_files = count;
                    }
                },
            )
        })
        .await
        .unwrap_or_default();

        if !plan.cancelled {
            if let Ok(mut map) = stamps_lock().lock() {
                *map = plan.new_stamps.clone();
            }
            save_stamps(&stamps_dir, &plan.new_stamps);
            if !plan.relinked.is_empty() {
                let updates: Vec<(String, PathBuf)> = plan
                    .relinked
                    .iter()
                    .map(|r| (r.old_id.to_string(), r.new_path.clone()))
                    .collect();
                let _ = media.update_local_paths(updates).await;
            }
            if !plan.new_files.is_empty() {
                let new_paths: Vec<PathBuf> =
                    plan.new_files.iter().map(|(f, _)| f.path.clone()).collect();
                if let Ok(ids) = media.register_local_batch(new_paths).await {
                    let mut final_plan = plan.clone();
                    for ((_, tr), id) in final_plan.new_files.iter_mut().zip(ids) {
                        tr.id = id.into();
                    }
                    update_finished_status(&final_plan);
                    apply_result(final_plan);
                    return;
                }
            }
        }

        update_finished_status(&plan);
        apply_result(plan);
    });
    true
}

fn update_finished_status(plan: &ScanPlan) {
    if let Ok(mut st) = status_lock().lock() {
        st.running = false;
        st.scanned_files = plan.scanned_files;
        st.done_folders = st.total_folders;
        st.new_count = plan.new_files.len();
        st.relinked_count = plan.relinked.len();
        st.missing_count = plan.missing_ids.len();
        st.warnings = plan.warnings;
        st.offline_folders = plan.offline_folders.clone();
        st.cancelled = plan.cancelled;
        st.last_scan_ms = Some(now_ms());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_wav(path: &Path, title: &str) {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).unwrap();
        }
        // Minimal valid 44-byte WAV header + 4 frames.
        let mut out = Vec::with_capacity(60);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36u32 + 16).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&44100u32.to_le_bytes());
        out.extend_from_slice(&(44100u32 * 4).to_le_bytes());
        out.extend_from_slice(&4u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.resize(60, if title.is_empty() { 0 } else { 1 });
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn watched_scan_handles_new_missing_reappear_offline_hidden_temp_and_duplicate_roots() {
        let base = std::env::temp_dir().join(format!("wt-watch-{}", uuid::Uuid::new_v4()));
        let data_dir = base.join("data");
        let covers = data_dir.join("covers");
        let music = base.join("music");
        let offline = base.join("offline_drive_missing");
        std::fs::create_dir_all(&covers).unwrap();
        std::fs::create_dir_all(music.join(".hidden")).unwrap();

        let song1 = music.join("one.wav");
        let song_hidden = music.join(".hidden").join("secret.wav");
        let song_tmp = music.join(format!("editing.mp3{TAG_TEMP_SUFFIX}"));
        let song_corrupt = music.join("corrupt.mp3");
        write_wav(&song1, "one");
        write_wav(&song_hidden, "hidden");
        std::fs::write(&song_tmp, b"temp").unwrap();
        std::fs::write(&song_corrupt, b"not-an-mp3").unwrap();

        let cancel = AtomicBool::new(false);
        let reg = HashMap::new();
        let stamps = HashMap::new();
        let lib = Library::default();

        // Duplicate roots (music twice) + offline folder.
        let plan = scan_folders_blocking(
            &[music.clone(), music.clone(), offline.clone()],
            &data_dir,
            &covers,
            &reg,
            &stamps,
            &lib,
            &cancel,
            |_, _, _| {},
        );
        assert_eq!(plan.offline_folders.len(), 1);
        assert_eq!(plan.new_files.len(), 1, "only one.wav added once");
        assert_eq!(plan.warnings, 1, "corrupt.mp3 counted as warning");

        // Now register one.wav + an offline file, then delete one.wav -> one.wav becomes missing, offline stays NOT missing.
        let mut reg2 = HashMap::new();
        reg2.insert("local-1".into(), song1.clone());
        reg2.insert("local-off".into(), offline.join("drive.wav"));
        let lib2 = Library {
            local_files: vec![
                Track {
                    id: "local-1".into(),
                    title: "one".into(),
                    ..Default::default()
                },
                Track {
                    id: "local-off".into(),
                    title: "drive".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        std::fs::remove_file(&song1).unwrap();
        let plan2 = scan_folders_blocking(
            &[music.clone(), offline.clone()],
            &data_dir,
            &covers,
            &reg2,
            &plan.new_stamps,
            &lib2,
            &cancel,
            |_, _, _| {},
        );
        assert_eq!(plan2.missing_ids, vec![Id::from("local-1")]);

        // Reappearing file clears missing.
        write_wav(&song1, "one");
        let plan3 = scan_folders_blocking(
            std::slice::from_ref(&music),
            &data_dir,
            &covers,
            &reg2,
            &plan.new_stamps,
            &lib2.set_missing_local(vec!["local-1".into()]),
            &cancel,
            |_, _, _| {},
        );
        assert!(!plan3.missing_ids.contains(&Id::from("local-1")));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn moved_file_relinks_only_when_unique_match() {
        let base = std::env::temp_dir().join(format!("wt-relink-{}", uuid::Uuid::new_v4()));
        let data_dir = base.join("data");
        let covers = data_dir.join("covers");
        let music = base.join("music");
        std::fs::create_dir_all(&covers).unwrap();
        std::fs::create_dir_all(&music).unwrap();

        let moved = music.join("renamed.wav");
        write_wav(&moved, "moved");

        let old_path = music.join("original.wav");
        let mut reg = HashMap::new();
        reg.insert("local-old".into(), old_path.clone());
        let mut stamps = HashMap::new();
        stamps.insert(
            normalize_path_key(&old_path),
            FileStamp {
                size: 60,
                mtime_ms: 1,
            },
        );
        let lib = Library {
            local_files: vec![Track {
                id: "local-old".into(),
                title: "renamed".into(),
                duration_ms: 0,
                ..Default::default()
            }],
            ..Default::default()
        };
        let cancel = AtomicBool::new(false);
        let plan = scan_folders_blocking(
            std::slice::from_ref(&music),
            &data_dir,
            &covers,
            &reg,
            &stamps,
            &lib,
            &cancel,
            |_, _, _| {},
        );
        assert_eq!(plan.relinked.len(), 1);
        assert_eq!(plan.relinked[0].old_id.as_str(), "local-old");
        assert!(plan.missing_ids.is_empty());

        // Ambiguous (two identical missing tracks) must NOT relink.
        reg.insert("local-old-2".into(), music.join("original2.wav"));
        stamps.insert(
            normalize_path_key(&music.join("original2.wav")),
            FileStamp {
                size: 60,
                mtime_ms: 1,
            },
        );
        let mut lib_amb = lib.clone();
        lib_amb.local_files.push(Track {
            id: "local-old-2".into(),
            title: "renamed".into(),
            duration_ms: 0,
            ..Default::default()
        });
        let plan_amb = scan_folders_blocking(
            &[music],
            &data_dir,
            &covers,
            &reg,
            &stamps,
            &lib_amb,
            &cancel,
            |_, _, _| {},
        );
        assert!(plan_amb.relinked.is_empty());
        assert_eq!(plan_amb.new_files.len(), 1);
        assert_eq!(plan_amb.missing_ids.len(), 2);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn synthetic_20000_files_and_depth_caps_respected() {
        let base = std::env::temp_dir().join(format!("wt-20k-{}", uuid::Uuid::new_v4()));
        let music = base.join("music");
        // Create 20,000 non-audio or empty-named files? Creating 20,000 tiny .txt files + 10 deep nested files tests walk speed & depth cap!
        std::fs::create_dir_all(&music).unwrap();
        for i in 0..20_000usize {
            let sub = music.join(format!("b{}", i % 20));
            if i < 20 {
                std::fs::create_dir_all(&sub).unwrap();
            }
            std::fs::write(sub.join(format!("f{i}.txt")), b"").unwrap();
        }
        // Depth 14 (> MAX_SCAN_DEPTH = 12) must be skipped.
        let mut deep = music.clone();
        for d in 0..14 {
            deep = deep.join(format!("d{d}"));
        }
        write_wav(&deep.join("too_deep.wav"), "deep");

        let mut seen = HashSet::new();
        let mut disc = Vec::new();
        let mut total = 0;
        let cancel = AtomicBool::new(false);
        walk_folder(
            &music,
            &[],
            &cancel,
            &mut seen,
            &mut disc,
            &mut total,
            &mut |_| {},
        );
        assert!(
            disc.is_empty(),
            "too_deep.wav past depth 12 must be skipped"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rescan_of_unchanged_files_skips_tag_reads() {
        let base = std::env::temp_dir().join(format!("wt-stamps-{}", uuid::Uuid::new_v4()));
        let data_dir = base.join("data");
        let covers = data_dir.join("covers");
        let music = base.join("music");
        std::fs::create_dir_all(&covers).unwrap();
        std::fs::create_dir_all(&music).unwrap();

        let mut reg = HashMap::new();
        let mut local_files = Vec::new();
        for i in 0..50usize {
            let p = music.join(format!("track_{i:02}.wav"));
            write_wav(&p, &format!("Track {i}"));
        }

        let cancel = AtomicBool::new(false);
        let plan1 = scan_folders_blocking(
            std::slice::from_ref(&music),
            &data_dir,
            &covers,
            &reg,
            &HashMap::new(),
            &Library::default(),
            &cancel,
            |_, _, _| {},
        );
        assert_eq!(plan1.scanned_files, 50);
        assert_eq!(plan1.tag_reads, 50);

        for (idx, (df, tr)) in plan1.new_files.iter().enumerate() {
            let id = format!("local-{idx}");
            reg.insert(id.clone(), df.path.clone());
            local_files.push(Track {
                id: id.into(),
                ..tr.clone()
            });
        }
        let lib = Library {
            local_files,
            ..Default::default()
        };

        // Persist and reload stamps to verify round-trip across restarts too.
        save_stamps(&data_dir, &plan1.new_stamps);
        let reloaded = load_stamps(&data_dir);
        let plan2 = scan_folders_blocking(
            std::slice::from_ref(&music),
            &data_dir,
            &covers,
            &reg,
            &reloaded,
            &lib,
            &cancel,
            |_, _, _| {},
        );
        assert_eq!(plan2.scanned_files, 50);
        assert_eq!(
            plan2.tag_reads, 0,
            "unchanged files must not re-read audio tags"
        );
        assert!(plan2.new_files.is_empty());
        assert!(plan2.updated_tracks.is_empty());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn changed_tags_at_same_path_updates_existing_track_without_duplicate_or_missing() {
        let base = std::env::temp_dir().join(format!("wt-update-{}", uuid::Uuid::new_v4()));
        let data_dir = base.join("data");
        let covers = data_dir.join("covers");
        let music = base.join("music");
        std::fs::create_dir_all(&covers).unwrap();
        std::fs::create_dir_all(&music).unwrap();

        let p = music.join("song.wav");
        write_wav(&p, "initial");
        let cancel = AtomicBool::new(false);
        let plan1 = scan_folders_blocking(
            std::slice::from_ref(&music),
            &data_dir,
            &covers,
            &HashMap::new(),
            &HashMap::new(),
            &Library::default(),
            &cancel,
            |_, _, _| {},
        );
        assert_eq!(plan1.new_files.len(), 1);
        let mut reg = HashMap::new();
        reg.insert("local-existing".into(), p.clone());
        let orig = Track {
            id: "local-existing".into(),
            title: "Old Title".into(),
            ..plan1.new_files[0].1.clone()
        };
        let lib = Library {
            local_files: vec![orig.clone()],
            liked: vec![orig.clone()],
            ..Default::default()
        };

        // Modify the file size & mtime at the same path (simulating tag editor save).
        let mut bytes = std::fs::read(&p).unwrap();
        bytes.extend_from_slice(&[0u8; 32]);
        std::fs::write(&p, bytes).unwrap();

        let plan2 = scan_folders_blocking(
            std::slice::from_ref(&music),
            &data_dir,
            &covers,
            &reg,
            &plan1.new_stamps,
            &lib,
            &cancel,
            |_, _, _| {},
        );
        assert!(plan2.new_files.is_empty(), "must not create a duplicate");
        assert!(plan2.missing_ids.is_empty(), "must not mark missing");
        assert_eq!(plan2.updated_tracks.len(), 1);
        assert_eq!(plan2.updated_tracks[0].id.as_str(), "local-existing");
        assert_eq!(plan2.tag_reads, 1);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn merged_into_tracks_are_not_readded_or_marked_missing() {
        let base = std::env::temp_dir().join(format!("wt-merged-{}", uuid::Uuid::new_v4()));
        let data_dir = base.join("data");
        let covers = data_dir.join("covers");
        let music = base.join("music");
        std::fs::create_dir_all(&covers).unwrap();
        std::fs::create_dir_all(&music).unwrap();

        let dup_path = music.join("dup.wav");
        write_wav(&dup_path, "dup");
        let mut reg = HashMap::new();
        reg.insert("local-dup".into(), dup_path.clone());
        reg.insert("local-dup-missing".into(), music.join("gone_dup.wav"));

        let lib = Library {
            merged_into: vec![
                ("local-dup".into(), "local-kept".into()),
                ("local-dup-missing".into(), "local-kept".into()),
            ],
            ..Default::default()
        };
        let cancel = AtomicBool::new(false);
        let plan = scan_folders_blocking(
            std::slice::from_ref(&music),
            &data_dir,
            &covers,
            &reg,
            &HashMap::new(),
            &lib,
            &cancel,
            |_, _, _| {},
        );
        assert!(plan.new_files.is_empty());
        assert!(plan.updated_tracks.is_empty());
        assert!(plan.missing_ids.is_empty());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn symlink_is_skipped_when_supported() {
        let base = std::env::temp_dir().join(format!("wt-sym-{}", uuid::Uuid::new_v4()));
        let data_dir = base.join("data");
        let covers = data_dir.join("covers");
        let music = base.join("music");
        let outside = base.join("outside");
        std::fs::create_dir_all(&covers).unwrap();
        std::fs::create_dir_all(&music).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        let target = outside.join("linked.wav");
        write_wav(&target, "linked");
        let link = music.join("linked.wav");

        #[cfg(windows)]
        let created = std::os::windows::fs::symlink_file(&target, &link).is_ok();
        #[cfg(not(windows))]
        let created = std::os::unix::fs::symlink(&target, &link).is_ok();

        if created {
            let cancel = AtomicBool::new(false);
            let plan = scan_folders_blocking(
                std::slice::from_ref(&music),
                &data_dir,
                &covers,
                &HashMap::new(),
                &HashMap::new(),
                &Library::default(),
                &cancel,
                |_, _, _| {},
            );
            assert!(
                plan.new_files.is_empty(),
                "symlinked audio file must be skipped"
            );
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
