# Phase 8.6A — Final Privacy Review & Production Release Preparation

Date: 2027-01-01 (Asia/Calcutta). Branch: `r7-release-hardening`.  
Baseline: `6bc71b2` (Phase 8.5G-A). Frozen dev RC: **RC9** (`1FB489470F937B6D4E0FF03A6044320D47E5A684E10A00C4DE5FC20A669ADD52`).  
**Preparation only — no signing key generated, no package ID changed, no APK built, no personal data exported.**

## 1. Final device cleanup & artifact verification

- **`SM-A176B` (`RZCYA1KNJTE`):**
  - `navigation_mode` = **`2`** (gesture navigation restored).
  - `always_finish_activities` = **`null`** (unset).
  - `ui_night_mode` = **`2`** (Gece / dark).
  - Media playback = **`NONE(0)` / speed `0.0`** (not playing).
  - Display = **`Dozing`** (off, `KEYCODE_SLEEP` sent).
  - App not reinstalled or modified; personal data preserved.
- **Preserved artifacts (SHA-256 verified):**
  - RC7: `BC7B5B203AC82EBBD939FEBDC040429C0B1E2BF4FDBE8D80FF6B61A7B084666BC`
  - RC8: `825A54554910A9362F174D67FBB2171A1E2527EED160B8F00A4BFF508EE6D257`
  - RC9: `1FB489470F937B6D4E0FF03A6044320D47E5A684E10A00C4DE5FC20A669ADD52`
- **Features & dependencies frozen.**
- **Explicit deferred / untested runtime coverage:**
  - **API 27 (`F-01L`) active/background playback:** **`DEFERRED / NOT VERIFIED`** (Firebase Spark quota exhausted; partial evidence preserved; `minSdk 26` retained).
  - **API 26** and **API 28–34:** lack direct runtime coverage.

## 2. Privacy notice audit (`docs/PRIVACY_NOTICE_DRAFT.md` vs code)

- **Zero developer analytics, advertising, telemetry, or crash-reporting SDKs** confirmed via `git grep` across `Cargo.toml`, `Cargo.lock`, `android/`, and `src/` (matches only `unicode-segmentation` and URL `path_segments`).
- **Accurate disclosures confirmed:** local app-private storage (`Context.getFilesDir()/whytify`), `allowBackup="false"` + `backup_rules.xml` + `data_extraction_rules.xml`, unencrypted manual backup JSON export, Android 13+ `READ_MEDIA_AUDIO` / Android 8–12 SAF-only, direct third-party requests (YouTube/YTM, cover art allowlist, optional lyrics/translate, imports, Nostr relays, Audius, Jamendo, Internet Archive, Radio Browser, Podcasts), desktop-only exclusions (`yt-dlp`, Discord RPC, OS Keyring scrobbling), and user-controlled data deletion.
- **Pre-publication edits needed in owner review:**
  1. Set **Effective date** to the actual public release date (e.g., `2027-01-XX`).
  2. Confirm **contact / security reporting channel**: recommend GitHub Private Vulnerability Reporting (Security Advisories) on `https://github.com/suyashyadav21/Whytify-mobile/security/advisories/new` (plus GitHub Issues for non-sensitive privacy questions) — no invented email address.
  3. Explicitly note that **exported backup files also contain your saved queue and podcast subscriptions** (confirmed in `src/features/settings/backup.rs:149-157`).

## 3. Production identity preflight (NOT applied yet)

Proposed identity:
- **App name:** `Whytify`
- **Application ID:** `com.suyashyadav21.whytify`
- **Version name / code:** `1.0.0` / `1` *(verify zero prior production releases exist)*
- **SDKs & ABI:** `minSdk = 26`, `targetSdk = 35`, `arm64-v8a`
- **Distribution:** GitHub Releases
- **License:** MIT (preserving `LICENSE`, `NOTICE.md`, `THIRD_PARTY_NOTICES.md`)

Complete cutover checklist of package-dependent references found by `git grep`:
- **Config & build:**
  - `Dioxus.toml:2,6,12,36,44` (`name`, `identifier`, `WhytifyMediaService`, `SafPickerActivity`)
  - `scripts/build-android.ps1:181,284,292` (diagnostic hook class name, service & activity manifest injection)
  - `android/proguard-rules.pro:4` (`-keep class com.suyashyadav21.whytify.poc.**`)
- **Kotlin packages & directory move (`android/src/main/kotlin/com/suyashyadav21/whytify/{poc → .}`):**
  - `LocalLibraryScanner.kt:1`
  - `SafPickerActivity.kt:1`
  - `WhytifyAudioBridge.kt:1,47` (`package` + `ACTION_OPEN_NOW_PLAYING`)
  - `WhytifyMediaService.kt:1`
  - `dev/dioxus/main/MainActivity.kt:15,17` (`import` + `typealias BuildConfig`)
  - Debug-only (`android/src/debug/`): `AndroidManifest.xml:5,10` and `R4SafGrantRevocationReceiver.kt:1,108`
