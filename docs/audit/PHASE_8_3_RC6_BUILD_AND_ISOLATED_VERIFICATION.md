# Phase 8.3 — RC6 Build Recovery, Offline Verification, and Isolated Physical Verification

Date: 2026-12-31
Branch: `r7-release-hardening`
Application source commit: `a7c9b51` (`HEAD 158abc3`)
Ordinary Release APK: `dist/private-beta/Phase8.3-RC6/Whytify-Mobile-Phase8.3-RC6.apk` (`20,688,918` B, SHA-256 `63FC0889C104B9616D4B01E3E697A6E098DA4A581DC98560F85C29B3B4185427`)
Spare test device: `vivo V2407`, serial `10BE7Z3PAC000LQ`, Android `15` / API `35`, `4096`-byte kernel pages (`720x1612`, `300 dpi`)
Primary owner device (`SM-A176B`, `RZCYA1KNJTE`): **strictly excluded / untouched**
Evidence directory: `target/r7-evidence/phase8-3/` (gitignored)

---

## 1. Command-Runner Hang Diagnosis & Resolution

- **Symptom:** The RC6 release build wrapper (`PID 9120`, started `14:58:39`) appeared stuck for ~3 hours.
- **Confirmed root cause (`COMPLETED — command runner has not returned`):**
  - `build-rc6.log` (`236,986` B, `2,618` lines) had already finished at `15:13:50.396 +05:30` (~15m 10s total, faster than RC4 `~27m 40s` and RC5 `~31m 30s`; only the final 4 crates `[627/630]`–`[630/630]` compiled, no full recompilation).
  - `app-release-unsigned.apk` (`20,599,111` B) was already written at `15:12:56.099 +05:30`, and `scripts/build-android.ps1` completed `BUILD SUCCESSFUL in 2m 1s` (`47 actionable tasks: 15 executed, 32 up-to-date`) and `aapt` manifest verification.
  - During `dx build`'s `Bundling app...` stage (`15:10:40`), `dx` invoked Gradle without `--no-daemon`, spawning a persistent `GradleDaemon 9.1.0` (`PID 6992`, `idleTimeout=10800000` / 3 hours). `PID 6992` inherited the stdout/stderr pipe handles from `PID 9120`'s `2>&1 | Tee-Object ...` pipeline and remained `IDLE` polling `~/.gradle/daemon/9.1.0` every 10 seconds, preventing `Tee-Object` from receiving EOF.
- **Resolution executed:**
  - Verified `PID 6992` was `IDLE` with zero active builds via `gradlew.bat --status`.
  - Executed `gradlew.bat --stop` (`STOP_RC=0`, `1 Daemon stopped`). `PID 6992` stopped gracefully and `PID 9120` exited cleanly immediately afterward without forced termination.
  - Note: `BUILD_RC=` was outside `Tee-Object` in the wrapper command and was not written into `build-rc6.log`.
- **Narrowly scoped future build-runner recommendation (no source/build edits made now):**
  - In `scripts/build-android.ps1`, temporarily set `-Dorg.gradle.daemon=false` in `$env:GRADLE_OPTS` inside a `try { & dx @dxArgs } finally { ... }` block (restoring the previous value immediately after). `gradlew.bat` honors `GRADLE_OPTS`, matching line 291's existing `--no-daemon` flag without globally disabling Gradle daemons or invalidating caches.

---

## 2. Preserved Artifact & Offline Verification

- **Source unsigned APK:** `target/dx/whytify/release/android/app/app/build/outputs/apk/release/app-release-unsigned.apk`
  - Size: `20,599,111` bytes (exact match)
  - SHA-256 (recorded before processing): `C8440757D25A4BF1D45E717F648DA8BF031E0D5145DAF4791650342B6FA8ED52`
  - ZIP integrity (`zipfile.ZipFile.testzip()`): `OK` (`1,031` entries; `classes.dex` `2,704,216` B; `lib/arm64-v8a/libmain.so` `29,255,368` B)
- **Alignment & dev signing:**
  - `zipalign -f -P 16 4` → `target/r7-evidence/phase8-3/app-release-aligned.apk`
  - `apksigner sign` (existing `~/.android/debug.keystore`, `androiddebugkey`) → `dist/private-beta/Phase8.3-RC6/Whytify-Mobile-Phase8.3-RC6.apk`
  - Signed size: `20,688,918` bytes
  - Signed SHA-256: `63FC0889C104B9616D4B01E3E697A6E098DA4A581DC98560F85C29B3B4185427`
