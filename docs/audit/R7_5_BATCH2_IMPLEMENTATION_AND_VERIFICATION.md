# Whytify Mobile — R7.5 Batch 2 Performance, Memory & UI Hardening

Date: 2026-12-30
Branch: `r7-release-hardening`
Base HEAD: `98a0b1a` (Batch 1 physically verified; APK source `c512792`)
Batch 2 APK source commit: **`eb0ed24`**
Diagnostic APK: `target/r7-evidence/r7-5-batch2-apk/app-release-dev-signed.apk` (`20,619,174` B, SHA-256 `60E19510C62F5039793DB4E8D1ED721670FF2DC047E45C52A1D3546272B27D70`)
Reference device: Samsung `SM-A176B`, serial `RZCYA1KNJTE`, Android `17` / API `37`, `90.0 Hz`, WebView `159.0.8154.107`
Evidence: `target/r7-evidence/r7-5-batch2/` (plus Batch 1 investigation baseline under `target/r7-evidence/r7-5-batch2/baseline-b1/`)

---

## 1. Recorded User Acceptance (`R7.5 Batch 1` `12/12 PASS`; Cumulative `56/56 PASS`)

Recorded strictly as user-assisted checks across development cycles (**not** 56 independent tests of the latest APK):
- `R7.4C`: `31/31 PASS`.
- `R7.4D`: `13/13 PASS`.
- `R7.5 Batch 1`: **`12/12 PASS`** (`A01`–`A03` `3/3`, `B01`–`B02` `2/2`, `C01`–`C02` `2/2`, `D01`–`D03` `3/3`, `E01`–`E02` `2/2`; zero observations).
- Batch 1 visual and functional acceptance is **CLOSED**; quantitative performance targets remain **OPEN**. Three general UI/UX walkthrough recordings remain explicitly skipped by user decision.

---

## 2. Investigation Findings (Pre-Edit Batch 1 Baseline + Source Audit)

1. **`OPT-4` (Residual mobile glass blur):**
   - Mobile chrome (`.ow-mobile-header`, `.ow-mobile-nav-bottom`, `.ow-mobile-mini`) was **already** blur-free (`backdrop-filter: none` at `(0,2,0)`).
   - Live blur remained on **two** paths: (a) `.ow-mobile-shell .ow-glass` (`blur(8px)`) for `Dialog`, `Menu`, and `Tooltip` — **plus sibling `ToastHost` (`src/app.rs:330`)**, which sat outside `.ow-mobile-shell` and therefore inherited desktop **`blur(24px) saturate(1.5)`**!; and (b) `img.blur-3xl` (`filter: blur(10px)`) inside `NowPlaying` (`src/features/player/mobile.rs:148`).
   - Removing blur from closed overlays does **not** speed up ordinary closed-overlay tab switching (`W1`/`W3`/`RAPID_30`), only overlay/dialog/menu/toast frames.
2. **`OPT-5` (Redundant 36-byte secondary edit batch):**
   - **Confirmed root cause (`src/features/mobile.rs:184-188`):** `handle_mobile_route_effect` unconditionally called `CURRENT_MOBILE_ROUTE.write()` and `MOBILE_ROUTE_HISTORY.write()` even when `NavItem`'s `onclick` had already pushed `(source, destination)`. Because `MobileShell` subscribed directly to `MOBILE_ROUTE_HISTORY.read().len() > 1`, every tab tap emitted a redundant `MobileShell` re-render ~20 ms after the primary 4–7 KB swap.
3. **`PERF-02` (Batch 1 repeated renderer memory — 3× 24-tab + 120 s cycles, `main=14547`, `wv=14612`):**
   - `C1`: `116.32 → 112.16 → 112.12 → 111.14 →` **`107.75 MiB`** (`main=192.81`, `wv_unk=62.86`, `wv_nat=1.51`, `views=8`, `wvs=1`).
   - `C2`: `117.13 → 114.19 → 113.09 → 109.09 →` **`109.09 MiB`** (`main=192.38`, `wv_unk=60.90`, `wv_nat=0.76`, `views=8`, `wvs=1`).
   - `C3`: `117.85 → 114.69 → 113.80 → 108.66 →` **`108.64 MiB`** (`main=191.62`, `wv_unk=61.79`, `wv_nat=0.76`, `views=8`, `wvs=1`).
   - **No leak:** flat within ±0.7 MiB across 72 tabs and 6 minutes. `OPT-1` 16-entry LRU holds only `~24 KiB` (`0.02 MiB`). The `+11 MiB` vs `R7.4D` (`97.29 MiB`) sits inside Chromium-managed `wv_unk` (`61.8–62.9` vs `50.81 MiB`). No artificial GC/cache-clear hack was added.
