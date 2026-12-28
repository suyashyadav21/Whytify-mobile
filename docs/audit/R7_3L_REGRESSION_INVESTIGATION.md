# Whytify Mobile — R7.3L Regression Investigation (Phase 7.5D.1 & 7.5D.2)

Date: 2026-12-27
Branch: `r7-release-hardening`
Installed failing build: `R7.3L` (source `04df9ac`, APK `20,189,100` B, SHA-256 `68356F5411B7022C2D4879206E1058CAE39D3C3A8A342F586AFCBBA965209A05`)
Baseline reference: `R7.3K-Baseline` (source `4b86a54`, APK `20,168,620` B, SHA-256 `F4752203BCC83AB6E9F019C6D170CA2EB2035E56B8E0FABD42F0BB150DC4F2EA`)
Status: **R7.3L FAILED physical performance and reliability acceptance.** Walkthrough recordings postponed. **No APK build or ADB interaction authorized in this pass.**

---

## 1. Evidence Reassessment (Supported Facts vs Unproven Claims)

### Supported by collected evidence (`target/r7-evidence/r7-3k-physical-baseline/` and `r7-3l-physical-comparison/`)
- **Cached 4-tab navigation jank** increased from `20.65%` (`546 / 2,644`) to **`97.02%` (`489 / 504`)** (Run 1) and **`98.05%` (`453 / 462`)** (Run 2).
- **Rapid `Search ↔ Library` jank** increased from `9.31%` (`67 / 720`) to **`94.02%` (`110 / 117`)** (Run 1) and **`92.37%` (`109 / 118`)** (Run 2).
- **Absolute janky-frame counts** on cached 4-tab were slightly lower (`489` / `453` vs `546`) because total rendered frames dropped `5.2–5.7×` (`2,644 → 504 / 462`), **whereas** rapid `Search ↔ Library` absolute janky frames rose (`67 → 110 / 109`).
- **Cached GPU completion median** (`PROFILEDATA` `SwapBuffers -> GpuCompleted`, cols `17 -> 21`) increased from `5.50 ms` (`n=119`) to **`18.62 ms`** (Run 1) and **`22.72 ms`** (Run 2); absolute count of frames in the `4950ms` (>25 ms) GPU bucket rose from **`26 → 145`** (Run 1) and **`175`** (Run 2). Rapid `Search ↔ Library` GPU median rose `5.47 → 14.49 / 14.07 ms` (`0 → 28` frames >25 ms).
- **Cached draw issue median** (`IssueDrawCommandsStart -> SwapBuffers`, cols `16 -> 17`) rose `10.71 → 20.44 / 20.82 ms`.
- **Cached `ui_pointerup -> ui_click`** (`n=120` each) rose `22.0 / 35 ms` to `37.0 / 68 ms` (Run 1) and `40.0 / 102 ms` (Run 2).
- **Sampled JS DOM application** (`R7DIAG_ACK` `flush_start -> flush_done`) improved from `40.0 ms` (`n=3`) to `6.0 ms` (Run 1, `n=3`) and `11.0 ms` (Run 2, `n=4`).
- **Mutation transport remained healthy prior to the crash:** `eq=301/301` (Run 1), `eq=563/563` (Run 2), `ed=0`, `ec=0`, `stale=0`, `tao=3324/3324 q=0`, `failures:` empty.
- **Main process PSS:** `270,034 KB` (**`263.7 MiB` — EXCEEDS `<260 MiB` target before navigation!**) → `250,035 KB` (`244.2 MiB`) after 120 taps → `189,412 KB` (`185.0 MiB`) settled (`R7.3K`: `247.0 / 249.4 / 194.9 MiB`).
- **WebView renderer PSS (true PID `4767`):** `142,256 KB` (**`138.9 MiB` — EXCEEDS `<100 MiB` target**; `R7.3K`: `136.7 MiB`).
- **Live reproducible `KEYCODE_BACK` crash (`U02`):** `logcat-crash-4680.txt` captured `AlreadyBorrowedError` followed by `PoisonError` `SIGABRT`.

