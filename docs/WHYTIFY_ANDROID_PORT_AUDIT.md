# Whytify Mobile — Rust/Dioxus Android Port Feasibility Audit

**Workspace Audited:** `C:\Projects\Whytify`  
**Audit Date:** 2026-12-15  
**Target Platform:** Android API 26+ (`com.suyashyadav21.whytify`, App Name: `Whytify`), with future iOS parity  
**Audit Mode:** Strictly read-only codebase inspection (no source edits, no dependency installs, no commits, no access/edits to `C:\Projects\Whytify-mobile`)

---

## Executive Summary

A direct inspection of `Cargo.toml` and `src/` reveals two foundational architectural facts that shape the entire Android port strategy:

1. **Whytify Desktop is NOT a Tauri application.** It is built on **Dioxus 0.7** (`dioxus = { version = "0.7", features = ["desktop", "router"] }`, `Cargo.toml:16`) using `dioxus-desktop` (`tao` + `wry` + Microsoft Edge WebView2 on Windows). There is no `tauri.conf.json`, no `#[tauri::command]` IPC layer, and no Tauri runtime. UI components render in-process in Rust via Dioxus RSX, sharing `GlobalSignal` state and `tokio` tasks directly with the backend, and communicating with WebView JS only through `document::eval` and `dioxus.send(...)` channels (`src/player/engine.rs:113-132`, `src/ui/js.rs:5-144`).
2. **Audio playback does NOT run in Rust.** Although `symphonia` (`0.6`) and `ebur128` (`0.1`) are in `Cargo.toml:51-52`, they are used **only** for offline local-file loudness/ReplayGain analysis (`src/backend/loudness.rs`, `src/player/loader.rs:154-164`). Live audio decoding, output, EQ, ReplayGain gain staging, reverb, overdrive, and pitch/speed shifting run inside the WebView via `<audio id="ow-audio">` and Web Audio API (`AudioContext` + `AudioWorkletNode` running `signalsmith-stretch` 1.3.2 WASM) fed by an `axum` loopback HTTP Range proxy (`src/backend/proxy.rs`, `assets/audio.js`, `assets/fx.js`).

### Key Conclusions
- **Backend & Persistence Portability is High:** The majority of `src/backend/` (InnerTube, `ytmapi-rs`, Audius, Jamendo, Internet Archive, Radio Browser, Podcasts RSS/OPML, Lyrics/Translate, Scrobbling, Nostr Share, Listen Together, Spotify/Apple import) and `src/store/` (atomic debounced JSON persistence) use pure-Rust networking (`reqwest` with `rustls-tls`, `tokio-tungstenite` with `rustls`/`ring`, `webpki-roots`) and compile cleanly for Android targets once `data_dir()` points to Android app-private storage (`Context.getFilesDir()`).
- **Major Blockers Identified:**
  1. **WebView `<audio>` + Web Audio on Android:** Relying on WebView `<audio>` for playback fails Android background reliability (JS timers like `requestAnimationFrame` for A–B loop and `setInterval` loudness leveling suspend when backgrounded/screen-off, and WebView lacks native `AudioFocus`, `MediaSession`, `ACTION_AUDIO_BECOMING_NOISY`, and `setSinkId`).
  2. **`yt-dlp` Subprocess Removal:** `src/backend/ytdlp.rs`, `ytdlp_install.rs`, and `soundcloud.rs` spawn an external `yt-dlp` binary. Android does not ship `yt-dlp` binaries and blocks executing downloaded binaries in app data dirs (`noexec`/W^X/Play policy). YouTube resolves via pure-Rust `innertube.rs` (`VISIONOS`, `ANDROID_VR`, `IOS`), but **SoundCloud search/streaming (`soundcloud.rs`) breaks without `yt-dlp`** unless replaced with direct SoundCloud HTTP/API resolution.
  3. **Scoped Storage & SAF (`content://` URIs):** `api_local.rs`, `watched.rs`, `tag_editor.rs`, and `media_export.rs` assume `rfd` dialogs and direct `PathBuf` / `std::fs` access. Android API 26+ requires Storage Access Framework (`ACTION_OPEN_DOCUMENT_TREE`), persisted URI permissions, `MediaStore`, and `ParcelFileDescriptor` / `DocumentFile` bridging.
  4. **Desktop-Only Crates:** `rfd`, `directories`, `open`, `keyring` (`windows-native-keyring-store`), `souvlaki`, `discord-rich-presence`, `global-hotkey`, `arboard`, and `windows` (`IMMNotificationClient`) must be replaced or `#[cfg(not(target_os = "android"))]`-gated.
- **Recommendation:** **Option B — Dioxus Mobile (`dioxus` `"mobile"` feature) UI + shared Rust backend/store/queue + native Android Media3/ExoPlayer audio engine** (via a thin Kotlin/JNI bridge), validated first by a small **Proof of Concept (PoC)** verifying Dioxus 0.7 Android WebView builds, `backdrop-filter` GPU performance, and Media3 background `MediaSessionService` integration.

---

## 1. Architecture (Verified Desktop Baseline)

