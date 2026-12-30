# Phase 8.2 — Owner Acceptance Closure, Minor UI Corrections and Release Preparation

Date: 2026-12-31
Branch: `r7-release-hardening`
Starting HEAD: `5ebcb5e` (accepted RC5 app source `05230e0`)
Existing ordinary APK (preserved byte-for-byte): `dist/private-beta/Phase8.1-RC5/Whytify-Mobile-Phase8.1-RC5.apk` (`20,598,607` B, SHA-256 `601DA66AD987D9D2E0260726F200B0AE6D2FA1365EBAE263228CFE05F68488E9`)
Scope: Code-only corrective batch + release preparation. **No APK built, no RC6 created, no phone interaction, no keystore generated, no production signing, no package migration, no pushes/tags.**

---

## 1. Ten Separate Verdicts

1. **RC5 owner acceptance (`05230e0`, `601DA66A...88E9`):** **`ACCEPTED — 13 PASS, 0 FAIL, 0 PENDING`** (A. Library layouts `4/4`, B. Now Playing artwork `7/7`, C. Quick regressions `2/2`). Historical RC4 failures remain preserved untouched.
2. **Liked Songs conditional toolbar correction (`P8.2-UI01`):** **`IMPLEMENTED — HOST VERIFIED`** (source updated; unbuilt).
3. **Playlist import footer correction (`P8.2-UI02`):** **`IMPLEMENTED — HOST VERIFIED`** (source updated; unbuilt).
4. **Targeted host verification:** **`PASS`** (CSS, DOM `19/19`, native-host `314/314`, Edge `77/77` layout matrix, `import::dialog` `3/3`, `downloads::` `7/7`, `song_tabs::` `1/1`, `fmt`, `diff --check`, Clippy `0` `whytify` warnings, ARM64 ordinary `ARM_ORD_RC=0` & diagnostic `ARM_DIAG_RC=0`).
5. **Preservation of previous corrections:** **`PASS`** (`RC3-BACK-01` real `VirtualDom` borrow tests pass; accepted RC5 Now Playing ambient artwork in `src/backend/palette_net.rs` & `src/features/player/mobile.rs` untouched; Downloads, History, and desktop repo `C:\Projects\Whytify` untouched).
6. **New source physical verification (`P8.2-UI01`/`UI02`):** **`PENDING`** (no Phase 8.2 APK built or installed yet).
7. **Existing RC5 private tester readiness (`05230e0`):** **`GO` (single trusted/private tester evaluation only)** — note that RC5 still exhibits the two minor un-fixed UI layout issues addressed in Phase 8.2 source (`P8.2-UI01` Row 2 Download button on partial Liked Songs; `P8.2-UI02` centered `← Back` in Bring a playlist footer).
8. **Isolated verification readiness (`D01`–`D08`):** **`READY — NOT EXECUTED`** (see updated [PHASE_8_ISOLATED_VERIFICATION_PLAN.md](PHASE_8_ISOLATED_VERIFICATION_PLAN.md); spare ARM64 device or dedicated Work Profile required).
9. **Production signing readiness:** **`PLAN READY — HOLD`** (no keystore generated, no password requested, no package cutover executed; owner-only offline process documented in [RELEASING.md](../RELEASING.md) §5).
10. **Public release readiness:** **`HOLD`** (pending new ordinary build verification, isolated `D01`–`D08`, API 26–36 / 16 KB runtime checks, offline production signing & `.poc` → `com.suyashyadav21.whytify` migration verification, online `cargo-deny` refresh, and finalized privacy notice).

---

## 2. Recorded RC5 Owner Manual Acceptance (`05230e0`)

Confirmed by project owner on `SM-A176B` (`Whytify-Mobile-Phase8.1-RC5.apk`, SHA-256 `601DA66AD987D9D2E0260726F200B0AE6D2FA1365EBAE263228CFE05F68488E9`):

### A. Library layouts — `4/4 PASS`
- Liked Songs compact, balanced toolbar in the all-downloaded state: **PASS**
- Downloads compact, balanced toolbar: **PASS**
- History date, count, and `Select` alignment: **PASS**
- `History` and `On this device` tabs fully visible: **PASS**

### B. Now Playing artwork — `7/7 PASS`
- `Cali Man` original blurred artwork silhouette: **PASS**
- `Mist` original blurred artwork silhouette: **PASS**
- Colourful cover artwork-derived background: **PASS**
- Same-cover transitions: **PASS**
- Different-cover transitions: **PASS**
- Rapid `A → B → A` switching without stale artwork: **PASS**
- Blurred artwork appears after restarting the app: **PASS**

