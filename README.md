<p align="center">
  <img src="assets/branding/whytify-icon-512.png" alt="Whytify logo" width="96" height="96" />
</p>

<h1 align="center">Whytify</h1>

<p align="center">
  A local-first, ad-free Android music player with no account, no developer analytics, and no telemetry.<br />
  Built with Rust, Dioxus 0.7 Mobile, and native Android Media3/ExoPlayer.
</p>

<p align="center">
  <strong>Android 8.0+ (API 26+) · ARM64 (<code>arm64-v8a</code>) · 16 KiB page-size ready · MIT License</strong>
</p>

---

## Screenshots

*Captured from the signed `Whytify v1.0.0` release APK using synthetic test audio and clean offline state.*

| Welcome (Gece) | Appearance (Kağıt) | Library | Local Audio (SAF) |
|---|---|---|---|
| ![Welcome screen in Gece dark theme](docs/assets/screenshots/home-welcome-gece.png) | ![Appearance screen in Kağıt light theme](docs/assets/screenshots/appearance-kagit.png) | ![Library screen](docs/assets/screenshots/library-gece.png) | ![Local audio via SAF](docs/assets/screenshots/local-audio-gece.png) |

---

## Features

- **Local-first & private** — No account required, no developer analytics, no ads, and no crash reporting. Your library, playlists, likes, history, and preferences live in app-private storage on your phone.
- **Native background playback** — Kotlin/JNI bridge driving Android Media3 / ExoPlayer (`WhytifyMediaService`, `foregroundServiceType="mediaPlayback"`) with lock-screen and headset MediaSession controls, AudioFocus handling, and paused-state restoration without unexpected autoplay.
- **Local audio & SAF** — Plays MP3, FLAC, M4A, AAC, WAV, OGG, and Opus via Android's Storage Access Framework (`ACTION_OPEN_DOCUMENT` / `ACTION_OPEN_DOCUMENT_TREE`) and optional `READ_MEDIA_AUDIO` on Android 13+. Never requests `READ_EXTERNAL_STORAGE`, `WRITE_EXTERNAL_STORAGE`, or `MANAGE_EXTERNAL_STORAGE`, and never modifies your original audio files.
- **Online discovery & providers** — Anonymous YouTube / YouTube Music search and discovery (`home_discover` can be disabled in Settings → Customize → Home), plus optional opt-in providers: Audius, Jamendo (bring your own Client ID), and Internet Archive.
- **Library organization** — Playlists, smart playlists, liked songs, listening history, queue management, duplicate detection, and public playlist imports from Spotify and Apple Music links.
- **Lyrics, podcasts & internet radio** — Opt-in synchronized lyrics (YouTube Music / LRCLIB, with optional on-demand translation), opt-in podcasts (iTunes search + RSS feeds), and opt-in internet radio (Radio Browser).
- **Themes & artwork accents** — **Gece** (dark) and **Kağıt** (light) themes with dynamic artwork-derived accent colors, matching edge-to-edge status/navigation bars for both gesture and three-button navigation, and reduced-motion/low-power support.
- **Audio customization** — Equalizer, bass boost, speed/pitch controls, and playback preferences.
- **Manual backup & restore** — Export and restore unencrypted JSON backups (`whytify-backup` v2) covering settings, playlists, smart playlists, liked songs, listening history, podcast subscriptions, and saved queue. OS cloud backup (`android:allowBackup="false"`) is disabled.

> *Whytify is an independent open-source project and is not affiliated with, endorsed by, or authorized by YouTube, Google, Spotify, Apple, LRCLIB, or any listed provider. Third-party services are governed by their own terms and availability.*

---

## Installation

### Requirements
- **Android 8.0 (API 26) or newer**
- **64-bit ARM (`arm64-v8a`) device** *(32-bit ARM and x86/x86_64 APKs are not published)*

