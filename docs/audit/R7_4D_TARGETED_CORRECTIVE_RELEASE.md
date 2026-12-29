# Whytify Mobile — R7.4D Targeted Corrective Release

Date: 2026-12-30
Branch: `r7-release-hardening`
Base HEAD: `3a53f67` (`R7.4C` docs; preserves `c02cbf3` build-script fix)
Application source commit (BOTH APKs): **`1a85c72`** (`1a85c72f771a0d37287df0b6ff21a831c23f060a`)
Reference device: Samsung `SM-A176B`, serial `RZCYA1KNJTE`, Android `17` / API `37`, `90.0 Hz`, `1080×2340`, density `450` (override `480`)

## 1. Recorded R7.4C User-Assisted Manual Acceptance (`31/31 PASS`)

Recorded strictly as user-assisted results on diagnostic `R7.4C` (`40f4170`), alongside the two newly discovered defects below:

- **A — Startup appearance (`5/5 PASS`):** A01 no white/light-mode Home flash in dark mode; A02 Whytify splash logo; A03 correct light-mode startup; A04 saved accent checklist item accepted (with separate Cover-mode transient defect `D01`); A05 preferred appearance restored.
- **B — Now Playing (`5/5 PASS`):** B01 title-to-artist spacing; B02 artist-to-progress spacing; B03 artist navigation; B04 artwork tap opens album/single; B05 artwork swipe both directions.
- **C — Artist page (`5/5 PASS`):** C01 compact circular artwork; C02 Play/Shuffle/Radio one row; C03 Popular songs + Select one row; C04 >=2 complete songs visible without scrolling; C05 single Back button.
- **D — Album and single pages (`5/5 PASS`):** D01 compact artwork; D02 Play/Shuffle/Save one row; D03 >=2 album tracks visible without scrolling; D04 single track visible without scrolling; D05 single Back button.
- **E — Library and navigation (`6/6 PASS`):** E01 existing history displayed; E02 newly qualifying playback appears in History; E03 history persists after restart; E04 Playlist single Back; E05 SmartPlaylist single Back; E06 Import Android Back dismissal.
- **F — Playback regression (`5/5 PASS`):** F01 search typing & X clear; F02 MiniPlayer controls; F03 locked-screen playback; F04 natural track advance while locked; F05 responsiveness after unlocking.

## 2. Newly Discovered Defects, Root Causes & Corrections

