//! Ambient theme engine: the window takes the colors of the current track's cover.
//!
//! `use_ambient_theme()` (called once in `App`) watches the current track's cover URL (read-only
//! view of the player queue) and the low-power flag. For every new cover it asks
//! `backend::palette` for a [`Palette`] (disk-cached) and runs `window.__owTheme.apply(..)`;
//! with nothing playing, or when the palette cannot be built (offline, bad image), it runs
//! `.clear()` and the default accent-preset look returns. `Backdrop` is the DOM the script drives.

pub mod script;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use dioxus::prelude::*;

use crate::backend::palette::{allowed_image_url, cached_palette, palette_for, small_url, Palette};
#[cfg(target_os = "android")]
use crate::backend::palette::{blurred_backdrop_for, cached_blurred_backdrop};
use crate::player::controller as ctl;
use crate::ui::LOW_POWER;

pub use script::THEME_JS;

static GENERATION: AtomicU64 = AtomicU64::new(0);
/// Tracks whether any restored or played track has appeared in this session so startup's
/// empty queue never wipes the `<head>` Cover accent bootstrap before `RestoreSession` arrives.
static AMBIENT_SAW_TRACK: AtomicBool = AtomicBool::new(false);

/// R7.5-UI03: Reactive pre-blurred ambient backdrop state shared between `use_ambient_theme()`
/// and mobile `NowPlaying`, fenced by `(generation, url)` so cold-start completions appear
/// immediately and stale rapid-skip completions never leak the wrong track's glow.
#[cfg(any(target_os = "android", test))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreblurredCover {
    pub generation: u64,
    pub url: String,
    pub data_uri: String,
}

#[cfg(target_os = "android")]
pub static CURRENT_PREBLUR: GlobalSignal<Option<PreblurredCover>> = Signal::global(|| None);

#[cfg(any(target_os = "android", test))]
fn accept_preblur_update(
    current_gen: u64,
    active_url: Option<&str>,
    incoming_gen: u64,
    incoming_url: &str,
    data_uri: &str,
) -> Option<PreblurredCover> {
    if incoming_gen != current_gen
        || active_url != Some(incoming_url)
        || !data_uri.starts_with("data:image/jpeg;base64,")
    {
        return None;
    }
    Some(PreblurredCover {
        generation: incoming_gen,
        url: incoming_url.to_owned(),
        data_uri: data_uri.to_owned(),
    })
}

#[cfg(any(target_os = "android", test))]
fn resolve_preblur_uri(
    active_url: Option<&str>,
    signal_val: Option<&PreblurredCover>,
    lru_hit: Option<String>,
) -> Option<String> {
    let url = active_url?;
    if let Some(entry) = signal_val {
        if entry.url == url && entry.data_uri.starts_with("data:image/jpeg;base64,") {
            return Some(entry.data_uri.clone());
        }
    }
    lru_hit.filter(|u| u.starts_with("data:image/jpeg;base64,"))
}

#[cfg(target_os = "android")]
fn publish_preblur(generation: u64, url: &str, data_uri: &str) {
    let active_url = ctl::QUEUE
        .peek()
        .current()
        .and_then(|e| e.track.cover.as_ref().map(|c| c.url.to_string()));
    let current_gen = GENERATION.load(Ordering::SeqCst);
    if let Some(entry) = accept_preblur_update(
        current_gen,
        active_url.as_deref(),
        generation,
        url,
        data_uri,
    ) {
        if CURRENT_PREBLUR.peek().as_ref() != Some(&entry) {
            *CURRENT_PREBLUR.write() = Some(entry);
        }
    }
}

#[cfg(target_os = "android")]
fn clear_preblur_if_mismatch(expected_url: Option<&str>) {
    let should_clear = match (CURRENT_PREBLUR.peek().as_ref(), expected_url) {
        (Some(_), None) => true,
        (Some(entry), Some(url)) => entry.url != url,
        (None, _) => false,
    };
    if should_clear {
        *CURRENT_PREBLUR.write() = None;
    }
}

