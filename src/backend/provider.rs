//! Pluggable music provider trait, ID router, and built-in provider adapters.
//!
//! Every track id maps deterministically to a [`ProviderId`] via [`route_id`]:
//! - bare 11-char `[A-Za-z0-9_-]` -> `YouTube`
//! - `local-<suffix>` -> `Local`
//! - `sc-<digits>` -> `SoundCloud`
//! - `audius-<suffix>` -> `Audius`
//! - `jamendo-<digits>` -> `Jamendo`
//! - `ia-<suffix>` -> `InternetArchive`
//!
//! Legacy ids stored in `library.json` or `downloads/` are never rewritten.
#![allow(dead_code)]

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use super::catalog::Catalog;
use super::convert;
use super::error::{ApiError, MediaError};
use super::media::{soundcloud_id, Media};
use super::soundcloud;
use crate::model::{ArtistDetails, CollectionDetails, CollectionKind, Track};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

const MAX_TRACK_ID_LEN: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProviderId {
    YouTube,
    Local,
    SoundCloud,
    Audius,
    Jamendo,
    InternetArchive,
    Radio,
    Podcast,
}

impl ProviderId {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::YouTube => "youtube",
            Self::Local => "local",
            Self::SoundCloud => "soundcloud",
            Self::Audius => "audius",
            Self::Jamendo => "jamendo",
            Self::InternetArchive => "ia",
            Self::Radio => "radio",
            Self::Podcast => "podcast",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::YouTube => "YouTube Music",
            Self::Local => "Local",
            Self::SoundCloud => "SoundCloud",
            Self::Audius => "Audius",
            Self::Jamendo => "Jamendo",
            Self::InternetArchive => "Internet Archive",
            Self::Radio => "Internet Radio",
            Self::Podcast => "Podcast",
        }
    }
}

/// True for `radio-<uuid>` where `<uuid>` is 36 ASCII hex+hyphen chars (`8-4-4-4-12`).
pub fn is_radio_id(id: &str) -> bool {
    let Some(u) = id.strip_prefix("radio-") else {
        return false;
    };
    let b = u.as_bytes();
    b.len() == 36
        && b[8] == b'-'
        && b[13] == b'-'
        && b[18] == b'-'
        && b[23] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| matches!(i, 8 | 13 | 18 | 23) || c.is_ascii_hexdigit())
}

