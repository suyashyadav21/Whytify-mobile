# Whytify Mobile — R7.6 Reliability, Data Protection & Release Readiness

Date: 2026-12-30
Branch: `r7-release-hardening`
Base HEAD: `75cb937` (R7.5 Final APK source `528ee41`)
Diagnostic APK (unchanged, **no rebuild needed**): `target/r7-evidence/r7-5-final-apk/app-release-dev-signed.apk` (`20,631,462` B, SHA-256 `89732755A7003590E4AFFF03D4AE34FB0BA5E2E020E93590AD87798855DA1BB3`)
Preserved ordinary Beta APK (unchanged): `dist/private-beta/R7.4D/Whytify-Mobile-R7.4D-Beta.apk` (`20,291,494` B, SHA-256 `2CF61EC6A71EE6A0E6555CDD5FB75738C0970DBEFDFD83D063F626F2FD78D1A7`)
Reference device: Samsung `SM-A176B`, serial `RZCYA1KNJTE`, Android `17` / API `37`, `90.0 Hz`
Evidence: `target/r7-evidence/r7-6/`

**Zero source changes, zero APK rebuilds, zero destructive actions on user data, zero pushes, zero Phase 8 edits.**

---

## 1. Recorded Final R7.5 User-Assisted Acceptance (`10/10 PASS`; Cumulative `74/74 PASS`)