/// Reactively resolve the validated static pre-blurred backdrop JPEG for `url` on Android.
/// Subscribes to `CURRENT_PREBLUR` so cold-start completions repaint `NowPlaying`.
/// Note: Intentionally independent of `LOW_POWER` because `Settings::default().low_power` is
/// `true` on Android and the pre-blurred 48x48 JPEG (`~1-2 KiB`, `filter: none`) uses zero live
/// blur, zero `backdrop-filter`, zero `will-change`, and zero animation.
#[cfg(target_os = "android")]
pub fn current_preblur_for(url: &str) -> Option<String> {
    let entry = CURRENT_PREBLUR.read();
    let lru = cached_blurred_backdrop(url);
    resolve_preblur_uri(Some(url), entry.as_ref(), lru)
}

/// Schedule bounded off-UI pre-blur generation if `NowPlaying` opens on an uncached cover
/// (e.g., cold start or LRU eviction). Shares `GENERATION` and `blurred_in_flight()` dedup with
/// `use_ambient_theme()`.
#[cfg(target_os = "android")]
pub fn request_preblur_if_missing(url: &str) {
    if !allowed_image_url(url) {
        return;
    }
    let generation = GENERATION.load(Ordering::SeqCst);
    if let Some(hit) = cached_blurred_backdrop(url) {
        publish_preblur(generation, url, &hit);
        return;
    }
    let owned_url = url.to_owned();
    spawn(async move {
        if let Some(burl) = blurred_backdrop_for(&owned_url).await {
            publish_preblur(generation, &owned_url, &burl);
        }
    });
}

/// Decide whether an empty cover URL should clear the active ambient palette.
/// At cold startup before `PlaybackCommand::RestoreSession` populates `QUEUE`, keep the
/// `<head>` Cover bootstrap intact when `resume_queue` is enabled and `last_queue` exists.
pub fn should_clear_palette(has_cover: bool, saw_track: bool, expects_restore: bool) -> bool {
    if has_cover {
        return false;
    }
    saw_track || !expects_restore
}

fn expects_session_restore() -> bool {
    if !crate::store::settings().get().resume_queue {
        return false;
    }
    crate::store::library()
        .get()
        .last_queue
        .as_ref()
        .is_some_and(|q| !q.tracks.is_empty() && q.current.is_some())
}

fn rgb(c: [u8; 3]) -> String {
    format!("rgb({},{},{})", c[0], c[1], c[2])
}

/// Dark scrim opacity. Deliberately light: the cover color has to glow through. Text contrast is
/// carried locally (panel fill, gradient scrims under text), not by darkening the whole window.
pub fn scrim_dark(mean_luma: f32) -> f32 {
    0.08 + 0.14 * ((mean_luma - 0.08) / 0.5).clamp(0.0, 1.0)
}

/// Gray / white covers have no hue to show, so they get a little more darkening instead.
fn neutral_extra(p: &Palette) -> f32 {
    if p.neutral {
        0.14
    } else {
        0.0
    }
}

/// Frost (light) scrim opacity: dark covers need more white to stay pastel.
pub fn scrim_light(mean_luma: f32) -> f32 {
    0.46 - 0.1 * (mean_luma / 0.5).clamp(0.0, 1.0)
}

/// The data `window.__owTheme.apply` takes; `url` must already be vetted (or empty for a flat tint).
pub fn payload(p: &Palette, url: &str) -> serde_json::Value {
    serde_json::json!({
        "url": url,
        "a": rgb(p.accent),
        "b": rgb(p.accent_2),
        "on": rgb(p.on_accent),
        "atd": rgb(p.accent_text),
        "atl": rgb(p.accent_text_light),
        "sad": format!("{:.3}", scrim_dark(p.mean_luma) + neutral_extra(p)).parse::<f64>().unwrap_or(0.3),
        "sal": format!("{:.3}", scrim_light(p.mean_luma)).parse::<f64>().unwrap_or(0.7),
    })
}

fn safe_payload(p: &Palette, url: &str) -> serde_json::Value {
    let url = if allowed_image_url(url) {
        small_url(url)
    } else {
        String::new()
    };
    payload(p, &url)
}

#[cfg(any(target_os = "android", test))]
fn safe_mobile_payload(p: &Palette, preblurred: Option<&str>) -> serde_json::Value {
    let mut v = payload(p, "");
    v["preblur_only"] = serde_json::Value::Bool(true);
    if let Some(uri) = preblurred.filter(|u| u.starts_with("data:image/jpeg;base64,")) {
        v["burl"] = serde_json::Value::String(uri.to_owned());
    }
    v
}

