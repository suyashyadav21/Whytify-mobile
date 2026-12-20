//! Audius music provider (`audius-<id>`).
//!
//! Endpoints (Audius REST API v1):
//! - Search: `GET https://api.audius.co/v1/tracks/search?query=...&app_name=Whytify`
//! - Track:  `GET https://api.audius.co/v1/tracks/{id}?app_name=Whytify`
//! - Stream: `GET https://api.audius.co/v1/tracks/{id}/stream?app_name=Whytify`
//!
//! Stream redirects are followed in the backend and accepted only when the final URL is HTTPS on
//! port 443 and every resolved IP is public (not private, loopback, or link-local).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::Value;

use crate::backend::error::{ApiError, CatalogError, MediaError};
use crate::backend::palette_net::allowed_image_url;
use crate::backend::provider::{
    is_safe_track_id, BoxFuture, MusicProvider, ProviderCapabilities, ProviderId, ProviderStream,
    StreamSource,
};
use crate::model::{ArtistRef, Cover, Track};

pub const API_BASE: &str = "https://api.audius.co/v1";
const APP_NAME: &str = "Whytify";
const MAX_REDIRECTS: usize = 4;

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

/// Extract raw Audius track id from `audius-<id>`.
pub fn raw_id(track_id: &str) -> Option<&str> {
    let raw = track_id.strip_prefix("audius-")?;
    (!raw.is_empty() && is_safe_track_id(track_id)).then_some(raw)
}

/// True when `ip` is globally routable (not loopback, private, link-local, multicast, or unspecified).
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    !ip.is_loopback()
        && !ip.is_private()
        && !ip.is_link_local()
        && !ip.is_multicast()
        && !ip.is_broadcast()
        && !ip.is_unspecified()
        // 100.64.0.0/10 (CGNAT) and 0.0.0.0/8
        && !(a == 100 && (64..=127).contains(&b))
        && a != 0
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    let segs = ip.segments();
    // NAT64 well-known prefix (RFC 6052): validate the embedded IPv4 address.
    if segs[0] == 0x0064
        && segs[1] == 0xff9b
        && segs[2] == 0
        && segs[3] == 0
        && segs[4] == 0
        && segs[5] == 0
    {
        let embedded = Ipv4Addr::new(
            (segs[6] >> 8) as u8,
            segs[6] as u8,
            (segs[7] >> 8) as u8,
            segs[7] as u8,
        );
        return is_public_v4(embedded);
    }
    // NAT64 local-use prefix (RFC 8215): never public.
    if segs[0] == 0x0064 && segs[1] == 0xff9b && segs[2] == 0x0001 {
        return false;
    }
    // 6to4 (RFC 3056): validate the embedded IPv4 address.
    if segs[0] == 0x2002 {
        let embedded = Ipv4Addr::new(
            (segs[1] >> 8) as u8,
            segs[1] as u8,
            (segs[2] >> 8) as u8,
            segs[2] as u8,
        );
        return is_public_v4(embedded);
    }
    // Deprecated IPv4-compatible (::/96), discard-only (100::/64), documentation (2001:db8::/32),
    // and Teredo (2001::/32): never allow as public destinations.
    if segs[..6] == [0; 6]
        || (segs[0] == 0x0100 && segs[1] == 0 && segs[2] == 0 && segs[3] == 0)
        || (segs[0] == 0x2001 && (segs[1] == 0x0db8 || segs[1] == 0x0000))
    {
        return false;
    }
    let seg0 = segs[0];
    let unique_local = (seg0 & 0xfe00) == 0xfc00;
    let link_local = (seg0 & 0xffc0) == 0xfe80;
    !ip.is_loopback() && !ip.is_multicast() && !ip.is_unspecified() && !unique_local && !link_local
}

