# Whytify Mobile — R7.5 Final Corrective Release (`R7.5-UI03`)

Date: 2026-12-30
Branch: `r7-release-hardening`
Base HEAD: `77184d8` (Batch 2 physically verified; APK source `eb0ed24`)
Final R7.5 APK source commit: **`528ee41`** (`528ee41839a924aad59703686fffb730ae1aaab7`)
Diagnostic APK: `target/r7-evidence/r7-5-final-apk/app-release-dev-signed.apk` (`20,631,462` B, SHA-256 `89732755A7003590E4AFFF03D4AE34FB0BA5E2E020E93590AD87798855DA1BB3`)
Reference device: Samsung `SM-A176B`, serial `RZCYA1KNJTE`, Android `17` / API `37`, `90.0 Hz`, WebView `159.0.8154.107`
Evidence: `target/r7-evidence/r7-5-final/`

**Scope discipline:** Fixed **`R7.5-UI03`** only. Zero CSS rebuilds, zero broad optimizations, zero new dependencies, zero pushes, zero Phase 8 edits, zero ordinary Beta rebuilds, zero real user playlist edits.

---

## 1. Recorded User Acceptance (`R7.5 Batch 2` `8/8 PASS`; Cumulative `64/64 PASS`)

Recorded strictly as user-assisted checks across development cycles (**not** 64 independent tests of the latest APK):
- `R7.4C`: `31/31 PASS`
- `R7.4D`: `13/13 PASS`
- `R7.5 Batch 1`: `12/12 PASS`
- `R7.5 Batch 2`: **`8/8 PASS`** (`A01`–`A03` `3/3`, `B01`–`B02` `2/2`, `C01` `1/1`, `D01`–`D02` `2/2`; zero observations).
- **Closed:** `UI02` (`SmartPlaylistDialog`) and Batch 2 visual/functional acceptance.
- General UI/UX walkthrough recordings remain explicitly skipped by user decision.

---

## 2. `R7.5-UI03` Root Cause, Correction & Tests

### Root Cause Found
1. **Missing reactive publication (`src/theme/mod.rs`):** On cold start, `cached_palette(&url)` hit `palette.json` on disk, so `use_ambient_theme()` spawned `blurred_backdrop_for(&url)`. On completion it updated `.ow-bd-layer` and the 16-entry in-memory LRU, **without** notifying any Dioxus signal. The `palette_for(&url)` cache-miss path likewise wrote to the LRU without publishing reactively.
2. **Non-reactive read & cold fallback (`src/features/player/mobile.rs`):** `NowPlaying` ran a one-shot `cached_blurred_backdrop(&url)` lookup on mount (missing the async completion until a track change forced a re-render) and rendered no theme-consistent fallback gradient while `burl` was absent.

### Implemented Correction (`528ee41`)
- **`src/theme/mod.rs`:** Added `PreblurredCover`, Android `CURRENT_PREBLUR: GlobalSignal<Option<PreblurredCover>>`, pure helpers `accept_preblur_update` (fenced by `(generation, url)` and `data:image/jpeg;base64,`) and `resolve_preblur_uri` (respects `LOW_POWER`, validates URL match + JPEG prefix, falls back to warm LRU), `publish_preblur`, `clear_preblur_if_mismatch`, `current_preblur_for`, and `request_preblur_if_missing` (shares `GENERATION` and `blurred_in_flight()` dedup). Wired publication into both `cached_palette` and `palette_for` branches plus clear/error/`LOW_POWER` paths.
- **`src/features/player/mobile.rs`:** `NowPlaying` now subscribes reactively to `current_preblur_for(&url)`, invokes `request_preblur_if_missing(&url)` on mount/cover change (covers LRU eviction after reopen), and shows a subtle theme-consistent `radial-gradient(circle at 50% 28%, color-mix(in srgb, var(--ow-accent) 20%, transparent), transparent 70%)` fallback while unavailable (zero live CSS blur, zero persistent `will-change`, desktop `blur-3xl` untouched).
- **Regression test added:** `ui03_cold_warm_rapid_stale_invalid_and_reopen_preblur_contracts` covering (1) cold cache + restored track, (2) async publish, (3) warm LRU hit, (4) rapid `A -> B` track change + stale completion rejection, (5) missing/invalid/non-JPEG/`LOW_POWER`, and (6) close & reopen.

---

## 3. Host Verification & Final R7.5 Diagnostic APK