4. **`PERF-03` (Batch 1 `RAPID_30` regression — 3 repeated runs on Batch 1):**
   - Run 1: `119` frames, `gpu_gt25=13` (`10.9%`), `p50=40 / p95=57 ms`, `pd_tot_p50=41.23 ms`.
   - Run 2: `118` frames, `gpu_gt25=16` (`13.6%`), `p50=42 / p95=57 ms`, `pd_tot_p50=43.12 ms`.
   - Run 3: `119` frames, `gpu_gt25=11` (`9.2%`), `p50=42 / p95=57 ms`, `pd_tot_p50=42.53 ms`.
   - Mean normalized `gpu_gt25`: `11.2%` (vs `R7.4D` `6.9%`, `p95=53 ms`). **Strong DVFS factor confirmed in Perfetto** (see Section 5): `gpufreq` stayed at lowest clock `208` `203` samples vs `133`, with `611 MHz` active `32` vs `97` samples.
5. **`UI02` (`SmartPlaylistDialog` two defects):**
   - **Defect 1 (`Sort by`/`Limit` ~3× too tall):** `tools/tailwind.css:1249` set `.ow-smart-ctrl { flex: 1 1 120px; }`, which became **vertical `flex-basis: 120px`** inside `flex-col` `<label>`s!
   - **Defect 2 (Multi-rule `×` button orphaned on its own bottom row):** `120 + 8 + 120 + 8 + 44 = 300 px` wrapped inside `flex-wrap` at `360 dp`.

---

## 3. Separate Local Implementation Commits

1. **`d63a540` — `perf(r7.5/opt-4): remove residual mobile overlay and NowPlaying live blur`** (`4` files, `+52/-8`).
   - Added `html:has(.ow-mobile-shell) .ow-glass, .ow-mobile-shell .ow-glass` with `backdrop-filter: none` (covers `Dialog`, `Menu`, `Tooltip`, AND sibling `ToastHost`!). Desktop `.ow-glass` `blur(24px)` untouched.
   - Switched `NowPlaying` Android backdrop (`src/features/player/mobile.rs`) to `android_preblurred_cover(&url)` (reusing `OPT-1` cache, class `.ow-np-preblur`, zero live `blur(10px)`). Desktop `blur-3xl` untouched.
   - **Honest visual regression discovered during physical screenshot check (`05-opt4-now-playing.png`):** on cold startup when `cached_blurred_backdrop` is still empty in RAM (only `palette.json` hit disk), `NowPlaying` renders a plain dark background instead of the warm terracotta glow (`03-now-playing-opt1.png` had it). Next tiny follow-up: subscribe `NowPlaying` to a reactive pre-blur signal or keep a fallback glow while warming.
2. **`4efada2` — `perf(r7.5/opt-5): skip redundant route-history and search-query notifications on tab switches`** (`1` file, `+50/-4`).
   - Added `record_mobile_route_changed`, peek guards on `CURRENT_MOBILE_ROUTE`, `MOBILE_ROUTE_HISTORY`, and `MOBILE_SEARCH_QUERY`, plus `let has_history = use_memo(|| MOBILE_ROUTE_HISTORY.read().len() > 1);` inside `MobileShell`.
   - Preserves U02 `consume_skip_target`, `Back` stack, Search query replacement, overlay dismissal priority, and exact ACK protocol.
3. **`eb0ed24` — `fix(r7.5/ui02): fix SmartPlaylistDialog Sort/Limit height and pin multi-rule remove button`** (`4` files, `+61/-22`).
   - Removed `flex: 1 1 120px` from `.ow-smart-ctrl`; fixed `.ow-smart-ctrl` height to `42px`; scoped `flex: 1 1 92px` strictly to `.ow-smart-rule-fields .ow-smart-ctrl` and `flex: 0 0 auto; width: 100%` to `.ow-smart-meta-row .ow-smart-ctrl`.
   - Wrapped `select` + `render_rule_inputs(...)` in `.ow-smart-rule-fields` beside a pinned `44 px` grid column (`.ow-smart-rule-row:has(.ow-smart-remove-btn) { grid-template-columns: minmax(0, 1fr) 44px; }`; `.ow-smart-remove-btn` `44×44 px`). Never orphans `×` at `320/360/390/430 dp`, landscape, or `200%` text scale.

