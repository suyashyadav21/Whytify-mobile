# 09 – Personal build and polish

PROMPT (paste everything below):

GOAL: A clean, installable Windows build for my own use, plus polish.

BUILD:
1. A script scripts\build-release.ps1 that runs the checks, builds the release,
   and produces a portable folder and, if installer/ supports it, a user-level
   installer in dist\.
2. A backup/restore check: confirm "back up settings and library" round-trips
   and add a test.
3. Add Hindi, Arabic and Bengali translations (RTL must still work).
4. Accessibility pass: focus order, labels, contrast, screen-reader names.
5. A short docs\USER-GUIDE.md for the features I added.

CONSTRAINTS: Follow AGENTS.md. Plan artifact first. No signing, publishing or
package-manager manifests; this is a personal build only. No secrets in scripts.

DONE WHEN: running scripts\build-release.ps1 produces a working build in dist\
and the Definition of done passes.
