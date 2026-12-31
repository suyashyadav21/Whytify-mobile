# Phase 8.4D — Emulator stabilization and remaining RC7 acceptance

Date: 2027-01-01 (Asia/Calcutta). Baseline: `ec0237a` on `r7-release-hardening`, clean working tree, no other ADB workload. Target: `emulator-5554` (`Medium_Phone_API_37.0`, Android 17 / API 37). Evidence folder: `target/r7-evidence/phase8-4d/`.

**Result: Stopped at the app-independent emulator health gate.** A cold Auto boot completed with no Whytify process running, then produced **10 Android system/app ANRs**, a **Settings launch timeout**, and both **“System UI isn't responding”** and **“Process system isn't responding”** dialogs. No new NVIDIA driver event occurred. Under the Phase 8.4D stop rules, Whytify lifecycle testing, accessibility replay, and SwiftShader comparison were not run on this unhealthy host/guest session.

## 1. Healthy baseline results

- **Pre-launch host headroom:** 15.68 GiB total RAM, **5,095 MiB free**, commit **17.19 / 25.68 GB** (8.49 GB free), no QEMU processes running, only the historical `nvlddmkm` Event ID 153 from `2026-12-31 20:22:36 +05:30`.
- **RC7 artifact verification:** `dist/private-beta/Phase8.4B-RC7/Whytify-Mobile-Phase8.4B-RC7.apk` (20,614,991 bytes) matches `SHA256SUMS.txt` and the installed guest `base.apk` byte-for-byte: `BC7B5B203AC82EBBD939FEBDC040429C0B1E2BF4FDBE8D80FF6B61A7B084666BC`.
- **AVD baseline:** `C:\Users\HP\.android\avd\Medium_Phone.avd\config.ini` SHA-256 `2BFC38A02117A1C200C89A26E18A05AE3AEB9C507BAFCC0B928453E49B372E41` (`hw.gpu.mode=auto`, `hw.ramSize=2048`, `vm.heapSize=336`). Unchanged post-run.
- **Cold Auto boot:** First attempt booted in 56.6 s (`auto-host-stdout.txt`) with no errors, then exited when the runner reaped the non-daemon process. Second cold Auto boot (daemon) reached `sys.boot_completed=1`, `activity` and `package` ready with `system_server` PID **736** stable across checks and guest `MemAvailable` **2,501,092 kB**. Guest GLES: `Google (NVIDIA Corporation), Android Emulator OpenGL ES Translator (NVIDIA GeForce RTX 3050 Ti Laptop GPU/PCIe/SSE2), OpenGL ES 3.1 (4.5.0 NVIDIA 617.42)`.
- **Host contention observed during boot:** `PAYDAY3-Win64-Shipping` (PID 22496) was consuming **2,529.0 MiB WS / 6,896.9 MiB PM** alongside `qemu-system-x86_64` (PID 14712) at **2,581.7–2,634.7 MiB WS / 5,869.2–5,880.3 MiB PM**. Host free RAM dropped to **1,048 MiB** and commit climbed to **29.45 / 30.89 GB** (1.44 GB headroom). Per policy, unrelated host processes were **not** terminated.
- **App-independent Android health check — FAIL:**
  - `HEALTH_ANR_COUNT: 10` (with **zero** Whytify PID running): `com.android.systemui` (`KeyguardService`, 20,035 ms), `com.google.android.inputmethod.latin`, `com.google.android.as` (twice), `system` (input dispatch timeout waiting on SystemUI ANR dialog, 6,602 ms), `com.google.android.apps.photos`, `com.instagram.lite`, `com.google.android.googlequicksearchbox:googleapp`, `com.google.android.gms`, and `com.google.android.settings.intelligence`.
  - `Settings` launch: `Status: timeout`, `LaunchState: UNKNOWN (-1)`, `WaitTime: 11916 ms`.
  - Screenshots preserved: `target/r7-evidence/phase8-4d/health-launcher.png` (**“System UI isn't responding”**) and `target/r7-evidence/phase8-4d/health-settings.png` (**“Process system isn't responding”**).
  - Windows System log: **no new `nvlddmkm`, `Display`, or `DxgKrnl` events** during this boot.
