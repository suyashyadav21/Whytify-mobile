//! Toasts: `ToastHost {}` once in the app root, `toast("text")` from anywhere.
//!
//! Success and informational notices close after 3 seconds. Warnings and noncritical errors
//! stay for 6 seconds; critical notices stay until dismissed. A single host timer manages all
//! visible notices, and epochs prevent an old timer from closing a refreshed notice.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant, SystemTime},
};

use dioxus::prelude::*;

use super::icon::Icon;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ToastKind {
    #[default]
    Info,
    Success,
    Warning,
    Error,
    Critical,
}

#[derive(Clone, PartialEq, Debug)]
pub struct ToastItem {
    pub id: u64,
    pub kind: ToastKind,
    pub text: String,
    pub count: usize,
    pub epoch: u64,
    /// `None` marks a critical notification that waits for acknowledgement.
    pub remaining_ms: Option<u64>,
}

pub const MAX_VISIBLE: usize = 3;

/// Default auto-dismiss duration. Critical notices have no timer.
pub fn lifetime(kind: ToastKind) -> Option<Duration> {
    match kind {
        ToastKind::Info | ToastKind::Success => Some(Duration::from_secs(3)),
        ToastKind::Warning | ToastKind::Error => Some(Duration::from_secs(6)),
        ToastKind::Critical => None,
    }
}

/// Queue state for merging and stale-timer-safe expiration.
#[derive(Clone, Debug, Default)]
pub struct ToastQueue {
    pub items: Vec<ToastItem>,
    next_id: u64,
    next_epoch: u64,
}

/// Normalizes a toast message for deduplication so `"\"Track\": <error>"` and `"<error>"`
/// collapse into a single notification category instead of stacking duplicates.
fn notice_dedup_key(text: &str) -> &str {
    let trimmed = text.trim();
    if trimmed.starts_with('"') {
        if let Some(idx) = trimmed.find("\": ") {
            let body = trimmed[idx + 3..].trim();
            if !body.is_empty() {
                return body;
            }
        }
    }
    trimmed
}

impl ToastQueue {
    pub fn push(&mut self, kind: ToastKind, text: impl Into<String>) {
        let text = text.into();
        let key = notice_dedup_key(&text);
        self.next_epoch = self.next_epoch.wrapping_add(1).max(1);
        let epoch = self.next_epoch;
        let ttl_ms = lifetime(kind).map(|d| d.as_millis() as u64);
        if let Some(existing) = self
            .items
            .iter_mut()
            .find(|item| item.kind == kind && notice_dedup_key(&item.text) == key)
        {
            existing.text = text;
            existing.count += 1;
            existing.epoch = epoch;
            existing.remaining_ms = ttl_ms;
            return;
        }

        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.items.push(ToastItem {
            id: self.next_id,
            kind,
            text,
            count: 1,
            epoch,
            remaining_ms: ttl_ms,
        });
        while self.items.len() > MAX_VISIBLE {
            // Keep actionable notices visible. If all existing notices are critical, a new
            // critical notice may exceed the soft cap; a transient one is discarded instead.
            if let Some(index) = self
                .items
                .iter()
                .position(|item| item.kind != ToastKind::Critical)
            {
                self.items.remove(index);
            } else if kind != ToastKind::Critical {
                self.items.pop();
                break;
            } else {
                break;
            }
        }
    }

    pub fn dismiss(&mut self, id: u64) {
        self.items.retain(|item| item.id != id);
    }

    /// Remove a timed notice only if it still has the epoch the timer observed.
    pub fn expire(&mut self, id: u64, epoch: u64) -> bool {
        let Some(index) = self
            .items
            .iter()
            .position(|item| item.id == id && item.epoch == epoch && item.remaining_ms.is_some())
        else {
            return false;
        };
        self.items.remove(index);
        true
    }

    /// Advance timers in pure tests. The runtime host keeps its timer state locally so this does
    /// not cause a UI signal write on every clock tick.
    #[cfg(test)]
    pub fn tick(&mut self, elapsed_ms: u64, paused_ids: &[u64]) {
        for item in &mut self.items {
            if !paused_ids.contains(&item.id) {
                if let Some(remaining) = &mut item.remaining_ms {
                    *remaining = remaining.saturating_sub(elapsed_ms);
                }
            }
        }
        self.items
            .retain(|item| item.remaining_ms.is_none_or(|remaining| remaining > 0));
    }
}

