# Cloudroom / Agent-Independent Handoff

## Identity and scope
- Repository: Whytify-mobile, https://github.com/suyashyadav21/Whytify-mobile.git, branch main.
- Provenance: desktop a4d9b85 -> validated Android df55687 -> independent M0 baseline bc5ebdea20ed34c094060d326d9226c99c6a64e5. Preserve LICENSE, NOTICE.md and THIRD_PARTY_NOTICES.md.
- PoC ID remains com.suyashyadav21.whytify.poc (Whytify PoC). No production cutover, pushes, tags, releases, dependency upgrades or other repository changes.
- R2.1, R2.1.2, R2.1.3 (native-host memory-safety fix), R2.2 (production playback & queue integration), R2.3, R2.3.1, and R2.3.2 are implemented and verified (**PASS**). R3 remains unstarted.

## Current contracts
- Read AGENTS.md, PROJECT_STATUS.md, ARCHITECTURE.md and BUILD.md before changing code.
- Rust owns logical queue/controller decisions; Media3 owns actual playback/session execution. JNI command return means queued, while sequenced native events report observed state. Native callbacks only enqueue data; Dioxus's consumer applies current-generation ordered observations.
- CoreCell uses the same OnceLock/Mutex implementation in production/tests. Do not hold it across JNI, external callbacks, signals or awaits. Recursive access fails immediately; poisoned state is reset with generation invalidation.
- Generic evalJs/eval_js APIs are removed. Use ui::dom::Update for appearance/DOM changes; the Android bridge accepts JSON for a fixed packaged dispatcher. Keep CSP unchanged. Do not concatenate metadata, URLs, lyrics or user input into source. The dispatcher is copied by scripts/build-android.ps1.
- Kotlin controller work/listeners/ticker use the main looper. Pending load/play/pause/seek survives async connection; stop disposes listeners/future; disconnect attempts one recovery. Activity references are weak, application context owns the controller. This foundation is not verified service/process-death recovery.
- The build overlay sets MainActivity singleTask to prevent duplicate native runtimes on normal re-entry; R2.1.2 supplies the pinned native-host detach/reattach path (`docs/NATIVE_HOST_PATCHES.md`) for true Activity destruction/recreation and controlled service-loss recovery.
- Android data is Context.getFilesDir()/whytify (development WHYTIFY_DATA_DIR override retained). Backend caches currently live under that root; getCacheDir helper exists but is not used by them. SAF read grants and android-uris.json persist. Android scrobbling secret writes fail explicitly; no Keystore support is implemented.

## Verification and blocker
- Existing MSVC developer shell works; see BUILD.md. No tool installation needed.
- `python scripts/verify-native-host.py` PASS (314 files verified against `patches/native-host/sources.json`, no registry edits).
- fmt and Clippy with denied warnings PASS. Rust: 414 passed / 7 ignored / 0 failed (includes `transport_events_bypass_generation_filter_and_dispatch`). Node DOM dispatcher tests: 2 passed.
- ARM64 debug script builds (`109.97 MiB`). R2.3 has an ARM64 release APK (`18.68 MiB`, development-debug certificate only); release playback/performance verification is still pending. See the R2.3 record in PROJECT_STATUS.md and commands in BUILD.md.
- SM-A176B/API 37 (`node scripts/test-android-lifecycle.cjs` & `node scripts/test-android-queue.cjs`): PASS. Verified 10 consecutive recreations, 3-track queue auto-advance, seek/pause/resume, live queue mutations, `ForwardingPlayer` MediaSession `next`/`previous`/`play` dispatch, shuffle/repeat, service-loss recovery, and cold-restart queue restoration (`Idle`) without auto-play. Bluetooth was disabled during automated scripts and restored in `finally`.
- Pending: physical headphone/lock-screen tests, API 26-36, release benchmarks and SAF metadata/revocation.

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

## R2.1.2 resolution
- Implemented repository-managed Cargo patches in `vendor/` (`tao-0.34.8`, `wry-0.53.5`, `dioxus-desktop-0.7.10`, `dioxus-core-0.7.10`) with review diffs and checksums in `patches/native-host/` and architecture/provenance in `docs/NATIVE_HOST_PATCHES.md` and `docs/ARCHITECTURE.md`.
- Raw acceptance logs/memory dumps are local and gitignored under `target/r212-evidence/`; R2.1.1 raw artifacts remain under `target/r211-evidence/`. Do not commit/upload raw memory dumps. R2.2 is complete.

