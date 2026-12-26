//! Podcast RSS/Atom fetching, iTunes Search API, OPML import/export, and cover caching.
//! Zero requests are sent unless the user enables Podcasts in Settings.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use roxmltree::{Document, Node, ParsingOptions};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::error::MediaError;
use super::radio::{is_public_ip, open_pinned_with_headers, validate_stream_url};
use crate::store::podcasts::{episode_id, PodcastEpisode, PodcastFeed, MAX_EPISODES_PER_FEED};

fn validate_remote_url(raw: &str) -> Result<(), MediaError> {
    let (_, host, _) = validate_stream_url(raw)?;
    if host.eq_ignore_ascii_case("localhost") {
        return Err(MediaError::DisallowedAddress);
    }
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
        if !is_public_ip(ip) {
            return Err(MediaError::DisallowedAddress);
        }
    }
    Ok(())
}

fn is_safe_remote_url(raw: &str) -> bool {
    validate_remote_url(raw).is_ok()
}

pub const MAX_FEED_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_COVER_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_COVER_DIMENSION: u32 = 4096;
pub const MAX_XML_NODES: u32 = 100_000;
pub const MAX_DESC_CHARS: usize = 2000;
pub const MAX_OPML_FEEDS: usize = 500;
const SEARCH_CACHE_TTL: Duration = Duration::from_secs(600);
pub const MAX_SEARCH_CACHE_ENTRIES: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PodcastSearchResult {
    pub title: String,
    pub author: String,
    pub feed_url: String,
    pub artwork_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpmlEntry {
    pub title: String,
    pub feed_url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FeedFetchOutcome {
    NotModified,
    Updated(Box<PodcastFeed>),
}

/// Bounded TTL search cache preventing unbounded growth across distinct queries (N03).
struct BoundedSearchCache {
    entries: HashMap<String, (Instant, Vec<PodcastSearchResult>)>,
    max_entries: usize,
    ttl: Duration,
}

impl BoundedSearchCache {
    fn new(max_entries: usize, ttl: Duration) -> Self {
        Self {
            entries: HashMap::new(),
            max_entries: max_entries.max(1),
            ttl,
        }
    }

    fn prune_expired(&mut self, now: Instant) {
        self.entries
            .retain(|_, (at, _)| now.saturating_duration_since(*at) < self.ttl);
    }

    fn get_at(&mut self, key: &str, now: Instant) -> Option<Vec<PodcastSearchResult>> {
        self.prune_expired(now);
        self.entries.get(key).map(|(_, v)| v.clone())
    }

    fn insert_at(&mut self, key: String, results: Vec<PodcastSearchResult>, now: Instant) {
        self.prune_expired(now);
        if !self.entries.contains_key(&key) {
            while self.entries.len() >= self.max_entries {
                let oldest = self
                    .entries
                    .iter()
                    .min_by_key(|(_, (at, _))| *at)
                    .map(|(k, _)| k.clone());
                match oldest {
                    Some(k) => {
                        self.entries.remove(&k);
                    }
                    None => break,
                }
            }
        }
        self.entries.insert(key, (now, results));
    }
}

static SEARCH_CACHE: OnceLock<Mutex<BoundedSearchCache>> = OnceLock::new();
static EPISODE_REGISTRY: OnceLock<Mutex<HashMap<String, PodcastEpisode>>> = OnceLock::new();
static NO_RANGE_PODCASTS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
static SUB_GENERATIONS: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();

/// Current monotonic lifetime generation for a podcast feed URL (N02).
pub fn subscription_generation(feed_url: &str) -> u64 {
    SUB_GENERATIONS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(feed_url)
        .copied()
        .unwrap_or(0)
}

/// Advance the lifetime generation for a feed URL on subscribe/unsubscribe (N02).
/// Invalidates any in-flight refresh started under an older subscription lifetime.
pub fn bump_subscription_generation(feed_url: &str) -> u64 {
    let mut map = SUB_GENERATIONS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let next = map.get(feed_url).copied().unwrap_or(0).saturating_add(1);
    map.insert(feed_url.to_owned(), next);
    next
}

pub fn is_no_range_podcast(track_id: &str) -> bool {
    NO_RANGE_PODCASTS
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(track_id)
}

pub fn clear_no_range_podcast(track_id: &str) {
    NO_RANGE_PODCASTS
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(track_id);
}

/// Stream a podcast enclosure through the loopback proxy with public-IP pinning and Range support.
/// Detects hosts that ignore `Range` on non-zero seeks and records them in `NO_RANGE_PODCASTS`.
pub async fn serve_podcast_stream(
    track_id: String,
    url: String,
    range: Option<&str>,
) -> Result<axum::response::Response, MediaError> {
    use axum::body::Body;
    use axum::http::StatusCode;
    use axum::response::Response;

    let mut hdrs: Vec<(&str, &str)> = Vec::new();
    if let Some(r) = range {
        hdrs.push(("Range", r));
    }
    let (resp, _) = open_pinned_with_headers(&url, &hdrs).await?;
    let status = resp.status();
    let ctype = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("audio/mpeg")
        .to_owned();
    let lower_ct = ctype.to_ascii_lowercase();
    if lower_ct.starts_with("text/html") {
        return Err(MediaError::BadResponse);
    }

    let is_nonzero_range = range.is_some_and(|r| !r.starts_with("bytes=0-"));
    let accept_ranges = resp
        .headers()
        .get(reqwest::header::ACCEPT_RANGES)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if (is_nonzero_range && status != reqwest::StatusCode::PARTIAL_CONTENT)
        || accept_ranges.eq_ignore_ascii_case("none")
    {
        NO_RANGE_PODCASTS
            .get_or_init(|| Mutex::new(HashSet::new()))
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(track_id);
    }

    let mut builder = Response::builder()
        .status(StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::OK))
        .header(axum::http::header::CONTENT_TYPE, ctype)
        .header(axum::http::header::CACHE_CONTROL, "no-store");

    for name in [
        reqwest::header::CONTENT_LENGTH,
        reqwest::header::CONTENT_RANGE,
        reqwest::header::ACCEPT_RANGES,
    ] {
        if let Some(val) = resp.headers().get(&name).and_then(|v| v.to_str().ok()) {
            builder = builder.header(name.as_str(), val);
        }
    }

    let stream = resp
        .bytes_stream()
        .map(|chunk| chunk.map_err(|_| std::io::Error::other("podcast stream error")));
    builder
        .body(Body::from_stream(stream))
        .map_err(|_| MediaError::BadResponse)
}

fn reconcile_episode_map(
    map: &mut HashMap<String, PodcastEpisode>,
    feeds: &[PodcastFeed],
    pinned_ids: &HashSet<String>,
) {
    let mut live = HashSet::new();
    for feed in feeds {
        for ep in &feed.episodes {
            live.insert(ep.id.clone());
            map.insert(ep.id.clone(), ep.clone());
        }
    }
    map.retain(|id, _| live.contains(id) || pinned_ids.contains(id));
}

pub fn remember_episodes(feeds: &[PodcastFeed]) {
    let lock = EPISODE_REGISTRY.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = lock.lock().unwrap_or_else(PoisonError::into_inner);
    for feed in feeds {
        for ep in &feed.episodes {
            map.insert(ep.id.clone(), ep.clone());
        }
    }
}

/// Reconcile the in-memory episode registry to current subscribed feeds plus explicitly pinned
/// IDs (active playback / offline downloads), evicting stale unsubscribed entries (N03).
pub fn reconcile_episodes(feeds: &[PodcastFeed], pinned_ids: &HashSet<String>) {
    let lock = EPISODE_REGISTRY.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = lock.lock().unwrap_or_else(PoisonError::into_inner);
    reconcile_episode_map(&mut map, feeds, pinned_ids);
}

pub fn registered_episode(id: &str) -> Option<PodcastEpisode> {
    EPISODE_REGISTRY
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(id)
        .cloned()
}

#[derive(Deserialize)]
struct ItunesResponse {
    #[serde(default)]
    results: Vec<ItunesItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItunesItem {
    #[serde(default)]
    collection_name: String,
    #[serde(default)]
    artist_name: String,
    #[serde(default)]
    feed_url: String,
    artwork_url_600: Option<String>,
    artwork_url_100: Option<String>,
}

pub async fn search_itunes(query: &str) -> Result<Vec<PodcastSearchResult>, MediaError> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let key = q.to_lowercase();
    {
        let lock = SEARCH_CACHE.get_or_init(|| {
            Mutex::new(BoundedSearchCache::new(
                MAX_SEARCH_CACHE_ENTRIES,
                SEARCH_CACHE_TTL,
            ))
        });
        let mut guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cached) = guard.get_at(&key, Instant::now()) {
            return Ok(cached);
        }
    }

    let mut url = reqwest::Url::parse("https://itunes.apple.com/search")
        .map_err(|_| MediaError::BadResponse)?;
    url.query_pairs_mut()
        .append_pair("media", "podcast")
        .append_pair("entity", "podcast")
        .append_pair("limit", "25")
        .append_pair("term", q);

    let (resp, _) = open_pinned_with_headers(url.as_str(), &[]).await?;
    let bytes = read_capped_bytes(resp, 2 * 1024 * 1024).await?;
    let parsed: ItunesResponse =
        serde_json::from_slice(&bytes).map_err(|_| MediaError::BadResponse)?;
    let results: Vec<PodcastSearchResult> = parsed
        .results
        .into_iter()
        .filter(|r| !r.feed_url.trim().is_empty())
        .map(|r| PodcastSearchResult {
            title: strip_html(&r.collection_name),
            author: strip_html(&r.artist_name),
            feed_url: r.feed_url,
            artwork_url: r.artwork_url_600.or(r.artwork_url_100),
        })
        .collect();

    let lock = SEARCH_CACHE.get_or_init(|| {
        Mutex::new(BoundedSearchCache::new(
            MAX_SEARCH_CACHE_ENTRIES,
            SEARCH_CACHE_TTL,
        ))
    });
    let mut guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
    guard.insert_at(key, results.clone(), Instant::now());
    Ok(results)
}

