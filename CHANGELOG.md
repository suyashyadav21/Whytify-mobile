# Changelog

All notable changes to Whytify are documented here.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.3.0] - 2026-12-13

### Added

- Pluggable `MusicProvider` trait and ID router supporting YouTube Music, SoundCloud, local files, Audius, Jamendo (user Client ID), and Internet Archive (all opt-in, off by default).
- Generalized provider fallback when a primary stream fails (SoundCloud first, then enabled providers, capped at 2 providers under a 4s deadline with strict similarity/variant-marker checks).
- Per-provider health indicator (`ProviderHealth`) in Settings showing each provider's status (Idle, Healthy with last success time, or last error).
- Source pills on search result rows (and non-YouTube tracks in queue/library/playlists), with `"YouTube Music"` section grouping when provider sections are present.
- Audio output-device picker in Settings > Playback and the player bar, with automatic fallback to the system default when the selected device disconnects.
- A–B loop (`B` shortcut and player-bar indicator) with precise JS-bridge loop-back and automatic reset on track change.
- Parametric EQ mode (up to 8 bands with Low/Peak/High filters, frequency, Q, preamp, saveable curves, and automatic clipping guard).
- Per-playlist effect presets applied transiently when playing a playlist without modifying `settings.json`, and restored afterwards unless manually edited.
- Automatic retries (with a Try again action) when Spotify's playlist continuation endpoint transiently fails past 100 tracks.
- ReplayGain / loudness normalization (Off / Track / Album + preamp, targeting `-14 LUFS`) in Settings > Playback: reads local `REPLAYGAIN_*` tags (converting `-18 LUFS` tag gains by `+4 dB` to match `-14 LUFS`), measures untagged local files on play/prefetch in a low-priority background cache (`loudness-cache.json`), uses optional InnerTube loudness metadata for YouTube streams and downloads, caps positive gain at `+3 dB` when peak is unknown (and prevents clipping when peak is known), and pauses real-time leveling whenever ReplayGain data is active.
- Depth-1 playlist folders (`library.json` v2): create, rename, and delete folders without deleting their playlists, and move playlists in/out via menu or drag-and-drop in the sidebar and Library.
- Playlist export to M3U8 (UTF-8 with local paths, `music.youtube.com` URLs, and source comments) and Excel-ready UTF-8 BOM CSV with formula-injection neutralization (preserving safe `[A-Za-z0-9_-]` track IDs).
- Smart playlists (`library.json` v3) with live `O(n)` rule evaluation over saved library tracks (liked, play count, last played, artist, duration, source; AND/OR, sort, limit) and unbounded per-track `track_stats` seeded from play history.
- Duplicate finder and safe merge (`library.json` v4): bucketed `O(N)` detection skipping live/remix/remaster variants, explicit user selection across mixed sources, pre-merge library-only backups (last 5 kept, wiped by Delete all my data), exact Undo, and `merged_into` tracking so merged duplicates are not re-added.
- Watched local music folders (`settings.json` v8, `library.json` v5): configure watched folders in Settings > Storage with a 10-second delayed low-priority startup scan, manual Scan now / Cancel with progress, `50,000`-file and depth-`12` safety caps, symlink/hidden/temp skipping, offline-folder preservation, unique moved/renamed track relinking, `"Missing"` track badges, and confirmation-gated missing-track cleanup.
- Safe local audio tag editor (`settings.json` v9): edit title, artist, album, year, track number, and JPEG/PNG cover art (<= 10 MB, optional 1000 px downscale) on MP3, M4A, and FLAC files via `.whytify-tmp` write -> re-read verify -> optional backup in `tag-backups/` (capped at 20 files / 200 MB, default ON) -> atomic replace, preserving ReplayGain and unknown tags, with playing-file stop-and-save prompt, lock-error Retry, and automatic library + loudness cache updates.
- Opt-in music scrobbling (`settings.json` v10) for ListenBrainz (HTTPS-only configurable server) and Last.fm (browser `auth.getToken` / `auth.getSession` desktop flow): dedicated `ScrobbleTracker` (half-track or 4-minute threshold, ignores seeks/pauses, handles repeats, uses original track metadata on fallback), OS keychain secret storage via Windows Credential Manager (`keyring`), persistent privacy-safe `scrobble-queue.json` with batching, exponential backoff, `429`/`Retry-After` handling, and Settings > General scrobbling cards.
- Opt-in Internet Radio (`settings.json` v11, `library.json` v6): Radio Browser directory discovery & search (name, tag, country, language, top-voted) hiding HLS streams, `.pls`/`.m3u` safe resolver, public-IP pinned HTTP/HTTPS proxy streaming (blocking private IPs on all hops/redirects), ICY metadata stripping & live player-bar display, favorite station snapshots, and full exclusion from music stats, lyrics, scrobbling, ReplayGain, and downloads.
- Opt-in Podcasts (`settings.json` v12, `podcasts.json` v1): iTunes Search API directory, RSS/Atom feed subscriptions with charset decoding and safe `roxmltree` parsing (`allow_dtd: false`, `nodes_limit`, HTML stripped to plain text), conditional GET (`ETag` / `If-Modified-Since`), backend cover art caching (JPEG/PNG/WebP/GIF magic-byte & dimension validated, SVG rejected), Range-capable public-IP pinned streaming (with non-Range detection), 1 GB-capped episode downloads with free-space check, per-episode resume & >=95% played tracking, transient per-podcast playback speed, 12 s delayed sequential launch refresh, OPML import (500-feed cap + confirmation) / export, and full exclusion from music stats, lyrics, scrobbling, ReplayGain, and shares.
- Real Windows Core Audio output-device disconnect detection (`IMMNotificationClient` on a dedicated COM thread, live-toggled with "Pause when headphones are unplugged"): pauses playback cleanly with a toast when the active output endpoint is unplugged, disabled, or disconnected (including Bluetooth headsets), while ignoring new plugs, manual output switches, non-active removals, startup, and sleep/resume settle windows.
- Opt-in system-wide global hotkeys (`settings.json` v13) in Settings > Keyboard shortcuts (OFF by default, powered by `dioxus-desktop` / Win32 `RegisterHotKey`, no low-level keyboard hooks): supports Play/Pause, Next, Previous, Volume up/down (5%), Mute, and Show/Hide window (restoring minimized/tray windows), with physical-key recording, conflict/reserved-combo validation, per-binding registration error reporting, and suggested `Ctrl+Alt+<non-letter>` defaults.

