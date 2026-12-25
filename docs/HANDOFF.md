# Cloudroom / Agent-Independent Handoff

## Identity and scope
- Repository: Whytify-mobile, https://github.com/suyashyadav21/Whytify-mobile.git, branch main.
- Provenance: desktop a4d9b85 -> validated Android df55687 -> independent M0 baseline bc5ebdea20ed34c094060d326d9226c99c6a64e5. Preserve LICENSE, NOTICE.md and THIRD_PARTY_NOTICES.md.
- PoC ID remains com.suyashyadav21.whytify.poc (Whytify PoC). No production cutover, pushes, tags, publications, or dependency upgrades.
- R2.1, R2.1.2, R2.1.3 (native-host memory-safety fix), R2.2 (production playback & queue integration), R2.3, R2.3.1, R2.3.2, and R3 are complete and accepted (**PASS**). R4 implementation, automated verification and release packaging are complete; physical-device acceptance remains pending.

## Current contracts
- Read AGENTS.md, PROJECT_STATUS.md, ARCHITECTURE.md and BUILD.md before changing code.
- Rust owns logical queue/controller decisions; Media3 owns actual playback/session execution. JNI command return means queued, while sequenced native events report observed state. Native callbacks only enqueue data; Dioxus's consumer applies current-generation ordered observations.
- CoreCell uses the same OnceLock/Mutex implementation in production/tests. Do not hold it across JNI, external callbacks, signals or awaits. Recursive access fails immediately; poisoned state is reset with generation invalidation.
- Generic evalJs/eval_js APIs are removed. Use ui::dom::Update for appearance/DOM changes; the Android bridge accepts JSON for a fixed packaged dispatcher. Keep CSP unchanged. Do not concatenate metadata, URLs, lyrics or user input into source. The dispatcher is copied by scripts/build-android.ps1.
- Kotlin controller work/listeners/ticker use the main looper. Pending load/play/pause/seek survives async connection; stop disposes listeners/future; disconnect attempts one recovery. Activity references are weak, application context owns the controller. This foundation is not verified service/process-death recovery.
- The build overlay sets MainActivity singleTask to prevent duplicate native runtimes on normal re-entry; R2.1.2 supplies the pinned native-host detach/reattach path (`docs/NATIVE_HOST_PATCHES.md`) for true Activity destruction/recreation and controlled service-loss recovery.
- Android data is Context.getFilesDir()/whytify (development WHYTIFY_DATA_DIR override retained). Backend caches currently live under that root; getCacheDir helper exists but is not used by them. SAF read grants and android-uris.json persist. Android scrobbling secret writes fail explicitly; no Keystore support is implemented.