### Limitations / Not Overstated
- Small rate-limited JS diagnostic samples (`n=3–4`) do not establish overall rendering performance.
- UIAutomator XML size (`531,474 B` on `Home` vs `17,844 B` `Library` / `13,820 B` `More`) is **not** equivalent to DOM node count or GPU rasterization cost.
- Fewer total frames (`2,644 → 504`) is neither automatically an improvement nor a regression.
- Skia/Vulkan timing identifies *where* time is spent (`IssueDrawCommandsStart -> GpuCompleted`), **not yet** which source change caused it.
- `ui_pointerup -> ui_click` is JS event dispatch latency, **not** touch-to-visible-feedback latency.
- `window.__owNavFeedback.perf` remains unavailable via approved non-debug extraction paths.

---

## 2. Phase 7.5D.1 — P0 `U02` Back-Button Crash & Secondary JNI Poisoning

### Root Cause (Confirmed & Reproduced)
- **Live crash (`12:36:10.886`, PID `4680`, main thread `4719`):**
  `dioxus-signals-0.7.10/src/global/mod.rs:100:46: called Result::unwrap() on an Err value: AlreadyBorrowed(AlreadyBorrowedError)`
- **Exact site:** `src/features/mobile.rs:163-165` (`edition = "2021"`):
  ```rust
  if let Some(expected) = SKIP_NEXT_ROUTE_TARGET.peek().clone() {
      *SKIP_NEXT_ROUTE_TARGET.write() = None;
      ...
  }
  ```
  Under Rust edition 2021, the temporary `ReadableRef` returned by `.peek()` in an `if let` scrutinee stays alive through the entire `if let` body. Calling `.write()` inside the body panics inside `Global::write()` (`global/mod.rs:100:46`).
- **Before-fix reproduction:** Added `features::mobile::u02_tests::u02_repro_if_let_peek_clone_then_write_panics_on_real_global_signal` using the actual pinned `dioxus::prelude::*` `GlobalSignal` + `VirtualDom`. It panicked identically with `AlreadyBorrowed(AlreadyBorrowedError)` at `global/mod.rs:100:46`.

### Corrective Implementation (`df78021`)
- **`src/features/mobile.rs`:** Extracted `consume_skip_target(route: &Route) -> bool` and `handle_mobile_route_effect(route: Route)` using an explicitly block-scoped write guard:
  ```rust
  let expected = {
      let mut slot = SKIP_NEXT_ROUTE_TARGET.write();
      slot.take()
  };
  expected.is_some_and(|exp| same_mobile_page(&exp, route))
  ```
  The guard is guaranteed dropped before `same_mobile_page`, router calls, or any other signal access.
- **Related guard audit across `src/` (`if let`/`match` with `.peek()`/`.read()`):**
  - `src/features/search/page.rs:95`: tightened `if let Some(old) = task.write().take() { old.cancel(); }` to drop the `WritableRef` before `old.cancel()`.
  - `src/features/listen/dialog.rs:79`: tightened `match listen::parse_code(&input.peek())` to bind `parsed` first so `ReadableRef` drops before `join(code)` / `tried.set(true)`.
  - `src/features/player/state.rs::close_top_overlay`: verified safe (uses plain `if` boolean expressions, dropping guards before entering blocks).
  - `src/features/home/recommend.rs:100`: verified safe (pure synchronous reads, no `.write()` or `.await`).
- **After-fix regression coverage:** `u02_tests` (`3/3 PASS`) exercises `Search -> Library -> More -> Back -> Library -> Back -> Search`, repeated Back, empty history, mismatched skip target, Search query skip equivalence, rapid `A -> B -> A`, nested detail pages, overlay dismissal before history change, and bounded `MAX_MOBILE_HISTORY`.

### Secondary Mutex Poisoning & JNI `SIGABRT` Analysis
- **Live secondary abort (`12:36:14.323`, `tid 4770` `ThreadPoolForeg`):**
  `vendor/dioxus-desktop-0.7.10/src/android_sync_lock.rs:113:68: PoisonError` unwrap inside `Java_dev_dioxus_main_RustWebViewClient_handleRequest` → `panic_cannot_unwind` → `SIGABRT` killed PID `4680` (including the healthy `PlaybackActor`), restarting PID `10584`.
