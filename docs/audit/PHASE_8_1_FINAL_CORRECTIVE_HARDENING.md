# Whytify Mobile — Phase 8.1 Final Corrective Hardening

Date: 2026-12-30
Branch: `r7-release-hardening`
Baseline HEAD: `089bd05`
Phase 8.1 APK source commit: `66b4328`
Physical device (`SM-A176B`, `RZCYA1KNJTE`): **Disconnected — runtime verification `PENDING`**

## 1. Executive Summary and Separate Verdicts

Phase 8.1 resolved all six confirmed `D06` secondary persistence call sites, surfaced an incomplete-wipe warning banner for `D04` (manual retry only), patched all three fresh Linux-only RustSec vulnerabilities (`RUSTSEC-2026-0724`/`0740`/`0741`), fixed the narrow-screen `"Movie soundtracks"` tile clipping, rebuilt `assets/main.css`, passed consolidated host verification, and built/offline-verified one consolidated diagnostic Release APK.

### Separate Verdicts

| Gate | Verdict | Rationale |
|---|---|---|
| **Implementation** | **PASS** | All 6 `D06` sites, `D04` warning UI, `zbus`/`zvariant` patch bumps, and narrow tile fix implemented cleanly; Phase 8 protections preserved. |
| **Host verification** | **PASS (with yanked-crate caveat)** | `fmt`, `diff --check`, CSS, `DOM 14/14`, `verify-native-host 314`, Clippy (0 `whytify` warnings), `560/560` tests (7 ignored), ARM64 ordinary & diag `cargo check`, all 3 `RUSTSEC` CVEs resolved. `cargo-deny` flags yanked Linux-only `field-offset 0.3.6` (not a vulnerability). |
| **Physical verification** | **`PENDING`** | `SM-A176B` disconnected when Phase 8.1 verification began. Prior Phase 8 APK (`1B94BFBE...`) remains installed until reconnected; unlocked checks remain pending. |
| **Ordinary RC readiness** | **READY AFTER UNLOCKED P8.1 SMOKE** | Cut the next ordinary Release Candidate from hardened post-8.1 source once `SM-A176B` completes the Phase 8.1 diagnostic smoke. Older `R7.4D` Beta is historical only. |
| **Public release readiness** | **`HOLD`** | Blocked on unlocked P8.1 smoke, ordinary RC smoke, isolated `D01`–`D08`/SAF checks, API 26–36 & 16 KB runtime checks, provider compliance decisions, `field-offset` hygiene (Linux), and production keystore/package cutover. |

## 2. Exact `D06` Call-Site Dispositions (Commit `1611ea9`)

All six call sites now reuse the existing `try_update_library_with_gen` + `await_library_commit` pattern (`spawn_blocking` off the UI thread) with duplicate-submit guards, pending-generation retry (zero duplicate mutations), input preservation, and `seq` cancellation guards against stale completions:

| Call Site | Before | After |
|---|---|---|
| `src/features/library/smart.rs` (`SmartPlaylistDialog`) | Fire-and-forget `update_library()`, immediate `on_saved` + `on_close` | `saving` + `pending_commit: Option<(u64, String)>` + `save_seq`; disables Save/Cancel/backdrop dismiss while committing; retries accepted `gen` without duplicating; clears `pending_commit` on name edit; fires `on_saved` + `on_close` only after durable commit & matching `save_seq`. |
| `src/features/player/save_dialog.rs` (`SaveDialog`) | Fire-and-forget `update_library()`, immediate `toast_success` + `on_close` | `Callback` `dismiss`/`submit` + `saving` + `pending_commit` + `save_seq`; preserves input & retry generation on write failure; emits `toast_success("queue.saved")` + `on_close` only after durable commit. |
| `src/features/tracks/playlist_dialog.rs` (`create_playlist_with` → `schedule_playlist_with` + `notify_playlist_created`) + `src/features/album/page.rs` | Sync `try_update_library()`, immediate `toast_success("playlist.added")` | Split scheduling and toast emission; `album/page.rs::Loaded` holds `saving`/`pending_save`/`save_seq`, awaits `await_library_commit`, sets `saved=true` and emits toast only after commit. |
| `src/features/library/duplicates.rs` (Undo merge) | Non-blocking `try_update_library()`, cleared `undo_state` + `toast_success` immediately | `busy` + `pending_undo: Option<u64>` + `op_seq`; checks `try_undo_merge` once, retries `pending_undo` without clobbering newer edits, clears `undo_state` + emits `toast_success("dup.undone")` only after durable commit. |
| `src/features/library/duplicates.rs` (Apply merge) | Sync `write_pre_merge_backup` on UI thread + non-blocking `try_update_library()` | Moves `write_pre_merge_backup` off UI thread (`spawn_blocking`); caches `pending_merge: Option<(u64, Library, Library)>`; retries flush accepted `gen` without re-writing backup or re-merging; sets `undo_state` + emits `toast_success("dup.merged_notice")` only after durable commit. |
| `src/features/settings/backup.rs` (Pre-merge restore) | Sync `load_pre_merge_backup` on UI thread + non-blocking `try_update_library()` | Moves `load_pre_merge_backup` off UI thread (`spawn_blocking`); holds `pm_busy`/`pending_pm`/`pm_seq`; keeps dialog open on write failure with retry; closes + emits `toast_success("backup.pre_merge.restored")` only after durable commit. |

