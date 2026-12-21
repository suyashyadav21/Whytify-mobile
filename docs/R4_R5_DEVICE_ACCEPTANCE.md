# Consolidated R4 & R5 Device Acceptance Plan

**Status:** **Conditionally Closed** (2026-12-22, user-authorized) — R5 Manual Acceptance `23 passed, 0 failed, 3 skipped`; exceptions deferred to R7 (not marked passed)  
**Target Device:** `SM_A176B` (Android 17 / API 37, serial `RZCYA1KNJTE`)  
**App ID:** `com.suyashyadav21.whytify.poc`  
**Preserved R4 Release APK:** `target/r4-evidence/preserved-apk/app-release-dev-signed.apk` (`20,012,972` bytes, SHA-256 `DC1768D32FAC6FD7EDF172C4748E58CDFED44FB7028E88EB978CEEAC129C5A48`)  
**Preserved R5 Release APK:** `target/r5-evidence/preserved-apk/app-release-dev-signed.apk` (`19,972,012` bytes, SHA-256 `B56E5E30B0047A8F1C258188AE12FC06BADE9755714070C107ABB6AFEA34F4A3`)  
**R4 Run Manifest:** `target/r4-evidence/device-session-20261220_143618_988b489e0e/device-run.json`  
**R4 Queue Backup:** `target/r4-evidence/saf-successful-run-20261220/original-queue-restore-ready.json` (`26` tracks, SHA-256 `1E4E9750B38BAA2887F41366C102CFDF45E7000AF71AF83D0E994A79D2126F0B`)  
**Pre-Test Settings Baseline:** `target/r4-evidence/device-settings-before-consolidated-20261220.txt`

> **Device Policy:** Capture pre-test settings before changing anything. Never clear app data, personal files, or unrelated SAF grants. Wait ~3 seconds after every `adb install -r` before launching. Restore every modified setting immediately in `try/finally`. Do not repeat already accepted R2/R3 tests unless a regression appears.

---

## Consolidated Results Summary (2026-12-22)

### R4 Status (Separate Gate — Open with Documented Exceptions)
- **Passed (previously accepted):** `READ_MEDIA_AUDIO` flow, SAF file/folder selection & persistence, ID3 MP3/WAV metadata & artwork, local browse/search/offline playback, queue edits/transitions, corrupt-track skipping, and latest Release 6-fixture SAF import (toast dismissed, UI responsive, no freeze).
- **Verified via ADB (2026-12-20):** All 6 fixtures indexed in MediaStore (`Rows 47–52` under `Music/WhytifyR4_Acceptance_20261220_143618_988b489e0e/`); persisted SAF grant active; `5` SAF grant entries and `READ_MEDIA_AUDIO=granted` survived R5 `adb install -r`.
- **User-Waived (not passed):** Raw AAC and WAV playback on the R4 Release APK.
- **Deferred / Unverified:** Missing-media recovery, 30s screen-off Repeat All, Debug-only SAF revoke/regrant, final fixture directory cleanup, and post-test settings comparison.

### R5 Status (2026-12-22 — Manual Acceptance `23 passed, 0 failed, 3 skipped`)
- **Passed (user-reported, 23 checks):** Data preservation (playlists, likes, history, saved queue, settings), settings gating (`SpotifyCard`/`DiscordCard`/`EngineRow` hidden, Provider Health shows 4 providers), Search hides `SoundCloud`, YouTube Music catalog/artist/album/playlist/playback/seeking/screen-off, mixed local+YTM queue, Radio (`LIVE` pill, disabled seek, ICY `StreamTitle`, favorites, background), Podcasts (OPML hidden, loopback covers, playback, resume), Lyrics, Cover Accent dynamic colors, native Android share sheet (`ACTION_SEND`), and public playlist import.
- **User-Deferred (not passed, 3 checks):** Audius, Internet Archive, and Jamendo (Jamendo also credential-dependent).
- **Launch Verified via ADB (2026-12-20):** Clean install (`adb install -r`, `lastUpdateTime=2026-12-20 23:08:05`, `PID=9897`), cold launch did not autoplay (`MediaSession state=NONE(0)`), zero fatal crashes/panics/SIGABRT in startup logcat.
- **Release-APK Limitation:** Non-debuggable Release APK prevents ADB `run-as` inspection of internal `files/whytify/` and `cache/whytify/` directories.
- **Unverified / Pending Reconnect (2026-12-22):** `RZCYA1KNJTE` was disconnected during the final automated pass. Live post-test logcat scan (crashes/ANRs/errors/credential leaks), explicit Airplane-mode interruption check, final device-settings diff against `device-settings-before-consolidated-20261220.txt`, guarded R4 fixture folder cleanup, pause command, and display lock could **not** be executed.

---

## Original Plan Reference

---

## Phase A — Complete Remaining R4 Acceptance (Separate Gate)

Use the **preserved R4 Release APK** and existing run manifest (do **not** rerun `Prepare`).

1. **Install/Verify Preserved R4 Release APK** (if needed) with `adb install -r` (app data preserved).
2. **Raw AAC & WAV Playback:** Play the staged `WhytifyR4` AAC and WAV fixtures on the current R4 Release APK; confirm audio, seeking, and metadata.
3. **Missing-Media Detection & Recovery:**
   - Hide `WhytifyR4_short.wav`: `.\scripts\r4-device-acceptance.ps1 -Action HideFixture -Serial $serial -RunManifest $runManifest -FixtureName 'WhytifyR4_short.wav'`
   - Refresh Local Library -> confirm `Missing` state.
   - Immediately restore: `.\scripts\r4-device-acceptance.ps1 -Action RestoreFixture -Serial $serial -RunManifest $runManifest -FixtureName 'WhytifyR4_short.wav'`
   - Refresh -> confirm track returns.