- **What `RUNTIME_LOCK` protects:** Unit `Mutex<()>` serializing access to the process-owned `VirtualDom` and Wry Android state across the Tao main thread and WebView JNI workers. It does **not** protect `PlaybackActor` or user persistence stores.
- **All 7 call sites audited:** `app.rs` (`handle_initialize_msg`, hot reload), `event_handlers.rs` (`apply_event`), `protocol.rs` (`index_request` — JNI `handleRequest`), `webview.rs` (`try_handle_event` — JNI `handleRequest`; `poll_vdom` Guards 1/2/3).
- **Safe fail-closed policy (`df78021`):**
  - **Never calls `into_inner()`** and never mutates potentially corrupted `VirtualDom` state after poisoning.
  - Replaced panicking `android_runtime_lock*()` `.lock().unwrap()` with `try_android_runtime_lock*()` returning `Option<...>`, backed by `lock_or_mark_poisoned()`.
  - Sets sticky `RUNTIME_LOCK_POISONED`, decrements diagnostic `WAITERS`, logs `runtime_lock_poisoned` once under `lifecycle-diagnostics`.
  - JNI handlers return HTTP `503 Service Unavailable` (`protocol.rs::index_request`) or `SynchronousEventResponse::new(false)` (`webview.rs::try_handle_event`) — zero unwind across JNI, zero `SIGABRT`.
  - Non-JNI runtime paths return early cleanly.
  - **Limitation:** Once `RUNTIME_LOCK` is poisoned, the UI stays fail-closed until OS/Activity restart rather than risking corrupted `VirtualDom` mutation; `PlaybackActor` and user data stay alive without a forced `SIGABRT`.
  - Verified: `android_sync_lock::tests::poisoned_runtime_lock_fails_closed_without_panicking_or_reusing_state` **PASS**; `verify-native-host.py` **PASS (314 files)**; provenance recorded in `docs/NATIVE_HOST_PATCHES.md`.

---

## 3. Phase 7.5D.2 — GPU Regression Source-Change Inventory (`4b86a54` → `04df9ac`)

Key commits: `da44b9e` (Phase 7.5B), `09755c5` (Phase 7.5C), `04df9ac` (Phase 7.5C closure).

