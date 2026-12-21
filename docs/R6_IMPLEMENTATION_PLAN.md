# Whytify Mobile — R6 Implementation Plan (Advanced Audio & DSP)

**Status:** **Conditionally Closed** (2026-12-22, user-authorized) — 474 Host Tests / 18 Manual Pass; Gapless & Active FX/Leak Diagnostics Deferred to R7  
**Date:** 2026-12-22  
**Branch:** `r6-advanced-audio` (branched from R5 conditional closure `0f2af84` on `r5-online-streaming`; `main` preserved at `35bf273`; `r4-local-library-wip` preserved at `ac36238`)  
**Dependencies:** Zero new Rust crates or Android libraries proposed for R6.1–R6.3.

> **Scope Notice:** Planning only. No source code, dependencies, builds, ADB commands, or desktop repository files were modified.

---

## 1. Existing Audio Architecture Audit

### Desktop (`C:\Projects\Whytify`)
- **Engine:** Hidden WebView2 `<audio>` element driven by `src/player/engine.rs::cmd()` -> `window.owAudio.cmd(...)`.
- **DSP Pipeline:** `assets/fx.js`, `fx_ir.js`, `fx_stretch.js`, and `fx_curves.js` (Web Audio graph with 10-band GEQ, parametric EQ, bass boost, convolution reverb, drive, Signalsmith Stretch time/pitch shifting, ReplayGain gain node, and crossfade).
- **Model & Persistence:** `src/player/effects.rs` (`Fx`, `TrackLoudness`, `REPLAYGAIN_TARGET_LUFS = -14.0`, `SPEED_MIN..=MAX = 0.5..=2.0`, `PITCH_MIN..=MAX = -12..=12`), `src/store/settings.rs` (`EqMode`, `EqPreset`, `PeqBand`, `ReplayGainMode`, `ReverbPreset`), and `src/backend/loudness.rs` (`ebur128` + `symphonia` -> `loudness-cache.json`). Speed/pitch reset to neutral on every launch.

### Android Mobile (`C:\Projects\Whytify-mobile`)
- **Authoritative Runtime:** `PlaybackActor` (`src/player/runtime.rs`) owns queue, generation, `TrackLoudness`, and emits `UiEffect::SetTrackLoudness`.
- **Native Engine:** `WhytifyMediaService.kt` (`Media3 1.5.1` `ExoPlayer`, `handleAudioFocus = true`, `handleAudioBecomingNoisy = true`, `C.WAKE_MODE_LOCAL`, `ForwardingPlayer`).
- **Critical Gap Found:** `src/player/engine.rs:124` defines `#[cfg(target_os = "android")] fn cmd(_value: serde_json::Value) {}` as a **no-op**. All desktop `Fx` state, `Settings` fields, `EffectsCard` (`src/features/settings/effects.rs`), `FxPopover`, and `EqSection` (`src/features/player/effects_eq.rs`) already compile on Android, **but zero commands reach Media3 `ExoPlayer`**.
- **Single-Item Load Gap:** `WhytifyAudioBridge.kt::applyLoad()` calls `c.setMediaItem(item, startMs)` (1 item at a time), so transitions currently re-prepare between tracks instead of playing gaplessly.
- **Loudness Analysis:** `src/backend/loudness.rs` (`ebur128` + `symphonia`) already compiles on Android; `local_loudness()` is already called by `AndroidStreamResolver` for local tracks, and `stream.loudness_lufs` is returned for online YouTube Music streams.

---

## 2. Desktop-to-Mobile Feature Comparison

| Feature | Desktop Status | Android Reuse Strategy | Complexity / API Floor |
|---|---|---|---|
| **Audio Quality (`Economy`/`High`)** | Implemented | **Already functional** (`settings.quality()` -> `innertube.rs`) | Done (verify in R6.1) |
| **Playback Speed (`0.5×–2.0×`)** | Web Audio / `playbackRate` | **Native Media3** `ExoPlayer.setPlaybackParameters(speed, pitch)` | Low / API 26+ |
| **Pitch Control (`-12..+12` st)** | Signalsmith Stretch Worklet | **Native Media3** `PlaybackParameters(speed, ratio)` (coupled to Sonic pitch engine) | Low / API 26+ |
| **Volume Normalization / ReplayGain** | Web Audio `GainNode` | **Native Media3** scalar `ExoPlayer.setVolume(userVol * rgGain)` from existing `TrackLoudness` | Low / API 26+ |
| **ReplayGain Tag & `ebur128` Analysis** | `symphonia` + `ebur128` | **Directly reusable** (`src/backend/loudness.rs`; note SAF `content://` needs `ParcelFileDescriptor`/stream adapter) | Low–Med / API 26+ |
| **Graphic EQ & Presets** | Fixed 10-band Web Audio | **Android `audiofx.Equalizer`** (attached to `audioSessionId`; OEM band count varies, typically 5) + graceful fallback | Medium / API 26+ |
| **Bass Boost** | Web Audio low-shelf filter | **Android `audiofx.BassBoost`** (`0..1000` strength mapped from `0..12 dB`) + graceful fallback | Low / API 26+ |
| **Parametric EQ (`PeqBand`)** | Web Audio biquads | **Deferred** (requires custom Media3 `AudioProcessor` or API 28+ `DynamicsProcessing`; `minSdk=26`) | High |
| **Convolution Reverb & Drive** | `fx_ir.js` / `fx_curves.js` | **Deferred** (high CPU/battery/RAM; `audiofx.PresetReverb` sounds poor and varies wildly across OEMs) | High / Low ROI |
| **Gapless Playback** | Single-element | **Media3 single lookahead** (`c.addMediaItem(nextItem)` synced from `PlaybackActor`) | Medium / API 26+ |
| **Crossfade** | Dual-gain Web Audio | **Deferred** (needs dual `ExoPlayer` decoders or custom mixer; high RAM/AudioFocus risk) | High |
| **Bluetooth / Wired Headsets** | Win32 MMDevice | **Already functional** (`handleAudioBecomingNoisy = true`, `AudioFocus = true`) | Done |

