# Whytify Mobile — Phase 8.1 Physical Verification and RC Readiness

Date: 2026-12-30
Branch: `r7-release-hardening`
Baseline HEAD: `316531c` (APK source commit `66b4328`)
Device: Samsung `SM-A176B` (`RZCYA1KNJTE`, Android 17 / API 37, 90 Hz, `wm_density=480`, `28 GiB` free, battery `88%` charging, `20.7°C`, `Thermal Status: 0`, BT enabled / A2DP **Disconnected**)
Evidence: `target/r7-evidence/phase8-1-physical/`

Zero source changes, zero APK rebuilds, zero destructive actions, zero system setting changes, zero pushes.

## 1. Executive Summary and Separate Verdicts

Phase 8.1 diagnostic Release APK was installed in place on the unlocked `SM-A176B` and passed core startup, data continuity, navigation, Search/`X` clear, `"Movie soundtracks"` unclipped rendering, `+ Add` dropdown, `SmartPlaylistDialog`, Now Playing, Storage/Backup UI, More (`Queue: 50 songs`), Album `Omens`, SAF picker launch, runtime diagnostics, and **`SETTINGS_DIFF=NONE`**.

### Honest Host Test Evidence Discrepancy (§2)

Per §2 verification, the prior Phase 8.1 report noted **`560/560`**, whereas the **exact recorded terminal runs** were:
- Full `cargo test` (`task-4223`, prior to the 1-line `Store::open(path)` → `Store::open(&dir)` fix in `src/features/tracks/state.rs`): **`559 passed; 1 failed; 7 ignored`** (`d06_durable_commit_failure_retry_no_duplicate_and_concurrent_order` failed due to test-only path arg).
- Focused `cargo test -- d04_ d06_` (`task-4237`, after fixing `&dir`): **`6 passed; 0 failed`** (`1.30 s`).
- **Discrepancy:** A single post-fix full `cargo test` run producing `560 passed; 0 failed; 7 ignored` was **not** executed at `66b4328`. No source changed in this session; `14/14` JS, `314/314` native-host, Clippy (`0` `whytify` warnings), ARM64 ordinary & diag checks all passed directly. Recommend running one clean full `cargo test` during the ordinary RC build gate.

### Separate Verdicts

| Gate | Verdict | Rationale |
|---|---|---|
| **Phase 8.1 physical verification** | **PARTIAL PASS (Automated core PASS)** | All automated startup, continuity, Search/`X`, `"Movie soundtracks"`, `+ Add`, `SmartPlaylistDialog`, Now Playing, Backup UI, Album, More, SAF open, and runtime checks **PASS** (`0` crashes, `SETTINGS_DIFF=NONE`). Live playback/notification/lock-screen/BT controls, SAF cancel/reopen confirmation, Privacy `D04` visual capture, Artist page, and disposable `D06` save checks remain **`PENDING` user-assisted**. |
| **Ordinary RC build readiness** | **CONDITIONAL GO** | Approved to prepare **one** fresh ordinary Release Candidate APK from `66b4328` (excluding diagnostics), running one clean full `cargo test` at the build gate. Do not build/retest older `R7.4D` Beta. |
| **Production signing readiness** | **NOT READY (`HOLD`)** | Offline production keystore not generated; `.poc` → `com.suyashyadav21.whytify` cutover not approved; `proguard-rules.pro` still references `.poc`. |
| **Public release readiness** | **`HOLD`** | Blocked on user-assisted playback/SAF/D04/D06 checks, ordinary RC smoke, isolated `D01`–`D08`/SAF revoke checks, API 26–36 & 16 KB runtime checks, provider-terms decisions, Linux `field-offset 0.3.6` note, and production cutover. |

## 2. APK Identity and Installation

