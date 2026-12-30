# Pinned Android host patches (R2.1.2)

Versions remain Tao 0.34.8, Wry 0.53.5, dioxus-desktop 0.7.10 and dioxus-core 0.7.10. Published
sources and upstream licences are preserved in vendor; Cargo path overrides
make the build independent of edits to the global registry cache.

## Patch footprint (ownership targets identified before implementation)

- `tao/src/platform_impl/android/ndk_glue.rs`: own one application GlobalRef for
  process lifetime, initialize ndk_context once, start native main once, and
  validate Activity identity for detach/lifecycle callbacks. Window-manager and
  Activity references remain attachment scoped. ndk-context 0.1.1 is unchanged;
  its initialization assertion is retained.
- `wry/src/android/{mod.rs,main_pipe.rs,binding.rs}`: one Android-looper pipe,
  synchronous old-view disposal, replay cached view configuration on new Activity,
  and generation-aware callbacks. No Activity is retained after detach.
- `wry/src/android/kotlin/{WryActivity,RustWebView,RustWebViewClient,Ipc}.kt`:
  attachment generation, disposal and stale callback rejection.
- `dioxus-desktop/src/{app.rs,assets.rs,edits.rs,ipc.rs,launch.rs,protocol.rs,webview.rs}`:
  retain the process VirtualDom, reset document/socket state, guard request and
  queued IPC generations, keep `AssetHandlerRegistry` (`Rc<RefCell<...>>` and
  `Callback`) exclusively on the runtime thread, and dispatch custom asset
  requests from request workers over `UserWindowEvent::AssetRequest` with a
  `Send`/`Sync` name index (`RegisteredAssetHandlers`) and `503`/`410` lifecycle
  guards. Desktop initial rebuild and window-exit behavior are preserved.
- `dioxus-core/src/virtual_dom.rs`: a 16-line remount API reuses existing suspense
  unmount/create machinery without rerunning or duplicating component scopes.
  It is called by the patched Android host; a portable Rust regression exercises
  20 remounts, state retention, stable scope counts and exactly one callback/event.
- Whytify Kotlin host/bridge: register the current Activity explicitly, restore
  scoped DOM appearance after browser creation, and exercise service recovery
  through a debug-only controlled service-loss test.

## Ownership

The JavaVM, application context, Rust runtime, VirtualDom and Media3 controller
are process owned. Each Activity gets a new generation and a new WebView. The
previous view is destroyed and its global references released on the Android
main looper. Native media events retain playback-generation identity and continue
while no UI is attached. UI callbacks from retired views are rejected. Asset
loading borrows an application context kept valid until process termination.

## Maintenance

Only these four existing dependencies are vendored. Do not edit the Cargo
registry or upgrade versions to maintain these patches. Keep Android changes
isolated behind target guards and retain upstream notices. Rebase the documented
patches explicitly when a future dependency update is approved; recreate, stale
callback, asset, service-loss and desktop regression tests are mandatory then.

## Reproduction and provenance

- Cargo.toml `[patch.crates-io]` points to these four versioned vendor directories.
  Cargo.lock changes only their source/checksum records; all dependency versions
  match baseline 3e549a6. No global registry files were edited.
- `patches/native-host/*.patch` contains minimal, line-ending-normalized review
  diffs against the published .crate archives. `sources.json` records archive
  checksums, exact published VCS metadata, changed paths and all 314 file hashes.
  Published VCS records say dirty=true; the published archive checksums, matching
  the baseline lockfile, identify the actual source packages.
- `python scripts/verify-native-host.py` verifies checked-in source hashes and
  local path resolution without reading the registry. `--record` intentionally
  regenerates review diffs/hashes from cached published archives after a patch edit;
  review regenerated diffs rather than treating new hashes as proof of correctness.
- Dioxus published packages omit licence files. Their MIT/Apache notices were
  copied from the exact upstream Dioxus commit
  `57d6794ad60b949e5bd8aa282f6f8c3dc97a365e`. Tao/Wry licence files and every existing
  source copyright are preserved. LICENSE, NOTICE.md and THIRD_PARTY_NOTICES.md
  remain unchanged.
- Build normally with `scripts/build-android.ps1`. Cargo compiles these paths;
  Wry's build script supplies the patched Kotlin templates and the existing build
  overlay supplies Whytify's MainActivity/bridge/service. No registry-cache edit,
  manual generated-project patch or dependency upgrade is needed.

The patch is specific to this pinned, single-window Android PoC. It is not an
upstream-supported lifecycle guarantee for arbitrary Dioxus applications. Future
approved upgrades must explicitly port or remove these patches and repeat hardware
acceptance and desktop regressions. The existing Android runtime mutex remains an
upstream synchronization constraint, not a general framework thread-safety rewrite.

## Validation

ARM64 script build and SM-A176B/API 37 acceptance pass: 10 consecutive true
recreations, original task replacement, playback/position and appearance recovery,
packaged asset loads, real session/service destruction and reconnection, weak
reference disposal and cold restart. See the investigation document for exact
results and local evidence. The source verifier passes independently of registry
source contents.

The first reattachment experiment exposed stale DOM callback IDs after repeating
VirtualDom::rebuild. The additional dioxus-core 0.7.10 patch adds
`src/virtual_dom.rs::remount_in_empty_renderer`, using existing suspense detach
and create_scope code to reclaim element IDs while retaining scopes/hooks.
The initial document still follows rebuild; replacement documents remount.