### Download & Verify
Download **`Whytify-v1.0.0-arm64.apk`** and **`SHA256SUMS.txt`** from [GitHub Releases](https://github.com/suyashyadav21/Whytify-mobile/releases).

Verify the APK checksum (PowerShell 5.1):
```powershell
Get-FileHash -Algorithm SHA256 .\Whytify-v1.0.0-arm64.apk
```
Expected `v1.0.0` SHA-256:
```
22605735EC426F2623647023A104A2257B3DA3608C1A4B538FDBC05D4E81F798
```

Verify the signing certificate fingerprint (`apksigner` from Android SDK Build Tools):
```powershell
apksigner verify --print-certs .\Whytify-v1.0.0-arm64.apk
```
Expected production certificate SHA-256:
```
8ede08a7d5c22479e29eec25c276d3fad5c5eac36607b97e84891cef2d38e340
```

> **Note:** Android will prompt you to allow installing apps from your browser or file manager when sideloading an APK.

---

## Privacy & Security

- **Android Privacy Notice:** [docs/PRIVACY_MOBILE.md](docs/PRIVACY_MOBILE.md) *(documents startup requests, default-on Home discovery, optional third-party connections, permissions, unencrypted backup exports, and data deletion)*
- **Desktop Privacy Notice (inherited):** [docs/PRIVACY.md](docs/PRIVACY.md)
- **Security Policy:** [SECURITY.md](SECURITY.md)

---

## Known Limitations & Tested Android Versions

- **Android 17 (API 37, 4 KiB):** Directly verified with signed production `Whytify v1.0.0` (`SM-A176B`).
- **Android 16 (API 36, native ARM64 16 KiB):** Directly verified with signed production `Whytify v1.0.0` (`SM-A566B`, `PAGE_SIZE=16384`, `pageSizeCompat=0`).
- **Android 15 (API 35, 3-button nav):** Verified on development RC8 (identical inset/layout architecture).
- **Android 8.1 (API 27):** Partial development coverage only (install, launch, SAF file descriptor); active/background playback is **not verified / deferred**.
- **API 26 and API 28–34:** No direct runtime coverage. Universal compatibility across every Android version or OEM skin is not claimed.
- **ARM64 only:** `armeabi-v7a` and `x86_64` APKs are not provided.
- **Desktop-only features not active on Android:** `yt-dlp`, Discord Rich Presence, Listen Together, and OS Keyring scrobbling (`ListenBrainz` / `Last.fm`).

---

## Tech Stack

- **UI & Core:** Rust + Dioxus 0.7 Mobile
- **Android Playback & Storage:** Kotlin/JNI, Media3 / ExoPlayer `1.5.1`, Android Storage Access Framework
- **Styling:** Tailwind CSS (compiled to `assets/main.css`)

---

## Build from Source (Windows PowerShell 5.1)

Requires Rust `1.95.0` (`aarch64-linux-android` target), `dioxus-cli 0.7.10`, Temurin JDK 17, Android SDK (API 35 + Build Tools 36.0.0), and NDK `28.2.13676358`. See [docs/BUILD.md](docs/BUILD.md) for setup details.

```powershell
cargo fmt --check
cargo clippy --bin whytify -- -D warnings
cargo test
node scripts/test-dom.cjs
.\scripts\build-android.ps1 -Release
```

`scripts\build-android.ps1 -Release` outputs an **unsigned** ARM64 release APK (`app-release-unsigned.apk`). Align with `zipalign -f -P 16 4` and sign with your own keystore via `apksigner sign`.

---

## Contributing

Bug reports and pull requests are welcome. Please keep privacy intact (document every outbound network destination in [docs/PRIVACY_MOBILE.md](docs/PRIVACY_MOBILE.md)), avoid adding telemetry or broad storage permissions, and **never post personal data, tokens, passwords, or exported backup files in public Issues**.

---

## Provenance & Licensing

Whytify Mobile is derived from Whytify Desktop, which started as a fork of [OpenWave](https://github.com/bebeyat/openwave) (`Copyright (c) 2026 meganek31`, MIT).

- **License:** [LICENSE](LICENSE) (MIT)
- **Attribution:** [NOTICE.md](NOTICE.md)
- **Third-party notices:** [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)
- **Repository:** https://github.com/suyashyadav21/Whytify-mobile