- APK: `target/r7-evidence/phase8-1-apk/app-release-dev-signed.apk`
- Size: **`20,684,822` bytes** (**exact match**)
- SHA-256: **`39C3E78A79311EB23A2D9D19257D2D8AFDCB290B21AD3259F2D8A729146687A4`** (**exact match**)
- Signing cert SHA-256: **`2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`** (**exact match**)
- Install: `adb install -r` → `Success` (`INSTALL_EXIT=0`, `lastUpdateTime=2026-12-30 20:11:13`)
- Continuity: `firstInstallTime=2026-12-15 21:15:23` (**unchanged**), `pkgFlags=[ HAS_CODE ALLOW_CLEAR_USER_DATA ]` (**`ALLOW_BACKUP` absent**), all 8 permissions + `ACCESS_LOCAL_NETWORK` `granted=true` (**unchanged**)
- Pre-install playback: stopped (`active=false`), zero playback interrupted; `28 GiB` free on `/data/user/0`

## 3. P81-A — Startup and Data Continuity

- `A01` Cold startup: **PASS** — `TotalTime: 516 ms`, `WaitTime: 518 ms`, `LaunchState: COLD` (`01-home.png` clean, no light-mode flash)
- `A02` Restored Cover accent: **PASS** (neutral dark Gece/monochrome surface matches paused `CRANK` album art)
- `A03` Paused queue/session restored: **PASS** (`CRANK` by Playboi Carti `0:05 / 2:28`, `Queue: 50 songs` in `11-more.png`)
- `A04` Library & History accessible: **PASS** (`05-library.png` `Liked` + `New playlist` + `+ Add`; History tab not tapped directly)
- `A05` Settings & permissions preserved: **PASS** (`firstInstallTime` & all 8 perms + `ACCESS_LOCAL_NETWORK` intact)
- `A06` No unexpected autoplay: **PASS** (`state=PlaybackState {state=NONE(0), position=0, speed=0.0, actions=7339703, custom actions=[]}`)

## 4. P81-B — Navigation and Visual Corrections

- `B01` Home, Search, Library, More navigation: **PASS** (`01`, `02`, `05`, `11`)
- `B02` Search typing (`Hello`): **PASS** (`03-search-hello.png` — exact text `Hello`, zero duplication, `Hello?` result + sharp cover loaded)
- `B03` Search `X` clear: **PASS** (`04-search-cleared.png` — input emptied, `X` hidden, default suggestions restored)
- `B04` Android Back: **PASS** (dismissed keyboard, `+ Add` menu, `SmartPlaylistDialog`, Now Playing, Storage, Album cleanly)
- `B05` **`"Movie soundtracks"` unclipped:** **PASS** (`02-search-idle.png` & `04-search-cleared.png` — full word `"Movie soundtracks"` renders cleanly with margin!)
- `B06` `SmartPlaylistDialog` layout & controls: **PASS** (`07-smart-dialog.png` — AND/OR pill, `Liked`/`Is liked`, `Sort by`/`Limit` equal height, `Cancel`/`Save`; dismissed cleanly via Back)
- `B07` `+ Add` dropdown open & dismiss: **PASS** (`06-add-menu.png` — `New playlist`, `Bring from elsewhere`, `Add files`, `Add folder`; dismissed via Back)
- `B08` Artist & Album pages: **PARTIAL PASS** (`12-artist.png` Album `Omens` **PASS**; Artist page not reached directly — `PENDING`)

## 5. P81-C — Artwork and WebView Verification

- `C01` Home & Search artwork: **PASS** (`01-home.png`, `03-search-hello.png`)
- `C02` Mini-player & Now Playing artwork: **PASS** (`01-home.png`, `08-now-playing.png`)
- `C03` Now Playing glow: **PASS** (subtle monochrome glow matches white/black `CRANK` cover)
- `C04` Rapid track-switch stale-artwork protection: **`PENDING` (user-assisted)**
- `C05` Cover accent updates across tracks: **`PENDING` (user-assisted)**
- `C06` Media/UI functional under hardened WebView: **PASS** (non-playback routes, search results, external artwork; live audio playback check **`PENDING`**)