| Layer | Desktop Implementation | Evidence | Android Impact |
|---|---|---|---|
| **UI & Rendering** | Dioxus `0.7` (`features = ["desktop", "router"]`), `dioxus-desktop` (`tao` + `wry`), Edge WebView2 on Windows, Tailwind CSS v4 (`tools/tailwind.css` -> `assets/main.css`) | `Cargo.toml:16`, `src/main.rs:16-17`, `src/startup.rs:40-62` | Switch `dioxus` feature from `"desktop"` to `"mobile"` (uses Android `WebView` via `wry`). **Not Tauri.** |
| **WebView Origin & CSP** | `http://dioxus.index.html` on Windows (`#[cfg(windows)]`), `dioxus://index.html` elsewhere; strict CSP (`default-src 'self'`, `media-src http://127.0.0.1:*`, curated `img-src` HTTPS hosts) | `src/app.rs:25-54, 208-240` | Android `WebView` asset origin (`https://appassets.androidplatform.net` or `http://localhost`) must align with `proxy.rs` CORS (`WEBVIEW_ORIGIN`) and allow loopback `127.0.0.1` cleartext. |
| **Frontend–Backend IPC** | In-process Rust: UI RSX reads `GlobalSignal`s directly and spawns `tokio` tasks calling `crate::backend::api::*`. Rust↔JS bridge uses `document::eval` + `dioxus.send(...)` | `src/player/engine.rs:113-132`, `src/ui/js.rs:5-144` | Zero Tauri IPC rewrite needed if staying on Dioxus Mobile. Only native Android platform calls (Media3, SAF, Keystore) need a JNI/Kotlin bridge. |
| **State Management** | Reactive Dioxus `GlobalSignal`s (`QUEUE`, `STATUS`, `NOW_PLAYING`, `POSITION`, `DURATION`, `FX`, `LIBRARY_REV`, `PODCAST_REV`, etc.) + `Store<T>` (`Mutex<Arc<T>>`) | `src/player/controller.rs:27-66`, `src/store/handle.rs:21-62` | Fully reusable in Rust on Android. |
| **Persistence** | Versioned JSON files (`settings.json` v13, `library.json` v6, `podcasts.json` v1, `last-queue.json`, `local-files.json`, `watched-stamps.json`, `loudness-cache.json`) written atomically with `300 ms` debounce | `src/store/handle.rs:22`, `src/store/persist.rs:31-125`, `src/store/library_io.rs:113-274` | Fully reusable once `data_dir()` resolves to Android `Context.getFilesDir()`. |
| **Platform Boundaries** | `#[cfg(windows)]` gates `winresource`, `windows`/`windows-core` (`IMMNotificationClient`), WebView2 checks, `share_mode(0)` lock, `SetFileAttributesW`/`GetDiskFreeSpaceExW`, and `http://` WebView origin | `Cargo.toml:79-85`, `src/startup.rs:139-183`, `src/player/device_watch.rs:618-761`, `src/backend/tag_editor.rs:334-436` | Good separation on Windows-specific modules, though `rfd`, `directories`, `keyring`, `souvlaki`, `discord-rich-presence`, `global-hotkey`, and `ytdlp` are currently unconditional dependencies. |

---

## 2. Rust Backend Portability Audit

### 2.1 Dependency Classification (`Cargo.toml`)

| Crate & Version | Purpose in Whytify | Classification | Technical Reason & Android Action |
|---|---|---|---|
| `serde` `1`, `serde_json` `1`, `uuid` `1`, `flate2` `1`, `base64` `0.23`, `getrandom` `0.4`, `k256` `0.14`, `md-5` `0.11`, `sha2` `0.11`, `roxmltree` `0.20`, `encoding_rs` `0.8`, `image` `0.25` | Serialization, crypto, XML/charset, cover resizing/palette | **Reusable without modification** | Pure Rust; no desktop OS dependencies. |
| `tokio` `1` (`full`), `futures-util` `0.3`, `tokio-util` `0.7` | Async runtime & stream I/O | **Reusable without modification** | Works on Android (`tokio::process` unused once `yt-dlp` removed). |
| `reqwest` `0.12` (`rustls-tls`), `ytmapi-rs` `0.3.3` (`rustls`), `reqwest-ytm` `0.13`, `tokio-tungstenite` `0.30` (`__rustls-tls`), `rustls` `0.23` (`ring`), `webpki-roots` `1` | HTTP/2, HTTP/1.1, WebSockets, TLS | **Reusable without modification** | Pure-Rust `rustls` + `ring` + bundled `webpki-roots` avoids OpenSSL NDK cross-compile issues and Android system cert store quirks. |
| `axum` `0.8` | Loopback HTTP Range proxy (`127.0.0.1:0`) & Spotify OAuth callback | **Reusable with minor modifications** | Works on Android `127.0.0.1`, but CORS `WEBVIEW_ORIGIN` must match Android WebView origin (and is unnecessary if Media3 plays streams directly). |
| `lofty` `0.25`, `symphonia` `0.6`, `ebur128` `0.1` | Audio tag read/write, ReplayGain decode & LUFS measurement | **Reusable with minor modifications** | Pure Rust operating on `Read + Seek`; works on app-private files directly, but external Android SAF `content://` URIs require `ParcelFileDescriptor` (`File::from_raw_fd`) or stream copy. |
| `sys-locale` `0.3` | OS locale detection (`src/startup.rs:15`, `src/i18n/mod.rs:216`) | **Reusable with minor modifications** | Verify Android `ndk-context`/JNI locale resolution; fallback to `"en"` already exists. |
| `dioxus` `0.7` (`desktop`, `router`) | UI framework & router | **Requires substantial adaptation** | Switch feature from `"desktop"` to `"mobile"`; remove `dioxus-desktop` window/tray/shortcut calls. |
| `rfd` `0.17` | Native file/folder/error dialogs | **Requires replacement** | Desktop-only; replace with Android SAF `Intent` (`ACTION_OPEN_DOCUMENT` / `ACTION_OPEN_DOCUMENT_TREE`) & Compose/WebView/Android alert dialogs. |
| `directories` `6` | Resolves `%APPDATA%\Whytify` and protected user dirs | **Requires replacement** | `BaseDirs::new()` / `UserDirs::new()` return `None` on Android; replace with `Context.getFilesDir()` / `getCacheDir()` passed via JNI. |
| `open` `5` | Opens external URLs/folders in OS browser/Explorer | **Requires replacement** | Replace with Android `Intent.ACTION_VIEW` via JNI; remove `open_cache_folder()`. |
| `keyring` `4.2` (`windows-native-keyring-store`) | Stores ListenBrainz/Last.fm tokens/keys | **Requires replacement** | Windows Credential Manager only; replace with Android Keystore / `EncryptedSharedPreferences` via JNI. |
| `arboard` `3` | Clipboard read/write | **Requires replacement** | Desktop clipboard; use Android `ClipboardManager` (or WebView Navigator Clipboard API with user gesture). |
| `souvlaki` `0.9` | Windows SMTC / MPRIS / macOS Now Playing | **Requires replacement** | No Android backend; replace with Android `MediaSession` / `Media3` `MediaSessionService`. |
| `discord-rich-presence` `1.1` | Local Discord desktop IPC socket | **Desktop-only functionality** | Exclude on Android (`#[cfg(not(target_os = "android"))]`). |
| `global-hotkey` `0.7` | Win32 `RegisterHotKey` global shortcuts | **Desktop-only functionality** | Exclude on Android. |
| `windows` `0.62`, `windows-core` `0.62`, `winresource` `0.1` | Core Audio `IMMNotificationClient` & `.exe` icon | **Desktop-only functionality** | Already gated under `[target.'cfg(windows)']`. |

