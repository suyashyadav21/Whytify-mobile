# Whytify Mobile — Phase 8.1 Ordinary RC Runtime Acceptance

Date: 2026-12-30
Branch: `r7-release-hardening`
Baseline HEAD: `74d95e9` (application source `66b4328`)
Device: Samsung `SM-A176B` (`RZCYA1KNJTE`, Android 17 / API 37, 90 Hz, `wm_density=480`, `28 GiB` free, unlocked)
Evidence: `target/r7-evidence/phase8-1-ordinary-runtime/`

Zero source changes, zero APK rebuilds, zero destructive actions, zero system setting changes, zero pushes. Phone left **awake on Home** for owner manual acceptance.

## 1. Executive Summary and Seven Separate Verdicts

> **Owner manual regression recorded (2026-12-30):** **Now Playing ambient artwork = `FAIL`** (`Mist` — EsDeeKid rendered flat dark vs Reference A `Cali Man` blurred silhouette glow; earlier `07-now-playing.png` for `CRANK` was also flat dark). Five additional mobile UI defects (`RC3-UI01`–`UI05`) were subsequently reported by the owner and consolidated with the RC2 artwork fix into **`Phase8.1-RC3`** (`e490b9a`, `087367B5...965`, offline-verified, physical `PENDING`). See [PHASE_8_1_RC_NOW_PLAYING_AMBIENT_REGRESSION.md](PHASE_8_1_RC_NOW_PLAYING_AMBIENT_REGRESSION.md) and [PHASE_8_1_RC3_MOBILE_UI_CORRECTIVE_BATCH.md](PHASE_8_1_RC3_MOBILE_UI_CORRECTIVE_BATCH.md).

| Gate | Verdict | Rationale |
|---|---|---|
| **Ordinary RC installation** | **`PASS`** | Exact RC APK installed in place (`adb install -r`); `DEVICE_BASE_SIZE=20656150`, `firstInstallTime` & 8 perms + `ACCESS_LOCAL_NETWORK` intact, `ALLOW_BACKUP` absent, `HAS_DIAG_DUMP=False`. |
| **Automated runtime smoke test** | **`PASS`** *(note: `07` ambient check superseded by owner `FAIL`)* | Cold `534 ms`, no autoplay (`state=NONE(0)`, `custom actions=[]`), Home, `"Movie soundtracks"` unclipped, Search `Hello` + `X`, `SmartPlaylistDialog`, More (`Queue: 50 songs`), Storage/Backup UI, **Privacy (no false `D04` warning!)**, `0` crashes/ANRs/JNI errors, `SETTINGS_DIFF=NONE`. |
| **Manual runtime acceptance** | **`FAIL` (Now Playing ambient artwork) / others `PENDING`** | Owner reported `Mist` flat dark background regression; fixed in `Phase8.1-RC2` (`42fb598`). |
| **Private tester distribution** | **`GO`** | Private dev-signed ARM64 evaluation package complete with `SHA256SUMS.txt` & honest companion docs. |
| **Isolated verification readiness** | **READY (awaiting approval)** | 4-option comparison complete (§7); spare ARM64 device recommended. No environment provisioned. |
| **Production signing readiness** | **NOT READY (`HOLD`)** | Offline production keystore not generated; `.poc` → `com.suyashyadav21.whytify` cutover not approved. |
| **Public release readiness** | **`HOLD`** | Blocked on manual RC acceptance, isolated `D01`–`D08`/SAF checks, API 26–36 & 16 KB runtime checks, provider compliance decisions, and production cutover. |

## 2. Exact APK Identity

- Path: `dist/private-beta/Phase8.1-RC/Whytify-Mobile-Phase8.1-RC.apk`
- Size: **`20,656,150` bytes** (on-device `base.apk`: **`20,656,150` bytes** exact match)
- SHA-256: **`26823962D3CB62D4E8FD11FA043695683122909DF12887C09448409630D5D69B`**
- Signing cert SHA-256: **`2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`**
- Prior host/offline evidence retained: single clean `cargo test` **`560/0/7 ignored`**, 3 `RUSTSEC` CVEs resolved, Linux-only yanked `field-offset 0.3.6` caveat, `0/15` diag/test markers, Release lint PASS, `v2`/`v3` signing, `16 KB` `0x4000` + `zipalign -c -P 16 -v 4` OK-compressed.

## 3. Installation & Data Continuity

- `adb install -r`: `Success` (`INSTALL_EXIT=0`, `lastUpdateTime=2026-12-30 20:34:10`)
- `firstInstallTime=2026-12-15 21:15:23` (**unchanged**)
- `pkgFlags=[ HAS_CODE ALLOW_CLEAR_USER_DATA ]` (**`ALLOW_BACKUP` absent**)
- All 8 permissions + `ACCESS_LOCAL_NETWORK`: `granted=true` (**unchanged**)
- Ordinary-build check: `HAS_DIAG_DUMP=False` (no `Whytify Host Diagnostics` / `R7DIAG` / `diag_summary` in `Service.dump()`)

## 4. Automated Smoke-Test Results