#[cfg(not(target_os = "android"))]
pub(crate) fn apply(p: &Palette, url: &str) {
    crate::ui::dom::apply(crate::ui::dom::Update::Palette {
        palette: safe_payload(p, url),
    });
}

#[cfg(target_os = "android")]
pub(crate) fn apply(p: &Palette, url: &str) {
    let burl = cached_blurred_backdrop(url);
    crate::ui::dom::apply(crate::ui::dom::Update::Palette {
        palette: safe_mobile_payload(p, burl.as_deref()),
    });
}

#[cfg(target_os = "android")]
fn apply_with_burl(p: &Palette, burl: &str) {
    crate::ui::dom::apply(crate::ui::dom::Update::Palette {
        palette: safe_mobile_payload(p, Some(burl)),
    });
}

pub(crate) fn clear() {
    crate::ui::dom::apply(crate::ui::dom::Update::ClearPalette);
}

/// Call once near the root.
pub fn use_ambient_theme() {
    let cover = use_memo(|| {
        ctl::QUEUE
            .read()
            .current()
            .and_then(|e| e.track.cover.as_ref().map(|c| c.url.to_string()))
    });
    use_effect(move || {
        // `LOW_POWER` is read so toggling it re-applies (flat tint vs blurred layers on app shell).
        let _low_power = LOW_POWER();
        let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        let Some(url) = cover() else {
            let saw_track = AMBIENT_SAW_TRACK.load(Ordering::SeqCst);
            if should_clear_palette(false, saw_track, expects_session_restore()) {
                #[cfg(target_os = "android")]
                clear_preblur_if_mismatch(None);
                clear();
            }
            return;
        };
        AMBIENT_SAW_TRACK.store(true, Ordering::SeqCst);
        #[cfg(target_os = "android")]
        clear_preblur_if_mismatch(Some(&url));
        if let Some(p) = cached_palette(&url) {
            apply(&p, &url);
            #[cfg(target_os = "android")]
            if let Some(burl) = cached_blurred_backdrop(&url) {
                publish_preblur(generation, &url, &burl);
            } else {
                spawn(async move {
                    if let Some(burl) = blurred_backdrop_for(&url).await {
                        if GENERATION.load(Ordering::SeqCst) == generation {
                            publish_preblur(generation, &url, &burl);
                            // Keep app-wide `.ow-bd-layer` flat under `data-low-power`, while
                            // NowPlaying receives the static pre-blurred JPEG via `CURRENT_PREBLUR`.
                            if !*LOW_POWER.peek() {
                                apply_with_burl(&p, &burl);
                            }
                        }
                    }
                });
            }
            return;
        }
        spawn(async move {
            let palette = palette_for(&url).await;
            if GENERATION.load(Ordering::SeqCst) == generation {
                match palette {
                    Ok(p) => {
                        #[cfg(target_os = "android")]
                        if let Some(burl) = cached_blurred_backdrop(&url) {
                            publish_preblur(generation, &url, &burl);
                        }
                        apply(&p, &url);
                    }
                    Err(_) => {
                        #[cfg(target_os = "android")]
                        clear_preblur_if_mismatch(None);
                        clear();
                    }
                }
            }
        });
    });
}

