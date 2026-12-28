//! The thread-safe store handle.
//!
//! `update()` only swaps the in-memory value and wakes a background writer; serialization, fsync
//! and rename happen on that thread, at most once per [`DEBOUNCE`] no matter how many updates
//! arrive. The in-memory value is authoritative. `flush()` writes synchronously (used on exit and
//! by tests). A store whose file could not be read is *read-only*: it shows defaults, refuses
//! every update with [`StoreError::ReadOnly`] and never touches the file.
use super::persist;
use super::versioned::{self, LoadReport, StoreError, Versioned};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, AtomicU8, Ordering},
        Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError,
    },
    thread::JoinHandle,
    time::Duration,
};

/// Updates arriving within this window are written together.
pub const DEBOUNCE: Duration = Duration::from_millis(300);
const RETRY_AFTER_FAILURE: Duration = Duration::from_secs(3);

const NORMAL: u8 = 0;
const READ_ONLY: u8 = 1;
const HALTED: u8 = 2;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Lock order: persistence gate, then a store's state/scheduler/IO locks.
/// Backup restore holds this across its disk commit and in-memory replacement.
pub(crate) fn persistence_gate() -> &'static Mutex<()> {
    static GATE: OnceLock<Mutex<()>> = OnceLock::new();
    GATE.get_or_init(|| Mutex::new(()))
}

pub(crate) fn lock_persistence() -> MutexGuard<'static, ()> {
    lock(persistence_gate())
}

#[derive(Default)]
struct Sched {
    dirty: bool,
    stop: bool,
    started: bool,
}

#[derive(Default)]
struct Io {
    written_gen: u64,
    /// Last bytes written per file (empty = removed), to skip files whose content did not change.
    last: HashMap<&'static str, Vec<u8>>,
    failed: bool,
}

struct Inner<T: Versioned> {
    dir: PathBuf,
    state: Mutex<Arc<T>>,
    report: Mutex<LoadReport>,
    mode: AtomicU8,
    generation: AtomicU64,
    sched: Mutex<Sched>,
    wake: Condvar,
    io: Mutex<Io>,
}

pub struct Store<T: Versioned> {
    inner: Arc<Inner<T>>,
    writer: Mutex<Option<JoinHandle<()>>>,
}

impl<T: Versioned> Store<T> {
    pub fn open(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        let (value, report) = versioned::load::<T>(&dir);
        let mode = if report.read_only { READ_ONLY } else { NORMAL };
        Self {
            inner: Arc::new(Inner {
                dir,
                state: Mutex::new(Arc::new(value)),
                report: Mutex::new(report),
                mode: AtomicU8::new(mode),
                generation: AtomicU64::new(0),
                sched: Mutex::default(),
                wake: Condvar::new(),
                io: Mutex::default(),
            }),
            writer: Mutex::new(None),
        }
    }

    pub fn report(&self) -> LoadReport {
        lock(&self.inner.report).clone()
    }

    /// Current value; clone-free snapshot that stays valid while others update.
    pub fn get(&self) -> Arc<T> {
        lock(&self.inner.state).clone()
    }

    /// The file could not be read: changes are refused and nothing is written.
    pub fn is_read_only(&self) -> bool {
        self.inner.mode.load(Ordering::SeqCst) == READ_ONLY
    }

    /// Replace the value with `f(current)` and return the new snapshot. The write happens soon
    /// on the background thread; the in-memory value is updated even if a write later fails (a
    /// failed earlier write is reported here until one succeeds). Read-only stores refuse.
    ///
    /// Note (D06): `Ok` means the in-memory mutation was **accepted and scheduled** — NOT yet
    /// durably committed on disk. Callers needing durable confirmation should use
    /// [`Self::update_with_gen`] paired with [`Self::wait_for_commit`].
    pub fn update(&self, f: impl FnOnce(&T) -> T) -> Result<Arc<T>, StoreError> {
        self.update_with_gen(f).map(|(snap, _)| snap)
    }

