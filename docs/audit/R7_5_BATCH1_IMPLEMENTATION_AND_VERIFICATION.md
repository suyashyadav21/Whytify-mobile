# Whytify Mobile — R7.5 Batch 1 Implementation & Physical Verification

Date: 2026-12-30
Branch: `r7-release-hardening`
Base HEAD: `22b1652` (`R7.5` baseline & optimization plan)
APK source commit: **`c512792`** (`c5127923304409640bcd5754c14112661739497e`)
Diagnostic APK: `target/r7-evidence/r7-5-batch1-apk/app-release-dev-signed.apk` (`20,615,078` B, SHA-256 `CF9FD545B4413EB035643F7563A8531E37E030BEAD40F58B97F6BC7E01835AEA`)
Reference device: Samsung `SM-A176B`, serial `RZCYA1KNJTE`, Android `17` / API `37`, `90.0 Hz`, WebView `159.0.8154.107`, `Thermal Status: 0`, `83%` AC (`24.5°C`)
Evidence: `target/r7-evidence/r7-5-batch1/`

**Scope discipline:** Implemented **ONLY** `OPT-1`, `OPT-2`, `OPT-3`, and `R7.5-UI01`. Deferred `OPT-4` and `OPT-5`. Did **not** rebuild the ordinary Private Beta APK (`dist/private-beta/R7.4D/Whytify-Mobile-R7.4D-Beta.apk`). Did **not** modify `C:\Projects\Whytify`. Did **not** create, edit, or delete real user playlists.

---

## 1. Local Implementation Commits (All on `r7-release-hardening`)

1. **`9acb5de` — `OPT-1`** (`src/backend/palette.rs`, `src/backend/palette_net.rs`, `src/theme/mod.rs`, `src/theme/script.rs`, `tools/tailwind.css`, `+219/-11`): off-UI-thread `48×48` sigma-`5.0` JPEG q`72` pre-blurred ambient backdrop (`data:image/jpeg;base64,`, single-flight dedup, 16-entry LRU); mobile CSS drops live `filter: blur(16px)` and persistent `will-change`. Desktop untouched.
2. **`be21452` — `OPT-2`** (`src/backend/mod.rs`, `src/backend/palette_net.rs`, `src/ui/media.rs`, `+84/-2`): DPR-safe `thumb_url(url, logical_px)` (`<=40 dp` -> `w128`, `41..=64 dp` -> `w192`; `>64 dp`/other providers/local/invalid unchanged). Canonical URL kept for palette cache.
3. **`b993abd` — `OPT-3`** (`src/features/home/{discover,page,recommend,sections}.rs`, `src/features/library/song_tabs.rs`, `tools/tailwind.css`, `+18/-6`): mobile-scoped `@supports (content-visibility: auto)` on `.ow-home-shelf` (`auto 260px`) and non-empty `.ow-history-group` (`auto 420px`).
4. **`c3db207` — `R7.5-UI01`** (`assets/main.css`, `scripts/test-dom.cjs`, `src/features/library/smart.rs`, `src/ui/dialog.rs`, `tools/tailwind.css`, `+157/-30`): replaced missing `border-hairline` with `border-line-strong`/`border-line`, compact single-row heading + close button, stacked `Match` above 2-col horizontal `AND`/`OR` grid, `Sort by`/`Limit` row, balanced 2-col footer, remove-button `aria_label`. Desktop untouched.
5. **`c512792` — Clippy `cfg`-gate fix** (`src/backend/palette.rs`, `src/backend/palette_net.rs`, `src/theme/mod.rs`, `+13/-7`): gated Android-only `HashSet`, `blurred_in_flight`, `cached_blurred_backdrop`, `blurred_backdrop_for`, and `palette.rs` re-exports under `#[cfg(target_os = "android")]`.

---

## 2. Host Verification & APK Integrity

