//! Internet Radio via Radio Browser directory + pinned public-IP HTTP/HTTPS streaming and ICY
//! metadata stripping. Zero requests are sent unless the user enables Radio in Settings.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::StatusCode;
use axum::response::Response;
use futures_util::StreamExt;
use reqwest::redirect::Policy;
use reqwest::Url;
use serde::Deserialize;

use super::error::MediaError;
use crate::model::RadioStation;

pub const USER_AGENT: &str = concat!("Whytify/", env!("CARGO_PKG_VERSION"));
pub const MAX_REDIRECTS: usize = 5;
pub const MAX_STREAM_RECONNECTS: usize = 3;
pub const MAX_ICY_META_BYTES: usize = 4080; // 255 * 16
const MAX_PLAYLIST_WRAPPER_BYTES: usize = 64 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const HEADER_TIMEOUT: Duration = Duration::from_secs(15);

const FALLBACK_MIRRORS: [&str; 4] = [
    "https://de1.api.radio-browser.info",
    "https://fi1.api.radio-browser.info",
    "https://nl1.api.radio-browser.info",
    "https://at1.api.radio-browser.info",
];

static SESSION_MIRRORS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
static ICY_NOW_PLAYING: OnceLock<Mutex<(String, Option<String>)>> = OnceLock::new();

pub fn current_icy_title(track_id: &str) -> Option<String> {
    let lock = ICY_NOW_PLAYING.get_or_init(|| Mutex::new((String::new(), None)));
    let guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
    if guard.0 == track_id {
        guard.1.clone()
    } else {
        None
    }
}

pub fn set_icy_title(track_id: &str, title: Option<String>) {
    let lock = ICY_NOW_PLAYING.get_or_init(|| Mutex::new((String::new(), None)));
    let mut guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
    *guard = (track_id.to_owned(), title);
}

#[derive(Clone, Default)]
pub struct RadioDirectory {
    stations: Arc<Mutex<HashMap<String, RadioStation>>>,
    http: reqwest::Client,
}

impl RadioDirectory {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(HEADER_TIMEOUT)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            stations: Arc::new(Mutex::new(HashMap::new())),
            http,
        }
    }

    pub fn remember(&self, list: &[RadioStation]) {
        let mut map = self.stations.lock().unwrap_or_else(PoisonError::into_inner);
        for st in list {
            map.insert(st.track_id(), st.clone());
        }
    }

    pub fn get(&self, track_id: &str) -> Option<RadioStation> {
        self.stations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(track_id)
            .cloned()
    }

    async fn mirrors(&self) -> Vec<String> {
        {
            let guard = SESSION_MIRRORS
                .get_or_init(|| Mutex::new(Vec::new()))
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if !guard.is_empty() {
                return guard.clone();
            }
        }
        let mut list: Vec<String> = Vec::new();
        if let Ok(resp) = self
            .http
            .get("https://de1.api.radio-browser.info/json/servers")
            .send()
            .await
        {
            if let Ok(entries) = resp.json::<Vec<ServerEntry>>().await {
                for e in entries {
                    let name = e.name.trim();
                    if !name.is_empty() && name.ends_with(".api.radio-browser.info") {
                        list.push(format!("https://{name}"));
                    }
                }
            }
        }
        if list.is_empty() {
            list = FALLBACK_MIRRORS.iter().map(|s| (*s).to_owned()).collect();
        }
        // Shuffle deterministically per process start using uuid randomness.
        let seed = uuid::Uuid::new_v4().as_u128() as usize;
        if list.len() > 1 {
            let rot = seed % list.len();
            list.rotate_left(rot);
        }
        let mut guard = SESSION_MIRRORS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if guard.is_empty() {
            *guard = list.clone();
        }
        guard.clone()
    }

    pub async fn search(
        &self,
        name: &str,
        tag: &str,
        country: &str,
        language: &str,
    ) -> Result<Vec<RadioStation>, String> {
        let mut params = vec![
            ("limit", "60".to_owned()),
            ("hidebroken", "true".to_owned()),
            ("order", "votes".to_owned()),
            ("reverse", "true".to_owned()),
        ];
        if !name.trim().is_empty() {
            params.push(("name", name.trim().to_owned()));
        }
        if !tag.trim().is_empty() {
            params.push(("tag", tag.trim().to_owned()));
        }
        if !country.trim().is_empty() {
            params.push(("country", country.trim().to_owned()));
        }
        if !language.trim().is_empty() {
            params.push(("language", language.trim().to_owned()));
        }
        let path = if name.trim().is_empty()
            && tag.trim().is_empty()
            && country.trim().is_empty()
            && language.trim().is_empty()
        {
            "/json/stations/topvote/60"
        } else {
            "/json/stations/search"
        };
        let mirrors = self.mirrors().await;
        let mut last_err = "Radio Browser unavailable".to_owned();
        for base in mirrors {
            let url = format!("{base}{path}");
            let res = self.http.get(&url).query(&params).send().await;
            if let Ok(resp) = res {
                if resp.status().is_success() {
                    if let Ok(raw) = resp.json::<Vec<RbStation>>().await {
                        let out = filter_playable_stations(raw);
                        self.remember(&out);
                        return Ok(out);
                    }
                }
            }
            last_err = "Radio Browser mirror failed".to_owned();
        }
        Err(last_err)
    }

    pub async fn record_click(&self, stationuuid: &str) {
        let mirrors = self.mirrors().await;
        if let Some(base) = mirrors.first() {
            let url = format!("{base}/json/url/{stationuuid}");
            let _ = self.http.get(url).send().await;
        }
    }
}

