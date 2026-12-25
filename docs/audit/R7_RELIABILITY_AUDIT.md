# Whytify Mobile R7 reliability audit

**Release decision — hold.** Audit only, 25 December 2026. Branch r7-release-hardening, clean starting HEAD 13d5db08c9eeb42ded6292c1c180fc0e9ade0594. The strongest evidence is a functioning playback actor and synchronous toggle with a stalled Dioxus render path. Two independent failures can explain that split. The captures do not identify the exact physical trigger. A separate store test demonstrated a successful flush returning the wrong value after restore.

## Evidence and boundaries

Read this with [freeze analysis](R7_FREEZE_ROOT_CAUSE_ANALYSIS.md), [phase plan](R7_IMPLEMENTATION_PLAN.md), [Gemini instructions](R7_GEMINI_HANDOFF.md) and [acceptance](R7_PHYSICAL_ACCEPTANCE.md). Ranges refer to the audited commit. R = src/player/runtime.rs, F = src/features, K = android/src/main/kotlin/com/suyashyadav21/whytify/poc, B = K/WhytifyAudioBridge.kt, M = K/WhytifyMediaService.kt, D = vendor/dioxus-desktop-0.7.10/src. Other paths are relative to repository root unless a dependency is named.

P0 blocks release. P1 is high impact. P2 is medium. P3 is minor. CONFIRMED means observed in code, capture or test for the stated condition. STRONGLY SUPPORTED means converging evidence without direct confirmation. HYPOTHESIS requires a discriminating test. RULED OUT is limited to the specific explanation and evidence. Reproduction instructions below are proposed tests unless explicitly reported as run. Each entry pairs the failure condition with its required regression outcome and change risk.

## Findings inventory

Five P0, 23 P1 and 12 P2. Confidence applies to the short title. Confirmed means source behavior or a reproduced failure. No entry establishes the physical freeze trigger. TH01 rates the possible trigger, while its processing costs are confirmed. Optimization is optional pending measurements. F07 and L04 also require investigation before changes. Physical means required to complete the specific finding's acceptance. No means isolated host or artifact tests can decide it. Full Android release acceptance still applies. Use disposable profiles for storage and removal tests.

| ID | Short title | Severity | Confidence | Subsystem | Phase | Physical |
|---|---|---|---|---|---|---|
| F01 | Queued Poll stranded after wake | P0 | Confirmed | Tao | 1 | Yes |
| F02 | Missing ACK blocks rendering | P0 | Confirmed | Edit transport | 2 | Yes |
| F03 | Canceled or stale ACK accepted | P0 | Confirmed | WebSocket and JS | 2 | Yes |
| D01 | Post-restore write lost | P0 | Confirmed | Store cache | 3 | No |
| D02 | Abandoned restore suspends actor | P0 | Confirmed | Restore lifecycle | 3 | Yes |
| F04 | Listener restart and handshake stalls | P1 | Confirmed | Edit listener | 2 | Yes |
| F05 | Ambiguous or missing diagnostics | P1 | Confirmed | Host tracing | 0 | Yes |
| F06 | False foreground transitions | P1 | Confirmed | Activity lifecycle | 1 | Yes |
| F07 | Lock contention or starvation | P1 | Hypothesis | Runtime mutex | 1 | Yes |
| F08 | UI tasks starved downstream | P1 | Strongly supported | Dioxus scheduler | 1 | Yes |
| S01 | Draft overwrite and escape decoding | P1 | Confirmed | Search and IME | 5 | Yes |
| P01 | Stale recovery after advance | P1 | Confirmed | MediaController | 4b | Yes |
| P02 | Staging skips track setup | P1 | Confirmed | Playback actor | 4b | Yes |
| P03 | Old playback intent survives pause or removal | P1 | Confirmed | Recovery | 4a | Yes |
| P04 | Stop preference out of sync | P1 | Confirmed | Task removal | 4a | Yes |
| P05 | Output parameters lost or ignored | P1 | Confirmed | Audio and FX | 4c | Yes |
| P07 | Unbounded queued effects | P1 | Confirmed | UI effects | 4d | Yes |
| D03 | Podcast store omitted from shutdown and health | P1 | Confirmed | Persistence | 3 | No |
| D04 | Premature and incomplete wipe | P1 | Confirmed | Privacy and storage | 6 | Yes |
| D05 | Undo overwrites unrelated changes | P1 | Confirmed | Duplicate merge | 6 | No |
| D06 | Failed saves reported as successful | P1 | Confirmed | Library writes | 6 | No |
| D07 | Unreliable grants and URI durability | P1 | Confirmed | Android SAF | 6 | Yes |
| U03 | Selection retargeted on reorder | P1 | Confirmed | Track lists | 6 | No |
| N01 | Conditional 304 rejected | P1 | Confirmed | Feed HTTP | 7 | No |
| N02 | Late refresh restores subscription | P1 | Confirmed | Podcasts | 7 | No |
| L01 | Six vendor hashes differ | P1 | Confirmed | Host provenance | 0 | No |
| L02 | Implicit OS backup eligibility | P1 | Confirmed | Manifest | 8 | Yes |
| L03 | Diagnostic gating and artwork policy gaps | P1 | Confirmed | Release privacy | 0, 8 | Yes |
| TH01 | Artwork timing as a trigger | P2 | Hypothesis | Theme pipeline | 7 | Yes |
| S02 | Inconsistent hints and stale results | P2 | Confirmed | Radio and podcast search | 5 | Yes |
| P06 | Readiness misstates playback | P2 | Confirmed | Media3 state | 4c | Yes |
| P08 | Repeated and stale lookahead attempts | P2 | Confirmed | Resolver | 4b | No |
| D08 | Picker wait and inconsistent export | P2 | Confirmed | Backup and SAF | 3 | Yes |
| U01 | Inert Android actions | P2 | Confirmed | Mobile controls | 7 | Yes |
| U02 | Conflicting back histories | P2 | Strongly supported | Navigation | 5 | Yes |
| U04 | Stale discovery and lyric results | P2 | Confirmed | Async UI | 7 | No |
| U05 | Pause and completion race | P2 | Confirmed | Downloads | 7 | No |
| N03 | Unbounded registry and search cache | P2 | Confirmed | Podcasts | 7 | No |
| L04 | Controller scope and silent JNI failures | P2 | Hypothesis | Native integration | 8 | Yes |
| L05 | Raw request in parse-error trace | P2 | Confirmed | Logging | 0 | No |

