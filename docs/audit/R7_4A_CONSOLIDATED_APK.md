# Whytify Mobile — `R7.4A` Consolidated Diagnostic Release APK

Date: 2026-12-29
Branch: `r7-release-hardening`
APK Source Commit: **`5b6eb99`** (`5b6eb9984de34c1cb4dca6bd325ce8a6aa775f39`)
Prior Baseline Commits: `4fdc2c9` (Phase 7.6), `195ebd1` (Phase 7.6 closure), `3022fd7` (Phase 7.7), `fd26b31` (closure docs), `5b6eb99` (final pre-build safety fixes).
Previous Physically Tested APK: `R7.3N` (Config `H` accepted `21/21 PASS`; `R7.3M` `22/22 PASS` preserved).

**Status:** **Installed in place over `R7.3N` on `SM-A176B` (`RZCYA1KNJTE`, Android 17 / API 37, `90 Hz`); automated Gates 1–2–3–5 complete (`target/r7-evidence/r7-4a-physical-acceptance/`); user-assisted visual/interaction/keyboard/playback checks pending.**

### Physical Session Summary (2026-12-29, `PID=11692`, `WV_PID=11764`)
- **Install & preservation:** `adb install -r` `Success`, `firstInstallTime=2026-12-15 21:15:23` unchanged, all 9 permissions preserved, `lastUpdateTime=2026-12-29 04:55:25`.
- **Gate 1 (PASS):** Cold `TotalTime=253 ms` (`WaitTime=257 ms`), `PID 11692` unchanged across Home→return, `MediaSession active=true` (restored `PAUSED` at `0:02`, no autoplay), `0` fatal/panic/ANR/JNI/`audio_param_err` lines, `ws_close` on backgrounding recovered cleanly (`doc_seq=5`, `recovery_ok` in `272 ms`). Final counters: `eq=385 ew=385 ea=384 ed=1 ec=0 stale=0`, `tao=6463/6463 q=0`, `lock max_wait_us=1619 max_hold_us=55565`.
- **Gate 2:** `U02` **`5/5 PASS`** (`Library` → `Search`, `PID 11692` unchanged); `S01` `#ow-mobile-search` present (`[48,462][1032,606]`; Samsung Keyboard typing & playback manual pending).
- **Gate 3 (structural PASS; visual/interaction manual pending):** Home quick-access grid **`6` equal `477×174 px` cards** (`card#1` pinned `Liked`, above `Recommended for you`); `More → Bring a playlist` **`4` equal `375×330 px` 2×2 tiles** *(minor copy defect noted: `Local` accessibility label retains inherited `"this computer"` desktop copy)*; `Settings → About` **`ABOUT_EXP_COUNT=0`**, `192 px` clear above `MiniPlayer` (`[48,1539][1032,1719]` vs `[51,1911][747,2055]`); `NowPlaying` artwork (`822×825 px`) & artist buttons present.
- **Gate 5 vs `R7.3N` Config `H` (`MiniPlayer` visible, `PAUSED`, `Thermal Status: 0`, battery `80%→85%` USB):**
  - **Improved:** `W1` median total **`32.43 ms`** (vs `~38–39`), `W1` `p50` **`32 ms`** (vs `36`), `W1` **`gpu_p50` `5 ms` / `pd_gpu_p50` `4.27 ms`** (vs `~12–13`, confirming the `MiniPlayer` blur fix), settled WV renderer PSS **`107.7 MiB`** (vs `131.0 MiB`, **`-23.3 MiB`**), `1.52` edits/tap (vs `R7.3K` `2.05`).
  - **Regressed / Open:** `W1` `p95` **`117 ms`** (vs `61`), `gpu_p95` `4950 ms` bucket / **`gt25=34`** (vs `17–18`; `W2` `Search↔Library` had NO `4950 ms` spike, `gpu_p50/p95=13/24 ms`, `gt25=5` — isolating the tail spike to `Home` cycles / quick-access card rendering); `main` peaked transiently at `297.0 MiB` after 170 rapid taps then settled at **`226.5 MiB`** (`<260 MiB` PASS); absolute jank (`95.69% / 97.5% / 93.85%` vs `<10%`) and WV PSS (`107.7 MiB` vs `<100 MiB`) remain open.
- **Settings diff:** `screen_brightness 140→71` (auto-brightness `mode=1`), `accelerometer_rotation 0→1` (untouched by scripts); 16/18 settings identical.
- **No source changes, rebuilds, personal-data edits, or destructive tests occurred.**

## 1. Pre-Build Safety Review & Final Fixes (`5b6eb99`)

- **D04 Wipe Journal Safety (`src/store/datadir.rs`, `src/features/settings/wipe.rs`):**
  - Tightened `datadir::has_pending_wipe` to verify non-symlink regular file, size `<= 4096` bytes, valid JSON object with **exactly 3 keys**: `version == 1`, numeric `deleted`, numeric `locked`. Never parses or follows paths from the journal.
  - Hardened `delete_matching` with `std::fs::symlink_metadata` so symlinks cannot expand deletion outside the verified data directory.
  - Confirmed `recover_pending_wipe` is **not** invoked silently on normal startup (cannot wipe newly restored data). Native `SharedPreferences`/SAF grants remain explicitly outside the file-wipe transaction.
  - Added `d04_malformed_or_oversized_wipe_journal_never_authorizes_recovery`.
