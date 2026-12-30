# Whytify Mobile — Phase 8.1 RC5 Owner Visual Corrective Batch

Date: 2026-12-31
Branch: `r7-release-hardening`
Baseline HEAD: `305ddad` (RC4 app source `9e7548a`)
RC5 application source commit: **`05230e0`** (`05230e021a939dc3702a6b269edeebc1eeb0835c`)
Ordinary Release APK: `dist/private-beta/Phase8.1-RC5/Whytify-Mobile-Phase8.1-RC5.apk` (gitignored)
Evidence directory: `target/r7-evidence/phase8-1-rc5/` (gitignored)

Zero pushes, zero tags, zero publication, zero distribution, zero production signing, zero package migration, zero destructive tests, zero desktop repository edits, zero live full-screen CSS blur, zero automatic device installation.

---

## 1. RC4 Owner Acceptance Baseline Recorded

- **RC4 manual acceptance:** **`20 PASS`, `5 FAIL`, `3 PENDING`**.
- **Passed (preserved untouched):** All 9 playback & stability checks (play/pause, seek, next/prev, natural track advance, background playback, notification controls & tap, lock-screen controls, unlock responsiveness), all 5 other functional checks (Artist/Album, SAF cancel/reopen, local playback, disposable playlist persistence, **Bluetooth audio and headset controls**), queue menu opacity, search alignment, all 3 import dialog layouts, Android Back inside import dialogs (`RC3-BACK-01` closed), same-cover and different-cover transitions.
- **Failed (addressed in RC5):**
  1. `RC5-UI01`: Liked Songs `Downloaded` status on its own row + right-grouped `Default order`/`Select` (3 toolbar rows).
  2. `RC5-UI02`: Downloads `Default order`/`Select` grouped right leaving empty left space.
  3. `RC5-UI03`: History date groups had standalone `Select` rows creating large blank gaps above track cards.
  4. `RC5-UI04`: `Cali Man` & `Mist` Now Playing backdrop rendered flat uniform grey instead of desktop's moody spatial artwork glow.
- **Pending:** Now Playing owner visual acceptance checks (`V06`–`V13`) on physical hardware.

---

## 2. Owner Screenshot & Mockup Inspection

All 8 uploaded attachments were inspected directly:
- **5 real `SM-A176B` RC4 screenshots:** Liked Songs (`204751`), History & 5-tab strip showing `On this dev...` (`204756`), Downloads (`204759`), `Cali Man` flat grey Now Playing (`204802`), History `Dec 29` / `Dec 28` gap comparison (`205028`).
- **3 owner layout mockups:** Liked Songs (`2 songs / Downloaded` column + split Row 2), Downloads (split Row 2), History (`Dec 29  3 songs` + right `Select` + tight gap).

---

## 3. Root Causes & Exact Source Changes (`05230e0`, 9 files, `+296 / -61`)

### `RC5-UI01` — Liked Songs Compact Two-Row Toolbar
- **Root cause:** `LikedTab` passed the non-interactive `Downloaded` chip into `TrackList::compact_controls`, creating a third wrapped row on `360 dp` and leaving empty space beside `Default order`/`Select`.
- **Fix:** Added `DownloadedStatus` (`src/features/downloads/button.rs`, exported via `src/features/downloads/mod.rs`) and `PlayBar::meta_below` (`src/features/library/song_tabs.rs`). When all liked songs are downloaded (`!busy && total > 0 && done == total`), the quiet unbordered `↓ Downloaded` status (`role="status"`, `aria-label`) stacks under `"2 songs"` inside Row 1, leaving Row 2 as balanced `Default order` (left) / `Select` (right). Actionable states (not downloaded, partial, downloading ring, failed) remain interactive via `DownloadAllButton`. Desktop unchanged.

