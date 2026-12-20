//! Stream resolution, the local streaming proxy and the on-disk audio cache.
//!
//! Playback never talks to YouTube from the web view. [`Media::resolve`] finds an audio stream
//! (direct InnerTube call first, yt-dlp as fallback) and returns a URL on the loopback proxy
//! (`proxy.rs`), which only answers requests that carry the random per-launch token.
use super::{
    error::{Coded, MediaError},
    innertube,
    proxy::{self, Input, Ticket},
    ytdlp,
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

#[path = "media_cache.rs"]
mod cache;
#[path = "media_download.rs"]
mod download;
pub use download::{cancel_all as cancel_downloads, progress as download_progress};
#[path = "media_export.rs"]
mod export;
#[path = "media_local.rs"]
mod local;
#[path = "media_resolve.rs"]
mod resolve;
#[path = "media_soundcloud.rs"]
mod soundcloud;

pub(crate) use local::validate as validate_local;
pub use local::LOCAL_EXTENSIONS;

/// A ticket stays valid this long after its last use (every proxy request renews it), so a paused
/// or long-running track keeps working; unused tickets are dropped.
pub(super) const TICKET_IDLE_TTL: Duration = Duration::from_secs(3 * 3600);
const MAX_MEMOS: usize = 64;
/// Background lookups running at once (prefetch never floods the network).
const MAX_PREFETCH: usize = 4;
const MAX_TICKETS: usize = 48;

/// Debug builds only: `WHYTIFY_FORCE_FAIL=<provider>` forces stream resolution for that
/// provider (`youtube`, `soundcloud`, `audius`, `jamendo`, `archive`) to fail so fallback
/// behaviour can be exercised manually. Compiled out of release builds.
#[cfg(debug_assertions)]
fn force_fail_provider(provider: super::provider::ProviderId) -> bool {
    let Ok(val) = std::env::var("WHYTIFY_FORCE_FAIL") else {
        return false;
    };
    force_fail_matches(provider, &val)
}

#[cfg(debug_assertions)]
fn force_fail_matches(provider: super::provider::ProviderId, val: &str) -> bool {
    use super::provider::ProviderId;
    let target = val.trim().to_ascii_lowercase();
    match provider {
        ProviderId::YouTube => target == "youtube",
        ProviderId::SoundCloud => target == "soundcloud",
        ProviderId::Audius => target == "audius",
        ProviderId::Jamendo => target == "jamendo",
        ProviderId::InternetArchive => target == "archive" || target == "ia",
        ProviderId::Local | ProviderId::Radio | ProviderId::Podcast => false,
    }
}

/// Debug builds only: `WHYTIFY_PERF_LOG=1` prints how each lookup was resolved and how long it took.
fn perf_log(key: &str, started: Instant, outcome: Result<&str, &str>) {
    if cfg!(debug_assertions) && std::env::var_os("WHYTIFY_PERF_LOG").is_some() {
        eprintln!(
            "PERF resolve {key} {outcome:?} {}ms",
            started.elapsed().as_millis()
        );
    }
}

fn retain_live(tickets: &mut HashMap<String, Ticket>, now: Instant, ttl: Duration) {
    tickets.retain(|_, t| now.saturating_duration_since(t.used) < ttl);
}

pub(super) fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A playable proxy URL for a track.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub url: String,
    pub mime: String,
    pub seconds: Option<f64>,
    pub loudness_lufs: Option<f64>,
    ticket: String,
}

pub struct Media {
    /// Serialises cache eviction and clearing (downloads run outside it).
    cache_lock: tokio::sync::Mutex<()>,
    /// Serialises writes of `local-files.json` so an older snapshot never lands after a newer one.
    registry_lock: tokio::sync::Mutex<()>,
    /// `local-files.json` existed but could not be read at start: nothing may write it yet.
    registry_unreadable: std::sync::atomic::AtomicBool,
    pub(super) client: reqwest::Client,
    pub(super) tickets: Mutex<HashMap<String, Ticket>>,
    files: Mutex<HashMap<String, PathBuf>>,
    root: PathBuf,
    cache_root: PathBuf,
    base: String,
    pub(super) port: u16,
    pub(super) secret: String,
    /// Resolved streams with the instant after which they must be looked up again.
    resolved: tokio::sync::Mutex<HashMap<String, (Instant, Resolved)>>,
    inflight: Mutex<HashSet<String>>,
    /// One lookup per track at a time: a click during a prefetch joins it instead of repeating it.
    flights: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Anonymous visitor id for the player endpoint, with the time it was fetched.
    visitor: tokio::sync::Mutex<Option<(Instant, String)>>,
    health: super::health::ProviderHealth,
    pub(super) radio: super::radio::RadioDirectory,
}

