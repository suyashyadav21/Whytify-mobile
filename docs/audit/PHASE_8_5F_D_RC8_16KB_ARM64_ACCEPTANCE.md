# Phase 8.5F-D — Genuine native ARM64 16 KiB acceptance (`SM-A566B`)

Date: 2027-01-01 (Asia/Calcutta).  
Artifact: **RC8** (`dist/private-beta/Phase8.5E-RC8/Whytify-Mobile-Phase8.5E-RC8.apk`, `20,614,991` B, SHA-256 **`825A54554910A9362F174D67FBB2171A1E2527EED160B8F00A4BFF508EE6D257`**).  
Device: **Samsung Galaxy A56 5G (`SM-A566B_KR1`)** via Samsung Remote Test Lab (`localhost:34098`, Korea Gumi), Android 16 / **API 36**, native **`arm64-v8a`**, **`PAGE_SIZE=16384`**, **`pageSizeCompat=0`**, `NAV_MODE=0` (3-button nav), `1080×2340 @ 450 dpi`, WebView `134.0.6998.135`.  
Evidence folder: `target/r7-evidence/phase8-5f-d-rtl-16k/`.

**Result: PASS — Genuine native ARM64 16 KiB runtime compatibility gate CLOSED.**

## 1. Irrefutable 16 KiB enforcement proof

- `adb shell getconf PAGE_SIZE` → **`16384`**.
- `dumpsys package com.suyashyadav21.whytify.poc` → **`primaryCpuAbi=arm64-v8a`**, **`pageSizeCompat=0`** (no compatibility fallback mode).
- `nativeloader` loaded `lib/arm64/libmain.so`: **`ok`**.
- **Negative control (observed naturally on the same device):** preinstalled Samsung OneDrive (`OneDrive_Samsung_v3`, PIDs `22452/22478/22545`) crashed repeatedly with:
  `java.lang.UnsatisfiedLinkError: dlopen failed: ".../libmaesdk.so" program alignment (4096) cannot be smaller than system page size (16384)`.
  This confirms strict kernel 16 KiB enforcement with zero compatibility fallback.

## 2. Runtime verification results

- **Install & cold launch:** `Success`, **`346 ms`** (`WaitTime: 348 ms`), PID `21354`, `NONE(0)` / speed `0.0` (no autoplay).
- **Force-stop / relaunch:** PID `21354` → `22205`, `NONE(0)` / speed `0.0` (no autoplay).
- **UI & offline state:** crisp Welcome, Search, Library, More, and clean offline Discovery banner (`"You're offline. Local music and saved playlists are still ready."` + `Try again`).
- **3-button navigation (`01`–`05`):** zero overlap, zero double padding across all 4 tabs. *(Same minor P3 `ANDROID-INSETS-02` gray contrast scrim observed on `SM-A566B` 3-button bar.)*
- **Keyboard (IME, `03-ime-open-3btn.png`):** clean lift with zero overlap or duplicate gap.
- **Landscape + display cutout (`06-landscape-cutout.png`):** clean left cutout padding and right-side 3-button nav bar clearance (`accelerometer_rotation` & `user_rotation` restored in `finally`).
- **SAF local audio (`12-library-local.png`):** selected `rc8-tagged-tone-1.flac` cleanly via DocumentsUI (`Audio → Fixture Artist A → Fixture Album A`).
- **Active FG playback (advancing):** `PLAYING(3)`, **`2,741 ms` → `5,737 ms`** (`buffered 36,000 ms`, `speed 1.0`, `RC7 Test Tone Alpha`, `Fixture Artist A`).
- **Foreground service & Media3 notification:** `WhytifyMediaService`, `isForeground=true`, `foregroundId=1001`, `types=0x00000002` (`mediaPlayback`), `startForegroundCount=1`, `targetSdkVersion=35`, `category=transport`, `groupKey=media3_group_key`, `actions=2`, `vis=PUBLIC`.
- **Background playback (`KEYCODE_HOME`):** **`PLAYING(3)`**, pos **`14,739 ms`**, speed `1.0`.
- **HOT return:** **`48 ms`** (`WaitTime: 53 ms`), PID `22205` unchanged.
- **Pause:** **`PAUSED(2)`**, pos **`17,169 ms`**, speed `0.0`.
- **Whytify errors:** **`0`** (zero linker, JNI, `UnsatisfiedLinkError`, `SIGSEGV`, `SIGABRT`, `AlreadyBorrowedError`, or ANR hits).

## 3. Remaining release gates

- **Closed:** `ANDROID-INSETS-01` (P1, Phase 8.5F-B), **Genuine native ARM64 16 KiB runtime** (Phase 8.5F-D), landscape & display cutout (Phase 8.5F-D).
- **Still pending before `v1.0.0`:**
  1. **API 27 (`F-01L`) active/background playback** (optional/remaining older-API gap).
  2. **Final privacy notice approval** (`docs/PRIVACY_NOTICE_DRAFT.md`).
  3. **Offline production keystore & package ID cutover** (`com.suyashyadav21.whytify`, `v1.0.0` / `versionCode = 1`).
  4. *(Deferred P3 polish)* **`ANDROID-INSETS-02`** — 3-button nav bar contrast scrim (`isNavigationBarContrastEnforced = false`).
