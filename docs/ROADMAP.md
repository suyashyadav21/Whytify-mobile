# Whytify Mobile – Roadmap

## Phase R1 – Architecture Proof of Concept (Completed)
- Minimal ARM64 Dioxus 0.7 Mobile build with desktop-only dependencies gated.
- Native Media3 `MediaSessionService` + Kotlin/JNI bridge.
- SAF audio picker (`SafPickerActivity`) and app-private storage (`ndk_context`).
- Physical device benchmarks on `SM_A176B` (Low-Power mode selected as provisional default).

## Phase R1.1 – Stabilization (Completed)
- Resolved thread-local `Core` mismatch and `POSITION.peek()` borrow panic in playback events.
- Fixed CSP-safe JS evaluation (`WhytifyAudioBridge.evalJs`) for runtime Dark/Light theme, 7 accent presets, and low-power switching.
- Fixed Android touch slider seeking (`<input type="range">` overlay) and persisted SAF URI mapping (`android-uris.json`).
- Verified MediaSession notification, lock-screen dispatch, SAF restart persistence, and >= 5-minute background playback on `SM_A176B`.

## Phase M0 – Independent Repository Migration (Completed)
- Migrated validated `df55687` source tree into independent `Whytify-mobile` repository (`main`).
- Preserved licenses, provenance, and Cloudroom handoff documentation.

## Phase R2 – Platform Architecture & Native Playback Integration (Completed)
- Hardened the native playback lifecycle and event ordering, scoped Android DOM/JNI operations, and integrated the Rust playback actor with Media3.
- R2.3 physical acceptance passed on SM-A176B/API 37, including 675-second screen-off playback, Repeat All cycles, paused cold restoration without autoplay, and wake-lock release checks. See `docs/PROJECT_STATUS.md`.

## Phase R3 – Mobile UI/UX Adaptation (Completed)
- The Android shell, Home/Search/Library/More, actor-backed playback UI, queue interactions, mobile Settings, and shared mobile design refinements are implemented.
- Automated checks, the batched SM-A176B/API 37 device session, and final Back-route verification are recorded in `docs/PROJECT_STATUS.md`; the measured comparable sample reached 5.52% jank at 90 Hz.
- The reviewer approved the final screenshots under `target/r3-evidence/final-review/`. TalkBack and a forced unavailable-recommendations state remain unverified; neither blocks R3 closure.

## Phase R4 – Android local music library (conditionally closed 2026-12-22)
- Reuses the desktop local metadata/tag, artwork, library persistence, playlist, search, and track-list models.
- Android MediaStore discovery (Android 13+), SAF file/folder selection and recursive traversal, stable content-URI IDs, bounded metadata/artwork caching, local search/browse, persistence/reconciliation, and actor-backed Media3 URI playback are implemented.
- Latest source automated verification before the 2026-12-20 Release package passed: formatting, Clippy, 464 Rust tests (0 failed, 7 ignored), DOM/security (2/2), native-host verification (314 files), and CSS generation. The current Release APK and user-reported successful SAF import are recorded in `docs/PROJECT_STATUS.md`; R4 remains paused with the remaining checks explicitly deferred, not passed.

Latest user-reported Release test (2026-12-20) imported the isolated SAF folder successfully; scan completion, toast dismissal, and UI responsiveness passed with no freeze. The earlier intermittent freeze remains unreproduced with root cause unconfirmed. R4 is paused at the user's request; codec, missing-media, screen-off Repeat All, isolated SAF revoke/regrant, queue/settings restoration, and cleanup are deferred, not passed. See `docs/PROJECT_STATUS.md` and the R4 resume checklist.

## Phase R5 – Online Music Sources & Streaming (conditionally closed 2026-12-22; manual acceptance 23 passed / 0 failed / 3 deferred)
- **R5.1:** Bounded `ytm_client`/`catalog_discover` timeouts; Android gating for `yt-dlp` fallback, SoundCloud tab/fallback, `DiscordCard`, `SpotifyCard`, and `EngineRow`.
- **R5.2:** Opt-in Audius, Jamendo, and Internet Archive audit; `SoundCloud` removed from Android `ProviderHealth`; NAT64/6to4 IPv6 SSRF fix unified in `audius::is_public_ip` / `radio::is_public_ip`.
- **R5.3:** Mobile `NowPlaying` ICY `StreamTitle` + `LIVE` pill + radio heart labels; dead Android OPML buttons hidden; CSP-safe loopback podcast covers verified.
- **R5.4 / R5.5:** Disposable cache separation (`api::cache_dir()` + atomic idempotent migration keeping `downloads/` persistent), native Android share sheet with strict `share::is_allowed_share_link()` allowlist, and Release build verified (`B56E5E30...`).
- **Acceptance (2026-12-22):** Manual R5 physical acceptance **`23 passed, 0 failed, 3 skipped`** (Audius, Internet Archive, Jamendo **user-deferred, not passed**). Post-test ADB logcat/settings/cleanup/lock pass pending phone reconnect. See `docs/R4_R5_DEVICE_ACCEPTANCE.md`.

