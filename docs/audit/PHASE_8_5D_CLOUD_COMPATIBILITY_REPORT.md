# Phase 8.5D — Cloud compatibility report & `ANDROID-INSETS-01` investigation

Date: 2027-01-01 (Asia/Calcutta). Baseline: `5daaad2` on `r7-release-hardening`.  
Artifact tested: `dist/private-beta/Phase8.4B-RC7/Whytify-Mobile-Phase8.4B-RC7.apk` (20,614,991 bytes, SHA-256 `BC7B5B203AC82EBBD939FEBDC040429C0B1E2BF4FDBE8D80FF6B61A7B084666BC`).  
Evidence folder: `target/r7-evidence/phase8-5d-cloud/`.

> **Device-release alert:** During this consolidation check, `adb devices -l` still listed **`localhost:51971` (realme C53)**. Confirm it is returned & erased in Android Studio → Device Manager (`⋮` → **Return and erase device**) immediately to stop Spark quota usage. No new cloud sessions were started.

## 1. Consolidated cloud compatibility matrix

| Device | Android / API | ABI / Page Size | WebView | Cold / HOT | SAF & Playback | Errors | Verdict |
|---|---|---|---|---|---|---|---|
| **Samsung `SM-A176B`** *(Phase 8.5A, owned)* | Android 17 / **API 37** | `arm64-v8a` / `4096` | system | `284 ms` / `104 ms` | PASS (FG/BG/next/prev/pause + 12/12 manual incl. BT) | `0` | **PASS (4 KiB, gesture nav)** |
| **Google Pixel 9** *(Session 1, cloud)* | Android 16 / **API 36** | `arm64-v8a` / `4096` | `134.0.6998.135` | `314 ms` / `35–51 ms` | **PASS** — SAF granted `rc7-tagged-tone-1.flac`; FG `PLAYING(3)` pos `6,927 ms` / BG `PLAYING(3)` pos `9,529 ms` / pause `PAUSED(2)` pos `23,948 ms` | `0` (`libmain.so` load `ok`) | **PASS on 4 KiB only** *(16 KiB **PENDING**)* |
| **Fujitsu `F-01L`** *(Session 2, cloud)* | Android 8.1.0 / **API 27** | `arm64-v8a` / `getconf` absent (4 KiB) | `com.android.chrome 101.0.4951.61` | `1,180 ms` / `113 ms` | **PARTIAL** — SAF opened & decoded fd (`fd(9) -> rc7-tagged-tone-1.flac`), `MediaSession` stayed `state=0` | `0` *(harmless Chrome 101 `PacProcessor` probes)* | **PARTIAL** *(active/BG playback **PENDING**)* |
| **realme C53 (`RMX3760`)** *(Session 3, cloud)* | Android 15 / **API 35** | `arm64-v8a` / `4096` | `131.0.6778.260` | `504 ms` / `72 ms` | **PARTIAL** — `POST_NOTIFICATIONS` granted via `pm grant`; `WhytifyMediaService` bound (`targetSdk=35`); SAF navigated & returned; `MediaSession` stayed `NONE(0)` | `0` | **FAIL (visual)** — `ANDROID-INSETS-01` *(playback **PENDING**)* |

### Remaining untested APIs & gaps
- **16 KiB kernel runtime (`getconf PAGE_SIZE` = `16384`):** **PENDING** (all tested devices ran 4 KiB kernels).
- **Untested API levels:** API 26, 28, 29, 30, 31, 32, 33, 34.
- **Pending playback verification:** active/BG playback on **API 27** (`F-01L`) and **API 35** (`RMX3760`).

## 2. Provisional P1 release-blocking defect: `ANDROID-INSETS-01`

**Title:** Android 15 three-button system navigation bar overlaps Whytify's bottom navigation bar.  
**Severity:** **P1 (release-blocking)** — affects usability/tap targets on any Android 15+ device using 3-button navigation.  
**Evidence:** `target/r7-evidence/phase8-5d-cloud/realme/04-first-screen.png` and `11-whytify-playing.png` (`RMX3760`, `720×1600`, `320 dpi` = **`2 px/dp`**).

### Measured overlap geometry
- Whytify bottom navigation bar surface: **`y = 1464 → 1600 px`** (`136 px` = **`68 dp`** tall; top transitions from `(15,15,14)` to `(36,35,50)`).
- Android 15 translucent 3-button navigation bar: **`y = 1504 → 1600 px`** (`96 px` = **`48 dp`** tall), with white glyphs (`≡ ○ ◁`) centered at **`y = 1552 px`** (`RGB 255,255,255`).
- **Overlap:** **`96 px` (`48 dp`)** — Whytify's bottom nav labels (`Home`, `Search`, `Library`, `More`) sit directly behind the 3-button system navigation bar.

## 3. Read-only root-cause investigation

1. **Android 15 (`targetSdk = 35`) enforces edge-to-edge** for every app targeting API 35+. The legacy `window.statusBarColor`, `window.navigationBarColor`, and `View.SYSTEM_UI_FLAG_LIGHT_*` calls in `WhytifyAudioBridge.kt:1031-1041` no longer prevent content from drawing behind system bars on API 35+.
2. **Missing `WindowInsets` listener in native host:** `MainActivity.kt` (lines 1–96) and `WhytifyAudioBridge.kt` do **not** attach `ViewCompat.setOnApplyWindowInsetsListener(...)` or read `WindowInsetsCompat.Type.systemBars()`, `displayCutout()`, or `ime()`.
3. **Why CSS `env(safe-area-inset-bottom)` failed on realme C53:**
   - Whytify CSS already references `env(safe-area-inset-bottom, 0px)` on `.ow-mobile-nav-bottom` (`tools/tailwind.css:1292-1295`), `.ow-mobile-mini` (`tools/tailwind.css:1317`), and `.ow-mobile-main` (`src/features/mobile.rs:276` when `has_track == true`; missing when `has_track == false`, which uses `pb-24`).
   - On **Android WebView `131.0.6778.260`** under enforced edge-to-edge, `env(safe-area-inset-bottom)` is **not reliably populated** for the 3-button navigation bar inset, evaluating to `0px`.
   - Meanwhile, on gesture-nav devices (`SM-A176B`, `Pixel 9`), the thin gesture pill overlapped less visibly, masking the bug until tested on 3-button navigation.
