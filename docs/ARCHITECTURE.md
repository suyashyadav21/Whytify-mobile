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
   - Android: Context.getFilesDir()/whytify via ndk_context + JNI (backend cache beneath it)
```

## Platform Boundaries

| Area | Desktop (`not(target_os = "android")`) | Android (`target_os = "android"`) |
|---|---|---|
| Window & Shell | `dioxus-desktop` (`Shell` in `src/features/shell/`) | `dioxus-mobile` (`MainActivity` = `dev.dioxus.main.MainActivity`; `Shell` mounts the persistent `MobileShell` at `/`) |
| Audio Playback | Hidden `<audio>` + Web Audio FX (`assets/audio.js`) | `src/android.rs` -> `WhytifyAudioBridge.kt` -> `WhytifyMediaService.kt` (`MediaSessionService` + `ExoPlayer` with `handleAudioFocus = true`, `handleAudioBecomingNoisy = true`) |
| Local / SAF Files | Native filesystem paths + `rfd` + `lofty` | Storage Access Framework (`SafPickerActivity.kt` with `ACTION_OPEN_DOCUMENT` + `takePersistableUriPermission`), `track_id -> content://` persisted in `android-uris.json` |
| JS Evaluation | `document::eval` (WebView2 `ExecuteScript`) | `ui::dom::Update` -> JSON -> JNI `applyDom` -> packaged fixed DOM dispatcher; restricted to the Dioxus document, with unchanged CSP |
| Slider Touch Input | Pointer events + `get_client_rect()` | Native `<input type="range">` overlay inside `src/ui/slider.rs` |
| Shared Playback Core | `CoreCell(OnceLock<Mutex<Core>>)` in production and tests | Same `OnceLock<Mutex<Core>>` (safe across Tokio/Dioxus threads) |
| TLS Roots | OS / native roots | `webpki-roots` in `src/android.rs::rustls_client_config()` |
| Desktop-only Features | `souvlaki` SMTC, `global-hotkey`, `tray-icon`, Win32 MMDevice watcher, `yt-dlp` | Gated out cleanly with `#[cfg(not(target_os = "android"))]` |

## R4 Android local library data flow

- `LocalLibraryScanner.kt` queries MediaStore on Android 13+ after the user grants `READ_MEDIA_AUDIO`. It also scans user-selected `ACTION_OPEN_DOCUMENT` files and `ACTION_OPEN_DOCUMENT_TREE` folders using persisted read URI grants. On API 26–32, discovery is SAF-only: the repository's storage policy prohibits `READ_EXTERNAL_STORAGE`, so no broad legacy permission is requested. No `MANAGE_EXTERNAL_STORAGE` permission is requested.
- Scanning and `MediaMetadataRetriever` tag/artwork reads run on a named background thread, not the UI or playback actor. Recursive SAF traversal is bounded to depth 12, 50,000 document entries and 5,000 audio tracks. Item batches are sent to Rust eight at a time; Rust parses artwork and metadata with `spawn_blocking`, and the actor applies one completed library update and one URI-map write per scan.
- Content URIs remain content URIs from ContentResolver through `android-uris.json` to the existing Media3 loader. The app never derives filesystem paths or copies audio into private storage. IDs are SHA-256-derived from the exact content URI, deduplicating repeated discovery of that URI without merging different URI sources.
- Existing `Track`, likes, history, playlists, queue and Media3 session remain shared. Android-only `LocalTrackDetails` stores source group, genre, track number, year, folder, size, modification time and source separately from the shared track/playlist format. Library schema v7 migrates older files with no Android details. Successfully scanned source groups alone are reconciled; a denied MediaStore permission or incomplete SAF scan cannot mark unrelated tracks missing.
- Embedded artwork is downsized to at most 320 px and a bounded Base64 payload before IPC. The existing Rust cover cache prunes old generated covers at its fixed limit. Metadata cache writes are batched and capped at 5,000 URI records.
- The scanner recognizes MP3, FLAC, WAV, AAC, M4A, OGG and Opus extensions, plus provider MIME types beginning `audio/`. This is discovery filtering, not a physical-device playback certification. Local URI playback format verification is pending the R4 device session. Android API 26–32, provider-specific SAF behavior, large libraries, revoked grants, and corrupted/missing media also require physical verification.
- R4 adds no network requests. Local metadata and scan results remain in app-private data; selected audio stays at its original URI and is never uploaded by the scanner.

## Key Files