async fn read_capped_bytes(
    resp: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, MediaError> {
    if let Some(len) = resp.content_length() {
        if len as usize > max_bytes {
            return Err(MediaError::BadResponse);
        }
    }
    let mut stream = resp.bytes_stream();
    let mut out = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| MediaError::Network("body".into()))?;
        if out.len().saturating_add(chunk.len()) > max_bytes {
            return Err(MediaError::BadResponse);
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

pub async fn fetch_and_parse_feed(
    feed_url: &str,
    etag: Option<&str>,
    last_modified: Option<&str>,
) -> Result<FeedFetchOutcome, MediaError> {
    validate_remote_url(feed_url)?;
    let mut headers: Vec<(&str, &str)> = Vec::new();
    if let Some(e) = etag.filter(|s| !s.is_empty()) {
        headers.push(("If-None-Match", e));
    }
    if let Some(m) = last_modified.filter(|s| !s.is_empty()) {
        headers.push(("If-Modified-Since", m));
    }
    let (resp, final_url) = open_pinned_with_headers(feed_url, &headers).await?;
    if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(FeedFetchOutcome::NotModified);
    }
    let next_etag = resp
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let next_last_mod = resp
        .headers()
        .get(reqwest::header::LAST_MODIFIED)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let ct_charset = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(extract_charset);
    let bytes = read_capped_bytes(resp, MAX_FEED_BYTES).await?;
    let mut feed = parse_feed_bytes(&final_url, &bytes, ct_charset.as_deref())?;
    feed.url = feed_url.to_owned();
    feed.etag = next_etag;
    feed.last_modified = next_last_mod;
    feed.last_refreshed_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    Ok(FeedFetchOutcome::Updated(Box::new(feed)))
}

fn extract_charset(header: &str) -> Option<String> {
    header.split(';').skip(1).find_map(|part| {
        let (k, v) = part.split_once('=')?;
        if k.trim().eq_ignore_ascii_case("charset") {
            Some(v.trim().trim_matches('"').trim_matches('\'').to_owned())
        } else {
            None
        }
    })
}

fn extract_xml_prolog_encoding(bytes: &[u8]) -> Option<String> {
    let head = &bytes[..bytes.len().min(256)];
    let text = String::from_utf8_lossy(head);
    let idx = text.find("encoding=")?;
    let rest = &text[idx + "encoding=".len()..];
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let end = rest[1..].find(quote)?;
    Some(rest[1..1 + end].to_owned())
}

/// Decode raw feed bytes using HTTP charset or XML declaration, defaulting to UTF-8.
pub fn decode_xml_bytes(bytes: &[u8], http_charset: Option<&str>) -> String {
    let label = http_charset
        .map(str::to_owned)
        .or_else(|| extract_xml_prolog_encoding(bytes));
    let decoded = if let Some(lbl) = label {
        if let Some(enc) = encoding_rs::Encoding::for_label(lbl.as_bytes()) {
            let (cow, _, _) = enc.decode(bytes);
            cow.into_owned()
        } else {
            String::from_utf8_lossy(bytes).into_owned()
        }
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    decoded.trim_start_matches('\u{FEFF}').to_owned()
}

/// Parse RSS or Atom XML bytes cleanly, rejecting DOCTYPEs and capping XML nodes.
pub fn parse_feed_bytes(
    feed_url: &str,
    bytes: &[u8],
    http_charset: Option<&str>,
) -> Result<PodcastFeed, MediaError> {
    if bytes.len() > MAX_FEED_BYTES {
        return Err(MediaError::BadResponse);
    }
    let xml = decode_xml_bytes(bytes, http_charset);
    let opts = ParsingOptions {
        allow_dtd: false,
        nodes_limit: MAX_XML_NODES,
    };
    let doc = Document::parse_with_options(&xml, opts).map_err(|_| MediaError::InvalidFeed)?;
    let root = doc.root_element();
    if root.tag_name().name().eq_ignore_ascii_case("rss") || find_child(root, "channel").is_some() {
        parse_rss(feed_url, root)
    } else if root.tag_name().name().eq_ignore_ascii_case("feed") {
        parse_atom(feed_url, root)
    } else {
        Err(MediaError::InvalidFeed)
    }
}

fn find_child<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
    node.children()
        .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case(name))
}