4. **Status bar & theme styles:** `android/res/values/styles.xml` and `values-v31/styles.xml` set `#e9e6df` / `#0f0f0e` colors, which are ignored for bar backgrounds under API 35 enforced edge-to-edge.

## 4. Proposed minimal, durable fix (NOT applied yet)

**Recommended approach — consume real `WindowInsetsCompat` on the native WebView container (no hardcoded bar heights, no disabling edge-to-edge):**

1. In `MainActivity.kt` (after `super.onCreate(state)` / inside `onWebViewReady(webView)`):
   - Call `WindowCompat.setDecorFitsSystemWindows(window, false)` so behavior is **consistent across API 26–37**.
   - Replace deprecated `SYSTEM_UI_FLAG_LIGHT_*` in `WhytifyAudioBridge.kt:1031-1041` with `WindowInsetsControllerCompat(window, window.decorView)` (`isAppearanceLightStatusBars` / `isAppearanceLightNavigationBars`).
   - Attach `ViewCompat.setOnApplyWindowInsetsListener` to the WebView's parent container (or the WebView itself) reading:
     ```kotlin
     val bars = insets.getInsets(
         WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
     )
     val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
     val bottom = maxOf(bars.bottom, ime.bottom)
     view.setPadding(bars.left, bars.top, bars.right, bottom)
     WindowInsetsCompat.CONSUMED
     ```
   - Set the root window/decor background to the active theme color (`DARK_BG` / `LIGHT_BG`) so the status bar and 3-button navigation bar regions match the app theme cleanly (no white flash or black gap).
2. **Prevent double-padding:** Because `WindowInsetsCompat.CONSUMED` zeroes out insets before WebView computes `env(safe-area-inset-*)`, existing CSS `env(safe-area-inset-top/bottom, 0px)` resolves cleanly to `0px` on Android while remaining intact for any future iOS/browser target. (Verify no fixed min-height assumes non-zero `env()`.)
3. **Also fix minor CSS consistency (`src/features/mobile.rs:276`):** use `pb-[calc(6rem+env(safe-area-inset-bottom,0px))]` when `has_track == false` so both branches stay symmetric.
4. **Why this beats alternatives:** Works identically on **API 26–37**, every WebView version (including Chrome 101 on API 27), gesture nav, 3-button nav, landscape cutouts, and IME keyboard — with zero hardcoded pixel/dp heights and zero reliance on Chromium's `env()` behavior.

## 5. Regression test plan

Run after applying the fix in a future approved RC8:

- **Navigation modes:** 3-button navigation **and** gesture navigation.
- **Orientation:** portrait **and** landscape (including display cutout side inset).
- **Mini-player state:** hidden **and** visible (verify floating clearance above bottom nav).
- **Keyboard (IME):** closed **and** open on Search and Import URL inputs.
- **Screen widths:** `320 dp` (e.g., `F-01L` API 27) and `360 dp` (`RMX3760` API 35, `SM-A176B` API 37).
- **Themes:** Gece (dark) and Kağıt (light) — verify system bar icon contrast via `WindowInsetsControllerCompat`.
- **Target APIs:** API 27, API 35, API 36, and API 37.

## 6. Remaining cloud testing plan (requires owner approval + quota check)

- **First:** confirm remaining **Spark free minutes** in Firebase (`whytify-testing`) before reserving any device. *(Total elapsed across 3 sessions was ~14.5 min if realme was released promptly; check console for exact balance.)*
- **Priority 1 — 16 KiB kernel runtime (`getconf PAGE_SIZE` = `16384`):** test **after** fixing `ANDROID-INSETS-01` (so we validate the actual release candidate in one pass). Use a Pixel 8/9 with confirmed 16 KiB boot mode.
- **Priority 2 — API 35 3-button nav re-check + playback:** re-verify `ANDROID-INSETS-01` fix and explicit `PLAYING(3)` on `RMX3760` (or `vivo V2407` with 3-button nav enabled temporarily and restored in `finally`).
- **Priority 3 — API 27 active/BG playback:** quick explicit playback check on `F-01L` if quota allows.

## 7. Release blockers (updated)

1. **`ANDROID-INSETS-01` (P1, confirmed)** — fix Android 15+ 3-button nav bar overlap, then cut a focused **RC8** after owner approval.
2. **16 KiB kernel runtime execution** (`getconf PAGE_SIZE` = `16384`) — **PENDING**.
3. **API 27 & API 35 active/BG playback** — **PENDING**.
4. **Final privacy notice approval** (`docs/PRIVACY_NOTICE_DRAFT.md`).
5. **Production signing keystore & package ID cutover** (`com.suyashyadav21.whytify`, `v1.0.0` / `versionCode = 1`).

**No source code, dependencies, build config, or `Cargo.lock` were modified. No RC8 built, no keystore generated, no push.**