| Area | Change | Confirmed Behavior | Hypothesis Status |
|---|---|---|---|
| **CSS relational selector** (`tools/tailwind.css:1139`) | Added `.ow-mobile-shell nav:has([data-nav-pending="true"]) .ow-mobile-nav-item.ow-nav-active:not([data-nav-pending="true"])` | Triggers `:has()` invalidation on the entire blurred `<nav>` (`backdrop-filter: blur(8px)`) on every `pointerup`/commit/cancel | **Fixed host-side** (replaced with direct `data-nav-has-pending` attribute) |
| **Animation fill-mode** (`tools/tailwind.css:736,475`) | Deleting duplicate line 777 (`backwards`) reverted `.ow-enter` to `both`; `.ow-reveal` also used `both` | Holds animation cascade `opacity`/`transform` on `<div class="ow-enter min-h-full">` wrapping the entire `<Outlet />` | **Fixed host-side** (restored `backwards` on `.ow-enter` and `.ow-reveal`) |
| **Wrapper lifetime** (`mobile.rs:243`, `library/page.rs:75`) | Removed `key: "{active.key()}"` from `Outlet` wrapper and `key: "{current}"` from `Library` `TabPanel` | Stops `.ow-enter` from restarting on every tab switch; explains `5.2×` fewer rendered frames (`2,644 → 504 / 462`). Dioxus Router still swaps inner route components | **Strong denominator factor**; may also change GPU clock residency & layer reuse |
| **Backdrop blur** (`tools/tailwind.css:953-1036`) | Unchanged from `R7.3K` (`header`: `blur(12px)`, `nav`/`mini`/`ow-glass`: `blur(8px)`, `ow-bd-layer`: `blur(min(..., 16px))`, `NowPlaying img`: `blur(10px)`) | Overlapping translucent surfaces over animated/scrolling content | **Unchanged from K**, but **prime A/B candidate** for absolute GPU cost |
| **Motion tokens** (`tools/tailwind.css:197-225`) | `--ow-dur-nav: 180→140ms`, `press: 110→160ms`, `page: 220→200ms`, `reveal: 180ms`, `art: 200→220ms`, `panel: 280→260ms`, `dialog: 240→200ms`, `ambient: 700ms` retained | Slightly longer press transform, shorter nav accent | Minor; test in A/B |
| **Immediate nav feedback** (`whytify-dom.js`) | Delegated `pointerdown`/`pointermove`/`pointercancel`/`pointerup`/`click` + `data-nav-press`/`data-nav-pending` + `120ms`/`1500ms` timers | Sets attributes directly on tab + `<nav>` (`color` transition inside blurred `<nav>`) | Keep feedback; measure cost in A/B |
| **Home structure** (`src/features/home/`) | Nested `.ow-enter` removed (`home/page.rs`); `DiscoverRows` + `Recommended` + `Mixes` + `GenreRows` + `TrackCards` unchanged | Renders all non-empty rows concurrently inside `<Outlet />` | Secondary optimization & renderer-PSS candidate |
| **Beneficial 7.5B optimizations** | `PREFETCH_SEEN`, `LAST_SEARCH_CACHE`, `has_track` memo, `MiniPlayerProgress`/`NowPlayingSubtitle` isolation, `scaleX` progress bars, `QueuePanel` clone removal, background `palette_net::Cache`, scoped `tab_scroll`, `S01` input ownership | All preserved untouched | Retain |
| **Minor cleanup** (`radio.rs:179`) | Skipped line 179 `Spinner {}` → `Spinner { accent: true }` | Restores consistent accent spinner | **Fixed host-side** |

### Ranked GPU Regression Hypotheses
1. **H1 — Denominator + GPU clock / rasterization shift from removing `Outlet` `key`:** Stopping `.ow-enter` restarts removed ~2,000 cheap animation frames, leaving almost exclusively heavy DOM-swap + blur frames (`489` vs `546` absolute janky frames on B) and potentially keeping GPU DVFS at a lower clock between `350 ms` taps. *Against:* Does **not** by itself explain why absolute `gpu_gt25` jumped `26 → 145 / 175` (and `0 → 28` on C) or why `ui_pointerup → ui_click` jumped `22 → 37 / 40 ms`.
2. **H2 — `nav:has([data-nav-pending="true"])` + `data-nav-pending` color transition inside blurred `nav`:** Relational `:has()` invalidation on a `backdrop-filter: blur(8px)` surface on every tap. *Fixed host-side* (`data-nav-has-pending`). Needs physical A/B confirmation.
3. **H3 — `.ow-enter` `animation-fill-mode: both` holding cascade/layer over `<Outlet />`:** Changed from `backwards` in `R7.3K` to `both` in `R7.3L`. *Fixed host-side* (`backwards`). Needs physical A/B confirmation.
4. **H4 — Overlapping `backdrop-filter: blur(8–12px)` surfaces interacting with new DOM/layer updates:** Pre-existing cost amplified when content beneath repaints. Needs isolated A/B test (blur off/reduced).
5. **H5 — Uncontrolled device state differences (`R7.3K` vs `R7.3L`):** `R7.3K` battery `100%` (`status: 5`, `30.2 °C`, brightness unknown) vs `R7.3L` battery `88→89%` (`status: 2`, `hvc:true` fast-charging, `26.9→27.9 °C`, `mBrightnessState=0.047`). Needs paired same-session A/B runs.

---

## 4. Proposed Controlled GPU A/B Experiment Architecture

