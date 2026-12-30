# Whytify Mobile — Phase 8.1 Ordinary Release Candidate Build & Verification

Date: 2026-12-30
Branch: `r7-release-hardening`
Baseline HEAD: `df52840` (application source `66b4328` — verified docs-only diff)
Output: `dist/private-beta/Phase8.1-RC/Whytify-Mobile-Phase8.1-RC.apk` (gitignored; **not committed**)
Evidence: `target/r7-evidence/phase8-1-ordinary-rc/`

Zero source changes, zero pushes, zero tags, zero publication, zero unauthorized device installation.

## 1. Executive Summary and Six Separate Verdicts

| Gate | Verdict | Rationale |
|---|---|---|
| **Final full-suite host verification** | **PASS** | Single clean `cargo test` run at `df52840` (source `66b4328`): **`560 passed; 0 failed; 7 ignored`** (`5.64 s`, exit `0`). |
| **Ordinary RC offline verification** | **PASS** | Built cleanly without `-LifecycleDiagnostics` (`496.7 s`), `v2`/`v3` signed, Release lint PASS, all 15 diagnostic/test markers **absent** from DEX & `.so`, production recovery & security markers retained, `allowBackup=0x0`, 8 perms, `16 KB` ELF `0x4000` + `zipalign -c -P 16 -v 4` PASS (`OK - compressed`). |
| **Ordinary RC runtime verification** | **`PENDING`** | Not installed automatically per §10 (requires explicit owner authorization for in-place install on `SM-A176B`). |
| **Private tester distribution readiness** | **`GO` (for private evaluation only)** | Private RC package + `SHA256SUMS.txt` + tester docs complete, clearly labeled development-signed / ARM64 / non-public. |
| **Production signing readiness** | **NOT READY (`HOLD`)** | Offline production keystore not generated; `.poc` → `com.suyashyadav21.whytify` cutover not approved. |
| **Public release readiness** | **`HOLD`** | Blocked on ordinary RC runtime verification, isolated `D01`–`D08`/SAF tests, API 26–36 & 16 KB runtime checks, provider compliance decisions, and production cutover. |

## 2. Recorded Physical Acceptance (Prior Phase 8.1 Diagnostic APK)

- Automated results on `SM-A176B` (`RZCYA1KNJTE`, API 37, `39C3E78A...7A4`):
  - **`19` `PASS`**, **`1` partial `PASS`** (`B08` Album), **`0` `FAIL`**, **`18` `PENDING`**, **`1` `SKIP`** (BT disconnected).
  - Cold startup: **`516 ms`**, no autoplay, existing install & permissions preserved, DOM edits **`52/52` acknowledged**, **`SETTINGS_DIFF=NONE`**.
- Additional user-assisted acceptance results supplied since `df52840`: **None** (zero invented results).

## 3. Single Final Full-Suite Test Gate

- Diff check `git diff --stat 66b4328..HEAD`: **9 docs files only** (`341` insertions, `6` deletions — zero app source drift).
- Command: `cargo test` (`target/r7-evidence/phase8-1-ordinary-rc/cargo-test-full.txt`)
- Result: **`test result: ok. 560 passed; 0 failed; 7 ignored; 0 measured; 0 filtered out; finished in 5.64s`** (`FULL_TEST_EXIT=0`).

## 4. Dependency Security Status

- `Cargo.lock`: `zbus 5.19.2`, `zvariant 5.15.2` (all 3 `RUSTSEC-2026-0724`/`0740`/`0741` resolved).
- Remaining caveat: `field-offset 0.3.6` (yanked Linux-only crate via `gtk 0.18.2`; **not** a vulnerability; confirmed **absent** from `cargo tree --target aarch64-linux-android -i field-offset`).
- Note: Full workspace `cargo deny check advisories` exits `1` due solely to yanked `field-offset 0.3.6`; do **not** report the full command as passing.

## 5. Ordinary RC Build & Identity

- Command: `scripts\build-android.ps1 -Release` (Temurin JDK 17, **no** `-LifecycleDiagnostics`)
- Build duration: **`496.7 s`** (`BUILD SUCCESSFUL in 1m 19s` Gradle)
- APK path: `dist/private-beta/Phase8.1-RC/Whytify-Mobile-Phase8.1-RC.apk`
- Size: **`20,656,150` bytes**
- SHA-256: **`26823962D3CB62D4E8FD11FA043695683122909DF12887C09448409630D5D69B`**
- Signing: `Verifies`, `v1=false`, **`v2=true`**, **`v3=true`**, cert SHA-256 **`2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`**
- Release lint: `lintVitalAnalyzeRelease`, `lintVitalReportRelease`, `lintVitalRelease` **PASS** (zero new exclusions)
- Package: `com.suyashyadav21.whytify.poc`, `versionCode=1`, `versionName=0.3.0`, `minSdk=26`, `targetSdk=35`, `arm64-v8a`, label `Whytify`, launcher `dev.dioxus.main.MainActivity`

## 6. Merged Manifest Verification

