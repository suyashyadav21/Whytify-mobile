# R5 preparation — online music providers

Status: read-only investigation completed 2026-12-18. R5 implementation has not started. The desktop checkout was inspected read-only.

## Existing provider inventory

| Provider or source | Existing catalog/playback path | Android notes |
| --- | --- | --- |
| YouTube Music | The shared catalog uses ytmapi-rs and anonymous InnerTube requests. Stream resolution uses the direct player endpoint first and a yt-dlp fallback after failure or a 1.2-second delay. | This is the most complete shared online path. Android configures the ytmapi reqwest client with the app's Rustls roots and HTTP/1.1. The yt-dlp fallback is not an Android binary today. |
| SoundCloud | Search uses yt-dlp. Playback downloads through yt-dlp into the existing bounded media cache, then serves the cached file. | Depends on running an external executable and handling SoundCloud HLS. The build does not bundle an Android executable. |
| Audius | Native Rust MusicProvider implementation for search, track metadata, and stream resolution. | Search is opt-in and off by default. Redirects are validated and content-node addresses are checked for public IPs before requests are pinned. |
| Jamendo | Native Rust MusicProvider implementation for search, metadata, licensing, and stream resolution. | Opt-in and off by default; requires a user-provided client ID. HTTPS host and port checks are present. |
| Internet Archive | Native Rust MusicProvider implementation for search, metadata, license selection, and stream resolution. | Opt-in and off by default; the setting requires a license by default. Redirect targets are constrained and pinned to public IPs. |
| Spotify | Playlist and liked-track metadata import only; imported track names are matched to the app's playback catalog. | Not a Spotify audio playback provider. Account import uses the Spotify OAuth flow described below. |
| Apple Music | Public album/playlist metadata import only; resulting tracks are matched to the playback catalog. | Not an Apple Music audio playback provider. |
| YouTube playlists and shared playlists | YouTube Music browse and Nostr share-link parsing feed the existing import flow. | Network-backed import code is shared. Link import does not download audio into the library. |
| Podcasts and Internet Radio | Separate existing provider and streaming paths. | These are not new music-catalog providers and should remain separately scoped. |