- `src/main.rs`: Desktop `window_config` vs Android `dioxus::LaunchBuilder::mobile()`.
- `src/app.rs`: Global CSS (`MAIN_CSS`, `FONTS_CSS`), strict `CSP`, `use_theme_sync`, `use_ambient_theme`, `use_custom_style`, `Router::<Route>`, `ToastHost`.
- `src/android.rs`: JNI bridge (`files_dir`, `cache_dir`, `init_event_channel`, `apply_dom`, `media3_*`, `pick_saf_audio`, `rustls_client_config`).
- `src/features/mobile.rs` and `src/features/player/mobile.rs`: Android navigation shell, responsive primary navigation, projected mini-player, and touch-first Now Playing surface. All playback controls dispatch through the existing player controller/runtime boundary.
- `android/src/main/kotlin/com/suyashyadav21/whytify/poc/`:
  - `WhytifyAudioBridge.kt`: `MediaController` lifecycle, `Player.Listener`, 250 ms position ticker, scoped `applyDom`.
  - `WhytifyMediaService.kt`: `MediaSessionService` + `ExoPlayer` foreground service + notification `PendingIntent`.
  - `SafPickerActivity.kt`: playback/file/folder pickers, API 33+ audio permission flow, and persisted URI grants.
  - `LocalLibraryScanner.kt`: bounded MediaStore/SAF scan, metadata/artwork extraction, and chunked JNI transfer.
- `scripts/build-android.ps1`: Runs `dx build --android --target aarch64-linux-android`, copies Kotlin sources & `res/raw` fixtures, patches `AndroidManifest.xml`, and runs `gradlew.bat assembleDebug`.

## R2.1 ownership and synchronization

- Shared Rust owns models, persistence, business rules, logical queue selection, load generations and controller decisions. `QUEUE`/`STATUS`/position signals are UI projections; they are not a second native player. Existing desktop audio and media-key adapters remain platform-gated.
- `CoreCell` uses the same OnceLock/Mutex implementation in production and unit tests. Closures update bookkeeping only and return values before any JNI, engine call, signal notification, callback or async wait. Recursive acquisition fails immediately rather than hanging. A poisoned lock resets transient bookkeeping, advances generation/request tickets and invalidates in-flight work; subsequent explicit playback reloads the source.
- Media3 alone owns the actual loaded item, transport state, position, AudioFocus and native MediaSession execution. Kotlin runs every controller operation/listener/ticker on the main application looper. No native queue is maintained; the PoC loads one item selected by Rust. Complete queue integration remains R2.2.
- Core.loaded records that a load was handed to the engine, not proof of native readiness. A load carries Rust's generation, also stored in the MediaItem ID. JNI command return means queued, not acknowledged playback. State/position/error callbacks provide observed native results. Kotlin assigns monotonically increasing event sequence numbers on its looper. JNI validates input and only enqueues data; it never touches Dioxus signals or the controller.
- The single Rust event consumer rejects stale generations, duplicate/reordered sequence numbers and repeated completion. Duration is scoped to a generation. Position may move backwards after a valid seek. Within-generation transport ordering follows the native looper; these sequence numbers are event ordering, not per-command acknowledgement IDs.
- Pending load/play/pause/seek intent survives asynchronous connection. Stop cancels pending work, unregisters listeners, releases the controller future and stops polling. Disconnect clears stale handles and attempts one reconnect; a missing native player is recovered paused from the last observed snapshot. A surviving service is queried without replacing its item. Foreground activity/channel startup can retry a failed connection.
- Application lifecycle callbacks keep only a weak reference to the current MainActivity. Activity destruction clears that reference while the application-context controller and service continue background playback. The bridge requests a snapshot on foreground resume. R2.1.2 supplies the pinned native-host detach/reattach path described below. Activity recreation and a controlled real service loss are verified on SM-A176B/API 37; durable process-death queue restoration is not implemented here.
- JNI calls use local reference frames, a process-wide global bridge-class reference, and scoped thread attachment. Tao owns a process-lifetime Application GlobalRef for ndk_context; callers borrow that application context, never an Activity pointer. Java exceptions from outbound calls are cleared; failed connection commands surface through native error callbacks rather than an assumed acknowledgement.

## Native DOM trust boundary

There is no generic native `evalJs`/Rust `eval_js` entry point. `ui::dom::Update` exposes theme, blur preset, vetted palette, customization/CSS text, and pointer capture operations. Payloads are JSON strings passed to `android/src/main/assets/whytify-dom.js`, a fixed packaged dispatcher. Dynamic CSS uses `textContent`; IDs use DOM lookup; metadata, lyrics and playback URLs never become source. Cover URLs retain the existing backend allowlist. Native code accepts only known operations and the exact packaged `http(s)://dioxus.index.html` host without custom ports/user info. It does not expose `addJavascriptInterface`. CSP is unchanged; no unsafe-eval exception is added. Other inherited Dioxus DOM helpers remain outside this native bridge.

