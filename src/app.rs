//! Root component: global CSS, theme sync, router and the toast host.

use dioxus::prelude::*;

use crate::routes::Route;
use crate::ui::theme::use_theme_sync;
use crate::ui::ToastHost;

/// Compiled by `npm run css` in `tools/`; embedded so there is no file or network lookup.
pub const MAIN_CSS: &str = include_str!("../assets/main.css");
/// Inter Variable as data URIs (see `tools/extract-assets.mjs`).
pub const FONTS_CSS: &str = include_str!("../assets/fonts.css");

/// Content-Security-Policy of the web view. Everything the page loads is embedded (styles, fonts as
/// data URIs), so the only network targets are cover pictures (image hosts), the loopback audio
/// proxy and the loopback WebSocket Dioxus uses to drive the page. Inline scripts must stay
/// allowed: besides our bridge, Dioxus injects two inline bootstrap scripts whose text contains the
/// per-launch WebSocket address and key, so they cannot be pinned by a hash or a nonce (checked in
/// the real app: hash-only blocks them and the window stays empty). No `eval`, frames or plugins.
///
/// Sound effects (pitch shifting) run in an AudioWorklet whose module is built from a `Blob` URL by
/// the bundled signalsmith-stretch library, and the DSP is WebAssembly. Worklet modules are governed
/// by `script-src`, so it additionally allows `blob:` (script text the page itself created; there is
/// no remote code) and `'wasm-unsafe-eval'` (compile WebAssembly only, `eval` stays blocked).
pub const CSP: &str = concat!(
    "default-src 'self'; ",
    "img-src 'self' data: http://127.0.0.1:* https://*.ytimg.com https://*.ggpht.com https://*.googleusercontent.com https://*.sndcdn.com https://audius.co https://*.audius.co https://jamendo.com https://*.jamendo.com https://archive.org https://*.archive.org; ",
    "media-src http://127.0.0.1:*; ",
    "connect-src 'self' http://127.0.0.1:* ws://127.0.0.1:*; ",
    "style-src 'self' 'unsafe-inline'; ",
    "script-src 'self' 'unsafe-inline' blob: 'wasm-unsafe-eval'; ",
    "font-src 'self' data:; ",
    "object-src 'none'; frame-src 'none'; base-uri 'none'; form-action 'none'"
);

/// Origin of the app's own web view (what WebView2/wry report as `location.origin`). The media proxy
/// answers CORS for exactly this origin, and it is the one origin treated as a secure context.
/// dioxus-desktop serves the page from `http://dioxus.index.html/` on Windows only; WebKit (macOS,
/// Linux) loads it from the custom scheme `dioxus://index.html/`.
#[cfg(windows)]
pub const WEBVIEW_ORIGIN: &str = "http://dioxus.index.html";
#[cfg(not(windows))]
pub const WEBVIEW_ORIGIN: &str = "dioxus://index.html";

/// Extra WebView2 arguments. Giving any replaces wry's defaults, so those are repeated here
/// (`msWebOOUI` etc.: no mini menu / smart screen; autoplay: playback without a prior click).
/// `--unsafely-treat-insecure-origin-as-secure` makes the app's own page a secure context, which
/// Chromium requires for `AudioWorklet` (the pitch shifter of the sound effects); the page only ever
/// loads embedded content, so this widens nothing for the outside world.
pub fn browser_args() -> String {
    format!(
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required --unsafely-treat-insecure-origin-as-secure={WEBVIEW_ORIGIN}"
    )
}

