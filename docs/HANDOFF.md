# Cloudroom / Agent-Independent Handoff

## Identity and scope
- Repository: Whytify-mobile, https://github.com/suyashyadav21/Whytify-mobile.git, branch main.
- Provenance: desktop a4d9b85 -> validated Android df55687 -> independent M0 baseline bc5ebdea20ed34c094060d326d9226c99c6a64e5. Preserve LICENSE, NOTICE.md and THIRD_PARTY_NOTICES.md.
- PoC ID remains com.suyashyadav21.whytify.poc (Whytify PoC). No production cutover, pushes, tags, releases, dependency upgrades or other repository changes.
- R2.1 foundation changes are implemented; lifecycle acceptance FAILED. R2.2 is NOT started or approved. R2.1.1 reproduced and localized the blocker; next work requires approval for the pinned runtime lifecycle ownership/reattachment patch described in R2_1_1_ACTIVITY_INVESTIGATION.md.

## Current contracts
- Read AGENTS.md, PROJECT_STATUS.md, ARCHITECTURE.md and BUILD.md before changing code.
- Rust owns logical queue/controller decisions; Media3 owns actual playback/session execution. JNI command return means queued, while sequenced native events report observed state. Native callbacks only enqueue data; Dioxus's consumer applies current-generation ordered observations.
- CoreCell uses the same OnceLock/Mutex implementation in production/tests. Do not hold it across JNI, external callbacks, signals or awaits. Recursive access fails immediately; poisoned state is reset with generation invalidation.
- Generic evalJs/eval_js APIs are removed. Use ui::dom::Update for appearance/DOM changes; the Android bridge accepts JSON for a fixed packaged dispatcher. Keep CSP unchanged. Do not concatenate metadata, URLs, lyrics or user input into source. The dispatcher is copied by scripts/build-android.ps1.
- Kotlin controller work/listeners/ticker use the main looper. Pending load/play/pause/seek survives async connection; stop disposes listeners/future; disconnect attempts one recovery. Activity references are weak, application context owns the controller. This foundation is not verified service/process-death recovery.
- The build overlay sets MainActivity singleTask to prevent duplicate native runtimes. True destruction/recreation still fails and must not be described as fixed.
- Android data is Context.getFilesDir()/whytify (development WHYTIFY_DATA_DIR override retained). Backend caches currently live under that root; getCacheDir helper exists but is not used by them. SAF read grants and android-uris.json persist. Android scrobbling secret writes fail explicitly; no Keystore support is implemented.

## Verification and blocker
- Existing MSVC developer shell works; see BUILD.md. No tool installation needed.
- fmt and Clippy with denied warnings PASS. Rust: 412 passed / 7 ignored / 0 failed. New production synchronization, dispatch, event-order and serialization cases pass; 2 Node dispatcher tests pass.
- ARM64 debug script builds. Android-only unused-code and generated Gradle/SDK warnings remain. Release performance was not tested.
- SM-A176B/API 37: installed PoC; launch/play/pause/seek, native/UI synchronization, theme/accent and short background playback verified. Rose now maps to stored Pink correctly. Initial external Bluetooth MEDIA_PAUSE interference was isolated with Bluetooth briefly disabled and then restored.
- Final singleTask APK: ordinary Home -> explicit MainActivity re-entry preserves the same process and Playing state. Rapid MediaSession pause/play/pause updates UI correctly.
- Reproduce forced recreation: `adb shell am start -f 0x10008000 -n com.suyashyadav21.whytify.poc/dev.dioxus.main.MainActivity` while playing. Process/playback terminates; libc logged `pthread_mutex_lock called on a destroyed mutex`. A duplicate Activity launch also produced a native SIGABRT before singleTask mitigation.
- Installed Dioxus 0.7.10 exits its loop after the last window is destroyed; Tao 0.34.8 releases ndk_context during destroy. R2.1.1 now proves a main-thread duplicate ndk_context initialization abort and, with the keep-alive workaround, an asset-resolver stale global JNI reference. Full teardown interleavings and a safe runtime recovery implementation still need work. Do not bypass native destroy or disable AudioFocus to hide this failure.
- Pending: successful forced recreation, actual service-disconnect/reconnect fault injection, physical headphone/lock-screen tests, API 26-36, release benchmarks and SAF metadata/revocation.

