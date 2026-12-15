# 03 – Pluggable music providers + legal sources

PROMPT (paste everything below):

GOAL: Make music sources pluggable so that when one breaks the others keep working.

CONSTRAINTS: Follow AGENTS.md. Plan artifact first. Mock network calls in tests.
No behavior change for existing sources.

TASKS:
1. Introduce a `MusicProvider` trait (search, track metadata, stream URL,
   artist/album/playlist browse, capabilities). Port YouTube Music, SoundCloud
   and local files onto it.
2. Add new providers behind Settings toggles: Audius, Jamendo and Internet
   Archive audio. Show the license or attribution for each track.
   Jamendo needs a client id: read it from settings, never commit it.
3. Add provider fallback: if a stream fails, try the next provider's best match
   (title + artist + duration similarity).
4. Add a per-provider health indicator in Settings.
5. List every new endpoint in docs/PRIVACY.md.

DONE WHEN: existing behavior is unchanged, the new providers search and play,
tests cover the trait using a fake provider, and the Definition of done passes.