fn child_text(node: Node<'_, '_>, name: &str) -> Option<String> {
    let el = find_child(node, name)?;
    let mut text = String::new();
    for d in el.descendants().filter(|d| d.is_text()) {
        if let Some(t) = d.text() {
            text.push_str(t);
        }
    }
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn parse_rss(feed_url: &str, root: Node<'_, '_>) -> Result<PodcastFeed, MediaError> {
    let channel = find_child(root, "channel").ok_or(MediaError::BadResponse)?;
    let title = strip_html(child_text(channel, "title").as_deref().unwrap_or("Podcast"));
    let author = strip_html(
        child_text(channel, "author")
            .or_else(|| child_text(channel, "managingEditor"))
            .as_deref()
            .unwrap_or(""),
    );
    let description = cap_chars(
        &strip_html(
            child_text(channel, "description")
                .or_else(|| child_text(channel, "summary"))
                .as_deref()
                .unwrap_or(""),
        ),
        MAX_DESC_CHARS,
    );
    let cover_url = channel
        .children()
        .find(|n| {
            n.is_element()
                && n.tag_name().name().eq_ignore_ascii_case("image")
                && n.attribute("href").is_some()
        })
        .and_then(|n| n.attribute("href"))
        .map(str::to_owned)
        .or_else(|| find_child(channel, "image").and_then(|img| child_text(img, "url")));

    let mut seen_guids = HashSet::new();
    let mut episodes = Vec::new();
    for item in channel
        .children()
        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("item"))
    {
        if episodes.len() >= MAX_EPISODES_PER_FEED {
            break;
        }
        let Some(enc) = find_child(item, "enclosure") else {
            continue;
        };
        let Some(audio_url) = enc
            .attribute("url")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if !is_safe_remote_url(audio_url) {
            continue;
        }
        let guid = child_text(item, "guid")
            .or_else(|| child_text(item, "link"))
            .unwrap_or_else(|| audio_url.to_owned());
        if !seen_guids.insert(guid.clone()) {
            continue;
        }
        let ep_title = strip_html(
            child_text(item, "title")
                .as_deref()
                .unwrap_or("Untitled Episode"),
        );
        let ep_desc = cap_chars(
            &strip_html(
                child_text(item, "description")
                    .or_else(|| child_text(item, "summary"))
                    .as_deref()
                    .unwrap_or(""),
            ),
            MAX_DESC_CHARS,
        );
        let duration_ms = child_text(item, "duration")
            .and_then(|s| parse_duration_ms(&s))
            .unwrap_or(0);
        let content_length = enc
            .attribute("length")
            .and_then(|s| s.trim().parse::<u64>().ok())
            .filter(|&n| n > 0);
        episodes.push(PodcastEpisode {
            id: episode_id(feed_url, &guid),
            guid,
            title: ep_title,
            description: ep_desc,
            audio_url: audio_url.to_owned(),
            published_ms: 0,
            duration_ms,
            resume_ms: 0,
            played: false,
            content_length,
        });
    }

    Ok(PodcastFeed {
        url: feed_url.to_owned(),
        title,
        author,
        description,
        cover_url,
        episodes,
        ..Default::default()
    })
}

