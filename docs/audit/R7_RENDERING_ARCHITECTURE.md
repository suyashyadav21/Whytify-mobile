# Whytify Mobile — Rendering Architecture & Phase 7.5D.3 Investigation

Date: 2026-12-28
Branch: `r7-release-hardening`
Reference builds: `R7.3K-Baseline` (`4b86a54`), `R7.3L` (`04df9ac`), `R7.3M` (`bd5fd76` — installed, Config `A`).
**No APK built and no ADB commands run in Phase 7.5D.3.**

---

## 1. Accepted R7.3M Functional Baseline (`22/22 PASS`, Zero Failures)

- **`S01` (`Accepted` on `R7.3M`, `11/11 PASS`):** Exact typing (`Hello`, `Yellow`, `This`) with zero duplication, immediate `X` clear, `X` hides & suggestions return, keyboard-open clear, pending-search clear, immediate re-typing, repeated clear & suggestion, backspace & caret movement, navigate away & return.
- **`U02` (`Accepted`, `10/10` automated + user-assisted):** Exact `Search -> Library -> More -> Back -> Library -> Back -> Search` × 10 with zero panics, zero `AlreadyBorrowedError`/`PoisonError`/`SIGABRT`/`ANR`, unchanged `PID 8403`, plus user-confirmed Android Back & header Back.
- **Playback & Reliability (`11/11 PASS`):** Normal playback, play/pause, next/prev, 4-tab nav during playback, mini-player swipe gestures, artwork loading, smooth dynamic Cover accent changes, screen-off continuation, natural next-track advance while locked, post-unlock responsiveness, Back. *(Intermittent freezes and Bluetooth silence remain open; not claimed permanently resolved.)*

---

## 2. Perfetto Evidence Status (`trace-rapid-a.perfetto-trace`)

- **File:** `target/r7-evidence/r7-3m-physical-comparison/trace-rapid-a.perfetto-trace` (`2,866,283` B, Config `A` only, 10 s rapid `Search ↔ Library`).
- **Configured data sources:** `android.surfaceflinger.frametimeline`, `android.gpu.memory`, `linux.ftrace` (`gfx`, `view`, `webview`, `power/gpu_frequency`).
- **Local tool status (blocker):** Neither `trace_processor` / `trace_processor_shell` nor Python `perfetto` / `google.protobuf` is installed locally.
- **Required official tool:** `trace_processor_shell` (official Perfetto prebuilt binary from `https://get.perfetto.dev/trace_processor` or local Perfetto UI `https://ui.perfetto.dev`). **Not downloaded or uploaded — awaiting explicit user approval.**
- **Scope constraint:** Trace covers Config `A` only; it cannot provide a causal A/C comparison.

---

## 3. Remaining Draw-Time Regression (`pd_draw 18–24 ms` vs `R7.3K 10.7 ms`)

- **Confirmed blur contribution:** Config `C` (disabling `backdrop-filter` on header, bottom nav, mini-player) cut `>25 ms` GPU tail spikes by **95–97%** (`181 → 9` cached, `39 → 1` rapid ABBA) and `gpu_p95` from `4950 → 23 ms`. **Blur is a major tail contributor, NOT the sole cause** — `pd_draw` (`IssueDrawCommandsStart -> SwapBuffers`) remained `19.3–24.1 ms` (`10.7 ms` in `R7.3K`) and `pd_gpu` remained `11.3–12.2 ms` (`5.5 ms` in `R7.3K`).
- **Exact source deltas (`4b86a54` → `bd5fd76`) ranked by evidence:**
  1. **`Outlet` wrapper `key` removal (`src/features/mobile.rs:243`):** Stopped `.ow-enter` from restarting on every tab switch (`2,644 → 505` frames). Strongest untested structural candidate for layer reuse & GPU DVFS boost residency. *Prepared as Config `E` & `E+C`.*
  2. **Environment / charging / DVFS differences:** `R7.3K` ran at `100%` battery (`status: 5`, `30.2 °C`) vs `R7.3M` at `14%→21%` AC (`23.9→28.0 °C`, `wifi_on=0`, `mobile_data=1`). Must be matched during `R7.3N` testing.
  3. **`Library` `TabPanel` `key` removal (`src/features/library/page.rs:75`):** Only affects Library sub-tabs (not `Search↔Library` unless Library remounts sub-tabs).
  4. **Unchanged chrome blur & `ow-bd-layer` (`tools/tailwind.css:953-1036`):** Already confirmed as the primary `>25 ms` tail spike driver; `ow-bd-layer` ambient blur remains intact.
  5. **Motion tokens & selectors (`data-nav-has-pending`, `backwards` fill-mode, `B`/`D`):** `B` and `D` were inconclusive in ABBA screening — preserve transitions/animations without claiming zero rendering cost.

