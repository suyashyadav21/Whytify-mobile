# Phase 8.4A — First-Time User Experience, UI Polish, `DATA01`, `BUILD01` & RC6 Reconciliation

Date: 2026-12-31
Branch: `r7-release-hardening`
Base commit: `158abc3` (Phase 8.2 docs; app source `a7c9b51`)
Scope: **Code-only corrective batch** — **NO** APK built, **NO** RC7 artifact, **NO** phone installation or mutation, **NO** production keystore/signing/cutover, **NO** desktop repository edits, **NO** pushes/tags.
Primary phone (`SM-A176B`, `RZCYA1KNJTE`): untouched.
Spare phone (`vivo V2407`, `10BE7Z3PAC000LQ`): untouched in Phase 8.4A (prior RC6 findings reconciled strictly from preserved evidence).

---

## 1. The 16 Final Verdicts

| # | Area | Verdict | Basis / Notes |
|---:|---|---|---|
| 1 | **`QA01`** RC6 reconciliation | **PASS** | `0` overlapping processes; `1,031/1,031` identical payload entries between unsigned `C8440757...8ED52` and Execution B `63FC0889...5427`; `SHA256SUMS.txt` mismatch documented and left untouched; Execution A unavailable & not reconstructed; all 9 prior APKs intact. See [PHASE_8_3_RECONCILED_VERIFICATION_MATRIX.md](PHASE_8_3_RECONCILED_VERIFICATION_MATRIX.md). |
| 2 | **`DATA01`** strict backup validation | **PASS — host verified** | `versioned::decode_strict` + `validate_settings_field_types` at the external backup boundary; `6/6` `store::backup::` tests pass including `wrong-types.json` and 5 other malformed cases; valid `v1` backups still accepted. Physical re-test pending RC7. |
| 3 | **`UI01`** Android wording | **PASS — host verified** | Added `home.welcome.body.android` & `first_run.subtitle.android` (`"No account needed. Your library and preferences stay on your phone."`) across all 15 locales; desktop keys (`"on this computer"`) preserved untouched. |
| 4 | **`UI02`** clipped empty-Home quick-action cards | **PASS — host verified** | Replaced `.ow-tile` (`height: 76px`) on Android starter cards with horizontal 2×2 `.ow-mobile-starter-card` (`height: auto; min-height: 48px`). Zero clipping across `320–840 dp` & `100%–200%` font scales (`Edge 13/13`). |
| 5 | **`UI03`** playlist grid top-edge alignment | **PASS — host verified** | Added `items-start` to both playlist grids (`playlists_tab.rs`) and `justify-start` to `NewPlaylistCard` (`cover.rs`). Zero spacer hacks; `plTopDelta: 0` across all widths & font scales. |
| 6 | **`UI04`** `More` import subtitle wrap | **PASS — host verified** | Removed `truncate` and added `py-2.5` + `leading-snug` on `More` import button (`mobile.rs`). Full label `"Bring a playlist from somewhere else"` wraps cleanly (`77 px` @ `384 dp/100%`, `93.5 px` @ `320 dp/200%`). |
| 7 | **`UI05`** compact mobile Welcome card | **PASS — host verified** | Compact `.ow-mobile-welcome` with `40×40` `Emblem`, inline language selector, concise Android body, full-width primary `"Find your first song"` → `Route::Search`, and quiet `"Skip for now"`. |
| 8 | **`UI06`** fresh-install mobile Home redesign | **PASS — host verified** | `mobile_starter = cfg!(target_os = "android") && starter` hides duplicate `HomeQuickGrid`, shows compact Welcome, 2×2 starter grid (`Liked Songs`, `Discover`, `Import`, `Local music`), tinted 2×2 mood cards (`Feel good`/`Chill`/`Romance`/`Focus`), real provider discovery shelves, and `Explore podcasts` → `Route::PodcastsPage {}`. |
| 9 | **`UI07`** discovery loading/offline/empty states | **PASS — host verified** | `DiscoverRows` handles bounded `RowSkeleton`, offline-no-cache notice (`circle-alert` + `Retry`), offline-with-cache banner (`cached_offline` + `Retry`), and empty-shelf guard while preserving `RequestGuard`. |
| 10 | **`BUILD01`** Gradle daemon pipe hang | **PASS — host verified** | `scripts/build-android.ps1` scopes `-Dorg.gradle.daemon=false` in `$env:GRADLE_OPTS` inside `try/finally` around `& dx @dxArgs`, restoring exact prior state including unset. Verified `PS_PARSE_ERRS=0`, unset/custom/existing-flag unit checks. End-to-end Android build check pending RC7. |
| 11 | **Established-user Home preservation** | **PASS — host verified** | `!starter` path unchanged: `HomeQuickGrid`, `Recommended`, `Mixes`, `Recent`, `DiscoverRows` horizontal mood pills (`compact_moods: false`), `GenreRows`, `Liked`, `ImportCard`, `.ow-mobile-home-card`, and `.ow-quick-card` untouched. |
| 12 | **Targeted host verification** | **PASS** | `fmt=0`, `diff --check=0`, `CSS=0` (`183 ms`), `DOM=20/20`, `verify-native-host=314/314`, `Clippy=0` (`0` `whytify` warnings), `store::backup::=6/6`, `store::podcasts::=5/5`, `features::home::=23/23`, `features::library::=37/37`, ARM64 ordinary `check=0`, ARM64 `lifecycle-diagnostics` `check=0`, Edge layout matrix `13/13` (`FAILS=0`). |
| 13 | **New source physical verification** | **PENDING** | No APK built and no device accessed in Phase 8.4A. |
| 14 | **Remaining `D01`–`D08` release requirements** | **PARTIAL / OPEN** | `DATA01` (`D02` wrong-types), `D01` full `v1` commit, `D03` queue/index/position/shuffle/repeat parity, `D05` duplicate merge & undo conflict, and `D07` actual OS revoke/regrant remain pending RC7 physical testing on `vivo V2407`. |
| 15 | **`RC7` readiness** | **GO (pending owner approval)** | All Phase 8.4A fixes compile, pass host/Clippy/ARM64 checks, and have a concrete verification plan ([PHASE_8_4A_RC7_VERIFICATION_PLAN.md](PHASE_8_4A_RC7_VERIFICATION_PLAN.md)). Full unfiltered `cargo test` runs at the RC7 pre-build gate. |
| 16 | **Public release readiness** | **HOLD** | Requires RC7 physical pass on `vivo V2407` + `SM-A176B`, API `26`–`34` coverage, real `16 KB` kernel runtime check, refreshed online `cargo-deny`, offline production signing, `com.suyashyadav21.whytify` cutover, and finalized privacy notice. |

