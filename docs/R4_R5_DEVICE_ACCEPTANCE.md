# Consolidated R4 & R5 Device Acceptance Plan

**Status:** Pending (No physical device acceptance completed yet for deferred R4 checks or R5.1–R5.5)  
**Target Device:** `SM_A176B` (Android 17 / API 37)  
**App ID:** `com.suyashyadav21.whytify.poc`  
**Preserved R4 Release APK:** `target/r4-evidence/preserved-apk/app-release-dev-signed.apk` (`20,012,972` bytes, SHA-256 `DC1768D32FAC6FD7EDF172C4748E58CDFED44FB7028E88EB978CEEAC129C5A48`)  
**R4 Run Manifest:** `target/r4-evidence/device-session-20261220_143618_988b489e0e/device-run.json`  
**R4 Queue Backup:** `target/r4-evidence/saf-successful-run-20261220/original-queue-restore-ready.json` (`26` tracks, SHA-256 `1E4E9750B38BAA2887F41366C102CFDF45E7000AF71AF83D0E994A79D2126F0B`)

> **Device Policy:** Capture pre-test settings before changing anything. Never clear app data, personal files, or unrelated SAF grants. Wait ~3 seconds after every `adb install -r` before launching. Restore every modified setting immediately in `try/finally`. Do not repeat already accepted R2/R3 tests unless a regression appears.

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
