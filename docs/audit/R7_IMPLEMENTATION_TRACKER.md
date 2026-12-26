# Whytify Mobile R7 — 40-Finding Implementation Tracker

Baseline audit commit: `a3616e4a919c19b62d64d8b713a2d61d31f1a203` (branch `r7-release-hardening`).
Source inventory: [R7_RELIABILITY_AUDIT.md](R7_RELIABILITY_AUDIT.md) · Plan: [R7_IMPLEMENTATION_PLAN.md](R7_IMPLEMENTATION_PLAN.md) · Acceptance: [R7_PHYSICAL_ACCEPTANCE.md](R7_PHYSICAL_ACCEPTANCE.md).

Severity and confidence classifications preserve the audited baseline unless new evidence is explicitly documented.

## Allowed statuses

- `Pending`
- `Investigating`
- `Implemented — host verified`
- `Implemented — device verification pending`
- `Accepted`
- `Blocked`
- `Hypothesis — unresolved`

## Summary counts (R7.3J consolidated diagnostic APK built & offline-verified; installation awaiting approval)

- Total findings: **40** (5 P0, 23 P1, 12 P2)
- Confidence baseline: **35** Confirmed, **2** Strongly supported, **3** Hypothesis
- Current statuses:
  - `Implemented — device verification pending`: **19** (`F01`, `F02`, `F03`, `F04`, `F05`, `F06`, `F08`, `D02`, `D08`, `P01`, `P02`, `P03`, `P04`, `P05`, `P06`, `P07`, `S01`, `S02`, `U02`)
  - `Implemented — host verified`: **5** (`L01`, `L05`, `D01`, `D03`, `P08`)
  - `Pending`: **13** (includes `L03`, whose Phase 0 diagnostic gating is host-verified while Phase 8 artwork/redirect/APK checks remain open)
  - `Hypothesis — unresolved`: **3** (`F07`, `TH01`, `L04`)

> **R7.3J closure & APK (`target/r7-evidence/r7-3j-consolidated-apk/app-release-dev-signed.apk`, commit `5304cf4`):**
> - Closed `S01` actual DOM input ownership: `SearchInput` now uses `initial_value` (never reactive `value:`) so VirtualDom diffs cannot emit `setAttributeInner("value", ...)` during typing/IME; added scoped `dom::Update::SetInputValue` (`whytify-dom.js` `case 'set_input_value'`) for Clear/Escape/external changes only. Reproduced and fixed in `scripts/test-dom.cjs` (`13/13` JS PASS).
> - Closed `U02` route skip guard (`SKIP_NEXT_ROUTE_TARGET: Option<Route>` checks `same_mobile_page`) and `P05` native failure observability (`audio_param_err` warning in `WhytifyAudioBridge.kt`).
> - Built under Temurin JDK 17 with Release lint PASS (no exclusions), 8m 53s total (1m 8s Gradle). Size: **20,172,716 bytes**, SHA-256 `BBAE24617682DB34158D4B9BFD1BA7114729AB2D71467BE3F6ABB8C1DD82CFA2`, cert `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`, `zipalign -c 4` PASS, `R4SafGrantRevocationReceiver` absent. R7.3I APK preserved untouched.
> - **In-place install & initial smoke (`SM_A176B`, `RZCYA1KNJTE`, Android 17 / API 37, evidence under `target/r7-evidence/r7-3j-physical-smoke/`):** Pre-install R7.3I was healthy (`PID=28470`, `eq=475/475`, preserved in `service-dump-pre-r73i.txt`, noted two recovered `stuck_ack_watchdog` records `seq=487` ~254 s and `seq=875` ~281 s after background stretches). `adb install -r` PASS (`firstInstallTime` unchanged, all 9 permissions retained). R7.3J launched (`PID=31406`), 0 crash/ANR/panic/JNI/`audio_param_err`. Startup & post-bg/fg live `Service.dump()` verified: `eq=263 ew=263 ea=263 ed=0 ec=0 stale=0`, `tao send_s=858 drained=858 q=0`, `lock max_wait_us=14280 max_hold_us=40182`, empty `failures:`, active `R7DIAG_ACK` stages. `SETTINGS_DIFF=NONE`. Manual Samsung Keyboard `S01` check (`Hello`/`Yellow`/`This`) and Phase 6 await user confirmation/approval.