fn parse_atom(feed_url: &str, root: Node<'_, '_>) -> Result<PodcastFeed, MediaError> {
    let title = strip_html(child_text(root, "title").as_deref().unwrap_or("Podcast"));
    let author = find_child(root, "author")
        .and_then(|a| child_text(a, "name"))
        .map(|s| strip_html(&s))
        .unwrap_or_default();
    let description = cap_chars(
        &strip_html(child_text(root, "subtitle").as_deref().unwrap_or("")),
        MAX_DESC_CHARS,
    );
    let mut seen_guids = HashSet::new();
    let mut episodes = Vec::new();
    for entry in root
        .children()
        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("entry"))
    {
        if episodes.len() >= MAX_EPISODES_PER_FEED {
            break;
        }
        let audio_url = entry
            .children()
            .find(|n| {
                n.is_element()
                    && n.tag_name().name().eq_ignore_ascii_case("link")
                    && n.attribute("rel") == Some("enclosure")
                    && n.attribute("href").is_some()
            })
            .and_then(|n| n.attribute("href"))
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let Some(audio_url) = audio_url else {
            continue;
        };
        if !is_safe_remote_url(audio_url) {
            continue;
        }
        let guid = child_text(entry, "id").unwrap_or_else(|| audio_url.to_owned());
        if !seen_guids.insert(guid.clone()) {
            continue;
        }
        let ep_title = strip_html(
            child_text(entry, "title")
                .as_deref()
                .unwrap_or("Untitled Episode"),
        );
        let ep_desc = cap_chars(
            &strip_html(
                child_text(entry, "summary")
                    .or_else(|| child_text(entry, "content"))
                    .as_deref()
                    .unwrap_or(""),
            ),
            MAX_DESC_CHARS,
        );
        episodes.push(PodcastEpisode {
            id: episode_id(feed_url, &guid),
            guid,
            title: ep_title,
            description: ep_desc,
            audio_url: audio_url.to_owned(),
            ..Default::default()
        });
    }
    Ok(PodcastFeed {
        url: feed_url.to_owned(),
        title,
        author,
        description,
        episodes,
        ..Default::default()
    })
}

