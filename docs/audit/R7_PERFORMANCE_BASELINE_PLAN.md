# Whytify Mobile — Phase 7.5A Performance Baseline & Motion Architecture Audit

Status: **7.5A complete (audit & measurement plan only; no optimization or motion code implemented).**
Baseline source: `d652729` (branch `r7-release-hardening`, Phases 0–7 host-verified; R7.3J installed on `SM_A176B`).
Reference video names (user-supplied; **files not accessible in workspace**, not claimed as inspected):
- Spotify interaction quality reference: `WhatsApp Video 2026-12-26 at 08.48.06.mp4`
- Current Whytify recording: `WhatsApp Video 2026-12-26 at 08.49.06.mp4`

Preserves Whytify branding, dynamic artwork theming (`Cover`), ambient backgrounds, playback reliability, and all Phase 0–7 guarantees.

---

## 1. Phase 7.5 Subphase Structure

- **7.5A** — Performance baseline and motion architecture audit *(this document; authorized now)*.
- **7.5B** — Actual performance optimization (remove unnecessary remounts, decouple high-frequency signal subscriptions, eliminate layout-triggering animations & blocking cache writes, add bounded retention).
- **7.5C** — Motion design and loading system (unified motion tokens, immediate touch feedback, reusable circular loader + skeletons, seamless loading-to-content transitions).
- **7.5D** — Application-wide polish and comparative physical acceptance (60 Hz / 90 Hz median & p95 verification on `SM_A176B`, ordinary vs diagnostic Release comparison).

---

## 2. Actual Navigation Execution Path (Touch → First Visible Frame)

```mermaid
flowchart TD
    A["Touch / pointerdown on BottomNavigation NavItem (WebView)"] --> B["CSS :active scale(0.95) over 110ms (immediate, compositor)"]
    B --> C["pointerup / click fires Dioxus IPC event (Wry -> Tao drain)"]
    C --> D["NavItem onclick: remember_mobile_navigation() mutates MOBILE_ROUTE_HISTORY"]
    D --> E["Dioxus Router Link updates Route (use_route::<Route>())"]
    E --> F["MobileShell re-renders (active, can_handle_back, has_track, header, nav, Outlet, MiniPlayer)"]
    F --> G["div key='{active.key()}' UNMOUNTS old tab DOM & MOUNTS new tab subtree"]
    G --> H["use_effect #1: MOBILE_ROUTE_HISTORY push"]
    G --> I["use_effect #2: MOBILE_SEARCH_QUERY sync (Search only)"]
    G --> J["use_effect #3: document::eval() scroll save + setTimeout(scrollTop, 0)"]
    G --> K["Destination mount: cache reads, use_hook prefetch_tracks(), async spawns"]
    K --> L["VirtualDom diff -> WebSocket 24B-header edit batch -> Blob -> apply -> 25B ACK"]
    L --> M["WebView style recalc + layout + paint + composite -> First destination frame"]
```

### Source References
- Shell & `Outlet`: `src/features/mobile.rs:154-262` (`MobileShell`), `src/features/mobile.rs:243` (`div { key: "{active.key()}", class: "ow-enter min-h-full", Outlet::<Route> {} }`)
- Navigation items: `src/features/mobile.rs:285-320` (`BottomNavigation`, `NavItem`)
- History & Back: `src/features/mobile.rs:15-75` (`MOBILE_ROUTE_HISTORY`, `SKIP_NEXT_ROUTE_TARGET`, `navigate_mobile_back`)
- Routes: `src/routes.rs:18-62` (`Route::search_route`, `Route::is_detail`)
- Scroll restore JS eval: `src/features/mobile.rs:176-183`
- Edit transport & ACK: `vendor/dioxus-desktop-0.7.10/src/edits.rs` + `protocol.rs`

### Key Structural Findings
- **Does Header / BottomNav / Rail / MiniPlayer remount on tab switch?** No — they stay mounted inside `MobileShell`, **but** they still **rerender** whenever `MobileShell` re-executes (on route change, `MOBILE_ROUTE_HISTORY` write, `DRAWER`, `FULLSCREEN`, `SHORTCUTS_OPEN`, or `QUEUE` change via `ctl::current_track()`).
- **Does the tab destination remount?** **Yes — 100% teardown and remount** on every tab switch because `div { key: "{active.key()}", ... }` forces Dioxus to destroy the old destination subtree and create a new one.
- **Does selection depend on destination rendering?** **Yes.** `NavItem`'s active class (`ow-nav-active text-accent-text`) and `aria-current="page"` are derived solely from `use_route::<Route>()`, which only renders visually *after* the IPC round-trip, `MobileShell` rerender, destination mount, VirtualDom diff, WebSocket transport, and WebView paint complete.

---

## 3. Confirmed Bottlenecks vs Unmeasured Hypotheses

### Confirmed Source Bottlenecks
1. **Full tab subtree teardown (`src/features/mobile.rs:243`)**: `key: "{active.key()}"` destroys and remounts the entire destination DOM, resetting component signals, restarting CSS `.ow-enter`, and re-running `use_hook`/`use_effect` initialization on every switch.
2. **Full Library sub-tab teardown (`src/features/library/page.rs:75`)**: `TabPanel { key: "{current}", ... }` remounts `PlaylistsTab`, `LikedTab`, `DownloadsTab`, `HistoryTab`, and `LocalTab` on every sub-tab tap.
3. **Repeated `prefetch_tracks` on Home remount (`src/features/home/sections.rs:32`)**: `TrackCards` runs `controller::prefetch_tracks(&tracks)` inside `use_hook`; every Home visit re-triggers prefetch work for recent, liked, mixes, recommended, and discover rows.
4. **Synchronous `document::eval` + `setTimeout(..., 0)` scroll hack (`src/features/mobile.rs:176-183`)**: fires an extra JS eval round-trip on every tab switch.
5. **Double nested `.ow-enter` on Home (`src/features/mobile.rs:243` + `src/features/home/page.rs:58`)** and **duplicate `@keyframes ow-page-in` / `.ow-enter` CSS definitions (`tools/tailwind.css:720-726` vs `773-779`)**.
6. **Layout-triggering `width` animations**:
   - `MiniPlayer` progress bar (`src/features/mobile.rs:647`): `transition-[width] duration-150` updated at 4 Hz (`ctl::POSITION.read()`). Should use compositor-only `transform: scaleX(...)`.
   - `ProgressBar` (`src/ui/feedback.rs:51`): `transition-[width]`.
