# Phase 8.4B — RC7 build verification

Date 2026-12-31 (Asia/Calcutta). Build checkout `bf7c030` on `r7-release-hardening`, clean at the start. Application and build-script inputs are the Phase 8.4A batch documented at `720ba6f`.

## Host gate and BUILD01

- **PASS — fresh host gate.** `cargo fmt --check`, `git diff --check`, DOM `20/20`, native-host provenance `314/314`, and unfiltered `cargo test --bin whytify` with **568 passed, 0 failed, 7 ignored** (575 discovered). The revised plan specifies the binary suite.
- The original host test executable also reports 575 tests and lists all seven ignores in `rc7-host-ignored.txt`. They cover the loudness benchmark, three live provider tests, OS keyring, desktop hotkeys and the theme-cover dump.
- **PASS — reused Phase 8.4A evidence.** CSS build, strict Clippy for `whytify`, ARM64 cross-checks and Edge layout fixtures `13/13`. Application inputs for these checks match the [Phase 8.4A corrective batch](PHASE_8_4A_FIRST_RUN_UX_AND_CORRECTIVE_BATCH.md). The ordinary release build also compiled the Android target.
- **PASS — single ordinary build.** `scripts/build-android.ps1 -Release` ran with QEMU stopped. The build runner reported **554.8 seconds**, exit **0**, successful `dx` and Gradle execution, normal return to the runner, no inherited-pipe hang and exact `GRADLE_OPTS` restoration (`GRADLE_OPTS_RESTORED=True`). The script scopes `-Dorg.gradle.daemon=false` around `dx`. These timing and exit observations come from the original execution handoff. The local `rc7-build.log` contains only the initial `dx` line. Gradle's saved release lint report says `No issues found.`

Host free RAM rose from 2.71 GiB to 4.52 GiB after stopping QEMU. Drive C had 64.13 GiB free before compilation.

## Exact artifact

- `dist/private-beta/Phase8.4B-RC7/Whytify-Mobile-Phase8.4B-RC7.apk`, **20,614,991 bytes**.
- SHA-256 **`BC7B5B203AC82EBBD39FEBDC040429C0B1E2BF4FDBE8D80FF6B61A7B084666BC`**. The tester README, checksum file and installed guest `base.apk` agree.
- Development certificate SHA-256 `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`. `apksigner` verified v2 and v3 (`v1=false`).
- APK application label `Whytify`. Development package `com.suyashyadav21.whytify.poc`, version `0.3.0` / code `1`, min SDK `26`, target SDK `35`. Backup is disabled and the release is non-debuggable.
- Manifest permissions are `INTERNET`, `ACCESS_NETWORK_STATE`, `WAKE_LOCK`, `POST_NOTIFICATIONS`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `FOREGROUND_SERVICE`, `READ_MEDIA_AUDIO` and package-scoped `DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION`. Exported components are the launcher, the Media3 session service and the AndroidX profile installer receiver protected by `android.permission.DUMP`. `SafPickerActivity` and AndroidX Startup's provider are private.
- The sole native library is `lib/arm64-v8a/libmain.so`, with `4/4` ELF load segments aligned to `0x4000`. The manifest enables native library extraction. `zipalign -c -P 16 4` returned `0`. Packaging alignment and 16 KB kernel runtime acceptance are separate gates.
- APK audit found `0/15` forbidden diagnostic markers and `11/11` retained production markers. Full evidence is under `target/r7-evidence/phase8-4b/`.

All historical signed APKs were preserved. RC6 is superseded and is unsuitable for distribution with its historical checksum file. That file still identifies Execution A, while the preserved on-disk RC6 is Execution B (`63FC0889…5427`). See the [Phase 8.3 reconciliation](PHASE_8_3_RECONCILED_VERIFICATION_MATRIX.md).
