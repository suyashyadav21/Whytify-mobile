# Whytify Mobile — R5 Implementation Plan (Online Music Sources & Streaming)

**Status:** R5.1–R5.5 Offline Implementation Complete (Physical Device Acceptance Pending)  
**Date:** 2026-12-20  
**Target Branch:** `r5-online-streaming` (branched from `r4-local-library-wip`; `main` preserved at `35bf273`)  
**Prerequisites:** R2.3.2 (`PlaybackActor` + Media3), R3 (Mobile UI), and R4 (`r4-local-library-wip` checkpoint; device acceptance remains deferred and R4 is not closed)

> **Scope & Governance Notice:** This document is a planning deliverable only. No application source code, desktop repository files, builds, tests, device state, or Git commits were modified during its creation. All R4 source changes, verified Release APK, run manifest, queue backups, and test fixtures remain untouched.

---

## Executive Summary & Decision Summary

Whytify Mobile already shares the vast majority of Whytify Desktop's Rust backend (`src/backend/`), including InnerTube YouTube Music catalog/stream resolution, the loopback HTTP range proxy (`proxy.rs` / `proxy_web.rs`), Audius, Jamendo, Internet Archive, Radio, Podcasts, Lyrics, Palette extraction, and Playlist import. The mobile UI (`MobileShell`, `Home`, `Search`, `Library`, `More`, `NowPlaying`) and `PlaybackActor` (`AndroidStreamResolver`) are already wired to these shared APIs.

What remains for R5 is **verification, targeted Android adaptation, UX/error-state hardening, and closing specific desktop-vs-Android gaps**—prioritizing **YouTube Music** first, followed by opt-in open providers, Radio/Podcasts, and secondary integrations.

### Approved Scope & Architectural Decisions (2026-12-20)

1. **Git Strategy (Executed):** `main` is preserved at its committed R3 baseline (`35bf273`). R4 implementation, scripts, and docs are checkpointed on local branch `r4-local-library-wip` (`3164849`, `ac36238`) with R4 explicitly marked open/deferred. R5 work proceeds on local branch `r5-online-streaming` with no pushes or tags.
2. **SoundCloud (Deferred on Android):** SoundCloud playback, `yt-dlp` fallback paths, Search SoundCloud tab, and `yt-dlp` onboarding/settings controls are hidden/disabled on Android while preserving desktop functionality.
3. **Cache Architecture:** Separate disposable caches (`media_cache` transient streaming, regenerable artwork, `palette.json`, `lyrics/`) using Android `Context.getCacheDir()` (`android::cache_dir()`) from persistent user data (`settings.json`, `library.json`, `session.json`, `android-uris.json`, and explicit authorized offline downloads) in `Context.getFilesDir()/whytify`. Audit cache/download coupling before migrating; never delete existing user downloads or cached data indiscriminately.
4. **Spotify OAuth & Scrobbling (Deferred):** Account OAuth (`SpotifyCard` sign-in) and scrobbling (ListenBrainz / Last.fm) are deferred to a dedicated Keystore + redirect milestone; unsupported Android sign-in controls are hidden while retaining public metadata and playlist link importing.
5. **Sharing & Listen Together:** Basic Android share-sheet and supported link sharing (`ShareDialog`) are scoped for R5.4 with deep-link security review; Listen Together (`ListenDialog`) and its synchronization infrastructure are deferred.
6. **Dependencies & Compliance:** Use existing dependencies only (no new crates, external binaries, or services). Respect provider terms, licensing, and access restrictions; never bypass DRM, authentication, or paid-access controls.

---

## 1. Desktop-to-Mobile Feature Audit

Read-only comparison between `C:\Projects\Whytify` (Desktop) and `C:\Projects\Whytify-mobile` (Mobile) shows that `src/backend/` is **file-for-file identical** except for 7 modified files (`api.rs`, `api_local.rs`, `catalog.rs`, `local_tags.rs`, `mod.rs`, `secrets.rs`, `spotify_auth.rs`) and 1 Android-only module (`android_local.rs`).

### 1.1 Already Functional on Android (Verified or Wired in R2–R3)

| Feature | Mobile Support & Evidence | Key Files & Symbols |
|---|---|---|
| **Mobile Shell & Navigation** | 4-tab shell (`Home`, `Search`, `Library`, `More`), `OnBackPressedCallback` route history | `src/features/mobile.rs` (`MobileShell`, `record_mobile_navigation`), `MainActivity` |
| **Actor-Backed Playback Runtime** | Dedicated `whytify-playback` Tokio thread, `PlaybackSnapshot` / `UiEffect` projection | `src/player/runtime.rs` (`PlaybackActor`, `android_runtime`, `AndroidStreamResolver`), `src/player/state.rs` |
| **Media3 Native Service & Bridge** | `ExoPlayer` + `ForwardingPlayer` + `MediaSessionService` (`WAKE_MODE_LOCAL`, `handleAudioFocus = true`) | `WhytifyMediaService.kt`, `WhytifyAudioBridge.kt` (`load`, `applyLoad`, `onTransportNext/Prev/Play`) |
| **Loopback Cleartext Permission** | Generated `network_security_config.xml` explicitly permits cleartext to `127.0.0.1` | `Dioxus.toml`, `network_security_config.xml` |
| **WebView CSP for Online Media & Art** | Allows `http://127.0.0.1:*` (`media-src`, `connect-src`) and cover hosts (`ytimg`, `ggpht`, `googleusercontent`, `sndcdn`, `audius`, `jamendo`, `archive.org`) | `src/app.rs` (`CSP`) |
| **Home Recommendations & Mixes** | Cached recommendations + mixes, mix deduplication by track-ID membership (verified with cached data in R3) | `src/features/home/page.rs`, `src/features/home/recommend.rs`, `src/features/home/cache.rs` |

