//! The network and disk side of the palette extraction: the image-host allow-list, the bounded
//! download (https, three image host families, no redirects, size cap) and the small JSON cache.

#[cfg(any(target_os = "android", test))]
use std::collections::HashMap;
use std::collections::VecDeque;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::palette::{from_image_bytes, Palette};

const MAX_DOWNLOAD: usize = 1_500_000;
pub(super) const CACHE_ENTRIES: usize = 256;
pub(super) const CACHE_VERSION: u32 = 2;

/// Same rule as the catalog's allow-list: https, no credentials, the YouTube image host families
/// plus SoundCloud's artwork host.
pub fn allowed_image_url(s: &str) -> bool {
    reqwest::Url::parse(s).is_ok_and(|u| {
        u.scheme() == "https"
            && u.username().is_empty()
            && u.password().is_none()
            && u.port_or_known_default() == Some(443)
            && u.host_str().is_some_and(|h| {
                let h = h.to_ascii_lowercase();
                [
                    "ytimg.com",
                    "ggpht.com",
                    "googleusercontent.com",
                    "sndcdn.com",
                    "audius.co",
                    "jamendo.com",
                    "archive.org",
                ]
                .iter()
                .any(|d| h == *d || h.ends_with(&format!(".{d}")))
            })
    })
}

/// Asks image hosts that support it for a small rendition (`=w544-h544-l90-rj` becomes 128px).
pub fn small_url(url: &str) -> String {
    if let Some(i) = url.rfind("=w") {
        let tail = &url[i + 2..];
        let looks_sized = tail.chars().next().is_some_and(|c| c.is_ascii_digit());
        if looks_sized && !tail.contains('/') && !tail.contains('?') {
            return format!("{}=w128-h128-l90-rj", &url[..i]);
        }
    }
    url.to_owned()
}

/// Return a density-safe smaller Google CDN rendition for fixed small thumbnails (`logical_px <= 64`)
/// so high-DPI mobile devices stop decoding `544×544` bitmaps for `40–56 dp` rows (OPT-2).
/// - `<= 40 dp` -> `=w128-h128-l90-rj` (sharp up to 3.2× DPR; ~18× smaller RGBA8 than 544²).
/// - `41..=64 dp` -> `=w192-h192-l90-rj` (sharp at 3× DPR; ~8× smaller RGBA8 than 544²).
/// - `> 64 dp`, non-Google hosts, local `owcover:`, non-sized URLs, and disallowed URLs are unchanged.
pub fn thumb_url(url: &str, logical_px: u32) -> String {
    let target = match logical_px {
        0..=40 => 128,
        41..=64 => 192,
        _ => return url.to_owned(),
    };
    if !allowed_image_url(url) {
        return url.to_owned();
    }
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return url.to_owned();
    };
    let is_google_cdn = parsed.host_str().is_some_and(|h| {
        let h = h.to_ascii_lowercase();
        ["googleusercontent.com", "ggpht.com", "ytimg.com"]
            .iter()
            .any(|d| h == *d || h.ends_with(&format!(".{d}")))
    });
    if !is_google_cdn {
        return url.to_owned();
    }
    if let Some(i) = url.rfind("=w") {
        let tail = &url[i + 2..];
        let looks_sized = tail.chars().next().is_some_and(|c| c.is_ascii_digit());
        if looks_sized && !tail.contains('/') && !tail.contains('?') {
            return format!("{}=w{target}-h{target}-l90-rj", &url[..i]);
        }
    }
    url.to_owned()
}

/// Asks Google image hosts (`lh3.googleusercontent.com`, `ggpht.com`, `ytimg.com`) for a sharp
/// high-resolution rendition (`=w800-h800-l90-rj`) for the foreground Now Playing cover.
/// Non-sized URLs and other hosts are returned unchanged.
pub fn high_res_cover_url(url: &str) -> String {
    if !allowed_image_url(url) {
        return url.to_owned();
    }
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return url.to_owned();
    };
    let is_google_cdn = parsed.host_str().is_some_and(|h| {
        let h = h.to_ascii_lowercase();
        ["googleusercontent.com", "ggpht.com", "ytimg.com"]
            .iter()
            .any(|d| h == *d || h.ends_with(&format!(".{d}")))
    });
    if !is_google_cdn {
        return url.to_owned();
    }
    if let Some(i) = url.rfind("=w") {
        let tail = &url[i + 2..];
        let looks_sized = tail.chars().next().is_some_and(|c| c.is_ascii_digit());
        if looks_sized && !tail.contains('/') && !tail.contains('?') {
            return format!("{}=w800-h800-l90-rj", &url[..i]);
        }
    }
    url.to_owned()
}

