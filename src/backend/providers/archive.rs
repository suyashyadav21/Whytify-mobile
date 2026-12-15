//! Internet Archive audio provider (`ia-<base64url>` or `ia-h-<hash>`).
//!
//! Endpoints (Internet Archive public APIs):
//! - Search:   `GET https://archive.org/advancedsearch.php?q=mediatype:audio AND (...)&fl[]=identifier,title,creator,licenseurl,collection&rows=10&page=1&output=json`
//! - Metadata: `GET https://archive.org/metadata/{identifier}`
//! - Stream:   `GET https://archive.org/download/{identifier}/{filename}` (follows redirects to `ia*.us.archive.org` with pinned public-IP DNS)

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use base64::Engine;
use futures_util::future::join_all;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::audius::{check_https_443, pinned_client, resolve_and_pin_https, PinnedUrl};
use crate::backend::error::{ApiError, CatalogError, MediaError};
use crate::backend::palette_net::allowed_image_url;
use crate::backend::provider::{
    is_safe_track_id, BoxFuture, MusicProvider, ProviderCapabilities, ProviderId, ProviderStream,
    StreamSource,
};
use crate::model::{ArtistRef, Cover, Text, Track};
use crate::store;

pub const SEARCH_URL: &str = "https://archive.org/advancedsearch.php";
pub const BASE_URL: &str = "https://archive.org";
const MAX_ITEMS_TO_EXPAND: usize = 4;
const MAX_FILES_PER_ITEM: usize = 5;
const MAX_REDIRECTS: usize = 4;

const OPEN_COLLECTIONS: [&str; 6] = [
    "opensource_audio",
    "netlabels",
    "audio_music",
    "etree",
    "librivoxaudio",
    "fma",
];

static IA_MAP: OnceLock<Mutex<HashMap<String, (String, String)>>> = OnceLock::new();

fn source_map() -> &'static Mutex<HashMap<String, (String, String)>> {
    IA_MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn client() -> Result<&'static reqwest::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .user_agent(concat!("Whytify/", env!("CARGO_PKG_VERSION")))
                .connect_timeout(Duration::from_secs(6))
                .timeout(Duration::from_secs(12))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Exact host `archive.org` or `.archive.org` suffix, HTTPS port 443, no credentials.
pub fn is_archive_url(s: &str) -> bool {
    check_https_443(s).is_ok_and(|u| {
        u.host_str().is_some_and(|h| {
            let h = h.to_ascii_lowercase();
            h == "archive.org" || h.ends_with(".archive.org")
        })
    })
}

/// Register `(identifier, filename)` for a short-hashed `ia-h-...` track id.
pub fn register_source(id: &str, identifier: &str, filename: &str) {
    if let Ok(mut map) = source_map().lock() {
        map.insert(id.to_owned(), (identifier.to_owned(), filename.to_owned()));
    }
}

/// Encode `(identifier, filename)` into a safe track id (`<= 128` chars, `[A-Za-z0-9_-]`).
/// Uses reversible base64url when it fits; otherwise falls back to a short SHA-256 id and returns
/// `Some((identifier, filename))` to store on `Track.ia_source`.
pub fn encode_track_id(identifier: &str, filename: &str) -> (String, Option<(Text, Text)>) {
    let raw = format!("{identifier}\0{filename}");
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw.as_bytes());
    let inline = format!("ia-{b64}");
    if inline.len() <= 128 && is_safe_track_id(&inline) {
        return (inline, None);
    }
    let digest = Sha256::digest(raw.as_bytes());
    let hex: String = digest[..12].iter().map(|b| format!("{b:02x}")).collect();
    let short_id = format!("ia-h-{hex}");
    register_source(&short_id, identifier, filename);
    (short_id, Some((identifier.into(), filename.into())))
}

/// Decode an `ia-...` track id back to `(identifier, filename)`.
pub fn decode_track_id(id: &str, track_hint: Option<&(Text, Text)>) -> Option<(String, String)> {
    if !is_safe_track_id(id) {
        return None;
    }
    if id.starts_with("ia-h-") {
        if let Some((ident, file)) = track_hint {
            return Some((ident.to_string(), file.to_string()));
        }
        return source_map().lock().ok()?.get(id).cloned();
    }
    let b64 = id.strip_prefix("ia-")?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(b64)
        .ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let (ident, file) = text.split_once('\0')?;
    (!ident.is_empty() && !file.is_empty()).then(|| (ident.to_owned(), file.to_owned()))
}

