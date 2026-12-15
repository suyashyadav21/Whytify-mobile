# Architecture

Whytify is a single Rust crate supporting both Desktop (Dioxus 0.7 Desktop / WebView2 on Windows) and Android (Dioxus 0.7 Mobile / Android WebView + Kotlin/JNI Media3).
`docs/CORE_API.md` describes the shared backend API and `docs/PRIVACY.md` lists every network destination.

## Big Picture

```
 UI (Dioxus 0.7 components, Tailwind CSS v4)      Native Services (tokio)
 src/features/*  --->  src/ui/* (kit)              src/backend/*
        |                                            catalog (ytmapi-rs + webpki-roots TLS on Android)
        v                                            media (stream lookup + loopback proxy + cache)
 src/player/*  (queue state machine,                 import, lyrics (opt-in), scrobbling, radio, podcasts
   controller, session, events, loader)
        |
        +--> Desktop: WebView2 hidden <audio> (assets/audio.js) + souvlaki SMTC + MMDevice watcher
        +--> Android: JNI -> WhytifyAudioBridge.kt -> MediaController -> WhytifyMediaService (Media3 ExoPlayer)
        |
        v
 src/store/* (versioned JSON documents via atomic writes)
   - Desktop: %APPDATA%\Whytify (override: WHYTIFY_DATA_DIR)
   - Android: Context.getFilesDir() / Context.getCacheDir() via ndk_context + JNI
```

## Platform Boundaries

| Area | Desktop (`not(target_os = "android")`) | Android (`target_os = "android"`) |
|---|---|---|
| Window & Shell | `dioxus-desktop` (`Shell` in `src/features/shell/`) | `dioxus-mobile` (`MainActivity` = `dev.dioxus.main.MainActivity`; `Shell` currently mounts `AndroidPoc` at `/`) |
| Audio Playback | Hidden `<audio>` + Web Audio FX (`assets/audio.js`) | `src/android.rs` -> `WhytifyAudioBridge.kt` -> `WhytifyMediaService.kt` (`MediaSessionService` + `ExoPlayer` with `handleAudioFocus = true`, `handleAudioBecomingNoisy = true`) |
| Local / SAF Files | Native filesystem paths + `rfd` + `lofty` | Storage Access Framework (`SafPickerActivity.kt` with `ACTION_OPEN_DOCUMENT` + `takePersistableUriPermission`), `track_id -> content://` persisted in `android-uris.json` |
| JS Evaluation | `document::eval` (WebView2 `ExecuteScript`) | `crate::ui::theme::eval_js` -> JNI `WhytifyAudioBridge.evalJs` -> `WebView.evaluateJavascript` (bypasses strict CSP `'unsafe-eval'` restriction without relaxing CSP) |
| Slider Touch Input | Pointer events + `get_client_rect()` | Native `<input type="range">` overlay inside `src/ui/slider.rs` |
| Shared Playback Core | `OnceLock<Mutex<Core>>` in `controller.rs` (`thread_local!` in unit tests) | Same `OnceLock<Mutex<Core>>` (safe across Tokio/Dioxus threads) |
| TLS Roots | OS / native roots | `webpki-roots` in `src/android.rs::rustls_client_config()` |
| Desktop-only Features | `souvlaki` SMTC, `global-hotkey`, `tray-icon`, Win32 MMDevice watcher, `yt-dlp` | Gated out cleanly with `#[cfg(not(target_os = "android"))]` |

## Key Files

- `src/main.rs`: Desktop `window_config` vs Android `dioxus::LaunchBuilder::mobile()`.
- `src/app.rs`: Global CSS (`MAIN_CSS`, `FONTS_CSS`), strict `CSP`, `use_theme_sync`, `use_ambient_theme`, `use_custom_style`, `Router::<Route>`, `ToastHost`.
- `src/android.rs`: JNI bridge (`files_dir`, `cache_dir`, `init_event_channel`, `eval_js`, `media3_*`, `pick_saf_audio`, `rustls_client_config`).
- `android/src/main/kotlin/com/suyashyadav21/whytify/poc/`:
  - `WhytifyAudioBridge.kt`: `MediaController` lifecycle, `Player.Listener`, 250 ms position ticker, `evalJs`.
  - `WhytifyMediaService.kt`: `MediaSessionService` + `ExoPlayer` foreground service + notification `PendingIntent`.
  - `SafPickerActivity.kt`: `ACTION_OPEN_DOCUMENT` picker + persistable URI permission grant.
- `scripts/build-android.ps1`: Runs `dx build --android --target aarch64-linux-android`, copies Kotlin sources & `res/raw` fixtures, patches `AndroidManifest.xml`, and runs `gradlew.bat assembleDebug`.