Media3 lifecycle API references: https://developer.android.com/reference/androidx/media3/session/MediaController.Listener and https://developer.android.com/reference/androidx/media3/session/MediaController.Builder . Signatures were also checked by compiling against pinned Media3 1.5.1.

## R2.1.2 native host lifetime

The approved host patch retains Tao 0.34.8, Wry 0.53.5 and Dioxus 0.7.10.
Four repository-owned Cargo patches are documented in [NATIVE_HOST_PATCHES.md](NATIVE_HOST_PATCHES.md).
The ndk-context 0.1.1 initialization assertion remains intact and its crate is unchanged.

- **Process:** one owned Application GlobalRef, JavaVM, native main/event loop,
  Tokio runtime, VirtualDom, edit server and application-context MediaController.
  Tao initializes ndk_context and starts native main only on the first Activity.
  Asset loading uses the owned Application context for the entire process.
- **Attachment:** each Activity receives a monotonically increasing generation and
  a fresh WebView/WebChromeClient. Tao tracks current Activity identity weakly;
  window-manager references are cloned under a mutex and used after releasing it.
  Activity destruction does not destroy the process runtime or Media3 service.
- **Disposal:** Wry detaches synchronously on Android's main looper, removes the
  IPC interface and parent view, stops/destroys the WebView, clears the chrome
  client and eval callbacks, and releases its Activity/view GlobalRefs. Its pipe
  stores only Application context while detached. A late destroy from an older
  Activity cannot detach its replacement. No Activity is permanently retained.
- **Reattachment:** cached native view configuration creates the new WebView.
  The initial packaged navigation is permitted once per attachment. Serving the
  new index retires the old edit socket and discards old document mutations.
  Initialize remounts the existing Dioxus tree into the empty renderer using the
  existing suspense detach/create machinery; component hooks, tasks, callbacks
  and scopes survive. It does not repeatedly call the initial VirtualDom rebuild.
- **Callbacks:** Java view/client/IPC callbacks reject retired generations. Native
  request/IPC origins carry their attachment generation; queued Dioxus IPC and
  synchronous DOM events check it again before dispatch. Edit-socket cleanup uses
  connection identity so an old worker cannot overwrite a replacement socket.
  Wry callback-registry locks and UI pipe borrows are released before callbacks/JNI.
  `AssetHandlerRegistry` (`Rc<RefCell<...>>` and `Callback`) remains exclusively on
  the runtime thread; request workers check a `Send`/`Sync` name index and dispatch
  custom asset requests via `UserWindowEvent::AssetRequest` with `503`/`410` guards.
  Browser-edit mutation uses the existing Android runtime synchronization.
- **Playback:** Rust (`controller`, `queue`, `session`, `loader`) owns logical queue, shuffle, repeat, and track-advancement decisions; Media3 owns player execution and `MediaSession`. `WhytifyMediaService` wraps `ExoPlayer` in a `ForwardingPlayer` whose `canSeekNext`/`canSeekPrev` capabilities are synced from `commit_queue`, routing notification/headset `Next`/`Previous` and cold-restored `Play` commands back to Rust via `WhytifyAudioBridge.nativeOnTransport`. `media3_load` syncs title, artist, album, and validated artwork URI. `onActivityStopped` and `seek_to` persist queue/position state so cold restarts restore `Idle` without auto-playing.
  The current Activity is explicitly registered through a weak reference. The controller remains connected across UI recreation and sends its observed snapshot to the recreated UI. Scoped JSON appearance operations are replayed after page load. A real service/session loss performs one delayed reconnect and restores the last observed item/position paused. User play resumes the replacement service.
- **Termination:** normal Activity exit may leave the process available for
  reattachment. Genuine process death releases process resources through Android;
  the next cold start creates a new runtime. No SIGABRT/JNI error suppression,
  configuration-change override, AudioFocus change or CSP relaxation is used.

## R2.3.2 independent playback runtime (Android)

