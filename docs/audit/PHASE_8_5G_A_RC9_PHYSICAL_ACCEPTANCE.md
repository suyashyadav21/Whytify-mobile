# Phase 8.5G-A — RC9 Final Physical Acceptance (`SM-A176B`)

Date: 2027-01-01 (Asia/Calcutta).  
Artifact: **RC9** (`dist/private-beta/Phase8.5G-RC9/Whytify-Mobile-Phase8.5G-RC9.apk`, `20,697,110` B, SHA-256 **`1FB489470F937B6D4E0FF03A6044320D47E5A684E10A00C4DE5FC20A669ADD52`**).  
Device: **Samsung `SM-A176B`** (`RZCYA1KNJTE`, Android 17 / **API 37**, native `arm64-v8a`, 4 KiB pages, `1080×2340`).  
Evidence folder: `target/r7-evidence/phase8-5g-a-rc9/`.

**Result: PASS — `ANDROID-INSETS-02` FIXED & CLOSED; in-process Activity recreation VERIFIED.**

## 1. Native binary identity (`RC8` vs `RC9`)

- `RC8 lib/arm64-v8a/libmain.so`: `29,303,272` B, SHA-256 **`1BC21841E65194AFECB3EBB375DFA77E6C677F94403A8EF9B39F13A51601C710`**
- `RC9 lib/arm64-v8a/libmain.so`: `29,303,272` B, SHA-256 **`1BC21841E65194AFECB3EBB375DFA77E6C677F94403A8EF9B39F13A51601C710`**
- **Byte-for-byte identical.** RC8's genuine native ARM64 16 KiB acceptance (`SM-A566B`, `PAGE_SIZE=16384`, `pageSizeCompat=0`, Phase 8.5F-D) remains valid for RC9 without another 16 KiB run.

## 2. In-place upgrade & data preservation

- `adb -s RZCYA1KNJTE install -r` → `Success` (no uninstall, no data clear).
- `firstInstallTime`: **`2026-12-15 21:15:23`** (unchanged).
- `lastUpdateTime`: `2027-01-01 04:11:44` → `2027-01-01 19:56:10`.
- Signing cert: `[bba57d7b]` (`v3`, unchanged).
- `lib/arm64/libmain.so` loaded **`ok`**.
- Cold launch: **`249 ms`** (`WaitTime: 253`), `NONE(0)` / speed `0.0` (no autoplay).
- Existing Home quick-access cards, playlists, Liked Songs, queue (`Phantom` paused), cyan accent, and Gece theme preserved (`01-gesture-gece-cold.png`).

## 3. `ANDROID-INSETS-02` verification (`FIXED & CLOSED`)

Measured exact RGB pixels (`y = 60` status bar, `y = 2270` 3-button nav bar):

| Screenshot | Mode / Theme | Status bar RGB | Nav bar RGB | Visual result |
|---|---|---|---|---|
| `01-gesture-gece-cold.png` | Gesture / Gece | — | — | Clean, zero overlap, zero double padding |
| `03-3btn-gece-home.png` | 3-button / Gece | `(15,15,14)` | `(15,15,14)` | Exact `#0f0f0e`, crisp white glyphs |
| `04-3btn-gece-ime-open.png` | 3-button / Gece + IME | — | — | Flush lift above Samsung keyboard, zero duplicate gap |
| `07-3btn-kagit-live.png` | 3-button / Kağıt (live) | `(233,230,223)` | `(233,230,223)` | Exact `#e9e6df`, **no dark OS scrim** (was `(59,58,56)` in RC8) |
| `08-3btn-kagit-home.png` | 3-button / Kağıt (Home) | `(233,230,223)` | `(233,230,223)` | Exact `#e9e6df`, crisp dark glyphs, zero overlap |
| `09-3btn-kagit-cold.png` | 3-button / Kağıt (cold) | `(233,230,223)` | `(233,230,223)` | Exact `#e9e6df`, no cold-start scrim flash |

## 4. In-process Activity recreation (verified with system events)