Minimize rebuilds by using **one future diagnostic-only Release APK (`R7.3M`)** containing **bounded, non-persistent, compile-gated** (`#[cfg(feature = "lifecycle-diagnostics")]`) experiment flags — **zero** `eval`, **zero** exported receivers, **zero** WebView debugging, **zero** CSP weakening, **absent from ordinary Release builds**:
- **Config A (Control):** Current corrected build (`U02` + JNI poison fix + `data-nav-has-pending` + `backwards` + `radio.rs:179`).
- **Config B (Nav selector comparison):** Temporarily suppress `data-nav-pending` color transition inside blurred `nav` (keep tactile press + Rust commit).
- **Config C (Blur isolation):** Disable `backdrop-filter` on `header`, `nav`, and `mini-player` (diagnostic-only; glass aesthetic untouched in ordinary builds).
- **Config D (Entrance/reveal isolation):** Disable `.ow-enter` and `.ow-reveal` animations.
- **Config E (Wrapper lifetime comparison, only if A–D do not isolate GPU spike):** Restore `key: "{active.key()}"` on `<Outlet />` wrapper as a single-variable test.
- **Config F (Combined candidate):** Only changes individually demonstrated beneficial in A–E.

**Estimated APK builds required:**
- **1 build (`R7.3M` diagnostic Release)** if runtime feature flags are switched via the existing protected bridge/settings experiment toggle (or **2–3 minimal builds** if Config E requires compile-time route key comparison and we want to avoid adding test-only hooks into `MobileShell`). Recommendation: **1 diagnostic build (`R7.3M`) for A/B/C/D** (clean CSS root attributes only, no `eval`), plus **1 ordinary Release build** at final acceptance (and 1 optional build for E only if A–D fail to explain `gpu_gt25`).

---

## 5. Perfetto Collection Protocol (Next Authorized Physical Session — Not Run Here)

Device has `/system/bin/perfetto` available. Keep traces short (15–20 s), scoped to `com.suyashyadav21.whytify.poc` and its verified `sandboxed_process0` PID, with **no screenshots, no personal content, no raw input text**:
1. Check supported data sources read-only (`perfetto --query`) for `android.surfaceflinger.frametimeline`, `linux.ftrace` (`sched/sched_switch`, `gfx`, `view`, `power/gpu_frequency`), and `android.gpu.memory`.
2. Record a 15 s ring-buffer trace during 10 cached 4-tab cycles and separately during 30 rapid `Search ↔ Library` taps.
3. Inspect in Perfetto UI / `trace_processor`: actual vs expected FrameTimeline deadlines, RenderThread `IssueDrawCommands` vs Vulkan fence completion, WebView renderer `CrRendererMain`/`VizCompositorThread`, GPU frequency scaling (`power/gpu_frequency` if exposed), and SurfaceFlinger `present` timestamps.
4. Pair every A/B config in ABBA order with 30 s idle settle, identical battery/thermal check, same route start, same playback state (`NONE(0)`), and same refresh rate (`90.0 Hz`). Report **all** valid runs, absolute janky frames, frame counts, `pd_total`/`pd_draw`/`pd_gpu`, and `gpu_gt25`.

---

## 6. WebView Renderer Memory (`138.9 MiB` vs `<100 MiB` Target)

Secondary to `U02` and GPU regression. Likely contributors (unmeasured on-device breakdown):
- Chromium Skia/Vulkan GPU surface & glyph/atlas caches (baseline + `backdrop-filter` offscreen buffers + `ow-bd-layer`).
- Decoded artwork bitmaps kept by WebView for `Home` horizontal carousels (`TrackCards`, `DiscoverRows`, `Mixes`, `GenreRows`).
- Retained DOM subtrees & CSS stacking contexts.
- Realistic future levers (after GPU fix): cap Home initial offscreen image decoding (`loading="lazy"` / `decoding="async"` where safe), avoid duplicate overlapping `backdrop-filter` buffers, measure with Perfetto `heapprofd` / `dumpsys meminfo --local-threads` without forcing GC or degrading visible artwork.

---

## 7. R7.3M Corrective Diagnostic APK Built & Offline-Verified (`bd5fd76`)

