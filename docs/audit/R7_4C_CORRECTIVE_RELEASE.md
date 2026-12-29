# Whytify Mobile — R7.4C Comprehensive Corrective Release

Date: 2026-12-29
Branch: `r7-release-hardening`
Base HEAD: `e17678f` (`R7.4B` docs)
Source commits: **`4099b2f`** (C01–C06 + splash/icon resources) + **`40f4170`** (missing `WebView` import in `WhytifyAudioBridge.kt`)
Final APK source revision (BOTH APKs): **`40f41705d7648cab1c0c68f4e4d2913a94404435`**
Reference device: Samsung `SM-A176B`, serial `RZCYA1KNJTE`, Android `17` / API `37`, `90.0 Hz`, `1080×2340`, density `450` (override `480`)

## 1. Root Causes & Implemented Corrections (`C01`–`C06`)

- **`C01` — Now Playing spacing & CSS cascade (`tools/tailwind.css`, `scripts/test-dom.cjs`):**
  - **Root cause:** `.ow-mobile-shell button:not(...)` at `tools/tailwind.css:1088` (specificity `(0,7,1)`) lacked `:not(.ow-np-artist-btn)`, overriding `.ow-mobile-now-playing .ow-np-artist-btn` (`(0,2,0)`) and inflating the inline artist button to `147 px` (`49 dp`).
  - **Fix:** Added `:not(.ow-np-artist-btn)` to both selectors. Added a CSS cascade regression check in `scripts/test-dom.cjs` scanning all unscoped `.ow-mobile-shell button` / `.ow-mobile-now-playing button` `min-height: 48px` rules.
- **`C02` — Import dialog Android Back (`src/features/import/state.rs`, `dialog.rs`, `mod.rs`, `src/features/player/state.rs`):**
  - **Root cause:** `close_top_overlay()` never checked `OPEN_IMPORT`.
  - **Fix:** Integrated `crate::features::import::handle_android_back()` at the top of `close_top_overlay()` (single authoritative Back dispatcher). Added pure `back_action(step, confirming)` mapping every step (`Source`/`Result`/`Adding` → `Close`, `Link`/`Reading`/`Preview`/`Failed` → `StepBack`, `Matching` → `ConfirmClose`, `confirming=true` → `CancelConfirm`) and `IMPORT_BACK_REQ` nonce guard so reopen/unmount never fires stale backs.
- **`C03` — Startup theme flash & generic Android icon (`src/app.rs`, `WhytifyAudioBridge.kt`, `MainActivity.kt`, `android/res/`, `scripts/build-android.ps1`):**
  - **Root cause:** Startup video (`WhatsApp-Video-2026-12-29-at-19.24.08.mp4`) showed Dioxus's default green Android robot launcher/splash icon → white splash (`Theme.AppCompat.Light.NoActionBar`) → blank white WebView → light Kağıt Home (`#e9e6df`) with indigo default → snap to Gece dark (`#0f0f0e`).
  - **Fix:**
    - `src/app.rs::initial_theme_head_snippet()` stamps saved `theme`, sanitized `accent`, `low_power`, inline `html{background:...;color-scheme:...}` (`@media (prefers-color-scheme: light)` for `System`), and 2-rAF `data-theme-init` transition suppression directly in `<head>` (preserving 700 ms runtime transitions).
    - `WhytifyAudioBridge.kt` adds minimal validated `whytify_appearance_prefs` (`theme`, `accent`, optional `#rrggbb` `cover_bg`). `MainActivity.onCreate()` calls `applyInitialAppearance(this)` **before `super.onCreate(state)`**, and `onWebViewReady()` calls `applyInitialWebViewBackground(this, webView)`.
    - Replaced default green Android robot `.webp` icons with PNG `mipmap-{mdpi..xxxhdpi}/ic_launcher.png` generated from `assets/branding/whytify-icon-512.png`, adaptive icon foreground/background vectors from `whytify-icon.svg`, `drawable/whytify_splash_icon.xml`, and `values/`, `values-night/`, `values-v31/`, `values-night-v31/` `AppTheme` (`Theme.AppCompat.DayNight.NoActionBar`, `#e9e6df` / `#0f0f0e`, API 26 safe). Note: OS splash before app code runs follows system night mode; `MainActivity.onCreate()` immediately applies the user's saved theme before the first app frame.