- `cd tools; npm run css` — **PASS** (`439 ms`); `node --test scripts/test-dom.cjs` — **PASS (`12/12`, `431.48 ms`)**; `python scripts/verify-native-host.py` — **PASS (`314` files)**.
- Full `cargo test` (`c3db207`) — **PASS (`556 passed; 0 failed; 7 ignored`)**; post-`c512792`: `cargo fmt --check`, `git diff --check`, `cargo clippy -p whytify --all-targets -- -D warnings`, `cargo test opt1_` (`2/2`), ARM64 ordinary & diagnostic `cargo check` — all **PASS**.
- **Diagnostic APK:** `20,615,078` B (`19.66 MiB`, `<= 22 MiB` budget), SHA-256 `CF9FD545B4413EB035643F7563A8531E37E030BEAD40F58B97F6BC7E01835AEA`, v2/v3 cert `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`, Release lint PASS (no exclusions), `offline-verification-report.txt`: **`OVERALL: PASS`**.
- **Preserved ordinary Private Beta APK (`R7.4D`):** `dist/private-beta/R7.4D/Whytify-Mobile-R7.4D-Beta.apk` verified unchanged (`2CF61EC6A71EE6A0E6555CDD5FB75738C0970DBEFDFD83D063F626F2FD78D1A7`).

---

## 3. Physical Install & Continuity (`SM-A176B`, `RZCYA1KNJTE`)

- **`adb install -r`:** **PASS** (`INSTALL_RC=0`, `lastUpdateTime: 2026-12-30 03:16:57 -> 2026-12-30 15:07:49`).
- **Data continuity:** `firstInstallTime=2026-12-15 21:15:23` **unchanged** (`FIRST_INSTALL_SAME=True`), all 8/8 granted permissions **unchanged** (`PERMS_SAME=True`).
- **Queue restore & autoplay:** `MediaSession` reported `state=NONE(0), position=0` — **no unintended autoplay**; `BAND4BAND - Central Cee` restored in MiniPlayer with terracotta Cover accent from cold launch; `History` shows `145 songs`.
- **Reliability & host counters (`service-dump-final.txt`, `main_pid=9228`, `wv_pid=9299`):**
  - `FINAL_ERR_LINES=0`, `MAIN_PID_SAME=True`, `WV_PID_SAME=True`, `failures:` empty.
  - `eq=470 ew=470 ea=470 ed=0 ec=0 stale=0 doc_r=1 doc_b=1 ws_c=1 ws_cl=0 ws_e=0`.
  - `pr_s=3287 pr_ok=3287 pr_e=0 pd=3288 pe=3288 px=3288 pob=0 ev=1385 ev_st=0 ev_pe=0 ipc=9 ipc_st=0`.
  - `tao send_s=3297 send_ok=3297 send_err=0 wake=3297 q=0`.
  - `lock max_wait_us=5687 max_hold_us=53817` (vs `R7.4D` `1341 / 51289`).
  - **Confirmed `OPT-5` clue:** ring shows every tab tap still emits a **4–7 KB** page swap immediately followed ~20 ms later by a **36-byte** second edit batch (`edits_queued a=430 b=4192` -> `a=431 b=36`, `eq_delta=240` for `120` taps).
- **Device safety:** **`FINAL_SETTINGS_DIFF=NONE`**, `SDCARD_LEFTOVERS=` empty, display put to sleep (`keyevent 223`).

---

## 4. Controlled Performance Comparison (`Batch 1` vs `R7.4D` / `R7.3N H`)

### Startup & Accessibility
- **Cold start:** `R7.4D` `415 ms` -> Batch 1 **`526 ms`** (`WaitTime: 530 ms`, `+111 ms`, `<600 ms` **PASS**).
- **Warm start:** `R7.4D` `111 ms` -> Batch 1 **`62 ms`** (`WaitTime: 89 ms`, **`-49 ms` / `-44.1%`**, `<100 ms` **PASS**).
- **Home accessibility nodes (`OPT-3`):** `R7.4D` `1,488` -> Batch 1 **`782`** (**`-47.5%`** eager nodes mounted).

