# Phase 8.4B — Remaining physical acceptance

> **Phase 8.4E update (2027-01-01):** Emulator stabilization is closed after repeated app-independent system ANRs across Phases 8.4B–8.4E (no Whytify defect established). Move directly to the owner-approved native ARM64 smoke below using the exact existing RC7 APK (`BC7B5B203AC82EBBD939FEBDC040429C0B1E2BF4FDBE8D80FF6B61A7B084666BC`), adding checks for `Song mixes`, stale-cache Retry, dedicated artist cards, top-of-Home quick-access cards, `On this device` tab strip at 360 dp, YouTube/Apple import link steps, and reduced motion. See [PHASE_8_4E_IDLE_HOST_EMULATOR_VERIFICATION.md](PHASE_8_4E_IDLE_HOST_EMULATOR_VERIFICATION.md).

**PENDING owner approval and ANR triage.** RC7 ran as ARM64 code under Android's native bridge on the API 37 x86_64 emulator with 4 KiB kernel pages and a 411 dp viewport. The [emulator report](PHASE_8_4B_RC7_EMULATOR_ACCEPTANCE.md) records two late relaunch ANRs and a subsequent framework watchdog restart. Resolve or isolate the incident before using native acceptance as a release gate. Any physical session requires separate owner approval.

## Native ARM64 owner smoke

1. On the approved `SM-A176B` (API 37, 360 dp), record the existing package identity, first-install timestamp, permissions, device settings and visible library, queue and theme state. Confirm the candidate hash and development signature against the [build report](PHASE_8_4B_RC7_BUILD_VERIFICATION.md).
2. Update in place with `adb install -r`, wait approximately three seconds, then cold launch. Verify install time, settings and existing library/session state. Check for unexpected autoplay, permission prompts, crashes, JNI failures or ANRs. Compare device settings to the baseline.
3. Verify established Home and its horizontal shelves, quick actions, artists, album/single cards and artwork on the narrower viewport. Verify compact onboarding, language choice, starter actions and discovery states only on a separately authorized disposable fresh install. Preserve the owner's library and onboarding state.
4. Check Playlist and More layout, Liked Songs states, Downloads and History headings, all Library tabs, Search, import footer across providers, Android Back, and Queue menu opacity. Check Gece and Kağıt including bar contrast, reduced motion, background/resume, and artwork-derived accent transitions on representative light, dark and colorful covers.
5. Check Media3 foreground and background playback, controls, notification, audio focus, Bluetooth A2DP and OEM battery behavior during normal use. Measure native startup, UI responsiveness and memory independently from the emulator.

## Release gates

- Run residual isolated [data-protection checks](PHASE_8_4B_DATA_PROTECTION_FINAL_MATRIX.md) only with disposable data, on a device or profile explicitly approved for that purpose.
- Verify ARM64 process startup and local playback on a device actually running with 16 KiB pages. Complete the outstanding Android API 26–36 coverage, prioritizing the minimum SDK, permission transitions and API 35 behavior already sampled with older artifacts.
- Confirm private tester readiness against the emulator findings and native smoke. Keep public distribution on hold until the compatibility, privacy, current dependency advisories, production signing and package cutover gates in [Releasing](../RELEASING.md) are closed.
