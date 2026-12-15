# Cloudroom / Agent-Independent Handoff

## Repository & Identity
- **Repository**: `Whytify-mobile` (`https://github.com/suyashyadav21/Whytify-mobile.git`)
- **Branch**: `main`
- **Provenance**: Migrated from Whytify Desktop (`a4d9b85`) via validated Android R1/R1.1 checkpoint (`df55687`).
- **PoC App ID**: `com.suyashyadav21.whytify.poc` (keep until R3 production cutover to `com.suyashyadav21.whytify`).
- **Next Task**: **R2 — platform architecture and native playback integration**.

## Essential Context for a New Agent
1. **Dioxus 0.7 Mobile `document::eval` vs CSP**:
   - `src/app.rs` enforces a strict `CSP` without `'unsafe-eval'`.
   - On Android WebView, Dioxus `document::eval` throws a CSP `EvalError`.
   - Use `crate::ui::theme::eval_js(&script)`, which routes through `WhytifyAudioBridge.evalJs` (`WebView.evaluateJavascript`) on Android. Only pass trusted app-generated scripts.
2. **Playback State Concurrency (`src/player/controller.rs`)**:
   - `dioxus-mobile` runs `use_future` and UI callbacks on separate threads; `CORE` uses `OnceLock<Mutex<Core>>` in `#[cfg(not(test))]` and `thread_local!` only in `#[cfg(test)]`.
3. **Android Activity & ADB Launch**:
   - Dioxus's main activity is `dev.dioxus.main.MainActivity`. Launch with `adb shell monkey -p com.suyashyadav21.whytify.poc -c android.intent.category.LAUNCHER 1`.
   - Wait ~3 seconds after `adb install -r` before launching or tapping so the system package update overlay clears.
4. **SAF Persistence**:
   - `SafPickerActivity` calls `takePersistableUriPermission` and `src/player/loader.rs` persists `track_id -> content://` in `data_dir()/android-uris.json`.
5. **Known Outstanding Items** (see `docs/PROJECT_STATUS.md`):
   - Manual headphone disconnect & physical lock-screen control verification.
   - `evalJs` security audit & `OnceLock<Mutex<Core>>` concurrency tests.
   - Release-mode benchmarking & API 26–36 runtime testing.
   - SAF metadata extraction, revoked/deleted URI handling, and full mobile UI parity.
6. **Preserved Specs in `docs/`**:
   - `docs/MOBILE_DESIGN_SPEC.md`: Visual design & UX specification.
   - `docs/WHYTIFY_ANDROID_PORT_AUDIT.md`: Pre-R1 portability audit (R1/R1.1 finalized Dioxus 0.7 Mobile + Media3).