- **Rust / JNI bindings:**
  - `src/android.rs:98` (class lookup string)
  - `src/android.rs:511,534,552,577,601,690,723,757` (all 8 `Java_com_suyashyadav21_whytify_poc_WhytifyAudioBridge_*` extern symbols)
  - `src/features/settings/backup.rs:158` (exported backup metadata app ID string)
  - `src/player/loader.rs:174` (`android.resource://com.suyashyadav21.whytify.poc/raw/{raw}`)
  - `src/features/android_poc.rs:70,215`, `src/player/engine.rs:258`, `src/player/runtime.rs:2244` (`"Whytify PoC"` display labels)
- **Test & verification scripts:**
  - `scripts/test-dom.cjs:123,283,289` (file path to `WhytifyAudioBridge.kt`)
  - `scripts/r4-device-acceptance.ps1:16`, `scripts/test-android-lifecycle.cjs:4,45,55,75,105`, `scripts/test-android-queue.cjs:5,112`
- **Docs:** `AGENTS.md:12`, `README.md:8`, `docs/PRIVACY_NOTICE_DRAFT.md`, `docs/RELEASING.md`.

## 4. Production signing procedure (owner-operated, offline)

**No silent debug-key fallback:** `scripts/build-android.ps1 -Release` outputs an **unsigned** APK (`app-release-unsigned.apk`). Signing is a separate, explicit `apksigner sign` command — if the production keystore path is missing or invalid, signing fails closed.

1. **Create RSA 4096 PKCS12 keystore outside the repository** (interactive password prompts — never pass passwords on the CLI or paste into chat):
   ```powershell
   $ksDir = "$env:USERPROFILE\Whytify-Release-Keys"
   New-Item -ItemType Directory -Force -Path $ksDir | Out-Null
   keytool -genkeypair `
     -keystore "$ksDir\whytify-release.p12" `
     -storetype PKCS12 `
     -alias whytify-release `
     -keyalg RSA `
     -keysize 4096 `
     -validity 10000 `
     -dname "CN=Whytify, O=Independent Open-Source Project"
   ```
   *(Enter strong, unique passwords privately when prompted. Store them in your password manager.)*
2. **Back up immediately:** create **two independent encrypted offline backups** of `whytify-release.p12` and its password in separate physical locations. Losing this key permanently prevents in-place updates for all installed users.
3. **Record public certificate SHA-256 fingerprint only:**
   ```powershell
   keytool -list -v -keystore "$ksDir\whytify-release.p12" -alias whytify-release
   ```
   Save only the public `SHA256:` fingerprint for release notes and future APK verification.
4. **Align & sign the production APK (at Phase 8.6B):**
   ```powershell
   $bt = "$env:LOCALAPPDATA\Android\Sdk\build-tools\36.0.0"
   & "$bt\zipalign.exe" -f -P 16 4 <unsigned.apk> <aligned.apk>
   & "$bt\apksigner.bat" sign `
     --ks "$env:USERPROFILE\Whytify-Release-Keys\whytify-release.p12" `
     --ks-key-alias whytify-release `
     --out Whytify-v1.0.0-arm64.apk `
     <aligned.apk>
   & "$bt\apksigner.bat" verify --verbose --print-certs Whytify-v1.0.0-arm64.apk
   ```
   *(With no `--ks-pass`/`--key-pass` flags, `apksigner` prompts interactively and keeps credentials out of history, logs, and environment dumps.)*

## 5. Non-destructive `.poc` → production migration checklist

Because `com.suyashyadav21.whytify` is a different package ID, Android installs it **side-by-side** alongside `com.suyashyadav21.whytify.poc`.

1. In `Whytify PoC`: **Settings → Storage → Export backup** → save unencrypted JSON file and verify it is non-empty and readable.
2. Install production `Whytify v1.0.0` alongside `Whytify PoC`. **Do not uninstall or clear `.poc`.**
3. In production `Whytify`: **Settings → Storage → Restore backup** → review preview → apply.
4. **Migrates via v2 backup:** playlists, smart playlists, Liked Songs, listening history, settings/appearance preferences, podcast subscriptions, and saved queue.
5. **Requires manual action (excluded from v2 backup):**
   - Re-grant `READ_MEDIA_AUDIO` (Android 13+) and re-select SAF local audio folders.
   - Re-download offline cached audio (sandboxed inside `.poc`; original local audio files are untouched).
   - Reauthorize any optional external integrations (scrobbling keyring is desktop-only).
6. **Verify** restored counts, queue (no autoplay), local scan, theme, and playback.
7. **Rollback / cleanup:** keep `.poc` intact until production migration is independently verified. Remove `.poc` only after explicit owner confirmation.

## 6. Remaining risks & owner decisions required before Phase 8.6B

- **Risks:** API 27 playback `DEFERRED / NOT VERIFIED`; API 26 & 28–34 untested runtime; unencrypted exported backup JSON (disclosed); third-party provider ToS/rate limits outside app control; key loss breaks future updates.
- **Decisions required from owner before Phase 8.6B:**
  1. Approve the **final privacy notice** text, **effective date**, and **contact channel** (GitHub Private Vulnerability Reporting + Issues recommended).
  2. Confirm **`com.suyashyadav21.whytify`**, **`Whytify`**, **`1.0.0`**, **`versionCode = 1`**, and **no prior production release exists**.
  3. Confirm readiness to **generate the offline production keystore** (owner-operated, outside repo, 2 encrypted backups) and **cut the Phase 8.6B production build**.
