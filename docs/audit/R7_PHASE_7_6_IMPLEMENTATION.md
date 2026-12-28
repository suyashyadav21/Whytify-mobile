# Whytify Mobile — Phase 7.6 Implementation Record

Date: 2026-12-29
Branch: `r7-release-hardening`
Baseline HEAD: `b8985da` (`R7.3N` physical investigation complete; `R7.3N` Config `H` accepted **`21/21 PASS`**: visual `8/8`, perceived responsiveness `6/6`, functional regression `7/7`; `R7.3M` `22/22 PASS` preserved).

**Scope:** `P76-01` through `P76-08` (source-level + host verification only; **no APK build, no ADB, no device access**).

> **Closure update (2026-12-29):** See [R7_PHASE_7_7_RELIABILITY_CLOSURE.md](R7_PHASE_7_7_RELIABILITY_CLOSURE.md) for the subsequent `A1`–`A4` closure fixes (notably removing `ow-glass` from `MiniPlayer` + explicit `(0,2,0)` `backdrop-filter: none` override, `NavIntent` + rapid-tap coalescing, gesture-specific click suppression + multi-touch/keyboard safety, and bounded `quick_access.rs` `stats_by_id` + synthetic `100`/`1k`/`10k` benchmark).

## Work Items

- **`P76-01` Permanent Hybrid Glass `H`:** Move accepted opaque `H` styling (`--ow-bg`, `--ow-glass-solid`, `--ow-glass`, `--ow-accent`, `--ow-border`, Chromium `<111` fallbacks, tighter `0 4px 12px` mini-player shadow, zero live `backdrop-filter`) into `tools/tailwind.css` for `.ow-mobile-header`, `.ow-mobile-nav-bottom`, and `.ow-mobile-mini`. Retain unkeyed/stable `Outlet`. Remove temporary `A/C/E/E+C/H` diagnostic controls across Rust, Kotlin, JS, `build-android.ps1`, and tests while retaining general lifecycle diagnostics, `Service.dump()`, counters, watchdogs, and fail-closed `RUNTIME_LOCK`.
- **`P76-02` Low Power mode chrome:** Permanent `H` keeps mobile chrome blur-free under normal, Low Power, and reduced-motion modes without degrading artwork or adding settings.
- **`P76-03` Now Playing artwork swipe gestures:** Reuse shared gesture classifier (`SwipeGesture`) with horizontal drag follow (`--ow-np-art-x`), `touch-action: pan-y`, pointer capture, axis locking, cancel/mid-gesture-track-change rejection, click suppression, single playback command per completed swipe, reduced-motion/Low Power respect, zero persistent `will-change`.
- **`P76-04` Album/single navigation from Now Playing artwork:** Prefer authoritative provider-aware `track.album.id`; validate non-local/non-radio/non-podcast; bounded async resolution on tap when missing (strict exact `track.id` match + monotonic request token); non-disruptive unavailable toast when unresolved; closes `FULLSCREEN` overlay and pushes `Route::Album` without interrupting playback.
- **`P76-05` Artist navigation from Now Playing artist name:** Multi-artist-aware inline buttons preserving `"A, B"` display; authoritative `artist.id` preferred; bounded exact-name async lookup on tap when missing; closes `FULLSCREEN` overlay and pushes `Route::Artist` without interrupting playback.
- **`P76-06` Playlist import provider icon alignment:** Dedicated `.ow-import-source-tile` overriding mobile `.ow-tile { height: 76px }`; clean 2×2 equal-height grid with `48×48` optical icon containers, preserved aspect ratios, centered labels, and 200% text-scale growth.
- **`P76-07` Personalized six-card Home quick-access grid:** Immediately below Home heading and above `Recommended for you`. Slot 1 pinned to `Liked Songs`. Slots 2–6 ranked locally from `lib.history` + `lib.track_stats` with deterministic recency-weighted logarithmic frequency scoring, provider-aware canonical dedupe, and sparse fallback from saved non-empty playlists and liked songs. Zero fabricated attribution, zero network, zero new storage format, zero recomputation on position ticks.
- **`P76-08` Regression protection & verification:** Inline Rust unit tests + CSS/JS contract tests + `npm run css` + `node --test scripts/test-dom.cjs` (`9/9`) + `verify-native-host.py` (`314` files) + `cargo fmt --check` + `git diff --check` + `cargo test` (`531 passed; 0 failed; 7 ignored` across `538` tests prior to Clippy-only refactor; `10/10` targeted Phase 7.6 tests re-run after) + `cargo clippy -p whytify --all-targets -- -D warnings` + Android ARM64 `cargo check` (default & `lifecycle-diagnostics`).

