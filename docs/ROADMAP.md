# Whytify Mobile – Roadmap

## Phase R1 – Architecture Proof of Concept (Completed)
- Minimal ARM64 Dioxus 0.7 Mobile build with desktop-only dependencies gated.
- Native Media3 `MediaSessionService` + Kotlin/JNI bridge.
- SAF audio picker (`SafPickerActivity`) and app-private storage (`ndk_context`).
- Physical device benchmarks on `SM_A176B` (Low-Power mode selected as provisional default).

## Phase R1.1 – Stabilization (Completed)
- Resolved thread-local `Core` mismatch and `POSITION.peek()` borrow panic in playback events.
- Fixed CSP-safe JS evaluation (`WhytifyAudioBridge.evalJs`) for runtime Dark/Light theme, 7 accent presets, and low-power switching.
- Fixed Android touch slider seeking (`<input type="range">` overlay) and persisted SAF URI mapping (`android-uris.json`).
- Verified MediaSession notification, lock-screen dispatch, SAF restart persistence, and >= 5-minute background playback on `SM_A176B`.

## Phase M0 – Independent Repository Migration (Completed)
- Migrated validated `df55687` source tree into independent `Whytify-mobile` repository (`main`).
- Preserved licenses, provenance, and Cloudroom handoff documentation.

## Phase R2 – Platform Architecture & Native Playback Integration (Next)
- Harden native playback integration (concurrency tests for `OnceLock<Mutex<Core>>`, `evalJs` security audit, SAF metadata & revoked/deleted URI handling, release benchmarking).
- Implement mobile navigation shell (`Home`, `Search`, `Library`, `More`), persistent mini-player, and full-screen Now Playing per `docs/MOBILE_DESIGN_SPEC.md`.

## Phase R3 – Feature Parity, iOS Prep & Release Readiness
- Connect online stream playback, local SAF folder scanning, Queue, Lyrics, Sleep Timer, and Settings screens.
- Verify API 26–36 compatibility, cut over application ID to `com.suyashyadav21.whytify`, and prepare future iOS support.
