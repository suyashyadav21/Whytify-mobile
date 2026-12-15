# R2.1.1 Activity recreation investigation

Date: 2026-12-16. Baseline: `8a6453e`. Device: SM-A176B, API 37.

Status: **Resolved in R2.1.2 (2026-12-16)**. The pinned native-host lifecycle
correction (`vendor/` + `patches/native-host/`, documented in
`docs/NATIVE_HOST_PATCHES.md` and `docs/ARCHITECTURE.md`) resolved the duplicate
`ndk_context` initialization abort, stale JNI asset reference, and DOM callback
remount issues without dependency version upgrades. Physical-device acceptance
(`scripts/test-android-lifecycle.cjs`) passed on SM-A176B/API 37.

*(Historical R2.1.1 investigation record follows below.)*

## Reproductions and exact failure evidence

### Replacement while playing: proven JNI initialization abort

Start the PoC, play its bundled WAV, then run:

```powershell
adb shell am start -f 0x10008000 -n com.suyashyadav21.whytify.poc/dev.dioxus.main.MainActivity
```

This command replaces the task; it is not identical to Activity.recreate(). Both
paths were investigated separately. Baseline idle replacement exited the process
with status 0. Active replacement reproduced SIGABRT and stopped playback:

- 01:38:29.714: original Activity paused; no original onDestroy precedes the panic
  in the captured process log.
- 01:38:29.918: panic hook identifies `ndk-context-0.1.1/src/lib.rs:87`:
  `assertion failed: previous.is_none()`.
- 01:38:29.922: `panic in a function that cannot unwind`.
- 01:38:30.474: SIGABRT on the Android main thread, PID/TID 23275.
- Fresh `/data/tombstones/tombstone_16` contains the complete native backtrace.
  It has no separate Abort message field; the panic log supplies the assertion.

Relevant stack, with unrelated ART frames omitted here only:

```text
ndk_context::initialize_android_context
tao::platform_impl::platform::ndk_glue::create
Java_dev_dioxus_main_WryActivity_create
core::panicking::panic_cannot_unwind
std::process::abort
libc abort
```

The installed libmain.so Build ID and tombstone Build ID both equal
`e7ac44b78b52ef11c5b540cb5cbd2d7db2127b98`. Existing NDK llvm-addr2line resolves
PC 0x5707804 to `Java_dev_dioxus_main_WryActivity_create`; PC 0x6d607c4 resolves
to `core::panicking::panic_cannot_unwind` (core panicking.rs:337).
Application-level line information is limited by the existing dev `debug = 0`
profile; the panic hook independently identifies the exact assertion/source line.

### Real Android configuration recreation: process lifetime is wrong

The generated manifest does not handle fontScale itself. A reversible font-scale
change exercised Android's `handleRelaunchActivity` path, without changing the
manifest or disabling recreation. The original value, 1.0, was restored in finally.

For PID 21432, at 01:37:14:

1. onPause at .490, onStop/handleRelaunchActivity at .501, onDestroy at .505.
2. libc reports a destroyed-mutex FORTIFY failure on TID 21510 at .567.
3. Replacement onCreate at .614; another mutex diagnostic on the main thread at .620.
4. Android records EXIT_SELF/status 0 at .805; playback cannot survive process exit.

No new complete tombstone was produced for this exit race. Its exact mutex caller
cannot be symbolicated from the available log. It must not be presented as the
proven cause of the separately captured main-thread initialization SIGABRT.

## Narrow workaround actually tested

Only the Android launch configuration was temporarily changed to
`with_exits_when_last_window_closes(false)`. This is a supported Dioxus setting;
no errors, Activity callbacks, AudioFocus or configuration changes were suppressed.

The ARM64 build/install succeeded. Configuration recreation initially retained
PID 24742, but successful UI recovery was not established before the abort. The
sampled accessibility dump contained no text, which alone does not prove a blank
rendered UI. Thread rows increased from 97 to 109;
that is a warning observation, not a completed leak proof. About nine seconds
after destruction, ART aborted on TID 24827 (`ThreadPoolForeg`):

```text
JNI DETECTED ERROR IN APPLICATION:
jobject is an invalid global reference: 0x5152
(stale reference with serial number 4 v. current 5)
in call to GetObjectClass
from ... RustWebViewClient.handleRequest(...)
```

Fresh tombstone_17 and its matching libmain.so have Build ID
`78de1cfa5b3bfefdb386a968f97ca1d93773e459`. Symbolication identifies:

```text
CheckJNI::GetObjectClass
JNIEnv::get_object_class / call_method
dioxus_asset_resolver::native::to_java_load_asset
dioxus_asset_resolver::native::resolve_asset / serve_asset
dioxus_desktop::protocol::desktop_handler
wry::android::binding::handle_request
Java_dev_dioxus_main_RustWebViewClient_handleRequest
```

