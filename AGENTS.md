# Whytify Mobile – Agent Rules

Whytify Mobile is an independent, local-first, ad-free, no-account, no-telemetry mobile music player (Android-first, future iOS support) built on Rust + Dioxus 0.7 Mobile + native Media3/ExoPlayer.
Repository: `https://github.com/suyashyadav21/Whytify-mobile.git` (branch `main`).

## Hard Rules
- **Privacy**: Every network request must be listed in `docs/PRIVACY_MOBILE.md` (Android) and `docs/PRIVACY.md` (inherited desktop). Nothing may phone home. No analytics, no telemetry, no crash upload.
- **No third-party servers for core features** unless explicitly approved. Auto-updater stays disabled.
- **Secrets**: Never store tokens, API keys, or signing keystores in the repository.
- **User files**: Never modify or delete a user's audio file without explicit user action. On Android, use Storage Access Framework (`ACTION_OPEN_DOCUMENT` + `takePersistableUriPermission`) only—never request `READ_EXTERNAL_STORAGE`, `MANAGE_EXTERNAL_STORAGE`, or `WRITE_EXTERNAL_STORAGE`.
- **AudioFocus**: Keep `ExoPlayer` `handleAudioFocus = true` in `WhytifyMediaService.kt`; never disable AudioFocus to mask focus bugs.
- **App ID**: Production application ID is `com.suyashyadav21.whytify` (`Whytify`, released in `v1.0.0`). Never commit signing keystores or change the application ID without explicit owner approval.
- **Licensing**: Preserve `LICENSE`, `NOTICE.md`, and `THIRD_PARTY_NOTICES.md`. Do not claim inherited code was independently authored.
- **Git & Protected `main`**: `main` is protected and requires pull requests with passing `check`, `deny`, and `verify-pins` status checks. Work on a feature/maintenance branch with local commits (`feat:`, `fix:`, `chore:`). Never push directly to `main`, force-push, create tags, or change remotes unless explicitly instructed.
- **API accuracy**: Do not invent crate or Android APIs. Check actual files and official docs.

## Process & Shell Rules (Windows PowerShell 5.1)
- Windows PowerShell 5.1 does **not** support `&&` or `||`. Run commands one per line and check `$LASTEXITCODE`.
- Read `docs/ARCHITECTURE.md`, `docs/PROJECT_STATUS.md`, `docs/BUILD.md`, and `docs/HANDOFF.md` before changing code.
- For ADB screenshots on PowerShell 5.1, never use `adb exec-out screencap -p > file.png` (PowerShell corrupts binary redirection). Always use `adb shell screencap -p /sdcard/x.png`, `adb pull`, and `adb shell rm`.
- After `adb install -r`, wait ~3 seconds before `am force-stop` / launching so Android's package update overlay does not steal focus.

## Device Testing Policy (All Milestones)
- Capture and save the original device settings before changing any setting.
- Preserve font scale, display size, screen density, resolution, screen timeout, brightness, refresh rate, Bluetooth, Wi-Fi, mobile data, accessibility settings, animation scales, orientation, and developer options.
- Avoid changing system settings unless strictly necessary for a test. Do not assume the user's preferred font scale or display configuration.
- Restore each modified setting immediately after its relevant test. Use reliable cleanup mechanisms, including `try/finally` in scripts where applicable.
- Restore settings even if a test fails; if execution is interrupted, perform restoration as soon as execution permits.
- Compare captured pre-test and post-test settings and report every difference.
- Never clear existing app data, personal files, or unrelated media. Never reset the entire device or its settings.

## Definition of Done
1. `cargo fmt --check`
2. `cargo clippy --all-targets -- -D warnings`
3. `cargo test`
4. `node --test "tools/js-tests/*.test.mjs"` (and `node scripts/gen-notices.mjs --check` when dependencies change)
5. If styles changed: `cd tools; npm ci; npm run css`
6. Android build & device check: `.\scripts\build-android.ps1` and verify on a physical device via ADB when Android code changed.

## Tests
- `/tests/` and `/src/**/*_tests.rs` are gitignored; write new unit tests inline (`#[cfg(test)] mod tests`).