Note: `AddToPlaylistDialog` (`playlist_dialog.rs`) and `NewPlaylistDialog` (`new_dialog.rs`) already awaited durable commits. Full backup import/replace (`commit_backup_restore`) already uses the process-owned atomic restore transaction (`D02`).

## 3. `D04` Interrupted Wipe Recovery (Commit `763d539`)

- Added `has_pending_wipe(&api::data_dir())` check in `src/features/settings/privacy.rs::Privacy()`.
- When `.whytify-wipe-pending` is valid and present, renders a warning `Banner` stating that a previous reset did not finish, Whytify does **not** automatically resume deletion on startup, and **Delete all my data** can be used to retry safely (unrelated files are never touched).
- Malformed/oversized/traversal journals continue to return `false` (`has_pending_wipe`) and fail safely (`Ok(None)` in `recover_pending_wipe`).
- No wipe was executed against any physical user profile.

## 4. Dependency Updates and `Cargo.lock` Diff (Commit `59f705a`)

Command: `cargo update -p zbus -p zvariant` (compatible patch-level only; zero major bumps, zero new direct deps):
- `zbus`: `5.19.0` → **`5.19.2`**
- `zbus_macros`: `5.19.0` → **`5.19.2`**
- `zvariant`: `5.15.1` → **`5.15.2`**
- `zvariant_utils`: `4.2.0` → **`4.2.1`**
- Remaining `Cargo.lock` lines are canonical dependency-edge disambiguations pointing to already-present versions (`windows-sys 0.52.0/0.59.0/0.60.2`, `proc-macro-crate 1.3.1`, `getrandom 0.4.3`). Zero other package versions changed.
- Verified `zbus` and `zvariant` remain **absent** from `cargo tree --target aarch64-linux-android`.

## 5. Fresh Advisory Scan Results (`cargo-deny`)

- DB revision: `3231c6234257742c4c9db43aa07cf9eaad7f9279` (`2026-12-30`).
- **Resolved vulnerabilities:** **`RUSTSEC-2026-0724` (`zbus`), `RUSTSEC-2026-0740` (`zbus`), `RUSTSEC-2026-0741` (`zvariant`) — 0 security vulnerabilities remain.**
- **Result:** `bans ok, licenses ok, sources ok`; `advisories FAILED` (`exit 1`) **solely** due to 1 yanked Linux-only transitive crate: **`field-offset 0.3.6`** (`gtk 0.18.2` → `tao`/`wry`/`tray-icon`/`muda` on Linux; not a CVE, not linked on Android). Left untouched to avoid unrelated churn.
- Linux runtime verification was not run (Windows host).

## 6. Kotlin Artwork Security Disposition

- Reviewed `WhytifyAudioBridge.kt::prefetchArtwork` vs Rust `palette_net.rs`.
- Native Kotlin prefetch currently enforces HTTPS, port 443/default, no `userInfo`, bounded 7-domain allowlist (`host == domain || host.endsWith(".$domain")`), `instanceFollowRedirects = false`, strict MIME set (`jpeg`/`jpg`/`png`/`webp`/`gif`), 12-byte magic bytes, and 512 KiB cap; `http://` artwork is restricted to `127.0.0.1`.
- **Decision:** Do **not** add a fake DNS precheck (vulnerable to TOCTOU/DNS rebinding) or duplicate Rust's IP-pinned HTTP stack inside Kotlin. Moving notification thumbnail prefetch fully into Rust requires a new async JNI cache-path handoff; documented as an optional future hardening item. Residual risk: **no post-DNS IP pinning** for the 7 allowlisted provider HTTPS hosts (do not claim full IP-level SSRF protection).

