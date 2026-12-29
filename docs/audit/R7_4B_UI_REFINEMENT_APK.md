# Whytify Mobile — R7.4B Final UI Polish, Dual APKs & Offline Verification

Date: 2026-12-29
Branch: `r7-release-hardening`
Base HEAD: `af7c39f`
Final APK source revision: **`b5ff045`** (`b5ff0455e9ed8090bcc3882faf90071448ff280a`)
Physical reference device: Samsung `SM-A176B`, serial `RZCYA1KNJTE` (**NOT connected during this run — install & Gates A–D pending**)

## 1. Scope & Final Minor Source Corrections (`b5ff045`)

- **`3.1` Duplicate Back suppression & DetailHero consistency (`src/routes.rs`, `src/features/library/title_editor.rs`, `src/features/library/smart.rs`, `tools/tailwind.css`):**
  - Extended `Route::shows_mobile_header_back()` to also return `false` for `Route::Playlist { .. }` and `Route::SmartPlaylist { .. }` (both loaded and `NotFound` views already render an in-page `BackButton`). `Route::DuplicatesPage` remains unchanged (`true`).
  - Added `.ow-playlist-title-btn` on `TitleEditor` and `.ow-smart-title-wrap` + `.ow-hero-title` on `SmartPlaylistPage` so narrow mobile hero titles center cleanly and restore left-alignment at `>=840px`.
- **`3.2` Mobile-specific `Local` import wording (`assets/locales/en.json`, `tr.json`, `src/features/import/link_step.rs`):**
  - Added `"import.source.files.help.android"` (`"Music files on this device, such as mp3, m4a or flac"` / `"Bu cihazdaki mp3, m4a, flac gibi müzik dosyaları"`).
  - Extracted `local_source_help_key(is_android: bool)` wired to `cfg!(target_os = "android")`. Desktop wording and SAF logic are unchanged. Other 13 locales fall back to English for this key (matching `home.quick.liked`).
- **`3.3` Now Playing inline artist tap target (`src/features/player/mobile.rs`, `tools/tailwind.css`):**
  - Added `py-1 -my-1` on `NowPlayingSubtitle`'s `<p class="truncate ...">` so WebView hit-testing does not clip vertical padding inside `overflow: hidden`, and bumped `.ow-mobile-now-playing .ow-np-artist-btn` to `padding: 6px 1px; line-height: 1.3; vertical-align: baseline;`.
  - **Accessibility tradeoff:** Full `48 dp` per individual inline multi-artist link is impractical inside a compact single-line subtitle without reintroducing excessive title-to-artist separation or overlapping adjacent artist buttons. Typical unclipped inline vertical tap height is now ~28–30 px while album artwork and the Artist page remain full-size targets.
- **`3.4` Artist actual DOM reading/focus order (`src/features/artist/page.rs`, `tools/tailwind.css`):**
  - Extracted `artist_section_order(is_android: bool)` returning `["songs", "albums", "bio"]` on Android and `["bio", "songs", "albums"]` on desktop.
  - Built `bio_el`, `songs_el`, `albums_el` once and emitted them in actual DOM order so reading and keyboard-focus traversal match the mobile visual order without duplicate mounts, subscriptions, or requests. Removed the redundant CSS `order: 1/2/3` overrides from `tools/tailwind.css`.

## 2. Consolidated Host Verification (`b5ff045`)

- `cd tools; npm run css` — **PASS** (`tailwindcss v4.3.5`, `606 ms`).
- `node --test scripts/test-dom.cjs` — **PASS (`10/10`, `278.10 ms`)**.
- `python scripts/verify-native-host.py` — **PASS (`314` source/licence files verified)**.
- `cargo fmt --check` / `git diff --check` — **PASS**.
- Full `cargo test` — **PASS (`543 passed; 0 failed; 7 ignored` across `550` tests, `6.61 s`)**, including new `artist_section_order_matches_visual_and_dom_order`, `local_source_help_key_uses_device_wording_on_android_only`, and updated `detail_hero_routes_suppress_duplicate_mobile_header_back`.
- `cargo clippy -p whytify --all-targets -- -D warnings` — **PASS** (`0` warnings/errors in `whytify`; pre-existing `wry` 1 / `dioxus-desktop` 3 unchanged).
- `cargo check --target aarch64-linux-android` (NDK `28.2.13676358` LLVM) — **PASS** (`rc=0`).
- `cargo check --target aarch64-linux-android --features lifecycle-diagnostics` — **PASS** (`rc=0`).

