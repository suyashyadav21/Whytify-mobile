# Whytify Mobile — Phase 8.1 RC3 Mobile UI/UX Corrective Batch

Date: 2026-12-31
Branch: `r7-release-hardening`
Baseline HEAD: `f20dfd4` (`RC2` app fix `42fb598`)
RC3 source commit: **`e490b9a`** (`e490b9a3fa71bdb73596b9ee10e9f15b5eb8b114`)
Consolidated ordinary APK: `dist/private-beta/Phase8.1-RC3/Whytify-Mobile-Phase8.1-RC3.apk` (gitignored)
Evidence: `target/r7-evidence/phase8-1-rc3-ui/`

Zero pushes, zero tags, zero publication, zero production signing, zero package migration, zero destructive tests, zero desktop regressions, zero live CSS blur/backdrop-filter, zero new dependencies or permissions. `Phase8.1-RC` and `Phase8.1-RC2` preserved byte-for-byte.

> **Attachment honesty note:** The prompt referenced 7 new screenshots; they were not present in this turn's attachment payload (the newest uploaded files were the 2 earlier `Cali Man` / `Mist` JPEGs). All 5 defects were diagnosed directly from source code and the prompt's exact specifications.

---

## 1. Eight Separate Verdicts

| Gate | Verdict | Rationale |
|---|---|---|
| **Five UI corrections (`RC3-UI01`–`UI05`)** | **COMPLETE (`e490b9a`)** | All 5 fixes + Library tab scroll affordance + §12 mobile copy updates implemented and verified by CSS rebuild, `16/16` DOM contracts, and headless Edge rendered layout measurements. |
| **RC2 ambient artwork preservation** | **COMPLETE + HARDENED** | `42fb598` preserved; §10 review caught a real lazy-poll missed-wakeup hazard in `tokio::sync::Notify::notified()` and replaced it with race-free `tokio::sync::watch`. |
| **Host verification** | **PASS** | `CSS 188 ms`, `DOM 16/16`, `fmt`, `diff --check`, Clippy `0` `whytify` warnings, single clean `cargo test` **`562 passed; 0 failed; 7 ignored`** (`7.02 s`), ARM64 ordinary & `lifecycle-diagnostics` PASS (`298` pre-existing warnings, `0` new). |
| **Offline APK verification** | **PASS** | `20,668,438` B (`+8,192` B vs RC2), `087367B5...965`, `v2`/`v3` dev cert `2edeaecb...feb6a`, Release lint PASS, `allowBackup=0x0`, 8 perms, `0/15` diag/test markers, `8/8` retained prod/RC3 markers, ELF `0x4000`, `zipalign -c -P 16 -v 4` OK-compressed. |
| **Physical verification** | **`PARTIAL PASS` / `FAIL` (`RC3-BACK-01`)** | Installed in place on `SM-A176B` (`2026-12-31`). `V01`/`V05`/`V07`/`V13`/`V15` **PASS**; `V02`–`V04` layout **PASS**; `V06`/`V14` **`PARTIAL PASS`**; `V09`/`V11` subtle preblur confirmed (`V08`/`V10` **`PENDING`**); **`V12` `FAIL`** — deterministic Rust main-thread panic on Android `KEYCODE_BACK` inside `ImportDialog` (`src/features/import/dialog.rs:33` → `flow.rs:85:14`). See [PHASE_8_1_RC3_PHYSICAL_VISUAL_ACCEPTANCE.md](PHASE_8_1_RC3_PHYSICAL_VISUAL_ACCEPTANCE.md). |
| **Owner visual acceptance** | **`PENDING`** | Automated smoke / headless layout measurements are not owner visual acceptance. |
| **Private tester readiness** | **`HOLD`** | **Downgraded from evaluation `GO`:** do not distribute RC3 until deterministic panic-freeze **`RC3-BACK-01`** is fixed and rebuilt. |
| **Public release readiness** | **`HOLD`** | Blocked on physical RC3 & owner acceptance, isolated `D01`–`D08`/SAF checks, API 26–36 & 16 KB runtime, provider compliance, and production signing/cutover. |

---

## 2. Owner-Reported Issue Matrix & Root Causes