/// True for `pod-<16 lowercase hex chars>`.
pub fn is_podcast_id(id: &str) -> bool {
    let Some(h) = id.strip_prefix("pod-") else {
        return false;
    };
    h.len() == 16 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn is_non_music_id(id: &str) -> bool {
    is_radio_id(id) || is_podcast_id(id)
}

/// True when `id` is non-empty, <= 128 bytes, and safe as a filename (`[A-Za-z0-9_-]`).
pub fn is_safe_track_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_TRACK_ID_LEN
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Maps any track id to its owning provider without modifying legacy ids.
pub fn route_id(id: &str) -> Option<ProviderId> {
    if !is_safe_track_id(id) {
        return None;
    }
    if let Some(rest) = id.strip_prefix("local-") {
        return (!rest.is_empty()).then_some(ProviderId::Local);
    }
    if id.starts_with("sc-") {
        return soundcloud_id(id).map(|_| ProviderId::SoundCloud);
    }
    if let Some(rest) = id.strip_prefix("audius-") {
        return (!rest.is_empty()).then_some(ProviderId::Audius);
    }
    if let Some(rest) = id.strip_prefix("jamendo-") {
        return (!rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
            .then_some(ProviderId::Jamendo);
    }
    if is_radio_id(id) {
        return Some(ProviderId::Radio);
    }
    if is_podcast_id(id) {
        return Some(ProviderId::Podcast);
    }
    if let Some(rest) = id.strip_prefix("ia-") {
        return (!rest.is_empty()).then_some(ProviderId::InternetArchive);
    }
    (id.len() == 11).then_some(ProviderId::YouTube)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProviderCapabilities {
    pub search: bool,
    pub stream: bool,
    pub track_meta: bool,
    pub browse_artist: bool,
    pub browse_collection: bool,
    pub radio: bool,
    pub download: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StreamSource {
    Web {
        url: String,
        expires: Option<u64>,
    },
    /// Backend-verified HTTPS:443 URL pinned to its validated public IP addresses.
    VerifiedWeb {
        url: String,
        host: String,
        addrs: Vec<std::net::SocketAddr>,
        expires: Option<u64>,
    },
    File {
        path: PathBuf,
    },
    Local {
        path: PathBuf,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderStream {
    pub source: StreamSource,
    pub mime: String,
    pub seconds: Option<f64>,
    pub via: &'static str,
}

/// Object-safe music provider interface (uses boxed futures for dynamic dispatch).
pub trait MusicProvider: Send + Sync {
    fn id(&self) -> ProviderId;
    fn name(&self) -> &'static str;
    fn capabilities(&self) -> ProviderCapabilities;

    fn search<'a>(&'a self, _term: &'a str) -> BoxFuture<'a, Result<Vec<Track>, ApiError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn track<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<Option<Track>, ApiError>> {
        Box::pin(async { Ok(None) })
    }

    fn resolve_stream<'a>(
        &'a self,
        id: &'a str,
        quality: &'a str,
    ) -> BoxFuture<'a, Result<ProviderStream, MediaError>>;

    fn artist<'a>(
        &'a self,
        _id: &'a str,
    ) -> BoxFuture<'a, Result<Option<ArtistDetails>, ApiError>> {
        Box::pin(async { Ok(None) })
    }

    fn collection<'a>(
        &'a self,
        _kind: CollectionKind,
        _id: &'a str,
    ) -> BoxFuture<'a, Result<Option<CollectionDetails>, ApiError>> {
        Box::pin(async { Ok(None) })
    }

    fn radio<'a>(&'a self, _track_id: &'a str) -> BoxFuture<'a, Result<Vec<Track>, ApiError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

/// Registry of active providers for dynamic dispatch by [`ProviderId`] or track id.
pub struct ProviderRegistry {
    providers: Vec<Arc<dyn MusicProvider>>,
}

impl ProviderRegistry {
    pub fn new(providers: Vec<Arc<dyn MusicProvider>>) -> Self {
        Self { providers }
    }

    pub fn get(&self, id: ProviderId) -> Option<&dyn MusicProvider> {
        self.providers
            .iter()
            .find(|p| p.id() == id)
            .map(AsRef::as_ref)
    }

    pub fn for_track(&self, track_id: &str) -> Option<&dyn MusicProvider> {
        route_id(track_id).and_then(|id| self.get(id))
    }

    pub fn all(&self) -> &[Arc<dyn MusicProvider>] {
        &self.providers
    }
}

pub struct LocalProvider {
    media: Arc<Media>,
}

impl LocalProvider {
    pub fn new(media: Arc<Media>) -> Self {
        Self { media }
    }
}

impl MusicProvider for LocalProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Local
    }

    fn name(&self) -> &'static str {
        ProviderId::Local.display_name()
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            stream: true,
            ..Default::default()
        }
    }

    fn resolve_stream<'a>(
        &'a self,
        id: &'a str,
        _quality: &'a str,
    ) -> BoxFuture<'a, Result<ProviderStream, MediaError>> {
        Box::pin(async move {
            let path = self.media.resolve_local_path(id).await?;
            Ok(ProviderStream {
                source: StreamSource::Local { path },
                mime: "audio/mpeg".into(),
                seconds: None,
                via: "local",
            })
        })
    }
}

pub struct SoundCloudProvider {
    media: Arc<Media>,
}

impl SoundCloudProvider {
    pub fn new(media: Arc<Media>) -> Self {
        Self { media }
    }
}

impl MusicProvider for SoundCloudProvider {
    fn id(&self) -> ProviderId {
        ProviderId::SoundCloud
    }

    fn name(&self) -> &'static str {
        ProviderId::SoundCloud.display_name()
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            search: true,
            stream: true,
            download: true,
            ..Default::default()
        }
    }

    fn search<'a>(&'a self, term: &'a str) -> BoxFuture<'a, Result<Vec<Track>, ApiError>> {
        Box::pin(async move {
            let v = soundcloud::search(term.to_owned()).await?;
            Ok(convert::entries(&v, "items")
                .iter()
                .map(convert::track)
                .collect())
        })
    }

    fn resolve_stream<'a>(
        &'a self,
        id: &'a str,
        _quality: &'a str,
    ) -> BoxFuture<'a, Result<ProviderStream, MediaError>> {
        Box::pin(async move {
            let (path, mime) = self.media.soundcloud_file(id).await?;
            Ok(ProviderStream {
                source: StreamSource::File { path },
                mime,
                seconds: None,
                via: "soundcloud",
            })
        })
    }
}

pub struct YouTubeProvider {
    catalog: Arc<Catalog>,
    media: Arc<Media>,
}

impl YouTubeProvider {
    pub fn new(catalog: Arc<Catalog>, media: Arc<Media>) -> Self {
        Self { catalog, media }
    }
}

impl MusicProvider for YouTubeProvider {
    fn id(&self) -> ProviderId {
        ProviderId::YouTube
    }