/// Effective accent applied before the first painted frame so startup never flashes a
/// preset/custom accent while Cover mode waits for async queue restoration or image download.
#[derive(Clone, Debug, PartialEq)]
pub enum BootAccent {
    Preset(&'static str),
    Custom([u8; 3]),
    Cover(crate::backend::palette::Palette),
}

/// Extract the restored track's allowed cover URL from the persisted queue snapshot when
/// session resume is enabled. Returns `None` for empty/disabled/invalid snapshots.
pub fn restored_cover_url(
    resume_queue: bool,
    snapshot: Option<&crate::player::queue::QueueSnapshot>,
) -> Option<&str> {
    if !resume_queue {
        return None;
    }
    let snap = snapshot?;
    let idx = snap.current?;
    let url = snap.tracks.get(idx)?.cover.as_ref()?.url.trim();
    if url.is_empty() || !crate::backend::palette::allowed_image_url(url) {
        return None;
    }
    Some(url)
}

/// Resolve the first-paint accent strictly from authoritative settings plus an optional
/// cached cover palette matching the restored track. Never modifies user preferences.
pub fn resolve_boot_accent(
    cfg: &crate::store::Settings,
    restored_cover: Option<&str>,
    lookup: impl FnOnce(&str) -> Option<crate::backend::palette::Palette>,
) -> BootAccent {
    use crate::store::customize::{parse_hex, AccentMode, DEFAULT_CUSTOM_ACCENT};
    match cfg.custom.accent_mode {
        AccentMode::Custom => {
            let rgb = parse_hex(&cfg.custom.custom_accent)
                .or_else(|| parse_hex(DEFAULT_CUSTOM_ACCENT))
                .unwrap_or([0x35, 0xd0, 0xb0]);
            BootAccent::Custom(rgb)
        }
        AccentMode::Preset => {
            BootAccent::Preset(crate::features::settings::boot::accent_of(&cfg.accent).attr())
        }
        AccentMode::Cover => {
            if let Some(url) =
                restored_cover.filter(|u| crate::backend::palette::allowed_image_url(u))
            {
                if let Some(p) = lookup(url).filter(|p| p.mean_luma.is_finite()) {
                    return BootAccent::Cover(p);
                }
            }
            BootAccent::Preset(crate::features::settings::boot::accent_of(&cfg.accent).attr())
        }
    }
}

/// HTML injected into `<head>` before first paint: the CSP, saved initial appearance
/// bootstrap (prevents wrong-theme and wrong-accent startup flashes), styles, font and JS bridge.
pub fn initial_theme_head_snippet_with(
    theme: crate::store::ThemePref,
    accent: &str,
    low_power: bool,
    fixed_accent: bool,
    boot_accent: &BootAccent,
) -> String {
    let safe_accent = crate::features::settings::boot::accent_of(accent).attr();
    let (bg_css, set_theme_js) = match theme {
        crate::store::ThemePref::Dark => (
            "html{background:#0f0f0e;color-scheme:dark;}".to_owned(),
            "r.setAttribute('data-theme','dark');",
        ),
        crate::store::ThemePref::Light => (
            "html{background:#e9e6df;color-scheme:light;}".to_owned(),
            "r.setAttribute('data-theme','light');",
        ),
        crate::store::ThemePref::System => (
            "html{background:#0f0f0e;color-scheme:dark;}@media (prefers-color-scheme:light){html{background:#e9e6df;color-scheme:light;}}".to_owned(),
            "r.removeAttribute('data-theme');",
        ),
    };
    let lp_js = if low_power {
        "r.setAttribute('data-low-power','');"
    } else {
        "r.removeAttribute('data-low-power');"
    };
    let fixed_js = if fixed_accent {
        "r.setAttribute('data-fixed-accent','');"
    } else {
        "r.removeAttribute('data-fixed-accent');"
    };
    let accent_vars_js = match boot_accent {
        BootAccent::Preset(_) => String::new(),
        BootAccent::Custom(rgb) => {
            let (a, on, d, l) = crate::store::customize::custom_accent_tokens(*rgb);
            format!(
                "s.setProperty('--ow-accent','{a}');s.setProperty('--ow-accent-2','{a}');s.setProperty('--ow-on-accent','{on}');s.setProperty('--ow-at-d','{d}');s.setProperty('--ow-at-l','{l}');"
            )
        }
        BootAccent::Cover(p) => {
            let pl = crate::theme::payload(p, "");
            let str_field = |k: &str| pl[k].as_str().unwrap_or("");
            let num_field = |k: &str| pl[k].as_f64().unwrap_or(0.3);
            format!(
                "r.setAttribute('data-cover','');r.setAttribute('data-flat','');s.setProperty('--ow-accent','{}');s.setProperty('--ow-accent-2','{}');s.setProperty('--ow-on-accent','{}');s.setProperty('--ow-at-d','{}');s.setProperty('--ow-at-l','{}');s.setProperty('--ow-sa-d','{:.3}');s.setProperty('--ow-sa-l','{:.3}');",
                str_field("a"),
                str_field("b"),
                str_field("on"),
                str_field("atd"),
                str_field("atl"),
                num_field("sad"),
                num_field("sal"),
            )
        }
    };
    format!(
        "<style id=\"ow-boot-theme\">{bg_css}:root[data-theme-init],:root[data-theme-init] *{{transition:none!important;animation:none!important;}}</style><script>(function(){{var r=document.documentElement,s=r.style;r.setAttribute('data-theme-init','');{set_theme_js}r.setAttribute('data-accent','{safe_accent}');{lp_js}{fixed_js}{accent_vars_js}requestAnimationFrame(function(){{requestAnimationFrame(function(){{r.removeAttribute('data-theme-init');}});}});}})();</script>"
    )
}

#[cfg(test)]
pub fn initial_theme_head_snippet(
    theme: crate::store::ThemePref,
    accent: &str,
    low_power: bool,
) -> String {
    initial_theme_head_snippet_with(
        theme,
        accent,
        low_power,
        false,
        &BootAccent::Preset(crate::features::settings::boot::accent_of(accent).attr()),
    )
}

pub fn initial_theme_head_snippet_for(
    cfg: &crate::store::Settings,
    restored_cover: Option<&str>,
    lookup: impl FnOnce(&str) -> Option<crate::backend::palette::Palette>,
) -> String {
    let fixed_accent = cfg.custom.accent_mode != crate::store::customize::AccentMode::Cover;
    let boot_accent = resolve_boot_accent(cfg, restored_cover, lookup);
    initial_theme_head_snippet_with(
        cfg.theme,
        &cfg.accent,
        cfg.low_power,
        fixed_accent,
        &boot_accent,
    )
}

pub fn head_html() -> String {
    #[cfg(feature = "lifecycle-diagnostics")]
    let diagnostic = format!(
        "<script>{}</script>",
        include_str!("lifecycle_diagnostics.js")
    );
    #[cfg(not(feature = "lifecycle-diagnostics"))]
    let diagnostic = "";
    let cfg = crate::store::settings().get();
    let lib = crate::store::library().get();
    let cover = restored_cover_url(cfg.resume_queue, lib.last_queue.as_ref());
    let boot_theme =
        initial_theme_head_snippet_for(&cfg, cover, crate::backend::palette::cached_palette);
    format!(
        "<meta http-equiv=\"Content-Security-Policy\" content=\"{CSP}\">{boot_theme}<style>{FONTS_CSS}</style><style>{MAIN_CSS}</style><script>{}</script><script>{}</script>{diagnostic}",
        crate::ui::js::BRIDGE_JS,
        crate::theme::THEME_JS
    )
}

/// Debug builds only: `WHYTIFY_START=/library/playlists`, `WHYTIFY_THEME=dark|light`,
/// `WHYTIFY_ACCENT=indigo`, `WHYTIFY_LOW_POWER=1` make screenshots reproducible.
#[cfg(debug_assertions)]
fn apply_debug_env() {
    use crate::ui::{Accent, Theme, ACCENT, LOW_POWER, THEME};
    if let Ok(v) = std::env::var("WHYTIFY_THEME") {
        *THEME.write() = Theme::parse(&v);
    }
    if let Ok(v) = std::env::var("WHYTIFY_ACCENT") {
        *ACCENT.write() = Accent::parse(&v);
    }
    if std::env::var("WHYTIFY_LOW_POWER").is_ok() {
        *LOW_POWER.write() = true;
    }
}

/// Debug builds only: start the router at `WHYTIFY_START`.
#[cfg(debug_assertions)]
fn provide_debug_start() {
    use dioxus::history::{History, MemoryHistory};
    use std::rc::Rc;
    if let Ok(path) = std::env::var("WHYTIFY_START") {
        use_context_provider(|| Rc::new(MemoryHistory::with_initial_path(path)) as Rc<dyn History>);
    }
}

/// Debug builds only: `WHYTIFY_SCROLL=700` scrolls the content area after start.
#[cfg(debug_assertions)]
fn debug_scroll() {
    use_future(|| async {
        if let Ok(px) = std::env::var("WHYTIFY_SCROLL") {
            tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
            document::eval(&format!(
                "document.getElementById('ow-main').scrollTop={px}"
            ));
        }
    });
}

pub fn should_refresh_podcasts_on_launch(
    enabled: bool,
    refresh_on_launch: bool,
    feed_count: usize,
) -> bool {
    enabled && refresh_on_launch && feed_count > 0
}

pub async fn maybe_run_launch_refresh<F, Fut>(
    enabled: bool,
    refresh_on_launch: bool,
    feed_count: usize,
    refresh: F,
) -> bool
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    if !should_refresh_podcasts_on_launch(enabled, refresh_on_launch, feed_count) {
        return false;
    }
    refresh().await;
    true
}