## Architecture and freeze inventory

src/main.rs:161–173 starts the Android backend and process-owned PlaybackActor before the mobile UI. R:2270–2289 initializes the channel once and restores the session. Native session and process runtime survive Activity recreation. Each WebView owns a disposable document. The snapshot watch coalesces state while a separate unbounded effects queue replays actions. These differences matter for audio, restore and recovery independently of the UI failure.

The detailed evidence, reproduction, corrections and tradeoffs for these IDs are in the [freeze report](R7_FREEZE_ROOT_CAUSE_ANALYSIS.md#ranked-findings).

- **F01 P0 CONFIRMED** Tao Android mod.rs:295–305,367–368,416–419. Dirty twice, one wake, competing fd result, queued Poll stranded. Leading physical candidate.
- **F02 P0 CONFIRMED** D/webview.rs:589–626 and D/edits.rs:804–841. Unbounded ACK barrier can starve all Dioxus tasks. Physical missing ACK unconfirmed.
- **F03 P0 CONFIRMED** D/edits.rs:558–559,844–889 and interpreter native.js:1. Disconnect appears complete and old callbacks can ACK a replacement socket.
- **F04 P1 CONFIRMED** D/edits.rs:690–711,772–801. Restart publishes late. Blocking handshake and unchecked failures can disable listener progress.
- **F05 P1 CONFIRMED** D/protocol.rs:220–294, D/edits.rs:181–264,404–449. Sampling and identity races make negative evidence unreliable.
- **F06 P1 CONFIRMED** B:114–145,170–200 and R:860–895. Network/idle callbacks and delayed UI effects can falsify foreground state.
- **F07 P1 HYPOTHESIS** D/webview.rs:591–636. Lock delay and reset between phases deserve barrier tests. Permanent mutex ownership during the successful toggle is implausible.
- **F08 P1 STRONGLY SUPPORTED** F/player/mod.rs:84–200. UI tasks share the stalled executor. Watch-only fault as a complete explanation is RULED OUT by direct signal application.
- **TH01 P2 HYPOTHESIS** src/theme/mod.rs:81–105, src/theme/script.rs:11–53. Dynamic accent as a trigger remains indeterminate. The verified costs and JS ordering tests do not implicate CSS directly.

## Search and text integrity

### S01 · P1 · CONFIRMED input fidelity defects, HYPOTHESIS for the reported completion

**Current path.** F/search/page.rs:125–175 binds ow-mobile-search to route q. src/ui/input.rs:87–130 already supplies type=search, autocomplete=off and spellcheck=false. No explicit autocorrect=off or autocapitalize=none. No composition guard on Enter, which submits the last rendered clone. Escape and the clear button explicitly emit empty input. src/ui/js.rs:171–195 excludes composing events and input controls from most global shortcuts. That does not guard the input's own keydown. The Android bridge and Wry WebView do not implement a Whytify song-name completer.

Each input event takes e.value(), clears incompatible submitted state and calls nav.replace. The shell coalesces consecutive Search routes, then copies the last route into MOBILE_SEARCH_QUERY in an effect. Tab destinations read it with peek (F/mobile.rs:14–34,71–73,145–158,278–300). That read does not subscribe, so a precomputed tab link can lag the latest edit. History and suggestions call go only from explicit clicks (F/search/idle.rs:15–37,66–75). F/search/logic.rs:11–31,140–145 normalizes whitespace for lookup and history. F/search/page.rs:30–87 cancels the old task and checks a ticket around the 250 ms debounce and provider await. Results set Phase, optionally play a resolved video link and remember a submitted term. src/backend/api.rs:237–296 returns data. **Provider responses writing the search field are RULED OUT on this path.** A response before the next reactive effect advances its ticket can still affect results or playback.

**Two reproducible application mechanisms.**

1. src/routes.rs:24–27,93–99 uses a spread query. Cargo registry dioxus-router-macro-0.7.10/src/query.rs:123–132 encodes via dioxus-router-0.7.10/src/lib.rs:105–110 which omits percent. The macro src/lib.rs:528–537 decodes percent escapes. transport.py reproduced literal “R&B %41” becoming “R&B A” with that exact set and decoder. Existing tests cover stray percent but no valid escape. This explains a class of deterministic substitutions. It cannot explain ordinary word completion alone.
2. dioxus-interpreter-js-0.7.10/src/js/set_attribute.js:1 setAttributeInner writes node.value whenever it differs from the queued value. JS input can advance from A to AB after Rust has rendered A but before its frame applies. A delayed A overwrites AB, potentially moving the caret or interrupting preedit. interpreter.cjs reproduced that setter behavior and verified equal strings are skipped. This was injected ordering, not an observed phone trace. Playback ticks, result rendering and theme changes can affect timing. CSS recoloring has no direct field write.

**Platform evidence.** [Chromium ImeUtils](https://github.com/chromium/chromium/blob/main/content/public/android/java/src/org/chromium/content/browser/input/ImeUtils.java) maps AUTOCOMPLETE_OFF to NO_SUGGESTIONS, with separate AUTOCORRECT_OFF checks on several text/input-mode branches. Search and default text are distinct branches. [Blink text input flags](https://chromium.googlesource.com/chromium/src/+/86244e71dab2acdc71850441d4aee99dafe06a8d/third_party/blink/renderer/core/editing/ime/input_method_controller.cc) and [Android EditorInfo](https://developer.android.com/reference/android/view/inputmethod/EditorInfo) distinguish the hints. This is source verification, not verification of the user's provider binary, Samsung Keyboard or Gboard. A keyboard may omit manual dictionary suggestions too. Never discard a manually committed candidate. Preserve explicit selections wherever offered. Do not set global keyboard flags or disable autofill on unrelated fields.

**Correction and regression.** Give the focused DOM input ownership of text, selection and composition. Seed once on entry, keep a raw draft per active search, update live search from a separate normalized term, and remove the per-keystroke route round trip. Explicit clear, suggestion and deliberate history navigation may replace the draft once with a newer intent. Encode literal percent exactly once at the route boundary. Treat compositionstart/update/end and composing Enter explicitly, avoid duplicate final input, submit the latest actual draft. Use the four field attributes above, no forced value assignment during rerenders and no keystroke filtering. Invalidate request tickets at input time. Test rapid typing, replacing middle selections, delayed edits, paste, repeated spaces, emoji, combining marks, Indic and CJK composition, %41/%25/%2F, “R&B”, edits during transitions, back, keyboard reopen and out-of-order results. Require exact raw text and UTF-16 caret/selection throughout. Risks include losing history, over-encoding links, suppressing IME candidates, publishing preedit or double submit. Use the event sequence in physical acceptance to identify the actual origin.

### S02 · P2 · CONFIRMED inconsistent search policy and unguarded results

F/radio.rs:32–63,97–152 and F/podcasts.rs:66–78,231–255 use generic TextInput (src/ui/input.rs:24–69) without search hints. Radio shares one result vector and loading flag between Top and filtered searches. A late Top or prior request overwrites newer stations and clears loading. Podcast form submission can overlap pending work despite button disabling. Neither completion writes text. Give these fields an explicit search policy, independent latest tickets and tab-specific results. Resolve B before A, including stale failures and tab switches. Only B may publish or clear loading. Avoid changing non-search text editors. F/library/song_tabs.rs:39–41 navigates to search. F/shell/layout.rs:49–54,119–121 is the desktop input, not the Android route.

## Playback, background and audio

### P01 · P1 · CONFIRMED stale recovery after automatic advance

B:342–377,413–475,584–606,918–953. applyLoad records A. setNextItem retains only nextGen. Transition promotes B, prunes A, then emitState and the ticker copy B's position into A's recoveryLoad. On disconnect the paused fallback still holds A. applyLoad rejects its older generation, leaving a fresh controller empty while the actor may consider B loaded. Test A → prepared B → disconnect → empty replacement → explicit play. Promote a complete staged descriptor atomically with generation, clear it on invalidation, verify media ID and resolve expired sources through the actor. Require B restored paused at B position, one later play and no old URI. Risk is replaying a stale network ticket or autostarting during recovery.

### P02 · P1 · CONFIRMED staged playback bypasses track setup

R:745–780,1195–1268,1569–1613,1628–1647,1672–1728. Staging resolves a URL and drops its loudness and other per-track data. Promotion skips missing-local check, normal podcast resume/speed, previous transient restoration, duration initialization and track loudness update. DirectUri explicitly uses neutral loudness even when local tags exist. A staged episode can start at zero or music can inherit the previous gain/speed. Compare explicit and automatic A→B with different gain, missing media, known podcast resume and speed. Share a prepared descriptor and commit path, stage only when equivalent semantics are available. Validate source eligibility before resolving. Require identical output configuration and queue identity, once-only completion and no reload of already active B. Avoid double scrobble or seek. Verify whether direct SAF loudness metadata is actually available before promising normalization.

### P03 · P1 · CONFIRMED intent races on retry, pause and task removal

R:364–381,609–614,871–911,1303–1323,1362–1407,1669–1679,1739–1777,1855–1884. A network recovery consumes the pending tuple and starts an autoplay resolve without advancing generation. Pause after dispatch cannot invalidate that result. Toggle ignores Loading and FindingSimilar. A task removal increments core.play_request but does not update the shared ticket read by src/player/controller.rs:467–482 and F/tracks/actions.rs:79–92. A delayed spawn_forever play can therefore pass after removal. The actor also stores its own counter back over send-time increments. Action 7 increments generation by one even when that ID was reserved for lookahead, leaves FindingSimilar unchanged and B:710–735 leaves nextGen intact. A stale staged callback may collide.

Use a single monotonic intent allocator, distinguish playback generation from intent, and validate both at completion and on the native main looper. Explicit pause/stop/removal must supersede every prior autoplay. Invalidate staged, recovery and deferred work together, allocate above high water, pause all loading states. Hold the resolver, cancel after dispatch, then return success. Repeat with simultaneous play requests, delayed collection lookup, old next state and an ended queue. Require no restart and the next explicit Play to work. Avoid canceling a newer user command. R:3072–3128 tests pause before another recovery, not during a pending resolve.

### P04 · P1 · CONFIRMED settings mirror inconsistency, HYPOTHESIS for shutdown races

F/settings/playback.rs:161–170 mirrors the proposed value before persistence. F/player/mod.rs:74–80 mirrors only at mount. src/store/backup.rs:485–512 can replace this setting, but F/settings/backup.rs:323–339 and F/settings/boot.rs:124–143 do not mirror it. B:695–708 reads a separate boolean defaulting true. Restore the opposite setting or simulate a read-only write and check the very next swipe before remount. Mirror the effective committed value after every accepted change and restore, and refresh the Settings snapshot (F/settings/mod.rs:183–185). Handle bridge failure visibly.

M:234–267 captures position before stopping, B:710–735 sends position then transport 7, R:896–912,2016–2035 persists and flushes later. Native stop does not await persistence, a failed position read becomes zero, and B:430–442 can schedule reconnection. M:250 releases effects without ensuring a still-bound reused service reapplies them. Verify service teardown, actor ACK, persistence failure, stale main-handler work and same-process reopen. Do not block the Android main thread or equate stopSelf with immediate destruction. Off must retain active playback. R:3179–3268 covers only mocked old-generation callbacks.

### P05 · P1 · CONFIRMED output state gaps, HYPOTHESIS for Bluetooth silence

R:78–81,1488–1512,2082–2177 lacks Android overrides for volume/mute and A–B loop. F/shell/layout.rs:79–120, src/ui/js.rs:187–210 and F/player/state.rs:110–118 permit keyboard paths even though F/player/mod.rs:254–256 excludes the desktop bar. State may change without sound, then a later FX push uses that state. src/player/engine.rs:124–138 computes gain from UI projections. B:860–893 caches EQ/bass but drops speed, pitch and volume when controller is null. B:457–475 does not replay them. src/player/effects.rs:776–783,818–823 can skip unchanged or neutral reapplication. Queue desired parameters independently of the UI and apply one versioned output policy on attachment, track, route and settings changes. Gate unsupported shortcuts. Inject FX before connection, mute/unmute and reconnect. Require consistent intended and actual gain and parameters. Avoid double application or overriding device volume.

M:33–147 retains session-aware EQ/bass release and reattachment, AudioFocus=true and noisy handling. src/player/effects.rs:449–491 bounds scalar and pitch, but an extreme finite negative gain or high peak can approach silence. R7.3D user report says resetting FX immediately restored sound while other apps worked. Reset changes multiple effects and re-sends parameters. It does not isolate EQ, bass, volume, ReplayGain, speed or hardware. No failed-session measurement survives. Compare one factor at a time at fixed safe listening volume. Preserve focus, inspect actual effect status and route before reset, and prohibit automatic gain boosts.

### P06 · P2 · CONFIRMED misleading readiness, HYPOTHESIS for wake selection

B:342–349,375–401,413–427 equates READY + playWhenReady with Playing even if isPlaying=false. M:272–284 records the target before setWakeMode succeeds. Selection on callbacks uses nullable MediaItem.localConfiguration. Compare [Media3 Player](https://developer.android.com/reference/androidx/media3/common/Player) and [MediaItem](https://developer.android.com/reference/androidx/media3/common/MediaItem). Verify against local Media3 1.5.1 (Dioxus.toml:20–22). Test suppression, buffering, route switch, failed wake-mode update and null configuration. Preserve intent separately from actual activity, carry source type by generation, record applied wake mode only on success and release on terminal states. Risk of false paused events canceling intended resume. Suppression alone does not explain advancing audible-time progress.

### P07 · P1 · CONFIRMED unbounded historical effects

R:292–294,574–575,1106–1123 and B:342–348 can enqueue a RefreshFxOverlay per 250 ms tick. F/player/mod.rs:187–210 drains serially and awaits each effect. src/player/effects.rs:862–870 checks relevance only after dequeue. A blocked hour at four ticks/s could accumulate about 14,400 tick messages alone. App memory growth was not measured. src/player/state.rs:140–153 and src/player/queue.rs:73–82 also clone queue vectors during snapshot construction. Simulate an hour with a paused receiver and a large queue. Coalesce replaceable state, remove unnecessary Android overlay work after checking consumers, preserve ordered critical outcomes, measure allocation and drain latency. Require bounded pending work and fast convergence without losing scan or backup completion. Never silently drop commands.

## Storage, recovery and privacy

### D01 · P0 · CONFIRMED post-restore acknowledged write lost, reproduced

F/settings/backup.rs:249–318 flushes the old stores under the persistence gate, commits new bytes directly via src/store/backup_tx.rs:131–206, then calls update_locked. src/store/handle.rs:52–56,118–135,255–307 retains the last serialized A bytes in Io.last. Before the 300 ms writer runs, return the state from restored B to A. The writer compares A to cached A, skips the file and advances written_gen. A successful flush and drop leave B on disk. The race also applies to sidecar absence. Gate serialization cannot fix stale cache identity.

experiments/store.py ran actual handle, persist, backup_tx and versioned modules in a temporary directory with a synthetic boolean Versioned record. It printed memory=false disk=true. Existing backup_tx.rs:373–415 changes a different property, never returning to the cached bytes. Adopt the committed bytes or invalidate per-file cache under the gate before concurrent writes resume. Include generation, failure state, unchanged and removed sidecars. Require A→B→A plus B→C, rollback and reopen to agree, with a second flush idempotent. Avoid deadlock by preserving gate → state/scheduler/IO order. Never mark unsanitized disk data as equal to sanitized memory.

### D02 · P0 · CONFIRMED orphaned restore can disable playback

F/settings/backup.rs:233–246,319–339,487–505 ties the only BackupFinish send to a page-scoped task. vendor/dioxus-core-0.7.10/src/runtime.rs:183–188 removes scope tasks. R:502–531,580–588,2060–2071 sets backup_suspended before checking ACK delivery, consumes and discards unrelated commands and native events until finish. Drop the initiator after sending prepare or during spawn_blocking, or freeze the UI after prepare. The blocking commit can finish without the actor ever leaving suspension. This is a different failure from ordinary listening with working actor toggles.

Move prepare through completion into an independent transaction owner, keyed by operation ID, with guaranteed finish on all outcomes, including dropped receiver, panic and failed commit. UI observes only. Preserve stop/removal and terminal scan events. Quiesce old asynchronous producers and reject pre-restore work. Regression must abandon UI at each await and prove one finish, correct state, and a working subsequent Play. Do not resume from a timeout while writes are still active. A guard whose drop releases suspension during a detached commit is unsafe.

### D03 · P1 · CONFIRMED incomplete store lifecycle

src/store/mod.rs:36–64,79–110 initializes three stores but checks, flushes and halts only settings and library. R:154–165 flushes all three in custom tests, hiding production divergence. A final podcast progress change can be lost, a failed store omitted from health or a pending podcast writer can recreate data after wipe. Exercise production-equivalent store lifecycle in a temporary directory, including delayed write and read-only mode. Include podcasts consistently, propagate flush failures and prevent reopening after halt. Ensure startup recovery runs before opening any store, without holding the persistence gate across a join. Keep src/store/backup_tx.rs:89–110 recovery evidence intact on error. Current startup expect intentionally fails closed. A future recovery UI is separate from this bug.

### D04 · P1 · CONFIRMED incomplete and premature wipe

F/settings/privacy.rs:148–189 calls F/settings/wipe.rs:112–154 quiesce before checking the marker. On refusal settings and library are already halted and reset (src/store/handle.rs:187–195), secrets cleanup attempted and dialog dismissible. On success src/store/datadir.rs:17–31 misses android-uris.json, Android SharedPreferences with remembered sources (K/LocalLibraryScanner.kt:114–123), separate cache root (src/backend/api.rs:45–74), and native artwork (B:494–524). A success message can leave personal references intact. Validate before quiescing, enumerate only owned state, coordinate worker termination, release only app-owned grants when explicitly authorized, report partial failures and keep stores usable after preflight refusal. Test only synthetic fixtures with foreign files and protected directories. Never delete underlying user media, broad directories, backup recovery evidence or unrelated grants. Avoid restarting writers during cleanup.

### D05 · P1 · CONFIRMED duplicate merge and undo can discard unrelated data

F/library/duplicates.rs:435–452,470–480,553–561 ignores pre-merge backup failure, stores a whole Library snapshot and later overwrites current state on Undo. Meanwhile R:2006–2035 can write a newer queue and history can change. Inject a failed backup, then merge in a fixture, add a like and advance playback before Undo. Require no silent merge without the promised backup and no clobbering unrelated fields. Use a revision check and targeted inverse, or refuse conflicting undo with explicit recovery. Preserve playlist ordering and references. A library-wide historical restore must remain a separate confirmed action. Existing byte-for-byte immediate undo test at line 645 does not cover intervening updates.

### D06 · P1 · CONFIRMED false success on saves

F/tracks/state.rs:25–33 consumes Store errors, then F/tracks/playlist_dialog.rs:14–35, F/album/page.rs:85–92, F/settings/backup.rs:580–591 and F/library/duplicates.rs:553–561 announce success anyway. src/store/handle.rs:118–135 can reject a read-only write or report a previous failure after accepting new memory state. Simulate both and verify no false success, no permanently disabled Save after refusal and accurate retry state. Return an explicit outcome, distinguish accepted, durable and failed, and require flush for destructive workflows. Avoid double toasts and blocking disk work on the render thread.

### D07 · P1 · CONFIRMED SAF durability gap and policy discrepancy

K/SafPickerActivity.kt:87–112,140–168,191–215,234–243 silently ignores missing read flags or a failed persistent grant, yet remembers the item. K/LocalLibraryScanner.kt:151–208 reconciles later revoked sources. R:1033 and src/player/loader.rs:112–164 update the URI map before a best-effort unsynced tmp/rename and discard errors. The library can appear durable without a usable mapping after restart. Test grant refusal, full disk, interrupted rename, two batches, partial tree and reacquisition using fixtures. Report temporary access, commit the mapping durably before reporting persistent success, retain stable IDs and never prune on incomplete scans. Preserve missing metadata and playlists. F/player is not the owner of grants.

Dioxus.toml:31 and the H manifest declare READ_MEDIA_AUDIO. The picker also offers ACTION_OPEN_DOCUMENT_TREE and MediaStore scanning. These are broader than the supplied SAF-only rule even though the three prohibited legacy/all-files permissions were absent. Reconcile the historical R4 feature with current scope before release. Default new work to ACTION_OPEN_DOCUMENT plus persistent read access. Do not silently revoke current grants or remove the user's existing library.

### D08 · P2 · CONFIRMED unbounded picker wait and inconsistent export snapshot

F/settings/backup.rs:34–57,90–116,125–152,180–209 uses one replaceable result slot and polls every 80 ms forever. R:836–845 routes through the actor. Losing a callback, overwriting a request or dropping the initiator can strand progress and staged JSON. Export sequentially flushes and reads separate snapshots without a single consistency boundary. Inject lost and reversed completions, late cancellation and a concurrent library update. Use per-request terminal results, bounded abandonment with cleanup and a coherent snapshot under one gate. Release the gate before encoding or launching SAF. Preserve legitimate slow user selection and avoid storing personal export contents in logs.

## Other screens and services

### U01 · P2 · CONFIRMED mobile controls with no Android operation

- F/settings/storage.rs:47–63 → src/backend/api.rs:931–936 opens nothing. F/settings/watched.rs:98–108,117–136,149–154 polls every 250 ms and Add folder has only a desktop body.
- F/settings/privacy.rs:90–93,119–125 and F/settings/about.rs:153–164 show buttons whose actions are desktop-only.
- F/library/playlist_page.rs:75–87,157,231–240 calls src/backend/api_local.rs:111–116 returning None and F/library/export.rs:188–200 returning immediately. F/library/downloads_tab.rs:35 and F/tracks/menu.rs:119 call F/downloads/mod.rs:215–237 with no Android body.

Open each action in an Android-target component fixture while the rest of the UI responds. These deterministic inert buttons can resemble a freeze, but cannot explain stale progress. Gate unsupported controls with clear availability or implement approved native intents, never expose private filesystem paths. Require a visible outcome or no enabled control, preserve desktop and existing Android missing-media controls, and stop polling idle desktop scans.

### U02 · P2 · STRONGLY SUPPORTED conflicting navigation histories

F/mobile.rs:14–54,145–158,175–199,278–300, F/shell/pages.rs:37–54, src/routes.rs:54–64. Header back on detail pages calls router go_back. Android dispatch and in-page back pop a custom stack and replace. The observer can append the parent just traversed. Home → Album → header back → system back can reopen Album. B:224–258 considers a dispatched click handled even with no target. The custom stack grows with alternating tabs. Use one overlay-first back action with a real fallback, distinguish forward vs back recording, and bound history consistently with desired navigation. Test mixed hardware, header and page back, notification entry and IME dismissal. Avoid exiting from a nested view or duplicating routes. Mini gestures F/mobile.rs:654–706 check pointer identity, axis and cancellation. Verify a canceled swipe cannot expand or trigger playback.

### U03 · P1 · CONFIRMED position-based selection hazard

F/tracks/list.rs:158–183,291–308,315–349,391–414 resets selected indices on length or explicit sort change. A same-length replacement/reorder can retarget the selection. F/library/song_tabs.rs:190–200 and F/library/playlist_page.rs:253–263 consume positions for removal. Select row 2, replace the list with equal length, then inspect the intended bulk action in a fixture. Use stable entry identity or clear on identity/order change, validating the target again before dispatch. Require no action on an unselected item, including duplicate IDs. Preserve descending removal and sorted index mapping.

### U04 · P2 · CONFIRMED stale discovery and lyric completion paths

F/home/discover.rs:94–134 uses a region-aware cache check but exposes FEED unconditionally and lets an old request replace a newer result or write an old cache. F/player/lyrics.rs:27–46 and F/player/lyrics_state.rs:44–47,63–93,96–124 check only track ID on completion. A pending result can supersede a newer disabled state for the same ID. Delay A, change region or disable lyrics, finish B then A. Bind publication to active request, target and current opt-in, preserve offline local lyrics, discard stale errors and prevent unwanted network retries. Avoid discarding valid cache entries used by another region.

### U05 · P2 · CONFIRMED download cancellation races

F/downloads/mod.rs:165–196,245–265 cancels on pause but decides whether to requeue using current PAUSED when the request finishes. Resume before the canceled result returns can classify the paused item as failed. src/backend/media_download.rs:174–193,224–237,286–321 checks different cancellation boundaries by provider. The SoundCloud branch lacks the final epoch check, lower priority on Android. Use operation-local cancellation reasons with a final check before publishing owned files. Race pause/resume, skip and cancel-all against last chunk. Require exactly one resumed attempt and no false Failed status. Preserve previously completed downloads and avoid touching user source files.

### N01 · P1 · CONFIRMED conditional podcast refresh rejects normal 304

src/backend/radio.rs:371–389 follows every redirection status before checking NOT_MODIFIED. src/backend/podcasts.rs:256–272 and src/backend/api.rs:1217–1249 expect a 304 with no Location to mean unchanged. It becomes BadResponse. Return 304 before redirect handling for conditional requests, only follow supported redirects, retain public-address validation. Mock 200 → 304, redirects and missing Location. Unchanged is successful with no duplicate episode writes. Avoid treating a bodyless response as playable audio.

### N02 · P1 · CONFIRMED stale refresh can restore an unsubscribed feed

F/podcasts.rs:80–89,404–419 and src/backend/api.rs:1192–1213,1217–1275 snapshot work then unconditionally upsert, ignoring store errors. src/store/podcasts.rs:112–141 inserts missing feeds. A delayed 200 after unsubscribe can recreate a subscription and enable future requests. Recheck current opt-in, membership and subscription generation within the update, distinguish subscribe from refresh, and surface persistence failure. Test unsubscribe, re-subscribe, disable and out-of-order refresh. Require no resurrection or stale overwrite. Keep played and resume fields.

### N03 · P2 · CONFIRMED unbounded podcast memory retention

src/backend/podcasts.rs:63–81,151–163,189–202,229–232 caches distinct searches with TTL on lookup only. Episode registration only inserts. Removing a feed or pruning episodes leaves old entries until process exit. Feed many unique fixture queries and repeated refresh/unsubscribe. Bound entries and age, rebuild or reconcile the registry to current feeds plus explicitly pinned active/offline items. Verify retained counts stabilize and queued playback still resolves. Avoid evicting the active episode.

## Release and defensive controls

### L01 · P1 · CONFIRMED native-host provenance mismatch

python scripts/verify-native-host.py failed at line 53 with “Vendored source differs from recorded review manifest”. Recomputed normalized hashes using lines 15–17,49–53. Exactly D/app.rs, edits.rs, launch.rs, protocol.rs, waker.rs and webview.rs differ from patches/native-host/sources.json. No extra vendor files. Review the G/H changes against the pinned archives, refresh manifests and patch diffs only after review, then run verification from a clean checkout. Do not hide unexplained differences with --record. This is reproducibility debt, not evidence of package compromise.

### L02 · P1 · CONFIRMED backup eligibility, no transfer established

Offline aapt dump of r7-3h-consolidated-apk/app-release-dev-signed.apk shows application line 27 without explicit allowBackup or backup rules. src/backend/api.rs:45–74, src/player/loader.rs:112–119 and B:695–707 use files and preferences. [Android Auto Backup](https://developer.android.com/identity/data/autobackup) defaults can include these. This creates a privacy decision independent of app networking. No upload was observed. Specify local-first exclusions for cloud and device transfer across supported API levels in the maintained manifest generation path (Dioxus.toml:33–46, scripts/build-android.ps1:153–175,200–222). Verify actual packaged attributes and rules, including OEM transfer limitations. Preserve manual SAF backups and existing data.

### L03 · P1 · CONFIRMED diagnostic and network policy gaps

D/protocol.rs:218–294, D/edits.rs:373–400, src/android.rs:717–741, M:287–296 and B:311–335 are not uniformly gated by lifecycle-diagnostics even though scripts/build-android.ps1:27,48–100 gates console forwarding. The fixed 16 KiB host JNI buffer and 64-line ring are bounded. Service.dump is reached via system diagnostics. No custom public dump action was found. Gate instrumentation consistently, including worker startup and JNI linkage. Test diagnostic and ordinary Release separately. Never weaken OS access control or log URIs, keys, text or raw errors.

B:515–581 performs its own HTTPS artwork fetch with automatic redirects and type/size checks, outside src/backend/palette_net.rs:21–40,85–124 policy. The initial metadata URL can come from portable backup covers (src/store/backup.rs:128–182). docs/PRIVACY.md:46,58–63,85,126–127 and src/app.rs:26–33 differ on permitted image origins. Align provider-specific eligibility, metadata and redirects with documented policy and opt-in before fetching. Use synthetic denied destinations and redirect fixtures. Preserve offline covers. This is a source policy discrepancy, not a finding of data exfiltration.

### L04 · P2 · HYPOTHESIS controller scope and JNI failure visibility

H manifest lines 37,57,66,71,86 export launcher and media service, keep picker and startup provider private, and require DUMP on the AndroidX profile receiver. M:163–218 supplies the session and custom transport commands. Validate intended controller command sets against [Media3 1.5.1 MediaSession](https://github.com/androidx/media/blob/1.5.1/libraries/session/src/main/java/androidx/media3/session/MediaSession.java) with mock trusted, system and unrelated controllers. Exported does not establish unauthorized access. Restrict commands only where demonstrated necessary, preserving lock screen, Bluetooth and notification control.

src/android.rs:84–138,254–269 clears JNI exceptions and often ignores call results. A failed transition can look accepted. Inject a missing bridge operation in a fake, require a bounded numeric error and safe retry or user-visible failure, preserve local frames and no unwind across JNI. Keep distinct loopback endpoints. src/backend/media.rs:36–42,165–212,219–260 and src/backend/proxy.rs:69–99,145–176,192–216 implement bounded media tickets, Host and origin checks. The edit server uses separate ephemeral keys (D/edits.rs:584–600,638–648,728–784). Preserve both. src/backend/secrets.rs:28–45 does not provide Android keyring persistence. Keep credential-dependent features unavailable without an approved secure implementation. Jamendo client ID is a persisted setting (src/store/settings.rs:471,673), excluded from portable backup at src/store/backup.rs:187–190. Do not treat it as a credential vault.

## Native host provenance

L01. scripts/verify-native-host.py:15–17,49–53 compares SHA-256 after CRLF normalization. Each recorded digest matched the corresponding Git blob at ec29bf5, the last commit touching patches/native-host/sources.json. The following prefixes identify the recorded and audited versions under vendor/dioxus-desktop-0.7.10/src. The listed commits changed each file after that baseline.

| File and lines at 13d5db0 | Recorded → audited | Commits | Reviewed difference |
|---|---|---|---|
| app.rs:296–323,436–442 | 2a27cdfa9d47 → d0faf12ad3d8 | 9005b11, 644171f | Added initialize/remount and obsolete-window Poll markers. |
| edits.rs:181–399,404–482,507–562,804–889 | 6c493a05f733 → 9e3f5b5e756b | 9005b11, 16634dc, 644171f, 57f529e | Android drops unacknowledged work on disconnect. Added event retention, watchdog, foreground and dump exports, tests and explicit condition-variable guard drop. Review F02/F03 cancellation semantics separately from tracing. |
| launch.rs:40–42,95–111 | c1f7e0a4fe16 → 6f76b9114796 | 9005b11, 644171f | Traces Poll dispatch and accepted or stale IPC by attachment. |
| protocol.rs:220–294 | ff3f425741da → b78f112335a1 | 644171f | Wraps NativeInterpreter socket, animation, mutation and ACK stages with sampled JS diagnostics. |
| waker.rs:23–35 | 43dd9c237814 → 88816c73dc78 | 644171f | Matches proxy send result and records request or error. Tao can still return success without dispatch. |
| webview.rs:82–98,575–639 | 994da6a5fff4 → 528250fc3db7 | 9005b11, 16634dc, 644171f | Adds synchronous event and Poll stage tracing. Missing or invalid attachment now defaults to zero before comparison. Verify detached generation zero cannot authorize a request. |

The history explains drift. It does not certify patch correctness. Review each change against the pinned archive and existing patch, test invalid attachment and disconnect behavior, then regenerate reviewed deltas only after approval. Keep the verifier failing until reconciliation. No manifest or vendor edits in this audit.

## Additional cross-checks

### P08 · P2 · CONFIRMED repeated failed lookahead and stale attempt identity

R:1106–1117,1125–1136,1187–1268,2182–2220, src/player/state.rs:228–272 and B:342–349,918–952. Playing starts preparation immediately. An error clears the in-flight marker without recording a failure deadline. During the last 25 seconds each new position can dispatch the same resolution again, up to roughly 100 ticker opportunities at 1× for a fast failure. This is a bound on opportunities from periodic ticks, not a measured HTTP count. More state events can add attempts. A queue change invalidates the marker, but an older completion for the same current generation can clear a newer attempt. A→B→C→B can admit stale B based on track ID alone.

Drive a fake failing resolver with 100 positions, then delay the first B while changing upcoming entries, including duplicate IDs. Give attempts a unique token, queue revision, exact entry UID, quality and current generation. Clear only the owning attempt. Limit speculative retries with a bounded delay or new eligibility signal. Require bounded resolve calls, at most one accepted next item and normal explicit playback retry. Avoid spending the foreground retry budget on speculation or suppressing the real transition.

### L05 · P2 · CONFIRMED raw event error logging path, exposure unverified

D/webview.rs:67–80,100–106 passes the entire request to tracing on deserialization failure. It includes the encoded dioxus-data header. Encoding does not redact input. Whether an active Release subscriber persists such records was not observed. Exercise the parse failure in an isolated unit test with a synthetic marker and a capturing subscriber. Require only bounded error class and size, no body, headers, request dump, raw exception or encoded marker in any build. Keep enough numeric context for F05. Avoid disabling useful failure counters.

## Coverage ledger and controls

The tracked-file screen covered 248 Rust, six Kotlin and two JavaScript files under src and android/src (73,537 lines). Counts below include tests, cfg-inactive branches and module declarations. Screen means inventory and targeted static searches. Trace means following selected calls, state and failures through multiple files. No claim of exhaustive line review or runtime traversal of every branch.

- **Root and Android** — src root (9), main Kotlin (5), debug receiver (1), asset (1). Traced app startup, routes, lifecycle, bridge, scanner, picker, media service, DOM and JNI. Inspected the H manifest offline. No physical service, Bluetooth, SAF, WebView or permission exercise. Debug receiver behavior was not executed.
- **Playback and persistence** — player (20), store (12). Traced actor, event ordering, pause, recovery, queue, staging, position, effects, restore, wipe, versioning and selective export. src/player/native_bridge.rs:69–110 rejects stale generations and duplicate ends. R:2467–2888,2930–3268 tests actor-only behavior, including repeat, no-UI completion, staged advance and paused restoration. No equivalent controller or main-looper scheduling in that mock. B:896–915 removes earlier items and trims future ones. Verify native indices with mixed manual and natural transitions. src/player/queue.rs:290–332,360–390,429–479 deliberately persists play order without pre-shuffle order. Disabling shuffle after restart keeps that order by documented design. Desktop sleep controls in F/player/bar.rs:60 are excluded at F/player/mod.rs:254–256. Do not infer a reachable Android sleep bug from that path.
- **Routes and screens** — F root (5), shell (11), home (11), search (5), library (16), tracks (13), album (2), artist (3), stats (2), player (19), settings (17), downloads (4), store_health (1). Checked routing, Android gating, gestures, local and provider input, collection edits, mini player, queue, lyrics, settings sections, storage and privacy flows. F/settings/mod.rs:41–52,138–201 lists General, Customize, Playback, Lyrics, Storage, Privacy, Shortcuts and About. Android excludes Shortcuts in the list. Artist radio, recommendations, stats aggregation, custom CSS, accessibility, keyboard layouts and all language variants received a narrower screen. No pixel or performance validation.
- **Other features and UI** — import (11), listen (3), onboarding (3), discord (2), share (2), ui (21), theme (2), i18n (1). Traced input, event hotkeys, theme signals, ambient assets and affected controls. Desktop-specific integrations, third-party account flows, clipboard, imports, invitation flows, all translations and full modal focus behavior remain unverified.
- **Backend** — backend (50) and providers (4). Traced selected API, Android local library, palette, resolver, loopback, radio, podcast and download paths. Screened catalog, fallback, imports, tag handling, provider support, sharing, credentials and platform exclusions. No live provider calls, remote account tests, parser corpus, third-party service assessment or exhaustive dependency advisory review. Do not infer privacy compliance for all traffic. Match every enabled request against docs/PRIVACY.md before release.
- **Host and packaging** — selected patched Dioxus, core, Tao and Wry paths, exact cached JS and router, lockfile, patch review files, Dioxus.toml, scripts and Release evidence. Unrelated vendored platforms, generated Gradle internals, toolchain binaries, OEM code and dependency internals outside these paths remain unreviewed. No private gitignored test files were relied upon. Keep new tests inline.

## Verification record

Reviewed AGENTS.md, docs/ARCHITECTURE.md, BUILD.md, PROJECT_STATUS.md, ROADMAP.md, HANDOFF.md, NATIVE_HOST_PATCHES.md, diagnostic notes, history, and the current implementation. Screened target/r7-evidence including device-smoke, transitional-apk, corrected-transitional-apk, r7-3c-transitional-apk, r7-3d-diagnostic-apk, r7-3d-diagnostics, r7-3d through r7-3h consolidated APK folders and E/G/H live folders plus corrected-build.log. The [timeline](R7_FREEZE_ROOT_CAUSE_ANALYSIS.md#read-the-captures-in-build-order) identifies the discriminating traces. H APK SHA-256 independently matched 9D4317CC611292CDDFC008579DAE14C5349365CFAD1A3D8145C7A8BF3DE96939. No installed-package check.

- [Isolated experiments](R7_FREEZE_ROOT_CAUSE_ANALYSIS.md#reproduction-record-and-limits) ran at the audited HEAD. A passing baseline probe can mean it reproduced a defect.
- Eight host checks passed across scripts/test-dom.cjs, test-lifecycle-diagnostics.cjs and test-mobile-layout.cjs. The combined Node invocation failed overall. I mistakenly included scripts/test-android-lifecycle.cjs and test-android-queue.cjs. Both attempted an ADB Bluetooth setting read and failed to start the daemon before reaching a device. No phone output was obtained or settings changed. Treat both scripts as device automation requiring prior authorization, even with node --test.
- Native-host verification failed as detailed in L01. No refreshed baselines. No APK build, install, UI automation on a phone, app-data mutation, production edits or rerun of unchanged full CI. Later acceptance steps are pending, including both Android keyboards. No root-cause certainty from an absence of sampled events.

## Search version qualification

target/r7-evidence/r7-3g-live-freeze/logcat-pid.txt:94 identifies Google WebView 159.0.8154.107 for that earlier run only. The exact release-tag source was unavailable for verification. [Chromium main ImeUtils.java lines 55–94](https://github.com/chromium/chromium/blob/main/content/public/android/java/src/org/chromium/content/browser/input/ImeUtils.java#L55-L94) sets NO_SUGGESTIONS for autocomplete off. Under default input mode the generic text auto-correct branch does not include SEARCH. Missing autocorrect alone is weak evidence for automatic completion on this particular field. The installed WebView version, effective EditorInfo and IME decisions during the report remain unknown. For route reconciliation, cached dioxus-router-0.7.10/src/contexts/router.rs:241–272 sends internal strings to history and reparses the current route. F/search/logic.rs:172–205 tests ticket comparisons rather than interleaved DOM typing. The proposed matrix exercises both boundaries.
