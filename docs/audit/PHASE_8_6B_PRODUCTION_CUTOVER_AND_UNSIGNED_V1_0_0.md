# Phase 8.6B — Production Identity Cutover & Unsigned `v1.0.0` Build

Date: 2027-01-01 (Asia/Calcutta). Branch: `r7-release-hardening`.  
Baseline: `860cc2a` (Phase 8.6A). Frozen dev RC: **RC9** (`1FB489470F937B6D4E0FF03A6044320D47E5A684E10A00C4DE5FC20A669ADD52`).  
**Unsigned build complete — STOPPED at the owner-operated signing gate.**

## 1. Recorded permanent production signing identity

*(Keystore was never accessed, read, copied, or modified by the agent.)*

- **Keystore:** `C:\Users\HP\Whytify-Release-Keys\whytify-release.p12` (PKCS12, outside repo)
- **Alias:** `whytify-release` (`PrivateKeyEntry`)
- **Algorithm:** RSA 4096-bit (`SHA384withRSA`)
- **Subject:** `CN=Whytify, O=Independent Open-Source Project`
- **Validity:** January 1, 2027 → May 19, 2054
- **Expected public certificate SHA-256:**
  `8E:DE:08:A7:D5:C2:24:79:E2:9E:EC:25:C2:76:D3:FA:D5:C5:EA:C3:66:07:B9:7E:84:89:1C:EF:2D:38:E3:40`

## 2. Production identity cutover summary

Migrated `com.suyashyadav21.whytify.poc` → **`com.suyashyadav21.whytify`**, app name **`Whytify`**, **`versionName = 1.0.0`**, **`versionCode = 1`** (verified `git tag -l` is empty — zero prior production releases):

- `Cargo.toml` (`version = "1.0.0"`)
- `Dioxus.toml` (`name`, `identifier`, `short_description`, `WhytifyMediaService`, `SafPickerActivity`)
- `android/proguard-rules.pro` (`-keep class com.suyashyadav21.whytify.**`)
- Moved Kotlin packages (`git mv`) from `.../whytify/poc/` → `.../whytify/`: `LocalLibraryScanner.kt`, `SafPickerActivity.kt`, `WhytifyAudioBridge.kt` (+ `ACTION_OPEN_NOW_PLAYING`), `WhytifyMediaService.kt`, and debug-only `R4SafGrantRevocationReceiver.kt` (+ `android/src/debug/AndroidManifest.xml`).
- `android/src/main/kotlin/dev/dioxus/main/MainActivity.kt` (`import` + `typealias BuildConfig`).
- `src/android.rs` (class lookup string + all 8 JNI symbols, 7 ordinary + 1 feature-gated `lifecycle-diagnostics`).
- `src/features/settings/backup.rs` (exported backup metadata app ID string).
- `src/player/loader.rs` (`android.resource://com.suyashyadav21.whytify/raw/{raw}`).
- `src/player/engine.rs` & `src/player/runtime.rs` (`"Whytify"` fallback display name).
- `scripts/build-android.ps1` (diagnostic hook class name + service/activity manifest injection).
- `scripts/test-dom.cjs` (`WhytifyAudioBridge.kt` path).
- `docs/PRIVACY_NOTICE_DRAFT.md` (finalized Android-specific notice; effective date kept pending actual publication; inherited desktop `docs/PRIVACY.md` preserved untouched).
- Historical dev-ID scripts (`scripts/r4-device-acceptance.ps1`, `scripts/test-android-lifecycle.cjs`, `scripts/test-android-queue.cjs`) and `src/features/android_poc.rs` left untouched as historical PoC artifacts.

## 3. Verification results

- **Host checks:**
  - `cargo fmt --check`: **PASS**
  - `node scripts/test-dom.cjs`: **`20/20` PASS**
  - `cargo test --bin whytify store::backup::`: **`6/6` PASS**
  - `cargo test --bin whytify player::loader::`: **`6/6` PASS**
  - `cargo clippy --bin whytify -- -D warnings`: **`0` warnings**
- **Unsigned APK build:** `scripts\build-android.ps1 -Release` (`BUILD SUCCESSFUL in 1m 34s`, `47 actionable tasks: 47 executed`, `lintVitalRelease` **PASS**).
- **Artifact:** `dist/release/v1.0.0/Whytify-v1.0.0-arm64-unsigned.apk`
  - **Size:** **`20,608,783` bytes**
  - **SHA-256:** **`C9CA3494C7DE66581C62154DC47BC20D20A88EFC11DBA1A0886A278D5B1EBB79`**
  - **Confirmed unsigned:** `apksigner verify` exited `1` (`DOES NOT VERIFY / Missing META-INF/MANIFEST.MF`).