### 1.2 Directly Reusable (Shared Rust Backend & UI, Unverified End-to-End on Android)

| Feature | Notes | Key Files & Symbols |
|---|---|---|
| **YouTube Music Catalog & Search** | `ytmapi-rs` over HTTP/1.1 + `rustls_client_config()` (`webpki-roots`), `SOCS=CAI` | `src/backend/catalog.rs` (`ytm_client`, `search_section`, `Catalog`), `catalog_search.rs`, `catalog_discover.rs`, `catalog_moods.rs` |
| **YouTube InnerTube Stream Lookup** | Hedged `VISIONOS` / `ANDROID_VR` / `IOS` chain, visitor ID warming, `url_expiry` | `src/backend/innertube.rs` (`first_working`, `fetch_visitor`, `url_expiry`), `src/backend/media_resolve.rs` (`fetch_stream`, `memo_ttl`) |
| **Loopback HTTP Range Proxy** | `127.0.0.1` ephemeral port, per-launch UUID secret + ticket, `512 KiB` first chunk / `4 MiB` next chunks | `src/backend/media.rs` (`Media::open_with_health`, `Media::resolve`), `src/backend/proxy.rs` (`router`, `bounds`), `src/backend/proxy_web.rs` (`serve_web`) |
| **Audius, Jamendo & Internet Archive** | Native Rust `MusicProvider` impls, HTTPS:443 + public-IP DNS pinning, Settings toggles already mounted | `src/backend/providers/{audius,jamendo,archive}.rs`, `src/features/settings/{general,integrations}.rs` |
| **Artist, Album & Playlist Pages** | Shared Dioxus pages calling `api::artist`, `api::album`, `api::playlist` | `src/features/artist/page.rs`, `src/features/album/page.rs`, `src/features/library/playlist_page.rs` |
| **Online Queue, Prefetch, Retry Policy** | `MAX_FAIL_STREAK = 3`, `failure_step`, `MAX_PREFETCH = 4`, radio end-of-queue | `src/player/policy.rs`, `src/player/runtime.rs` (`spawn_load_task`, `prefetch_next`), `src/player/queue.rs` |
| **Lyrics & Translation** | YTM timed lyrics + LRCLIB (opt-in) + Google Translate + disk cache (`500` songs) | `src/backend/lyrics.rs`, `lyrics_ytm.rs`, `lyrics_cache.rs`, `translate.rs`, `src/features/player/lyrics.rs` |
| **Cover Palette Extraction** | Fetches cover from allowlisted hosts, extracts accent colors, caches `palette.json` | `src/backend/palette.rs`, `src/backend/palette_net.rs` (`allowed_image_url`) |
| **Spotify & Apple Public Link Import** | Embed/Pathfinder/iTunes/Apple Music HTML scraping (no login required) | `src/backend/import.rs`, `import_flow.rs`, `import_spotify_pages.rs`, `import_apple.rs`, `src/features/import/dialog.rs` |
| **Internet Radio & Podcasts Core** | Radio Browser mirrors + ICY metadata stripping; iTunes Podcast Search + RSS/Atom (`roxmltree`) + public-IP pinning | `src/backend/radio.rs` (`RadioDirectory`, `open_pinned_with_headers`), `src/backend/podcasts.rs`, `src/features/radio.rs`, `src/features/podcasts.rs` |
| **Offline Downloads Queue** | Sequential track download to `cache/`, `DOWNLOADS` signal, `Library -> Downloads` tab | `src/backend/media_download.rs`, `src/features/downloads/mod.rs`, `src/features/library/downloads_tab.rs` |

### 1.3 Requires Minor Android Adaptation

| Feature | Gap on Android | Required Adaptation | Key Files & Symbols |
|---|---|---|---|
| **TLS Roots Consistency** | `catalog.rs:162` explicitly passes `rustls_client_config()`, while `media.rs:169`, `proxy_web.rs`, `providers/*.rs`, `radio.rs`, `lyrics.rs`, `import.rs`, `palette_net.rs` rely on `reqwest` default `rustls-tls` (`webpki-roots` feature) | Verify all `reqwest 0.12` clients use `webpki-roots` cleanly on Android; unify TLS/timeout configuration if any certificate or HTTP/2 issue appears | `src/backend/media.rs`, `src/android.rs` (`rustls_client_config`), `Cargo.toml` |
| **Podcast Cover CSP** | `src/app.rs` `CSP` `img-src` allows YouTube/SoundCloud/Audius/Jamendo/Archive hosts, not arbitrary podcast RSS cover hosts | Cache podcast covers locally and serve via `http://127.0.0.1:*` proxy or `data:` URI (already supported by `CSP`) | `src/app.rs` (`CSP`), `src/backend/podcasts.rs` |
| **Import Clipboard Read** | `clipboard.rs:23` returns `Err(ClipboardError::Unavailable)` on Android (`arboard` is desktop-only) | Keep manual URL paste in `TextInput` working; optionally add a minimal JNI `ClipboardManager` read bridge if desired | `src/features/import/clipboard.rs` (`read_blocking`), `src/features/import/link_step.rs` |
| **Podcast OPML Import/Export** | `do_opml_import` and `do_opml_export` are `#[cfg(not(target_os = "android"))]` (`rfd` dialog) | Replace `rfd` with SAF `ACTION_OPEN_DOCUMENT` / `ACTION_CREATE_DOCUMENT` or hide buttons cleanly on Android | `src/features/podcasts.rs:94,115` |
| **SoundCloud Search Tab Visibility** | `Tab::SoundCloud` is shown in Search UI (`search/logic.rs:41`), but `yt-dlp` does not exist on Android | Hide `Tab::SoundCloud` on Android (or show clear "Unavailable on Android" state) until an Android extractor exists | `src/features/search/logic.rs`, `src/features/search/results.rs` |
| **Media Cache Directory** | `api::data_dir()` places `cache/` under `Context.getFilesDir()/whytify/cache`; `android::cache_dir()` exists but is unused | Decide whether to keep under `files_dir` or move transient `cache/` to `android::cache_dir()` | `src/backend/api.rs:45-58`, `src/android.rs:76` (`cache_dir`) |

