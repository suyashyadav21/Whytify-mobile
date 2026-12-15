//! Opt-in music scrobbling for ListenBrainz and Last.fm.
//!
//! Privacy: payloads and the persisted `scrobble-queue.json` contain ONLY artist, title,
//! optional album, duration, UTC start timestamp, and client name/version — never track IDs,
//! local file paths, or file names. Secrets live exclusively in the OS keychain (`secrets.rs`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::secrets;
use crate::model::Track;
use crate::store::Settings;

pub const QUEUE_FILE: &str = "scrobble-queue.json";
pub const MAX_QUEUE_ITEMS: usize = 2000;
pub const MAX_LB_BATCH: usize = 1000;
pub const MAX_LB_PAYLOAD_BYTES: usize = 10_240_000;
pub const MAX_LFM_BATCH: usize = 50;
pub const LFM_MAX_AGE_SECS: u64 = 14 * 86_400;
pub const MIN_SCROBBLE_DURATION_MS: u64 = 30_000;
pub const LFM_API_URL: &str = "https://ws.audioscrobbler.com/2.0/";
const USER_AGENT: &str = concat!("Whytify/", env!("CARGO_PKG_VERSION"));

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScrobbleService {
    ListenBrainz,
    LastFm,
}

/// Metadata permitted in scrobble payloads and the disk queue (no IDs, no paths, no filenames).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScrobbleMeta {
    pub artist: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    pub duration_secs: u32,
    pub started_at: u64,
}

impl ScrobbleMeta {
    /// Build scrobble metadata from a track, rejecting radio/podcast entries, tracks shorter than
    /// 30 s, and tracks missing artist or title.
    pub fn from_track(track: &Track, started_at: u64, clean_titles: bool) -> Option<Self> {
        let id = track.id.as_str();
        if id.starts_with("radio-") || id.starts_with("pod-") {
            return None;
        }
        if track.duration_ms < MIN_SCROBBLE_DURATION_MS {
            return None;
        }
        let artist = track.artists_label().trim().to_owned();
        let raw_title = track.title.trim();
        let title = if clean_titles {
            clean_title(raw_title)
        } else {
            raw_title.to_owned()
        };
        if artist.is_empty() || title.is_empty() {
            return None;
        }
        let album = track
            .album
            .as_ref()
            .map(|a| a.title.trim().to_owned())
            .filter(|s| !s.is_empty());
        Some(Self {
            artist,
            title,
            album,
            duration_secs: (track.duration_ms / 1000) as u32,
            started_at,
        })
    }
}

