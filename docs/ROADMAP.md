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

## Phase R2 – Platform Architecture & Native Playback Integration (Completed)
- Hardened the native playback lifecycle and event ordering, scoped Android DOM/JNI operations, and integrated the Rust playback actor with Media3.
- R2.3 physical acceptance passed on SM-A176B/API 37, including 675-second screen-off playback, Repeat All cycles, paused cold restoration without autoplay, and wake-lock release checks. See `docs/PROJECT_STATUS.md`.

## Phase R3 – Mobile UI/UX Adaptation (Completed)
- The Android shell, Home/Search/Library/More, actor-backed playback UI, queue interactions, mobile Settings, and shared mobile design refinements are implemented.
- Automated checks, the batched SM-A176B/API 37 device session, and final Back-route verification are recorded in `docs/PROJECT_STATUS.md`; the measured comparable sample reached 5.52% jank at 90 Hz.
- The reviewer approved the final screenshots under `target/r3-evidence/final-review/`. TalkBack and a forced unavailable-recommendations state remain unverified; neither blocks R3 closure.

## Later Work (Not Started)
- R4 local-library/SAF metadata and revocation handling; R5 HTTPS streaming and recovery; R7 API compatibility and the JDK lint correction. Keep these gates separate from R3.
