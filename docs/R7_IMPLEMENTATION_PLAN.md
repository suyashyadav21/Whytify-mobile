# Whytify Mobile — R7 Implementation Plan (Release Hardening & Production Prep)

**Status:** Approved with Amendments (2026-12-22) — JDK 17 Installed; R7.3B Mobile UI/UX Refinement In Progress  
**Date:** 2026-12-22  
**Branch:** `r7-release-hardening` (branched from R6 conditional closure `c31f948` on `r6-advanced-audio`; `main` preserved at `35bf273`; `r4-local-library-wip` at `ac36238`; `r5-online-streaming` at `0f2af84`)  
**Production Target:** `com.suyashyadav21.whytify`, `versionName = "1.0.0"`, `versionCode = 1` (currently `com.suyashyadav21.whytify.poc`)

> **Scope Notice:** Offline R7.1–R7.4 hardening and R7.3B mobile UI/UX refinement are authorized. No APK builds, ADB commands, phone connection, production key generation, application ID cutover, R7.5A implementation, pushes, merges, or tags yet.

### Approved R7.3B — Mobile UI/UX Refinement (Release Blockers Added)
- **JDK 17 (Approved & Installed):** Eclipse Temurin JDK `17.0.21.1` installed; `scripts/build-android.ps1` selects JDK 17 for the Android build process. Android Studio bundled JBR (`25.0.3`), Gradle (`9.1.0`), AGP (`8.7.0`), and Kotlin (`2.0.20`) remain untouched. Note: the Temurin MSI installer updated Windows Machine `JAVA_HOME`/`Path` (non-admin shell; User `JAVA_HOME` remains Android Studio JBR `25.0.3`; prior Machine `JAVA_HOME` value is unrecorded). Lint is **not** marked resolved until `:app:lintVitalAnalyzeRelease` passes on an actual Release build.
- **R7.3B Status (Offline Complete; Physical Verification Pending):** Commits `b85ec83`, `2661fcb`, `7a3bd83` plus completeness follow-up (adaptive `<400px` two-row mini-player keeping `Previous` + `Like` + `Play/Pause` + `Next`, `44dp` compact icon/tab targets, `54×48px` switch hit area, `Cover` `fallback_src` to cached thumbnail, page/sheet/like/cover transitions).
- **Known Local Artwork Note:** Raising `COVER_PX` (`320 -> 512`) improves **newly scanned** local covers only. Existing cached `320px` files in `covers/<hash>.jpg` stay untouched (no cache wipe or forced rescan); they will upgrade naturally only if a user manually refreshes metadata or clears artwork cache.
- **Release-Blocking UI Defects:** Search narrow table layout, History overlapping header/timestamps & missing titles, Library non-responsive `+ Add` menu & empty state spacing, shared toggle switch `48×48px` circle distortion, Appearance segmented-control overflow, Playback `"Windows controls the output device."` text/overflow & desktop `A–B loop` shortcut hint.
- **Polish & Parity:** Home header logo aspect/width, Now Playing high-res artwork URL upgrade, Mini-Player Previous + synced Like/unlike controls, On this device compact toolbar, Android About repo URL (`Whytify-mobile`) + description + Cargo version, compositor-friendly transitions respecting Animations / reduced motion / Low Power Mode, and global layout audit.
- **Preserved Design Doc:** `docs/R7_5A_BACKUP_RESTORE_DESIGN.md` stays design-only until explicitly approved for implementation.

---

## 1. R7.1 — Outstanding Exceptions Triage (From R4, R5 & R6)

### Release Blockers (Must Resolve Before Production v1.0)
- **Android Lint / JDK 25.0.3 Incompatibility:** `:app:lintVitalAnalyzeRelease` fails with `25.0.3` on JDK 25. Resolution: configure Android Studio / Gradle to run lint under JDK 17 or 21 (or upgrade AGP when supported by Dioxus 0.7) so release builds pass lint cleanly without `-x lintVitalAnalyzeRelease`.
- **API 26–29 `getCurrentWindowMetrics()` Guard:** `vendor/tao-0.34.8/src/platform_impl/android/mod.rs:813` calls `WindowManager.getCurrentWindowMetrics()` (API 30+) without an SDK check while `minSdk=26`. Add an API `< 30` fallback (`getDefaultDisplay().getMetrics()` / `getRealMetrics()`) inside the existing repository-owned `vendor/tao-0.34.8` patch and update `patches/native-host/`.
- **Production Application ID Cutover & Signing Key:** Migrate `com.suyashyadav21.whytify.poc` -> `com.suyashyadav21.whytify` using an offline production keystore (never stored in Git).
- **Network Interruption & Recovery Verification:** One explicit hardware check (Airplane mode mid-YTM stream -> bounded error/pause -> reconnect -> recovery) so no retry storm ships in production.

