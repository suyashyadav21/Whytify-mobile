//! Opt-in, bounded, metadata-free lifecycle diagnostics.
use dioxus::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::OnceLock;
use std::time::Instant;

pub static RENDER_REVISION: GlobalSignal<u64> = Signal::global(|| 0);

const LIMIT: u64 = 2048;
static EVENTS: AtomicU64 = AtomicU64::new(0);
static REVISIONS: AtomicU64 = AtomicU64::new(0);
static LOGGER: OnceLock<SyncSender<String>> = OnceLock::new();

#[cfg(target_os = "android")]
#[link(name = "log")]
extern "C" {
    fn __android_log_write(
        priority: std::ffi::c_int,
        tag: *const std::ffi::c_char,
        text: *const std::ffi::c_char,
    ) -> std::ffi::c_int;
}

fn write_event(line: &str) {
    #[cfg(target_os = "android")]
    if let Ok(text) = std::ffi::CString::new(line) {
        // Android log priority INFO; the fixed tag and numeric-only fields carry no metadata.
        unsafe {
            __android_log_write(4, c"R7DiagRust".as_ptr(), text.as_ptr());
        }
    }
    #[cfg(not(target_os = "android"))]
    eprintln!("{line}");
}

fn reserve(counter: &AtomicU64, limit: u64) -> Option<u64> {
    counter
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            (n < limit).then_some(n + 1)
        })
        .ok()
        .map(|n| n + 1)
}

pub fn revision() -> u64 {
    REVISIONS.fetch_add(1, Ordering::Relaxed) + 1
}

#[cfg(any(target_os = "android", test))]
pub fn important_change(
    before: &crate::player::state::PlaybackSnapshot,
    after: &crate::player::state::PlaybackSnapshot,
) -> bool {
    before.status != after.status || before.now_playing != after.now_playing
}

pub fn event(kind: &'static str, revision: u64, generation: u64) {
    event_with_native_sequence(kind, revision, generation, 0);
}

pub fn event_with_native_sequence(
    kind: &'static str,
    revision: u64,
    generation: u64,
    native_sequence: u64,
) {
    static START: OnceLock<Instant> = OnceLock::new();
    if let Some(seq) = reserve(&EVENTS, LIMIT) {
        let elapsed = START.get_or_init(Instant::now).elapsed().as_millis();
        let sender = LOGGER.get_or_init(|| {
            let (tx, rx) = sync_channel::<String>(256);
            let _ = std::thread::Builder::new()
                .name("whytify-diag".into())
                .spawn(move || {
                    while let Ok(line) = rx.recv() {
                        write_event(&line);
                    }
                });
            tx
        });
        let _ = sender.try_send(format!(
            "R7DIAG seq={seq} mono_ms={elapsed} kind={kind} rev={revision} gen={generation} native_seq={native_sequence}"
        ));
    }
}

#[cfg(any(target_os = "android", test))]
pub struct TaskGuard;
#[cfg(any(target_os = "android", test))]
impl TaskGuard {
    pub fn new() -> Self {
        event("consumer_start", 0, 0);
        Self
    }
}
#[cfg(any(target_os = "android", test))]
impl Drop for TaskGuard {
    fn drop(&mut self) {
        event("consumer_drop", 0, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn budget_is_bounded_and_monotonic() {
        let counter = AtomicU64::new(0);
        assert_eq!(reserve(&counter, 2), Some(1));
        assert_eq!(reserve(&counter, 2), Some(2));
        assert_eq!(reserve(&counter, 2), None);
        assert_eq!(counter.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn consumer_guard_records_start_and_drop() {
        let before = EVENTS.load(Ordering::Relaxed);
        {
            let _guard = TaskGuard::new();
        }
        assert!(EVENTS.load(Ordering::Relaxed) >= before + 2);
    }

    #[test]
    fn position_ticks_do_not_advance_diagnostic_revision() {
        use crate::player::state::{PlaybackSnapshot, Status};
        let before = PlaybackSnapshot::default();
        let mut after = before.clone();
        after.position = 4.0;
        assert!(!important_change(&before, &after));
        after.status = Status::Playing;
        assert!(important_change(&before, &after));
    }
}