- **D06 Durable Completion Semantics (`src/features/tracks/playlist_dialog.rs`):**
  - Added `pending_commit: Option<(u64, Option<String>, String, bool)>` in `AddToPlaylistDialog` so retrying after a disk write failure flushes the **already-scheduled generation** instead of creating a duplicate playlist or re-adding tracks.
  - **Remaining D06 operation-specific limitations (documented, NOT claimed fully migrated):** `album/page.rs` (`create_playlist_with`), `duplicates.rs` (merge/undo `try_update_library`), and `backup.rs` (pre-merge restore `try_update_library`) still report accepted/scheduled rather than awaited durable disk commit. Full backup restore (`backup_tx`) uses a synchronous atomic transaction. `D06` remains `Implemented — device verification pending`.
- **Artwork Gesture Click Suppression (`src/features/player/mobile.rs`):**
  - Upgraded `consume_suppressed_click` to a bounded `<= 250 ms` single-consumption `Option<Instant>` cleared immediately on `onpointerdown`, `onkeydown` (`Enter`/`Space`), track change, or overlay close. Handles WebViews that omit synthetic clicks AND late assistive-tech clicks (`>250 ms`).
  - Added `gesture_specific_click_suppression_consumes_once_and_expires`.
- **Home Quick-Access & Permanent `H`:** Re-verified max 6 cards, Liked Songs pinned, `YouTube` + non-empty `playlists` only, memoized on `sig()`, zero network/new schema; zero live chrome `backdrop-filter`, `(0,2,0)` override active, `ow-glass` removed from `MiniPlayer`, non-`color-mix()` fallbacks retained, `700 ms` Cover crossfade & `11rem` Settings padding intact.

## 2. Final Consolidated Host Verification (Exact APK Revision `5b6eb99`)

- `node --test scripts/test-dom.cjs` — **PASS** (`9/9`, `107.33 ms`).
- `python scripts/verify-native-host.py` — **PASS** (`314` source/licence files verified).
- `cargo fmt --check` — **PASS**.
- `git diff --check` — **PASS**.
- Full `cargo test` — **PASS (`540 passed; 0 failed; 7 ignored` across `547` tests, `6.05 s`)**.
- `cargo clippy -p whytify --all-targets -- -D warnings` — **PASS** (`31.57 s`, zero errors in `whytify`; pre-existing `wry` 1 / `dioxus-desktop` 3 warnings unchanged).
- `cargo check -p whytify --target aarch64-linux-android` — **PASS** (`11.57 s`).
- `cargo check -p whytify --target aarch64-linux-android --features lifecycle-diagnostics` — **PASS** (`8.80 s`).

## 3. Build & Artifact Identity