---

## 4. Next-Build Diagnostic Experiment Matrix (`R7.3N`, Single Diagnostic APK)

Fixed enum `PerfExperiment` (`src/lifecycle_diagnostics.rs`, in-memory only, resets to `A = 0` on fresh process start, selectable inside `Settings → About` only when `lifecycle-diagnostics` is enabled):

- **`A` (`0`, default):** Unkeyed `Outlet`, original chrome `backdrop-filter: blur(8–12px)`.
- **`C` (`1`):** Unkeyed `Outlet`, chrome `backdrop-filter: none` (existing translucent backgrounds).
- **`E` (`2`):** Restored keyed `Outlet` (`key: active.key()`), original chrome blur. Preserves `U02`, `S01`, `LAST_SEARCH_CACHE`, `PREFETCH_SEEN`, signal isolation, `palette_net`, authoritative history, scroll `st.seq`.
- **`E+C` (`3`):** Restored keyed `Outlet` + chrome `backdrop-filter: none` (isolates interaction between wrapper lifetime and blur).
- **`H` (`4`):** Refined **hybrid glass chrome** (unkeyed `Outlet`, **zero live `backdrop-filter`** on `.ow-mobile-header`, `.ow-mobile-nav-bottom`, `.ow-mobile-mini`): theme-token `color-mix` tinted translucent fills with `--ow-bg` / `--ow-surface` / `--ow-surface-2` + `--ow-accent`, subtle top sheen, thin `--ow-border` hairline edges, and tighter `0 4px 12px` mini-player shadow. Works cleanly across **Gece dark**, **Kağıt light**, **System**, fixed/custom accents, and **dynamic `700 ms` Cover crossfade**. Zero canvas, zero regenerated bitmaps, zero `will-change`.

*(Switching between unkeyed `A/C/H` and keyed `E/E+C` remounts the `Outlet` wrapper once; exclude that transition and settle cleanly before measuring.)*

---

## 5. Diagnostic Replay & Ordinary-Release Isolation

- **Document-recreation replay fixed:**
  - Kotlin `WhytifyAudioBridge.kt` stores validated `diagExpPayload` (`mode in 0..4`, integer only, in-memory only, separate from `appearance`) and replays it inside `onActivityResumed` and `restoreAppearance` (origin-checked against `dioxus.index.html`).
  - Rust `MobileShell` runs `use_hook(replay_diag_experiment)` so newly mounted documents receive the authoritative `DIAG_EXP_MODE`.
- **Ordinary Release build-time gating:**
  - Rust: `PerfExperiment`, `DIAG_EXP_SIGNAL`, `Update::DiagExp`, and `DiagExperimentCard` are gated behind `#[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]`.
  - Kotlin: `domDiagOps: Set<String> = emptySet() // R7DIAG_DOM_OPS` (`diag_exp` removed from always-on `domEphemeralOps`). `scripts/build-android.ps1` injects `setOf("diag_exp")` **only** when `-LifecycleDiagnostics` is set.
  - JS: `case 'diag_exp':` is wrapped in `/* R7DIAG_EXP_START */ ... /* R7DIAG_EXP_END */`; `scripts/build-android.ps1` strips that block on non-diagnostic builds and throws if `diag_exp` or `ow-diag-exp` remains.
  - Ordinary Release APK offline inspection remains required during final Phase 8 acceptance.

---

## 6. Minor Fixes Implemented

- **`edits.rs::host_diag` (`vendor/dioxus-desktop-0.7.10/src/edits.rs`):** Added explicit `"runtime_lock_poisoned"` failure match arm so Release builds emit the bounded once-per-process poison event rather than folding it away. Fail-closed semantics unchanged (no `into_inner()`, full process restart required).
- **Shared scroll container padding (`src/features/mobile.rs:252`):** Increased `#ow-main` bottom padding when `has_track` from `pb-40` to `pb-[calc(11rem+env(safe-area-inset-bottom,0px))]` so `Settings → About` and final items clear the floating mini-player cleanly.

---

## 7. WebView Renderer Memory Investigation (`136.4–149.4 MiB` vs `<100 MiB`)

