# Phase 8.5E — RC8 prioritized device acceptance plan

Date: 2027-01-01 (Asia/Calcutta). **Do not start any cloud session, emulator, or phone test without explicit owner approval.**

## Priority order

1. **API 35 three-button navigation overlap (`ANDROID-INSETS-01` retest):**
   - Verify bottom nav (`Home / Search / Library / More`) sits cleanly above the 3-button navigation bar (`≡ ○ ◁`) with zero overlap and themed bar background on both **Gece** and **Kağıt**.
   - Verify system bar icon contrast (light icons on Gece, dark icons on Kağıt).
   - Check both portrait and landscape (display cutout left/right insets).
2. **Gesture navigation regression (`SM-A176B`, API 37):**
   - In-place upgrade `RC7 → RC8` (preserve personal data, `firstInstallTime`, settings).
   - Confirm **no double bottom padding**, crisp floating mini-player clearance, and zero regressions on Home/Library/Now Playing.
3. **Mini-player & keyboard (IME) behavior:**
   - Check mini-player hidden & visible spacing above bottom nav.
   - Open Search and Import URL inputs; confirm keyboard pushes content cleanly with zero duplicate gap or clipping.
4. **API 27 (`F-01L` or similar) active & background playback:**
   - Explicitly tap Play on synthetic `rc7-tagged-tone-1.flac`; verify `PLAYING(3)` + advancing position + background playback + HOT return + zero crashes.
5. **API 35 (`RMX3760` or `vivo V2407`) active & background playback:**
   - Explicitly play synthetic FLAC; verify `PLAYING(3)` + advancing position + `WhytifyMediaService` FGS notification + BG playback.
6. **Genuine 16 KiB kernel runtime (`getconf PAGE_SIZE` = `16384`):**
   - Verify RC8 installs, loads `lib/arm64-v8a/libmain.so`, initializes JNI, plays local audio via SAF + Media3, survives bg/fg with zero linker/crash errors.

## Testing resource options (do NOT assume remaining Spark quota)

1. **Owned devices (free):**
   - **Samsung `SM-A176B` (API 37):** test gesture nav + temporarily toggle 3-button nav (restored immediately in `finally`) to verify `ANDROID-INSETS-01` fix at zero cost!
   - **Vivo `V2407` (API 35):** once available, verifies API 35 3-button nav + explicit playback + FGS notification at zero cost.
2. **Cloud (free tier — check balance first):**
   - **Android Device Streaming (`whytify-testing`):** confirm remaining Spark free minutes before reserving any device (for 16 KiB Pixel 8/9 or API 27).
   - **AWS Device Farm (backup, free trial):** 1,000 one-time free device minutes if Spark quota is exhausted (requires AWS account; **do not** enable paid services without approval).