- **`C04` & `C05` — Compact Artist & Album/Single above-the-fold layouts (`src/features/tracks/list.rs`, `hero.rs`, `artist/page.rs`, `album/page.rs`, `tools/tailwind.css`, `en.json`, `tr.json`):**
  - Added optional `header_title: Option<Element>` on `TrackList` so `Popular songs` / `Tracks` and `Select` share **one horizontal row** (preserving bulk selection mode, counts, actions, and U03 signature guard). Added optional `aria_label` on `HeroButton`.
  - Artist (`ow-artist-page`): circular artwork `clamp(112px, min(33vw, 17vh), 144px)`, tighter hero gaps, Play/Shuffle/Radio on one row, `Top songs → Albums → About` DOM order preserved, tablet `>=840px` restores `176×176` 2-col.
  - Album/Single (`ow-album-page`): square artwork `clamp(124px, min(36vw, 19vh), 156px)`, Play/Shuffle/`Save` (`detail.save_short` / `detail.saved_short` in `en`/`tr`, full `aria-label` preserved, desktop full label untouched) on **one horizontal row**, `Tracks` (`tracks.heading`) + `Select` on **one horizontal row**.
- **`C06` — Library History blank screen (`src/features/library/song_tabs.rs`, `src/android.rs`, `WhytifyAudioBridge.kt`):**
  - **Root cause:** `HistoryTab` returned `rsx! {}` (completely blank!) whenever `lib.history` was non-empty and `document::eval("dioxus.send(-new Date().getTimezoneOffset())")` had not resolved.
  - **Fix:** Added synchronous DST-aware JNI helper `WhytifyAudioBridge.localTzOffsetMinutes()` / `crate::android::local_tz_offset_minutes()` on Android so History renders immediately with zero blank frame. On desktop, defaults synchronously to `0` and refines asynchronously without ever returning `rsx! {}`. Zero history data cleared, modified, or migrated.

## 2. Consolidated Host Verification (`4099b2f`)

- `cd tools; npm run css` — **PASS** (`tailwindcss v4.3.5`, `683 ms`).
- `node --test scripts/test-dom.cjs` — **PASS (`10/10`, `296.41 ms`)**, incl. C01 CSS cascade rule scanner and C04/C05 checks.
- `python scripts/verify-native-host.py` — **PASS (`314` source/licence files verified)**.
- `cargo fmt --check` & `git diff --check` — **PASS**.
- Full `cargo test` — **PASS (`546 passed; 0 failed; 7 ignored` across `553` tests, `42.51 s`)**, incl. `initial_theme_head_snippet_matches_dark_light_system_and_sanitizes_accent`, `android_back_action_covers_all_import_steps_and_confirming`, and `history_records_dedupes_orders_and_persists_without_artwork`.
- `cargo clippy -p whytify --all-targets -- -D warnings` — **PASS** (`0` warnings in `whytify`; pre-existing `wry` 1 / `dioxus-desktop` 3 unchanged).
- ARM64 ordinary & `--features lifecycle-diagnostics` `cargo check` — **PASS**.

## 3. Dual R7.4C APK Artifacts (Same Source `40f4170`)

Both signed with existing `~/.android/debug.keystore` (v2/v3 verified, cert `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`), package `com.suyashyadav21.whytify.poc`, `0.3.0` (`versionCode=1`), `minSdk=26`, `targetSdk=35`, `arm64-v8a`, `singleTask`, non-debuggable, 8/8 permissions (no legacy storage perms), packaged `whytify-dom.js` exact match, default robot `ic_launcher.webp` removed, Whytify PNG `mipmap/ic_launcher`, adaptive icon vectors, `whytify_splash_icon`, and `v31`/`night-v31` `windowSplashScreenBackground` (`#e9e6df`/`#0f0f0e`) verified via `aapt2 dump resources`.