## Verification and blocker
- Existing MSVC developer shell works; see BUILD.md. No tool installation needed.
- `python scripts/verify-native-host.py` PASS (314 files verified against `patches/native-host/sources.json`, no registry edits).
- Final R3 verification and release artifact details are recorded in `PROJECT_STATUS.md`. The reported Search-to-Library/Liked Back result was expected previous-route behavior, not duplicate route history; targeted Back checks passed on SM-A176B/API 37.
- The JDK 25.0.3 `lintVitalAnalyzeRelease` failure remains an R7 issue.
- SM-A176B/API 37 (`node scripts/test-android-lifecycle.cjs` & `node scripts/test-android-queue.cjs`): PASS. Verified 10 consecutive recreations, 3-track queue auto-advance, seek/pause/resume, live queue mutations, `ForwardingPlayer` MediaSession `next`/`previous`/`play` dispatch, shuffle/repeat, service-loss recovery, and cold-restart queue restoration (`Idle`) without auto-play. Bluetooth was disabled during automated scripts and restored in `finally`.
- Pending outside R3: API 26-36 coverage, SAF metadata/revocation, and HTTPS streaming/recovery. Previously accepted headphone and lock-screen paths are not being repeated without a related regression.
- **R7.3D source implementation (2026-12-22, branch `r7-release-hardening`):** Diagnostic evidence (`53e869f`) confirmed Android Doze `dozable` firewall blocked UID `10100` DNS 46 ms after `gen=8` ended while screen was off. Implemented dynamic `WAKE_MODE_NETWORK`/`LOCAL`/`NONE`, `onMediaItemTransition`, bounded artwork cache lookup, `is_transient_network_error` + `friendly_playback_error` (pause-in-place on transient network loss), Settings > Playback battery optimization status/shortcut (`isIgnoringBatteryOptimizations()`, no fake toggle), suspend-aware toast expiry & wrapping, and all R7.3D visual refinements. Intermittent stale UI freeze remains unresolved (`53e869f` diagnostics kept). Host checks PASS (`492/0/7 ignored`); **consolidated APK build (`7afb83f`) is installed on `SM_A176B`, detailed manual acceptance pending**.
- **Bluetooth silent-audio finding (open / unresolved, 2026-12-23):** User reported silent Bluetooth playback on `7afb83f` while other apps played normally; resetting Whytify's sound effects restored audio immediately. Not resolved — if it recurs, capture live `AudioFlinger` state first and isolate Equalizer, Bass Boost, ReplayGain, speed, pitch, native volume, and session attachment across Bluetooth, wired, and speaker outputs.
- **R7.3E source implementation (2026-12-23, branch `r7-release-hardening`):** Fixed `SeekRow` edge alignment, removed duplicate inline `NowPlaying` error `Banner`, added `notice_dedup_key` category merging and high-contrast Now Playing toast placement, wired media notification tap → Now Playing (`action = 5`, warm + cold safe), activated functional next-track preparation (`LookaheadGuard` + `media3_set_next_item` + `EventOrder` staged-gen consumption with `high_water_gen`), and added Doze-exit (`ACTION_DEVICE_IDLE_MODE_CHANGED`) + `onActivityResumed` + `ConnectivityManager` single-retry recovery (`action = 6`). `nativeOnTransport` widened to `1..=6`. Targeted runtime tests PASS (**13/0**; prior full suite `493/0/7 ignored`).
- **R7.3F fixes (2026-12-23, branch `r7-release-hardening`):** Live R7.3E capture (`target/r7-evidence/r7-3e-live-failure/`) proved both bugs: (1) `setNextItem`/`clearNextItem` deleted index `mediaItemCount - 1` (the **playing** `gen=4` item after transition); fixed via `pruneCompletedItems`/`removeFutureItems` in `WhytifyAudioBridge.kt`. (2) `PlayerRoot`'s `rx.changed().await` stopped waking after `rev=5` while clicks & actor stayed alive; added 1 s `tokio::time::timeout` reconciliation + auto-rearm in `src/features/player/mod.rs`. Added 7 sanitized R7.3F diagnostic markers. Host suite PASS (**497/0/7 ignored**). Bluetooth FX silence issue (`258e9c6`) remains open.
- **R7.3G fixes (2026-12-24, branch `r7-release-hardening`):** Live R7.3F freeze evidence (`target/r7-evidence/r7-3g-live-freeze/`) showed UI freeze right after `activity_destroy` + `remount_in_empty_renderer` while WebView JS clicks and `PlaybackActor` stayed alive. Fixed synchronous `set_snapshot_foreground(true)` on `action = 6` (`runtime.rs`), fixed `edits.rs` WebSocket error fallthrough & unacked `Pending` re-queue deadlock, added bounded `R7DiagHost` + `ui_settings_nav` diagnostics, and implemented **Stop playback when app is closed** (`stop_on_task_removed`, default `true`, mirrored to `SharedPreferences`, handled in `WhytifyMediaService.onTaskRemoved` + `action = 7`). **APK build pending approval.**

## Device commands
- MainActivity: dev.dioxus.main.MainActivity. Use `adb shell monkey -p com.suyashyadav21.whytify.poc -c android.intent.category.LAUNCHER 1` for normal launch.
- Wait about 3 seconds after install -r before force-stop/launch. Use shell screencap + adb pull for screenshots; PowerShell binary redirection corrupts PNGs.
- Development remains Rust + Dioxus 0.7 Mobile + Kotlin/JNI + Media3 1.5.1. R3 UI uses the independent playback actor; future iOS work remains separate.

## Local implementation commits
- a317bbe: production playback synchronization and tests.
- e89265a: scoped DOM bridge, native event/lifecycle foundation, singleton Activity build overlay and Rose/Pink fix.
- Documentation is committed separately after these changes. Nothing was pushed.