| ID | Defect | Confirmed Root Cause | Fix (`e490b9a`) |
|---|---|---|---|
| `RC3-UI01` | Queue context menu excessive transparency | `queue_list.rs` Android branch rendered a bespoke `div` with `bg-surface` (`rgba(255,255,255,0.05)` — 95% transparent!), no backdrop blocker, no viewport clamping, and no `dialog[open][data-ow-overlay="menu"]` Back hook. Shared `MenuPanel` used translucent `.ow-glass` (`0.95`/`0.96`). | Replaced Android bespoke `div` with shared `DropdownMenu` (`Play now`, `Move up`, `Move down`, `Remove from queue`). Added mobile-scoped opaque `dialog[role="menu"].ow-glass` using `--ow-glass-solid` (`#1f1e22` dark / `#fdfcfa` light), `48 px` menuitem height, safe-area `max-height`, zero live blur. |
| `RC3-UI02` | Bring a playlist dialog broken mobile layout | `link_step.rs` used desktop horizontal `flex items-start gap-2` with `mt-[27px]` on `Paste from clipboard`, crushing the URL input on mobile widths. | Added `.ow-import-dialog` & `.ow-import-link-stack`: full-width editable `TextInput` stacked above full-width `Paste from clipboard` for Spotify, Apple Music, and YouTube/YTM; scrollable body; safe-area backdrop padding; balanced 2-col footer (`:has(.ow-import-footer-btn)`) accessible with keyboard open; desktop unchanged. |
| `RC3-UI03` | Search screen inconsistent alignment & spacing | `Tabs` (`.ow-seg mb-6`) wasn't full-width or evenly distributed, `mb-4` + `mb-6` + `SelectionBar mb-2` left large vertical gaps, and `SearchInput` inherited `outline-2 outline-offset-1`. | Added `.ow-mobile-search-page`, `.ow-mobile-search-input`, `.ow-mobile-search-tabs`: exact `0 px` edge alignment, full-width non-wrapping tabs (scroll fallback at large font scales), tight spacing, thinner `1 px` accessible focus outline. |
| `RC3-UI04` | Liked Songs excessive toolbar whitespace | `PlayBar` (`Play`/`Shuffle`/count/`Download all` wrapped right) + separate `SortControl` row + separate `SelectionBar` `Select` row stacked into 4 rows. | Added reusable `compact_controls` on `TrackList` & `compact` mode on `DownloadAllButton` (visible `"Download"`, full `aria-label: "Download all"`). Mobile renders 2 compact rows: Row 1 `Play`+`Shuffle`+count; Row 2 `Download`+`Sort`+`Select`. Handles 1-track list cleanly. |
| `RC3-UI05` | Downloads excessive toolbar whitespace | Same multi-row stacking of `Play`/`Shuffle`/count+size, `SortControl`, and `Select`. | Reused shared `ow-mobile-playbar` + `ow-mobile-list-toolbar` for 2 compact rows: Row 1 `Play`+`Shuffle`+count/size; Row 2 `Sort`+`Select`. |
| §8 | Library tabs clipping `History` | `overflow-x-auto` hid scrollbar (`display: none`) with generous `px-5` padding and no auto-scroll for selected tab. | Tighter mobile `px-3.5` padding, subtle trailing edge `mask-image` scroll affordance below `600 px`, and `scrollIntoView({block:'nearest',inline:'nearest'})` on active tab change (static allowlisted ID only). |
| §12 | Desktop `"this computer"` / `"No data is sent"` copy | `storage.rs` / `privacy.rs` used desktop wording and headline `"No data is sent"` despite third-party provider requests. | Added Android-scoped `.android` keys in `assets/locales/en.json`: `"this device"`, `"No developer telemetry"`, clarifying zero developer telemetry vs necessary music/artwork/lyrics requests. |
| RC2 (§10) | `Notify::notified()` lazy-poll hazard | In `42fb598`, `notify.notified()` was not `.enable()`d before checking cache, so a leader failing/dropping before waiter's first poll could hang `notified.await` forever. | Replaced `Arc<tokio::sync::Notify>` with `tokio::sync::watch::Sender<bool>` / `Receiver<bool>` subscribed under the mutex; `Drop` removes map entry and sends `true`. Added early-completion regression test. |

---

## 3. Exact Source Changes (`e490b9a`, 16 files, `+407 / -94`)

