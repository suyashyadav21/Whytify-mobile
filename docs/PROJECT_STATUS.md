# Whytify Mobile – Project Status

Last updated: 2026-12-16
Branch: `main`  
App ID (PoC): `com.suyashyadav21.whytify.poc` (`Whytify PoC`; production target: `com.suyashyadav21.whytify`)

## Provenance
- **Desktop baseline**: `a4d9b85` (Whytify Desktop)
- **Android R1/R1.1 checkpoint**: `df55687` (`android-port` worktree)
- **Migration**: Exported via `git archive` into independent `Whytify-mobile` repository (`M0`).

## Completed Milestones

### R1 – Android Architecture PoC
- Desktop-only crates (`souvlaki`, `global-hotkey`, `windows-sys`, `rfd`, `tray-icon`, etc.) gated behind `cfg(not(target_os = "android"))`.
- Dioxus 0.7 Mobile (`mobile` + `router`) + Media3 `1.5.1` (`WhytifyMediaService`, `WhytifyAudioBridge.kt`, `SafPickerActivity.kt`) integrated.
- App-private `files_dir()` / `cache_dir()` resolved via `ndk_context` + JNI; `ytmapi-rs` TLS configured via `webpki-roots`.
- Verified on Samsung `SM_A176B` (`Android 17` / API 37): cold launch 944–1,476 ms, warm launch 41 ms, Low-Power rendering mode p90 32 ms, all 5 shared Rust backend checks passing.

### R1.1 – PoC Stabilization
- Replaced `thread_local! CORE` with `OnceLock<Mutex<Core>>` (`#[cfg(not(test))]`) so `PlayerRoot`'s event loop and UI share `generation`.
- Fixed `AlreadyBorrowedError` panic in `src/player/engine.rs` (`POSITION.peek()` held across `handler`), mapped `STATE_IDLE (0)` to `continue`, and allowed `Loading -> Paused` transitions.
- Added `WhytifyAudioBridge.evalJs` (`WebView.evaluateJavascript`) and `crate::ui::theme::eval_js` so runtime Dark/Light theme, 7 accent presets, and Low-Power mode work without relaxing CSP `'unsafe-eval'`.
- Added `#[cfg(target_os = "android")]` `<input type="range">` overlay in `src/ui/slider.rs` for touch-drag seeking, and provisionally defaulted Android to `LowPower`.
- Persisted SAF `track_id -> content://` URIs in `android-uris.json` (`src/player/loader.rs`) and dispatched `SafPicked` directly via `play_android_saf`.
- Verified on `SM_A176B`: play/pause/resume/seek/completion, MediaSession foreground notification, `cmd media_session dispatch`, SAF `content://` playback + restart persistence, and 5m 15s locked-screen background playback (`pos_ms: 315000`).

### M0 – Independent Repository Migration
- Exported validated `df55687` source tree into `Whytify-mobile` (`main`), configured independent Git identity and `origin`, and updated documentation for Cloudroom readiness.

### R2.1 - Platform hardening (implemented; lifecycle sign-off completed in R2.1.2)
- Removed generic Android JavaScript evaluation. Scoped Rust DOM updates send JSON to a packaged fixed dispatcher; operation/origin checks, safe data serialization and unchanged CSP preserve runtime appearance controls. Fixed the existing Rose/Pink settings mismatch found on the device.
- Production and tests now share CoreCell's OnceLock/Mutex implementation. Added concurrent mutation/callback dispatch, poison recovery, recursive-lock prevention, stale-generation and duplicate/out-of-order event tests. JNI callbacks only enqueue; locks are released before receiver wakeups/JNI/async work.
- Added main-looper controller connections, pending transport intent, listener/future disposal, one bounded reconnect, native snapshot recovery, weak Activity references and JNI local frames/exception cleanup. Generation-tagged MediaItems and sequenced callbacks prevent obsolete events/durations from leaking into a new load.
- MainActivity uses a build-script `singleTask` overlay to prevent duplicate native runtime creation on normal re-entry. This is not a fix for forced Activity destruction.
- Corrected Android storage, unsupported credentials and desktop-only feature descriptions in ARCHITECTURE/PRIVACY/CORE_API; documented the existing MSVC developer environment in BUILD.