### C. Quick regression checks — `2/2 PASS`
- Play/pause, seek, and next/previous: **PASS**
- Background playback and unlock responsiveness: **PASS**

**Total RC5 owner manual checklist: `13 PASS, 0 FAIL, 0 PENDING`.**
Unrelated open items (isolated `D01`–`D08`, API 26–36, quantitative performance targets, and production signing/cutover) are **not** marked passed.

---

## 3. Source Corrections Implemented (Unbuilt)

### `P8.2-UI01` — Liked Songs conditional toolbar across all download states
- **Root cause:** `LikedTab` (`src/features/library/song_tabs.rs`) previously passed `DownloadAllButton { compact: true }` to `TrackList::compact_controls` whenever 1+ songs were not downloaded, inserting a separate Row 2 and pushing `Default order` + `Select` onto Row 3.
- **Fix:**
  - `src/features/downloads/mod.rs`: Added `ListProgress` + pure `compute_list_progress(...)` + `list_progress_detail(...)` (preserving `list_progress(...)` signature untouched for all other callers). Tracks `done`, `total`, `queued`, `active`, `failed`, and `paused`.
  - `src/features/downloads/button.rs`: Added `LikedDownloadMeta` rendering directly beneath the song count inside `PlayBar::meta_below`:
    - **Empty** (`liked.is_empty()`): No `PlayBar`, `IllustratedEmpty`.
    - **Local-only / 0 downloadable** (`total == 0`): Song count only, no dead disabled button.
    - **None / Some downloaded** (`!busy && failed == 0 && done < total`): Actionable `↓ Download` `<button>` (`font-semibold text-fg`, `aria-label="Download all"`, calls `enqueue(&tracks)`).
    - **Queued / Paused** (`queued > 0 && !active`): Actionable `clock`/`pause` + `done/total` `<button>` opening `Route::Library { tab: "downloads" }`.
    - **In progress** (`active && !paused`): Actionable `14×14` SVG progress ring + `done/total` `<button>` opening `Route::Library { tab: "downloads" }`.
    - **Failed / Retry** (`!busy && failed > 0 && done < total`): Actionable `rotate-ccw` + `Retry` `<button>` (`text-danger`, calls `enqueue(&tracks)`, which clears matching entries from `FAILED` and re-queues missing tracks).
    - **All downloaded** (`all_downloaded()`): Quiet non-interactive `DownloadedStatus` (`role="status"`, `text-muted`, `download-done` icon) — unchanged from RC5.
    - **1-song list**: Uses the exact same state machine inside `PlayBar::meta_below`.
  - `src/features/library/song_tabs.rs`: `LikedTab` never passes `compact_controls` to `TrackList`, guaranteeing Row 2 is always balanced `Default order` (left) / `Select` (right) (`.ow-mobile-list-toolbar-split`).
  - `tools/tailwind.css`: Excluded `.ow-mobile-dl-meta-btn` from the generic `min-height: 48px` mobile button rule so Row 1 stays visually centered at `48 px`; added `margin-bottom: 12px` on `.ow-mobile-playbar:has(.ow-mobile-dl-meta-btn)` and an expanded `::after` pointer hit target (`inset-block: -16px -12px; inset-inline: -6px`) providing **`48 dp` height × `49–87 dp` width** touch area with **zero overlap** against `Shuffle` or `Default order` even when wrapped at `320 dp @ 2.0x`.
  - Unchanged: `Downloads` tab, `History` tab, `PlaylistPage`, Now Playing ambient artwork, and desktop repo.

### `P8.2-UI02` — Playlist import dialog footer alignment
- **Root cause:** `.ow-mobile-shell .ow-import-dialog .ow-dialog-footer:has(.ow-import-footer-btn)` used `grid-template-columns: repeat(2, minmax(0, 1fr))` with `width: 100%; justify-content: center;`, centering `← Back` inside the left half.
- **Fix:**
  - `src/features/import/dialog.rs`: Applied `ow-import-footer-back` / `ow-import-footer-next` on Android across all 2-button import footers (`Link` for Spotify/Apple/YouTube, `Preview`, and `Failed`). Preserved `ConfirmClose` (`Stay`/`Leave`), `Result` (3-button), single-button busy steps, desktop classes, and the `RC3-BACK-01` fix (`let step = *ctx.step.peek(); let confirming = *ctx.confirming.peek(); match back_action(step, confirming)`).
  - `tools/tailwind.css`: Switched `.ow-dialog-footer:has(.ow-import-footer-btn)` to `display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px;`. `.ow-import-footer-back` uses `width: auto; min-height: 48px; padding-inline: 0 12px; justify-content: flex-start;` (flush-start with dialog content edge). `.ow-import-footer-next` uses `width: auto; min-width: 152px; max-width: 100%; margin-inline-start: auto; justify-content: center; padding-inline: 20px;` (flush-end, wide pill matching mockup). Excluded `.ow-import-footer-next` from the higher-specificity `:not(...)` `min-width: 48px` rule so `min-width: 152px` takes effect without `!important`.

