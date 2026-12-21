//! Native callbacks enqueue data only. The Dioxus consumer applies accepted events.
use std::sync::Mutex;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

#[derive(Clone, Debug)]
pub enum AndroidEvent {
    State {
        gen: u64,
        sequence: u64,
        state: i32,
        duration_ms: u64,
    },
    Position {
        gen: u64,
        sequence: u64,
        pos_ms: u64,
    },
    Error {
        gen: u64,
        sequence: u64,
        message: String,
    },
    SafPicked {
        uri: String,
        display_name: String,
    },
    #[cfg(any(target_os = "android", test))]
    LocalLibraryJson {
        request_id: u64,
        json: String,
    },
    Transport {
        action: i32,
    },
    #[cfg(any(target_os = "android", test))]
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    BackupResult {
        request_id: u64,
        action: String,
        path: String,
        error: String,
    },
}

#[derive(Default)]
pub struct EventChannel(Mutex<Option<UnboundedSender<AndroidEvent>>>);

impl EventChannel {
    pub const fn new() -> Self {
        Self(Mutex::new(None))
    }

    pub fn subscribe(&self) -> UnboundedReceiver<AndroidEvent> {
        let (tx, rx) = unbounded_channel();
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        rx
    }

    pub fn emit(&self, event: AndroidEvent) {
        // Release the registry lock before waking a receiver (which may resubscribe).
        let tx = self.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(tx) = tx {
            let _ = tx.send(event);
        }
    }
}

#[derive(Default)]
pub struct EventOrder {
    generation: u64,
    sequence: u64,
    ended: bool,
}

impl EventOrder {
    pub fn accept(&mut self, event: &AndroidEvent, current: u64) -> bool {
        let (generation, sequence) = match event {
            AndroidEvent::State { gen, sequence, .. }
            | AndroidEvent::Position { gen, sequence, .. }
            | AndroidEvent::Error { gen, sequence, .. } => (*gen, *sequence),
            AndroidEvent::SafPicked { .. } | AndroidEvent::Transport { .. } => return true,
            #[cfg(any(target_os = "android", test))]
            AndroidEvent::LocalLibraryJson { .. } | AndroidEvent::BackupResult { .. } => {
                return true
            }
        };
        if generation != current || sequence == 0 {
            return false;
        }
        if generation != self.generation {
            *self = Self {
                generation,
                ..Self::default()
            };
        }
        if sequence <= self.sequence {
            return false;
        }
        self.sequence = sequence;
        // A replay/seek can legitimately restart the same loaded generation.
        if matches!(event, AndroidEvent::State { state: 1 | 2, .. }) {
            self.ended = false;
        }
        if matches!(event, AndroidEvent::State { state: 4, .. }) {
            if self.ended {
                return false;
            }
            self.ended = true;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(gen: u64, sequence: u64, state: i32) -> AndroidEvent {
        AndroidEvent::State {
            gen,
            sequence,
            state,
            duration_ms: 1000,
        }
    }

    #[test]
    fn callback_payloads_survive_dispatch() {
        let channel = EventChannel::new();
        let mut rx = channel.subscribe();
        channel.emit(state(1, 1, 2));
        assert!(matches!(
            rx.try_recv().unwrap(),
            AndroidEvent::State {
                duration_ms: 1000,
                ..
            }
        ));
        channel.emit(AndroidEvent::Position {
            gen: 1,
            sequence: 2,
            pos_ms: 500,
        });
        assert!(matches!(
            rx.try_recv().unwrap(),
            AndroidEvent::Position { pos_ms: 500, .. }
        ));
        channel.emit(AndroidEvent::Error {
            gen: 1,
            sequence: 3,
            message: "failure".into(),
        });
        assert!(
            matches!(rx.try_recv().unwrap(), AndroidEvent::Error { message, .. } if message == "failure")
        );
        channel.emit(AndroidEvent::SafPicked {
            uri: "content://test/1".into(),
            display_name: "track".into(),
        });
        assert!(
            matches!(rx.try_recv().unwrap(), AndroidEvent::SafPicked { uri, display_name } if uri == "content://test/1" && display_name == "track")
        );
    }

    #[test]
    fn stale_duplicate_out_of_order_and_replayed_completion() {
        let mut order = EventOrder::default();
        assert!(!order.accept(&state(1, 100, 2), 2));
        assert!(order.accept(&state(2, 2, 2), 2));
        assert!(!order.accept(&state(2, 2, 3), 2));
        assert!(!order.accept(&state(2, 1, 3), 2));
        assert!(order.accept(&state(2, 3, 4), 2));
        assert!(!order.accept(&state(2, 4, 4), 2));
        assert!(order.accept(&state(2, 5, 2), 2));
        assert!(order.accept(&state(2, 6, 4), 2));
        assert!(order.accept(&state(3, 1, 3), 3));
    }

    #[test]
    fn concurrent_callback_dispatch_and_receiver_replacement_do_not_deadlock() {
        let channel = std::sync::Arc::new(EventChannel::new());
        let mut rx = channel.subscribe();
        std::thread::scope(|scope| {
            for thread in 0..8 {
                let channel = channel.clone();
                scope.spawn(move || {
                    for sequence in 1..=1000 {
                        channel.emit(state(1, thread * 1000 + sequence, 2));
                    }
                });
            }
        });
        let mut count = 0;
        while rx.try_recv().is_ok() {
            count += 1;
        }
        assert_eq!(count, 8000);
        drop(rx);
        channel.emit(state(1, 9000, 3)); // A disposed UI must not panic in JNI.
        let mut replacement = channel.subscribe();
        channel.emit(state(1, 9001, 3));
        assert!(replacement.try_recv().is_ok());
    }

    #[test]
    fn transport_events_bypass_generation_filter_and_dispatch() {
        let mut order = EventOrder::default();
        assert!(order.accept(&AndroidEvent::Transport { action: 1 }, 0));
        assert!(order.accept(&AndroidEvent::Transport { action: 2 }, 5));
        assert!(order.accept(&AndroidEvent::Transport { action: 3 }, 5));

        let channel = EventChannel::new();
        let mut rx = channel.subscribe();
        channel.emit(AndroidEvent::Transport { action: 1 });
        channel.emit(AndroidEvent::Transport { action: 2 });
        assert!(matches!(
            rx.try_recv().unwrap(),
            AndroidEvent::Transport { action: 1 }
        ));
        assert!(matches!(
            rx.try_recv().unwrap(),
            AndroidEvent::Transport { action: 2 }
        ));
    }
}