### Known Issues

- M4A tag editing is **experimental** (no real M4A fixture test yet; pre-edit backups in `tag-backups/` are enabled by default).

## [0.2.6] - 2026-11-30

### Added

- Paste a YouTube or YouTube Music link (`watch?v=`, `youtu.be`, Shorts) into search: OpenWave
  finds that song and plays it right away.

## [0.2.5] - 2026-11-25

### Added

- **Listen together** (the people button in the player bar): start a session and send the link, and
  friends who open it hear the same song at the same moment. Play, pause, seek and skip follow the
  host; guests' "Add to queue" goes to the host's queue. No account and no OpenWave server: the
  session runs over the same public relays as share links
  ([#43](https://github.com/bebeyat/openwave/issues/43)).
- Opening an invite link in a browser starts OpenWave and joins the session right away.

## [0.2.4] - 2026-11-24

### Added

- Download queue in **Library > Downloads**: the song downloading now (with its own progress bar and
  percent), the songs waiting and the ones that failed (with the reason), each in its own section. Every
  song can be cancelled or removed, failed ones retried one by one or all at once. The header shows overall
  progress, download speed and an estimate of the time left, with **Pause**, **Resume** and **Cancel all**
  ([#40](https://github.com/bebeyat/openwave/issues/40)).
- While songs download, the sidebar shows the progress above **Settings**; click it to open the queue.

### Changed

- Clicking the progress ring on a list now opens the download queue instead of cancelling all downloads.

## [0.2.3] - 2026-11-24

### Fixed

- In the EU, searching for artists, albums and playlists, opening artist pages, and the **Recommended for you**
  and **Mixes for you** sections failed with "The server sent an unexpected answer". YouTube Music showed its
  cookie consent page instead of answering; OpenWave now skips it
  ([#37](https://github.com/bebeyat/openwave/issues/37)).

### Changed

- Dependency updates.

## [0.2.2] - 2026-11-24

### Fixed

- The tray menu works again: **Play/Pause**, **Next**, **Previous**, **Show OpenWave** and **Quit** did nothing
  when clicked ([#33](https://github.com/bebeyat/openwave/issues/33)).
- Searching for artists, albums and playlists failed with "Could not reach the internet" while song search
  still worked. YouTube Music started refusing the connection OpenWave used; it now connects in a way it
  accepts ([#33](https://github.com/bebeyat/openwave/issues/33)).

### Changed

- Dependency updates and fixes for new RustSec advisories.
- macOS builds are made again (the build machine they used was retired).

## [0.2.0] - 2026-10-20

### Added

- Sound: 10-band equalizer with built-in and saved curves, distortion, loudness levelling, crossfade and a
  visualizer in the fullscreen player.
- Sleep timer: any length from a stepper or typed minutes, or "end of song", with a live countdown.
- Mini player (P): a small always-on-top window; when the pointer leaves it shows the current lyric line.
- System tray with "keep playing in the tray when closed"; media keys and system media controls on macOS and
  Linux too.
- Ctrl+K command palette, listening stats page and sorting in library lists.
- Backup and restore of settings and library in one file; your own CSS in Customize.
- Lyrics: YouTube Music's own timed lyrics first (LRCLIB as fallback), a per-song timing offset, translation,
  right-to-left lines and a disk cache.
- Import: Apple Music albums and playlists, Spotify playlists past 100 songs, and Liked Songs and playlists from
  your own Spotify account (PKCE with your own Client ID).
- SoundCloud search and playback, also used as a fallback when a YouTube song cannot be played.
- Downloads export to a folder as tagged `.m4a` files with covers.
- Search falls back to yt-dlp when YouTube Music does not answer.

### Changed

- Recommendations learn from songs you skip in their first seconds.
- Karaoke fill of a lyric line lasts until the next line starts.
- Changes in Settings > Sound effects apply to the playing song at once.

### Fixed

- The window's close button saves the queue and installs a downloaded update before quitting.

## [0.1.4] - 2026-10-20

### Fixed

- Playlists that contain a song without an artist page (for example the video charts on Home) opened with
  "unexpected response from the server". They now open; only a row that cannot be read at all is skipped.
- Playlist songs read this way keep their length.
- Settings > About no longer shows "unverified" as the version of a yt-dlp found on the computer.

## [0.1.3] - 2026-10-20

### Fixed

- Settings > About shows whether OpenWave itself has an update, with **Check for updates** and **Update** for the
  app (the buttons there were only for yt-dlp).
- The yt-dlp check no longer reports the installed version as a new one when yt-dlp answers slowly.
- Updating an all-users install (under Program Files) updates that copy instead of adding a per-user one.

## [0.1.2] - 2026-10-19

### Fixed

- Seeking: the position and volume bars show the right place again and a quick click on the bar seeks (0.1.1 kept
  the fill and the handle at the start).

## [0.1.1] - 2026-10-19

### Added

- Home: localized Discover rows (new releases, trending songs, charts, moods) for your country and language.
- Lyrics: word-by-word karaoke highlight with glow and smooth line transitions in full screen.
- Liked Songs pinned at the top of the sidebar playlists.
- Language picker uses the app menu and shows flags.
- Share links: "Share" on a playlist or in a song menu makes a short link (`https://openwave.pages.dev/#<id>`,
  38 characters whatever the list length) and copies it. Opening it starts OpenWave on the playlist preview
  (or plays the song); without OpenWave the page lists the songs. Lists are stored on public Nostr relays,
  no OpenWave server or account (see docs/PRIVACY.md). Clicking a song on the share page plays the list from
  that song in OpenWave.
- Automatic updates from GitHub releases. The installed Windows app downloads and verifies the new installer in
  the background and installs it from the **Update** button or when it closes; other builds link to the release.
  Can be turned off in Settings > General.

### Fixed

- macOS and Linux: audio plays (the window origin is allowed by the local proxy), the native yt-dlp build is
  downloaded and made executable, and a second copy of the app no longer starts.
- The queue and library are saved when the window closes.
- Data safety: local files list and downloads are written atomically; a damaged library is set aside with a
  notice; deleting all data stops downloads first.
- Search keeps "&" (R&B); album and artist pages reload when you switch between them; repeat-one skips a
  song that cannot play; fast shortcut presses are no longer dropped.
- Spotify rate limits are no longer reported as a private playlist.
- The title bar stays readable over bright and dark covers.

## [0.1.0] - 2026-10-17

First public version.

### Added

- Desktop music player for Windows 10/11 (x64), with experimental macOS (Apple Silicon) and Linux (x86_64)
  builds. Built with Rust and Dioxus 0.7.
- Interface in 15 languages; light and dark themes, accent colours from album covers, custom playlist covers
  and layout options.
- Search and playback of the YouTube Music catalog without any account, through a local loopback audio proxy;
  Home with recommendations, genre rows and personal mixes; artist, album and playlist pages; artist radio.
- Library: playlists, liked songs, listening history and local music files (MP3, M4A, FLAC and more, with tags
  and embedded covers); multi-select to queue, save, download or remove songs.
- Import of Spotify (public embed page, no account) and YouTube / YouTube Music playlist links, with preview
  and a report of songs that could not be matched.
- Offline downloads of songs, playlists or likes, with progress and cancellation.
- Sound effects: speed, pitch, reverb and bass boost, with presets such as *Slowed + reverb* and *Nightcore*.
- Queue, fullscreen player, optional synced lyrics from LRCLIB, optional Discord status, keyboard shortcuts,
  and Windows media keys and system media overlay.
- Optional yt-dlp audio engine, downloaded on request from the official release and verified by SHA-256.
- All data stored locally (for example `%APPDATA%\OpenWave` on Windows), with a wipe option; no telemetry,
  no analytics.
- Windows installer and portable zip, macOS app zip and Linux tarball, with SHA-256 checksums.

[Unreleased]: https://github.com/bebeyat/openwave/compare/v0.2.2...HEAD
[0.2.2]: https://github.com/bebeyat/openwave/compare/v0.2.0...v0.2.2
[0.2.0]: https://github.com/bebeyat/openwave/compare/v0.1.4...v0.2.0
[0.1.4]: https://github.com/bebeyat/openwave/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/bebeyat/openwave/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/bebeyat/openwave/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/bebeyat/openwave/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/bebeyat/openwave/releases/tag/v0.1.0
