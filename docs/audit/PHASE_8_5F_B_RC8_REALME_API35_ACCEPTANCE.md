# Phase 8.5F-B — RC8 realme C53 API 35 acceptance (Session A)

Date: 2027-01-01 (Asia/Calcutta).  
Artifact: `dist/private-beta/Phase8.5E-RC8/Whytify-Mobile-Phase8.5E-RC8.apk` (20,614,991 bytes, SHA-256 **`825A54554910A9362F174D67FBB2171A1E2527EED160B8F00A4BFF508EE6D257`**).  
Device: **realme C53 (`RMX3760`)** via Android Device Streaming (`whytify-testing` Spark), Android 15 / **API 35**, `arm64-v8a`, **`PAGE_SIZE=4096`**, `NAV_MODE=0` (3-button navigation), `720×1600 @ 320 dpi` (**360 dp**), WebView `131.0.6778.260`.  
Evidence folder: `target/r7-evidence/phase8-5f-b-cloud/realme_api35/`.

**Result: PASS.** Device confirmed returned, erased, and disconnected (`adb devices -l` no longer lists `localhost:65070`).

## 1. Closed defects & gaps

- **`ANDROID-INSETS-01` (P1): FIXED AND VERIFIED** on the exact original `RMX3760` API 35 / WebView `131` / 3-button nav configuration.
  - **Before (RC7):** `96 px` (`48 dp`) full overlap (`y = 1504 → 1600 px`).
  - **After (RC8):** **`0 px` overlap**, **`0 px` double padding**. Whytify bottom nav renders cleanly above `y = 1504 px`; Android 15 3-button bar (`y = 1504 → 1600 px`) matches `#0f0f0e` (`15,15,14`) with crisp white glyphs at `y = 1540 px`.
  - Verified across **Welcome, Search, IME open/close, Library, More, and active mini-player** (`01-rc8-welcome.png` through `06-rc8-playing-3btn.png`).
- **API 35 active/background playback & Media3 foreground service: CLOSED (PASS).**
  - Explicit SAF selection (`rc8-tagged-tone-1.flac`) + explicit Play tap.
  - FG playback (advancing): **`PLAYING(3)`**, `26,442 ms` → `30,248 ms` (`RC7 Test Tone Alpha`, `Fixture Artist A`).
  - Foreground service & Media3 notification: `WhytifyMediaService`, `isForeground=true`, `foregroundId=1001`, `types=0x00000002` (`mediaPlayback`), `startForegroundCount=2`, `targetSdkVersion=35`, `category=transport`, `groupKey=media3_group_key`, `actions=2`, `vis=PUBLIC`.
  - BG playback (`KEYCODE_HOME`): **`PLAYING(3)`**, pos `5,815 ms`, speed `1.0`.
  - `HOT` return: **`71 ms`** (`WaitTime: 78 ms`), PID `30137` unchanged.
  - Pause: **`PAUSED(2)`**, pos `9,071 ms`, speed `0.0`.
- **Errors:** **`FINAL_ERROR_HITS=0`**; `lib/arm64/libmain.so` loaded `ok`.

## 2. Read-only 16 KiB runtime investigation (no-cost options)

1. **Default kernel page size on Android Device Streaming:** standard retail devices (including **Pixel 8, Pixel 9, and Pixel 10**) run **`PAGE_SIZE=4096`** out of the box. None is documented as providing a 16 KiB kernel by default.
2. **Remote Pixel 16 KiB toggle / reboot:** the official *Boot with 16KB page size* developer option requires **unlocking the bootloader / kernel OTA reboot / factory reset**. Streamed cloud devices are ephemeral, locked, factory-reset slots, so **do not spend Spark quota trying to toggle/reboot them**.
3. **Remaining Spark quota:** cannot be read directly by the agent — check Android Studio → Device Manager (`whytify-testing`) before reserving any further device.
4. **No-cost alternatives for genuine `PAGE_SIZE=16384` runtime verification:**
   - **Best native ARM64:** borrow a local **Pixel 8/9/10** supporting *Boot with 16KB page size* and verify `adb shell getconf PAGE_SIZE` = `16384`.
   - **No-cost virtual fallback (off this 16 GB laptop):** run the official **Android 15/16 16 KB system image** on a host with ≥32 GB RAM (or a native ARM64 Linux/macOS host for native ARM64 16 KiB execution).

## 3. Deferred & pending items

- **`ANDROID-INSETS-02` (P3 polish, deferred):** Kağıt 3-button nav bar contrast scrim (`isNavigationBarContrastEnforced = false`). No RC9 built.
- **API 27 (`F-01L`) active/background playback:** **PENDING**.
- **Landscape / display cutout / Activity recreation:** **PENDING**.
- **Genuine 16 KiB kernel runtime (`PAGE_SIZE=16384`):** **PENDING**.
- **Final privacy notice approval** & **offline production signing / `com.suyashyadav21.whytify` cutover:** **PENDING**.