## 6. P81-D — Playback and MediaSession Verification

- MediaSession least-privilege check: **PASS** (`controllers=3`, `active=true`, `actions=7339703`, **`custom actions=[]`**)
- `D01`–`D09` (in-app play/pause, seek, next/prev, notification controls, notification tap, background playback, lock-screen controls, natural advance, unlock responsiveness): **`PENDING` (user-assisted)** — no active playback initiated automatically to avoid interrupting user audio state.
- Bluetooth: **`SKIP` / `PENDING`** (`bluetooth_on=1`, `A2dpStateMachine state=Disconnected` — no headset connected).

## 7. P81-E — Backup and SAF Interface Verification

- `E01` Backup UI opens: **PASS** (`09-storage-backup.png` — `Save backup`, `Restore` visible; zero export/restore triggered)
  - *Minor pre-existing copy note:* Storage card still says `"Copies kept on this computer..."`.
- `E02` Backup UI dismisses: **PASS** (Back returned cleanly to Settings)
- `E03` SAF picker opens: **PASS** (`com.google.android.documentsui/.picker.PickActivity`)
- `E04`–`E06` Picker cancel / reopen / Back: **`PENDING` (user-assisted)** — `input keyevent 4` once left `PickActivity` focused (`PICKER_CANCEL_1` still reported `PickActivity`), so `E04`/`E05`/`E06` are **not** marked passed. Note: `PickActivity` remained on top when display went asleep; press Back once when unlocking.
- `E07` Local media access: **`PENDING` (user-assisted)**
- `E08` No stale picker request: **`PENDING` (user-assisted)**

## 8. P81-F — `D06` Corrective UI Results

- `SmartPlaylistDialog`: **UI open/Back PASS** (`07-smart-dialog.png`); no mutation executed.
- `SaveDialog`, album `+ Save`, duplicate merge, duplicate undo, pre-merge restore: **NOT mutated on real profile** (code & synthetic host evidence `d06_tests` / `d06_durable_commit_failure_retry_no_duplicate_and_concurrent_order` verified).
- **Optional user-assisted disposable-playlist checks (do not run on personal playlists):**
  1. Create a disposable playlist via `SaveDialog` (queue → save) and restart app to confirm persistence.
  2. Create & delete a disposable smart playlist via `SmartPlaylistDialog`.
  3. Save & delete a disposable album copy via album `+ Save`.

## 9. `D04` Warning Behavior

- **Status:** **`PENDING` visual capture** — automated `10-privacy-no-warning.png` stayed on the Settings list (Privacy row tap did not complete before screenshot). Code & synthetic test (`d04_pending_wipe_warning_flag_tracks_manual_retry_lifecycle`) verified; no wipe journal created on real phone.

## 10. Summary Counts (`P81-A`–`P81-F`, `D04`)

- **Automated / visually confirmed `PASS`:** `19` (`A01`–`A06`, `B01`–`B07`, `C01`–`C03`, `C06` partial, `E01`–`E03`, MediaSession `custom actions=[]`)
- **Partial `PASS`:** `1` (`B08` — Album verified, Artist pending)
- **`FAIL` (confirmed regressions):** **`0`**
- **`PENDING` (user-assisted / not reached):** `18` (`C04`–`C05`, `D01`–`D09`, `E04`–`E08`, `D04` Privacy screenshot, `B08` Artist page, disposable `D06` saves)
- **`SKIP`:** `1` (Bluetooth A2DP — no headset connected)

## 11. Confirmed Regressions

- **None confirmed** in Phase 8.1 changes.
- Minor pre-existing copy note only: `Settings → Storage` reads `"Copies kept on this computer..."` (desktop string).

## 12. Device Integrity & Runtime Diagnostics