- `android:allowBackup=0x0` (`false`)
- `android:fullBackupContent=@0x7f130000` (`xml/backup_rules`)
- `android:dataExtractionRules=@0x7f130001` (`xml/data_extraction_rules`)
- `android:networkSecurityConfig=@0x7f130006` (`xml/network_security_config`)
- `android:extractNativeLibs=true` (`0xffffffff`), `android:allowNativeHeapPointerTagging=false` (`0x0`)
- `android:debuggable`: **absent**
- `MainActivity`: `launchMode=0x2` (`singleTask`)
- `SafPickerActivity`: `exported=0x0` (`false`)
- Exact **8 permissions** (zero legacy storage): `INTERNET`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `ACCESS_NETWORK_STATE`, `POST_NOTIFICATIONS`, `FOREGROUND_SERVICE`, `READ_MEDIA_AUDIO`, `WAKE_LOCK`, `DYNAMIC_RECEIVER_NOTEXPORTED_PERMISSION`.

## 7. Diagnostic Exclusion & Production Marker Verification

Scanned **both** `classes.dex` and extracted `lib/arm64-v8a/libmain.so`:

- **Absent (`DEX=False SO=False`):** `R7DIAG_JS`, `R7DIAG_ACK`, `R7DiagHost`, `R7DiagNative`, `R7DiagWeb`, `R7DiagRust`, `dx-ack-watchdog`, `stuck_ack_watchdog`, `poll_obsolete_window`, `nativeDumpHostDiagnostics`, `recordWebDiag`, `dumpDiagnostics`, `R4SafGrantRevocationReceiver`, `TEST_DROP_SESSION`, `TEST_RECREATE`.
- **Retained (production recovery & security):** `dioxus_desktop_set_edits_foreground` (`SO=True`), `sndcdn.com` (`DEX=True SO=True`), `googleusercontent.com` (`DEX=True SO=True`), `image/webp` (`DEX=True SO=True`).

## 8. Native Library & 16 KB Packaging

- Native libraries: **1** (`lib/arm64-v8a/libmain.so`, ARM64)
- Uncompressed: `29,173,736` B · Compressed: `12,567,642` B (`STORED=False`, `extractNativeLibs="true"`)
- ELF `LOAD` alignment (`llvm-readelf.exe -l`): all 4 `LOAD` segments **`0x4000`**
- `zipalign -c -P 16 -v 4`: **`1330684 lib/arm64-v8a/libmain.so (OK - compressed)`**, **`Verification successful` (`EXIT=0`)**
- Physical 16 KB page-size runtime testing remains **`PENDING`**.

## 9. Diagnostic vs Ordinary RC Artifact Comparison

| Metric | Phase 8.1 Diag (`39C3E78A...`) | Phase 8.1 Ordinary RC (`26823962...`) | Delta (RC − Diag) |
|---|---|---|---|
| Total APK size | `20,684,822` B | `20,656,150` B | **`-28,672` B** (`-28.0 KiB`) |
| `libmain.so` (uncomp) | `29,238,736` B | `29,173,736` B | **`-65,000` B** (`-63.5 KiB`) |
| `libmain.so` (comp) | `12,594,991` B | `12,567,642` B | **`-27,349` B** |
| `classes.dex` (uncomp) | `2,707,400` B | `2,704,216` B | **`-3,184` B** |
| `classes.dex` (comp) | `1,329,780` B | `1,328,386` B | **`-1,394` B** |
| Diagnostic/test markers | Present (`12/15`) | **Absent (`0/15`)** | Cleanly compiled out |
| Manifest & cert | Identical | Identical | Feature/security parity |

Size delta is cleanly explained by removing `DiagStore`, `dx-ack-watchdog`, `R7DIAG_*` strings, `Service.dump()` extension, and Kotlin `webDiagRing`.

## 10. Private RC Package Contents (`dist/private-beta/Phase8.1-RC/`, gitignored)

- `Whytify-Mobile-Phase8.1-RC.apk`
- `SHA256SUMS.txt`
- `README-TESTERS.md`
- `KNOWN-ISSUES.md`
- `BUG-REPORT-TEMPLATE.md`

Historical artifacts (`R7.4D` Beta `2CF61EC6...`, `phase8-apk`, `phase8-1-apk`, `r7-5-final-apk`) remain untouched.

## 11. In-Place Upgrade & Runtime Checklist (Owner Authorization Required)

Do **not** install automatically. When authorized on `SM-A176B` (`RZCYA1KNJTE`):

```powershell
adb -s RZCYA1KNJTE install -r dist\private-beta\Phase8.1-RC\Whytify-Mobile-Phase8.1-RC.apk
Start-Sleep -Seconds 3
```

Verify `firstInstallTime` (`2026-12-15 21:15:23`), permissions, SAF grants, playlists/history/queue/settings/downloads preserved; then run the 10-step smoke checklist in `README-TESTERS.md` (no diagnostic telemetry expected in ordinary builds).

## 12. Remaining Release Gates

Isolated backup/restore, interrupted wipe recovery, undo conflict, durable write-failure/retry, SAF revoke/regrant, picker Activity recreation, Bluetooth silence monitoring, intermittent freeze monitoring, API 26–36 runtime coverage, physical 16 KB runtime check, Kotlin artwork DNS-IP pinning residual risk, Linux-only yanked `field-offset 0.3.6`, quantitative perf targets, provider compliance decisions, `.poc` → `com.suyashyadav21.whytify` migration, offline production keystore, and final production APK verification.