### 1.4 Requires Substantial Android-Specific Implementation

| Feature | Gap on Android | Required Work | Key Files & Symbols |
|---|---|---|---|
| **SoundCloud Playback & `yt-dlp` Fallback** | `ytdlp.rs:41` selects `yt-dlp_linux_aarch64` (glibc), incompatible with Android Bionic; no `yt-dlp` binary is bundled | Defer or build/bundle a native Rust SoundCloud/HLS extractor or Bionic-compiled binary | `src/backend/ytdlp.rs` (`locate`, `command`), `src/backend/media_resolve.rs` (`ytdlp_stream`), `src/backend/media_soundcloud.rs` |
| **Spotify Account OAuth** | `spotify_auth.rs:224` has a no-op Android URL-open branch; `127.0.0.1:43821` listener has no browser handoff; tokens stored unencrypted in `spotify-auth.json` | Android Custom Tabs / browser intent + App Link or loopback redirect handoff + Android Keystore encrypted token storage; currently `SpotifyCard` in Settings should be hidden/disabled on Android | `src/backend/spotify_auth.rs` (`sign_in`), `src/features/settings/integrations.rs` (`SpotifyCard`) |
| **Scrobbling (ListenBrainz / Last.fm)** | `secrets.rs:43` returns `"OS keystore bridge not enabled in PoC"` | Requires Android Keystore / `EncryptedSharedPreferences` JNI bridge; currently hidden/disabled on Android (`settings/scrobble.rs:132`) | `src/backend/secrets.rs`, `src/backend/scrobble.rs`, `src/features/settings/scrobble.rs` |
| **Share & Listen Together UI** | `ShareDialog` and `ListenDialog` are mounted only in desktop `shell/layout.rs:143-145`, not in `MobileShell` | Mount dialogs in `MobileShell`, wire Android share-intent / deep-link (`whytify://s/...`, `whytify://j/...`) handling in `MainActivity` | `src/features/shell/layout.rs`, `src/features/mobile.rs`, `src/features/share/`, `src/features/listen/` |

### 1.5 Unsupported or Deferred (Desktop-Only by Platform Policy)

- **System Tray, Global Hotkeys, Window Controls, MMDevice Watcher:** `souvlaki`, `global-hotkey`, `windows`, `tray-icon` are gated `#[cfg(not(target_os = "android"))]` (`Cargo.toml`, `src/main.rs`, `src/features/shell/`).
- **Discord Rich Presence:** Desktop-only local IPC socket (`discord-rich-presence`, `src/features/discord/mod.rs`).
- **Desktop Folder Watcher & `rfd` Local Backup/Export:** Replaced on Android by R4 MediaStore + SAF (`src/backend/android_local.rs`); JSON backup/restore (`settings/backup.rs`) remains unavailable on Android.
- **Web Audio FX (`AudioWorklet`):** Desktop WebView2 uses `assets/audio.js` + `--unsafely-treat-insecure-origin-as-secure`. Android plays audio natively in Media3 `ExoPlayer`, not `<audio>` in WebView.

---

## 2. Provider Integration Plan

All providers must respect `docs/PRIVACY.md` (zero unlisted destinations, no telemetry, anonymous requests where supported) and keep `PlaybackActor` + `Media3` as the single playback pipeline.

### 2.1 YouTube Music (Priority 1 — First End-to-End Provider)
- **Existing Implementation:** `catalog.rs` (`ytmapi-rs` `0.3.3` + `reqwest-ytm` HTTP/1.1 + `rustls_client_config()`), `innertube.rs` (`VISIONOS` -> `VISIONOS` -> `ANDROID_VR` -> `IOS` hedged chain + `fetch_visitor`), `media_resolve.rs`, `proxy_web.rs`.
- **Android Compatibility:** High. `ytmapi-rs` already uses `webpki-roots` on Android. `Media` client uses `reqwest 0.12` (`rustls-tls`) and `127.0.0.1` loopback proxy (permitted by `network_security_config.xml`).
- **Auth:** None (anonymous `NoAuthToken`, `SOCS=CAI` cookie only).
- **Catalog & Streaming:** Search (songs/artists/albums/playlists), Home Discover/Moods/Charts, Artist/Album/Playlist browse, Radio mixes, and M4A/Opus adaptive audio via loopback proxy.
- **Dependencies:** `ytmapi-rs`, `reqwest`, `reqwest-ytm`, `axum`.
- **Limitations & Risks:** No `yt-dlp` fallback on Android if all 3 InnerTube clients (`VISIONOS`, `ANDROID_VR`, `IOS`) fail or require PO tokens; YouTube API changes can break `ytmapi-rs` or InnerTube client versions; signed `googlevideo.com` URLs expire (`expire` query param).