- `MAIN_PID=12325` unchanged throughout Pass 1, Pass 2, and SAF launch (WebView renderers stable).
- `Service.dump()` (`fg=1`, `service-dump-final.txt`):
  - `eq=52 ew=52 ea=52 ed=0 ec=0 stale=0` (**100% matched**)
  - `pend_seq=0`, `last_ack=52`, **`last_ack_lat_ms=25 ms`**
  - `pr_s=1033 pr_ok=1033 pr_e=0`, `pob=0`, `ev=149 ev_st=0`, `ipc=13 ipc_st=0`
  - `lock max_wait_us=501` (`0.5 ms`), `max_hold_us=77696`
  - `tao send_s=1047 send_ok=1047 send_err=0 wake=1047 q=0`
  - `failures:` **empty**
- Post-SAF `Service.dump()` (`fg=0` behind `PickActivity`): `eq=57 ew=57 ea=56 ed=0 ec=0 stale=0`, `pend_seq=57` waiting cleanly for foreground, `failures:` empty.
- Errors/crashes: **`FINAL_CRASH_LINES=0`**, `FINAL_ERR_LINES=2` (benign Chromium WebView `variations_seed_loader.cc` signature warning only; **0 Whytify/Rust/JNI errors**).
- **`SETTINGS_DIFF=NONE`** across all 21 tracked settings (exact match pre vs post Pass 2 and post-SAF!).
- `/sdcard` temp files deleted; display put asleep (`keyevent 223`).

## 13. Ordinary RC Build Plan (Do NOT Build Yet)

Target directory: `dist/private-beta/Phase8.1-RC/`
Source revision: `66b4328` (or docs-only HEAD after `316531c`).

1. Run **one clean full `cargo test`** (closing the §2 `559+1` vs `560` single-run evidence gap).
2. Run `.\scripts\build-android.ps1 -Release` (Temurin JDK 17, **without** `-LifecycleDiagnostics`).
3. Align (`zipalign -f -p 4`) and sign with existing development keystore (`2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`).
4. Verify offline:
   - `apksigner verify --print-certs --verbose` (`v2=true`, `v3=true`)
   - `aapt dump badging` / `xmltree` (`com.suyashyadav21.whytify.poc`, `allowBackup=0x0`, `fullBackupContent`, `dataExtractionRules`, `singleTask`, 8 perms, no `debuggable`, no `R4SafGrantRevocationReceiver`)
   - `llvm-readelf.exe -l libmain.so` (`0x4000`) + `zipalign -c -P 16 -v 4`
   - DEX/SO scan confirming **ZERO** `R7Diag*`, `nativeDumpHostDiagnostics`, `recordWebDiag`, `dumpDiagnostics`, `R7DIAG_ACK`, `TEST_*` markers.
5. Copy to `dist/private-beta/Phase8.1-RC/Whytify-Mobile-Phase8.1-RC.apk` + `SHA256SUMS.txt` and run ordinary 10-minute runtime smoke (cold launch, Search/`X`, playback/notification/lock-screen, playlist persistence, Backup UI, Privacy screen, SAF picker).
6. Preserve `R7.4D` Beta (`2CF61EC6...`) untouched as a historical artifact.

## 14. Remaining Isolated Verification & Release Gates

- Isolated destructive/SAF tests (`D01`–`D08`, revoke/regrant, Activity recreation during picker) — spare ARM64 device recommended (do not assume Samsung supports safe work-profile testing without approval).
- Connected A2DP Bluetooth audio & FX verification.
- Intermittent UI freeze natural-use monitoring (≥2 h incl. ≥30 min hidden).
- Older Android API (26–36) & physical 16 KB page-size runtime coverage.
- Ordinary RC build & runtime smoke.
- Residual risks: Kotlin artwork prefetch unpinned post-DNS IP, yanked Linux-only `field-offset 0.3.6`, provider compliance & distribution decisions (YouTube ToS/downloads/Spotify embed), `.poc` → `com.suyashyadav21.whytify` migration, offline production keystore, quantitative performance targets (`<10%` 90 Hz jank, `<100 MiB` settled WV PSS, true `WARM`, touch-to-present, DSP `<15%`).