## Changed file inventory
- Playback: src/player/controller.rs, src/player/engine.rs, src/player/mod.rs, src/player/native_bridge.rs, src/android.rs.
- Native UI boundary: android/src/main/kotlin/com/suyashyadav21/whytify/poc/WhytifyAudioBridge.kt, android/src/main/assets/whytify-dom.js, src/ui/dom.rs.
- Reused DOM consumers/settings: src/ui/mod.rs, src/ui/theme.rs, src/ui/slider.rs, src/theme/mod.rs, src/features/android_poc.rs, src/features/settings/boot.rs, src/features/settings/user_css.rs, src/store/settings.rs.
- R3 mobile UI: src/features/mobile.rs, src/features/player/mobile.rs, src/features/player/queue_list.rs, src/player/queue.rs, src/player/queue_shuffle.rs, src/features/search/page.rs, src/features/settings/mod.rs, tools/tailwind.css, assets/main.css, and origin-gated system-bar styling in WhytifyAudioBridge.kt.
- Scripts: scripts/build-android.ps1, scripts/test-dom.cjs.
- Documentation: docs/ARCHITECTURE.md, docs/BUILD.md, docs/CORE_API.md, docs/PRIVACY.md, docs/PROJECT_STATUS.md, docs/HANDOFF.md.

## R2.1.2 resolution
- Implemented repository-managed Cargo patches in `vendor/` (`tao-0.34.8`, `wry-0.53.5`, `dioxus-desktop-0.7.10`, `dioxus-core-0.7.10`) with review diffs and checksums in `patches/native-host/` and architecture/provenance in `docs/NATIVE_HOST_PATCHES.md` and `docs/ARCHITECTURE.md`.
- Raw acceptance logs/memory dumps are local and gitignored under `target/r212-evidence/`; R2.1.1 raw artifacts remain under `target/r211-evidence/`. Do not commit/upload raw memory dumps. R2.2 is complete.

## R2.3 release verification (PASS; closed 2026-12-16)
- Added release keep rules for `dev.dioxus.main` and `com.suyashyadav21.whytify.poc`. Without them, R8 removes JNI-reflected methods and release startup aborts in `WryActivity_create`. The fixed release APK starts on SM-A176B/API 37; `TEST_*` controls are absent from DEX.
- Build details, APK analysis, the JDK 25.0.3 lint task failure, and API 26-29 `getCurrentWindowMetrics()` guard concern are in `docs/PROJECT_STATUS.md`; reproducible commands are in `docs/BUILD.md`.
- Partial release performance evidence was captured on SM-A176B/API 37: process-cold (OS caches warm) launch median 407 ms (397/407/716), warm launch median 60 ms (45/60/67), main PSS/RSS 189,777/310,248 KiB (with an earlier sample 215,095/326,409), renderer PSS/RSS 69,315/137,512 KiB, and one idle CPU sample at 0%. Initial-render `gfxinfo` had 22 frames / 15 janky; this is not representative scroll timing. Full method and limits are in `docs/PROJECT_STATUS.md`.
- Release ADB touch checks passed for play, pause, resume, seek, next and previous. Cold restore passed: queue/track/position/repeat/shuffle restored in Idle/paused state without autoplay.
- An initial release run stopped at a 20-second fixture boundary. The final R2.3.2 acceptance run below superseded that failure.
- Active main/renderer PSS/RSS samples were 235,138/333,646 and 86,954/155,328 KiB, with one-shot CPU 14.2%/17.8%. While background and playing, samples were 107,742/204,048 and 65,930/135,364 KiB, CPU 14.2%/3.5%. After playback stopped, idle samples were 100,780/197,364 and 58,206/105,432 KiB, CPU 0%/0%. Snapshots only; see `docs/PROJECT_STATUS.md`.
- Physical headphone disconnection and actual lock-screen media button checks were previously accepted and were not repeated because no relevant regression was identified. Shuffle/repeat edge cases are covered by four focused R3 tests. R3 is closed; TalkBack and an unavailable-recommendations state remain non-blocking coverage gaps. HTTPS streaming/recovery (R5), missing media and SAF metadata/revocation (R4), API compatibility and JDK lint (R7), and the debug ZIP gap (low priority) remain deferred.