### 2.2 Audius (Priority 2)
- **Existing Implementation:** `src/backend/providers/audius.rs` (`AudiusProvider`), off by default (`settings.provider_audius`).
- **Android Compatibility:** High. Pure Rust `reqwest` + `serde_json`, HTTPS:443, `is_public_ip()` + `pinned_client()` DNS pinning, `VerifiedWeb` proxy input.
- **Auth:** None (`app_name=Whytify`).
- **Catalog & Streaming:** Track search, track metadata, cover art (`*.audius.co`), MP3/audio stream via loopback proxy.
- **Limitations & Risks:** Decentralized discovery/content nodes can have variable latency; redirect chains capped at `MAX_REDIRECTS = 4`.

### 2.3 Jamendo (Priority 2)
- **Existing Implementation:** `src/backend/providers/jamendo.rs` (`JamendoProvider`), off by default (`settings.provider_jamendo`).
- **Android Compatibility:** High. Pure Rust `reqwest`, HTTPS:443, `is_jamendo_stream_url()`.
- **Auth:** User-supplied `jamendo_client_id` in Settings > Integrations (`JamendoCard`).
- **Catalog & Streaming:** Creative Commons track search, license metadata (`format_license`), cover art (`*.jamendo.com`), stream via loopback proxy.
- **Limitations & Risks:** Non-functional until user enters a valid Client ID; Client ID must be redacted from diagnostics/logs.

### 2.4 Internet Archive (Priority 2)
- **Existing Implementation:** `src/backend/providers/archive.rs` (`ArchiveProvider`), off by default (`settings.provider_archive`), license filter on by default (`settings.archive_require_license`).
- **Android Compatibility:** High. Pure Rust `reqwest`, HTTPS:443, `is_archive_url()`, `ia_source` registration in `AndroidStreamResolver`.
- **Auth:** None.
- **Catalog & Streaming:** `advancedsearch.php` across open collections (`opensource_audio`, `netlabels`, `audio_music`, `etree`, `librivoxaudio`, `fma`), `/metadata/{id}` file expansion, `/download/{id}/{file}` via `VerifiedWeb` proxy.
- **Limitations & Risks:** Multi-file item expansion (`MAX_ITEMS_TO_EXPAND = 4`, `MAX_FILES_PER_ITEM = 5`) can be slower on mobile networks; large lossless/VBR files need range-seek verification.

### 2.5 SoundCloud (Deferred / Disabled on Android)
- **Existing Implementation:** `src/backend/soundcloud.rs`, `src/backend/media_soundcloud.rs`, `src/backend/ytdlp.rs`.
- **Android Compatibility:** **Incompatible.** Relies on spawning `yt-dlp` (`yt-dlp_linux_aarch64` uses glibc, whereas Android uses Bionic, and Android app sandboxes restrict executing downloaded binaries from writable app data on API 29+ W^X).
- **Plan:** Hide `Tab::SoundCloud` and `yt-dlp` onboarding/settings on Android; exclude SoundCloud from `stream_fallback` on Android. Revisit only if a pure-Rust SoundCloud/HLS resolver is approved in a later milestone.

### 2.6 Spotify & Apple Music Metadata / Playlist Import
- **Existing Implementation:**
  - **Public Links (Reusable):** `import_spotify_pages.rs` (`open.spotify.com/embed/playlist/...` + `api-partner.spotify.com/pathfinder/v1/query`, 2 MB cap, 500-track cap), `import_apple.rs` (`itunes.apple.com/lookup`, `music.apple.com`). Imported tracks are matched to playable catalog providers (never streamed from Spotify/Apple).
  - **Spotify Account OAuth (Deferred):** `spotify_auth.rs` + `spotify_account.rs` require browser callback on `127.0.0.1:43821` and `spotify-auth.json`.
- **Plan:** Keep public link import enabled in `ImportDialog` (paste URL); hide `SpotifyCard` sign-in on Android until a secure Keystore + OAuth redirect milestone is approved.

### 2.7 Internet Radio (Priority 3)
- **Existing Implementation:** `src/backend/radio.rs`, `proxy.rs` (`Input::RadioStream`), `src/features/radio.rs`, off by default (`settings.radio_enabled`).
- **Android Compatibility:** High. Pure Rust `RadioDirectory`, public-IP pinning (`open_pinned_with_headers`), ICY metadata stripping (`MAX_ICY_META_BYTES = 4080`), `UNAVAILABLE_RADIO` + `record_radio_failure` (`>= 2` upstream failures, ignoring local/offline errors).
- **Limitations & Risks:** Live streams have no duration/seeking (`LIVE` badge); ICY `StreamTitle` updates need polling/projection into `PlaybackSnapshot` / `NowPlaying` if not already reflected; ExoPlayer buffering behavior on continuous chunked HTTP streams from loopback proxy must be device-tested.

### 2.8 Podcasts (Priority 3)
- **Existing Implementation:** `src/backend/podcasts.rs`, `proxy.rs` (`Input::PodcastStream`), `src/features/podcasts.rs`, off by default (`settings.podcasts_enabled`).
- **Android Compatibility:** High for search (`itunes.apple.com`), RSS/Atom (`roxmltree` + `encoding_rs`), streaming, resume position (`ep.resume_ms`), and episode download.
- **Adaptations Needed:** Podcast cover art URLs from arbitrary RSS hosts are blocked by `CSP` `img-src` unless cached/proxied; OPML import/export buttons use `rfd` and are currently gated off on Android.

