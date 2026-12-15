# Whytify Mobile – Project Status

Last updated: 2026-12-15  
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

## Outstanding Items (For R2+)
1. **Manual headphone disconnection testing**: Physical wired/Bluetooth disconnect (`AUDIO_BECOMING_NOISY`) requires manual hardware verification.
2. **Manual lock-screen control testing**: Physical lock-screen UI transport buttons require manual user interaction (only ADB `cmd media_session dispatch` was automated).
3. **Security review of native `evalJs` bridge**: Audit `WhytifyAudioBridge.evalJs` / `crate::ui::theme::eval_js` to ensure only trusted application-generated scripts are executable.
4. **Production concurrency tests**: Add targeted concurrency tests for `OnceLock<Mutex<Core>>` playback state in `src/player/controller.rs`.
5. **Release-mode performance benchmarking**: Benchmark `--release` ARM64 APK size, startup, and scroll/blur performance (R1/R1.1 tested debug builds).
6. **API 26–36 runtime compatibility**: Device verification so far ran on `SM_A176B` (Android 17 / API 37); API 26–36 remains unverified at runtime.
7. **SAF metadata & revoked/deleted URI handling**: Validate embedded tag extraction from `content://` descriptors and graceful handling when persisted URIs are revoked or deleted.
8. **Full mobile UI and feature parity**: Replace `AndroidPoc` (`/`) with the full mobile navigation shell, mini-player, Now Playing, Library, Search, and Settings screens per `docs/MOBILE_DESIGN_SPEC.md`.