---

## 3. Recommended Android Audio Architecture

Preserve **one authoritative `PlaybackActor`** and **one `ExoPlayer` instance** inside `WhytifyMediaService.kt`. Add a thin, capability-checked Kotlin/JNI control surface (`WhytifyAudioBridge.kt` -> `WhytifyMediaService.kt`):

1. **Speed, Pitch & Normalization (Zero-DSP-Overhead Path):**
   - `PlaybackActor` computes effective `volume = clamp(user_vol * replaygain_linear_gain, 0.0..=1.0)` (respecting peak limiting when `track_peak` is known).
   - `WhytifyAudioBridge.setPlaybackParams(speed, pitch)` calls `controller.setPlaybackParameters(PlaybackParameters(speed, pitch))`. Reset to `(1.0f, 1.0f)` on launch and when neutral.
   - `WhytifyAudioBridge.setGain(effectiveVolume)` applies scalar volume on the main looper.
2. **Equalizer & Bass Boost (Hardware/Framework `AudioEffect` Path):**
   - Create `Equalizer(0, sessionId)` and `BassBoost(0, sessionId)` **lazily** inside `WhytifyMediaService.kt` *only* when the user enables EQ or Bass Boost (`!isNeutral`).
   - Release immediately when disabled or in `onDestroy()` to avoid unnecessary DSP/battery overhead and audio-session leaks.
   - Query device capabilities (`numberOfBands`, `bandLevelRange`, `getCenterFreq`) once on attach; expose a capability snapshot to Rust so UI hides unsupported controls cleanly.
   - Map Whytify's 10-band `i8` gains (`-12..+12 dB`) to the device's actual band center frequencies via linear interpolation in millibels (`dB * 100`), clamped to `bandLevelRange`.
   - Wrap all `AudioEffect` construction/parameter calls in `try/catch` (`IllegalArgumentException` / `UnsupportedOperationException` / `RuntimeException`) with graceful no-op fallback and a single UI notice—never crash playback!
3. **Optional Gapless Lookahead (R6.3):**
   - Keep `PlaybackActor` as the sole owner of the queue. Do **not** mirror the full queue into ExoPlayer.
   - Pass only the *single* resolved next track URI (`nextGen`, `nextUri`, metadata) to `WhytifyMediaService` via `addMediaItem`; clear/replace it whenever queue order, shuffle, repeat, or generation changes.
   - On `onMediaItemTransition(REASON_AUTO)`, emit `AndroidEvent::Ended` / transition event with the completed generation so `PlaybackActor` stays 100% authoritative.
4. **SAF Local `ebur128` Loudness (R6.2 note):**
   - Today `loudness.rs` expects a filesystem `Path`. On Android SAF, local files are opaque `content://` URIs. Rather than copying audio files, either rely on embedded `REPLAYGAIN_*` tags (already parsed during R4 scanning!) + online `stream.loudness_lufs` first, and optionally add a bounded `ParcelFileDescriptor` reader later if real-time EBU R128 measurement of untagged SAF tracks is approved.

---

## 4. Proposed Implementation Phases

### R6.1 — Speed, Pitch, ReplayGain Scalar Gain & Capability Plumbing (~1 day)
- **Deliverables:** Android JNI bridge for `setPlaybackParameters(speed, pitch)` and `setVolume(gain)`; wire `UiEffect::SetTrackLoudness` and `effects::push_current()` to `PlaybackActor` -> `WhytifyAudioBridge`; hide unsupported Android FX rows (`Reverb`, `Drive`, `PEQ`, `Crossfade`) behind a clean capability check; preserve `AudioFocus` and `MediaSession` position accuracy when `speed != 1.0`.
- **Files:** `src/android.rs`, `src/player/engine.rs`, `src/player/effects.rs`, `src/player/runtime.rs`, `src/features/settings/effects.rs`, `src/features/player/effects_popover.rs`, `WhytifyAudioBridge.kt`, `WhytifyMediaService.kt`.
- **Verification:** Host unit tests for gain/peak clamping, `semitones_to_ratio`, neutral-launch reset, and capability gating. Device check for speed/pitch accuracy, ReplayGain switching (YouTube Music + tagged local tracks), Bluetooth/wired pause-on-unplug, and AudioFocus ducking/loss.

