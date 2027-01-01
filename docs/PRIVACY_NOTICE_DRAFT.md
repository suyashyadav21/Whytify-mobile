# Whytify Mobile — Privacy Notice

> **Status:** Final text prepared for **Whytify `1.0.0`** (`com.suyashyadav21.whytify`). Effective date remains pending actual public release publication.

**Effective date:** TBD (set on public release date)  
**App:** Whytify (`com.suyashyadav21.whytify`)  
**Platform:** Android (8.0 / API 26 and newer)  
**Developer:** Independent open-source project (`https://github.com/suyashyadav21/Whytify-mobile`)

## Summary

Whytify is a **local-first, ad-free music player with no account, no analytics, no telemetry, and no crash reporting**. We do not run a central server for your library, playlists, listening history, or preferences.

## What Stays on Your Device

Stored privately inside the app's sandboxed storage (`Context.getFilesDir()/whytify`):

- Library metadata, playlists, smart playlists, liked songs, listening history, podcast subscriptions, and saved queue state.
- App appearance, playback, and feature preferences.
- `android-uris.json` mapping local track IDs to Android `content://` URIs granted by you.
- Local artwork thumbnails, lyrics cache, and optional downloaded tracks.

**Backup exclusion & manual export:** Android OS cloud backup and device-to-device transfer are **disabled** (`android:allowBackup="false"`, plus `backup_rules.xml` and `data_extraction_rules.xml`). Your data only leaves your device if you explicitly export a backup file from **Settings → Storage**. Exported backup JSON files contain your settings, library (playlists, smart playlists, liked songs, listening history), podcast subscriptions, and saved queue, and are **unencrypted** — store them safely.

**Third-party services & terms:** Online playback, search, discovery, cover art, lyrics, imports, podcasts, radio, and sharing connect directly to external services governed by their own privacy policies and terms of service. Whytify is independent and not affiliated with YouTube, Google, Spotify, Apple, LRCLIB, or any listed provider.

## Local Audio Files & Permissions

- **Android 13+**: Optional `READ_MEDIA_AUDIO` runtime permission for MediaStore audio discovery, plus Storage Access Framework (SAF) for chosen files/folders.
- **Android 8–12**: SAF only (`ACTION_OPEN_DOCUMENT` / `ACTION_OPEN_DOCUMENT_TREE`).
- Whytify **never** requests `READ_EXTERNAL_STORAGE`, `WRITE_EXTERNAL_STORAGE`, or `MANAGE_EXTERNAL_STORAGE`.
- Whytify **never** modifies, renames, copies, or deletes your personal audio files without your explicit action.
- **Notifications / Foreground Service**: `POST_NOTIFICATIONS`, `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, and `WAKE_LOCK` are used solely to keep music playing with lock-screen and headset controls.
- **Network**: `INTERNET` and `ACCESS_NETWORK_STATE` are used solely for optional online streaming, search, discovery, cover art, lyrics, imports, podcasts, radio, and sharing features listed below.

## Direct Network Connections (No Intermediary Whytify Server)

When you use online features, your device connects directly to those third-party services (which can see your IP address like any website):

- **YouTube / YouTube Music (anonymous, no login)**: Catalog search, Home discovery rows (optional), stream lookup (`www.youtube.com` / `music.youtube.com`), and audio streams (`*.googlevideo.com` via loopback proxy).
- **Cover art**: `i.ytimg.com`, `*.ggpht.com`, `*.googleusercontent.com`, `*.sndcdn.com`, `*.audius.co`, `*.jamendo.com`, `*.archive.org` (HTTPS only, strict host allowlist, no redirects on Android prefetch).
- **Optional features (off by default)**:
  - **Lyrics**: `music.youtube.com` / `lrclib.net` (only if Lyrics is enabled); `translate.googleapis.com` (only if you enable Translate).
  - **Playlists & shares**: `open.spotify.com` / `api-partner.spotify.com` / `itunes.apple.com` / `music.apple.com` when importing links; public Nostr relays (`relay.damus.io`, `nos.lol`, `relay.primal.net`, `nostr.mom`, `relay.nostr.net`) only when you explicitly share or join a Listen Together session. Shared playlists are **public** on those relays.
  - **Alternative providers**: Audius (`api.audius.co`), Jamendo (`api.jamendo.com`, requires your own Client ID), Internet Archive (`archive.org`), Internet Radio (`*.api.radio-browser.info` + user-selected station hosts), Podcasts (`itunes.apple.com` + user-subscribed RSS/audio hosts).
- **Desktop-only features (not active on Android)**: `yt-dlp`, Discord Rich Presence, and OS Keyring scrobbling (`ListenBrainz` / `Last.fm`).

## Data Deletion

- You can remove playlists, likes, history, downloads, and cached artwork directly inside the app.
- You can reset app-managed data from **Settings → Storage**, or clear app storage / uninstall via Android Settings. Removing a track from Whytify's library never deletes your original audio file on the device.

## Children's Privacy

Whytify does not collect personal data from anyone, including children.

## Changes & Contact

Updates to this notice will be published in the project repository alongside release notes.

- **Security & sensitive privacy reports:** GitHub Private Vulnerability Reporting (`https://github.com/suyashyadav21/Whytify-mobile/security/advisories/new`).
- **General privacy questions:** GitHub Issues (`https://github.com/suyashyadav21/Whytify-mobile/issues`).