    /// Replace the value with `f(current)` and return `(snapshot, mutation_gen)` so callers can
    /// correlate asynchronous durable-commit acknowledgements accurately (D06).
    pub fn update_with_gen(&self, f: impl FnOnce(&T) -> T) -> Result<(Arc<T>, u64), StoreError> {
        let _gate = lock_persistence();
        self.update_locked_with_gen(f)
    }

    /// Caller holds the process-wide persistence gate.
    #[cfg(test)]
    pub(crate) fn update_locked(&self, f: impl FnOnce(&T) -> T) -> Result<Arc<T>, StoreError> {
        self.update_locked_with_gen(f).map(|(snap, _)| snap)
    }

    /// Caller holds the process-wide persistence gate.
    pub(crate) fn update_locked_with_gen(
        &self,
        f: impl FnOnce(&T) -> T,
    ) -> Result<(Arc<T>, u64), StoreError> {
        match self.inner.mode.load(Ordering::SeqCst) {
            READ_ONLY => return Err(StoreError::ReadOnly),
            HALTED => return Ok((self.get(), self.inner.generation.load(Ordering::SeqCst))),
            _ => {}
        }
        let (next, gen) = {
            let mut guard = lock(&self.inner.state);
            let next = Arc::new(f(&guard).sanitize());
            *guard = next.clone();
            let gen = self.inner.generation.fetch_add(1, Ordering::SeqCst) + 1;
            (next, gen)
        };
        self.schedule();
        if lock(&self.inner.io).failed {
            return Err(StoreError::Write("previous save failed".into()));
        }
        Ok((next, gen))
    }

    /// Current persistence status: `(latest_gen, written_gen, last_write_failed)`.
    #[cfg(test)]
    pub fn persist_status(&self) -> (u64, u64, bool) {
        let io = lock(&self.inner.io);
        (
            self.inner.generation.load(Ordering::SeqCst),
            io.written_gen,
            io.failed,
        )
    }

    /// Flush synchronously until `target_gen` is durably written to disk (or fails).
    /// Returns the committed `written_gen` (`>= target_gen`) only when disk commit succeeds (D06).
    /// Always run this off the UI thread (e.g. via `tokio::task::spawn_blocking`).
    pub fn wait_for_commit(&self, target_gen: u64) -> Result<u64, StoreError> {
        let _gate = lock_persistence();
        {
            let io = lock(&self.inner.io);
            if io.written_gen >= target_gen && !io.failed {
                return Ok(io.written_gen);
            }
        }
        self.flush_locked()?;
        let io = lock(&self.inner.io);
        if io.failed {
            return Err(StoreError::Write("save failed".into()));
        }
        if io.written_gen >= target_gen {
            Ok(io.written_gen)
        } else {
            Err(StoreError::Write("commit generation not reached".into()))
        }
    }

    fn schedule(&self) {
        {
            let mut s = lock(&self.inner.sched);
            s.dirty = true;
            if s.stop {
                return;
            }
            if !s.started {
                s.started = true;
                let inner = self.inner.clone();
                let handle = std::thread::Builder::new()
                    .name("whytify-store-writer".into())
                    .spawn(move || inner.writer_loop());
                *lock(&self.writer) = handle.ok();
            }
        }
        self.inner.wake.notify_all();
    }

