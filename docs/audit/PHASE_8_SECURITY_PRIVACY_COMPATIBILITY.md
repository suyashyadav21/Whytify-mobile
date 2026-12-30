# Phase 8 — Security, Privacy, Compatibility & Release Hardening Report

Date: 2026-12-30  
Branch: `r7-release-hardening`  
Baseline HEAD: `bfa3f64` (installed device app source `528ee41`)  
Phase 8 APK source commit: `1cbdcd8`  
Physical device (`SM-A176B`, `RZCYA1KNJTE`): **Disconnected — runtime verification `PENDING`**

## Executive Verdict

- **Source hardening & host verification:** **PASS** (6 confirmed defects fixed in 4 clean local commits).
- **Consolidated diagnostic Release APK:** **BUILT & OFFLINE-VERIFIED** (`target/r7-evidence/phase8-apk/app-release-dev-signed.apk`, `20,631,574` B, SHA-256 `1B94BFBEC5DC8F41199194EEB1CB7D64969D0ECC838A711434951E8CFF28C1FE`, cert `2edeaecb...feb6a`).
- **Physical verification:** **`PENDING`** (phone disconnected; do not report as passed or failed).
- **Public production release verdict:** **`HOLD`** pending (1) Phase 8 physical smoke on `SM-A176B`, (2) ordinary Beta smoke, (3) online `cargo-deny` advisory DB refresh (local DB is dated `2026-12-11`), (4) isolated destructive/SAF/BT checks, (5) API 26–36 compatibility runtime coverage, and (6) owner-approved production cutover (`com.suyashyadav21.whytify`) + offline release keystore.

## 1. Completed Hardening Commits

1. **`b95c9c9` — Disable OS backup and data extraction (`L02` / `P8.5`, P1)**
   - Added [backup_rules.xml](../../android/res/xml/backup_rules.xml) (API 26–30) and [data_extraction_rules.xml](../../android/res/xml/data_extraction_rules.xml) (API 31+) excluding `root`, `file`, `database`, `sharedpref`, and `external`.
   - Patched [build-android.ps1](../../scripts/build-android.ps1) to inject `android:allowBackup="false"`, `android:fullBackupContent="@xml/backup_rules"`, and `android:dataExtractionRules="@xml/data_extraction_rules"` on `<application>` and assert them in the packaged APK `aapt dump xmltree` check.
2. **`77394e7` — Native bridge, MediaSession, SAF & JNI hardening (`L03`, `L04`, `D08`, `P8.2`, `P8.3`, `P8.11`)**
   - [WhytifyAudioBridge.kt](../../android/src/main/kotlin/com/suyashyadav21/whytify/poc/WhytifyAudioBridge.kt): Hardened `prefetchArtwork` with strict HTTPS + port 443/default + no `userInfo` + 7-domain allowlist matching `src/backend/palette_net.rs`, `instanceFollowRedirects = false`, strict MIME set (`jpeg`/`jpg`/`png`/`webp`/`gif`), 12-byte magic-byte verification, 512 KiB cap; restricted `http://` artwork URIs to `127.0.0.1`.
   - [WhytifyMediaService.kt](../../android/src/main/kotlin/com/suyashyadav21/whytify/poc/WhytifyMediaService.kt): Added least-privilege `MediaSession.Callback.onConnect` returning `SessionCommands.EMPTY` while preserving default player/BT/notification commands.
   - [SafPickerActivity.kt](../../android/src/main/kotlin/com/suyashyadav21/whytify/poc/SafPickerActivity.kt): Fixed `onDestroy()` to also handle `permissionPending` so destroying the Activity during a `READ_MEDIA_AUDIO` prompt completes the pending scan request.
   - [src/android.rs](../../src/android.rs): Clamped `media3_seek` to `i64::MAX as u64`; added length caps in `nativeOnBackupResult` (`action <= 64`, `path <= 16384`, `error <= 256`).
3. **`9a5034b` — Android WebView security settings (`P8.4`, P2)**
   - [RustWebView.kt](../../vendor/wry-0.53.5/src/android/kotlin/RustWebView.kt): Explicitly set `allowFileAccess = false`, `allowContentAccess = false`, `setGeolocationEnabled(false)`, `javaScriptCanOpenWindowsAutomatically = false`, and `mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW`.
   - Refreshed `patches/native-host/wry-0.53.5.patch` & `sources.json` via `python scripts/verify-native-host.py --record` (`314/314` verified) and documented in [NATIVE_HOST_PATCHES.md](../NATIVE_HOST_PATCHES.md).
4. **`1cbdcd8` — Third-party license notices (`P8.12`, P2)**
   - Updated [THIRD_PARTY_NOTICES.md](../../THIRD_PARTY_NOTICES.md) via `scripts/gen-notices.mjs --check` to record the license files shipped with vendored `dioxus-core 0.7.10` and `dioxus-desktop 0.7.10`.

## 2. Host Verification Summary