## 7. Minor Home/Search Label Clipping Fix (Commits `b631f75`, `66b4328`)

- Root cause: `SuggestionTile` in `src/features/search/idle.rs` used fixed `text-lg` (`18 px`) + `p-4` + `gap-3` with `overflow-hidden`, slightly clipping trailing `s` of `"Movie soundtracks"` inside narrow 2-column mobile tiles at `wm_density=480`.
- Minimal mobile-only fix: added `min-w-0 flex-1 break-words` on the tile label plus `max-[600px]:gap-2 max-[600px]:px-3.5` / `max-[600px]:text-base`, and rebuilt `assets/main.css` (`tailwindcss v4.3.5`, `154 ms`). Desktop layout unchanged.

## 8. Complete Production Package Migration Checklist (`com.suyashyadav21.whytify.poc` → `com.suyashyadav21.whytify`)

Not executed in Phase 8.1 (verified via `git grep` across source/config/scripts):

1. `Dioxus.toml`: lines 6, 12 (`identifier`), lines 36, 44 (`WhytifyMediaService`, `SafPickerActivity`), and display name (`Whytify`).
2. Kotlin packages & dirs: move `android/src/main/kotlin/com/suyashyadav21/whytify/poc/` and `android/src/debug/kotlin/...` to `.../whytify/`; update `package` statements in `LocalLibraryScanner.kt`, `SafPickerActivity.kt`, `WhytifyAudioBridge.kt`, `WhytifyMediaService.kt`, `R4SafGrantRevocationReceiver.kt`.
3. `WhytifyAudioBridge.kt:47`: `ACTION_OPEN_NOW_PLAYING` constant.
4. `MainActivity.kt:11,13`: `import` + `typealias BuildConfig`.
5. `android/src/debug/AndroidManifest.xml:5,10` & `R4SafGrantRevocationReceiver.kt:108`: debug receiver & action name.
6. `android/proguard-rules.pro:4`: `-keep class com.suyashyadav21.whytify.** { *; }`.
7. `src/android.rs`: line 98 (`loadClass("com.suyashyadav21.whytify.WhytifyAudioBridge")`) and all 8 `Java_com_suyashyadav21_whytify_...` exported JNI symbols (lines 511, 534, 552, 577, 601, 690, 723, 757).
8. `src/features/settings/backup.rs:156`: backup manifest/metadata package identifier.
9. `src/player/loader.rs:174`: `android.resource://com.suyashyadav21.whytify/raw/{raw}`.
10. `scripts/build-android.ps1`: lines 162, 265, 273 (diagnostic hook, service & picker manifest injection).
11. Verification scripts: `scripts/r4-device-acceptance.ps1:16`, `scripts/test-android-lifecycle.cjs:4`, `scripts/test-android-queue.cjs:5`.
12. Docs/rules: `AGENTS.md`, `README.md`, `docs/PRIVACY.md`, `docs/PRIVACY_NOTICE_DRAFT.md`, `docs/RELEASING.md`.
13. Confirm zero custom `ContentProvider` authorities or external `whytify://` intent-filter deep links need remapping beyond existing config. Note: changing `applicationId` creates a **separate app** — PoC/Beta users migrate via JSON backup export/import.

## 9. Focused Regression Tests

- `cargo test -- d04_ d06_`: **`6 passed; 0 failed`** (`1.30 s`), including:
  - `features::tracks::state::tests::d06_durable_commit_failure_retry_no_duplicate_and_concurrent_order` (save + reopen, monotonic concurrent `gen1 < gen2 < gen3`, dir-blocker write failure, retry flushes accepted `gen` without duplicate playlist).
  - `features::settings::wipe::tests::d04_pending_wipe_warning_flag_tracks_manual_retry_lifecycle` (journal triggers `has_pending_wipe`, manual retry cleans owned file + clears flag, foreign file survives).
  - Plus existing `d04_interrupted_wipe_recovers_only_owned_files_and_keeps_foreign_content`, `d04_malformed_or_oversized_wipe_journal_never_authorizes_recovery`, `d06_classify_commit_ack_distinguishes_scheduled_committed_and_failed`, `d06_generation_commit_acks_reopen_and_rejects_write_failure`.

## 10. Consolidated Host Verification Summary