- **Confirmed source behavior (`src/ui/media.rs`):** `Cover` already sets `loading="lazy"` and `decoding="async"` with fixed aspect ratios and single fallback URL handling.
- **Unmeasured contributors:** Chromium Skia/Vulkan GPU texture/glyph/atlas caches, decoded bitmaps kept by WebView for `Home` horizontal carousels, `ow-bd-layer` ambient blur buffer, and baseline Chromium sandboxed renderer overhead (~60–90 MiB typical on Android 17).
- **Key observation:** Config `C` (`149.4 MiB`) did **not** lower renderer PSS below `A` (`136.4 MiB`) or `R7.3K` (`136.7 MiB`), ruling out chrome `backdrop-filter` buffers as the dominant PSS driver.
- **Next step:** Do **not** silently lower the `<100 MiB` target, force GC, or degrade artwork quality. Measure per-category WebView memory via Perfetto (`android.gpu.memory` / `trace_processor` once approved) before deciding whether `<100 MiB` is achievable or should be formally revised.

---

## 8. Planned `R7.3N` Physical Comparison Protocol (Awaiting Install Approval)

1. Startup, lifecycle, short `U02` regression, mode mapping/reset (`A/C/E/E+C/H`), bg/fg replay, and `#ow-main` Settings bottom padding check on one installed `R7.3N` APK.
2. Paired rapid `30`-tap `Search ↔ Library` screening (ABBA order, exclude mode-switch remounts & settling):
   - **`A vs E`:** Wrapper lifetime with original chrome blur.
   - **`C vs E+C`:** Wrapper lifetime without chrome blur.
   - **`C vs H`:** Hybrid glass cost relative to plain translucent chrome.
3. Confirm promising configurations on the full `120`-tap cached 4-tab workload + main/renderer PSS snapshot. Retain `A`/`C` runs only as needed for comparability.
4. Keep charging/battery/temp/refresh (`90 Hz`) comparable without forcing device settings. Record duration, total frames, absolute janky frames, jank %, frame completion p50/p95, draw issue p50/p95, GPU completion p50/p95, `gt25`, main/renderer PSS, CPU/GPU freq, thermal, battery, and refresh rate.
5. Capture comparable `A` and winning-configuration Perfetto traces (separately from untraced benchmark runs).

---

## 9. Offline Perfetto Analysis & `R7.3N` Consolidated Build (`be877d1`)

### Perfetto Analysis Complete (`trace-rapid-a.perfetto-trace`, Config `A` Only)
- **Tool:** Official Perfetto `trace_processor_shell.exe` **`v60.0-94182a3dc`** (RPC API `14`, `16,110,080` B, SHA-256 `3227674c9abb7338a6e2480dc887b09bb0d9dc8fd7a4ec840c8684e747327f4e`, manifest-matched; stored in gitignored `target/r7-tools/perfetto/`). Full SQL & report: `target/r7-evidence/r7-3m-physical-comparison/perfetto-analysis/REPORT.md`.
- **FrameTimeline (`pid=8403`, `90 Hz` / `11.11 ms` budget):** `n=79`, `min=14.21 ms`, `p50=27.36 ms`, `p95=42.91 ms`, `max=49.84 ms`; **`79/79` missed `90 Hz`**, `77/79 > 16.67 ms`, `49/79 > 25 ms`.
- **Exact bottleneck:** RenderThread `tid=8424` `Drawing` avg `23.74 ms` -> `flush commands` `22.16 ms` -> `Vulkan finish frame` `22.14 ms` -> `skgpu::ganesh::OpsTask::onExecute` `19.91 ms` -> **`WebViewFunctor::drawVk` `n=76`, `min=7.77 ms`, `p50=17.82 ms`, `avg=19.64 ms`, `p95=36.03 ms`, `max=37.70 ms` (`gt_25ms=14`)** + `waiting for GPU completion` (`tid=19571`, `n=75`, `p50=17.45 ms`, `avg=15.82 ms`, `p95=28.24 ms`). Main thread `draw-VRI` is only `1.77 ms` avg; SurfaceFlinger `DrawLayer` `0.33 ms` avg; `FenceMerger` `0.10 ms` avg.
- **GPU DVFS & composition:** `gpufreq` (`614` samples, kernel label `kHz`, Exynos MHz step values `0..611`): **`78.29%` idle (`0`)**, **`13.51%` at `208` (`62.3%` of active time)**, `3.31%` at `611`. `PrevFrameMissed` `45/84` (`PrevHwcFrameMissed` `42/84`, `PrevGpuFrameMissed` `3/84`); `hasClientComposition` `3/83`.
- **GPU Memory (`android.gpu.memory`, single snapshot):** Device total `237,264,896` B (`226.3 MiB`); **`pid=8403` `122,683,392` B (`117.0 MiB`, `51.7%`)**; `mem.gralloc.buffers` `26–40` (avg `33.9`); `HWUI All Memory` `0`. Distinct from WebView renderer PSS (`136.4 MiB` on `8480`).
- **Limits:** Config `A` only; `sched_slice=0`, `thread_state=0`, `gpu_slice=0`; `process.name` null (`linux.process_stats` off); `8480` absent; `frame_timeline_event_parser_errors=60`.