- **Artifact:** `target/r7-evidence/r7-3m-corrective-diagnostic-apk/app-release-dev-signed.apk`
- **Source revision:** `bd5fd76` (`r7-release-hardening`; includes `df78021`, `93cb2d7`, `50b26a0`, `bd5fd76`)
- **Size / SHA-256:** **`20,193,196` bytes** (`libmain.so`: `28,155,184` B) / `0947DBA285804A0502A35E283A0BBAF10C0B1C820935E4E983B0FA08D83594FF`
- **Signing cert SHA-256:** `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a` (v2 & v3 verified; matches R7.3H–L)
- **Build:** `.\scripts\build-android.ps1 -Release -LifecycleDiagnostics` (Temurin JDK 17; **1,462.6 s** total / **1m 27s** Gradle; `lintVitalAnalyzeRelease` & `lintVitalRelease` PASS, zero exclusions; `zipalign -c 4` PASS).
- **Offline verification:** `com.suyashyadav21.whytify.poc`, `versionCode=1`, `versionName=0.3.0`, `minSdk=26`, `targetSdk=35`, `arm64-v8a`, `MainActivity launchMode=singleTask`, permissions unchanged, `R4SafGrantRevocationReceiver` absent. `libmain.so` confirmed `android_sync_lock.rs` panic site **removed** (`True` in `R7.3L` → `False` in `R7.3M`), `diag_exp`, `Diagnostic Rendering Experiment (R7.3M)`, `data-nav-has-pending`, `.ow-enter`/`.ow-reveal` `backwards`, `set_input_value`, `tab_scroll`, `R7DiagHost`/`R7DiagRust`/`R7DIAG_ACK` all `True`, and old `nav:has([data-nav-pending` **absent**. `assets/whytify-dom.js` & DEX markers all `True`.
- **Minor honest note:** `runtime_lock_poisoned` string was constant-folded away in Release because `edits.rs::host_diag` lacks a match arm for `"runtime_lock_poisoned"` (fail-closed `RUNTIME_LOCK_POISONED` behavior itself is compiled in; add the match arm in the next source pass without rebuilding `R7.3M`).
- **Diagnostic-only A–D selector:** Located in **`Settings → About`** (invisible on `Home`/`Search`/`Library`/`More`, compiled out of non-diagnostic builds via `#[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]`). Fixed enum `PerfExperiment { A=0, B=1, C=2, D=3 }`, in-memory only (resets to `A` on process start), emits `R7DIAG kind=diag_exp gen=<0..3>`, zero persistence, zero `eval`, zero arbitrary CSS, zero exported receivers.
- **Mutex poisoning recovery limitation:** `RUNTIME_LOCK` is process-lifetime; Activity recreation does **not** reset `RUNTIME_LOCK_POISONED`. Full process restart is required to rebuild `VirtualDom`. Once poisoned, `poll_vdom()` returns early (no reload loop), JNI returns HTTP `503` / `SynchronousEventResponse(false)`, and `PlaybackActor`/persistence keep running.
- **Next authorized physical session order:** (1) In-place install → (2) startup/bg-fg smoke → (3) `U02` Back check (stop if crash recurs) → (4) Config `A` baseline workloads → (5) compare vs `R7.3K`/`R7.3L` → (6) conditional paired `A/B`, `A/C`, `A/D` (screen with rapid `Search↔Library`, confirm wins with 120-tap B; Perfetto `--query` + short 15 s rapid trace + bounded longer trace only if needed) → (7) memory comparison → (8) user-assisted `S01` + playback regression.

## 8. R7.3M Physical Acceptance & Paired ABBA Results (`SM_A176B`, Android 17 / API 37, 90 Hz)

