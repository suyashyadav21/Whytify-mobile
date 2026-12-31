# Phase 8.5B — Production signing and migration plan

Date: 2027-01-01 (Asia/Calcutta). **Planning document only — no keystore generated, no APK signed, no package ID modified.**

## 1. Proposed production identity

- **Production `applicationId`:** `com.suyashyadav21.whytify` (display name: `Whytify`).
- **Development `applicationId` (current):** `com.suyashyadav21.whytify.poc` (`Whytify PoC`).
- **Proposed first public release:** `versionName = "1.0.0"`, `versionCode = 1` (subject to owner approval).
- **Artifact:** ARM64 release APK (`arm64-v8a`), `lifecycle-diagnostics` disabled (`0/15` forbidden markers).

## 2. Offline production keystore creation (owner-only)

Perform offline on a trusted computer. **Never commit keystores or passwords to Git, and never paste passwords into chat or CI.**

- **Location:** store outside `C:\Projects\Whytify-mobile` (e.g., an encrypted local directory or password-vault-backed folder).
- **Format & algorithm:** PKCS12 (`.jks` / `.p12`), **RSA 4096-bit** (or EC P-256), validity 25+ years (e.g., 10,000 days).
- **Password handling:** use strong unique store and key passwords entered interactively in the local terminal only; save them in your password manager.
- **Backups:** keep at least **two independent encrypted offline backups** of both the keystore file and its credentials in separate physical locations.
- **Key-loss consequence:** losing the production signing key **permanently prevents in-place updates** to `com.suyashyadav21.whytify` for all existing users. Users would have to uninstall and reinstall (losing local app data unless exported first).
- **Public fingerprint:** record only the public SHA-256 certificate fingerprint in release notes and verify every future release APK with `apksigner verify --print-certs`.

## 3. Release signing procedure (at cutover)

1. Confirm the coordinated package cutover commit (`com.suyashyadav21.whytify.poc` → `com.suyashyadav21.whytify`) across `Dioxus.toml`, Kotlin packages, `src/android.rs` JNI symbols, `android/proguard-rules.pro`, `scripts/build-android.ps1`, and docs.
2. Build cleanly with Temurin JDK 17 (`.\scripts\build-android.ps1 -Release`, no `-LifecycleDiagnostics`).
3. Sign offline via `apksigner sign` (or local Gradle properties outside the repo) using the production keystore.
4. Verify offline:
   - `apksigner verify --print-certs` (v2 + v3 enabled, matches recorded production SHA-256 fingerprint).
   - `aapt dump badging` / `xmltree` (`package=com.suyashyadav21.whytify`, `allowBackup=0x0`, no `debuggable`, 8 permissions, `SafPickerActivity exported=false`).
   - `llvm-readelf.exe -l` (`4/4` `PT_LOAD` segments aligned to `0x4000`) and `zipalign -c -P 16 4`.
   - Zero forbidden diagnostic/test markers.
   - Generate `SHA256SUMS.txt`.

## 4. Non-destructive migration plan (`com.suyashyadav21.whytify.poc` → `com.suyashyadav21.whytify`)

Because the `applicationId` changes, Android treats production `Whytify` as a **separate app** installed alongside `Whytify PoC`. Direct in-place upgrade is **not** possible.

1. **Export backup from `Whytify PoC`:** open `Settings → Storage → Export backup`, save the unencrypted JSON backup to a chosen location, and verify the file is non-empty and readable.
2. **Install production `Whytify` alongside `.poc`:** do **not** uninstall or clear `.poc`.
3. **Import backup into production `Whytify`:** open `Settings → Storage → Restore backup`, confirm the preview, and apply.
4. **What migrates automatically via v2 backup:** playlists, smart playlists, liked songs, listening history, settings/appearance preferences, podcasts, and queue/session state.
5. **What does NOT migrate automatically (requires user action):**
   - **Local audio permissions & SAF folder grants:** re-grant `READ_MEDIA_AUDIO` (Android 13+) and re-select SAF folders inside the production app.
   - **Offline downloaded audio files & artwork cache:** sandboxed inside `.poc` private storage; re-download as needed (personal local audio files on the device are untouched).
   - **Any external integration credentials** (not active on Android scrobbling; desktop-only).
6. **Verify restored data:** check playlists, Liked Songs count, History count, saved queue (no autoplay), local music scan, appearance theme, and playback.
7. **Rollback:** keep `Whytify PoC` installed and untouched until production migration is completely verified. If anything is wrong, continue using `.poc` with zero data loss. Only uninstall `.poc` after explicit owner confirmation.
