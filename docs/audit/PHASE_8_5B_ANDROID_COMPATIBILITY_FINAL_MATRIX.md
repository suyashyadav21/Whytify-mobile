# Phase 8.5B — Android compatibility final matrix (API 26–37)

Date: 2027-01-01 (Asia/Calcutta). Artifact: RC7 (`minSdk=26`, `targetSdk=35`, `compileSdk=35`, `arm64-v8a`).

**Legend:** `Static` = source/manifest inspection · `Compile` = built with `compileSdk=35` / `minSdk=26` · `Emulator` = API 37 x86_64 emulator (ARM64 translation, 4 KiB) · `Physical` = real ARM64 hardware · `Unverified` = no runtime test yet.

## 1. API 26–37 matrix

| API range | Android | Key guards & behaviors | Status |
|---|---|---|---|
| **API 26–28** | 8.0–9.0 | SAF-only local audio (no `READ_EXTERNAL_STORAGE`); no `MediaStore` relative path (`SDK_INT >= 29` guard); `fullBackupContent` (`backup_rules.xml`); `POST_NOTIFICATIONS` not needed; foreground service required for Media3 | `F-01L` (API 27, 320 dp): RC7 install/launch/SAF fd **PARTIAL** *(active/BG playback & RC8/RC9 checks **DEFERRED / NOT VERIFIED** — Firebase Spark quota exhausted)*; **API 26 & API 28: Unverified runtime** |
| **API 29** | 10 | Scoped storage active; `LocalLibraryScanner.kt:372` enables `SDK_INT >= 29` branch; SAF-only for Whytify | Static + Compile — **Unverified runtime** |
| **API 30–32** | 11–12L | `data_extraction_rules.xml` introduced at API 31; `values-v31` splash styles active; SAF-only local audio | Static + Compile — **Unverified runtime** |
| **API 33** | 13 | `READ_MEDIA_AUDIO` (`LocalLibraryScanner.kt:197`, `SafPickerActivity.kt:141,153`) and `POST_NOTIFICATIONS` (`WhytifyAudioBridge.kt:168,724`) runtime prompts guarded on `SDK_INT >= 33` | Static + Compile — **Unverified runtime** |
| **API 34** | 14 | `foregroundServiceType="mediaPlayback"` declared with `FOREGROUND_SERVICE_MEDIA_PLAYBACK` permission | Static + Compile — **Unverified runtime** |
| **API 35** | 15 | Target SDK & compile SDK (`35`); edge-to-edge enforced | **Physical PASS (RC8 on `RMX3760`, 3-button nav, 4 KiB)** — `ANDROID-INSETS-01` **CLOSED**, FG/BG `PLAYING(3)` + FGS notification PASS, `0` errors |
| **API 36** | 16 | Forward compatibility under `targetSdk=35` | **Physical PASS (RC7 Pixel 9 4 KiB + RC8 Galaxy A56 5G `SM-A566B` GENUINE 16 KiB `PAGE_SIZE=16384`, `pageSizeCompat=0`)** — landscape/cutout, IME, 3-btn nav, SAF + FG/BG `PLAYING(3)` + FGS notification, `0` Whytify errors *(RC9 `libmain.so` is byte-for-byte identical to RC8)* |
| **API 37** | 17 | Verified on **Samsung `SM-A176B`** (`arm64-v8a`, 4 KiB pages, 360 dp) | **Physical PASS (RC9, 4 KiB)** — gesture + 3-button nav, **`ANDROID-INSETS-02` CLOSED** (`#e9e6df` Kağıt / `#0f0f0e` Gece, zero scrim), **in-process Activity recreation PASS** (`PID 3569`, `wm_relaunch_resume_activity` ×2, uninterrupted `PLAYING(3)`), IME, Media3 FG/BG/next/prev/pause, `0` errors |

> **Phase 8.5G-A reconciliation:** `minSdk 26` is **retained**. Firebase Spark quota is exhausted, so **Fujitsu F-01L (API 27)** active/background playback and remaining RC8/RC9 checks are **DEFERRED / NOT VERIFIED** (not `PASS`). **API 26** and **API 28–34** lack direct runtime coverage. **In-process Activity recreation** is now **PASS** on RC9 (`SM-A176B`, Phase 8.5G-A).

## 2. 16 KiB page-size compatibility

- **ELF alignment (verified, Phase 8.4B `rc7-elf-and-markers.txt`):** sole native library `lib/arm64-v8a/libmain.so` has **`4/4` `PT_LOAD` segments aligned to `0x4000`** (16 KiB).
- **APK ZIP alignment:** `zipalign -c -P 16 4` passed (`0`) in Phase 8.4B. `android:extractNativeLibs="true"` is enabled.
- **Page-size assumptions scan:** zero hardcoded `4096`, `PAGE_SIZE`, `page_size`, or `mmap` references found in `src/android.rs` or `android/src/main/kotlin/`.
- **Runtime gap:** Both `SM-A176B` (API 37) and `vivo V2407` (API 35) run **`4096`-byte kernels**. **Actual 16 KiB kernel runtime execution remains UNVERIFIED** and cannot be established from static alignment alone.
- **Practical paths to 16 KiB runtime evidence:**
  1. Run RC7 on a physical Android 15/16+ device configured with the 16 KiB developer-options toggle (or a Pixel device with a 16 KiB kernel).
  2. Use a cloud/remote test lab device running a 16 KiB ARM64 image (recommended over downloading another heavy emulator image on the owner's 16 GB laptop).

## 3. Smallest practical runtime compatibility matrix for a 16 GB laptop

Avoid stacking more emulators on this 16 GB host (the API 37 emulator alone consumed ~5.6 GB commit and hit repeated app-independent ANRs). Prefer physical devices or short isolated cloud test runs covering **3 representative tiers**:

1. **API 26–28 (minimum SDK):** 1 SAF-only audio scan, playback, notification control, and backup/restore smoke.
2. **API 33–35 (target SDK & runtime perms):** `READ_MEDIA_AUDIO` + `POST_NOTIFICATIONS` grant/deny, `foregroundServiceType=mediaPlayback`, edge-to-edge light/dark contrast. (Re-verify RC7 briefly on spare `vivo V2407` API 35 if available.)
3. **16 KiB ARM64 runtime:** Install RC7, cold launch, confirm `libmain.so` loads cleanly, play local + streamed audio, background/resume.