---

## 3. Feature Parity Plan

All screens preserve the existing R3 mobile design system (`docs/MOBILE_DESIGN_SPEC.md`)—no redesigns, new navigation paradigms, or extra blur layers.

| Area | Parity Target on Mobile | Adaptation / Verification Needed |
|---|---|---|
| **Online Search & Discovery** | `Search` tab (`Songs`, `Artists`, `Albums`, `Playlists`), recent searches, suggestions, URL auto-play | Hide `Tab::SoundCloud` on Android; verify empty/loading/error states on slow/offline network |
| **Home Recommendations & Mixes** | Discover rows, mood chips, taste shelves, mixes, quick picks | Verify cold-cache fetch (without pre-populated cache) and genuine unavailable-recommendations state |
| **Artist & Album Pages** | Hero header, Play/Shuffle, track list, album/artist links | Verify layout & action sheets on `384 dp` portrait and `>= 48 dp` touch targets |
| **Playlist Browsing & Importing** | Online playlists + `ImportDialog` (Spotify/Apple/YTM public links) | Verify manual URL paste in `ImportDialog`; document clipboard button behavior on Android |
| **Online Track Playback & Queue** | Play, pause, seek, Next/Previous, shuffle, repeat, auto-advance, prefetch, `MediaSession` | Verify `AndroidStreamResolver` + `Media3` with loopback proxy URLs |
| **Lyrics & Artwork** | YTM synced lyrics + LRCLIB + Translate + offset (`±500 ms`); square cover art | Verify `Lyrics` drawer/overlay inside `NowPlaying` (`src/features/player/mobile.rs`) |
| **Artwork-Derived Dynamic Colors** | `Cover` accent mode (`palette_net.rs` -> `ui::dom::Update`) | Verify `palette_net` downloads cover from `i.ytimg.com`/`*.googleusercontent.com` and updates CSS tokens |
| **Listening History & Liked Songs** | `Library -> Liked` / `History`, `Stats` | Verify online track IDs persist cleanly alongside R4 `local-android-*` IDs in `library.json` |
| **Radio & Podcasts** | `More -> Radio` / `Podcasts` (when enabled in Settings) | Verify `LIVE` UI state (seek disabled), ICY title display, podcast `resume_ms` persistence, and cover display |
| **Loading, Empty, Unavailable, Error** | `Status::Loading` / `Buffering`, `BannerKind::Error`, `ToastHost` | Verify no infinite spinner or frozen UI when offline or when stream lookup fails |
| **Network Interruption & Recovery** | Airplane mode / Wi-Fi-to-cellular handoff, expired URL refresh, bounded skip | Verify `failure_step` (`1` retry via `stream_fresh`, `MAX_FAIL_STREAK = 3` then stop) without retry storms |

---

## 4. Technical Architecture & Deep-Dive

The existing **single-actor + loopback proxy + Media3** architecture is preserved intact:

```text
UI (Dioxus) --[PlaybackCommand]--> PlaybackActor (whytify-playback thread)
                                        |
                                        +--> AndroidStreamResolver:
                                        |      Local SAF -> DirectUri (content://)
                                        |      Online    -> api::stream() -> Media::resolve() -> http://127.0.0.1:<port>/<secret>/<ticket>
                                        |
                                        +--> crate::android::media3_load(gen, uri, ...)
                                               |
                                               v
                                      WhytifyAudioBridge.kt -> MediaController -> WhytifyMediaService (ExoPlayer)
```

### 4.1 Stream Resolution & URL Expiration
- `media_resolve.rs` caches resolved streams in `Media::resolved` using `memo_ttl(expires, now)`: `expires - now - 600s` (`EXPIRY_MARGIN`), capped at `MAX_MEMO = 3600s`, or `MIN_MEMO = 300s` if unknown.
- `Proxy` tickets (`TICKET_IDLE_TTL = 3 * 3600s`, `MAX_TICKETS = 48`) renew `used` on every proxy request.
- If a signed `googlevideo.com` URL expires mid-pause or after long background idle, ExoPlayer receives an HTTP error (e.g., 403) -> `WhytifyAudioBridge` emits `AndroidEvent::Error` -> `PlaybackActor::on_failure` runs `policy::failure_step(retried=false, ...)` -> `Retry` calls `spawn_load_task(..., fresh=true)` -> `api::stream_fresh()` bypasses `Media::resolved` and fetches a fresh signed URL.

### 4.2 HTTP Range Requests & Seeking
- `proxy_web.rs::serve_web` intercepts open-ended `Range: bytes=0-` requests from ExoPlayer's `DefaultHttpDataSource` and chunks upstream fetches (`FIRST_CHUNK = 512 KiB`, `NEXT_CHUNK = 4 MiB`) to avoid `googlevideo.com` open-ended throttling, while answering ExoPlayer with the full `Content-Range` and `Content-Length`.
- **Verification target:** Confirm ExoPlayer `DefaultHttpDataSource` on Android API 35/37 handles `206 Partial Content` chunked streaming from `axum` cleanly during rapid scrubbing (`seek_to`), and does not stall or trigger premature EOS on chunk boundaries.