### Important, Non-Blocking (Verify in Consolidated R7.6 Session)
- **Paired Active-Playback FX-On vs FX-Off Overhead & `audiofx` Chain Dump:** Capture `dumpsys media.audio_flinger`, `media_session` (`speed=1.25`), `meminfo`, and `top` while **actively playing** (not paused).
- **ReplayGain Attenuation & Cold-Restart Persistence Check:** Confirm audible/volume attenuation on a loud track and verify EQ/BassBoost survive `force-stop` while speed/pitch reset to `1.0×` / `0`.
- **Offline Podcast Download & Cache Migration Spot-Check:** Play 1 downloaded podcast episode in Airplane mode; verify `R4` fixtures cleaned up and final device settings match baseline.
- **R4 Missing-Media Recovery & 30s Screen-Off Repeat All:** Run once on existing staged fixture (if kept) or skip if R4 remains waived.

### Optional / Enhancement
- **Isolated SAF Grant Revoke/Regrant (Debug Helper):** Already unit-tested and code-audited; run only if building a Debug APK in R7.6.
- **Audius & Internet Archive Physical Smoke:** Code and NAT64/6to4 SSRF tests pass; run a 2-minute live smoke on phone if desired.
- **Debug APK 44.6 MiB ZIP Gap:** Low-priority build-artifact investigation; does not affect the ~19 MiB Release APK.

### Credential-Dependent
- **Jamendo Physical Smoke:** Requires user-supplied Jamendo Client ID in Settings > Integrations.

### Explicitly Deferred to Future Releases
- **R6.3 Functional Gapless Playback** (keep `LookaheadGuard` primitive; safe single-item fallback remains active).
- **SoundCloud Android Playback / `yt-dlp`**, **Spotify Account OAuth & Scrobbling (Android Keystore)**, **Listen Together**, **Android OPML Import/Export**, **Parametric EQ / Reverb / Drive / Crossfade**, and **SAF `ParcelFileDescriptor` `ebur128`**.
- **R4 Raw AAC & WAV Manual Checks** (user-waived, not passed).

---

## 2. R7.2 — Performance & Memory Optimization Plan

Measure first—optimize only proven bottlenecks. Avoid relying on two single snapshots (which do **not** prove absence of leaks).

| Metric | Measurement Procedure | Realistic Target |
|---|---|---|
| **Cold / Warm Launch** | 5× `am start -W` after `force-stop` (OS caches warm); warm re-entry | Cold median `< 600 ms`, warm `< 100 ms` |
| **Main & WebView Memory** | `dumpsys meminfo com.suyashyadav21.whytify` (main + renderer) | Active `< 260 MiB` PSS main, `< 100 MiB` renderer |
| **FX-On vs FX-Off Overhead** | Paired **actively playing** samples (same track, 60s steady state; no forced GC) | `< +10%` CPU delta (pp & rel %), `< +15 MiB` PSS delta (engineering goal) |
| **Leak / Stability Check** | 10-track cycle + 5× `Activity.recreate()` + compare settled PSS | `< 10%` PSS growth after GC; `Activities: 1`, `WebViews: 1` |
| **Scroll Smoothness (90 Hz)** | `dumpsys gfxinfo` reset + 8 Home swipes + tab switches | `< 10%` janky frames (R3 baseline: `5.52%`) |
| **Battery / Wake Locks** | `dumpsys power` during active play vs 60s paused | `ExoPlayer:WakeLockManager` held only when playing |
| **APK / Native Size** | `apksigner` / ZIP listing of ARM64 Release APK | `<= 22 MiB` (R6 Release: `19.03 MiB / 19.95 MB`) |

---

## 3. R7.3 — Compatibility & Accessibility Audit