## R2.1 verification (2026-12-16)
- Existing Visual Studio 2022 Build Tools developer shell resolves link.exe; no compiler/dependency installation.
- `cargo fmt --check`: PASS. `cargo clippy --all-targets -- -D warnings`: PASS.
- `cargo test`: 412 passed, 0 failed, 7 intentionally ignored (419 total). The ignored tests were not enabled.
- Targeted Rust runs: 2 production mutex tests, 3 native bridge tests, recursive acquisition test and malicious serialization test all PASS. Concurrency cases use 8 workers/8,000 updates and 8,000 callback sends. These verify production synchronization/dispatch code, not an exhaustive Android scheduler stress test.
- `node --test scripts/test-dom.cjs`: 2 passed, 0 failed. Executes the actual packaged dispatcher with malicious strings, malformed JSON, unknown operations, theme/accent presets, scoped flags and CSS text.
- ARM64 debug build via `scripts/build-android.ps1`: PASS. Android-only unused-code/import and generated Gradle/SDK deprecation warnings remain; the host Clippy gate passes. No release benchmark was run.
- Physical SM-A176B/API 37: updated PoC APK installed. Launch, UI play/pause, seek to 5 s, native/UI state agreement, dark/light switching, Rose/Teal accents, blur/low-power changes and a short background check PASS. Background position advanced from 5 s to 8 s with a PLAYING MediaSession. Final singleTask APK also passed ordinary background-to-foreground re-entry with the same process ID and rapid MediaSession pause/play/pause reflected in the UI. This is not a repeat of the prior 5-minute background test.
- Bluetooth generated external MEDIA_PAUSE key events during initial tests. Bluetooth was temporarily disabled for isolation and restored to enabled afterwards. AudioFocus remained enabled.
- FAILED lifecycle case: forced Activity destruction/recreation terminated the process/playback with a destroyed-mutex libc diagnostic. A duplicate-Activity start also recorded APP CRASH(NATIVE), signal 6 before the singleTask mitigation. Forced recreation was repeated on the final singleTask APK and still recorded APP CRASH(NATIVE), signal 6. Complete forced-recreation recovery and real service-disconnection/reconnection fault injection remain unverified. Do not treat weak Activity references/reconnect code as a passed recreation test.

## R2.1.1 investigation (2026-12-16)
- **FAIL / blocked at the required architecture approval boundary.** Full evidence and the proposed pinned runtime lifecycle patch are in `docs/R2_1_1_ACTIVITY_INVESTIGATION.md`.
- Reproduced active task replacement with a fresh complete tombstone: main thread SIGABRT in WryActivity_create -> Tao create -> ndk_context::initialize_android_context, assertion previous.is_none at ndk-context 0.1.1 lib.rs:87. Baseline native Build ID matches the tombstone; NDK tools resolve the frames.
- Also tested true Android configuration recreation (fontScale; original setting restored). Default last-window destruction exits the process. A supported keep-process-alive configuration experiment retained the process briefly, but the replacement process later aborted in Dioxus asset loading with an ART stale-global-jobject error. The experiment is reverted, not a shipped fix.
- This identifies framework context/window lifetime defects, not an AudioFocus/Media3 pause bug. Fixing only the assertion or keeping the process alive is insufficient; stable process runtime, Activity/WebView ownership and callback generations need coordinated changes.
- Existing formatting, Clippy and regression checks pass (Rust 412/7 ignored/0 failed; Node security 2/0). Diagnostic and reverted-baseline ARM64 builds passed; baseline restored and its normal PoC DOM verified after the experiment. No after-fix recreation/service-recovery pass is claimed.
- No production source or dependency changes retained. Full raw artifacts remain local in gitignored target/r211-evidence. R2.2 remains unstarted.