fn str_list(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn format_license_url(url: &str) -> String {
    if let Some(rest) = url.split("/licenses/").nth(1) {
        let code = rest.trim_end_matches('/').replace('/', " ").to_uppercase();
        if !code.is_empty() {
            return format!("CC {code}");
        }
    }
    if url.contains("publicdomain") {
        return "Public Domain".to_owned();
    }
    url.to_owned()
}

/// Returns `None` if `require_license` rejects the item, else `Some(license_label)`.
pub(crate) fn resolve_license(
    licenseurl: Option<&str>,
    collections: &[String],
    require_license: bool,
) -> Option<String> {
    if let Some(url) = licenseurl.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(format_license_url(url));
    }
    if let Some(col) = collections
        .iter()
        .find(|c| OPEN_COLLECTIONS.contains(&c.as_str()))
    {
        return Some(col.clone());
    }
    if require_license {
        None
    } else {
        Some("License unknown".to_owned())
    }
}

fn audio_priority(name: &str, format: &str) -> Option<(u8, &'static str)> {
    let lower = name.to_ascii_lowercase();
    let fmt = format.to_ascii_lowercase();
    if fmt.contains("mp3") || lower.ends_with(".mp3") {
        Some((0, "audio/mpeg"))
    } else if fmt.contains("ogg") || lower.ends_with(".ogg") {
        Some((1, "audio/ogg"))
    } else if lower.ends_with(".m4a") || fmt.contains("aac") {
        Some((2, "audio/mp4"))
    } else if fmt.contains("flac") || lower.ends_with(".flac") {
        Some((3, "audio/flac"))
    } else if fmt.contains("wave") || lower.ends_with(".wav") {
        Some((4, "audio/wav"))
    } else {
        None
    }
}

fn parse_length_ms(v: &Value) -> u64 {
    let Some(s) = v.as_str() else {
        return v
            .as_f64()
            .filter(|n| n.is_finite() && *n > 0.0)
            .map_or(0, |n| (n * 1000.0).round() as u64);
    };
    let s = s.trim();
    if let Ok(secs) = s.parse::<f64>() {
        return if secs.is_finite() && secs > 0.0 {
            (secs * 1000.0).round() as u64
        } else {
            0
        };
    }
    let parts: Vec<f64> = s.split(':').filter_map(|p| p.parse().ok()).collect();
    let secs = match parts.as_slice() {
        [m, sec] => m * 60.0 + sec,
        [h, m, sec] => h * 3600.0 + m * 60.0 + sec,
        _ => 0.0,
    };
    (secs * 1000.0).round() as u64
}

pub(crate) fn pick_audio_files(files: &[Value]) -> Vec<(String, String, u64, &'static str)> {
    let mut picked: Vec<(u8, String, String, u64, &'static str)> = files
        .iter()
        .filter_map(|f| {
            let name = f.get("name")?.as_str()?.trim();
            if name.is_empty() || name.contains("..") {
                return None;
            }
            let fmt = f.get("format").and_then(Value::as_str).unwrap_or("");
            let (prio, mime) = audio_priority(name, fmt)?;
            let title = f
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(name)
                .to_owned();
            let ms = f.get("length").map(parse_length_ms).unwrap_or(0);
            Some((prio, name.to_owned(), title, ms, mime))
        })
        .collect();
    picked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    picked.truncate(MAX_FILES_PER_ITEM);
    picked
        .into_iter()
        .map(|(_, name, title, ms, mime)| (name, title, ms, mime))
        .collect()
}

pub(crate) fn tracks_from_metadata(
    identifier: &str,
    item_title: &str,
    creator: &str,
    license: &str,
    files: &[Value],
) -> Vec<Track> {
    let cover_url = format!("{BASE_URL}/services/img/{identifier}");
    let cover = allowed_image_url(&cover_url).then(|| Cover {
        url: cover_url.into(),
        width: 400,
        height: 400,
    });
    pick_audio_files(files)
        .into_iter()
        .map(|(filename, file_title, duration_ms, _mime)| {
            let (id, ia_source) = encode_track_id(identifier, &filename);
            let title = if file_title == filename && !item_title.is_empty() {
                format!("{item_title} — {filename}")
            } else {
                file_title
            };
            Track {
                id: id.into(),
                title: title.into(),
                artists: vec![ArtistRef {
                    id: "".into(),
                    name: creator.into(),
                }],
                album: (!item_title.is_empty()).then(|| crate::model::AlbumRef {
                    id: "".into(),
                    title: item_title.into(),
                }),
                duration_ms,
                cover: cover.clone(),
                explicit: false,
                license: Some(license.into()),
                ia_source,
            }
        })
        .collect()
}

async fn resolve_stream_url(identifier: &str, filename: &str) -> Result<PinnedUrl, MediaError> {
    let mut url = reqwest::Url::parse(&format!("{BASE_URL}/download/{identifier}/"))
        .map_err(|_| MediaError::InvalidTrackId)?;
    url.path_segments_mut()
        .map_err(|_| MediaError::InvalidTrackId)?
        .pop_if_empty()
        .extend(filename.split('/'));
    let mut current = url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        if !is_archive_url(&current) {
            return Err(MediaError::Unavailable);
        }
        let pinned = resolve_and_pin_https(&current).await?;
        let http = pinned_client(&pinned.host, &pinned.addrs)?;
        let resp = http
            .get(&pinned.url)
            .send()
            .await
            .map_err(|e| MediaError::Network(e.without_url().to_string()))?;
        if resp.status().is_redirection() {
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or(MediaError::Unavailable)?;
            let base = reqwest::Url::parse(&pinned.url).map_err(|_| MediaError::Unavailable)?;
            current = base
                .join(loc)
                .map_err(|_| MediaError::Unavailable)?
                .to_string();
            continue;
        }
        if resp.status().is_success() {
            return Ok(pinned);
        }
        return Err(MediaError::Unavailable);
    }
    Err(MediaError::Unavailable)
}