static TOASTS: GlobalSignal<ToastQueue> = Signal::global(ToastQueue::default);
static PAUSED_TOASTS: GlobalSignal<HashSet<u64>> = Signal::global(HashSet::new);

pub fn toast_kind(kind: ToastKind, text: impl Into<String>) {
    TOASTS.with_mut(|queue| queue.push(kind, text));
}

pub fn toast(text: impl Into<String>) {
    toast_kind(ToastKind::Info, text);
}

pub fn toast_success(text: impl Into<String>) {
    toast_kind(ToastKind::Success, text);
}

#[allow(dead_code)] // Used by Android scan and picker flows; desktop has no local scan action.
pub fn toast_warning(text: impl Into<String>) {
    toast_kind(ToastKind::Warning, text);
}

pub fn toast_error(text: impl Into<String>) {
    toast_kind(ToastKind::Error, text);
}

#[allow(dead_code)] // Reserved for actionable failures that require acknowledgement.
pub fn toast_critical(text: impl Into<String>) {
    toast_kind(ToastKind::Critical, text);
}

fn dismiss(id: u64) {
    TOASTS.with_mut(|queue| queue.dismiss(id));
    PAUSED_TOASTS.with_mut(|paused| {
        paused.remove(&id);
    });
}

fn set_paused(id: u64, is_paused: bool) {
    PAUSED_TOASTS.with_mut(|paused| {
        if is_paused {
            paused.insert(id);
        } else {
            paused.remove(&id);
        }
    });
}

const TICK: Duration = Duration::from_millis(100);

#[derive(Clone, Copy)]
struct ToastTimer {
    epoch: u64,
    remaining: Duration,
}

fn should_advance_timer(
    window_visible: bool,
    paused: bool,
    window_visibility_supported: bool,
) -> bool {
    (!window_visibility_supported || window_visible) && !paused
}

/// Computes elapsed time across normal ticks and device suspend.
/// `CLOCK_MONOTONIC` (`Instant`) pauses during Android deep sleep, whereas `SystemTime` advances.
/// Taking the maximum handles suspend safely while falling back to monotonic time if the wall
/// clock jumps backwards.
fn suspend_aware_elapsed(
    last_mono: Instant,
    now_mono: Instant,
    last_wall: SystemTime,
    now_wall: SystemTime,
) -> Duration {
    let mono = now_mono.saturating_duration_since(last_mono);
    let wall = now_wall.duration_since(last_wall).unwrap_or(Duration::ZERO);
    mono.max(wall)
}

impl ToastTimer {
    fn advance(&mut self, epoch: u64, lifetime: Duration, elapsed: Duration, should_count: bool) {
        if self.epoch != epoch {
            *self = Self {
                epoch,
                remaining: lifetime,
            };
        } else if should_count {
            self.remaining = self.remaining.saturating_sub(elapsed);
        }
    }
}

#[component]
fn ToastView(item: ToastItem) -> Element {
    let id = item.id;
    let (icon, tone, role) = match item.kind {
        ToastKind::Info => ("info", "text-info", "status"),
        ToastKind::Success => ("circle-check", "text-success", "status"),
        ToastKind::Warning => ("circle-alert", "text-info", "status"),
        ToastKind::Error | ToastKind::Critical => ("circle-alert", "text-danger-text", "alert"),
    };
    let display = if item.count > 1 {
        format!("{} (×{})", item.text, item.count)
    } else {
        item.text.clone()
    };
    rsx! {
        div {
            role,
            onmouseenter: move |_| set_paused(id, true),
            onmouseleave: move |_| set_paused(id, false),
            onfocusin: move |_| set_paused(id, true),
            onfocusout: move |_| set_paused(id, false),
            class: if cfg!(target_os = "android") {
                "ow-toast-in pointer-events-none ow-glass flex w-full max-w-[360px] items-start gap-2 overflow-hidden rounded-lg py-3 pl-4 pr-2"
            } else {
                "ow-toast-in pointer-events-auto ow-glass flex w-[360px] max-w-full items-start gap-3 overflow-hidden rounded-lg py-3 pl-4 pr-2"
            },
            Icon { name: icon, size: 20, class: "mt-0.5 flex-none {tone}" }
            p { class: "min-w-0 flex-1 break-words [overflow-wrap:anywhere] py-0.5 text-sm text-fg", "{display}" }
            button {
                r#type: "button",
                "aria-label": crate::i18n::t("common.close"),
                class: if cfg!(target_os = "android") {
                    "pointer-events-auto flex h-12 w-12 flex-none items-center justify-center rounded-full text-muted hover:bg-hover hover:text-fg"
                } else {
                    "pointer-events-auto flex h-9 w-9 flex-none items-center justify-center rounded-full text-muted hover:bg-hover hover:text-fg"
                },
                onclick: move |_| dismiss(id),
                Icon { name: "x", size: 16 }
            }
        }
    }
}