#[component]
pub fn App() -> Element {
    #[cfg(debug_assertions)]
    {
        use_hook(apply_debug_env);
        provide_debug_start();
        debug_scroll();
    }
    use_hook(crate::features::settings::boot::apply_stored);
    use_theme_sync();
    crate::theme::use_ambient_theme();
    crate::features::settings::boot::use_custom_style();
    crate::features::discord::use_discord_presence();
    use_hook(crate::features::downloads::refresh);
    use_hook(|| {
        crate::player::device_watch::sync_enabled(
            crate::store::settings().get().pause_on_device_change,
        );
    });
    use_hook(|| {
        crate::backend::api::podcast_register_episodes();
        spawn(async {
            tokio::time::sleep(std::time::Duration::from_secs(12)).await;
            let cfg = crate::store::settings().get();
            let _ = maybe_run_launch_refresh(
                cfg.podcasts_enabled,
                cfg.podcast_refresh_on_launch,
                crate::store::podcasts().get().feeds.len(),
                || async {
                    let _ = crate::backend::api::podcast_refresh_all().await;
                },
            )
            .await;
        });
    });
    rsx! {
        crate::theme::Backdrop {}
        Router::<Route> {}
        ToastHost {}
    }
}

#[cfg(test)]
mod csp_tests {
    use super::*;

