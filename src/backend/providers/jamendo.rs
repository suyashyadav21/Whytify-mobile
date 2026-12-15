//! Jamendo music provider (`jamendo-<digits>`).
//!
//! Endpoints (Jamendo API v3.0):
//! - Search: `GET https://api.jamendo.com/v3.0/tracks/?client_id=...&format=json&search=...&include=licenses&limit=20`
//! - Track:  `GET https://api.jamendo.com/v3.0/tracks/?client_id=...&format=json&id=...&include=licenses`
//!
//! Requires a user-supplied `client_id` in Settings > Integrations (never committed).

use std::sync::OnceLock;
use std::time::Duration;

use serde_json::Value;

use crate::backend::error::{ApiError, CatalogError, MediaError};
use crate::backend::palette_net::allowed_image_url;
use crate::backend::provider::{
    is_safe_track_id, BoxFuture, MusicProvider, ProviderCapabilities, ProviderId, ProviderStream,
    StreamSource,
};
use crate::model::{AlbumRef, ArtistRef, Cover, Track};
use crate::store;

pub const API_BASE: &str = "https://api.jamendo.com/v3.0";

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

/// Extract numeric Jamendo track id from `jamendo-<digits>`.
pub fn raw_id(track_id: &str) -> Option<&str> {
    let raw = track_id.strip_prefix("jamendo-")?;
    (!raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) && is_safe_track_id(track_id))
        .then_some(raw)
}

/// Exact host `jamendo.com` or `.jamendo.com` suffix, HTTPS port 443, no credentials.
pub fn is_jamendo_stream_url(s: &str) -> bool {
    reqwest::Url::parse(s).is_ok_and(|u| {
        u.scheme() == "https"
            && u.username().is_empty()
            && u.password().is_none()
            && u.port_or_known_default() == Some(443)
            && u.host_str().is_some_and(|h| {
                let h = h.to_ascii_lowercase();
                h == "jamendo.com" || h.ends_with(".jamendo.com")
            })
    })
}

fn format_license(v: &Value) -> Option<String> {
    let ccurl = v
        .get("license_ccurl")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    if let Some(rest) = ccurl.split("/licenses/").nth(1) {
        let code = rest.trim_end_matches('/').replace('/', " ").to_uppercase();
        if !code.is_empty() {
            return Some(format!("CC {code}"));
        }
    }
    Some(ccurl.to_owned())
}

pub(crate) fn parse_track(v: &Value) -> Option<Track> {
    let raw = match v.get("id")? {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let id = format!("jamendo-{raw}");
    raw_id(&id)?;
    let title = v.get("name")?.as_str()?.trim();
    if title.is_empty() {
        return None;
    }
    let artist_name = v
        .get("artist_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Jamendo Artist");
    let artist_id = v
        .get("artist_id")
        .and_then(Value::as_str)
        .filter(|s| is_safe_track_id(s))
        .unwrap_or("");
    let album = v
        .get("album_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|title| AlbumRef {
            id: v
                .get("album_id")
                .and_then(Value::as_str)
                .filter(|s| is_safe_track_id(s))
                .unwrap_or("")
                .into(),
            title: title.into(),
        });
    let duration_ms = v
        .get("duration")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .saturating_mul(1000);
    let cover = v
        .get("album_image")
        .or_else(|| v.get("image"))
        .and_then(Value::as_str)
        .filter(|u| allowed_image_url(u))
        .map(|url| Cover {
            url: url.into(),
            width: 500,
            height: 500,
        });
    Some(Track {
        id: id.into(),
        title: title.into(),
        artists: vec![ArtistRef {
            id: artist_id.into(),
            name: artist_name.into(),
        }],
        album,
        duration_ms,
        cover,
        explicit: false,
        license: format_license(v).map(Into::into),
        ia_source: None,
    })
}

pub(crate) fn parse_search(v: &Value) -> Vec<Track> {
    v.get("results")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(parse_track).collect())
        .unwrap_or_default()
}

pub(crate) fn parse_audio_url(v: &Value) -> Option<String> {
    let url = v
        .get("results")
        .and_then(Value::as_array)?
        .first()?
        .get("audio")?
        .as_str()?
        .trim();
    is_jamendo_stream_url(url).then(|| url.to_owned())
}

#[derive(Default)]
pub struct JamendoProvider {
    override_client_id: Option<String>,
}

impl JamendoProvider {
    #[cfg(test)]
    pub fn with_client_id(id: impl Into<String>) -> Self {
        Self {
            override_client_id: Some(id.into()),
        }
    }

    fn client_id(&self) -> String {
        if let Some(id) = &self.override_client_id {
            return id.trim().to_owned();
        }
        store::settings().get().jamendo_client_id.trim().to_owned()
    }
}

