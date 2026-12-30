# Phase 8 — Android Compatibility Matrix

Date: 2026-12-30  
Branch: `r7-release-hardening`  
Package (PoC): `com.suyashyadav21.whytify.poc` (`versionCode="1"`, `versionName="0.3.0"`)  
SDK Targets: `minSdkVersion="26"` (Android 8.0), `targetSdkVersion="35"` (Android 15)  
ABI: `arm64-v8a` only (no 32-bit `armeabi-v7a` or `x86_64` shipped yet).

## API-Level Compatibility Matrix

| API Level | Android Version | Storage / Permissions | Backup / Extraction | Key API Guards & Risks | Verification Status |
|---|---|---|---|---|---|
| 26–28 | 8.0–9.0 | **SAF only** (`ACTION_OPEN_DOCUMENT` / `ACTION_OPEN_DOCUMENT_TREE` + `takePersistableUriPermission`). No `READ_EXTERNAL_STORAGE`. | `android:allowBackup="false"` + `backup_rules.xml` (`fullBackupContent`). | `getCurrentWindowMetrics()` guarded by `sdk_int >= 30` (`tao`); `WebViewAssetLoader` used instead of `file://`; `allowFileAccess = false` safe. Risk: older WebView Chromium engines may lack modern CSS features (`backdrop-filter`, `content-visibility: auto`). | **Static audit PASS; runtime `PENDING`** |
| 29 | 10 | SAF only (Scoped Storage transition). | `allowBackup="false"` + `backup_rules.xml`. | `MediaStore.MediaColumns.RELATIVE_PATH` / `VOLUME_NAME` guarded by `SDK_INT >= 29`. `allowFileAccess = false` prevents legacy file URI leakage. | **Static audit PASS; runtime `PENDING`** |
| 30 | 11 | SAF only. | `allowBackup="false"` + `backup_rules.xml`. | `getCurrentWindowMetrics()` active (`sdk_int >= 30`). `16 KB` alignment irrelevant on 4 KB kernels, safe either way. | **Static audit PASS; runtime `PENDING`** |
| 31–32 | 12–12L | SAF only. | `allowBackup="false"` + `data_extraction_rules.xml` (`<cloud-backup>` + `<device-transfer>`). | Splash screen `values-v31/styles.xml` / `values-night-v31/styles.xml`. Foreground service launch restrictions apply (media playback triggered from visible user action). | **Static audit PASS; runtime `PENDING`** |
| 33 | 13 | `READ_MEDIA_AUDIO` (runtime) + `POST_NOTIFICATIONS` (runtime) + SAF. | `allowBackup="false"` + `data_extraction_rules.xml`. | `ACTION_DEVICE_IDLE_MODE_CHANGED` receiver registered with `RECEIVER_NOT_EXPORTED` on API 33+. `MediaStore` scan runs only when `READ_MEDIA_AUDIO` granted. | **Static audit PASS; runtime `PENDING`** |
| 34 | 14 | `READ_MEDIA_AUDIO` + `POST_NOTIFICATIONS` + `FOREGROUND_SERVICE_MEDIA_PLAYBACK` + SAF. | `allowBackup="false"` + `data_extraction_rules.xml`. | `foregroundServiceType="mediaPlayback"` explicitly declared on `WhytifyMediaService`. | **Static audit PASS; runtime `PENDING`** |
| 35 | 15 | Same as API 34 (`targetSdkVersion="35"`). | `allowBackup="false"` + `data_extraction_rules.xml`. | Edge-to-edge enforcement active on API 35+; system bar styling verified in `WhytifyAudioBridge.applySystemBars`. `libmain.so` ELF `LOAD` `0x4000` + `zipalign -c -P 16 -v 4` **PASS (`OK - compressed`, `extractNativeLibs="true"`)**. | **Offline PASS (compressed); runtime `PENDING`** |
| 36–37 | 16–17 | Same as API 35. | `allowBackup="false"` + `data_extraction_rules.xml` (`ALLOW_BACKUP` absent in live `pkgFlags`). | Phase 8.1 APK (`66b4328`, `39C3E78A...7A4`) installed on **`SM-A176B`**: automated core **PASS** (`516 ms` cold, no autoplay, Search/`X`, `"Movie soundtracks"` fixed, Backup UI, `SmartPlaylistDialog`, Album, More, SAF open, `SETTINGS_DIFF=NONE`, `0` crashes); playback/BT/SAF-cancel/Privacy-capture remain **`PENDING`**. | **Phase 8.1 `PARTIAL PASS`** |

## Hardware & Environment Gaps

1. **No physical API 26–36 testing yet**: All real-device runs so far are on a single `SM-A176B` (Android 17 / API 37, ARM64, Exynos).
2. **Existing local AVD**: `Medium_Phone_API_37.0` (`x86_64`, `RAM_GB_FREE = 7.3 / 15.7 GB`) exists on the host machine but is API 37 and `x86_64` (cannot run the `arm64-v8a`-only APK without adding an `x86_64` build target). Do not provision new AVDs or system images without explicit approval.
3. **Google Play 16 KB requirement**: Satisfied for `lib/arm64-v8a/libmain.so` (all 4 `LOAD` segments aligned to `0x4000`). Re-verified on every release APK.
4. **Desktop-only features intentionally absent/hidden on Android**: `yt-dlp`, Windows SMTC/media overlay, Discord Rich Presence, scrobbling Keyring storage (writes fail explicitly), filesystem folder watchers, M3U8/CSV export.
5. **Release R8 / ProGuard**: Enabled in Gradle release builds with keep rules in `android/proguard-rules.pro` for `dev.dioxus.main` and `com.suyashyadav21.whytify.poc`. Keep rules must be updated to `com.suyashyadav21.whytify` during production cutover.
6. **JDK toolchain**: Use Temurin JDK 17 (`JAVA_HOME`) for `lintVitalRelease` / `assembleRelease` (`JDK 25.0.3` breaks AGP lint).
