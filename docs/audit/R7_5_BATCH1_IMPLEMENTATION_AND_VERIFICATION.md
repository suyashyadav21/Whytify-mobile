# Whytify Mobile — R7.5 Batch 1 Implementation & Verification

Date: 2026-12-30
Branch: `r7-release-hardening`
Base HEAD: `22b1652` (`R7.5` baseline & optimization plan)
APK source commit: **`c512792`** (`c5127923304409640bcd5754c14112661739497e`)
Diagnostic APK: `target/r7-evidence/r7-5-batch1-apk/app-release-dev-signed.apk`
Physical verification: **PENDING — no ADB device attached (`adb devices -l` empty)**

**Scope discipline:** Implemented **ONLY** `OPT-1`, `OPT-2`, `OPT-3`, and `R7.5-UI01`. Deferred `OPT-4` and `OPT-5`. Did **not** rebuild the ordinary Private Beta APK (`dist/private-beta/R7.4D/Whytify-Mobile-R7.4D-Beta.apk`). Did **not** modify `C:\Projects\Whytify`.

---

## 1. Separate Local Implementation Commits

1. **`9acb5de` — `OPT-1` (Pre-blurred ambient backdrop on Android, no live full-viewport blur)**
   - Files: `src/backend/palette.rs`, `src/backend/palette_net.rs`, `src/theme/mod.rs`, `src/theme/script.rs`, `tools/tailwind.css` (`+219/-11`).
   - Off-UI-thread `make_blurred_backdrop_data_uri`: `48×48` triangle resize, Gaussian sigma `5.0`, JPEG quality `72` (~1–2 KiB `data:image/jpeg;base64,...`). Computed free inside `palette_for` on Android (`spawn_blocking`), plus single-flight dedup (`blurred_in_flight()`) and bounded 16-entry LRU cache.
   - `safe_mobile_payload` sets `preblur_only: true` and passes only validated `data:image/jpeg;base64,` URIs (`burl`), never raw URLs.
   - `window.__owTheme` applies `data-preblurred`; mobile CSS disables live `filter: blur(16px)` and persistent `will-change` (`filter: none; will-change: auto; inset: -4%;`). Desktop untouched.
2. **`be21452` — `OPT-2` (DPR-safe Google CDN thumbnails for small `Cover` slots)**
   - Files: `src/backend/mod.rs`, `src/backend/palette_net.rs`, `src/ui/media.rs` (`+84/-2`).
   - `thumb_url(url, logical_px)`: `<=40 dp` -> `w128`, `41..=64 dp` -> `w192` (sharp at `3×` DPR, ~8–18× less RGBA8 than `544²`), `>64 dp` / non-Google / `owcover:` / malformed / disallowed -> unchanged.
   - Canonical URL preserved for palette cache identity and high-res Now Playing artwork.
3. **`b993abd` — `OPT-3` (Mobile-scoped `content-visibility: auto` on below-the-fold Home & History)**
   - Files: `src/features/home/{discover,page,recommend,sections}.rs`, `src/features/library/song_tabs.rs`, `tools/tailwind.css` (`+18/-6`).
   - Adds `.ow-home-shelf` (`content-visibility: auto; contain-intrinsic-size: auto 260px`) on `Mixes`, `Recent`, `Genres`, `Discover`, and `Liked` shelves (`HomeQuickGrid` and `Recommended` remain eager).
   - Adds `.ow-history-group` (`auto 420px`) on `HistoryTab` day groups where `n > 0`. Scoped inside `@supports (content-visibility: auto)` and `.ow-mobile-shell`.
4. **`c3db207` — `R7.5-UI01` (`SmartPlaylistDialog` mobile alignment fix, Create & Edit)**
   - Files: `assets/main.css`, `scripts/test-dom.cjs`, `src/features/library/smart.rs`, `src/ui/dialog.rs`, `tools/tailwind.css` (`+157/-30`).
   - Added optional `class` prop on `Dialog` and semantic classes (`.ow-smart-dialog`, `.ow-smart-match`).
   - Replaced all nonexistent `border-hairline` tokens (which fell back to stark white `currentColor`) with `border-line-strong` / `border-line`.
   - Compact single-row heading + aligned close button; stacked `Match` label above full-width 2-col horizontal `AND`/`OR` segmented grid; aligned `Sort by` / `Limit` row; balanced 2-col footer; `aria_label: t("common.remove")` on remove-rule button. Desktop untouched; shared by Create and Edit (`smart.rs:721`).
5. **`c512792` — Clippy `cfg`-gate fix for `OPT-1` desktop builds**
   - Files: `src/backend/palette.rs`, `src/backend/palette_net.rs`, `src/theme/mod.rs` (`+13/-7`).
   - Gated `HashSet`, `blurred_in_flight`, `cached_blurred_backdrop`, `blurred_backdrop_for`, and `palette.rs` re-exports under `#[cfg(target_os = "android")]` while keeping unit-tested helpers compiling on desktop. Applied `cargo fmt` alignment.

---

## 2. Host Verification Results

- `cd tools; npm run css` — **PASS** (`tailwindcss v4.3.5`, `439 ms`).
- `node --test scripts/test-dom.cjs` — **PASS (`12/12`, `431.48 ms`)**.
- `python scripts/verify-native-host.py` — **PASS (`314` files)**.
- Full `cargo test` (run at `c3db207`) — **PASS (`556 passed; 0 failed; 7 ignored` across `563` tests, `27.04 s`)**, incl.:
  - `opt1_blurred_backdrop_is_bounded_jpeg_data_uri_and_lru_evicts`
  - `opt1_mobile_payload_uses_only_validated_preblurred_jpeg_never_raw_url`
  - `opt2_thumb_url_picks_dpr_safe_sizes_and_preserves_other_providers`