---

## 4. Host Verification & Consolidated Diagnostic APK

- `cd tools; npm run css` — **PASS** (`110 ms`, `tailwindcss v4.3.5`).
- `node --test scripts/test-dom.cjs` — **PASS (`14/14`, `91.46 ms`)**, incl. new `OPT-4` and `UI02` contract tests.
- `python scripts/verify-native-host.py` — **PASS (`314` files)**.
- `cargo fmt --check` & `git diff --check` — **PASS**.
- Full `cargo test` — **PASS (`557 passed; 0 failed; 7 ignored` across `564` tests, `5.78 s`)**, incl. `opt5_record_mobile_route_changed_skips_exact_duplicates_and_updates_queries`.
- `cargo clippy -p whytify --all-targets -- -D warnings` — **PASS** (`0` warnings in `whytify`; pre-existing `wry` 1 / `dioxus-desktop` 3 unchanged).
- Android ARM64 `cargo check` (ordinary & `--features lifecycle-diagnostics`) — **PASS**.
- **Diagnostic APK (`eb0ed24`):**
  - Path: `target/r7-evidence/r7-5-batch2-apk/app-release-dev-signed.apk`
  - Size: **`20,619,174` B** (`19.66 MiB`, `<= 22 MiB` budget; `+4,096` B vs Batch 1).
  - SHA-256: **`60E19510C62F5039793DB4E8D1ED721670FF2DC047E45C52A1D3546272B27D70`**
  - Cert: `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a` (v2/v3 verified).
  - Build: **`825.7 s`** (Gradle `1m 38s`, Release lint PASS without exclusions).
  - Offline verification: `target/r7-evidence/r7-5-batch2-apk/offline-verification-report.txt` — **`OVERALL: PASS`** (plus all 4 new Batch 2 markers confirmed `True`: `ow-smart-rule-fields`, `ow-np-preblur`, `html:has(.ow-mobile-shell) .ow-glass`, `ow-smart-meta-row .ow-smart-ctrl`).
- **Preserved APKs verified byte-for-byte unchanged:**
  - `R7.4D` ordinary Beta: `2CF61EC6A71EE6A0E6555CDD5FB75738C0970DBEFDFD83D063F626F2FD78D1A7`.
  - `R7.4D` diagnostic: `34910050C8091E14CEE8B8491516A950AF7B66CA5CB8EAACBF2D84286CD8AF30`.
  - `R7.5 Batch 1` diagnostic: `CF9FD545B4413EB035643F7563A8531E37E030BEAD40F58B97F6BC7E01835AEA`.

---

## 5. Three-Way Physical Performance Comparison (`SM-A176B`, `90.0 Hz`, `WebView 159`)

- **Install & safety:** `adb install -r` PASS, `FIRST_INSTALL_SAME=True`, `PERMS_SAME=True` (8/8), `MediaSession=NONE(0)` (no autoplay), `FINAL_ERR_LINES=0`, `MAIN_PID_SAME=True` (`23140`), `WV_PID_SAME=True` (`23205`), `failures:` empty, `eq=591/591`, `tao=7500/7500 q=0`, `lock max_wait_us=2723 / max_hold_us=51995`, **`SETTINGS_DIFF=NONE`**, no `/sdcard/r75*` leftovers, display asleep.
- **Startup (`am start -W` exact classification):**
  - Cold (`LaunchState: COLD`): `R7.4D` `415 ms` | Batch 1 `526 ms` | Batch 2 **`460 ms`** (`WaitTime: 468 ms`, `<600` **PASS**).
  - Hot (`LaunchState: HOT`): `R7.4D` `111 ms` | Batch 1 `62 ms` | Batch 2 **`67 ms`** (`WaitTime: 80 ms`, `<100` **PASS**).