## Detailed Architecture & Decisions

### 1. Permanent Hybrid Glass `H` & Low Power (`tools/tailwind.css`)
- Moved accepted `R7.3N` Config `H` rules into `.ow-mobile-header`, `.ow-mobile-nav-bottom`, and `.ow-mobile-mini` with non-`color-mix()` fallbacks (`--ow-bg` / `--ow-glass` / `--ow-border`), opaque `--ow-glass-solid` / `--ow-bg` accent-sheen gradients, hairline borders, and `box-shadow: 0 4px 12px rgba(0, 0, 0, .18)` on the mini-player.
- **Zero live `backdrop-filter`** across normal, Low Power, and reduced-motion modes. Desktop styles untouched. Unkeyed/stable `Outlet` retained.
- `:root[data-low-power] .ow-mobile-shell .ow-glass` remains intact. `700 ms` Cover crossfade, ambient artwork backdrop, navigation feedback, loading/reveal animations, and `#ow-main` `pb-[calc(11rem+env(safe-area-inset-bottom,0px))]` are all preserved.

### 2. Removed Experiment Code vs Retained Diagnostics
- Removed `PerfExperiment`, `DIAG_EXP_MODE`, `DIAG_EXP_SIGNAL`, `experiment_mode`, `set_experiment_mode`, `replay_experiment_mode`, `reset_experiment_mode`, `outlet_wrapper_key`, `replay_diag_experiment`, `DiagExperimentCard`, `Update::DiagExp`, `case 'diag_exp':`, `diagExpPayload`, `domDiagOps`, and `R7DIAG_EXP_START`/`END` build markers.
- Retained all general lifecycle diagnostics (`R7DiagRust`, `R7DiagNative`, `R7DiagWeb`, `R7DiagHost`, `Service.dump()`, watchdogs, counters, `runtime_lock_poisoned`, fail-closed `RUNTIME_LOCK`, and `replayDomState` for `appearance`).

### 3. Now Playing Artwork Swipe & Metadata Navigation (`src/features/player/mobile.rs`, `nav_meta.rs`)
- **Gesture flow:** Reuses `crate::features::mobile::{finish_mini_gesture, MiniGesture}`. Stores `(pointer_id, x, y)` + `start_track_id`. Uses `touch-action: pan-y`, pointer capture (`Update::Capture`), axis locking (`dx/dy >= 10 px`, ratio `1.25`, commit `>= 50 px`), mid-gesture track-change cancellation, vertical scroll passthrough (never expands or skips), `500 ms` click suppression on non-tap, and compositor-only `--ow-np-art-x` transform (disabled under reduced-motion / Low Power / `[data-no-motion]`).
- **Release (`P76-04`) & Artist (`P76-05`):** Prefers authoritative provider-aware YouTube IDs (`!is_local && !is_non_music_id && route_id == Some(ProviderId::YouTube)`). On missing IDs, triggers bounded tap-only async search (`SearchKind::Track` requiring exact `track.id` match; `SearchKind::Artist` requiring unique case-insensitive exact name match), gated by monotonic `ACTIVE_NP_NAV_REQ` + current track ID match. Closes `FULLSCREEN` overlay and pushes `Route::Album`/`Route::Artist` without interrupting playback, queue, position, effects, or MiniPlayer. Shows non-disruptive toast if unavailable. Multi-artist strings preserve `"A, B"` formatting with individual buttons.