4. **Short Screen-Off Repeat All (30s):** Start local Repeat All playback, turn display off, run `.\scripts\r4-device-acceptance.ps1 -Action WatchAdvance -Serial $serial -RunManifest $runManifest -WatchSeconds 30`, verify automatic advance.
5. **Isolated SAF Grant Revocation & Regrant (Debug Only):**
   - Only when ready for this step, build a fresh Debug APK from `r4-local-library-wip` (`ac36238`) with `.\scripts\build-android.ps1` (do **not** use the stale pre-cleanup Debug APK).
   - Install with `adb install -r`, run the debug-only revocation helper targeting **only** the isolated `WhytifyR4_Acceptance_20261220_143618_988b489e0e` tree, refresh to confirm missing/revoked handling, regrant via SAF picker, refresh to confirm recovery.
   - **Restore the preserved R4 Release APK** immediately afterward via `adb install -r`.
6. **Restore Original Queue & Compare Settings:**
   - Restore the saved 26-track queue backup.
   - Capture final settings snapshot and compare against `device-settings-before.json`.
   - Clean up **only** the exact generated R4 fixture directory after R4 checks pass and approval is given.

---

## Phase B — Install R5 Release APK & Verify Migration

1. Install the fresh verified R5 Release APK (`target/r5-evidence/preserved-apk/app-release-dev-signed.apk`) via `adb install -r` (preserving app data). Wait ~3 seconds before launching.
2. **Cache Migration & Data Preservation Check (BEFORE online tests):**
   - Confirm existing playlists, likes, history, settings, saved queue, and SAF `android-uris.json` records remain intact.
   - Confirm existing explicit offline downloads in persistent `files/whytify/downloads/` remain playable offline.
   - Confirm disposable caches (`cache/`, `covers/`, `lyrics/`, `cache/palette.json`) reside under `cache/whytify/` without overwriting newer files or leaving `.migtmp` leftovers.

---

## Phase C — Batched R5 Physical Acceptance Checks

### R5.1 — YouTube Music & Provider Gating
- [ ] Settings > General & About hide `SpotifyCard`, `DiscordCard`, and `yt-dlp` `EngineRow`.
- [ ] Search hides `SoundCloud` tab; search YouTube Music (`Songs`, `Artists`, `Albums`, `Playlists`) and open Artist, Album, and Playlist pages.
- [ ] Play a YouTube Music track; test pause/resume, rapid start/middle/near-end seek scrubbing, buffering sync, and screen-off background playback + `MediaSession`.
- [ ] Mixed queue: local SAF track -> YouTube Music track -> local SAF track (`Next`, `Previous`, auto-advance).
- [ ] Toggle Airplane mode mid-playback and restore: confirm bounded error/pause (no infinite retry loop) and local SAF still plays offline.

### R5.2 — Opt-In Open Providers
- [ ] Settings > Provider Health shows 4 providers (no `SoundCloud`).
- [ ] Disabled Audius/Jamendo/Archive initiate zero network requests.
- [ ] Enable **Audius** -> search, verify cover art under CSP, play/seek, check license pill.
- [ ] Enable **Internet Archive** -> verify default `Only show items with a license` filter, search, play/seek (`ia-` / `ia-h-`), verify cover art.
- [ ] Enable **Jamendo** (mark **credential-dependent** if user Client ID is unavailable) -> search, verify CC badge, play/seek, confirm Client ID is absent from logs.

### R5.3 — Internet Radio & Podcasts
- [ ] Radio & Podcasts default off and make zero requests when disabled.
- [ ] Enable **Radio** -> search & play live station -> verify `LIVE` pill, disabled seek bar, ICY `StreamTitle` updates in `NowPlaying`, favorite heart toggle, background playback, and bounded reconnect on network drop.
- [ ] Enable **Podcasts** -> confirm OPML buttons are hidden on Android -> search, subscribe, refresh, verify loopback-proxied cover art (no CSP errors).
- [ ] Play podcast episode -> seek/pause/restart -> confirm `resume_ms` restores -> download 1 episode -> play offline in Airplane mode.

### R5.4 — Lyrics, Cover Colors, Imports & Sharing
- [ ] Enable **Lyrics** -> verify synced highlight, auto-scroll, tap-to-seek, timing offset, offline cached lyrics, and stale-request cancellation on rapid track switch.
- [ ] Switch tracks with **Cover Accent** enabled -> verify dynamic palette transitions, dark/light contrast, fallback on missing artwork, and reduced-motion behavior.
- [ ] Public link import (`ImportDialog` manual paste) for Spotify, Apple Music, and YouTube Music -> verify progress, match reporting, duplicate handling, and track order.
- [ ] Share a track/playlist -> confirm Android native share sheet (`ACTION_SEND`) opens with only the validated public `whytify://s/...` link (no loopback URLs, `content://`, signed URLs, or secrets).

### Final Post-Test Check
- [ ] Capture post-test device settings snapshot and compare against pre-test baseline; report every difference.
- [ ] Record pass/fail/deferred status for each item separately under R4 and R5 before closing either milestone.
