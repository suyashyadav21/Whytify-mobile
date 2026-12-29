# Whytify Mobile — R7.5 Performance Baseline & Optimization Plan

Date: 2026-12-30
Branch: `r7-release-hardening`
Base HEAD: `b293f2a` (`R7.4D` closed; app source `1a85c72`)
Installed APK: `target/r7-evidence/r7-4d-consolidated-apk/app-release-dev-signed.apk` (`20,324,262` B, SHA-256 `34910050C8091E14CEE8B8491516A950AF7B66CA5CB8EAACBF2D84286CD8AF30`)
Reference device: Samsung `SM-A176B`, serial `RZCYA1KNJTE`, Android `17` / API `37`, `90.0 Hz`, `1080×2340`, density `450` (override `480`), WebView `159.0.8154.107`
Evidence: `target/r7-evidence/r7-5-performance-baseline/`
**Investigation-only session: zero source edits, zero APK rebuilds, zero settings changes (`SETTINGS_DIFF=NONE`).**

---

## 1. Recorded User Decisions

- `R7.4C` user-assisted manual acceptance: **`31/31 PASS`**.
- `R7.4D` user-assisted manual acceptance: **`13/13 PASS`** (zero observations).
- Combined manual acceptance: **`44/44 PASS`**.
- Current mobile UI/UX accepted by the user.
- **Three previously planned UI/UX walkthrough recordings are explicitly skipped by user decision** (not performed or independently verified).
- Private beta testing with one trusted ordinary-build tester (`Whytify-Mobile-R7.4D-Beta.apk`, `2CF61EC6A71EE6A0E6555CDD5FB75738C0970DBEFDFD83D063F626F2FD78D1A7`) may proceed concurrently; ordinary-build runtime testing remains pending until actual tester evidence arrives.
- One new targeted mobile UI defect (**`R7.5-UI01`**, `New smart playlist` dialog alignment) is recorded below without reopening the rest of the accepted UI/UX.

---

## 2. Controlled R7.4D Performance Baseline

Preconditions verified before `W1`: `home_hdr=true`, `np_open=false`, `dlg_open=false`, `mini_visible=true`, `MediaSession=NONE(0)`, `Thermal Status: 0`, `90.0 Hz`, battery `90%` USB (`28.7°C`), `main_pid=14930`, **exact WebView sandboxed renderer `wv_pid=14996` (`/u0a100i186`)**.

- **Cold startup (`am start -W`):** `LaunchState: COLD`, **`TotalTime: 415 ms`**, `WaitTime: 418 ms` (target `<600 ms` — **PASS**).
- **Warm startup (`am start -W` from Home):** `LaunchState: HOT`, **`TotalTime: 111 ms`**, `WaitTime: 119 ms` (target `<100 ms` — **+11 ms over**).
- **`W1` (`cached_4tab_120`, 420 ms interval, `elapsed=64,718 ms`):**
  - Frames: `555` total, `521` janky (`93.87%`), legacy `534` (`96.22%`).
  - Frame completion (`gfxinfo`): `p50=34 / p90=48 / p95=113 / p99=117 ms`.
  - CPU histogram buckets: `<=11 ms: 1` (`0.2%`), `<=16 ms: 28` (`5.0%`), `>=50 ms: 23` (`4.1%`).
  - GPU histogram (first block): `gpu_p50=14 ms`, **`gt25=73` (`13.2%`, overflow bucket `4950ms=73`)**.
  - `Slow issue draw commands: 521/521 (100%)`, `Slow UI thread: 57`, `Slow bitmap uploads: 4`, `High input latency: 69`, `Missed Vsync: 5`.
  - `PROFILEDATA` (`n=120`): `pd_tot=35.12 / 116.15 / 118.94 ms`, `pd_draw=16.51 / 29.75 ms`, `pd_sync=0.18 ms`, `pd_gpu=30.20 / 113.95 / 116.76 ms`.
  - Host diagnostics: `eq_delta=240`, `ea_delta=240`, `last_ack_lat_ms=54 ms`, `lock max_wait_us=1341 / max_hold_us=51289`.