### 4. Playlist Import Provider Icon Alignment (`src/features/import/link_step.rs`)
- Replaced crushed `.ow-tile { height: 76px }` with dedicated `.ow-import-source-tile` (`height: auto; min-height: 116px; padding: 16px 12px; border-radius: 14px`) in a 2×2 `items-stretch` grid. Each `BrandLogo` (`size: 44`) sits inside a `48×48` centered container preserving exact aspect ratio and brand colors, with wrapped centered labels supporting 200% font scale.

### 5. Personalized Six-Card Home Quick-Access Grid (`src/features/home/quick_access.rs`, `page.rs`)
- Placed immediately below `Home` heading and above `Recommended for you`.
- Slot 1 permanently pinned to `Liked Songs` (`Route::Library { tab: "liked" }`).
- Slots 2–6 ranked locally from `lib.history` (bounded `HISTORY_CAP = 200`, skips accidental `plays == 0 && skips > 0`) + `lib.track_stats`:
  - `total_plays = sum(plays across distinct tracks)`, `last_played_ms = max(ts)`.
  - `age_days = max(0, now_ms - last_played_ms) / 86_400_000.0`.
  - `recency = 1.0 / (1.0 + age_days / 14.0)`, `freq = 1.0 + ln(total_plays.max(1))`.
  - `score = freq * (0.45 + 0.55 * recency)`.
  - Deterministic tie-breaking: `score DESC`, `last_played_ms DESC`, `total_plays DESC`, `key ASC`.
- Provider-aware canonical keys (`youtube:artist:<id>`, `youtube:album:<id>`, `playlist:<id>`). Playlist attribution is **never fabricated** from history.
- Sparse fallback: saved non-empty user playlists (`updated_ms DESC, id ASC`), then valid liked-song artists/albums newest-first; fewer than 6 cards shown if insufficient valid items.
- Memoized on `library_signature(&lib)` (never recomputed on 4 Hz position ticks). Zero network requests, zero new storage format, full backup/restore compatibility. Labels vertically centered.

## Known Limitations & Physical Acceptance Checklist (Next Consolidated APK)

- Host tests cannot verify GPU frame pacing, `>90%` 90 Hz jank floor, touch-to-visible latency, WebView renderer PSS (`131.0 MiB` vs `<100 MiB`), or visual appearance.
- **Unverified physical checks for next APK:**
  1. Permanent `H` appearance across Gece, Kağıt, System, preset/custom accents, dynamic Cover crossfade, and Low Power mode.
  2. Now Playing artwork left/right swipe, cancel, vertical scroll, tap-to-release, artist-name tap (single & multi-artist), local/radio unavailable toast, playback/queue continuity, and Back navigation.
  3. `More → Bring a playlist` 2×2 icon alignment across themes, narrow screens, and 200% text scale.
  4. Home 6-card quick-access grid layout, vertically centered labels, pinned Liked Songs, personalized ranking after listening, sparse fallback, and no autoplay.
  5. Core regression: `S01` typing & `X` clear, `U02` Back sequence, playback/screen-off/post-unlock controls, `#ow-main` Settings padding, and `Service.dump()` health.

## Remaining Release Blockers (Unchanged / Still Open)

`PERF-01` quantitative 90 Hz jank target, WebView renderer PSS (`<100 MiB`), `D04` partial wipe recovery, `D06` durable completion acknowledgement, `D07` physical SAF acceptance, `F07`, `TH01`, `L04`, intermittent UI freeze monitoring, Bluetooth silence investigation, `L02`/`L03` Phase 8 verification, ordinary Release APK offline verification, Android compatibility verification, final visual walkthrough, and production signing/migration.