- **Clean teardown:** Emulator stopped gracefully (`QEMU_EXITED=True`), `AVD config.ini` SHA-256 unchanged, `settings` diff: `system=0`, `secure=0`, `global=1` entry changed by Android itself during boot (`audio_safe_volume_state: 3 → 1`; no setting was modified by automation).

## 2. Auto graphics lifecycle results

**Not executed (stopped at gate).** Because the cold Auto guest failed its app-independent health check with 10 system/app ANRs before Whytify was launched, running the RC7 lifecycle suite would confound host/guest saturation with Whytify behavior.

## 3. Software graphics comparison

**Not executed (insufficient host resources).** With host free RAM at **1,048 MiB** and commit at **29.45 / 30.89 GB** while `PAYDAY3-Win64-Shipping` held **6.9 GB PM**, launching `-gpu swiftshader` was withheld under the Phase 8.4D resource rule. Supported modes confirmed via `emulator -help-gpu`: `auto`, `host`, `software`, `lavapipe`, `swiftshader`, `swangle`.

## 4. Accessibility-tree discrepancy

**Not retested in Phase 8.4D** (gated by unhealthy emulator). The Phase 8.4C finding stands: on two Auto attempts after Back + warm relaunch, UIAutomator exposed only `Dioxus app` while `auto-rc7/warm-relaunch-passive.png` showed rendered Home with focused `MainActivity`, 49 `gfxinfo` frames, and no ANR. Re-verify with screenshot + hierarchy + one bounded touch on the same PID once a healthy emulator or physical device is available.

## 5. Remaining functional verification gaps

All retained Phase 8.4B successes remain valid and were **not** rerun: 568 host tests (0 failed, 7 ignored), RC7 build/APK integrity, three-listen Home transition, 11 malformed backup rejections, v2 backup round-trip, wipe/foreign-file preservation, duplicate merge undo, SAF revoke/regrant, and local Media3 playback.

Still **PENDING** (gated by emulator health or native device):

- **UI and discovery:** stale-cache banner and Retry with an expired cache; exact live `Song mixes` artwork vs title interaction; dedicated artist cards and navigation; remaining album/single parity; reduced-motion runtime verification; YouTube/Apple Music import link-step rechecks; remaining Liked Songs and download toolbar states.
- **On this device tab strip:** `ui-library-local-visible.png` / `home-after-listen-1.png` show the selected tab clipped to `On` at 411 dp; `ui-library-tab-scrolled.png` shows the full label after horizontal swipe.

## 6. Data protection matrix (D01–D08)

No new D01–D08 runtime subtests were executed because the emulator failed its health gate. The [Phase 8.4B data protection matrix](PHASE_8_4B_DATA_PROTECTION_FINAL_MATRIX.md) stands unchanged:

- **EMULATOR PASS:** D01, D02, D03, D04 (confirmed wipe + foreign-file preservation), D05, D06 (playlist creation/restart), D07 (SAF grant/scan/play/restart/revoke/regrant), D08 (permission denial, picker bg/resume, Don't keep activities).
- **HOST-ONLY PASS:** D04 interrupted-wipe journal & locked-file retry; D06 failed durable writes & retries; D08 stale callback rejection & cleanup.

## 7. Owner visual review and evidence index

Owner visually **accepted** the fresh welcome card, phone-specific wording, 2×2 quick-access grid, fresh Home after Skip, mood layout, album/single cards, Trending section, light theme, and visible artwork-derived accent.

**Correction confirmed:** `home-after-listen-1.png` and `home-after-listen-3.png` actually show **Library → On this device** (selected tab clipped to `On`), not Home. They are excluded as Home-transition visual evidence.

Existing verified paths under `target/r7-evidence/phase8-4b/`:

- **Fresh Welcome:** `01b-fresh-install-settled.png` (accepted)
- **Home after Skip for now:** `02-empty-home-after-skip.png` (accepted)
- **Home after first listen (top):** **MISSING** — `home-after-listen-1.png` is misnamed (shows Library → On this device); `home-after-listen-1-recent.png` shows scrolled-down Home (`Trending`, `New music videos`)
- **Home after three listens (top):** **MISSING** — `home-after-listen-3.png` is misnamed (shows Library → On this device)
- **Established Home after restart:** `home-after-all-restart-settled.png` (local-history state: `Liked Songs`, `Recently played`, Mood chips, `New albums & singles`, no clipped starter cards), `09b-home-established-after-like.png` and `09e-home-established-after-restart.png` (live-like state: `Liked Songs`, `Rainy Jazz Club`, `Jazz Cafe Music`, `Recommended for you`, `Mixes for you`, artwork-derived accent)
- **Dedicated artist cards:** **MISSING**
- **Album and single cards:** `09c-home-established-scrolled1.png`, `established-albums-after-horizontal.png` (accepted)
- **Light-theme (Kağıt) Home:** `04-empty-home-light.png` (accepted)
- **Playlist alignment:** `d06-persisted-playlist-grid.png`
- **More import subtitle:** `03-more-wrap.png`
- **Library `On this device` tab clipping & scroll:** `ui-library-local-visible.png` (clipped to `On`), `ui-library-tab-scrolled.png` (full label after swipe)

## 8. Emulator suitability verdict

- **Routine functional testing:** **CONDITIONAL** — only when the host has idle GPU/RAM headroom (no competing heavy games/apps).
- **UI acceptance:** **PARTIAL** — reliable for static layout screenshots once booted healthy; not reliable for accessibility-tree-only pass/fail checks.
- **Data-protection testing:** **SUITABLE (when healthy)** — bounded non-stress SAF/backup/wipe flows already passed cleanly on this AVD.
- **Final lifecycle reliability testing:** **UNSUITABLE** — Android system components repeatedly hit ANRs independently of Whytify across Phases 8.4B, 8.4C, and 8.4D (both with and without a host GPU error). Do not use this emulator for final stability sign-off or propose speculative Whytify fixes from its ANRs.

## 9. Remaining native acceptance plan (Samsung SM-A176B)

*Requires separate owner approval. Do **not** connect or operate the phone during Phase 8.4D.*

Use the exact existing RC7 APK (`dist/private-beta/Phase8.4B-RC7/Whytify-Mobile-Phase8.4B-RC7.apk`, SHA-256 `BC7B5B203AC82EBBD939FEBDC040429C0B1E2BF4FDBE8D80FF6B61A7B084666BC`).

1. Baseline current package info, install timestamp, permissions, settings, library, queue, and theme state.
2. In-place upgrade (`adb install -r`), wait ~3 s, cold launch. Confirm library/settings/queue preservation, no autoplay, no crashes/JNI errors/ANRs.
3. Verify established Home at top (quick-access cards, no clipped starter cards), artist cards & navigation, album/single cards, and `On this device` tab strip behavior on the 360 dp viewport.
4. Exercise Media3 local & stream playback, pause/resume, next/previous, seek, notification controls, and audio focus.
5. Test background/foreground, Back + warm relaunch, screen lock/unlock, and a bounded sequence of realistic lifecycle transitions.
6. Verify Now Playing artwork, dynamic artwork-derived accents across representative covers, and reduced-motion behavior.
7. Verify Bluetooth A2DP playback if available.
8. Check perceived responsiveness and compare post-test device settings against baseline.

## 10. Remaining release blockers

- Native ARM64 physical acceptance on `SM-A176B` (pending owner approval).
- Missing Home-transition (after 1 and 3 listens) and dedicated artist-card visual captures.
- Remaining UI/discovery gaps: stale-cache Retry, exact live `Song mixes` interaction, reduced motion, YouTube/Apple import link steps, remaining Liked/download toolbar states.
- Older Android API 26–36 coverage and 16 KiB kernel runtime execution.
- Public release gates: production signing, package ID cutover (`com.suyashyadav21.whytify`), final privacy/advisory checks per `docs/RELEASING.md`.

## 11. Restrictions verified

No application source modifications, no RC8, no APK build, no full `cargo test` rerun, no physical phone operations, no emulator image downloads, no permanent AVD edits, no NVIDIA driver or Windows system changes, no production signing, no package migration, and no Git push.

**Recommended next step:** Request separate owner approval for the **non-destructive native ARM64 smoke test on `SM-A176B`** using the existing RC7 APK. If additional emulator visual captures are wanted first, re-run only when the host is idle (no GPU-heavy games competing for RAM/VRAM).