- Note: `always_finish_activities = 1` (approved, set temporarily and deleted in `finally`) did not trigger `wm_destroy_activity` on Home/Settings switch within 3 s on One UI Android 17 (`wm_pause_activity → wm_stop_activity → wm_resume_activity` only).
- Because `uiMode` (`0x200`) is excluded from `MainActivity`'s `configChanges="0x5a0"`, toggling system dark mode (`cmd uimode night no` → `yes`, restored immediately in `finally`) triggered **two genuine in-process Activity recreations** inside the same process:
  - **Recreate #1 (`uiMode night no`, diff `200`):** `wm_relaunch_resume_activity: [0,261149823,380,...MainActivity,200]` → `wm_on_idle_called` (`246 ms`). `PID 3569 == 3569`. `PLAYING(3)` `17,549 → 20,575 ms` (`Phantom`).
  - **Recreate #2 (`uiMode night yes`, diff `200`):** `wm_relaunch_resume_activity: [0,261149823,380,...MainActivity,200]` → `wm_on_idle_called` (`260 ms`). `PID 3569 == 3569`. `PLAYING(3)` `23,577 ms` (`Phantom`).
- **Media3 service continuity:** `ServiceRecord{cc6f4b u0 com.suyashyadav21.whytify.poc/.WhytifyMediaService}` **unchanged** (`isForeground=true`, `foregroundId=1001`, zero duplicate service creation).
- **UI responsiveness after recreation:** tapping mini-player Pause immediately transitioned to **`PAUSED(2)`** (`25,823 ms`, `10c-after-recreate-uimode.png`).
- **Errors:** **`FILTERED_ERROR_HITS=0`** across the entire session.

## 5. Targeted playback regression (gesture nav)

- FG `PLAYING(3)`: `385 → 3,618 ms` (`Phantom`, `EsDeeKid`).
- BG `PLAYING(3)`: `6,626 ms`.
- HOT return: **`69 ms`** (`WaitTime: 71`).
- Next: `PLAYING(3)` (`freaked out (RJ Pasin remix)`, `ptasinski`).
- Previous: `PLAYING(3)` (`Phantom`, `EsDeeKid`).
- Pause: `PAUSED(2)` (`794 ms`).
- Now Playing screenshot (`02-now-playing.png`): clean ambient glow & gesture pill.

## 6. Settings restoration & diff

| Setting | Pre-test | Post-test | Notes |
|---|---|---|---|
| `always_finish_activities` | `null` | `null` | Restored via `settings delete` in `finally` |
| `ui_night_mode` | `2` | `2` | Restored (`Night mode: yes`) |
| `accelerometer_rotation` / `user_rotation` | `0` / `0` | `0` / `0` | Unchanged |
| `font_scale` / `display_size` / `display_density` | `1.0` / `1080×2340` / `450 (480)` | Identical | Unchanged |
| `animator/transition/window_animation_scale` | `null` / `1.0` / `1.0` | Identical | Unchanged |
| `screen_brightness` (`mode=1`) | `106` | `88` | Auto-brightness drift only |
| `navigation_mode` | `2` (gesture) | `0` (3-button) | **Owner to switch back to gesture navigation manually** |

Playback left **`PAUSED(2)`** (`25,823 ms`). Display turned off (`KEYCODE_SLEEP`).

## 7. Remaining release gates & coverage gaps

- **Closed:** `ANDROID-INSETS-01` (P1, Phase 8.5F-B), **genuine native ARM64 16 KiB runtime** (Phase 8.5F-D; binary identical in RC9), **`ANDROID-INSETS-02`** (P3, Phase 8.5G-A), **in-process Activity recreation** (Phase 8.5G-A).
- **Still open before public `v1.0.0`:**
  1. Final owner approval of `docs/PRIVACY_NOTICE_DRAFT.md` (effective date + contact method).
  2. Offline production keystore creation (RSA 4096 PKCS12, outside repo) & package ID cutover (`com.suyashyadav21.whytify`, `v1.0.0` / `versionCode = 1`).
- **Explicitly deferred / unverified coverage:**
  - **API 27 (`F-01L`) active/background playback:** **`DEFERRED / NOT VERIFIED`** (Firebase Spark quota exhausted; partial evidence preserved; `minSdk 26` retained).
  - **API 26** and **API 28–34:** lack direct runtime coverage.