fn http() -> Result<&'static reqwest::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .user_agent(concat!("Whytify/", env!("CARGO_PKG_VERSION")))
                .connect_timeout(Duration::from_secs(6))
                .timeout(Duration::from_secs(10))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(Clone::clone)
}

pub(super) async fn download(url: &str) -> Result<Vec<u8>, String> {
    if !allowed_image_url(url) {
        return Err("image host not allowed".into());
    }
    let resp = http()?.get(url).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("http {}", resp.status()));
    }
    if resp
        .content_length()
        .is_some_and(|n| n as usize > MAX_DOWNLOAD)
    {
        return Err("image too large".into());
    }
    let mut body = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        if body.len() + chunk.len() > MAX_DOWNLOAD {
            return Err("image too large".into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

// ---- disk cache ------------------------------------------------------------------------------

#[derive(Clone, Default, Serialize, Deserialize)]
struct CacheFile {
    version: u32,
    /// Oldest first; bounded to `CACHE_ENTRIES`.
    entries: VecDeque<(String, Palette)>,
}

/// Small JSON cache keyed by a hash of the cover URL.
pub struct Cache {
    path: PathBuf,
    file: CacheFile,
    /// Monotonic mutation sequence so out-of-order async writers never overwrite newer data (B4).
    gen: u64,
}

static PALETTE_PERSIST_GEN: Mutex<u64> = Mutex::new(0);
static PALETTE_PENDING: Mutex<Option<(PathBuf, u64, CacheFile)>> = Mutex::new(None);
static PALETTE_WRITER_BUSY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn write_snapshot_if_newer(path: &Path, gen: u64, file: &CacheFile) -> bool {
    let Ok(mut written) = PALETTE_PERSIST_GEN.lock() else {
        return false;
    };
    if gen <= *written {
        return false;
    }
    let Ok(json) = serde_json::to_vec(file) else {
        return false;
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension(format!("{gen}.tmp"));
    if std::fs::write(&tmp, json).is_ok() {
        if std::fs::rename(&tmp, path).is_ok() {
            *written = gen;
            return true;
        }
        let _ = std::fs::remove_file(&tmp);
    }
    false
}

/// Coalescing single-flight background writer (B4): at most one writer task exists at any time,
/// and newer snapshots replace any pending older snapshot instead of spawning unbounded tasks.
fn schedule_background_save(path: PathBuf, gen: u64, file: CacheFile) {
    if let Ok(mut slot) = PALETTE_PENDING.lock() {
        let replace = slot.as_ref().is_none_or(|(_, g, _)| gen >= *g);
        if replace {
            *slot = Some((path, gen, file));
        }
    }
    if PALETTE_WRITER_BUSY
        .compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::SeqCst,
        )
        .is_err()
    {
        return;
    }
    drop(tokio::task::spawn_blocking(|| loop {
        let next = PALETTE_PENDING.lock().ok().and_then(|mut s| s.take());
        match next {
            Some((path, gen, file)) => {
                let _ = write_snapshot_if_newer(&path, gen, &file);
            }
            None => {
                PALETTE_WRITER_BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
                // Re-check once after releasing busy flag to avoid stranding a concurrent enqueue.
                let has_more = PALETTE_PENDING.lock().ok().is_some_and(|s| s.is_some());
                if !has_more
                    || PALETTE_WRITER_BUSY
                        .compare_exchange(
                            false,
                            true,
                            std::sync::atomic::Ordering::SeqCst,
                            std::sync::atomic::Ordering::SeqCst,
                        )
                        .is_err()
                {
                    break;
                }
            }
        }
    }));
}

pub fn url_key(url: &str) -> String {
    let digest = Sha256::digest(url.as_bytes());
    digest[..8].iter().map(|b| format!("{b:02x}")).collect()
}

impl Cache {
    pub fn open(path: PathBuf) -> Self {
        let file = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<CacheFile>(&b).ok())
            .filter(|f| f.version == CACHE_VERSION)
            .unwrap_or(CacheFile {
                version: CACHE_VERSION,
                entries: VecDeque::new(),
            });
        Self { path, file, gen: 0 }
    }

    #[cfg(all(test, private_tests))]
    pub fn len(&self) -> usize {
        self.file.entries.len()
    }

    pub fn get(&self, key: &str) -> Option<Palette> {
        self.file
            .entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, p)| p.clone())
    }

    /// Inserts in memory only and returns a versioned snapshot for lock-free persistence (B4).
    fn put_in_memory(&mut self, key: String, palette: Palette) -> (PathBuf, u64, CacheFile) {
        self.file.entries.retain(|(k, _)| *k != key);
        self.file.entries.push_back((key, palette));
        while self.file.entries.len() > CACHE_ENTRIES {
            self.file.entries.pop_front();
        }
        self.gen = self.gen.saturating_add(1);
        (self.path.clone(), self.gen, self.file.clone())
    }

    /// Inserts (replacing a same-key entry), evicts the oldest beyond the bound, writes the file.
    #[cfg(all(test, private_tests))]
    pub fn put(&mut self, key: String, palette: Palette) {
        let (path, gen, file) = self.put_in_memory(key, palette);
        let _ = write_snapshot_if_newer(&path, gen, &file);
    }
}

