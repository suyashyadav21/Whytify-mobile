# Phase 8.5G — `ANDROID-INSETS-02` Remediation & RC9 Build Verification

Date: 2027-01-01 (Asia/Calcutta). Branch: `r7-release-hardening`.  
Baseline: `8bbaf9f` (Phase 8.5F-D).

## 1. Phase 8.5F-E administrative closure

- **Reason for deferral:** Firebase Android Device Streaming (`whytify-testing`) has exhausted all available Spark free minutes. No billing enabled, no new cloud accounts, no paid providers pursued.
- **Fujitsu `F-01L` (API 27) status:** Existing RC7 partial acceptance evidence preserved (install, `libmain.so`, cold launch `1,180 ms`, HOT `113 ms`, SAF fd opened, `0` errors). Active/background playback and remaining RC8/RC9 checks are marked **`DEFERRED / NOT VERIFIED`** (not `PASS`).
- **`minSdk`:** Retained at **`26`**.
- **Runtime coverage disclaimer:** **API 26** and **API 28–34** lack direct runtime coverage. **In-process Activity recreation** was not independently verified in Phase 8.5F-D and remains **`PENDING`** for RC9 on `SM-A176B`.

## 2. `ANDROID-INSETS-02` minimal fix

Root cause: On API 29+, `window.isNavigationBarContrastEnforced` defaults to `true`, causing the OS to draw a translucent scrim over Whytify's opaque theme-matched `decorView` background on 3-button navigation (visible as a dark scrim behind dark icons in Kağıt on `SM-A176B`, and a light-gray scrim on `SM-A566B`).

Changed files (**3 files total; zero Rust, CSS, dependency, or `MainActivity.kt` changes**):
1. `android/src/main/kotlin/com/suyashyadav21/whytify/poc/WhytifyAudioBridge.kt` — inside `applySystemBars()` (runs in `onCreate` before `super.onCreate(state)` and on every live theme switch):
   ```kotlin
   // ANDROID-INSETS-02: Avoid OS-enforced translucent scrim over opaque theme-matched bar backgrounds.
   if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
       window.isNavigationBarContrastEnforced = false
   }
   ```
2. `android/res/values-v31/styles.xml` — added `<item name="android:enforceNavigationBarContrast">false</item>` to prevent a first-frame scrim flash on the API 31+ system starting window (Kağıt).
3. `android/res/values-night-v31/styles.xml` — added `<item name="android:enforceNavigationBarContrast">false</item>` (Gece).

RC8's native inset handling (`MainActivity.kt::attachWindowInsetsPadding()` and `computeInsetsPadding()`) is preserved unchanged.

## 3. RC9 artifact & offline verification

- **Artifact:** `dist/private-beta/Phase8.5G-RC9/Whytify-Mobile-Phase8.5G-RC9.apk`
- **Size:** `20,697,110` bytes
- **SHA-256:** **`1FB489470F937B6D4E0FF03A6044320D47E5A684E10A00C4DE5FC20A669ADD52`**
- **Preserved artifacts:**
  - RC7 (`BC7B5B203AC82EBBD939FEBDC040429C0B1E2BF4FDBE8D80FF6B61A7B084666BC`) — **MATCH**
  - RC8 (`825A54554910A9362F174D67FBB2171A1E2527EED160B8F00A4BFF508EE6D257`) — **MATCH**
- **Build & lint:** `scripts\build-android.ps1 -Release` (`BUILD SUCCESSFUL in 1m 29s`), `lintVitalRelease` **PASS**, `git diff --check` **PASS**.
- **Signing:** `apksigner verify` — `v1=false`, **`v2=true`**, **`v3=true`**, dev cert **`2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`** (unchanged).
- **Manifest security:** `com.suyashyadav21.whytify.poc`, `minSdkVersion=26`, `targetSdkVersion=35`, `native-code='arm64-v8a'`, `allowBackup=false` + backup/dataExtraction rules, `MainActivity launchMode=singleTask`, `SafPickerActivity exported=false`, `InitializationProvider exported=false`, no debug SAF receiver.
- **16 KiB alignment:**
  - `zipalign -c -P 16 4`: **`0` (PASS)**
  - `lib/arm64-v8a/libmain.so`: **`4/4` `PT_LOAD` segments aligned to `0x4000`**
- **Compiled fix confirmed:**
  - DEX contains `setNavigationBarContrastEnforced` (`True` in RC9 vs `False` in RC8).
  - `resources.arsc` `style/AppTheme (v31)` contains `size=9` (includes `enforceNavigationBarContrast`).
- **Diagnostic markers:** `R7DiagWeb`, `R7DiagNative`, `R7DIAG_`, `nativeDumpHostDiagnostics`, `TEST_RECREATE`, `TEST_HOST_STATS`, `R4SafGrantRevocationReceiver`, `diagnosticWeb`, `recordWebDiag`, `dumpDiagnostics`, `diagnosticExecutor`, `webDiagRing`, `created generation=` → **`0` hits**. (Only the same 2 dead-code `BuildConfig.DEBUG` strings `WhytifyHost` / `retained activities` present in RC8 remain.)

## 4. Remaining risks & next gate

- **Next gate:** Owner-approved bounded physical acceptance of RC9 on `SM-A176B` (`docs/audit/PHASE_8_5G_RC9_ACCEPTANCE_PLAN.md`), including **in-process Activity recreation** with concrete same-PID lifecycle evidence.
- **Public release (`v1.0.0`) blockers remaining:**
  1. Physical acceptance of RC9 on `SM-A176B` (`ANDROID-INSETS-02` + in-process Activity recreation).
  2. Final owner approval of `docs/PRIVACY_NOTICE_DRAFT.md` (effective date + contact method).
  3. Offline production keystore creation (RSA 4096 PKCS12, outside repo) & package ID cutover (`com.suyashyadav21.whytify`, `v1.0.0` / `versionCode = 1`).
- **Known deferred / untested coverage:** API 27 (`F-01L`) active/BG playback (`DEFERRED / NOT VERIFIED` — Spark quota exhausted), API 26, and API 28–34.
- **Additional 16 KiB cloud run needed?** **No** — Kotlin/XML-only change; RC8 genuine ARM64 16 KiB runtime acceptance (`SM-A566B`, Phase 8.5F-D) remains valid for the unchanged native binary.
