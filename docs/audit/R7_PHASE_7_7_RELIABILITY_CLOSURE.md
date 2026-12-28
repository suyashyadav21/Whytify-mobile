# Whytify Mobile — Phase 7.6 Closure & Phase 7.7 Reliability Closure

Date: 2026-12-29
Branch: `r7-release-hardening`
Base HEAD: `10c57e4` (`4fdc2c9` Phase 7.6 implementation + `10c57e4` docs)
Last physically tested APK: `R7.3N` (Config `H` accepted `21/21 PASS`; `R7.3M` `22/22 PASS` preserved).

**Scope:** Host-side source review, Phase 7.6 closure corrections, verified Phase 7.7 source corrections, synthetic failure-injection tests, microbenchmarks, and documentation. **No APK built, no ADB run, no device accessed, no user data modified, no downloads, no remote Git operations, no desktop repo edits, no Phase 8 started.**

> **`R7.4A` update (`5b6eb99`, 2026-12-29):** Pre-build safety fixes applied (`D04` strict journal schema/size/symlink validation, `D06` retry-safe `pending_commit` reuse in `AddToPlaylistDialog`, bounded `<=250 ms` single-consumption click suppression), full host suite passed (`540/0/7 ignored`), and **`R7.4A`** APK built & offline verified. See [R7_4A_CONSOLIDATED_APK.md](R7_4A_CONSOLIDATED_APK.md).

## 1. Phase 7.6 Closure Findings & Corrections (`A1`–`A4`)

### A1 · Now Playing Album/Single & Artist Navigation (`src/features/player/nav_meta.rs`, `src/features/mobile.rs`)
- **Provider support matrix (evidence from `src/backend/api.rs`, `catalog.rs`, `provider.rs`):**
  - `YouTube`: **Supported** (`Route::Album` → `api::collection` / `catalog.rs` `YtMusic`; `Route::Artist` → `api::artist`). Authoritative IDs preferred; singles use existing album collection route; tap-only exact-match async lookup when IDs are absent.
  - `Local`: **Unsupported for release/artist detail pages** (`LocalProvider` sets `browse_artist: false, browse_collection: false`; no `Route::LocalAlbum`/`Route::LocalArtist` exists). Graceful toast, playback untouched.
  - `Audius`, `Jamendo`, `InternetArchive`, `SoundCloud`: **Unsupported** (`browse_artist: false, browse_collection: false`; no backend `artist()`/`collection()` implementation). Graceful toast, playback untouched.
  - `Radio`, `Podcast`: **Intentionally excluded** (non-music).
- **Defects corrected:**
  - **Stale navigation intent:** Added `NavIntent { ticket, track_id, origin_route, target_key }` and `CURRENT_MOBILE_ROUTE` (`src/features/mobile.rs`). `should_apply_intent` now rejects completions when Now Playing has closed (`!FULLSCREEN`), when the user navigated away from `origin_route`, when the active track changed, or when a newer request started.
  - **Rapid-tap request coalescing:** Added `PENDING_NAV_KEY` + RAII `PendingNavGuard` so duplicate taps on the exact same release/artist target while in flight do not spawn repeated network requests.
  - **Cancellation:** `invalidate_pending_nav()` fires on overlay close, component drop, and swipe track advance (`Next`/`Previous`).
  - **Namespace separation:** `match_album_from_results` verifies `route_id == Some(ProviderId::YouTube)` on both target and matched tracks; `match_artist_from_results` rejects `local-` and non-music IDs.

### A2 · Now Playing Artwork Gestures (`src/features/player/mobile.rs`)
- **Defects corrected:**
  - **Multi-touch safety:** Secondary `onpointerdown` ignored while an active pointer gesture is in progress.
  - **`onpointercancel` cleanup:** Now checks matching `pointer_id` and resets `pointer`, `start_track`, `axis`, `moved`, and `offset`.
  - **Gesture-specific click suppression:** Replaced the arbitrary `500 ms` timer with a single-consumption `suppress_synthetic_click: bool` flag (`consume_suppressed_click`), plus `onkeydown` bypass for `Enter`/`Space` so keyboard activation is never eaten after a swipe.
  - **Lifecycle cleanup:** Effect clears transient gesture state when `FULLSCREEN` closes or the active track changes.