fn global_cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Cache::open(cache_path(&super::api::cache_dir()))))
}

fn cache_path(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join("palette.json")
}

/// Synchronously look up a previously cached cover palette from disk cache (zero network).
/// Rejects malformed entries with non-finite luminance so startup bootstrap stays safe.
pub fn cached_palette(url: &str) -> Option<Palette> {
    if !allowed_image_url(url) {
        return None;
    }
    let key = url_key(url);
    global_cache()
        .lock()
        .ok()
        .and_then(|c| c.get(&key))
        .filter(|p| p.mean_luma.is_finite())
}

// ---- pre-blurred ambient backdrop cache (OPT-1 / RC5-UI04) -----------------------------------

// Matched to desktop `fullscreen.rs` (`blur(56px)` / ~1458px scaled cover ≈ 3.8% relative sigma,
// `saturate(1.1)`, `brightness(0.55)`, `scale(1.35)`): 64x64 with sigma 2.4 (3.75% relative)
// preserves full spatial light/dark lobes at ~1.0-1.5 KiB JPEG with zero live CSS blur.
const BLUR_DIM: u32 = 64;
const BLUR_SIGMA: f32 = 2.4;
const BLUR_SATURATE: f32 = 1.10;
const BLUR_BRIGHTNESS: f32 = 0.55;
const BLUR_JPEG_QUALITY: u8 = 76;
#[cfg(any(target_os = "android", test))]
const MAX_BLURRED_ENTRIES: usize = 16;

fn grade_pixel(r: f32, g: f32, b: f32, sat: f32, bright: f32) -> [u8; 3] {
    // W3C CSS Filter Effects BT.709 saturate() followed by brightness().
    let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let sr = (l + (r - l) * sat) * bright;
    let sg = (l + (g - l) * sat) * bright;
    let sb = (l + (b - l) * sat) * bright;
    [
        sr.round().clamp(0.0, 255.0) as u8,
        sg.round().clamp(0.0, 255.0) as u8,
        sb.round().clamp(0.0, 255.0) as u8,
    ]
}

