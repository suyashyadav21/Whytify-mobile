# Gemini implementation handoff — Whytify Mobile R7

**Hold release. Investigation complete, implementation awaiting approval.** Work only in the Whytify Mobile checkout on r7-release-hardening. Audit point 13d5db08c9eeb42ded6292c1c180fc0e9ade0594. Verify current HEAD and preserve all intervening changes. This folder is the new audit, separate from docs/R7_IMPLEMENTATION_PLAN.md. Follow AGENTS.md, read docs/ARCHITECTURE.md, PROJECT_STATUS.md, BUILD.md, HANDOFF.md and NATIVE_HOST_PATCHES.md before changes.

Use the [40-finding inventory](R7_RELIABILITY_AUDIT.md#findings-inventory), [per-file provenance](R7_RELIABILITY_AUDIT.md#native-host-provenance) and [five mandatory execution paths and regression contracts](R7_IMPLEMENTATION_PLAN.md#release-blocker-contracts) as part of this handoff. Start with phase 0. Keep F07, TH01 and L04 as investigations until evidence warrants changes.

## Start here

1. If the phone is currently frozen, obtain explicit permission for read-only diagnostics **before interacting**. Follow [passive capture](R7_PHYSICAL_ACCEPTANCE.md#1--preserve-a-current-failure-first). Preserve two same-PID service observations at least six seconds apart before any tap, launch, force-stop, install or settings change. Do not run scripts/test-android-lifecycle.cjs or test-android-queue.cjs as host tests. They invoke ADB on load.
2. Preserve target/r7-evidence/r7-3h-consolidated-apk/app-release-dev-signed.apk. Reported installed diagnostic Release H, source 57f529e, file SHA-256 9D4317CC611292CDDFC008579DAE14C5349365CFAD1A3D8145C7A8BF3DE96939. No device verification during this audit. H service-dump-smoke.txt:4 shows healthy document 2 and ACK 13. The r7-3h-live-freeze incident is the **preceding G build**.
3. Review [phase gates](R7_IMPLEMENTATION_PLAN.md) and use [source-indexed inventory](R7_RELIABILITY_AUDIT.md) for exact file/line ranges and [failure analysis](R7_FREEZE_ROOT_CAUSE_ANALYSIS.md) for the full causal chain. First isolate provenance and diagnostic reliability. python scripts/verify-native-host.py failed because six vendored desktop files differ. Never refresh a review manifest to silence a failure.
4. Keep one issue per reviewable change, paired protocol ends together. Get approval for implementation scope, any device testing, build or installation. Do not migrate the architecture, change signing or ID, touch the desktop checkout, install tools, add dependencies, change system settings, push, tag, merge or publish as part of this handoff.

## What actually failed

In target/r7-evidence/r7-3h-live-freeze/r7diag.txt:136–164,166–208,266–306, the same process rendered revision 23, hid and came back twice. Native and actor publication continued to 30. A mini toggle reached Rust, applied signals at 30, triggered publication 31 and native pause. Roughly 50 seconds later the click marker was still 23. No Activity recreation is required. No retained host trace identifies the first broken stage. The marker runs on a separate animation callback. Earlier recovery and remount successes do not close this issue.

PlaybackActor on Tokio owns media state independently of Dioxus. Native callbacks enter src/android.rs → src/player/native_bridge.rs → src/player/runtime.rs. Activity views can be replaced. A capture-phase JS click and compositor scroll can succeed while rendering is blocked. Synchronous __events XHR enters the Wry protocol worker under the Android runtime lock and can toggle the actor. Async watch, navigation, effects and render need Tao Poll dispatch followed by Dioxus Desktop poll_vdom. That function checks document and edit completion **before** VirtualDom::wait_for_work. A signal write can therefore succeed with no visible change. More reconciliation timers on the same executor cannot provide recovery.

**First discriminator.** A stable visible outstanding edit with increasing age points toward transport. Distinguish queued vs written vs applied. No pending edit with work queued after ACK favors lost dispatch. Entry without completion needs lock and work timings. Reset without matching initialize needs document tracing. If all counters advance inspect real controls and marker attachment. H samples, truncation and shared counters make negative evidence weak. No blanket timeout reset.

## Ordered work ledger

Severity and confidence are scoped to the defect in the linked reports. The physical cause of the freeze, word completion and Bluetooth silence remains open. All entries below have source anchors, reproduction, correction risks and acceptance in the companion documents.

### 0 · Evidence and provenance

- **L01** reconcile vendor/dioxus-desktop-0.7.10/src app.rs, edits.rs, launch.rs, protocol.rs, waker.rs and webview.rs with the reviewed patches. Pin actual Tao 0.34.8, Wry 0.53.5, Dioxus core/desktop/interpreter 0.7.10 and Media3 1.5.1. No automatic upgrade.
- **F05, L03, L05** preserve monotonic window/document/socket/batch and dispatch counters, sticky stage, lock timing and failure class. Stamp before publication. Filter stale worker completions. Bound retention independently of ordinary event sampling. Gate all instrumentation and remove raw request dumps. No text, URLs, tokens, identifiers tied to people, telemetry or new endpoint.

### 1 · Restore scheduling guarantees

- **F01 P0** vendor/tao-0.34.8/src/platform_impl/android/mod.rs:38–49,295–305,358–382,416–419 drains user events only on Wake. An OS lifecycle fd can consume the turn with the sole wake already spent. Poll once, service queued work on every turn, bound draining and arrange continuation. Return a real closed-loop error. Test processing without a second wake. Changing the poll function alone leaves the drain bug.
- **F06, F07, F08** separate Activity visibility from network/idle transport 6 and delayed effects. Enforce attachment ordering and one foreground writer. Revalidate document before render. Measure mutex wait/hold. Keep synchronized access and one watch and actor. Verify Settings and direct signal render independently of snapshot delivery.

### 2 · Repair mutation delivery

- **F02 P0** desktop edits.rs:548–562,804–841 and webview.rs:589–636. A live socket may never ACK a mutation. Hidden rAF may be legitimate. After measured visible grace classify failures explicitly, with one bounded clean recovery and repeat-failure stop. Keep scheduling independent of blocked UI futures.
- **F03 P0** canceled receiver maps to Ready. Old Blob/frame callbacks can reply on a new socket and the server accepts any binary. Bind auth, initialize, callbacks and ACKs to document, socket and exact batch. Keep JS changes in maintained vendor integration. Close obsolete workers. Invalidate uncertain DOM and remount retained scopes only on a fresh empty renderer. No fake ACK, blind resend, duplicate actor or reused dirty DOM.
- **F04** publish listener location and key atomically before notifying. Bound handshake only, isolate per-connection errors and fence stale reconnect timers.

### 3 · Independent data blockers

- **D01 P0** src/store/handle.rs:255–307 keeps old Io.last through direct transaction commit. Update cache and generation with authoritative bytes including absent sidecars. Flush and reopen A→B→A must yield A.
- **D02 P0** src/features/settings/backup.rs:233–339,495–505 ties finish to a disposable page task. src/player/runtime.rs:502–531 discards traffic while suspended. Give the entire transaction a process owner and operation ID. Guarantee finish after actual worker termination even if UI disappears. Preserve stop commands. Never time out into concurrent writes.
- **D03, D08** include podcasts in global health, flush and halt. Use per-request picker completion with cleanup and one coherent export snapshot. Test cancellation and denied writes on temporary fixtures.

### 4 · Intent, session and resource correctness

- **P03, P04** one monotonic intent across delayed play, retry, pause, lookahead and task removal. Reject stale work again on the main looper. Mirror committed stop-on-removal after restore and capture valid position before teardown.
- **P01, P02, P08** promote the full staged descriptor to current and recovery. Align staged and explicit loudness, speed, episode, missing-media and capability paths. Bind lookahead attempt to UID and queue revision. Bound failed speculation. Reconnect paused on B after A→B.
- **P05, P06** replay desired volume, mute, pitch, speed and session effects on attach. Separate isPlaying from intent and apply wake mode by known source. Preserve handleAudioFocus=true. Test one FX variable at a time. Resetting all previously restored audio but identified no individual cause.
- **P07** coalesce obsolete overlay ticks, retain terminal outcomes and measure queue-copy cost with the UI stalled.

### 5 · Search and navigation

- **S01 P1** src/ui/input.rs:86–136 and src/features/search/page.rs:123–175. Keep autocomplete off and spellcheck false, add autocorrect off and autocapitalize none, inspect actual WebView attributes and EditorInfo. Preserve the raw focused draft and UTF-16 selection. Stop per-keystroke route replacement and controlled stale writes. Handle composition, submit, explicit clears, manually accepted candidates and deliberate suggestion/history selection. Normalize only lookup terms. Literal %41 currently decodes to A. Advance tickets at input time. Keep live search. No provider response should set the field.
- **S02, U02** use search-specific policy and independent completion tickets on Radio and Podcasts. Unify header, page and Android back handling with overlay priority and a real fallback. Test delayed AB then A, edit while tracks and themes change, IME reopen, navigation and separate Samsung Keyboard/Gboard runs. No global keyboard workaround. Missing attributes alone do not prove an IME caused this report.

### 6–8 · Remaining release work

- **D04, D05, D06, D07, U03** preflight owned wipe before halt, reject failed pre-merge backup, use conflict-safe Undo, propagate save outcomes, make grants and URI mappings durable, and validate actual selected entries. Reconcile existing READ_MEDIA_AUDIO/tree support with the SAF-only instruction before altering access. No personal data tests.
- **N01, N02, N03** process conditional 304 before redirects, prevent refresh after unsubscribe and bound episode/search registries.
- **U01, U04, U05** gate inert mobile actions, guard discovery and lyric results by current intent, distinguish pause from cancellation through final download publication.
- **TH01** classification D, currently indeterminate. Retain dynamic theme. Use Cover/preset × animations on/off, positive eligible covers and local negative controls. Measure before optimizing synchronous palette cache writes. CSS interpolation does not schedule one Rust mutation per frame.
- **L02, L03, L04** resolve OS backup eligibility, align notification artwork and redirects with privacy rules, verify MediaSession permissions, JNI error handling and diagnostic vs ordinary Release. Retest L01 and L05. Preserve the temporary PoC package and no-account, no-telemetry, no-updater constraints.

## Reproduction and completion

From the checkout root using existing MSVC, cached host rlibs and Cargo registry, Python and Node, these are the only new experiments. They run in isolation and assert the audited behavior. Do not make a corrected product preserve a failing baseline just to pass these probes.

```powershell
python docs/audit/experiments/transport.py
node docs/audit/experiments/interpreter.cjs
python docs/audit/experiments/store.py
```

Eight Rust transport/scheduler/codec groups, twelve JS groups and one store reproducer ran successfully. Real loopback ACK posts work stranded by an injected lifecycle result. Withheld ACK stays pending, delayed ACK wakes, drop reports Ready and a surplus ACK completes the next edit. JS threw or rejected without an ACK, stale callbacks replied on a replacement, and all four synthetic theme cells acknowledged 100 frames each. The store printed memory=false disk=true. These tests use controlled timing and some substitutes. No physical frequency estimate. Adapt extracted source ranges if the vendor changes. Port invariants into inline tests and invert the defect assertions.

At each approved gate follow AGENTS.md validation and [physical procedures](R7_PHYSICAL_ACCEPTANCE.md). Record exact build, sanitized evidence, settings comparison, failures and remaining uncertainty. Do not claim success from a boot smoke check. Stop on unexplained data changes, privacy risk, user-impacting regression or an unverified recovery path. Report results before starting the next unapproved phase.