/// A catalog track id: an 11-character YouTube video id or a SoundCloud `sc-<digits>` id.
pub fn video_key(key: &str) -> bool {
    let youtube = key.len() == 11
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    youtube || soundcloud_id(key).is_some()
}

/// The numeric SoundCloud track id of an `sc-<digits>` track id.
pub fn soundcloud_id(key: &str) -> Option<&str> {
    key.strip_prefix("sc-")
        .filter(|d| (1..=20).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()))
}

/// Only HTTPS media hosts of YouTube (or Jamendo) are ever fetched or followed.
pub(super) fn stream_url(s: &str) -> bool {
    reqwest::Url::parse(s).is_ok_and(|u| {
        u.scheme() == "https"
            && u.username().is_empty()
            && u.password().is_none()
            && u.port_or_known_default() == Some(443)
            && u.host_str().is_some_and(|h| {
                let h = h.to_ascii_lowercase();
                h.ends_with(".googlevideo.com") || h == "jamendo.com" || h.ends_with(".jamendo.com")
            })
    })
}

impl Media {
    #[cfg(test)]
    pub async fn open(root: PathBuf) -> Result<Arc<Self>, MediaError> {
        let cache_root = root.clone();
        Self::open_with_dirs(root, cache_root, super::health::ProviderHealth::new()).await
    }