This setting alone is rejected: keeping the process alive does not repair the
Activity reference lifetime or demonstrate a working recreated UI. It is not retained in Git.

## Source-supported diagnosis

Inspected the installed pinned sources, without modifying the Cargo registry:

- Tao 0.34.8 `platform_impl/android/ndk_glue.rs::create` initializes the process
  ndk_context on every WryActivity creation, then registers Wry's new Activity
  GlobalRef and spawns a new native main/event-loop thread. Its destroy function
  releases the process context. These operations are not associated with an
  Activity generation or an ownership lease.
- ndk-context 0.1.1 deliberately asserts that initialization occurs only once
  until release. Its assertion correctly detects Tao's overlapping initialization;
  removing the assertion would not repair ownership.
- Wry 0.53.5 registers an Activity-owning MainPipe on the Android looper. Its
  OnDestroy message unregisters that callback. Setup and teardown share a process
  pipe and lack Activity-generation tagging. Whether a delayed old OnDestroy
  specifically destroys a new pipe remains a hypothesis, not a proven interleaving.
- Dioxus 0.7.10 `App::window_destroyed` removes the UI and requests loop exit when
  the last window closes. Tao's `EventLoop::run` then calls process::exit. Media3
  currently shares that process, so default UI destruction also kills playback.
- Dioxus asset resolver 0.7.10 `native.rs::to_java_load_asset` borrows the raw
  context from ndk_context and calls getAssets without acquiring an owned JNI
  reference/lease. The second tombstone proves this path reaches ART with a stale
  global reference during recreation, although the exact release interleaving
  still needs tracing as part of the fix.

The proven failures are in the pinned native host/asset lifecycle, not in Android's
AudioFocus policy or a Media3 player callback. Whytify uses that lifecycle directly;
its bridge's weak Activity reference and callback sequence checks cannot protect
the framework's separate global context and asset callbacks. This does not certify
all application JNI handling: its own borrowed-context path must be covered by the
eventual ownership fix too.

## Proposed implementation boundary (approval required)

Recommended next step: a repository-owned, pinned-version lifecycle adapter/patch
for the existing Tao/Wry/Dioxus host, with no version upgrade initially:

1. Establish one process-owned Rust runtime. Activity replacement attaches a new
   UI host to it; destroying a UI must not call process::exit while playback runs.
2. Own JavaVM/application context independently of Activity. Give every Activity
   and WebView attachment a generation and scoped GlobalRefs; only the owning
   generation may detach/release them. Asset requests must retain a valid context
   for the entire JNI operation.
3. Serialize old WebView teardown/new attachment and reject callbacks from retired
   views. Preserve shared controller/queue decisions and restore UI from the native
   session without introducing the R2.2 production queue integration.
4. Add controlled debug-only service-loss injection and recreation tests; verify
   10 consecutive cycles plus state recovery, callback counts and retained resources.

This changes ownership and reattachment in the framework host, beyond a safe
single-call application fix. User instruction requires approval for a major
architecture change; implementation stops at that boundary. No dependency upgrade
is proposed or claimed necessary. A newer release should only be considered after
specific recreation support is demonstrated, not as an assumed cure.

Rejected alternatives: singleTask only prevents ordinary duplicate launches; the
keep-alive setting failed above; clearing/reinitializing ndk_context or catching
the JNI panic alone leaves stale asset callbacks and process-exit behavior intact.
Skipping native destroy/recreation, adding configChanges or disabling CheckJNI or
AudioFocus would mask failures and is not proposed.

## Verification and local evidence

- Rust formatting and Clippy with denied warnings pass.
- Rust tests: 412 passed, 7 ignored, 0 failed. Both actual DOM-dispatcher security
  tests pass. These preserve R2.1 regressions; they do not prove a recreation fix.
- The diagnostic ARM64 APK built and installed; the clean baseline rebuild also passed
  after reverting the experiment. Its native Build ID matches the original baseline. Existing Android-only/deprecation warnings remain.
- Idle replacement, active replacement and configuration recreation fail as
  described. No after-fix results exist: paused/background recreation, actual
  service-loss recovery, 10 successful cycles and resource-leak acceptance remain
  pending approval and implementation. Ordinary cold launch after restoring the
  baseline was checked through the WebView DOM (Whytify PoC/Idle, Dark/Teal); no crash fix is claimed.
- Font scale and Bluetooth settings were restored. No logs were cleared, no user
  audio was changed, and no other repositories/dependencies were modified.
- Full process logcat, crash logcat, panic records, exit records, tombstones,
  matching libraries/APK and symbolication are local only under
  `target/r211-evidence/`. Raw tombstones contain memory/system information and
  must not be committed or uploaded as part of routine Git work.

API references consulted: [Activity lifecycle](https://developer.android.com/reference/android/app/Activity)
and [Instrumentation](https://developer.android.com/reference/android/app/Instrumentation).
Pinned framework source locations are recorded above so another provider can
continue without repeating the investigation.
