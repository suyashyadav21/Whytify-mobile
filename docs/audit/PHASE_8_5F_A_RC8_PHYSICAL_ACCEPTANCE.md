# Phase 8.5F-A — RC8 physical device acceptance (SM-A176B)

Date: 2027-01-01 (Asia/Calcutta). Baseline: `7992d25` on `r7-release-hardening`.  
Device: **Samsung `SM-A176B`** (`RZCYA1KNJTE`), native `arm64-v8a`, Android 17 / API 37, **4 KiB kernel pages** (`PAGE_SIZE=4096`), `1080×2340 @ 480 dpi` (**360 dp** viewport).  
Artifact: `dist/private-beta/Phase8.5E-RC8/Whytify-Mobile-Phase8.5E-RC8.apk` (20,614,991 bytes, SHA-256 **`825A54554910A9362F174D67FBB2171A1E2527EED160B8F00A4BFF508EE6D257`**).  
Evidence folder: `target/r7-evidence/phase8-5f-a/`.

**Result: PASS on `SM-A176B` (API 37) for both gesture and three-button navigation, IME, Now Playing, and Media3 playback.**  
*(Supporting evidence only — **`ANDROID-INSETS-01` remains OPEN** until the original API 35 `realme C53` configuration is retested.)*

## 1. Acceptance matrix

| Check | Verdict | Evidence |
|---|---|---|
| RC8 APK SHA-256, cert continuity (`[bba57d7b]`), DEX inset markers | **PASS** | `computeInsetsPadding`, `setDecorFitsSystemWindows`, `attachWindowInsetsPadding` present; `POST_SHA256_MATCH=True` |
| In-place upgrade `RC7 → RC8` & data preservation | **PASS** | `Success`; `firstInstallTime=2026-12-15 21:15:23` preserved; `ALLOW_BACKUP` absent; playlists, likes, `Queue: 25 songs`, local music, Gece/accent intact |
| Cold launch / no autoplay | **PASS** | `548 ms` (`WaitTime: 562 ms`), PID `30901`, `libmain.so ok`, `NONE(0)` / speed `0.0` |
| Gesture navigation (Home, Search, Library, More, mini-player) | **PASS** | `01`–`04`; bottom edge exact `#0f0f0e` (`15,15,14`), zero double padding |
| Three-button navigation on API 37 (`NAV_MODE=0`) | **PASS** *(supporting only)* | `08`–`13`; all 4 tabs cleanly above `||| ○ <`, `#0f0f0e` across `y=2200→2340 px` (`144 px` / `48 dp`), zero overlap, zero double padding |
| Keyboard (IME) open & closed (gesture + 3-button) | **PASS** | `05`, `06`, `10`; keyboard lifts bottom nav & mini-player with zero overlap or duplicate gap, restores cleanly |
| Now Playing layout & dynamic artwork accent | **PASS** | `07`, `13`; sharp `Phantom` artwork, cyan blurred ambient background |
| Media3 playback regression (FG/BG/HOT/Next/Prev/Pause) | **PASS** | FG `PLAYING(3)`, BG `PLAYING(3)` (`pos 8,309 ms`), HOT `70 ms`, Next `freaked out`, Prev `Phantom`, Pause `PAUSED(2)` |
| Gece theme contrast (both nav modes) | **PASS** | Crisp white icons on `#0f0f0e` status & nav bars |
| Kağıt light-theme contrast (3-button nav) | **PARTIAL** — P3 `ANDROID-INSETS-02` | `16`; status bar exact `#e9e6df` + dark icons, **but** 3-button nav bar shows dark scrim `(59,58,56)` with dim low-contrast icons |
| Landscape / display cutout / Activity recreation | **PENDING** | Not performed (`accelerometer_rotation` kept at `0`) |
| `ANDROID-INSETS-01` API 35 `realme` retest | **PENDING** *(OPEN)* | Original API 35 `RMX3760` config not yet retested |
| Genuine 16 KiB kernel runtime (`PAGE_SIZE=16384`) | **PENDING** | `SM-A176B` runs `4096`-byte pages |
| API 27 & API 35 active/background playback | **PENDING** | Still open from Phase 8.5D |