- Command: `.\scripts\build-android.ps1 -Release -LifecycleDiagnostics` (Temurin `jdk-17.0.21.10002-hotspot`, Release lint enabled, zero exclusions).
- Build duration: **`504.2 s` (`8m 24.2s`)** total; Gradle **`1m 16s`** (`47` tasks: `19` executed, `28` up-to-date).
- Lint: `:app:lintVitalAnalyzeRelease`, `:app:lintVitalReportRelease`, `:app:lintVitalRelease` — **PASS** (zero errors, zero exclusions).
- Evidence directory: `target/r7-evidence/r7-4a-consolidated-apk/` (`app-release-dev-signed.apk`, `build.log`, `artifact.txt`, `apksigner-verify.txt`, `aapt2-badging.txt`, `manifest-xmltree.txt`, `offline-verification-report.txt`). Previous `R7.3K`–`R7.3N` evidence preserved untouched.
- **APK Size:** **`20,283,308` bytes** (`+86,016` bytes vs `R7.3N` `20,197,292` bytes).
- **APK SHA-256:** **`8B08094400B8A69386AD8303CD21C7C97322B951F0BF3FAF2D45830D1753125D`**.
- **Signing certificate SHA-256:** **`2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`** (v2: `true`, v3: `true`, `zipalign -c 4`: PASS; development debug keystore, **no** production signing).
- **Package / SDK / ABI:** `com.suyashyadav21.whytify.poc`, `versionCode=1`, `versionName=0.3.0`, `minSdkVersion=26`, `targetSdkVersion=35`, `arm64-v8a`, `lib/arm64-v8a/libmain.so` **`28,355,712` bytes**, `launchMode=2` (`singleTask`).
- **Permissions (8, unchanged vs `R7.3N`):** `INTERNET`, `READ_MEDIA_AUDIO`, `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `POST_NOTIFICATIONS`, `WAKE_LOCK`, `ACCESS_NETWORK_STATE`, `com.suyashyadav21.whytify.poc.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION`.
- **Components:** `MainActivity` (`exported=true`, `singleTask`), `WhytifyMediaService` (`exported=true`), `SafPickerActivity` (`exported=false`), `InitializationProvider` (`exported=false`), `ProfileInstallReceiver` (`exported=true`).

## 4. Offline Marker Verification (`offline-verification-report.txt`)

- **ZIP integrity:** `OK`.
- **Present in `libmain.so` (15/15 OK):** `.ow-mobile-shell .ow-mobile-mini`, `.ow-np-art-drag`, `.ow-import-source-tile`, `.ow-quick-card`, `pb-[calc(11rem+env(safe-area-inset-bottom,0px))]`, `Album or single details unavailable for this track.`, `Artist page unavailable for this track.`, `.whytify-wipe-pending`, `android-uris.json`, `R7DiagHost`, `R7DiagRust`, `dx-edit-timeout`, `runtime_lock_poisoned`, `set_input_value`, `tab_scroll`.
- **Present in DEX (10/10 OK):** `nativeDumpHostDiagnostics`, `recordWebDiag`, `dumpDiagnostics`, `R7DIAG_ACK`, `setStopOnTaskRemoved`, `shouldStopOnTaskRemoved`, `set_input_value`, `tab_scroll`, `replayDomState`, `whytify-local-library`.
- **Absent / removed experiments (9/9 OK_ABSENT):** `libmain.so` absent `diag_exp`, `DiagExperimentCard`, `PerfExperiment`, `ow-diag-exp`, `outlet_wrapper_key`; DEX absent `diag_exp`, `diagExpPayload`, `domDiagOps`, `R4SafGrantRevocationReceiver`.
- **Packaged assets:** `assets/whytify-dom.js` (`10,430` B, `HAS_DIAG_EXP=False`), `COMPILED_CSS_HAS_BACKDROP_FILTER_NONE=True`, `LIBMAIN_HAS_OLD_MINI_OW_GLASS_PAIR=False`.

## 5. Prioritized Physical Acceptance Plan (5 Gates — Not Yet Run)

1. **Gate 1 — Install & Startup:** Verify APK hash/cert, snapshot package & device settings, `adb install -r` (in-place over `R7.3N`, `firstInstallTime` unchanged, data/SAF grants preserved), verify cold start, no autoplay, foreground/background, `MediaSession`, 0 crash/ANR/panic/JNI errors, `Service.dump()` clean.
2. **Gate 2 — Critical Regressions:** `U02` Back sequence, `S01` typing & `X` clear, playback controls, queue order, mini-player gestures, screen-off playback, natural track advance, post-unlock responsiveness.
3. **Gate 3 — Phase 7.6 Features:** Now Playing swipe left/right/cancel/rapid/multi-touch/keyboard, artwork tap → album/single, artist tap → artist page (single & multi-artist), playback continuity & Back, unsupported-provider toast (`local`/radio/podcast/non-YouTube), Home 6-card quick-access grid + Liked Songs + destinations, `More → Bring a playlist` 2×2 icon alignment (incl. 200% text scale), Settings bottom padding, Permanent `H` across Gece/Kağıt/System/accents/Low Power/reduced-motion (confirm zero mini-player blur).
4. **Gate 4 — Reliability:** Safe `D07` SAF acceptance (authorized test folder), non-destructive persistence checks, `D06` durable `AddToPlaylistDialog` check (synthetic fixtures), Bluetooth audio-session observation (`dumpsys media.audio_flinger` before any FX reset), extended freeze monitoring (two-sample `Service.dump()` if frozen). Destructive `D04` wipe requires separate explicit approval on an isolated synthetic profile.
5. **Gate 5 — Performance vs `R7.3N` Config `H`:** Comparable workload/charging/90 Hz/thermal conditions (record actual frame counts & absolute janky frames). Reference `R7.3N` `H`: cold `509 ms`, settled main PSS `201.6 MiB`, settled renderer PSS `131.0 MiB`, cached GPU `>25 ms` `17–18`, cached p50 `36 ms` / p95 `61 ms`, Perfetto GPU wait avg `11.61 ms` (`>25 ms`: `1`), manual `21/21 PASS`. Targets remain: cold `<600 ms`, main `<260 MiB`, renderer `<100 MiB`, jank `<10%`, touch-to-visible `<50 ms`, cached presentation `<100 ms`. Do not reopen the rendering experiment matrix.

## 6. Remaining Release Blockers

`PERF-01` quantitative 90 Hz jank (`<10%`), WebView renderer PSS (`131.0 MiB` vs `<100 MiB`), touch-to-visible/cached presentation latency, `D04` physical destructive wipe check, remaining `D06` non-dialog call sites (`album/page.rs`, `duplicates.rs`, `backup.rs` pre-merge restore), `D07` physical SAF acceptance, `F07`, `TH01`, `L04`, intermittent freeze monitoring, Bluetooth silence root cause, `L02`/`L03` Phase 8 verification, ordinary Release APK offline verification, Android API 26–36 compatibility, 3 postponed visual walkthrough recordings, and production signing/migration.