---

## 2. Root Causes & Implementation Details

- **`DATA01` double-layer defect:**
  1. `versioned::decode` fell back to `T::salvage`, silently dropping `"playlists": "NOT_AN_ARRAY"` to `[]` instead of rejecting the backup. Added `versioned::decode_strict` (no salvage fallback; still migrates older versions and rejects `from > T::VERSION`). Internal store loading remains unchanged.
  2. `Settings` also uses field-level `#[serde(deserialize_with = "lenient")]`, so `"theme": 42` silently reset to default even under `decode_strict`. Added `validate_settings_field_types(&Value)` in `src/store/backup.rs` before `decode_strict::<Settings>` exclusively at the external backup import boundary.
- **`UI02`:** `tools/tailwind.css` had `.ow-mobile-shell .ow-tile { height: 76px; padding: 12px; }`, crushing the stacked `ActionCard` (`44px` icon + `gap-3` + `overflow-hidden`) so label text clipped. Fixed with horizontal 2×2 `.ow-mobile-starter-card` (no `.ow-tile` class).
- **`UI03`:** `<button>` inside CSS grid stretched to match the taller `"0 songs"` `PlaylistCard` and vertically centered its inner content. Fixed with `items-start` on both grids + `justify-start` on `NewPlaylistCard`.
- **`UI04`:** `src/features/mobile.rs` used `block truncate` on `home.import_card.title`. Removed `truncate`, added `py-2.5` + `leading-snug`.
- **Icons & discovery capability audit:** `compass`, `podcast`, and `wifi-off` are not bundled in `assets/icons/`. Used verified bundled SVGs: `disc-3`, `mic-vocal`, `circle-alert`, `refresh-cw`, `heart`, `download`, `folder-open`, `languages`, `chevron-right`. Discovery shelves & mood chips reuse the existing live `api::discover` backend with `RequestGuard` race protection and region-scoped `home_discover.json` disk cache.
- **Locale parity:** Added 10 translated Android/first-run keys to all 15 locale JSON files (`de`, `en`, `es`, `fr`, `id`, `it`, `ja`, `ko`, `nl`, `pl`, `pt`, `ru`, `tr`, `uk`, `zh`). Verified `0` missing/empty new keys across all 15 files; existing key values unchanged (keys sorted cleanly).
- **`BUILD01`:** `dx build` invoked Gradle without `--no-daemon`, allowing `GradleDaemon 9.1.0` to inherit stdout/stderr pipes and block `Tee-Object` callers for ~3 hours after build completion (~`15m 10s`). Scoped `-Dorg.gradle.daemon=false` in `$env:GRADLE_OPTS` inside `try/finally` in `scripts/build-android.ps1`.

---

## 3. Evidence & Visual Verification

- Evidence directory (gitignored): `target/r7-evidence/phase8-4a/`
  - `fresh-home-gece-dark.png` (true isolated `Gece` dark sheet: Fresh Welcome, After Skip, Loading + Offline states)
  - `fresh-home-kagit-light.png` (true isolated `Kağıt` light sheet + custom accent `#0d9488`: Fresh Welcome, After Skip, Playlists + `More` wrap)
  - `playlists-more-established.png` (1 empty + long-title playlist align, `More` wrap, established-user Home preservation)
  - `verify-phase8-4a.mjs` (`MATRIX_TOTAL=13 FAILS=0`, `320/360/384/393/412/600/840 dp`, `100%/130%/200%`, `plTopDelta=0`, `clipped=false`, `overflow=false`, `minH>=48`)
  - **Synthetic fixture caveat:** Headless Edge HTML fixtures are NOT physical Android WebView evidence. Also note the synthetic fixture's loading skeleton used Tailwind arbitrary `w-[112px]` (not scanned into `assets/main.css`), causing the 3 placeholder rectangles in Panel 3 to collapse in that fixture; the real app's `RowSkeleton` uses `w-(--ow-card-w)` and `--ow-text` (verified present in `tools/tailwind.css`).
- **Pre-existing non-Whytify warnings:** `wry` (`1`) and `dioxus-desktop` (`3`) warnings during host compile; `0` warnings in `whytify` under Clippy `-D warnings`.
- **Android cross-checks:** `cargo check --target aarch64-linux-android` (`ARM_ORD_RC=0`) and `--features lifecycle-diagnostics` (`ARM_DIAG_RC=0`) using NDK `28.2.13676358` (existing `dead_code` warnings on desktop-only items unchanged).
- **Unresolved historical caveat:** `dist/private-beta/Phase8.3-RC6/SHA256SUMS.txt` still contains Execution A's hash (`E4AE88E8...FB35`) while the file on disk is Execution B (`63FC0889...5427`). Preserved untouched per constraint; superseded at RC7.
