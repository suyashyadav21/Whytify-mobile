# 02 – Rebrand to Whytify (personal build)

PROMPT (paste everything below):

GOAL: Rename the project from OpenWave to Whytify, keep everything working,
and make sure it can never turn itself back into OpenWave.

CONSTRAINTS: Follow AGENTS.md. Write a plan artifact first and wait for approval.
This app is for my personal use only and will not be published.

TASKS:
1. Rename the crate, binary (whytify.exe), app ids, window title, tray text,
   installer scripts, CI file names, docs and README.
2. Data folder becomes %APPDATA%\Whytify and the env var becomes
   WHYTIFY_DATA_DIR. Do not read or write the old OpenWave folder.
3. DISABLE the automatic updater completely (no update checks, no downloads
   from GitHub releases). Remove the Settings entry or show it as "managed
   manually". Add a test that no update request is ever made.
4. Anything that depended on servers run by the original author (share relays,
   invite site) must be listed for me. Do not silently keep or remove them.
   Ask me what to do with each.
5. Replace the logo with a simple placeholder wordmark and give the app its
   own accent palette. Keep all 15 translations working.
6. Rewrite the README for Whytify as a personal project (short).
7. Leave LICENSE files in place. No other attribution work is needed.

DONE WHEN: no stray "OpenWave" remains in code, ids or UI (history and licenses
excluded), and the Definition of done in AGENTS.md passes. Run the app and show
me a screenshot of Home with the new name.
