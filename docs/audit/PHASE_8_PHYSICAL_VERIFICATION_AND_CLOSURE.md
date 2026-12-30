# Phase 8 — Physical Verification and Security Closure

Date: 2026-12-30  
Branch: `r7-release-hardening`  
Baseline HEAD: `f91b332` (APK source commit `1cbdcd8`)  
Device: Samsung `SM-A176B` (`RZCYA1KNJTE`, Android 17 / API 37, 90 Hz, `wm_density=480` override, battery `86%`, charging, temp `24.9°C`, `Thermal Status: 0`, BT enabled / A2DP **Disconnected**)  
Evidence: `target/r7-evidence/phase8-physical/`

---

## 1. Executive Summary and Separate Verdicts

Phase 8 targeted physical verification ran in place on `SM-A176B` using the existing Phase 8 diagnostic Release APK (zero source changes, zero rebuilds, zero destructive actions, zero system setting changes).

- **Automated non-destructive checks verified:** in-place update (`firstInstallTime` unchanged, 8/8 permissions + `ACCESS_LOCAL_NETWORK` intact), **`ALLOW_BACKUP` removed from live Android `pkgFlags`**, cold launch **`263 ms`**, no autoplay, Home/Now Playing/Search/Library/Settings rendering & artwork sharp, `SETTINGS_DIFF` = adaptive brightness only (`146→147`, `mode=1`), `PID=5841` stable, `0` crashes/errors/ANRs/JNI failures.
- **Key new audit findings from this closure pass:**
  1. **Fresh RustSec advisory scan (`2026-12-30`):** **`FAIL`** (`DENY_ONLINE_EXIT=1`) — **3 new CVEs** in Linux-only D-Bus desktop deps (`zbus 5.19.0`: `RUSTSEC-2026-0724`, `RUSTSEC-2026-0740`; `zvariant 5.15.1`: `RUSTSEC-2026-0741`). Verified **absent from Android ARM64** via `cargo tree --target aarch64-linux-android`.
  2. **16 KB packaging nuance:** `libmain.so` has `0x4000` ELF alignment and `zipalign -c -P 16 -v 4` passes, **but** `android:extractNativeLibs="true"` and `libmain.so` is **compressed** (`12,543,790` / `29,104,496` B). Physical 16 KB runtime verification remains untested.
  3. **`D06` correction (honest source audit):** Earlier Phase 8 docs mistakenly stated `SmartPlaylistDialog` awaits durable commits. Direct code inspection confirms `smart.rs:334` and `save_dialog.rs:21` use fire-and-forget `update_library()`, while `duplicates.rs:498,584`, `backup.rs:682`, and `playlist_dialog.rs:19` (`create_playlist_with`) use non-blocking `try_update_library()`. Only `AddToPlaylistDialog` (`playlist_dialog.rs:62–74,133–144`) and `NewPlaylistDialog` await `await_library_commit`.
  4. **Lock-screen boundary:** After the first clean pass put the display asleep, Android engaged the keyguard (`showing=true`). We refused to bypass it and deleted all lock-screen captures immediately. Interactive Search typing/`X` clear, Storage/Backup UI open/dismiss, live playback/notification controls, and SAF picker open/cancel remain **user-assisted pending unlock**.

### Five Separate Verdicts

| Gate | Verdict | Rationale |
|---|---|---|
| **Phase 8 physical verification** | **PARTIAL PASS** | Core startup, `ALLOW_BACKUP` removal, Home/Now Playing/Search/Library/Settings rendering, artwork, no-autoplay, and runtime integrity all PASS on `SM-A176B`; interactive Search/`X` clear, Backup UI, playback/notification, SAF picker, and BT await unlocked/user-assisted confirmation. |
| **Security implementation closure** | **CONDITIONAL PASS** | `L02`, `L03`, `L04`, `D08`, `P8.4`, `P8.11`, `P8.12` (notices) fixed & verified; open P2 items: `D06` secondary callers (`smart.rs`/`save_dialog.rs`/etc.), `D04` manual-only wipe recovery (safe default), SSRF DNS-pinning caveat on Kotlin artwork prefetch, and 3 Linux-only `zbus`/`zvariant` advisories (`Cargo.lock` upgrade pending). |
| **Isolated release candidate verification readiness** | **READY (awaiting approval)** | Plan & host resources documented; requires user approval for an isolated work profile / spare device / debug SAF revocation helper. |
| **Production signing readiness** | **NOT READY (`HOLD`)** | Offline release keystore not yet generated, `com.suyashyadav21.whytify` cutover not approved, `android/proguard-rules.pro` still targets `.poc`. |
| **Public release readiness** | **`HOLD`** | Blocked on unlocked/user-assisted Phase 8 checks, ordinary APK smoke, `D06` secondary caller fix decision, `zbus`/`zvariant` lockfile bump (for workspace/Linux release), isolated destructive/SAF/BT checks, API 26–36 & 16 KB runtime checks, provider-terms decisions, and production cutover. |