/// Parse `itunes:duration` (`HH:MM:SS`, `MM:SS`, or raw seconds) to milliseconds.
pub fn parse_duration_ms(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    let secs: u64 = match parts.as_slice() {
        [s] => s.trim().parse::<f64>().ok()?.round().max(0.0) as u64,
        [m, s] => {
            m.trim().parse::<u64>().ok()?.saturating_mul(60) + s.trim().parse::<u64>().ok()?
        }
        [h, m, s] => h
            .trim()
            .parse::<u64>()
            .ok()?
            .saturating_mul(3600)
            .saturating_add(m.trim().parse::<u64>().ok()?.saturating_mul(60))
            .saturating_add(s.trim().parse::<u64>().ok()?),
        _ => return None,
    };
    Some(secs.saturating_mul(1000))
}

/// Strip HTML tags, decode common entities, and collapse whitespace to plain text.
pub fn strip_html(raw: &str) -> String {
    let mut no_tags = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                if in_tag {
                    in_tag = false;
                    no_tags.push(' ');
                } else {
                    no_tags.push('>');
                }
            }
            _ if !in_tag => no_tags.push(ch),
            _ => {}
        }
    }
    let decoded = no_tags
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ");
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cap_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Validate cover image magic bytes (JPEG, PNG, WebP, GIF only; rejects SVG) and pixel bounds.
pub fn validate_cover_image(bytes: &[u8]) -> Option<&'static str> {
    if bytes.is_empty() || bytes.len() > MAX_COVER_BYTES {
        return None;
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        if let Some((w, h)) = jpeg_dimensions(bytes) {
            if w > MAX_COVER_DIMENSION || h > MAX_COVER_DIMENSION || w == 0 || h == 0 {
                return None;
            }
        }
        return Some("jpg");
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) && bytes.len() >= 24 {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        if w == 0 || h == 0 || w > MAX_COVER_DIMENSION || h > MAX_COVER_DIMENSION {
            return None;
        }
        return Some("png");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }
    if bytes.len() >= 10 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
        let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
        if w == 0 || h == 0 || w > MAX_COVER_DIMENSION || h > MAX_COVER_DIMENSION {
            return None;
        }
        return Some("gif");
    }
    None
}

fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    while i + 4 < bytes.len() {
        if bytes[i] != 0xFF {
            i += 1;
            continue;
        }
        let marker = bytes[i + 1];
        if marker == 0xD8 || marker == 0xD9 || (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            i += 2;
            continue;
        }
        let seg_len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
        if seg_len < 2 || i + 2 + seg_len > bytes.len() {
            return None;
        }
        if matches!(marker, 0xC0..=0xC2) && seg_len >= 7 {
            let h = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
            let w = u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]) as u32;
            return Some((w, h));
        }
        i += 2 + seg_len;
    }
    None
}

/// Download cover art through public-IP pinning, validate format & dimensions, and cache it under `covers/`.
pub async fn fetch_and_cache_cover(cover_url: &str, covers_dir: &Path) -> Option<String> {
    if !is_safe_remote_url(cover_url) {
        return None;
    }
    let (resp, _) = open_pinned_with_headers(cover_url, &[]).await.ok()?;
    let bytes = read_capped_bytes(resp, MAX_COVER_BYTES).await.ok()?;
    let ext = validate_cover_image(&bytes)?;
    let mut h = Sha256::new();
    h.update(cover_url.as_bytes());
    let digest = h.finalize();
    let hex: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
    let file_name = format!("podcov-{hex}.{ext}");
    std::fs::create_dir_all(covers_dir).ok()?;
    crate::store::persist::write_atomic(covers_dir, &file_name, &bytes).ok()?;
    Some(file_name)
}

/// Parse OPML 2.0 XML safely (no DTD, max 500 feeds).
pub fn parse_opml(bytes: &[u8]) -> Result<Vec<OpmlEntry>, MediaError> {
    if bytes.len() > MAX_FEED_BYTES {
        return Err(MediaError::BadResponse);
    }
    let xml = decode_xml_bytes(bytes, None);
    let doc = Document::parse_with_options(
        &xml,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: MAX_XML_NODES,
        },
    )
    .map_err(|_| MediaError::BadResponse)?;
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for node in doc.descendants() {
        if !node.is_element() || !node.tag_name().name().eq_ignore_ascii_case("outline") {
            continue;
        }
        let Some(url) = node
            .attribute("xmlUrl")
            .or_else(|| node.attribute("xmlurl"))
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if !is_safe_remote_url(url) || !seen.insert(url.to_owned()) {
            continue;
        }
        let title = node
            .attribute("title")
            .or_else(|| node.attribute("text"))
            .map(strip_html)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| url.to_owned());
        out.push(OpmlEntry {
            title,
            feed_url: url.to_owned(),
        });
        if out.len() > MAX_OPML_FEEDS {
            return Err(MediaError::BadResponse);
        }
    }
    Ok(out)
}