### Closure Fixes Committed (`be877d1`)
1. **Hybrid glass `H` (`whytify-dom.js`):** Replaced translucent 5–8% `--ow-surface`/`--ow-surface-2` with opaque `--ow-glass-solid`/`--ow-glass`/`--ow-bg` and added non-`color-mix()` fallback declarations for Chromium `<111` (`minSdk 26`).
2. **Kotlin replay ordering (`WhytifyAudioBridge.kt`):** Extracted `replayDomState(activity)` / `evalTrustedDom(...)` so `onActivityResumed` and `restoreAppearance` read `appearance` and `diagExpPayload` at execution time on `mainHandler`, eliminating stale pre-read overwrite races.
3. **CSS rebuild (`assets/main.css`):** Rebuilt via `npm run css` (`203 ms`) so `pb-[calc(11rem+env(safe-area-inset-bottom,0px))]` is actually packaged inside the APK.
4. **Marker fail-safe (`scripts/build-android.ps1`) & single signal (`about.rs`):** Enforced exact count `== 1` for `R7DIAG_EXP_START`/`R7DIAG_EXP_END` when stripping ordinary builds; removed duplicate local signal in `DiagExperimentCard`.

### `R7.3N` Consolidated Diagnostic Release APK
- **Path:** `target/r7-evidence/r7-3n-rendering-diagnostic-apk/app-release-dev-signed.apk`
- **Source commit:** `be877d1` (`r7-release-hardening`; Temurin JDK 17, `-Release -LifecycleDiagnostics`)
- **Size / SHA-256:** **`20,197,292` B** / `7528A984097471904E88EADB4EE9CDD57DD2B1B89C3ABB26B446B15E6C73827B`
- **Signing cert SHA-256:** `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a` (v2/v3 verified; matches R7.3H–M)
- **Build / Gradle / Lint:** `1,501.8 s` total (`25m 02s`), Gradle `4m 44s`, `lintVitalAnalyzeRelease` / `lintVitalReportRelease` / `lintVitalRelease` PASS (zero exclusions), `zipalign -c -p 4` PASS.
- **Offline verification:** `com.suyashyadav21.whytify.poc`, `versionCode=1`, `versionName=0.3.0`, `minSdk=26`, `targetSdk=35`, `arm64-v8a`, `singleTask`, permissions unchanged, exported components unchanged (`MainActivity`, `WhytifyMediaService`, `ProfileInstallReceiver`). `libmain.so` verified: all 5 `R7.3N` labels, `diag_exp`, `runtime_lock_poisoned`, `data-nav-has-pending`, `set_input_value`, `tab_scroll`, `R7DiagHost`/`R7DiagRust`/`R7DIAG_ACK`, and `padding-bottom:calc(11rem + env(safe-area-inset-bottom,0px))` PRESENT; `android_sync_lock.rs`, `R7.3M` label, `nav:has([data-nav-pending`, `R4SafGrantRevocationReceiver` ABSENT. `whytify-dom.js` & DEX markers verified (`TEST_RECREATE`, `TEST_HOST_STATS`, `TEST_DROP_SESSION`, `R4SafGrantRevocationReceiver` ABSENT). *(Offline checks do not substitute for physical behavioral verification.)*

---

## 10. `R7.3N` Physical Investigation Results (`SM_A176B`, Android 17 / API 37, `90 Hz`)