### 2.2 Backend Module Classification

- **Reusable Without Modification:**
  - `src/backend/innertube.rs`, `catalog*.rs` (6 files), `providers/{jamendo,archive,mod}.rs`, `proxy_web.rs`, `share.rs`, `scrobble.rs`, `listen.rs`, `import.rs`, `import_apple.rs`, `import_flow.rs`, `import_spotify_pages.rs`, `spotify_account.rs`, `lyrics.rs`, `lyrics_ytm.rs`, `palette_net.rs`, `translate.rs`, `fallback.rs`, `health.rs`, `error.rs`, `convert.rs`, `provider.rs`.
- **Reusable With Minor Modifications:**
  - `src/store/{handle,persist,library,library_io,settings,podcasts,customize,backup,versioned,mod}.rs` (pure Rust atomic JSON; `#[cfg(windows)]` `share_mode(0)` is test-only).
  - `src/backend/{media,media_download,media_cache,loudness,lyrics_cache,palette}.rs` and `providers/audius.rs`, `radio.rs`, `podcasts.rs` (work unmodified once `data_dir()` points to Android app-private storage; `tokio::net::lookup_host` public-IP pinning works on Android Bionic libc).
- **Requires Substantial Adaptation:**
  - `src/backend/api.rs` (`data_dir()` via JNI instead of `directories`, remove `open_cache_folder`), `src/store/datadir.rs` (`is_protected()` without `BaseDirs`/`UserDirs`), `src/backend/media_resolve.rs` (drop `ytdlp_stream` race), `src/backend/proxy.rs` (Android WebView CORS origin, or bypass if using Media3), `src/backend/{media_local,local_tags,watched,tag_editor,media_export}.rs` (adapt from raw `PathBuf`/`std::fs` to Android SAF `content://` URIs, `MediaStore`, and `ParcelFileDescriptor`).
- **Requires Replacement:**
  - `src/backend/secrets.rs` (Android Keystore), `src/backend/api_local.rs` (SAF pickers), `src/backend/spotify_auth.rs` (Android Custom Tabs + deep-link redirect instead of `127.0.0.1` `TcpListener` + `open::that`).
- **Desktop-Only (Remove/Gate Out on Android):**
  - `src/backend/ytdlp.rs`, `src/backend/ytdlp_install.rs`, `src/backend/soundcloud.rs` (relies on `yt-dlp` `scsearch`), `src/startup.rs` WebView2 check & `user32` single-instance focus.

---

## 3. Audio Engine Audit & Android Playback Analysis

### 3.1 How Desktop Audio Actually Works
- **Decoding & Output (`assets/audio.js:9-21`):** Uses a single hidden `<audio id="ow-audio">` element inside WebView2 with `crossOrigin = 'anonymous'`. Local files and external streams are served over `http://127.0.0.1:<port>/<token>/<ticket>` (`src/backend/proxy.rs`) with 512 KiB / 4 MiB Range chunking (`proxy_web.rs`).
- **Supported Formats:** Dependent on Chromium/WebView2 media codecs (MP3, AAC/M4A, FLAC, Ogg/Vorbis, Opus, WAV, WebM). (`symphonia` in `Cargo.toml:51` is only for offline ReplayGain analysis.)
- **Queue & Transitions (`src/player/queue*.rs`, `loader.rs`):** Pure-Rust immutable `Queue` state machine (shuffle, repeat `Off/All/One`, 100-entry play history) + monotonic `generation` counter discarding stale events. **Gapless playback is NOT implemented** (dropped earlier in desktop development).
- **DSP, EQ, ReplayGain, Speed/Pitch (`assets/fx.js`, `src/player/effects.rs`):**
  - Neutral bypass when no effect is active (`fx.js:8-11`).
  - Non-neutral builds a Web Audio graph: `MediaElementAudioSourceNode` → `GainNode` (ReplayGain `-14 LUFS`, 15 ms time constant) → `lowshelf` 120 Hz bass → 10-band GEQ *or* 8-band PEQ (`BiquadFilterNode`s + preamp/guard) → `WaveShaperNode` (`4x` drive) → optional `signalsmith-stretch` 1.3.2 WASM `AudioWorkletNode` (`assets/fx_stretch.js`) → procedural `ConvolverNode` reverb → `GainNode` loudness leveling (`100 ms` `setInterval`) → `master` crossfade → `destination` + `AnalyserNode` (48-bar visualizer).
- **Seeking & A–B Loop (`assets/audio.js:46-86`):** `a.currentTime` seeking; A–B loop polls `a.currentTime` via `requestAnimationFrame` (`stepAbRaf`) and `timeupdate` (throttled `>= 240 ms`).
- **Device Management & Media Keys:** `souvlaki` (`src/player/media_keys.rs`) for Windows SMTC; `navigator.mediaDevices.enumerateDevices()` + `setSinkId()` in JS; Windows Core Audio `IMMNotificationClient` COM thread (`src/player/device_watch.rs`) for headphone/Bluetooth disconnect detection (`#[cfg(not(windows))]` is a no-op stub).

