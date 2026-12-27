# R7 implementation plan for review

This is a proposal for Gemini after explicit approval. No implementation has begun. Baseline r7-release-hardening at 13d5db0. Keep the existing diagnostic APK and evidence. [Findings and source ranges](R7_RELIABILITY_AUDIT.md) and [freeze mechanism](R7_FREEZE_ROOT_CAUSE_ANALYSIS.md) define the baseline. [Physical acceptance](R7_PHYSICAL_ACCEPTANCE.md) defines tests to run only with permission.

## Common contract

Paths are relative to the mobile checkout. D = vendor/dioxus-desktop-0.7.10/src, C = vendor/dioxus-core-0.7.10/src, T = vendor/tao-0.34.8/src/platform_impl/android, W = vendor/wry-0.53.5/src/android, R = src/player/runtime.rs, F = src/features, K = android/src/main/kotlin/com/suyashyadav21/whytify/poc, B = K/WhytifyAudioBridge.kt, M = K/WhytifyMediaService.kt.

Each numbered phase is independently reviewable. Use smaller local changes within a phase. Stop at its gate and report test output, remaining uncertainty, diff and rollback implications. Do not batch unrelated changes into an APK. Rollback means reverting only the phase's own reviewed source changes, preserving evidence, user data and unrelated work. Keep file formats backward compatible. If compatibility or privacy would be weakened, hold release. No new dependencies, IDs, signing changes, raw logs, external services or broad storage permission. Preserve AudioFocus, the one actor, process-owned session and renderer-independent playback.

For changed Rust use inline tests, cargo fmt --check, cargo clippy --all-targets -- -D warnings and cargo test per AGENTS.md. Check modified vendor crates separately, including Android cfg and ordinary and diagnostic variants. Use npm ci and npm run css from tools only when styles change. Use the maintained scripts/build-android.ps1 and physical acceptance for Android changes after authorization. Never silently count host mocks as Android acceptance. Do not use node --test with an unrestricted glob. Follow docs/BUILD.md and check each PowerShell exit code. Preserve licensing, reviewed deltas and provenance per docs/NATIVE_HOST_PATCHES.md.

## Release blocker contracts

Use the path aliases above. Each arrow follows the audited implementation. Freeze candidates require physical attribution separately. Tests below are required after correction.

- **F01** C/virtual_dom.rs:445–474 wait_for_work → D/waker.rs:23–35 wake_by_ref → T/mod.rs:416–419 send_event → :358–382 poll → :123–125,295–305 run_return → D/launch.rs:40–42 → D/app.rs:436–442. Every accepted live-window Poll must reach dispatch without another producer. Inject a competing lifecycle fd and timeout after one ACK, then two dirty updates sharing one wake. Require progress with bounded fairness. No periodic polling workaround.
- **F02** D/webview.rs:589–626 poll_vdom → D/edits.rs:548–562 poll_edits_flushed waits on handle_connection:804–841 → pinned interpreter native.js:1 waitForRequest → Blob conversion → rafEdits → flushQueuedBytes → run_from_bytes → markEditsFinished. Each pending edit must reach verified success or explicit failure. Withhold a frame while hidden, resume, then separately reject conversion and throw mid-mutation. Require exactly one late success or bounded visible recovery. No fabricated completion or hidden reset.
- **F03** D/protocol.rs:297–304 initialize/socket → D/app.rs:296–323 begin/remount → D/edits.rs:534–562,818–889 send, receive and drop. Only the exact active session and batch may advance the DOM. Inject an old timer, delayed Blob, surplus ACK and disconnect before reply. Require stale replies ignored and uncertain state fenced until fresh empty remount. Ship both ends together. Never replay partial edits.
- **D01** F/settings/backup.rs:249–318 commit_backup_restore → src/store/backup_tx.rs:114–206 commit_file_ops → src/store/handle.rs:118–135 update_locked → :255–307 write_now/write_files. Cache and acknowledged generation must represent durable bytes. Return A→B→A before debounce and reopen after flush, including removed sidecars and rollback. Require A. No cache adoption before durable commit.
- **D02** F/settings/backup.rs:487–505 scoped spawn → :233–246 BackupPrepare → R:502–531,580–588 suspend → blocking transaction → F/settings/backup.rs:319–339 BackupFinish → R:2060–2071 finish_backup_restore. C/runtime.rs:183–188 can remove the initiating task. Each accepted operation must end once under independent ownership. Drop UI at each await, fail prepare delivery and fail commit. Require actor usability, no autoplay and no release during an active worker. Never rely on a UI destructor or timeout alone.