/// Fixed layers behind the whole app (see `tools/tailwind.css`, `.ow-backdrop`).
#[component]
pub fn Backdrop() -> Element {
    rsx! {
        div { class: "ow-backdrop", "aria-hidden": "true",
            div { id: "ow-bd-a", class: "ow-bd-layer" }
            div { id: "ow-bd-b", class: "ow-bd-layer" }
            div { class: "ow-bd-scrim" }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::palette::from_pixels;

    #[test]
    fn script_carries_colors_and_a_safe_url() {
        let p = from_pixels(&vec![[255, 200, 0]; 100]);
        let s = safe_payload(&p, "https://lh3.googleusercontent.com/x=w544-h544-l90-rj");
        assert!(s["url"].as_str().unwrap().contains("w128-h128"));
        assert!(s["a"].as_str().unwrap().starts_with("rgb("));
    }

    #[test]
    fn disallowed_urls_never_reach_the_page() {
        let p = from_pixels(&[[10, 10, 10]; 10]);
        let s = safe_payload(&p, "https://evil.example/a.jpg\");alert(1);//");
        assert_eq!(s["url"], "");
        assert!(!s.to_string().contains("evil"));
    }

    #[test]
    fn scrim_grows_with_brightness_and_stays_in_range() {
        assert!(scrim_dark(0.9) > scrim_dark(0.1));
        assert!((0.05..=0.3).contains(&scrim_dark(0.0)) && (0.05..=0.3).contains(&scrim_dark(1.0)));
        assert!(scrim_light(0.0) > scrim_light(1.0));
    }

    #[test]
    fn startup_empty_queue_does_not_clear_boot_cover_palette_before_restore() {
        assert!(!should_clear_palette(false, false, true));
        assert!(should_clear_palette(false, false, false));
        assert!(should_clear_palette(false, true, true));
        assert!(!should_clear_palette(true, true, true));
        assert!(!should_clear_palette(true, false, true));
    }

    #[test]
    fn opt1_mobile_payload_uses_only_validated_preblurred_jpeg_never_raw_url() {
        let p = from_pixels(&[[40, 120, 200]; 16]);
        let ok = safe_mobile_payload(&p, Some("data:image/jpeg;base64,/9j/4AAQ"));
        assert_eq!(ok["preblur_only"], true);
        assert_eq!(ok["url"], "");
        assert_eq!(ok["burl"], "data:image/jpeg;base64,/9j/4AAQ");

        let bad = safe_mobile_payload(&p, Some("https://evil.example/a.jpg"));
        assert_eq!(bad["preblur_only"], true);
        assert_eq!(bad["url"], "");
        assert!(bad.get("burl").is_none());
    }

    #[test]
    fn ui03_cold_warm_rapid_stale_invalid_and_reopen_preblur_contracts() {
        let a_url = "https://lh3.googleusercontent.com/track-a=w544-h544-l90-rj";
        let a_small_variant = "https://lh3.googleusercontent.com/track-a=w120-h120-l90-rj";
        let b_url = "https://lh3.googleusercontent.com/track-b=w544-h544-l90-rj";
        let a_uri = "data:image/jpeg;base64,/9j/AAAA";
        let b_uri = "data:image/jpeg;base64,/9j/BBBB";

        // 1. Cold cache + restored paused track (including Android default low_power=true):
        //    empty queue stays protected before restore, and preblur is None until populated.
        assert!(!should_clear_palette(false, false, true));
        assert_eq!(resolve_preblur_uri(Some(a_url), None, None), None);

        // 2. Async completion for cold restored track publishes and resolves immediately
        //    (independent of LOW_POWER so Android's default never hides NowPlaying's glow).
        let published_a = accept_preblur_update(1, Some(a_url), 1, a_url, a_uri)
            .expect("matching cold completion accepted");
        assert_eq!(published_a.generation, 1);
        assert_eq!(
            resolve_preblur_uri(Some(a_url), Some(&published_a), None),
            Some(a_uri.to_owned())
        );

        // 3. Warm cache hit resolves immediately even if reactive signal is empty.
        assert_eq!(
            resolve_preblur_uri(Some(a_url), None, Some(a_uri.to_owned())),
            Some(a_uri.to_owned())
        );

        // 4. Same-artwork transition (e.g. Cali Man -> Mist with different size suffix):
        //    normalized LRU hit provides immediate preblur without a flat-dark flash.
        assert_eq!(
            resolve_preblur_uri(
                Some(a_small_variant),
                Some(&published_a),
                Some(a_uri.to_owned())
            ),
            Some(a_uri.to_owned())
        );

        // 5. Different-artwork transition & rapid A -> B -> A: stale A rejected on B,
        //    active B accepted, and returning to A re-publishes cleanly for gen 3.
        assert!(accept_preblur_update(2, Some(b_url), 1, a_url, a_uri).is_none());
        assert_eq!(
            resolve_preblur_uri(Some(b_url), Some(&published_a), None),
            None
        );
        let published_b = accept_preblur_update(2, Some(b_url), 2, b_url, b_uri)
            .expect("active track B completion accepted");
        assert_eq!(published_b.generation, 2);
        assert_eq!(
            resolve_preblur_uri(Some(b_url), Some(&published_b), None),
            Some(b_uri.to_owned())
        );
        let republished_a = accept_preblur_update(3, Some(a_url), 3, a_url, a_uri)
            .expect("A->B->A completion for current generation accepted");
        assert_eq!(
            resolve_preblur_uri(Some(a_url), Some(&republished_a), Some(a_uri.to_owned())),
            Some(a_uri.to_owned())
        );

        // 6. Missing/invalid artwork and non-JPEG data URIs stay safe (None -> fallback gradient).
        assert_eq!(resolve_preblur_uri(None, Some(&published_b), None), None);
        assert!(
            accept_preblur_update(2, Some(b_url), 2, b_url, "https://evil.example/x").is_none()
        );
        assert!(accept_preblur_update(
            2,
            Some(b_url),
            2,
            b_url,
            "data:image/svg+xml;base64,PHN2Zz4="
        )
        .is_none());

        // 7. Close & reopen NowPlaying on B returns B's cached glow immediately without stale A.
        assert_eq!(
            resolve_preblur_uri(Some(b_url), Some(&published_b), Some(b_uri.to_owned())),
            Some(b_uri.to_owned())
        );
    }
}

/// Debug helper for the visual check (`cargo test dump_test_covers -- --ignored`): writes four
/// synthetic covers (yellow, black, white, red, blue, multicolor) as PNGs plus the `apply` payload of each
/// (built from the PNG itself as a data URI) into `$WHYTIFY_COVER_DUMP`.
#[cfg(test)]
mod dump {
    use super::*;
    use crate::backend::palette::from_image_bytes;
    use std::io::Cursor;

    fn png(f: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
        let mut img = image::RgbImage::new(320, 320);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = image::Rgb(f(x, y));
        }
        let mut out = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    fn b64(bytes: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for c in bytes.chunks(3) {
            let n = (u32::from(c[0]) << 16)
                | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
                | u32::from(*c.get(2).unwrap_or(&0));
            for i in 0..4 {
                if i <= c.len() {
                    s.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
                } else {
                    s.push('=');
                }
            }
        }
        s
    }

    #[test]
    #[ignore]
    fn dump_test_covers() {
        let Some(dir) = std::env::var_os("WHYTIFY_COVER_DUMP") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let covers: Vec<(&str, Vec<u8>)> = vec![
            (
                "yellow",
                png(|x, y| {
                    // Flat saffron with a dark figure-like blob, like a poster cover.
                    let (dx, dy) = (x as f32 - 150.0, y as f32 - 190.0);
                    if dx * dx / 5000.0 + dy * dy / 14000.0 < 1.0 {
                        [30, 22, 10]
                    } else {
                        [255, 190, 0]
                    }
                }),
            ),
            (
                "black",
                png(|x, y| [(x / 40 + y / 40) as u8 % 3 * 3 + 6; 3]),
            ),
            (
                "white",
                png(|x, y| [250 - (x / 80) as u8, 250 - (y / 80) as u8, 248]),
            ),
            (
                "red",
                png(|x, y| {
                    // Saturated red poster with a dark vignette toward the bottom.
                    let d = (y as f32 / 320.0) * 0.45;
                    [
                        (225.0 * (1.0 - d)) as u8,
                        (30.0 * (1.0 - d)) as u8,
                        (45.0 * (1.0 - d)) as u8 + (x / 64) as u8,
                    ]
                }),
            ),
            (
                "blue",
                png(|x, y| {
                    let d = (x as f32 / 320.0) * 0.35;
                    [
                        (25.0 * (1.0 - d)) as u8,
                        (80.0 * (1.0 - d)) as u8 + (y / 64) as u8,
                        (235.0 * (1.0 - d)) as u8,
                    ]
                }),
            ),
            (
                "multicolor",
                png(|x, y| match (x / 107, y / 107) {
                    (0, 0) => [225, 40, 50],
                    (1, 0) => [40, 190, 90],
                    (2, 0) => [40, 90, 235],
                    (0, 1) => [250, 215, 40],
                    (1, 1) => [170, 60, 210],
                    (2, 1) => [20, 190, 210],
                    _ => [245, 130, 30],
                }),
            ),
        ];
        let mut out = serde_json::Map::new();
        for (name, bytes) in covers {
            std::fs::write(dir.join(format!("{name}.png")), &bytes).unwrap();
            let p = from_image_bytes(&bytes).unwrap();
            let url = format!("data:image/png;base64,{}", b64(&bytes));
            out.insert(
                name.into(),
                serde_json::json!({ "palette": p, "payload": payload(&p, &url) }),
            );
        }
        std::fs::write(
            dir.join("covers.json"),
            serde_json::to_vec_pretty(&out).unwrap(),
        )
        .unwrap();
    }
}