    pub async fn open_with_dirs(
        root: PathBuf,
        cache_root: PathBuf,
        health: super::health::ProviderHealth,
    ) -> Result<Arc<Self>, MediaError> {
        tokio::fs::create_dir_all(cache_root.join("cache")).await?;
        // Loopback only: the proxy is never reachable from the network.
        let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let secret = uuid::Uuid::new_v4().to_string();
        let port = listener.local_addr()?.port();
        let base = format!("http://127.0.0.1:{port}/{secret}");
        // One client for everything: connections (and HTTP/2 sessions) to YouTube and the media
        // hosts stay open between songs, so a click does not pay a new TLS handshake.
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(20))
            .pool_idle_timeout(Duration::from_secs(300))
            .tcp_nodelay(true)
            .redirect(reqwest::redirect::Policy::custom(|a| {
                if a.previous().len() < 4 && stream_url(a.url().as_str()) {
                    a.follow()
                } else {
                    a.stop()
                }
            }))
            .build()
            .map_err(|e| MediaError::Network(e.to_string()))?;
        let loaded = local::load_registry(&root).await;
        let registry_unreadable = std::sync::atomic::AtomicBool::new(loaded.is_none());
        let files = loaded.unwrap_or_default();
        let state = Arc::new(Self {
            cache_lock: tokio::sync::Mutex::new(()),
            registry_lock: tokio::sync::Mutex::new(()),
            registry_unreadable,
            client,
            tickets: Mutex::new(HashMap::new()),
            files: Mutex::new(files),
            root,
            cache_root,
            base,
            port,
            secret,
            resolved: tokio::sync::Mutex::new(HashMap::new()),
            inflight: Mutex::new(HashSet::new()),
            flights: Mutex::new(HashMap::new()),
            visitor: tokio::sync::Mutex::new(None),
            health,
            radio: super::radio::RadioDirectory::new(),
        });
        state.remove_stale_parts().await;
        let router = proxy::router(state.clone());
        tokio::spawn(async move {
            if let Err(e) = axum::serve(listener, router).await {
                eprintln!("media proxy stopped: {e}");
            }
        });
        Ok(state)
    }

    fn grant(&self, input: Input, mime: String, seconds: Option<f64>) -> Resolved {
        let ticket = uuid::Uuid::new_v4().to_string();
        let mut tickets = locked(&self.tickets);
        retain_live(&mut tickets, Instant::now(), TICKET_IDLE_TTL);
        if tickets.len() >= MAX_TICKETS {
            if let Some(oldest) = tickets
                .iter()
                .min_by_key(|(_, t)| t.used)
                .map(|(k, _)| k.clone())
            {
                tickets.remove(&oldest);
            }
        }
        tickets.insert(
            ticket.clone(),
            Ticket {
                input,
                mime: mime.clone(),
                used: Instant::now(),
            },
        );
        Resolved {
            url: format!("{}/{ticket}", self.base),
            mime,
            seconds,
            loudness_lufs: None,
            ticket,
        }
    }

    /// The ticket for `key` if it is still valid at `now`; using it renews it (sliding expiry).
    pub(super) fn touch_ticket(&self, key: &str, now: Instant) -> Option<Ticket> {
        let mut tickets = locked(&self.tickets);
        let live = tickets
            .get(key)
            .is_some_and(|t| now.saturating_duration_since(t.used) < TICKET_IDLE_TTL);
        if !live {
            tickets.remove(key);
            return None;
        }
        let ticket = tickets.get_mut(key)?;
        ticket.used = now;
        Some(ticket.clone())
    }

    /// Folder of the small covers read from local files (`local_tags`) and podcasts.
    pub(crate) fn covers_dir(&self) -> PathBuf {
        self.cache_root.join("covers")
    }

    /// `http://127.0.0.1:<port>/<secret>`: the proxy prefix for this launch.
    pub(crate) fn base_url(&self) -> &str {
        &self.base
    }

    /// The registered path of a local track id.
    pub(crate) fn local_path(&self, id: &str) -> Option<PathBuf> {
        locked(&self.files).get(id).cloned()
    }

    /// `quality`: `"economy"` (about 80 kbit/s) or `"high"`.
    pub async fn resolve(&self, key: &str, quality: &str) -> Result<Resolved, MediaError> {
        let started = Instant::now();
        let out = self.resolve_traced(key, quality).await;
        perf_log(
            key,
            started,
            out.as_ref().map(|(_, via)| *via).map_err(|e| e.code()),
        );
        out.map(|(r, _)| r)
    }

    /// Validate and return the local file path for `key`.
    pub(super) async fn resolve_local_path(&self, key: &str) -> Result<PathBuf, MediaError> {
        if self
            .registry_unreadable
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            let _one_writer = self.registry_lock.lock().await;
            self.reload_if_unreadable().await;
        }
        let path = locked(&self.files)
            .get(key)
            .cloned()
            .ok_or(MediaError::InvalidTrackId)?;
        local::validate(&path).await
    }

    /// Like [`Media::resolve`], also naming the path that produced the result.
    pub(super) async fn resolve_traced(
        &self,
        key: &str,
        quality: &str,
    ) -> Result<(Resolved, &'static str), MediaError> {
        use super::provider::{route_id, MusicProvider, ProviderId, StreamSource};
        match route_id(key) {
            Some(ProviderId::Local) => {
                let path = self.resolve_local_path(key).await?;
                return Ok((
                    self.grant(Input::Local(path), "audio/mpeg".into(), None),
                    "local",
                ));
            }
            Some(ProviderId::Radio) => {
                let st = self.radio.get(key).ok_or(MediaError::Unavailable)?;
                return Ok((
                    self.grant(
                        Input::RadioStream {
                            track_id: key.to_owned(),
                            url: st.url_resolved,
                        },
                        "audio/mpeg".into(),
                        None,
                    ),
                    "radio",
                ));
            }
            Some(ProviderId::Podcast) => {
                if let Some((path, mime)) = self.downloaded_file(key).await {
                    return Ok((self.grant(Input::File(path), mime, None), "download"));
                }
                let ep = super::podcasts::registered_episode(key)
                    .or_else(|| {
                        crate::store::podcasts()
                            .get()
                            .find_episode(key)
                            .map(|(_, e)| e.clone())
                    })
                    .ok_or(MediaError::Unavailable)?;
                return Ok((
                    self.grant(
                        Input::PodcastStream {
                            track_id: key.to_owned(),
                            url: ep.audio_url,
                        },
                        "audio/mpeg".into(),
                        None,
                    ),
                    "podcast",
                ));
            }
            Some(
                ProviderId::YouTube
                | ProviderId::SoundCloud
                | ProviderId::Audius
                | ProviderId::Jamendo
                | ProviderId::InternetArchive,
            ) => {}
            _ => return Err(MediaError::InvalidTrackId),
        }
        // A downloaded track plays from disk, with or without a connection.
        if let Some((path, mime)) = self.downloaded_file(key).await {
            let mut res = self.grant(Input::File(path), mime, None);
            res.loudness_lufs = self.download_loudness(key).await;
            return Ok((res, "download"));
        }
        #[cfg(debug_assertions)]
        if let Some(provider) = route_id(key) {
            if force_fail_provider(provider) {
                self.health
                    .record_error(provider, "Forced failure (WHYTIFY_FORCE_FAIL)");
                return Err(MediaError::Unavailable);
            }
        }
        let cache_key = format!("{quality}/{key}");
        if let Some(hit) = self.memo(&cache_key).await {
            return Ok((hit, "memo"));
        }
        if let Some(hit) = self.load_disk_cache(key).await {
            return Ok((hit, "disk"));
        }
        let flight = self.flight(&cache_key);
        let _turn = flight.lock().await;
        if let Some(hit) = self.memo(&cache_key).await {
            return Ok((hit, "memo"));
        }
        match route_id(key) {
            Some(ProviderId::SoundCloud) => {
                #[cfg(target_os = "android")]
                {
                    return Err(MediaError::Unavailable);
                }
                #[cfg(not(target_os = "android"))]
                {
                    return match self.soundcloud_file(key).await {
                        Ok((path, mime)) => {
                            self.health.record_success(ProviderId::SoundCloud);
                            Ok((self.grant(Input::File(path), mime, None), "soundcloud"))
                        }
                        Err(e) => {
                            self.health
                                .record_error(ProviderId::SoundCloud, e.to_string());
                            Err(e)
                        }
                    };
                }
            }
            Some(
                pid @ (ProviderId::Audius | ProviderId::Jamendo | ProviderId::InternetArchive),
            ) => {
                let res = match pid {
                    ProviderId::Audius => {
                        super::providers::audius::AudiusProvider
                            .resolve_stream(key, quality)
                            .await
                    }
                    ProviderId::Jamendo => {
                        super::providers::jamendo::JamendoProvider::default()
                            .resolve_stream(key, quality)
                            .await
                    }
                    ProviderId::InternetArchive => {
                        super::providers::archive::ArchiveProvider::default()
                            .resolve_stream(key, quality)
                            .await
                    }
                    _ => unreachable!(),
                };
                let s = match res {
                    Ok(s) => {
                        self.health.record_success(pid);
                        s
                    }
                    Err(e) => {
                        self.health.record_error(pid, e.to_string());
                        return Err(e);
                    }
                };
                let (input, expires) = match s.source {
                    StreamSource::VerifiedWeb {
                        url,
                        host,
                        addrs,
                        expires,
                    } => (Input::VerifiedWeb { url, host, addrs }, expires),
                    StreamSource::Web { url, expires } => (Input::Web(url), expires),
                    StreamSource::File { path } => (Input::File(path), None),
                    StreamSource::Local { path } => (Input::Local(path), None),
                };
                let result = self.grant(input, s.mime, s.seconds);
                self.remember(cache_key, expires, &result).await;
                return Ok((result, s.via));
            }
            _ => {}
        }
        let (stream, via) = match self.fetch_stream(key, quality).await {
            Ok(ok) => {
                self.health.record_success(ProviderId::YouTube);
                ok
            }
            Err(e) => {
                self.health.record_error(ProviderId::YouTube, e.to_string());
                return Err(e);
            }
        };
        let expires = stream.expires;
        let mut result = self.grant(Input::Web(stream.url), stream.mime, stream.seconds);
        result.loudness_lufs = stream.loudness_lufs;
        self.remember(cache_key, expires, &result).await;
        Ok((result, via))
    }

    /// Drop the remembered stream of `key` so the next [`Media::resolve`] looks it up again.
    pub async fn forget(&self, key: &str, quality: &str) {
        self.resolved
            .lock()
            .await
            .remove(&format!("{quality}/{key}"));
    }

    /// A still-valid earlier result for `cache_key` (its ticket must also still exist).
    async fn memo(&self, cache_key: &str) -> Option<Resolved> {
        let resolved = self.resolved.lock().await;
        let (deadline, hit) = resolved.get(cache_key)?;
        (Instant::now() < *deadline && locked(&self.tickets).contains_key(&hit.ticket))
            .then(|| hit.clone())
    }

    fn flight(&self, cache_key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut flights = locked(&self.flights);
        flights.retain(|_, f| Arc::strong_count(f) > 1);
        flights.entry(cache_key.to_owned()).or_default().clone()
    }

    async fn load_disk_cache(&self, key: &str) -> Option<Resolved> {
        let dir = self.cache_root.join("cache");
        let meta: serde_json::Value = serde_json::from_slice(
            &tokio::fs::read(dir.join(format!("{key}.json")))
                .await
                .ok()?,
        )
        .ok()?;
        let path = dir.join(format!("{key}.audio"));
        path.is_file().then(|| {
            self.grant(
                Input::File(path),
                meta["mime"].as_str().unwrap_or("audio/mp4").into(),
                None,
            )
        })
    }

    /// Resolve in the background so the later click finds it cached. Failures are ignored.
    pub fn prefetch(self: &Arc<Self>, key: &str, quality: &str) {
        // A SoundCloud lookup downloads the whole song: only when it is really played.
        if !video_key(key) || soundcloud_id(key).is_some() {
            return;
        }
        let cache_key = format!("{quality}/{key}");
        {
            let mut inflight = locked(&self.inflight);
            if inflight.len() >= MAX_PREFETCH || !inflight.insert(cache_key.clone()) {
                return;
            }
        }
        let (me, key, quality) = (self.clone(), key.to_owned(), quality.to_owned());
        tokio::spawn(async move {
            let _ = me.resolve(&key, &quality).await;
            locked(&me.inflight).remove(&cache_key);
        });
    }

    async fn remember(&self, cache_key: String, expires: Option<u64>, result: &Resolved) {
        let now = Instant::now();
        let ttl = resolve::memo_ttl(expires, resolve::unix_now());
        let mut resolved = self.resolved.lock().await;
        resolved.retain(|_, (deadline, _)| *deadline > now);
        if resolved.len() >= MAX_MEMOS {
            if let Some(oldest) = resolved
                .iter()
                .min_by_key(|(_, (deadline, _))| *deadline)
                .map(|(k, _)| k.clone())
            {
                resolved.remove(&oldest);
            }
        }
        resolved.insert(cache_key, (now + ttl, result.clone()));
    }
}