## R2.1.2 pinned native host lifecycle correction (2026-12-16)
- **PASS for R2.1.2 / R2.1 lifecycle acceptance.** Implemented repository-managed Cargo patches (`vendor/` + `patches/native-host/`) for pinned `tao 0.34.8`, `wry 0.53.5`, `dioxus-desktop 0.7.10`, and `dioxus-core 0.7.10`, keeping `ndk-context 0.1.1` and its initialization assertion intact without dependency version upgrades.
- Process owns one Application `GlobalRef`, `JavaVM`, native main/event loop, Tokio runtime, `VirtualDom`, edit server, and application-context `MediaController`. Each Activity gets a monotonically increasing generation and a fresh `WebView`; old views are detached/destroyed synchronously on the main looper, retired callbacks/IPC/documents are rejected by generation, and `dioxus-core::VirtualDom::remount_in_empty_renderer` reuses existing suspense detach/create machinery to preserve scopes, hooks, and callbacks without rerunning initial `rebuild`.
- Dioxus request workers borrow `AssetHandlerRegistry` without cloning its `Rc`, guarding registry access and browser-edit mutations with the existing Android runtime lock and releasing locks before JNI/callbacks.
- Verification after final edit: `python scripts/verify-native-host.py` PASS (314 files); `cargo fmt --check` PASS; `cargo clippy --all-targets -- -D warnings` PASS; `cargo test` PASS (413 passed, 0 failed, 7 ignored); `node scripts/test-dom.cjs` PASS (2/2); ARM64 debug APK build via `scripts/build-android.ps1` PASS.
- Physical SM-A176B/API 37 acceptance (`node scripts/test-android-lifecycle.cjs`): PASS. Verified 10 consecutive `Activity.recreate()` cycles (idle, playing, paused, background), original `0x10008000` task replacement, paused seek/position recovery (~5 s), Light/Rose theme/accent recovery, packaged `/whytify-dom.js` + stylesheet loading, controlled `TEST_DROP_SESSION` service destruction and reconnection/resume, `retained activities=0 views=0`, normal Back/relaunch, and cold restart. (One prior run timed out on `7/10 paused` before the WAV ended without a pause command in logcat; the subsequent cold-start run passed all assertions.)
- Memory (`dumpsys meminfo` before -> after): `TOTAL PSS` 307,923 KB -> 271,729 KB; `Activities: 1`, `WebViews: 1`, `ViewRootImpl: 1`, `AppContexts: 7` unchanged; `Views` 8 -> 10.