## R2.3.2 independent playback runtime
- Moved authoritative Android playback/queue state into `src/player/state.rs` (`PlaybackState`, `PlaybackSnapshot`, `UiEffect`) and `src/player/runtime.rs` (`PlaybackActor` on dedicated `whytify-playback` Tokio thread, `OnceLock<PlaybackHandle>`).
- `PlayerRoot` calls `crate::android::media3_connect()` without replacing `EVENT_TX` and applies `PlaybackSnapshot` / `UiEffect` updates exclusively on the Dioxus UI thread. `WhytifyMediaService.kt` retains `C.WAKE_MODE_LOCAL`.
- Verified: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (421 passed, 0 failed, 7 ignored), `node --test scripts/test-dom.cjs` (2/2), `python scripts/verify-native-host.py` (314 files), and dev-signed ARM64 release APK (`18.71 MiB`, `app-release-dev-signed.apk`).
- Final SM-A176B/API 37 acceptance: installed with `adb install -r`; three-track Repeat All played screen-off for 675 seconds, with every 15-second sample still Playing and repeated wraps. Foreground UI synchronized. Paused cold restore returned Fixture 3 at about 6 seconds, queue index 2/3, Repeat All, Idle/paused, without autoplay.
- `ExoPlayer:WakeLockManager` was present while playing and absent after pause, Stop, and force-stop/player release. No crash or ANR was found. Device settings were originally timeout 30000 ms and stay-awake value 15 (enabled); stay-awake was temporarily set to 0 during screen-off testing, then restored to 15.
- R2.3, R2.3.1, R2.3.2, and R3 are closed. JDK 25.0.3 `lintVitalAnalyzeRelease` remains open for R7. No push, tag, publication, or R4 work has begun.

## R3 implementation and acceptance checklist
- [x] Mobile shell, Home/Search/Library/More navigation, back affordance, and tablet rail.
- [x] Existing theme settings and branded visual tokens with mobile blur/fallback tuning.
- [x] Actor-backed mini-player, Now Playing, seek, transport, queue, shuffle, and repeat.
- [x] Existing screens and import dialog reused; focused shuffle/repeat regressions added.
- [x] Rust, DOM/security, native-host, and Android debug-build verification.
- [x] ARM64 release APK built and signature verified; JDK lint exclusion is documented and the lint correction remains in R7.
- [x] SM-A176B portrait, 200% text scale, forced landscape, simulated tablet width, Home/Search/Library/More/Settings/player/queue routes, keyboard dismissal, and scroll clearance checked; TalkBack was not exercised.
- [x] Comparable 90 Hz `gfxinfo` interaction sample: 417 frames, 5.52% jank, p50/p90/p95/p99 17/21/27/34 ms; raw evidence is in `target/r3-evidence/final-review/performance-gfxinfo.txt`.
- [x] Reviewer visual approval of the supplied clean captures in `target/r3-evidence/final-review/`.

## R3 final polish and closure (2026-12-17)
- Final polish updates Home density/mix deduplication, explicit Search history commits, Library empty-state spacing, Android Appearance settings grouping, and compact Like/Lyrics/Queue actions on Now Playing. The authoritative player actor and queue remain unchanged.
- Final automated results, rebuilt APK size, and targeted device checks are recorded in `PROJECT_STATUS.md`. Installation used `adb install -r`; app data and device settings were preserved.
- The reported Search Back destination was the immediately previous route. One Android Back event dispatched one shell action; the focused regression test covers tab transitions and duplicate route-effect observations.
- The reviewer approved the supplied screenshots. R3 is closed. TalkBack and a genuine unavailable-recommendations state remain unverified and non-blocking.

