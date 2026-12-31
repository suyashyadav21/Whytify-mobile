# Phase 8.5C — Compatibility testing options (16 KiB & API 26–36)

Date: 2027-01-01 (Asia/Calcutta). Baseline: `0344ccf` on `r7-release-hardening`.  
Artifact: RC7 (`BC7B5B203AC82EBBD939FEBDC040429C0B1E2BF4FDBE8D80FF6B61A7B084666BC`). **Planning only — no accounts created, no billing enabled, no APKs uploaded, no emulators or phones touched.**

## 1. Current baseline & constraints

- **Laptop:** HP Victus, i7-12th gen, RTX 3050 Ti 4 GB, **16 GB RAM**, Windows 11. The local API 37 x86_64 emulator repeatedly failed app-independent health gates on this host (Phases 8.4B–8.4E) and is **retired from further testing**.
- **Physical devices already owned:**
  - **Samsung `SM-A176B`**: API 37, native `arm64-v8a`, `4096`-byte pages — RC7 **automated + 12/12 manual PASS**.
  - **Vivo `V2407`**: API 35, native `arm64-v8a`, `4096`-byte pages — previously verified RC6 cleanly; **RC7 not yet tested**.

## 2. Ranked cloud testing options (official sources, checked 2027-01-01)

### Rank 1 — Android Device Streaming (powered by Firebase) *(Recommended)*
- **Source:** `https://developer.android.com/studio/preview/android-device-streaming` (accessed 2027-01-01)
- **Type:** Real physical ARM64 devices (Google Pixel flagships, Samsung, Xiaomi, OPPO, OnePlus, vivo, etc.) in Google data centers / Partner Device Labs.
- **APK & ADB:** Installs ordinary APKs directly via **ADB over SSL** inside Android Studio — supports `adb shell getconf PAGE_SIZE`, `logcat`, screenshots, and interactive testing.
- **Free allowance & pricing:** Spark plan includes **30 no-cost minutes/month per Firebase project** (no billing required). Blaze plan bills per active minute beyond free quota.
- **Privacy & retention:** Google wipes user data and factory-resets devices after each session.
- **16 KiB note:** Supports real Pixel 8/8 Pro/8a (Android 15 QPR1+) and Pixel 9 series (Android 15 QPR2+), which include the official **“Boot with 16KB page size”** developer option — **verify `getconf PAGE_SIZE` = `16384` live**; do **not** assume Android 15+ defaults to 16 KiB.

### Rank 2 — AWS Device Farm *(Best backup for older APIs)*
- **Source:** `https://aws.amazon.com/device-farm/pricing/` (accessed 2027-01-01)
- **Type:** Real physical ARM64 Android devices across broad OEMs and historical API levels.
- **APK & ADB:** Executes ordinary APKs interactively in browser or via **Device Connect** (bridges remote device to local `adb`). Supports logcat, video, screenshots.
- **Free allowance & pricing:** One-time **1,000 free device minutes**, then **$0.17/device minute** (pay-as-you-go). Requires an AWS account + billing method on file.
- **16 KiB note:** Does not advertise guaranteed 16 KiB kernel devices — verify `getconf PAGE_SIZE` live if testing a Pixel 8/9.

### Rank 3 — Firebase Test Lab *(Avoid for new workflows)*
- **Source:** `https://firebase.google.com/docs/test-lab` (accessed 2027-01-01)
- **Status:** **Deprecated — scheduled for shutdown on September 30, 2027.** Google directs users to Android Device Streaming / Developer Device Platform.
- **Quotas (legacy):** Spark: 10 virtual + 5 physical runs/day; Blaze: 60 virtual + 30 physical min/day free, then $1/hr virtual / $5/hr physical. Automated instrumentation/Robo only (no interactive ADB shell for arbitrary `getconf PAGE_SIZE` checks).

## 3. 16 KiB runtime verification plan

Existing static ELF (`4/4` `PT_LOAD` `0x4000`) and `zipalign -c -P 16 4` checks already pass. Do not repeat them.

**Smallest reliable path:**
1. Use a physical **Pixel 8/9** (borrowed locally **or** via Android Device Streaming's free 30 min/month Spark tier) with Developer Options → **Boot with 16KB page size** enabled.
2. Confirm native ARM64 (`ro.product.cpu.abilist`) and **actual kernel page size**:
   ```text
   adb shell getconf PAGE_SIZE
   ```
   **Must return `16384`** (not `4096`).
3. Bounded checklist on RC7:
   - `adb install -r Whytify-Mobile-Phase8.4B-RC7.apk`
   - Cold launch (no crash / `UnsatisfiedLinkError` / linker error)
   - Confirm `lib/arm64-v8a/libmain.so` loads cleanly and JNI initializes
   - Local audio SAF grant + Media3 playback + seek + pause
   - Background (`HOME`) → foreground return
   - Capture `logcat` filtered for `linker`, `UnsatisfiedLinkError`, `SIGSEGV`, `SIGABRT`, `PAGE_SIZE`, `ANR`

*(Avoid downloading a 16 KiB x86_64 emulator image on this 16 GB laptop — x86_64 uses ARM64 translation, adds heavy host commit load, and does not prove native ARM64 16 KiB behavior.)*

## 4. Older Android compatibility strategy (API 26–36)

**Smallest representative matrix (3 tiers, zero emulators needed on laptop):**

| Tier | Target | Source | Key checks |
|---|---|---|---|
| **API 26–28** *(minSdk)* | 1 real older device via **Android Device Streaming** (free 30 min) or **AWS Device Farm** (1,000 free min) | Cloud physical | Install, cold launch, **SAF-only** local audio (no `READ_EXTERNAL_STORAGE`), Media3 playback, foreground service notification, backup/restore |
| **API 33–35** *(targetSdk)* | Existing **Vivo `V2407`** (API 35, `4 KiB`, subject to separate owner approval) | Owned physical | In-place RC7 install/smoke, `READ_MEDIA_AUDIO` + `POST_NOTIFICATIONS` grant/deny, `foregroundServiceType=mediaPlayback`, edge-to-edge light/dark contrast |
| **API 37** | **Samsung `SM-A176B`** (already **PASS** in Phase 8.5A) | Owned physical | Complete (do not repeat) |

**Explicitly untested APIs under this minimal matrix:** API 27–32, API 34, and API 36. A pass on one API in a tier does **not** prove every sibling API. Do **not** raise `minSdk` just to skip testing — raising `minSdk` from 26 to 29/33 would permanently drop Android 8–12 users without fixing any known defect.

## 5. Recommended execution sequence (all require owner approval)

1. **Free / owned:** Run a brief non-destructive RC7 smoke on **Vivo `V2407`** (API 35).
2. **Free cloud (30 min Spark):** Use **Android Device Streaming** (no billing) for:
   - **16 KiB ARM64** check (`getconf PAGE_SIZE` = `16384` on Pixel 8/9), then
   - **API 26–28** SAF-only + playback + notification smoke (if an API 26–28 device is available; otherwise AWS Device Farm free tier).
3. Once both pass, proceed directly to the owner decisions in [PHASE_8_5C_FINAL_OWNER_DECISIONS.md](PHASE_8_5C_FINAL_OWNER_DECISIONS.md) and cut **`v1.0.0`**.