- `node --test scripts/test-dom.cjs` — **PASS (`14/14`, `127.86 ms`)**.
- `python scripts/verify-native-host.py` — **PASS (`314` files)**.
- `cargo fmt --check` & `git diff --check` — **PASS**.
- Full `cargo test` — **PASS (`558 passed; 0 failed; 7 ignored` across `565` tests, `15.62 s`)**.
- `cargo clippy -p whytify --all-targets -- -D warnings` — **PASS** (`0` warnings in `whytify`; pre-existing `wry` 1 / `dioxus-desktop` 3 unchanged).
- Android ARM64 ordinary & `--features lifecycle-diagnostics` `cargo check` — **PASS**.
- **Final R7.5 diagnostic APK (`528ee41`):**
  - Path: `target/r7-evidence/r7-5-final-apk/app-release-dev-signed.apk`
  - Size: **`20,631,462` B** (`19.68 MiB`, within `<= 22 MiB` budget).
  - SHA-256: **`89732755A7003590E4AFFF03D4AE34FB0BA5E2E020E93590AD87798855DA1BB3`**
  - Cert: `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a` (v2/v3 verified).
  - Build: **`1,003.9 s`** (Gradle `2m 22s`, Release lint PASS without exclusions).
  - Offline verification: `target/r7-evidence/r7-5-final-apk/offline-verification-report.txt` — **`OVERALL: PASS`** (`libmain.so` `29,104,496` B, `classes.dex` `2,703,748` B, 8/8 perms, no robot assets, all diag/prod/Batch 1 markers present).
- **Preserved historical APKs verified byte-for-byte unchanged:**
  - `R7.4D` ordinary Beta: `2CF61EC6A71EE6A0E6555CDD5FB75738C0970DBEFDFD83D063F626F2FD78D1A7`.
  - `R7.4D` diagnostic: `34910050C8091E14CEE8B8491516A950AF7B66CA5CB8EAACBF2D84286CD8AF30`.
  - `R7.5 Batch 1` diagnostic: `CF9FD545B4413EB035643F7563A8531E37E030BEAD40F58B97F6BC7E01835AEA`.
  - `R7.5 Batch 2` diagnostic: `60E19510C62F5039793DB4E8D1ED721670FF2DC047E45C52A1D3546272B27D70`.

---

## 4. Targeted Physical Verification (`SM-A176B`, `main=32668`, `wv=32736`)

- **Install & continuity:** `adb install -r` **PASS**, `FIRST_INSTALL_SAME=True`, `PERMS_SAME=True` (8/8), `MediaSession=NONE(0)` (no autoplay).
- **Cold startup:** **`LaunchState: COLD`, `TotalTime: 404 ms`** (`<600 ms` **PASS**).
- **Cover accent startup (`01-cold-home-accent.png`):** **PASS** — terracotta `BAND4BAND` accent on `Home` from cold launch (note: MiniPlayer thumbnail itself was still loading at `t=1.0 s`).
- **Brief nav & memory smoke:** `MEM_T0`: main `240.46` / wv `99.58 MiB`; **`MEM_T15S`: main `208.23` / wv `83.10 MiB`**.
- **Diagnostics & safety:** `FINAL_ERR_LINES=0`, `MAIN_PID_SAME=True`, `WV_PID_SAME=True`, `failures:` empty, `eq=45/45`, `last_ack_lat_ms=14 ms`, `tao=497/497 q=0`, `lock max_wait_us=2269 / max_hold_us=68382`, **`SETTINGS_DIFF=NONE`**, `SDCARD_LEFTOVERS=` empty, display asleep.

### Honest `R7.5-UI03` Physical Screenshot Result — **Fallback Verified; `<img>` Glow NOT Confirmed**
Exact RGB sampling (`struct`+`zlib`) across background points `(60,260), (540,260), (1020,260), (60,1200), (1020,1200), (540,2100)`:
- Batch 1 (`03-now-playing-opt1.png`, old live `img.blur-3xl`): `[(18,16,20), (44,32,35), (20,18,22), (30,20,22), (44,36,37), (14,9,12)]`.
- Batch 2 (`05-opt4-now-playing.png`, no fallback, no `burl`): `[(15,11,14) × 6]` (completely flat).
- Final (`02-np-cold-t0.png` `1,206,120` B, `03-np-cold-after-2p5s.png` `1,206,120` B, `04-np-reopen.png` `1,206,021` B): `[(20,13,14), (22,13,15), (20,13,14), (19,13,14), (19,13,14), (15,11,14)]`.
- **Conclusion:** The subtle warm `radial-gradient` fallback **did** eliminate Batch 2's flat `(15, 11, 14)` appearance, **but `<img class="ow-np-preblur">` did NOT render within the 2.5 s window or reopen** (`service-dump-final.txt` showed zero `~2 KB` `edits_queued` after `ms=2567`). Because `blurred_backdrop_for` silently swallows errors via `.await.ok()?`, we cannot tell from this trace whether `BAND4BAND`'s `small_url` download timed out/errored or returned `None`. Note also `05-smart-final-3rules.png` was not captured (Library dump timing).
- **Status:** Mark **`R7.5-UI03`** as **`Implemented — host verified; cold-start fallback verified, async preblur image arrival unconfirmed`**. Recommend adding a single sanitized error/outcome diagnostic counter if you want to pinpoint why cold `blurred_backdrop_for` didn't emit on `BAND4BAND` (without blocking Phase 8!).

---

## 5. R7.5 Performance Closure Decision & Open Targets

