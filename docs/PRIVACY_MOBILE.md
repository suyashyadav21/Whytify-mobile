# Whytify Mobile — Privacy Notice

> **Status:** Final text prepared for **Whytify `1.0.0`** (`com.suyashyadav21.whytify`). Effective date remains pending actual public release publication. This notice is published alongside the repository and release notes (it is **not** bundled inside the APK). For inherited desktop details, see [docs/PRIVACY.md](PRIVACY.md).

**Effective date:** TBD (set on actual public release date)  
**App:** Whytify (`com.suyashyadav21.whytify`)  
**Platform:** Android (8.0 / API 26 and newer)  
**Developer:** Independent open-source project (`https://github.com/suyashyadav21/Whytify-mobile`)

## Summary

Whytify is a **local-first, ad-free music player with no account, no developer analytics, no telemetry, and no crash reporting**. We do not run a central server for your library, playlists, listening history, or preferences. However, **when online features are active (including Home discovery, which is on by default), your device communicates directly with third-party services** listed below.

## What Is Stored on Your Device

Stored privately inside the app's sandboxed storage (`Context.getFilesDir()/whytify`):

- Library metadata, playlists, smart playlists, liked songs, listening history, podcast subscriptions, and saved queue state.
- App appearance, playback, and feature preferences.
- `android-uris.json` mapping local track IDs to Android `content://` URIs granted by you.
- Local artwork thumbnails, lyrics cache, and optional downloaded tracks.

**Backup exclusion & manual export:** Android OS cloud backup and device-to-device transfer are **disabled** (`android:allowBackup="false"`, plus `backup_rules.xml` and `data_extraction_rules.xml`). If you choose to export a backup from **Settings → Storage**, the exported JSON file contains your settings, library (playlists, smart playlists, liked songs, listening history), podcast subscriptions, and saved queue, and is **unencrypted** — store it safely.

## Automatic & Direct Network Connections

Whytify connects directly to external services (with no intermediary Whytify server). Those services receive normal network metadata such as your IP address and process requests under their own privacy policies and terms of service:

- **Enabled by default (no login):**
  - **Startup visitor identifier (`www.youtube.com/youtubei/v1/visitor_id`):** Once at launch and roughly every 2 hours, sends an anonymous client context (no cookies, no account, no song) to obtain an anonymous visitor ID required for stream lookup.
  - **Home discovery (`music.youtube.com`, `home_discover` ON by default):** Sends your app language and device region (never your history or likes) at most every 6 hours to fetch discovery rows. You can turn this off under **Settings → Customize → Home**.
  - **Stream lookup & prefetch (`www.youtube.com/youtubei/v1/player`):** When playing a song — and ahead of time for the next two queue entries, the "continue where you left off" song, and the first Home cards — sends the track ID, anonymous client context, and anonymous visitor ID to resolve stream addresses (audio is not pre-downloaded during lookup).
  - **Catalog search & playback (`music.youtube.com`, `*.googlevideo.com`):** Sends search terms or item IDs when you search or browse; streams audio over HTTPS port 443 through the loopback proxy.
  - **Cover art:** `i.ytimg.com`, `*.ggpht.com`, `*.googleusercontent.com`, `*.sndcdn.com`, `*.audius.co`, `*.jamendo.com`, `*.archive.org` (HTTPS only, strict host allowlist, no redirects on Android prefetch).
- **Off by default (opt-in only):**
  - **Lyrics:** `music.youtube.com` / `lrclib.net` (only if Lyrics is enabled; sends title, artist, album, duration); `translate.googleapis.com` (only if you enable Translate for the current song).
  - **Playlist imports:** `open.spotify.com` / `api-partner.spotify.com` / `itunes.apple.com` / `music.apple.com` only when you explicitly import a link.
  - **Alternative providers:** Audius (`api.audius.co`), Jamendo (`api.jamendo.com`, requires your own Client ID), Internet Archive (`archive.org`).
  - **Internet Radio & Podcasts:** `*.api.radio-browser.info` / `itunes.apple.com`, plus user-selected station streams, RSS feeds, and media enclosures. **Both HTTPS and plain HTTP** are supported for user-selected external radio and podcast hosts; plain HTTP requests are unencrypted on the network.
  - **Playlist sharing (public Nostr relays):** If you explicitly share a playlist or open a share link, the app uses public relays (`relay.damus.io`, `nos.lol`, `relay.primal.net`, `nostr.mom`, `relay.nostr.net`). Shared playlists are **public** on those relays. Local device audio files are never included. *(Desktop-only Listen Together, `yt-dlp`, Discord Rich Presence, and OS Keyring scrobbling for ListenBrainz/Last.fm are not active on Android.)*

Whytify is independent and not affiliated with YouTube, Google, Spotify, Apple, LRCLIB, or any listed provider.

## Local Audio Files & Permissions

- **Android 13+**: Optional `READ_MEDIA_AUDIO` runtime permission for MediaStore audio discovery, plus Storage Access Framework (SAF) for chosen files/folders.
- **Android 8–12**: SAF only (`ACTION_OPEN_DOCUMENT` / `ACTION_OPEN_DOCUMENT_TREE`).
- Whytify **never** requests `READ_EXTERNAL_STORAGE`, `WRITE_EXTERNAL_STORAGE`, or `MANAGE_EXTERNAL_STORAGE`, and **never** modifies, renames, copies, or deletes your personal audio files without your explicit action.
- **Notifications / Foreground Service**: `POST_NOTIFICATIONS`, `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, and `WAKE_LOCK` are used solely to keep music playing with lock-screen and headset controls.
- **Network**: `INTERNET` and `ACCESS_NETWORK_STATE` are used solely for the direct network features listed above.

## Data Deletion & Retention

- You can remove playlists, likes, history, downloads, and cached artwork directly inside the app, reset app-managed data from **Settings → Storage**, or clear app storage / uninstall via Android Settings.
- Removing a track from Whytify's library never deletes your original audio file on the device.
- **Clearing app data or uninstalling does NOT delete** backup JSON files you exported to external storage or any information previously sent to or shared with third-party services (including public Nostr relays).

## Children's Privacy

Whytify itself does not collect or store personal data from users on any developer server, including children. However, when online features are used, third-party services contacted by the app process network requests under their own privacy policies and age terms.

## Changes & Contact

Updates to this notice will be published in the project repository alongside release notes.

- **Security & sensitive privacy reports:** Use GitHub Private Vulnerability Reporting on the repository (`https://github.com/suyashyadav21/Whytify-mobile/security/advisories/new`), if enabled for the repository.
- **General privacy questions:** Open a GitHub Issue (`https://github.com/suyashyadav21/Whytify-mobile/issues`). **Do not post personal data, tokens, passwords, backups, or sensitive information in public GitHub Issues.**
