# 07 – Platform integration

PROMPT (paste everything below):

GOAL: Make Whytify feel native on Windows (primary), with macOS and Linux
support kept compiling.

BUILD:
1. User-configurable global hotkeys.
2. Optional phone remote: a small local-network web page served by the app,
   protected by a pairing code, OFF by default, bound only while enabled.
3. MPRIS on Linux and macOS media keys / Now Playing (cfg-gated, must not break
   the Windows build).
4. Stretch goal in its own branch: Chromecast or DLNA casting.

CONSTRAINTS: Follow AGENTS.md. Plan artifact first. Gate platform code with cfg.
The remote server must reject unpaired clients.

DONE WHEN: the Definition of done passes, and I can control playback from my
phone on the same Wi-Fi.