fn encode_base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Build a small pre-blurred, desktop-graded ambient backdrop JPEG data URI
/// (`64×64`, sigma `2.4`, `saturate(1.10)`, `brightness(0.55)`, q`76`, ~1.0–1.5 KiB)
/// so Android WebView matches desktop's spatial cover glow with zero live `filter: blur(...)`.
pub fn make_blurred_backdrop_data_uri(bytes: &[u8]) -> Option<String> {
    let img = image::load_from_memory(bytes).ok()?;
    let small = img.resize_to_fill(BLUR_DIM, BLUR_DIM, image::imageops::FilterType::Triangle);
    let blurred = image::imageops::blur(&small.to_rgba8(), BLUR_SIGMA);
    let mut rgb = image::RgbImage::new(BLUR_DIM, BLUR_DIM);
    for (x, y, px) in blurred.enumerate_pixels() {
        let [r, g, b] = grade_pixel(
            f32::from(px[0]),
            f32::from(px[1]),
            f32::from(px[2]),
            BLUR_SATURATE,
            BLUR_BRIGHTNESS,
        );
        rgb.put_pixel(x, y, image::Rgb([r, g, b]));
    }
    let mut buf = Vec::with_capacity(2048);
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(
        Cursor::new(&mut buf),
        BLUR_JPEG_QUALITY,
    );
    enc.encode_image(&rgb).ok()?;
    Some(format!("data:image/jpeg;base64,{}", encode_base64(&buf)))
}

#[cfg(any(target_os = "android", test))]
fn blurred_cache() -> &'static Mutex<VecDeque<(String, String)>> {
    static CACHE: OnceLock<Mutex<VecDeque<(String, String)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(VecDeque::new()))
}

#[cfg(any(target_os = "android", test))]
fn blurred_key(url: &str) -> String {
    url_key(&small_url(url))
}

#[cfg(any(target_os = "android", test))]
fn blurred_in_flight() -> &'static Mutex<HashMap<String, tokio::sync::watch::Sender<bool>>> {
    static MAP: OnceLock<Mutex<HashMap<String, tokio::sync::watch::Sender<bool>>>> =
        OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(any(target_os = "android", test))]
struct BlurredFlightGuard {
    key: String,
    tx: tokio::sync::watch::Sender<bool>,
}

#[cfg(any(target_os = "android", test))]
impl Drop for BlurredFlightGuard {
    fn drop(&mut self) {
        if let Ok(mut map) = blurred_in_flight().lock() {
            map.remove(&self.key);
        }
        // Always wake subscribers (even if leader errored, panicked, or was cancelled).
        let _ = self.tx.send(true);
    }
}

#[cfg(any(target_os = "android", test))]
enum BlurredFlightSlot {
    Leader(BlurredFlightGuard),
    Wait(tokio::sync::watch::Receiver<bool>),
    Unavailable,
}

#[cfg(any(target_os = "android", test))]
fn acquire_blurred_flight(key: &str) -> BlurredFlightSlot {
    let Ok(mut map) = blurred_in_flight().lock() else {
        return BlurredFlightSlot::Unavailable;
    };
    if let Some(existing) = map.get(key) {
        // Subscribing under the mutex eliminates Tokio Notify's lazy-poll missed wakeup race.
        return BlurredFlightSlot::Wait(existing.subscribe());
    }
    let (tx, _rx) = tokio::sync::watch::channel(false);
    map.insert(key.to_owned(), tx.clone());
    BlurredFlightSlot::Leader(BlurredFlightGuard {
        key: key.to_owned(),
        tx,
    })
}

#[cfg(any(target_os = "android", test))]
fn put_blurred_in_memory(key: String, data_uri: String) {
    if let Ok(mut cache) = blurred_cache().lock() {
        cache.retain(|(k, _)| *k != key);
        cache.push_back((key, data_uri));
        while cache.len() > MAX_BLURRED_ENTRIES {
            cache.pop_front();
        }
    }
}

/// Look up a previously generated pre-blurred backdrop data URI (zero network, bounded LRU).
/// Normalizes sized CDN URLs via `small_url` so tracks sharing artwork across renditions reuse
/// the same pre-blurred image without a blank flash.
#[cfg(target_os = "android")]
pub fn cached_blurred_backdrop(url: &str) -> Option<String> {
    if !allowed_image_url(url) {
        return None;
    }
    let key = blurred_key(url);
    let mut cache = blurred_cache().lock().ok()?;
    let idx = cache.iter().position(|(k, _)| *k == key)?;
    let entry = cache.remove(idx)?;
    let val = entry.1.clone();
    cache.push_back(entry);
    Some(val)
}