---

## 2. APK Identity and Installation Results

- Artifact: `target/r7-evidence/phase8-apk/app-release-dev-signed.apk`
- Size: `20,631,574` bytes (**exact match**)
- SHA-256: `1B94BFBEC5DC8F41199194EEB1CB7D64969D0ECC838A711434951E8CFF28C1FE` (**exact match**)
- Signing cert SHA-256: `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a` (**exact match**)
- Install: `adb install -r` → `Success` (`INSTALL_EXIT=0`), `lastUpdateTime=2026-12-30 19:37:39`
- Continuity: `firstInstallTime=2026-12-15 21:15:23` (**unchanged**), all 8 declared permissions + `ACCESS_LOCAL_NETWORK` `granted=true` (**unchanged**)
- Pre-install playback: stopped/no active service (`No services match`), zero active playback interrupted
- **Preserved historical APKs verified intact:**
  - `target/r7-evidence/r7-5-final-apk/app-release-dev-signed.apk`: `20,631,462` B
  - `dist/private-beta/R7.4D/Whytify-Mobile-R7.4D-Beta.apk`: `20,291,494` B

## 3. P8-P01 — Startup and Data Continuity

- Cold launch: **`TotalTime: 263 ms`**, `WaitTime: 268 ms`, `LaunchState: COLD`
- No unexpected autoplay: `MediaSession` `active=true`, `state=PlaybackState {state=NONE(0), position=0, actions=7339703, custom actions=[]}`
- Restored session intact: `CRANK` (Playboi Carti) visible in MiniPlayer & Now Playing (`0:05 / 2:28` paused)
- Existing data intact: `Liked Songs`, `EsDeeKid`, `Rebel`, `Omens`, `Taylor Swift`, `A Perfect Contradic...`, `Recommended for you`, Library `Liked` + `New playlist` + `+ Add`, Settings categories intact
- Zero startup crashes, ANRs, or JNI errors (`CRASH_LINES=0 ERR_LINES=0`)
- Launcher icon & splash unchanged (visual spot-check at cold launch clean; no light-mode flash observed)

## 4. P8-P02 — Artwork and Network Security Regression

- **Verified rendering (`01-home.png`, `02-now-playing.png`, `03-search-typed.png`, `05-library.png`):** Home quick-access cards, Recommended row, MiniPlayer thumbnail, and full Now Playing artwork (`CRANK`) all loaded crisply under Phase 8 HTTPS allowlist & WebView hardening.
- **Hostname matching audit (`WhytifyAudioBridge.kt:562`):** Uses `host == domain || host.endsWith(".$domain")` after lowercasing, with `userInfo == null`, `port == -1 || port == 443`, `instanceFollowRedirects = false`. Leading-dot boundary blocks suffix spoofing (`evil-ytimg.com` rejected); trailing dot (`ytimg.com.`) fails closed.
- **DNS rebinding / SSRF trust model (honest limit):** Native Kotlin `prefetchArtwork` does **not** pin resolved IP addresses or block private IPs post-DNS (unlike Rust `radio.rs`, `podcasts.rs`, `audius.rs`). It relies on the fixed 7-provider HTTPS allowlist + no redirects. Do **not** claim full IP-level SSRF protection for Kotlin artwork prefetch.
- **Remaining P8-P02 checks (pending unlock / user):** rapid track-switch artwork updates, Artist/Album pages, radio/podcast artwork where enabled.
- **Minor visual note (`03-search-typed.png`):** `"Movie soundtracks"` suggestion card slightly clips trailing `s` at `wm_density=480` override (pre-existing layout quirk, not caused by Phase 8).