## R2.3 release verification (PASS; closed 2026-12-16)
- Added release keep rules for `dev.dioxus.main` and `com.suyashyadav21.whytify.poc`. Without them, R8 removes JNI-reflected methods and release startup aborts in `WryActivity_create`. The fixed release APK starts on SM-A176B/API 37; `TEST_*` controls are absent from DEX.
- Build details, APK analysis, the JDK 25.0.3 lint task failure, and API 26-29 `getCurrentWindowMetrics()` guard concern are in `docs/PROJECT_STATUS.md`; reproducible commands are in `docs/BUILD.md`.
- Partial release performance evidence was captured on SM-A176B/API 37: process-cold (OS caches warm) launch median 407 ms (397/407/716), warm launch median 60 ms (45/60/67), main PSS/RSS 189,777/310,248 KiB (with an earlier sample 215,095/326,409), renderer PSS/RSS 69,315/137,512 KiB, and one idle CPU sample at 0%. Initial-render `gfxinfo` had 22 frames / 15 janky; this is not representative scroll timing. Full method and limits are in `docs/PROJECT_STATUS.md`.
- Release ADB touch checks passed for play, pause, resume, seek, next and previous. Cold restore passed: queue/track/position/repeat/shuffle restored in Idle/paused state without autoplay.
- An initial release run stopped at a 20-second fixture boundary. The final R2.3.2 acceptance run below superseded that failure.
- Active main/renderer PSS/RSS samples were 235,138/333,646 and 86,954/155,328 KiB, with one-shot CPU 14.2%/17.8%. While background and playing, samples were 107,742/204,048 and 65,930/135,364 KiB, CPU 14.2%/3.5%. After playback stopped, idle samples were 100,780/197,364 and 58,206/105,432 KiB, CPU 0%/0%. Snapshots only; see `docs/PROJECT_STATUS.md`.
- Physical headphone disconnection and actual lock-screen media button checks were previously accepted and were not repeated because no relevant regression was identified. Deferred: shuffle/repeat edge cases and mobile UI frame timing (R3), HTTPS streaming/recovery (R5), missing media and SAF metadata/revocation (R4), API compatibility and JDK lint (R7), and the debug ZIP gap (low priority).


## R2.3.2 independent playback runtime
- Moved authoritative Android playback/queue state into `src/player/state.rs` (`PlaybackState`, `PlaybackSnapshot`, `UiEffect`) and `src/player/runtime.rs` (`PlaybackActor` on dedicated `whytify-playback` Tokio thread, `OnceLock<PlaybackHandle>`).
- `PlayerRoot` calls `crate::android::media3_connect()` without replacing `EVENT_TX` and applies `PlaybackSnapshot` / `UiEffect` updates exclusively on the Dioxus UI thread. `WhytifyMediaService.kt` retains `C.WAKE_MODE_LOCAL`.
- Verified: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (421 passed, 0 failed, 7 ignored), `node --test scripts/test-dom.cjs` (2/2), `python scripts/verify-native-host.py` (314 files), and dev-signed ARM64 release APK (`18.71 MiB`, `app-release-dev-signed.apk`).
- Final SM-A176B/API 37 acceptance: installed with `adb install -r`; three-track Repeat All played screen-off for 675 seconds, with every 15-second sample still Playing and repeated wraps. Foreground UI synchronized. Paused cold restore returned Fixture 3 at about 6 seconds, queue index 2/3, Repeat All, Idle/paused, without autoplay.
- `ExoPlayer:WakeLockManager` was present while playing and absent after pause, Stop, and force-stop/player release. No crash or ANR was found. Device settings were originally timeout 30000 ms and stay-awake value 15 (enabled); stay-awake was temporarily set to 0 during screen-off testing, then restored to 15.
- R2.3, R2.3.1, and R2.3.2 are closed. JDK 25.0.3 `lintVitalAnalyzeRelease` remains open for R7. Other deferred work is listed in PROJECT_STATUS.md. Do not push or start R3.
