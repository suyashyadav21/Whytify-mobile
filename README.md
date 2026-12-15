# Whytify Mobile

A local-first, ad-free mobile music player built with Rust, Dioxus 0.7 Mobile, and native Android Media3/ExoPlayer.
Targeting Android first (API 26+), with future iOS support.

No account, no telemetry, no analytics, no crash reporting, and no auto-updater.

> **Current Status (M0 Migration):** Whytify Mobile is in active architecture & platform bring-up (`R1`/`R1.1` PoC validated on physical hardware; `R2` mobile shell & full native playback integration next). The temporary development application ID is `com.suyashyadav21.whytify.poc` (`Whytify PoC`); the production ID will be `com.suyashyadav21.whytify`.

## Architecture

- **Frontend & Shared Core**: Rust + Dioxus 0.7 Mobile (`src/app.rs`, `src/ui/`, `src/features/`, `src/store/`, `src/backend/`).
- **Native Android Playback**: Kotlin/JNI bridge (`WhytifyAudioBridge.kt`) driving a Media3 `MediaSessionService` (`WhytifyMediaService.kt`) with `ExoPlayer` (`handleAudioFocus = true`, `handleAudioBecomingNoisy = true`).
- **Storage & Files**: App-private directories via `ndk_context` (`files_dir`, `cache_dir`) and Android Storage Access Framework (`SafPickerActivity.kt` using `ACTION_OPEN_DOCUMENT` + `takePersistableUriPermission`—no broad storage permissions).
- **Desktop Compatibility**: Shared Rust backend, state, and desktop code remain intact so `cargo test` and desktop checks continue to run cleanly.

## Build from Source (Windows PowerShell 5.1)

Requires Rust `1.95.0` (with `aarch64-linux-android` target), `dioxus-cli 0.7.10`, Android SDK + NDK `28.2.13676358`, and JDK (Android Studio JBR). See [docs/BUILD.md](docs/BUILD.md) for full setup and ADB commands.

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
.\scripts\build-android.ps1
```

## Privacy & Permissions

- Every outbound network destination is documented in [docs/PRIVACY.md](docs/PRIVACY.md).
- Opt-in network features (YouTube Music catalog via `ytmapi-rs`, lyrics, scrobbling, internet radio, podcasts) make no requests until enabled.
- Local audio access uses Android's Storage Access Framework (SAF) only; Whytify Mobile never requests `READ_EXTERNAL_STORAGE` or `MANAGE_EXTERNAL_STORAGE`.

## Provenance & Licensing

Whytify Mobile is derived from the Whytify Desktop codebase (baseline `a4d9b85`, Android R1/R1.1 checkpoint `df55687`), which itself started as a fork of [OpenWave](https://github.com/bebeyat/openwave) (MIT).

- License: [LICENSE](LICENSE) (MIT)
- Attribution: [NOTICE.md](NOTICE.md)
- Third-party notices: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)
- Repository: https://github.com/suyashyadav21/Whytify-mobile