## R4 implementation handoff (device verification pending)
- `android/src/main/kotlin/com/suyashyadav21/whytify/poc/LocalLibraryScanner.kt` handles MediaStore (API 33+) and persisted SAF file/tree grants. API 26–32 intentionally use SAF only; do not add `READ_EXTERNAL_STORAGE` or `MANAGE_EXTERNAL_STORAGE`.
- `SafPickerActivity.kt` drives file/folder selection and requests `READ_MEDIA_AUDIO` only on API 33+. Content URIs stay opaque; never convert to paths or copy the audio files.
- `src/backend/android_local.rs`, `src/store/library.rs`, and schema v7 hold stable URI IDs, Android metadata, cover conversion, local search and source-group reconciliation. `PlaybackActor` prepares scan batches off-thread, registers URI mappings once per completed scan and applies one library projection; queue/playback ownership remains unchanged.
- Latest source automated verification before the 2026-12-20 Release package: formatting, Clippy, 464 Rust tests (0 failed, 7 ignored), DOM/security (2/2), native-host verification (314 files), and CSS generation passed. Fresh Release artifact size, hash and signer continuity are recorded in `PROJECT_STATUS.md`. Normal release assembly still hits the documented JDK 25.0.3 `lintVitalAnalyzeRelease` failure; the documented packaging continuation succeeded. Keep the lint issue open for R7.
- Device attempt on 2026-12-17: the earlier manually assembled APK omitted the required script-applied `singleTask` manifest setting and crashed; rebuilding through `build-android.ps1` corrected the manifest. The corrected APK installed with `adb install -r` and launched successfully. Local Library and SAF pickers opened, but picker selection was not completed; no local tracks were imported. `READ_MEDIA_AUDIO` stayed denied and was not granted under the SAF-only repository policy. Format, metadata/artwork, offline, queue/restart, missing-media and background checks remain pending.
- Settings stayed at their pre-test values throughout the resumed attempt: font scale 1.0 (historical original, restored before the snapshot), display 1080x2340, physical density 450 with existing 480 override, timeout 30,000 ms, brightness auto/127, refresh 90 Hz, Wi-Fi off, mobile data on, Bluetooth off, accessibility disabled, normal animation scales and stay-awake 15. No settings changed during this attempt. Generated fixture copies were removed from the two isolated Downloads folders; app data and personal media were preserved. App-only screenshots are under `target/r4-evidence/screenshots/`.
- Latest Release device import (2026-12-20, user-reported): installed the current development-signed Release with app data preserved. The isolated SAF folder scan completed, toast dismissed, controls responded, and no freeze occurred. The earlier intermittent freeze remains unreproduced with root cause unconfirmed.
- Current Release artifact and signature/provenance details are in `docs/PROJECT_STATUS.md` and `target/r4-evidence/R4-resume-checklist-20261218.md`. Use existing run manifest `target/r4-evidence/device-session-20261220_143618_988b489e0e/device-run.json`; its six generated fixtures are already staged. Do not run Prepare again.
- Remaining checks are deferred, not passed: raw AAC/WAV, generated missing-file recovery, one short screen-off Repeat All sample, and exact test-folder SAF grant release/regrant. Run Release checks first; only then build/install a fresh Debug APK for the debug-only SAF helper, and reinstall the current Release APK afterward. Restore the saved 26-track queue and compare settings with the manifest baseline. The previous Debug APK is stale and must not be used.
- User paused R4 on 2026-12-20. The six generated fixture files and isolated SAF grant from the successful latest folder import remain in place for resumption. No system setting was changed by the latest test, and no screen-off test ran; no temporary setting needs restoration before disconnect. Managed ADB remains unavailable. It is safe to disconnect while paused; use the existing run manifest and queue snapshot when reconnecting.
- R4 remains open pending device acceptance and final review. Managed ADB access is denied, so continue from a normal Windows PowerShell as detailed in the resume checklist.
- Verified R4 Release APK copy is preserved at `target/r4-evidence/preserved-apk/app-release-dev-signed.apk` (`20,012,972` bytes, SHA-256 `DC1768D32FAC6FD7EDF172C4748E58CDFED44FB7028E88EB978CEEAC129C5A48`).

## R5.1 online streaming handoff (offline complete; device acceptance pending)
- `main` is preserved at `35bf273`; R4 WIP is checkpointed on `r4-local-library-wip` (`3164849`, `ac36238`); R5 work is on `r5-online-streaming` (`docs/R5_IMPLEMENTATION_PLAN.md`).
- R5.1 added bounded `ytm_client` / `catalog_discover` timeouts and Android gating for `yt-dlp` fallback, SoundCloud search/fallback, `DiscordCard`, `SpotifyCard`, and `EngineRow`. Desktop behavior is unchanged.
- Host verification passed (`466 passed, 0 failed, 7 ignored`; fmt/clippy/DOM/native-host/diff clean). Physical device acceptance for R5.1 remains pending.