Evidence: `target/r7-evidence/r7-3m-physical-comparison/` (`comparison-summary.json`, `comparison-table.csv`, `u02-regression-matrix.txt`, `diag-exp-verification.txt`, `gfxinfo-ab-*.txt`, `gfxinfo-cached-c.txt`, `perfetto-query.txt`, `trace-rapid-a.perfetto-trace` `2,866,283 B`).
- **Environment note:** Battery `14% → 21%` AC charging (`23.9 → 28.0 °C`, `Thermal Status: 0`), `wifi_on=0`, `mobile_data=1`, `90.0 Hz`, `SETTINGS_DIFF=NONE`, `firstInstallTime` unchanged (`2026-12-15 21:15:23`), all 9 permissions preserved, `PlaybackState NONE(0)` (no autoplay). Final mode reset to **`A (0)`**, display put to sleep.
- **P0 `U02` gate: PASS (`10/10` cycles + matrix).** Exact crashing sequence `Search -> Library -> More -> Back -> Library -> Back -> Search` × 10 passed (`PID 8403` unchanged, `0` panics, `0` `AlreadyBorrowedError`, `0` `PoisonError`, `0` `SIGABRT`, `0` `ANR`).
- **Selector verification:** Default `A (0)`; cycled `A -> B -> C -> D -> A -> B` -> survived bg/fg -> reset `A (0)` (`R7DIAG kind=diag_exp`). Note: direct CSS DOM readback is unavailable without eval/WebView debug; document recreation does not yet replay `DIAG_EXP_MODE`.
- **Config `A` baseline:** `eq=1323/1323`, `tao=11824/11824 q=0`, `failures:` empty. `ui_pointerup->ui_click` improved vs `R7.3L` (`37/40 → 30.5 ms`, p95 `68/102 → 39 ms`); JS `flush_ms` `0.0 ms` (`n=4`); main PSS `239.3 / 239.6 / 197.1 MiB` (all `<260 MiB`); WV renderer `8480` PSS `136.4 MiB` (`>100 MiB`). However, **GPU regression remained on `A`:** cached 120 `96.83%` janky (`489/505`, `pd_gpu 22.60/36.11 ms`, `gpu_gt25=181`), rapid 30 `96.67%` janky (`116/120`, `pd_gpu 16.76/35.17 ms`, `gpu_gt25=26`).
- **Paired ABBA rapid screening (`30` taps each):**
  - **`A vs B` (no nav color transition):** **Inconclusive** (`gt25`: `19/21` vs `17/19`; `pd_tot`: `42.9/45.1` vs `41.9/41.6 ms`). Keep smooth nav color transition.
  - **`A vs C` (no chrome `backdrop-filter` blur): CLEAR, REPRODUCIBLE WIN.** `gt25` dropped **`18/21 → 1/0` (`-97.4%`, `39 → 1`!)**, `pd_gpu p95` dropped **`28.4/29.0 → 18.1/16.6 ms` (`-40%`)**, `p50` `42/38 → 34/34 ms`.
  - **`A vs D` (no `.ow-enter`/`.ow-reveal`):** **Inconclusive** (`gt25`: `19/29` vs `22/22`; `pd_tot`: `36.9/47.3` vs `39.9/47.5 ms`).