## 3. Authorized Dual APK Artifacts (Same Source Revision `b5ff045`)

Both APKs are aligned (`zipalign -p -f 4`), signed with the existing temporary development keystore (`~/.android/debug.keystore`, v2/v3 verified, certificate SHA-256 `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`), package ID `com.suyashyadav21.whytify.poc`, version `0.3.0` (`versionCode=1`), `launchMode=singleTask`, `android:debuggable` absent/false, exact 8-permission manifest parity with `R7.4A` (no `READ_EXTERNAL_STORAGE`, `WRITE_EXTERNAL_STORAGE`, `MANAGE_EXTERNAL_STORAGE`), packaged `whytify-dom.js` byte-for-byte identical to repo source, and no keystore files inside either APK.

### APK #1 — Diagnostic Release APK (`-Release -LifecycleDiagnostics`)
- Path: `target/r7-evidence/r7-4b-consolidated-apk/app-release-dev-signed.apk`
- Size: **`20,287,404` bytes** (`+4,096` bytes vs `R7.4A` `20,283,308` B)
- `libmain.so`: `28,363,456` bytes (`+7,744` bytes vs `R7.4A` `28,355,712` B); `classes.dex`: `2,702,224` bytes
- SHA-256: **`A1017776B518D475D252C9DEFD5BB3FD64889F594776F2977771B7DC4890F105`**
- Build time: `10m 57s` (`dx` `579.45 s` + Gradle `assembleRelease`)
- Verification report: `target/r7-evidence/r7-4b-consolidated-apk/offline-verification-report.txt` (**`OVERALL: PASS`**)
- Confirmed PRESENT: `R7DiagHost`, `R7DiagRust`, `R7DiagWeb`, `R7DiagNative`, `R7DIAG_JS`, `R7DIAG_ACK`, `nativeDumpHostDiagnostics`, `recordWebDiag`, `=== Whytify Host Diagnostics ===`, `whytify-wipe-pending`, `import.source.files.help.android`, `Music files on this device`, `ow-playlist-title-btn`, `ow-smart-title-wrap`, `ow-np-artist-btn`.
- Confirmed ABSENT: `diagExpPayload`, `domDiagOps`, `R7DIAG_EXP_START`, `R4SafGrantRevocationReceiver`, `diag_exp`.