- **State ownership:** `src/player/state.rs` defines `PlaybackState`, `PlaybackSnapshot`, `UiEffect`, `Status`, `NowPlaying`, and `Core`. Authoritative queue, transport status, position, duration, volume, mute, A-B loop, and tracker state live inside `PlaybackActor` (`src/player/runtime.rs`), not in Dioxus `GlobalSignal`s.
- **Dedicated actor thread:** `android_runtime()` starts a single process-wide `whytify-playback` OS thread running a `current_thread` Tokio runtime (`OnceLock<PlaybackHandle>`). It subscribes once to `crate::android::init_event_channel()`, restores the persisted session in `Idle` state on startup, and runs `load_task`, `schedule_persist`, radio prefetch/end-of-queue lookup, and `EventOrder` filtering independently of Dioxus `VirtualDom` scheduling or `Activity` visibility.
- **UI projections & commands:** `src/player/controller.rs`, `src/player/queue_edit.rs`, `src/player/radio.rs`, and `src/player/session.rs` dispatch `PlaybackCommand` messages to `android_runtime()` on Android (desktop keeps its existing `document::eval` UI-thread path). `PlayerRoot` (`src/features/player/mod.rs`) calls `crate::android::media3_connect()` without replacing `EVENT_TX` and applies `watch::Receiver<PlaybackSnapshot>` updates (`apply_snapshot`) and `UiEffect`s (`apply_ui_effect`) exclusively on the Dioxus UI thread.
- **Media3 boundary:** Media3 remains responsible for actual playback, `WAKE_MODE_LOCAL`, `AudioFocus`, and `MediaSession` execution; Kotlin assigns monotonic sequence numbers and never maintains a second authoritative queue.

## R2.3 acceptance (SM-A176B, API 37)

- The development-signed ARM64 release APK passed a 675-second screen-off Repeat All run across all three fixture tracks, with sampled native playback continuously `PLAYING` through multiple queue wraps.
- Foreground re-entry synchronized the playing track and queue snapshot. A paused cold session restored the selected fixture, queue index, position (about 6.4 s saved / 6 s displayed), Repeat All and shuffle state in Idle without autoplay.
- `ExoPlayer:WakeLockManager` was acquired during playback and released on pause, Stop and player/process release. No extra transition wake lock is used. The device's stay-awake setting was disabled during the screen-off test and restored afterward.
- This device result covers the release PoC on SM-A176B/API 37. API 26-36 runtime coverage and the JDK 25.0.3 lint task remain deferred to R7.

The existing singleTask launcher behavior remains, but is not the recreation fix.

## R3 mobile UI adaptation (complete)

- Android `Shell` mounts `MobileShell` with Home, Search, Library, and More navigation, a tablet navigation rail, safe-area-aware bottom navigation, and a persistent player surface. Existing Home, Search, Library, Settings, Stats, Radio, and Podcasts routes remain the source of screen data. Shared mobile tokens govern page/section typography, gutters, section gaps, artwork sizing, mini-player sizing, touch targets, and mobile-only Settings layout.
- The Android mini-player and Now Playing surface consume the UI projections produced by `PlayerRoot`; transport, seek, queue, shuffle, and repeat mutations continue through the single authoritative playback actor. Queue edits and clear confirmation reuse the existing queue model.
- Existing appearance settings and design tokens remain authoritative for Gece, Kağıt, System, accent presets, custom colors, and artwork-derived accents. The native bridge applies system-bar appearance only after validating the packaged Dioxus origin. Mobile glass blur is capped at 12 px and the ambient backdrop at 20 px, with an opaque low-power fallback and reduced-motion handling.
- Android Back has one `OnBackPressedCallback` in `MainActivity`. The bridge checks the active packaged WebView and shell capability, then dispatches one click to the shell's hidden Back control. The shell closes its top overlay before popping app-maintained mobile route history. Search query replacements are coalesced as one page because the Dioxus router's changing `q` parameter had been recorded as separate Search history entries. The keyboard consumes Back first through Android IME behavior; WebView URL history is not used.
- The original native bridge expected a `window.__owAndroidBack` hook that the mobile shell did not provide. This was replaced with the origin-checked WebView dispatch above. The reported Search-to-Library/Liked behavior was expected: Library/Liked was the previous route in app-maintained history, and one hardware Back event returned exactly one route. Device checks covered Home → Search → Home, Library/Liked → Search → Library/Liked, More → Settings → Appearance → Settings → More, keyboard dismissal, and Now Playing/Queue dismissal. A focused tab-history regression test protects this behavior.
- Physical checks, simulated viewport coverage, measured frame results, APK information, and remaining non-blocking coverage limits are recorded in `PROJECT_STATUS.md`. The reviewer approved the final screenshots and R3 is closed.
- Final polish keeps the playback actor and authoritative queue unchanged. Home mix identity is based on track membership; Search history is committed only for an explicit query selection/submission after non-empty results. Android Appearance owns theme, accent, and low-power controls; desktop-only tray/sidebar/player-bar settings are not rendered on Android. Now Playing exposes the existing like, lyrics, and queue actions.
Both true Activity.recreate() and the original create-before-destroy task replacement
were tested. Root-cause evidence and acceptance results are in
[R2_1_1_ACTIVITY_INVESTIGATION.md](R2_1_1_ACTIVITY_INVESTIGATION.md).