- **Note on drag IPC:** `onpointermove` follows the existing `MiniPlayer` pattern (clamped compositor `--ow-np-art-x` transform, no persistent `will-change`, disabled under reduced-motion/Low Power/`[data-no-motion]`).

### A3 · Home Quick-Access Ranking & Synthetic Benchmark (`src/features/home/quick_access.rs`, `page.rs`)
- **Defects corrected:**
  - **Bounded `stats_by_id`:** Indexes only the `<= HISTORY_CAP (200)` track IDs present in `lib.history` instead of allocating a `HashMap` over unbounded `lib.track_stats`.
  - **Accurate `library_signature`:** Folds up to `HISTORY_CAP` history entries `(id, played_at_ms, plays, skips)`, stats matching those history IDs, top `liked` entries (`QUICK_ACCESS_MAX * 2`), and playlist `(id, name, updated_ms, tracks.len())`. Ignores unrelated fields (e.g., `recent_searches`, `lyric_offsets`, 4 Hz playback position ticks).
  - **Real memo gating:** `HomeQuickGrid` second `use_memo` now reads `store::library().get()` strictly gated by `sig()` so unrelated `LIBRARY_REV` bumps never re-run ranking.
- **Weighting review:** `entry.play_count().max(stat_plays)` prevents double-counting plays between `history` and `track_stats`; `seen_tracks` prevents double-counting the same track inside one artist/album candidate.
- **Synthetic host microbenchmark** (unoptimized debug build, Windows host — **NOT Android rendering performance**):
  - `100` records (`history=100, stats=100`): `sig=459 µs`, `rank=3,262 µs`
  - `1,000` records (`history=200, stats=1,000`): `sig=529 µs`, `rank=3,562 µs`
  - `10,000` records (`history=200, stats=10,000`): `sig=3,642 µs`, `rank=6,939 µs`

### A4 · Permanent Hybrid Glass `H` & CSS Specificity Defect (`tools/tailwind.css`, `src/features/mobile.rs`, `scripts/test-dom.cjs`)
- **CRITICAL defect caught & fixed:** `MiniPlayer` still carried class `ow-glass` (`src/features/mobile.rs:689`). Because `.ow-mobile-shell .ow-glass` `(0,2,0)` outranked `.ow-mobile-mini` `(0,1,0)`, the floating mini-player **still had live `backdrop-filter: blur(8px) saturate(1.2)` in normal mode**.
- **Fix:** Removed `ow-glass` from `MiniPlayer`, added explicit `(0,2,0)` `-webkit-backdrop-filter: none; backdrop-filter: none;` on `.ow-mobile-shell .ow-mobile-header`, `.ow-mobile-shell .ow-mobile-nav-bottom`, and `.ow-mobile-shell .ow-mobile-mini`, preserved `:root[data-no-border] .ow-mobile-shell .ow-mobile-mini { border-color: transparent; }`, rebuilt `assets/main.css` (`tailwindcss v4.3.5`, `564 ms`), and strengthened `scripts/test-dom.cjs` (`9/9 PASS`).
- Retained all lifecycle diagnostics, `Service.dump()`, `R7DIAG_DUMP_DECL`, `nativeDumpHostDiagnostics`, `R7DIAG_SERVICE_DUMP`, watchdogs, Tao/ACK counters, fail-closed `RUNTIME_LOCK`, `replayDomState`, `700 ms` Cover crossfade, ambient backdrop, and `11rem` Settings bottom padding.

## 2. Phase 7.7 Reliability Audit & Source Corrections (`B1`–`B8`)

