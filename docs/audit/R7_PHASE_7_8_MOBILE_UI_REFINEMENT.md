# Whytify Mobile — Phase 7.8 Mobile UI Refinement

Date: 2026-12-29
Branch: `r7-release-hardening`
Base HEAD: `c08fe61` (`R7.4A` APK source `5b6eb99`, docs `fa67caf` + `c08fe61`)

**Scope:** Narrowly scoped mobile UI refinement (`P78-01`–`P78-08`) based on user-supplied `R7.4A` screenshots and conceptual layout references. **Host-verified only — no APK built, no ADB run, no device accessed, no desktop repo edits, no Phase 8 started.**

## 1. Recorded `R7.4A` Manual Functional Acceptance (`13/13 PASS`)

- **Now Playing (4/4 PASS):** Artwork swipe left/right changes tracks; artwork tap opens album/single; artist tap opens artist page; playback continues while browsing.
- **Home & Interface (4/4 PASS):** Personalized 6-card Home grid; Liked Songs & personalized shortcuts; Spotify/YouTube/Apple Music/Local icon alignment; Permanent `H` appearance & Settings padding.
- **Existing Functionality (5/5 PASS):** Search typing & immediate `X` clear; mini-player gestures & playback controls; Android Back & header Back; locked playback & natural track advancement; responsive controls after unlocking.

*Visual layout defects reported separately (addressed in this phase; physical visual acceptance pending next APK).*

## 2. Root Causes & Implemented Fixes

### `P78-01` — Now Playing Vertical Spacing (`src/features/player/mobile.rs`, `tools/tailwind.css`)
- **Root cause:** `.ow-mobile-now-playing button:not(.ow-switch):not(.ow-row-icon-btn)` applied `min-width: 48px; min-height: 48px;` to the inline clickable artist button inside `NowPlayingSubtitle` (inflating it to `147 px` / `~49 dp` in the live `R7.4A` accessibility dump), combined with `gap-6`, `mb-5`, and `mt-4`.
- **Fix:** Added `.ow-np-artist-btn` to the inline artist `<button>`, excluded it from the `48dp` button minimum (`display: inline; min-width: 0; min-height: 0; padding: 2px 0; line-height: 1.3;`), and tightened vertical grouping (`gap-4`, `mb-4`, `mt-3`, `mt-2`). All swipe/tap gestures, multi-artist links, `SeekRow`, `Transport`, secondary controls, ambient backdrop, and Cover accent remain unchanged.

### `P78-02` & `P78-03` — Dedicated Mobile Album/Single & Artist Layouts (`src/features/tracks/hero.rs`, `src/features/artist/page.rs`, `tools/tailwind.css`)
- **Root cause:** Desktop horizontal `DetailHero` (`flex items-end gap-7`) and desktop `.ow-hero-title` squeezed next to square/round artwork on narrow phones, causing premature title truncation, forced wrapping, vertically stacked action buttons, and biography appearing above Top songs on Artist pages.
- **Fix:** Added semantic hooks on `DetailHero` (`.ow-detail-hero-art`, `.ow-detail-hero-body`, `.ow-detail-hero-byline`, `.ow-detail-hero-meta`, `.ow-detail-hero-actions`, `.ow-hero-btn`). Under `.ow-mobile-shell`:
  - Single-column centered layout (`gap: 14px`, `padding: 4px 0 18px`, `margin-bottom: 16px`).
  - Responsive square/round artwork (`clamp(160px, 60vw, 224px)`, `aspect-ratio: 1 / 1`).
  - Mobile title typography (`clamp(24px, 6.6vw, 30px)`, `line-height: 1.18`, up to 3 lines, centered).
  - Compact horizontal action row (`Play` primary + `Shuffle` + `Save` / `Radio`, `min-height: 44px`, wrapping cleanly on narrow widths or `200%` text scale).
  - Tablet `>=840px` inside `.ow-mobile-shell` restores clean 2-column hero layout.
  - Artist pages wrap `Bio`, `Top songs`, and `Albums` in `.ow-artist-sections`; mobile CSS orders **`Top songs` (`1`) → `Albums` (`2`) → `About` (`3`)** while keeping desktop DOM/visual order completely unchanged.