### 4.3 Buffering & Playback State Synchronization
- `WhytifyAudioBridge.kt` maps `Player.STATE_BUFFERING` -> `Status::Buffering`, `STATE_READY` + `playWhenReady` -> `Playing` / `Paused`, `STATE_ENDED` -> `Ended`.
- `PlaybackActor` projects `PlaybackSnapshot` (`status`, `position`, `duration`, `current`) to `PlayerRoot` via `watch::Receiver`.
- **Check needed:** Ensure `WhytifyAudioBridge` ticker (`250 ms`) pauses during `STATE_BUFFERING` and reports accurate `bufferedPosition` or `Status::Buffering` without fighting `PlaybackActor` position state.

### 4.4 Cancellation of Stale Requests
- Every `start_current` increments `core.generation` (`u64`).
- `spawn_load_task` sends `LoadResolved { generation, ... }`; `on_load_resolved` discards any result where `self.state.core.generation != generation`.
- `WhytifyAudioBridge.kt` enforces `gen >= currentGen` and tags `MediaItem` with `mediaId = "whytify:${load.gen}"`.
- **Check needed:** Rapidly skipping tracks while on slow 3G/offline must not leak an older `load_task` completion or `prefetch_next` into the active `Media3` item.

### 4.5 Network Timeout & Retry Policies
- **Catalog (`ytmapi-rs` / `reqwest`):** `connect_timeout` / `timeout` need audit in `catalog.rs::ytm_client()` (currently `ytm_client()` does not set explicit `.connect_timeout()` or `.timeout()`, unlike `media.rs` `10s`/`20s` and `providers/*.rs` `6s`/`12s`!). **Action:** Add explicit bounded connect/request timeouts to `ytm_client()` so mobile dead-socket hangs cannot stall search/home indefinitely.
- **Stream lookup:** `innertube::HEDGE_AFTER = 600ms`; `Media::client` uses `connect_timeout = 10s`, `read_timeout = 20s`, `pool_idle_timeout = 300s`.
- **Playback failure:** `policy::failure_step` allows 1 `Retry` (`stream_fresh` + `stream_fallback`), then `Skip` up to `MAX_FAIL_STREAK = 3`, then `GiveUp` (paused, error banner/toast).

### 4.6 Metadata & Artwork Caching
- Currently `api::data_dir()` puts `cache/`, `lyrics/`, `palette.json` under `Context.getFilesDir()/whytify`.
- Moving transient caches to `android::cache_dir()` (`Context.getCacheDir()`) is cleaner for Android storage settings, while keeping `library.json`, `settings.json`, `session.json`, and `android-uris.json` in `files_dir()`.
- `WhytifyAudioBridge.kt` passes `artworkUri` (`https`/`http`/`content`/`android.resource`) directly to Media3 `MediaMetadata.Builder.setArtworkUri()`, which Android's notification shade loads independently.

### 4.7 Local-to-Online & Online-to-Local Queue Transitions
- `AndroidStreamResolver::resolve` checks `resolve_android_uri(track.id)` first:
  - `local-android-*` / `android-uri-*` -> `ResolvedStream::DirectUri { url: "content://..." }`
  - Online IDs -> `api::stream()` -> `ResolvedStream::Url { url: "http://127.0.0.1:..." }`
- **Verification target:** Mixed queues (e.g., SAF local WAV -> YouTube Music track -> SAF local FLAC -> Audius track) must transition seamlessly in both directions (`Next`, `Previous`, auto-advance, `Repeat All`, `Shuffle`) and restore `TrackLoudness` cleanly (`0` LUFS default on direct URI vs `stream.loudness_lufs` on online).

### 4.8 Background Playback, Memory, Battery & Network Consumption
- `WhytifyMediaService` uses `C.WAKE_MODE_LOCAL` + `AudioAttributes` (`USAGE_MEDIA`, `CONTENT_TYPE_MUSIC`, `handleAudioFocus = true`, `handleAudioBecomingNoisy = true`).
- Screen-off background streaming relies on `WAKE_MODE_LOCAL` + `FOREGROUND_SERVICE_MEDIA_PLAYBACK`.
- **Mobile efficiency check:** `MAX_PREFETCH = 4` only resolves stream URLs (not audio bytes); `pool_idle_timeout = 300s` reuses TLS connections. Verify `pool_idle_timeout` does not hold excessive sockets or fail silently after Android Doze/network switch (which `stream_fresh` retry must recover from).

### 4.9 Provider Destination Validation & Privacy
- `docs/PRIVACY.md` already documents YouTube Music, `*.googlevideo.com`, `i.ytimg.com`/`*.ggpht.com`/`*.googleusercontent.com`, LRCLIB, Translate, Audius, Jamendo, Internet Archive, Radio Browser, Podcasts, and public Spotify/Apple link import.
- `proxy.rs` enforces: `127.0.0.1` bind, per-launch UUID secret, `Host` header check, `X-Content-Type-Options: nosniff`, narrow CORS (`WEBVIEW_ORIGIN`), and `stream_url()` / `is_public_ip()` / `pinned_client()` validation.
- **Hard Rule:** Never pass arbitrary catalog/user URLs directly to `ExoPlayer` (except validated `content://` / `android.resource://` local URIs and the loopback proxy URL). Never log signed `googlevideo.com` URLs, proxy secrets/tickets, or Jamendo Client IDs.

---

## 5. Phased Implementation Roadmap

Each submilestone is independently verifiable. **Confirmed functionality** (from R2–R4 or host tests) is separated from **assumptions requiring verification** on Android.

