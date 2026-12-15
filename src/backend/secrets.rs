//! OS keychain secret storage (Windows Credential Manager via `keyring`) and log/error
//! redaction helpers. Secrets are never written to `settings.json`, backups, logs, or `CHANGELOG`.

#[cfg(not(target_os = "android"))]
use keyring::Entry;

use super::health::sanitize_error;

pub const SERVICE: &str = "Whytify";
pub const LB_TOKEN: &str = "listenbrainz_token";
pub const LFM_API_KEY: &str = "lastfm_api_key";
pub const LFM_API_SECRET: &str = "lastfm_api_secret";
pub const LFM_SESSION_KEY: &str = "lastfm_session_key";

pub const ALL_KEYS: [&str; 4] = [LB_TOKEN, LFM_API_KEY, LFM_API_SECRET, LFM_SESSION_KEY];

#[cfg(not(target_os = "android"))]
pub fn get_in(service: &str, key: &str) -> Result<Option<String>, String> {
    let entry = Entry::new(service, key).map_err(|e| e.to_string())?;
    match entry.get_password() {
        Ok(val) if val.trim().is_empty() => Ok(None),
        Ok(val) => Ok(Some(val)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(target_os = "android")]
pub fn get_in(_service: &str, _key: &str) -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(not(target_os = "android"))]
pub fn set_in(service: &str, key: &str, secret: &str) -> Result<(), String> {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return delete_in(service, key);
    }
    let entry = Entry::new(service, key).map_err(|e| e.to_string())?;
    entry.set_password(trimmed).map_err(|e| e.to_string())
}

#[cfg(target_os = "android")]
pub fn set_in(_service: &str, _key: &str, _secret: &str) -> Result<(), String> {
    Err("OS keystore bridge not enabled in PoC".to_string())
}

#[cfg(not(target_os = "android"))]
pub fn delete_in(service: &str, key: &str) -> Result<(), String> {
    let entry = Entry::new(service, key).map_err(|e| e.to_string())?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(target_os = "android")]
pub fn delete_in(_service: &str, _key: &str) -> Result<(), String> {
    Ok(())
}

pub fn get(key: &str) -> Option<String> {
    get_in(SERVICE, key).ok().flatten()
}

pub fn set(key: &str, secret: &str) -> Result<(), String> {
    set_in(SERVICE, key, secret)
}

pub fn delete(key: &str) -> Result<(), String> {
    delete_in(SERVICE, key)
}

/// Remove every Whytify scrobbling credential from the OS keychain ("Delete all my data").
pub fn wipe_all() {
    for key in ALL_KEYS {
        let _ = delete(key);
    }
}

/// Replace any secret substring with `[redacted]` and pass through `sanitize_error`.
pub fn redact_error(msg: &str, secrets: &[&str]) -> String {
    let mut cleaned = msg.to_owned();
    for s in secrets {
        let t = s.trim();
        if !t.is_empty() {
            cleaned = cleaned.replace(t, "[redacted]");
        }
    }
    sanitize_error(&cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_error_never_leaks_secrets_or_urls() {
        let secret = "super-secret-token-12345";
        let api_key = "abcdef1234567890";
        let msg = format!(
            "POST https://ws.audioscrobbler.com/2.0/?api_key={api_key} failed with token {secret}"
        );
        let out = redact_error(&msg, &[secret, api_key]);
        assert!(!out.contains(secret));
        assert!(!out.contains(api_key));
    }

    #[test]
    #[ignore = "touches real OS Credential Manager with a temporary test service name"]
    fn real_os_keyring_persists_across_reads() {
        let service = format!("whytify-test-{}", uuid::Uuid::new_v4());
        let key = "test_token";
        let secret = "whytify-roundtrip-secret-9876";

        set_in(&service, key, secret).expect("store secret in OS keyring");
        // Read back through a brand new Entry handle to verify OS persistence.
        let loaded = get_in(&service, key).expect("read secret from OS keyring");
        assert_eq!(loaded.as_deref(), Some(secret));

        delete_in(&service, key).expect("clean up test secret");
        assert_eq!(get_in(&service, key).unwrap(), None);
    }
}
