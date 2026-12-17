# Build & Device Verification Guide (Windows PowerShell 5.1)

## Verified Toolchain
- **OS**: Windows (PowerShell 5.1 — do not use `&&` or `||`)
- **Rust**: `rustc 1.95.0 (59807616e 2026-04-14)`
- **Targets**: `x86_64-pc-windows-msvc`, `aarch64-linux-android`
- **Dioxus CLI**: `dioxus 0.7.10 (57d6794)`
- **Android SDK**: `%LOCALAPPDATA%\Android\Sdk`
- **Android NDK**: `28.2.13676358`
- **JDK**: `C:\Program Files\Android\Android Studio\jbr`
- **Media3**: `1.5.1` (`media3-exoplayer`, `media3-session`, `media3-common` configured in `Dioxus.toml`)

## Desktop Regression Checks
Run from the repository root (`Whytify-mobile`):
```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```
*(Note: On Windows, `cargo test` requires MSVC `link.exe` in `PATH`, e.g., via Visual Studio `vcvars64.bat`.)*

## Android ARM64 Build
Run from the repository root (`Whytify-mobile`):
```powershell
.\scripts\build-android.ps1
```
Output APK:
`target\dx\whytify\debug\android\app\app\build\outputs\apk\debug\app-debug.apk`

## Device Install & Launch (ADB)
```powershell
$adb = "$env:LOCALAPPDATA\Android\Sdk\platform-tools\adb.exe"
& $adb install -r target\dx\whytify\debug\android\app\app\build\outputs\apk\debug\app-debug.apk
Start-Sleep -Seconds 3
& $adb shell am force-stop com.suyashyadav21.whytify.poc
& $adb shell monkey -p com.suyashyadav21.whytify.poc -c android.intent.category.LAUNCHER 1
```

## Useful ADB Inspection Commands
```powershell
# Filtered runtime logs
& $adb logcat -d | Select-String -Pattern "WhytifyBridge|RustStdoutStderr|\[events\]|\[theme\]"

# MediaSession & Notification state
& $adb shell dumpsys media_session | Select-String -Pattern "com.suyashyadav21.whytify.poc|PlaybackState"
& $adb shell dumpsys notification --noredact | Select-String -Pattern "com.suyashyadav21.whytify.poc"

# Binary-safe screenshot capture (never redirect exec-out with > in PowerShell 5.1)
& $adb shell screencap -p /sdcard/screen.png
& $adb pull /sdcard/screen.png .\screen.png
& $adb shell rm /sdcard/screen.png
```

## Existing MSVC environment (PowerShell 5.1)

Initialize the installed Build Tools in the same shell that runs Cargo:

```powershell
$vsPath = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
& "$vsPath\Common7\Tools\Launch-VsDevShell.ps1" -Arch amd64 -HostArch amd64 -SkipAutomaticLocation
Get-Command link
```

No compiler installation is needed. Node's built-in test runner checks the packaged
DOM dispatcher: `node --test scripts/test-dom.cjs`. The Android script also copies
`android/src/main/assets` into the generated Gradle project's assets directory.

## ARM64 Release APK (development signing only)

Run from the repository root:

```powershell
.\scripts\build-android.ps1 -Release
```

On the verified JDK 25.0.3 installation, AGP's `lintVitalAnalyzeRelease` fails
with the unhelpful value `25.0.3`. The release bundle and R8 complete; assemble
the APK with that analysis task excluded:

```powershell
Push-Location target\dx\whytify\release\android\app
.\gradlew.bat assembleRelease -x lintVitalAnalyzeRelease --no-daemon
Pop-Location
```

This produces an **unsigned** APK. For local device verification only, sign it
with the existing Android debug keystore. Never use this certificate for a
published release:

```powershell
$buildTools = "$env:LOCALAPPDATA\Android\Sdk\build-tools\36.0.0"
$unsigned = "target\dx\whytify\release\android\app\app\build\outputs\apk\release\app-release-unsigned.apk"
$signed = "target\dx\whytify\release\android\app\app\build\outputs\apk\release\app-release-dev-signed.apk"
& "$buildTools\apksigner.bat" sign --ks "$env:USERPROFILE\.android\debug.keystore" --ks-key-alias androiddebugkey --ks-pass pass:android --key-pass pass:android --out $signed $unsigned
& "$buildTools\apksigner.bat" verify --print-certs $signed
```

`android/proguard-rules.pro` preserves names for Kotlin classes Rust calls by
JNI/reflection. Without these keep rules R8 removes or renames
`getHostGeneration()` and release startup aborts in `WryActivity_create`.
Release diagnostics are guarded by `BuildConfig.DEBUG`; the verified release
DEX contains no `TEST_RECREATE`, `TEST_HOST_STATS` or `TEST_DROP_SESSION` strings.

The release APK retains the temporary ID `com.suyashyadav21.whytify.poc`.
Install with `adb install -r` and wait three seconds before launch; this updates
the package without clearing app data. The tested debug APK was 109.97 MiB and
the development-signed release APK was 18.68 MiB.

For physical headphone verification, start a bundled fixture, connect wired or
Bluetooth headphones, then unplug or power off the headphones. Confirm playback
pauses and does not continue through the phone speaker. For lock-screen controls,
start a fixture, press the physical power button, and use the visible play/pause,
next and previous controls on the actual lock screen. ADB MediaSession dispatch
does not substitute for these checks.

## R2.3 release performance sample (SM-A176B, API 37)

The 2026-12-16 partial sample used the existing development-signed release APK. Three
`am start -W` launches after force-stopping the app measured 397/407/716 ms (`TotalTime`,
median 407 ms); these are process-cold launches with OS caches warm, not device-reboot cold
starts. Three starts after Home measured 45/60/67 ms (median 60 ms). `dumpsys meminfo`
reported main-process PSS/RSS of 189,777/310,248 KiB (an earlier sample was 215,095/326,409)
and WebView renderer PSS/RSS of 69,315/137,512 KiB. One idle `top` sample showed 0% process
CPU. `gfxinfo` immediately after initial rendering reported 22 frames, 15 janky, and p90/p95/p99
of 300/400/450 ms. These are snapshots and startup frames, not sustained playback/CPU data or a
controlled scrolling run. The PoC interface is not representative of the future mobile UI.

Final essential checks on the existing release APK: ADB touch verified play, pause, resume, seek,
next and previous. Cold restart restored Fixture 3, queue index 2, position about 2 s, Repeat All
and shuffle Off in Idle/paused state, with no autoplay. Repeat All playback advanced across fixture
tracks in the background but stopped at a 20-second fixture boundary. A subsequent MediaSession
Play restarted it. This initial run did not meet the interval and was superseded by the final
accepted R2.3.2 device session recorded in PROJECT_STATUS.md.

Active snapshot: main PSS/RSS 235,138/333,646 KiB, renderer 86,954/155,328 KiB, one-shot CPU
14.2%/17.8%. Background while playing: 107,742/204,048 and 65,930/135,364 KiB, one-shot CPU
14.2%/3.5%. After playback stopped, idle background: 100,780/197,364 and 58,206/105,432 KiB,
CPU 0%/0%. CPU values are instantaneous, not averaged.

R3 is closed after visual approval, automated verification, and targeted Back-route checks.
TalkBack and a genuine unavailable-recommendations state remain non-blocking coverage limits.
HTTPS audio streaming/recovery (R5), missing or inaccessible local media (R4), API compatibility and
JDK lint correction (R7) remain deferred. The unexplained
44.6 MiB zero-filled debug APK ZIP gap is a low-priority investigation. Physical headphone and
lock-screen controls were previously accepted and are not being repeated without a related
regression. The R2.3 device settings were restored after testing; see PROJECT_STATUS.md for the
accepted device evidence.