## 5. P8-P03 — MediaSession and Playback Results

- `dumpsys media_session`: `controllers=3`, `active=true`, `actions=7339703`, **`custom actions=[]`** (confirms `SessionCommands.EMPTY` removed custom session commands while preserving standard player actions).
- **Threat-model review:** `onConnect` grants `SessionCommands.EMPTY` and preserves `DEFAULT_PLAYER_COMMANDS` for **all** connecting controllers without verifying caller package/UID. That is standard for Android media playback (system UI, lock screen, Android Auto, Bluetooth, smartwatches), **not** strict per-controller authorization. Because `WhytifyMediaService` exposes zero custom commands and zero data-exfiltration actions, this matches the intended threat model.
- **Pending user-assisted checks:** live play/pause, next/prev, seek, notification controls, lock-screen controls, background playback, natural advance, notification tap → Now Playing.
- **Bluetooth:** `bluetooth_on=1`, `A2dpStateMachine state=Disconnected` (no headset connected) — physical Bluetooth verification remains **`PENDING`**.

## 6. P8-P04 — WebView Security and Local Media Results

- Verified under `allowFileAccess = false`, `allowContentAccess = false`, `setGeolocationEnabled(false)`, `javaScriptCanOpenWindowsAutomatically = false`, `mixedContentMode = MIXED_CONTENT_NEVER_ALLOW`:
  - Startup, Home, Search (empty view), Library, Settings, Now Playing, Android Back all work cleanly (`01`–`06` screenshots).
- **Cleartext radio stream impact:** Radio streams and podcasts are fetched by **Rust's backend** and served through the loopback proxy on `http://127.0.0.1:<port>/<secret>/...`, while Android audio plays via **native Media3/ExoPlayer** (not WebView `<audio>`). The app page itself is `http://dioxus.index.html` (`http`→`http` is not mixed content), and `network_security_config.xml` permits cleartext only for `127.0.0.1`. So `MIXED_CONTENT_NEVER_ALLOW` does **not** break supported radio streams.
- **Pending unlock / user-assisted checks:** Search typing + `X` clear, dialogs/dropdowns, local music playback, SAF-backed media, Backup UI open/dismiss, online provider/radio/podcast playback.

## 7. P8-P05 — SAF and Picker Lifecycle

- Static audit confirmed `SafPickerActivity.onDestroy()` checks `(pickerPending || permissionPending) && !isChangingConfigurations && !resultHandled` and resets both flags, closing the `D08` gap where destroying `ACTION_SCAN` during a `READ_MEDIA_AUDIO` prompt could strand Rust's scan state.
- **Pending user-assisted / isolated checks:** live open/cancel/reopen/Back picker smoke (blocked by keyguard during this automated run), Activity recreation during picker/permission prompt, and grant revocation/regrant (isolated test folder only).

## 8. P8-P06 — Android Backup Policy Verification

- **Manifest configuration (verified offline):** `android:allowBackup="false"` (`0x0`), `android:fullBackupContent="@xml/backup_rules"` (`@0x7f130000`), `android:dataExtractionRules="@xml/data_extraction_rules"` (`@0x7f130001`).
- **Packaged rules (verified offline):** `backup_rules.xml` (`res/Qq.xml`) and `data_extraction_rules.xml` (`res/4j.xml`) both exclude `root`, `file`, `database`, `sharedpref`, and `external` (both `<cloud-backup>` and `<device-transfer>`).
- **Runtime PackageManager verification (verified ON `SM-A176B`):**
  - Pre-install: `pkgFlags=[ HAS_CODE ALLOW_CLEAR_USER_DATA ALLOW_BACKUP KILL_AFTER_RESTORE ]`
  - Post-install: **`pkgFlags=[ HAS_CODE ALLOW_CLEAR_USER_DATA ]`** — **`ALLOW_BACKUP` is gone.**
- **Distinction / unverified:** Actual platform cloud backup, `bmgr` behavior, and Samsung Smart Switch / OEM device-transfer behavior remain **unverified** (no real cloud backup/transfer performed). Explicit Backup UI open/dismiss check pending unlock.

## 9. D04 and D06 Disposition (Source-Verified)