| Check | Result |
|---|---|
| `git diff --check` | **PASS** (exit 0) |
| `cargo fmt --check` | **PASS** (exit 0) |
| `node --test scripts/test-dom.cjs` | **PASS** (`14/14`) |
| `python scripts/verify-native-host.py` | **PASS** (`314/314` files) |
| `cargo clippy -p whytify --all-targets -- -D warnings` | **PASS** (0 warnings in `whytify`; 1 pre-existing in `wry`, 3 in `dioxus-desktop`) |
| `cargo test` | **PASS** (`558 passed; 0 failed; 7 ignored` in 20.04s) |
| `cargo check --target aarch64-linux-android` | **PASS** (exit 0) |
| `cargo check --target aarch64-linux-android --features lifecycle-diagnostics` | **PASS** (exit 0) |
| `cargo deny --offline check bans licenses sources` | **PASS** (exit 0) |
| `cargo deny --offline check advisories` | **PASS against stale offline DB** (`9af89d8dc6de`, **`2026-12-11`**, 19 days old — online refresh required before public release) |

## 3. Consolidated Diagnostic APK Offline Verification

- Path: `target/r7-evidence/phase8-apk/app-release-dev-signed.apk`
- Size: `20,631,574` bytes
- SHA-256: `1B94BFBEC5DC8F41199194EEB1CB7D64969D0ECC838A711434951E8CFF28C1FE`
- Signing: `zipalign -c 4` PASS; `apksigner` `Verifies` (`v2=true`, `v3=true`, cert `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`)
- Package: `com.suyashyadav21.whytify.poc` (`versionCode=1`, `versionName=0.3.0`, `minSdk=26`, `targetSdk=35`, `arm64-v8a`)
- Permissions (8 exact, zero legacy storage): `INTERNET`, `FOREGROUND_SERVICE`, `WAKE_LOCK`, `POST_NOTIFICATIONS`, `ACCESS_NETWORK_STATE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `READ_MEDIA_AUDIO`, `DYNAMIC_RECEIVER_NOTEXPORTED_PERMISSION`
- Manifest hardening: `allowBackup=0x0` (`false`), `fullBackupContent=@0x7f130000`, `dataExtractionRules=@0x7f130001`, `networkSecurityConfig=@0x7f130006`, `MainActivity` `launchMode=0x2` (`singleTask`), `SafPickerActivity` `exported=0x0`, `debuggable` absent
- 16 KB ELF alignment (`llvm-readelf.exe -l`): all 4 `LOAD` segments of `lib/arm64-v8a/libmain.so` (`29,104,496` B) aligned to **`0x4000`**
- DEX markers: `nativeDumpHostDiagnostics`, `recordWebDiag`, `dumpDiagnostics`, `R7DIAG_ACK`, `sndcdn.com`, `googleusercontent.com`, `image/webp` **True**; `R4SafGrantRevocationReceiver`, `TEST_DROP_SESSION`, `TEST_RECREATE` **False**

## 4. Preserved Historical APKs (Byte-for-Byte Verified)

- `target/r7-evidence/r7-5-final-apk/app-release-dev-signed.apk`: `20,631,462` B, `89732755A7003590E4AFFF03D4AE34FB0BA5E2E020E93590AD87798855DA1BB3`
- `dist/private-beta/R7.4D/Whytify-Mobile-R7.4D-Beta.apk`: `20,291,494` B, `2CF61EC6A71EE6A0E6555CDD5FB75738C0970DBEFDFD83D063F626F2FD78D1A7` (+ 4 companion files intact)
- `target/r7-evidence/r7-4d-consolidated-apk/app-release-dev-signed.apk`: `20,324,262` B, `34910050C8091E14CEE8B8491516A950AF7B66CA5CB8EAACBF2D84286CD8AF30`
- `target/r7-evidence/r7-5-batch1-apk/app-release-dev-signed.apk`: `20,615,078` B, `CF9FD545B4413EB035643F7563A8531E37E030BEAD40F58B97F6BC7E01835AEA`
- `target/r7-evidence/r7-5-batch2-apk/app-release-dev-signed.apk`: `20,619,174` B, `60E19510C62F5039793DB4E8D1ED721670FF2DC047E45C52A1D3546272B27D70`

## 5. Companion Deliverables

- [PHASE_8_FINDINGS_MATRIX.md](PHASE_8_FINDINGS_MATRIX.md)
- [PHASE_8_ANDROID_COMPATIBILITY_MATRIX.md](PHASE_8_ANDROID_COMPATIBILITY_MATRIX.md)
- [PHASE_8_ISOLATED_VERIFICATION_PLAN.md](PHASE_8_ISOLATED_VERIFICATION_PLAN.md)
- [PRIVACY_NOTICE_DRAFT.md](../PRIVACY_NOTICE_DRAFT.md)
- [RELEASING.md](../RELEASING.md) §5 (Android Production Cutover & Offline Signing Plan)