Recorded strictly as user-assisted checks across development cycles (**not** 74 independent tests of the latest APK):
- `R7.4C`: `31/31 PASS`
- `R7.4D`: `13/13 PASS`
- `R7.5 Batch 1`: `12/12 PASS`
- `R7.5 Batch 2`: `8/8 PASS`
- **`R7.5 Final`: `10/10 PASS`** (`A01`–`A04` `4/4`, `B01`–`B04` `4/4`, `C01`–`C02` `2/2`; zero observations).
- **Closed:** `R7.5-UI03` user-visible acceptance (distinguished from the earlier automated `2.5 s` screenshot limitation where `<img class="ow-np-preblur">` hadn't yet arrived — no backdrop telemetry added).
- Planned R7.5 optimization work is **CLOSED**; unmet quantitative targets remain open (Section 7). General UI/UX walkthrough recordings remain skipped.

---

## 2. Complete Outstanding-Test Matrix (`D01`–`D08`, `F01`–`F08`, `P05`)

| ID | Original Defect | Existing Implementation / Source | Synthetic / Host Tests | Physical Evidence | Remaining Gap & Risk | Status | Source Change Needed? |
|---|---|---|---|---|---|---|---|
| **D01** | Post-restore write lost | `Store::replace_committed_locked` (`src/store/handle.rs:214`), `backup.rs:306` | **PASS** (`d01_post_restore_revert_to_pre_restore_value_is_persisted_on_disk`, `d01_removed_sidecar_recreated_after_restore_is_persisted`, `restore_drains_delayed_save_and_serializes_concurrent_update`) | Safe Backup UI open/dismiss PASS | Physical export → mutate → restore → reopen requires **isolated profile** (P1) | Newly verified (host); blocked (physical) | No |
| **D02** | Abandoned restore suspends actor | Process-owned `tokio::spawn(run_restore_transaction)` + `BACKUP_RESTORE_IN_FLIGHT` RAII + `BackupPrepare`/`BackupFinish` (`backup.rs:306`, `runtime.rs`) | **PASS** (`d02_backup_prepare_rejects_overlap_and_stale_finish_cannot_resume`, `rollback_precedes_waiting_store_write`, `failed_rollback_preserves_recovery_marker_and_snapshots`) | Safe Backup UI open/dismiss PASS | Physical interrupted restore requires **isolated profile** (P1) | Newly verified (host); blocked (physical) | No |
| **D03** | Podcast store omitted from shutdown/health | `PODCASTS` in `store::health`/`flush_all`/`halt_all` (`src/store/mod.rs`) | **PASS** (`d03_podcasts_restore_preserves_subscriptions_progress_and_subsequent_saves`, `wipe_and_backup_cover_podcasts_store_and_pod_files`) | None destructive | Physical podcast backup round-trip requires **isolated profile** (P2) | Newly verified (host); blocked (physical) | No |
| **D04** | Premature / incomplete wipe | `check_wipe_target` + `.whytify-wipe-pending` bounded JSON journal + `symlink_metadata` check (`datadir.rs:119-160`, `wipe.rs:27-75`) | **PASS** (`d04_interrupted_wipe_recovers_only_owned_files_and_keeps_foreign_content`, `d04_malformed_or_oversized_wipe_journal_never_authorizes_recovery`, `refuses_home_and_roots`, `locked_files_are_reported_and_do_not_abort_the_wipe`) | None destructive | **`recover_pending_wipe` has `#[allow(dead_code)]` / no startup caller** (resumes on manual retry only; do not auto-wipe silently on boot); physical wipe requires **isolated profile** (P2) | Partially verified (host); confirmed gap (no auto-caller) | No (design choice — defer) |
| **D05** | Undo overwrites unrelated changes | Checked `write_pre_merge_backup` + exact-state `try_undo_merge` (`duplicates.rs`) | **PASS** (`d05_undo_rejects_intervening_edits_and_preserves_newer_state`, `list_and_load_pre_merge_backup_restores_library`) | None destructive | Physical undo conflict check requires **isolated profile** (P2) | Newly verified (host); blocked (physical) | No |
| **D06** | Failed saves reported as successful | `Store::update_with_gen` + `wait_for_commit` (`handle.rs:122,171`); awaited in `NewPlaylistDialog` (`new_dialog.rs:165`) & `AddToPlaylistDialog` (`playlist_dialog.rs:151`) | **PASS** (`d06_generation_commit_acks_reopen_and_rejects_write_failure`, `d06_classify_commit_ack_distinguishes_scheduled_committed_and_failed`, `persistence_failure_reports_error_and_retry_creates_exactly_one_playlist`) | Real-device playlist creation & restart persistence PASS (`R7.4D`) | Secondary callers (`smart.rs:334`, `duplicates.rs:498,584`, `backup.rs:682`, `save_dialog.rs:21`, `playlist_dialog.rs:19`) report accepted/scheduled rather than awaiting disk commit (P2) | Partially verified | No (optional polish) |
| **D07** | Unreliable SAF grants & URI durability | `persistGrant` returns `Boolean` (`SafPickerActivity.kt:230`), `prefsLock` + `commit()` (`LocalLibraryScanner.kt`), atomic `android-uris.json` (`loader.rs`) | **PASS** (`d07_uri_map_persists_atomically_rejects_bad_uris_and_rolls_back_on_error`) | Real-device import & restart persistence PASS (`R4`/`R7.4D`) | Physical revoke/regrant of a **generated test folder** requires fresh Debug helper + separate approval (never revoke user grants) (P1) | Newly verified (host); blocked (physical) | No |
| **D08** | Picker wait & inconsistent export | Bounded `PendingPickers` (16), action match, `PickerCleanupGuard` (`backup.rs:60-108`), `onSaveInstanceState` + `onDestroy` cancel (`SafPickerActivity.kt:70,252`), locked export (`backup.rs:142`) | **PASS** (`d08_picker_per_request_routing_rejects_stale_and_cleans_up_on_drop`) | Safe UI open/dismiss PASS | `onDestroy` checks `pickerPending` (not `permissionPending`); physical Activity recreation & real export require **isolated profile** (P2) | Partially verified | No |
| **F01** | Queued Poll stranded after wake | Unconditional FIFO drain (`USER_EVENT_DRAIN_BUDGET = 64`), `poll_once` (`tao`) | **PASS** (host tests) | Smoke PASS (`tao 566/566 q=0`) | Natural-use monitoring (≥2 h incl. ≥30 min hidden) | Partially verified (no freeze repro) | No |
| **F02** | Missing ACK blocks rendering | Typed `EditFlushPoll`, independent `AckTimer`, `RecoveryController` (`edits.rs`) | **PASS** (`ack_timer_wakes_independently_when_foreground_and_disarms_cleanly`, `recovery_controller_bounds_attempts_and_resets_only_on_verified_healthy`) | Smoke PASS (`eq=70/70`, `last_ack=16 ms`) | Natural-use monitoring | Newly verified (host); monitoring open | No |
| **F03** | Canceled/stale ACK accepted | 24 B header + 25 B LE ACK (`edits.rs`) | **PASS** (`ack_validation_rejects_malformed_stale_and_mismatched_frames`, `canceled_outcome_never_maps_to_applied`) | Smoke PASS (`ed=0 ec=0 stale=0`) | Natural-use monitoring | Newly verified (host); monitoring open | No |
| **F04** | Listener restart / handshake stalls | Atomic `ServerLocation.version`, 5 s handshake timeout (`edits.rs`) | **PASS** (`listener_location_script_updates_observed_version_atomically`) | Smoke PASS (`ws_c=1 ws_cl=0 ws_e=0`) | Natural-use monitoring | Newly verified (host); monitoring open | No |
| **F05** | Ambiguous / missing diagnostics | 128-ring + `Service.dump()` + Web/Ack ring | **PASS** | Smoke PASS (`service-dump-smoke.txt`) | None | Previously verified; newly confirmed | No |
| **F06** | False foreground transitions | Ordered `action=4/6/8`, `SNAPSHOT_FG_NOTIFY` (`runtime.rs`) | **PASS** (`network_recovery_never_falsifies_foreground_and_resume_wakes_waiters`) | Smoke bg→fg PASS | Natural-use monitoring | Newly verified (host); monitoring open | No |
| **F07** | Lock contention / starvation | Fail-closed `RUNTIME_LOCK` + wait/hold counters (`webview.rs`) | Audited | Smoke `max_wait_us=6444 / max_hold_us=48551` | Hypothesis unresolved; monitor during live freeze | Hypothesis — unresolved | No |
| **F08** | UI tasks starved downstream | Trace-verified wake chain (`PlaybackActor → watch → tao → poll_vdom`) | **PASS** (`runtime::` `24/24`) | Smoke PASS (`ev=220 ev_st=0`) | Natural-use monitoring | Newly verified (host); monitoring open | No |
| **P05** | Bluetooth silence / FX session | `handleAudioFocus=true`, `attachedSessionId` cleanup, cached speed/pitch/volume (`WhytifyMediaService.kt:23-152`) | **PASS** (code audit + `audio_param_err` logging) | BT enabled (`1`), routed to `speaker(2)` (no active A2DP headset connected) | Requires connected BT headset + live `AudioFlinger` capture if silence recurs | Not reproducible (no A2DP connected) | No |

---

## 3. Host Verification Results (Zero Source Changes — Targeted Re-Run)

- **`cargo test -- store:: backup d01_..d08_ p05_..p08_ wipe new_dialog u03_`:** **`109 passed; 0 failed; 0 ignored`** (`1.50 s`).
  - Covers v1/v2 backup round-trips, invalid schema/newer version/bad queue/oversized stream rejection, proxy/signed/credential URL exclusion, `D01`–`D06` failure-injection/journal/undo/durability, `D08` picker routing/drop cleanup, podcasts migration & restore, settings v0–v13 migrations, and `persist.rs` atomic/locked/corrupt file handling.
- **`cargo test -- player::loader:: player::runtime::`:** **`24 passed; 0 failed; 0 ignored`** (`0.66 s`).
- **`cargo test -p dioxus-desktop --lib edits::`:** **`8 passed; 0 failed; 0 ignored`** (`0.16 s`).
- **Total newly executed synthetic tests:** **`141 passed; 0 failed; 0 ignored`** (prior full `cargo test` at `528ee41`: `558 passed; 0 failed; 7 ignored`, `DOM 14/14`, `verify-native-host 314`, Clippy & ARM64 PASS).

---

## 4. Non-Destructive Physical Smoke Verification (`SM-A176B`, Installed `528ee41`)

- **Pre-test audio snapshot:** `bluetooth_on=1`, routing on `speaker(2)` (no A2DP headset attached); `PLAYING_BEFORE=False` (zero playback interrupted).
- **Cold launch:** **`385 ms`** (`<600 ms` **PASS**), `MediaSession=NONE(0), position=0` (**no autoplay**).
- **Smoke workflow:** 4 cached tab cycles (`PASS`), `Search` type `"Hello"` + `X` clear (`SEARCH_TYPED=True`, `CLEARED=True`), `NowPlaying` open/dismiss (`NP_OPEN=True`), `Settings → Storage/Backup` open/dismiss (`BACKUP_UI=True`, **zero export/import/replace/wipe triggered**), bg→fg transition (`PASS`).
- **Diagnostics (`target/r7-evidence/r7-6/service-dump-smoke.txt`):**
  - `eq=70 ew=70 ea=70 ed=0 ec=0 stale=0 doc_r=1 doc_b=1 ws_c=1 ws_cl=0 ws_e=0`.
  - `last_ack_lat_ms=16 ms`, `pr_s=556 pr_ok=556 pr_e=0`, `pob=0`, `ev=220 ev_st=0`, `ipc=9 ipc_st=0`.
  - `tao send_s=566 send_ok=566 send_err=0 wake=566 q=0`.
  - `lock max_wait_us=6444 max_hold_us=48551`, `failures:` empty.
  - **`FINAL_ERR_LINES=0`, `MAIN_PID_SAME=True` (`4676`), `WV_PID_SAME=True` (`4789`), `FI_SAME=True`, `PERMS_SAME=True` (8/8).**
- **Device integrity:**
  - `SETTINGS_DIFF`: `system.screen_brightness: PRE='94' POST='63'` (**adaptive auto-brightness active**: `system.screen_brightness_mode=1` untouched by script). All other 20 tracked settings **exact match**.
  - `SDCARD_LEFTOVERS=` empty; display put to sleep (`keyevent 223`).

---

## 5. Preserved Ordinary Beta Status & Smoke-Test Plan

- **Preserved artifact (verified byte-for-byte unchanged):**
  - `dist/private-beta/R7.4D/Whytify-Mobile-R7.4D-Beta.apk` (`20,291,494` B, `2CF61EC6A71EE6A0E6555CDD5FB75738C0970DBEFDFD83D063F626F2FD78D1A7`).
  - All 4 companion files (`README-TESTERS.txt`, `KNOWN-ISSUES.txt`, `BUG-REPORT-TEMPLATE.txt`, `SHA256SUMS.txt`) verified intact.
  - **Runtime status:** **PENDING** (not installed over `R7.5 Final` diagnostic APK; no tester report received yet).
- **Concise Ordinary Release Candidate Smoke-Test Plan (for future release cut):**
  1. Fresh install on a clean/secondary device (verify launcher icon, splash, no diagnostic markers).
  2. Cold/warm startup & Cover/Gece/Kağıt theme behavior.
  3. 4-tab navigation, Android Back, and overlay dismissal.
  4. Search typing, IME, suggestions, and `X` clear.
  5. Playlist & smart playlist creation, editing, multi-rule remove, and restart persistence.
  6. Playback controls, artwork transitions, locked-screen playback, and natural track advance.
  7. Local music import (SAF folder/files) and restart persistence.
  8. Backup interface open/export/restore (on synthetic data).
  9. Confirm absence of `R7Diag*` / `Service.dump()` diagnostic hooks.

---

## 6. Three-Part R7.6 Closure & Phase 8 Readiness Verdict

1. **Implementation closure:** **COMPLETE** (zero critical data-loss defects; zero source changes needed).
2. **Verification closure:** **PARTIAL** (host synthetic `141/141 PASS` + non-destructive `SM-A176B` smoke `PASS`; physical destructive `D01`–`D05` round-trips, `D07` test-folder SAF revoke/regrant, connected A2DP `P05`, and ordinary Beta runtime smoke remain open pending isolated profiles/consent/tester).
3. **Release readiness / Phase 8 recommendation:** **`CONDITIONAL GO` for Phase 8** (`L02` OS backup policy, `L03` artwork/redirect privacy alignment, `L04` controller scope/JNI errors, API 26–36 compatibility + `tao` `getCurrentWindowMetrics()` guard, JDK lint hygiene, and production signing/package cutover planning).
   - **Conditions retained:** ordinary Beta APK runtime check before public release; isolated-profile destructive/SAF tests before production GA; natural-use freeze & BT silence monitoring; open quantitative performance targets (`<10%` 90 Hz jank, `<100 MiB` settled WV PSS, true `WARM`, touch-to-present, DSP `<15%`).

### Remaining Checks Requiring Isolated Environment or User Action
- **Isolated Android profile / secondary device:** physical `D01`–`D03` export/mutate/restore/reopen, `D04` wipe journal recovery, `D05` undo conflict, `D06` simulated disk-full/read-only retry, `D07` test-folder SAF grant revoke/regrant (with Debug helper), `D08` Activity recreation during picker.
- **User with connected Bluetooth headset:** listen normally; if silence recurs, pause before resetting FX and capture `dumpsys media.audio_flinger` + `dumpsys audio`.
- **Trusted ordinary Beta tester:** run preserved `R7.4D` Beta APK smoke check and return `BUG-REPORT-TEMPLATE.txt`.

**Stopped cleanly after R7.6 verification.** Ready for your go/no-go on Phase 8.