### `W1` (`cached_4tab_120`, 420 ms interval, `elapsed=65,203 ms`)
- **Jank %:** `93.87%` -> **`88.60%`** (**`-5.27 pp`**, legacy `98.9%`; still well above `<10%` target).
- **Frame completion (`gfxinfo`):** `p50=34 -> 32 ms`, `p90=48 -> 48 ms`, **`p95=113 -> 93 ms` (`-20 ms`)**, `p99=117 -> 113 ms`.
- **GPU:** `gpu_p50=14 -> 13 ms`, **`gpu_gt25=73 -> 53` (`-27.4%`)**, `Slow bitmap uploads: 4 -> 2`, `Slow issue draw: 521 -> 482` (`100%` of janky frames).
- **`PROFILEDATA` (`n=120`):** `pd_tot p50=35.12 -> 32.60 ms`, **`p95=116.15 -> 97.75 ms` (`-18.4 ms`)**, `p99=118.94 -> 113.88 ms`; `pd_draw p50=16.51 -> 16.91 ms`; `pd_gpu p50=30.20 -> 29.15 ms`, **`p95=113.95 -> 94.18 ms` (`-19.8 ms`)**.
- **Host ACK latency:** `last_ack_lat_ms: 54 -> 33 ms` (**`-21 ms`**); `eq_delta=240` (unchanged).

### `W3` (`home_revisit_20`, 420 ms interval, `elapsed=10,734 ms`)
- **Jank %:** `92.78%` -> **`92.00%`** (`100` frames, `92` janky).
- **Frame completion:** `p50=29 -> 30 ms`, **`p90=85 -> 57 ms` (`-28 ms`)**, `p95=105 -> 109 ms`, `p99=117 -> 113 ms`.
- **GPU:** **`gpu_p50=13 -> 10 ms`**, **`gpu_gt25=20 -> 16` (`-20.0%`)**, `eq_delta=50`.

### `RAPID_30` (`Search ↔ Library`, 250 ms interval, `elapsed=11,094 ms`) — **Minor Regression Noted**
- **Jank %:** `93.89%` -> **`92.42%`** (`132` frames, `122` janky).
- **Frame completion:** `p50=38 -> 38 ms`, `p95=53 -> 57 ms` (`+4 ms`), `p99=57 -> 61 ms` (`+4 ms`).
- **GPU:** `gpu_p50=17 -> 16 ms`, **`gpu_gt25=9 -> 19` (`+10` regression in `gfxinfo` overflow bucket)**.
- **`PROFILEDATA`:** `pd_tot p50=39.99 -> 41.55 ms`, `p95=54.27 -> 57.41 ms`.