### Internal Classification Matrix
- **`D04` (Confirmed source defect — host verified, physical pending):** Partial wipe left no crash-detectable journal and `WipeDialog` misreported post-`quiesce` failures as `Refused` ("nothing was deleted").
- **`D06` (Confirmed source defect — host verified):** `try_update_library` reported accepted/scheduled rather than durable disk commit; `AddToPlaylistDialog` could close and show `toast_success` before write durability completed.
- **`D07` (Confirmed minor concurrency defect — host verified, physical pending):** `LocalLibraryScanner.remember()` did unsynchronized `getStringSet` + fire-and-forget `apply()`.
- **`F07` (Hypothesis — unresolved):** Fail-closed `RUNTIME_LOCK` and `Service.dump()` counters verified intact; physical lock wait/hold measurements required.
- **`TH01` (Hypothesis — unresolved):** `palette_net.rs` single-flight writer verified free of worker-exit lost-update race (post-`store(false)` double-check); physical A/B grid still required.
- **`L04` (Hypothesis — unresolved):** Deferred to Phase 8.
- **Intermittent UI freezes (Unresolved / monitoring open):** Diagnostics intact; live-freeze capture procedure below.
- **Bluetooth audio silence (Unresolved / source hygiene added):** Root cause unverified; stale-session cleanup hardened in `WhytifyMediaService.kt` without disabling effects or auto-resetting user prefs.

### Implemented Source Corrections
- **`D04` (`src/store/datadir.rs`, `src/features/settings/wipe.rs`, `privacy.rs`):** Added bounded atomic `.whytify-wipe-pending` journal (`write_wipe_journal` before first delete, cleared ONLY when `locked.is_empty()`), `recover_pending_wipe(dir)` for deterministic resume over owned files only, and `Wiped::HaltedPartial` so post-`quiesce` errors never claim "nothing was deleted". Multi-file deletion and Android `SharedPreferences`/SAF grants remain non-atomic globally; journal provides crash-detectable idempotent recovery.
- **`D06` (`src/store/handle.rs`, `src/features/tracks/state.rs`, `playlist_dialog.rs`):** Added `Store::update_with_gen` and `Store::wait_for_commit` (reusing existing `persistence_gate` & writer; no second persistence engine). Added off-UI-thread `await_library_commit` (`spawn_blocking`). `AddToPlaylistDialog` now disables duplicate submits (`saving`), waits for durable disk commit before showing `toast_success` and closing, and keeps the dialog & user input intact on write failure. Sync `try_update_library` explicitly documented as accepted/scheduled.
- **`D07` (`LocalLibraryScanner.kt`, `src/player/loader.rs`):** Synchronized `LocalLibraryScanner.remember()` under `prefsLock` with `commit()` so concurrent source registrations cannot lose entries. Extracted pure `merge_and_persist_uri_map` for host verification of atomic persistence, invalid URI rejection, concurrency, and rollback on write failure.
- **`B8` Bluetooth hygiene (`WhytifyMediaService.kt`):** Release stale `equalizer`/`bassBoost` if `applyEqualizer`/`applyBassBoost` sees `UNSET/0` with an active `attachedSessionId`, and reset `attachedSessionId` when both effects are null. `handleAudioFocus = true` and all user audio preferences preserved.

## 3. Live-Freeze & Bluetooth Diagnostic Procedures (For Next Physical Session)
- **Live freeze (before restarting/reinstalling/clearing):** With user permission, capture `adb -s <serial> shell dumpsys activity service com.suyashyadav21.whytify.poc/com.suyashyadav21.whytify.poc.WhytifyMediaService` **twice, >=6 s apart** with no intervening input. Record PID, `diag_summary`, `counters`, `lock`, `tao`, `failures`, Rust ring, and Kotlin Web/Ack ring. Never restart a frozen process first.
- **Bluetooth silence (before resetting FX):** Preserve current numeric FX state (Equalizer, Bass Boost, ReplayGain, speed, pitch, volume), capture live `dumpsys media.audio_flinger` and `dumpsys audio` route/session output, compare Bluetooth vs speaker (and wired if available), and change one effect at a time rather than resetting all FX.