- **Source-Verified:** `minSdk=26`, `targetSdk=35`, `compileSdk=35`, `arm64-v8a`. Android `Build.VERSION.SDK_INT` checks are present for `POST_NOTIFICATIONS` (API 33+) and `READ_MEDIA_AUDIO` (API 33+; API 26–32 use SAF-only per policy). `audiofx.Equalizer`/`BassBoost` and `PlaybackParameters` are API 9–23+.
- **Confirmed Source Fix Needed:** `vendor/tao-0.34.8/src/platform_impl/android/mod.rs:813` (`getCurrentWindowMetrics()`, API 30+).
- **Physical / Emulator Verification Needed:** API 26–29 emulator/device launch (verifying `getCurrentWindowMetrics` fallback); TalkBack focus order and labels on `MobileShell` / `NowPlaying` / `FxPopover`; 200% font scale regression check on new R5/R6 UI rows; tablet/landscape layout; reduced-motion + Low-Power fallback; system Back; AudioFocus ducking/loss and Bluetooth/wired route changes.

---

## 4. R7.4 — Security & Privacy Audit

- **Manifest & Components:** `INTERNET`, `WAKE_LOCK`, `READ_MEDIA_AUDIO` (API 33+ only), `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `POST_NOTIFICATIONS`. No `READ_EXTERNAL_STORAGE`, `WRITE_EXTERNAL_STORAGE`, or `MANAGE_EXTERNAL_STORAGE`. Only `WhytifyMediaService` (`MediaSessionService` intent filter) and `MainActivity` are exported; `SafPickerActivity` is `exported="false"`. Debug-only `R4SafGrantRevocationReceiver` and `TEST_*` hooks confirmed absent from R5/R6 Release DEX and manifest.
- **Network & Proxy:** `network_security_config.xml` permits cleartext to `127.0.0.1` only. Loopback proxy requires per-launch UUID secret + `Host` check + `nosniff`. `audius::is_public_ip` (shared with `radio.rs`) blocks loopback, private, CGNAT, link-local, NAT64-wrapped private (`64:ff9b::/96`), `64:ff9b:1::/48`, 6to4-wrapped private (`2002::/16`), `::/96`, discard, doc, and Teredo.
- **Sharing & Secrets:** Native share sheet enforces strict `share::is_allowed_share_link()` allowlist. `health::sanitize_error()` redacts URLs and `client_id=`. Zero telemetry, analytics, or crash upload.
- **Licenses & Supply Chain:** `LICENSE`, `NOTICE.md`, `THIRD_PARTY_NOTICES.md`, `SECURITY.md`, and `deny.toml` are present in repo root. Run `cargo deny` / `cargo audit` (if available locally) before final tag; never commit keystores or tokens.

---

## 5. R7.5 — Production Packaging & App ID Migration Plan

Changing `com.suyashyadav21.whytify.poc` -> `com.suyashyadav21.whytify` creates a **separate Android app**. Android will **not** automatically carry over `files/whytify/`, playlists, history, queue, settings, downloads, or persisted SAF grants.

### Files Requiring Application ID Update (Exact Inventory)
- `Dioxus.toml` (`identifier`, `application.name` -> `Whytify`)
- `android/proguard-rules.pro` (keep rules for `com.suyashyadav21.whytify`)
- `src/android.rs` (class string line 98 + 6 `Java_com_suyashyadav21_whytify_...` JNI symbols)
- `src/player/loader.rs:158` (`android.resource://com.suyashyadav21.whytify/raw/{raw}`)
- `android/src/main/kotlin/...` (`LocalLibraryScanner.kt`, `SafPickerActivity.kt`, `WhytifyAudioBridge.kt`, `WhytifyMediaService.kt`, `MainActivity.kt` imports/typealias)
- `scripts/build-android.ps1` (manifest service/activity names) & test scripts (`r4-device-acceptance.ps1`, `test-android-lifecycle.cjs`, `test-android-queue.cjs`)
- `android/src/debug/` (move package directory cleanly if retained)

### Safe User Data Migration Strategy
- **Do not uninstall `Whytify PoC`** until migration is confirmed.
- Before cutover, provide a simple user-initiated JSON export/import (SAF `ACTION_CREATE_DOCUMENT` / `ACTION_OPEN_DOCUMENT`) for `settings.json` and `library.json` (playlists, likes, history). Local audio files are never copied or deleted; users simply re-select folders via SAF once in the production app.