## R5.2 open providers handoff (offline complete; device acceptance pending)
- `ProviderHealth::snapshot_for` hides deferred `SoundCloud` on Android; `Media::resolve` rejects `sc-` on Android without invoking `yt-dlp`.
- `audius.rs::is_public_v6` now validates embedded IPv4 for NAT64 (`64:ff9b::/96`) and 6to4 (`2002::/16`) and rejects `64:ff9b:1::/48`, `::/96`, `100::/64`, `2001:db8::/32`, and `2001::/32`; `radio.rs::is_public_ip` delegates to it.
- Physical device acceptance remains pending (Jamendo requires a user-supplied Client ID).

## R5.3 radio & podcasts handoff (offline complete; device acceptance pending)
- Mobile `NowPlaying` now displays ICY `StreamTitle` (track-ID-guarded via `api::radio_now_playing`), `LIVE` pill, and radio favorite labels; `SeekRow` disables seeking on live radio.
- Podcast artwork is served CSP-safely through the loopback proxy (`fetch_and_cache_cover`); dead Android OPML buttons are hidden.
- Physical device acceptance for R4, R5.1, R5.2, and R5.3 remains pending.

## R5.4 / R5.5 offline checkpoint & consolidated acceptance (2026-12-22)
- Disposable caches (`cache/`, `covers/`, `lyrics/`, `cache/palette.json`) use `api::cache_dir()` (`Context.getCacheDir()/whytify` on Android) with atomic `.migtmp` idempotent `migrate_disposable_caches()`; `downloads/` and user JSON files remain in `data_dir()`.
- Native Android share sheet (`WhytifyAudioBridge.shareText` -> `android::share_text`) enforces strict allowlist `share::is_allowed_share_link()`. `ShareDialog` is mounted in `MobileShell`.
- **R4 (separate gate):** Raw AAC & WAV **user-waived, not passed**; missing-media, 30s screen-off Repeat All, Debug SAF revoke/regrant, fixture cleanup, and post-test settings comparison remain **deferred / unverified**.
- **R5 (2026-12-22):** Manual acceptance **`23 passed, 0 failed, 3 skipped`**. Audius, Internet Archive, and Jamendo are **user-deferred, not passed**.
- **Disconnected ADB gap:** `RZCYA1KNJTE` was not connected for the final ADB pass, so post-test logcat scan, settings comparison, fixture cleanup, pause, and display lock remain **unverified / pending**. Non-debuggable Release APK also prevents `run-as` listing of `files/` and `cache/`.
- Preserved APKs verified unchanged: R4 (`DC1768D3...`), R5 (`B56E5E30...`). See `docs/R4_R5_DEVICE_ACCEPTANCE.md`.
- **Conditional closure (2026-12-22):** R4 and R5 are conditionally closed with user-authorized exceptions (`r5-online-streaming`). Waived checks (R4 AAC/WAV) and R7-deferred checks (missing-media, 30s Repeat All, Debug SAF revoke/regrant, Audius, Internet Archive, Jamendo [credential-dependent], network recovery, offline download check, cache migration check, logcat/settings/fixture cleanup) are **not** represented as passed. R6 planning proceeds on local branch `r6-advanced-audio`.

## R6 advanced audio handoff (offline complete; Release APK & device acceptance pending)
- `r6-advanced-audio`: `9c6a72e` (plan), `a40003a` (R6.1 speed/pitch/ReplayGain + UI gating), `1b1c0b6` (R6.2 lazy Equalizer + BassBoost), `40acee3` (R6.3 guarded single-lookahead gapless primitive, safe fallback active).
- Zero new dependencies; `PlaybackActor` and single `ExoPlayer` preserved. Ready for R6.4 Release APK build and physical acceptance once approved.
- **R6.4 physical acceptance (2026-12-22):** Preserved APK `EA5CEAF5...` (`b1d1056`) installed via `adb install -r` with data/SAF grants intact. Manual listening: **`18 passed, 0 failed, 0 skipped`**. Logcat (`34,206` lines): `fatal=0, anr=0, sigabrt=0, panic=0, eq_warn=0, bb_warn=0, media_err=0`. `audio_flinger` confirmed session `9303833` volume `0.799988 (-1.9 dB)`. Settings diff: only `accelerometer_rotation` (`0 -> 1`, user manual test). Playback left `PAUSED`, display off. R6.3 active gapless transition remains **deferred** (safe single-item fallback active); paired active FX-on/off meminfo, live `audiofx` chain dump, ReplayGain proof, cold-restart persistence, and JDK 25.0.3 lint remain documented limitations. Two memory snapshots do **not** prove absence of leaks.
- **R6 Conditional Closure (2026-12-22):** R6 is conditionally closed with user-authorized exceptions. R7 planning proceeds on local branch `r7-release-hardening`.

