# Phase 8.4B-0 — Existing Android Emulator Compatibility Verification

Date: 2026-12-31 (Asia/Calcutta)
Branch: `r7-release-hardening`
Base commit: `720ba6f` (clean tree; zero source edits, zero builds, zero pushes)
Test target: `emulator-5554` only (both physical phones disconnected and excluded)
Artifact tested: `dist/private-beta/Phase8.1-RC5/Whytify-Mobile-Phase8.1-RC5.apk`
RC5 size: `20,598,607` bytes
RC5 SHA-256: `601DA66AD987D9D2E0260726F200B0AE6D2FA1365EBAE263228CFE05F68488E9` (verified match)
RC5 signing: `v1=false`, `v2=true`, `v3=true`, cert SHA-256 `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a` (`Verifies`)
RC6: **Not used** (companion `SHA256SUMS.txt` mismatch remains unresolved).

---

## 1. Verdict

**SUITABLE FOR RC7 VERIFICATION — NO x86_64 BUILD NEEDED.**

The existing ARM64 ordinary RC5 APK installs cleanly, loads `libmain.so` through `libndk_translation.so`, renders Dioxus WebView sharply with RTX 3050 Ti GPU acceleration, initializes `WhytifyMediaService` / Media3 / ExoPlayer, loads live provider discovery and search results, switches Light/Dark themes, shows the API 37 `POST_NOTIFICATIONS` prompt, and streams + pauses real `audio/opus` audio with **zero** native-bridge errors, **zero** crashes, **zero** Rust panics, and **zero** ANRs.

---

## 2. Verified Emulator Configuration