### 3.2 Can the Existing WebView `<audio>` Engine Run Reliably on Android?
**No — not without major reliability compromises:**
1. **Background & Screen-Off Suspension:** Android `WebView` suspends JS execution (`requestAnimationFrame` A–B loop, `setInterval` loudness leveling, `timeupdate` throttling) and pauses/throttles `<audio>` when the Activity is backgrounded or Doze engages, unless tied to a native **Foreground Service** (`FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK`) + `WakeLock`.
2. **Missing OS Media Integrations:** WebView `<audio>` has **no** built-in Android `AudioFocus` (phone calls, navigation ducking), **no** `Media3` / `MediaSession` lock-screen & notification controls (`souvlaki` has no Android support), and **no** `AudioManager.ACTION_AUDIO_BECOMING_NOISY` broadcast handling for wired/Bluetooth disconnect.
3. **`setSinkId` Unavailable:** Android WebView does not support `HTMLMediaElement.setSinkId` or `AudioContext.setSinkId`; audio routing is managed by Android `AudioManager`.
4. **Web Audio / `AudioWorklet` Cost & CORS:** `AudioWorklet` requires a secure context (`https://appassets.androidplatform.net` or `http://127.0.0.1`), and running WASM STFT (`signalsmith-stretch`) + `ConvolverNode` + `100 ms` `setInterval` metering inside a WebView drains battery significantly faster than native Android audio.

### 3.3 Playback Engine Alternatives Comparison (Neutral Analysis)
- **WebView `<audio>` + Foreground Service:** Preserves `assets/fx.js` (PEQ/GEQ, reverb, `signalsmith-stretch`, visualizer) with minimal code rewrite, **but** suffers from high battery drain, WebView background fragility, lack of `AudioFocus`/`setSinkId`, and fragile JS-to-notification sync.
- **Android Media3 / ExoPlayer (`MediaSessionService`):** Industry-standard Android playback with built-in background service, lock-screen/Bluetooth `MediaSession`, `AudioFocus`, `ACTION_AUDIO_BECOMING_NOISY`, native HTTP Range/HLS/DASH buffering, and low battery usage. **Trade-off:** Desktop's custom Web Audio DSP (`signalsmith-stretch` pitch/speed separation, `ConvolverNode` reverb, `WaveShaperNode` drive, 8-band PEQ) must be mapped to Android `PlaybackParameters` (speed/pitch), `DynamicsProcessing` / `Equalizer` API (API 28+), or `AudioProcessor` C++/Oboe DSP in a later milestone.

---

## 4. Music Providers and Networking Audit

| Provider / Network Feature | Desktop Implementation | Android Compatibility | Restrictions / Notes |
|---|---|---|---|
| **YouTube Music Search & Stream** | `ytmapi-rs` (`catalog*.rs`) + `innertube.rs` (`VISIONOS`, `ANDROID_VR`, `IOS`) + `ytdlp` race (`media_resolve.rs`) | **Works (InnerTube only)** | Remove `ytdlp` fallback. `innertube.rs` uses pure-Rust `reqwest`/`rustls` with no external binary. Subject to upstream YouTube API changes. |
| **SoundCloud** | `src/backend/soundcloud.rs` (`ytdlp::run_json("scsearch...")`) + `media_soundcloud.rs` | **Broken on Android** | Depends on `yt-dlp` subprocess. Requires replacing with pure-Rust SoundCloud client/web scraping or deferring SoundCloud on Android. |
| **Audius / Jamendo / Internet Archive** | `src/backend/providers/{audius,jamendo,archive}.rs` (`reqwest` + public-IP DNS pinning) | **Works without modification** | Pure Rust HTTP + `tokio::net::lookup_host` IP pinning. Note: Jamendo requires user-supplied client ID. |
| **Radio Browser & Streams** | `src/backend/radio.rs` + `proxy_web.rs` (ICY stripping `<= 4080` bytes, public-IP pinning, ports `80/443/1024-65535`) | **Works** | Pure Rust; if Media3 plays streams, either pass through loopback `proxy_web.rs` (to keep ICY stripping + SSRF IP-pinning!) or implement custom `DataSource` in Media3. |
| **Podcasts (RSS / iTunes / OPML)** | `src/backend/podcasts.rs` (`roxmltree`, `encoding_rs`, public-IP pinning) | **Works** | Pure Rust; downloads save to app-private `data_dir()/downloads`. |
| **Spotify / Apple / YouTube Import** | `import*.rs`, `spotify_account.rs`, `spotify_auth.rs` | **Mostly works** | Scraping/API calls work unmodified. `spotify_auth.rs` PKCE (`127.0.0.1` listener + `open::that`) needs Android Custom Tabs + deep-link redirect. |
| **Lyrics & Translate** | `lyrics.rs`, `lyrics_ytm.rs`, `translate.rs` | **Works without modification** | Pure Rust `reqwest`. |
| **Scrobbling (ListenBrainz / Last.fm)** | `scrobble.rs` + `secrets.rs` | **Needs Keystore bridge** | HTTP/MD5 logic works unmodified; `secrets.rs` needs Android Keystore instead of `keyring`. |
| **Nostr Share & Listen Together** | `share.rs` (`k256` + `tokio-tungstenite`), `listen.rs` | **Works without modification** | Pure Rust TLS (`rustls` + `ring` + `webpki-roots`). |
| **Discord Rich Presence** | `discord-rich-presence` local IPC | **Desktop-only (Excluded)** | No local Discord IPC socket on Android. |

---

## 5. Frontend Portability Audit (Dioxus WebView on Android)

### 5.1 Screens, Components, Theme & Typography
- **Codebase Assets:** 33 screens/tabs/overlays, 56 reusable components (`src/ui/`, `src/features/`), Dark ("Gece" `#0F0F0E`) and Light ("Kağıt" `#E9E6DF`) themes, 7 accent presets + Cover Palette + Custom Hex, and `Inter Variable` + `Plus Jakarta Sans Variable` fonts.
- **Reusability Inside Android WebView:** All Dioxus RSX logic, `GlobalSignal` reactivity, Tailwind utility classes, `Icon` SVGs, and `theme/` palette CSS variables render inside Android `WebView` without rewriting business logic—**but require mobile CSS & layout adaptation**:

### 5.2 Required Touch, Layout & Performance Adaptations

