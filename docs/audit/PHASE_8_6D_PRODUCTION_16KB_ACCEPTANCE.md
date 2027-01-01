# Phase 8.6D — Final Signed Production 16 KiB Runtime Acceptance (`SM-A566B`)

Date: 2027-01-01 (Asia/Calcutta). Branch: `r7-release-hardening`. Baseline: `edd0ecb` (Phase 8.6C-A).  
Artifact: **`dist/release/v1.0.0/Whytify-v1.0.0-arm64.apk`**  
Signed APK SHA-256: **`22605735EC426F2623647023A104A2257B3DA3608C1A4B538FDBC05D4E81F798`**  
Production cert SHA-256: **`8ede08a7d5c22479e29eec25c276d3fad5c5eac36607b97e84891cef2d38e340`**  
Device: **Samsung Galaxy A56 5G (`SM-A566B`)** via Samsung Remote Test Lab (`localhost:40830`), Android 16 / **API 36**, native **`arm64-v8a`**, **`PAGE_SIZE=16384`**, **`pageSizeCompat=0`**, `NAV_MODE=0` (3-button nav), `1080×2340 @ 450 dpi`, WebView `134.0.6998.135`.  
Evidence folder: `target/r7-evidence/phase8-6d-prod-16k/`.

**Result: `PASS` — Direct production `Whytify v1.0.0` genuine native ARM64 16 KiB runtime gate CLOSED.**  
**Verdict: `GO` for public release preparation (Phase 8.7).**

## 1. Irrefutable 16 KiB enforcement proof

- `adb -s localhost:40830 shell getconf PAGE_SIZE` → **`16384`**.
- `dumpsys package com.suyashyadav21.whytify` → `versionCode=1`, `versionName=1.0.0`, `primaryCpuAbi=arm64-v8a`, **`pageSizeCompat=0`**, `signatures:[fc59ea06]` (distinct production cert).
- `nativeloader` loaded `lib/arm64/libmain.so`: **`ok`**.
- **Live negative control (observed naturally on the exact same device):** preinstalled Samsung OneDrive (`OneDrive_Samsung_v3`, PIDs `21306/21324/21400/21521/21544/21568/21584/21621/21646`) repeatedly crashed with:
  - `dlopen failed: ".../libmaesdk.so" program alignment (4096) cannot be smaller than system page size (16384)`
  - `dlopen failed: ".../libc++_shared.so" program alignment (4096) cannot be smaller than system page size (16384)`
  This confirms strict kernel 16 KiB enforcement with zero compatibility fallback.

## 2. Production runtime verification results

- **Install & cold launch:** `Success`; **`1,131 ms`** (`WaitTime: 1,132`, first init), `NONE(0)` (no autoplay).
- **3-button navigation — Gece (`01b-16k-welcome-3btn-gece.png`):** status **`(15,15,14)`**, nav **`(15,15,14)`** (exact `#0f0f0e`, crisp white glyphs, zero gray scrim, zero overlap, zero double padding).
- **3-button navigation — Kağıt (`03-16k-kagit-3btn.png`):** status **`(232,230,224)`**, nav **`(232,230,224)`** (matches `#e9e6df`, **zero dark or gray scrim**, crisp dark glyphs, zero overlap, zero double padding). **`ANDROID-INSETS-01` & `ANDROID-INSETS-02` verified fixed on production.**
- **IME under 3-button nav (`02-16k-ime-3btn.png`):** clean flush lift directly above Samsung keyboard, zero duplicate gap.
- **Live SAF & production JNI (`10-16k-after-saf.png`):** `com.suyashyadav21.whytify/.SafPickerActivity` opened DocumentsUI cleanly; selected synthetic `whytify-16k-tone-1.flac`; displayed **`RC7 Test Tone Alpha` · `Fixture Artist A` · `Local · 0:36`**, proving live production JNI callback & local FLAC metadata decode on 16 KiB hardware.
- **Advancing FG playback:** `PLAYING(3)`, **`2,704 → 8,718 ms`** (`buffered 36,000 ms`, `speed 1.0`).
- **Media3 Foreground Service:** `com.suyashyadav21.whytify/.WhytifyMediaService`, `isForeground=true`, `foregroundId=1001`, `types=0x00000002` (`mediaPlayback`), `targetSdkVersion=35`, `category=transport`, `groupKey=media3_group_key`, `actions=2`, `vis=PUBLIC`.
- **Background playback (`KEYCODE_HOME`):** `PLAYING(3)`, **`14,715 ms`**.
- **HOT return:** **`47 ms`** (`WaitTime: 51`).
- **Pause:** `PAUSED(2)`, **`17,174 ms`**, `speed 0.0`.
- **Force-stop & cold relaunch:** **`324 ms`** (`WaitTime: 329`), `NONE(0)` (no autoplay).
- **Error logcat:** **`0` Whytify errors** (only harmless Android `ApexCodecsLazy` optional codec info log on PID `19831` and unrelated preinstalled OneDrive 4 KiB crashes + system `googlequicksearchbox` warning).
- **Cleanup:** synthetic folder `/sdcard/Music/Whytify16kTest` removed cleanly (`rm -rf`).

## 3. Retained API runtime coverage limitations

- **API 26:** no direct runtime coverage.
- **API 27 (`F-01L`):** partial coverage (RC7 install/launch/SAF fd); active/background playback **`DEFERRED / NOT VERIFIED`** (Firebase Spark quota exhausted).
- **API 28–34:** no direct runtime coverage.
- **Direct production verified:** **API 36 genuine 16 KiB** (`SM-A566B`, Phase 8.6D) and **API 37 4 KiB** (`SM-A176B`, Phases 8.6C & 8.6C-A).

## 4. Remaining items before public release (Phase 8.7)

1. Owner releases Samsung RTL **`localhost:40830`** (`adb disconnect localhost:40830` + **Return / Release** in RTL).
2. Set the actual publication date in `docs/PRIVACY_NOTICE_DRAFT.md` (draft approved).
3. Prepare release notes, tag `v1.0.0`, and publish GitHub Release with `Whytify-v1.0.0-arm64.apk`, `SHA256SUMS.txt`, and public cert fingerprint `8ede08a7d5c22479e29eec25c276d3fad5c5eac36607b97e84891cef2d38e340` *(only when owner explicitly instructs)*.