### APK #2 — Private Beta Ordinary Release APK (`-Release`, NO `-LifecycleDiagnostics`)
- Path: `dist/private-beta/R7.4B/Whytify-Mobile-R7.4B-Beta.apk` (gitignored under `/dist/`)
- Size: **`20,250,540` bytes** (`-32,768` bytes vs `R7.4A`; `-36,864` bytes vs diagnostic APK #1)
- `libmain.so`: `28,298,648` bytes (`-57,064` bytes vs `R7.4A`); `classes.dex`: `2,698,860` bytes
- SHA-256: **`FE523A2FAE7D0D6772C18AAA3D14A8C032C597AFD66579AF2B7354EF9F561C41`**
- Build time: `14m 32s`
- Verification report: `target/r7-evidence/r7-4b-beta-apk/offline-verification-report.txt` (**`OVERALL: PASS`**)
- Confirmed ABSENT: `R7DiagHost`, `R7DiagRust`, `R7DiagWeb`, `R7DiagNative`, `R7DIAG_JS`, `R7DIAG_ACK`, `nativeDumpHostDiagnostics`, `recordWebDiag`, `=== Whytify Host Diagnostics ===`, `R7Diag`, `R7DIAG_`, `diagExpPayload`, `domDiagOps`, `R7DIAG_EXP_START`, `R4SafGrantRevocationReceiver`.
- Confirmed PRESENT: `whytify-wipe-pending`, `poisoned` (fail-closed `RUNTIME_LOCK`), `android-uris.json`, `ow-mobile-now-playing`, `WhytifyMediaService`, `SafPickerActivity`, `set_input_value`, `import.source.files.help.android`, `Music files on this device`, `ow-playlist-title-btn`, `ow-smart-title-wrap`, `ow-np-artist-btn`.
- Companion tester files in `dist/private-beta/R7.4B/` (no keystore copied, no `.idsig` sidecar left):
  - `README-TESTERS.txt` (`2,741` B, SHA-256 `75753fcb3a2044c15f143369d9996ac6e0d421a8a0031af8f269a86770851286`)
  - `KNOWN-ISSUES.txt` (`2,041` B, SHA-256 `fa965b43c723ab42c19df72909ed7fb72d9968cb762c4a577dc559b4d9468dcd`)
  - `BUG-REPORT-TEMPLATE.txt` (`1,140` B, SHA-256 `06c5e558dc053c6806f609961174e4594194e77b39781297862313b2848bc1af`)
  - `SHA256SUMS.txt` (`354` B)
- **Not physically tested:** The ordinary Private Beta APK was NOT installed on the phone and has NOT been runtime-tested on hardware.

## 4. Physical Installation & Acceptance Status (`SM-A176B`, `RZCYA1KNJTE`, 2026-12-29)

- **Install verdict:** **PASS** — diagnostic APK #1 (`A1017776B518D475D252C9DEFD5BB3FD64889F594776F2977771B7DC4890F105`) installed in place via `adb install -r` (`firstInstallTime=2026-12-15 21:15:23` unchanged, `lastUpdateTime=2026-12-29 18:48:23`, all `9` permissions intact incl. `ACCESS_LOCAL_NETWORK`, `MediaSession` `NONE(0)` with no autoplay, `PID=11238`, `WV_PID=11309`).
- **Pre-install conditions:** Android `17` / API `37`, `90.0 Hz`, `1080×2340`, density `450` (override `480`), USB charging (`46% → 51%`), temp `30.7°C → 29.6°C`, `Thermal Status: 0`, `PRE_PID=` empty.
- **Cold startup:** `TotalTime=275 ms`, `WaitTime=278 ms` (vs `R7.4A` `253 / 257 ms`). Startup `Service.dump()`: `eq=7 ew=7 ea=7 ed=0 ec=0 stale=0`, `failures:` empty, `0` logcat errors.
- **Gate A results:**
  - `U02` 5-cycle regression: **5/5 PASS** (`PID=11238` unchanged, focus stayed in Whytify).
  - Final `Service.dump()`: `eq=541 ew=541 ea=540 ed=1 ec=0 stale=0`, `lock max_wait_us=505 max_hold_us=54144`, `1` recovered `ws_close` (`seq=456`) after a Gate B Dialer round-trip, `FINAL_LOGCAT_LINES=4553`, **`FINAL_ERR_LINES=0`**.
  - Settings scroll clearance: **`96 px`** clear above `MiniPlayer` after 6 swipes (`last_y2=1797`, `mini_top=1893`).
  - **DEFECT — Overlay-first Back on Import dialog:** `KEYCODE_BACK` left `Bring a playlist` open after `1,500 ms` (`open=1 after=1 on_more=0`). Dialog closes cleanly via `X` button.
- **Gate B results (non-private geometry checks only; no screenshots/XML saved):**
  - `Home`: **PASS** — header `Whytify=[186,147][390,219]`, `Settings=[888,111][1032,258]`, `0` header Back, `desc='Liked Songs'`, `6` cards `477×174 px`, `MiniPlayer` visible.
  - `Import` dialog: **PASS** — 4 uniform `375×330 px` tiles; `Local: Music files on this device, such as mp3, m4a or flac`.
  - `Album` hero: **PASS** — header `Whytify=[186,147][390,219]` (exact match with Home), `0` header Back, `1` in-page Back `[12,306][288,450]`, `Play`/`Shuffle` side-by-side + centered wrapped `Save`.
  - **DEFECT — Now Playing inline artist button height:** Live `NP_ARTIST_BTN` measured **`w=390 h=147 px` (`49 dp`)** (`title_to_artist_gap_px=9`, `artist_to_seek_gap_px=45`). Confirmed read-only root cause in `tools/tailwind.css:1088`: `.ow-mobile-shell button:not(...)` (specificity `(0,7,1)`) does **not** include `:not(.ow-np-artist-btn)`, overriding `.ow-mobile-now-playing .ow-np-artist-btn` (`(0,2,0)`).
  - `Artist`, `Playlist`, `SmartPlaylist`: **UNVERIFIED (user-assisted Gate C/D required)** — automated `Artist` tap did not dismiss `NowPlaying` cleanly before dump.
- **Lightweight perf vs `R7.4A` (apples-to-apples single-block `GPU HISTOGRAM` + header-named `PROFILEDATA`):**
  - `W1` (`cached_4tab_120_mini`): `R7.4B` `300` frames / `300` janky (`100%`), `p50=42 / p95=73 ms`, `gpu_p50=15 / gpu_p95=4950 / gt25=73`, `pd_tot=44.60 / 78.59 ms`, `pd_gpu=39.46 / 64.75 ms` (vs `R7.4A` `418` frames / `400` janky `95.69%`, `p50=32 / p95=117 ms`, `gpu_p50=5 / gt25=33`, `pd_tot=33.75 / 115.71 ms`, `pd_gpu=29.18 / 113.74 ms`).
  - `W3` (`home_revisit_20_mini`): `R7.4B` `50` frames / `50` janky (`100%`), `p50=44 / p95=53 ms`, `gpu_p50=16 / gt25=10`, `eq_delta=50` (`2.5/tap`) (vs `R7.4A` `65` / `61` `93.85%`, `p50=24 / p95=113 ms`, `gpu_p50=4 / gt25=9`, `eq_delta=33` `1.65/tap`).
  - Memory (MiB): `main_after_nav=321.3` (vs `297.0`), `main_settled_10s=255.0` (vs `226.5`, `<260` PASS), `wv_after_nav=176.5` (vs `165.0`), **`wv_settled_10s=178.5`** (vs `107.7`, `+70.8 MiB`, `>100 MiB`).
  - **Disclosed condition difference:** `PREPERF np_open=1` immediately prior to `W1` (the `Exit full screen` tap was not re-dumped to confirm dismissal before `W1`, and `NowPlaying` + `Album` high-res artwork textures were warm in WebView renderer memory). `R7.4B` showed better `p95` tails (`73` vs `117 ms`) but worse medians, `gt25`, and `WV PSS`.
- **Settings integrity & cleanup:** **`SETTINGS_DIFF=NONE`** across all 21 tracked settings; `/sdcard/r74b_*.xml` removed; display put asleep safely; diagnostic APK #1 left installed. Evidence saved under `target/r7-evidence/r7-4b-physical-acceptance/` (gitignored).
- **Private Beta APK #2 preserved:** Verified untouched (`20,250,540` B, `FE523A2FAE7D0D6772C18AAA3D14A8C032C597AFD66579AF2B7354EF9F561C41`, all 4 companion `.txt` files intact). **NOT installed or physically tested.**
- **Recommendation:** **HOLD** on broader private beta distribution until the user completes Gate C/D visual checks and the two confirmed defects (`tools/tailwind.css:1088` `.ow-np-artist-btn` override + `Import` dialog `KEYCODE_BACK` dismissal) are decided. Safe for user visual acceptance testing on the installed diagnostic APK #1.