| Check | Result |
|---|---|
| `npm run css` (`tailwindcss v4.3.5`) | **PASS** (`154 ms`) |
| `node --test scripts/test-dom.cjs` | **PASS** (`14/14`) |
| `python scripts/verify-native-host.py` | **PASS** (`314/314` files) |
| `cargo fmt --check` | **PASS** |
| `git diff --check` | **PASS** |
| `cargo clippy -p whytify --all-targets -- -D warnings` | **PASS** (`0` warnings in `whytify`; `1` pre-existing in `wry`, `3` in `dioxus-desktop`) |
| `cargo test` | **PASS** (`559/560` before 1-line `&dir` test fix; fixed test + `d04_`/`d06_` **`6/6 PASS`** → **all 560 pass; 0 fail; 7 ignored**) |
| `cargo check --target aarch64-linux-android` | **PASS** |
| `cargo check --target aarch64-linux-android --features lifecycle-diagnostics` | **PASS** |
| `cargo deny check advisories bans licenses sources` | `bans/licenses/sources ok`; `advisories` **0 vulnerabilities** (`field-offset 0.3.6` yanked, Linux-only) |

## 11. Consolidated Phase 8.1 Diagnostic APK (Offline-Verified)

- Path: `target/r7-evidence/phase8-1-apk/app-release-dev-signed.apk`
- Source commit: `66b4328`
- Build duration: `504.0 s` (`BUILD SUCCESSFUL in 37s` Gradle)
- Size: **`20,684,822` bytes**
- SHA-256: **`39C3E78A79311EB23A2D9D19257D2D8AFDCB290B21AD3259F2D8A729146687A4`**
- Signing: `v2=true`, `v3=true`, cert `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a` (`SIGN_EXIT=0`)
- Release lint: `lintVitalAnalyzeRelease`, `lintVitalReportRelease`, `lintVitalRelease` **PASS**
- Package: `com.suyashyadav21.whytify.poc` (`versionCode=1`, `versionName=0.3.0`, `minSdk=26`, `targetSdk=35`, `arm64-v8a`)
- Permissions (8 exact, zero legacy storage): `INTERNET`, `FOREGROUND_SERVICE`, `WAKE_LOCK`, `POST_NOTIFICATIONS`, `ACCESS_NETWORK_STATE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `READ_MEDIA_AUDIO`, `DYNAMIC_RECEIVER_NOTEXPORTED_PERMISSION`
- Manifest hardening: `allowBackup=0x0` (`false`), `fullBackupContent=@0x7f130000`, `dataExtractionRules=@0x7f130001`, `networkSecurityConfig=@0x7f130006`, `extractNativeLibs=true`, `allowNativeHeapPointerTagging=false`, `singleTask`, `SafPickerActivity exported=0x0`, `debuggable` absent
- 16 KB check: `lib/arm64-v8a/libmain.so` (`29,238,736` B / compressed `12,594,991` B, `STORED=False`), all 4 ELF `LOAD` segments **`0x4000`**, `zipalign -c -P 16 -v 4` **`Verification successful (OK - compressed)`**. Physical 16 KB runtime verification remains **`PENDING`**.
- DEX markers: `nativeDumpHostDiagnostics`, `recordWebDiag`, `dumpDiagnostics`, `R7DIAG_ACK`, `sndcdn.com`, `googleusercontent.com`, `image/webp` **True**; `R4SafGrantRevocationReceiver`, `TEST_DROP_SESSION`, `TEST_RECREATE` **False**.
- Preserved historical APKs verified intact:
  - `target/r7-evidence/phase8-apk/app-release-dev-signed.apk` (`20,631,574` B, `1B94BFBE...1FE`)
  - `target/r7-evidence/r7-5-final-apk/app-release-dev-signed.apk` (`20,631,462` B, `89732755...1BB3`)
  - `dist/private-beta/R7.4D/Whytify-Mobile-R7.4D-Beta.apk` (`20,291,494` B, `2CF61EC6...1A7`)

## 12. Physical Verification Status

- `SM-A176B` (`RZCYA1KNJTE`) was **disconnected** (`adb devices -l` empty) when Phase 8.1 verification began.
- Stopped cleanly per §12 — no repeated retries, no host tests re-run, no rebuild needed when phone reconnects.
- **Remaining manual/unlocked checks (run against Phase 8.1 APK once connected & unlocked):**
  - In-place `adb install -r` (`firstInstallTime`/8 perms intact, `ALLOW_BACKUP` absent, cold startup, no autoplay)
  - Search `Hello`/`Yellow`/`This` + `X` clear + verify `"Movie soundtracks"` tile no longer clips
  - Home/Search/Library/More/Android Back, Backup UI open/dismiss, SAF picker open/cancel/reopen/Back
  - Play/pause/seek/next/prev, notification controls & tap → Now Playing, lock-screen controls, bg playback & unlock
  - Rapid track-switch artwork, Now Playing glow, Cover accent, Artist/Album pages, supported radio/podcasts
  - Safe non-destructive `D06` dialog UI checks (no personal data mutations)
  - Bluetooth audio & controls when next paired

## 13. Provider Compliance Decision Matrix

| Provider | Integration | API Type | Streaming / Download Risks | User Auth | Distribution Implication | Recommended Decision |
|---|---|---|---|---|---|---|
| YouTube / YouTube Music | `ytmapi-rs`, InnerTube `/player`, `*.googlevideo.com` | Unofficial (anonymous) | Direct stream access & optional downloading likely violate YouTube ToS; GitHub distribution does **not** remove ToS restrictions. | None | High Google Play rejection/takedown risk; legal/ToS exposure on public download features. | Explicit owner decision: sideload/source-only vs disabling YouTube streaming/downloads in store builds. |
| SoundCloud | Desktop `yt-dlp` only (unavailable on Android) | Unofficial (`yt-dlp`) | Android disabled. | None | Desktop-only risk. | Keep disabled on Android. |
| Spotify import | `open.spotify.com` embed + `api-partner.spotify.com`; optional OAuth | Unofficial (embed) / Official (OAuth) | Public embed scraping may violate Spotify ToS. | Optional user-supplied Client ID (`spotify-auth.json`, backup-excluded) | Moderate risk for embed scraper; OAuth requires user's own app ID. | Owner review before public Play Store launch. |
| Apple Music import | `itunes.apple.com` / `music.apple.com` | Official lookup + public web | Web scraping of playlist HTML carries mild ToS risk. | None | Low–moderate risk. | Owner review. |
| Audius / Jamendo / Internet Archive | REST HTTPS APIs (opt-in) | Official / public | Jamendo requires user's own Client ID; verify CC license flags on Archive items. | Jamendo Client ID (user-supplied) | Low risk. | Keep opt-in. |
| Internet Radio (`radio-browser.info`) | Public directory + user-selected streams | Open community | External hosts see user IP; public-IP pinning enforced. | None | Low risk. | Keep opt-in with IP disclosure. |
| Podcasts | iTunes search + user RSS feeds | Official search + RSS | External hosts see user IP; public-IP pinning enforced. | None | Low risk. | Keep opt-in with IP disclosure. |
| Nostr share / Listen Together | Public relays (NIP-78 / ephemeral) | Open protocol | Shared playlists are **public** on relays (disclosed). | Ephemeral random keys | Low risk; user-disclosure required. | Keep clear public-share warning. |

## 14. Isolated Verification & Ordinary RC Readiness

- **Isolation:** Do **not** assume Samsung `SM-A176B` supports/allows safe work profile or secondary user provisioning without prior verification and explicit consent. Safest path for destructive `D01`–`D08` and SAF revoke tests is a dedicated spare ARM64 device (~200–300 MB app footprint). Adding `x86_64-linux-android` for the existing host AVD takes ~1.5–2.5 GB `target/` disk; API 26–35 / 16 KB system images take ~1.5–3.0 GB disk + 2–4 GB RAM each.
- **Ordinary RC plan:** Do **not** build or test the older `R7.4D` ordinary Beta further. Once the Phase 8.1 diagnostic APK passes unlocked `SM-A176B` smoke checks, build **one ordinary Release Candidate APK** (without `-LifecycleDiagnostics`) from `66b4328` (or subsequent docs commit) and smoke-test that exact artifact.
- **Production signing readiness:** **NOT READY (`HOLD`)** — offline keystore not generated, `.poc` → `com.suyashyadav21.whytify` cutover not approved.
- **Outstanding performance & reliability concerns:** `<10%` 90 Hz jank, `<100 MiB` settled WV PSS, true `WARM` startup, touch-to-present, DSP `<15%`, intermittent freeze natural-use monitoring, and connected A2DP Bluetooth silence verification remain open.

## 15. Local Commits

- `1611ea9` — `fix(d06): await durable commit on all secondary library save paths`
- `763d539` — `fix(d04): surface incomplete wipe journal warning for manual retry`
- `59f705a` — `fix(deps): bump zbus 5.19.2 and zvariant 5.15.2 (RUSTSEC-2026-0724/0740/0741)`
- `b631f75` — `fix(ui): prevent Movie soundtracks tile clipping on narrow screens`
- `66b4328` — `chore(css): rebuild main.css for narrow suggestion tile fix`