### `D04` — Wipe & Interrupted-Wipe Recovery
- **Source (`src/features/settings/wipe.rs:27–81`, `privacy.rs:149–249`):** `wipe_own_data` validates `check_wipe_target` before `quiesce()`, writes `.whytify-wipe-pending` before the first delete, deletes only explicitly owned files, and clears the journal only when `locked.is_empty()`. If any file stays locked or the journal write fails, `privacy.rs` sets `Wiped::HaltedPartial` and displays the partial count + locked filenames (`"(wipe journal incomplete — restart to retry)"`).
- **No automatic boot deletion:** `recover_pending_wipe(dir)` has `#[allow(dead_code)]` and no startup caller — **intentional safe default** so a corrupt/stale journal never auto-deletes user data silently on boot. Manual retry from Settings → Privacy remains the recovery path (requiring confirmation).
- **Status:** Partially verified (host failure-injection tests PASS); physical destructive test remains **isolated-only**.

### `D06` — Complete Secondary Caller Audit

| Caller | Actual Persistence Contract | User-Facing Message | Failure Behavior | Coverage | Defect / Release Action |
|---|---|---|---|---|---|
| `AddToPlaylistDialog` (`playlist_dialog.rs:62–74,133–144`) | `try_update_library_with_gen` + **`await_library_commit`** | Toast/close only after durable disk commit | Keeps dialog open, preserves retry generation, error toast | Host tests (`d06_tests`) | **Clean** |
| `NewPlaylistDialog` (`new_dialog.rs`) | `try_update_library_with_gen` + **`await_library_commit`** | Toast/close only after durable disk commit | Keeps dialog open with retry | Host tests + `R7.4D` device | **Clean** |
| **`smart.rs:334`** (`SmartPlaylistDialog`) | Fire-and-forget **`update_library()`** (return value ignored) | Closes dialog & invokes `on_saved` immediately | Error toast may appear **after** dialog already closed claiming saved | No `d06` test | **CONFIRMED P2 defect** — upgrade to `await_library_commit` before public release |
| **`save_dialog.rs:21`** (Save Queue as Playlist) | Fire-and-forget **`update_library()`** (return value ignored) | Shows `toast_success("queue.saved")` & closes immediately | False success toast before write error toast | No `d06` test | **CONFIRMED P2 defect** — upgrade to `await_library_commit` before public release |
| **`playlist_dialog.rs:19`** (`create_playlist_with`, called by `album/page.rs:102`) | Non-blocking **`try_update_library()`** (accepted/scheduled only) | Shows `toast_success("playlist.added")` immediately | Rejects immediate error; misses async disk write failure | No `d06` test | **P2 gap** — upgrade caller to async commit before public release |
| **`duplicates.rs:498,584`** (Undo merge / Apply merge) | Non-blocking **`try_update_library()`** (accepted/scheduled only) | Clears undo state & shows `toast_success` immediately | Rejects immediate error; misses async disk write failure | `d05` conflict test only | **P2 gap** — upgrade to `await_library_commit` before public release |
| **`backup.rs:682`** (Pre-merge backup restore) | Non-blocking **`try_update_library()`** (accepted/scheduled only) | Shows `toast_success("backup.pre_merge.restored")` immediately | Rejects immediate error; misses async disk write failure | No `d06` test | **P2 gap** — upgrade to `await_library_commit` before public release |

**Narrow corrective plan (no build initiated in this session):**
Upgrade `smart.rs:334`, `save_dialog.rs:21`, `duplicates.rs:498,584`, `backup.rs:682`, and `album/page.rs:102` (`create_playlist_with`) to reuse the existing `try_update_library_with_gen` + `await_library_commit` pattern from `src/features/tracks/state.rs`, add focused inline failure-injection tests, and bundle with the next approved APK build.

## 10. Complete 16 KB Offline Packaging Verification

- **Native libraries in APK (1 total):** `lib/arm64-v8a/libmain.so`
  - Uncompressed size: `29,104,496` B
  - Compressed size in APK: `12,543,790` B (`STORED=False`)