- **Full 120-tap Config `C` confirmation:** **`gpu_gt25` dropped `181 → 9` (`-95.0%`!)**, `gpu_p50` `22 → 13 ms`, **`gpu_p95` `4950 → 23 ms`**, `pd_gpu` **`22.60/36.11/51.79 → 12.21/23.44/25.36 ms`**. **Remaining finding:** `pd_draw` (`16→17`) stayed **`24.06 ms`** (vs `R7.3K` `10.71 ms`) and WV renderer PSS stayed **`149.4 MiB`** (higher than `A`'s `136.4 MiB`).
- **Two-part conclusion:** (1) **Proven:** Chrome `backdrop-filter: blur(8–12px)` causes **95–97%** of `>25 ms` GPU tail spikes (`181 → 9` cached, `39 → 1` rapid). (2) **Still open:** Base per-tab-swap `pd_draw` (`18–24 ms` vs `R7.3K` `10.7 ms`) & `pd_gpu` (`11–12 ms` vs `5.5 ms`) remain ~2× `R7.3K` even without chrome blur — **Config `E` (`Outlet` `key` / layer reuse) + battery/DVFS check** is the next justified hypothesis.
- **Perfetto v54.0:** Confirmed `android.surfaceflinger.frametimeline`, `android.gpu.memory`, `linux.ftrace` (`gfx,view,webview,power/gpu_frequency`). Captured `2,866,283 B` trace via stdin (`trace-rapid-a.perfetto-trace`; `/data/local/tmp` was EACCES). `trace_processor` not installed locally — trace preserved for UI inspection.
- **Deferred minor items (no edits yet):** Missing `runtime_lock_poisoned` match arm in `edits.rs::host_diag`; replay `DIAG_EXP_MODE` on document recreation; gate Kotlin/JS `diag_exp` out of ordinary Release.

## 9. Preserved Open Blockers & Requirements

All remain open until physically verified: `PERF-01` base draw/GPU time & `<10%` jank target, WV renderer PSS (`<100 MiB`), `D04`, `D06`, `D07`, `F07`, `TH01`, `L04`, Bluetooth silence, `L02`/`L03` (Phase 8), and extended freeze monitoring. Walkthrough recordings remain postponed.

## 10. Phase 7.5D.3 Update — Perfetto Analysis & `R7.3N` Build (`be877d1`)

- **`R7.3M` user-assisted functional acceptance complete (`22/22 PASS`, `0` failures):** `S01` **`Accepted` (`11/11 PASS`)**, `U02` **`Accepted` (`10/10` auto + user Back)**, Playback **`11/11 PASS`**.
- **Perfetto `trace-rapid-a.perfetto-trace` (`v60.0-94182a3dc`, Config `A` only):** Entire `23.74 ms` avg `Drawing` time is inside `WebViewFunctor::drawVk` (`19.64 ms` avg, `p95 36.03 ms`, `70/76 > 11.11 ms`) + GPU completion wait (`15.82 ms` avg). GPU spent `78.29%` idle and `62.3%` of active time at its lowest step (`208`). `pid=8403` holds `117.0 MiB` (`51.7%`) in the single `android.gpu.memory` snapshot. See [R7_RENDERING_ARCHITECTURE.md](R7_RENDERING_ARCHITECTURE.md) §9 and `target/r7-evidence/r7-3m-physical-comparison/perfetto-analysis/REPORT.md`.
- **`R7.3N` diagnostic Release APK built & offline-verified (`be877d1`):** `target/r7-evidence/r7-3n-rendering-diagnostic-apk/app-release-dev-signed.apk` (`20,197,292` B, SHA-256 `7528A984097471904E88EADB4EE9CDD57DD2B1B89C3ABB26B446B15E6C73827B`, cert `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`, Release lint PASS, `zipalign -c -p 4` PASS). Includes `A/C/E/E+C/H`, opaque hybrid glass `H` with Chromium `<111` fallbacks, race-free `replayDomState`, `runtime_lock_poisoned` arm, compiled `#ow-main` `11rem` bottom padding, and strict Release gating.

## 11. `R7.3N` Physical Investigation Complete (`SM_A176B`, `90 Hz`)

- **`A vs E` & `C vs E+C`:** Keyed `Outlet` (`E`/`E+C`) gave **no meaningful benefit** (`E+C` slightly worse than `C`: `gt25 17 vs 12`, `pd_gpu 13.3–15.1 vs 12.5–12.8 ms`). Keep **unkeyed `Outlet`**.
- **`C vs H` & 120-tap confirmation:** Opaque hybrid glass **`H`** matched/beat plain `C` (`p50=36/p95=61`, `gpu_p50=13/p95=23`, `gt25=17–18` vs `A` `186`, `pd_tot 38.0–38.9/63.1–69.5` vs `C 39.1/81.6`). Comparative Perfetto `A/E/H` (`sched_switch` + `process_stats`): `H` cut GPU wait `gt25` **`16 → 1` (`-93.8%`)**, avg `16.91 → 11.61 ms`, `PrevHwcFrameMissed` `0.40 → 0.20`, while idling more (`81.16%`).
- **Low-power gap noted:** `tools/tailwind.css:959` only disables blur on `.ow-glass`, not `.ow-mobile-header`/`.ow-mobile-nav-bottom`/`.ow-mobile-mini`.
- **Recommended candidate:** **`H` (pending user visual acceptance)**. Final mode reset to `A (0)`; `SETTINGS_DIFF=NONE`; `FINAL_ERROR_LINES=0`. See [R7_RENDERING_ARCHITECTURE.md](R7_RENDERING_ARCHITECTURE.md) §10.