- **`W1` (`cached_4tab_120`, 420 ms):**
  - Jank %: `R7.4D` `93.87%` | B1 `88.60%` | B2 **`92.46%`** (target `<10%` **FAIL**).
  - `p50/p95/p99`: `R7.4D` `34/113/117` | B1 `32/93/113` | B2 **`32/93/109 ms`**.
  - `gpu_p50` / `gpu_gt25`: `R7.4D` `14 / 73` | B1 `13 / 53` | B2 **`12 / 53` (`10.5%`)**.
  - `Slow bitmap uploads`: `4` | `2` | **`1`**.
  - `last_ack_lat_ms`: `54` | `33` | **`33 ms`**.
  - **`eq_delta` (`OPT-5`):** `240` | `240` | **`210` (`-12.5%`)**.
- **`W3` (`home_revisit_20`, 420 ms):**
  - Jank %: `92.78%` | `92.00%` | **`88.76%`**.
  - `p50 / p95`: `29 / 105` | `30 / 109` | **`27 / 101 ms`**.
  - **`gpu_p50` / `gpu_gt25`:** `13 / 20` | `10 / 16` | **`5 ms / 13` (`14.6%`)**.
  - `Slow bitmap uploads`: `1` | `1` | **`0`**.
  - **`eq_delta` (`OPT-5`):** `50` | `50` | **`40` (`-20.0%`)**.
- **`RAPID_30` (`Search ↔ Library`, 250 ms ×3 runs in B1/B2):**
  - `R7.4D` (1 run): `gt25=9` (`6.9%`), `p95=53 ms`, `pd_tot_p50=39.99 ms`.
  - Batch 1 (3 runs): `gt25=13/16/11` (`9.2–13.6%`), `p95=57 ms`, `pd_tot_p50=41.23–43.12 ms`, `eq_delta=60`.
  - Batch 2 (3 runs): `gt25=13/19/12` (`10.1–16.1%`), `p95=57 ms`, `pd_tot_p50=41.31–42.83 ms`, **`eq_delta=45` (`-25.0%`)**.
- **Fresh Unlocked Perfetto Rapid Trace (`trace-rapid-batch2.perfetto-trace`, `4,081,066` B, `pid=23140`, `wv_pid=23205`):**
  - `WebViewFunctor::drawVk`: `R7.3N H` `17.23 / 15.41 / 36.28` (`gt25=10`) | B1 **`12.49 / 11.73 / 20.82` (`gt25=1`)** | B2 `17.17 / 16.34 / 25.83 ms` (`gt25=8`).
  - `Drawing 1080×2340`: `24.23 / 23.19 / 40.82` (`gt25=26`) | B1 **`16.56 / 16.76 / 23.73` (`gt25=2`)** | B2 `22.46 / 22.35 / 31.65 ms` (`gt25=25`).
  - `FrameTimeline` (`n=86`): `p50=26.92 / p90=33.66 / p95=36.48 / max=41.39 ms`; `draw-VRI`: `avg=2.08 / p50=1.76 / p95=3.21 ms`.
  - **Root cause of the B1→B2 `drawVk` swing (GPU DVFS):** B1 spent **`97`** samples at `611 MHz` / `91` at `312 MHz` / `133` at `208 MHz`. B2 spent only **`32`** samples at `611 MHz` / `29` at `312 MHz` / **`203`** at `208 MHz` (lowest clock!).
- **Batch 2 Repeated Memory Cycles (3× 24-tab + 120 s, `main=23140`, `wv=23205`):**
  - `C1`: `110.13 → 109.70 → 109.71 → 105.63 →` **`105.60 MiB`** (`main=201.08`, `wv_unk=56.02`, `views=8`, `wvs=1`).
  - `C2`: `121.38 → 119.29 → 119.24 → 114.30 →` **`114.30 MiB`** (`main=199.26`, `wv_unk=64.61`, `views=8`, `wvs=1`).
  - `C3`: `123.52 → 121.29 → 121.29 → 115.50 →` **`116.59 MiB`** (`main=199.83`, `wv_unk=65.81`, `views=8`, `wvs=1`).
  - Main settled: `199.3–201.1 MiB` (`<260` **PASS**, `-59 MiB` under budget!). WebView renderer settled: `105.6–116.6 MiB` (flat `C2→C3` within `+1.1 MiB` over 6 minutes — **no unbounded leak**, still `+5.6 to +16.6 MiB` above `<100 MiB`).

---

## 6. Visual & Functional Verification (`target/r7-evidence/r7-5-batch2/screenshots/`)