## R2.1.3 native-host memory-safety correction (2026-12-16)
- **PASS.** Resolved all three Phase A asset-registry thread-affinity issues in `vendor/dioxus-desktop-0.7.10`: `AssetHandlerRegistry` (`Rc<RefCell<...>>` and `Callback`) now stays exclusively on the Dioxus runtime thread; request workers check a `Send`/`Sync` `RegisteredAssetHandlers` name set and dispatch custom asset requests over `UserWindowEvent::AssetRequest` (`PendingAssetRequest` with `503`/`410` lifecycle guards). Verified with `verify-native-host.py`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test -p dioxus-desktop --lib` (3/3), `cargo test` (413/413), `node scripts/test-dom.cjs`, and `scripts/test-android-lifecycle.cjs` on SM-A176B.

## R2.2 - Production native playback and queue integration (2026-12-16)
- **PASS.** Integrated existing Rust `controller`, `queue`, `session`, and `loader` with Android Media3:
  - `WhytifyMediaService` wraps `ExoPlayer` in a `ForwardingPlayer` synced from `commit_queue` (`canSeekNext`/`canSeekPrev`), routing MediaSession `Next`/`Previous`/restored-`Play` to Rust via `WhytifyAudioBridge.nativeOnTransport`.
  - `engine::load` -> `media3_load` syncs title, artist, album, and validated artwork URI (`https`/`http`/`content`/`android.resource`).
  - `seek_to` schedules persistence and `WhytifyAudioBridge.onActivityStopped` flushes `session::save_before_exit()`; cold restart restores queue, track, position, shuffle, and repeat in `Idle` (paused) without auto-playing.
  - Added legal PCM fixtures (`poc_fixture_short.wav`, `poc_fixture_two.wav`, `poc_fixture_three.wav`) and minimal PoC queue diagnostic controls in `src/features/android_poc.rs`.
- Verification: `cargo fmt --check` PASS; `cargo clippy --all-targets -- -D warnings` PASS; `cargo test` PASS (414 passed, 0 failed, 7 ignored, including `transport_events_bypass_generation_filter_and_dispatch`); `node scripts/test-dom.cjs` PASS (2/2); `python scripts/verify-native-host.py` PASS (314 files); ARM64 build PASS (`109.97 MB`).
- Physical SM-A176B/API 37 (`node scripts/test-android-queue.cjs`): PASS. Verified 3-track queue auto-advance, seek/pause/resume, queue mutations (`Queue Next`, `Append Track`, `Move +2 Up`, `Remove Next`) during playback, `cmd media_session dispatch next/previous/play`, shuffle + repeat One, background + `TEST_RECREATE` while playing, `TEST_DROP_SESSION` service recovery, and `force-stop` cold restart queue restoration (`Idle`, position/shuffle/repeat preserved) + MediaSession resume.

## R2.3 - Release playback verification and baseline (PASS; closed 2026-12-16)
- ARM64 release bundle built with `scripts/build-android.ps1 -Release`. On JDK 25.0.3, `lintVitalAnalyzeRelease` fails with `25.0.3`; Gradle packaging succeeds with `assembleRelease -x lintVitalAnalyzeRelease`. This lint analysis failure remains recorded.
- The first release smoke launch exposed R8 removal/renaming of JNI-reflected Kotlin methods. Added `android/proguard-rules.pro` and build-script copying for `dev.dioxus.main` and `com.suyashyadav21.whytify.poc`; the R8 mapping retains `WryActivity.getHostGeneration()`. Rebuilt development-signed release launches without a native crash (SM-A176B, API 37, PID 17941). `TEST_*` strings are absent from release DEX.
- Release APK is 18.68 MiB, ARM64 only, min SDK 26, package ID unchanged, signed with the existing Android Debug certificate. No production key or publishing was used. The `-r` install preserves app data.
- APK inspection: debug APK is 109.97 MiB; its ARM64 `libmain.so` is 174.81 MiB uncompressed (49.90 MiB compressed), DEX files total 18.11 MiB uncompressed, and four WAV fixtures total 4.62 MiB. Release `libmain.so` is 25.62 MiB uncompressed (11.01 MiB compressed). `Cargo.toml` leaves dev `opt-level` at 0 and has no dev LTO; release strips symbols and uses thin LTO with one codegen unit. The debug APK also contains a 44.6 MiB zero-filled ZIP gap before resource entries; its origin is not yet attributed, so the size increase is not fully explained by payload/configuration alone.
- Release performance sample on SM-A176B/API 37 (2026-12-16): three process-cold `am start -W` launches, with OS caches warm, took 397/407/716 ms (`TotalTime`; median 407 ms); three warm launches took 45/60/67 ms (median 60 ms). These are app-start timings, not reboot-cold results. Main process PID 30139 measured 189,777 KiB PSS / 310,248 KiB RSS and 0% CPU in one idle `top` sample; an earlier sample in the same session measured 215,095 KiB PSS / 326,409 KiB RSS. WebView renderer PID 30203 measured 69,315 KiB PSS / 137,512 KiB RSS. These are single snapshots and fluctuate with WebView/cache state. One main process, Activity and WebView were present. Initial `gfxinfo` reported 22 frames, 15 janky (68.18%), p90 300 ms / p95 400 ms / p99 450 ms; this captures startup/initial rendering, not a controlled scroll workload. PoC scrolling is not representative of the future mobile UI.
- Initial release run stopped at a 20 s fixture boundary and did not meet the sustained interval. This interim failure was superseded by the final accepted R2.3.2 device session below.
- Resource snapshots (single `top` samples; CPU varies): active main process PSS/RSS 235,138/333,646 KiB; WebView renderer 86,954/155,328 KiB; CPU 14.2%/17.8%. Background while playback was active: main 107,742/204,048 KiB and renderer 65,930/135,364 KiB; CPU 14.2%/3.5%. About one minute later playback had stopped; idle background samples were main 100,780/197,364 KiB and renderer 58,206/105,432 KiB, CPU 0%/0%. These are instantaneous samples, not averages.
- Physical headphone disconnection and actual lock-screen media buttons remain deferred; they were previously accepted and were not retested because this runtime change did not affect those paths.
- Device settings restored: screen timeout 30,000 ms; `stay_on_while_plugged_in=15`; Bluetooth enabled (`1`); brightness remained 84; volume was not changed. No user audio files were modified.
- Deferred by scope: remaining shuffle/repeat edge cases to R3 verification; HTTPS streaming/recovery to R5; missing/inaccessible local media to R4; full mobile UI frame timing to R3; API 26-36 compatibility and JDK lint correction to R7. The unexplained 44.6 MiB debug APK ZIP gap remains a low-priority investigation. These items are not passed.
- Compatibility inspection: minimum SDK is 26; physical coverage remains API 37. `vendor/tao-0.34.8/src/platform_impl/android/mod.rs` calls `WindowManager.getCurrentWindowMetrics()` without an SDK guard although that method requires API 30. Record API 26-29 behavior and a compatible fallback for R7; API 26-36 runtime tests remain unverified.
- JDK 25.0.3 lint limitation, API 30 `getCurrentWindowMetrics()` guard issue, and unexplained debug APK ZIP gap remain open as deferred issues (R7 / low-priority investigation). The final playback acceptance suite passed; R3 has not started.

## Outstanding items and next gate
1. **R2.3 acceptance**: PASS. Screen-off Repeat All and sustained playback passed on SM-A176B/API 37; paused cold restoration and wake-lock release checks passed.
2. **Deferred**: shuffle/repeat edge cases and full mobile UI timing (R3); HTTPS stream/recovery (R5); missing media (R4); API compatibility and JDK lint (R7); unexplained debug ZIP gap (low priority).
3. **SAF metadata/revocation**: embedded tags, revoked/deleted persisted URIs and full SAF library/folder handling remain planned.
4. **Mobile UI/feature integration (R3+)**: `AndroidPoc` remains the root. Full navigation shell, persistent mini-player, and Now Playing belong to R3 and remain unstarted until approved.

Recommendation: **PASS for R2.3, R2.3.1, and R2.3.2 acceptance.** The ARM64 release APK passed the batched physical-device playback, foreground synchronization, paused cold restoration, no-autoplay, and wake-lock release checks. R3 remains unstarted.


### R2.3.2 – Independent Playback Runtime (implemented and device-verified; closed 2026-12-16)
- Extracted authoritative playback/queue state into `src/player/state.rs` (`PlaybackState`, `PlaybackSnapshot`, `UiEffect`) and implemented a long-lived `PlaybackActor` (`src/player/runtime.rs`) on a dedicated `whytify-playback` Tokio thread (`OnceLock<PlaybackHandle>`), decoupled from Dioxus `VirtualDom` scheduling and `Activity` visibility.
- Migrated Android controller mutations, queue editing, radio lookups, stream loading, native Media3 event consumption, and session persistence/restoration to `PlaybackActor`. `PlayerRoot` (`src/features/player/mod.rs`) calls `crate::android::media3_connect()` without replacing `EVENT_TX` and applies `PlaybackSnapshot` and `UiEffect` updates exclusively on the Dioxus UI thread. Desktop retains its UI-thread `document::eval` path.
- Retained `ExoPlayer` `C.WAKE_MODE_LOCAL` in `WhytifyMediaService.kt`; no speculative wake lock was added.
- Verification after final edit: `cargo fmt --check` PASS; `cargo clippy --all-targets -- -D warnings` PASS; `cargo test` PASS (421 passed, 0 failed, 7 ignored, including 7 new `player::runtime::tests`); `node --test scripts/test-dom.cjs` PASS (2/2); `python scripts/verify-native-host.py` PASS (314 files); ARM64 dev-signed release APK built (`18.71 MiB` / `19,619,756` bytes at `target/dx/whytify/release/android/app/app/build/outputs/apk/release/app-release-dev-signed.apk`, assembled with `-x lintVitalAnalyzeRelease` due to JDK 25.0.3).
- Final SM-A176B/API 37 acceptance: existing development-signed APK installed with `adb install -r` (app data preserved; no rebuild). Basic playback, pause/resume, Repeat All queue controls, short screen-off transitions, repeated complete three-track cycles, and **675 seconds** of uninterrupted screen-off playback passed. Every 15-second sample remained `PLAYING`; all three fixtures appeared repeatedly.
- Foreground re-entry restored the active track, queue index, Repeat All setting, and Playing state in the UI. Paused cold restoration returned Fixture 3 at about 6 seconds (from 6.406 seconds), queue `len=3 idx=2`, shuffle Off and Repeat All; UI remained Idle/paused and no autoplay occurred.
- Wake-lock checks: ExoPlayer's `ExoPlayer:WakeLockManager` was held during playback and absent after pause, Stop, and force-stop/player release. No app-owned playback wake lock remained. No crash or ANR appeared in the acceptance log scan. The existing AudioFocus and Media3 wake mode were unchanged.
- Device settings were checked before testing (`stay_on_while_plugged_in=15`, `screen_off_timeout=30000`, `mStayOn=true`), stay-awake was set to `0` during the screen-off run (`mStayOn=false`), then restored to `15`; timeout remained `30000`.
- R2.3, R2.3.1, and R2.3.2 are closed. Deferred issues remain: API 26-36 compatibility and JDK 25.0.3 lint correction (R7), HTTPS streaming/recovery (R5), missing/inaccessible local media and SAF metadata/revocation (R4), remaining shuffle/repeat edge cases and full mobile UI timing (R3), physical headphone/lock-screen rechecks only if a relevant regression appears, and the unexplained debug APK ZIP gap. R3 implementation has not begun.