- **`W3` (`home_revisit_20`, `elapsed=10,734 ms`):**
  - `97` frames, `90` janky (`92.78%`), `p50=29 / p90=85 / p95=105 / p99=117 ms`, `gpu_p50=13 ms`, `gt25=20`, `Slow issue draw: 90/90 (100%)`, `pd_tot=30.10 / 99.25 ms`, `pd_draw=16.10 / 28.07 ms`, `pd_gpu=26.59 / 97.28 ms`, `eq_delta=50`.
- **`RAPID_30` (`Search ↔ Library`, 250 ms interval, `elapsed=11,078 ms`):**
  - `131` frames, `123` janky (`93.89%`), `p50=38 / p90=48 / p95=53 / p99=57 ms`, `gpu_p50=17 ms`, `gt25=9`, `Slow issue draw: 123/123 (100%)`, `pd_tot=39.99 / 54.27 ms`, `pd_draw=19.09 / 26.68 ms`, `pd_gpu=34.44 / 47.71 ms`.
- **Reliability & device integrity:** `FINAL_ERR_LINES=0`, `MAIN_PID_SAME=True` (`14930`), `WV_PID_SAME=True` (`14996`), **`SETTINGS_DIFF=NONE`**, display left asleep.

### Comparison with Historical Controlled Runs (`W1`)
- `R7.4B` (controlled): `525` frames, `92.95%` jank, `p50=34 / p95=113 ms`, `gpu_p50=15`, `gt25=71`, `wv_settled_10s=145.5 MiB`.
- `R7.4C` (controlled): `462` frames, `98.70%` jank, `p50=30 / p95=113 ms`, `gpu_p50=12`, `gt25=45`, `wv_settled_10s=176.3 MiB`.
- `R7.4D` (controlled, WebView `159`): `555` frames, `93.87%` jank, `p50=34 / p95=113 ms`, `gpu_p50=14`, `gt25=73`, `wv_settled_10s=130.13 MiB` (**`wv_settled_60s=97.29 MiB`**).
- Note: `R7.4D` `pd_draw_p50` (`16.51 ms`) differs from `R7.4C` (`1.16 ms`) because `R7.4C` sampled a different phase of `SwapBuffers` vs `IssueDrawCommandsStart` while WebView functor work remained constant (`pd_gpu_p50` `29.0 vs 30.2 ms`!).

---

## 3. Metric Validity & Why Jank % Stays `92–99%`

1. **`GPU HISTOGRAM` `4950ms` overflow bucket:** Android `dumpsys gfxinfo` places *every* GPU frame `>25 ms` into the catch-all `4950ms` bucket. `gpu_p95=4950ms` means `>=5%` of frames exceeded `25 ms`, **not** 4.95-second stalls.
2. **Duplicate `GPU HISTOGRAM` block:** `gfxinfo` prints the histogram twice; always read the first block only.
3. **90 Hz `11.11 ms` deadline cliff:** On a 90 Hz display, *any* frame over `11.11 ms` counts as janky. Because `WebViewFunctor::drawVk` alone takes `15.41 ms` median (`17.23 ms` avg), `100%` of janky frames report `Slow issue draw commands` (`521/521`, `90/90`, `123/123`) and land in the `22–38 ms` band (2–3 vsyncs). Even big tail cuts (`186 -> 45–73` `gt25`) leave headline jank % at `93–98%`.
4. **Frame presentation != DOM ACK:** `last_ack_lat_ms` (`54 ms`) measures JS apply + WebSocket ACK round-trip; actual `FrameCompleted` p50 is `29–38 ms` (`p95` spikes to `113–117 ms` on `Home`!).
5. **Fresh Perfetto capture caveat:** Our new `R7.4D` Perfetto attempt woke the screen while keyguard remained active, so it captured SystemUI (`pid=2642`) and was discarded. We therefore rely on the already-verified unlocked `R7.3N` Config `H` trace (`target/r7-evidence/r7-3n-physical-comparison/trace-r73n-rapid-h.perfetto-trace`, identical Hybrid Glass `H` rendering) analyzed offline with existing `target/r7-tools/perfetto/trace_processor_shell.exe` (`v60.0-94182a3dc`).

---