- **ELF `LOAD` alignment (`llvm-readelf.exe -l libmain.so`):** All 4 `LOAD` segments aligned to **`0x4000` (16 KB) — PASS**
- **Manifest packaging flags (`aapt dump xmltree`):** `android:extractNativeLibs=true` (`0xffffffff`), `android:allowNativeHeapPointerTagging=false` (`0x0`)
- **APK ZIP alignment command & result:**
  - Command: `zipalign.exe -c -P 16 -v 4 target\r7-evidence\phase8-apk\app-release-dev-signed.apk`
  - Result: **`1332086 lib/arm64-v8a/libmain.so (OK - compressed)`**, **`Verification successful` (`EXIT=0`)**
- **Honest distinction:**
  - **ELF 16 KB alignment:** **PASS** (`0x4000`)
  - **ZIP 16 KB alignment:** **PASS (compressed, `extractNativeLibs="true"`)** — Android extracts `libmain.so` on install; strict modern Play guidance recommends uncompressed 16 KB-aligned `.so` (`extractNativeLibs="false"` / `useLegacyPackaging = false`), which increases APK download/stored size unless Play App Bundle splits compress delivery.
  - **Runtime 16 KB page-size kernel verification:** **`PENDING` (not tested on a 16 KB Android environment)**

## 11. Fresh Dependency Advisory Scan (`cargo-deny`)

- Command: `cargo deny check advisories` (online refresh)
- Advisory DB revision: **`3231c6234257742c4c9db43aa07cf9eaad7f9279`**
- DB commit timestamp: **`2026-12-30 13:50:10 +0100`** (**fresh today**)
- Scan timestamp: `2026-12-30T19:37:34+05:30`
- Result: **`advisories FAILED` (`DENY_ONLINE_EXIT=1`)** — **3 vulnerabilities detected (all Linux D-Bus desktop-only transitive deps):**
  1. **`RUSTSEC-2026-0724`** — `zbus 5.19.0` (fixed in `5.19.1+` / `5.19.2`): unknown D-Bus header field/flag disconnects peer.
  2. **`RUSTSEC-2026-0740`** — `zbus 5.19.0` (fixed in `5.19.2`): single D-Bus message can OOM up to 3 GiB, disconnect, or panic.
  3. **`RUSTSEC-2026-0741`** — `zvariant 5.15.1` (fixed in `5.15.2`, via `zbus 5.19.2`): untrusted serialized `Value` OOM (1 MiB → 1 GiB) or panic.
- **Dependency chain:** `whytify -> keyring 4.2.0 -> zbus-secret-service-keyring-store 1.0.1 -> secret-service 5.2.0 -> zbus 5.19.0 -> zvariant 5.15.1`.
- **Android ARM64 exposure:** **`NONE`** — `cargo tree --target aarch64-linux-android -i zbus` and `-i zvariant` both print **`nothing to print`**.
- **Action:** Do **not** upgrade during this verification session. Update `Cargo.lock` to `zbus >= 5.19.2` / `zvariant >= 5.15.2` in the next dependency hygiene commit before any public Linux/workspace release.

## 12. Provider & Distribution Compliance Risks

Passing technical security checks does **not** establish public-distribution legal/ToS compliance:

- **YouTube / YouTube Music (`ytmapi-rs`, InnerTube `/player`, `*.googlevideo.com`):** Unofficial anonymous API access & direct audio streaming may conflict with YouTube Terms of Service. Distribution on Google Play carries high rejection/takedown risk.
- **Optional downloads (`media_download.rs`):** Downloading streams from YouTube/third-party providers creates additional copyright/ToS risk depending on jurisdiction and source licensing.
- **Spotify / Apple Music link import:** Uses public embed/lookup endpoints without OAuth; check terms if redistributed publicly. Optional user-supplied Spotify Client ID stores OAuth tokens locally (`spotify-auth.json`, backup-excluded).
- **Artwork & metadata caching:** External artwork (`ytimg`, `ggpht`, `googleusercontent`, `sndcdn`, etc.) cached locally in app storage for display/palette extraction.
- **Nostr share / Listen Together:** Public relays — shared playlists are readable by anyone on those relays. Clearly disclosed in `PRIVACY.md` and `PRIVACY_NOTICE_DRAFT.md`.
- **Decisions required from owner:** Target distribution channel (sideload APK / GitHub / F-Droid / Play Store), whether streaming/download features remain enabled in public builds, and final legal review of `PRIVACY_NOTICE_DRAFT.md`.

## 13. Isolated Verification Plan (Practical Path & Resource Estimates)

