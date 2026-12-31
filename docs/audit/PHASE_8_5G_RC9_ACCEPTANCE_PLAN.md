# Phase 8.5G — RC9 Bounded Physical Acceptance Plan (`SM-A176B`)

Date: 2027-01-01 (Asia/Calcutta).  
Target device: **Samsung `SM-A176B`** (`RZCYA1KNJTE`, Android 17 / API 37, native `arm64-v8a`, 4 KiB pages).  
Artifact: **RC9** (`dist/private-beta/Phase8.5G-RC9/Whytify-Mobile-Phase8.5G-RC9.apk`).

> **Do not run until explicitly approved by the owner.** Capture original device settings before making any temporary change and restore them in `finally`. Never clear app data or uninstall.

## 1. Test sequence

1. **In-place upgrade & data preservation:**
   - Capture pre-upgrade `firstInstallTime`, `versionCode`, signing cert, permissions, and current queue/theme settings.
   - `adb -s RZCYA1KNJTE install -r <RC9.apk>`, wait ~3 s, cold launch.
   - Verify `firstInstallTime` unchanged, queue/playlists/history/appearance preserved, and **no unintended autoplay**.
2. **Cold-start appearance (no first-frame scrim flash):**
   - Observe / capture cold launch frame for both **Gece** and **Kağıt** (restore original theme afterward).
3. **Three-button navigation bar contrast (`ANDROID-INSETS-02`):**
   - Temporarily switch to 3-button navigation (`navigation_mode = 0` or owner toggle).
   - **Gece:** confirm opaque `#0f0f0e` bar background with light glyphs, zero OS scrim, zero overlap, zero double padding.
   - **Kağıt:** confirm opaque `#e9e6df` bar background with dark glyphs, **no dark OS scrim** `(59,58,56)`, zero overlap, zero double padding.
   - Switch live **Gece → Kağıt → Gece** and verify immediate bar color + icon contrast update.
4. **Gesture navigation regression:**
   - Restore gesture navigation (`navigation_mode = 2`).
   - Verify zero overlap, zero double padding, and clean bottom bar rendering across Home, Search, Library, and More.
5. **IME & mini-player clearance:**
   - Open keyboard (IME) on Search and close it; verify clean lift and return with no duplicated gap.
   - With mini-player visible, confirm clearance above bottom navigation in both nav modes.
6. **Foreground / background playback:**
   - Play a track explicitly, verify `PLAYING(3)` and advancing position, press `KEYCODE_HOME`, verify BG `PLAYING(3)`, return (HOT), pause (`PAUSED(2)`).
   - Confirm no playback interruption or queue loss.
7. **In-process Activity recreation (distinct from process death & force-stop/relaunch):**
   - **Definitions:**
     - *Force-stop / relaunch:* OS kills the process (`PID A → PID B`); cold runtime restart. *(Already verified on RC8.)*
     - *Process death:* OS reclaims a backgrounded process under memory pressure (`PID A → PID B`), restoring saved state.
     - *In-process Activity recreation:* **same PID (`PID A == PID A`)**, old `MainActivity` instance destroyed (`onDestroy`) and a new `MainActivity` instance created (`onCreate`) — e.g., via `always_finish_activities=1` + `KEYCODE_HOME` + relaunch, or a configuration change.
   - **Procedure (non-destructive, restored in `finally`):**
     - Record original `always_finish_activities` and `PID_BEFORE`.
     - Set `always_finish_activities = 1`, press `KEYCODE_HOME`, wait ~2 s, verify `dumpsys activity activities` shows `MainActivity` destroyed while `PID` remains `PID_BEFORE` (and playback continues if active).
     - Relaunch `MainActivity`, verify **`PID_AFTER == PID_BEFORE`**, a **new Activity object hash** in `dumpsys activity activities`, preserved UI/queue/theme, and **zero** crashes/panics/autoplay.
     - Restore `always_finish_activities` immediately in `finally`.
8. **Settings restoration & final error-log check:**
   - Compare pre-test and post-test device settings (`navigation_mode`, `always_finish_activities`, rotation, theme).
   - Leave playback **paused** and display **off**.
   - Check filtered `logcat -d` for `FATAL EXCEPTION`, `UnsatisfiedLinkError`, `SIGSEGV`, `SIGABRT`, `AlreadyBorrowedError`, `ANR in com.suyashyadav21`, and `dlopen failed`.

## 2. Assessment: Is another 16 KiB runtime run required for RC9?

- **No additional 16 KiB cloud run is required.**
- RC9 changes **only Kotlin/XML** (`WhytifyAudioBridge.kt::applySystemBars()` adding API-29-guarded `window.isNavigationBarContrastEnforced = false`, plus `android:enforceNavigationBarContrast="false"` in `values-v31/styles.xml` and `values-night-v31/styles.xml`).
- Zero Rust source, native `.so` libraries, NDK toolchain, Gradle dependencies, or `MainActivity.kt` inset logic changed.
- Offline checks on RC9 will still re-verify `lib/arm64-v8a/libmain.so` `PT_LOAD` `0x4000` ELF alignment and `zipalign -c -P 16 4`. The genuine native ARM64 16 KiB runtime acceptance captured on **RC8** (`SM-A566B`, `PAGE_SIZE=16384`, `pageSizeCompat=0`, Phase 8.5F-D) therefore remains valid for the unchanged native binary.
