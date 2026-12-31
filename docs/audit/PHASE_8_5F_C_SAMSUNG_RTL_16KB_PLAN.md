# Phase 8.5F-C — Samsung Remote Test Lab (16 KiB ARM64) plan

Date: 2027-01-01 (Asia/Calcutta). Baseline: `9cdd5d9` on `r7-release-hardening`.  
Artifact: **RC8** (`dist/private-beta/Phase8.5E-RC8/Whytify-Mobile-Phase8.5E-RC8.apk`, SHA-256 `825A54554910A9362F174D67FBB2171A1E2527EED160B8F00A4BFF508EE6D257`).  
**Planning only — zero accounts created, zero devices reserved, zero credits spent, zero source changes.**

## 1. Samsung Remote Test Lab (RTL) overview

Official sources (checked 2027-01-01):
- `https://developer.android.com/guide/practices/page-sizes` (lists Samsung Remote Test Lab for 16 KB compatibility testing)
- `https://developer.samsung.com/remote-test-lab`

- **Account & cost:** **100% free** with a **Samsung Developer account** (standard Samsung Account sign-in; no billing/credit card required).
- **Free credits:** **20 free daily credits** (renewed daily; typically **1 credit per 15-minute slot**).
- **16 KiB devices:** Samsung RTL provides **dedicated 16 KB page-size Galaxy environments** on real **native ARM64** hardware (availability and exact Galaxy S/Z model + Android 15/16 OS labels rotate live in the RTL catalog — check the **16 KB** filter/label inside the portal before reserving).
- **Remote ADB (RDB):** supported via **Remote Debug Bridge** (`adb connect localhost:XXXXX` after enabling RDB in the web client toolbar).
- **APK & fixture transfer:** supports both `adb -s localhost:XXXXX install -r` / `adb push` (via RDB) and browser drag-and-drop install.
- **Logs & screenshots:** full `adb logcat` and `adb shell screencap` (plus web-client screenshot tool).
- **Reservation & release:** choose reservation duration (15-min increments) before starting. Always run `adb disconnect localhost:XXXXX` and click **Return / Release** in the RTL client to free the device and conserve daily credits.
- **Verification of native 16 KiB (no compat fallback):**
  - Run `adb -s localhost:XXXXX shell getconf PAGE_SIZE` → **must return `16384`**.
  - Check `adb -s localhost:XXXXX shell getprop ro.product.cpu.abilist` → **must include `arm64-v8a`**.
  - Check `logcat` for `compatibility mode` / `page-size compat` / `linker` warnings while loading `lib/arm64-v8a/libmain.so`.

## 2. Step-by-step owner instructions to connect (Recommended first step)

1. Go to `https://developer.samsung.com/remote-test-lab` (Google Chrome recommended) and sign in with a **Samsung Developer account**.
2. Filter/browse **Galaxy Mobile** for a **16 KB page-size** tagged device (Android 15 or 16, **native ARM64**).
3. Reserve a **30-minute** slot (2 free credits — plenty for full verification + buffer). Click **Start**.
4. In the browser client menu, open **Remote Debug Bridge (RDB)** → click **Connect** (install the small RDB helper only if prompted) and copy the `localhost:XXXXX` address shown.
5. In PowerShell, run:
   ```powershell
   adb connect localhost:XXXXX
   adb devices -l
   ```
   Accept the USB/Remote Debugging prompt on the remote Galaxy screen if shown.
6. Reply here with **"RTL connected, serial `localhost:XXXXX`"** (confirming **not** to touch your personal `RZCYA1KNJTE`).
7. When finished: run `adb disconnect localhost:XXXXX` and click **Return / Release** in the RTL web client.

## 3. RC8 verification checklist on Samsung RTL (reuses `run-rc8-cloud-test.ps1`)

Use the unchanged RC8 runner (`target/r7-evidence/phase8-5f-b-cloud/run-rc8-cloud-test.ps1 -Session page16k_arm64 -Serial localhost:XXXXX`), covering:
- Native `arm64-v8a` ABI and **`getconf PAGE_SIZE` = `16384`**.
- APK install (`adb install -r`) and `lib/arm64-v8a/libmain.so` load with **no** page-size compatibility fallback warnings.
- Cold launch without autoplay (`NONE(0)`, speed `0.0`).
- UI rendering & bottom nav inset check (both portrait and landscape / display cutout if supported).
- Activity recreation (`am` / rotation if safe).
- SAF access to synthetic `rc8-tagged-tone-1.flac`.
- Explicit active playback (`PLAYING(3)` advancing position), background playback, `HOT` return, pause.
- Zero linker, JNI, `UnsatisfiedLinkError`, `SIGSEGV`, `SIGABRT`, or ANR errors.

## 4. Corrections to prior investigation claims

- **Documented facts vs assumptions:** Official Android docs confirm *Boot with 16KB page size* exists on **Pixel 8 series** (Android 15 QPR1+) and **Pixel 9/9 Pro/9 Pro XL** (Android 15 QPR2+), and that switching requires a reboot. Whether a specific **cloud-streamed** Pixel allows unlocking/rebooting or defaults to `4096` vs `16384` must be verified **live per device model** — do not assume every streamed Pixel uses `4096` without direct evidence. *(In Phase 8.5D, only the tested **Pixel 9 API 36** session was directly observed at `PAGE_SIZE=4096`.)*
- **Simulated vs native ARM64 16 KiB:** Official x86_64 16 KiB emulator images simulate 16 KiB alignment under x86_64 ARM translation and do **not** equal genuine **native ARM64** 16 KiB hardware execution. Samsung RTL dedicated 16 KB Galaxy environments provide genuine native ARM64 execution.

## 5. Remaining Firebase item

- **Fujitsu `F-01L` (API 27) active/background playback** stays prepared in `run-rc8-cloud-test.ps1 -Session fujitsu_api27`. Do **not** start another Firebase reservation until you confirm remaining Spark minutes in Android Studio (`whytify-testing`).