- Post-`c512792` verification:
  - `cargo fmt --check` — **PASS**.
  - `git diff --check` — **PASS**.
  - `cargo clippy -p whytify --all-targets -- -D warnings` — **PASS** (`0` warnings/errors in `whytify`; pre-existing `wry` 1 / `dioxus-desktop` 3 unchanged).
  - `cargo test opt1_` — **PASS (`2/2`, `0.02 s`)**.
  - `cargo check --target aarch64-linux-android` (ordinary, NDK `28.2.13676358`) — **PASS**.
  - `cargo check --target aarch64-linux-android --features lifecycle-diagnostics` — **PASS**.

---

## 3. Consolidated Diagnostic Release APK & Offline Verification

Built via `.\scripts\build-android.ps1 -Release -LifecycleDiagnostics` (Temurin JDK 17, `lintVitalAnalyzeRelease` & `lintVitalRelease` PASS without exclusions, **`507.3 s`** total / Gradle `1m 12s`). Signed with `~/.android/debug.keystore` (v2/v3, cert `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`).

- Path: `target/r7-evidence/r7-5-batch1-apk/app-release-dev-signed.apk`
- Size: **`20,615,078` bytes** (`19.66 MiB`, within `<= 22 MiB` budget; `+290,816` B vs `R7.4D`'s `20,324,262` B)
- `libmain.so`: `29,061,584` B; `classes.dex`: `2,703,748` B
- SHA-256: **`CF9FD545B4413EB035643F7563A8531E37E030BEAD40F58B97F6BC7E01835AEA`**
- Offline report: `target/r7-evidence/r7-5-batch1-apk/offline-verification-report.txt` — **`OVERALL: PASS`**:
  - `zipalign -c -p 4`, `apksigner verify` (v2 & v3, expected cert), `com.suyashyadav21.whytify.poc` `0.3.0` (`versionCode=1`), non-debuggable, 8/8 permissions (no legacy storage perms), `MainActivity launchMode=singleTask`, `R4SafGrantRevocationReceiver` absent.
  - Whytify splash (`whytify_splash_icon`, `v31`/`night-v31`), PNG `mipmap/ic_launcher`, adaptive layers present; `ic_launcher.webp` and `drawable-v24/ic_launcher_foreground.xml` absent; no keystores inside APK; packaged `whytify-dom.js` byte-for-byte match.
  - All 9 diagnostic markers, all 16 `R7.4D`/prod markers, and all 10 Batch 1 markers (`data-preblurred`, `preblur_only`, `data:image/jpeg;base64,`, `ow-smart-dialog`, `ow-smart-match`, `ow-home-shelf`, `ow-history-group`, `content-visibility:auto`, `w128-h128`, `-l90-rj`) **PRESENT**; all 3 removed experiment markers **ABSENT**.
  - *(Note: initial verifier run checked literal `w192-h192`, which Rust builds dynamically via `format!("{}=w{target}-h{target}-l90-rj")`; replaced with `-l90-rj` and re-verified without rebuilding. `opt2_thumb_url_picks_dpr_safe_sizes_and_preserves_other_providers` tests `w192` output directly.)*

### Preserved R7.4D Artifacts (Unchanged)
- Ordinary Private Beta APK: `dist/private-beta/R7.4D/Whytify-Mobile-R7.4D-Beta.apk` — `20,291,494` B, SHA-256 `2CF61EC6A71EE6A0E6555CDD5FB75738C0970DBEFDFD83D063F626F2FD78D1A7`.
- `R7.4D` diagnostic APK: `target/r7-evidence/r7-4d-consolidated-apk/app-release-dev-signed.apk` — `20,324,262` B, SHA-256 `34910050C8091E14CEE8B8491516A950AF7B66CA5CB8EAACBF2D84286CD8AF30`.

---

## 4. Physical Verification Status — **HOLD (Device Disconnected)**

`adb devices -l` returned no connected device both before and after building (`SM-A176B`, `RZCYA1KNJTE` not attached). Zero physical tests were executed or claimed.

### Exact Pending Physical Protocol (Once `SM-A176B` Is Connected)
1. Capture read-only pre-install baseline (`firstInstallTime`, grants, `MediaSession`, tracked device settings).
2. In-place `adb install -r target/r7-evidence/r7-5-batch1-apk/app-release-dev-signed.apk`; verify `firstInstallTime` & grants unchanged and no unintended autoplay.
3. Repeat controlled `W1` (`cached_4tab_120`), `W3` (`home_revisit_20`), `RAPID_30` (`Search ↔ Library`) and compare directly against `R7.4D` baseline (`target/r7-evidence/r7-5-performance-baseline/`).
4. Capture a fresh **unlocked** Perfetto rapid trace (confirm foreground Whytify PID slices, not SystemUI/keyguard).
5. Capture exact-renderer-PID (`/u0a100i\d+`) memory curve at `0 / 10 / 30 / 60 s` plus a repeated navigation cycle (compare against `R7.4D` `136.74→130.13→99.74→97.29 MiB`).
6. Visually & functionally verify `SmartPlaylistDialog` (Create & Edit, Cancel, Android Back; **do not modify real user smart playlists**) and Cover ambient backdrop appearance/transitions.
7. Verify `SETTINGS_DIFF=NONE`, zero errors, and sleep display. Save evidence under `target/r7-evidence/r7-5-batch1/`.

Do **not** begin Batch 2 (`OPT-4`/`OPT-5`) until Batch 1 physical results are measured and reviewed.
