# Security Policy

## Supported Versions

Only the **latest released version** of Whytify Mobile receives security fixes.

| Version | Supported |
|---|---|
| `1.0.x` (latest) | yes |
| older / development `.poc` builds | no, please migrate to `1.0.0+` |

## Reporting a Vulnerability

Please **do not open a public Issue** for security vulnerabilities, secrets, personal backups, or sensitive privacy reports.

If Private Vulnerability Reporting is enabled on the repository, submit a report privately at:
<https://github.com/suyashyadav21/Whytify-mobile/security/advisories/new>

If Private Vulnerability Reporting is not currently enabled, contact the maintainer through a minimal non-sensitive public Issue asking for a private contact channel — **never include exploit details, credentials, tokens, passwords, personal data, or backup files in a public Issue**.

Please include the affected version, Android version/device model, steps to reproduce, and expected impact. Whytify is maintained independently by volunteers, so response times vary; verified fixes will be credited in release notes if desired.

## Scope

In scope: the Whytify Android application (`com.suyashyadav21.whytify`), its release APK artifacts, the Kotlin/JNI bridge (`WhytifyAudioBridge.kt`, `SafPickerActivity.kt`, `LocalLibraryScanner.kt`, `WhytifyMediaService.kt`), the local loopback audio proxy, playlist/RSS/OPML parsers, and backup validation/import/export.

Out of scope: vulnerabilities in YouTube, Google, Spotify, Apple, LRCLIB, Audius, Jamendo, Internet Archive, Radio Browser, Nostr relays, or Android System WebView themselves (report those upstream), as well as physical-access scenarios on unlocked devices.

Network destinations are documented in [docs/PRIVACY_MOBILE.md](docs/PRIVACY_MOBILE.md) (Android) and [docs/PRIVACY.md](docs/PRIVACY.md) (inherited desktop).