### `RC5-UI02` — Downloads Split Toolbar
- **Root cause:** `.ow-mobile-list-toolbar` wrapped `SortControl` and `Select` inside one right-aligned `ml-auto` container even when `compact_controls` was `None`.
- **Fix:** Shared split layout (`ow-mobile-list-toolbar-split`, `justify-between`, `ml-auto` on `Select`) in `src/features/tracks/list.rs` and `tools/tailwind.css` (`48 dp` minimum interactive target). Applies cleanly to **both** Downloads and all-downloaded Liked Songs with zero duplicated CSS.

### `RC5-UI03` — History Date-Group Header & Library 5 Tabs
- **Root cause:** `HistoryTab` rendered `<h2>` + song count *outside* `TrackList`, causing `SelectionBar` to render a separate standalone `Select` row beneath the heading with excessive vertical space.
- **Fix:** Multi-song History groups (`count > 1`) on Android now pass `group_header` into `TrackList`'s existing `header_title` prop (`ow-tracklist-head`, `min-h-12`, `mb-2` = `8 dp` gap, `48 dp` `Select` target). Single-song groups keep the clean heading row with `mb-2`. `ow-history-group` (`content-visibility: auto`), `aria-labelledby`, `header: n == 0`, selection mode, and `Clear history` are all preserved. RC4's scroll-aware Library tab fades (`On this device` 5th tab verified in Edge matrix) remain untouched.

### `RC5-UI04` — Desktop Now Playing Ambient Artwork Root Cause & Restoration
- **Desktop source of truth (`C:\Projects\Whytify`, read-only audit):**
  - `src/features/player/fullscreen.rs:71-76` & `tools/tailwind.css:703`:
    - Full cover image (`object-cover`), **`transform: scale(1.35)`**, **`filter: blur(56px) saturate(1.1) brightness(0.55)`**, **`opacity: 0.80`**.
    - Scrim: `rgba(8, 7, 12, var(--ow-sa-d, .5))` (where `scrim_dark(0.65) + neutral_extra(0.14) = 0.36` for neutral monochrome covers like `Cali Man`).
    - Relative Gaussian blur sigma on a scaled desktop cover (`~1458 px`): `56 / 1458 ≈ 3.8%`.
    - No CSS mirror/flip transform is used on desktop — the effect is the zoomed, soft-blurred, luminance-graded cover silhouette itself.