**Decision:** Planned R7.5 optimization work (`OPT-1`–`OPT-5`, `UI01`–`UI03`) is **complete** at the implementation level. **Defer further broad performance tuning** unless new evidence or private beta feedback justifies it.

### Open Quantitative Performance Targets (NOT Relaxed, NOT Marked Passed)
- **90 Hz cached navigation jank (`<10%`):** Measured `W1` **`88.60%` (B1) / `92.46%` (B2)**; `W3` `88.76–92.00%`. Note: Exynos GPU DVFS variation (`208` vs `611 MHz` in Perfetto) is a supported contributing hypothesis for the B1→B2 `drawVk` swing (`11.73` vs `16.34 ms`), **not** proof of an unavoidable hardware floor.
- **Settled WebView renderer PSS (`<100 MiB`):** Measured **`105.60–116.59 MiB`** across B2's 3×120 s cycles (flat `C2→C3` within `+1.1 MiB`, no leak established — does **not** prove all leaks are absent).
- **Warm startup, true touch-to-present latency, and DSP overhead:** `HOT` start measured `62–67 ms` (`<100 ms`), `COLD` `404–526 ms` (`<600 ms`), `main` settled `191.6–211.1 MiB` (`<260 MiB`), APK `19.68 MiB` (`<=22 MiB`); **true `WARM` (`LaunchState: WARM`), end-to-end touch-to-photon latency, and DSP CPU overhead (`<15%`) remain unverified.**

---

## 6. Prioritized Remaining Release-Hardening Plan (Not Started)

1. **Ordinary Private Beta Smoke Test (Immediate, 1 trusted tester):** Install preserved `dist/private-beta/R7.4D/Whytify-Mobile-R7.4D-Beta.apk` (`2CF61EC6...`) on a separate tester device (note: lacks R7.5 optimizations until a future ordinary Beta cut) and verify core install/launch/playback/library/search.
2. **`R7.5-UI03` Cold `blurred_backdrop_for` Telemetry Check (Tiny, optional):** If desired before next Beta cut, log a sanitized numeric/reason result when `blurred_backdrop_for` fails or is skipped (`http_err` / `decode_err` / `in_flight` / `low_power`) to confirm why `BAND4BAND` stayed on the radial fallback on cold open.
3. **Intermittent UI Freeze Monitoring (`F01`–`F08`):** Retain `Service.dump()` diagnostics; capture two dumps ≥6 s apart before touching the phone if a freeze ever recurs during extended natural listening (≥2 h including ≥30 min hidden).
4. **Bluetooth Audio Silence & FX Session Reliability (`P05`):** Capture live `AudioFlinger` / `dumpsys audio` state before resetting FX if Bluetooth silence recurs; isolate EQ/BassBoost/ReplayGain/speed/pitch across BT, wired, and speaker outputs.
5. **Remaining Data Integrity, Backup/Restore & SAF Checks (`D01`–`D08`):**
   - Synthetic-profile destructive wipe/journal recovery test (`D04`, requires explicit approval — never on user data!).
   - Physical backup export → mutate → restore → post-restore write persistence (`D01`–`D03`) & podcast preservation.
   - Exact test-folder SAF grant revocation/regrant recovery (`D07`, requires fresh Debug APK + reinstall Release afterwards).
   - Remaining physical write-failure retry check (`D06`) and `TH01` controlled A/B artwork grid (only if freeze recurs).
6. **Phase 8 — Security, Provider Boundaries & Android Compatibility (`L02`, `L03`, `L04`):**
   - Explicit OS backup exclusion policy (`android:allowBackup` / `dataExtractionRules`, `L02`).
   - Artwork/redirect privacy alignment (`prefetchArtwork` redirect policy vs `docs/PRIVACY.md`, `L03`).
   - Investigate controller scope & silent JNI failure paths (`L04`).
   - API 26–36 runtime compatibility check (incl. `tao` `getCurrentWindowMetrics()` API 30 guard) & `R8`/JDK lint hygiene.
7. **Production Signing, Package Cutover & Release Migration:** Create offline production keystore (never committed), plan cutover from `com.suyashyadav21.whytify.poc` to `com.suyashyadav21.whytify` (backup/export migration guide for testers), final ordinary Release build + offline verification + clean-device smoke test.

---

## 7. Concise User-Assisted Checklist (Final R7.5)
1. **UI03 cold glow:** Force-close and reopen → immediately open Now Playing → note whether the subtle warm glow is acceptable and whether switching to another song produces the brighter full artwork glow.
2. **UI03 rapid skip & reopen:** Skip 3 songs quickly with Now Playing open (no stale wrong-song color), close & reopen Now Playing.
3. **Batch 2 regression sanity:** Confirm Cover accent startup, `SmartPlaylistDialog` (no saving), `+ Add` dropdown, Search typing/`X` clear, and normal/lock-screen playback.

**Stopped after reporting results.** Ready for your go/no-go on Phase 8 or the optional `blurred_backdrop_for` diagnostic check.