7. **High-frequency / broad signal subscriptions**:
   - `MobileShell` reads `MOBILE_ROUTE_HISTORY`, `DRAWER`, `FULLSCREEN`, `SHORTCUTS_OPEN`, and `ctl::current_track()` (via `QUEUE.read()`).
   - `NowPlaying` (`src/features/player/mobile.rs:30`) reads `*ctl::POSITION.read()` (4 Hz) on **radio** streams solely to poll `radio_now_playing`.
   - `QueuePanel` (`src/features/player/queue_list.rs:38`) clones the full `QUEUE` and `upcoming().to_vec()` on every queue update.
8. **Synchronous `palette.json` disk write under mutex (`src/backend/palette_net.rs:173-195`)**: `Cache::put` serializes ~75 KB JSON, writes temp, and renames while holding `global_cache().lock()` (host dev median **9.67 ms**, max **13.27 ms**).
9. **Heavy blur filters on mobile WebView (`tools/tailwind.css:934-949`)**: `backdrop-filter: blur(8px–12px)` on sticky header, bottom nav, and floating mini-player plus `filter: blur(16px)` on `.ow-bd-layer` and `blur(10px)` on `NowPlaying` background image.

### Unmeasured Hypotheses (Require Physical `SM_A176B` Baseline)
- Exact ms share of IPC vs VirtualDom diff vs WebSocket edit transport vs WebView layout/paint on tab switch.
- Whether `backdrop-filter` or `filter: blur()` causes measurable missed 90 Hz frames on `SM_A176B` GPU.
- Whether `diagnostic` Release (`R7DIAG_ACK` + `console.log`) adds meaningful tab-switch latency vs ordinary Release.
- Whether `TH01` dynamic artwork extraction/crossfade contributes to frame drops or UI stalls in real playback.
- `F07` runtime mutex contention during rapid navigation + playback updates.

---

## 4. Recommended Immediate Touch-Feedback Architecture

| Approach | Latency | Cancellation / Rapid Tap | Single Route Authority | Recovery Safe | Recommendation |
|---|---|---|---|---|---|
| CSS `:active` only | Instant (~1 frame) | Yes, only while finger down | Yes | Yes | Keep as baseline tactile press |
| **CSS `:active` + Scoped local JS optimistic tab highlight (correlated by click intent / route)** | **Instant (<16–32 ms, zero IPC wait)** | High (overwrites previous pending tab, clears on route commit / `aria-current` change / recovery) | **Yes** (`use_route::<Route>()` remains sole truth) | Yes (DOM attribute cleared on remount/recovery) | **Recommended for 7.5B/C** |
| Rust `NAV_INTENT` GlobalSignal | Waits for IPC → Rust → edit ACK | Good | Risk of split state | Requires reset | Only if JS-only highlight is insufficient |
| Committed route-driven only *(current)* | Slowest (waits for full mount + ACK) | Perfect | Yes | Yes | Causes perceived lag reported by user |