- Cold startup: **`TotalTime: 534 ms`**, `WaitTime: 543 ms`, `LaunchState: COLD` (`01-home.png` clean)
- No autoplay: `state=PlaybackState {state=NONE(0), position=0, speed=0.0, actions=7339703, custom actions=[]}`
- Restored session & Cover accent: `CRANK` paused (`0:05 / 2:28`), `Queue: 50 songs` (`08-more.png`), monochrome/Gece accent
- Navigation: Home (`01`), Search (`02`), Library (`05`), More (`08`), Settings, Android Back — **PASS**
- Search `Hello` & `X` clear (`03`, `04`): exact text, zero duplication, `Hello?` loaded, `X` cleared & restored suggestions — **PASS**
- `"Movie soundtracks"` tile (`02`, `04`): unclipped — **PASS**
- `SmartPlaylistDialog` open & Back (`06`): clean layout, no mutation — **PASS**
- Now Playing (`07`): sharp artwork, aligned seek — **ambient artwork glow `FAIL`** (owner confirmed `Mist` flat dark; `07` `CRANK` also flat dark — fixed in `Phase8.1-RC2` `42fb598`)
- Storage & Backup UI (`09`): `Save backup` / `Restore` visible (no export/restore triggered) — **PASS**
- Privacy (`11-privacy-real.png`): green **`No data is sent`** + endpoint list; **no false interrupted-wipe warning banner (`D04` clean!)** — **PASS**
- Runtime integrity: `MAIN_PID=22378` unchanged, **`FINAL_CRASH_LINES=0`**, `FINAL_ERR_LINES=2` (benign Chromium WebView `variations_seed_loader.cc` signature warning only; **0 Whytify/Rust/JNI errors**)
- Device settings integrity: **`SETTINGS_DIFF=NONE`** across all 21 tracked settings.
- Minor pre-existing copy note (non-regression): Storage and Privacy still say `"this computer"` (desktop string).
- Confirmed regressions: **None**.

## 5. User-Assisted Manual Checklist (`PENDING` Owner Input)

- **A. Playback:** Play/pause · Seek forward/backward · Next/previous · Notification controls · Notification tap → Now Playing · Background playback · Lock-screen controls · Natural track advance · Unlock responsiveness.
- **B. Artwork & navigation:** Rapid track switching · Artwork & Cover accent updates · Now Playing ambient glow · Artist & album pages.
- **C. SAF:** Open file picker · Cancel · Reopen · Dismiss with Android Back · Local media playback (if available).
- **D. Durable persistence (disposable only):** Create disposable smart playlist · Edit & save it · Create disposable playlist via album/save action · Close & reopen Whytify · Confirm persistence. *(Does not prove disk-failure recovery; host tests cover that.)*
- **E. Bluetooth (if headset paired):** Audible playback · Track transitions · Headset media controls.

## 6. Private Tester Package Check (`dist/private-beta/Phase8.1-RC/`, gitignored)

Verified present and intact: `Whytify-Mobile-Phase8.1-RC.apk` (`20,656,150` B), `Whytify-Mobile-Phase8.1-RC.apk.idsig` (`169,347` B), `SHA256SUMS.txt`, `README-TESTERS.md`, `KNOWN-ISSUES.md`, `BUG-REPORT-TEMPLATE.md`. Clearly labeled development-signed, ARM64-only, non-public, API 26–36 unverified, known limitations & provider restrictions documented. Not uploaded or published.

## 7. Isolated Verification Options & Recommendation

| Option | Isolation & Data Risk | Storage / RAM / Build | `D01`–`D08` / SAF / Recreate | API 26–36 / 16 KB |
|---|---|---|---|---|
| **1. Spare ARM64 Android device** *(Recommended)* | **Strongest** — zero risk to personal phone | ~200–300 MB app; zero extra builds | Full (`D01`–`D08`, SAF revoke w/ Debug helper, recreate) | Depends on spare device OS |
| 2. Secondary user / work profile on `SM-A176B` | Strong OS sandbox; **moderate** risk if OEM hides/restricts profile controls (unverified on Samsung) | ~300 MB; zero extra builds | Good (`D01`–`D08`, SAF, recreate) | API 37 only (no 16 KB) |
| 3. Existing `x86_64` AVD (`Medium_Phone_API_37.0`) | High isolation; zero risk to phone | ~1.5–2.5 GB extra `target/` (`x86_64-linux-android` build needed); ~2–4 GB RAM (`7.3 GiB` free) | Good (synthetic media only) | API 37 only; extra images ~1.5–3 GB each |
| 4. Dedicated isolated app ID on `SM-A176B` | App-sandbox isolated; shares device storage/SAF picker | ~1.5 GB extra build; code changes for temp ID | Good, but risks human confusion with personal `.poc` app | API 37 only |

**Recommendation:** Use a **spare ARM64 Android device** if available (zero extra builds, zero risk to personal profile); otherwise approve option 3 (`x86_64-linux-android` on existing AVD) before provisioning anything.

## 8. Remaining Release Gates

Manual ordinary RC acceptance · Isolated `D01`–`D08` verification · Backup round-trip · Interrupted wipe recovery · Durable write-failure recovery · SAF revoke/regrant · Picker Activity recreation · Bluetooth silence monitoring · Intermittent freeze monitoring · Older Android API (26–36) runtime coverage · Physical 16 KB runtime check · Kotlin artwork DNS-IP pinning residual risk · Linux-only yanked `field-offset 0.3.6` · Quantitative perf targets (`<10%` 90 Hz jank, `<100 MiB` settled WV PSS, true `WARM`, touch-to-present, DSP `<15%`) · Provider compliance & distribution decisions · Production package migration (`.poc` → `com.suyashyadav21.whytify`) · Offline production keystore · Final production APK verification.