## Device commands
- MainActivity: dev.dioxus.main.MainActivity. Use `adb shell monkey -p com.suyashyadav21.whytify.poc -c android.intent.category.LAUNCHER 1` for normal launch.
- Wait about 3 seconds after install -r before force-stop/launch. Use shell screencap + adb pull for screenshots; PowerShell binary redirection corrupts PNGs.
- Development remains Rust + Dioxus 0.7 Mobile + Kotlin/JNI + Media3 1.5.1. Full mobile UI, native queue integration and future iOS work remain separate tasks.

## Local implementation commits
- a317bbe: production playback synchronization and tests.
- e89265a: scoped DOM bridge, native event/lifecycle foundation, singleton Activity build overlay and Rose/Pink fix.
- Documentation is committed separately after these changes. Nothing was pushed.

## Changed file inventory
- Playback: src/player/controller.rs, src/player/engine.rs, src/player/mod.rs, src/player/native_bridge.rs, src/android.rs.
- Native UI boundary: android/src/main/kotlin/com/suyashyadav21/whytify/poc/WhytifyAudioBridge.kt, android/src/main/assets/whytify-dom.js, src/ui/dom.rs.
- Reused DOM consumers/settings: src/ui/mod.rs, src/ui/theme.rs, src/ui/slider.rs, src/theme/mod.rs, src/features/android_poc.rs, src/features/settings/boot.rs, src/features/settings/user_css.rs, src/store/settings.rs.
- Scripts: scripts/build-android.ps1, scripts/test-dom.cjs.
- Documentation: docs/ARCHITECTURE.md, docs/BUILD.md, docs/CORE_API.md, docs/PRIVACY.md, docs/PROJECT_STATUS.md, docs/HANDOFF.md.

## R2.1.1 handoff (investigation complete; implementation approval boundary)
- Read `docs/R2_1_1_ACTIVITY_INVESTIGATION.md` for exact stacks, Build IDs, timestamps, source functions, rejected workaround and the concrete proposed patch boundary.
- Fresh active-replacement tombstone_16: PID/TID 23275, main-thread SIGABRT; ndk-context lib.rs:87 asserts previous.is_none inside Tao create / WryActivity_create. Installed baseline library Build ID matches exactly. The earlier destroyed-mutex message is not a sufficient standalone root-cause diagnosis.
- Real Android fontScale recreation was tested separately from task replacement. Default Dioxus destroys the last window and Tao exits the whole process, killing the colocated Media3 service.
- The single application-level keep-alive setting was built and tested. It initially preserved the process, but UI recovery was not established before ART aborted on WebView ThreadPoolForeg: stale global jobject in Dioxus asset loading / Wry handleRequest (tombstone_17). The setting was rejected and reverted; no production source change remains.
- Proposed next step is a pinned-version process-runtime/Activity attach-detach ownership patch with valid scoped context references and stale-view rejection. This crosses the framework lifecycle architecture boundary, so the user's R2.1.1 stop-for-approval instruction applies. No dependency upgrade was made or assumed necessary.
- Formatting/Clippy pass; Rust 412 passed / 7 ignored / 0 failed; Node security 2 passed. ARM64 diagnostic and reverted-baseline builds passed; the restored baseline renders Whytify PoC/Idle with Dark/Teal. Ten successful recreation cycles, paused/background recreation acceptance, actual service-loss recovery and leak checks remain pending; no fix/pass result exists.
- Complete evidence is local and gitignored under `target/r211-evidence/`; do not commit/upload raw memory dumps. Original baseline APK restored; phone font_scale=1.0 and Bluetooth enabled restored. R2.2 remains unstarted.