| Area | Current Desktop Behaviour | Required Android Adaptation |
|---|---|---|
| **Viewport & Shell** | `MIN_SIZE = (960, 640)` (`main.rs:19`); `248px`/`76px` left `Sidebar` (`sidebar.rs:93`); `88px` 3-col `PlayerBar` (`bar.rs:31`) | Replace `Sidebar` with a `64dp` 4-tab **Bottom Navigation Bar** (`Home`, `Search`, `Library`, `More`) on phones; replace `88px` `PlayerBar` with a `64dp` **Mini-Player**; remove `DragRegion`/`WindowControls`. |
| **Safe Areas** | Zero `env(safe-area-inset-*)` rules in `tools/tailwind.css` | Enable edge-to-edge on Android and pad top bar, bottom nav, and Fullscreen Now Playing with `env(safe-area-inset-top/bottom)`. |
| **Android Back Button** | `Action::Escape` only (`layout.rs:104-111`) | Wire Android `OnBackPressedCallback` via JNI to close top-most modal/sheet/fullscreen first, then `nav.go_back()` on detail routes, before backgrounding. |
| **Virtual Keyboard** | `html, body { height: 100%; overflow: hidden; }` (`tailwind.css:299-313`) | `adjustResize` shrinks `100%` height and crushes `#ow-main` above `PlayerBar`; hide bottom nav & mini-player when soft keyboard is open or use dynamic viewport units (`100dvh`). |
| **Touch & Hover** | Hover-only `MediaCard` play buttons, `450ms` `Tooltip`, right-click `ContextMenu`, pointer drag-drop (`playlists_tab.rs`, `queue_drag.js`), `36–40px` buttons | Convert `ContextMenu` & popovers (`Fx`, `Sleep`) to **Modal Bottom Sheets**; remove hover tooltips; add visible `48dp` touch targets & drag handles; remove `double_click` setting. |
| **GPU & Battery Cost of Blur** | Full-screen `.ow-bd-layer` & `.ow-fs-img` `blur(56px)` (`tailwind.css:188,398,703`) + `.ow-glass` `backdrop-filter: blur(24px)` (`tailwind.css:479-485`) | Heavy GPU fill-rate drain on mid/low-end Android WebViews during scroll. **Mitigation already exists:** `data-low-power` / `data-flat` (`tailwind.css:414-419,487-491`) disables blur and uses solid `--ow-glass-solid`; default to low-power blur or capped blur on Android. |

---

## 6. Android Integration Requirements (API 26+, `com.suyashyadav21.whytify`)

1. **Application Identity:** `applicationId = "com.suyashyadav21.whytify"`, App Name `Whytify`, `minSdk = 26` (Android 8.0, required for adaptive icons, notification channels, and modern WebView/Media3).
2. **Permissions (`AndroidManifest.xml`):**
   - `INTERNET`, `ACCESS_NETWORK_STATE`, `WAKE_LOCK`
   - `FOREGROUND_SERVICE` + `FOREGROUND_SERVICE_MEDIA_PLAYBACK` (API 34+ requires explicit `foregroundServiceType="mediaPlayback"`)
   - `POST_NOTIFICATIONS` (runtime permission on Android 13 / API 33+ for media notification visibility)
   - `READ_MEDIA_AUDIO` (API 33+) / `READ_EXTERNAL_STORAGE` (`maxSdkVersion = 32` for API 26–32) if scanning via `MediaStore`, **or** zero broad storage permissions if using **Storage Access Framework (SAF)** exclusively.
3. **Storage Access Framework (SAF), `MediaStore` & `content://` URIs:**
   - Folder picking (`api_local.rs` replacement) must launch `Intent.ACTION_OPEN_DOCUMENT_TREE` and call `contentResolver.takePersistableUriPermission(uri, FLAG_GRANT_READ_URI_PERMISSION | FLAG_GRANT_WRITE_URI_PERMISSION)` so access survives reboots.
   - `lofty` and `symphonia` cannot open `content://` URIs via `std::fs::File::open(path)`. Kotlin must open a `ParcelFileDescriptor` (`contentResolver.openFileDescriptor(uri, "r")`), detach/dup the integer FD to Rust (`File::from_raw_fd`), or stream bytes to a temp cache file.
4. **Lifecycle, Background Playback & Native Kotlin Integration:**
   - **Media3 `MediaSessionService` (Kotlin):** Hosts `ExoPlayer`, `MediaSession`, lock-screen/notification controls, `AudioFocus` (`setAudioAttributes(..., handleAudioFocus = true)`), and `setHandleAudioBecomingNoisy(true)` (automatically pauses on headphone/Bluetooth unplug!).
   - **JNI Bridge (`jni` + `ndk-context`):** Connects Rust `PlayerController` ↔ Kotlin `MediaSessionService`, SAF file/folder picker, `ContentResolver` FD opening, Android Keystore (`EncryptedSharedPreferences`), `Intent.ACTION_VIEW` URL opening, and `OnBackPressedCallback`.
   - **Network Security Config:** Allow cleartext HTTP **strictly** for `127.0.0.1` (`<domain includeSubdomains="false">127.0.0.1</domain>`) if the local `axum` loopback proxy (`proxy_web.rs` / `proxy.rs`) is retained for Radio ICY stripping or WebView covers.
5. **Build & Signing:** Android NDK (`aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android` for emulator), Gradle APK/AAB packaging, and release keystore signing. (Note: `dioxus-cli` `dx build --platform android` or custom Gradle + `cargo-ndk` project.)

---

## 7. Comprehensive Feature Portability Matrix

