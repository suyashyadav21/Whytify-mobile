# 06 – Discovery and stats

PROMPT (paste everything below):

GOAL: Add stats and discovery features that keep data local.

BUILD:
1. "Whytify Wrapped": monthly and yearly recap page, exportable as an image.
2. Opt-in scrobbling to ListenBrainz and Last.fm (off by default).
3. Podcasts via RSS: subscribe, episode list, resume position, downloads.
4. Internet radio via the Radio Browser directory.

CONSTRAINTS: Follow AGENTS.md. Plan artifact first. Store scrobbling tokens in
the OS keychain. Document every new network request in docs/PRIVACY.md.

DONE WHEN: the Definition of done passes. Add tests for the scrobble retry queue
and for RSS parsing with sample feeds.