- **Offline verification checks (`PASS`):**
  - `apksigner verify --verbose --print-certs`: `Verifies`, `v1=false`, `v2=true`, `v3=true`, signer SHA-256 `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`.
  - `zipalign -c -P 16 -v 4`: `Verification successful` (`1330684 lib/arm64-v8a/libmain.so (OK - compressed)`).
  - `llvm-readelf.exe -l libmain.so`: `4/4` `LOAD` segments aligned to `0x4000` (16 KB).
  - `aapt2` badging/xmltree: `com.suyashyadav21.whytify.poc`, `versionCode=1`, `versionName="0.3.0"`, `minSdkVersion=26`, `targetSdkVersion=35`, `arm64-v8a`, `allowBackup=false`, `fullBackupContent`, `dataExtractionRules`, `networkSecurityConfig`, `MainActivity launchMode=2` (`singleTask`), `SafPickerActivity exported=false`, `debuggable` absent, exact **8 permissions** (`INTERNET`, `ACCESS_NETWORK_STATE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `WAKE_LOCK`, `POST_NOTIFICATIONS`, `READ_MEDIA_AUDIO`, `FOREGROUND_SERVICE`, `com.suyashyadav21.whytify.poc.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION`).
  - Marker scan: **`0/15` forbidden diagnostic/test markers**; **`11/11` retained Phase 8.2/8.3 markers** (`ow-mobile-dl-meta-btn`, `ow-import-footer-back`, `ow-import-footer-next`, `ow-mobile-list-toolbar-split`, `ow-np-preblur`, `whytify-dom.js`, `WhytifyMediaService`, `SafPickerActivity`, `whytify-backup`, `.whytify-wipe-pending`, `android-uris.json`).

---

## 3. Isolated Physical Verification (`vivo V2407`, `10BE7Z3PAC000LQ`, Android 15 / API 35)

### A. Installation, Security & Synthetic Fixtures
- `adb -s 10BE7Z3PAC000LQ install -r` succeeded (`firstInstallTime=2026-12-31 17:47:20`, `lastUpdateTime=2026-12-31 17:47:54`).
- `ALLOW_BACKUP` absent from live `pkgFlags`; `run-as` rejected (`package not debuggable`).
- Cold launch (`am start -W`): `1062 ms` initial, `513 ms` post-restore restart; `state=NONE(0)`, zero autoplay.
- All **14 synthetic fixtures** (`4` under `/sdcard/Music/Whytify_Phase83_Test_20261231/` + `10` under `/sdcard/Download/Whytify_Phase83_Test_20261231/`) verified by SHA-256 before and after testing (`100%` unchanged), plus existing `/sdcard/Music/Through Time.flac` (`25,825,095` B) preserved untouched.

### B. `D01`–`D08` & Backup Fixture Matrix
| ID | Scope Executed | Result | Observations / Honest Scope Notes |
|---|---|---|---|
| `D01` | Export State A (`p83-state-a.json`), Merge `merge-source-v2.json`, Replace back with State A, `am force-stop`, cold relaunch | **`PASS`** | `Phase83 Mix A` & `Phase83 Mix B` restored intact and persisted across cold restart (`TotalTime: 513 ms`); `Phase83 Merged Mix` absent. |
| `D02` | SAF backup picker `KEYCODE_BACK` cancel; pressing `KEYCODE_HOME` immediately during `Merge backup` and resuming | **`PASS`** | Storage UI and playback controls remained responsive after both picker cancel and mid-restore backgrounding. |
| `D03` | Restore `valid-v2-backup.json` containing `Phase83 Synthetic Cast` (`1` episode), inspect `More → Podcasts`, force-stop/relaunch | **`PASS`** | `Subscriptions (1)` and `Phase83 Synthetic Cast` visible; clean flush/halt across `am force-stop`. |
| `D04` | Seeded playlists + SAF grants + `foreign-keep.txt` → `Settings → Privacy → Delete all my data` (`Whytify`) → cold relaunch | **`PASS` (clean wipe)** | Playlists/likes/local library wiped cleanly; zero `Incomplete data reset` banner on Privacy after restart; `foreign-keep.txt`, all 14 fixtures, and `Through Time.flac` untouched. *(Note: interrupted `.whytify-wipe-pending` crash-injection requires a debug/host environment and remains covered by host tests.)* |
| `D05` | Non-clobbering backup `Merge` (`merge-source-v2.json`) + `Find duplicates` check | **`PARTIAL` (host full)** | Backup merge preserved `Phase83 Mix A` alongside `Phase83 Merged Mix`. Duplicate merge/undo-conflict & pre-merge backups remain covered by host synthetic tests (`duplicates::tests`) since the 14 fixtures contain no duplicate track titles. |
| `D06` | Normal save/create playlist responsiveness (`Create a playlist`) | **`HOST ONLY` (fault injection)** | Read-only store write-failure fault injection is debug/host-only per plan; normal playlist creation persisted cleanly. |
| `D07` | SAF `ACTION_OPEN_DOCUMENT_TREE` grant on `/sdcard/Music/Whytify_Phase83_Test_20261231`, scan, Media3 playback (`Synth Alpha` → `Next` `Synth Beta`), cold restart (`NO` autoplay) | **`PASS` (grant/scan/play/restart)** | Scanned `Synth Alpha`, `Synth Beta`, `Synth Gamma` (`foreign-keep.txt` ignored); `dumpsys media_session` confirmed `state=PLAYING(3)`, `Audio playback uid=10259`; persisted across `force-stop` with zero autoplay. *(OS SAF grant revocation requires Android Settings UI / debug receiver and remains covered by host tests.)* |
| `D08` | With `READ_MEDIA_AUDIO` ungranted (`granted=false`): cancel `Add files`, cancel `Add folder`, trigger `Refresh` → `READ_MEDIA_AUDIO` prompt → tap `Don't allow` | **`PASS`** | Picker and permission states reset cleanly; app remained responsive (`D08_PERM_DENY_OK: True`). |

- **Backup JSON validation fixtures (`10/10` tested on-device):**
  - Rejected without opening preview: `invalid-json.json`, `wrong-format.json` (`"This file is not an Whytify backup."`), `unsupported-version-99.json` (`"This backup comes from a newer Whytify. Update first."`), `missing-fields.json` (`"The backup is damaged and was not restored."`), `bad-queue-index.json` (`"Backup contains an invalid saved queue."`).
  - `wrong-types.json` (`"playlists": "NOT_AN_ARRAY"`): `versioned::decode` recovered tolerantly by dropping the malformed field, displaying `0 playlists` in the `Import backup (v2)` preview dialog (cancelled cleanly, zero crash/corruption).
  - `prohibited-urls-v2.json`: Imported via `Replace` and re-exported (`p83-exported-sanitized.json`, `9,378` B); verified `MUST_BE_STRIPPED_*` secrets and all 4 prohibited cover URLs (`127.0.0.1`, `user:pass@`, `content://`, `file:///`) stripped (`secret=False loopback=False userinfo=False content=False file=False`).
  - `valid-v1-backup.json`: Verified `Import backup (v1)` preview dialog opened cleanly (cancelled).
  - `valid-v2-backup.json` & `merge-source-v2.json`: Restored and merged cleanly.

### C. Phase 8.2 UI Corrections (`P8.2-UI01`/`UI02`), Appearance & Regressions
- **`P8.2-UI01` (Liked Songs conditional toolbar):** **`PASS`** across empty (`No liked songs yet`), 1-song (`Play | Shuffle | 1 song / ↓ Download`), 2-song partial (`2 songs / ↓ Download` under count in Row 1; `Default order` `[30,541][290,633]` / `Select` `[515,541][691,633]` on Row 2 with zero wrap), Downloads, and History (`Jan 1, 1970 2 songs` + `Select` inline).
- **`P8.2-UI02` (Bring a playlist footer alignment) & `RC3-BACK-01`:** **`PASS`** across Spotify, Apple Music, and YouTube Link dialogs: `← Back` `[60,1113][196,1207]` (exact flush-start `x1=60`) and `Next` `[373,1113][660,1207]` (exact flush-end `x2=660`, width `287 px` = `153.1 dp` at `300 dpi`); `KEYCODE_BACK` stepped back and closed cleanly with zero panics.
- **`Dark` (Gece) & `Light` (Kağıt) appearance:** **`PASS`** on `Appearance`, `Home`, `Library → Liked`, and `Now Playing` (`Dark` stays intentional dark surface). Android 15 / API 35 status bar and 3-button navigation bar adapted icon contrast cleanly across both `Dark` and `Light`.
- **Previous regressions:** Opaque Queue `#1f1e22` item menu + Back dismiss, Search `Synthetic` + `X` clear, and Privacy (`"No developer telemetry"`, `"Everything is stored on this device."`, zero false `D04` warning) all **`PASS`**. *(Minor pre-existing copy note: first-run Home welcome card still says `"on this computer"`.)*

### D. Android 15 / API 35 Compatibility & Device Hygiene
- **OS / WebView:** `vivo V2407`, Android `15` (`SDK 35`), WebView `159.0.8154.107`, `4096`-byte kernel pages (16 KB runtime page-size execution remains **`PENDING`**).
- **Runtime behavior on API 35:** Edge-to-edge inset clearance and light/dark system bar contrast verified; `POST_NOTIFICATIONS` runtime prompt surfaced on playback (`granted=true` after user prompt/testing); `READ_MEDIA_AUDIO` prompt surfaced only on explicit `Refresh` (`granted=false` after `Don't allow`); `FOREGROUND_SERVICE_MEDIA_PLAYBACK` active under `targetSdk=35` without `ForegroundServiceStartNotAllowedException`.
- **Logcat crash scan:** `0` crashes, `0` Rust panics, `0` `AlreadyBorrowedError`, `0` JNI errors in `com.suyashyadav21.whytify.poc` (the 6 `FATAL EXCEPTION` entries in global logcat were `UiAutomationService` shell errors during `uiautomator dump` retries).
- **Settings diff (`settings-before.txt` and `settings-before-run.txt` vs `settings-after.txt`):** **`NONE` (`0` differences)**.
- **Temporary `/sdcard/p83_*` & `p83-state-a.json`:** Cleaned; all 14 synthetic fixtures and historical APKs preserved intact.
