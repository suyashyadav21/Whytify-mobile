# Phase 8.6C-A — Production Physical Acceptance & Owner Migration

Date: 2027-01-01 (Asia/Calcutta). Branch: `r7-release-hardening`. Baseline: `9faeb94` (Phase 8.6C).  
Artifact: **`dist/release/v1.0.0/Whytify-v1.0.0-arm64.apk`**  
Signed APK SHA-256: **`22605735EC426F2623647023A104A2257B3DA3608C1A4B538FDBC05D4E81F798`**  
Production cert SHA-256: **`8ede08a7d5c22479e29eec25c276d3fad5c5eac36607b97e84891cef2d38e340`**

**Verdict: `GO` for private production use. Public release: `HOLD` pending direct production 16 KiB RTL verification (`SM-A566B`) & privacy notice effective date.**

## 1. Owner migration status (no personal data logged)

- Owner exported backup from `Whytify PoC` (`com.suyashyadav21.whytify.poc`) and restored it into production `Whytify v1.0.0` (`com.suyashyadav21.whytify`) using **Replace**.
- Treated production installation as containing valuable personal data: **no** wipe, reset, clear, repeat restore, or `.poc` uninstall performed.
- No personal track names, backup contents, or private paths are recorded in this report or evidence folder.
- Both packages coexist cleanly (`POC_PRESENT=YES`, `PROD_PRESENT=YES`).
- Post-migration cold restart (`force-stop` + relaunch) preserved restored state with **no autoplay** (`NONE(0)`).

## 2. Outstanding physical acceptance (`SM-A176B`, `RZCYA1KNJTE`, API 37)

Evidence folder: `target/r7-evidence/phase8-6c-a-prod/` (privacy-safe; zero track names).

- **Cold launch after `force-stop`:** **`424 ms`** (`WaitTime: 427`), `NONE(0)` (no autoplay).
- **Advancing FG playback & live JNI:** `PLAYING(3)`, **`0 → 2,942 ms`** (`buffered 2,681 → 6,521 ms`). Confirms live `nativeOnState` & `nativeOnPosition` JNI callbacks on `com.suyashyadav21.whytify`.
- **Media3 Foreground Service:** `ServiceRecord{7189bd0 u0 com.suyashyadav21.whytify/.WhytifyMediaService}`, `isForeground=true`, `foregroundId=1001`, `types=0x00000002` (`mediaPlayback`), `category=transport`, `groupKey=media3_group_key`, `actions=3`, `vis=PUBLIC`.
- **MediaSession transport controls:** `next` → `PLAYING(3)`, `previous` → `PLAYING(3)` (clean transitions).
- **Background playback (`KEYCODE_HOME`):** `PLAYING(3)`, **`2,948 ms`**.
- **HOT return:** **`86 ms`** (`WaitTime: 108`).
- **Genuine in-process Activity recreation during ACTIVE playback (`uiMode` `0x200`, restored in `finally`):**
  - Before: `PID 32712`, `PLAYING(3)` **`5,948 ms`**.
  - Recreate #1 (`uiMode night no`, diff `200`): `wm_relaunch_resume_activity` → `wm_on_idle_called` (**`290 ms`**), **`SAME_PID=True` (`32712`)**, `PLAYING(3)` **`8,953 ms`**.
  - Recreate #2 (`uiMode night yes`, diff `200`): `wm_relaunch_resume_activity` → `wm_on_idle_called` (**`264 ms`**), **`SAME_PID=True` (`32712`)**, `PLAYING(3)` **`11,979 ms`**.
  - **Same `ServiceRecord{7189bd0}`** (`isForeground=true`, `foregroundId=1001`, zero duplicate service creation).
- **UI Pause (proves live JNI round-trip after recreation):** **`PAUSED(2)`**, **`14,863 ms`**.
- **Errors:** **`FILTERED_ERROR_HITS=0`** (no crashes, ANRs, Rust panics, JNI failures, linker errors, or `SecurityException`).

**Owner-assisted items (optional quick manual check before publishing):**
- Re-grant `READ_MEDIA_AUDIO` / SAF local folders inside production `Whytify` and confirm local playback (synthetic fixture remains at `/sdcard/Music/WhytifyProdTest/whytify-prod-tone-1.flac`).
- Quick 3-button nav visual check on `com.suyashyadav21.whytify` (already fixed and verified on identical code in RC9 + `DEX_HAS_CONTRAST_FIX=True` in production APK; Kağıt gesture nav already verified exact `#e9e6df` in Phase 8.6C).

## 3. Device settings restoration

**Zero drift** — every captured setting matched identically:
- `nav_mode`: `2` → `2`
- `always_finish_activities`: `null` → `null`
- `ui_night_mode`: `2` → `2`
- `accelerometer_rotation` / `user_rotation`: `0/0` → `0/0`
- `screen_brightness` (`mode=1`): `88` → `88`
- `font_scale`: `1.0` → `1.0`
- Final playback: **`PAUSED(2)`** (`14,863 ms`). Display: **off** (`KEYCODE_SLEEP`).

## 4. Production 16 KiB Samsung Remote Test Lab procedure (NOT started)

Use **Samsung Remote Test Lab → Galaxy A56 5G (`SM-A566B_KR1`, Android 16, Dedicated 16KB Page Size)** with synthetic fixtures only (`whytify-prod-tone-1.flac`, zero personal data):

1. Connect RDB, run `adb devices -l`, and target the exact remote serial.
2. Verify `adb shell getconf PAGE_SIZE` = **`16384`** and `ro.product.cpu.abilist` includes `arm64-v8a`.
3. Install signed **`Whytify-v1.0.0-arm64.apk`** (`22605735EC426F2623647023A104A2257B3DA3608C1A4B538FDBC05D4E81F798`).
4. Verify `dumpsys package com.suyashyadav21.whytify` reports `primaryCpuAbi=arm64-v8a` and **`pageSizeCompat=0`**, and `logcat` shows `libmain.so` loaded **`ok`**.
5. Cold launch (`NONE(0)`, no autoplay), push `whytify-prod-tone-1.flac`, select via SAF (`nativeOnSafPicked` live callback), play explicitly, verify advancing FG `PLAYING(3)`, `WhytifyMediaService` FGS notification (`id=1001`, `mediaPlayback`), BG `PLAYING(3)`, HOT return, and pause.
6. Confirm **`0`** Whytify linker/JNI/crash/ANR errors; run `adb disconnect` and click **Return / Release** in RTL.

## 5. Privacy notice & remaining release blockers

- **Privacy notice (`docs/PRIVACY_NOTICE_DRAFT.md`):** **approved for release preparation**; keep **effective date pending actual publication**.
- **Retained API runtime coverage limitations:**
  - API 26: no direct runtime coverage.
  - API 27 (`F-01L`): partial coverage; active/background playback **`DEFERRED / NOT VERIFIED`** (Firebase Spark quota exhausted).
  - API 28–34: no direct runtime coverage.
- **Remaining public release blockers:**
  1. Direct production `Whytify-v1.0.0-arm64.apk` 16 KiB RTL verification (`SM-A566B`).
  2. Owner confirmation of migrated SAF/local-music rescan & 3-button nav spot-check.
  3. Set privacy notice effective date on publication day, tag `v1.0.0`, and publish GitHub Release.
