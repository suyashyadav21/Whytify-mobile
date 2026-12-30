# Phase 8 — Isolated Verification Plan

Date: 2026-12-30  
Status: **Ready to run once `SM-A176B` reconnects (or on an approved isolated test device/profile)**

Do **not** run destructive, grant-revocation, wipe, or restore tests against the user's real personal profile on `SM-A176B`.

## 1. Host Environment Note (Emulators)

- Existing host AVD discovered: `Medium_Phone_API_37.0` (`x86_64`, system image `android-37.0/google_apis_playstore/x86_64`).
- Available host memory: ~`7.3 GiB` free / `15.7 GiB` total; free disk on `C:`: ~`64.8 GiB`.
- Limitation: Whytify currently builds `arm64-v8a` only. Running on `x86_64` AVD requires an explicit `x86_64-linux-android` build target (not authorized in Phase 8). No AVD was booted or downloaded.

## 2. Phase 8 Non-Destructive Device Smoke (when `SM-A176B` reconnects)

Target APK: `target/r7-evidence/phase8-apk/app-release-dev-signed.apk` (in-place `adb install -r`; **never uninstall or clear data**).

1. **Baseline snapshot**: Capture `firstInstallTime`, `lastUpdateTime`, 8 granted permissions, tracked system settings, battery/thermal state, and live `Service.dump()` of prior build (if frozen, capture first before updating).
2. **In-place update**: `adb install -r`, wait 3 seconds, verify `firstInstallTime` and all permissions unchanged.
3. **Startup & data continuity**: Launch normally, verify cold startup time, no autoplay, existing playlists/likes/history/queue intact, Cover startup accent intact (no preset/light flash).
4. **Phase 8 security regressions**:
   - **WebView hardening (`P8.4`)**: Verify Home/Search/Library/More/Now Playing/Settings load normally, CSS/fonts/icons/local covers render, external HTTPS covers from allowed hosts load cleanly.
   - **Artwork prefetch (`L03`)**: Switch tracks and verify MediaSession notification artwork renders cleanly for allowed YouTube/Google covers and local `127.0.0.1` covers.
   - **MediaSession callback (`L04`)**: Test lock-screen, notification, and Bluetooth (if paired) Play/Pause/Next/Previous/Seek controls and notification tap → Now Playing.
   - **Backup exclusion (`L02`)**: Confirm `adb shell dumpsys package com.suyashyadav21.whytify.poc` shows `ALLOW_BACKUP` flag **absent** (false).
   - **SAF picker (`D08`)**: Open folder/file picker and cancel immediately; open permission prompt on a fresh secondary profile if testing denial/destroy. Confirm app remains responsive and scan state clears.
5. **Diagnostics & hygiene**: Confirm `FINAL_ERR_LINES=0`, `Service.dump()` healthy (`eq` matched, `tao q=0`, empty `failures:`), restore any touched setting, verify `SETTINGS_DIFF`, remove `/sdcard` temp files, leave display asleep.

## 3. Isolated Destructive & Edge-Case Tests (Synthetic Profile / Spare Device Only)

Requires explicit user approval on a **dedicated Android Work Profile or spare test device** containing zero personal data:

- **`D04` wipe & journal safety**: Seed synthetic playlists/local URI map + one foreign file; trigger reset; confirm owned files & `android-uris.json` removed, foreign file untouched, no resurrection from in-flight writers. Inject failure post-`quiesce` to confirm `HaltedPartial` error messaging.
- **`D01`/`D02`/`D03` backup/restore**: Export synthetic backup, mutate A→B, restore A, mutate B→A, cold restart (verify A persists). Cancel picker / kill Activity during restore and confirm `PlaybackActor` resumes safely.
- **`D05`/`D06` duplicates & write failure**: Verify merge undo refuses clobbering intervening likes/queue; verify failed write keeps `AddToPlaylistDialog` / `SmartPlaylistDialog` open with retry and no false success toast.
- **`D07` SAF revocation**: Acquire SAF folder grant, revoke via system/debug receiver (debug APK only), rescan, confirm missing-media state without duplicates or crashes; regrant and confirm clean recovery.
- **`P05` Bluetooth silence**: If silence recurs on a paired A2DP headset, capture `dumpsys audio` / `AudioFlinger` **before** resetting sound effects, then toggle one effect at a time (EQ, Bass Boost, ReplayGain, speed, pitch).

## 4. API 26–36 Verification Checklist

If spare devices or approved ARM64 emulators become available for API 26, 29, 31, 33, 35:

- Verify cold launch without `NoSuchMethodError` (`getCurrentWindowMetrics` on API 26–29).
- Verify SAF-only library import on API 26–32 (zero legacy storage permission requests).
- Verify `READ_MEDIA_AUDIO` + `POST_NOTIFICATIONS` prompts on API 33+.
- Verify edge-to-edge inset clearance and system bar contrast on API 35.
- Verify `android:allowBackup="false"` behavior and absence of `ALLOW_BACKUP` flag.

## 5. Ordinary Beta Smoke (Pre-Public Release Gate)

Before expanding beyond a single trusted tester, install the **ordinary** (non-diagnostic) Release build (`R7.4D` Beta or a future post-Phase-8 Beta build) and run a quick 10-minute smoke covering cold launch, search + `X` clear, playback, notification controls, playlist creation/persistence, backup export, and absence of `R7Diag*` / `Service.dump()` markers.