### `P78-04` — Duplicate Back Buttons & Stable Global Header (`src/routes.rs`, `src/features/mobile.rs`)
- **Root cause:** `MobileShell` showed a Back arrow inside the global header whenever `route.is_detail()`, while `Album` and `Artist` already rendered an in-page `BackButton`.
- **Fix:** Added `Route::shows_mobile_header_back(&self) -> bool` returning `false` for `Route::Album { .. }` and `Route::Artist { .. }`, keeping `route.is_detail()` unchanged. Mobile Album/Artist pages now keep the standard left-aligned `Whytify` header + right-aligned `Settings` icon (identical to Home) and **exactly one** in-page `← Back` control wired through `navigate_mobile_back` (`U02` intact).
- **Other detail routes audited (closed in `R7.4B` commit `b5ff045`):** `Playlist` (`playlist_page.rs`) and `SmartPlaylist` (`smart.rs`) were subsequently added to `Route::shows_mobile_header_back()` along with `.ow-playlist-title-btn` / `.ow-smart-title-wrap` mobile hero centering and actual Artist DOM ordering on Android (`artist_section_order`). See [R7_4B_UI_REFINEMENT_APK.md](R7_4B_UI_REFINEMENT_APK.md).

### `P78-05` — Preserved Home Quick-Access Grid & Label (`assets/locales/en.json`, `tr.json`, `src/features/home/page.rs`)
- Added scoped localization key `"home.quick.liked": "Liked Songs"` (`en.json`) / `"Beğenilen Şarkılar"` (`tr.json`).
- Updated `HomeQuickGrid` to use `t("home.quick.liked")`. Global `"library.tab.liked"` remains `"Liked"`. Zero other Home layout or ranking changes.

## 3. Host Verification Results
- `cd tools; npm run css` — **PASS** (`tailwindcss v4.3.5`, `498 ms`).
- `node --test scripts/test-dom.cjs` — **PASS (`10/10`, `232.71 ms`)**, including new Phase 7.8 contract test.
- `python scripts/verify-native-host.py` — **PASS (`314` source/licence files verified)**.
- `cargo fmt --check` / `git diff --check` — **PASS**.
- Full `cargo test` — **PASS (`541 passed; 0 failed; 7 ignored` across `548` tests, `27.20 s`)**, including `album_and_artist_suppress_duplicate_mobile_header_back`.
- `cargo clippy -p whytify --all-targets -- -D warnings` — **PASS** (`56.06 s`; zero errors in `whytify`, pre-existing `wry` 1 / `dioxus-desktop` 3 warnings unchanged).
- `cargo check -p whytify --target aarch64-linux-android` — **PASS** (`46.87 s`).
- `cargo check -p whytify --target aarch64-linux-android --features lifecycle-diagnostics` — **PASS** (`29.91 s`).
- *Limitation:* Host-rendered visual screenshots across `320/360/390/430 dp` and `200%` text scale cannot be captured without a headless browser/device session; physical visual acceptance on `SM-A176B` is required after the next APK build is approved.

## 4. Safeguards & Remaining Blockers
- Permanent Hybrid Glass `H` preserved (zero live chrome `backdrop-filter`, zero `will-change`, no keyed `Outlet`, no experiment controls restored, desktop untouched, `Service.dump()` & diagnostics intact).
- Unchanged open blockers: `PERF-01` quantitative 90 Hz jank & `Home` `p95`/`gt25` tail spike, WebView renderer PSS (`107.7 MiB` vs `<100 MiB`), touch-to-visible/cached presentation latency, `D04` isolated destructive wipe, remaining `D06` non-dialog call sites, `D07` physical SAF, `F07`/`TH01`/`L04`, intermittent freezes, Bluetooth silence root cause, `L02`/`L03` Phase 8, ordinary Release APK, API 26–36, minor `Local` import `"this computer"` copy, `Playlist`/`SmartPlaylist` duplicate Back follow-up, 3 walkthrough recordings, and production signing/migration.