- `src/features/player/queue_list.rs` (`RC3-UI01`)
- `src/features/import/dialog.rs`, `src/features/import/link_step.rs` (`RC3-UI02`)
- `src/features/search/page.rs` (`RC3-UI03`)
- `src/features/tracks/list.rs`, `src/features/downloads/button.rs`, `src/features/library/song_tabs.rs`, `src/features/library/downloads_tab.rs` (`RC3-UI04`/`UI05`)
- `src/features/library/tabs.rs` (§8)
- `assets/locales/en.json`, `src/features/settings/storage.rs`, `src/features/settings/privacy.rs` (§12)
- `src/backend/palette_net.rs` (RC2 §10 `watch::channel` hardening)
- `tools/tailwind.css`, `assets/main.css` (compiled Tailwind v4.3.5, `188 ms`)
- `scripts/test-dom.cjs` (`16/16` contracts)

---

## 4. Rendered Layout Evidence (Headless Edge Chromium — Host Fixture, Not Physical Device)

Source: `target/r7-evidence/phase8-1-rc3-ui/rendered-layout-measurements.txt`

| Viewport / Theme / Scale | Menu Bg / Blur / Item H | Import URL W / Paste W / Stacked / Overflow | Search Edge ΔL / ΔR / Gap / Clip | Liked / DL Toolbar H (Row 2 H) | Library Tabs Scroll W / Client W |
|---|---|---|---|---|---|
| `320 dp` Gece `1.0x` | `rgb(31, 30, 34)` / `none` / `48 px` | `254 / 254` / `true` / `false` | `0 / 0 px` / `62 px` / `false` | `112 (48)` / `112 (48)` | `447 / 286` (scrollable) |
| `360 dp` Gece `1.0x` | `rgb(31, 30, 34)` / `none` / `48 px` | `294 / 294` / `true` / `false` | `0 / 0 px` / `62 px` / `false` | `112 (48)` / `112 (48)` | `447 / 326` (scrollable) |
| `393 dp` Gece `1.0x` | `rgb(31, 30, 34)` / `none` / `48 px` | `327 / 327` / `true` / `false` | `0 / 0 px` / `62 px` / `false` | `112 (48)` / `112 (48)` | `447 / 359` (scrollable) |
| `412 dp` Gece `1.0x` | `rgb(31, 30, 34)` / `none` / `48 px` | `346 / 346` / `true` / `false` | `0 / 0 px` / `62 px` / `false` | `112 (48)` / `112 (48)` | `447 / 378` (scrollable) |
| `412 dp` Kağıt `1.0x` | `rgb(253, 252, 250)` / `none` / `48 px` | `346 / 346` / `true` / `false` | `0 / 0 px` / `62 px` / `false` | `112 (48)` / `112 (48)` | `447 / 378` (scrollable) |
| `393 dp` Gece `1.3x` | `rgb(31, 30, 34)` / `none` / `62 px` | `426 / 426`* / `true` | `0 / 0 px` / `81 px` / `false` | `218 (135)` / `146 (62)` (wraps cleanly) | `447 / 359` (scrollable) |
| `393 dp` Gece `2.0x` | `rgb(31, 30, 34)` / `none` / `96 px` | `654 / 654`* / `true` | `0 / 0 px` / `124 px` / `false` | `444 (316)` / `388 (204)` (wraps cleanly) | `447 / 359` (scrollable) |
| `840 dp` Gece `1.0x` | `rgb(31, 30, 34)` / `none` / `48 px` | `486 / 486` / `true` / `false` | `0 / 0 px` / `62 px` / `false` | `112 (48)` / `112 (48)` | `447 / 447` (all fit) |

*\*Note: Fixture simulated `1.3x`/`2.0x` via CSS `zoom` on `body` without scaling the JS `window.innerWidth` comparison (`426 / 1.3 = 327.7 px`, `654 / 2.0 = 327 px`, exact `1:1` match to the `393 dp` dialog width).*
*Note: Headless Edge ran `--window-size=900,900` so `@media (min-width: 600px)` deactivated the trailing `mask-image` in the synthetic run; verified compiled into `assets/main.css` (`mask-image:linear-gradient(90deg,#000 0% calc(100% - 18px),#00000059 100%)`) for `< 600 px` phone viewports.*
*Static-only assessment (physical device required): software keyboard inset interaction (`V12`), landscape orientation, and real TalkBack/Android Back focus traversal (`V13`).*

---

## 5. Consolidated Host Verification