> **R7.3I closure & APK (`target/r7-evidence/r7-3i-consolidated-apk/app-release-dev-signed.apk`):**
> - Added independent lazy-parked `AckTimer` (`dx-edit-timeout`) in `edits.rs` for 5 s foreground ACK timeout and stalled `Recovering` reload deadline (works with `lifecycle-diagnostics` disabled).
> - Tightened `allow_recovery_reload` navigation permit consumption in `webview.rs` to exact root URLs only.
> - Wired `window.__r7DiagAck` directly into the active `android_transport_script` in `protocol.rs` (replacing obsolete `NativeInterpreter` method wrapping).
> - Verified: Node `12/12`, `dioxus-desktop` `12/12`, `cargo fmt --check`, `git diff --check`, Android cross-target `cargo check` (default & `lifecycle-diagnostics`), `verify-native-host.py` (314 files), Release lint PASS (no exclusions), APK `20,152,236` bytes, SHA-256 `7421CEC4E84C8DE9223AC2C409A21AEE5FA84A5FC45E1B91870EC89DA4A4FC76`, cert SHA-256 `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`, `zipalign -c 4` PASS. R7.3H APK preserved untouched.
> - **In-place install & initial smoke (`SM_A176B`, `RZCYA1KNJTE`, Android 17 / API 37, evidence under `target/r7-evidence/r7-3i-physical-smoke/`):** `adb install -r` PASS (`firstInstallTime` unchanged, all permissions retained). Clean launch (`PID=5366`), 0 crash/ANR/panic/JNI errors, `MediaSession` active (`state=NONE(0)`, no autoplay). Live `Service.dump()` verified: startup `eq=20 ew=20 ea=20`, post-bg/fg `eq=22 ew=22 ea=22 ed=0 ec=0 stale=0`, `tao send_s=351 send_ok=351 drained=351 q=0`, `lock max_wait_us=63 max_hold_us=104221`, empty `failures:`, active `R7DIAG_ACK` (`ws_open`→`ws_auth`→`blob_rx`→`conv_start`→`conv_done`→`raf_sched`→`flush_start`→`flush_done`→`ack_send`→`ack_ok`→`vis_chg`). Settings diff: `system/accelerometer_rotation` `0 -> 1` (untouched by scripts). Historical freeze remains **open** pending extended natural use; user-driven UI/data/playback/artwork confirmation pending.

## Release blockers (P0 — 5)

| ID | Finding | Severity | Confidence | Phase | Status | Notes |
|---|---|---|---|---|---|---|
| F01 | Queued Poll stranded after wake | P0 | Confirmed | 1 | Implemented — device verification pending | Unconditional bounded FIFO user-event drain (`USER_EVENT_DRAIN_BUDGET = 64`) on every live turn, `poll_once` variants replacing `poll_all`, non-blocking continuation when backlog remains, closed-loop `EventLoopClosed` error propagation, safe `Poll::Callback` and unknown fd handling. Host-verified with extracted production functions in both default and `lifecycle-diagnostics` modes. |
| F02 | Missing ACK blocks rendering | P0 | Confirmed | 2 | Implemented — device verification pending | Typed `EditFlushPoll` with visible-only 5 s timeout (`dioxus_desktop_set_edits_foreground`), fresh resume grace, and `RecoveryController` (halts incremental edits on failure, max 2 clean reload/remount attempts with one-shot navigation permit, `Exhausted` circuit breaker). Verified on host. |
| F03 | Canceled or stale ACK accepted | P0 | Confirmed | 2 | Implemented — device verification pending | Paired Android protocol: 24-byte LE server frame header `(doc_seq, conn_seq, edit_seq)` + exact 25-byte LE ACK `(doc_seq, conn_seq, edit_seq, status)`. Rejects malformed/duplicate/stale/mismatched ACKs; canceled sender maps to `EditFailure::Canceled`; JS adapter isolates per-session queues, closes on auth fail, sends `ApplyFailed` and stops drain on throw. |
| D01 | Post-restore write lost | P0 | Confirmed | 3 | Implemented — host verified | Added `Store::replace_committed_locked` in `src/store/handle.rs`: atomically publishes restored state, updates `io.last` with committed bytes (including removed sidecars as empty), advances `written_gen`, clears `io.failed` and stale `sched.dirty`. Reproduced pre-fix via `store.py` (`memory=false disk=true`) and verified post-fix via inline `d01_post_restore_revert_to_pre_restore_value_is_persisted_on_disk` and `d01_removed_sidecar_recreated_after_restore_is_persisted`. |
| D02 | Abandoned restore suspends actor | P0 | Confirmed | 3 | Implemented — device verification pending | Moved restore transaction execution to process-owned `tokio::spawn(run_restore_transaction)` with `BACKUP_RESTORE_IN_FLIGHT` RAII guard, correlated `BackupPrepare { op_id, ack }` / `BackupFinish { op_id, committed, ack }`, and `PlaybackActor::backup_op_id: Option<u64>`. Rejects overlaps, ignores stale finishes, never blocks `SaveBeforeExit`, preserves no-autoplay. Verified on host (`d02_backup_prepare_rejects_overlap_and_stale_finish_cannot_resume`). |

