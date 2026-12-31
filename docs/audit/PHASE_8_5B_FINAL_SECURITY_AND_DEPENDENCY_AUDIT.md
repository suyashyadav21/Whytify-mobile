# Phase 8.5B — Final security and dependency audit

Date: 2027-01-01 (Asia/Calcutta). Baseline: `df34063` on `r7-release-hardening`.  
Tooling: `cargo-deny 0.22.3` (read-only; `Cargo.lock` untouched). Raw outputs under `target/r7-evidence/phase8-5b/`.

## 1. Rust dependency advisories

### Online check across `deny.toml` targets (`x86_64-pc-windows-msvc`, `x86_64-unknown-linux-gnu`, `aarch64-apple-darwin`)

- Command: `cargo deny check` (exit `1`)
- Verdict: **`advisories FAILED, bans ok, licenses ok, sources ok`**
- **Vulnerabilities (CVEs):** **0** (all three previously reported Linux-only `zbus`/`zvariant` advisories `RUSTSEC-2026-0724`, `0740`, `0741` remain resolved from Phase 8.1).
- **Yanked crate (1, Linux-only):** `field-offset 0.3.6` via `gtk 0.18.2` (`libappindicator` → `tray-icon` → `dioxus-desktop`). Previously documented in Phase 8.1; **absent on Android ARM64**.
- **Ignored unmaintained advisories:** `RUSTSEC-2024-0436` (`paste`), `RUSTSEC-2024-0370` (`proc-macro-error`, Linux), `RUSTSEC-2026-0370..0372` (`zvariant`/`zbus_names`/`zvariant_derive`, Linux), `RUSTSEC-2026-0543` (`chrono` via `ytmapi-rs`) — informational only, no known vulnerabilities.
- **Release impact:** **Non-blocking for Android ARM64.** Update `field-offset` only during a dedicated dependency maintenance cycle (not before RC7 cutover).

### Android ARM64 check (`--target aarch64-linux-android`)

- Command: `cargo deny --offline --target aarch64-linux-android check advisories bans licenses sources`
- Verdict: **`advisories ok, bans ok, licenses ok, sources ok`**
- Zero vulnerabilities, zero yanked crates, zero license violations, zero unknown sources.

## 2. Licenses, notices, and vendored dependencies

- Permissive licenses only (`deny.toml` allows MIT/MIT-0/Apache-2.0/BSD/ISC/Zlib/Unicode/MPL-2.0/CC0/BSL-1.0/0BSD/Unlicense; zero GPL/AGPL/LGPL).
- `LICENSE`, `NOTICE.md`, and `THIRD_PARTY_NOTICES.md` preserved.
- Vendored native-host crates (`vendor/`): verified unchanged against `patches/native-host/sources.json` (`314/314` in Phase 8.4B).

## 3. Release manifest & APK security (RC7, verified without rebuild)

Verified from `target/r7-evidence/phase8-4b/rc7-manifest.txt` and `rc7-elf-and-markers.txt`:

- **Package:** `com.suyashyadav21.whytify.poc` (`versionCode=1`, `versionName=0.3.0`, `minSdk=26`, `targetSdk=35`).
- **Debuggable:** absent / false.
- **Backup exclusions:** `android:allowBackup="false"`, `android:fullBackupContent="@xml/backup_rules"`, `android:dataExtractionRules="@xml/data_extraction_rules"` (both exclude `root`, `file`, `database`, `sharedpref`, `external` from cloud backup and device-to-device transfer).
- **Network security config:** `android:networkSecurityConfig` present in manifest.
- **Permissions (8):** `INTERNET`, `ACCESS_NETWORK_STATE`, `WAKE_LOCK`, `POST_NOTIFICATIONS`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `FOREGROUND_SERVICE`, `READ_MEDIA_AUDIO`, and package-scoped `DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION`. Zero `READ_EXTERNAL_STORAGE`, `WRITE_EXTERNAL_STORAGE`, or `MANAGE_EXTERNAL_STORAGE`.
- **Exported components:**
  - `dev.dioxus.main.MainActivity` (`exported=true`, `launchMode=singleTask`, launcher intent).
  - `com.suyashyadav21.whytify.poc.WhytifyMediaService` (`exported=true`, `foregroundServiceType=mediaPlayback`, `MediaSessionService` intent).
  - `androidx.profileinstaller.ProfileInstallReceiver` (`exported=true`, protected by `android.permission.DUMP`).
  - `SafPickerActivity`: `exported=false`.
  - `androidx.startup.InitializationProvider`: `exported=false`.
- **Diagnostic / test-only code exclusion:** `0/15` forbidden markers (`R7DIAG_*`, `dx-ack-watchdog`, `stuck_ack_watchdog`, `poll_obsolete_window`, `nativeDumpHostDiagnostics`, `recordWebDiag`, `dumpDiagnostics`, `R4SafGrantRevocationReceiver`, `TEST_DROP_SESSION`, `TEST_RECREATE`). `11/11` retained production markers present.
- **Credentials & tokens:** No tokens, API keys, or keystores stored in repository. Android OS keyring scrobbling is explicitly disabled (writes fail explicitly).
- **Native library:** Sole library `lib/arm64-v8a/libmain.so` with `4/4` ELF `PT_LOAD` segments aligned to `0x4000` (16 KiB). `zipalign -c -P 16 4` passed in Phase 8.4B.

## 4. WebView security

- `RustWebView.kt` explicit hardening retained from Phase 8 (`9a5034b`).
- DOM updates execute only the packaged `whytify-dom.js` dispatcher with JSON payloads; generic `evalJs` APIs removed; CSP preserved.
- Loopback audio proxy binds strictly to `127.0.0.1`, random port, per-launch UUID token, strict `Host` check, `nosniff`, and exact origin CORS.

## 5. Verdict

- **No confirmed security or dependency defect blocks private evaluation or production cutover for Android ARM64.**
- **One non-Android finding:** yanked Linux-only `field-offset 0.3.6` (defer to routine maintenance).
- **Separate release prerequisite:** replace the development signing key (`CN=Android Debug`, `2edeaecb...feb6a`) with an offline production keystore at cutover.