---

## 4. Targeted Host Verification Evidence

Evidence directory: `target/r7-evidence/phase8-2/` (gitignored):
- `verify-phase8-2.mjs`
- `layout-matrix.json` (`77` rendered cases: `66` Liked Songs + `11` Import footer across `320`, `360`, `393`, `412`, `600`, `840 dp`, `1.0x`/`1.3x`/`2.0x` font scale, Gece dark, Kağıt light, LTR & RTL using bundled `Inter Variable` and `Plus Jakarta Sans Variable` fonts)
- `liked-compare.png` (before/after + all states visual comparison)
- `import-compare.png` (before/after + Spotify/Apple/YouTube/Preview/Failed/ConfirmClose/RTL visual comparison)

Results:
- CSS rebuild (`cd tools; npm run css`): **PASS** (`587 ms`).
- `node --test scripts/test-dom.cjs`: **`19/19 PASS`**, `0` fail (updated superseded RC3/RC5 `song_tabs.rs` assertions; added Phase 8.2 test checking `LikedTab`, `ListProgress`, `LikedDownloadMeta`, `.ow-import-footer-back`/`next`, and `RC3-BACK-01` guard).
- `python scripts/verify-native-host.py`: **`PASS`** (`314` source/license files verified).
- Headless Edge matrix (`77` cases, synthetic HTML fixture — **not** Android WebView):
  - `LIKED_FAILS=0`: `360 dp @ 1.0x` partial gives `pbH=48`, `tbH=48`, `sameRowToolbar=true`, `twoRowsNormal=true`, `hitW=87.2`, `hitH=48`, `hitOverlap=false`, `overflow=false`. `320 dp @ 2.0x` partial gives `hitOverlap=false` after `margin-bottom: 12px` fix.
  - `IMPORT_FAILS=0`: `360 dp @ 1.0x` LTR & RTL both give `startDelta=0`, `endDelta=0`, `sameRow=true`, `overflow=false`, `overlap=false`, `backW=71.4`, `backH=48`, `nextW=152`, `nextH=48`.
- Targeted Rust tests:
  - `cargo test --bin whytify features::import::dialog::tests`: **`3/3 PASS`** (both pre-fix `AlreadyBorrowed` repros + 4-arm handler test).
  - `cargo test --bin whytify features::downloads::`: **`7/7 PASS`** (includes new `list_progress_detail_covers_all_liked_states`).
  - `cargo test --bin whytify features::library::song_tabs::`: **`1/1 PASS`**.
- `cargo fmt --check`: **PASS** (`FMT_RC=0`).
- `git diff --check`: **PASS** (`0` whitespace errors).
- `cargo clippy -p whytify --all-targets -- -D warnings`: **PASS** (`CLIPPY_RC=0`, `0` warnings in `whytify`; only pre-existing vendor `wry`/`dioxus-desktop` warnings).
- Android ARM64 `cargo check` (NDK `28.2.13676358`):
  - Ordinary (`cargo check --target aarch64-linux-android`): **`PASS`** (`ARM_ORD_RC=0`, `3m 14s`)
  - Diagnostic (`cargo check --target aarch64-linux-android --features lifecycle-diagnostics`): **`PASS`** (`ARM_DIAG_RC=0`, `1m 11s`)

*(Honest fixture note: `Kağıt` light preview cards inside `liked-compare.png` / `import-compare.png` inherited the root `html[data-theme="dark"]` variables during batch showcase capture; CSS layout geometry is identical across themes.)*

---

## 5. Consolidated Outstanding Verification Inventory