**Design contract for 7.5B/C:**
- Keep **one** authoritative navigation state (`use_route::<Route>()` + `MOBILE_ROUTE_HISTORY`).
- On `pointerdown` / `click` of a `NavItem`, a tiny scoped handler in `whytify-dom.js` (zero eval, strict allowlist, preserves CSP) immediately toggles `data-nav-pending` on the pressed tab (and clears any sibling's `data-nav-pending`) so icon and label transition toward `var(--ow-accent-text)` within 1–2 frames.
- Once the real `aria-current="page"` commits from Rust (or on Back/cancel/remount/renderer recovery), `data-nav-pending` clears cleanly.
- Respects `prefers-reduced-motion`, `data-low-power`, and `data-no-motion`.

---

## 5. Screen Retention & Caching Inventory

| Screen | Current Retention | Lost on Tab Switch | Recommended Strategy (7.5B) |
|---|---|---|---|
| **Home** | Global signals (`GENRE_INDEX`, `RECS`, `FEED`, `MIXES`) survive; DOM & scroll reset | Component signals, scroll (JS eval workaround), re-runs `prefetch_tracks` | Keep lightweight global caches; deduplicate `prefetch_tracks`; avoid full remount if safe or preserve scroll natively |
| **Search** | `MOBILE_SEARCH_QUERY` persists; `raw_draft`, `picked` tab, `phase` results reset on remount | Previous results, active tab, scroll | Retain last `(query, tab, Arc<Results>, scroll)` in bounded in-memory slot (1 entry) + keep `initial_value` / `S01` ownership intact |
| **Library** | Store-backed data (`library()`); `TabPanel key` destroys sub-tab DOM | Sub-tab scroll, sort order, selection | Retain per-tab scroll + sort in lightweight map; never keep bulk selection across order changes (`U03`) |
| **More** | Reads `settings()` + `QUEUE.len()` | Scroll only | Very cheap to mount; no DOM cache needed |
| **Radio** | Local `stations`, `tab`, filters | Last search results & filter inputs | Optional bounded last-result cache keyed by query |
| **Podcasts** | `store::podcasts()` persistent; `selected_feed`, `tab`, `search_results` local | Selected feed, search results | Retain `selected_feed` and `tab` in lightweight signal |
| **Album / Artist** | Re-fetched from `api` on mount | Scroll, loaded details | Small bounded LRU (e.g. 8–12 entries) in backend/UI cache to make Back/revisit instant |
| **Playlist** | Store-backed | Scroll, sort | Retain scroll/sort in lightweight map |
| **Settings** | Store-backed | Scroll | Cheap; no DOM cache needed |
| **Now Playing** | Presence-mounted overlay (`use_presence(..., 280)`) | Closed on dismiss | Keep overlay presence pattern; remove 4 Hz `POSITION` read when not needed |
| **Queue** | Mounted when drawer open; clones full `QUEUE` | Scroll | Read slice/count carefully; avoid full clone on unrelated updates |
| **Lyrics** | `LYRICS` global signal persists | Scroll | Keep existing global cache + `ACTIVE_LYRICS_REQ` guard (`U04`) |

**Recommendation:** Prefer **lightweight bounded state retention** (last-results LRU + scroll/tab maps) over keeping every screen DOM subtree mounted indefinitely. Consider keeping at most the 4 primary tab roots mounted **only** after verifying `S01` input ownership, `use_effect` lifetimes, and renderer recovery behavior.

---

## 6. TH01 Artwork Pipeline & Host Benchmark Results

**Hardware:** `12th Gen Intel(R) Core(TM) i7-12650H` (10 cores / 16 logical processors), Windows.
**Build profile:** **dev / unoptimized** (`cargo test` default). **NOT Android ARM64 Release performance — host comparison only.**

| Workload (`n = 30`, synthetic gradient PNG) | Payload | Median | p95 | Max |
|---|---|---|---|---|
| `from_image_bytes` 128×128 (Google `small_url` size) | 14,580 B | **18.26 ms** | **26.22 ms** | **26.58 ms** |
| `from_image_bytes` 320×320 | 77,042 B | **55.66 ms** | **73.86 ms** | **76.23 ms** |
| `from_image_bytes` 544×544 | 150,338 B | **141.92 ms** | **153.65 ms** | **161.88 ms** |
| `from_image_bytes` 800×800 | 234,240 B | **281.28 ms** | **317.38 ms** | **542.19 ms** |
| `Cache::put` (256 entries, sync JSON + tmp + rename under lock) | 75,289 B | **9.67 ms** | **11.93 ms** | **13.27 ms** |
| `Cache::get` (256 entries, in-memory linear scan) | — | **5.80 µs** | **37.70 µs** | **74.00 µs** |

**Limitations & Findings:**
- `small_url()` requests 128px on Google CDN hosts, keeping decode cost modest; non-Google hosts (`sndcdn.com`, `audius.co`, etc.) can deliver larger images into `from_image_bytes`.
- `Cache::put` holds `global_cache().lock()` across full JSON serialization and file rename. Moving `save()` off the lock onto `spawn_blocking` (debounced) removes that stall without disabling caching.
- `THEME_JS` (`src/theme/script.rs`) retains the 700 ms registered CSS property interpolation and `#ow-bd-a`/`#ow-bd-b` opacity crossfade (`data-flat` under reduced motion / low power).
- `WhytifyAudioBridge.kt::prefetchArtwork` runs separately with `instanceFollowRedirects = true` (already tracked under `L03`, Phase 8).
- **Status:** `TH01` remains `Hypothesis — unresolved`; physical A/B grid (`R7_PHYSICAL_ACCEPTANCE.md` §4) is required.

---

## 7. Existing Motion & Loading Inventory (`tools/tailwind.css` & `src/ui/feedback.rs`)

- **Existing CSS tokens (`tools/tailwind.css:197-203`)**:
  - `--ow-dur-press: 100ms`, `--ow-dur-hover: 180ms`, `--ow-dur-panel: 280ms`, `--ow-dur-dialog: 240ms`, `--ow-dur-ambient: 700ms`, `--ow-ease: cubic-bezier(0.2, 0.8, 0.2, 1)`.
  - Zeroed cleanly under `:root[data-low-power]`, `:root[data-no-motion]`, and `@media (prefers-reduced-motion: reduce)`.
- **Compositor-friendly animations**: `ow-eq` (`scaleY`), `ow-spin` (`rotate`), `ow-shimmer` (`opacity`), `ow-fade-in/out` (`opacity`), `ow-pop-in/out` (`opacity` + `transform`), `ow-sheet-up/down` (`opacity` + `transform`), `ow-like-pop` (`scale`), `ow-bd-layer` (`opacity`), `ow-switch-thumb` (`translateX`), `ow-mini-content` (`translateX` + `opacity`).
- **Issues found**:
  - **Duplicate definitions**: `@keyframes ow-page-in` and `.ow-enter` defined twice (`720-726` `both` vs `773-779` `backwards`).
  - **Double nested entrance**: `Home` renders `.ow-enter` inside `MobileShell`'s `.ow-enter`.
  - **Layout-triggering transitions**: `MiniPlayer` progress bar (`width` at 4 Hz) and `ProgressBar` (`width`).
  - **Unbounded spinner vs skeleton consistency**: `Spinner` (`800ms linear infinite`) exists, `Skeleton` (`ow-shimmer` 1.6s × 8) exists, **no** dedicated smooth circular indicator variant or unified loading-to-content crossfade wrapper yet.
  - **Inconsistent press feedback**: `.ow-mobile-nav-item` uses `110ms` `scale(0.95)` and `180ms` color transition, `.ow-compact-tab` uses `scale(0.97)` — not yet unified across all cards, rows, and header buttons.

---

## 8. Proposed Phase 7.5C Motion Tokens (Targets — Not Measured)

| Interaction | Proposed Target | Easing | Interruptible | Reduced / Low-Power |
|---|---|---|---|---|
| Visible touch feedback | `<= 50 ms` | Immediate press | Yes | Static tint |
| Cached tab navigation | `<= 100 ms` | — | Yes | Immediate swap |
| Nav icon & label accent | `120–150 ms` | `cubic-bezier(0.2, 0, 0, 1)` | Yes | `0 ms` |
| Press / release | `100–180 ms` | `cubic-bezier(0.2, 0.8, 0.2, 1)` | Yes | `0 ms` |
| Page entrance | `150–220 ms` | `cubic-bezier(0.2, 0.8, 0.2, 1)` | Yes | `0 ms` |
| Circular loader revolution | `700–900 ms` (keep `800 ms`) | `linear` | — | Functional / static |
| Loading → content reveal | `150–200 ms` | `ease-out` | Yes | `0 ms` |
| Artwork appearance | `150–250 ms` | `ease-out` | Yes | `0 ms` |
| Dynamic Cover theme crossfade | **Retain `700 ms`** | `ease-in-out` | Yes (seq-guarded) | Flat tint, `0 ms` |

No artificial loading delays; no animation blocks immediate touch interaction.

---

## 9. Bounded Physical Instrumentation Design (Clock-Safe & Privacy-Safe)

- **Separate clock domains explicitly** (never subtract across clocks):
  - JS/WebView: `performance.now()` (`pointerdown` → `click` → `data-nav-pending` → `blob_rx` → `flush_done` → `rAF` paint commit).
  - Rust host: existing `R7DiagHost` monotonic ms (`edit_seq`, `doc_seq`, `conn_seq`, `ack_ok`).
  - Android system: `dumpsys gfxinfo com.suyashyadav21.whytify.poc framestats` (frame deadlines, GPU/draw/sync stages) and Perfetto FrameTimeline where supported.
- **No per-frame disk writes, no raw queries/URLs/titles/media IDs**, strictly bounded numeric ring (existing 64-entry Kotlin ring + 128-entry Rust ring under `lifecycle-diagnostics`).
- Distinguish DOM application (`flush_done` / `ack_ok`) from actual display presentation (`gfxinfo` / FrameTimeline).

---

## 10. Physical Baseline Measurement Protocol (`SM_A176B`, Android 17 / API 37)

Do **not** modify system settings without explicit approval; capture pre/post settings diff every run.
- **Navigation (`n >= 30` samples per key condition where practical)**:
  - Cold Home → Search, Search → Library, Library → More.
  - Repeated cached tab switching, rapid alternating tab taps, repeated active-tab taps.
  - Tab switching during active playback, during artwork crossfade, and during slow provider loads.
- **Frame pacing**: 60 Hz & 90 Hz (record actual active refresh rate without forcing changes unless approved): median, p95, missed deadlines, janky-frame % (`<10%` target), long stalls.
- **Resources**: Main process PSS, WebView renderer PSS, CPU, thread count, memory trend across 30+ nav cycles.
- **Motion matrix (compact, non-exhaustive)**: Cover accent on vs Fixed accent, animations on vs off, low-power mode on vs off.
- **Loading matrix**: Cold, cached, slow network, offline, provider error, rapid switch away from pending load.

---

## 11. Recommended Baseline APK Strategy

**Recommendation:** Build **one consolidated diagnostic Release baseline APK** (`.\scripts\build-android.ps1 -Release -LifecycleDiagnostics`) from current `r7-release-hardening` (`d652729`+) *when approved* — **not** three separate APKs yet.
- **Built & offline-verified (`R7.3K-Baseline`, source `4b86a54`):**
  - Path: `target/r7-evidence/r7-3k-performance-baseline-apk/app-release-dev-signed.apk`
  - Size: **20,168,620 bytes** (`libmain.so` `28,096,248 bytes`)
  - SHA-256: `F4752203BCC83AB6E9F019C6D170CA2EB2035E56B8E0FABD42F0BB150DC4F2EA`
  - Signing cert SHA-256: `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a` (v2/v3 verified, `zipalign -c 4` PASS, Release lint PASS, no exclusions)
  - Build duration: **1,412.8 s** total (**4m 40s** Gradle)
  - Zero extra instrumentation added so pre-7.5B navigation code remains unmodified. Note: exact JS `pointerdown` → first visible `data-nav-pending` paint stage is unavailable on this baseline until 7.5C introduces the pending attribute.
  - Preserved APKs untouched: R7.3I (`20,152,236 B`), R7.3J (`20,172,716 B`).
- **Physical baseline captured on `SM_A176B` (Android 17 / API 37, 90 Hz, 1080×2340 @ 480 dpi override, 100% battery / 30.0–30.2 °C, `target/r7-evidence/r7-3k-physical-baseline/baseline-summary.json`):**
  - In-place upgrade PASS (`firstInstallTime` unchanged `2026-12-15 21:15:23`, all 9 permissions preserved, PID `23487`, 0 crash/ANR/panic/JNI errors, `failures:` empty, `eq=298/298`, `tao=2058/2058 q=0`).
  - **Cold first-visit (`n=82` frames):** `21.95%` janky (`18/82`), `gfxinfo` p50 `24 ms` / p95 `65 ms` / p99 `77 ms`, `PROFILEDATA` median `32.31 ms` / p95 `81.30 ms` / max `95.87 ms`. `cold_more_to_home` triggered **4** edit batches (`82 ms` last ACK); startup Home batch was **231,207 B**.
  - **30-cycle cached nav (`Home→Search→Library→More × 30`, `120` taps, `2,644` frames):** **`20.65%` janky (`546/2,644`)**, `gfxinfo` p50 `22 ms` / p90 `34 ms` / p95 `40 ms` / p99 `57 ms`, `PROFILEDATA` (`n=120`) median `30.80 ms` / p95 `60.35 ms` / max `74.24 ms`, `Slow UI: 199`, `Slow bitmap: 13`, `Slow draw / missed deadline: 546`. Generated **246** edit batches (~2.05 batches/tap).
  - **30 rapid alternating `Search ↔ Library` taps (no Home remount, `720` frames):** **`9.31%` janky (`67/720`)**, `gfxinfo` p50 `19 ms` / p95 `32 ms` / p99 `40 ms`, `PROFILEDATA` (`n=120`) median `23.94 ms` / p95 `40.27 ms` / max `56.13 ms` — proving **Home remounting cuts p95 frame time by 33% and doubles jank**.
  - **JS `R7DIAG_ACK` stages (`n=3` rate-limited):** `conv` median `3.0 ms` (max `4`), **`flush` (DOM apply) median `40.0 ms` (max `43`)**, `blob_to_ack` median `57.0 ms` (max `58`).
  - **Memory:** Main `23487` PSS `252,928 KB` (before) → `255,407 KB` (after 120 taps) → `199,613 KB` (after 10 s settle); `Views: 8`, `WebViews: 1`. WebView renderer `23556` PSS `140,023 KB` (`215,588 KB` RSS).
  - **Lock stats:** `max_wait_us = 562 µs`, `max_hold_us = 51,294 µs`.
  - **Settings diff:** `system/accelerometer_rotation` `0 -> 1` (untouched by scripts).
- **Why:** Installed `R7.3J` lacks the `S01` clear-button fix, Phase 6, and Phase 7. One consolidated diagnostic APK gives a clean pre-7.5B baseline *and* lets the user verify `S01` clear-button + Phase 6/7 fixes on the same install (`com.suyashyadav21.whytify.poc`, same dev cert, in-place `adb install -r`).
- **Ordinary vs diagnostic comparison:** Build an ordinary Release APK **once** during Phase 7.5D (final acceptance) — or earlier only if diagnostic `R7DIAG_ACK` logging shows measurable overhead during the baseline run.

---

## 12. Prioritized Phase 7.5B / 7.5C / 7.5D Sequence

1. **7.5B — Performance Optimization (highest real-world impact first)**
   1. Remove `div { key: "{active.key()}" }` full tab remount only after verifying `S01` / scroll / `use_effect` safety (or replace with bounded per-tab scroll/state retention).
   2. Narrow signal subscriptions (`MobileShell`, `NowPlaying` radio `POSITION`, `QueuePanel` cloning).
   3. Replace `MiniPlayer` and `ProgressBar` `width` transitions with compositor-only `transform: scaleX(...)`.
   4. Deduplicate `TrackCards` `prefetch_tracks` and remove `MobileShell`'s `document::eval` scroll hack.
   5. Move `palette_net::Cache::put` disk write off `global_cache().lock()` into debounced `spawn_blocking`.
   6. Clean up duplicate `.ow-enter` CSS and nested Home `.ow-enter`; evaluate `backdrop-filter` blur cost from baseline measurements.
2. **7.5C — Motion Design & Loading System**
   1. Scoped instant `data-nav-pending` touch feedback in `whytify-dom.js` correlated with `aria-current="page"`.
   2. Unified motion tokens (`tools/tailwind.css`), keeping `700 ms` dynamic Cover crossfade and full reduced-motion/low-power respect.
   3. Reusable circular indicator + skeleton placeholders + seamless `150–200 ms` loading-to-content reveal tied strictly to real pending work.
3. **7.5D — App-Wide Polish & Comparative Physical Acceptance**
   1. Consistent press/release feedback across cards, rows, header buttons, controls, menus, sheets, and switches.
   2. Full `SM_A176B` median/p95 + `gfxinfo` comparison against the 7.5A baseline (both diagnostic and ordinary Release).

---

## 13. Unresolved Release Requirements (Preserved — Not Silently Closed)

- `D04` partial wipe failure recovery.
- `D06` durable completion acknowledgement for operations claiming durable success.
- `D07` physical SAF permission acquisition/revocation acceptance.
- `F07` runtime lock-contention hypothesis.
- `TH01` artwork-performance hypothesis.
- `L04` controller command scope / JNI failure hypothesis.
- Bluetooth silence investigation (live `AudioFlinger` capture before FX reset).
- `L02` / `L03` Phase 8 security, backup eligibility, and artwork redirect privacy alignment.
- **Preserved open requirements** (`D04`, `D06`, `D07`, `F07`, `TH01`, `L04`, Bluetooth silence, `L02`/`L03`).

---

## 14. Phase 7.5B Completed Work & Phase 7.5C Handoff

### User-Confirmed Physical Acceptance (R7.3K-Baseline)
- **Search (`S01`): `10/10 PASS` (`Accepted`)** — exact typing (`Hello`, `Yellow`, `This`), immediate `X` clear, suggestions return, keyboard-open & pending-search clear, immediate re-typing, repeated clear, suggestion selection, caret & backspace.
- **Playback session: `8/8 PASS`** — playback, 4-tab nav during playback, next/prev, artwork & dynamic accent updates, screen-off continuation & natural next-track transition, post-unlock button responsiveness. *(Extended reliability monitoring remains open; does not auto-close all playback/freeze findings.)*

### B1–B5 Optimizations Implemented (Host-Verified)
- **B1 (`a047c7c`, `eac1d1d`):** Removed `key: "{active.key()}"` from `MobileShell`'s `Outlet` wrapper and `key: "{current}"` from `Library`'s `TabPanel`; added bounded 1-slot `LAST_SEARCH_CACHE` (term + tab exact match, invalidated on empty/different query or tab, zero impact on `S01` `initial_value` ownership).
- **B2 (`1552044`):** Deduplicated `loader::prefetch_tracks` with `PREFETCH_SEEN` (cap `128`, TTL `120 s`, keyed by `(quality, track_id)`).
- **B3 (`9ef64d7`, `eac1d1d`):** Narrowed `MobileShell` `has_track` to `ctl::NOW_PLAYING.read().track_id.is_some()` (ignores queue reorders/adds); extracted `MiniPlayerProgress` (4 Hz `POSITION` isolated from `MiniPlayer`); extracted `NowPlayingSubtitle` (4 Hz radio `POSITION` isolated from `NowPlaying`); removed full `Queue` clone in `QueuePanel`.
- **B4 (`a91848e`):** Decoupled `palette_net::Cache` JSON serialization & atomic temp+rename from `global_cache().lock()` using a coalesced single-flight background writer (`PALETTE_PERSIST_GEN` monotonic guard rejects stale writes). Host dev benchmark (`n=30`, `256` entries): median lock-hold dropped from **9,670 µs (`9.67 ms`) → 105.3 µs** (**91.8× faster**; p95 `263.0 µs`, max `309.4 µs`).
- **B5 (`eac1d1d`):** Replaced layout-triggering `width` transitions in `MiniPlayerProgress` and `ProgressBar` with compositor-only `transform: scaleX(...)` (`origin-left`); removed duplicate `@keyframes ow-page-in` / `.ow-enter` in `tools/tailwind.css` (rebuilt `assets/main.css` in 536 ms) and nested `.ow-enter` in `Home`; replaced `document::eval` + `setTimeout(..., 0)` scroll hack with scoped ephemeral `dom::Update::TabScroll` (`rAF` stale-tab guarded, Kotlin allowlist synced & tested).

### Phase 7.5C Safe Integration Points
- **Immediate touch feedback:** Wire scoped `data-nav-pending` in `whytify-dom.js` (same `domEphemeralOps` pattern as `tab_scroll` / `set_input_value`) on `NavItem` `pointerdown`/`click`, reconciled cleanly against `aria-current="page"` while `use_route::<Route>()` remains the sole navigation authority.
- **Unified motion tokens & loading system:** Upgrade tokens in `tools/tailwind.css` (`120–150 ms` nav accent, `100–180 ms` press/release, `150–220 ms` page entrance, `800 ms` circular loader, `150–200 ms` loading→content, `150–250 ms` artwork reveal; **retain `700 ms` Cover crossfade**), honoring reduced-motion, `data-no-motion`, and `data-low-power`.
- **Blur cost profiling:** Glass `backdrop-filter` rules remain intact for 7.5D physical A/B comparison against the `R7.3K-Baseline` (`20.65%` jank / `p50=22 / p95=40 ms`).

---

## 15. Phase 7.5C Completed Work & Phase 7.5D Handoff

### Phase 7.5B Closure Findings (`1e59390`, `09755c5`)
- **B1:** Removing `Outlet` and `Library` `TabPanel` keys eliminates wrapper DOM teardown; Dioxus Router still swaps inner route component types. `LAST_SEARCH_CACHE` is now keyed by `(term, tab, lang)`.
- **B2:** Confirmed `api::prefetch` is fire-and-forget (`b.media.prefetch(id, quality.as_str())`); `PREFETCH_SEEN` deduplicates speculative calls for 120 s TTL without blocking real playback `resolve`.
- **B3:** Upgraded `has_track` in `MobileShell` to `use_memo(move || ctl::NOW_PLAYING.read().track_id.is_some())` so `playing`/metadata toggles never rerender `MobileShell`.
- **B4:** Verified `SeqCst` re-check after `PALETTE_WRITER_BUSY.store(false)` prevents lost generations; added reopen entry-count check.
- **B5:** Added monotonic `st.seq` in `whytify-dom.js` `tab_scroll` so rapid `A -> B -> A` `rAF` callbacks cannot overwrite newer targets.

### Phase 7.5C (C1–C9) Implemented (`09755c5`)
- **C1 (Tokens):** `--ow-dur-nav: 140ms`, `--ow-dur-press: 160ms`, `--ow-dur-page: 200ms`, `--ow-dur-reveal: 180ms`, `--ow-dur-art: 220ms`, `--ow-dur-dialog: 200ms`, `--ow-dur-panel: 260ms`, `--ow-dur-spin: 800ms`, **retained `--ow-dur-ambient: 700ms`**, `--ow-ease`, `--ow-ease-press`. All decorative durations zeroed under `prefers-reduced-motion`, `data-no-motion`, and `data-low-power`.
- **C2 (Immediate nav feedback):** Scoped delegated listeners in `whytify-dom.js` (installed via `tab_scroll`, CSP-safe, zero eval) toggle `data-nav-press` on `pointerdown`, cancel on drag `>12px` / `pointercancel` / `pointerup` outside target / `click` `defaultPrevented`, set `data-nav-pending` on clean `pointerup` (leaving `aria-current="page"` strictly Rust-owned), clear after `120 ms` if no `click` fires, require `pending.clicked` + `aria-current="page"` inside `onCommit(tabKey)`, auto-revert after `1500 ms` as last-resort fallback, and record bounded `window.__owNavFeedback.perf` (`<=64` numeric `{seq, tDown, tUp, tCommit}` entries).
- **C3–C9 (Transitions, loading, tactile, theme/a11y):** Updated `.ow-enter` (`200 ms`, subtle `translateY(6px)`), added `.ow-reveal` (`180 ms`), `.ow-press` (`160 ms`/`140 ms`), `Spinner { accent }`, `LoadingReveal`, and `TrackListSkeleton`; wired `LoadingReveal` + `TrackListSkeleton` into `Search` (keeping `SearchInput` permanently mounted, `S01` intact), `Spinner { accent: true }` into `Radio`/`Podcasts`, removed duplicate nested `.ow-enter` in `Album`/`Artist`, wired `.ow-press` into `MoreLink`, and updated `.ow-cover-img` to `220 ms`. All accents derive from theme tokens across Gece/Kağıt/System/Preset/Custom/Cover.

### R7.3L Optimized Comparative APK (Source `04df9ac`, Awaiting Install Approval)
- Path: `target/r7-evidence/r7-3l-optimized-comparative-apk/app-release-dev-signed.apk`
- Size: **20,189,100 bytes** (`libmain.so` `28,142,928 bytes`)
- SHA-256: `68356F5411B7022C2D4879206E1058CAE39D3C3A8A342F586AFCBBA965209A05`
- Signing cert SHA-256: `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a` (v2/v3 verified, `zipalign -c 4` PASS, Release lint PASS without exclusions, 1,181.7 s total / 1m 10s Gradle).
- Verified packaged assets & binary symbols: `data-nav-pending`, `data-nav-press`, `tab_scroll`, `mySeq`, `set_input_value`, `__owNavFeedback`, `defaultPrevented`, `isInside`, `--ow-dur-nav`/`press`/`page`/`reveal`/`art`/`spin`/`ambient`, `ow-press`, `ow-reveal`, `R7DIAG_ACK`, `nativeDumpHostDiagnostics`; `R4SafGrantRevocationReceiver` absent. `R7.3K-Baseline` preserved untouched (`20,168,620 B`).

### R7.3L Physical Comparative Profiling Results (`SM_A176B`, Android 17 / API 37, 90 Hz, source `04df9ac`)
- **In-place install PASS (`target/r7-evidence/r7-3l-physical-comparison/comparison-summary.json`):** `20,189,100 B`, SHA-256 `68356F5411B7022C2D4879206E1058CAE39D3C3A8A342F586AFCBBA965209A05`, `firstInstallTime` unchanged (`2026-12-15 21:15:23`), all 9 permissions retained, `LaunchState: COLD` `516 ms`, `PlaybackState NONE(0)` (no autoplay), `SETTINGS_DIFF=NONE`, `Thermal Status: 0` (`BAT=27.8 °C`, `SKIN=32.5 °C`, `AP=33.3 °C`, USB charging `88% -> 89%`, `mBrightnessState=0.047058824`).
- **Exact methodology match:** Same coordinates (`153/411/669/927, 2195`), waits (`1200/350/100 ms`), `gfxinfo reset`, `PROFILEDATA` `2->18` (`IntendedVsync->FrameCompleted`). Corrected WV renderer PID selection (`4767` via `dumpsys activity processes`, not unrelated `7238`).
- **Comparative outcomes (MAJOR Skia/Vulkan GPU REGRESSION reproduced across Run 1 & Run 2; JS DOM flush improved):**
  - **Cold first-visit (in running proc):** `100.00%` janky (`18/18` vs `21.95%` `18/82`), `gfxinfo` `p50=42 / p95=105 ms` (vs `24 / 65 ms`), `PROFILEDATA` med `44.01` / p95 `86.98` / max `106.17 ms` (vs `32.31 / 81.30 / 95.87 ms`), `pd_gpu` med `17.90 ms` (vs `5.68 ms`).
  - **Repeated 4-tab (`120` taps):** Run 1 **`97.02%` janky** (`489/504`, `p50=44 / p95=65 ms`, `pd_total` `45.60 / 64.01 / 76.37 ms`, **`pd_draw` `20.44 / 37.30 ms`, `pd_gpu` `18.62 / 35.67 ms`, `4950ms` GPU bucket `145`** vs `R7.3K` `20.65%` `546/2,644`, `p50=22 / p95=40 ms`, `pd_draw` `10.71 / 21.96 ms`, `pd_gpu` `5.50 / 16.62 ms`, `4950ms` bucket `26`). Run 2 reproduced **`98.05%` janky** (`453/462`, `p50=46 / p95=93 ms`, `pd_gpu` `22.72 / 37.61 ms`, `4950ms` bucket `175`). `edit_batches`: `240` (`2.00/tap` vs `2.05/tap`). `ui_pointerup->ui_click` (`n=120`): `37.0 / 68 ms` (Run 2: `40.0 / 102 ms` vs `R7.3K` `22.0 / 35 ms`).
  - **Rapid `Search↔Library` (`30` taps):** Run 1 **`94.02%` janky** (`110/117`, `p50=38 / p95=57 ms`, `pd_total` `39.91 / 58.38 ms`, `pd_gpu` `14.49 / 28.15 ms` vs `R7.3K` `9.31%` `67/720`, `p50=19 / p95=32 ms`, `pd_gpu` `5.47 / 8.70 ms`). Run 2 reproduced **`92.37%` janky** (`109/118`, `pd_gpu` `14.07 / 27.68 ms`).
  - **JS ACK/flush (`n=3` / Run 2 `n=4`, small rate-limited sample):** `flush_ms` med `6.0 ms` (R2: `11.0 ms` vs `R7.3K` `40.0 ms`), `blob_to_ack_ms` med `11.0 ms` (R2: `15.5 ms` vs `R7.3K` `57.0 ms`).
  - **Memory (`PSS`):** Main `270,034 KB` (`263.7 MiB`) before → `250,035 KB` (`244.2 MiB`) after 120 taps → **`189,412 KB` (`185.0 MiB`) settled** (vs `R7.3K` `194.9 MiB`, `<260 MiB` target PASS). WV renderer `4767`: **`142,256 KB` (`138.9 MiB`)** (vs `136.7 MiB`, `<100 MiB` target FAIL). `Home` UIAutomator dump is `531,474 B` vs `Library` `17,844 B` / `More` `13,820 B`.
  - **Nav feedback ring (`window.__owNavFeedback.perf`):** **UNAVAILABLE** — `tUp - tDown` is gesture duration, `tCommit - tUp` is pointer-release-to-`tab_scroll`, and no approved extraction path exists without WebView debugging, exported receiver, eval, or CSP weakening.
  - **Host reliability during A/B/C:** `eq=563/563`, `tao=3324/3324 q=0`, `lock max_wait_us=2753 / max_hold_us=52432`, `failures:` empty.
- **CRITICAL P0 CRASH CAUGHT LIVE (`U02` Back check, `logcat-crash-4680.txt`):** `KEYCODE_BACK` (`Library -> Search`, `12:36:10.886`) panicked `thread 'main' (4719)` with `AlreadyBorrowed(AlreadyBorrowedError)` at `dioxus-signals-0.7.10/src/global/mod.rs:100:46` (confirmed Rust 2021 `if let` temporary lifetime in `src/features/mobile.rs:164-165`!). Subsequent `KEYCODE_BACK` (`12:36:14.323`) hit `PoisonError` unwrap at `vendor/dioxus-desktop-0.7.10/src/android_sync_lock.rs:113:68` inside `Java_dev_dioxus_main_RustWebViewClient_handleRequest` (`SIGABRT`), killing PID `4680` and restarting PID `10584` (`eq=5/5`, `failures:` empty).
- **Phase 7.5D.1 / 7.5D.2 Corrective Investigation ([R7_3L_REGRESSION_INVESTIGATION.md](R7_3L_REGRESSION_INVESTIGATION.md)):** `R7.3L` **FAILED physical acceptance**; walkthrough recordings postponed. Reproduced & fixed `U02` + secondary JNI `PoisonError` (`df78021`). Applied `data-nav-has-pending`, `backwards` fill-mode on `.ow-enter`/`.ow-reveal`, and `radio.rs:179` accent `Spinner` (`93cb2d7`).
- **`R7.3M` user-assisted acceptance: `22/22 PASS`** (`S01` `11/11` `Accepted`, `U02` `10/10` + user `Accepted`, Playback `11/11 PASS`). Official Perfetto `v60.0-94182a3dc` (`trace-rapid-a.perfetto-trace`, A only) isolated `WebViewFunctor::drawVk` `19.64 ms` avg (`p95 36.03 ms`) + GPU completion wait `15.82 ms` avg + `62.3%` active GPU time at lowest step `208` + `117.0 MiB` `GPU Memory` on `pid=8403`. Closure fixes committed at **`be877d1`** (opaque hybrid glass `H` + Chromium `<111` fallbacks, race-free `replayDomState`, rebuilt `assets/main.css` with `11rem` padding, marker fail-safe, single `DIAG_EXP_SIGNAL`). **`R7.3N` APK built & offline-verified:** `target/r7-evidence/r7-3n-rendering-diagnostic-apk/app-release-dev-signed.apk` (**`20,197,292` B**, SHA-256 `7528A984097471904E88EADB4EE9CDD57DD2B1B89C3ABB26B446B15E6C73827B`, lint PASS, `zipalign -c -p 4` PASS). **No ADB run; awaiting install approval.** See [R7_RENDERING_ARCHITECTURE.md](R7_RENDERING_ARCHITECTURE.md) §9.

### Phase 7.5D Comparative Workloads & 3-Recording Walkthrough Checklist
- **Workloads A–D (same `SM_A176B`, 90 Hz, diagnostic Release config):** Cold (`82` frames / `21.95%` jank / med `32.31` / p95 `81.30 ms`), Repeated 4-tab (`120` taps / `246` batches / `2,644` frames / `20.65%` jank / med `30.80` / p95 `60.35 ms`), Rapid `Search↔Library` (`30` taps / `720` frames / `9.31%` jank / med `23.94` / p95 `40.27 ms`), Memory (`252.9 -> 255.4 -> 199.6 MB` main, `140.0 MB` WV renderer).
- **Workload E (new-build nav feedback):** Capture `window.__owNavFeedback.perf` (`tUp - tDown`, `tCommit - tUp`) — do not claim before/after % against unavailable `R7.3K` touch-latency data.
- **Workload F (user-assisted playback/artwork):** Keep qualitative recordings separate from quantitative runs.
- **3-Recording Walkthrough:** (1) Navigation & content (`Home`, `Search`, `Library`, `More`, `Album`, `Artist`, `Playlist`, `Radio`, `Podcasts`, `Downloads`); (2) Playback & gestures (`MiniPlayer`, play/pause, next/prev, swipe, `NowPlaying`, seek, likes, `Queue`, `Lyrics`, artwork/Cover accents); (3) Settings & overlays (categories, theme/accent/animation/low-power modes, switches/sliders, menus/dialogs, storage/backup non-destructive).

### Phase 7.5D Screen-by-Screen Physical Polish & Acceptance Checklist
- **Home / Search / Library / More:** Compare `R7.3K-Baseline` (`20.65%` janky, `p50=22 / p95=40 ms`, `PROFILEDATA` med `30.80 / p95=60.35 ms`) vs optimized diagnostic APK on `SM_A176B` (90 Hz, `n=30` cycles, plus ordinary Release check); verify instant `data-nav-pending` highlight, drag-away cancel, rapid `A->B->A` scroll, `S01` regression pass, and `LoadingReveal` / `TrackListSkeleton` transitions.
- **Album / Artist / Playlist / Radio / Podcasts / Downloads:** Verify loading→content smoothness, empty/offline/error retry states, zero spinner hang, and `U01`–`U05`/`N01`–`N03` regressions.
- **Mini-player / Now Playing / Queue / Lyrics:** Verify `scaleX` progress smoothness, swipe-gesture cancel/commit, `NowPlayingSubtitle` radio ticks, artwork `220 ms` reveal, and **700 ms** dynamic Cover crossfade across dark/light/fixed/low-power/reduced-motion.
- **Settings / Menus / Dialogs:** Verify tactile press, overlay entrance/exit (`200 ms`), Back dismissal, focus ring visibility, and large font scale.
- **Blur A/B check:** Measure `backdrop-filter` impact on 90 Hz frame pacing before changing any glass surfaces.
