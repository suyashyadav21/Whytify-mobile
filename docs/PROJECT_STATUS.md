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

### R2.1 - Platform hardening (implemented; lifecycle sign-off blocked)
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

## Outstanding items and next gate
1. **R2.1 lifecycle blocker**: approve the scoped process-runtime/Activity reattachment implementation described in the R2.1.1 investigation, then fix the pinned Dioxus/Wry/Tao and asset-context ownership boundary. Keep full native queue integration (R2.2) unstarted until separately approved. Do not add broad dependency upgrades as an assumed fix.
2. **Native reconnection fault injection**: verify actual service/controller loss, snapshot recovery and callback disposal on hardware after the runtime lifecycle issue is resolved. The current reconnect code is compiled, not a proven process-death recovery implementation.
3. **Physical headphone and lock-screen controls**: wired/Bluetooth disconnection and physical lock-screen buttons still need manual checks; ADB transport dispatch is not equivalent.
4. **Release performance and API coverage**: release ARM64 size/startup/rendering benchmarks and API 26-36 runtime compatibility remain pending. Current device coverage is API 37.
5. **SAF metadata/revocation**: embedded tags, revoked/deleted persisted URIs and full SAF library/folder handling remain planned.
6. **Mobile UI/feature integration**: AndroidPoc remains the root. Full shell/mini-player/Now Playing and online/native queue integration were not started in R2.1.

Recommendation: **FAIL for complete R2.1 lifecycle acceptance**. Security, synchronization and build checks pass; the forced-recreation failure blocks an unconditional milestone sign-off.