The provider registry is created in **src/backend/api.rs**. The provider traits and ID routing are in **src/backend/provider.rs**. Catalog, InnerTube, media, proxy, and import implementations are in **src/backend/catalog.rs**, **src/backend/innertube.rs**, **src/backend/media.rs**, **src/backend/media_resolve.rs**, **src/backend/proxy.rs**, **src/backend/import.rs**, and **src/backend/import_flow.rs**. The native provider implementations are under **src/backend/providers/**.

## Reuse and platform boundaries

The desktop and mobile repositories have identical copies of the core InnerTube, media resolver, media proxy, provider-routing, playlist parsing, Audius, Jamendo, Internet Archive, and yt-dlp Rust modules. The mobile versions of **api.rs** and **catalog.rs** add Android app-private data paths and Rustls configuration. The Android playback actor already implements an **AndroidStreamResolver** that calls the shared stream APIs; local content URIs use a separate direct-URI path.

Online playback is designed to keep provider requests in Rust. **Media::resolve** returns an app-local loopback proxy URL. The proxy uses a random per-process secret and per-stream ticket, forwards byte ranges, validates provider destinations, and does not expose the signed upstream URL to the WebView. **WhytifyAudioBridge.kt** puts that proxy URL into a Media3 MediaItem. This preserves one Rust queue and the existing Media3 service; R5 should not add a second player or queue.

Reusable Rust pieces include:

- **provider.rs**, **catalog.rs**, **innertube.rs**, and **convert.rs** for catalog results and provider routing.
- **media.rs**, **media_resolve.rs**, **media_cache.rs**, **proxy.rs**, and **proxy_web.rs** for signed stream resolution, caching, and range delivery.
- **providers/audius.rs**, **providers/jamendo.rs**, and **providers/archive.rs** for existing optional services and their validation.
- **import.rs**, **import_flow.rs**, **import_spotify_pages.rs**, and **import_apple.rs** for playlist metadata import and matching.
- **Track**, **Playlist**, the playback actor, library persistence, and search state for common app behavior.

Android-specific adapters are needed where existing code assumes a desktop process or filesystem:

- **api_local.rs**, local file registration, local playlist export, and JSON backup use filesystem paths and rfd dialogs. Android local audio already has a SAF implementation from R4; backup and restore currently return unavailable on Android.
- **spotify_auth.rs** listens on fixed loopback port 43821. Its Android browser-launch branch is a no-op, while **SpotifyCard** is mounted in Settings. Pressing Sign in on Android therefore has no browser handoff and can wait until the five-minute timeout.
- **spotify-auth.json** stores Spotify access and refresh tokens in ordinary app-private JSON. Android should not reuse this storage without a deliberate encrypted-storage design.
- **secrets.rs** deliberately returns no Android credentials and rejects writes with “OS keystore bridge not enabled in PoC”. ListenBrainz and Last.fm account features consequently are not operational on Android; do not expose them as connected features.
- The Android build does not package yt-dlp. The shared asset selector chooses the Linux AArch64 release for a non-Windows AArch64 target. Android uses Bionic rather than glibc, so this Linux artifact must be treated as incompatible until an Android-native executable is built and tested. Do not enable the existing downloader path for Android based on the architecture name alone.
- Jamendo's client ID is stored in the general settings document. It is not a secret credential, but it should still be redacted from diagnostic output and excluded from any sample configuration.

## Network, privacy, and security constraints

**docs/PRIVACY.md** is the current destination inventory. It includes YouTube Music and media hosts, image hosts, optional Audius/Jamendo/Internet Archive, playlist import sources, optional scrobbling, radio, lyrics, and Nostr sharing. Any new request, redirect host, fallback, or provider endpoint must be added there before use. No telemetry or unlisted service should be introduced.

The existing Rust media path applies HTTPS/443 checks, provider host allowlists, bounded redirects, and public-IP validation/pinning for Audius, Jamendo, Internet Archive, Radio, and podcast requests. YouTube media is limited to Google video hosts. The local proxy binds only to loopback and requires a per-launch secret and ticket. Keep those checks on the path into Media3; do not pass arbitrary catalog or user URLs directly to ExoPlayer.

Android's Rust HTTP clients use webpki roots configured from **src/android.rs**. The Media3 service uses the local loopback proxy for online streams and content URIs for SAF audio. R5 verification should confirm local cleartext access remains loopback-only, HTTPS certificate validation stays enabled, and redirect/DNS checks remain in force on Android.

Privacy-sensitive cases to cover:

- YouTube catalog and stream lookup send search text or track IDs with an anonymous client context; do not add cookies or account state.
- Audius, Jamendo, and Internet Archive are explicit opt-in providers. Preserve disabled defaults and the existing license filter.
- Spotify account import requires a user-owned client ID and OAuth. If Android account import is brought into scope, use a verified redirect handoff, PKCE state validation, short-lived listener behavior, and Android Keystore-backed token storage. Do not reuse the current no-op Android browser branch.
- Do not emit signed stream URLs, proxy tickets, OAuth codes, tokens, client IDs, or local content URIs in logs.
- Connectivity loss and expired URLs must return bounded errors, avoid retry storms, and preserve local playback.

## Risks and implementation order

1. Define which existing online sources R5 will expose on Android. Keep provider opt-ins and no-account behavior clear in the mobile UI.
2. Verify the existing YouTube Music path end to end on Android: search, metadata, stream lookup, proxy range requests, Media3 playback, seek, next/previous, background playback, and expired-URL refresh.
3. Add focused offline/network-recovery regressions around the existing actor resolver and media proxy. Keep the actor as the only queue owner.
4. Enable Audius, Jamendo, and Internet Archive on Android one at a time. Use provider fixtures/mocks for parsing and URL/DNS validation; then run short device playback tests for each enabled provider.
5. Decide whether SoundCloud is deferred or supported with a genuinely Android-compatible extractor. The current desktop yt-dlp installer/fallback is not sufficient for Android.
6. Adapt playlist metadata import only after the chosen provider set is stable. Use SAF for file-based import/export; do not imply that Spotify or Apple Music audio is streamed by Whytify.
7. Keep Spotify account import and scrobbling unavailable until Android browser callbacks and secure credential storage are implemented and reviewed.
8. Update **docs/PRIVACY.md**, tests, R5 status, and device acceptance evidence for every new destination and behavior.

## Suggested R5 acceptance criteria

- Android online search and playback work for every provider enabled in the release; unsupported sources show a clear unavailable state.
- Online streams continue through the existing Rust resolver/proxy and the existing Media3 service. No duplicate queue or playback runtime is introduced.
- Play/pause, seek, next/previous, queue persistence, actor snapshot synchronization, MediaSession metadata, and bounded playback-error recovery pass on device.
- Provider failures, DNS/redirect rejection, offline transitions, and expired URLs have focused automated coverage. A failed track cannot create an infinite retry loop.
- Local SAF playback still works with connectivity disabled, and online failures do not block the playback actor or local library.
- Provider defaults, explicit opt-ins, license filtering, Android credentials, logs, and the privacy destination table match the behavior shipped.
- The Android release is built and tested on the supported API range before any R5 closure.