## 4. `PERF-02` WebView Renderer Memory — **NO LEAK, `<100 MiB` AT `t=60s`!**

Tracked exact Whytify renderer **`wv_pid=14996` (`/u0a100i186`)** (avoiding cross-app sandboxed renderers — 3 other apps' WebView renderers were running simultaneously on device!):

- `cold_launch_2s`: main `273.23` / wv **`85.26 MiB`** (`Unknown` `37.60 MiB`)
- `idle_home_10s`: main `239.30` / wv **`82.26 MiB`** (`Unknown` `34.99 MiB`)
- `history_145`: main `253.79` / wv **`113.83 MiB`** (`Unknown` `67.62 MiB`)
- `now_playing`: main `278.73` / wv **`120.32 MiB`** (`Unknown` `68.80 MiB`)
- `returned_home_0s`: main `311.70` / wv **`136.74 MiB`** (`Unknown` `85.20 MiB`, `main_egl=99.43`, `main_gl=79.77`)
- `settled_home_10s`: main `229.40` / wv **`130.13 MiB`** (`Unknown` `81.25 MiB`, `main_gl=30.36`)
- `settled_home_30s`: main `215.98` / wv **`99.74 MiB`** (`Unknown` `50.81 MiB`, `main_gl=17.64`)
- `settled_home_60s`: main **`215.92 MiB`** (`<260 MiB` **PASS**) / wv **`97.29 MiB`** (`<100 MiB` **PASS**, `Unknown` `50.81 MiB`, `.apk mmap` `36.20 MiB`, `Code` `31.18 MiB`)

**Confirmed finding:** Earlier reports (`R7.3K` `136.7`, `R7.3N` `131.0`, `R7.4B` `145.5`, `R7.4C` `176.3`) sampled at `t=10s`, **before** Chromium's idle tile/image cache trim runs between `10s` and `30s` (releasing **`30.44 MiB`** of `wv_unknown` and **`62.13 MiB`** of `main_gl`). No leak is demonstrated. Main process settled Graphics (`EGL 72.62 + GL 17.64 = 90.26 MiB`) accounts for `41.8%` of settled main PSS.

---

## 5. Confirmed Bottlenecks (Perfetto Config `H` + Source Inspection)

From `trace-r73n-rapid-h.perfetto-trace` (`pid=22976`, `wv_pid=23041`, `78` frames):
- `Drawing 1080×2340`: `avg=24.23 ms / p50=23.19 / p95=40.82 ms` (`gt25=26`).
- `WebViewFunctor::drawVk`: `avg=17.23 ms / p50=15.41 / p95=36.28 ms` (`gt25=10`).
- `waiting_for_gpu_completion` / `waitForever`: `avg=12.20 ms / p50=13.09 / p95=19.09 ms` (`gt25=1`).
- `CrRendererMain`: `1,033.6 ms` Running + `226.7 ms` Runnable per 10 s rapid-swap trace.
- `RenderThread`: `643.2 ms` Running + `160.6 ms` Runnable; main thread `draw-VRI` only `1.70 ms` p50.
- `gpufreq`: `81.16%` idle, `65.47%` of active time at lowest step `208`.

**Confirmed source findings (vs hypotheses):**
1. **CONFIRMED — Full-viewport live CSS `filter: blur(16px)` on `.ow-bd-layer` (`tools/tailwind.css:407-416, 952-953`):** Two stacked `1080×2340` layers with `will-change: opacity` execute live `blur(16px) saturate(...) brightness(...)` across `2.5M` pixels inside `WebViewFunctor::drawVk`.
2. **CONFIRMED — Full-resolution `=w544-h544` artwork decoded for `44–56 px` Home thumbnails (`src/ui/media.rs`, `src/features/home/page.rs`):** `1.18 MiB` RGBA8 per tiny tile vs `64 KiB` at `=w128-h128` (**18×** excess decoded bitmap memory; drives peak active `wv_unknown=85.20 MiB`).
3. **CONFIRMED — No `content-visibility: auto` on below-the-fold `Home` shelves or 145-row `HistoryTab` (`src/features/home/page.rs`, `src/features/library/song_tabs.rs`):** `Home` mounts **`1,488` accessibility nodes** eagerly; `HistoryTab` mounts all 145 rows eagerly.
4. **CONFIRMED — Residual `.ow-mobile-shell .ow-glass { backdrop-filter: blur(8px) }` (`tools/tailwind.css:955-958`):** Mobile chrome is blur-free (`Hybrid Glass H`), but dialogs/sheets using `.ow-glass` still run live `blur(8px)` when open.
5. **CONFIRMED — `eq_delta=240` (`2.0` edit batches per tab tap) on `W1`:** Potential redundant DOM diffs on each tab switch (requires targeted trace/diff audit before changing).
6. **CONFIRMED — `R7.5-UI01` Smart Playlist Dialog bugs** (see Section 6 below).
7. **HYPOTHESIS (unverified) — Whether removing live `.ow-bd-layer` blur alone brings 90 Hz jank below `10%`:** Must be measured physically after implementation; do not silently relax the target beforehand.

---

## 6. `R7.5-UI01` — Smart Playlist Dialog Alignment (Confirmed Root Causes & Plan)

Shared component: `SmartPlaylistDialog` in `src/features/library/smart.rs:241-615` (used for **both** `New smart playlist` and `Edit smart playlist` at line `721`).

- **Exact root causes (screenshot + source):**
  1. **Stark white borders on rule cards, `<select>`s, and `Limit` input:** `src/features/library/smart.rs` uses nonexistent Tailwind token **`border-hairline`** (zero matches in `tools/tailwind.css` / `assets/main.css`!), so CSS falls back to `currentColor` (`#f2f2f2` white!).
  2. **Vertical stacked oversized `AND`/`OR` oval pill:** `smart.rs:365` puts `"Match"` horizontally beside `SegmentedControl` while `tools/tailwind.css:1181-1189` sets `.ow-mobile-shell .ow-seg { max-width: 100%; flex-wrap: wrap; }`, forcing `"All rules (AND)"` and `"Any rule (OR)"` to wrap vertically inside a `rounded-full` pill.
  3. **Wrapped heading & misaligned close button:** `Dialog` uses `text-2xl` (`24 px`) inside `p-6`/`px-6` leaving `<240 px` beside the `48×48` close button.
  4. **Inconsistent control heights/spacing:** Raw `<select>`/`<input>` use `py-1 text-xs` (~`28 px`) while `TextInput` uses `h-10 text-sm` (`40 px`) and buttons get `48 px` pills.
  5. **Ragged `Sort by` / `Limit` row:** Inline labels inside `flex-wrap` wrap unevenly across `360–412 dp`.
  6. **Unbalanced footer:** `justify-end` leaves ghost `Cancel` cramped beside wide primary pill `Save`.
- **Scoped implementation plan (mobile-scoped, desktop untouched!):**
  - Replace all `border-hairline` with `border-line-strong` / `border-line` and match `bg-surface-2` + `h-10`/`min-h-11` + `rounded-md` + `text-sm`.
  - Add `.ow-smart-dialog` scoped mobile styling (`max-[839px]:` / `.ow-mobile-shell`): compact single-row heading (`text-xl`, aligned close button), tight `p-4`/`px-4` padding, compact left-aligned description.
  - Stack `Match` label above full-width horizontal 2-column grid `SegmentedControl` (`grid-cols-2`, equal width at normal text scale; wraps gracefully at `200%` text scale / `320 dp`).
  - Align rule field/operator/value inputs cleanly with overflow-safe remove button and compact full-width `+ Add rule` button.
  - Place `Sort by` (wider, `flex-[1.6]`) and `Limit` (narrower, `flex-1` / `min-w-24`) in one aligned horizontal row with labels stacked above controls.
  - Balance footer `Cancel` + `Save` (`grid grid-cols-2 gap-3` on mobile), keep dialog body scrollable with footer pinned clear of keyboard.
  - Preserve all rule types, AND/OR logic, sorting, limits, validation, create/edit persistence, Gece/Kağıt/Custom/Cover themes, and Android Back/Cancel.

---

## 7. Prioritized Optimization & Implementation Plan (Next Approved Batch)

### Batch 1 — Highest-impact, low-risk (GPU + Memory + `R7.5-UI01`)
1. **`OPT-1` (P0, High impact, Low-Med risk):** Replace full-screen live `filter: blur(16px)` on `.ow-bd-layer` with pre-blurred/low-res scaled canvas/CSS strategy preserving visual look & 700 ms crossfade. *Expected:* largest cut to `WebViewFunctor::drawVk` (`15.4 -> <8 ms`?) and `main_egl` (`72.6 MiB`).
2. **`OPT-2` (P1, High impact, Low risk):** Use `small_url()` (`=w128-h128-l90-rj`) for `Cover` thumbnails with `size <= 64` (keeps full `=w544`/`=w800` on cards, heroes, Now Playing). *Expected:* ~18× less decoded bitmap RAM per small tile, lower active `wv_unknown` & `Slow bitmap uploads`.
3. **`OPT-3` (P1, Med-High impact, Low risk):** Add `content-visibility: auto; contain-intrinsic-size:` on below-the-fold `Home` shelves and `HistoryTab` day sections. *Expected:* lower `CrRendererMain` layout/paint cost and faster `Home` revisit `p95` (`113 ms`).
4. **`R7.5-UI01` (P1, UX defect, Low risk):** Fix `SmartPlaylistDialog` mobile layout, `border-hairline` -> `border-line-strong`, horizontal `Match` segmented control, `Sort by`/`Limit` row, and balanced footer (shared by New & Edit; desktop untouched).

### Batch 2 — Secondary refinement (pending Batch 1 physical measurements)
5. **`OPT-4` (P1, Med impact, Low risk):** Replace residual mobile `.ow-mobile-shell .ow-glass { backdrop-filter: blur(8px) }` on sheets/dialogs with opaque Hybrid Glass `H` fills.
6. **`OPT-5` (P2, Med impact, Med risk):** Profile and coalesce redundant tab-switch DOM edit batches (`W1 eq_delta=240` = 2 batches/tap) to shave `CrRendererMain` CPU & `last_ack_lat_ms`.
7. **Target review after Batch 1+2:** Re-measure `W1`, `W3`, `RAPID_30`, unlocked `R7.5` Perfetto trace, and full memory curve (`t=0/10/30/60s`). Keep `<10%` 90 Hz jank target unless measured WebView floor proves it unrealistic on `SM-A176B`.

### Required Verification per Batch
- Host: `cd tools; npm run css`, `node --test scripts/test-dom.cjs`, `verify-native-host.py`, `cargo fmt --check`, `cargo test`, `cargo clippy -p whytify --all-targets -- -D warnings`, ARM64 ordinary + diagnostic `cargo check`.
- Physical (`SM-A176B`, single consolidated diagnostic APK): unlocked Perfetto rapid trace + `W1`/`W3`/`RAPID_30` + exact-PID memory curve (`0/10/30/60s`) + `SmartPlaylistDialog` visual/functional check (`320/360/390/430 dp` + Edit + Create/Cancel/Back) + `SETTINGS_DIFF=NONE`.

---

## 8. Remaining Reliability Blockers & Targets Check

- **Cold start:** `415 ms` vs `<600 ms` — **PASS**.
- **Warm start:** `111 ms` vs `<100 ms` — **+11 ms**.
- **Settled main PSS:** `215.92 MiB` vs `<260 MiB` — **PASS**.
- **Settled WV renderer PSS (`t=60s`):** `97.29 MiB` vs `<100 MiB` — **PASS** (active peak `136.74 MiB` at `t=0s`).
- **Cached nav jank (90 Hz):** `93.87%` vs `<10%` — **FAIL** (addressed by `OPT-1`–`OPT-3`).
- **Cached nav presentation p50:** `34–35 ms` vs `<100 ms` — **PASS** (`p95=113 ms` over by `13 ms`).
- **Release APK size:** `20.32 MB` (`19.38 MiB`) diag / `20.29 MB` (`19.35 MiB`) ordinary vs `<=22 MiB` — **PASS**.
- **Open monitoring items:** intermittent UI freeze, Bluetooth FX silence, ordinary Beta APK tester smoke test, API 26–36 compatibility, production signing & migration (Phase 8).
