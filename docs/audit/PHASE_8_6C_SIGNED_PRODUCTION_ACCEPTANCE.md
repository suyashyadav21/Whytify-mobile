# Phase 8.6C — Signed Production APK Acceptance & Safe Side-by-Side Migration

Date: 2027-01-01 (Asia/Calcutta). Branch: `r7-release-hardening`. Baseline: `6afd532` (Phase 8.6B).  
Artifact: **`dist/release/v1.0.0/Whytify-v1.0.0-arm64.apk`**  
Signed APK SHA-256: **`22605735EC426F2623647023A104A2257B3DA3608C1A4B538FDBC05D4E81F798`**  
Production cert SHA-256: **`8ede08a7d5c22479e29eec25c276d3fad5c5eac36607b97e84891cef2d38e340`** (RSA 4096, `v2=true`, `v3=true`, 1 signer).

**Verdict: CONDITIONAL GO for private production use (owner migration + 3-button nav + SAF playback pending owner confirmation). Public release: HOLD pending production 16 KiB RTL run & final effective date.**

## 1. Signed artifact & JNI verification

- **SHA-256:** `22605735EC426F2623647023A104A2257B3DA3608C1A4B538FDBC05D4E81F798` (**MATCH**).
- **`apksigner verify --verbose --print-certs`:** **`Verifies`**, `v1=false`, `v2=true`, `v3=true`, `1` signer, RSA 4096, cert `8ede08a7...e340`.
- **`zipalign -c -P 16 4`:** **`0` (PASS)**.
- **Manifest:** `com.suyashyadav21.whytify`, `versionCode='1'`, `versionName='1.0.0'`, `application-label:'Whytify'`, `sdkVersion:'26'`, `targetSdkVersion:'35'`, `native-code:'arm64-v8a'`, `allowBackup=false`, `com.suyashyadav21.whytify.androidx-startup`.
- **Privacy notice bundled inside APK?** **`NO` (`PRIVACY_ENTRIES_IN_APK=0`)** — correcting `docs/PRIVACY_NOTICE_DRAFT.md` requires **no APK rebuild**.
- **Prior APKs intact (`SHA256SUMS.txt` match):** RC7 (`BC7B5B20...66BC`), RC8 (`825A5455...257`), RC9 (`1FB48947...DD52`).
- **8 migrated JNI refs vs 7 release exports reconciled:** the 8th ref (`src/android.rs:757`, `nativeDumpHostDiagnostics`) is gated behind `#[cfg(feature = "lifecycle-diagnostics")]` and correctly excluded from the ordinary production build. All 7 required release exports (`nativeOnState`, `nativeOnPosition`, `nativeOnError`, `nativeOnSafPicked`, `nativeOnLocalLibraryResult`, `nativeOnBackupResult`, `nativeOnTransport`) are present with `POC_JNI_EXPORTS=0`.

## 2. Side-by-side clean production acceptance (`SM-A176B`, `RZCYA1KNJTE`, API 37)

Evidence folder: `target/r7-evidence/phase8-6c-prod/`.

- **Coexistence:**
  - `.poc`: `com.suyashyadav21.whytify.poc` (untouched, cert `[bba57d7b]`).
  - Prod: `com.suyashyadav21.whytify` (`versionCode=1`, `versionName=1.0.0`, cert **`[fc59ea06]`**).
- **Cold launch & native lib:** **`569 ms`** (`WaitTime: 573`), `lib/arm64/libmain.so` loaded **`ok`**, `NONE(0)` (no autoplay).
- **UI & navigation (`01-prod-welcome.png`):** clean `Welcome to Whytify`, 2×2 starter cards, Moods, Search, Library, More, Settings, Appearance — all responsive.
- **IME (`02-prod-ime.png`):** clean flush lift above Samsung keyboard, zero duplicate gap.
- **Gece & Kağıt gesture nav (`03-prod-kagit-gesture.png`):** `top=(233,230,223)`, `bot=(233,230,223)` (exact `#e9e6df`, zero scrim, zero overlap).
- **In-process Activity recreation (`uiMode` toggle, restored in `finally`):** 2× `wm_relaunch_resume_activity` inside **same `PID 28331`**, zero errors.
- **Force-stop & cold relaunch:** **`569 ms`** (`WaitTime: 580`), `NONE(0)` (no autoplay).
- **Errors:** **`FILTERED_ERROR_HITS=0`** (no crashes, ANRs, Rust panics, JNI errors, linker errors, or `SecurityException`).
- **Pending interactive / owner checks on prod package:** SAF synthetic playback (`whytify-prod-tone-1.flac` already pushed to `/sdcard/Music/WhytifyProdTest/`), Media3 FG/BG/seek/next/prev, and 3-button nav visual pass on `com.suyashyadav21.whytify`.