| Category | Verified / Closed | Remaining / Open |
|---|---|---|
| **Host unit / DOM / native-host** | Phase 8.1 clean suite `560/0/7`, RC5 `566/0/7`, Phase 8.2 targeted `11/11` + `DOM 19/19` + `314/314` + Clippy `0` | Run 1 full `cargo test` when cutting the next release APK |
| **Owner-accepted physical (RC5 `05230e0`)** | `13/13 PASS` (Library `4/4`, NP artwork `7/7`, quick regressions `2/2`); `RC3-BACK-01` closed on RC4 (`9/9`) | None for RC5; new Phase 8.2 UI edits (`P8.2-UI01`/`UI02`) are unbuilt/`PENDING` |
| **Isolated destructive (`D01`–`D08`)** | Host synthetic tests pass | Spare ARM64 device / Work Profile execution of [PHASE_8_ISOLATED_VERIFICATION_PLAN.md](PHASE_8_ISOLATED_VERIFICATION_PLAN.md) §3 |
| **Bluetooth / Audio FX (`P05`)** | RC4 owner BT check passed | If silence recurs, capture `dumpsys audio` before resetting FX |
| **API / device compatibility** | API 37 (`SM-A176B`, ARM64) verified; `16 KB` `0x4000` ELF + `zipalign -P 16` offline PASS | Physical/emulator API 26–36 runtime checks & 16 KB kernel runtime load |
| **Performance targets** | `PERF-02` flat/no leak (`105.6–116.6 MiB` WV, `~200 MiB` main); R7.5 `drawVk gt25: 10→1` | `<10%` 90 Hz jank, `<100 MiB` settled WV PSS, true `WARM`/touch-to-present/DSP |
| **Security & dependencies** | `L02`/`L03`/`L04`/`P8.4`/`D08`/`P8.11` fixed; all 3 `RUSTSEC` CVEs fixed (`zbus 5.19.2`, `zvariant 5.15.2`) | Refresh `cargo-deny` online before public release; Linux-only yanked `field-offset 0.3.6` absent on Android |
| **Signing & migration** | Plan documented in [RELEASING.md](../RELEASING.md) §5 + [PHASE_8_1_FINAL_CORRECTIVE_HARDENING.md](PHASE_8_1_FINAL_CORRECTIVE_HARDENING.md) §8 | Offline production keystore, `com.suyashyadav21.whytify` (`1.0.0`, `versionCode 1`) cutover, `.poc` → production backup/restore test |
| **Docs & notices** | `docs/PRIVACY.md`, `docs/RELEASING.md`, `docs/audit/PHASE_8_ISOLATED_VERIFICATION_PLAN.md` updated; `LICENSE`/`NOTICE.md`/`THIRD_PARTY_NOTICES.md` preserved | Finalize `docs/PRIVACY_NOTICE_DRAFT.md` effective date & verify against final shipped APK |

---

## 6. Release Prep & Companion Verification

- **`dist/private-beta/Phase8.1-RC5/Whytify-Mobile-Phase8.1-RC5.apk`**: verified untouched (`20,598,607` B, `601DA66AD987D9D2E0260726F200B0AE6D2FA1365EBAE263228CFE05F68488E9`).
- **`docs/PRIVACY.md`**: updated outdated R4/R5 status paragraph to reflect current Android implementation (local library, Media3 playback/recovery, `allowBackup="false"`, zero telemetry/keystore).
- **`docs/PRIVACY_NOTICE_DRAFT.md`**: reviewed — matches `docs/PRIVACY.md` (`allowBackup="false"`, exact destination list, desktop-only exclusions).
- **`docs/RELEASING.md`**: tightened §5.1–§5.3 for `com.suyashyadav21.whytify` (`1.0.0`, `versionCode 1`), offline keystore/private password entry, backup-based migration alongside `.poc`, and current `cargo-deny` status.
- **`docs/audit/PHASE_8_ISOLATED_VERIFICATION_PLAN.md`**: finalized `D01`–`D08` matrix with setup/fixtures, actions, expected results, cleanup, spare ARM64 device preference, and next post-Phase-8.2 smoke checklist.
- **`LICENSE`, `NOTICE.md`, `THIRD_PARTY_NOTICES.md`**: intact and unmodified.

---

## 7. Recommended Next Step

Wait for owner approval to build **one** ordinary (non-diagnostic) APK containing Phase 8.2 (`P8.2-UI01`/`UI02`) after running one clean full `cargo test`, then perform a brief in-place smoke check on `SM-A176B` (Liked Songs partial/queued/failed/all states + Import footer LTR + `KEYCODE_BACK` + quick Now Playing check) before broader private distribution. Production signing and `com.suyashyadav21.whytify` cutover remain separately gated.