#[derive(Debug, Deserialize)]
struct ServerEntry {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize)]
pub struct RbStation {
    #[serde(default)]
    pub stationuuid: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub url_resolved: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub codec: String,
    #[serde(default)]
    pub bitrate: u32,
    #[serde(default)]
    pub country: String,
    #[serde(default)]
    pub tags: String,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub votes: i64,
    #[serde(default)]
    pub hls: i32,
}

pub fn filter_playable_stations(raw: Vec<RbStation>) -> Vec<RadioStation> {
    raw.into_iter()
        .filter(|s| s.hls == 0 && !s.stationuuid.is_empty() && !s.name.trim().is_empty())
        .filter_map(|s| {
            let stream_url = if s.url_resolved.trim().is_empty() {
                s.url.trim().to_owned()
            } else {
                s.url_resolved.trim().to_owned()
            };
            let lower = stream_url.to_ascii_lowercase();
            if lower.contains(".m3u8") || validate_stream_url(&stream_url).is_err() {
                return None;
            }
            Some(RadioStation {
                stationuuid: s.stationuuid,
                name: s.name.trim().to_owned(),
                url_resolved: stream_url,
                codec: s.codec.trim().to_owned(),
                bitrate: s.bitrate,
                country: s.country.trim().to_owned(),
                tags: s.tags.trim().to_owned(),
                language: s.language.trim().to_owned(),
                votes: s.votes,
            })
        })
        .collect()
}

pub fn is_public_ip(ip: IpAddr) -> bool {
    super::providers::audius::is_public_ip(ip)
}

/// Validate a radio or podcast stream URL against our strict scheme, credential, and port policy:
/// - Scheme: `http` or `https` only
/// - No username or password embedded in the URL
/// - Port: `80`, `443`, or `1024..=65535` (privileged ports < 1024 other than 80/443 blocked)
pub fn validate_stream_url(raw: &str) -> Result<(Url, String, u16), MediaError> {
    let url = Url::parse(raw.trim()).map_err(|_| MediaError::InvalidUrl)?;
    let scheme = url.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(MediaError::UnsupportedScheme);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(MediaError::CredentialsInUrl);
    }
    let host = url
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or(MediaError::InvalidUrl)?
        .to_owned();
    let port = url.port_or_known_default().ok_or(MediaError::InvalidUrl)?;
    let port_ok = port == 80 || port == 443 || port >= 1024;
    if !port_ok {
        return Err(MediaError::DisallowedAddress);
    }
    Ok((url, host, port))
}

fn content_type_allowed(ct: &str) -> bool {
    let mime = ct
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if mime.is_empty() {
        return true;
    }
    if mime == "text/html"
        || mime.contains("mpegurl")
        || mime.contains("m3u")
        || mime == "application/xhtml+xml"
    {
        return false;
    }
    mime.starts_with("audio/")
        || mime == "application/ogg"
        || mime == "application/octet-stream"
        || mime == "binary/octet-stream"
}

