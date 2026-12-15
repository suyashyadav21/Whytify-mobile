# Security Policy

## Supported Versions

Whytify is pre-1.0. Only the **latest released version** receives security fixes.

| Version | Supported |
|---|---|
| latest 0.x release | yes |
| older releases | no, please update |

## Reporting a Vulnerability

Please **do not open a public issue** for security problems.

Report privately through GitHub's private vulnerability reporting:
<https://github.com/suyashyadav21/Whytify/security/advisories/new>

Please include what you found, the version, steps to reproduce, and the impact you expect. You will get an
acknowledgement within about 7 days. Whytify is maintained by volunteers, so fix times vary; we will keep you
informed and credit you in the release notes if you wish.

## Scope

In scope: the Whytify application and its release artifacts, including the local audio proxy
(loopback only, per-launch token, public-IP pinning), the yt-dlp download and checksum verification,
the playlist/RSS/OPML parsers, the tag editor, global hotkeys, and the Windows installer.
Out of scope: vulnerabilities in YouTube, Spotify, LRCLIB, Last.fm, ListenBrainz, Radio Browser,
yt-dlp, or Microsoft Edge WebView2 themselves (report those upstream), and social-engineering or
physical-access scenarios.

What the app contacts on the network is documented in [docs/PRIVACY.md](docs/PRIVACY.md).