### R5.1 — YouTube Music End-to-End, Network Recovery & Mixed-Queue Parity
- **Objective & Deliverables:** Verify and harden YouTube Music catalog (Home, Search, Artist, Album, Playlist), stream resolution, loopback proxy range-seeking, buffering sync, mixed local+YTM queues, and offline/network-drop recovery.
- **Reusable Modules:** `catalog.rs`, `innertube.rs`, `media.rs`, `media_resolve.rs`, `proxy.rs`, `proxy_web.rs`, `player/runtime.rs`, `player/policy.rs`, `WhytifyAudioBridge.kt`, `WhytifyMediaService.kt`.
- **Expected Files Affected:** `src/backend/catalog.rs` (add explicit `ytm_client` timeouts), `src/backend/media.rs` / `proxy_web.rs` (if ExoPlayer range/retry edge cases surface), `src/features/search/logic.rs` & `results.rs` (hide/gate SoundCloud tab on Android), `src/backend/api.rs` (skip `yt-dlp` fallback on Android), `docs/PRIVACY.md` (confirm accuracy).
- **Prerequisites:** R4 closure or Git checkpoint; phone (`SM_A176B`) reconnected with working internet.
- **Automated Verification:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (including new timeout/cancellation/offline-recovery unit tests), `node --test scripts/test-dom.cjs`, `python scripts/verify-native-host.py`.
- **Physical Device Acceptance:** Search YTM, open Artist/Album/Playlist, play & seek (start/middle/near-end), background screen-off advance, mixed SAF-local <-> YTM transitions, airplane-mode mid-playback & recovery (no infinite retry loop, local SAF still plays offline).
- **Confirmed vs. Assumptions:**
  - *Confirmed:* `network_security_config.xml` permits `127.0.0.1`; `PlaybackActor` + `Media3` background advance works for local audio.
  - *Assumptions to verify:* `ytm_client()` & `Media::client` work cleanly on Android cellular/Wi-Fi; `ExoPlayer` handles `proxy_web.rs` 512 KiB/4 MiB chunked 206 responses during rapid seeks; Doze/network-switch socket errors recover via `stream_fresh`.
- **Risks & Blockers:** YouTube InnerTube `VISIONOS`/`ANDROID_VR`/`IOS` client breakage without `yt-dlp` fallback.
- **Estimate:** 1–2 days implementation + 0.5 day device verification. **Phone required:** Yes.

### R5.2 — Opt-In Open Providers (Audius, Jamendo, Internet Archive)
- **Objective & Deliverables:** Enable and verify opt-in open providers on Android one at a time, preserving disabled-by-default privacy posture and license filters.
- **Reusable Modules:** `src/backend/providers/{audius,jamendo,archive}.rs`, `src/features/settings/{general,integrations}.rs`, `src/app.rs` (`CSP`).
- **Expected Files Affected:** Minimal—only if TLS/DNS pinning or `JamendoCard` / `Settings` mobile layout needs adjustment; redact Jamendo Client ID in any diagnostic helpers.
- **Prerequisites:** R5.1 passed.
- **Automated Verification:** Host provider unit tests (URL/HTTPS:443/public-IP/redirect rejection, license parsing) + `cargo fmt`/`clippy`/`test`.
- **Physical Device Acceptance:** Toggle each provider on in Settings, search & stream 1 track per provider, verify cover art loads under CSP, verify disabled providers send zero requests, verify Jamendo license badge & Archive license filter.
- **Confirmed vs. Assumptions:**
  - *Confirmed:* Provider modules compile on Android, Settings toggles are mounted, `CSP` allows `*.audius.co`, `*.jamendo.com`, `*.archive.org`.
  - *Assumptions to verify:* `pinned_client()` (`resolve_and_pin_https`) works reliably on Android mobile/IPv6 networks; Archive multi-file tracks seek cleanly via `VerifiedWeb`.
- **Risks & Blockers:** Android cellular IPv6-only / NAT64 networks with `is_public_v6` or `resolve_and_pin_https`.
- **Estimate:** 0.5–1 day implementation/fixes + 0.5 day device verification. **Phone required:** Yes.

### R5.3 — Internet Radio & Podcasts on Mobile
- **Objective & Deliverables:** Verify live Radio (`LIVE` UI, ICY metadata, `UNAVAILABLE_RADIO` behavior) and Podcasts (search, subscribe, refresh, playback, `resume_ms`, episode download, podcast cover CSP fix, OPML Android handling).
- **Reusable Modules:** `src/backend/radio.rs`, `src/backend/podcasts.rs`, `src/features/radio.rs`, `src/features/podcasts.rs`, `src/features/mobile.rs`.
- **Expected Files Affected:** `src/features/podcasts.rs` (SAF OPML or clean Android hiding), `src/backend/podcasts.rs` / `proxy.rs` (proxy/local-cache serving for podcast covers under strict CSP), `src/features/player/mobile.rs` (verify `LIVE` seek-disable & ICY subtitle in `NowPlaying`).
- **Prerequisites:** R5.1 passed.
- **Automated Verification:** Radio ICY/pinning tests, podcast XML/OPML/CSP-safe cover tests + full host suite.
- **Physical Device Acceptance:** Enable Radio in Settings -> search & play live station -> verify `LIVE` badge & disabled seek -> background playback -> toggle offline; enable Podcasts -> search, subscribe, play episode, verify resume position after restart, verify cover art renders.
- **Confirmed vs. Assumptions:**
  - *Confirmed:* `More` hub already links `RadioPage` and `PodcastsPage` when enabled; `RadioDirectory` and `podcasts.rs` compile on Android.
  - *Assumptions to verify:* ExoPlayer `DefaultHttpDataSource` handles `RadioStream` chunked ICY-stripped streams without buffering stalls; podcast covers load cleanly once proxied/cached.