| Feature | Existing Implementation | Relevant Files | Android Compatibility | Required Changes | Dependencies | Risk | Estimated Effort |
|---|---|---|---|---|---|---|---|
| **Home (Local, Mixes, Taste, Discover)** | Dioxus RSX + local caches + `ytmapi-rs` / `innertube` | `src/features/home/*.rs` | **High** | Responsive 1-col / 2-col layout; omit hover arrows | `ytmapi-rs`, `reqwest` | Low | 2–3 days |
| **Search (Online Multi-Provider)** | `250 ms` debounce, `RequestGuard`, 5 tabs | `src/features/search/*.rs`, `src/backend/api.rs` | **High** (excl. SoundCloud) | Dedicated Search tab; hide SoundCloud until `yt-dlp` replaced | `ytmapi-rs`, `reqwest` | Low | 1–2 days |
| **Local Library Search** | Missing (only Smart `ArtistContains` & `fold()`) | `src/util.rs`, `src/features/library/smart.rs` | **New mobile need** | Add local filter bar using `util::fold()` | None | Low | 1–2 days |
| **Playlists, Folders, Liked, History** | `Store<Library>` atomic JSON + Dioxus UI | `src/store/library*.rs`, `src/features/library/*.rs` | **High** | Replace folder drag-drop with `"Move to folder"` sheet; 2-col grid | `serde`, `serde_json` | Low | 2–3 days |
| **Smart Playlists & Duplicates** | O(N) rule eval + O(N) bucketed merge + Undo | `src/features/library/{smart,duplicates}.rs` | **High** | Mobile form layout + explicit labels on rule inputs | `serde` | Low | 1–2 days |
| **Local Music & Watched Folders** | `rfd` + `std::fs::read_dir` + `lofty` | `src/backend/{api_local,watched,media_local,local_tags}.rs` | **Medium (SAF)** | Replace `rfd`/`PathBuf` walk with SAF `DocumentFile` / `MediaStore` + FD bridge | `lofty`, JNI/SAF | High | 5–7 days |
| **Tag Editor (MP3/M4A/FLAC)** | `lofty` + atomic `.whytify-tmp` + `win_fs` | `src/backend/tag_editor.rs`, `src/features/tracks/tag_dialog.rs` | **Medium (SAF)** | Write via SAF `ParcelFileDescriptor` (`"rw"`) or temp+copy; drop `win_fs` | `lofty`, JNI/SAF | High | 3–5 days |
| **M3U8 / CSV Export** | `rfd` save dialog + `std::fs::write` | `src/backend/export.rs`, `src/features/library/playlist_page.rs` | **Medium** | Replace `rfd` save dialog with Android `ACTION_CREATE_DOCUMENT` | JNI/SAF | Low | 1 day |
| **Audio Playback & Queue** | WebView `<audio>` + `Queue` state machine | `src/player/{controller,queue*,loader,events,policy}.rs`, `assets/audio.js` | **Replace Engine** | Keep `Queue`/controller state; replace JS `<audio>` with Media3 `ExoPlayer` via JNI | Android `Media3` | **High** | 7–10 days |
| **Background Service, Lock Screen & Headphone Unplug** | `souvlaki` + COM `IMMNotificationClient` | `src/player/{media_keys,device_watch}.rs` | **Replace** | Native Kotlin `MediaSessionService` + `AudioFocus` + `BecomingNoisy` | `Media3`, JNI | Medium | 3–4 days |
| **Mini-Player & Fullscreen Now Playing** | `380x150` window + `FullscreenPlayer` | `src/features/player/{mini,fullscreen,bar}.rs` | **Adapt UI** | Touch `64dp` Mini-Player + swipeable Fullscreen sheet + safe areas | CSS/RSX | Medium | 4–5 days |
| **Audio Effects, EQ & Pitch/Speed** | Web Audio `AudioContext` + `signalsmith-stretch` WASM | `assets/fx*.js`, `src/player/effects.rs`, `src/features/player/effects_*.rs` | **Hard / Partial** | Media3 `PlaybackParameters` (speed/pitch) + `DynamicsProcessing` (EQ, API 28+); Reverb/Drive/independent Pitch-Stretch require native C++/Oboe DSP or WebView-only fallback | Android `DynamicsProcessing` / Oboe | **High** | 5–10 days (basic) / 15+ (full DSP) |
| **ReplayGain / Loudness** | `symphonia` + `ebur128` + `GainNode` | `src/backend/loudness.rs` | **Medium** | Analysis (`symphonia`+`ebur128`) reusable via FD; apply gain in Media3 `Volume`/`AudioProcessor` | `symphonia`, `ebur128` | Medium | 2–3 days |
| **A–B Loop & Sleep Timer** | JS `rAF` loop + Rust `tokio` timer | `src/player/{ab_loop,sleep}.rs`, `assets/ab_loop.js` | **Medium** | Move A–B loop polling to native Media3 player position or Rust timer | `Media3` | Low–Med | 1–2 days |
| **YouTube Streaming** | `innertube.rs` + `ytdlp` fallback | `src/backend/{innertube,media_resolve}.rs` | **High (No `yt-dlp`)** | Remove `ytdlp` fallback; keep `innertube.rs` + loopback proxy or direct Media3 URI | `reqwest`, `axum` | Medium | 2–3 days |
| **SoundCloud Streaming/Search** | `yt-dlp` `scsearch` subprocess | `src/backend/{soundcloud,media_soundcloud}.rs` | **Blocked** | Rewrite without `yt-dlp` (direct HTTP client) or defer | `reqwest` | High | 4–6 days |
| **Radio & Podcasts** | Pure Rust + `proxy_web.rs` ICY strip | `src/backend/{radio,podcasts,proxy_web}.rs`, `src/features/{radio,podcasts}.rs` | **High** | Keep `proxy_web.rs` for ICY strip + IP pinning; feed `127.0.0.1` URL to Media3 | `axum`, `roxmltree` | Low | 2–3 days |
| **Offline Downloads & Export** | `media_download.rs` + `media_export.rs` | `src/backend/{media_download,media_export}.rs` | **High / Med** | Downloads to `filesDir` work as-is; export to public storage uses `MediaStore`/SAF | `reqwest`, SAF | Low–Med | 2 days |
| **Lyrics & Translate** | `lyrics.rs`, `lyrics_ytm.rs`, `translate.rs` | `src/backend/lyrics*.rs`, `src/features/player/lyrics*.rs` | **High** | Render inside Now Playing / Bottom Sheet | `reqwest` | Low | 1–2 days |
| **Scrobbling (ListenBrainz / Last.fm)** | `scrobble.rs` + `keyring` | `src/backend/{scrobble,secrets}.rs`, `src/features/settings/scrobble.rs` | **High (Needs Keystore)** | Replace `keyring` with Android Keystore JNI bridge | `md-5`, Keystore | Low | 1–2 days |
| **Nostr Share & Listen Together** | `share.rs` (`k256`+WS), `listen.rs` | `src/backend/{share,listen}.rs`, `src/features/listen/*` | **High** | Replace desktop clipboard/dialog with Android Share Sheet (`Intent.ACTION_SEND`) | `k256`, `tokio-tungstenite` | Low | 1–2 days |
| **Spotify / Apple / YT Import** | `import*.rs`, `spotify_auth.rs` | `src/backend/{import*,spotify_*}.rs`, `src/features/import/*` | **Medium** | Replace `spotify_auth.rs` `127.0.0.1` listener with Deep Link redirect; remove file drop | `reqwest` | Medium | 2–3 days |
| **Settings, Theme, Backup, Wipe** | `settings/*.rs`, `theme/*`, `backup.rs` | `src/features/settings/*.rs`, `src/store/backup.rs` | **High** | Convert 2-col layout to drill-down list; hide `User CSS`, `Global Hotkeys`, `Discord`; SAF for Backup export/import | `serde_json` | Low | 2–3 days |
| **Global Hotkeys, Tray, Window Chrome, Discord** | `global_hotkeys.rs`, `window.rs`, `discord` | `src/features/shell/{global_hotkeys,window,titlebar}.rs` | **Desktop-Only** | Exclude cleanly via `#[cfg(not(target_os = "android"))]` | None | Low | 1 day |

