# Phase 8.5B — Release blockers and consolidated acceptance

Date: 2027-01-01 (Asia/Calcutta). Baseline: `df34063` on `r7-release-hardening`.  
Accepted dev RC: **RC7** (`BC7B5B203AC82EBBD939FEBDC040429C0B1E2BF4FDBE8D80FF6B61A7B084666BC`). **Feature set frozen.**

## 1. Consolidated acceptance summary

- **Host gate (Phase 8.4B):** **PASS** — `568 passed, 0 failed, 7 ignored`, `fmt`, Clippy (`0` `whytify` warnings), DOM `20/20`, native-host `314/314`.
- **RC7 build & APK integrity (Phase 8.4B):** **PASS** — `0/15` forbidden markers, `11/11` retained, `allowBackup=false`, `4/4` ELF `0x4000`, `zipalign -c -P 16 4` PASS, `v2`/`v3` signed.
- **Data protection D01–D08 (Phase 8.4B):** **PASS (major runtime checks)** — 11 malformed backup rejections, v2 round-trip, wipe/foreign-file preservation, duplicate merge undo, SAF revoke/regrant, permission denial, picker lifecycle. (`D04` interrupted wipe, `D06` durable write retry, `D08` stale callback remain **`HOST-ONLY PASS`**.)
- **Fresh-install Home visual acceptance (Phase 8.4B):** **PASS** (owner-accepted).
- **Native ARM64 automated acceptance on `SM-A176B` (Phase 8.5A):** **PASS** — in-place RC5→RC7 upgrade preserved all data (`155` history, `2` downloaded likes, `5`-song queue, local files, `firstInstallTime`), cold `284 ms`, HOT `104 ms`, Media3 FG/BG/next/prev/pause PASS, no autoplay, **`FINAL_ERROR_HITS=0`**, sparse WebView accessibility dump resolved as publication timing.
- **Native ARM64 owner manual acceptance on `SM-A176B` (Phase 8.5A):** **12/12 PASS** (Home, artist cards, Song mixes, Bluetooth audio, Now Playing artwork, same/different-cover transitions, Kağıt light theme, lock/unlock, playback responsiveness, import dialogs, reduced motion).
- **Security & dependency audit (Phase 8.5B):** **PASS for Android ARM64** (`advisories ok, bans ok, licenses ok, sources ok`). One Linux-only yanked crate (`field-offset 0.3.6`) noted.

## 2. Prioritized release status

### Confirmed release-blocking application defects
- **None.** Zero confirmed Whytify lifecycle, Rust, JNI, Media3, security, or data-loss defects remain open.
- **Corrective APK needed?** **No.** Do not cut an RC8 for speculative fixes. Only cut `v1.0.0` once ready for the production signing and package ID cutover.

### Unverified mandatory requirements (block **public** release)
1. **16 KiB kernel runtime execution** — RC7 ELF and ZIP alignment pass, but neither `SM-A176B` nor `vivo V2407` runs a 16 KiB kernel.
2. **Android API 26–36 runtime coverage** — minimum SDK (API 26–28) and API 33–35 runtime permission/FGS checks remain unverified on RC7 (API 35 was verified on RC6 only).
3. **Production signing keystore & package ID cutover** — `com.suyashyadav21.whytify.poc` (`CN=Android Debug`) → `com.suyashyadav21.whytify` (offline production keystore).
4. **Final owner approval of privacy notice** — finalize effective date & wording in `docs/PRIVACY_NOTICE_DRAFT.md`.

### Non-blocking limitations
- API 37 x86_64 emulator instability on the 16 GB host (infrastructure issue, not a Whytify defect; closed in Phase 8.4E).
- `field-offset 0.3.6` yanked Linux-only desktop crate (absent on Android ARM64).
- `D04` interrupted wipe, `D06` failed durable write retry, `D08` stale picker callback remain `HOST-ONLY PASS` (ordinary APK lacks fault-injection hooks).
- Expired stale-cache discovery banner Retry was not forced during personal-device testing.
- `On this device` tab clips to `On` initially at 360/411 dp until scrolled horizontally (full label visible after swipe).

### Optional improvements (post-1.0.0)
- Auto-scroll the selected `On this device` tab into view immediately on initial selection.
- Update `field-offset` during a routine desktop dependency refresh.
- Refresh `cargo-deny` ignore list warnings for unused Android-excluded Linux advisories.

### Required owner decisions
1. Approve **final privacy notice** text and effective date.
2. Decide how to capture **16 KiB runtime** and **API 26–35** evidence (spare devices vs cloud test lab).
3. Confirm **`v1.0.0` / `versionCode = 1`** and perform offline **production keystore creation** when ready for cutover.

## 3. Verdict

- **Private tester evaluation (dev-signed RC7):** **GO** (feature set frozen).
- **Public release (`v1.0.0`):** **HOLD** until the 4 mandatory gates above are closed.