Prefer existing local hardware/infrastructure (do **not** provision anything without approval):

- **Best practical path for `D01`–`D08` destructive/SAF/recreation tests:** Either a **dedicated Android Work Profile / secondary user** on a spare Android phone (~200–300 MB storage, zero risk to personal profile) OR a **single spare ARM64 device**.
- **Existing host AVD (`Medium_Phone_API_37.0`):** `x86_64`, ~`7.3 GiB` free RAM / `15.7 GiB` total, ~`64.8 GiB` free disk. Running Whytify there requires adding `x86_64-linux-android` compilation (~`1.5–2.5 GB` extra Cargo `target/` disk, zero system-image downloads).
- **Older API (26/29/31/33/35) & 16 KB runtime verification:** Each additional Android SDK system image requires ~`1.5–3.0 GB` disk + ~`2–4 GB` RAM to boot (only 1 at a time on a 16 GB host). An ARM64 16 KB emulator image or physical Pixel/16 KB device is needed for genuine 16 KB kernel testing.

## 14. Ordinary APK Readiness Recommendation

- **Preserve `R7.4D` ordinary Beta APK** (`2CF61EC6A71EE6A0E6555CDD5FB75738C0970DBEFDFD83D063F626F2FD78D1A7`, `20,291,494` B) — untouched, **not** installed over Phase 8.
- **Recommendation:** Do **NOT** spend further manual QA cycles on the older `R7.4D` ordinary Beta (it lacks Phase 8 `L02`/`L03`/`L04`/`D08`/`P8.4` security fixes and `R7.5` optimizations). After completing the unlocked Phase 8 checks and fixing the `D06` secondary callers + `zbus`/`zvariant` bump, cut a **single fresh ordinary Release Candidate APK** (without `-LifecycleDiagnostics`) and run the full ordinary smoke test on that artifact.

## 15. Device Integrity & Diagnostics

- Process continuity: `MAIN_PID=5841` unchanged across cold launch, navigation, bg→fg, and keyguard sleep; WebView sandboxed renderer `PID=5940`.
- `Service.dump()` summary (`service-dump-post.txt`): `eq=26 ew=26 ea=25 ed=0 ec=0 stale=0 doc_r=1 doc_b=1 ws_c=1 ws_cl=0 ws_e=0 pr_s=807 pr_ok=807 pr_e=0 pob=0 ev=75 ev_st=0 ev_pe=0 ipc=9 ipc_st=0`, `lock max_wait_us=691 max_hold_us=68153`, `tao send_s=817 send_ok=817 send_err=0 wake=817 q=0`, `failures:` empty.
  - Note: `pend_seq=26` (`pend_bytes=36`, `fg=0`) sat legitimately waiting for foreground `rAF` behind the engaged lock screen; `pend_seq=25` resolved cleanly as soon as the display woke.
- Errors/crashes: **`POST_ERR_LINES=0`**, **`POST_CRASH_LINES=0`** (no ANR, panic, or JNI failure).
- Tracked settings diff (`settings-pre.txt` vs `settings-final.txt`): **only `system/screen_brightness: 146 → 147`** (adaptive auto-brightness `mode=1`, untouched). All other 20 tracked settings exact match.
- Temp files cleaned on `/sdcard` (`rm -f /sdcard/p8_* /sdcard/0*.png`); lock-screen PNGs deleted locally; display left asleep (`keyevent 223`).
- Historical performance targets (`<10%` 90 Hz jank, `<100 MiB` settled WV PSS, true `WARM`, touch-to-present, DSP `<15%`) and intermittent freeze / BT silence natural-use monitoring remain **open**.

## 16. Remaining User-Assisted Checks (Quick Unlocked Pass)

1. Unlock `SM-A176B`, open **Search**, type `Hello` / `Yellow` / `This`, tap **`X`** clear, verify immediate clear & suggestions return.
2. Open **Settings → Storage → Backup** and dismiss (do **not** export/restore real data).
3. Test **SAF picker** open → cancel → reopen → Back (do **not** revoke grants).
4. Test **play/pause, next/prev, seek, notification tap → Now Playing, lock-screen controls**, and rapid track-switch artwork.
5. Check **Artist / Album** pages (and radio/podcast if used).
6. Test **Bluetooth headset** controls & audio when next paired.