## 4. Consolidated Host Verification Results
- `cd tools; npm run css` — **PASS** (`tailwindcss v4.3.5`, `564 ms`).
- `node --test scripts/test-dom.cjs` — **PASS** (`9/9`, `343.09 ms`).
- `python scripts/verify-native-host.py` — **PASS** (`314` source/licence files verified).
- `cargo fmt --check` — **PASS**.
- `git diff --check` — **PASS**.
- Full `cargo test` (`task-2434`) — **`538 passed; 1 failed; 7 ignored`** (`546` total, `31.19 s`; sole failure was test accent literal `"rose"` sanitizing to `"pink"` in `d06_tests`).
- Targeted re-run after fixing `"pink"`/`"orange"` (`task-2445`) — **`4 passed; 0 failed; 0 ignored`** (`d04_`, `d06_`, `d07_`, `1.41 s`).
- `cargo clippy -p whytify --all-targets -- -D warnings` (`task-2452`, after `#[cfg(test)]` gating 4 test-only helpers) — **PASS** (`36.11 s`, zero errors in `whytify`; pre-existing `wry` 1 / `dioxus-desktop` 3 warnings unchanged).
- `cargo check -p whytify --target aarch64-linux-android` — **PASS** (exit 0).
- `cargo check -p whytify --target aarch64-linux-android --features lifecycle-diagnostics` — **PASS** (`57.37 s`, exit 0).
- Host durability tests verify logical persistence contracts and rename-failure handling, not power-loss fsync or Android process-kill behavior.

## 5. Proposed Next Consolidated APK (`R7.4A`) Plan (Not Built)
Consolidates: Permanent Hybrid Glass `H` (including fixed mini-player blur override), Phase 7.6 features + closure fixes (`A1`–`A4`), Phase 7.7 source fixes (`D04`, `D06`, `D07`, Bluetooth hygiene), and existing lifecycle diagnostics.

**Prioritized physical acceptance checklist (20 items):**
1. In-place install & data/permission preservation (`firstInstallTime` unchanged).
2. Startup & lifecycle smoke (`Service.dump()` clean, no autoplay).
3. `U02` Back regression.
4. `S01` typing & `X` clear regression.
5. Permanent `H` visual check across Gece, Kağıt, System, accents, Cover `700 ms` crossfade, and Low Power (confirm zero mini-player blur).
6. Now Playing artwork swipe left/right, cancel, vertical scroll, multi-touch, keyboard activation.
7. Album/single navigation (YouTube + graceful toast for local/radio/podcast/non-YouTube).
8. Artist navigation (single & multi-artist).
9. `More → Bring a playlist` 2×2 icon alignment across 200% text scale.
10. Home 6-card quick-access grid (pinned Liked Songs, vertical centering, ranking, fallback).
11. Playback & queue preservation across nav & overlay transitions.
12. Screen-off natural track advancement.
13. Post-unlock responsiveness.
14. `D07` SAF grant acquisition/persistence/revocation (authorized test folder only).
15. `D04`/`D06` storage/durability checks (synthetic fixtures only; destructive tests require separate explicit approval).
16. Performance comparison vs `R7.3N` Config `H` (`PERF-01` jank target still open).
17. Main & WebView renderer PSS (`131.0 MiB` vs `<100 MiB` target still open).
18. Bluetooth audio silence diagnostic capture (if reproduced).
19. Extended natural-use freeze monitoring.
20. Pre/post device settings integrity (`SETTINGS_DIFF=NONE`).

## 6. Remaining Release Blockers
`PERF-01` quantitative 90 Hz jank (`<10%`), WebView renderer PSS (`<100 MiB`), touch-to-visible / cached presentation latency, `D04` physical destructive wipe check, `D07` physical SAF acceptance, `F07`, `TH01`, `L04`, intermittent freeze monitoring, Bluetooth silence root cause, `L02`/`L03` Phase 8 verification, ordinary Release APK offline verification, Android API 26–36 compatibility, 3 postponed visual walkthrough recordings, and production signing/migration.