/// Renders the stack at bottom-right. Mount once near the root; this owns the single timer task.
#[component]
pub fn ToastHost() -> Element {
    #[cfg(not(target_os = "android"))]
    let win = try_consume_context::<dioxus::desktop::DesktopContext>();

    use_future(move || {
        #[cfg(not(target_os = "android"))]
        let win = win.clone();
        async move {
            let mut timers = HashMap::<u64, ToastTimer>::new();
            let mut last_tick = Instant::now();
            let mut last_wall = SystemTime::now();
            loop {
                tokio::time::sleep(TICK).await;
                let now = Instant::now();
                let now_wall = SystemTime::now();
                let elapsed = suspend_aware_elapsed(last_tick, now, last_wall, now_wall);
                last_tick = now;
                last_wall = now_wall;
                let items: Vec<_> = TOASTS
                    .peek()
                    .items
                    .iter()
                    .map(|item| (item.id, item.kind, item.epoch))
                    .collect();
                let visible_ids: HashSet<_> = items.iter().map(|(id, _, _)| *id).collect();
                let paused = PAUSED_TOASTS.peek().clone();
                #[cfg(target_os = "android")]
                let window_visible = true;
                #[cfg(not(target_os = "android"))]
                let window_visible = win
                    .as_ref()
                    .is_none_or(|window| window.is_visible() && !window.is_minimized());

                timers.retain(|id, _| visible_ids.contains(id));
                for &(id, kind, epoch) in &items {
                    let Some(lifetime) = lifetime(kind) else {
                        timers.remove(&id);
                        continue;
                    };
                    let timer = timers.entry(id).or_insert(ToastTimer {
                        epoch,
                        remaining: lifetime,
                    });
                    timer.advance(
                        epoch,
                        lifetime,
                        elapsed,
                        should_advance_timer(
                            window_visible,
                            paused.contains(&id),
                            !cfg!(target_os = "android"),
                        ),
                    );
                }

                let expired: Vec<_> = timers
                    .iter()
                    .filter(|(_, timer)| timer.remaining.is_zero())
                    .map(|(id, timer)| (*id, timer.epoch))
                    .collect();
                if !expired.is_empty() {
                    TOASTS.with_mut(|queue| {
                        for (id, epoch) in expired {
                            queue.expire(id, epoch);
                        }
                    });
                }
                if PAUSED_TOASTS
                    .peek()
                    .iter()
                    .any(|id| !visible_ids.contains(id))
                {
                    PAUSED_TOASTS.with_mut(|paused| paused.retain(|id| visible_ids.contains(id)));
                }
            }
        }
    });

    let queue = TOASTS.read();
    rsx! {
        div {
            class: if cfg!(target_os = "android") {
                "ow-mobile-toast-host pointer-events-none fixed z-50 flex flex-col gap-2"
            } else {
                "pointer-events-none fixed bottom-24 right-6 z-50 flex flex-col gap-2"
            },
            for item in queue.items.iter() {
                ToastView { key: "{item.id}", item: item.clone() }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transient_lifetimes_and_sticky_critical_notices_are_correct() {
        assert_eq!(lifetime(ToastKind::Info), Some(Duration::from_secs(3)));
        assert_eq!(lifetime(ToastKind::Success), Some(Duration::from_secs(3)));
        assert_eq!(lifetime(ToastKind::Warning), Some(Duration::from_secs(6)));
        assert_eq!(lifetime(ToastKind::Error), Some(Duration::from_secs(6)));
        assert_eq!(lifetime(ToastKind::Critical), None);

        let mut queue = ToastQueue::default();
        queue.push(ToastKind::Critical, "Permission required");
        queue.tick(60_000, &[]);
        assert_eq!(queue.items.len(), 1);
        assert_eq!(queue.items[0].remaining_ms, None);
    }

    #[test]
    fn duplicate_notice_refreshes_epoch_and_stale_timer_cannot_dismiss_it() {
        let mut queue = ToastQueue::default();
        queue.push(ToastKind::Success, "6 songs added");
        let id = queue.items[0].id;
        let old_epoch = queue.items[0].epoch;
        queue.push(ToastKind::Success, "6 songs added");
        let new_epoch = queue.items[0].epoch;

        assert_eq!(queue.items[0].count, 2);
        assert_ne!(new_epoch, old_epoch);
        assert!(!queue.expire(id, old_epoch));
        assert_eq!(queue.items.len(), 1);
        assert_eq!(queue.items[0].remaining_ms, Some(3_000));
        assert!(queue.expire(id, new_epoch));
        assert!(queue.items.is_empty());
    }

    #[test]
    fn queue_caps_transient_notices_but_preserves_critical_notices_and_manual_dismissal() {
        let mut queue = ToastQueue::default();
        queue.push(ToastKind::Critical, "Action needed");
        let critical_id = queue.items[0].id;
        queue.push(ToastKind::Success, "Saved");
        queue.push(ToastKind::Info, "Updated");
        queue.push(ToastKind::Error, "Network error");
        assert_eq!(queue.items.len(), MAX_VISIBLE);
        assert!(queue.items.iter().any(|item| item.id == critical_id));
        queue.dismiss(critical_id);
        assert!(!queue.items.iter().any(|item| item.id == critical_id));
    }

    #[test]
    fn timers_pause_for_hover_and_focus() {
        let mut queue = ToastQueue::default();
        queue.push(ToastKind::Success, "Saved");
        let id = queue.items[0].id;
        queue.tick(4_000, &[id]);
        assert_eq!(queue.items[0].remaining_ms, Some(3_000));
        queue.tick(2_000, &[]);
        assert_eq!(queue.items[0].remaining_ms, Some(1_000));
        queue.tick(1_000, &[]);
        assert!(queue.items.is_empty());
    }

    #[test]
    fn host_timer_expires_without_playback_snapshot_updates() {
        let mut timer = ToastTimer {
            epoch: 1,
            remaining: Duration::from_secs(3),
        };

        // Playback status is deliberately not an input to toast time. When the host is
        // foregrounded and the toast has no hover/focus pause, elapsed time always advances.
        for _ in 0..30 {
            timer.advance(1, Duration::from_secs(3), TICK, true);
        }

        assert!(timer.remaining.is_zero());
    }

    #[test]
    fn host_timer_refresh_restarts_the_epoch_and_respects_pause_state() {
        let mut timer = ToastTimer {
            epoch: 1,
            remaining: Duration::from_secs(3),
        };
        timer.advance(1, Duration::from_secs(3), Duration::from_secs(1), false);
        assert_eq!(timer.remaining, Duration::from_secs(3));

        timer.advance(2, Duration::from_secs(3), Duration::from_secs(2), true);
        assert_eq!(timer.remaining, Duration::from_secs(3));

        timer.advance(2, Duration::from_secs(3), Duration::from_secs(3), true);
        assert!(timer.remaining.is_zero());
    }

    #[test]
    fn android_timer_ignores_unsupported_native_window_visibility() {
        assert!(should_advance_timer(false, false, false));
        assert!(!should_advance_timer(false, false, true));
        assert!(!should_advance_timer(true, true, false));
    }

    #[test]
    fn duplicate_notice_merges_track_prefixed_and_plain_error_categories() {
        let mut queue = ToastQueue::default();
        queue.push(
            ToastKind::Error,
            "\"National Treasures\": Could not reach the internet.",
        );
        queue.push(ToastKind::Error, "Could not reach the internet.");
        assert_eq!(queue.items.len(), 1);
        assert_eq!(queue.items[0].count, 2);
        assert_eq!(queue.items[0].remaining_ms, Some(6_000));
    }

    #[test]
    fn suspend_aware_elapsed_advances_across_sleep_and_ignores_backwards_wall_clock() {
        let t0 = Instant::now();
        let w0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        // Simulate 1s monotonic advance while device spent 10s suspended (wall clock +10s).
        let elapsed = suspend_aware_elapsed(
            t0,
            t0 + Duration::from_secs(1),
            w0,
            w0 + Duration::from_secs(10),
        );
        assert_eq!(elapsed, Duration::from_secs(10));

        // Simulate wall clock stepping backwards (NTP adjustment); fall back to monotonic.
        let elapsed_back = suspend_aware_elapsed(
            t0,
            t0 + Duration::from_secs(2),
            w0,
            w0 - Duration::from_secs(30),
        );
        assert_eq!(elapsed_back, Duration::from_secs(2));
    }
}
