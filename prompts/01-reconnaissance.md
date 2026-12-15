# 01 – Reconnaissance (read-only)

PROMPT (paste everything below):

GOAL: Understand this codebase before we change anything. Do NOT edit any files.

CONTEXT: This is a Rust + Dioxus desktop music player that is becoming my
personal app "Whytify". Follow AGENTS.md.

TASKS:
1. Read docs/ARCHITECTURE.md, CONTRIBUTING.md, Cargo.toml, build.rs, and skim src/.
2. Produce an artifact "architecture-map.md" covering: module layout, and how
   each of these works: playback, audio effects (EQ/speed/pitch/reverb),
   search and streaming, import (Spotify/Apple Music/YouTube), downloads,
   lyrics, Listen Together, settings and library storage, the updater, and
   the installer under installer/.
3. List every place the name "OpenWave" or "openwave" appears (code, ids,
   paths, env vars, installer, CI, site, docs), grouped by type.
4. List every dependency on external services, especially anything hosted by
   the original author (update feed, share relays, invite site) versus
   public third-party services (YouTube Music, SoundCloud, LRCLIB, etc.).
5. List risks: tight coupling to YouTube Music, test gaps, platform-specific
   code, and anything that will be hard to extend.

DONE WHEN: the artifact exists and I have approved it. Make no code changes.
