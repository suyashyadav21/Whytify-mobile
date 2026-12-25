/// This is a hack to get around the fact that wry is currently not thread safe on android
///
/// We want to acquire this mutex before doing anything with the virtualdom directly
#[cfg(all(target_os = "android", not(feature = "lifecycle-diagnostics")))]
pub fn android_runtime_lock() -> std::sync::MutexGuard<'static, ()> {
    use std::sync::{Mutex, OnceLock};

    static RUNTIME_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

    RUNTIME_LOCK.get_or_init(|| Mutex::new(())).lock().unwrap()
}

#[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
pub mod diag {
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
    use std::sync::OnceLock;
    use std::time::Instant;

    pub const TAG_UNKNOWN: u8 = 0;
    pub const TAG_POLL_CHECK: u8 = 1;
    pub const TAG_POLL_WORK: u8 = 2;
    pub const TAG_POLL_RENDER: u8 = 3;
    pub const TAG_EVENT: u8 = 4;
    pub const TAG_INDEX: u8 = 5;
    pub const TAG_INIT: u8 = 6;
    pub const TAG_HOT_RELOAD: u8 = 7;

    static START: OnceLock<Instant> = OnceLock::new();
    pub static HELD: AtomicBool = AtomicBool::new(false);
    pub static HOLDER_TAG: AtomicU8 = AtomicU8::new(TAG_UNKNOWN);
    pub static LAST_WAIT_ENTER_MS: AtomicU64 = AtomicU64::new(0);
    pub static LAST_ACQUIRED_MS: AtomicU64 = AtomicU64::new(0);
    pub static LAST_RELEASED_MS: AtomicU64 = AtomicU64::new(0);
    pub static LAST_WAIT_US: AtomicU64 = AtomicU64::new(0);
    pub static MAX_WAIT_US: AtomicU64 = AtomicU64::new(0);
    pub static LAST_HOLD_US: AtomicU64 = AtomicU64::new(0);
    pub static MAX_HOLD_US: AtomicU64 = AtomicU64::new(0);
    pub static WAITERS: AtomicU64 = AtomicU64::new(0);

    #[inline]
    pub fn now_ms() -> u64 {
        START.get_or_init(Instant::now).elapsed().as_millis() as u64
    }

    #[inline]
    pub fn update_max(slot: &AtomicU64, value: u64) {
        let mut current = slot.load(Ordering::Relaxed);
        while value > current {
            match slot.compare_exchange_weak(current, value, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => break,
                Err(actual) => current = actual,
            }
        }
    }

    #[derive(Clone, Copy, Debug, Default)]
    pub struct LockDiagSnapshot {
        pub held: bool,
        pub holder_tag: u8,
        pub waiters: u64,
        pub last_wait_enter_ms: u64,
        pub last_acquired_ms: u64,
        pub last_released_ms: u64,
        pub last_wait_us: u64,
        pub max_wait_us: u64,
        pub last_hold_us: u64,
        pub max_hold_us: u64,
    }

    pub fn snapshot() -> LockDiagSnapshot {
        LockDiagSnapshot {
            held: HELD.load(Ordering::Relaxed),
            holder_tag: HOLDER_TAG.load(Ordering::Relaxed),
            waiters: WAITERS.load(Ordering::Relaxed),
            last_wait_enter_ms: LAST_WAIT_ENTER_MS.load(Ordering::Relaxed),
            last_acquired_ms: LAST_ACQUIRED_MS.load(Ordering::Relaxed),
            last_released_ms: LAST_RELEASED_MS.load(Ordering::Relaxed),
            last_wait_us: LAST_WAIT_US.load(Ordering::Relaxed),
            max_wait_us: MAX_WAIT_US.load(Ordering::Relaxed),
            last_hold_us: LAST_HOLD_US.load(Ordering::Relaxed),
            max_hold_us: MAX_HOLD_US.load(Ordering::Relaxed),
        }
    }
}

#[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
pub struct TimedRuntimeGuard {
    _guard: std::sync::MutexGuard<'static, ()>,
    acquired_at: std::time::Instant,
}

#[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
impl Drop for TimedRuntimeGuard {
    fn drop(&mut self) {
        use std::sync::atomic::Ordering;
        let hold_us = self.acquired_at.elapsed().as_micros() as u64;
        diag::LAST_HOLD_US.store(hold_us, Ordering::Relaxed);
        diag::update_max(&diag::MAX_HOLD_US, hold_us);
        diag::LAST_RELEASED_MS.store(diag::now_ms(), Ordering::Relaxed);
        diag::HELD.store(false, Ordering::Relaxed);
    }
}

#[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
pub fn android_runtime_lock_tagged(tag: u8) -> TimedRuntimeGuard {
    use std::sync::{atomic::Ordering, Mutex, OnceLock};

    static RUNTIME_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

    diag::LAST_WAIT_ENTER_MS.store(diag::now_ms(), Ordering::Relaxed);
    diag::WAITERS.fetch_add(1, Ordering::Relaxed);
    let wait_start = std::time::Instant::now();
    let guard = RUNTIME_LOCK.get_or_init(|| Mutex::new(())).lock().unwrap();
    let wait_us = wait_start.elapsed().as_micros() as u64;
    let acquired_at = std::time::Instant::now();
    diag::WAITERS.fetch_sub(1, Ordering::Relaxed);
    diag::LAST_WAIT_US.store(wait_us, Ordering::Relaxed);
    diag::update_max(&diag::MAX_WAIT_US, wait_us);
    diag::LAST_ACQUIRED_MS.store(diag::now_ms(), Ordering::Relaxed);
    diag::HOLDER_TAG.store(tag, Ordering::Relaxed);
    diag::HELD.store(true, Ordering::Relaxed);
    TimedRuntimeGuard {
        _guard: guard,
        acquired_at,
    }
}

#[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
#[allow(dead_code)]
pub fn android_runtime_lock() -> TimedRuntimeGuard {
    android_runtime_lock_tagged(diag::TAG_UNKNOWN)
}