impl MusicProvider for JamendoProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Jamendo
    }

    fn name(&self) -> &'static str {
        ProviderId::Jamendo.display_name()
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
            let cid = self.client_id();
            if cid.is_empty() {
                return Ok(Vec::new());
            }
            let http = client().map_err(CatalogError::Network)?;
            let resp = http
                .get(format!("{API_BASE}/tracks/"))
                .query(&[
                    ("client_id", cid.as_str()),
                    ("format", "json"),
                    ("search", term),
                    ("include", "licenses"),
                    ("limit", "20"),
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
            Ok(parse_search(&json))
        })
    }

    fn track<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Option<Track>, ApiError>> {
        Box::pin(async move {
            let Some(raw) = raw_id(id) else {
                return Ok(None);
            };
            let cid = self.client_id();
            if cid.is_empty() {
                return Ok(None);
            }
            let http = client().map_err(CatalogError::Network)?;
            let resp = http
                .get(format!("{API_BASE}/tracks/"))
                .query(&[
                    ("client_id", cid.as_str()),
                    ("format", "json"),
                    ("id", raw),
                    ("include", "licenses"),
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
            Ok(parse_search(&json).into_iter().next())
        })
    }

    fn resolve_stream<'a>(
        &'a self,
        id: &'a str,
        _quality: &'a str,
    ) -> BoxFuture<'a, Result<ProviderStream, MediaError>> {
        Box::pin(async move {
            let raw = raw_id(id).ok_or(MediaError::InvalidTrackId)?;
            let cid = self.client_id();
            if cid.is_empty() {
                return Err(MediaError::Unavailable);
            }
            let http = client().map_err(MediaError::Network)?;
            let resp = http
                .get(format!("{API_BASE}/tracks/"))
                .query(&[("client_id", cid.as_str()), ("format", "json"), ("id", raw)])
                .send()
                .await
                .map_err(|e| MediaError::Network(e.without_url().to_string()))?;
            if !resp.status().is_success() {
                return Err(MediaError::Unavailable);
            }
            let json: Value = resp.json().await.map_err(|_| MediaError::BadResponse)?;
            let url = parse_audio_url(&json).ok_or(MediaError::Unavailable)?;
            Ok(ProviderStream {
                source: StreamSource::Web { url, expires: None },
                mime: "audio/mpeg".into(),
                seconds: None,
                via: "jamendo",
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_jamendo_search_and_audio_url() {
        let payload = json!({
            "results": [{
                "id": "1847291",
                "name": "Morning Breeze",
                "duration": 195,
                "artist_id": "456",
                "artist_name": "Elena",
                "album_id": "789",
                "album_name": "Acoustic Days",
                "album_image": "https://usercontent.jamendo.com?type=album&id=789&width=500",
                "audio": "https://prod-1.storage.jamendo.com/?trackid=1847291&format=mp32",
                "license_ccurl": "http://creativecommons.org/licenses/by-nc-sa/3.0/"
            }]
        });
        let tracks = parse_search(&payload);
        assert_eq!(tracks.len(), 1);
        let t = &tracks[0];
        assert_eq!(t.id, "jamendo-1847291");
        assert_eq!(t.title, "Morning Breeze");
        assert_eq!(t.artists_label(), "Elena");
        assert_eq!(t.duration_ms, 195_000);
        assert_eq!(t.license.as_deref(), Some("CC BY-NC-SA 3.0"));
        assert_eq!(
            parse_audio_url(&payload).as_deref(),
            Some("https://prod-1.storage.jamendo.com/?trackid=1847291&format=mp32")
        );
    }

    #[test]
    fn jamendo_stream_allowlist_rejects_lookalikes() {
        assert!(is_jamendo_stream_url("https://jamendo.com/track.mp3"));
        assert!(is_jamendo_stream_url(
            "https://prod-1.storage.jamendo.com/?trackid=1"
        ));
        assert!(!is_jamendo_stream_url("https://eviljamendo.com/track.mp3"));
        assert!(!is_jamendo_stream_url(
            "https://jamendo.com.evil.com/track.mp3"
        ));
        assert!(!is_jamendo_stream_url(
            "http://prod-1.storage.jamendo.com/track.mp3"
        ));
        assert!(!is_jamendo_stream_url(
            "https://prod-1.storage.jamendo.com:8443/track.mp3"
        ));
    }

    #[tokio::test]
    #[ignore = "hits live api.jamendo.com when JAMENDO_CLIENT_ID is set; run with cargo test -- --ignored"]
    async fn live_jamendo_search_and_stream() {
        let Ok(cid) = std::env::var("JAMENDO_CLIENT_ID") else {
            return;
        };
        let p = JamendoProvider::with_client_id(cid);
        let tracks = p.search("ambient").await.expect("live search");
        assert!(!tracks.is_empty(), "expected live Jamendo tracks");
        let stream = p
            .resolve_stream(&tracks[0].id, "high")
            .await
            .expect("live stream");
        assert!(matches!(stream.source, StreamSource::Web { .. }));
    }
}