## High severity (P1 — 23)

| ID | Finding | Severity | Confidence | Phase | Status | Notes |
|---|---|---|---|---|---|---|
| F04 | Listener restart and handshake stalls | P1 | Confirmed | 2 | Implemented — device verification pending | `ServerLocation.version` published atomically BEFORE `notify_waiters()`; single-lock `edits_location_script()` with `observed_location_version`; bounded concurrent handshake threads (`MAX_CONCURRENT_HANDSHAKES = 8`); 5 s handshake-only timeout cleared before normal frames; graceful error returns (no send/clone panics). |
| F05 | Ambiguous or missing diagnostics | P1 | Confirmed | 0 | Implemented — device verification pending | Pre-publication edit seq, stage/conn/doc correlation, stale-completion filtering, latency vs idle ack age, cleared poll block reason, independent sampling buckets, monotonic lifetime counters, bounded failure ring, lock wait/hold & Tao counters, upgraded `R7DIAG_ACK` wrapper. Live Release `Service.dump()` check pending approval. |
| F06 | False foreground transitions | P1 | Confirmed | 1 | Implemented — device verification pending | Separated connectivity/Doze recovery (`action = 8`) from ordered Activity resume (`action = 6`) and stop (`action = 4`). Ignored late `onActivityStopped` from obsolete Activities when a replacement `MainActivity` is attached, guarded `onActivityResumed` against destroyed/finishing Activities, removed `SNAPSHOT_FOREGROUND = true` write from `UiEffect::ReconcileSnapshot`, and added `SNAPSHOT_FG_NOTIFY` to wake background snapshot waiters on resume. |
| F07 | Lock contention or starvation | P1 | Hypothesis | 1 | Hypothesis — unresolved | Audited all `android_runtime_lock` sites; added `is_document_ready()` revalidation under Guard 2 (`wait_for_work`) and Guard 3 (`render_immediate` + `send_edits`) in `webview.rs::poll_vdom`. Physical lock wait/hold measurement still required before any mutex redesign. |
| F08 | UI tasks starved downstream | P1 | Strongly supported | 1 | Implemented — device verification pending | Trace verified end-to-end (`PlaybackActor` -> `watch` / `SNAPSHOT_FG_NOTIFY` -> `tao_waker` -> Tao unconditional drain -> `poll_vdom`). F01 + F06 restore reliable wake delivery without redundant consumers or polling loops. |
| S01 | Draft overwrite and escape decoding | P1 | Confirmed | 5 | Implemented — device verification pending | **Original typing defect USER-VERIFIED FIXED on R7.3J** (normal Samsung Keyboard no longer produces `HHello`/`YYellow`/`ThiThis`). Added `initial_value` + scoped `SetInputValue` (`5304cf4`), `Route::search_route`, and IME composition guard. **Clear-button regression fixed on host:** `set_input_value` was missing from `WhytifyAudioBridge.kt::applyDom`'s allowlist and silently dropped; unified into `domAllowedOps` / `domEphemeralOps` (never replayed in `appearance`), added `composing.set(false)` on Clear/Escape, and added Kotlin-allowlist sync + clear-button regression tests in `scripts/test-dom.cjs`. Kept open until clear-button fix is verified on device. |
| P01 | Stale recovery after advance | P1 | Confirmed | 4b | Implemented — device verification pending | Added `nextRecoveryLoad: PendingLoad?` in `WhytifyAudioBridge.kt`: staged in `setNextItem`, promoted to `recoveryLoad` on `onMediaItemTransition`, cleared in `clearNextItem`/`applyLoad`. On-device disconnect recovery check pending. |
| P02 | Staging skips track setup | P1 | Confirmed | 4b | Implemented — device verification pending | Skipped speculative lookahead in `maybe_prepare_next()` for podcasts and missing locals so resume/speed/missing-local semantics are preserved; initialized `duration` and emitted `RestoreTransientPreset` on consumed staged transitions. |
| P03 | Old playback intent survives pause or removal | P1 | Confirmed | 4a | Implemented — device verification pending | Added `bump_generation()` (above `high_water_gen`) and `bump_play_request()` (`AtomicU64::fetch_add`) in `src/player/runtime.rs`. Used in `play_now`, `play_now_at`, `action = 6/7/8`, and `pause_from` (canceling `Loading`/`FindingSimilar`); `toggle_pause_from` now cancels active loads on Pause. Flaky `notification_tap_emits_open_now_playing_only_when_track_exists` fixed with bounded `drain_fx()` wait. |
| P04 | Stop preference out of sync | P1 | Confirmed | 4a | Implemented — device verification pending | Moved `media3_set_stop_on_task_removed(s.stop_on_task_removed)` into `boot::apply_extras` (Android) and removed the premature pre-commit call in `src/features/settings/playback.rs` so startup, edits, and backup restore mirror the committed value. |
| P05 | Output parameters lost or ignored | P1 | Confirmed | 4c | Implemented — device verification pending | Cached `pendingSpeed`, `pendingPitch`, and `pendingVolume` in `WhytifyAudioBridge.kt` (finite-clamped) and replayed them on `ensureController` attach. Bluetooth silence remains open/unconfirmed pending live AudioFlinger capture. |
| P07 | Unbounded queued effects | P1 | Confirmed | 4d | Implemented — device verification pending | Skipped `UiEffect::RefreshFxOverlay` on Android (desktop-only overlay) and coalesced via `fx_overlay_pending: Arc<AtomicBool>` elsewhere (`src/player/runtime.rs`). Verified via `p07_one_hour_of_ticks_never_accumulates_unbounded_overlay_effects`. |
| D03 | Podcast store omitted from shutdown and health | P1 | Confirmed | 3 | Implemented — host verified | Included `PODCASTS` in `store::health()`, `flush_all()`, `flush_all_checked()`, `flush_all_locked()`, and `halt_all()` (`src/store/mod.rs`). Verified consistent snapshot + post-restore save via `d03_podcasts_restore_preserves_subscriptions_progress_and_subsequent_saves`. |
| D04 | Premature and incomplete wipe | P1 | Confirmed | 6 | Pending | Awaiting Phase 6. |
| D05 | Undo overwrites unrelated changes | P1 | Confirmed | 6 | Pending | Awaiting Phase 6. |
| D06 | Failed saves reported as successful | P1 | Confirmed | 6 | Pending | Awaiting Phase 6. |
| D07 | Unreliable grants and URI durability | P1 | Confirmed | 6 | Pending | Awaiting Phase 6. |
| U03 | Selection retargeted on reorder | P1 | Confirmed | 6 | Pending | Awaiting Phase 6. |
| N01 | Conditional 304 rejected | P1 | Confirmed | 7 | Pending | Awaiting Phase 7. |
| N02 | Late refresh restores subscription | P1 | Confirmed | 7 | Pending | Awaiting Phase 7. |
| L01 | Six vendor hashes differ | P1 | Confirmed | 0 | Implemented — host verified | All 6 files reviewed against Git history and upstream `.crate`; `webview.rs` and `protocol.rs` detached `gen == 0` guard fixed; reviewed patches and `sources.json` reconciled; `verify-native-host.py` passes. |
| L02 | Implicit OS backup eligibility | P1 | Confirmed | 8 | Pending | Awaiting Phase 8. |
| L03 | Diagnostic gating and artwork policy gaps | P1 | Confirmed | 0, 8 | Pending | **Phase 0 portion implemented — host verified**: `lifecycle-diagnostics` feature now gates `tao` counters, `dioxus-desktop` `DiagStore`/`dx-ack-watchdog`/C symbols/`R7DIAG_ACK` JS wrapper, `src/android.rs` JNI linkage, `runtime.rs` foreground sync, `WhytifyAudioBridge.kt` ring/dump, and `WhytifyMediaService.dump()`. Fixed multi-line `build-android.ps1` hook cleanup and added numeric regex enforcement in `recordWebDiag`. **Remains open for Phase 8**: artwork/redirect privacy alignment and offline APK checks of ordinary vs diagnostic Release. |