Evidence: `target/r7-evidence/r7-3n-physical-comparison/` (`comparison-summary.json`, `comparison-table.csv`, `perfetto-analysis/REPORT.md`). Installed in-place (`firstInstallTime` unchanged, 8 granted perms preserved, cold launch `509 ms`, `PID 22976`, WV renderer `23041`, `SETTINGS_DIFF=NONE`, final mode reset to `A (0)`, display asleep). Env: `47→57%` AC (`24.6→29.4 °C`, `AP 28.1→36.7 °C`, `Thermal Status: 0`, `wifi_on=0`, `mobile_data=1`, `MiniPlayer` visible / paused restored queue).
- **Gate & UI checks:** `U02` `3/3 PASS` (`PID 22976` unchanged, 0 app errors, overlay Back dismiss PASS); modes `0/1/2/3/4/0` & bg/fg retention on `H (4)` verified (`diag-exp-verification.txt`); `#ow-main` `11rem` bottom padding clears MiniPlayer by **`~222 px`** (`1668` vs `1890`). WebView-only recreation replay & direct CSS readback remain unavailable/pending.
- **Paired ABBA rapid `30`-tap screening (`Search ↔ Library`):**
  - `A vs E` (blur ON): `A` `gt25=46/45`, `pd_tot 51.29/52.16`, `pd_draw 20.90/21.34`, `pd_gpu 20.52/20.60`; `E` `gt25=39/41`, `pd_tot 49.83/50.44`, `pd_draw 21.77/21.41`, `pd_gpu 18.27/20.25`. **No meaningful improvement from keyed `Outlet`.**
  - `C vs E+C` (blur OFF): `C` `gt25=7/5`, `pd_gpu 12.54/12.76`; `E+C` `gt25=7/10`, `pd_gpu 13.30/15.10`. **Unkeyed `Outlet` is better.**
  - `C vs H` (blur OFF): `C` `gt25=9/8`, `pd_gpu 12.55/12.56`; **`H` `gt25=6/5`, `pd_gpu 12.22/12.18`, `pd_tot 43.12/43.46`**. **Opaque hybrid glass `H` is zero extra cost — slightly faster than `C`!**
- **120-tap cached confirmation (`~2.0` edit batches/tap):**
  - `1_A`: `p50=44/p95=77`, `gpu_p50=20/p95=4950`, `gt25=186`, `pd_tot 44.91/78.28`, `pd_gpu 18.33/34.88`, `main 227.2 / wv 134.8 MiB`.
  - `2_H` / `4_H`: **`p50=36/p95=61`**, **`gpu_p50=13/p95=23`**, **`gt25=17/18` (`-90.3–90.9%`)**, `pd_tot 38.89/69.53` & **`38.03/63.13`**, `pd_gpu 13.21/23.99` & **`12.43/21.57`**, `main 237.1/230.5` (settled **`201.6 MiB`** `<260 MiB` PASS), `wv 175.2` (transient) → **`132.6`** (settled **`131.0 MiB`** `>100 MiB`).
  - `3_C`: `p50=36/p95=61`, `gpu_p50=13/p95=23`, `gt25=18`, `pd_tot 39.05/81.59`, `pd_gpu 12.92/22.25`, `main 236.0 / wv 130.9 MiB`.
- **Comparative Perfetto (`v60.0`, `A/E/H`, 10 s rapid, `sched_switch` + `process_stats` captured):** `H` cut `WebViewFunctor::drawVk` `gt25` `20 → 10` (`avg 20.78 → 17.23 ms`), `waiting_for_gpu_completion` `avg 16.91 → 11.61 ms` (`p95 29.75 → 19.70 ms`, **`gt25: 16 → 1` `-93.8%`!**), `PrevHwcFrameMissed` `0.40 → 0.20`, and idled more (`81.16%` vs `79.02%`; `65.47%` active at `208`). `E` spent more peak GPU time (`15.26%` at `611`) with zero `drawVk` gain. `tools/tailwind.css:959` only removes blur on `.ow-glass`, **not** `.ow-mobile-header`/`.ow-mobile-nav-bottom`/`.ow-mobile-mini` even in `data-low-power`.
- **Adopted permanently in Phase 7.6 (`P76-01`/`P76-02`):** User accepted **`R7.3N` Config `H` (`21/21 PASS`: visual `8/8`, perceived `6/6`, functional `7/7`)**. Opaque Hybrid Glass `H` rules now live directly in `tools/tailwind.css` (zero live chrome `backdrop-filter` across normal, Low Power, and reduced-motion modes); temporary `A/C/E/E+C/H` experiment controls were removed while retaining core lifecycle diagnostics. See [R7_PHASE_7_6_IMPLEMENTATION.md](R7_PHASE_7_6_IMPLEMENTATION.md). `>90%` 90 Hz jank and `~131 MiB` WV renderer PSS remain open.