/// Export subscribed podcast feeds as OPML 2.0 XML.
pub fn export_opml(feeds: &[PodcastFeed]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<opml version=\"2.0\">\n  <head><title>Whytify Podcasts</title></head>\n  <body>\n",
    );
    for f in feeds {
        let title = xml_escape(&f.title);
        let url = xml_escape(&f.url);
        out.push_str(&format!(
            "    <outline type=\"rss\" text=\"{title}\" title=\"{title}\" xmlUrl=\"{url}\" />\n"
        ));
    }
    out.push_str("  </body>\n</opml>\n");
    out
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_doctype_and_entity_bombs() {
        let dtd = br#"<?xml version="1.0"?>
<!DOCTYPE rss [<!ENTITY lol "lol"><!ENTITY lol2 "&lol;&lol;">]>
<rss version="2.0"><channel><title>&lol2;</title></channel></rss>"#;
        assert!(parse_feed_bytes("https://example.com/rss", dtd, None).is_err());
        assert!(parse_opml(dtd).is_err());
    }

    #[test]
    fn rejects_huge_feed_exceeding_node_limit() {
        let mut xml = String::from("<rss version=\"2.0\"><channel><title>Big</title>");
        for i in 0..100_050 {
            xml.push_str(&format!("<x{i}/>"));
        }
        xml.push_str("</channel></rss>");
        assert!(parse_feed_bytes("https://example.com/rss", xml.as_bytes(), None).is_err());
    }

    #[test]
    fn decodes_non_utf8_and_strips_html_and_dedups_guids() {
        // windows-1252 encoded feed with HTML in title/description and duplicate guids.
        let xml_str = "<?xml version=\"1.0\" encoding=\"windows-1252\"?>
        <rss version=\"2.0\" xmlns:itunes=\"http://www.itunes.com/dtds/podcast-1.0.dtd\">
          <channel>
            <title>Caf\u{00E9} &amp; <b>Tech</b></title>
            <itunes:author>Alice</itunes:author>
            <description>&lt;p&gt;Hello &amp;amp; welcome!&lt;/p&gt;</description>
            <item>
              <guid>g1</guid>
              <title><i>Ep 1</i></title>
              <description><![CDATA[<p>First &nbsp; episode</p>]]></description>
              <enclosure url=\"https://cdn.example.com/1.mp3\" length=\"12345\" type=\"audio/mpeg\" />
              <itunes:duration>01:02:03</itunes:duration>
            </item>
            <item>
              <guid>g1</guid>
              <title>Duplicate Ep 1</title>
              <enclosure url=\"https://cdn.example.com/1-dup.mp3\" type=\"audio/mpeg\" />
            </item>
            <item>
              <guid>g2</guid>
              <title>SSRF Private IP</title>
              <enclosure url=\"http://127.0.0.1/evil.mp3\" type=\"audio/mpeg\" />
            </item>
          </channel>
        </rss>";
        let (encoded, _, _) = encoding_rs::WINDOWS_1252.encode(xml_str);
        let feed = parse_feed_bytes("https://example.com/feed.xml", &encoded, None).unwrap();
        assert_eq!(feed.title, "Café & Tech");
        assert_eq!(feed.episodes.len(), 1);
        assert_eq!(feed.episodes[0].title, "Ep 1");
        assert_eq!(feed.episodes[0].description, "First episode");
        assert_eq!(feed.episodes[0].duration_ms, 3_723_000);
        assert_eq!(feed.episodes[0].content_length, Some(12345));
    }

    #[test]
    fn cover_validation_accepts_raster_and_rejects_svg_and_oversized() {
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&512u32.to_be_bytes());
        png.extend_from_slice(&512u32.to_be_bytes());
        assert_eq!(validate_cover_image(&png), Some("png"));

        let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>";
        assert_eq!(validate_cover_image(svg), None);

        let mut big_png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        big_png.extend_from_slice(&13u32.to_be_bytes());
        big_png.extend_from_slice(b"IHDR");
        big_png.extend_from_slice(&5000u32.to_be_bytes());
        big_png.extend_from_slice(&5000u32.to_be_bytes());
        assert_eq!(validate_cover_image(&big_png), None);
    }

    #[test]
    fn opml_round_trips_and_enforces_500_feed_cap() {
        let feeds = vec![PodcastFeed {
            url: "https://example.com/a.xml".into(),
            title: "Show & More".into(),
            ..Default::default()
        }];
        let xml = export_opml(&feeds);
        let parsed = parse_opml(xml.as_bytes()).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].title, "Show & More");
        assert_eq!(parsed[0].feed_url, "https://example.com/a.xml");

        let mut too_many = String::from("<opml version=\"2.0\"><body>");
        for i in 0..501 {
            too_many.push_str(&format!(
                "<outline type=\"rss\" xmlUrl=\"https://example.com/{i}.xml\" />"
            ));
        }
        too_many.push_str("</body></opml>");
        assert!(parse_opml(too_many.as_bytes()).is_err());
    }

    #[test]
    fn rejects_over_10mb_feed() {
        let big = vec![b'a'; MAX_FEED_BYTES + 1];
        assert!(parse_feed_bytes("https://example.com/rss", &big, None).is_err());
    }

    #[test]
    fn ssrf_blocks_private_loopback_link_local_credentials_and_schemes() {
        assert_eq!(
            validate_remote_url("http://127.0.0.1/feed.xml"),
            Err(MediaError::DisallowedAddress)
        );
        assert_eq!(
            validate_remote_url("http://10.0.0.1/feed.xml"),
            Err(MediaError::DisallowedAddress)
        );
        assert_eq!(
            validate_remote_url("http://192.168.1.1/feed.xml"),
            Err(MediaError::DisallowedAddress)
        );
        assert_eq!(
            validate_remote_url("http://169.254.169.254/latest/meta-data"),
            Err(MediaError::DisallowedAddress)
        );
        assert_eq!(
            validate_remote_url("http://user:pass@example.com/feed.xml"),
            Err(MediaError::CredentialsInUrl)
        );
        assert_eq!(
            validate_remote_url("ftp://example.com/feed.xml"),
            Err(MediaError::UnsupportedScheme)
        );
        assert_eq!(
            validate_remote_url("not a url"),
            Err(MediaError::InvalidUrl)
        );
    }

    #[test]
    fn no_range_flag_records_and_clears_cleanly() {
        let id = "pod-fedcba9876543210";
        clear_no_range_podcast(id);
        assert!(!is_no_range_podcast(id));
        NO_RANGE_PODCASTS
            .get_or_init(|| Mutex::new(HashSet::new()))
            .lock()
            .unwrap()
            .insert(id.to_owned());
        assert!(is_no_range_podcast(id));
        clear_no_range_podcast(id);
        assert!(!is_no_range_podcast(id));
    }

    #[test]
    fn n03_search_cache_bounds_capacity_and_prunes_expired_entries() {
        let t0 = Instant::now();
        let mut cache = BoundedSearchCache::new(3, Duration::from_secs(60));
        let item = |name: &str| {
            vec![PodcastSearchResult {
                title: name.into(),
                author: String::new(),
                feed_url: format!("https://example.com/{name}.xml"),
                artwork_url: None,
            }]
        };
        cache.insert_at("a".into(), item("a"), t0);
        cache.insert_at("b".into(), item("b"), t0 + Duration::from_secs(1));
        cache.insert_at("c".into(), item("c"), t0 + Duration::from_secs(2));
        assert_eq!(cache.entries.len(), 3);

        // Inserting a 4th distinct key evicts the oldest ("a").
        cache.insert_at("d".into(), item("d"), t0 + Duration::from_secs(3));
        assert_eq!(cache.entries.len(), 3);
        assert!(cache.get_at("a", t0 + Duration::from_secs(4)).is_none());
        assert!(cache.get_at("b", t0 + Duration::from_secs(4)).is_some());

        // TTL expiration removes stale entries automatically.
        assert!(cache.get_at("d", t0 + Duration::from_secs(64)).is_none());
        assert!(cache.entries.is_empty());
    }

    #[test]
    fn n03_episode_registry_reconciles_unsubscribed_while_keeping_pinned() {
        let ep = |id: &str| PodcastEpisode {
            id: id.into(),
            guid: id.into(),
            title: id.into(),
            ..Default::default()
        };
        let mut map = HashMap::new();
        map.insert("pod-old".into(), ep("pod-old"));
        map.insert("pod-active".into(), ep("pod-active"));

        let feeds = vec![PodcastFeed {
            url: "https://example.com/rss".into(),
            episodes: vec![ep("pod-live")],
            ..Default::default()
        }];
        let mut pinned = HashSet::new();
        pinned.insert("pod-active".into());

        reconcile_episode_map(&mut map, &feeds, &pinned);
        assert!(map.contains_key("pod-live"));
        assert!(map.contains_key("pod-active"));
        assert!(!map.contains_key("pod-old"));
    }

    #[test]
    fn n02_subscription_generation_advances_monotonically() {
        let url = "https://example.com/n02-gen-test.xml";
        let g0 = subscription_generation(url);
        let g1 = bump_subscription_generation(url);
        let g2 = bump_subscription_generation(url);
        assert!(g1 > g0);
        assert!(g2 > g1);
    }
}
