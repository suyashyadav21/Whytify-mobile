# 04 – Playback upgrades

PROMPT (paste everything below):

GOAL: Better core playback.

BUILD (one commit each):
1. Gapless playback.
2. ReplayGain: read tags if present, otherwise analyze and cache the result.
3. Output-device picker.
4. A-B loop with a keyboard shortcut.
5. Parametric EQ with preamp (keep the existing 10-band as another mode).
6. Per-playlist effect presets.

CONSTRAINTS: Follow AGENTS.md. Plan artifact first. Do not regress the existing
effects (speed, pitch, reverb, bass, distortion, crossfade). Add unit tests for
DSP math and gapless timing logic.

DONE WHEN: each feature has a Settings entry, a shortcut where sensible, a
CHANGELOG line, and the Definition of done passes.
