# Phase 8.5E — `ANDROID-INSETS-01` remediation

Date: 2027-01-01 (Asia/Calcutta). Baseline: `16847d7` on `r7-release-hardening`.  
Defect: **P1 `ANDROID-INSETS-01`** — Android 15 (`targetSdk = 35`) three-button system navigation bar overlapped Whytify's bottom navigation bar by **`96 px` (`48 dp`)** (`y = 1504 → 1600 px` on `RMX3760`, `720×1600 @ 320 dpi`).

## 1. Root cause & architecture validation

- **Android 15 enforced edge-to-edge:** `targetSdk = 35` disables automatic system-bar avoidance; legacy `window.statusBarColor`, `window.navigationBarColor`, and `View.SYSTEM_UI_FLAG_LIGHT_*` in `WhytifyAudioBridge.kt:1031-1041` no longer prevent content from drawing beneath system bars.
- **Missing native inset listener:** Neither `MainActivity.kt` nor `WhytifyAudioBridge.kt` (nor generated `WryActivity.kt`) attached `ViewCompat.setOnApplyWindowInsetsListener`.
- **AndroidManifest:** `MainActivity` has no `windowSoftInputMode` attribute, so under edge-to-edge IME resizing arrives via `WindowInsetsCompat.Type.ime()`.
- **CSS `env(safe-area-inset-bottom)` unreliable on WebView 131:** Existing CSS already references `env(safe-area-inset-bottom, 0px)` on `.ow-mobile-nav-bottom` (`tools/tailwind.css:1292-1295`), `.ow-mobile-mini` (`tools/tailwind.css:1317`), and `.ow-mobile-main` (`src/features/mobile.rs:276`), yet WebView `131.0.6778.260` on `RMX3760` evaluated it to `0px` for the 3-button nav bar.
- **AndroidX availability:** `androidx.appcompat:appcompat:1.7.1` and `com.google.android.material:material:1.13.0` are already in `build.gradle.kts`, transitively providing `androidx.core.view.{ViewCompat, WindowCompat, WindowInsetsCompat, WindowInsetsControllerCompat}`. **Zero new dependencies added.**

## 2. Authoritative inset strategy & changed files

Selected strategy: **single native container inset consumer on `android.R.id.content` returning `WindowInsetsCompat.CONSUMED`** (keeps edge-to-edge enabled, zero hardcoded bar heights, zero double-padding).

### Changed files (2 Kotlin files only — zero Rust, CSS, dependency, or desktop changes)

1. **`android/src/main/kotlin/dev/dioxus/main/MainActivity.kt`:**
   - Calls `WindowCompat.setDecorFitsSystemWindows(window, false)` in `onCreate` before `super.onCreate(state)` for consistent edge-to-edge across API 26–37.
   - Attaches an idempotent `ViewCompat.setOnApplyWindowInsetsListener` (`insetsListenerAttached` guard) to `android.R.id.content`, capturing original `(baseLeft, baseTop, baseRight, baseBottom)` padding **once** so repeated dispatches never accumulate padding.
   - Re-requests insets inside `onWebViewReady(webView)`.
   - Applies `systemBars() | displayCutout()` and `maxOf(bars.bottom, ime.bottom)` via `WhytifyAudioBridge.computeInsetsPadding(...)`, then returns `WindowInsetsCompat.CONSUMED` so WebView receives `0px` for `env(safe-area-inset-*)` and never double-pads or double-resizes for IME.
2. **`android/src/main/kotlin/com/suyashyadav21/whytify/poc/WhytifyAudioBridge.kt`:**
   - Sets `window.decorView.setBackgroundColor(color)` so padded system-bar regions match **Gece** (`DARK_BG`) or **Kağıt** (`LIGHT_BG`) seamlessly under enforced edge-to-edge.
   - Replaces deprecated `View.SYSTEM_UI_FLAG_LIGHT_*` with `WindowInsetsControllerCompat(window, decor)` (`isAppearanceLightStatusBars`, `isAppearanceLightNavigationBars`).
   - Guards legacy `statusBarColor` / `navigationBarColor` assignments behind `Build.VERSION.SDK_INT < 35`.
   - Adds pure `@JvmStatic fun computeInsetsPadding(...)` helper (clamping negative insets to `0`, taking `maxOf(barBottom, imeBottom)`, never accumulating).

### Deliberately unchanged
- `tools/tailwind.css` & `src/features/mobile.rs`: left untouched — CSS `env(safe-area-inset-*)` resolves cleanly to `0px` on Android once consumed natively, while staying intact for future iOS/browser targets.
- `minSdk = 26`, `targetSdk = 35`, `Cargo.lock`, desktop Whytify.

## 3. Pre-build verification (synthetic/static vs physical)

- **Synthetic inset-math checks (`8/8` PASS):** zero, gesture-sized (`0,72,0,48`), 3-button-sized (`0,64,0,96`), landscape cutout (`84,0,96,0`), IME open (`0,64,0,620`), IME closed (`0,64,0,96`), negative clamp (`4,8,4,8`), repeated dispatch with non-zero base (`4,72,4,104`).
- **Static Kotlin API-26 safety checks (`7/7` PASS):** `setDecorFitsSystemWindows(window, false)`, `WindowInsetsCompat.CONSUMED`, idempotent listener, `WindowInsetsControllerCompat`, `SDK_INT < 35` guard, zero hardcoded bar heights, zero deprecated `SYSTEM_UI_FLAG_LIGHT_*`.
- **Host checks:** `cargo fmt --check` PASS, `git diff --check` PASS, `verify-native-host.py` **`314/314` PASS**, `scripts/test-dom.cjs` **`20/20` PASS**.
- **Physical runtime verification:** **PENDING** — synthetic and static checks do **not** establish physical acceptance. See [PHASE_8_5E_RC8_DEVICE_ACCEPTANCE_PLAN.md](PHASE_8_5E_RC8_DEVICE_ACCEPTANCE_PLAN.md).
