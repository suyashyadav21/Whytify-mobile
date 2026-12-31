# Phase 8.5C — Final owner decisions, privacy notice & signing prep

Date: 2027-01-01 (Asia/Calcutta). Baseline: `0344ccf` on `r7-release-hardening`.  
**No keystore generated, no source modified, no package ID changed, no privacy notice published.**

## 1. Proposed production release configuration (for owner sign-off)

- **Application ID:** `com.suyashyadav21.whytify` (display name: `Whytify`)
- **Version name:** `1.0.0`
- **Version code:** `1` (confirm no prior `com.suyashyadav21.whytify` package history exists)
- **ABI:** `arm64-v8a` release APK (no `-LifecycleDiagnostics`)
- **Distribution:** GitHub Releases (with `SHA256SUMS.txt`)
- **Signing:** Dedicated offline production keystore (never in repo)

## 2. Recommended signing-key configuration & owner-operated commands

**Recommendation:** **PKCS12 keystore, RSA 4096-bit key, SHA256withRSA, 10,000-day (~27 yr) validity.** Widely supported across every Android API 26–37 tool (`keytool`, `apksigner`, Gradle, Play Store upload if ever needed), zero curve-compatibility edge cases.

Run these **yourself** on your local trusted machine **outside** `C:\Projects\Whytify-mobile`. **Never paste passwords into chat, scripts, command-line arguments, or Git.**

### A. Create keystore (prompts interactively for passwords)
```powershell
New-Item -ItemType Directory -Force -Path "$env:USERPROFILE\WhytifySigning" | Out-Null
keytool -genkeypair `
  -v `
  -keystore "$env:USERPROFILE\WhytifySigning\whytify-release.jks" `
  -storetype PKCS12 `
  -alias whytify-release `
  -keyalg RSA `
  -keysize 4096 `
  -sigalg SHA256withRSA `
  -validity 10000
```

### B. Inspect public certificate fingerprint (safe to record in release notes)
```powershell
keytool -list -v -keystore "$env:USERPROFILE\WhytifySigning\whytify-release.jks" -alias whytify-release
```

### C. Verify a signed release APK
```powershell
apksigner verify --print-certs .\dist\Whytify-1.0.0-arm64.apk
```

### D. Encrypted offline backups
- Store **two independent encrypted copies** of `whytify-release.jks` and its credentials (e.g., encrypted USB drive + password manager attachment / offline vault).
- Losing this key permanently prevents in-place updates to `com.suyashyadav21.whytify`.

## 3. Complete privacy notice for owner review (NOT yet approved)

Source: [docs/PRIVACY_NOTICE_DRAFT.md](../PRIVACY_NOTICE_DRAFT.md) (verbatim current draft):

> **Effective date:** TBD (at public release)  
> **App:** Whytify Mobile (`com.suyashyadav21.whytify` after production cutover; currently `com.suyashyadav21.whytify.poc`)  
> **Developer:** Independent open-source project (`https://github.com/suyashyadav21/Whytify-mobile`)
>
> **Summary:** Whytify Mobile is a **local-first, ad-free music player with no account, no analytics, no telemetry, and no crash reporting**. We do not run a central server for your library, playlists, listening history, or preferences.
>
> **What Stays on Your Device:** Stored privately inside `Context.getFilesDir()/whytify`: library metadata, playlists, smart playlists, liked songs, listening history, queue state, preferences, `android-uris.json`, local artwork thumbnails, lyrics cache, and optional downloaded tracks.
>
> **Backup exclusion & manual export:** Android OS cloud backup and device-to-device transfer are **disabled** (`android:allowBackup="false"`, `backup_rules.xml`, `data_extraction_rules.xml`). Your data only leaves your device if you explicitly export a backup file from **Settings → Storage**. Exported backup JSON files are **unencrypted** and stored wherever you choose, so keep them safe.
>
> **Third-party services & terms:** Online playback, search, discovery, cover art, lyrics, imports, podcasts, radio, and sharing connect directly to external services governed by their own privacy policies and terms of service. Whytify is independent and not affiliated with YouTube, Google, Spotify, Apple, LRCLIB, or any listed provider.
>
> **Local Audio Files & Permissions:** Android 13+: optional `READ_MEDIA_AUDIO` + SAF. Android 8–12: SAF only. Never requests `READ_EXTERNAL_STORAGE`, `WRITE_EXTERNAL_STORAGE`, or `MANAGE_EXTERNAL_STORAGE`. Never modifies, renames, copies, or deletes your personal audio files without your explicit action. Notification/FGS (`POST_NOTIFICATIONS`, `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `WAKE_LOCK`) are used solely for playback controls. Network (`INTERNET`, `ACCESS_NETWORK_STATE`) is used solely for optional online features.
>
> **Direct Network Connections:** YouTube / YouTube Music (anonymous, no login), `*.googlevideo.com` via loopback proxy, cover art hosts (HTTPS only, strict host allowlist, no redirects on Android prefetch), optional Lyrics (`music.youtube.com` / `lrclib.net` / `translate.googleapis.com`), optional Playlist imports (`open.spotify.com` / `api-partner.spotify.com` / `itunes.apple.com` / `music.apple.com`), optional public Nostr relays for Share/Listen Together, optional Audius / Jamendo / Internet Archive / Radio / Podcasts. Desktop-only features (`yt-dlp`, Discord RPC, OS Keyring scrobbling) are inactive on Android.
>
> **Data Deletion:** Remove items in-app, reset app-managed data from **Settings → Storage**, or clear storage / uninstall in Android Settings. Removing a track never deletes your original audio file.
>
> **Children's Privacy:** Does not collect personal data from anyone, including children.
>
> **Changes & Contact:** Updates published in the repository alongside release notes. Report privacy/security issues via the repository's private security advisory channel.

### Decisions needed before approving the privacy notice
1. **Effective date:** Confirm release date to replace `TBD`.
2. **Contact method:** Confirm whether GitHub Private Security Advisories alone suffices, or specify a public contact email (none invented here).
3. **Wording sign-off:** Confirm accurate wording on unencrypted backup exports, zero developer telemetry, third-party terms/content-access disclaimers, and desktop-vs-Android feature scope.

## 4. Exact actions awaiting explicit owner approval

1. **Vivo `V2407` (API 35)** RC7 smoke test (optional/recommended, free, owned).
2. **Android Device Streaming** (free 30 min/month Spark tier) for **16 KiB ARM64** (`getconf PAGE_SIZE` = `16384`) and **API 26–28** check (or AWS Device Farm free tier).
3. **Approve privacy notice** decisions above.
4. **Confirm `v1.0.0` / `versionCode = 1`** and generate the offline production keystore locally.
5. **Authorize package cutover** (`com.suyashyadav21.whytify.poc` → `com.suyashyadav21.whytify`) and the final signed `v1.0.0` release build.