## 2. Provisional P3 polish finding: `ANDROID-INSETS-02`

- **Observed (`16-3btn-kagit-appearance.png`):** On Kağıt light theme in 3-button navigation (`SM-A176B`, API 37), the **status bar** matches `#e9e6df` with crisp dark icons, while the **3-button navigation bar** renders a dark gray scrim **`(59,58,56)`** behind **dark** navigation icons (`isAppearanceLightNavigationBars = true`), yielding low contrast.
- **Read-only root cause:** Neither `MainActivity.kt`, `WhytifyAudioBridge.kt`, nor `styles*.xml` sets `window.isNavigationBarContrastEnforced = false` (API 29+). Under Android 15+ enforced edge-to-edge on 3-button nav, the OS defaults `isNavigationBarContrastEnforced = true` and paints a translucent dark scrim over `decorView`'s `#e9e6df` background, clashing with dark nav-bar icons.
- **Candidate future fix (not applied; no RC9 built):** in `WhytifyAudioBridge.kt::applySystemBars`, set `if (Build.VERSION.SDK_INT >= 29) window.isNavigationBarContrastEnforced = false` alongside the existing opaque `decor.setBackgroundColor(color)`.

## 3. Error log summary

- **Whytify errors:** **`0`** (zero crashes, ANRs, `AlreadyBorrowedError` panics, JNI errors, or `NoSuchMethodError`).
- **Single unrelated system line:** PID `914` (`W System.err: dlopen failed: library "libmOCR.camera.samsung.so" not found` — Samsung system OCR library, unrelated to Whytify PID `30901`).

## 4. Settings restoration & safety

- `navigation_mode`: **`2`** (gestures restored — exact match).
- `accelerometer_rotation`: **`0`** (unchanged).
- `SETTINGS_DIFF`: `secure=0`, `global=0`, `system=1` entry changed solely by Samsung's own `settings_change_history` log (`gesture_preview`).
- Original **Gece** theme restored (`17-3btn-gece-restored.png`).
- Playback left **`PAUSED(2)`** (`Phantom`, `speed=0.0`).
- Display turned off (`KEYCODE_SLEEP`).
- Zero personal notifications, lockscreen content, or unrelated app data captured.

## 5. Screenshot index (`target/r7-evidence/phase8-5f-a/`)

- Gesture nav: `01-gesture-home.png`, `02-gesture-search.png`, `03-gesture-library.png`, `04-gesture-more.png`, `05-gesture-ime-open.png`, `06-gesture-ime-closed.png`, `07-gesture-now-playing.png`.
- Three-button nav: `08-3btn-home.png`, `09-3btn-search.png`, `10-3btn-ime-open.png`, `11-3btn-library.png`, `12-3btn-more.png`, `13-3btn-now-playing.png`.
- Settings & theme: `14-3btn-settings.png`, `15-3btn-appearance.png`, `16-3btn-kagit-appearance.png`, `17-3btn-gece-restored.png`.

## 6. Remaining release blockers

1. **`ANDROID-INSETS-01` (P1, OPEN)** — retest RC8 on API 35 `RMX3760` (3-button nav).
2. **Genuine 16 KiB kernel runtime (`getconf PAGE_SIZE = 16384`).**
3. **API 27 & API 35 active/background playback.**
4. **Landscape / cutout / Activity recreation check.**
5. **Final privacy notice approval** & **offline production signing / `com.suyashyadav21.whytify` cutover**.
6. *(Optional P3 polish)* **`ANDROID-INSETS-02`** — Kağıt 3-button nav bar contrast scrim (`isNavigationBarContrastEnforced = false`).
