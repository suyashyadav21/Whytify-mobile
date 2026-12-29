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

## 4. Physical Installation & Acceptance Status

- **Blocked pending device connection:** `adb devices -l` returned an empty device list at all three checks during this session (`SM-A176B` / `RZCYA1KNJTE` not attached).
- No device settings were modified, no app data was touched, and `R7.4A` remains installed until the phone is connected and **diagnostic APK #1** is installed via `adb install -r`.
- **Pending upon device connection:** Pre-install baseline snapshot, `adb install -r` of APK #1 only, `Gate A` (smoke, `U02 >=3x`, `Service.dump()`), `Gate B` (automated layout geometry), user-assisted `Gate C` / `Gate D`, lightweight perf comparison vs `R7.4A`, and `SETTINGS_DIFF` report.