### `D01` — Cover Accent Startup Flash (High)
- **Video evidence (`WhatsApp-Video-2026-12-30-at-02.17.23.mp4`):**
  - `00:02.000`–`00:03.500`: Launcher icon showed a white Android robot on purple (caused by Dioxus's generated `drawable-v24/ic_launcher_foreground.xml` shadowing our `drawable/ic_launcher_foreground.xml` on API 24+).
  - `00:03.750`–`00:04.500`: Splash screen showed the dark `#0f0f0e` background with the Whytify 4-bar logo.
  - `00:04.750`–`00:05.500`: Pure dark `#0f0f0e` (no light flash).
  - `00:05.750`–`00:06.500`: Home painted in dark mode with **teal/mint preset accent** (`Liked Songs` heart tile + active `Home` tab).
  - `00:06.500`: MiniPlayer appeared with `FE!N (feat. Playboi Carti) - Travis Scott`; accent still teal.
  - `00:06.750`: Accent flipped from teal to monochrome grey/white (from `FE!N`'s cover artwork).
- **Confirmed root causes:**
  1. `src/app.rs::head_html()` called `initial_theme_head_snippet(cfg.theme, &cfg.accent, cfg.low_power)` ignoring `cfg.custom.accent_mode` and never injecting cached Cover (or Custom) CSS variables before first paint.
  2. `src/theme/mod.rs::use_ambient_theme()` ran `clear()` whenever `cover()` was `None` — wiping any bootstrap Cover palette during startup while `PlaybackCommand::RestoreSession` had not yet populated `QUEUE`.
  3. `use_ambient_theme()` always spawned an async task even when the palette was already in the disk cache.
  4. `window.__owTheme.refresh()` in `src/theme/script.rs` did not strip inline Cover vars when switching to `data-fixed-accent` before `img.onload` completed.
  5. Dioxus generated `drawable-v24/ic_launcher_foreground.xml` (robot vector) shadowed `drawable/ic_launcher_foreground.xml` on API 24+.
- **Implemented fix (`1a85c72` + `scripts/build-android.ps1`):**
  - Added `cached_palette(url)` in `src/backend/palette_net.rs` (re-exported in `src/backend/palette.rs`): synchronous read of the existing SHA-256-keyed `cache/palette.json`, enforcing `allowed_image_url(url)` and `mean_luma.is_finite()`. Zero new stores, zero URLs persisted, zero network calls.
  - Added `custom_accent_tokens(rgb)` in `src/store/customize.rs` so startup bootstrap and runtime `custom_css()` share one contrast calculation.
  - Added `BootAccent`, `restored_cover_url()`, `resolve_boot_accent()`, `initial_theme_head_snippet_with()`, and `initial_theme_head_snippet_for()` in `src/app.rs`. Applies valid cached Cover (or Custom) tokens + `data-cover` + `data-flat` before first paint with `data-theme-init` transition suppression (2 rAFs). Falls back safely to the preset (without setting `data-fixed-accent`) when cache is missing/mismatched/malformed or `resume_queue` is off.
  - Added `AMBIENT_SAW_TRACK` + `should_clear_palette(has_cover, saw_track, expects_restore)` in `src/theme/mod.rs` so startup's initial empty queue never clears the bootstrap palette before `RestoreSession` arrives; applies cached palettes synchronously when `cover()` becomes `Some(url)`.
  - Updated `window.__owTheme.refresh()` in `src/theme/script.rs` to clear inline accent properties when `data-fixed-accent` is active even before `lastP` exists.
  - Updated `scripts/build-android.ps1` to remove `drawable-v24/ic_launcher_foreground.xml` and clear stale AGP resource intermediates when present.

### `D02` — Library `New playlist` Tile Beside `Liked` (High; `+ Add` Confirmed Working)
- **Live reproduction on installed `R7.4C`:** Accessibility dump showed the button covered only the `144 px` bottom label `(594, 1716, 996, 1860)` (excluding the dashed box and `+` icon), and tapping either the `+` icon (`R74C_TAP_PLUS_DIALOG_OPEN= False`) or the label (`R74C_TAP_LABEL_DIALOG_OPEN= False`) failed to open the dialog.
- **Confirmed root causes:**
  1. `NewPlaylistDialog {}` was only mounted inside desktop `SidebarPlaylists {}` (`src/features/library/sidebar_list.rs:220`) and **never mounted** in Android `MobileShell` (`src/features/mobile.rs`).
  2. `NewPlaylistCard` (`src/features/library/cover.rs`) wrapped a small label `<button>` using a fragile `after:absolute after:inset-0` stretched link instead of making the full card one button.
  3. `NewPlaylistDialog` (`src/features/library/new_dialog.rs`) called fire-and-forget `update_library(...)` and showed `toast_success` before durable commit (violating D06), lacked duplicate-submit guarding, and was not wired into `close_top_overlay()` / `can_handle_back`.
- **Implemented fix (`1a85c72`):**
  - Mounted `crate::features::library::new_dialog::NewPlaylistDialog {}` in `MobileShell` and added `OPEN_NEW_PLAYLIST` + `OPEN_IMPORT` to `can_handle_back` (`src/features/mobile.rs`).
  - Converted `NewPlaylistCard` into a single full-tile `<button type="button">` (`ow-new-playlist-card`, `data-new-playlist-card="true"`) covering artwork box, `+` icon, and label with one click handler.
  - Wired `new_dialog::handle_android_back()` into `close_top_overlay()` (`src/features/player/state.rs`).
  - Added `NEW_PLAYLIST_SAVING` double-submit/Back guard, `NEW_PLAYLIST_CLOSE_REQ` nonce reset, `schedule_new_playlist_in()` / `create_playlist_durable_in()` with D06 `wait_for_commit(gen)` confirmation off the UI thread, preserved input on failure, and idempotent pending-token retry (never duplicates or hits `NameError::Duplicate` on retry).
  - Left upper-right `+ Add` button, dropdown menu, `New folder`, `New smart playlist`, `Find duplicates`, `Liked`, and existing playlist cards untouched.

## 3. Host Verification (`1a85c72`)

- `node --test scripts/test-dom.cjs` — **PASS (`11/11`, `197.15 ms`)**, incl. new `R7.4D` DOM/source contract test.
- `python scripts/verify-native-host.py` — **PASS (`314` source/licence files)**.
- `cargo fmt --check` & `git diff --check` — **PASS**.
- Full `cargo test` — **PASS (`553 passed; 0 failed; 7 ignored` across `560` tests, `29.10 s`)**, incl. `d01_boot_accent_resolves_cover_custom_preset_and_rejects_stale_or_bad_data`, `startup_empty_queue_does_not_clear_boot_cover_palette_before_restore`, and 5 `new_dialog` persistence/retry/read-only/Back tests.
- Post-`clippy::useless_vec` tweak (`src/app.rs:444`): `d01_boot_accent` **PASS (`1/1`)**.
- `cargo clippy -p whytify --all-targets -- -D warnings` — **PASS** (`0` warnings in `whytify`; pre-existing `wry` 1 / `dioxus-desktop` 3 unchanged).
- Android ARM64 `cargo check` (ordinary & `--features lifecycle-diagnostics`, NDK `28.2.13676358`) — **PASS**.

## 4. Dual R7.4D APK Artifacts (Same Source `1a85c72`)

Both signed with `~/.android/debug.keystore` (v2/v3 verified, cert `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`), `com.suyashyadav21.whytify.poc`, `0.3.0` (`versionCode=1`), `minSdk=26`, `targetSdk=35`, `arm64-v8a`, `singleTask`, non-debuggable, 8/8 permissions (no legacy storage perms), packaged `whytify-dom.js` byte-for-byte match, `ic_launcher.webp` & `drawable-v24/ic_launcher_foreground.xml` **removed**, Whytify PNG `mipmap/ic_launcher` + adaptive + `whytify_splash_icon` + `v31`/`night-v31` verified via `aapt2 dump resources`.

- **APK #1 — Diagnostic Release (`-Release -LifecycleDiagnostics`):**
  - Path: `target/r7-evidence/r7-4d-consolidated-apk/app-release-dev-signed.apk`
  - Size: **`20,324,262` B**; `libmain.so` `28,428,128` B; `classes.dex` `2,703,748` B.
  - SHA-256: **`34910050C8091E14CEE8B8491516A950AF7B66CA5CB8EAACBF2D84286CD8AF30`**
  - Offline verification: `target/r7-evidence/r7-4d-consolidated-apk/offline-verification-report.txt` — **`OVERALL: PASS`** (all 9 diag markers + all R7.4D/prod markers present; removed experiment markers absent).
  - Build: Rust `1,347.6 s` + clean JDK-17 Gradle/lint/sign/verify `178.2 s` (initial standalone Gradle run hit stale `merged_res` cache & JDK 25 lint error; both resolved cleanly).
- **APK #2 — Private Beta Ordinary Release (`-Release`, NO diagnostics):**
  - Path: `dist/private-beta/R7.4D/Whytify-Mobile-R7.4D-Beta.apk` (gitignored)
  - Size: **`20,291,494` B** (`-32,768` vs APK #1); `libmain.so` `28,359,448` B; `classes.dex` `2,700,572` B.
  - SHA-256: **`2CF61EC6A71EE6A0E6555CDD5FB75738C0970DBEFDFD83D063F626F2FD78D1A7`**
  - Build: `1,630.3 s` (`27m 10s` end-to-end incl. Gradle `5m 58s`, signing, verification, and `SHA256SUMS.txt`).
  - Offline verification: `target/r7-evidence/r7-4d-beta-apk/offline-verification-report.txt` — **`OVERALL: PASS`** (all 9 diag markers + `Service.dump` header **ABSENT**; all R7.4D/prod markers **PRESENT**).
  - Companion files in `dist/private-beta/R7.4D/` (`.idsig` removed): `README-TESTERS.txt` (`3,022` B), `KNOWN-ISSUES.txt` (`2,358` B), `BUG-REPORT-TEMPLATE.txt` (`1,248` B), `SHA256SUMS.txt` (`358` B). **NOT installed or physically runtime-tested.**
- Historical `R7.4C` APKs preserved untouched.

## 5. Physical Verification (`SM-A176B`, Diagnostic APK #1 Only)

Evidence: `target/r7-evidence/r7-4d-physical-acceptance/`.

- **Install:** **PASS** — `adb install -r` in place (`firstInstallTime=2026-12-15 21:15:23` unchanged, `lastUpdateTime=2026-12-30 03:16:57`, 9/9 perms intact, `MediaSession=NONE(0)` no autoplay). True cold start: **`LaunchState: COLD`, `TotalTime: 527 ms`, `WaitTime: 535 ms`**, `PID=17296`.
- **Gate B (`+ Add` menu regression):** **PASS** — `+ Add` (`(717, 306, 1032, 450)`) opens dropdown (`New playlist`, `Add files`, `Add folder`), selecting `New playlist` opens creation dialog and Android Back returns cleanly to `Library`, and pressing Android Back on the open dropdown dismisses only the dropdown (`AFTER_BACK_STILL_ON_LIB= True`, `SAME_PID=True`).
- **Gate C (`New playlist` tile — `5/5 PASS` across all 3 hit zones):**
  - Bounds expanded from **`144 px` label-only** (`R7.4C`) to full card **`(558, 1236, 1032, 1950)` (`474×714 px`, `android.widget.Button`)**.
  - Cycle 1 `plus_icon` `(795,1521)` -> opened, Back closed, on Library, same PID.
  - Cycle 2 `dashed_area_top` `(662,1364)` -> opened, typed draft `R74DTempDraft` (`typed_ok=True`), Cancel closed without saving, on Library, same PID.
  - Cycle 3 `label` `(795,1879)` -> opened, Back closed, on Library, same PID.
  - Cycle 4 `plus_icon_repeat` `(795,1535)` -> opened, Cancel closed, on Library, same PID.
  - Cycle 5 `dashed_area_side` `(947,1535)` -> opened, Back closed, on Library, same PID.
- **Gate D (stability, History, logs):** **PASS** — 4-tab nav ok, **`HISTORY_COUNT=145 songs`**, `eq=56 ew=56 ea=56 ed=0 ec=0 stale=0 doc_r=1 doc_b=1 ws_c=1 ws_cl=0 ws_e=0`, `lock max_wait_us=1528 hold_us=415 max_hold_us=43934`, `failures:` empty, **`FINAL_ERR_LINES=0`**, `FINAL_PID=17296 SAME_AS_START=True`.
- **Gate A (visual Cover accent startup + launcher icon):** **PASS (user-assisted, 2026-12-30)** — see Section 6 below.
- **Device integrity:** Post-test diff detected `system.accelerometer_rotation` drifted `0 -> 1`; restored immediately to `0` and verified **`SETTINGS_DIFF=NONE`**. Display put asleep; `/sdcard/r74d_*.xml` removed; diagnostic APK #1 left installed.

## 6. Final User-Assisted Manual Acceptance & Closure (`13/13 PASS`; Combined `44/44 PASS`)

Recorded strictly as user-assisted physical acceptance on diagnostic `R7.4D` (`1a85c72`, 2026-12-30). Additional observations: **None**.

- **Appearance (`6/6 PASS`):**
  - `A01` Whytify launcher icon: **PASS**.
  - `A02` Correct Cover accent from startup: **PASS**.
  - `A03` Repeated startup without preset flash: **PASS**.
  - `A04` No light-mode flash: **PASS**.
  - `A05` Custom and fixed preset startup: **PASS**.
  - `A06` Intentional artwork colour transitions: **PASS**.
- **Playlist creation (`7/7 PASS`):**
  - `B01` Plus icon opens dialog: **PASS**.
  - `B02` Label opens dialog: **PASS**.
  - `B03` Successful playlist creation: **PASS**.
  - `B04` Created playlist opens correctly: **PASS**.
  - `B05` Playlist persists across restart: **PASS**.
  - `B06` Upper-right Add button works: **PASS**.
  - `B07` Cancel and Android Back work: **PASS**.
- **Closed items:** `D01` (Cover accent startup flash), `D02` (Library `New playlist` tile & mobile dialog mount + D06 durable commit/retry), API 24+ robot launcher icon shadow (`drawable-v24/ic_launcher_foreground.xml`), and real-device playlist creation + restart persistence are **CLOSED / Accepted**.
- **Combined manual acceptance:** `R7.4C` `31/31` + `R7.4D` `13/13` = **`44/44 PASS`**.

## 7. Release Verdict

- **R7.4D corrective development:** **COMPLETE**.
- **Diagnostic R7.4D manual acceptance:** **PASS (`13/13`; combined `44/44`)**.
- **One trusted ordinary-build tester:** **GO** (ordinary APK `2CF61EC6A71EE6A0E6555CDD5FB75738C0970DBEFDFD83D063F626F2FD78D1A7`, **NOT yet runtime-tested on hardware**).
- **Broader private beta:** **HOLD** pending initial ordinary-build smoke test.
- **Public production release:** **HOLD** pending Phase 8 security, Android compatibility, `PERF-01`, and production signing cutover.

## 8. Prioritized Remaining-Work Plan

1. **Initial ordinary-build smoke test** (one trusted tester on `Whytify-Mobile-R7.4D-Beta.apk`; verify checklist in `README-TESTERS.txt`).
2. **Broader private beta feedback** (expand only after #1 passes with zero critical regressions).
3. **Three pending UI/UX walkthrough recordings** (review real-user flow videos for remaining friction/motion polish).
4. **`PERF-01` performance targets** (90 Hz cached navigation jank `<10%`; currently still above target).
5. **Renderer memory investigation** (WebView renderer settled PSS `<100 MiB`; currently ~`145–176 MiB`).
6. **Intermittent freeze & Bluetooth silence monitoring** (natural-use soak; preserve `Service.dump()` / `AudioFlinger` evidence on recurrence).
7. **Remaining data integrity & SAF verification** (multi-device SAF revocation, backup/restore edge cases, Android native preference/grant cleanup boundaries).
8. **Phase 8 security & Android compatibility** (API 26–36 coverage, permission/exported-component audit, JDK/lint hygiene, privacy docs audit).
9. **Production signing & migration** (release keystore outside repo, `com.suyashyadav21.whytify` cutover, backup/restore migration path from PoC ID).
10. **Public `v1.0.0` release** (only after #1–#9 clear release criteria).
