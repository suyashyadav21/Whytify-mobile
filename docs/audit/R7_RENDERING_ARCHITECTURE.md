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

## 8. Planned `R7.3N` Physical Comparison Protocol (Awaiting Build Approval)

1. Paired rapid `30`-tap `Search ↔ Library` screening across `A`, `C`, `E`, `E+C`, `H` (ABBA ordering, settle after any `E`/`E+C` switch).
2. Confirm top candidates on full `120`-tap cached 4-tab workload + memory snapshot (main & renderer PSS).
3. Keep charging/battery/temp/refresh (`90 Hz`) comparable; separate traced vs untraced runs; record total frames, absolute janky frames, jank %, workload duration, `pd_total`, `pd_draw`, `pd_gpu`, and `gt25`.