## Phase R6 – Advanced Audio & DSP (conditionally closed 2026-12-22; 474 host tests / 18 manual pass; gapless deferred)
- **R6.1 (`a40003a`):** Media3 speed (`0.5×–2.0×`), pitch (`-12..+12` st), ReplayGain scalar gain (unity ceiling documented), `FxButton` on mobile `NowPlaying`, unsupported FX UI hidden on Android.
- **R6.2 (`1b1c0b6`):** 10-band log-frequency EQ interpolation, relative Bass Boost mapping, lazy `audiofx.Equalizer`/`BassBoost` in `WhytifyMediaService.kt` with graceful fallback.
- **R6.3 (`40acee3`):** Guarded single-lookahead gapless primitive (`LookaheadGuard` + `setNextItem`/`clearNextItem`; safe single-item fallback active, functional gapless **deferred**).
- **R6.4 (`b1d1056`, 2026-12-22):** Dev-signed ARM64 Release APK (`EA5CEAF5...`) passed **`18/18`** manual listening checks on `SM_A176B` / API 37 with zero crashes/ANRs/panics/audiofx warnings. See `docs/PROJECT_STATUS.md`.

## Phase R7 – Release Hardening & R7.3B UI/UX Refinement (In Progress)
- **R7.3:** Guarded API 30 `getCurrentWindowMetrics()` in `vendor/tao-0.34.8` with API 26–29 fallback (`ec29bf5`).
- **R7.3B:** Fixed Search & History mobile track rows, Library `+ Add` menu & empty state, compact `On this device` toolbar, pill toggle switch, Appearance selector overflow, Android Playback/About wording, header logo, adaptive mini-player (`Like`/`Previous`/`Play`/`Next`), high-res artwork with thumbnail fallback, and compositor-friendly transitions. Physical device & lint verification pending.
- **R7.5A:** Backup & Restore v2 schema, crash-safe `.backup-tx/` transactional restore, Android SAF streaming, and preview UI implemented offline; transitional PoC Release APK & device verification pending.
- **R7.5B / R7.6 / R7.7:** Production app ID cutover (`com.suyashyadav21.whytify`, `1.0.0`, `versionCode=1`), offline signing key, consolidated device acceptance, and release prep not started.
- **R7.3C:** Device-driven menu, player, logo, layout, switch and motion corrections implemented and host checked; synthetic browser geometry is not physical acceptance. Await review before another APK build and phone verification. See `PROJECT_STATUS.md`.
- **R7.3D:** Doze `dozable` DNS block diagnosed from `53e869f` device logs. Dynamic wake-mode, `onMediaItemTransition`, bounded artwork cache lookup, transient-network pause-in-place, friendly error translation, suspend-aware wrapping toasts, Settings > Playback battery optimization status/shortcut, and visual refinements implemented and host-verified (`492` Rust tests, `clippy`, `fmt`, `css` PASS). Intermittent stale UI freeze remains unresolved. Consolidated APK build and device verification pending approval.
- **R7.3E:** Fixed `SeekRow` timestamp alignment, removed duplicate `NowPlaying` error `Banner`, added category-based toast deduplication & high-contrast dark Now Playing toast styling, wired notification tap → Now Playing (warm + cold), and wired event-driven `ConnectivityManager` single-retry recovery (`nativeOnTransport` `1..=6`). Host checks PASS (`493` Rust tests).
- **R7.3F:** Live R7.3E failure capture proved both bugs: fixed `WhytifyAudioBridge` `setNextItem`/`clearNextItem` deleting the active item after transition (`pruneCompletedItems` + `removeFutureItems`), added 1 s reconciliation + auto-rearm to `PlayerRoot`'s snapshot consumer (`src/features/player/mod.rs`), and added 7 diagnostic markers. Host checks PASS (`497/0/7 ignored`). Consolidated diagnostic APK (`7bbad01`) installed and smoke-verified.
- **R7.3G:** Live R7.3F freeze evidence captured (`target/r7-evidence/r7-3g-live-freeze/`); fixed synchronous `SNAPSHOT_FOREGROUND` restore (`runtime.rs`), fixed `vendor/dioxus-desktop-0.7.10/src/edits.rs` WebSocket error fallthrough & unacked `Pending` deadlock risk, added bounded `R7DiagHost` + `ui_settings_nav` markers, and implemented **Stop playback when app is closed** (`onTaskRemoved`, default enabled, `SharedPreferences` + `action = 7`). APK build and device verification pending approval; Bluetooth FX issue remains open.