    #[test]
    fn diagnostic_web_marker_is_build_time_opt_in() {
        assert_eq!(
            head_html().contains("R7DIAG_JS"),
            cfg!(feature = "lifecycle-diagnostics")
        );
    }

    #[test]
    fn browser_args_keep_wrys_defaults_and_name_only_our_origin() {
        let args = browser_args();
        assert!(
            args.contains("msSmartScreenProtection") && args.contains("no-user-gesture-required")
        );
        assert!(args.ends_with(&format!("={WEBVIEW_ORIGIN}")));
        assert_eq!(
            args.matches("--unsafely-treat-insecure-origin-as-secure=")
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn launch_refresh_scheduler_skips_when_empty_disabled_or_off() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let calls = Arc::new(AtomicUsize::new(0));
        let bump = |c: Arc<AtomicUsize>| async move {
            c.fetch_add(1, Ordering::SeqCst);
        };

        assert!(!super::maybe_run_launch_refresh(true, true, 0, || bump(calls.clone())).await);
        assert!(!super::maybe_run_launch_refresh(false, true, 3, || bump(calls.clone())).await);
        assert!(!super::maybe_run_launch_refresh(true, false, 3, || bump(calls.clone())).await);
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        assert!(super::maybe_run_launch_refresh(true, true, 3, || bump(calls.clone())).await);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn csp_comes_first_and_stays_tight() {
        let head = head_html();
        let csp = head.find("Content-Security-Policy").expect("CSP meta");
        assert!(csp < head.find("<style>").unwrap() && csp < head.find("<script>").unwrap());
        for needed in [
            "default-src 'self'",
            "object-src 'none'",
            "base-uri 'none'",
            "frame-src 'none'",
            "media-src http://127.0.0.1:*",
        ] {
            assert!(CSP.contains(needed), "{needed}");
        }
        assert!(!CSP.contains("'unsafe-eval'"));
        // Only the three image hosts and loopback may be named; no catch-all sources.
        for token in CSP.split([' ', ';']) {
            assert!(
                !["*", "http:", "https:", "ws:", "wss:"].contains(&token),
                "catch-all source {token}"
            );
        }
        // `blob:` is allowed for the effects worklet in script-src only.
        let script = CSP
            .split("; ")
            .find(|d| d.starts_with("script-src"))
            .unwrap();
        assert!(script.contains(" blob:") && script.contains("'wasm-unsafe-eval'"));
        assert_eq!(CSP.matches("blob:").count(), 1, "blob: only in script-src");
        assert!(
            !CSP.contains('"'),
            "must not break out of the content attribute"
        );
    }

    #[test]
    fn initial_theme_head_snippet_matches_dark_light_system_and_sanitizes_accent() {
        let dark = initial_theme_head_snippet(crate::store::ThemePref::Dark, "rose", false);
        assert!(dark.contains("background:#0f0f0e"));
        assert!(dark.contains("setAttribute('data-theme','dark')"));
        assert!(dark.contains("setAttribute('data-accent','rose')"));
        assert!(dark.contains("data-theme-init"));
        assert!(dark.contains("removeAttribute('data-low-power')"));

        let light = initial_theme_head_snippet(crate::store::ThemePref::Light, "pink", true);
        assert!(light.contains("background:#e9e6df"));
        assert!(light.contains("setAttribute('data-theme','light')"));
        assert!(light.contains("setAttribute('data-accent','rose')"));
        assert!(light.contains("setAttribute('data-low-power','')"));

        let sys =
            initial_theme_head_snippet(crate::store::ThemePref::System, "evil');alert(1)", false);
        assert!(sys.contains("prefers-color-scheme:light"));
        assert!(sys.contains("removeAttribute('data-theme')"));
        assert!(sys.contains("setAttribute('data-accent','indigo')"));
        assert!(!sys.contains("alert(1)"));
    }

    #[test]
    fn d01_boot_accent_resolves_cover_custom_preset_and_rejects_stale_or_bad_data() {
        use crate::backend::palette::from_pixels;
        use crate::player::queue::{QueueSnapshot, Repeat};
        use crate::store::customize::{AccentMode, Customization};
        use crate::store::{Settings, ThemePref};

        let sample_palette = from_pixels(&[[180, 40, 40]; 64]);
        let allowed_url = "https://lh3.googleusercontent.com/cover-fein=w544-h544-l90-rj";
        let other_url = "https://lh3.googleusercontent.com/other-track=w544-h544-l90-rj";

        let track_with_cover = |url: &str| crate::model::Track {
            id: "yt-1".into(),
            title: "Track".into(),
            artists: vec![],
            album: None,
            duration_ms: 120_000,
            cover: Some(crate::model::Cover {
                url: url.into(),
                width: 544,
                height: 544,
            }),
            explicit: false,
            license: None,
            ia_source: None,
        };
        let snap = QueueSnapshot {
            tracks: vec![track_with_cover(allowed_url)],
            current: Some(0),
            repeat: Repeat::Off,
            shuffle: false,
            position_ms: 0,
        };

        // Cover mode + matching valid cached palette => emits Cover vars on frame 0, no data-fixed-accent!
        let cover_cfg = Settings {
            theme: ThemePref::Dark,
            accent: "teal".into(),
            resume_queue: true,
            custom: Customization {
                accent_mode: AccentMode::Cover,
                custom_accent: "#22aa88".into(),
                ..Customization::default()
            },
            ..Settings::default()
        };
        let url = restored_cover_url(cover_cfg.resume_queue, Some(&snap));
        assert_eq!(url, Some(allowed_url));
        let snippet = initial_theme_head_snippet_for(&cover_cfg, url, |u| {
            (u == allowed_url).then(|| sample_palette.clone())
        });
        assert!(snippet.contains("r.setAttribute('data-cover','')"));
        assert!(snippet.contains("r.setAttribute('data-flat','')"));
        assert!(snippet.contains("r.removeAttribute('data-fixed-accent')"));
        assert!(snippet.contains("s.setProperty('--ow-accent','rgb("));
        assert!(!snippet.contains("#22aa88"));

        // Cover mode + mismatched cached palette => safe Preset fallback, still NOT fixed.
        let mismatch = initial_theme_head_snippet_for(&cover_cfg, url, |u| {
            (u == other_url).then(|| sample_palette.clone())
        });
        assert!(!mismatch.contains("r.setAttribute('data-cover','')"));
        assert!(mismatch.contains("r.removeAttribute('data-fixed-accent')"));
        assert!(mismatch.contains("setAttribute('data-accent','teal')"));

        // Cover mode + malformed (NaN luma) palette => rejected safely.
        let mut bad_pal = sample_palette.clone();
        bad_pal.mean_luma = f32::NAN;
        assert_eq!(
            resolve_boot_accent(&cover_cfg, url, |_| Some(bad_pal)),
            BootAccent::Preset("teal")
        );

        // Cover mode + resume_queue disabled or missing track => safe Preset fallback.
        assert_eq!(restored_cover_url(false, Some(&snap)), None);
        assert_eq!(restored_cover_url(true, None), None);
        assert_eq!(
            restored_cover_url(
                true,
                Some(&QueueSnapshot {
                    current: Some(5),
                    ..snap.clone()
                })
            ),
            None
        );

        // Preset mode ignores stale Cover cache and sets data-fixed-accent.
        let preset_cfg = Settings {
            accent: "rose".into(),
            custom: Customization {
                accent_mode: AccentMode::Preset,
                ..Customization::default()
            },
            ..cover_cfg.clone()
        };
        let preset_html =
            initial_theme_head_snippet_for(&preset_cfg, url, |_| Some(sample_palette.clone()));
        assert!(preset_html.contains("r.setAttribute('data-fixed-accent','')"));
        assert!(!preset_html.contains("r.setAttribute('data-cover','')"));
        assert!(preset_html.contains("setAttribute('data-accent','rose')"));

        // Custom mode ignores stale Cover cache, keeps custom hex, sets data-fixed-accent.
        let custom_cfg = Settings {
            theme: ThemePref::Light,
            custom: Customization {
                accent_mode: AccentMode::Custom,
                custom_accent: "#ff8800".into(),
                ..Customization::default()
            },
            ..cover_cfg
        };
        let custom_html =
            initial_theme_head_snippet_for(&custom_cfg, url, |_| Some(sample_palette));
        assert!(custom_html.contains("background:#e9e6df"));
        assert!(custom_html.contains("r.setAttribute('data-fixed-accent','')"));
        assert!(!custom_html.contains("r.setAttribute('data-cover','')"));
        assert!(custom_html.contains("s.setProperty('--ow-accent','#ff8800')"));
    }
}
