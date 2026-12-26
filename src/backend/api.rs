//! High-level async API used by the UI. Everything runs on a dedicated tokio runtime so it works
//! regardless of the UI executor. Errors are typed (`ApiError`, see `error.rs`).
use super::{
    catalog::Catalog,
    convert,
    error::{ApiError, ApiResult, CatalogError, ImportError, LyricsError, ShareError},
    import::{self, Source},
    import_flow::{self, ImportResult, PreparedImport},
    lyrics::{self, LyricsQuery},
    lyrics_cache,
    media::Media,
    provider::{LocalProvider, ProviderId, ProviderRegistry, SoundCloudProvider, YouTubeProvider},
    providers::{archive::ArchiveProvider, audius::AudiusProvider, jamendo::JamendoProvider},
    share, spotify_account, spotify_auth, translate, ytdlp,
};
use crate::model::*;
use serde_json::Value;
use std::{
    future::Future,
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::Duration,
};

pub use super::import::SpotifyTrack;

const CATALOG_TIMEOUT: Duration = Duration::from_secs(25);

struct Backend {
    rt: tokio::runtime::Runtime,
    catalog: Arc<Catalog>,
    media: Arc<Media>,
    providers: ProviderRegistry,
    fallback_cache: super::fallback::FallbackCache,
    health: super::health::ProviderHealth,
    loudness: super::loudness::LoudnessCache,
    scrobble: super::scrobble::ScrobbleServiceHandle,
    cache_root: PathBuf,
}

static BACKEND: OnceLock<Backend> = OnceLock::new();

/// Per-user data directory (`%APPDATA%\Whytify` on Windows, `Context.getFilesDir()` on Android,
/// `WHYTIFY_DATA_DIR` overrides).
pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("WHYTIFY_DATA_DIR") {
        return PathBuf::from(p);
    }
    #[cfg(target_os = "android")]
    {
        return crate::android::files_dir().join("whytify");
    }
    #[cfg(not(target_os = "android"))]
    {
        // `%APPDATA%\Whytify` (roaming app data), the folder the docs and the uninstaller name.
        directories::BaseDirs::new()
            .map(|d| d.data_dir().join("Whytify"))
            .unwrap_or_else(|| std::env::temp_dir().join("Whytify"))
    }
}

/// Disposable cache directory (`Context.getCacheDir()/whytify` on Android, same as `data_dir()`
/// on desktop). Persistent user data and authorized offline downloads remain in [`data_dir`].
pub fn cache_dir() -> PathBuf {
    #[cfg(target_os = "android")]
    {
        if std::env::var_os("WHYTIFY_DATA_DIR").is_some() {
            return data_dir();
        }
        return crate::android::cache_dir().join("whytify");
    }
    #[cfg(not(target_os = "android"))]
    {
        data_dir()
    }
}

/// Non-destructively migrate disposable cache subdirectories (`cache`, `covers`, `lyrics`) from
/// `persistent_root` to `cache_root`. Safe to re-run (idempotent): never overwrites existing
/// destination files and never touches `downloads/` or persistent JSON files.
pub fn migrate_disposable_caches(persistent_root: &std::path::Path, cache_root: &std::path::Path) {
    if persistent_root == cache_root {
        return;
    }
    for sub in ["cache", "covers", "lyrics"] {
        let src_dir = persistent_root.join(sub);
        if !src_dir.is_dir() {
            continue;
        }
        let dst_dir = cache_root.join(sub);
        if std::fs::create_dir_all(&dst_dir).is_err() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&src_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if !ft.is_file() {
                continue;
            }
            let name = entry.file_name();
            if name.to_string_lossy().ends_with(".migtmp") {
                let _ = std::fs::remove_file(entry.path());
                continue;
            }
            let dst = dst_dir.join(&name);
            if dst.exists() {
                continue;
            }
            let src = entry.path();
            if std::fs::rename(&src, &dst).is_ok() {
                continue;
            }
            let tmp = dst_dir.join(format!("{}.migtmp", name.to_string_lossy()));
            if let (Ok(meta), Ok(_)) = (std::fs::metadata(&src), std::fs::copy(&src, &tmp)) {
                if std::fs::metadata(&tmp).is_ok_and(|d| d.len() == meta.len())
                    && std::fs::rename(&tmp, &dst).is_ok()
                {
                    let _ = std::fs::remove_file(&src);
                } else {
                    let _ = std::fs::remove_file(&tmp);
                }
            } else {
                let _ = std::fs::remove_file(&tmp);
            }
        }
        let _ = std::fs::remove_dir(&src_dir);
    }
}

fn internal(e: impl std::fmt::Display) -> ApiError {
    ApiError::Internal(e.to_string())
}

/// Start the runtime, the media proxy and the catalog client. Call once before the UI starts.
pub fn init() -> ApiResult<()> {
    let root = data_dir();
    let cache_root = cache_dir();
    std::fs::create_dir_all(&root).map_err(internal)?;
    std::fs::create_dir_all(&cache_root).map_err(internal)?;
    migrate_disposable_caches(&root, &cache_root);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .map_err(internal)?;
    let health = super::health::ProviderHealth::new();
    let media = rt.block_on(Media::open_with_dirs(
        root.clone(),
        cache_root.clone(),
        health.clone(),
    ))?;
    let catalog = Arc::new(Catalog::new());
    let providers = ProviderRegistry::new(vec![
        Arc::new(YouTubeProvider::new(catalog.clone(), media.clone())),
        Arc::new(SoundCloudProvider::new(media.clone())),
        Arc::new(LocalProvider::new(media.clone())),
        Arc::new(AudiusProvider),
        Arc::new(JamendoProvider::default()),
        Arc::new(ArchiveProvider::default()),
    ]);
    let loudness = super::loudness::LoudnessCache::open(&root);
    let scrobble = super::scrobble::ScrobbleServiceHandle::open(&root);
    let backend = Backend {
        rt,
        catalog,
        media,
        providers,
        fallback_cache: super::fallback::FallbackCache::new(),
        health,
        loudness,
        scrobble,
        cache_root,
    };
    if BACKEND.set(backend).is_ok() {
        if let Ok(b) = backend_ref() {
            let cat = b.catalog.clone();
            b.rt.spawn(async move { cat.warm().await });
            b.rt.spawn(b.media.clone().warm());
        }
    }
    Ok(())
}

fn backend_ref() -> ApiResult<&'static Backend> {
    BACKEND
        .get()
        .ok_or_else(|| ApiError::Internal("backend::init() must run first".into()))
}