### Fresh Unlocked Perfetto Rapid Trace (`trace-rapid-batch1.perfetto-trace`, `4,826,685` B, `keyguard=false`, `pid=9228`, `wv_pid=9299`)
Compared against unlocked `R7.3N` Config `H` (`trace-r73n-rapid-h.perfetto-trace`, same rapid `Search ↔ Library` workload):
- **`Drawing 1080×2340`:** `avg=24.23 ->` **`16.56 ms` (`-31.7%`)**, `p50=23.19 ->` **`16.76 ms` (`-27.7%`)**, `p95=40.82 ->` **`23.73 ms` (`-41.9%`)**, **`gt25: 26 -> 2` (`-92.3%`)**.
- **`WebViewFunctor::drawVk`:** `avg=17.23 ->` **`12.49 ms` (`-27.5%`)**, `p50=15.41 ->` **`11.73 ms` (`-23.9%` — just `0.62 ms` over 90 Hz `11.11 ms`!)**, `p95=36.28 ->` **`20.82 ms` (`-42.6%`)**, **`gt25: 10 -> 1` (`-90.0%`)**.
- **`flush commands` / `Vulkan finish frame`:** `avg=15.34 / p50=15.61 / p95=22.37 ms` (`gt25=2`).
- **`draw-VRI[MainActivity]`:** `avg=1.59 / p50=1.22 / p95=4.07 ms` (`gt25=0`).
- **FrameTimeline (`n=102`):** `p50=20.67 / p90=27.56 / p95=28.31 / max=39.72 ms`; `over_90hz=102`, `over_60hz=81`, `over_25ms=23`.
- **Jank types:** `Non Animating` `49`, `Buffer Stuffing` `25`, `Display HAL, App Deadline Missed` `13`, `App Deadline Missed` `10`, `SurfaceFlinger Scheduling` `3`, `SF CPU Deadline Missed, App` `2`.
- **`gpufreq`:** `0` (`350/700`, `50.0%` idle), `208` (`133`), `611` (`97`), `312` (`91`), `403` (`19`), `507` (`10`).
- **Note:** `TOP_RENDERER_SLICES` returned empty (renderer `CrRendererMain` atrace slices weren't emitted under `atrace_apps: whytify.poc` on WebView `159`).

### Exact-PID Memory Curve (`main_pid=9228`, `wv_pid=9299` `/u0a100i`)
- `cold_launch_2s`: main `275.68` (vs `273.23`) / wv **`74.13`** (vs `85.26`, **`-11.13 MiB`**), `wv_unk=33.19`.
- `idle_home_10s`: main **`195.20`** (vs `239.30`, **`-44.10 MiB`**) / wv `84.26` (vs `82.26`).
- `history_145`: main `260.90` (vs `253.79`) / wv **`103.03`** (vs `113.83`, **`-10.80 MiB`**), `wv_unk=49.49` (vs `67.62`).
- `now_playing`: main `285.75` (vs `278.73`) / wv **`105.14`** (vs `120.32`, **`-15.18 MiB`**), `wv_unk=48.58` (vs `68.80`).
- `returned_home_0s`: main **`288.86`** (vs `311.70`, **`-22.84 MiB`**) / wv **`121.66`** (vs `136.74`, **`-15.08 MiB`**), **`wv_unk=62.23`** (vs `85.20`, **`-22.97 MiB` / `-27.0%`**), `main_gl=51.91` (vs `79.77`, **`-27.86 MiB`**).
- `settled_home_10s`: main `229.68` (vs `229.40`) / wv **`113.39`** (vs `130.13`, **`-16.74 MiB`**), `main_egl=67.77`, `main_gl=29.43`.
- `settled_home_30s`: main `221.83` (vs `215.98`) / wv `112.97` (vs `99.74`, `+13.23 MiB`), `main_gl=21.68`.
- `settled_home_60s`: main **`211.12 MiB`** (vs `215.92`, **`-4.80 MiB`**, `<260` **PASS**) / wv **`109.90 MiB`** (vs `97.29`, **`+12.61 MiB`** — over `<100 MiB` by `9.9 MiB`!), `main_egl=67.77` (vs `72.62`), **`main_gl=10.98`** (vs `17.64`).
- **Repeated navigation cycle (`cycle2` — needs watching!):** `cycle2_home_0s` main `275.82` / wv **`151.14 MiB`** -> `cycle2_settled_30s` main `216.18` / wv **`142.80 MiB`**. Not yet settled at `60 s`, so **do not rule out a Chromium cache or pre-blur data-URI retention difference until checked over a longer `60–120 s` window**.

---

## 5. Visual & Functional Verification (Screenshots Inspected)

- **`01-home-cold.png` (`OPT-1`, `OPT-2`, Cover startup):** **PASS** — Terracotta `BAND4BAND` Cover accent present from cold launch, sharp `OPT-2` thumbnails (`EsDeeKid`, `Rebel`, `Omens`, `Taylor Swift`, `A Perfect Contradic...`), zero flash or clipping.
- **`02-history-opt3.png` (`OPT-2`, `OPT-3`):** **PASS** — `145 songs`, sharp `Victory Lap Five`/`Cali Man`/`Mist` thumbnails, crisp day group card.
- **`03-now-playing-opt1.png` (`OPT-1`):** **PASS** — Smooth, banding-free pre-blurred terracotta ambient backdrop behind `BAND4BAND` with sharp hero artwork.
- **`04-home-scrolled-opt3.png` (`OPT-3`):** **PASS** — Scrolled `Trending` and `New music videos` shelves render crisply with no blank placeholders.
- **`05-smart-create-1rule.png` & `06-smart-create-or-selected.png` (`R7.5-UI01`):** **PARTIAL PASS** — Single-row `New smart playlist` heading + aligned `×`, dark-grey borders (no stark white `border-hairline`), full-width horizontal 2-col `All rules (AND)` | `Any rule (OR)` toggle verified (`435×135 px` each), balanced `Cancel`/`Save` footer (`438×147 px`, ratio `1.0`).
- **`07-smart-create-multi-rules.png` (`R7.5-UI01`) — 2 Real Polish Defects Caught:**
  1. **`Sort by` and `Limit` control boxes are vertically stretched ~`3×` normal input height** (`05-smart-create-1rule.png`).
  2. **Multi-rule cards wrap the remove-rule `×` button onto its own bottom row** with wasted vertical height below the selects (`07-smart-create-multi-rules.png`).
- **Not independently verified (user-assisted required):**
  - `SmartPlaylistDialog` keyboard visibility, `Cancel`, and `Edit` layout (automated script hit Android Back past the dialog onto `Search` before focusing `EditText`; `08-search-keyboard-bonus.png` confirms Search + Samsung Keyboard cleanly). Real user playlists were never touched.
  - Rapid track-change stale-result protection for `OPT-1` (requires live playback/track switching).
  - Visual comparison of `OPT-2` `w128`/`w192` sharpness against `w544` in real eyes across all themes.

---

## 6. Remaining Blockers & Next Steps

- **Real win proved:** **`OPT-1` cut `WebViewFunctor::drawVk` by `27.5%` avg / `42.6%` p95 / `90.0%` `gt25`**, `OPT-2` cut peak active `wv_unk` by **`27.0%` (`-22.97 MiB`)**, `OPT-3` cut eager `Home` ax nodes by **`47.5%`**, warm start dropped to **`62 ms`**.
- **Still open:**
  1. Headline 90 Hz jank remains **`88.6%`** (`W1`) because `WebViewFunctor::drawVk` median (`11.73 ms`) sits `0.62 ms` above the `11.11 ms` 90 Hz vsync budget (`OPT-4` residual `.ow-glass` blur + **`OPT-5` coalescing the redundant 36-byte post-swap edit batch** are the clear Batch 2 targets!).
  2. `RAPID_30` `gpu_gt25` ticked up (`9 -> 19`), `wv_settled_60s` rose (`97.29 -> 109.90 MiB`), and `cycle2_settled_30s` reached `142.80 MiB` — investigate before claiming `PERF-02` permanently settled under repeat loops.
  3. **Two `SmartPlaylistDialog` polish defects** (`Sort by`/`Limit` box height; multi-rule `×` button wrapping).
  4. Existing open items: intermittent freeze monitoring, Bluetooth FX silence, ordinary Beta APK tester smoke test, Phase 8 security/API 26–36/production signing.

### User-Assisted Acceptance Checklist (Batch 1)
1. **OPT-1 Ambient:** Play/switch 3 songs quickly — smooth dark ambient color matches current song with no banding, stale wrong-song color, or flash.
2. **OPT-1 Cold Start:** Force-close and reopen — Cover accent matches restored track from frame 1 (no preset/light flash).
3. **OPT-2 Sharpness:** Check Home quick grid, History, Search, and MiniPlayer thumbnails — crisp on your eyes with no blurry/pixelated art.
4. **OPT-3 Scroll & A11y:** Scroll Home top-to-bottom and History — no pop-in, blank gaps, or clipped cards.
5. **SmartPlaylistDialog (Cancel only — no real edits):** Open `New smart playlist` (and `Edit` on a test/existing playlist without saving) → tap `Name` with keyboard open → verify `Sort by`/`Limit` height (known polish bug #1) and multi-rule `×` row (known polish bug #2) → verify `Cancel` and `Android Back` dismiss cleanly without changing playlists.
6. **Playback:** Confirm normal play/pause/next/prev, locked-screen playback, and responsiveness after unlocking.

**Stopping after Batch 1 physical verification.** Do not begin Batch 2 until you review these results and approve scope.