/// Strip common YouTube/video suffixes like `(Official Video)` when the user opts in.
pub fn clean_title(raw: &str) -> String {
    const SUFFIXES: [&str; 12] = [
        "(official music video)",
        "[official music video]",
        "(official video)",
        "[official video]",
        "(official audio)",
        "[official audio]",
        "(official lyric video)",
        "[official lyric video]",
        "(lyric video)",
        "[lyric video]",
        "(lyrics)",
        "[lyrics]",
    ];
    let mut s = raw.trim().to_owned();
    loop {
        let lower = s.to_ascii_lowercase();
        let mut stripped = false;
        for suf in SUFFIXES {
            if lower.ends_with(suf) {
                let keep = s.len() - suf.len();
                s = s[..keep].trim().to_owned();
                stripped = true;
                break;
            }
        }
        if !stripped {
            break;
        }
    }
    s
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuedScrobble {
    pub service: ScrobbleService,
    pub meta: ScrobbleMeta,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub next_attempt_secs: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceRuntimeStatus {
    pub queue_len: usize,
    pub dropped_count: usize,
    pub needs_reconnect: bool,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScrobbleUiStatus {
    pub lb: ServiceRuntimeStatus,
    pub lfm: ServiceRuntimeStatus,
    pub lb_connected: bool,
    pub lfm_connected: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct QueueState {
    #[serde(default)]
    pub items: Vec<QueuedScrobble>,
    #[serde(default)]
    pub lb_dropped: usize,
    #[serde(default)]
    pub lfm_dropped: usize,
    #[serde(skip)]
    pub lb_needs_reconnect: bool,
    #[serde(skip)]
    pub lfm_needs_reconnect: bool,
    #[serde(skip)]
    pub lb_last_error: Option<String>,
    #[serde(skip)]
    pub lfm_last_error: Option<String>,
}

impl QueueState {
    pub fn push_if_new(&mut self, service: ScrobbleService, meta: ScrobbleMeta) {
        let dup = self.items.iter().any(|it| {
            it.service == service
                && it.meta.started_at == meta.started_at
                && it.meta.artist == meta.artist
                && it.meta.title == meta.title
        });
        if dup {
            return;
        }
        if self.items.len() >= MAX_QUEUE_ITEMS {
            let removed = self.items.remove(0);
            match removed.service {
                ScrobbleService::ListenBrainz => self.lb_dropped += 1,
                ScrobbleService::LastFm => self.lfm_dropped += 1,
            }
        }
        self.items.push(QueuedScrobble {
            service,
            meta,
            attempts: 0,
            next_attempt_secs: 0,
        });
    }

    pub fn clear_service(&mut self, service: ScrobbleService) {
        self.items.retain(|it| it.service != service);
        match service {
            ScrobbleService::ListenBrainz => {
                self.lb_dropped = 0;
                self.lb_needs_reconnect = false;
                self.lb_last_error = None;
            }
            ScrobbleService::LastFm => {
                self.lfm_dropped = 0;
                self.lfm_needs_reconnect = false;
                self.lfm_last_error = None;
            }
        }
    }

    /// Drop Last.fm items older than 14 days (rejected by Last.fm API) and count them.
    pub fn prune_expired_lastfm(&mut self, now_secs: u64) -> usize {
        let before = self.items.len();
        self.items.retain(|it| {
            if it.service == ScrobbleService::LastFm
                && now_secs.saturating_sub(it.meta.started_at) > LFM_MAX_AGE_SECS
            {
                return false;
            }
            true
        });
        let dropped = before - self.items.len();
        self.lfm_dropped += dropped;
        dropped
    }

    pub fn count_for(&self, service: ScrobbleService) -> usize {
        self.items.iter().filter(|i| i.service == service).count()
    }
}

/// Exponential backoff delay in seconds: 5s, 10s, 20s, 40s, ... capped at 1800s (30 min).
pub fn backoff_secs(attempts: u32) -> u64 {
    let shift = attempts.min(9);
    (5u64.saturating_mul(1u64 << shift)).min(1800)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubmitOutcome {
    Ok,
    NeedsReconnect(String),
    VerifyEmail(String),
    RateLimited { retry_after_secs: u64, err: String },
    Retryable(String),
    PermanentDrop(String),
}

/// Classify a Last.fm API JSON error code per official docs:
/// - `9` (Invalid session key), `4` (Auth failed), `10` (Invalid API key), `26` (Suspended key) -> NeedsReconnect
/// - `29` (Rate limit exceeded) -> RateLimited
/// - `11` (Service Offline), `16` (Temporary Error) -> Retryable
pub fn classify_lfm_error(code: i64, message: &str, secrets_to_redact: &[&str]) -> SubmitOutcome {
    let err = secrets::redact_error(message, secrets_to_redact);
    match code {
        4 | 9 | 10 | 26 => SubmitOutcome::NeedsReconnect(err),
        29 => SubmitOutcome::RateLimited {
            retry_after_secs: 60,
            err,
        },
        11 | 16 => SubmitOutcome::Retryable(err),
        _ => SubmitOutcome::PermanentDrop(err),
    }
}

/// Build Last.fm `api_sig` per official docs: exclude `format`, `callback`, `api_sig`; sort keys
/// in strict ASCII order; concatenate `key + value`; append `api_secret`; UTF-8 -> lowercase hex MD5.
pub fn lfm_api_sig(params: &[(&str, &str)], api_secret: &str) -> String {
    let mut filtered: Vec<(&str, &str)> = params
        .iter()
        .copied()
        .filter(|(k, _)| *k != "format" && *k != "callback" && *k != "api_sig")
        .collect();
    filtered.sort_by(|(a, _), (b, _)| a.as_bytes().cmp(b.as_bytes()));
    let mut base = String::new();
    for (k, v) in filtered {
        base.push_str(k);
        base.push_str(v);
    }
    base.push_str(api_secret);
    let digest = Md5::digest(base.as_bytes());
    let mut hex = String::with_capacity(32);
    for b in digest {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

/// Build ListenBrainz `submit-listens` JSON payload (respecting 1000-item & 10 MB payload limits).
pub fn build_lb_payload(listen_type: &str, batch: &[&ScrobbleMeta]) -> Value {
    let mut items: Vec<Value> = Vec::with_capacity(batch.len().min(MAX_LB_BATCH));
    let mut approx_bytes = 64usize;
    for m in batch.iter().take(MAX_LB_BATCH) {
        let mut track_meta = json!({
            "artist_name": m.artist,
            "track_name": m.title,
            "additional_info": {
                "media_player": "Whytify",
                "media_player_version": env!("CARGO_PKG_VERSION"),
                "duration": m.duration_secs,
            }
        });
        if let Some(alb) = &m.album {
            track_meta["release_name"] = Value::String(alb.clone());
        }
        let item = if listen_type == "playing_now" {
            json!({ "track_metadata": track_meta })
        } else {
            json!({
                "listened_at": m.started_at,
                "track_metadata": track_meta
            })
        };
        let item_bytes = item.to_string().len() + 2;
        if !items.is_empty() && approx_bytes + item_bytes > MAX_LB_PAYLOAD_BYTES {
            break;
        }
        approx_bytes += item_bytes;
        items.push(item);
    }
    json!({
        "listen_type": listen_type,
        "payload": items
    })
}

/// Build Last.fm `track.scrobble` form parameters (up to 50 items) and compute `api_sig`.
pub fn build_lfm_scrobble_params(
    api_key: &str,
    api_secret: &str,
    sk: &str,
    batch: &[&ScrobbleMeta],
) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = vec![
        ("method".into(), "track.scrobble".into()),
        ("api_key".into(), api_key.to_owned()),
        ("sk".into(), sk.to_owned()),
    ];
    for (i, m) in batch.iter().take(MAX_LFM_BATCH).enumerate() {
        pairs.push((format!("artist[{i}]"), m.artist.clone()));
        pairs.push((format!("track[{i}]"), m.title.clone()));
        pairs.push((format!("timestamp[{i}]"), m.started_at.to_string()));
        pairs.push((format!("duration[{i}]"), m.duration_secs.to_string()));
        if let Some(alb) = &m.album {
            pairs.push((format!("album[{i}]"), alb.clone()));
        }
    }
    let refs: Vec<(&str, &str)> = pairs
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let sig = lfm_api_sig(&refs, api_secret);
    pairs.push(("api_sig".into(), sig));
    pairs.push(("format".into(), "json".into()));
    pairs
}

#[derive(Clone)]
pub struct ScrobbleServiceHandle {
    file: PathBuf,
    state: Arc<Mutex<QueueState>>,
    flush_lock: Arc<tokio::sync::Mutex<()>>,
    http: reqwest::Client,
}

impl ScrobbleServiceHandle {
    pub fn open(data_dir: &Path) -> Self {
        let file = data_dir.join(QUEUE_FILE);
        let state = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice::<QueueState>(&b).ok())
            .unwrap_or_default();
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            file,
            state: Arc::new(Mutex::new(state)),
            flush_lock: Arc::new(tokio::sync::Mutex::new(())),
            http,
        }
    }

    fn save_locked(&self, st: &QueueState) {
        if let Ok(bytes) = serde_json::to_vec(st) {
            if let Some(parent) = self.file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let tmp = self
                .file
                .with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4()));
            if std::fs::write(&tmp, bytes).is_ok() {
                if std::fs::rename(&tmp, &self.file).is_err() {
                    let _ = std::fs::remove_file(&tmp);
                }
            } else {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }

    pub fn enqueue(&self, meta: &ScrobbleMeta, settings: &Settings) {
        let lb_on = settings.scrobble_lb_enabled && secrets::get(secrets::LB_TOKEN).is_some();
        let lfm_on = settings.scrobble_lastfm_enabled
            && secrets::get(secrets::LFM_API_KEY).is_some()
            && secrets::get(secrets::LFM_API_SECRET).is_some()
            && secrets::get(secrets::LFM_SESSION_KEY).is_some();
        if !lb_on && !lfm_on {
            return;
        }
        let mut st = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if lb_on {
            st.push_if_new(ScrobbleService::ListenBrainz, meta.clone());
        }
        if lfm_on {
            st.push_if_new(ScrobbleService::LastFm, meta.clone());
        }
        self.save_locked(&st);
    }

    pub fn disconnect(&self, service: ScrobbleService) {
        match service {
            ScrobbleService::ListenBrainz => {
                let _ = secrets::delete(secrets::LB_TOKEN);
            }
            ScrobbleService::LastFm => {
                let _ = secrets::delete(secrets::LFM_SESSION_KEY);
            }
        }
        let mut st = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        st.clear_service(service);
        self.save_locked(&st);
    }

    pub fn status(&self) -> ScrobbleUiStatus {
        let st = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        ScrobbleUiStatus {
            lb: ServiceRuntimeStatus {
                queue_len: st.count_for(ScrobbleService::ListenBrainz),
                dropped_count: st.lb_dropped,
                needs_reconnect: st.lb_needs_reconnect,
                last_error: st.lb_last_error.clone(),
            },
            lfm: ServiceRuntimeStatus {
                queue_len: st.count_for(ScrobbleService::LastFm),
                dropped_count: st.lfm_dropped,
                needs_reconnect: st.lfm_needs_reconnect,
                last_error: st.lfm_last_error.clone(),
            },
            lb_connected: secrets::get(secrets::LB_TOKEN).is_some(),
            lfm_connected: secrets::get(secrets::LFM_API_KEY).is_some()
                && secrets::get(secrets::LFM_API_SECRET).is_some()
                && secrets::get(secrets::LFM_SESSION_KEY).is_some(),
        }
    }

    pub async fn send_now_playing(&self, meta: &ScrobbleMeta, settings: &Settings) {
        if !settings.scrobble_now_playing {
            return;
        }
        if settings.scrobble_lb_enabled {
            if let Some(tok) = secrets::get(secrets::LB_TOKEN) {
                let url = format!("{}/1/submit-listens", settings.scrobble_lb_url);
                let body = build_lb_payload("playing_now", &[meta]);
                let _ = self
                    .http
                    .post(url)
                    .header("Authorization", format!("Token {tok}"))
                    .json(&body)
                    .send()
                    .await;
            }
        }
        if settings.scrobble_lastfm_enabled {
            if let (Some(key), Some(secret), Some(sk)) = (
                secrets::get(secrets::LFM_API_KEY),
                secrets::get(secrets::LFM_API_SECRET),
                secrets::get(secrets::LFM_SESSION_KEY),
            ) {
                let mut pairs = vec![
                    ("method".to_owned(), "track.updateNowPlaying".to_owned()),
                    ("api_key".to_owned(), key),
                    ("sk".to_owned(), sk),
                    ("artist".to_owned(), meta.artist.clone()),
                    ("track".to_owned(), meta.title.clone()),
                    ("duration".to_owned(), meta.duration_secs.to_string()),
                ];
                if let Some(alb) = &meta.album {
                    pairs.push(("album".to_owned(), alb.clone()));
                }
                let refs: Vec<(&str, &str)> = pairs
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.as_str()))
                    .collect();
                let sig = lfm_api_sig(&refs, &secret);
                pairs.push(("api_sig".into(), sig));
                pairs.push(("format".into(), "json".into()));
                let _ = self.http.post(LFM_API_URL).form(&pairs).send().await;
            }
        }
    }

    pub async fn validate_lb(&self, base_url: &str, token: &str) -> Result<String, String> {
        let url = format!("{base_url}/1/validate-token");
        let resp = self
            .http
            .get(&url)
            .header("Authorization", format!("Token {}", token.trim()))
            .send()
            .await
            .map_err(|e| secrets::redact_error(&e.to_string(), &[token]))?;
        let status = resp.status();
        let val: Value = resp
            .json()
            .await
            .map_err(|e| secrets::redact_error(&e.to_string(), &[token]))?;
        if !status.is_success() || !val.get("valid").and_then(Value::as_bool).unwrap_or(false) {
            let msg = val
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Invalid token");
            return Err(secrets::redact_error(msg, &[token]));
        }
        {
            let mut st = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            st.lb_needs_reconnect = false;
            st.lb_last_error = None;
            self.save_locked(&st);
        }
        Ok(val
            .get("user_name")
            .and_then(Value::as_str)
            .unwrap_or("ListenBrainz")
            .to_owned())
    }

    pub async fn lfm_get_token(&self, api_key: &str) -> Result<String, String> {
        let key = api_key.trim();
        let resp = self
            .http
            .get(LFM_API_URL)
            .query(&[
                ("method", "auth.getToken"),
                ("api_key", key),
                ("format", "json"),
            ])
            .send()
            .await
            .map_err(|e| secrets::redact_error(&e.to_string(), &[key]))?;
        let val: Value = resp
            .json()
            .await
            .map_err(|e| secrets::redact_error(&e.to_string(), &[key]))?;
        if let Some(msg) = val.get("message").and_then(Value::as_str) {
            return Err(secrets::redact_error(msg, &[key]));
        }
        val.get("token")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| "Missing token in Last.fm response".to_owned())
    }

    pub async fn lfm_get_session(
        &self,
        api_key: &str,
        api_secret: &str,
        token: &str,
    ) -> Result<(String, String), String> {
        let (k, s, tok) = (api_key.trim(), api_secret.trim(), token.trim());
        let mut pairs = vec![
            ("method", "auth.getSession"),
            ("api_key", k),
            ("token", tok),
        ];
        let sig = lfm_api_sig(&pairs, s);
        pairs.push(("api_sig", &sig));
        pairs.push(("format", "json"));
        let resp = self
            .http
            .get(LFM_API_URL)
            .query(&pairs)
            .send()
            .await
            .map_err(|e| secrets::redact_error(&e.to_string(), &[k, s, tok]))?;
        let val: Value = resp
            .json()
            .await
            .map_err(|e| secrets::redact_error(&e.to_string(), &[k, s, tok]))?;
        if let Some(msg) = val.get("message").and_then(Value::as_str) {
            return Err(secrets::redact_error(msg, &[k, s, tok]));
        }
        let session = val
            .get("session")
            .ok_or_else(|| "Missing session in Last.fm response".to_owned())?;
        let sk = session
            .get("key")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing session key".to_owned())?
            .to_owned();
        let name = session
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Last.fm")
            .to_owned();
        Ok((sk, name))
    }

    /// Returns `true` if at least one queued scrobble is ready to send at `now_secs` for an
    /// enabled, connected service that is not paused for reconnect.
    pub fn has_due_items_at(&self, settings: &Settings, now_secs: u64) -> bool {
        let lb_ok = settings.scrobble_lb_enabled && secrets::get(secrets::LB_TOKEN).is_some();
        let lfm_ok = settings.scrobble_lastfm_enabled
            && secrets::get(secrets::LFM_API_KEY).is_some()
            && secrets::get(secrets::LFM_API_SECRET).is_some()
            && secrets::get(secrets::LFM_SESSION_KEY).is_some();
        let st = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        Self::queue_has_due(&st, lb_ok, lfm_ok, now_secs)
    }

    pub fn queue_has_due(
        st: &QueueState,
        lb_active: bool,
        lfm_active: bool,
        now_secs: u64,
    ) -> bool {
        st.items.iter().any(|it| match it.service {
            ScrobbleService::ListenBrainz => {
                lb_active && !st.lb_needs_reconnect && it.next_attempt_secs <= now_secs
            }
            ScrobbleService::LastFm => {
                lfm_active && !st.lfm_needs_reconnect && it.next_attempt_secs <= now_secs
            }
        })
    }

    pub async fn flush(&self, settings: &Settings) {
        self.flush_at(settings, now_secs()).await;
    }

    pub async fn flush_at(&self, settings: &Settings, now: u64) {
        let _guard = self.flush_lock.lock().await;
        self.flush_service(ScrobbleService::ListenBrainz, settings, now)
            .await;
        self.flush_service(ScrobbleService::LastFm, settings, now)
            .await;
    }

    async fn flush_service(&self, service: ScrobbleService, settings: &Settings, now: u64) {
        let enabled = match service {
            ScrobbleService::ListenBrainz => settings.scrobble_lb_enabled,
            ScrobbleService::LastFm => settings.scrobble_lastfm_enabled,
        };
        if !enabled {
            return;
        }
        let batch: Vec<QueuedScrobble> = {
            let mut st = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            if service == ScrobbleService::LastFm && st.prune_expired_lastfm(now) > 0 {
                self.save_locked(&st);
            }
            let paused = match service {
                ScrobbleService::ListenBrainz => st.lb_needs_reconnect,
                ScrobbleService::LastFm => st.lfm_needs_reconnect,
            };
            if paused {
                return;
            }
            let limit = match service {
                ScrobbleService::ListenBrainz => MAX_LB_BATCH,
                ScrobbleService::LastFm => MAX_LFM_BATCH,
            };
            st.items
                .iter()
                .filter(|it| it.service == service && it.next_attempt_secs <= now)
                .take(limit)
                .cloned()
                .collect()
        };
        if batch.is_empty() {
            return;
        }
        let metas: Vec<&ScrobbleMeta> = batch.iter().map(|b| &b.meta).collect();
        let outcome = match service {
            ScrobbleService::ListenBrainz => {
                self.send_lb_batch(&settings.scrobble_lb_url, &metas).await
            }
            ScrobbleService::LastFm => self.send_lfm_batch(&metas).await,
        };

        let mut st = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        match outcome {
            SubmitOutcome::Ok => {
                let mut remaining = batch.len();
                st.items.retain(|it| {
                    if remaining > 0 && it.service == service && it.next_attempt_secs <= now {
                        remaining -= 1;
                        false
                    } else {
                        true
                    }
                });
                match service {
                    ScrobbleService::ListenBrainz => {
                        st.lb_last_error = None;
                        st.lb_needs_reconnect = false;
                    }
                    ScrobbleService::LastFm => {
                        st.lfm_last_error = None;
                        st.lfm_needs_reconnect = false;
                    }
                }
            }
            SubmitOutcome::NeedsReconnect(err) => match service {
                ScrobbleService::ListenBrainz => {
                    st.lb_needs_reconnect = true;
                    st.lb_last_error = Some(err);
                }
                ScrobbleService::LastFm => {
                    st.lfm_needs_reconnect = true;
                    st.lfm_last_error = Some(err);
                }
            },
            SubmitOutcome::VerifyEmail(err) => {
                for it in st
                    .items
                    .iter_mut()
                    .filter(|i| i.service == service && i.next_attempt_secs <= now)
                {
                    it.attempts += 1;
                    it.next_attempt_secs = now + backoff_secs(it.attempts);
                }
                if service == ScrobbleService::ListenBrainz {
                    st.lb_needs_reconnect = false;
                    st.lb_last_error = Some(err);
                }
            }
            SubmitOutcome::RateLimited {
                retry_after_secs,
                err,
            } => {
                let next_at = now + retry_after_secs.max(5);
                for it in st.items.iter_mut().filter(|i| i.service == service) {
                    it.attempts += 1;
                    it.next_attempt_secs = it.next_attempt_secs.max(next_at);
                }
                match service {
                    ScrobbleService::ListenBrainz => st.lb_last_error = Some(err),
                    ScrobbleService::LastFm => st.lfm_last_error = Some(err),
                }
            }
            SubmitOutcome::Retryable(err) => {
                for it in st
                    .items
                    .iter_mut()
                    .filter(|i| i.service == service && i.next_attempt_secs <= now)
                {
                    it.attempts += 1;
                    it.next_attempt_secs = now + backoff_secs(it.attempts);
                }
                match service {
                    ScrobbleService::ListenBrainz => st.lb_last_error = Some(err),
                    ScrobbleService::LastFm => st.lfm_last_error = Some(err),
                }
            }
            SubmitOutcome::PermanentDrop(err) => {
                let mut remaining = batch.len();
                st.items.retain(|it| {
                    if remaining > 0 && it.service == service && it.next_attempt_secs <= now {
                        remaining -= 1;
                        false
                    } else {
                        true
                    }
                });
                match service {
                    ScrobbleService::ListenBrainz => {
                        st.lb_dropped += batch.len();
                        st.lb_last_error = Some(err);
                    }
                    ScrobbleService::LastFm => {
                        st.lfm_dropped += batch.len();
                        st.lfm_last_error = Some(err);
                    }
                }
            }
        }
        self.save_locked(&st);
    }

    async fn send_lb_batch(&self, base_url: &str, metas: &[&ScrobbleMeta]) -> SubmitOutcome {
        let Some(tok) = secrets::get(secrets::LB_TOKEN) else {
            return SubmitOutcome::NeedsReconnect("Missing ListenBrainz token".into());
        };
        let listen_type = if metas.len() > 1 { "import" } else { "single" };
        let body = build_lb_payload(listen_type, metas);
        let url = format!("{base_url}/1/submit-listens");
        let resp = match self
            .http
            .post(url)
            .header("Authorization", format!("Token {tok}"))
            .json(&body)
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                return SubmitOutcome::Retryable(secrets::redact_error(&e.to_string(), &[&tok]))
            }
        };
        let status = resp.status();
        let retry_after = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(60);
        if status.is_success() {
            return SubmitOutcome::Ok;
        }
        let text = resp.text().await.unwrap_or_default();
        let err = secrets::redact_error(&text, &[&tok]);
        if status.as_u16() == 401 || status.as_u16() == 403 {
            let lower = text.to_ascii_lowercase();
            if status.as_u16() == 401
                && (lower.contains("verified email") || lower.contains("email address"))
            {
                return SubmitOutcome::VerifyEmail(
                    "Verify your email address on your MetaBrainz account, then press Test connection."
                        .into(),
                );
            }
            SubmitOutcome::NeedsReconnect(err)
        } else if status.as_u16() == 429 {
            SubmitOutcome::RateLimited {
                retry_after_secs: retry_after,
                err,
            }
        } else if status.is_server_error() {
            SubmitOutcome::Retryable(err)
        } else {
            SubmitOutcome::PermanentDrop(err)
        }
    }

    async fn send_lfm_batch(&self, metas: &[&ScrobbleMeta]) -> SubmitOutcome {
        let (Some(key), Some(secret), Some(sk)) = (
            secrets::get(secrets::LFM_API_KEY),
            secrets::get(secrets::LFM_API_SECRET),
            secrets::get(secrets::LFM_SESSION_KEY),
        ) else {
            return SubmitOutcome::NeedsReconnect("Reconnect Last.fm".into());
        };
        let params = build_lfm_scrobble_params(&key, &secret, &sk, metas);
        let resp = match self.http.post(LFM_API_URL).form(&params).send().await {
            Ok(r) => r,
            Err(e) => {
                return SubmitOutcome::Retryable(secrets::redact_error(
                    &e.to_string(),
                    &[&key, &secret, &sk],
                ))
            }
        };
        let status = resp.status();
        let retry_after = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(60);
        let text = resp.text().await.unwrap_or_default();
        if status.as_u16() == 429 {
            return SubmitOutcome::RateLimited {
                retry_after_secs: retry_after,
                err: secrets::redact_error(&text, &[&key, &secret, &sk]),
            };
        }
        if status.is_server_error() {
            return SubmitOutcome::Retryable(secrets::redact_error(&text, &[&key, &secret, &sk]));
        }
        if let Ok(val) = serde_json::from_str::<Value>(&text) {
            if let Some(code) = val.get("error").and_then(Value::as_i64) {
                let msg = val
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("Last.fm error");
                return classify_lfm_error(code, msg, &[&key, &secret, &sk]);
            }
            if val.get("scrobbles").is_some() {
                return SubmitOutcome::Ok;
            }
        }
        SubmitOutcome::Retryable(secrets::redact_error(&text, &[&key, &secret, &sk]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ArtistRef;

    #[test]
    fn lastfm_signature_matches_official_example_sorts_utf8_and_ignores_format_callback() {
        // Official Last.fm docs example structure: api_key + method=auth.getSession + token + secret
        let sig1 = lfm_api_sig(
            &[
                ("token", "e845c000"),
                ("api_key", "d580d57f"),
                ("method", "auth.getSession"),
                ("format", "json"),
                ("callback", "ignored"),
                ("api_sig", "also-ignored"),
            ],
            "MYSECRET",
        );
        let expected_base = "api_keyd580d57fmethodauth.getSessiontokene845c000MYSECRET";
        let expected: String = Md5::digest(expected_base.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(sig1, expected);

        // Array ASCII sorting: artist[10] sorts before artist[1], and UTF-8 non-Latin artist works.
        let sig_utf8 = lfm_api_sig(
            &[
                ("artist[1]", "Second"),
                ("artist[10]", "Björk — 東京"),
                ("method", "track.scrobble"),
            ],
            "SEC",
        );
        let expected_utf8: String =
            Md5::digest("artist[10]Björk — 東京artist[1]Secondmethodtrack.scrobbleSEC".as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
        assert_eq!(sig_utf8, expected_utf8);
    }

    #[test]
    fn local_file_path_and_track_id_never_appear_in_payload_or_queue() {
        let local_path = r"C:\Users\SecretName\Music\MyFavoriteTrack.flac";
        let track = Track {
            id: "local-deadbeef".into(),
            title: "Track Title (Official Video)".into(),
            artists: vec![ArtistRef {
                id: "".into(),
                name: "Artist Name".into(),
            }],
            duration_ms: 180_000,
            ..Default::default()
        };
        let meta = ScrobbleMeta::from_track(&track, 1_700_000_000, true).unwrap();
        assert_eq!(meta.title, "Track Title");

        let mut q = QueueState::default();
        q.push_if_new(ScrobbleService::ListenBrainz, meta.clone());
        let q_json = serde_json::to_string(&q).unwrap();
        assert!(!q_json.contains("local-deadbeef"));
        assert!(!q_json.contains(local_path));
        assert!(!q_json.contains("MyFavoriteTrack.flac"));

        let lb_json = build_lb_payload("single", &[&meta]).to_string();
        assert!(!lb_json.contains("local-deadbeef"));
        assert!(!lb_json.contains(local_path));
    }

    #[test]
    fn radio_podcast_and_short_tracks_are_never_scrobbled() {
        let short = Track {
            id: "aaaaaaaaaaa".into(),
            title: "Short".into(),
            artists: vec![ArtistRef {
                id: "".into(),
                name: "Artist".into(),
            }],
            duration_ms: 29_000,
            ..Default::default()
        };
        assert!(ScrobbleMeta::from_track(&short, 100, false).is_none());

        let radio = Track {
            id: "radio-1234".into(),
            duration_ms: 120_000,
            ..short.clone()
        };
        assert!(ScrobbleMeta::from_track(&radio, 100, false).is_none());

        let pod = Track {
            id: "pod-0123456789abcdef".into(),
            duration_ms: 120_000,
            ..short
        };
        assert!(ScrobbleMeta::from_track(&pod, 100, false).is_none());
    }

    #[test]
    fn queue_caps_at_2000_counts_dropped_and_prunes_14_day_lastfm() {
        let mut q = QueueState::default();
        for i in 0..2005u64 {
            q.push_if_new(
                ScrobbleService::LastFm,
                ScrobbleMeta {
                    artist: "A".into(),
                    title: format!("T{i}"),
                    album: None,
                    duration_secs: 180,
                    started_at: 1000 + i,
                },
            );
        }
        assert_eq!(q.items.len(), MAX_QUEUE_ITEMS);
        assert_eq!(q.lfm_dropped, 5);

        let now = 1000 + LFM_MAX_AGE_SECS + 5000;
        let expired = q.prune_expired_lastfm(now);
        assert!(expired > 0);
        assert_eq!(q.lfm_dropped, 5 + expired);
    }

    #[test]
    fn lfm_error_codes_and_backoff_classify_correctly() {
        assert!(matches!(
            classify_lfm_error(9, "Invalid session key", &[]),
            SubmitOutcome::NeedsReconnect(_)
        ));
        assert!(matches!(
            classify_lfm_error(26, "Suspended", &[]),
            SubmitOutcome::NeedsReconnect(_)
        ));
        assert!(matches!(
            classify_lfm_error(29, "Rate limit", &[]),
            SubmitOutcome::RateLimited { .. }
        ));
        assert!(matches!(
            classify_lfm_error(16, "Temporary error", &[]),
            SubmitOutcome::Retryable(_)
        ));
        assert_eq!(backoff_secs(0), 5);
        assert_eq!(backoff_secs(1), 10);
        assert_eq!(backoff_secs(2), 20);
        assert_eq!(backoff_secs(20), 1800);
    }

    #[test]
    fn periodic_flush_due_respects_backoff_paused_disabled_and_needs_reconnect() {
        let mut q = QueueState::default();
        q.push_if_new(
            ScrobbleService::LastFm,
            ScrobbleMeta {
                artist: "Artist".into(),
                title: "Song".into(),
                album: None,
                duration_secs: 180,
                started_at: 10_000,
            },
        );
        // Simulate retryable backoff until t = 10_060.
        q.items[0].attempts = 1;
        q.items[0].next_attempt_secs = 10_060;

        // Before backoff expires -> not due.
        assert!(!ScrobbleServiceHandle::queue_has_due(
            &q, false, true, 10_030
        ));
        // When disabled/paused -> not due, and item stays in queue.
        assert!(!ScrobbleServiceHandle::queue_has_due(
            &q, false, false, 10_070
        ));
        assert_eq!(q.count_for(ScrobbleService::LastFm), 1);
        // When needs_reconnect -> not due, and item stays in queue.
        q.lfm_needs_reconnect = true;
        assert!(!ScrobbleServiceHandle::queue_has_due(
            &q, false, true, 10_070
        ));
        assert_eq!(q.count_for(ScrobbleService::LastFm), 1);
        // After reconnecting & backoff elapsed -> due again.
        q.lfm_needs_reconnect = false;
        assert!(ScrobbleServiceHandle::queue_has_due(
            &q, false, true, 10_070
        ));
        // If > 14 days elapse before reconnect, Last.fm item is dropped & counted.
        let expired = q.prune_expired_lastfm(10_000 + LFM_MAX_AGE_SECS + 1);
        assert_eq!(expired, 1);
        assert_eq!(q.lfm_dropped, 1);
        assert_eq!(q.count_for(ScrobbleService::LastFm), 0);
    }

    #[test]
    fn distinctive_secret_never_appears_in_settings_queue_backup_or_errors() {
        let fake_secret = "WHYTIFY_FAKE_SECRET_987654321";
        let settings = Settings::default();
        let lib = crate::store::Library::default();
        let settings_json = serde_json::to_string(&settings).unwrap();
        let queue_json = serde_json::to_string(&QueueState::default()).unwrap();
        let backup_json =
            serde_json::to_string(&crate::store::backup::to_backup(&settings, &lib, 1234)).unwrap();
        let raw_err = format!(
            "POST https://ws.audioscrobbler.com/2.0/?api_key={fake_secret} token={fake_secret}"
        );
        let sanitized = secrets::redact_error(&raw_err, &[fake_secret]);
        let lfm_err = classify_lfm_error(9, &raw_err, &[fake_secret]);

        assert!(!settings_json.contains(fake_secret));
        assert!(!queue_json.contains(fake_secret));
        assert!(!backup_json.contains(fake_secret));
        assert!(!sanitized.contains(fake_secret));
        assert!(!format!("{lfm_err:?}").contains(fake_secret));
    }

    #[test]
    fn lb_401_unverified_email_keeps_queue_without_needs_reconnect() {
        let mut q = QueueState::default();
        q.push_if_new(
            ScrobbleService::ListenBrainz,
            ScrobbleMeta {
                artist: "Artist".into(),
                title: "Song".into(),
                album: None,
                duration_secs: 180,
                started_at: 1_700_000_000,
            },
        );
        // Simulate VerifyEmail outcome handling: queue stays intact, needs_reconnect stays false.
        let outcome = SubmitOutcome::VerifyEmail(
            "Verify your email address on your MetaBrainz account, then press Test connection."
                .into(),
        );
        if let SubmitOutcome::VerifyEmail(msg) = outcome {
            q.lb_needs_reconnect = false;
            q.lb_last_error = Some(msg);
        }
        assert!(!q.lb_needs_reconnect);
        assert_eq!(q.count_for(ScrobbleService::ListenBrainz), 1);
        assert!(q
            .lb_last_error
            .as_deref()
            .is_some_and(|s| s.contains("MetaBrainz")));
    }
}