- **`01-smart-b2-1rule.png` (`UI02`):** **PASS** — `Sort by` and `Limit` are **both exact `129 px` (`43 dp`)** height (fixed from ~`3×` height!); crisp dark borders, horizontal `AND`/`OR`, single-row heading, balanced `Cancel`/`Save`.
- **`02-smart-b2-multi-rules.png` (`UI02`):** **PASS** — All 3 rules + `Sort by`/`Limit` + `Cancel`/`Save` fit on one screen, and **every `×` remove button sits pixel-centered on its own rule's row**.
- **`03-smart-b2-keyboard.png` (`UI02`):** **PASS** — Terracotta focus ring on `Name`, Samsung Keyboard cleanly open (`kb_shown: true`), zero clipping.
- **`04-opt4-add-dropdown.png` (`OPT-4`):** **PASS** — Crisp opaque Hybrid Glass `H` `+ Add` dropdown with hairline edge & shadow, zero live `backdrop-filter: blur(8px)`.
- **`05-opt4-now-playing.png` (`OPT-4`):** **MINOR VISUAL REGRESSION FOUND** — When cold-restored before `cached_blurred_backdrop` populates RAM, `NowPlaying` displays a plain dark background instead of the warm terracotta glow (`03-now-playing-opt1.png` had it).
- *(Note: automated `cancel_closed` returned `false` because `keyevent 4` ran after opening the keyboard; user should confirm `Cancel` and `Android Back` explicitly.)*

---

## 7. Honest Engineering Verdict & Recommendation

- **Verdict:** **HOLD on closing quantitative `<10%` 90 Hz jank and `<100 MiB` renderer PSS targets; READY to wrap R7.5 performance work after one tiny `NowPlaying` cold-glow fix (do NOT start an indefinite optimization loop).**
- **Targets met:** Cold start (`460 ms < 600`), Hot/warm start (`67 ms < 100`), Main settled PSS (`199.3 MiB < 260`), APK size (`19.66 MiB <= 22`), Zero errors / freezes / leaks / settings drift, **`UI02` completely fixed!**
- **Targets NOT met:**
  - Cached nav jank at 90 Hz (`88.6–92.5%` vs `<10%`): **architectural WebView floor on `SM-A176B`** (`Exynos` GPU at `208–611 MHz` + Android `WebViewFunctor::drawVk` Vulkan functor cost of `12–17 ms` exceeds the `11.11 ms` 90 Hz vsync budget on nearly every frame even with zero live blur, `w128`/`w192` thumbs, `content-visibility: auto`, and reduced edit batches). No further small CSS/Rust tweak will drop `89%` jank to `<10%`; **a framework rewrite is NOT justified** (user already accepted perceived responsiveness & visual polish `12/12`!).
  - Settled WebView renderer PSS (`105.6–116.6 MiB` vs `<100 MiB`): flat Chromium `PartitionAlloc`/tile cache overhead (`wv_unk=56–66 MiB`), **zero leak**.
- **Recommended next step (minimal, high-value):**
  1. One tiny follow-up commit to restore the warm ambient glow on cold-restored `NowPlaying` (`05-opt4-now-playing.png` regression — subscribe to a reactive `CURRENT_PREBLUR` signal from `theme::use_ambient_theme`).
  2. Decide whether to formally document the hardware-measured 90 Hz WebView floor & ~`106–117 MiB` renderer plateau as accepted release deviations, then proceed to **Phase 8** (security/backup policy `L02`/`L03`, API 26–36 compatibility, production signing).

### Concise User-Assisted Checklist (Batch 2)
1. **UI02 SmartPlaylistDialog (no saving):** Open `New smart playlist` and `Edit` → confirm `Sort by`/`Limit` height, add 3 rules and confirm `×` stays on each row, test `Name` keyboard, then confirm **`Cancel`** and **`Android Back`** dismiss cleanly without changing playlists.
2. **OPT-4 Overlays:** Check `+ Add` dropdown, any dialog, and toast appearance — crisp dark/light surface with no sluggishness or contrast issues.
3. **OPT-4 NowPlaying cold glow:** Check Now Playing right after cold reopen vs after switching a song (known cold-miss plain background bug to confirm).
4. **Playback & nav feel:** Confirm normal play/pause/next/prev, lock-screen playback, and responsiveness on Home/Search/Library/More.

**Stopped after Batch 2 verification.** Awaiting your review and decision before any further source changes or Phase 8.