    fn name(&self) -> &'static str {
        ProviderId::YouTube.display_name()
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            search: true,
            stream: true,
            browse_artist: true,
            browse_collection: true,
            radio: true,
            download: true,
            track_meta: false,
        }
    }

    fn search<'a>(&'a self, term: &'a str) -> BoxFuture<'a, Result<Vec<Track>, ApiError>> {
        Box::pin(async move {
            let v = self.catalog.query("tracks", term, "").await?;
            Ok(convert::entries(&v, "items")
                .iter()
                .map(convert::track)
                .collect())
        })
    }

    fn resolve_stream<'a>(
        &'a self,
        id: &'a str,
        quality: &'a str,
    ) -> BoxFuture<'a, Result<ProviderStream, MediaError>> {
        Box::pin(async move {
            let (stream, via) = self.media.fetch_stream(id, quality).await?;
            Ok(ProviderStream {
                source: StreamSource::Web {
                    url: stream.url,
                    expires: stream.expires,
                },
                mime: stream.mime,
                seconds: stream.seconds,
                via,
            })
        })
    }

    fn radio<'a>(&'a self, track_id: &'a str) -> BoxFuture<'a, Result<Vec<Track>, ApiError>> {
        Box::pin(async move {
            let v = self.catalog.query("radio", "", track_id).await?;
            Ok(convert::entries(&v, "items")
                .iter()
                .map(convert::track)
                .collect())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeProvider {
        id: ProviderId,
        tracks: Vec<Track>,
    }

    impl MusicProvider for FakeProvider {
        fn id(&self) -> ProviderId {
            self.id
        }

        fn name(&self) -> &'static str {
            "Fake"
        }

        fn capabilities(&self) -> ProviderCapabilities {
            ProviderCapabilities {
                search: true,
                stream: true,
                track_meta: true,
                ..Default::default()
            }
        }

        fn search<'a>(&'a self, term: &'a str) -> BoxFuture<'a, Result<Vec<Track>, ApiError>> {
            Box::pin(async move {
                Ok(self
                    .tracks
                    .iter()
                    .filter(|t| t.title.to_lowercase().contains(&term.to_lowercase()))
                    .cloned()
                    .collect())
            })
        }

        fn track<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Option<Track>, ApiError>> {
            Box::pin(async move { Ok(self.tracks.iter().find(|t| t.id == id).cloned()) })
        }

        fn resolve_stream<'a>(
            &'a self,
            id: &'a str,
            _quality: &'a str,
        ) -> BoxFuture<'a, Result<ProviderStream, MediaError>> {
            Box::pin(async move {
                if self.tracks.iter().any(|t| t.id == id) {
                    Ok(ProviderStream {
                        source: StreamSource::Web {
                            url: format!("https://example.com/{id}.mp3"),
                            expires: None,
                        },
                        mime: "audio/mpeg".into(),
                        seconds: Some(120.0),
                        via: "fake",
                    })
                } else {
                    Err(MediaError::Unavailable)
                }
            })
        }
    }

    #[test]
    fn id_router_handles_legacy_and_new_prefixes() {
        assert_eq!(route_id("dQw4w9WgXcQ"), Some(ProviderId::YouTube));
        assert_eq!(
            route_id("local-550e8400-e29b-41d4-a716-446655440000"),
            Some(ProviderId::Local)
        );
        assert_eq!(route_id("sc-123456789"), Some(ProviderId::SoundCloud));
        assert_eq!(route_id("audius-D7KyD"), Some(ProviderId::Audius));
        assert_eq!(route_id("jamendo-1847291"), Some(ProviderId::Jamendo));
        assert_eq!(route_id("ia-gd1977_01"), Some(ProviderId::InternetArchive));
        assert_eq!(
            route_id("radio-550e8400-e29b-41d4-a716-446655440000"),
            Some(ProviderId::Radio)
        );
        assert!(is_podcast_id("pod-0123456789abcdef"));
        assert!(!is_radio_id("radio-short"));
        assert!(!is_radio_id("dQw4w9WgXcQ"));
        assert!(!is_podcast_id("pod-0123456789ABCDEF"));
        assert!(!is_podcast_id("dQw4w9WgXcQ"));

        // Reject unsafe or malformed IDs
        assert_eq!(route_id(""), None);
        assert_eq!(route_id("local-"), None);
        assert_eq!(route_id("sc-abc"), None);
        assert_eq!(route_id("jamendo-abc"), None);
        assert_eq!(route_id("ia-has.dot"), None);
        assert_eq!(route_id("audius-bad/slash"), None);
        assert_eq!(route_id(&format!("ia-{}", "a".repeat(130))), None);
    }

    #[tokio::test]
    async fn dynamic_dispatch_registry_routes_and_resolves() {
        let track = Track {
            id: "audius-abc123".into(),
            title: "Test Signal".into(),
            duration_ms: 120_000,
            ..Default::default()
        };
        let registry = ProviderRegistry::new(vec![Arc::new(FakeProvider {
            id: ProviderId::Audius,
            tracks: vec![track.clone()],
        })]);

        let p = registry.for_track("audius-abc123").expect("provider");
        assert_eq!(p.id(), ProviderId::Audius);
        assert!(p.capabilities().search);

        let hits = p.search("signal").await.unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "audius-abc123");

        let meta = p.track("audius-abc123").await.unwrap().unwrap();
        assert_eq!(meta.title, "Test Signal");

        let stream = p.resolve_stream("audius-abc123", "high").await.unwrap();
        assert_eq!(stream.via, "fake");
        assert!(matches!(stream.source, StreamSource::Web { .. }));
    }
}