- **Why RC4 failed owner visual acceptance (4 compounding causes):**
  1. **Over-blurred soup:** `BLUR_DIM = 48`, `BLUR_SIGMA = 5.0` → `10.4%` relative sigma (**2.7× more blurred than desktop**; kernel diameter ~`63%` of image width), averaging white bg + black silhouette into uniform mid-grey.
  2. **Crushed dynamic range:** No `brightness(0.55)`/`saturate(1.1)` baked in, compensated with **`bg-[rgba(8,7,12,.72)]`** (**72% solid black scrim** vs desktop's `8–36%`!) + `opacity-70` (squashing monochrome `ΔL` down to `26–47` levels).
  3. **Missing `scale(1.35)`:** Bright/dark edge lobes sat too tightly behind the card instead of wrapping dramatically around it.
  4. **Aspect distortion & scroll coupling:** `resize_exact` stretched non-square artwork, and `absolute inset-0` inside `overflow-y-auto` scrolled with content.
- **RC5 fix (`src/backend/palette_net.rs`, `src/features/player/mobile.rs`, `tools/tailwind.css`):**
  - Chosen smallest desktop-matching representation from side-by-side comparison (`64` vs `96` vs `128`): **`BLUR_DIM = 64`**, **`BLUR_SIGMA = 2.4`** (`3.75%` relative sigma, matching desktop's `3.8%`!), **`resize_to_fill`** (matches `object-cover`), W3C BT.709 **`saturate(1.10)`** + **`brightness(0.55)`** baked into pixels before JPEG encoding (`BLUR_JPEG_QUALITY = 76`, **`1.0–1.5 KiB`** per cover ≈ `~19 KiB` across 16 LRU slots).
  - Pinned `pointer-events-none fixed inset-0 overflow-hidden` wrapper, **`transform: scale(1.35)`**, **`opacity-80`**, desktop **`bg-[rgba(8,7,12,var(--ow-sa-d,.36))]`** scrim.
  - Zero live CSS blur, zero `will-change`, preserves `LOW_POWER` independence, watch-channel single-flight, `small_url` key normalization, fixed/custom accent independence, and stale-generation fencing.

---

## 4. Visual Comparison & Layout Evidence (Headless Edge — Synthetic Fixtures)

*Not physical Android WebView verification — owner must confirm final appearance on `SM-A176B`.*
- Ambient comparison (`Desktop` vs `RC4` vs `RC5 64/96/128` across 4 synthetic covers): `target/r7-evidence/phase8-1-rc5/rc5-ambient-comparison.png` & `ambient-comparison-stats.json`.
  - Synthetic Mono (White BG): `RC4` `L=7–54 (Δ47)` → **`RC5 64px` `L=5–77 (Δ72)`, `1.2 KiB`** (virtually indistinguishable from `96`/`128` & Desktop!).
  - Synthetic Mono (Dark): `RC4` `Δ26` → **`RC5 64px` `Δ59`, `1.0 KiB`**.
  - Synthetic Colorful: `RC4` `L=19–48` → **`RC5 64px` `L=50–85`, `1.1 KiB`**.
  - Synthetic Asymmetric: `RC4` `Δ34` → **`RC5 64px` `Δ75`, `1.2 KiB`**.
- Bundled **`Inter Variable` + `Plus Jakarta Sans Variable`** layout composite: `target/r7-evidence/phase8-1-rc5/rc5-layout-composite.png` & `rendered-layout-measurements.json`.
  - **Liked Songs (`360 dp` all downloaded, Gece & Kağıt, `320 dp`, `393`–`840 dp`, `1.3x`, `de`):** **`2` total toolbar rows**, `sortLeftOffset=0`, `selRightOffset=0`, `sortH=48`, `selH=48`, `firstCardTop=125`, `overflowX=false`. (`2.0x` wraps cleanly.)
  - **Downloads (`360 dp`):** **`2` total toolbar rows**, `sortLeftOffset=0`, `selRightOffset=0`, `sortH=48`, `selH=48`, `firstCardTop=125`.
  - **History (`360 dp`):** `headH=48`, **`sameRow=true`**, `gapToCardPx=6`, `selH=48`, `overflowX=false`.
  - **Library 5 tabs (`Playlists | Liked | Downloads | History | On this device`):** `360 dp` LTR `init r=true` / `end l=true, r=null` (`On this device` unmasked); RTL mirrored; `600`/`840 dp` `maxScroll=0`.

---

## 5. Consolidated Host Verification

- `npm run css` (`tailwindcss v4.3.5`): **`EXIT=0`** (`507 ms`)
- `node --test scripts/test-dom.cjs`: **`EXIT=0`** (**`18/18 pass`**, `437.9 ms`)
- `python scripts/verify-native-host.py`: **`EXIT=0`** (**`314/314 verified`**)
- `cargo fmt --check` & `git diff --check`: **`EXIT=0`**
- `cargo clippy -p whytify --all-targets -- -D warnings`: **`EXIT=0`** (`0` `whytify` warnings)
- `cargo test` (single clean full run on final source): **`EXIT=0`** (**`566 passed; 0 failed; 7 ignored`**, `27.85 s` — includes `rc5_preblur_preserves_monochrome_spatial_contrast_and_desktop_grading`)
- `cargo check --target aarch64-linux-android` (NDK `28.2.13676358`): **`EXIT=0`** (`298` pre-existing warnings, `0` new)
- `cargo check --target aarch64-linux-android --features lifecycle-diagnostics`: **`EXIT=0`** (`298` pre-existing warnings, `0` new)

---

## 6. Ordinary RC5 Release APK Identity & Offline Verification

- Build command: `scripts\build-android.ps1 -Release` (Temurin JDK 17, **no** `-LifecycleDiagnostics`, **`31m 37s`**, Gradle `2m 29s`)
- APK: `dist/private-beta/Phase8.1-RC5/Whytify-Mobile-Phase8.1-RC5.apk`
- Size: **`20,598,607` bytes** (`classes.dex` `2,704,216` B uncomp / `1,328,386` B comp; `libmain.so` `29,233,288` B uncomp / `12,592,572` B comp)
- SHA-256: **`601DA66AD987D9D2E0260726F200B0AE6D2FA1365EBAE263228CFE05F68488E9`**
- Signing: `Verifies`, `v1=false`, **`v2=true`**, **`v3=true`**, cert SHA-256 **`2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`**
- Release lint: `lintVitalAnalyzeRelease`, `lintVitalRelease` **`PASS`** (zero exclusions)
- Package / manifest: `com.suyashyadav21.whytify.poc`, `v0.3.0` (`1`), `minSdk=26`, `targetSdk=35`, `arm64-v8a`, `allowBackup=false`, `fullBackupContent`, `dataExtractionRules`, `networkSecurityConfig`, `debuggable` absent, `MainActivity launchMode=2` (`singleTask`), `SafPickerActivity exported=false`, exact **8 permissions**
- Marker scan: **`0/15` forbidden diagnostic/test markers**; **`13/13` retained markers present**
- `16 KB`: **4/4 ELF `LOAD` segments `0x4000`**; `zipalign -c -P 16 -v 4` **`1330684 lib/arm64-v8a/libmain.so (OK - compressed)`**, `Verification successful`
- Companion files written in `dist/private-beta/Phase8.1-RC5/`: `SHA256SUMS.txt`, `README-TESTERS.md`, `KNOWN-ISSUES.md`, `BUG-REPORT-TEMPLATE.md` (marked awaiting physical & owner visual acceptance).

### Historical APKs Preserved Byte-for-Byte
- `Phase8.1-RC`: `20,656,150` B — `26823962D3CB62D4E8FD11FA043695683122909DF12887C09448409630D5D69B` (`OK=True`)
- `Phase8.1-RC2`: `20,660,246` B — `D15D7E56340EEFCB786E2B40E0B022F5F5EF774E7F7C3CAEBB03716E798E23CA` (`OK=True`)
- `Phase8.1-RC3`: `20,668,438` B — `087367B5C2C16B5711E5F95CF3265479A22E985EF378AD7F92F1C42C62DCC965` (`OK=True`)
- `Phase8.1-RC4`: `20,590,415` B — `CBD4DD623B35C3989A0A4FE3A54B68C78FE1DA208A72863850AAD4229A49F17A` (`OK=True`)

---

## 7. Next Gate — Physical Verification Prerequisites (`V01`–`V15`, Approval Required)

**Do NOT install automatically.** Once the owner authorizes `adb install -r "dist/private-beta/Phase8.1-RC5/Whytify-Mobile-Phase8.1-RC5.apk"` on `SM-A176B`:
- `V01` Liked Songs fully downloaded: exactly 2 balanced rows at `360 dp`
- `V02` Downloads: `Default order` left, `Select` right
- `V03` History: date, count, and `Select` on one row
- `V04` History: compact spacing across multiple date groups
- `V05` All 5 Library tabs (including `On this device`) fully visible when selected
- `V06` `Cali Man` spatial artwork-derived background
- `V07` `Mist` spatial artwork-derived background
- `V08` Colorful artwork background
- `V09`–`V11` Same-cover, different-cover, and rapid `A → B → A` transitions
- `V12`–`V13` Cold open, reopen, and restart restored artwork
- `V14` Android Back regression spot-check (`Bring a playlist`)
- `V15` Playback and navigation regression smoke