- **APK #1 — Diagnostic Release (`-Release -LifecycleDiagnostics`):**
  - Path: `target/r7-evidence/r7-4c-consolidated-apk/app-release-dev-signed.apk`
  - Size: **`20,299,743` B** (`+12,339` vs R7.4B `20,287,404` B); `libmain.so` `28,368,704` B; `classes.dex` `2,703,748` B
  - SHA-256: **`C8046C8FCDF5F43BE495691935037B3DA9A29A75ADCCA57B6FE17FAE893A4930`**
  - Build: Rust compiled in `1,251 s` (`40f4170` Gradle pass `6m 39s` incl. signing; `lintVitalRelease` PASS).
  - Offline verification: `target/r7-evidence/r7-4c-consolidated-apk/offline-verification-report.txt` — **`OVERALL: PASS`** (all 9 diagnostic markers + all C01–C06 & production markers present).
- **APK #2 — Private Beta Ordinary Release (`-Release`, NO diagnostics):**
  - Path: `dist/private-beta/R7.4C/Whytify-Mobile-R7.4C-Beta.apk` (gitignored)
  - Size: **`20,266,975` B** (`-32,768` vs APK #1); `libmain.so` `28,307,992` B; `classes.dex` `2,700,572` B
  - SHA-256: **`5A1B3BBD1938EFC4A5419F163EEFE83BAE73A17AB950693779FDCDFCA6894F71`**
  - Build: `1,424.4 s` (`23m 51s` total incl. signing).
  - Offline verification: `target/r7-evidence/r7-4c-beta-apk/offline-verification-report.txt` — **`OVERALL: PASS`** (all 9 diagnostic-only markers **ABSENT**; all C01–C06 & production safeguards **PRESENT**).
  - Companion tester files in `dist/private-beta/R7.4C/`: `README-TESTERS.txt` (`2,838` B), `KNOWN-ISSUES.txt` (`1,979` B), `BUG-REPORT-TEMPLATE.txt` (`1,123` B), `SHA256SUMS.txt` (`354` B). **Not installed or physically runtime-tested.**
- Historical `R7.4B` APKs verified untouched (`20,287,404` B / `A1017776B518D475D252C9DEFD5BB3FD64889F594776F2977771B7DC4890F105` and `20,250,540` B / `FE523A2FAE7D0D6772C18AAA3D14A8C032C597AFD66579AF2B7354EF9F561C41`).

## 4. Physical Verification (`SM-A176B`, Diagnostic APK #1 Only)

- **Install:** **PASS** — `adb install -r` in place (`firstInstallTime=2026-12-15 21:15:23` unchanged, `lastUpdateTime=2026-12-29 21:04:10`, all `9` permissions intact, `MediaSession` `NONE(0)` no autoplay, true cold start **`TotalTime=410 ms`**, `PID=12663`, `WV_PID=12736`). Battery `100%` (USB), `25.1°C`, `Thermal Status: 0`.
- **Gate D (`C06` Library → History):** **PASS** — rendered **`145 songs`**, `day_hdrs=2` (`Today`/`Yesterday`), `clear_btn=1`, `empty_msg=0`, **`3` complete visible rows** above `MiniPlayer` (`row_cy=1298, 1504, 1714`). User's real history was completely intact.
- **Gate E (`C02` Import Back 5×):** **PASS (`5/5 + X`)** — every cycle dismissed dialog, stayed on `More`, `same_pid=True`; `X` close verified (`x_close_after=0`).
- **Gate B (`C01` Now Playing spacing):** **PASS** — `NP_ARTIST_BTN` dropped **`147 px` (`49 dp`) → `93 px` (`31 dp`)** (`[129,1437][369,1530]`); `art→title=48 px` (`16 dp`), `title→artist=9 px` (`3 dp`), `artist→seek=45 px` (`15 dp`).
- **Gate C1 (`C05` Album compact hero):** **PASS** — `hdr_why=[186,147][390,219]`, `0` header Back, `1` in-page Back `[12,288][288,432]`, **`Play`/`Shuffle`/`Save` all on one row** (`y=[1077..1224]`), **`Tracks`+`Select` on one row** (`y=[1290..1437]`), **`2` complete visible track rows** above `MiniPlayer` (`row_cy=1586, 1792`, `mini_top=1893`).
- **Gate C2 (`C04` Artist compact hero):** **PENDING user-assisted check** (automated byline tap did not locate the clickable link node on the loaded album screen).
- **Gate A (cold-start Gece/Kağıt visual flash & splash logo):** **PENDING user-assisted visual check** (cannot capture launcher/Home without risking personal data; resource table and native window/HTML bootstrap verified).
- **Stability & logs:** `counters eq=358 ew=358 ea=358 ed=0 ec=0 stale=0 doc_r=1 doc_b=1 ws_c=1 ws_cl=0 ws_e=0`, `failures:` empty, `lock max_wait_us=1355 max_hold_us=66461`, `FINAL_LOGCAT_LINES=3093`, **`FINAL_ERR_LINES=0`**.
- **Device integrity:** **`SETTINGS_DIFF=NONE`**, `/sdcard/r74c_*.xml` clean, display left asleep, diagnostic APK #1 installed.

## 5. Controlled `C07` Performance Comparison (`R7.4C` vs Controlled `R7.4B`)

Both runs verified `np_open=0 dlg_open=0 home_hdr=1 mini_visible=True` before `W1`, single-block `GPU HISTOGRAM` + header-named `PROFILEDATA`, `90.0 Hz`, `Thermal Status: 0`.

- **`W1` (`cached_4tab_120_mini`):**
  - `R7.4C`: `462` frames / `456` janky (`98.70%`), **`p50=30 / p95=113 ms`**, **`gpu_p50=12 / gt25=45`**, `pd_tot=32.76 / 113.30 ms`, `pd_draw=1.16 / 3.51 ms`, `elapsed=52,279 ms`, `eq_delta=209`.
  - `R7.4B` (controlled): `525` frames / `488` janky (`92.95%`), `p50=34 / p95=113 ms`, `gpu_p50=15 / gt25=71`, `pd_tot=33.83 / 99.48 ms`, `pd_draw=1.21 / 4.66 ms`, `elapsed=53,729 ms`, `eq_delta=216`.
  - Delta: **`p50 -4 ms`, `gpu_p50 -3 ms`, `gt25 -26 (-36.6%)`**, `pd_draw_p95 -1.15 ms`, `eq_delta -7`.
- **`W3` (`home_revisit_20_mini`):**
  - `R7.4C`: `79` / `73` janky (`92.41%`), `p50=24 / p95=113 ms`, `gpu_p50=6 / gt25=11`, `elapsed=8,699 ms`, `eq_delta=39`.
  - `R7.4B` (controlled): `97` / `83` janky (`85.57%`), `p50=23 / p95=113 ms`, `gpu_p50=5 / gt25=10`, `elapsed=8,986 ms`, `eq_delta=46`.
- **Memory (MiB):**
  - `main_after`: `295.9` (vs `270.7`); **`main_settled_10s`: `237.9`** (`<260` PASS, vs `217.6`).
  - `wv_after`: `170.6` (vs `137.5`); `wv_settled_10s`: `176.3` (vs `145.5`; note `R7.4C` had just rendered 145 real History entries + Album art before Gate F).
- Quantitative `PERF-01` jank (`<10%`) and WV PSS (`<100 MiB`) targets remain open.

## 6. Post-Release User-Assisted Acceptance (`31/31 PASS`, Recorded 2026-12-30)

- **A — Startup appearance (`5/5 PASS`):** A01–A05 (A04 noted separate Cover-mode transient defect `D01`).
- **B — Now Playing (`5/5 PASS`):** B01–B05.
- **C — Artist page (`5/5 PASS`):** C01–C05.
- **D — Album & Single pages (`5/5 PASS`):** D01–D05.
- **E — Library & navigation (`6/6 PASS`):** E01–E06.
- **F — Playback regression (`5/5 PASS`):** F01–F05.
- **Additional defects discovered (fixed in `R7.4D`):** (1) `D01` intermediate preset/custom accent flash during Cover-mode startup (plus API 24+ robot launcher icon shadow); (2) `D02` nonfunctional `New playlist` dashed tile beside `Liked` (`+ Add` menu itself works). See [R7_4D_TARGETED_CORRECTIVE_RELEASE.md](R7_4D_TARGETED_CORRECTIVE_RELEASE.md).