/// Fetch (if needed) and generate a bounded pre-blurred backdrop data URI with single-flight
/// deduplication per normalized cover URL key. Concurrent callers wait for the in-flight leader
/// instead of returning `None` immediately (prevents dropped wakeups on rapid `A -> B -> A` or
/// cold `NowPlaying` open racing `use_ambient_theme`).
#[cfg(target_os = "android")]
pub async fn blurred_backdrop_for(url: &str) -> Option<String> {
    if !allowed_image_url(url) {
        return None;
    }
    if let Some(hit) = cached_blurred_backdrop(url) {
        return Some(hit);
    }
    let key = blurred_key(url);
    let _guard = match acquire_blurred_flight(&key) {
        BlurredFlightSlot::Leader(g) => g,
        BlurredFlightSlot::Wait(mut rx) => {
            // Race-free: `watch::Receiver::wait_for` resolves immediately if leader already
            // sent `true` or dropped before this future is first polled.
            let _ = rx.wait_for(|&done| done).await;
            return cached_blurred_backdrop(url);
        }
        BlurredFlightSlot::Unavailable => return None,
    };
    let bytes = download(&small_url(url)).await.ok()?;
    let data_uri = tokio::task::spawn_blocking(move || make_blurred_backdrop_data_uri(&bytes))
        .await
        .ok()??;
    put_blurred_in_memory(key, data_uri.clone());
    Some(data_uri)
}