async fn resolve_public_addr(
    host: &str,
    port: u16,
    allow_loopback_test: bool,
) -> Result<SocketAddr, MediaError> {
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| MediaError::Network("dns".into()))?
        .collect();
    if addrs.is_empty() {
        return Err(MediaError::Network("dns".into()));
    }
    if !allow_loopback_test && addrs.iter().any(|a| !is_public_ip(a.ip())) {
        return Err(MediaError::DisallowedAddress);
    }
    Ok(addrs[0])
}

/// Safely fetch up to `MAX_REDIRECTS` hops pinning public DNS at every hop (never connects to
/// private/loopback/link-local IPs).
pub async fn open_pinned_stream(
    initial_url: &str,
    send_icy: bool,
) -> Result<(reqwest::Response, String), MediaError> {
    let headers = if send_icy {
        vec![("Icy-MetaData", "1")]
    } else {
        Vec::new()
    };
    open_pinned_stream_inner(initial_url, &headers, false).await
}

/// Fetch `initial_url` with custom request headers (e.g. `Range`, `If-None-Match`,
/// `If-Modified-Since`) under the same public-IP pinning & redirect cap.
/// Returns `304 Not Modified` as `Ok` so conditional GET callers can skip parsing.
pub async fn open_pinned_with_headers(
    initial_url: &str,
    headers: &[(&str, &str)],
) -> Result<(reqwest::Response, String), MediaError> {
    open_pinned_stream_inner(initial_url, headers, false).await
}

async fn open_pinned_stream_inner(
    initial_url: &str,
    headers: &[(&str, &str)],
    allow_loopback_test: bool,
) -> Result<(reqwest::Response, String), MediaError> {
    let mut current = initial_url.to_owned();
    for _ in 0..=MAX_REDIRECTS {
        let (url, host, port) = validate_stream_url(&current)?;
        let addr = resolve_public_addr(&host, port, allow_loopback_test).await?;
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .resolve(&host, addr)
            .redirect(Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|_| MediaError::Network("client".into()))?;
        let mut req = client.get(url.as_str());
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let resp = tokio::time::timeout(HEADER_TIMEOUT, req.send())
            .await
            .map_err(|_| MediaError::Network("timeout".into()))?
            .map_err(|_| MediaError::Network("upstream".into()))?;

        if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
            return Ok((resp, current));
        }
        if resp.status().is_redirection() {
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or(MediaError::BadResponse)?;
            let next = url.join(loc).map_err(|_| MediaError::BadResponse)?;
            current = next.into();
            continue;
        }
        if !resp.status().is_success() {
            return Err(MediaError::BadResponse);
        }
        return Ok((resp, current));
    }
    Err(MediaError::BadResponse)
}

/// Resolve `.pls` / `.m3u` playlist wrappers (<= 64 KB, max 2 hops) to the first direct stream URL.
pub async fn resolve_wrapper_if_needed(url: &str) -> Result<String, MediaError> {
    let lower = url.to_ascii_lowercase();
    if !(lower.ends_with(".pls") || lower.ends_with(".m3u")) {
        return Ok(url.to_owned());
    }
    let (resp, final_url) = open_pinned_stream(url, false).await?;
    let bytes = resp
        .bytes()
        .await
        .map_err(|_| MediaError::Network("wrapper".into()))?;
    let slice = &bytes[..bytes.len().min(MAX_PLAYLIST_WRAPPER_BYTES)];
    let text = String::from_utf8_lossy(slice);
    parse_first_stream_from_playlist(&text, &final_url).ok_or(MediaError::BadResponse)
}

pub fn parse_first_stream_from_playlist(body: &str, base_url: &str) -> Option<String> {
    let base = Url::parse(base_url).ok();
    for line in body.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with('[') {
            continue;
        }
        let candidate = if let Some((k, v)) = t.split_once('=') {
            if k.trim().to_ascii_lowercase().starts_with("file") {
                v.trim()
            } else {
                continue;
            }
        } else {
            t
        };
        let resolved = match base.as_ref() {
            Some(b) => b.join(candidate).ok().map(String::from),
            None => Some(candidate.to_owned()),
        }?;
        if !resolved.to_ascii_lowercase().contains(".m3u8")
            && validate_stream_url(&resolved).is_ok()
        {
            return Some(resolved);
        }
    }
    None
}