### R6.2 — Graphic Equalizer, Presets & Bass Boost (~1.5–2 days)
- **Deliverables:** Lazy `audiofx.Equalizer` + `audiofx.BassBoost` controller inside `WhytifyMediaService.kt` (attached to `exoPlayer.audioSessionId`); 10-band-to-N-band millibel interpolation helper (pure Rust or pure Kotlin with unit tests); `Effects` persistence already in `settings.json`; mobile-friendly `EqSection` and presets inside `NowPlaying` FX sheet and `Settings -> Playback -> Audio Effects`; zero-overhead release when neutral.
- **Files:** `android/.../WhytifyAudioBridge.kt`, `android/.../WhytifyMediaService.kt`, `src/android.rs`, `src/player/effects.rs`, `src/features/player/effects_eq.rs`, `src/features/player/mobile.rs`, `src/features/settings/effects.rs`.
- **Verification:** Host tests for band-mapping interpolation & millibel clamping; device check on `SM_A176B` (EQ on/off, all 5 built-in presets, custom band sliders, Bass Boost, Bluetooth A2DP vs phone speaker, background screen-off stability, `dumpsys meminfo` / CPU delta when effects disabled vs enabled).

### R6.3 — Single-Lookahead Gapless Playback (Optional, ~1–1.5 days)
- **Deliverables:** Optional pre-queued next `MediaItem` (`nextGen`, `nextUri`) inside `WhytifyMediaService.kt` with strict generation matching and invalidation on queue/shuffle/repeat/seek changes; `PlaybackActor` remains the single authoritative queue.
- **Files:** `src/player/runtime.rs`, `src/android.rs`, `WhytifyAudioBridge.kt`, `WhytifyMediaService.kt`.
- **Verification:** Host tests for lookahead invalidation on queue edits/shuffle/repeat; device check with two back-to-back continuous audio tracks (online + local SAF).

### R6.4 — Release Build & R6 Device Acceptance (~0.5 day)
- **Deliverables:** Consolidated host suite (`fmt`, `clippy`, `cargo test`, `dom`, `native-host`), one ARM64 Release APK, physical acceptance pass covering R6.1–R6.3 + Bluetooth/wired headphones + battery/CPU sanity, and documentation update.

---

## 5. Risks, Compatibility Limits & Overhead

- **OEM `audiofx.Equalizer` Variance:** Some Android devices expose 5 bands, others 7–10; some Bluetooth codecs or spatial-audio modes ignore `audiofx` effects on the offload path. Always query device capabilities dynamically and catch/fallback gracefully without disrupting playback.
- **Audio Session Recreation:** If `ExoPlayer` changes `audioSessionId` (rare, e.g., route change or service recreation in `TEST_DROP_SESSION`), re-attach active `Equalizer`/`BassBoost` to the new `audioSessionId` and release the old instance.
- **Battery / CPU / Memory:** Speed/pitch (`Sonic` inside Media3) and ReplayGain scalar gain add negligible overhead and run only when active. `Equalizer`/`BassBoost` are **not instantiated** when disabled/neutral, ensuring zero idle cost.
- **API 26+ Floor:** `PlaybackParameters`, `ExoPlayer.setVolume`, `audiofx.Equalizer`, and `audiofx.BassBoost` are all available since API 9–23 (well below `minSdk=26`). `DynamicsProcessing` (API 28+) is intentionally avoided to keep API 26–27 compatible with zero extra dependencies.

---

## 6. Decisions Requiring User Approval Before R6 Implementation

1. **R6 Scope:** Approve shipping **R6.1 (Speed/Pitch/ReplayGain)** + **R6.2 (Graphic EQ/Presets/Bass Boost)** first, and confirm whether **R6.3 (Single-Lookahead Gapless)** should be included in R6 or deferred.
2. **Deferred Desktop FX:** Confirm deferring **Parametric EQ**, **Convolution Reverb**, **Distortion/Drive**, and **Dual-Player Crossfade** on Android (avoiding heavy custom `AudioProcessor` / dual-decoder complexity and new dependencies).
3. **SAF Untagged Loudness:** Confirm using **embedded `REPLAYGAIN_*` tags + online `stream.loudness_lufs`** for R6.1 rather than adding a new `ParcelFileDescriptor` `ebur128` decoder path for untagged SAF files right now.
4. **Equalizer Band Presentation:** Confirm keeping Whytify's **10-band UI** (interpolated to device bands on `audiofx.Equalizer`) vs. dynamically displaying the device's native band count (e.g., 5 sliders on typical phones).
