//! In-memory per-provider health tracking (last success timestamp and last error).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use super::provider::ProviderId;

/// Remote providers shown in the Settings health indicator.
pub const MONITORED_PROVIDERS: [ProviderId; 5] = [
    ProviderId::YouTube,
    ProviderId::SoundCloud,
    ProviderId::Audius,
    ProviderId::Jamendo,
    ProviderId::InternetArchive,
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderHealthEntry {
    pub last_success_ms: Option<u64>,
    pub last_error: Option<(u64, String)>,
}

impl ProviderHealthEntry {
    pub fn is_healthy(&self) -> bool {
        self.last_success_ms.is_some() && self.last_error.is_none()
    }
}

#[derive(Clone, Default)]
pub struct ProviderHealth {
    entries: Arc<Mutex<HashMap<ProviderId, ProviderHealthEntry>>>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

const MAX_ERROR_LEN: usize = 120;

/// Strip URLs, query strings (which may carry `client_id` or tokens), and cap length.
pub fn sanitize_error(msg: &str) -> String {
    let mut out = String::with_capacity(msg.len().min(MAX_ERROR_LEN));
    for word in msg.split_whitespace() {
        let cleaned = if let Some(idx) = word.find("http://").or_else(|| word.find("https://")) {
            let prefix = &word[..idx];
            if prefix.is_empty() {
                "[url]"
            } else {
                prefix
            }
        } else if let Some(q) = word.find('?') {
            &word[..q]
        } else if word.contains("client_id=") {
            "[redacted]"
        } else {
            word
        };
        if cleaned.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(cleaned);
        if out.chars().count() >= MAX_ERROR_LEN {
            break;
        }
    }
    let mut truncated: String = out.chars().take(MAX_ERROR_LEN).collect();
    if out.chars().count() > MAX_ERROR_LEN {
        truncated.pop();
        truncated.push('…');
    }
    truncated
}

impl ProviderHealth {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_success(&self, id: ProviderId) {
        self.record_success_at(id, now_ms());
    }

    pub fn record_error(&self, id: ProviderId, msg: impl Into<String>) {
        self.record_error_at(id, now_ms(), msg);
    }

    pub fn record_success_at(&self, id: ProviderId, at_ms: u64) {
        let mut map = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = map.entry(id).or_default();
        entry.last_success_ms = Some(at_ms);
        entry.last_error = None;
    }

    pub fn record_error_at(&self, id: ProviderId, at_ms: u64, msg: impl Into<String>) {
        let mut map = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = map.entry(id).or_default();
        entry.last_error = Some((at_ms, sanitize_error(&msg.into())));
    }

    #[cfg(test)]
    pub fn get(&self, id: ProviderId) -> ProviderHealthEntry {
        let map = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        map.get(&id).cloned().unwrap_or_default()
    }

    pub fn snapshot(&self) -> Vec<(ProviderId, ProviderHealthEntry)> {
        self.snapshot_for(!cfg!(target_os = "android"))
    }

    pub fn snapshot_for(&self, include_soundcloud: bool) -> Vec<(ProviderId, ProviderHealthEntry)> {
        let map = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        MONITORED_PROVIDERS
            .iter()
            .filter(|&&id| include_soundcloud || id != ProviderId::SoundCloud)
            .map(|&id| (id, map.get(&id).cloned().unwrap_or_default()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_starts_idle_for_all_monitored_providers() {
        let health = ProviderHealth::new();
        let snap = health.snapshot();
        assert_eq!(snap.len(), MONITORED_PROVIDERS.len());
        for (_, entry) in snap {
            assert_eq!(entry.last_success_ms, None);
            assert_eq!(entry.last_error, None);
            assert!(!entry.is_healthy());
        }
    }

    #[test]
    fn health_transitions_between_success_error_and_recovery() {
        let health = ProviderHealth::new();

        health.record_success_at(ProviderId::Audius, 1_000);
        let e1 = health.get(ProviderId::Audius);
        assert!(e1.is_healthy());
        assert_eq!(e1.last_success_ms, Some(1_000));
        assert_eq!(e1.last_error, None);

        health.record_error_at(ProviderId::Audius, 2_000, "timeout");
        let e2 = health.get(ProviderId::Audius);
        assert!(!e2.is_healthy());
        assert_eq!(e2.last_success_ms, Some(1_000));
        assert_eq!(e2.last_error, Some((2_000, "timeout".into())));

        health.record_success_at(ProviderId::Audius, 3_000);
        let e3 = health.get(ProviderId::Audius);
        assert!(e3.is_healthy());
        assert_eq!(e3.last_success_ms, Some(3_000));
        assert_eq!(e3.last_error, None);
    }

    #[test]
    fn health_sanitizes_urls_and_client_id_from_errors() {
        let health = ProviderHealth::new();
        health.record_error_at(
            ProviderId::Jamendo,
            5_000,
            "error sending request for url (https://api.jamendo.com/v3.0/tracks/?client_id=abc123&format=json): status 403",
        );
        let entry = health.get(ProviderId::Jamendo);
        let (_, msg) = entry.last_error.expect("error recorded");
        assert!(!msg.contains("client_id"), "unexpected client_id in {msg}");
        assert!(!msg.contains("abc123"), "unexpected secret in {msg}");
        assert!(!msg.contains("https://"), "unexpected URL in {msg}");

        health.record_error_at(
            ProviderId::Jamendo,
            6_000,
            format!("failed with client_id=abc123 {}", "x".repeat(200)),
        );
        let (_, msg2) = health.get(ProviderId::Jamendo).last_error.unwrap();
        assert!(!msg2.contains("abc123"));
        assert!(msg2.chars().count() <= MAX_ERROR_LEN);
    }

    #[test]
    fn snapshot_for_excludes_soundcloud_on_android() {
        let health = ProviderHealth::new();
        let desktop = health.snapshot_for(true);
        assert!(desktop.iter().any(|(id, _)| *id == ProviderId::SoundCloud));
        assert_eq!(desktop.len(), 5);

        let android = health.snapshot_for(false);
        assert!(!android.iter().any(|(id, _)| *id == ProviderId::SoundCloud));
        assert_eq!(android.len(), 4);
    }
}