### Production Signing & Versioning
- Use a **dedicated offline production application signing key** (direct GitHub distribution; stored *outside* the repository with two encrypted offline backups; never embedded in source, Git, logs, or CLI args; credentials entered privately at build time).
- `versionName = "1.0.0"`, `versionCode = 1` (incremented per release).
- Separate PoC dev-signed APKs from production-signed APKs under `target/release-artifacts/`.
- Build one transitional PoC APK with **R7.5A Backup & Restore** export before the production ID cutover; keep PoC installed until production import is verified.

---

## 6. R7.6 — Consolidated Final Acceptance Session

One consolidated physical session on the production-signed APK (no fixed time cap; use timestamp-scoped logcat instead of clearing global logcat):
1. Run pre-test settings baseline + `logcat -c`.
2. Automated launch/warm-launch timings (`5×`), `gfxinfo` scroll sample, `wake_lock` check.
3. Active-playback paired **FX-off vs FX-on** `meminfo` + `top` CPU + `audio_flinger` `Equalizer`/`BassBoost` chain dump + `media_session` `speed=1.25` check.
4. Airplane-mode interruption & recovery (YTM + offline podcast/local SAF).
5. Cold-restart persistence (EQ/BassBoost retained; speed/pitch reset to neutral).
6. Smoke checks: YTM search/play, Radio `LIVE`, Cover Accent, Share sheet, Audius/Archive (if desired), Jamendo (if Client ID provided).
7. API 26–29 emulator launch check (verifying `getCurrentWindowMetrics` fallback).
8. Post-test settings diff, guarded R4 fixture cleanup, pause, and display off.

---

## 7. R7.7 — GitHub Release Preparation

- Update `README.md` (clear Android feature list, honest limitations, no claim of full desktop parity), clean screenshots (no status-bar clutter), install/upgrade guide, `ARCHITECTURE.md`, `BUILD.md`, `PRIVACY.md`, `CHANGELOG.md`, and verify `LICENSE` / `NOTICE.md` / `THIRD_PARTY_NOTICES.md`.
- Local branch integration strategy: merge/squash `r4-local-library-wip` -> `r5-online-streaming` -> `r6-advanced-audio` -> `r7-release-hardening` into `main` only **after** R7.6 passes and the user explicitly approves.
- Release assets: signed ARM64 APK + `.sha256` checksum + release notes.

---

## 8. Effort Estimate & Risks

| Phase | Scope | Est. Effort |
|---|---|---|
| **R7.1–R7.3** | JDK lint fix, `tao` API 26–29 fallback, accessibility spot-fixes | `1–1.5 days` |
| **R7.4** | Security/license/dependency check (`cargo deny` if available) | `0.5 day` |
| **R7.5** | App ID cutover (`com.suyashyadav21.whytify`), SAF JSON export/import, signing script | `1 day` |
| **R7.6** | Consolidated production APK build + physical & API 26–29 test session | `0.5–1 day` |
| **R7.7** | README, changelog, release notes, branch integration prep | `0.5 day` |
| **Total** | | **`~3.5–4.5 days`** |

**Primary Risks:** JDK 25 / AGP lint mismatch if JDK 17/21 isn't installed locally; `tao` vendor patch checksum update requiring `verify-native-host.py` refresh; separate app ID causing user confusion without clear backup/import instructions.

---

## 9. Decisions Requiring User Approval Before R7 Implementation

1. **Production Version:** Confirm `versionName` (`1.0.0` vs `0.4.0-beta`) and initial `versionCode` (`1`).
2. **Application ID Cutover Timing:** Approve renaming `com.suyashyadav21.whytify.poc` -> `com.suyashyadav21.whytify` in R7.5 (and confirm whether to add SAF JSON library/settings export/import for migrating existing PoC data).
3. **Production Signing Key:** Confirm you will generate and securely back up the offline production keystore locally before final R7.6 signing.
4. **JDK / Lint Fix:** Confirm whether JDK 17 or 21 is available locally (or approve installing one) to resolve `:app:lintVitalAnalyzeRelease`.
5. **R4/R5 Deferred Items:** Confirm keeping R4 AAC/WAV waived, R6.3 gapless deferred, and Audius/Archive/Jamendo optional during R7.6.
6. **API 26–29 Coverage:** Confirm testing API 26–29 via Android Emulator (or mark API 26–29 runtime unverified if no emulator/device is available).