## Medium severity (P2 — 12)

| ID | Finding | Severity | Confidence | Phase | Status | Notes |
|---|---|---|---|---|---|---|
| TH01 | Artwork timing as a trigger | P2 | Hypothesis | 7 | Hypothesis — unresolved | Dynamic artwork-based theming retained. |
| S02 | Inconsistent hints and stale results | P2 | Confirmed | 5 | Implemented — device verification pending | Added `search_policy` prop (`autocomplete="off"`, `autocorrect="off"`, `autocapitalize="none"`, `spellcheck="false"`) to `TextInput`, enabled on all 4 radio filter fields and podcast search. Added `use_signal(RequestGuard::default)` ticket gating to `RadioPage::run_search` (also invalidates on tab switch) and `PodcastsPage::do_search` (invalidates on empty clear/overlap). |
| P06 | Readiness misstates playback | P2 | Confirmed | 4c | Implemented — device verification pending | Mapped `Player.STATE_READY` in `WhytifyAudioBridge.kt::emitState()` using `c.isPlaying` instead of `c.playWhenReady` so transient suppression/focus loss never reports false `STATE_PLAYING`. |
| P08 | Repeated and stale lookahead attempts | P2 | Confirmed | 4b | Implemented — host verified | Added monotonic `lookahead_next_attempt` token on `NextPrepared` and `lookahead_failed_for: Option<(u64, String)>` in `src/player/runtime.rs` so stale completions cannot clear newer attempts and failed lookahead is not retried every tick. Fixed `playback_completion_advances_without_active_ui` assertion (`loads[1].0 > loads[0].0`). |
| D08 | Picker wait and inconsistent export | P2 | Confirmed | 3 | Implemented — device verification pending | Replaced single `android_result_slot` with bounded per-request `PendingPickers` map (`MAX_PENDING_PICKERS = 16`), action matching, and RAII `PickerCleanupGuard`; added `SafPickerActivity.onDestroy()` cancellation delivery for non-config destroys; held `lock_persistence()` + checked `flush_all_locked()` across `build_export_bytes()`. Verified on host (`d08_picker_per_request_routing_rejects_stale_and_cleans_up_on_drop`). |
| U01 | Inert Android actions | P2 | Confirmed | 7 | Pending | Awaiting Phase 7. |
| U02 | Conflicting back histories | P2 | Strongly supported | 5 | Implemented — device verification pending | Added unified `navigate_mobile_back(nav)` (`close_top_overlay` -> `pop_mobile_back_route` -> `SKIP_NEXT_ROUTE_RECORD` -> `nav.replace`), bounded `MOBILE_ROUTE_HISTORY` (`MAX_MOBILE_HISTORY = 32`), and routed header back button, `BackButton`, and Android back dispatch through it. Verified via `u02_tests::history_collapses_search_edits_dedups_tabs_and_bounds_length`. |
| U04 | Stale discovery and lyric results | P2 | Confirmed | 7 | Pending | Awaiting Phase 7. |
| U05 | Pause and completion race | P2 | Confirmed | 7 | Pending | Awaiting Phase 7. |
| N03 | Unbounded registry and search cache | P2 | Confirmed | 7 | Pending | Awaiting Phase 7. |
| L04 | Controller scope and silent JNI failures | P2 | Hypothesis | 8 | Hypothesis — unresolved | Awaiting Phase 8 investigation. |
| L05 | Raw request in parse-error trace | P2 | Confirmed | 0 | Implemented — host verified | `webview.rs::try_handle_event` now logs only `error_class`, `header_bytes`, and `body_bytes`. Verified with capturing `tracing::Subscriber` test confirming zero header/body/marker/raw-request exposure. |

## Separate performance backlog (outside the 40-finding audit inventory)

| ID | Observation | Classification | Target phase | Status | Notes |
|---|---|---|---|---|---|
| PERF-01 | Bottom navigation responsiveness & motion design (Home, Search, Library, More) | Unmeasured user performance observation | Proposed Phase 7.5 | Pending baseline | Expanded per R7.3J feedback: immediate touch feedback (<=50 ms) decoupled from destination readiness, motion token system (120–150 ms icon color, 100–180 ms press/release, 150–220 ms page entrance, 700–900 ms loader), reusable loading/skeleton components, screen retention & mutation/artwork audit, app-wide interaction consistency, and physical median/p95 + 60/90 Hz acceptance comparing ordinary vs diagnostic Release. Reference video names recorded (`WhatsApp Video 2026-12-26 at 08.48.06.mp4` / `08.49.06.mp4`; files not accessible). Keep Whytify branding, dynamic theming, and ambient backgrounds. No Phase 7.5 implementation started. |