- **AVD ID / display name:** `Medium_Phone_API_37.0` / `Medium Phone API 37.0`
- **Config path:** `C:\Users\HP\.android\avd\Medium_Phone.avd\config.ini`
- **System image:** `system-images\android-37.0\google_apis_playstore\x86_64\`
- **Emulator executable:** `C:\Users\HP\AppData\Local\Android\Sdk\emulator\emulator.exe`
- **Live processes:** `emulator.exe` (`PID 9676`) and `qemu-system-x86_64.exe` (`PID 11968`, launched by Android Studio with `-avd Medium_Phone_API_37.0 -qt-hide-window -grpc-use-token -idle-grpc-timeout 300`)
- **Hardware acceleration:** `WHPX(10.0.26300) is installed and usable.` (`-accel-check` exit `0`)
- **CPU allocation:** `hw.cpu.ncore=8` in `config.ini`; guest `nproc=6`
- **Guest RAM:** `hw.ramSize=2048` in `config.ini`; live guest reports `MemTotal: 4005304 kB` (~`4 GB`), `MemAvailable: 1770176 kB` (~`1.69 GB`)
- **Graphics renderer:** `hw.gpu.enabled=yes`, `hw.gpu.mode=auto`, `ro.hardware.egl=emulation`, `ro.hardware.vulkan=ranchu`; live `SurfaceFlinger`: `GLES: Google (NVIDIA Corporation), Android Emulator OpenGL ES Translator (NVIDIA GeForce RTX 3050 Ti Laptop GPU/PCIe/SSE2), OpenGL ES 3.1 (4.5.0 NVIDIA 617.42)`
- **Display & kernel:** `1080×2400` @ `420 dpi`, Android `17` / API `37`, `PAGE_SIZE=4096` bytes
- **ABIs & native bridge:** `x86_64,arm64-v8a` with `ro.dalvik.vm.native.bridge=libndk_translation.so`
- **WebView:** `com.google.android.webview` `145.0.7632.218` (`versionCode=763221809`, `targetSdkVersion=36`)
- **Guest storage:** `/data` `10G` total, `2.0G` used, `7.5G` available (`22%`)
- **Host disk (`C:`):** `410.99 GB` used, `64.78 GB` free
- **Existing Whytify install prior to test:** None

---

## 3. RC5 ARM64 Compatibility Smoke Results

- **Install:** `adb -s emulator-5554 install ...` → `Success` (`INSTALL_RC=0`). `primaryCpuAbi=arm64-v8a`, `secondaryCpuAbi=null`, `versionName=0.3.0`, `versionCode=1`, `minSdk=26`, `targetSdk=35`, `flags=[ HAS_CODE ALLOW_CLEAR_USER_DATA ]` (`ALLOW_BACKUP` absent).
- **Native library load:** `nativeloader: Load .../lib/arm64/libmain.so using class loader ns clns-9 ...: ok`.
- **Cold launch:** `LaunchState: COLD`, `TotalTime: 1112 ms`, `WaitTime: 1115 ms`, `PID=32090`.
- **WebView rendering:** Sharp bundled typography, bottom nav, cards, icons, dark & light system bar icon contrast (`WebViews: 1`, `Views: 8`). Note: RC5's known `"on this computer"` copy and clipped `.ow-tile` cards are expected historical RC5 issues (already fixed in Phase 8.4A), not emulator failures.
- **Navigation & Android Back:** Home → Skip for now → Search → Library → More → Settings → Appearance → Back all passed; `05-more.png` and `07-after-back.png` are byte-for-byte identical (`120,556` B); `PID=32090` stayed constant.
- **Theme switching:** Dark (`Gece`) → Light (`Kağıt`) → Dark updated immediately including system bar icons (`12-theme-light.png`).
- **Provider discovery & Search:** `Skip for now` loaded real `Song mixes` (`Power Trip`, `Wicked Games`, `Neblina`) with artwork; Search `"Jazz"` returned live YouTube Music results with thumbnails (`13-search-jazz.png`).
- **Media3, JNI & audio playback:**
  - `WhytifyMediaService` bound (`hasBound=true`, `createdFromFg=true`), `ExoPlayerImpl` & `MediaSessionImpl` (`AndroidXMedia3/1.5.1`) initialized cleanly, `MediaSessionStack` registered session.
  - Tapping `Relaxing Jazz for old souls` triggered the API 37 `POST_NOTIFICATIONS` prompt (`14-playing-mini.png`), promoted `WhytifyMediaService` FGS (`Background started FGS: Allowed`), decoded `audio/opus` → `audio/raw` (`48 kHz`) via `c2.android.opus.decoder`, rendered mini-player with cover-extracted blue pause button, and reached `PlaybackState {state=PLAYING(3), position=6000, buffered position=15121, speed=1.0, error=null}` with full `metadata` (`size=11`).
  - `KEYCODE_MEDIA_PAUSE` (`127`) transitioned cleanly to `PlaybackState {state=PAUSED(2), position=10758, buffered position=24581, speed=0.0, error=null}`.
  - Note: Tapping `Song mixes` artwork cards earlier on Home did not start playback; Search row tap did. Not treated as an emulator fault (track playback works end-to-end via Media3/JNI).
- **Error / crash / bridge log check:** **Zero** hits for `FATAL EXCEPTION`, `AndroidRuntime.*ERR`, `UnsatisfiedLinkError`, `SIGSEGV`, `SIGABRT`, `panicked at`, `AlreadyBorrowed`, `ANR in`, or `ndk_translation` errors across the entire run. `FINAL_PID=32090`.

---

## 4. Resource Consumption & RAM Recommendation

- **Host total RAM:** `15.68 GB`
- **Host free RAM (emulator idle, pre-install):** `2.50 GB` (`qemu-system-x86_64.exe` `3,405.1 MB` WS / `2,603.1 MB` private; `emulator.exe` `12.7 MB` WS)
- **Host free RAM (RC5 Home loaded):** `2.49 GB` (`qemu-system-x86_64.exe` `3,584.3 MB` WS / `2,877.3 MB` private; guest `TOTAL PSS: 196.7 MB`, `TOTAL RSS: 381.4 MB`)
- **Host free RAM (active audio + artwork + WebView):** `2.86 GB` (`qemu-system-x86_64.exe` `3,031.8 MB` WS / `3,013.8 MB` private; guest `TOTAL PSS: 248.9 MB`, `TOTAL RSS: 446.9 MB`)
- **RAM allocation finding:** `config.ini` **already** specifies `hw.ramSize=2048`, yet the live Android 17 / API 37 Google Play emulator reports `MemTotal: 4005304 kB` (~`4 GB`). Setting `hw.ramSize=3072` would **not** reduce guest memory below the emulator's enforced 4 GB floor. **Recommendation:** Leave `config.ini` unchanged. Rely on running strictly **one** emulator at a time and shutting it down completely before heavy Rust/Gradle builds.

---

## 5. Architecture Decision

- **Keep** the existing `arm64-v8a` release build configuration unchanged.
- Do **not** add an `x86_64-linux-android` Rust target.
- Do **not** create a separate emulator APK.
- Revisit only if a future change hits a reproducible `libndk_translation.so` failure.

---

## 6. Exact Emulator Startup & Shutdown Commands

No system or AVD configuration edits are required. Run one emulator at a time:

```powershell
# Graceful shutdown before heavy Rust / Android builds
adb -s emulator-5554 emu kill
# Confirm QEMU exited completely before compiling
Get-Process -Name 'qemu-system-x86_64','emulator' -ErrorAction SilentlyContinue

# Restart existing AVD after compilation completes
Start-Process -FilePath "$env:LOCALAPPDATA\Android\Sdk\emulator\emulator.exe" -ArgumentList '-avd','Medium_Phone_API_37.0','-netdelay','none','-netspeed','full'
adb -s emulator-5554 wait-for-device
```

---

## 7. Evidence Saved

Under `target/r7-evidence/phase8-4b-emulator/` (gitignored):
- `01-home.png` (RC5 cold-launch Home)
- `02-home-after-skip.png` (discovery `Song mixes` with real artwork)
- `03-search.png`, `13-search-jazz.png` (Search & live YouTube Music results)
- `04-library.png`, `05-more.png`, `06-settings.png`, `07-after-back.png` (tab nav & Android Back)
- `08-appearance.png`, `12-theme-light.png` (Dark → Light theme switching & system bar contrast)
- `14-playing-mini.png` (API 37 `POST_NOTIFICATIONS` prompt + active mini-player)
- `ui-home.xml`
- Note: `09-home-before-play.png`, `10-after-play-tap.png`, `11-after-wicked-tap.png`, and `15-now-playing.png` retained for traceability.