## R7 / R7.3B handoff (offline implementation complete; APK & device acceptance pending)
- `r7-release-hardening`: `7586bde` (R7 plan), `ec29bf5` (API 26–29 `getCurrentWindowMetrics` fallback), `6619280` (R7.5A design doc — NOT implemented), `4fdee9a` (project-local JDK 17 in `build-android.ps1`), `b85ec83` / `2661fcb` / `7a3bd83` (+ completeness follow-up) for R7.3B mobile UI/UX fixes.
- **JDK env note:** Temurin JDK `17.0.21.1` MSI set Windows Machine `JAVA_HOME` & prepended Machine `Path`; User `JAVA_HOME` stays Android Studio JBR `25.0.3`. Prior Machine `JAVA_HOME` value is not recorded in pre-install logs (do not guess). Current shell is non-admin (`IsAdmin=False`).
- **R7.3C host handoff:** The `a6d3f2b` transitional APK was installed and the user confirmed existing-data access; subsequent device screenshots revealed UI defects. Source corrections are recorded in `PROJECT_STATUS.md`, with implementation commits `c40fe96`, `d5be7bd`, `b65ee1b`, `28cc430`, `3bdd1e9`, `19a1941`, and regression checks in `51c69b4`. Host tests passed; Edge geometry evidence is synthetic and actual Android menu/gesture/screen-off behavior is unverified. Kotlin bridge compilation passed before APK approval. R7.5B app ID cutover and production signing remain pending. Do not push, merge, tag, or publish.

- **R7.3C APK installed:** After user approval, the `db1cde1` ARM64 PoC Release APK was built, signed, verified and installed in place. Hash, lint, smoke and settings difference are recorded in `PROJECT_STATUS.md`. Await user manual acceptance; no personal backup export or import. No R7.5B, push, merge, tag or publication.

- **R7.3D diagnostic instrumentation:** Feature-gated actor, consumer, signal, input, DOM/frame and lifecycle markers are described in `R7_3D_DIAGNOSTICS.md`, including trace limits and build switch. Focused host checks, Android Rust type-check and generated Kotlin compilation were performed without assembling an APK or contacting the phone. The instrumentation does not itself identify the stale UI root cause; a diagnostic Release build and controlled reproduction remain pending.
- **R7 Audit Phase 0 (2026-12-25, branch `r7-release-hardening`):** Implemented `F05` (pre-publication edit sequence allocation, stage/conn/doc correlation, stale-completion filtering, latency vs idle ack age, cleared poll block reason, independent sampling buckets, monotonic counters, bounded failure ring, lock wait/hold and lock-free Tao counters, upgraded `R7DIAG_ACK` JS wrapper), `L01` (reviewed all 6 drifted vendor files, fixed detached `gen == 0` authorization in `webview.rs` and `protocol.rs::index_request`, reconciled patches and `sources.json`, `verify-native-host.py` PASS on 314 files), `L03` Phase 0 gating (`lifecycle-diagnostics` feature gates `tao`, `dioxus-desktop`, `src/android.rs` JNI linkage, `runtime.rs` foreground sync, `WhytifyAudioBridge.kt` ring/dump, and `WhytifyMediaService.dump()`; fixed multi-line `build-android.ps1` hook cleanup and added numeric allowlist regex inside `recordWebDiag`; Phase 8 artwork/redirect/APK checks remain open), and `L05` (removed raw request/headers/body dump on parse error in `webview.rs`). Tracker: `docs/audit/R7_IMPLEMENTATION_TRACKER.md`. Preserved R7.3H APK untouched; no APK built, no ADB run. Awaiting approval before Phase 1.