/// Stateful ICY metadata stripper: strips `icy-metaint` blocks (1 length byte + up to 4080 bytes)
/// cleanly across arbitrary chunk boundaries so `<audio>` receives exact audio bytes.
pub struct IcyStripper {
    metaint: usize,
    audio_rem: usize,
    reading_len_byte: bool,
    meta_rem: usize,
    meta_buf: Vec<u8>,
}

impl IcyStripper {
    pub fn new(metaint: usize) -> Self {
        Self {
            metaint,
            audio_rem: metaint,
            reading_len_byte: false,
            meta_rem: 0,
            meta_buf: Vec::new(),
        }
    }

    pub fn push(&mut self, input: &[u8]) -> (Vec<u8>, Option<String>) {
        if self.metaint == 0 {
            return (input.to_vec(), None);
        }
        let mut audio = Vec::with_capacity(input.len());
        let mut latest_title: Option<String> = None;
        let mut i = 0;
        while i < input.len() {
            if self.reading_len_byte {
                let blocks = usize::from(input[i]);
                self.reading_len_byte = false;
                let meta_len = (blocks * 16).min(MAX_ICY_META_BYTES);
                if meta_len == 0 {
                    self.audio_rem = self.metaint;
                } else {
                    self.meta_rem = meta_len;
                    self.meta_buf.clear();
                }
                i += 1;
            } else if self.meta_rem > 0 {
                let take = self.meta_rem.min(input.len() - i);
                self.meta_buf.extend_from_slice(&input[i..i + take]);
                self.meta_rem -= take;
                i += take;
                if self.meta_rem == 0 {
                    if let Some(title) = parse_icy_stream_title(&self.meta_buf) {
                        latest_title = Some(title);
                    }
                    self.meta_buf.clear();
                    self.audio_rem = self.metaint;
                }
            } else {
                let take = self.audio_rem.min(input.len() - i);
                audio.extend_from_slice(&input[i..i + take]);
                self.audio_rem -= take;
                i += take;
                if self.audio_rem == 0 {
                    self.reading_len_byte = true;
                }
            }
        }
        (audio, latest_title)
    }
}

pub fn parse_icy_stream_title(raw: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(raw);
    let rest = text.split("StreamTitle='").nth(1)?;
    let title = rest.split("';").next()?.trim();
    (!title.is_empty()).then(|| title.to_owned())
}

/// Proxy handler for `Input::RadioStream`: resolves wrappers, pins public DNS on every hop,
/// checks Content-Type, strips ICY metadata, and performs up to `MAX_STREAM_RECONNECTS` (3)
/// bounded reconnects on mid-stream drops. Dropping the returned `Response` body immediately
/// drops the upstream TCP connection.
pub(super) async fn serve_radio_stream(
    track_id: String,
    url: String,
) -> Result<Response, MediaError> {
    let resolved = resolve_wrapper_if_needed(&url).await?;
    serve_radio_stream_inner(track_id, resolved, false).await
}