## 3. Device settings restoration

**Zero drift** — every captured setting matched pre-test identically:
- `nav_mode`: `2` → `2`
- `always_finish_activities`: `null` → `null`
- `ui_night_mode`: `2` → `2`
- `accelerometer_rotation` / `user_rotation`: `0/0` → `0/0`
- `screen_brightness` (`mode=1`): `88` → `88`
- `font_scale` / `display_size` / `display_density`: `1.0` / `1080×2340` / `450 (480)` → identical
- Display: **`KEYCODE_SLEEP`** sent (off). Playback: **`NONE(0)`** (not playing).

## 4. Owner-controlled personal migration gate

*(Not performed automatically — owner action required.)*

1. Open **`Whytify PoC`** → **Settings → Storage → Export backup** → save to a private location *(warning: backup JSON is **unencrypted**; keep it private and never commit/upload it)*.
2. Confirm the exported JSON file is non-empty and readable.
3. Open **`Whytify`** (`com.suyashyadav21.whytify`) → **Settings → Storage → Restore backup** → select the JSON → choose **Replace** *(safe while production contains zero personal data)*.
4. Verify playlists, smart playlists, Liked Songs, listening history, appearance/playback settings, podcast subscriptions, and saved queue (no autoplay), including persistence after force-stop/relaunch.
5. Manually re-grant `READ_MEDIA_AUDIO`, re-select SAF local folders, rescan local music, and re-download offline tracks as needed.
6. **Keep `Whytify PoC` installed and untouched** until migration is independently verified.

## 5. Privacy notice corrections (`docs/PRIVACY_NOTICE_DRAFT.md`)

All 11 corrections applied against verified source code (desktop `docs/PRIVACY.md` preserved untouched; effective date kept pending publication):
- Removed claim that data only leaves the device via manual backup.
- Disclosed startup `www.youtube.com/youtubei/v1/visitor_id`, default-ON **`home_discover: true`** (`src/store/customize.rs:133`), search terms, track IDs, and stream URL prefetch (`www.youtube.com/youtubei/v1/player`).
- Verified actual opt-in defaults (`lyrics_enabled`, `radio_enabled`, `podcasts_enabled`, `provider_audius`, `provider_jamendo`, `provider_archive` all `false`).
- Disclosed Nostr public playlist sharing vs desktop-only Listen Together, `yt-dlp`, Discord RPC, and OS Keyring scrobbling.
- Disclosed plain HTTP & HTTPS support for user-selected radio/podcast hosts.
- Updated children's privacy & clearing-data caveats (exported backups & previously shared data remain).
- Made GitHub Private Vulnerability Reporting conditional and warned users not to post sensitive info in public GitHub Issues.

## 6. Minimal production 16 KiB compatibility gate (Samsung RTL, owner approval required)

Because JNI symbols changed from `com_suyashyadav21_whytify_poc` → `com_suyashyadav21_whytify`, RC8 16 KiB evidence does not substitute for direct production runtime proof. When approved, reserve **Galaxy A56 5G (Android 16, Dedicated 16KB Page Size)** in Samsung RTL and run:

1. Verify `adb shell getconf PAGE_SIZE` = `16384` and `primaryCpuAbi=arm64-v8a`.
2. Install signed **`Whytify-v1.0.0-arm64.apk`** (`22605735...F798`); verify `pageSizeCompat=0` and `libmain.so` loaded `ok`.
3. Cold launch (no autoplay), tap Home/Search/Library/More, verify SAF + advancing `PLAYING(3)` + `WhytifyMediaService` FGS notification (`id=1001`) + BG `PLAYING(3)` + HOT return + pause.
4. Confirm `0` Whytify linker/JNI/crash/ANR errors; disconnect (`adb disconnect`) and release the slot.

## 7. Retained API coverage limitations & release blockers

- **API 26:** no direct runtime coverage.
- **API 27 (`F-01L`):** partial coverage; active/background playback **`DEFERRED / NOT VERIFIED`** (Firebase Spark quota exhausted).
- **API 28–34:** no direct runtime coverage.
- **Remaining public release blockers:**
  1. Owner backup export/restore migration + live SAF/playback/3-button check on `com.suyashyadav21.whytify`.
  2. Production `Whytify-v1.0.0-arm64.apk` verification on genuine ARM64 16 KiB (`SM-A566B` RTL).
  3. Final privacy notice effective date on actual publication day, tag `v1.0.0`, and GitHub Release.