See the [six individual vendor deltas](R7_RELIABILITY_AUDIT.md#native-host-provenance) before editing the host.

## 0 · Establish trustworthy evidence and provenance — F05, L01, L03, L05

**Dependency and objective.** First preserve a frozen H capture if available and allowed. Resolve the six-file verifier failure before extending host patches. Distinguish lost dispatch, pending ACK, renderer replacement and lock delay after hours of playback.

**Implementation.** Review D/{app,edits,launch,protocol,waker,webview}.rs against patches/native-host/sources.json, pinned upstream and changes through 57f529e. Reconcile reviewed deltas using scripts/verify-native-host.py. In D/edits.rs DiagStore::mark_edit_sent, mark_edit_ack, mark_edit_dropped, mark_poll_blocked, format_summary and WryQueue::send_edits, allocate a diagnostic sequence before queue publication and carry it in the message. Old worker completion cannot overwrite a new pending record. Separate queued, written, ACKed, canceled and applied stages. Give document readiness a distinct reason. Record monotonic timestamps and durations separately.

Instrument T/mod.rs EventLoopProxy::send_event and EventLoop::run_return, D/waker.rs, D/launch.rs Poll dispatch, D/webview.rs poll_vdom and try_handle_event. Track counts before enqueue and at dispatch, queue depth, OS result, last lock entry/acquisition/release, work/render entry and exit by window. Keep independent counters for a waiting sender and completed sends. A dispatch can race send return. In D/protocol.rs instrument NativeInterpreter conversion, actual frame entry, run, send result, socket identity and visibility. Carry only numeric stage, epoch and counter fields through scripts/build-android.ps1, B.recordWebDiag/dumpDiagnostics, M.dump and src/android.rs. Preserve a bounded latest record per active operation and recent failures even after routine sampling expires. Remove whole-request error logging. Never wait on the VDOM mutex in a dump.

**Tests and gate.** Reorder ACK before publication return and old drop after reset. Run >10,000 frames, jam locks, exceed ring and buffer limits and check numeric redaction. Produce unambiguous classifications without fabricating wire correlation where the original protocol lacks it. Verify clean native manifest and explicit diagnostic gates. **Rollback and stop.** Retain original H artifact. Revert observer changes if they alter scheduling, ordinary builds or privacy. Stop on unexplained vendor deltas. No automatic recovery in this phase.

## 1 · Make progress independent of wake result — F01, F06, F07, F08

**Dependency and objective.** After 0. Keep changes to Tao delivery separate from app lifecycle corrections. Prove queued events make progress without a second wake.

**Implementation.** In T/mod.rs poll, EventLoop::run_return and EventLoopProxy::send_event distinguish NDK callback from lifecycle pipe. Use ndk 0.9 poll_once variants for Poll, Wait and WaitUntil. Preserve timeout cause, exit semantics and thread ownership. Service registered OS work and inspect queued events every live turn before sleeping, including the initial turn. Bound the batch and guarantee another nonblocking turn when work remains. Keep FIFO and handle disconnection explicitly. Never depend on is_empty alone to synchronize a sender. Preserve lifecycle priority without starving user messages.

In B.registerNetworkCallback, registerLifecycle and onTransportPersist, src/android.rs nativeOnTransport, src/player/native_bridge.rs AndroidEvent and R handle_native_event split ordered visibility from recovery eligibility. Include attachment and sequence. In F/player/mod.rs PlayerRoot and src/player/controller.rs remove stale UI ownership, wake waiters on visibility and consume latest state on resume. Do not use render activity as foreground proof. D/webview.rs poll_vdom must revalidate readiness and document under the final guard. Capture delays before redesigning mutex ownership. Keep guard sections short and avoid synchronous callbacks to Android under locks.

**Tests and gate.** Port the transport.py simultaneous lifecycle/wake sequence to a deterministic result adapter. Cover input, NDK callback, timeout, enqueue across sleep boundary, self-waking load, closed receiver and idle CPU. One queued Poll reaches the right window without a rescue event. Stop → connectivity → delayed effect stays hidden. Resume with no new snapshot still reconciles. Active watch count remains one. No per-tick rescue, synthetic events or forced background render. **Rollback and stop.** Revert delivery and visibility independently on starvation, high idle CPU or lifecycle regression. Stop and reclassify any remaining freeze with stage evidence.

## 2 · Make mutation delivery fail explicitly — F02, F03, F04, F07

**Dependency and objective.** After 0–1. First demonstrate failed delivery entering a distinct state. Then implement bounded resynchronization. Review protocol design before changing both ends.

**Implementation.**

1. In D/edits.rs EditWebsocket::accept_loop, handle_connection and WryQueue::poll_new_edits_location publish one location tuple with version, URL and expected key before wake. Observe and subscribe without a lost-notify gap. Apply bounded handshake deadlines and admission limits. Clear handshake-only deadlines before normal frames. Isolate per-peer errors, close obsolete readers, handle clone/send errors and maintain token-aware cleanup.
2. In D/protocol.rs document serving and JS setup, D/app.rs handle_initialize_msg, D/launch.rs IPC and D/edits.rs reset_for_document/begin_document, create a fresh document identity even on same-Activity reload. Match both initialize and authenticated socket, in either order, before initial remount delivery. Preserve W/binding.rs attachment checks. Bind the existing ephemeral authentication to the document. A diagnostic counter alone is not authentication.
3. Implement a paired Android transport adapter in the maintained vendor patch. No Cargo registry edits. Capture immutable socket instance, document and batch ID across conversion, frame callback, mutation and reply. Isolate queued bytes per session and check ownership again before each asynchronous continuation. Assign one monotonic in-flight batch. Match exact version, session and batch on receipt. Reject wrong key, stale, malformed, duplicate and out-of-order replies. Explicit conversion/application failure closes or reports failure. A send returning normally is insufficient. Never acknowledge a failed or partially applied mutation.
4. Return a typed result from WryQueue::poll_edits_flushed to D/webview.rs poll_vdom. Cancellation, missing sender, failed write or uncertain application enter invalid state. Halt incremental edits until a fresh, empty renderer receives a retained-scope remount via C/virtual_dom.rs remount_in_empty_renderer. Retire old sockets and outstanding callbacks exactly once. Do not reuse a dirty DOM, replay old bytes or create a second actor. Verify the real Wry attachment and empty-root path before reusing any reload API.
5. Monitor outstanding work independently of Dioxus tasks. Age only while the current attachment is actually visible, including resume grace. Use a measured threshold and one bounded recovery attempt per incident, plus a process-level circuit breaker across new documents. Marshal recovery to the owning event loop. Capture stage before action. Permit a valid late ACK only before invalidation. Provide an explicit retry state outside the stalled renderer if resync fails. No restart of playback or automatic infinite reload.

**Tests and gate.** Reproduce withheld, delayed, missing and wrong ACKs, conversion rejection, thrown mutation, closed send, ordering around auth and initialize, restart, orphan worker, old callback and same-ID replacement. Force reset between queue, work and render. Run real bytecode on a fresh integration DOM in addition to stubs. Check callbacks, signals, active route, focus, one watch and one native receiver after 20 remounts. No hidden reset or acceptance of canceled edits. **Rollback and stop.** Roll back the protocol pair together. Stop if a clean renderer, retained user state or exactly-once application cannot be demonstrated. Do not ship a timeout that simply clears pending.

## 3 · Make restore durable and independent of UI lifetime — D01, D02, D03, D08

**Dependency and objective.** Independent release blocker. Can be isolated from host changes after baseline preservation. Do this before testing any real restore or wipe.

**Implementation.** In src/store/{handle,backup_tx}.rs Store::update_locked, write_now, write_files and commit_file_ops, prepare all bytes and validate every store before commit. Publish memory and authoritative file-cache state together under the existing gate, including removed sidecars. Keep disk and memory failure outcomes distinct. Reconcile any post-commit failure from the committed transaction. Preserve atomic rename, sync and startup recovery.

In F/settings/backup.rs commit_backup_restore, BackupCard and R run/handle_command/finish_backup_restore move transaction ownership to a process runtime independent of the page. Correlate prepare and finish by ID. Reject overlapping operations. Await the blocking worker to termination even if UI is dropped. A lost prepare receiver must not strand the actor. Prioritize stop/removal, account for terminal results and fence old asynchronous producers. Do not hold the persistence gate over UI, JNI, actor awaits or joins. Include podcasts in src/store/mod.rs health, flush_all and halt_all with error reporting. Use one consistent snapshot in build_export_bytes. Replace android_result_slot/wait_android_backup with bounded per-request state and terminal cleanup in K/SafPickerActivity.kt report, handleBackupImport and handleBackupExport. Abandonment must not discard a live picker result for another request.

**Tests and gate.** Invert store.py into production-type inline A→B→A and sidecar tests. Inject I/O faults before and after every transaction step, reopen, and drop the component at each await. Assert one terminal result, no lost writes, usable actor, no autoplay, coherent export, and truthful health for all stores. **Rollback and stop.** Preserve journals and the last readable fixture. Revert only compatible source changes. Stop immediately on ambiguous recovery or if a timeout could release active writers.

## 4 · Preserve playback intent and actual output — P01–P08, F06

**Dependency and objective.** Use phase 1 visibility and phase 3 persistence semantics. Stop and pause must dominate older work, including work that has already left the actor.

- **4a — P03, P04.** R PlaybackHandle::send, handle_native_event, pause_from, toggle_pause_from, on_load_resolved, on_queue_end, save_before_exit, src/player/controller.rs and F/tracks/actions.rs. Allocate intent at origin, carry through resolution and check on actor receipt and native execution. Reserve generations above staged and in-flight work. Invalidate old pending play, retry, similar, reconnect and stage operations on explicit stop or removal. Preserve newer explicit requests. In B.handleTaskRemovedFromService, ensureController and M.onTaskRemoved capture valid position before teardown, clear pending work, acknowledge durable completion asynchronously and avoid reconnect until requested. In F/settings/{playback,boot,backup,mod}.rs Playback, commit, apply_stored, commit_backup_restore and Settings, synchronize the effective persisted setting to B.setStopOnTaskRemoved at startup, change and restore. Report failure and refresh stale UI. Test opposite restored setting, failed write and delayed callbacks. Off retains active media. On stops once, reopens paused at saved position and never loads stale content.
- **4b — P01, P02, P08.** R maybe_prepare_next, on_next_prepared, invalidate_lookahead, start_current, on_load_resolved and handle_native_event with src/player/state.rs LookaheadGuard, B.setNextItem, clearNextItem, onMediaItemTransition, emitState and applyLoad. Bind the full descriptor to an entry and unique attempt. Confirm native staging or reject it explicitly. Promote only the matching item. Align duration, episode position/speed, loudness, transient reset, missing media, capabilities, scrobble, wake source and recovery data with explicit loading. Skip speculative staging where equivalent semantics are unavailable. Bound failed attempts separately. Preserve current-index pruning and repeat/shuffle rules. Test A→B→C, repeated IDs, repeat-one, wrap, live reorders, controller replacement, failed attempts and episode→music. No duplicate load, advance or wrong-title recovery.
- **4c — P05, P06.** R AndroidPlaybackBackend, src/player/{engine,effects}.rs cmd and effect pushes, B.setVolume/setPlaybackParams/registerService/emitState, M.applyEqualizer/applyBassBoost/onAudioSessionIdChanged/updateWakeMode. Maintain a versioned desired output with explicit neutral reset, linked to session, item and user preferences. Observe actual isPlaying, suppression and effect availability separately from requested play. Reapply on attachment and session/route changes. Preserve AudioFocus, noisy handling and safe limits. Gate unsupported A–B actions in F/player/state.rs and src/ui/js.rs. Test null→ready, extreme legal gain, muted transitions, unsupported devices, reconnect and one effect at a time. No hidden volume change. Bluetooth attribution remains open until measured.
- **4d — P07.** R emit_effect, on_time, publish_snapshot and F/player/mod.rs PlayerRoot. Coalesce replaceable position and appearance work, preserve ordered terminal outcomes and actor commands. Measure queue-copy cost before sharing immutable queue data. Test one virtual hour without UI drainage. Pending replaceable work stays bounded and the first resumed render converges to current state.

**Rollback and stop.** Revert each substep coherently across JNI boundaries. Stop on unintended playback, lost position, duplicated consumption, unexpected loudness or loss of background controls. Do not use automatic FX reset as a cure.

## 5 · Preserve search text, IME and navigation — S01, S02, U02

**Dependency and objective.** Independent host tests first. Validate on the corrected host. Establish a single owner for focused text and an explicit owner for navigation.

**Implementation.** In src/ui/input.rs SearchInput and TextInput add a field-specific search policy. Preserve type=search and emit autocomplete=off, autocorrect=off, autocapitalize=none and spellcheck=false using syntax verified against pinned Dioxus and actual DOM. Keep the focused node mounted and uncontrolled by late render values. Seed it once and mirror the raw draft, selection and composition separately from normalized lookup. Preserve preedit and final manual IME candidates. Ignore composing Enter, deduplicate compositionend/input and submit current committed text. Do not force selection on every render. Reapply a selection only on legitimate restoration to a matching draft.

In F/search/page.rs Search/use_search and F/search/idle.rs go, invalidate earlier results synchronously on edit, tab or explicit intent. Maintain 250 ms live lookup and local results. Match the submitted term, result ticket and tab before history or any play action. Never infer submission from an obsolete Phase::Done. In F/mobile.rs MobileShell/NavItem, src/routes.rs and F/shell/pages.rs BackButton, snapshot raw drafts for navigation without per-key route replacement. Encode percent once and consume only intentional destinations. Route header/system/page back through one overlay-first operation with an actual fallback in B.dispatchAndroidBack. Separate F/radio.rs RadioPage Top/results and guard both it and F/podcasts.rs PodcastsPage against late success, error and loading completion. Keep generic editors unchanged.

**Tests and gate.** Run the acceptance composition matrix and delay A until after AB. Compare UTF-16 selections, raw text and request ownership through rerenders, history, keyboard reopen and transitions. Check rendered attributes and provider EditorInfo. If one keyboard still edits independently, isolate with a minimal same-provider input and evaluate a scoped WebView adapter separately. Never alter system settings, suppress manual candidates programmatically or strip punctuation. **Rollback and stop.** Revert field and route changes together if IME, history, paste, caret or deep links regress. Stop before platform-wide keyboard changes.

## 6 · Protect user data and selection — D04–D07, U03

**Dependency and objective.** After 3. Make every durable and destructive operation explicit and attributable to the correct item.

**Implementation.** Validate ownership and marker before F/settings/privacy.rs WipeDialog calls F/settings/wipe.rs quiesce/wipe_own_data. Use src/store/datadir.rs and an explicit owned-file inventory including native caches, mappings and preferences. Stop producers before deletion. Preserve unrelated media and report refusal or partial cleanup accurately. In F/tracks/state.rs update_library return accepted and durable outcomes. Propagate to F/tracks/playlist_dialog.rs add_tracks_to/create_playlist_with, F/album/page.rs Loaded, F/settings/backup.rs BackupCard and F/library/duplicates.rs DuplicatesPage. Require write_pre_merge_backup before apply_merge. Detect revision conflicts or use a narrow inverse for Undo. Validate entry identity including duplicate occurrences in F/tracks/list.rs TrackList and callers F/library/{song_tabs,playlist_page}.rs before actions.

In K/SafPickerActivity.kt onActivityResult/persistGrant and LocalLibraryScanner.kt source reconciliation, src/player/loader.rs register_android_uris and R finish_local_library_batch, distinguish durable grants, temporary access, missing and failed mappings. Serialize and atomically persist verified mappings. Do not promote incomplete scans to complete. Resolve the D07 permission discrepancy with the owner before changing historical access.

**Tests and gate.** Temporary stores only. Refused wipe leaves stores usable, accepted fixture cleanup keeps foreign files, undo preserves subsequent likes/queue, read-only save shows no success, reorder cannot retarget selection, denied grant or failed rename cannot report durable success. **Rollback and stop.** Preserve prior mappings and migration evidence. Stop on any risk to original media, access or a real user profile.

## 7 · Resolve provider races, misleading controls and measured cost — N01–N03, U01, U04, U05, TH01

**Dependency and objective.** After store outcomes and playback identity. Change one subsystem per review.

**Implementation.** In src/backend/radio.rs open_pinned_stream_inner handle conditional 304 before redirect policy. In src/backend/api.rs podcast_refresh_feed/podcast_refresh_all, src/store/podcasts.rs and F/podcasts.rs PodcastsPage, check current membership, generation and opt-in at commit. Bound src/backend/podcasts.rs search_itunes/remember_episodes while pinning needed playback. Guard F/home/discover.rs DiscoverRows and F/player/lyrics_state.rs request/fetch_task/set by region, target and current permission. Carry operation-specific cancellation through F/downloads/mod.rs drain/pause/resume and src/backend/media_download.rs keep_download/download_soundcloud/download_podcast. Test stale successes and failures, unchanged feeds, disable/unsubscribe, duplicate retries and late final chunks.

In F/settings/{storage,watched,privacy,about}.rs Storage, WatchedFoldersCard, Privacy and About and F/library/playlist_page.rs change_cover/PlaylistView, F/library/export.rs export_playlist, F/library/downloads_tab.rs and F/tracks/menu.rs callers of downloads::export, gate inert actions. No filesystem workarounds or new permissions. Test every enabled Android action, including back and cancellation.

For TH01 measure src/theme/mod.rs use_ambient_theme, src/backend/palette_net.rs palette_for/Cache::save, src/theme/script.rs, B.applyDom and android/src/main/assets/whytify-dom.js. Only optimize demonstrated costs. Coalesce duplicate jobs and move blocking persistence off the rendering path if measured. Keep generation guards, Cover, logos, fixed accents, motion controls and ambient layers.

**Gate, rollback and stop.** Require stable memory counts, no stale publication, no unintended requests, no inert actions and equal host progress across the theme matrix. Revert isolated provider or UI change on compatibility loss. Stop if a change needs new network approval, service, permission or UX decision.

## 7.5 · UI/UX, Motion Design, and Performance Optimization (proposed; separate from 40-finding audit inventory)

**Status.** **7.5A, 7.5B & 7.5C closed** (`04df9ac`); **`R7.3L` optimized comparative diagnostic APK built & offline-verified** (awaiting install approval for **7.5D**). Subphases: **7.5A** (Audit), **7.5B** (Perf — `a047c7c`–`eac1d1d`, `1e59390`), **7.5C** (Motion & loading — `09755c5`, `04df9ac`), **7.5D** (Comparative physical acceptance & polish). No ADB install or Phase 8 implementation authorized yet.

**Reference examples (user-supplied names; video files not accessible in workspace):**
- Reference navigation/loading behavior: `WhatsApp Video 2026-12-26 at 08.48.06.mp4` (Spotify interaction quality reference — not copying Spotify branding or layout).
- Current Whytify behavior: `WhatsApp Video 2026-12-26 at 08.49.06.mp4`.
- Requirements below are derived from the user's explicit specifications; do not claim to have inspected unavailable video files.

### A. Immediate navigation feedback
- Home, Search, Library, and More must give immediate visible feedback on touch.
- Separate visual navigation intent from destination content readiness (active icon/label transitions to theme accent without waiting for network, disk, artwork decode, destination mount, or large VirtualDom mutations).
- Maintain one authoritative navigation state; correlate any optimistic local visual state with navigation intent and reconcile safely on rapid tab switches, rejected navigation, and renderer recovery.
- Keep bottom navigation bar and mini-player stable across destination changes.

### B. Motion design system
- Define consistent tokens for duration, easing, press/release feedback, selection transitions, page/overlay entrances & exits, loading indicators, artwork appearance, and gesture transitions.
- Proposed targets (not measured baselines):
  - Visible touch feedback: <= 50 ms
  - Cached navigation: <= 100 ms
  - Icon color transition: 120–150 ms
  - Press/release animation: 100–180 ms
  - Page content entrance: 150–220 ms
  - Circular loader rotation: 700–900 ms
  - Loading-to-content transition: 150–200 ms
  - Artwork appearance: 150–250 ms
- Prefer interruptible compositor-friendly `transform`/`opacity` animations. Respect reduced motion, disabled animations, and low-power mode. Preserve dynamic artwork accent theming and Whytify's visual identity.

### C. Loading presentation system
- Reusable theme-aware components: smooth circular indicator (uncertain durations), skeleton placeholders (predictable song/album/artist/playlist layouts), cached-content presentation with subtle refresh feedback, smooth loading-to-content transitions, and clear empty/offline/error states with retry.
- Tie indicators strictly to real pending work; avoid artificial delays, flashing loaders, stale loading states after rapid navigation, or blanking useful cached content.

### D. Screen retention and actual performance
- Investigate unnecessary destination remounts, redundant rerenders, route update overhead, repeated provider requests, artwork cache misses, image decode/palette extraction, large mutation batches, WebView layout/repaint costs, main-thread blocking, expensive blur/shadow/backdrop effects, and memory overhead from retained screens.
- Use bounded caches and selective state retention (never unlimited mounted screens). Never sacrifice playback reliability or persistence correctness for animation performance.

### E. Application-wide interaction audit
- Apply consistent motion/feedback standards across bottom navigation, header buttons, search controls, song/album cards, play/pause/next/prev, like/unlike, mini-player gestures, Now Playing transitions, Queue/Lyrics, sliders/seek, settings switches, menus, dialogs, sheets, loading/error states, and library actions.

### F. Physical performance acceptance
- Measure median and p95 (not averages or impressions alone): tap-to-first-visible-feedback, tap-to-selected-nav-state, tap-to-first-destination-frame, tap-to-content-ready, 60/90 Hz frame pacing, janky frames (<10% target), CPU/memory overhead.
- Cover cold & cached navigation, slow network, rapid navigation, dynamic Cover accent on, animations on/off, low-power mode, and ordinary vs diagnostic Release comparison. Do not claim reference-equivalent motion without physical comparison.

### G. Phase 7 source handoff notes (read-only inspection completed)
- **Active navigation path:** `src/features/mobile.rs` (`MobileShell`, `BottomNavigation`, `NavigationRail`, `NavItem`, `Tab::route`, `MOBILE_ROUTE_HISTORY`).
- **Two confirmed architectural bottlenecks to measure first:**
  1. `src/features/mobile.rs:243` wraps `Outlet::<Route> {}` in `div { key: "{active.key()}", class: "ow-enter min-h-full", ... }`, tearing down and remounting the entire tab DOM subtree (scroll position, local state, cached rows) on every tab switch.
  2. `NavItem` derives `ow-nav-active text-accent-text` solely from `use_route::<Route>()` after router commit and VirtualDom edit ACK rather than immediate touch intent.
- **Theme / artwork pipeline notes (`TH01`):** `src/theme/mod.rs::use_ambient_theme` → `src/backend/palette_net.rs::palette_for` (`MAX_DOWNLOAD = 1.5 MB`, `palette.json` 256 entries, **synchronous `save()` inside `global_cache().lock()`**) → `src/backend/palette.rs::from_image_bytes` (64×64 median-cut on `spawn_blocking`) → `src/theme/script.rs::THEME_JS` (`new Image()` preload, 7 CSS custom properties, 700 ms `#ow-bd-a`/`#ow-bd-b` opacity crossfade, `data-flat` under reduced motion / low power). `WhytifyAudioBridge.kt::prefetchArtwork` runs its own single-thread HTTP cache (`ArrayBlockingQueue(8)`, 48 files, 512 KB cap; redirect/allowlist tracked under `L03`).
- **Diagnostic vs ordinary Release:** Always compare ordinary Release against `lifecycle-diagnostics` Release during Phase 7.5 baseline measurement so `R7DIAG_ACK` / `console.log` overhead is separated from app rendering cost.
- **Physical baseline procedure:** Capture `dumpsys gfxinfo com.suyashyadav21.whytify.poc framestats` across representative cold/cached Home → Search → Library → More switches on 60 Hz and 90 Hz, recording median and p95 latencies before making any animation/retention changes.

## 8 · Verify release privacy and compatibility — L01–L05, D07 and all regression gates

**Dependency and objective.** After relevant fixes. Resolve policy choices and verify both artifacts before any release decision.

**Implementation.** Review Dioxus.toml, scripts/build-android.ps1 generated manifest assertions, docs/PRIVACY.md, src/app.rs origin policy, B.prefetchArtwork/resolveArtworkUri, src/backend/palette_net.rs allowed_image_url, M.onGetSession/dump and src/android.rs JNI error handling. Specify supported backup exclusions and transfer rules, enforce image policy at every hop, restrict unsupported commands only after trusted-controller tests. Gate the diagnostic worker, symbols, console and service paths consistently. Keep Release errors payload-free. Reconcile patch hashes and review pinned dependencies, lockfile, Gradle, license and app IDs. No debug receiver or extra logging in ordinary Release.

**Tests and gate.** Inspect actual signed artifacts offline for package, permissions, exports, backup rules, diagnostic differences, signature continuity and alignment. Verify Release lint, host verifier and AGENTS checks. Run [physical acceptance](R7_PHYSICAL_ACCEPTANCE.md) separately on approved candidates. Compare original and final device settings. Record versions, failures, unknowns and residual risks. **Rollback and stop.** Retain the prior artifact and evidence. No downgrade over user data. Stop on any privacy violation, unreviewed delta, repeated freeze, missing acceptance evidence or P0 failure. No publish, push, tag, merge or production cutover.

## Phase 7.5D.1 & 7.5D.2 Corrective Pass (2026-12-27)
- `R7.3L` **FAILED** physical performance and reliability acceptance; walkthrough recordings are postponed. See [R7_3L_REGRESSION_INVESTIGATION.md](R7_3L_REGRESSION_INVESTIGATION.md).
- **7.5D.1 (`df78021`):** Reproduced & fixed P0 `U02` Back crash (`src/features/mobile.rs:163-165` Rust 2021 `if let` temporary lifetime) + tightened `search/page.rs:95` & `listen/dialog.rs:79`, and replaced panicking `android_runtime_lock*()` with fail-closed `try_android_runtime_lock*()` across all 7 sites in `vendor/dioxus-desktop-0.7.10`.
- **7.5D.2 (`93cb2d7`):** Replaced `nav:has([data-nav-pending="true"])` with direct `data-nav-has-pending` on `<nav>`, restored `animation-fill-mode: backwards` on `.ow-enter`/`.ow-reveal`, fixed skipped `radio.rs:179` accent `Spinner`.
- **`R7.3M` APK (`bd5fd76`, awaiting install approval):** Diagnostic-only A–D selector added under `Settings → About` (`lifecycle-diagnostics` only, resets to `A` on process start). Built & offline-verified: `target/r7-evidence/r7-3m-corrective-diagnostic-apk/app-release-dev-signed.apk` (**20,193,196 B**, SHA-256 `0947DBA285804A0502A35E283A0BBAF10C0B1C820935E4E983B0FA08D83594FF`, cert `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`, 1,462.6 s / 1m 27s Gradle, lint PASS). **No ADB/install performed.**