/// Run a future on the backend runtime and await its result from any executor.
async fn run<T: Send + 'static>(fut: impl Future<Output = T> + Send + 'static) -> ApiResult<T> {
    backend_ref()?.rt.spawn(fut).await.map_err(internal)
}

async fn query(section: &'static str, term: String, key: String) -> ApiResult<Value> {
    let b = backend_ref()?;
    run(async move {
        tokio::time::timeout(CATALOG_TIMEOUT, b.catalog.query(section, &term, &key))
            .await
            .map_err(|_| CatalogError::Network("timeout".into()))?
    })
    .await?
    .map_err(ApiError::from)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchKind {
    #[default]
    All,
    Track,
    Artist,
    Album,
    Playlist,
    /// Songs on SoundCloud (through yt-dlp).
    SoundCloud,
}

impl SearchKind {
    fn wants(self, other: SearchKind) -> bool {
        self == SearchKind::All || self == other
    }
}

async fn section(on: bool, name: &'static str, term: &str) -> ApiResult<Value> {
    if on {
        query(name, term.to_owned(), String::new()).await
    } else {
        Ok(Value::Null)
    }
}

/// Search the catalog. `All` tolerates a partly failing catalog; a single kind reports its error.
pub async fn search(kind: SearchKind, term: &str) -> ApiResult<SearchResults> {
    let term = term.trim();
    if term.is_empty() {
        return Ok(SearchResults::default());
    }
    if let Some(id) = super::import::youtube_video_id(term) {
        // A pasted video link: its watch list starts with the video itself.
        let mut tracks = radio(&id).await?;
        tracks.retain(|t| *t.id == *id);
        tracks.truncate(1);
        return Ok(SearchResults {
            tracks,
            ..SearchResults::default()
        });
    }
    if kind == SearchKind::SoundCloud {
        let b = backend_ref()?;
        let term = term.to_owned();
        let tracks = run(async move {
            let Some(p) = b.providers.get(ProviderId::SoundCloud) else {
                return Ok(Vec::new());
            };
            match p.search(&term).await {
                Ok(v) => {
                    b.health.record_success(ProviderId::SoundCloud);
                    Ok(v)
                }
                Err(e) => {
                    b.health.record_error(ProviderId::SoundCloud, e.to_string());
                    Err(e)
                }
            }
        })
        .await??;
        return Ok(SearchResults {
            tracks,
            ..SearchResults::default()
        });
    }
    let settings = crate::store::settings().get();
    let enabled = if kind.wants(SearchKind::Track) {
        enabled_search_providers(&settings)
    } else {
        Vec::new()
    };
    let providers_fut = async {
        if enabled.is_empty() {
            return Vec::new();
        }
        let Ok(b) = backend_ref() else {
            return Vec::new();
        };
        let term = term.to_owned();
        run(async move { search_providers(&b.providers, &enabled, &term).await })
            .await
            .unwrap_or_default()
    };
    let (t, ar, al, pl, provider_sections) = futures_util::join!(
        section(kind.wants(SearchKind::Track), "tracks", term),
        section(kind.wants(SearchKind::Artist), "artists", term),
        section(kind.wants(SearchKind::Album), "albums", term),
        section(kind.wants(SearchKind::Playlist), "lists", term),
        providers_fut,
    );
    if let Ok(b) = backend_ref() {
        if kind.wants(SearchKind::Track) {
            match &t {
                Ok(_) => b.health.record_success(ProviderId::YouTube),
                Err(e) => b.health.record_error(ProviderId::YouTube, e.to_string()),
            }
        }
    }
    if kind != SearchKind::All {
        for r in [&t, &ar, &al, &pl] {
            if let Err(e) = r {
                if provider_sections.is_empty() {
                    return Err(e.clone());
                }
            }
        }
    }
    let list = |v: ApiResult<Value>| v.map(|v| convert::entries(&v, "items")).unwrap_or_default();
    Ok(SearchResults {
        tracks: list(t).iter().map(convert::track).collect(),
        artists: list(ar).into_iter().map(convert::artist_item).collect(),
        albums: list(al).into_iter().map(convert::album_item).collect(),
        playlists: list(pl).into_iter().map(convert::playlist_item).collect(),
        provider_sections,
    })
}

pub(crate) fn enabled_search_providers(
    settings: &crate::store::Settings,
) -> Vec<(ProviderId, &'static str)> {
    let mut out = Vec::new();
    if settings.provider_audius {
        out.push((ProviderId::Audius, "Audius"));
    }
    if settings.provider_jamendo && !settings.jamendo_client_id.trim().is_empty() {
        out.push((ProviderId::Jamendo, "Jamendo"));
    }
    if settings.provider_archive {
        out.push((ProviderId::InternetArchive, "Internet Archive"));
    }
    out
}

pub(crate) async fn search_providers(
    registry: &ProviderRegistry,
    enabled: &[(ProviderId, &'static str)],
    term: &str,
) -> Vec<(Text, Vec<Track>)> {
    let health = backend_ref().ok().map(|b| &b.health);
    let futs = enabled.iter().map(|&(pid, label)| async move {
        let p = registry.get(pid)?;
        match tokio::time::timeout(Duration::from_secs(4), p.search(term)).await {
            Ok(Ok(res)) => {
                if let Some(h) = health {
                    h.record_success(pid);
                }
                (!res.is_empty()).then_some((Text::from(label), res))
            }
            Ok(Err(e)) => {
                if let Some(h) = health {
                    h.record_error(pid, e.to_string());
                }
                None
            }
            Err(_) => {
                if let Some(h) = health {
                    h.record_error(pid, "Search timed out");
                }
                None
            }
        }
    });
    futures_util::future::join_all(futs)
        .await
        .into_iter()
        .flatten()
        .collect()
}

pub async fn artist(id: &str) -> ApiResult<ArtistDetails> {
    let v = query("artist", String::new(), id.to_owned()).await?;
    Ok(ArtistDetails {
        id: id.into(),
        name: v["name"].as_str().unwrap_or("").into(),
        bio: v["description"].as_str().unwrap_or("").to_owned(),
        cover: convert::cover(v["artwork"].as_str().unwrap_or("")),
        tracks: convert::entries(&v, "items")
            .iter()
            .map(convert::track)
            .collect(),
        albums: convert::entries(&v, "releases")
            .into_iter()
            .map(convert::album_item)
            .collect(),
    })
}

pub async fn collection(kind: CollectionKind, id: &str) -> ApiResult<CollectionDetails> {
    let section = if kind == CollectionKind::Album {
        "album"
    } else {
        "list"
    };
    let v = query(section, String::new(), id.to_owned()).await?;
    let tracks: Vec<Track> = convert::entries(&v, "items")
        .iter()
        .map(convert::track)
        .collect();
    let author = tracks.first().map(Track::artists_label).unwrap_or_default();
    Ok(CollectionDetails {
        kind,
        id: id.into(),
        title: v["name"].as_str().unwrap_or("").into(),
        author,
        description: v["description"].as_str().unwrap_or("").to_owned(),
        cover: convert::cover(v["artwork"].as_str().unwrap_or("")),
        tracks,
    })
}

/// Similar tracks ("autoplay similar") for a track id.
pub async fn radio(track_id: &str) -> ApiResult<Vec<Track>> {
    let b = backend_ref()?;
    let id = track_id.to_owned();
    run(async move {
        let Some(p) = b.providers.get(ProviderId::YouTube) else {
            return Ok(Vec::new());
        };
        p.radio(&id).await
    })
    .await?
}

/// Discovery rows for language `hl` (`tr`, `pt-BR`…) and country `gl` (`TR`; `None` lets the
/// server use the connection's country), or only the rows of one mood `chip`.
pub async fn discover(hl: String, gl: Option<String>, chip: Option<String>) -> ApiResult<Discover> {
    use super::catalog::discover;
    let raw = run(async move {
        tokio::time::timeout(
            CATALOG_TIMEOUT,
            discover::discover(&hl, gl.as_deref(), chip.as_deref()),
        )
        .await
        .map_err(|_| CatalogError::Network("timeout".into()))?
    })
    .await?
    .map_err(ApiError::from)?;
    let shelves = raw
        .shelves
        .into_iter()
        .map(|s| Shelf {
            title: s.title,
            items: match s.kind {
                "track" => ShelfItems::Tracks(s.items.iter().map(convert::track).collect()),
                "album" => {
                    ShelfItems::Albums(s.items.into_iter().map(convert::album_item).collect())
                }
                "list" => {
                    ShelfItems::Playlists(s.items.into_iter().map(convert::playlist_item).collect())
                }
                _ => ShelfItems::Artists(s.items.into_iter().map(convert::artist_item).collect()),
            },
        })
        .collect();
    let chips = raw
        .chips
        .into_iter()
        .map(|c| MoodChip {
            label: c.label,
            params: c.params,
        })
        .collect();
    Ok(Discover { chips, shelves })
}

fn links(v: &Value) -> Vec<CatalogLink> {
    v["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|i| serde_json::from_value::<CatalogLink>(i.clone()).ok())
                .filter(|l| !l.name.is_empty() && !l.key.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// The catalog's genres (for the user's region), in catalog order.
pub async fn genres() -> ApiResult<Vec<CatalogLink>> {
    Ok(links(&query("genres", String::new(), String::new()).await?))
}

/// Playlists of one genre, in catalog order; open one with [`collection`] (`Playlist`).
pub async fn genre_playlists(genre_key: &str) -> ApiResult<Vec<CatalogLink>> {
    Ok(links(
        &query("genre", String::new(), genre_key.to_owned()).await?,
    ))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    Economy,
    #[default]
    High,
}

impl Quality {
    fn as_str(self) -> &'static str {
        match self {
            Quality::Economy => "economy",
            Quality::High => "high",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    /// Loopback proxy URL for the `<audio>` element.
    pub url: String,
    pub mime: String,
    pub seconds: Option<f64>,
    /// Set when a fallback provider served the stream instead of the track's own provider.
    pub via: Option<String>,
    /// Optional integrated loudness in LUFS from stream or download metadata.
    pub loudness_lufs: Option<f64>,
}

/// A downloaded track: its saved metadata, size on disk and when it was saved (Unix ms).
#[derive(Clone, Debug, PartialEq)]
pub struct Downloaded {
    pub track: Track,
    pub bytes: u64,
    pub saved_ms: u64,
}

/// Download `track` completely for offline listening; returns its size. Local files and
/// already downloaded tracks return at once.
pub async fn download_track(track: &Track, quality: Quality) -> ApiResult<u64> {
    let b = backend_ref()?;
    let id = track.id.to_string();
    let meta = serde_json::to_value(track).map_err(internal)?;
    Ok(run(async move { b.media.download(&id, quality.as_str(), meta).await }).await??)
}

/// Every downloaded track, newest first (entries whose metadata cannot be read are skipped).
pub async fn downloads() -> ApiResult<Vec<Downloaded>> {
    let b = backend_ref()?;
    let records = run(async move { b.media.downloads().await }).await??;
    Ok(records
        .into_iter()
        .filter_map(|r| {
            let track: Track = serde_json::from_value(r.meta).ok()?;
            (!track.id.is_empty()).then_some(Downloaded {
                track,
                bytes: r.bytes,
                saved_ms: r.saved_ms,
            })
        })
        .collect())
}

/// Copy a downloaded track into `dir` as a tagged `Artist - Title.m4a`; returns the new file.
pub async fn export_download(track_id: &str, dir: PathBuf) -> ApiResult<PathBuf> {
    let (b, id) = (backend_ref()?, track_id.to_owned());
    Ok(run(async move { b.media.export_download(&id, &dir).await }).await??)
}

pub async fn remove_download(track_id: &str) -> ApiResult<()> {
    let (b, id) = (backend_ref()?, track_id.to_owned());
    Ok(run(async move { b.media.remove_download(&id).await }).await??)
}

pub async fn stream(track_id: &str, quality: Quality) -> ApiResult<Stream> {
    let (b, id) = (backend_ref()?, track_id.to_owned());
    let r = run(async move { b.media.resolve(&id, quality.as_str()).await }).await??;
    Ok(Stream {
        url: r.url,
        mime: r.mime,
        seconds: r.seconds,
        via: None,
        loudness_lufs: r.loudness_lufs,
    })
}

/// Like [`stream`], but drops any remembered address first (used for the retry after a failure,
/// when the remembered one is the thing that just failed).
pub async fn stream_fresh(track_id: &str, quality: Quality) -> ApiResult<Stream> {
    let (b, id) = (backend_ref()?, track_id.to_owned());
    let r = run(async move {
        b.media.forget(&id, quality.as_str()).await;
        b.media.resolve(&id, quality.as_str()).await
    })
    .await??;
    Ok(Stream {
        url: r.url,
        mime: r.mime,
        seconds: r.seconds,
        via: None,
        loudness_lufs: r.loudness_lufs,
    })
}

pub fn provider_health() -> Vec<(ProviderId, super::health::ProviderHealthEntry)> {
    match backend_ref() {
        Ok(b) => b.health.snapshot(),
        Err(_) => super::health::ProviderHealth::new().snapshot(),
    }
}

/// Return the local filesystem path for a registered local track id, if known.
pub fn local_path(track_id: &str) -> Option<PathBuf> {
    backend_ref().ok()?.media.local_path(track_id)
}

pub fn watched_scan_status() -> super::watched::ScanStatus {
    super::watched::scan_status()
}

pub fn cancel_watched_scan() {
    super::watched::cancel_scan();
}

/// Start a background watched-folder scan (one folder at a time, low priority).
pub fn start_watched_scan(
    folders: Vec<PathBuf>,
    lib: crate::store::Library,
    on_done: impl FnOnce(super::watched::ScanPlan) + Send + 'static,
) -> bool {
    let Ok(b) = backend_ref() else {
        return false;
    };
    let dir = data_dir();
    let media = b.media.clone();
    let _guard = b.rt.enter();
    super::watched::start_scan_async(media, dir, folders, lib, on_done)
}

/// Read editable tag fields for a registered local track.
pub async fn read_local_tags(
    track_id: &str,
) -> Result<super::tag_editor::EditableTags, super::tag_editor::TagEditorError> {
    let b = backend_ref()
        .map_err(|_| super::tag_editor::TagEditorError::Io("Backend not ready".into()))?;
    let path = b
        .media
        .local_path(track_id)
        .ok_or_else(|| super::tag_editor::TagEditorError::Io("Track path not found".into()))?;
    let _guard = b.rt.enter();
    tokio::task::spawn_blocking(move || super::tag_editor::read_editable_tags(&path))
        .await
        .map_err(|e| super::tag_editor::TagEditorError::Io(e.to_string()))?
}

/// Safely save edited tags for a registered local track, invalidating loudness cache and updating
/// the watched-folder stamp.
pub async fn save_local_tags(
    track_id: &str,
    input: super::tag_editor::TagEditInput,
    make_backup: bool,
) -> Result<Track, super::tag_editor::TagEditorError> {
    let b = backend_ref()
        .map_err(|_| super::tag_editor::TagEditorError::Io("Backend not ready".into()))?;
    let path = b
        .media
        .local_path(track_id)
        .ok_or_else(|| super::tag_editor::TagEditorError::Io("Track path not found".into()))?;
    let dir = data_dir();
    let covers = b.media.covers_dir();
    let tid = track_id.to_owned();
    let loudness = b.loudness.clone();
    let _guard = b.rt.enter();
    let (mut track, _) = tokio::task::spawn_blocking(move || {
        let res = super::tag_editor::save_tags_blocking(&path, &input, &dir, &covers, make_backup)?;
        loudness.invalidate(&path);
        super::watched::update_stamp_for_path(&dir, &path);
        Ok(res)
    })
    .await
    .map_err(|e| super::tag_editor::TagEditorError::Io(e.to_string()))??;
    track.id = tid.into();
    Ok(track)
}

pub fn scrobble_status() -> super::scrobble::ScrobbleUiStatus {
    match backend_ref() {
        Ok(b) => b.scrobble.status(),
        Err(_) => super::scrobble::ScrobbleUiStatus::default(),
    }
}

pub fn record_scrobble(track: &Track, started_at: u64, settings: crate::store::Settings) {
    let Ok(b) = backend_ref() else {
        return;
    };
    let Some(meta) = super::scrobble::ScrobbleMeta::from_track(
        track,
        started_at,
        settings.scrobble_clean_titles,
    ) else {
        return;
    };
    b.scrobble.enqueue(&meta, &settings);
    let sc = b.scrobble.clone();
    b.rt.spawn(async move {
        sc.flush(&settings).await;
    });
}

pub fn notify_scrobble_now_playing(track: &Track, settings: crate::store::Settings) {
    let Ok(b) = backend_ref() else {
        return;
    };
    let Some(meta) = super::scrobble::ScrobbleMeta::from_track(
        track,
        super::scrobble::now_secs(),
        settings.scrobble_clean_titles,
    ) else {
        return;
    };
    let sc = b.scrobble.clone();
    b.rt.spawn(async move {
        sc.send_now_playing(&meta, &settings).await;
    });
}

pub fn flush_scrobbles(settings: crate::store::Settings) {
    let Ok(b) = backend_ref() else {
        return;
    };
    if !b
        .scrobble
        .has_due_items_at(&settings, super::scrobble::now_secs())
    {
        return;
    }
    let sc = b.scrobble.clone();
    b.rt.spawn(async move {
        sc.flush(&settings).await;
    });
}

pub fn disconnect_scrobble(service: super::scrobble::ScrobbleService) {
    if let Ok(b) = backend_ref() {
        b.scrobble.disconnect(service);
    }
}

pub async fn validate_listenbrainz(base_url: String, token: String) -> Result<String, String> {
    let b = backend_ref().map_err(|_| "Backend not ready".to_owned())?;
    let sc = b.scrobble.clone();
    let user = run(async move { sc.validate_lb(&base_url, &token).await })
        .await
        .map_err(|e| e.to_string())??;
    let cfg = (*crate::store::settings().get()).clone();
    flush_scrobbles(cfg);
    Ok(user)
}

pub async fn lfm_start_auth(api_key: String) -> Result<String, String> {
    let b = backend_ref().map_err(|_| "Backend not ready".to_owned())?;
    let sc = b.scrobble.clone();
    run(async move { sc.lfm_get_token(&api_key).await })
        .await
        .map_err(|e| e.to_string())?
}

pub async fn lfm_finish_auth(
    api_key: String,
    api_secret: String,
    token: String,
) -> Result<String, String> {
    let b = backend_ref().map_err(|_| "Backend not ready".to_owned())?;
    let sc = b.scrobble.clone();
    let (sk, name) = run(async move { sc.lfm_get_session(&api_key, &api_secret, &token).await })
        .await
        .map_err(|e| e.to_string())??;
    super::secrets::set(super::secrets::LFM_SESSION_KEY, &sk)?;
    Ok(name)
}

pub fn radio_register_stations(stations: &[RadioStation]) {
    if let Ok(b) = backend_ref() {
        b.media.radio.remember(stations);
    }
}

pub fn radio_station_by_id(track_id: &str) -> Option<RadioStation> {
    backend_ref().ok()?.media.radio.get(track_id)
}

pub async fn radio_search(
    name: String,
    tag: String,
    country: String,
    language: String,
) -> Result<Vec<RadioStation>, String> {
    let b = backend_ref().map_err(|_| "Backend not ready".to_owned())?;
    let dir = b.media.radio.clone();
    run(async move { dir.search(&name, &tag, &country, &language).await })
        .await
        .map_err(|e| e.to_string())?
}

pub fn radio_record_click(stationuuid: String) {
    let Ok(b) = backend_ref() else {
        return;
    };
    let dir = b.media.radio.clone();
    b.rt.spawn(async move {
        dir.record_click(&stationuuid).await;
    });
}

pub fn radio_now_playing(track_id: &str) -> Option<String> {
    super::radio::current_icy_title(track_id)
}

/// Read ReplayGain tags or cached loudness for a local track; optionally schedules background
/// measurement if not yet cached (never blocks playback or changes gain mid-track).
pub async fn local_loudness(
    track_id: &str,
    measure_bg: bool,
) -> Option<crate::player::effects::TrackLoudness> {
    let b = backend_ref().ok()?;
    let path = b.media.local_path(track_id)?;
    let tags = super::local_tags::read_replaygain(&path);
    if tags.track_gain_db.is_some() || tags.album_gain_db.is_some() {
        return Some(crate::player::effects::TrackLoudness::from_replaygain_tags(
            tags.track_gain_db,
            tags.album_gain_db,
            tags.track_peak,
            tags.album_peak,
        ));
    }
    if let Some((lufs, peak)) = b.loudness.get(&path) {
        return Some(crate::player::effects::TrackLoudness::from_lufs(
            lufs,
            (peak > 0.0).then_some(peak),
        ));
    }
    if measure_bg {
        let cache = b.loudness.clone();
        b.rt.spawn(async move {
            let _ = cache.measure_if_needed(path).await;
        });
    }
    None
}

/// Pre-measure an upcoming local track in the background when prefetched.
pub fn prefetch_local_loudness(track_id: &str) {
    let Ok(b) = backend_ref() else {
        return;
    };
    let Some(path) = b.media.local_path(track_id) else {
        return;
    };
    if b.loudness.get(&path).is_some() {
        return;
    }
    let cache = b.loudness.clone();
    b.rt.spawn(async move {
        let tags = super::local_tags::read_replaygain(&path);
        if tags.track_gain_db.is_some() || tags.album_gain_db.is_some() {
            return;
        }
        let _ = cache.measure_if_needed(path).await;
    });
}

/// Generalized fallback when a track's primary stream fails: tries SoundCloud first (unless
/// already `sc-`) and then enabled providers, without changing `track.id`.
pub async fn stream_fallback(track: &Track, quality: Quality) -> ApiResult<Stream> {
    let b = backend_ref()?;
    let track = track.clone();
    let settings = crate::store::settings().get();
    let (r, via) = run(async move {
        super::fallback::resolve_fallback(
            &b.media,
            &b.providers,
            &b.fallback_cache,
            &b.health,
            &settings,
            &track,
            quality.as_str(),
        )
        .await
    })
    .await??;
    Ok(Stream {
        url: r.url,
        mime: r.mime,
        seconds: r.seconds,
        via: Some(via.to_owned()),
        loudness_lufs: r.loudness_lufs,
    })
}

/// Warm the stream cache for tracks likely to play next. Fire and forget.
pub fn prefetch(track_ids: &[String], quality: Quality) {
    let Ok(b) = backend_ref() else { return };
    let _guard = b.rt.enter();
    for id in track_ids {
        b.media.prefetch(id, quality.as_str());
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CacheInfo {
    pub bytes: u64,
    pub tracks: u64,
    pub path: PathBuf,
}

pub async fn cache_info() -> ApiResult<CacheInfo> {
    let b = backend_ref()?;
    let (bytes, tracks) = run(async move { b.media.stats().await }).await??;
    Ok(CacheInfo {
        bytes,
        tracks,
        path: b.cache_root.join("cache"),
    })
}

pub async fn clear_cache() -> ApiResult<()> {
    let b = backend_ref()?;
    Ok(run(async move { b.media.clear().await }).await??)
}

pub fn open_cache_folder() {
    #[cfg(not(target_os = "android"))]
    if let Ok(b) = backend_ref() {
        let _ = open::that(b.cache_root.join("cache"));
    }
}

/// LRCLIB lookup. Makes no request and returns `Disabled` unless `enabled` (the user's opt-in).
/// Lyrics found once are kept on disk and answered from there.
pub async fn lyrics(enabled: bool, query: &LyricsQuery<'_>) -> ApiResult<Option<Lyrics>> {
    if !enabled {
        return Err(LyricsError::Disabled.into());
    }
    if query.video_id.is_some_and(super::provider::is_non_music_id) {
        return Ok(None);
    }
    let dir = backend_ref()?.cache_root.join(lyrics_cache::DIR);
    let key = lyrics_cache::cache_key(query);
    let (d, k) = (dir.clone(), key.clone());
    let cached = run(async move { lyrics_cache::get(&d, &k) }).await?;
    if let Some(l) = cached.as_ref().and_then(|e| e.lyrics.clone()) {
        return Ok(Some(l));
    }
    let found = best_lyrics(query).await?;
    if let Some(l) = &found {
        let entry = lyrics_cache::Entry {
            lyrics: Some(l.clone()),
            ..cached.unwrap_or_default()
        };
        // A full disk only costs the next lookup a request.
        let _ = run(async move { lyrics_cache::put(&dir, &key, &entry) }).await;
    }
    Ok(found)
}

/// YouTube Music's timed lyrics first (they match the streamed recording), then LRCLIB; YouTube's
/// plain text only when LRCLIB has nothing. A YouTube failure just falls through to LRCLIB.
async fn best_lyrics(query: &LyricsQuery<'_>) -> Result<Option<Lyrics>, LyricsError> {
    let ytm = match query.video_id {
        Some(id) => super::lyrics_ytm::fetch(id).await.ok().flatten(),
        None => None,
    };
    if ytm.as_ref().is_some_and(Lyrics::is_synced) {
        return Ok(ytm);
    }
    match lyrics::fetch(true, query).await {
        Ok(Some(l)) if l.is_synced() || ytm.is_none() => Ok(Some(l)),
        Ok(found) => Ok(ytm.or(found)),
        Err(e) => ytm.map_or(Err(e), |l| Ok(Some(l))),
    }
}

/// `lines` translated into `lang` (a UI language code), one entry per line. Translations are kept
/// on disk next to the song's lyrics.
pub async fn translate_lyrics(
    query: &LyricsQuery<'_>,
    lines: Vec<String>,
    lang: &'static str,
) -> ApiResult<Vec<String>> {
    let dir = backend_ref()?.cache_root.join(lyrics_cache::DIR);
    let key = lyrics_cache::cache_key(query);
    let (d, k) = (dir.clone(), key.clone());
    let cached = run(async move { lyrics_cache::get(&d, &k) }).await?;
    let hit = cached
        .as_ref()
        .and_then(|e| e.translations.get(lang))
        .filter(|t| t.len() == lines.len());
    if let Some(t) = hit {
        return Ok(t.clone());
    }
    let out = run(async move { translate::translate_from(translate::BASE, &lines, lang).await })
        .await??;
    let old = cached.unwrap_or_default();
    let mut translations = old.translations.clone();
    translations.insert(lang.to_owned(), out.clone());
    let entry = lyrics_cache::Entry {
        translations,
        ..old
    };
    let _ = run(async move { lyrics_cache::put(&dir, &key, &entry) }).await;
    Ok(out)
}

// ---- Import -------------------------------------------------------------------------------

fn import_err(e: ApiError) -> ImportError {
    match e {
        ApiError::Catalog(CatalogError::Network(_)) => ImportError::Offline,
        _ => ImportError::PrivateOrEmpty,
    }
}

/// YouTube Music's browse endpoint wants list ids as `VL<id>`, share links carry the bare `<id>`.
fn browse_list_id(id: &str) -> String {
    if id.starts_with("VL") {
        id.to_owned()
    } else {
        format!("VL{id}")
    }
}

/// Read the source named by `source` without saving anything (cheap preview for the dialog).
pub async fn import_prepare(source: &Source) -> Result<PreparedImport, ImportError> {
    match source {
        Source::Spotify(id) => import_flow::prepare_spotify(import::fetch_spotify(id).await?),
        Source::Apple(link) => import_flow::prepare_spotify(import::apple::fetch(link).await?),
        Source::SpotifyAccount { pick, name } => {
            let token = spotify_token()
                .await
                .map_err(|_| ImportError::PrivateOrEmpty)?;
            let list =
                spotify_account::tracks(spotify_account::API, &token, pick, name.clone()).await?;
            import_flow::prepare_spotify(list)
        }
        Source::Youtube(id) => {
            let c = collection(CollectionKind::Playlist, &browse_list_id(id))
                .await
                .map_err(import_err)?;
            import_flow::prepare_tracks(c.title.to_string(), c.cover, c.tracks)
        }
        Source::Shared(id) => shared_import(open_share(id).await.map_err(|e| match e {
            ShareError::Offline => ImportError::Offline,
            _ => ImportError::ShareGone,
        })?),
    }
}

/// Store a playlist (or one song, `single`) on the share relays and return its short link.
pub async fn share(name: String, tracks: Vec<Track>, single: bool) -> Result<String, ShareError> {
    run(async move { share::publish(&name, &tracks, single).await })
        .await
        .unwrap_or(Err(ShareError::Offline))
}

/// Open a listen-together room on the share relays (connections live on the backend runtime).
pub fn listen_connect(code: &str) -> ApiResult<super::listen::Connection> {
    Ok(super::listen::connect(backend_ref()?.rt.handle(), code))
}

/// Read the list behind a share id (checked against the id, cleaned like any outside input).
pub async fn open_share(id: &str) -> Result<share::Shared, ShareError> {
    let id = id.to_owned();
    run(async move { share::fetch(&id).await })
        .await
        .unwrap_or(Err(ShareError::Offline))
}

/// A shared list as an import: it already holds catalog tracks, so nothing needs matching.
pub fn shared_import(shared: share::Shared) -> Result<PreparedImport, ImportError> {
    let cover = shared.tracks.iter().find_map(|t| t.cover.clone());
    import_flow::prepare_tracks(shared.name, cover, shared.tracks)
}

/// Match a prepared import against the catalog. `progress(done, total)` fires after each track.
/// Returns `NothingMatched` when no track could be found.
pub async fn import_run(
    prepared: PreparedImport,
    progress: impl Fn(usize, usize) + Send + Sync,
) -> Result<ImportResult, ImportError> {
    import_flow::run(prepared, match_spotify_track, progress).await
}

async fn match_spotify_track(want: SpotifyTrack) -> Option<Track> {
    let v = query("tracks", import::search_term(&want), String::new())
        .await
        .ok()?;
    let found: Vec<Track> = convert::entries(&v, "items")
        .iter()
        .map(convert::track)
        .collect();
    import::best_match(&want, &found).map(|i| found[i].clone())
}

#[path = "api_local.rs"]
mod local;
pub use local::{
    add_local_files, import_audio, import_folder, local_lyrics, pick_cover_image,
    refresh_local_tracks,
};

/// The URL to show for a stored cover: `owcover:<hash>` (a local file's cover) becomes the
/// loopback proxy address of this launch; anything else is returned as is.
pub fn cover_src(url: &str) -> String {
    let Some(hash) = url.strip_prefix(super::local_tags::COVER_SCHEME) else {
        return url.to_owned();
    };
    match backend_ref() {
        Ok(b) if super::local_tags::valid_cover_hash(hash) => {
            format!("{}/cover-{hash}", b.media.base_url())
        }
        _ => String::new(),
    }
}

// ---- Spotify account ------------------------------------------------------------------------

pub fn spotify_signed_in() -> bool {
    spotify_auth::load(&data_dir()).is_some()
}

/// Sign in with the user's own Spotify app (opens the browser; waits up to five minutes).
pub async fn spotify_sign_in(client_id: String) -> Result<(), spotify_auth::AuthError> {
    let dir = data_dir();
    run(async move { spotify_auth::sign_in(&dir, &client_id).await })
        .await
        .map_err(|_| spotify_auth::AuthError::BadResponse)?
}

pub fn spotify_sign_out() -> std::io::Result<()> {
    spotify_auth::sign_out(&data_dir())
}

async fn spotify_token() -> Result<String, spotify_auth::AuthError> {
    let dir = data_dir();
    run(async move { spotify_auth::access_token(&dir, spotify_auth::ACCOUNTS).await })
        .await
        .map_err(|_| spotify_auth::AuthError::BadResponse)?
}

/// The signed-in user's playlists.
pub async fn spotify_playlists() -> Result<Vec<spotify_account::UserPlaylist>, ImportError> {
    let token = spotify_token()
        .await
        .map_err(|_| ImportError::PrivateOrEmpty)?;
    run(async move { spotify_account::playlists(spotify_account::API, &token).await })
        .await
        .map_err(|_| ImportError::Unreadable)?
}

// ---- yt-dlp ---------------------------------------------------------------------------------

pub async fn ytdlp_status() -> ytdlp::Status {
    run(ytdlp::status()).await.unwrap_or_default()
}

/// Network call to github.com; only call after the user agreed.
pub async fn ytdlp_check_update(known: Option<String>) -> ApiResult<ytdlp::UpdateCheck> {
    Ok(run(ytdlp::check_update(known)).await??)
}

/// Download + verify + install the newest yt-dlp. Only call after the user agreed.
pub async fn ytdlp_install(
    on_progress: impl Fn(ytdlp::Progress) + Send + Sync + 'static,
) -> ApiResult<ytdlp::Installed> {
    Ok(run(ytdlp::install_latest(on_progress)).await??)
}

/// Check and install a yt-dlp executable the user picked.
pub async fn ytdlp_adopt(src: std::path::PathBuf) -> ApiResult<ytdlp::Installed> {
    Ok(run(async move { ytdlp::adopt(&src).await }).await??)
}

/// Search podcasts via the iTunes Search API (opt-in; returns empty when disabled).
pub async fn podcast_search(query: String) -> ApiResult<Vec<super::podcasts::PodcastSearchResult>> {
    if !crate::store::settings().get().podcasts_enabled {
        return Ok(Vec::new());
    }
    Ok(run(async move { super::podcasts::search_itunes(&query).await }).await??)
}

fn pinned_podcast_ids() -> std::collections::HashSet<String> {
    let mut ids = std::collections::HashSet::new();
    if let Some(cur) = crate::player::controller::current_track() {
        if cur.id.starts_with("pod-") {
            ids.insert(cur.id.to_string());
        }
    }
    if let Ok(rd) = std::fs::read_dir(data_dir().join("downloads")) {
        for entry in rd.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if let Some(id) = name.strip_suffix(".audio") {
                    if id.starts_with("pod-") {
                        ids.insert(id.to_owned());
                    }
                }
            }
        }
    }
    ids
}

/// Subscribe to a podcast RSS/Atom feed, cache its cover art, and persist to `podcasts.json`.
pub async fn podcast_subscribe(feed_url: String) -> ApiResult<crate::store::podcasts::PodcastFeed> {
    let b = backend_ref()?;
    let covers_dir = b.media.covers_dir();
    let outcome = run(async move {
        let out = super::podcasts::fetch_and_parse_feed(&feed_url, None, None).await?;
        let super::podcasts::FeedFetchOutcome::Updated(feed) = out else {
            return Err(super::error::MediaError::BadResponse);
        };
        let mut feed = *feed;
        if let Some(ref cov) = feed.cover_url {
            feed.cover_file = super::podcasts::fetch_and_cache_cover(cov, &covers_dir).await;
        }
        Ok::<_, super::error::MediaError>(feed)
    })
    .await??;
    super::podcasts::bump_subscription_generation(&outcome.url);
    crate::store::podcasts()
        .update(|s| {
            let mut next = s.clone();
            next.upsert_feed(outcome.clone());
            next
        })
        .map_err(|e| ApiError::Media(super::error::MediaError::Io(e.to_string())))?;
    super::podcasts::reconcile_episodes(
        &crate::store::podcasts().get().feeds,
        &pinned_podcast_ids(),
    );
    Ok(outcome)
}

/// Unsubscribe from a podcast feed, invalidating any in-flight refresh (N02) and reconciling
/// the in-memory episode registry while keeping pinned active/downloaded episodes (N03).
pub fn podcast_unsubscribe(feed_url: &str) -> ApiResult<()> {
    super::podcasts::bump_subscription_generation(feed_url);
    crate::store::podcasts()
        .update(|s| {
            let mut next = s.clone();
            next.unsubscribe(feed_url);
            next
        })
        .map_err(|e| ApiError::Media(super::error::MediaError::Io(e.to_string())))?;
    super::podcasts::reconcile_episodes(
        &crate::store::podcasts().get().feeds,
        &pinned_podcast_ids(),
    );
    Ok(())
}

/// Refresh a single subscribed podcast feed using conditional GET (`ETag` / `If-Modified-Since`).
pub async fn podcast_refresh_feed(feed_url: String) -> ApiResult<bool> {
    if !crate::store::settings().get().podcasts_enabled {
        return Ok(false);
    }
    let b = backend_ref()?;
    let covers_dir = b.media.covers_dir();
    let sub_gen = super::podcasts::subscription_generation(&feed_url);
    let (etag, last_mod) = {
        let store = crate::store::podcasts().get();
        let Some(feed) = store.feeds.iter().find(|f| f.url == feed_url) else {
            return Ok(false);
        };
        (feed.etag.clone(), feed.last_modified.clone())
    };
    let fetch_url = feed_url.clone();
    let outcome = run(async move {
        let out =
            super::podcasts::fetch_and_parse_feed(&fetch_url, etag.as_deref(), last_mod.as_deref())
                .await?;
        match out {
            super::podcasts::FeedFetchOutcome::NotModified => {
                Ok::<_, super::error::MediaError>(None)
            }
            super::podcasts::FeedFetchOutcome::Updated(feed) => {
                let mut feed = *feed;
                if let Some(ref cov) = feed.cover_url {
                    feed.cover_file =
                        super::podcasts::fetch_and_cache_cover(cov, &covers_dir).await;
                }
                Ok(Some(feed))
            }
        }
    })
    .await??;
    let Some(feed) = outcome else {
        return Ok(false);
    };
    let mut updated = false;
    crate::store::podcasts()
        .update(|s| {
            let mut next = s.clone();
            if crate::store::settings().get().podcasts_enabled
                && super::podcasts::subscription_generation(&feed_url) == sub_gen
                && next.refresh_feed_if_present(feed)
            {
                updated = true;
            }
            next
        })
        .map_err(|e| ApiError::Media(super::error::MediaError::Io(e.to_string())))?;
    super::podcasts::reconcile_episodes(
        &crate::store::podcasts().get().feeds,
        &pinned_podcast_ids(),
    );
    Ok(updated)
}

/// Sequentially refresh all subscribed podcast feeds (one at a time, low priority).
pub async fn podcast_refresh_all() -> usize {
    let urls: Vec<String> = crate::store::podcasts()
        .get()
        .feeds
        .iter()
        .map(|f| f.url.clone())
        .collect();
    let mut updated = 0usize;
    for url in urls {
        if podcast_refresh_feed(url).await.unwrap_or(false) {
            updated += 1;
        }
    }
    updated
}

/// Register stored podcast episodes in memory so `Media::resolve` can stream them.
pub fn podcast_register_episodes() {
    super::podcasts::remember_episodes(&crate::store::podcasts().get().feeds);
}

/// URL for a cached podcast cover file served via the local proxy.
pub fn podcast_cover_proxy_url(file_name: &str) -> String {
    let Ok(b) = backend_ref() else {
        return String::new();
    };
    format!("{}/cover-{file_name}", b.media.base_url())
}

pub fn podcast_is_no_range(track_id: &str) -> bool {
    super::podcasts::is_no_range_podcast(track_id)
}

pub fn podcast_clear_no_range(track_id: &str) {
    super::podcasts::clear_no_range_podcast(track_id);
}

#[cfg(test)]
mod browse_id_tests {
    use super::browse_list_id;

    #[test]
    fn bare_youtube_list_ids_get_the_browse_prefix_once() {
        assert_eq!(browse_list_id("PLabc"), "VLPLabc");
        assert_eq!(browse_list_id("VLPLabc"), "VLPLabc");
    }

    #[tokio::test]
    async fn disabled_providers_and_empty_jamendo_client_id_are_never_queried() {
        use super::super::error::MediaError;
        use super::super::provider::{
            BoxFuture, MusicProvider, ProviderCapabilities, ProviderId, ProviderRegistry,
            ProviderStream,
        };
        use crate::backend::error::ApiResult;
        use crate::model::Track;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        struct CountingProvider {
            id: ProviderId,
            calls: Arc<AtomicUsize>,
        }
        impl MusicProvider for CountingProvider {
            fn id(&self) -> ProviderId {
                self.id
            }
            fn name(&self) -> &'static str {
                self.id.display_name()
            }
            fn capabilities(&self) -> ProviderCapabilities {
                ProviderCapabilities {
                    search: true,
                    ..Default::default()
                }
            }
            fn search<'a>(&'a self, _term: &'a str) -> BoxFuture<'a, ApiResult<Vec<Track>>> {
                Box::pin(async move {
                    self.calls.fetch_add(1, Ordering::SeqCst);
                    Ok(Vec::new())
                })
            }
            fn resolve_stream<'a>(
                &'a self,
                _id: &'a str,
                _quality: &'a str,
            ) -> BoxFuture<'a, Result<ProviderStream, MediaError>> {
                Box::pin(async { Err(MediaError::Unavailable) })
            }
        }

        let audius_calls = Arc::new(AtomicUsize::new(0));
        let jamendo_calls = Arc::new(AtomicUsize::new(0));
        let archive_calls = Arc::new(AtomicUsize::new(0));
        let registry = ProviderRegistry::new(vec![
            Arc::new(CountingProvider {
                id: ProviderId::Audius,
                calls: audius_calls.clone(),
            }),
            Arc::new(CountingProvider {
                id: ProviderId::Jamendo,
                calls: jamendo_calls.clone(),
            }),
            Arc::new(CountingProvider {
                id: ProviderId::InternetArchive,
                calls: archive_calls.clone(),
            }),
        ]);

        // All disabled, plus Jamendo enabled with empty client_id -> 0 calls.
        let settings = crate::store::Settings {
            provider_jamendo: true,
            jamendo_client_id: "   ".into(),
            ..Default::default()
        };
        let enabled = super::enabled_search_providers(&settings);
        assert!(enabled.is_empty());
        let _ = super::search_providers(&registry, &enabled, "test").await;
        assert_eq!(audius_calls.load(Ordering::SeqCst), 0);
        assert_eq!(jamendo_calls.load(Ordering::SeqCst), 0);
        assert_eq!(archive_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn migrate_disposable_caches_is_idempotent_and_preserves_downloads() {
        let base = std::env::temp_dir().join(format!("wt-mig-{}", uuid::Uuid::new_v4()));
        let persistent = base.join("files");
        let cache = base.join("cache_root");

        std::fs::create_dir_all(persistent.join("cache")).unwrap();
        std::fs::create_dir_all(persistent.join("covers")).unwrap();
        std::fs::create_dir_all(persistent.join("lyrics")).unwrap();
        std::fs::create_dir_all(persistent.join("downloads")).unwrap();
        std::fs::create_dir_all(cache.join("cache")).unwrap();

        std::fs::write(persistent.join("cache/a.audio"), b"old-a").unwrap();
        std::fs::write(persistent.join("cache/palette.json"), b"{}").unwrap();
        std::fs::write(persistent.join("covers/c1.jpg"), b"jpg").unwrap();
        std::fs::write(persistent.join("lyrics/l1.json"), b"lyr").unwrap();
        std::fs::write(persistent.join("downloads/dl1.audio"), b"keep-dl").unwrap();
        std::fs::write(persistent.join("settings.json"), b"keep-settings").unwrap();
        std::fs::write(persistent.join("android-uris.json"), b"keep-uris").unwrap();
        // Existing destination file must not be overwritten.
        std::fs::write(cache.join("cache/a.audio"), b"newer-a").unwrap();

        super::migrate_disposable_caches(&persistent, &cache);
        // Re-running must be a safe no-op.
        super::migrate_disposable_caches(&persistent, &cache);

        assert_eq!(
            std::fs::read(cache.join("cache/a.audio")).unwrap(),
            b"newer-a"
        );
        assert!(cache.join("cache/palette.json").is_file());
        assert!(cache.join("covers/c1.jpg").is_file());
        assert!(cache.join("lyrics/l1.json").is_file());
        // Persistent data & offline downloads stay untouched.
        assert_eq!(
            std::fs::read(persistent.join("downloads/dl1.audio")).unwrap(),
            b"keep-dl"
        );
        assert_eq!(
            std::fs::read(persistent.join("settings.json")).unwrap(),
            b"keep-settings"
        );
        assert_eq!(
            std::fs::read(persistent.join("android-uris.json")).unwrap(),
            b"keep-uris"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn separate_cache_and_persistent_roots_keep_covers_and_downloads_apart() {
        let base = std::env::temp_dir().join(format!("wt-sep-{}", uuid::Uuid::new_v4()));
        let persistent = base.join("files");
        let cache = base.join("cache_root");
        std::fs::create_dir_all(&persistent).unwrap();
        let health = super::super::health::ProviderHealth::new();
        let media = super::Media::open_with_dirs(persistent.clone(), cache.clone(), health)
            .await
            .unwrap();
        assert_eq!(media.covers_dir(), cache.join("covers"));
        assert!(cache.join("cache").is_dir());
        assert!(!persistent.join("cache").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