#[derive(Default)]
pub struct ArchiveProvider {
    override_require_license: Option<bool>,
}

impl ArchiveProvider {
    #[cfg(test)]
    pub fn with_require_license(require: bool) -> Self {
        Self {
            override_require_license: Some(require),
        }
    }

    fn require_license(&self) -> bool {
        self.override_require_license
            .unwrap_or_else(|| store::settings().get().archive_require_license)
    }
}

impl MusicProvider for ArchiveProvider {
    fn id(&self) -> ProviderId {
        ProviderId::InternetArchive
    }

    fn name(&self) -> &'static str {
        ProviderId::InternetArchive.display_name()
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            search: true,
            stream: true,
            track_meta: true,
            download: true,
            ..Default::default()
        }
    }

    fn search<'a>(&'a self, term: &'a str) -> BoxFuture<'a, Result<Vec<Track>, ApiError>> {
        Box::pin(async move {
            let http = client().map_err(CatalogError::Network)?;
            let require = self.require_license();
            let q = if require {
                format!(
                    "mediatype:audio AND (format:\"VBR MP3\" OR format:\"Ogg Vorbis\" OR format:\"MP3\") AND ({}) AND (licenseurl:[* TO *] OR collection:(opensource_audio OR netlabels OR audio_music OR etree OR librivoxaudio OR fma))",
                    term.trim()
                )
            } else {
                format!(
                    "mediatype:audio AND (format:\"VBR MP3\" OR format:\"Ogg Vorbis\" OR format:\"MP3\") AND ({})",
                    term.trim()
                )
            };
            let resp = http
                .get(SEARCH_URL)
                .query(&[
                    ("q", q.as_str()),
                    ("fl[]", "identifier"),
                    ("fl[]", "title"),
                    ("fl[]", "creator"),
                    ("fl[]", "licenseurl"),
                    ("fl[]", "collection"),
                    ("rows", "15"),
                    ("page", "1"),
                    ("output", "json"),
                ])
                .send()
                .await
                .map_err(|e| CatalogError::Network(e.without_url().to_string()))?;
            if !resp.status().is_success() {
                return Err(CatalogError::BadResponse(format!("status {}", resp.status())).into());
            }
            let json: Value = resp
                .json()
                .await
                .map_err(|e| CatalogError::BadResponse(e.to_string()))?;
            let docs = json
                .pointer("/response/docs")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let filtered: Vec<_> = docs
                .into_iter()
                .filter_map(|doc| {
                    let ident = doc.get("identifier")?.as_str()?.trim().to_owned();
                    let title = doc
                        .get("title")
                        .and_then(Value::as_str)
                        .unwrap_or(&ident)
                        .trim()
                        .to_owned();
                    let creator = str_list(&doc["creator"])
                        .into_iter()
                        .next()
                        .unwrap_or_else(|| "Internet Archive".to_owned());
                    let cols = str_list(&doc["collection"]);
                    let license = resolve_license(
                        doc.get("licenseurl").and_then(Value::as_str),
                        &cols,
                        require,
                    )?;
                    Some((ident, title, creator, license))
                })
                .take(MAX_ITEMS_TO_EXPAND)
                .collect();

            let futs = filtered
                .into_iter()
                .map(|(ident, title, creator, license)| async move {
                    let meta_url = format!("{BASE_URL}/metadata/{ident}/files");
                    let resp = http.get(&meta_url).send().await.ok()?;
                    if !resp.status().is_success() {
                        return None;
                    }
                    let v: Value = resp.json().await.ok()?;
                    let files = v.get("result").and_then(Value::as_array)?;
                    Some(tracks_from_metadata(
                        &ident, &title, &creator, &license, files,
                    ))
                });
            let tracks = join_all(futs)
                .await
                .into_iter()
                .flatten()
                .flatten()
                .collect();
            Ok(tracks)
        })
    }

    fn resolve_stream<'a>(
        &'a self,
        id: &'a str,
        _quality: &'a str,
    ) -> BoxFuture<'a, Result<ProviderStream, MediaError>> {
        Box::pin(async move {
            let (ident, file) = decode_track_id(id, None).ok_or(MediaError::InvalidTrackId)?;
            let pinned = resolve_stream_url(&ident, &file).await?;
            let mime = audio_priority(&file, "").map_or("audio/mpeg", |(_, m)| m);
            Ok(ProviderStream {
                source: StreamSource::VerifiedWeb {
                    url: pinned.url,
                    host: pinned.host,
                    addrs: pinned.addrs,
                    expires: None,
                },
                mime: mime.into(),
                seconds: None,
                via: "ia",
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reversible_id_round_trip_with_dots_and_long_filenames() {
        let (id1, hint1) = encode_track_id("gd1977", "01.mp3");
        assert!(is_safe_track_id(&id1));
        assert!(hint1.is_none());
        assert_eq!(
            decode_track_id(&id1, None),
            Some(("gd1977".into(), "01.mp3".into()))
        );

        let dotted = "gd1977-05-08.shure.unknown.90611.flac16";
        let (id2, hint2) = encode_track_id(dotted, "gd77-05-08d1t01.mp3");
        assert!(is_safe_track_id(&id2));
        assert!(hint2.is_none());
        assert_eq!(
            decode_track_id(&id2, None),
            Some((dotted.into(), "gd77-05-08d1t01.mp3".into()))
        );

        let long_file = format!("{}.mp3", "very_long_live_recording_filename_".repeat(4));
        let (id3, hint3) = encode_track_id(dotted, &long_file);
        assert!(id3.starts_with("ia-h-"));
        assert!(is_safe_track_id(&id3));
        assert!(id3.len() <= 128);
        assert_eq!(
            hint3,
            Some((Text::from(dotted), Text::from(long_file.as_str())))
        );
        assert_eq!(
            decode_track_id(&id3, hint3.as_ref()),
            Some((dotted.into(), long_file))
        );
    }

    #[test]
    fn license_filter_and_unknown_label() {
        assert_eq!(resolve_license(None, &[], true), None);
        assert_eq!(
            resolve_license(None, &[], false).as_deref(),
            Some("License unknown")
        );
        assert_eq!(
            resolve_license(None, &["opensource_audio".into()], true).as_deref(),
            Some("opensource_audio")
        );
        assert_eq!(
            resolve_license(
                Some("http://creativecommons.org/licenses/by-nc/4.0/"),
                &[],
                true
            )
            .as_deref(),
            Some("CC BY-NC 4.0")
        );
    }

    #[test]
    fn prefers_mp3_and_ogg_over_flac_and_caps_multi_file() {
        let files = vec![
            json!({"name": "cover.jpg", "format": "JPEG"}),
            json!({"name": "01.flac", "format": "Flac", "length": "240.0"}),
            json!({"name": "01.mp3", "format": "VBR MP3", "title": "Opening", "length": "04:00"}),
            json!({"name": "02.ogg", "format": "Ogg Vorbis", "length": "180.5"}),
        ];
        let tracks = tracks_from_metadata("test.item", "Concert", "Band", "CC BY 4.0", &files);
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[0].title, "Opening");
        assert_eq!(tracks[0].duration_ms, 240_000);
        assert_eq!(tracks[1].duration_ms, 180_500);
        assert_eq!(tracks[2].license.as_deref(), Some("CC BY 4.0"));
    }

    #[test]
    fn archive_host_allowlist_rejects_lookalikes() {
        assert!(is_archive_url("https://archive.org/download/id/file.mp3"));
        assert!(is_archive_url(
            "https://ia800101.us.archive.org/1/items/id/file.mp3"
        ));
        assert!(!is_archive_url("https://evilarchive.org/file.mp3"));
        assert!(!is_archive_url("https://archive.org.evil.com/file.mp3"));
        assert!(!is_archive_url("http://archive.org/download/id/file.mp3"));
        assert!(!is_archive_url(
            "https://archive.org:8443/download/id/file.mp3"
        ));
    }

    #[tokio::test]
    #[ignore = "hits live archive.org; run with cargo test -- --ignored"]
    async fn live_archive_search_and_stream_redirect() {
        let p = ArchiveProvider::with_require_license(true);
        let tracks = p.search("ambient").await.expect("live search");
        assert!(!tracks.is_empty(), "expected live Internet Archive tracks");
        let stream = p
            .resolve_stream(&tracks[0].id, "high")
            .await
            .expect("live stream");
        assert!(matches!(stream.source, StreamSource::VerifiedWeb { .. }));
    }
}