async fn serve_radio_stream_inner(
    track_id: String,
    resolved: String,
    allow_loopback_test: bool,
) -> Result<Response, MediaError> {
    let (resp, final_url) =
        open_pinned_stream_inner(&resolved, &[("Icy-MetaData", "1")], allow_loopback_test).await?;
    let ct = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    if !content_type_allowed(&ct) {
        return Err(MediaError::BadResponse);
    }
    let metaint = resp
        .headers()
        .get("icy-metaint")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<usize>().ok())
        .unwrap_or(0);

    let mut builder = Response::builder().status(StatusCode::OK);
    if !ct.is_empty() {
        builder = builder.header("content-type", ct);
    } else {
        builder = builder.header("content-type", "audio/mpeg");
    }

    struct StreamState {
        track_id: String,
        url: String,
        allow_loopback_test: bool,
        stripper: IcyStripper,
        chunks: std::pin::Pin<
            Box<dyn futures_util::Stream<Item = Result<Bytes, reqwest::Error>> + Send>,
        >,
        reconnects: usize,
    }

    let state = StreamState {
        track_id,
        url: final_url,
        allow_loopback_test,
        stripper: IcyStripper::new(metaint),
        chunks: Box::pin(resp.bytes_stream()),
        reconnects: 0,
    };

    let stream = futures_util::stream::unfold(state, |mut st| async move {
        loop {
            match st.chunks.next().await {
                Some(Ok(bytes)) => {
                    let (audio, title) = st.stripper.push(&bytes);
                    if let Some(t) = title {
                        set_icy_title(&st.track_id, Some(t));
                    }
                    return Some((Ok::<Bytes, std::io::Error>(Bytes::from(audio)), st));
                }
                Some(Err(_)) | None => {
                    if st.reconnects >= MAX_STREAM_RECONNECTS {
                        return None;
                    }
                    st.reconnects += 1;
                    let delay = Duration::from_secs((1u64 << (st.reconnects - 1)).min(4));
                    tokio::time::sleep(delay).await;
                    match open_pinned_stream_inner(
                        &st.url,
                        &[("Icy-MetaData", "1")],
                        st.allow_loopback_test,
                    )
                    .await
                    {
                        Ok((new_resp, _)) => {
                            let new_metaint = new_resp
                                .headers()
                                .get("icy-metaint")
                                .and_then(|v| v.to_str().ok())
                                .and_then(|s| s.trim().parse::<usize>().ok())
                                .unwrap_or(0);
                            st.stripper = IcyStripper::new(new_metaint);
                            st.chunks = Box::pin(new_resp.bytes_stream());
                        }
                        Err(_) => {
                            if st.reconnects >= MAX_STREAM_RECONNECTS {
                                return None;
                            }
                        }
                    }
                }
            }
        }
    });

    builder
        .body(Body::from_stream(stream))
        .map_err(|_| MediaError::BadResponse)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_policy_blocks_private_ips_credentials_bad_ports_and_odd_schemes() {
        assert!(validate_stream_url("https://stream.example.org/radio.mp3").is_ok());
        assert!(validate_stream_url("http://stream.example.org:8000/live").is_ok());
        assert!(validate_stream_url("http://user:pass@stream.example.org/live").is_err());
        assert!(validate_stream_url("ftp://stream.example.org/live.mp3").is_err());
        assert!(validate_stream_url("file:///C:/music/a.mp3").is_err());
        assert!(validate_stream_url("http://stream.example.org:22/ssh").is_err());

        assert!(!is_public_ip("127.0.0.1".parse().unwrap()));
        assert!(!is_public_ip("10.0.0.1".parse().unwrap()));
        assert!(!is_public_ip("172.16.5.1".parse().unwrap()));
        assert!(!is_public_ip("192.168.1.1".parse().unwrap()));
        assert!(!is_public_ip("169.254.169.254".parse().unwrap()));
        assert!(!is_public_ip("::1".parse().unwrap()));
        assert!(!is_public_ip("fe80::1".parse().unwrap()));
        assert!(is_public_ip("1.1.1.1".parse().unwrap()));
        assert!(is_public_ip("2606:4700:4700::1111".parse().unwrap()));
    }

    #[test]
    fn icy_stripper_preserves_exact_audio_bytes_and_extracts_title() {
        let audio_part1 = b"AUDIO_CHUNK_1___"; // 16 bytes
        let audio_part2 = b"AUDIO_CHUNK_2___"; // 16 bytes
        let meta_str = b"StreamTitle='Artist - Song';\0\0\0\0"; // 32 bytes (2 * 16)
        let mut wire = Vec::new();
        wire.extend_from_slice(audio_part1);
        wire.push(2); // 2 * 16 = 32 bytes metadata
        wire.extend_from_slice(meta_str);
        wire.extend_from_slice(audio_part2);
        wire.push(0); // 0-byte empty metadata block

        let mut stripper = IcyStripper::new(16);
        // Feed in small odd-sized chunks to test boundary handling.
        let mut out = Vec::new();
        let mut got_title = None;
        for chunk in wire.chunks(5) {
            let (a, t) = stripper.push(chunk);
            out.extend_from_slice(&a);
            if t.is_some() {
                got_title = t;
            }
        }
        assert_eq!(
            out,
            [audio_part1.as_slice(), audio_part2.as_slice()].concat()
        );
        assert_eq!(got_title.as_deref(), Some("Artist - Song"));
    }

    #[test]
    fn playlist_wrapper_parser_handles_pls_and_m3u_and_skips_hls() {
        let pls = "[playlist]\nFile1=http://stream.example.org:8000/stream\nTitle1=Test\n";
        assert_eq!(
            parse_first_stream_from_playlist(pls, "https://example.org/listen.pls").as_deref(),
            Some("http://stream.example.org:8000/stream")
        );
        let hls = "#EXTM3U\nhttps://example.org/live.m3u8\n";
        assert_eq!(
            parse_first_stream_from_playlist(hls, "https://example.org/x.m3u"),
            None
        );
    }

    #[tokio::test]
    async fn radio_stream_drop_closes_upstream_immediately_and_reconnects_up_to_three_times() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let closed = Arc::new(AtomicUsize::new(0));
        let hits_srv = hits.clone();
        let closed_srv = closed.clone();

        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let n = hits_srv.fetch_add(1, Ordering::SeqCst) + 1;
                let closed_c = closed_srv.clone();
                tokio::spawn(async move {
                    let mut req_buf = [0u8; 512];
                    let _ = sock.read(&mut req_buf).await;
                    let _ = sock
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: audio/mpeg\r\n\r\nAUDIO")
                        .await;
                    if n <= 2 {
                        let _ = sock.shutdown().await;
                    } else {
                        let mut b = [0u8; 64];
                        loop {
                            match sock.read(&mut b).await {
                                Ok(0) | Err(_) => {
                                    closed_c.fetch_add(1, Ordering::SeqCst);
                                    break;
                                }
                                Ok(_) => {}
                            }
                        }
                    }
                });
            }
        });

        let url = format!("http://127.0.0.1:{port}/live.mp3");
        let resp = serve_radio_stream_inner("radio-test".into(), url, true)
            .await
            .unwrap();
        let mut body = resp.into_body().into_data_stream();
        let mut received = Vec::new();
        while let Some(Ok(chunk)) = body.next().await {
            received.extend_from_slice(&chunk);
            if received.len() >= 15 {
                break;
            }
        }
        assert_eq!(received, b"AUDIOAUDIOAUDIO");
        assert!(hits.load(Ordering::SeqCst) >= 3);

        drop(body);
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert_eq!(closed.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn n01_conditional_304_without_location_returns_not_modified() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        async fn serve_once(raw: &'static [u8]) -> u16 {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            tokio::spawn(async move {
                if let Ok((mut sock, _)) = listener.accept().await {
                    let mut buf = [0u8; 512];
                    let _ = sock.read(&mut buf).await;
                    let _ = sock.write_all(raw).await;
                    let _ = sock.shutdown().await;
                }
            });
            port
        }

        // 304 Not Modified without Location header must succeed as NOT_MODIFIED.
        let p304 = serve_once(b"HTTP/1.1 304 Not Modified\r\nContent-Length: 0\r\n\r\n").await;
        let url_304 = format!("http://127.0.0.1:{p304}/feed.xml");
        let (resp, final_url) =
            open_pinned_stream_inner(&url_304, &[("If-None-Match", "\"abc\"")], true)
                .await
                .expect("304 without Location must not fail as BadResponse");
        assert_eq!(resp.status(), reqwest::StatusCode::NOT_MODIFIED);
        assert_eq!(final_url, url_304);

        // 302 redirect without Location header must still fail with BadResponse.
        let p302_bad = serve_once(b"HTTP/1.1 302 Found\r\nContent-Length: 0\r\n\r\n").await;
        let url_302_bad = format!("http://127.0.0.1:{p302_bad}/feed.xml");
        assert!(matches!(
            open_pinned_stream_inner(&url_302_bad, &[], true).await,
            Err(MediaError::BadResponse)
        ));

        // 302 redirect with valid Location must follow through to 200 OK.
        let p200 = serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nOK").await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let p302 = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 512];
                let _ = sock.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{p200}/dest\r\nContent-Length: 0\r\n\r\n"
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            }
        });
        let (resp, final_url) =
            open_pinned_stream_inner(&format!("http://127.0.0.1:{p302}/start"), &[], true)
                .await
                .expect("valid 302 must follow redirect");
        assert_eq!(resp.status(), reqwest::StatusCode::OK);
        assert_eq!(final_url, format!("http://127.0.0.1:{p200}/dest"));
    }
}