- **Risks & Blockers:** Arbitrary external radio/podcast hosts with non-standard HTTP headers or IPv6/TLS quirks.
- **Estimate:** 1 day implementation + 0.5 day device verification. **Phone required:** Yes.

### R5.4 — Lyrics, Dynamic Cover Colors, Public Link Import & Secondary Integrations
- **Objective & Deliverables:** Verify YTM/LRCLIB lyrics + translation + `±500 ms` offset in `NowPlaying`; verify `palette_net` dynamic Cover Accent colors; verify public Spotify/Apple/YTM link import (`ImportDialog`) and `Library -> Downloads` offline playback; clean up Android unsupported settings (`SpotifyCard` hiding).
- **Reusable Modules:** `lyrics*.rs`, `translate.rs`, `palette_net.rs`, `import*.rs`, `media_download.rs`, `src/features/downloads/`.
- **Expected Files Affected:** `src/features/settings/integrations.rs` (hide `SpotifyCard` on Android until OAuth/Keystore milestone), `src/features/import/clipboard.rs` (optional Android `ClipboardManager` JNI read if approved, else keep manual paste), `src/features/mobile.rs` (mount `ShareDialog` / `ListenDialog` if approved for R5.4).
- **Prerequisites:** R5.1 passed.
- **Automated Verification:** `lyrics` opt-in/disabled tests, `palette_net` allowlist tests, `import` parser tests, full host suite.
- **Physical Device Acceptance:** Toggle Lyrics on -> verify synced highlight & tap-to-seek in `NowPlaying`; switch tracks -> verify Cover Accent transitions; import a public Spotify/Apple/YTM playlist link; download 1 track -> enable Airplane mode -> play downloaded track from `Library -> Downloads`.
- **Confirmed vs. Assumptions:**
  - *Confirmed:* `NowPlaying` has Like/Lyrics/Queue buttons; `ImportDialog` is mounted in `MobileShell`.
  - *Assumptions to verify:* `palette_net` HTTP fetch + `ui::dom::Update` theme interpolation works smoothly on Android WebView without jank.
- **Risks & Blockers:** `ShareDialog` / `ListenDialog` require Android deep-link (`whytify://`) intent handling if included.
- **Estimate:** 1 day implementation + 0.5 day device verification. **Phone required:** Yes.

### R5.5 — Release Packaging, Multi-API / Coexistence Verification & R5 Closure
- **Objective & Deliverables:** Build dev-signed ARM64 Release APK (`assembleRelease -x lintVitalAnalyzeRelease`), verify offline/online coexistence, cache bounds, memory/battery sanity, `docs/PRIVACY.md` audit, and update `PROJECT_STATUS.md` / `HANDOFF.md` / `ROADMAP.md`.
- **Prerequisites:** R5.1–R5.4 passed.
- **Automated Verification:** Full `Definition of Done` (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `npm run css`, `verify-native-host.py`, `test-dom.cjs`, `scripts/build-android.ps1 -Release`).
- **Physical Device Acceptance:** Install Release APK (`adb install -r`), run batched smoke across YTM + 1 open provider + Radio + local SAF + offline Downloads + cold restart restoration + pre/post device settings comparison. (Note: API 26–36 multi-device/emulator coverage remains tracked for R7 unless devices are available.)
- **Estimate:** 0.5–1 day. **Phone required:** Yes.

---

## 6. Git & R4 Preservation Strategy (Proposal Only — Not Executed)

R4 currently has uncommitted implementation changes across Rust, Kotlin, CSS, locales, and docs, plus untracked files (`android/src/debug/`, `LocalLibraryScanner.kt`, `src/backend/android_local.rs`, `docs/R5_PREPARATION.md`, R4 scripts) and gitignored artifacts under `target/r4-evidence/` and `target/dx/`.

### Recommended Strategy: Finish R4 Acceptance First, Then Linear Local Checkpoints
1. **Do not touch `git reset`, `git clean`, `git checkout --`, or `git stash`** while R4 is paused.
2. **Resume & Complete R4:** When the phone is reconnected, execute the remaining R4 checks per `target/r4-evidence/R4-resume-checklist-20261218.md`.
3. **Commit R4 Cleanly (Local Only):** Once R4 passes, stage and commit R4 in logical local commits on `main` (e.g., `feat: R4 android local music library`, `chore: R4 acceptance scripts and docs`), leaving gitignored `target/r4-evidence/` intact until cleanup is approved.
4. **Branch or Commit R5 Sequentially:** Create a local branch `r5-online-streaming` from that clean R4 commit (or commit each R5.x submilestone locally on `main`), keeping each submilestone independently reviewable via `git diff` / `git log`.

### Fallback Strategy (If R5 Coding Must Start Before R4 Device Sign-Off)
1. Stage and commit the current R4 implementation + docs onto a local branch `r4-local-library-wip` (leaving `main` untouched or fast-forwarding `r4-local-library-wip` as the base for `r5-online-streaming`).
2. Never discard `android/src/debug/` or R4 scripts; rebase/merge R5 onto R4 only after R4 passes final acceptance.

---

## 7. Next Step

Review the **Decisions Requiring User Approval** in the Executive Summary above. Once you confirm whether to resume R4 first or proceed with the proposed R5 scope and Git strategy, work can begin cleanly without disturbing any R4 state.
