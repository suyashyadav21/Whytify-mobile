//! Toasts: `ToastHost {}` once in the app root, `toast("text")` from anywhere.
//!
//! ```ignore
//! toast("Kitaplığına eklendi");            // info (5 s)
//! toast_success("120 şarkı eklendi");     // success (4 s)
//! toast_error("Bağlantı kurulamadı.");     // error (8 s)
//! ```
//! All transient toasts auto-dismiss (pausing while hovered or focused). Identical messages
//! merge into a single toast with a repeat count, and the visible stack is capped at 3.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use dioxus::prelude::*;

use super::icon::Icon;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ToastKind {
    #[default]
    Info,
    Success,
    Error,
}

#[derive(Clone, PartialEq, Debug)]
pub struct ToastItem {
    pub id: u64,
    pub kind: ToastKind,
    pub text: String,
    pub count: usize,
    pub epoch: u64,
    pub remaining_ms: u64,
}

pub const MAX_VISIBLE: usize = 3;

/// Default auto-dismiss duration for each toast kind.
pub fn lifetime(kind: ToastKind) -> Duration {
    match kind {
        ToastKind::Success => Duration::from_secs(4),
        ToastKind::Info => Duration::from_secs(5),
        ToastKind::Error => Duration::from_secs(8),
    }
}

/// Pure queue state for merging, capping, and clock-driven expiration (unit-tested).
#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct ToastQueue {
    pub items: Vec<ToastItem>,
    next_id: u64,
    next_epoch: u64,
}

#[allow(dead_code)]
impl ToastQueue {
    pub fn push(&mut self, kind: ToastKind, text: impl Into<String>) {
        let text = text.into();
        let ttl_ms = lifetime(kind).as_millis() as u64;
        self.next_epoch += 1;
        if let Some(existing) = self
            .items
            .iter_mut()
            .find(|t| t.kind == kind && t.text == text)
        {
            existing.count += 1;
            existing.epoch = self.next_epoch;
            existing.remaining_ms = ttl_ms;
            return;
        }
        self.next_id += 1;
        self.items.push(ToastItem {
            id: self.next_id,
            kind,
            text,
            count: 1,
            epoch: self.next_epoch,
            remaining_ms: ttl_ms,
        });
        let excess = self.items.len().saturating_sub(MAX_VISIBLE);
        self.items.drain(..excess);
    }

    /// Advance the queue by `elapsed_ms` (skipping any toast IDs currently hovered/focused).
    pub fn tick(&mut self, elapsed_ms: u64, paused_ids: &[u64]) {
        for item in &mut self.items {
            if !paused_ids.contains(&item.id) {
                item.remaining_ms = item.remaining_ms.saturating_sub(elapsed_ms);
            }
        }
        self.items.retain(|t| t.remaining_ms > 0);
    }
}

static TOASTS: GlobalSignal<Vec<ToastItem>> = Signal::global(Vec::new);
static NEXT_TOAST: AtomicU64 = AtomicU64::new(1);
static NEXT_EPOCH: AtomicU64 = AtomicU64::new(1);

pub fn toast_kind(kind: ToastKind, text: impl Into<String>) {
    let text = text.into();
    let epoch = NEXT_EPOCH.fetch_add(1, Ordering::Relaxed);
    let ttl_ms = lifetime(kind).as_millis() as u64;
    TOASTS.with_mut(|list| {
        if let Some(existing) = list.iter_mut().find(|t| t.kind == kind && t.text == text) {
            existing.count += 1;
            existing.epoch = epoch;
            existing.remaining_ms = ttl_ms;
            return;
        }
        list.push(ToastItem {
            id: NEXT_TOAST.fetch_add(1, Ordering::Relaxed),
            kind,
            text,
            count: 1,
            epoch,
            remaining_ms: ttl_ms,
        });
        let excess = list.len().saturating_sub(MAX_VISIBLE);
        list.drain(..excess);
    });
}

pub fn toast(text: impl Into<String>) {
    toast_kind(ToastKind::Info, text);
}

pub fn toast_success(text: impl Into<String>) {
    toast_kind(ToastKind::Success, text);
}

pub fn toast_error(text: impl Into<String>) {
    toast_kind(ToastKind::Error, text);
}

fn dismiss(id: u64) {
    TOASTS.with_mut(|list| list.retain(|t| t.id != id));
}