/// Check URL syntax: must be HTTPS, port 443, no userinfo, and have a non-empty host.
pub fn check_https_443(raw: &str) -> Result<reqwest::Url, MediaError> {
    let url = reqwest::Url::parse(raw).map_err(|_| MediaError::Unavailable)?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port_or_known_default() != Some(443)
        || url.host_str().is_none_or(str::is_empty)
    {
        return Err(MediaError::Unavailable);
    }
    Ok(url)
}

/// HTTPS:443 URL paired with its validated public socket addresses (prevents DNS rebinding).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedUrl {
    pub url: String,
    pub host: String,
    pub addrs: Vec<SocketAddr>,
}

/// Build a `reqwest::Client` pinned to `addrs` for `host` with redirects disabled.
pub fn pinned_client(host: &str, addrs: &[SocketAddr]) -> Result<reqwest::Client, MediaError> {
    reqwest::Client::builder()
        .user_agent(concat!("Whytify/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(20))
        .pool_idle_timeout(Duration::from_secs(300))
        .tcp_nodelay(true)
        .redirect(reqwest::redirect::Policy::none())
        .resolve_to_addrs(host, addrs)
        .build()
        .map_err(|e| MediaError::Network(e.to_string()))
}

/// Verify URL is HTTPS:443 and return its validated public socket addresses.
pub async fn resolve_and_pin_https(raw: &str) -> Result<PinnedUrl, MediaError> {
    let url = check_https_443(raw)?;
    let host = url.host_str().ok_or(MediaError::Unavailable)?.to_owned();
    if let Ok(ip) = host.parse::<IpAddr>() {
        if !is_public_ip(ip) {
            return Err(MediaError::Unavailable);
        }
        return Ok(PinnedUrl {
            url: url.to_string(),
            host,
            addrs: vec![SocketAddr::new(ip, 443)],
        });
    }
    let resolved = tokio::net::lookup_host((host.as_str(), 443))
        .await
        .map_err(|_| MediaError::Network("dns".into()))?;
    let mut addrs = Vec::new();
    for addr in resolved {
        if !is_public_ip(addr.ip()) {
            return Err(MediaError::Unavailable);
        }
        addrs.push(addr);
    }
    if addrs.is_empty() {
        return Err(MediaError::Unavailable);
    }
    Ok(PinnedUrl {
        url: url.to_string(),
        host,
        addrs,
    })
}

fn parse_artwork(v: &Value) -> Option<Cover> {
    let obj = v.get("artwork")?;
    for (key, size) in [("480x480", 480), ("150x150", 150), ("1000x1000", 1000)] {
        if let Some(u) = obj
            .get(key)
            .and_then(Value::as_str)
            .filter(|u| allowed_image_url(u))
        {
            return Some(Cover {
                url: u.into(),
                width: size,
                height: size,
            });
        }
    }
    None
}

fn parse_license(v: &Value) -> Option<String> {
    v.get("license")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub(crate) fn parse_track(v: &Value) -> Option<Track> {
    if v.get("allow_streaming").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let raw = v.get("id")?.as_str()?.trim();
    let id = format!("audius-{raw}");
    if !is_safe_track_id(&id) {
        return None;
    }
    let title = v.get("title")?.as_str()?.trim();
    if title.is_empty() {
        return None;
    }
    let artist_name = v
        .pointer("/user/name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Audius Artist");
    let artist_id = v
        .pointer("/user/id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && is_safe_track_id(s))
        .unwrap_or("");
    let duration_ms = v
        .get("duration")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .saturating_mul(1000);
    Some(Track {
        id: id.into(),
        title: title.into(),
        artists: vec![ArtistRef {
            id: artist_id.into(),
            name: artist_name.into(),
        }],
        album: None,
        duration_ms,
        cover: parse_artwork(v),
        explicit: false,
        license: parse_license(v).map(Into::into),
        ia_source: None,
    })
}

pub(crate) fn parse_search(v: &Value) -> Vec<Track> {
    v.get("data")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(parse_track).collect())
        .unwrap_or_default()
}

/// Follow redirects from `/v1/tracks/{id}/stream` in the backend and return the pinned final URL.
async fn resolve_stream_url(raw_track_id: &str) -> Result<PinnedUrl, MediaError> {
    let mut current = format!("{API_BASE}/tracks/{raw_track_id}/stream?app_name={APP_NAME}");
    for _ in 0..=MAX_REDIRECTS {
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
pub struct AudiusProvider;

impl MusicProvider for AudiusProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Audius
    }

    fn name(&self) -> &'static str {
        ProviderId::Audius.display_name()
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
            let resp = http
                .get(format!("{API_BASE}/tracks/search"))
                .query(&[("query", term), ("app_name", APP_NAME)])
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
            let http = client().map_err(CatalogError::Network)?;
            let resp = http
                .get(format!("{API_BASE}/tracks/{raw}"))
                .query(&[("app_name", APP_NAME)])
                .send()
                .await
                .map_err(|e| CatalogError::Network(e.without_url().to_string()))?;
            if resp.status() == reqwest::StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if !resp.status().is_success() {
                return Err(CatalogError::BadResponse(format!("status {}", resp.status())).into());
            }
            let json: Value = resp
                .json()
                .await
                .map_err(|e| CatalogError::BadResponse(e.to_string()))?;
            Ok(json.get("data").and_then(parse_track))
        })
    }

    fn resolve_stream<'a>(
        &'a self,
        id: &'a str,
        _quality: &'a str,
    ) -> BoxFuture<'a, Result<ProviderStream, MediaError>> {
        Box::pin(async move {
            let raw = raw_id(id).ok_or(MediaError::InvalidTrackId)?;
            let pinned = resolve_stream_url(raw).await?;
            Ok(ProviderStream {
                source: StreamSource::VerifiedWeb {
                    url: pinned.url,
                    host: pinned.host,
                    addrs: pinned.addrs,
                    expires: None,
                },
                mime: "audio/mpeg".into(),
                seconds: None,
                via: "audius",
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_audius_search_response_and_license() {
        let payload = json!({
            "data": [
                {
                    "id": "D7Ky3",
                    "title": "Synth Horizon",
                    "duration": 215,
                    "allow_streaming": true,
                    "license": "CC-BY",
                    "user": { "id": "u123", "name": "Nova" },
                    "artwork": {
                        "150x150": "https://discoveryprovider.audius.co/ipfs/bafy/150x150.jpg",
                        "480x480": "https://discoveryprovider.audius.co/ipfs/bafy/480x480.jpg"
                    }
                },
                {
                    "id": "blocked1",
                    "title": "No Stream",
                    "duration": 100,
                    "allow_streaming": false,
                    "user": { "id": "u999", "name": "Locked" }
                }
            ]
        });
        let tracks = parse_search(&payload);
        assert_eq!(tracks.len(), 1);
        let t = &tracks[0];
        assert_eq!(t.id, "audius-D7Ky3");
        assert_eq!(t.title, "Synth Horizon");
        assert_eq!(t.artists_label(), "Nova");
        assert_eq!(t.duration_ms, 215_000);
        assert_eq!(t.license.as_deref(), Some("CC-BY"));
        assert_eq!(
            t.cover.as_ref().map(|c| c.url.as_str()),
            Some("https://discoveryprovider.audius.co/ipfs/bafy/480x480.jpg")
        );
    }

    #[test]
    fn rejects_non_public_ips_and_unsafe_urls() {
        assert!(!is_public_ip("127.0.0.1".parse().unwrap()));
        assert!(!is_public_ip("10.0.0.1".parse().unwrap()));
        assert!(!is_public_ip("172.16.5.4".parse().unwrap()));
        assert!(!is_public_ip("192.168.1.1".parse().unwrap()));
        assert!(!is_public_ip("169.254.169.254".parse().unwrap()));
        assert!(!is_public_ip("100.64.0.1".parse().unwrap()));
        assert!(!is_public_ip("::1".parse().unwrap()));
        assert!(!is_public_ip("fe80::1".parse().unwrap()));
        assert!(!is_public_ip("fc00::1".parse().unwrap()));
        assert!(!is_public_ip("::ffff:127.0.0.1".parse().unwrap()));
        assert!(is_public_ip("8.8.8.8".parse().unwrap()));
        assert!(is_public_ip("2606:4700:4700::1111".parse().unwrap()));

        assert!(check_https_443("http://api.audius.co/v1/tracks/1/stream").is_err());
        assert!(check_https_443("https://api.audius.co:8443/v1/tracks/1/stream").is_err());
        assert!(check_https_443("https://user@api.audius.co/v1/tracks/1/stream").is_err());
        assert!(check_https_443("https://api.audius.co/v1/tracks/1/stream").is_ok());
    }

    #[tokio::test]
    async fn resolve_and_pin_https_blocks_loopback_and_pins_public_addr() {
        assert!(resolve_and_pin_https("https://127.0.0.1/stream")
            .await
            .is_err());
        assert!(resolve_and_pin_https("https://169.254.169.254/latest")
            .await
            .is_err());
        let pinned = resolve_and_pin_https("https://8.8.8.8/audio.mp3")
            .await
            .expect("public ip");
        assert_eq!(pinned.host, "8.8.8.8");
        assert_eq!(pinned.addrs, vec!["8.8.8.8:443".parse().unwrap()]);
        assert!(pinned_client(&pinned.host, &pinned.addrs).is_ok());
    }

    #[tokio::test]
    async fn ipv6_nat64_and_global_pinning_support() {
        assert!(is_public_ip("2606:4700:4700::1111".parse().unwrap()));
        assert!(is_public_ip("64:ff9b::808:808".parse().unwrap()));
        assert!(!is_public_ip("fc00::1".parse().unwrap()));
        assert!(!is_public_ip("fe80::1".parse().unwrap()));

        // NAT64 / 6to4 / IPv4-compatible SSRF regressions.
        assert!(!is_public_ip("64:ff9b::127.0.0.1".parse().unwrap()));
        assert!(!is_public_ip("64:ff9b::169.254.169.254".parse().unwrap()));
        assert!(!is_public_ip("64:ff9b::10.0.0.1".parse().unwrap()));
        assert!(!is_public_ip("64:ff9b::172.16.0.1".parse().unwrap()));
        assert!(!is_public_ip("64:ff9b::192.168.1.1".parse().unwrap()));
        assert!(!is_public_ip("64:ff9b::100.64.0.1".parse().unwrap()));
        assert!(!is_public_ip("64:ff9b::0.0.0.0".parse().unwrap()));
        assert!(!is_public_ip("64:ff9b:1::1".parse().unwrap()));
        assert!(!is_public_ip("2002:7f00:1::".parse().unwrap()));
        assert!(!is_public_ip("2002:a9fe:a9fe::".parse().unwrap()));
        assert!(is_public_ip("2002:0808:0808::".parse().unwrap()));
        assert!(!is_public_ip("::127.0.0.1".parse().unwrap()));
        assert!(!is_public_ip("100::1".parse().unwrap()));
        assert!(!is_public_ip("2001:db8::1".parse().unwrap()));
        assert!(!is_public_ip("2001::1".parse().unwrap()));

        let pinned = resolve_and_pin_https("https://[2606:4700:4700::1111]/audio.mp3")
            .await
            .expect("public ipv6");
        assert!(pinned_client(&pinned.host, &pinned.addrs).is_ok());
    }

    #[tokio::test]
    #[ignore = "hits live api.audius.co; run with cargo test -- --ignored"]
    async fn live_audius_search_and_stream_redirect() {
        let p = AudiusProvider;
        let tracks = p.search("lofi").await.expect("live search");
        assert!(!tracks.is_empty(), "expected live Audius tracks");
        let stream = p
            .resolve_stream(&tracks[0].id, "high")
            .await
            .expect("live stream");
        assert!(matches!(stream.source, StreamSource::VerifiedWeb { .. }));
    }
}
