# Phase 8.5E — RC8 build verification

Date: 2027-01-01 (Asia/Calcutta). Build baseline: `16847d7` + `ANDROID-INSETS-01` remediation (`MainActivity.kt`, `WhytifyAudioBridge.kt`) on `r7-release-hardening`.

## 1. Exact artifact

- **Path:** `dist/private-beta/Phase8.5E-RC8/Whytify-Mobile-Phase8.5E-RC8.apk`
- **Size:** **`20,614,991` bytes**
- **SHA-256:** **`825A54554910A9362F174D67FBB2171A1E2527EED160B8F00A4BFF508EE6D257`** (`SHA256SUMS.txt` saved alongside APK)
- **RC7 preserved untouched:** `dist/private-beta/Phase8.4B-RC7/Whytify-Mobile-Phase8.4B-RC7.apk` (`BC7B5B203AC82EBBD939FEBDC040429C0B1E2BF4FDBE8D80FF6B61A7B084666BC`)
- **Signing:** development certificate `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a` (`CN=Android Debug`), `v1=false`, **`v2=true`**, **`v3=true`**.

## 2. Build & offline verification

- **Command:** `scripts\build-android.ps1 -Release` (Temurin JDK 17, **no `-LifecycleDiagnostics`**).
- **Result:** **`BUILD_EXIT=0`**, `BUILD SUCCESSFUL` (Gradle `7m 13s`, total `2207.5s` including cold LTO link).
- **Release lint:** `:app:lintVitalAnalyzeRelease` and `:app:lintVitalRelease` **PASS**.
- **Manifest check:** `allowBackup=false`, `backup_rules.xml`, `data_extraction_rules.xml`, `MainActivity launchMode=singleTask`, `SafPickerActivity exported=false`, `minSdk=26`, `targetSdk=35`, `arm64-v8a`.
- **16 KiB ELF `PT_LOAD` alignment:** **`['0x4000', '0x4000', '0x4000', '0x4000']`** (`4/4`).
- **16 KiB ZIP alignment:** `zipalign -c -P 16 4` **PASS**.
- **Forbidden diagnostic / test markers:** **`0/15`**.
- **Retained production markers:** **`11/11`**.
- **Evidence folder:** `target/r7-evidence/phase8-5e/` (`rc8-apksigner.txt`, `rc8-zipalign.txt`, `rc8-manifest.txt`, `rc8-badging.txt`, `rc8-elf-and-markers.txt`, `rc8-build-timing.txt`).

## 3. Pre-build checks

- `cargo fmt --check`: PASS
- `git diff --check`: PASS
- `verify-native-host.py`: `314/314` PASS
- `scripts/test-dom.cjs`: `20/20` PASS
- Synthetic inset-math checks: `8/8` PASS (non-device)
- Static Kotlin API-26 safety checks: `7/7` PASS (non-device)

**Physical runtime verification of RC8 is PENDING owner approval.** See [PHASE_8_5E_RC8_DEVICE_ACCEPTANCE_PLAN.md](PHASE_8_5E_RC8_DEVICE_ACCEPTANCE_PLAN.md).