const TICK: Duration = Duration::from_millis(100);

#[component]
fn ToastView(item: ToastItem) -> Element {
    let id = item.id;
    let kind = item.kind;
    let epoch = item.epoch;
    let mut hovered = use_signal(|| false);
    let mut focused = use_signal(|| false);
    #[cfg(not(target_os = "android"))]
    let win = try_consume_context::<dioxus::desktop::DesktopContext>();
    #[cfg(target_os = "android")]
    let win = try_consume_context::<dioxus::mobile::DesktopContext>();
    let mut latest_epoch = use_signal(|| epoch);
    use_effect(use_reactive!(|epoch| {
        latest_epoch.set(epoch);
    }));
    use_future(use_reactive!(|epoch| {
        let win = win.clone();
        async move {
            let mut left = lifetime(kind);
            while !left.is_zero() {
                tokio::time::sleep(TICK).await;
                if *latest_epoch.peek() != epoch {
                    return;
                }
                let window_visible = win
                    .as_ref()
                    .is_none_or(|w| w.is_visible() && !w.is_minimized());
                if window_visible && !hovered() && !focused() {
                    left = left.saturating_sub(TICK);
                }
            }
            if *latest_epoch.peek() == epoch {
                dismiss(id);
            }
        }
    }));
    let (icon, tone, role) = match item.kind {
        ToastKind::Info => ("info", "text-info", "status"),
        ToastKind::Success => ("circle-check", "text-success", "status"),
        ToastKind::Error => ("circle-alert", "text-danger-text", "alert"),
    };
    let display = if item.count > 1 {
        format!("{} (×{})", item.text, item.count)
    } else {
        item.text.clone()
    };
    rsx! {
        div {
            role,
            onmouseenter: move |_| hovered.set(true),
            onmouseleave: move |_| hovered.set(false),
            onfocusin: move |_| focused.set(true),
            onfocusout: move |_| focused.set(false),
            class: "ow-toast-in pointer-events-auto ow-glass flex w-[360px] max-w-full items-start gap-3 rounded-lg py-3 pl-4 pr-2",
            Icon { name: icon, size: 20, class: "mt-0.5 {tone}" }
            p { class: "min-w-0 flex-1 py-0.5 text-sm text-fg", "{display}" }
            button {
                r#type: "button",
                "aria-label": crate::i18n::t("common.close"),
                class: "flex h-9 w-9 flex-none items-center justify-center rounded-full text-muted hover:bg-hover hover:text-fg",
                onclick: move |_| dismiss(id),
                Icon { name: "x", size: 16 }
            }
        }
    }
}

/// Renders the stack at bottom-right. Mount once near the root.
#[component]
pub fn ToastHost() -> Element {
    let items = TOASTS.read();
    rsx! {
        div {
            class: "pointer-events-none fixed bottom-24 right-6 z-50 flex flex-col gap-2",
            for item in items.iter() {
                ToastView { key: "{item.id}", item: item.clone() }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toasts_merge_identical_cap_at_3_and_auto_dismiss_with_hover_pause() {
        let mut q = ToastQueue::default();
        q.push(ToastKind::Error, "Network error");
        q.push(ToastKind::Error, "Network error");
        assert_eq!(q.items.len(), 1);
        assert_eq!(q.items[0].count, 2);
        assert_eq!(q.items[0].remaining_ms, 8_000);

        q.push(ToastKind::Success, "Saved");
        assert_eq!(q.items[1].remaining_ms, 4_000);
        q.push(ToastKind::Info, "Updated");
        q.push(ToastKind::Info, "Extra");
        // Capped at 3 (oldest dropped).
        assert_eq!(q.items.len(), 3);
        assert_eq!(q.items[0].text, "Saved");

        // Advance 4s while "Saved" is hovered -> "Saved" stays, "Updated" (5s) drops to 1s.
        let saved_id = q.items[0].id;
        q.tick(4_000, &[saved_id]);
        assert_eq!(q.items.len(), 3);
        assert_eq!(q.items[0].remaining_ms, 4_000);

        // Advance 4 more seconds unhovered -> "Saved" expires at 4s total unhovered; "Updated" & "Extra" also expire.
        q.tick(4_000, &[]);
        assert!(q.items.is_empty());
    }
}