    /// Publish a value that has already been durably committed to disk (e.g. by `backup_tx`).
    /// Updates both in-memory state and the writer's `last` byte cache, advances `written_gen`,
    /// clears any stale dirty flag or prior IO failure, and preserves all subsequent mutations.
    /// Caller holds the process-wide persistence gate.
    pub(crate) fn replace_committed_locked(
        &self,
        value: T,
        committed: &[(&'static str, Option<Vec<u8>>)],
    ) -> Result<Arc<T>, StoreError> {
        match self.inner.mode.load(Ordering::SeqCst) {
            READ_ONLY => return Err(StoreError::ReadOnly),
            HALTED => return Ok(self.get()),
            _ => {}
        }
        let next = Arc::new(value.sanitize());
        let gen = {
            let mut state = lock(&self.inner.state);
            let mut io = lock(&self.inner.io);
            let mut sched = lock(&self.inner.sched);
            *state = next.clone();
            let gen = self.inner.generation.fetch_add(1, Ordering::SeqCst) + 1;
            io.last.clear();
            for (name, bytes) in committed {
                io.last.insert(*name, bytes.clone().unwrap_or_default());
            }
            io.written_gen = gen;
            io.failed = false;
            sched.dirty = false;
            gen
        };
        let _ = gen;
        Ok(next)
    }

    /// Write pending changes now, on the calling thread.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn flush(&self) -> Result<(), StoreError> {
        let _gate = lock_persistence();
        self.flush_locked()
    }

    /// Caller holds the process-wide persistence gate.
    pub(crate) fn flush_locked(&self) -> Result<(), StoreError> {
        self.inner.write_now()
    }

    /// If the store is read-only because the file was unreadable, try loading it again (the
    /// antivirus scan may be over). Returns true when the store is writable afterwards.
    pub fn try_recover(&self) -> bool {
        let _gate = lock_persistence();
        if !self.is_read_only() {
            return true;
        }
        let (value, report) = versioned::load::<T>(&self.inner.dir);
        if report.read_only {
            return false;
        }
        *lock(&self.inner.state) = Arc::new(value);
        *lock(&self.inner.report) = report;
        self.inner.mode.store(NORMAL, Ordering::SeqCst);
        true
    }

    /// Stop the writer, drop the in-memory data and refuse to ever write again (used by "delete
    /// all my data" so nothing resurrects the files).
    pub fn halt(&self) {
        {
            let _gate = lock_persistence();
            self.inner.mode.store(HALTED, Ordering::SeqCst);
        }
        self.stop_writer();
        let _gate = lock_persistence();
        *lock(&self.inner.state) = Arc::new(T::default().sanitize());
    }

    fn stop_writer(&self) {
        lock(&self.inner.sched).stop = true;
        self.inner.wake.notify_all();
        if let Some(h) = lock(&self.writer).take() {
            let _ = h.join();
        }
    }
}

impl<T: Versioned> Drop for Store<T> {
    fn drop(&mut self) {
        self.stop_writer();
        let _gate = lock_persistence();
        let _ = self.inner.write_now();
    }
}

impl<T: Versioned> Inner<T> {
    fn writer_loop(&self) {
        let mut sched = lock(&self.sched);
        loop {
            while !sched.dirty && !sched.stop {
                sched = self
                    .wake
                    .wait(sched)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            if sched.stop {
                return;
            }
            // Let a burst of updates settle; `stop` cuts the wait short.
            let (guard, _) = self
                .wake
                .wait_timeout_while(sched, DEBOUNCE, |s| !s.stop)
                .unwrap_or_else(PoisonError::into_inner);
            sched = guard;
            if sched.stop {
                return;
            }
            sched.dirty = false;
            drop(sched);
            let failed = {
                let _gate = lock_persistence();
                self.write_now().is_err()
            };
            sched = lock(&self.sched);
            if failed && !sched.stop {
                sched.dirty = true;
                let (guard, _) = self
                    .wake
                    .wait_timeout_while(sched, RETRY_AFTER_FAILURE, |s| !s.stop)
                    .unwrap_or_else(PoisonError::into_inner);
                sched = guard;
            }
        }
    }

    /// Serialize the latest value and write the files whose content changed.
    fn write_now(&self) -> Result<(), StoreError> {
        let mut io = lock(&self.io);
        match self.mode.load(Ordering::SeqCst) {
            READ_ONLY => return Err(StoreError::ReadOnly),
            HALTED => return Ok(()),
            _ => {}
        }
        let (value, generation) = {
            let state = lock(&self.state);
            (state.clone(), self.generation.load(Ordering::SeqCst))
        };
        if io.written_gen == generation {
            return Ok(());
        }
        let result = self.write_files(&mut io, &value);
        io.failed = result.is_err();
        if result.is_ok() {
            io.written_gen = generation;
        }
        result
    }

    fn write_files(&self, io: &mut Io, value: &T) -> Result<(), StoreError> {
        let mut files: Vec<(&'static str, Option<Vec<u8>>)> = Vec::new();
        // Sidecars first: a crash in between must not lose data that moved out of the main file.
        for car in value.sidecars() {
            let bytes = match car.value {
                Some(v) => {
                    Some(serde_json::to_vec(&v).map_err(|e| StoreError::Serialize(e.to_string()))?)
                }
                None => None,
            };
            files.push((car.file, bytes));
        }
        files.push((T::FILE, Some(versioned::encode(value)?)));
        for (name, bytes) in files {
            let unchanged = match &bytes {
                Some(b) => io.last.get(name) == Some(b),
                None => io.last.get(name).is_some_and(Vec::is_empty),
            };
            if unchanged {
                continue;
            }
            match &bytes {
                Some(b) => persist::write_atomic(&self.dir, name, b)
                    .map_err(|e| StoreError::Write(e.to_string()))?,
                None => match std::fs::remove_file(self.dir.join(name)) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(StoreError::Write(e.to_string())),
                },
            }
            io.last.insert(name, bytes.unwrap_or_default());
        }
        Ok(())
    }
}

#[cfg(test)]
mod d06_tests {
    use super::*;
    use crate::store::Settings;