- `npm run css` (`tailwindcss v4.3.5`): **`EXIT=0`** (`188 ms`)
- `node --test scripts/test-dom.cjs`: **`EXIT=0`** (**`16/16 pass`**, `132.7 ms`)
- `cargo fmt --check`: **`EXIT=0`**
- `git diff --check`: **`EXIT=0`**
- `cargo clippy -p whytify --all-targets -- -D warnings`: **`EXIT=0`** (`0` `whytify` warnings; pre-existing `wry` 1 / `dioxus-desktop` 3 unchanged)
- `cargo test` (single clean full run): **`EXIT=0`** (**`562 passed; 0 failed; 7 ignored`**, `7.02 s`)
- `cargo check --target aarch64-linux-android`: **`EXIT=0`** (`298` pre-existing warnings, `0` new)
- `cargo check --target aarch64-linux-android --features lifecycle-diagnostics`: **`EXIT=0`** (`298` pre-existing warnings, `0` new)

---

## 6. RC3 Ordinary Release APK Identity & Offline Security Verification

- Build command: `scripts\build-android.ps1 -Release` (Temurin JDK 17, **no** `-LifecycleDiagnostics`, **`27m 38s`**, Gradle `1m 55s`)
- APK path: `dist/private-beta/Phase8.1-RC3/Whytify-Mobile-Phase8.1-RC3.apk`
- Size: **`20,668,438` bytes** (`+8,192` B vs RC2; `+12,288` B vs RC1)
- SHA-256: **`087367B5C2C16B5711E5F95CF3265479A22E985EF378AD7F92F1C42C62DCC965`**
- Signing: `Verifies`, `v1=false`, **`v2=true`**, **`v3=true`**, cert SHA-256 **`2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`**
- Release lint: `lintVitalAnalyzeRelease`, `lintVitalRelease` **`PASS`** (zero exclusions)
- Package / manifest: `com.suyashyadav21.whytify.poc`, `v0.3.0` (`1`), `minSdk=26`, `targetSdk=35`, `arm64-v8a`, `allowBackup=0x0`, `fullBackupContent`, `dataExtractionRules`, `networkSecurityConfig`, `debuggable` absent, `MainActivity launchMode=0x2`, `SafPickerActivity exported=0x0`, exact **8 permissions**
- Marker scan: **`0/15` forbidden diag/test markers**; all 8 retained markers present (`dioxus_desktop_set_edits_foreground`, `sndcdn.com`, `googleusercontent.com`, `image/webp`, `ow-import-link-stack`, `ow-mobile-list-toolbar`, `ow-mobile-search-tabs`, `No developer telemetry`)
- `16 KB`: all 4 ELF `LOAD` segments **`0x4000`**; `zipalign -c -P 16 -v 4` **`1330684 lib/arm64-v8a/libmain.so (OK - compressed)`**, `Verification successful`
- `classes.dex`: `2,704,216` B uncomp / `1,328,386` B comp · `libmain.so`: `29,203,784` B uncomp / `12,578,961` B comp
- Preserved byte-for-byte:
  - `Phase8.1-RC`: `20,656,150` B, `26823962D3CB62D4E8FD11FA043695683122909DF12887C09448409630D5D69B`
  - `Phase8.1-RC2`: `20,660,246` B, `D15D7E56340EEFCB786E2B40E0B022F5F5EF774E7F7C3CAEBB03716E798E23CA`
- Companion files written in `dist/private-beta/Phase8.1-RC3/`: `SHA256SUMS.txt`, `README-TESTERS.md`, `KNOWN-ISSUES.md`, `BUG-REPORT-TEMPLATE.md`.

---

## 7. Physical Verification Status & Pending Checklist (`V01`–`V15`)

`SM-A176B` (`RZCYA1KNJTE`) was disconnected (`adb devices -l` empty). Do **not** install automatically without owner authorization. When connected & unlocked (playback paused, `adb install -r`):
- `V01` Queue context menu opaque, no bleed-through
- `V02`–`V04` Spotify, Apple Music, YouTube/YTM playlist link dialogs (full-width input + stacked Paste)
- `V05` Search results for `in the end` (edge alignment, thin focus ring, compact spacing)
- `V06` Liked Songs 2-row compact toolbar
- `V07` Downloads 2-row compact toolbar
- `V08`–`V11` Now Playing monochrome/colorful artwork, same/different transitions, cold open/reopen (RC2+RC3)
- `V12` Software keyboard in playlist import dialog
- `V13` Queue menu dismiss & Android Back
- `V14` Library tab scrolling & alignment
- `V15` Basic nav, Privacy/Storage copy, `0` crashes/errors, `SETTINGS_DIFF=NONE`