- **Manifest & authorities:** `package='com.suyashyadav21.whytify'`, `versionCode='1'`, `versionName='1.0.0'`, `application-label:'Whytify'`, `sdkVersion:'26'`, `targetSdkVersion:'35'`, `native-code:'arm64-v8a'`, `allowBackup=false`, `WhytifyMediaService`, `SafPickerActivity` (`exported=false`), `androidx-startup` authority **`com.suyashyadav21.whytify.androidx-startup`**, **`MANIFEST_POC_HITS=0`**.
- **ELF 16 KiB alignment:** **`4/4` `PT_LOAD` segments aligned to `0x4000`**.
- **JNI exports (`llvm-nm -D`):** **`7/7` production exports** (`nativeOnBackupResult`, `nativeOnError`, `nativeOnLocalLibraryResult`, `nativeOnPosition`, `nativeOnSafPicked`, `nativeOnState`, `nativeOnTransport`), **`POC_JNI_EXPORTS=0`**.
- **DEX markers:** **`FORBIDDEN_HITS=0/13`**, `DEX_HAS_PROD_BRIDGE=True`, `DEX_HAS_POC_REF=False`, `DEX_HAS_CONTRAST_FIX=True`.
- **Preserved prior APKs (matched `SHA256SUMS.txt`):** RC7 (`BC7B5B20...66BC`), RC8 (`825A5455...257`), RC9 (`1FB48947...DD52`).

## 4. Exact owner-operated signing & post-signing verification commands

Run in Windows PowerShell 5.1 (passwords prompted interactively — never on the command line):

```powershell
$bt = "$env:LOCALAPPDATA\Android\Sdk\build-tools\36.0.0"
$ks = "C:\Users\HP\Whytify-Release-Keys\whytify-release.p12"
$unsigned = "C:\Projects\Whytify-mobile\dist\release\v1.0.0\Whytify-v1.0.0-arm64-unsigned.apk"
$aligned = "C:\Projects\Whytify-mobile\dist\release\v1.0.0\Whytify-v1.0.0-arm64-aligned.apk"
$signed = "C:\Projects\Whytify-mobile\dist\release\v1.0.0\Whytify-v1.0.0-arm64.apk"

# 1. Align for 16 KiB native library loading
& "$bt\zipalign.exe" -f -P 16 4 $unsigned $aligned

# 2. Sign interactively with the permanent production key
& "$bt\apksigner.bat" sign --ks $ks --ks-key-alias whytify-release --out $signed $aligned

# 3. Verify signature, v2/v3 schemes, and public SHA-256 fingerprint
#    Expected: 8ede08a7d5c22479e29eec25c276d3fad5c5eac36607b97e84891cef2d38e340
& "$bt\apksigner.bat" verify --verbose --print-certs $signed

# 4. Verify 16 KiB ZIP alignment
& "$bt\zipalign.exe" -c -P 16 4 $signed

# 5. Generate release SHA-256
$hash = (Get-FileHash -Algorithm SHA256 -Path $signed).Hash
"$hash  Whytify-v1.0.0-arm64.apk" | Set-Content "C:\Projects\Whytify-mobile\dist\release\v1.0.0\SHA256SUMS.txt" -Encoding ASCII
Write-Host "SIGNED_SHA256=$hash"

# 6. Clean up temporary aligned APK
Remove-Item -Force $aligned
```

## 5. Bounded production physical acceptance & side-by-side migration plan

*(Do NOT claim production runtime acceptance solely from RC8/RC9 `.poc` evidence.)*

1. **Export backup from `Whytify PoC`** (**Settings → Storage → Export backup**) and verify JSON file is readable.
2. **Install signed `Whytify-v1.0.0-arm64.apk` alongside `.poc`** (never uninstall or clear `.poc`).
3. **Cold launch & smoke:** verify app name `Whytify`, package `com.suyashyadav21.whytify`, no autoplay, zero crashes/JNI errors (confirms all 7 renamed `Java_com_suyashyadav21_whytify_*` JNI bindings live!).
4. **Restore backup** (**Settings → Storage → Restore backup**) → verify playlists, Liked Songs, history, settings/theme, podcasts, and saved queue (no autoplay).
5. **Re-grant local audio access** (`READ_MEDIA_AUDIO` / SAF folders) and confirm local playback + online FG/BG playback + notification tap → Now Playing.
6. **Verify `ANDROID-INSETS-01`/`02`:** gesture + 3-button nav in Gece & Kağıt (exact `#0f0f0e` / `#e9e6df`, zero scrim).
7. **Rollback rule:** keep `.poc` intact until production migration is independently verified. Uninstall `.poc` only after explicit owner confirmation.

## 6. Remaining release gates

1. Owner signs `Whytify-v1.0.0-arm64-unsigned.apk` and verifies the certificate fingerprint.
2. Production side-by-side runtime acceptance on `SM-A176B` (verifies renamed JNI symbols & backup migration live).
3. Finalize privacy notice effective date on actual publication day, tag `v1.0.0`, and publish GitHub Release (only when owner explicitly instructs).
4. **Deferred / unverified coverage retained:** API 27 (`F-01L`) active/BG playback (`DEFERRED / NOT VERIFIED`), API 26, and API 28–34.
