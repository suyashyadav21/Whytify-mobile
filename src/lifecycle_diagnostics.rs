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

/// Fixed diagnostic-only rendering experiment modes (R7.3N: A, C, E, E+C, H).
/// In-memory only: never persisted, resets to `A` on every fresh process startup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PerfExperiment {
    /// Corrected control (unkeyed Outlet, original chrome blur).
    A = 0,
    /// Unkeyed Outlet, chrome `backdrop-filter: none` (existing translucent backgrounds).
    C = 1,
    /// Restored keyed Outlet (`key: active.key()`), original chrome blur.
    E = 2,
    /// Restored keyed Outlet + chrome `backdrop-filter: none`.
    EC = 3,
    /// Refined hybrid glass chrome (theme-token tint + hairline edge, no live blur), unkeyed Outlet.
    H = 4,
}

impl PerfExperiment {
    pub const ALL: [Self; 5] = [Self::A, Self::C, Self::E, Self::EC, Self::H];

    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Self {
        match code {
            1 => Self::C,
            2 => Self::E,
            3 => Self::EC,
            4 => Self::H,
            _ => Self::A,
        }
    }

    pub const fn keyed_outlet(self) -> bool {
        matches!(self, Self::E | Self::EC)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::A => "A — Control (unkeyed + blur)",
            Self::C => "C — Unkeyed, no chrome blur",
            Self::E => "E — Keyed Outlet + blur",
            Self::EC => "E+C — Keyed Outlet, no blur",
            Self::H => "H — Hybrid glass (no blur)",
        }
    }
}

static DIAG_EXP_MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub static DIAG_EXP_SIGNAL: GlobalSignal<u8> = Signal::global(|| 0);

pub fn experiment_mode() -> PerfExperiment {
    PerfExperiment::from_code(DIAG_EXP_MODE.load(Ordering::Acquire))
}

pub fn set_experiment_mode(mode: PerfExperiment) {
    let code = mode.code();
    DIAG_EXP_MODE.store(code, Ordering::Release);
    *DIAG_EXP_SIGNAL.write() = code;
    event("diag_exp", 0, u64::from(code));
    crate::ui::dom::apply(crate::ui::dom::Update::DiagExp { mode: code });
}

/// Re-emit the authoritative in-memory mode (e.g. after WebView document recreation).
pub fn replay_experiment_mode() {
    let code = experiment_mode().code();
    crate::ui::dom::apply(crate::ui::dom::Update::DiagExp { mode: code });
}

pub fn reset_experiment_mode() {
    set_experiment_mode(PerfExperiment::A);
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

    #[test]
    fn diag_experiment_defaults_to_a_cycles_and_resets_without_persistence() {
        DIAG_EXP_MODE.store(0, Ordering::Release);
        assert_eq!(experiment_mode(), PerfExperiment::A);
        assert!(!PerfExperiment::A.keyed_outlet());
        assert!(!PerfExperiment::C.keyed_outlet());
        assert!(PerfExperiment::E.keyed_outlet());
        assert!(PerfExperiment::EC.keyed_outlet());
        assert!(!PerfExperiment::H.keyed_outlet());
        assert_eq!(PerfExperiment::from_code(99), PerfExperiment::A);
        for mode in [
            PerfExperiment::C,
            PerfExperiment::E,
            PerfExperiment::EC,
            PerfExperiment::H,
            PerfExperiment::A,
        ] {
            let json =
                serde_json::to_string(&crate::ui::dom::Update::DiagExp { mode: mode.code() })
                    .expect("serialize diag_exp");
            assert!(json.contains("\"op\":\"diag_exp\""));
            assert!(json.contains(&format!("\"mode\":{}", mode.code())));
            DIAG_EXP_MODE.store(mode.code(), Ordering::Release);
            assert_eq!(experiment_mode(), mode);
        }
        DIAG_EXP_MODE.store(PerfExperiment::EC.code(), Ordering::Release);
        DIAG_EXP_MODE.store(0, Ordering::Release);
        assert_eq!(experiment_mode(), PerfExperiment::A);
    }
}