---

## 8. Architecture Alternatives Comparison

### Options Evaluated
- **Option A — Direct Dioxus Mobile Port Retaining WebView `<audio>` + Web Audio JS Engine:** Run `dioxus` `"mobile"` on Android WebView and keep `assets/audio.js` + `assets/fx.js`, wrapped in an Android Foreground Service.
- **Option B — Dioxus Mobile Frontend + Shared Rust Backend with Native Android Media3/ExoPlayer:** Run `dioxus` `"mobile"` UI + shared Rust `backend/` + `store/` + `player/` queue/state, replacing `assets/audio.js` with a Kotlin `MediaSessionService` (`Media3` / `ExoPlayer`) over JNI. *(Note: Tauri v2 instead of Dioxus Mobile would force rewriting or WASM-compiling the entire Dioxus RSX UI and adding a full IPC serialization layer, offering worse reuse than Dioxus Mobile.)*
- **Option C — Continuing the Independent Flutter Implementation (`C:\Projects\Whytify-mobile`):** Rewrite/port all 33 screens, 56 components, and ~53 backend modules in Dart/Flutter (with or without partial Rust FFI later).

### Comparison Matrix

| Criterion | Option A (Dioxus + WebView `<audio>`) | Option B (Dioxus + Shared Rust + Media3) | Option C (Independent Flutter) |
|---|---|---|---|
| **Code Reuse** | **Highest** (reuses UI, backend, AND `assets/fx.js` DSP) | **Very High** (reuses UI RSX, `store/`, `player/` queue/policy, and ~85% of `backend/` modules) | **Lowest** (UI + state + networking + persistence must be built in Dart unless FFI-wrapped) |
| **Development Effort** | Low–Medium initially, high bug-fixing tail | **Medium** (main work: Media3 JNI bridge, SAF/Keystore bridge, mobile CSS layout) | **High** (full multi-milestone reimplementation of 53 backend modules + 33 screens) |
| **AI Token Consumption** | Lowest | **Low–Medium** (concentrated on Android bridges & responsive CSS) | **Highest** (rewriting/testing entire feature set from scratch) |
| **Feature Parity** | High on DSP/EQ; poor on OS media integration | **High** across catalog, radio, podcasts, library, scrobbling, share; DSP phased | Low initially; months to reach desktop parity |
| **Runtime Performance** | **Poor–Fair** (WebView + WASM STFT + `blur(56px)` GPU/CPU load) | **Good** (native Media3 audio decoding; WebView only renders UI, tunable via `data-low-power`) | **Best** (Skia/Impeller native rendering + native Media3) |
| **Memory Consumption** | **High** (WebView + WASM audio heap + Rust backend) | **Medium–High** (WebView UI + Rust backend + Media3, ~120–200 MB typical) | **Lowest–Medium** (Flutter engine + Media3) |
| **Maintenance** | Hard (fighting Android WebView audio/Doze quirks) | **Good** (single Rust codebase for business logic & UI; thin Kotlin audio/SAF layer) | Split (two completely separate codebases: Rust desktop vs Dart mobile) |
| **Android Reliability** | **Unacceptable** (Doze/background suspension, no `AudioFocus`, fragile A–B `rAF`) | **High** (Media3 `MediaSessionService` is Google's standard Android media stack) | **High** |
| **Future iOS Support** | Poor (iOS `WKWebView` kills background Web Audio aggressively) | **Strong** (`dioxus` `"mobile"` supports iOS `WKWebView` UI; swap `AudioBackend` to `AVPlayer`/`AVAudioEngine`) | **Strong** (Flutter natively targets iOS) |

### Recommendation
**Recommend Option B (Dioxus Mobile UI + Shared Rust Backend + Native Android Media3/ExoPlayer)** — **contingent on passing a minimal 1-week Proof of Concept (PoC)** before committing to the full port.

**Evidence-Based Justification:**
1. Desktop's most complex engineering—InnerTube hedging, SSRF-hardened Radio/Podcasts/Audius/Archive clients, atomic versioned JSON stores, `PlayTracker`/`ScrobbleTracker`, O(N) duplicate merge, `Queue` state machine, and 15-locale i18n—is already written in pure Rust and directly reusable.
2. Option A fails Android reliability requirements because Android WebView suspends JS timers and lacks native `AudioFocus`, `MediaSession`, and `ACTION_AUDIO_BECOMING_NOISY`.
3. Option C (Flutter) throws away ~53 backend modules, 15 locales, and 33 screens of working Rust logic, maximizing development time and AI token usage.
4. **Why a PoC Gate is Mandatory:** `Cargo.toml` currently targets `dioxus` `0.7` `"desktop"` only. Before migrating screens, we must verify that Dioxus `0.7` `"mobile"` compiles cleanly with `cargo-ndk` + Android Gradle (API 26+), renders `tools/tailwind.css` smoothly on a real Android phone (testing `data-low-power` vs `backdrop-filter`), and cleanly bridges `Media3` audio events back into `PlayerController`.

---

## 9. Licensing and Provenance Requirements

All Android APK/AAB distributions must preserve Whytify's exclusive branding (`com.suyashyadav21.whytify`, Whytify name/icon/wordmark) while complying with every inherited and third-party licence:
1. **Inherited Code (`LICENSE` & `NOTICE.md`):**
   - Retain **MIT License** with both `Copyright (c) 2026 meganek31` (`LICENSE:3`) and `Copyright (c) 2026 Suyash Yadav` (`LICENSE:4`), plus `NOTICE.md` crediting derivation from OpenWave (`https://github.com/bebeyat/openwave`, MIT). No OpenWave branding is required in the main UI, only in About / Legal Notices and package notices.
2. **Bundled Fonts, Icons & Assets (`THIRD_PARTY_NOTICES.md`):**
   - `Inter` & `Plus Jakarta Sans` (**OFL-1.1**), `Lucide` icons (**ISC** + Feather **MIT**), `flag-icons` (**MIT**), `Tailwind CSS` (**MIT**), and `Signalsmith Stretch` (**MIT**, if retained; omit if removed with Web Audio).
3. **Rust & Android Dependencies:**
   - Regenerate `THIRD_PARTY_NOTICES.md` specifically for Android target triples (`aarch64-linux-android`, etc.) so Windows-only crates (`windows-*`, `webview2-com-*`, `winresource`) are excluded and Android crates (`jni`, `ndk-context`) plus Kotlin **AndroidX Media3** (**Apache-2.0**) are included.
   - **MPL-2.0 (`symphonia` 0.6.1 + subcrates):** File-level weak copyleft; unmodified use is compatible with an MIT app, provided the MPL-2.0 notice and source pointer are included in About / Open-Source Licences.
   - **Permissive Non-MIT/Apache Crates:** `webpki-roots` (`CDLA-Permissive-2.0`), `ring` (`Apache-2.0 AND ISC`), `rustls-webpki` (`ISC`), `encoding_rs` (`BSD-3-Clause`), `icu_*` (`Unicode-3.0`), `zlib-rs` (`Zlib`).

---

## 10. Blockers, Uncertainties & Milestone-Based Migration Roadmap

### Key Blockers & Uncertainties
1. **Dioxus 0.7 Android Build Tooling:** `dioxus` `0.7` `"mobile"` Gradle/NDK template compatibility with `ring` 0.17 / `aws-lc-sys` / `symphonia` on Windows host cross-compilation is unverified until the PoC compiles.
2. **SoundCloud `yt-dlp` Dependency:** Must be rewritten in pure Rust or temporarily disabled on Android.
3. **Android WebView Blur Performance:** `blur(56px)` + `backdrop-filter: blur(24px)` may require defaulting Android to `data-low-power` or reduced blur radii on mid-range GPUs.
4. **Media3 Feature Parity Gap for Advanced DSP:** Independent Pitch/Speed (`signalsmith-stretch`), 8-band PEQ, Drive, and Reverb have no 1:1 built-in `ExoPlayer` equivalent without custom `AudioProcessor` / Oboe work.

### Proposed Milestone Roadmap

- **Milestone 0 — Minimal Architecture PoC (Gate, ~3–5 days):**
  - Create Android `com.suyashyadav21.whytify` shell (`minSdk 26`) with Dioxus `0.7` `"mobile"`.
  - Pass `Context.getFilesDir()` to Rust `data_dir()`.
  - Implement a minimal Kotlin `MediaSessionService` (`Media3`/`ExoPlayer`) playing one local URI + lock-screen notification + `AudioBecomingNoisy`, controlled via JNI from `PlayerController`.
  - Benchmark scrolling & `backdrop-filter` vs `data-low-power` on a physical Android device.
- **Milestone 1 — Core Platform & Native Audio Parity (~1.5–2 weeks):**
  - Complete `AudioBackend` abstraction decoupling `PlayerController` from `assets/audio.js`.
  - Wire full `Media3` queue/seek/speed/state/error/position callbacks, Android `AudioFocus`, `OnBackPressedCallback`, and `AndroidKeystore` (`secrets.rs`).
- **Milestone 2 — Mobile Responsive Shell & Core Screens (~1.5–2 weeks):**
  - Replace desktop `Sidebar`/`Titlebar`/`PlayerBar` with `64dp` Bottom Nav, `64dp` Mini-Player, Safe Areas (`env(safe-area-inset-*)`), Modal Bottom Sheets (`ContextMenu`, `Queue`, `Sleep`), and touch-friendly Fullscreen Now Playing.
- **Milestone 3 — Local Library, SAF & MediaStore (~1–1.5 weeks):**
  - Implement SAF `ACTION_OPEN_DOCUMENT_TREE` + persisted URI permissions + `ParcelFileDescriptor` bridging for `lofty`, `symphonia` ReplayGain analysis, and `MediaStore` scanning/export.
- **Milestone 4 — Streaming, Radio, Podcasts & Integrations (~1–1.5 weeks):**
  - Enable YouTube (`innertube.rs`), Audius/Jamendo/Archive, Radio (`proxy_web.rs` ICY stripping), Podcasts, Lyrics, Scrobbling, Nostr Share (`Intent.ACTION_SEND`), and Spotify Deep-Link OAuth. Decide SoundCloud replacement vs deferral.
- **Milestone 5 — Hardening, Accessibility, Notices & Signed Release (~1 week):**
  - TalkBack audit (`>= 48dp` targets), `200%` font-scale check, Android-target `THIRD_PARTY_NOTICES.md`, ProGuard/R8 rules, and signed AAB/APK verification on physical Android devices (API 26–35).