## Phase 0 reconciliation (2026-12-25)

Reviewed all six files that drifted after `ec29bf5` (`app.rs`, `edits.rs`,
`launch.rs`, `protocol.rs`, `waker.rs`, `webview.rs`) across commits `9005b11`,
`16634dc`, `644171f`, and `57f529e`:

- Preserved the Android unacked-disconnect drop fix (`9005b11`) and condvar guard
  drop (`57f529e`).
- Fixed detached attachment generation `0` authorization in `webview.rs` and
  `protocol.rs::index_request` so `gen == 0 || gen != current` is rejected
  consistently across all handlers.
- Removed raw request/headers/body logging on parse failure in `webview.rs` (`L05`).
- Added `lifecycle-diagnostics` feature to `tao-0.34.8/Cargo.toml` and
  `dioxus-desktop-0.7.10/Cargo.toml` so all host/Tao diagnostic counters,
  `DiagStore`, `dx-ack-watchdog`, C symbols, and the `R7DIAG_ACK` JS wrapper are
  compiled out of ordinary builds (`L03` Phase 0 portion).
- Upgraded `DiagStore`, `android_sync_lock.rs`, `tao` atomic counters, and the
  `R7DIAG_ACK` wrapper (`F05`). Regenerated `patches/native-host/*.patch` and
  `sources.json` via `python scripts/verify-native-host.py --record`;
  `python scripts/verify-native-host.py` passes (314 files verified).

## Phase 1 updates (2026-12-26)

- `tao-0.34.8/src/platform_impl/android/mod.rs` (`F01`): replaced `poll_all` /
  `poll_all_timeout` with `poll_once` / `poll_once_timeout`, drained queued user
  events on every live turn with bounded fairness (`USER_EVENT_DRAIN_BUDGET = 64`),
  added non-blocking continuation when backlog remains, returned
  `EventLoopClosed` when enqueue fails, and handled `Poll::Callback` / unknown
  fd idents without panicking.
- `dioxus-desktop-0.7.10/src/{edits,webview}.rs` (`F07`): added
  `WryQueue::is_document_ready()` and revalidated document readiness under both
  the `wait_for_work` and `render_immediate` guards in `poll_vdom`.
- Regenerated review diffs and `sources.json`; `verify-native-host.py` passes
  (314 files verified).

## Phase 2 updates (2026-12-26)

- `dioxus-desktop-0.7.10/src/{app,edits,protocol,webview}.rs` (`F02`, `F03`, `F04`):
  - Atomic `ServerLocation.version` publish-before-notify, single-lock
    `edits_location_script()`, `observed_location_version`, bounded handshake
    threads (`MAX_CONCURRENT_HANDSHAKES = 8`), and 5 s handshake-only timeout.
  - Paired Android 24-byte LE edit frame header + 25-byte LE ACK frame binding
    `(doc_seq, conn_seq, edit_seq, status)`; desktop protocol unchanged.
  - Typed `EditFlushPoll`, visible-only 5 s timeout with resume grace
    (`dioxus_desktop_set_edits_foreground`), `RecoveryController` (max 2 bounded
    clean reload/remount attempts with one-shot navigation permit), and
    `document_seq` revalidation under `poll_vdom` Guards 2 & 3.
- Regenerated review diffs and `sources.json`; `verify-native-host.py` passes
  (314 files verified).

## Phase 7.5D.1 updates (2026-12-27)

- `dioxus-desktop-0.7.10/src/{android_sync_lock,app,event_handlers,protocol,webview}.rs`
  (secondary JNI `PoisonError` SIGABRT fix triggered by live `U02` panic):
  - Replaced panicking `android_runtime_lock()` / `android_runtime_lock_tagged()`
    `.lock().unwrap()` with fail-closed `try_android_runtime_lock()` /
    `try_android_runtime_lock_tagged()` backed by `lock_or_mark_poisoned()`.
  - Never calls `into_inner()` and never touches potentially inconsistent
    `VirtualDom` state after poisoning; sets sticky `RUNTIME_LOCK_POISONED`,
    decrements diagnostic `WAITERS`, and logs `runtime_lock_poisoned` once
    under `lifecycle-diagnostics`.
  - JNI-reachable handlers return HTTP `503 Service Unavailable`
    (`protocol.rs::index_request`) or `SynchronousEventResponse::new(false)`
    (`webview.rs::try_handle_event`) instead of unwinding across JNI (`SIGABRT`).
  - Non-JNI runtime paths (`poll_vdom`, `handle_initialize_msg`, hot reload,
    `event_handlers.rs`) return early without mutating corrupted state.
  - Added portable `android_sync_lock::tests` regression coverage.
- Phase 7.5D.3: added explicit `"runtime_lock_poisoned"` failure match arm in
  `edits.rs::host_diag` so Release builds retain the bounded once-per-process
  poison diagnostic event instead of constant-folding it away.
- Regenerated review diffs and `sources.json`; `verify-native-host.py` passes
  (314 files verified).

## Phase 8 updates (2026-12-30)

- `wry/src/android/kotlin/RustWebView.kt` (`P8.4`): explicitly hardened Android
  WebView defaults (`allowFileAccess = false`, `allowContentAccess = false`,
  `setGeolocationEnabled(false)`, `javaScriptCanOpenWindowsAutomatically = false`,
  `mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW`). Regenerated
  `patches/native-host/wry-0.53.5.patch` and `sources.json` via
  `python scripts/verify-native-host.py --record`.