// Local-only tests (see build.rs); `include!` keeps rustfmt from looking for the file.
#[cfg(all(test, private_tests))]
mod tests {
    include!("media_tests.rs");
}

// Local-only tests (see build.rs); `include!` keeps rustfmt from looking for the file.
#[cfg(all(test, private_tests))]
mod chunk_tests {
    include!("media_chunk_tests.rs");
}

// Local-only tests (see build.rs); `include!` keeps rustfmt from looking for the file.
#[cfg(all(test, private_tests))]
mod hardening_tests {
    include!("media_hardening_tests.rs");
}

#[cfg(all(test, debug_assertions))]
mod force_fail_tests {
    use super::{super::provider::ProviderId, force_fail_matches};

    #[test]
    fn force_fail_matches_known_providers_only() {
        assert!(force_fail_matches(ProviderId::YouTube, "youtube"));
        assert!(force_fail_matches(ProviderId::SoundCloud, " SoundCloud "));
        assert!(force_fail_matches(ProviderId::Audius, "audius"));
        assert!(force_fail_matches(ProviderId::Jamendo, "jamendo"));
        assert!(force_fail_matches(ProviderId::InternetArchive, "archive"));
        assert!(force_fail_matches(ProviderId::InternetArchive, "ia"));
        assert!(!force_fail_matches(ProviderId::YouTube, "audius"));
        assert!(!force_fail_matches(ProviderId::Local, "local"));
    }
}