    fn temp_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("ow-d06-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn d06_generation_commit_acks_reopen_and_rejects_write_failure() {
        let dir = temp_dir();
        let store: Store<Settings> = Store::open(&dir);
        let (_, g1) = store
            .update_with_gen(|s| {
                let mut n = s.clone();
                n.accent = "pink".into();
                n
            })
            .expect("accepted");
        assert_eq!(g1, 1);
        let committed = store.wait_for_commit(g1).expect("committed");
        assert!(committed >= g1);
        let (cur, written, failed) = store.persist_status();
        assert_eq!((cur, written, failed), (1, 1, false));

        // Reopen from disk confirms durable commit.
        let reopened: Store<Settings> = Store::open(&dir);
        assert_eq!(reopened.get().accent, "pink");

        // Concurrent/superseded updates advance generations monotonically.
        let (_, g2) = store
            .update_with_gen(|s| {
                let mut n = s.clone();
                n.accent = "teal".into();
                n
            })
            .expect("g2");
        let (_, g3) = store
            .update_with_gen(|s| {
                let mut n = s.clone();
                n.accent = "blue".into();
                n
            })
            .expect("g3");
        assert!(g3 > g2);
        assert!(store.wait_for_commit(g3).expect("g3 commit") >= g3);

        // Force a disk write failure by placing a directory at settings.json (rename fails on Win/POSIX).
        let _ = std::fs::remove_file(dir.join("settings.json"));
        std::fs::create_dir_all(dir.join("settings.json")).unwrap();
        let (_, g4) = store
            .update_with_gen(|s| {
                let mut n = s.clone();
                n.accent = "orange".into();
                n
            })
            .expect("scheduled");
        assert!(store.wait_for_commit(g4).is_err());
        assert!(store.persist_status().2, "failed flag must stay true");

        // Remove blocker and retry succeeds cleanly.
        std::fs::remove_dir_all(dir.join("settings.json")).unwrap();
        let retry_gen = store.wait_for_commit(g4).expect("retry succeeds");
        assert!(retry_gen >= g4);
        assert!(!store.persist_status().2);
        let reopened_final: Store<Settings> = Store::open(&dir);
        assert_eq!(reopened_final.get().accent, "orange");
        drop(store);
        drop(reopened);
        drop(reopened_final);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