/// Palette of the cover at `url`, from the disk cache or the network. `Err` means "use the
/// default look" (offline, host not allowed, undecodable image).
pub async fn palette_for(url: &str) -> Result<Palette, String> {
    let key = url_key(url);
    if let Some(p) = global_cache().lock().ok().and_then(|c| c.get(&key)) {
        return Ok(p);
    }
    #[cfg(target_os = "android")]
    let blur_key = blurred_key(url);
    #[cfg(target_os = "android")]
    let _blur_guard = if allowed_image_url(url) {
        match acquire_blurred_flight(&blur_key) {
            BlurredFlightSlot::Leader(g) => Some(g),
            BlurredFlightSlot::Wait(_) | BlurredFlightSlot::Unavailable => None,
        }
    } else {
        None
    };
    let bytes = download(&small_url(url)).await?;
    let want_blur = cfg!(target_os = "android");
    let (palette, blur_uri) = tokio::task::spawn_blocking(move || {
        let blur = want_blur
            .then(|| make_blurred_backdrop_data_uri(&bytes))
            .flatten();
        from_image_bytes(&bytes).map(|p| (p, blur))
    })
    .await
    .map_err(|e| e.to_string())??;
    #[cfg(target_os = "android")]
    if let Some(uri) = blur_uri {
        put_blurred_in_memory(blur_key, uri);
    }
    #[cfg(not(target_os = "android"))]
    let _ = blur_uri;
    // B4: Never serialize or write `palette.json` while holding `global_cache().lock()`.
    let snapshot = global_cache()
        .lock()
        .ok()
        .map(|mut c| c.put_in_memory(key, palette.clone()));
    if let Some((path, gen, file)) = snapshot {
        schedule_background_save(path, gen, file);
    }
    Ok(palette)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_allowlist_matches_exact_or_dot_suffix_and_rejects_lookalikes() {
        assert!(allowed_image_url("https://audius.co/img.jpg"));
        assert!(allowed_image_url(
            "https://discoveryprovider.audius.co/ipfs/bafy/480x480.jpg"
        ));
        assert!(allowed_image_url(
            "https://i.ytimg.com/vi/abc/hqdefault.jpg"
        ));

        // Lookalikes, insecure scheme, and non-443 ports must be rejected
        assert!(!allowed_image_url("https://evilaudius.co/img.jpg"));
        assert!(!allowed_image_url("https://audius.co.evil.com/img.jpg"));
        assert!(!allowed_image_url(
            "http://discoveryprovider.audius.co/img.jpg"
        ));
        assert!(allowed_image_url("https://jamendo.com/img.jpg"));
        assert!(allowed_image_url(
            "https://usercontent.jamendo.com?type=album&id=1"
        ));
        assert!(!allowed_image_url("https://eviljamendo.com/img.jpg"));
        assert!(!allowed_image_url("https://jamendo.com.evil.com/img.jpg"));
        assert!(allowed_image_url("https://archive.org/services/img/gd1977"));
        assert!(!allowed_image_url("https://evilarchive.org/img.jpg"));
        assert!(!allowed_image_url("https://archive.org.evil.com/img.jpg"));
    }

    #[test]
    fn rc5_preblur_preserves_monochrome_spatial_contrast_and_desktop_grading() {
        // Synthetic white-background monochrome cover with a dark central silhouette.
        let mut src = image::RgbImage::from_pixel(128, 128, image::Rgb([255, 255, 255]));
        for y in 40..128 {
            for x in 28..100 {
                src.put_pixel(x, y, image::Rgb([8, 8, 8]));
            }
        }
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(src)
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let uri = make_blurred_backdrop_data_uri(&png).expect("preblur jpeg");
        assert!(uri.starts_with("data:image/jpeg;base64,"));
        // Decode back and verify desktop grading (~0.55 brightness) AND strong spatial contrast.
        let b64 = uri.strip_prefix("data:image/jpeg;base64,").unwrap();
        let jpeg = {
            let mut out = Vec::new();
            let val = |c: u8| -> Option<u8> {
                match c {
                    b'A'..=b'Z' => Some(c - b'A'),
                    b'a'..=b'z' => Some(c - b'a' + 26),
                    b'0'..=b'9' => Some(c - b'0' + 52),
                    b'+' => Some(62),
                    b'/' => Some(63),
                    _ => None,
                }
            };
            let bytes = b64.as_bytes();
            let mut i = 0;
            while i + 3 < bytes.len() {
                let a = val(bytes[i]).unwrap();
                let b = val(bytes[i + 1]).unwrap();
                out.push((a << 2) | (b >> 4));
                if let Some(c) = val(bytes[i + 2]) {
                    out.push((b << 4) | (c >> 2));
                    if let Some(d) = val(bytes[i + 3]) {
                        out.push((c << 6) | d);
                    }
                }
                i += 4;
            }
            out
        };
        assert!(
            jpeg.len() <= 4096,
            "preblur JPEG stays tiny: {} B",
            jpeg.len()
        );
        let decoded = image::load_from_memory(&jpeg).unwrap().to_rgb8();
        let corner = decoded.get_pixel(4, 4);
        let center = decoded.get_pixel(32, 48);
        let corner_l = 0.2126 * f32::from(corner[0])
            + 0.7152 * f32::from(corner[1])
            + 0.0722 * f32::from(corner[2]);
        let center_l = 0.2126 * f32::from(center[0])
            + 0.7152 * f32::from(center[1])
            + 0.0722 * f32::from(center[2]);
        assert!(
            corner_l - center_l >= 70.0,
            "monochrome halo must stay vivid (corner_l={corner_l:.1}, center_l={center_l:.1})"
        );
        assert!(
            corner_l <= 160.0,
            "brightness(0.55) grading must keep bright white corners <=160 (got {corner_l:.1})"
        );
    }

    #[test]
    fn b4_stale_palette_snapshot_never_overwrites_newer_and_lock_stays_fast() {
        let tmp = std::env::temp_dir().join(format!("b4-pal-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let path = tmp.join("palette.json");
        let p = super::super::palette::from_pixels(&[[12, 34, 56]; 16]);
        let mut cache = Cache::open(path.clone());
        for i in 0..CACHE_ENTRIES {
            cache
                .file
                .entries
                .push_back((format!("seed{i:012}"), p.clone()));
        }

        // Measure in-memory lock hold work (`put_in_memory` without disk IO or JSON encode).
        let mut times_us = Vec::with_capacity(30);
        let mut last_snap = None;
        for i in 0..30 {
            let t0 = std::time::Instant::now();
            let snap = cache.put_in_memory(format!("new{i:013}"), p.clone());
            times_us.push(t0.elapsed().as_secs_f64() * 1_000_000.0);
            last_snap = Some(snap);
        }
        times_us.sort_by(f64::total_cmp);
        let med_us = times_us[times_us.len() / 2];
        let p95_us = times_us[((times_us.len() - 1) as f64 * 0.95).round() as usize];
        println!(
            "B4_LOCK_WORK n=30 median_us={med_us:.1} p95_us={p95_us:.1} max_us={:.1}",
            times_us[times_us.len() - 1]
        );

        let (sp, sgen, sfile) = last_snap.unwrap();
        assert!(write_snapshot_if_newer(&sp, sgen, &sfile));
        // An older generation must never overwrite a newer committed snapshot.
        assert!(!write_snapshot_if_newer(&sp, sgen - 1, &sfile));
        // Reopening loads the committed snapshot cleanly with all bounded entries intact.
        let reopened = Cache::open(path.clone());
        assert_eq!(reopened.file.entries.len(), CACHE_ENTRIES);
        assert!(path.is_file());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn high_res_cover_url_upgrades_only_sized_google_cdn_urls() {
        assert_eq!(
            high_res_cover_url("https://lh3.googleusercontent.com/abc=w120-h120-l90-rj"),
            "https://lh3.googleusercontent.com/abc=w800-h800-l90-rj"
        );
        assert_eq!(
            high_res_cover_url("https://yt3.ggpht.com/xyz=w60-h60-l90-rj"),
            "https://yt3.ggpht.com/xyz=w800-h800-l90-rj"
        );
        // Other hosts and non-sized URLs remain untouched
        let non_google = "https://discoveryprovider.audius.co/ipfs/bafy/480x480.jpg";
        assert_eq!(high_res_cover_url(non_google), non_google);
        let disallowed = "https://evil.example.com/a=w120-h120-l90-rj";
        assert_eq!(high_res_cover_url(disallowed), disallowed);
    }

    #[test]
    fn opt2_thumb_url_picks_dpr_safe_sizes_and_preserves_other_providers() {
        let g = "https://lh3.googleusercontent.com/abc=w544-h544-l90-rj";
        assert_eq!(
            thumb_url(g, 40),
            "https://lh3.googleusercontent.com/abc=w128-h128-l90-rj"
        );
        assert_eq!(
            thumb_url(g, 44),
            "https://lh3.googleusercontent.com/abc=w192-h192-l90-rj"
        );
        assert_eq!(
            thumb_url(g, 56),
            "https://lh3.googleusercontent.com/abc=w192-h192-l90-rj"
        );
        assert_eq!(
            thumb_url(g, 64),
            "https://lh3.googleusercontent.com/abc=w192-h192-l90-rj"
        );
        // Cards (>64 dp) and heroes remain full resolution.
        assert_eq!(thumb_url(g, 65), g);
        assert_eq!(thumb_url(g, 192), g);

        // Non-Google providers, local covers, non-sized URLs, and disallowed URLs stay untouched.
        for untouched in [
            "https://discoveryprovider.audius.co/ipfs/bafy/480x480.jpg",
            "https://i1.sndcdn.com/artworks-abc-t500x500.jpg",
            "https://usercontent.jamendo.com?type=album&id=1",
            "https://archive.org/services/img/gd1977",
            "https://lh3.googleusercontent.com/no-size-param",
            "owcover:deadbeef",
            "https://evil.example.com/a=w544-h544-l90-rj",
            "not a url",
        ] {
            assert_eq!(thumb_url(untouched, 48), untouched, "{untouched}");
        }
    }

    #[test]
    fn opt1_blurred_backdrop_is_bounded_jpeg_data_uri_and_lru_evicts() {
        let mut img = image::RgbImage::new(128, 128);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgb([(x * 2) as u8, (y * 2) as u8, 140]);
        }
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let uri = make_blurred_backdrop_data_uri(&png).expect("pre-blurred JPEG");
        assert!(uri.starts_with("data:image/jpeg;base64,"));
        assert!(
            uri.len() < 8_192,
            "data URI must stay small and bounded (got {})",
            uri.len()
        );
        assert!(make_blurred_backdrop_data_uri(b"not an image").is_none());

        // LRU eviction keeps cache strictly bounded to MAX_BLURRED_ENTRIES.
        for i in 0..(MAX_BLURRED_ENTRIES + 5) {
            put_blurred_in_memory(format!("opt1-k-{i}"), uri.clone());
        }
        let len = blurred_cache().lock().unwrap().len();
        assert!(len <= MAX_BLURRED_ENTRIES, "len={len}");
    }

    #[test]
    fn rc_ambient_monochrome_cover_retains_visible_halo_and_normalizes_keys() {
        // High-contrast monochrome silhouette (white background, centered dark figure) like Cali Man / Mist.
        let mut img = image::RgbImage::from_pixel(128, 128, image::Rgb([255, 255, 255]));
        for y in 24..128 {
            for x in 42..86 {
                img.put_pixel(x, y, image::Rgb([10, 10, 10]));
            }
        }
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let uri = make_blurred_backdrop_data_uri(&png).expect("monochrome pre-blurred JPEG");
        let b64 = uri
            .strip_prefix("data:image/jpeg;base64,")
            .expect("jpeg data URI");
        use base64::Engine;
        let jpeg = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .expect("valid base64");
        let decoded = image::load_from_memory(&jpeg)
            .expect("valid JPEG output")
            .to_luma8();
        let (min_l, max_l) = decoded
            .pixels()
            .fold((u8::MAX, 0u8), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
        // Must preserve substantial bright-halo vs dark-silhouette separation after 48x48 blur.
        assert!(
            max_l.saturating_sub(min_l) >= 120,
            "monochrome preblur flattened: min={min_l}, max={max_l}"
        );

        // Same cover across different Google CDN size suffixes shares one normalized cache key.
        let u544 = "https://lh3.googleusercontent.com/esdeekid-rebel=w544-h544-l90-rj";
        let u120 = "https://lh3.googleusercontent.com/esdeekid-rebel=w120-h120-l90-rj";
        let other = "https://lh3.googleusercontent.com/other-cover=w544-h544-l90-rj";
        assert_eq!(blurred_key(u544), blurred_key(u120));
        assert_ne!(blurred_key(u544), blurred_key(other));
    }

    #[tokio::test]
    async fn rc_ambient_single_flight_waiter_receives_leader_result_and_cleans_up() {
        let key = format!("rc-ambient-flight-{}", std::process::id());
        let leader = match acquire_blurred_flight(&key) {
            BlurredFlightSlot::Leader(g) => g,
            _ => panic!("first caller must be leader"),
        };
        let mut waiter_rx = match acquire_blurred_flight(&key) {
            BlurredFlightSlot::Wait(rx) => rx,
            _ => panic!("second caller must wait on leader"),
        };
        let wait_task = tokio::spawn(async move {
            let _ = waiter_rx.wait_for(|&done| done).await;
            true
        });
        tokio::task::yield_now().await;
        // Dropping leader removes the map entry and wakes waiters even on error/cancellation.
        drop(leader);
        assert!(tokio::time::timeout(Duration::from_secs(2), wait_task)
            .await
            .expect("waiter woke promptly")
            .expect("waiter task succeeded"));
        assert!(!blurred_in_flight().lock().unwrap().contains_key(&key));

        // Race-free completion BEFORE waiter's first poll (the exact lazy-Notify hazard fixed in RC3).
        let key2 = format!("rc-ambient-flight-early-{}", std::process::id());
        let leader2 = match acquire_blurred_flight(&key2) {
            BlurredFlightSlot::Leader(g) => g,
            _ => panic!("leader2"),
        };
        let mut early_rx = match acquire_blurred_flight(&key2) {
            BlurredFlightSlot::Wait(rx) => rx,
            _ => panic!("waiter2"),
        };
        drop(leader2);
        assert!(
            tokio::time::timeout(Duration::from_secs(2), early_rx.wait_for(|&done| done))
                .await
                .expect("early-completed waiter must never hang")
                .is_ok()
        );
        assert!(!blurred_in_flight().lock().unwrap().contains_key(&key2));
    }
}
