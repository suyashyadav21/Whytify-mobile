# Whytify Mobile — Phase 8.1 RC Now Playing Ambient Artwork Regression

Date: 2026-12-30
Branch: `r7-release-hardening`
Regression baseline: `2e53489` (`Phase8.1-RC`, app `66b4328`, `Whytify-Mobile-Phase8.1-RC.apk`)
Fix source commit: **`42fb598`** (`42fb59884fec550913edecd84de313f9a62565af`)
Corrected ordinary APK: `dist/private-beta/Phase8.1-RC2/Whytify-Mobile-Phase8.1-RC2.apk` (gitignored)
Evidence: `target/r7-evidence/phase8-1-rc-ambient-fix/`

Zero CSS changes, zero `vendor/` or Kotlin changes, zero CSP/security weakening, zero live CSS blur, zero `will-change`, zero desktop changes, zero pushes/tags/publication. Original `Phase8.1-RC` APK (`26823962...69B`) and companions preserved untouched.

---

## 1. Six Separate Verdicts

| Gate | Verdict | Rationale |
|---|---|---|
| **Root cause confirmation** | **CONFIRMED** | Android defaults `Settings::default().low_power` to `true` (`src/store/settings.rs:498`). Every R7.5 Batch 2 / UI03 static preblur path in `src/theme/mod.rs` suppressed generation, publication, and lookup when `LOW_POWER == true`. Plus secondary race/key bugs in `palette_net.rs`. |
| **Corrective implementation** | **COMPLETE (`42fb598`)** | Decoupled Now Playing's static `48×48` pre-blurred JPEG (`filter: none`, `~1–2 KiB`, zero live blur/animation) from `LOW_POWER`; kept `data-low-power` / `prefers-reduced-motion` flat `.ow-bd-layer` and motion tokens intact; added `Notify`-based single-flight waiter dedup + `small_url` cache key normalization. |
| **Host verification** | **PASS** | `DOM 15/15`, `cargo fmt --check`, `git diff --check`, `cargo clippy -p whytify --all-targets -- -D warnings` (0 `whytify` warnings), single clean `cargo test` **`562 passed; 0 failed; 7 ignored`** (`25.01 s`), ARM64 ordinary & `lifecycle-diagnostics` `cargo check` PASS (0 new warnings). |
| **Offline APK verification** | **PASS** | `Whytify-Mobile-Phase8.1-RC2.apk`: `20,660,246` B (`+4,096` B vs RC1), SHA-256 `D15D7E56...3CA`, `v2`/`v3` dev cert `2edeaecb...feb6a`, Release lint PASS, `allowBackup=0x0`, 8 perms, `0/15` diag/test markers, `16 KB` `0x4000` + `zipalign -c -P 16 -v 4` OK-compressed. |
| **Physical visual verification** | **`PENDING`** | `SM-A176B` (`RZCYA1KNJTE`) was disconnected (`adb devices -l` empty). `V01`–`V10` screenshot verification pending reconnection. |
| **Owner visual acceptance** | **`PENDING`** | Do **not** mark passed until owner visually confirms `Phase8.1-RC2` on device. |

---

## 2. Recorded Regression Evidence (`Phase8.1-RC`)

- Owner manual check on **Now Playing ambient artwork**: **`FAIL`** (unrelated `Phase8.1-RC` automated smoke checks remain intact).
- **Reference A (desired):** `Cali Man` — EsDeeKid (`19:02`, pre-`OPT-4`) — full-screen blurred silhouette + bright white halo glow behind album cover.
- **Reference B (regression):** `Mist` — EsDeeKid (`21:12`, `Phase8.1-RC`) — flat dark background with zero visible blurred artwork.
- **Historical screenshot comparison (proves exact regression commit):**
  - `target/r7-evidence/r7-5-batch1/screenshots/03-now-playing-opt1.png` (`BAND4BAND`, `15:10`, before `d63a540`): **full blurred artwork visible** (`1.48 MB` PNG).
  - `target/r7-evidence/r7-5-batch2/screenshots/05-opt4-now-playing.png` (`BAND4BAND`, `15:55`, after `d63a540`): **flat `(15, 11, 14)`**.
  - `target/r7-evidence/r7-5-final/screenshots/02-np-cold-t0.png`, `03-np-cold-after-2p5s.png`, `04-np-reopen.png` (`BAND4BAND`, `16:27`, after `528ee41`): **flat radial fallback `(20, 13, 14)`**; `service-dump-final.txt` showed zero `~2 KB` `edits_queued` after `2567 ms`.
  - `target/r7-evidence/phase8-physical/02-now-playing.png`, `phase8-1-physical/08-now-playing.png`, `phase8-1-ordinary-runtime/07-now-playing.png` (`CRANK`): **flat dark** (`~315 KB` PNGs; earlier automated smoke was fooled by monochrome cover contrast).

---

## 3. Confirmed Root Cause

### Primary Cause (`LOW_POWER` Default Suppression)
1. `Settings::default().low_power` is `cfg!(target_os = "android")` (`true`) in `src/store/settings.rs:498` (legacy default to avoid live CSS `filter: blur(56px)`).
2. Prior to `d63a540` (`OPT-4`), `NowPlaying` rendered `<img src="{url}" class="... blur-3xl">` unconditionally, ignoring `LOW_POWER`.
3. In `d63a540` + `528ee41` (`R7.5-UI03`), `NowPlaying` switched to the static `48×48` pre-blurred JPEG (`ow-np-preblur`), but **all five** paths in `src/theme/mod.rs` suppressed it when `LOW_POWER == true`:
   - `resolve_preblur_uri(..., low_power)` returned `None`.
   - `publish_preblur(...)` exited early.
   - `current_preblur_for(...)` skipped `cached_blurred_backdrop` and passed `low_power`.
   - `request_preblur_if_missing(...)` exited early.
   - `use_ambient_theme()` cleared `CURRENT_PREBLUR` and skipped `blurred_backdrop_for` / `publish_preblur`.
4. With monochrome artwork (`CRANK`, `Mist`), the `radial-gradient` accent fallback at `20%` under the `72%` dark scrim is visually indistinguishable from flat dark.

### Secondary Pipeline Bugs Found & Fixed
1. **Lost wakeup / duplicate fetch (`src/backend/palette_net.rs`):** `blurred_backdrop_for` returned `None` immediately when `blurred_in_flight()` already held the key, dropping wakeups when `NowPlaying::request_preblur_if_missing` raced `use_ambient_theme` or during rapid `A -> B -> A` skips. `palette_for` also did not coordinate with `blurred_in_flight()`, risking a duplicate download of `small_url(url)` on cold open.
2. **Rendition cache miss (`src/backend/palette_net.rs`):** `blurred_cache` hashed the raw cover URL instead of `small_url(url)`, missing instant reuse when two tracks share the same cover across differently sized Google CDN suffixes (`=w544` vs `=w120`).

### Verified Non-Causes
- **CSP (`src/app.rs:27`):** Allows `data:` in `img-src`.
- **Phase 8 WebView hardening (`RustWebView.kt`, `9a5034b`):** Does not block `data:image/jpeg;base64,...`.
- **Phase 8 `prefetchArtwork` hardening (`WhytifyAudioBridge.kt`, `77394e7`):** Media3 notification cache only; does not touch `NowPlaying` preblur.
- **`base64` encoder & `BLUR_DIM`/`BLUR_SIGMA`:** Verified valid; monochrome silhouette test confirms `max_l - min_l >= 120` after `48×48` blur.
- **Ordinary vs `lifecycle-diagnostics` parity:** Zero `#[cfg(feature = "lifecycle-diagnostics")]` branches in `NowPlaying` preblur, `src/theme/mod.rs`, or `src/backend/palette_net.rs`.

---

## 4. Minimal Fix Implemented (`42fb598`)

- **`src/theme/mod.rs`:** Removed `LOW_POWER` gating from `resolve_preblur_uri`, `publish_preblur`, `current_preblur_for`, `request_preblur_if_missing`, and `use_ambient_theme`'s preblur fetch/publish path. Kept `script.rs` / `.ow-bd-layer` flat under `data-low-power` / `prefers-reduced-motion` (only calls `apply_with_burl` when `!LOW_POWER`) and left `Settings::default().low_power` unchanged so existing installs do not unexpectedly re-enable app-wide decorative animations.
- **`src/backend/palette_net.rs`:** Replaced `HashSet<String>` in `blurred_in_flight()` with `HashMap<String, Arc<tokio::sync::Notify>>` (RAII `Drop` removes entry and calls `notify_waiters()`); waiters register `notified()` before re-checking cache and await leader completion. Coordinated `palette_for` on Android with the same guard. Normalized cache key via `url_key(&small_url(url))`. Gated Android/test-only helpers with `#[cfg(any(target_os = "android", test))]` for clean desktop Clippy.
- **`scripts/test-dom.cjs`:** Added `Phase 8.1 RC2` contract test verifying zero `LOW_POWER` suppression of static preblur, preserved `data-low-power`/`prefers-reduced-motion` on `.ow-bd-layer`, distinct `<img>` vs fallback `<div>`, ordinary/diag parity, single-flight waiter, and normalized key.
- **Preserved architecture:** Zero live `filter: blur(...)`, zero full-screen live `backdrop-filter`, zero persistent `will-change`, bounded 16-entry LRU, no repeated decode on position ticks, desktop untouched.

---

## 5. Verification Results

- `node --test scripts/test-dom.cjs`: **`15/15 PASS`** (`98.87 ms`)
- `cargo fmt --check` & `git diff --check`: **`PASS`**
- `cargo clippy -p whytify --all-targets -- -D warnings`: **`PASS`** (0 `whytify` warnings; pre-existing `wry` 1 / `dioxus-desktop` 3 unchanged)
- `cargo test` (single clean full run): **`562 passed; 0 failed; 7 ignored`** (`25.01 s`, includes expanded `ui03_cold_warm_rapid_stale_invalid_and_reopen_preblur_contracts`, `rc_ambient_monochrome_cover_retains_visible_halo_and_normalizes_keys`, and `rc_ambient_single_flight_waiter_receives_leader_result_and_cleans_up`)
- ARM64 `cargo check --target aarch64-linux-android` (ordinary & `--features lifecycle-diagnostics`): **`PASS`** (0 new warnings in edited files)

---

## 6. Corrected Ordinary APK (`Phase8.1-RC2`)

- Path: `dist/private-beta/Phase8.1-RC2/Whytify-Mobile-Phase8.1-RC2.apk`
- Size: **`20,660,246` bytes** (`+4,096` B / `+4.0 KiB` vs `Phase8.1-RC` `20,656,150` B)
- SHA-256: **`D15D7E56340EEFCB786E2B40E0B022F5F5EF774E7F7C3CAEBB03716E798E23CA`**
- Signing: `Verifies`, `v1=false`, **`v2=true`**, **`v3=true`**, cert SHA-256 **`2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`**
- Release lint: `lintVitalAnalyzeRelease`, `lintVitalRelease` **`PASS`** (zero exclusions; Gradle `1m 26s`)
- Manifest: `allowBackup=0x0`, `fullBackupContent`, `dataExtractionRules`, `networkSecurityConfig`, `debuggable` absent, `MainActivity launchMode=0x2`, `SafPickerActivity exported=0x0`, exact **8 permissions**
- Marker scan: **`0/15` forbidden diag/test markers**; production markers retained (`dioxus_desktop_set_edits_foreground`, `sndcdn.com`, `googleusercontent.com`, `image/webp`)
- `16 KB`: all 4 ELF `LOAD` segments **`0x4000`**; `zipalign -c -P 16 -v 4` **`1330684 lib/arm64-v8a/libmain.so (OK - compressed)`**, `Verification successful`
- `classes.dex`: `2,704,216` B uncomp / `1,328,386` B comp · `libmain.so`: `29,177,288` B uncomp / `12,570,828` B comp

Preserved untouched: `dist/private-beta/Phase8.1-RC/Whytify-Mobile-Phase8.1-RC.apk` (`20,656,150` B, `26823962D3CB62D4E8FD11FA043695683122909DF12887C09448409630D5D69B`).

---

## 7. Pending Physical Verification Plan (`V01`–`V10`, When `SM-A176B` Reconnects)

Install in place (`adb -s RZCYA1KNJTE install -r dist\private-beta\Phase8.1-RC2\Whytify-Mobile-Phase8.1-RC2.apk`), wait 3 s, confirm `firstInstallTime`/8 perms intact and `SETTINGS_DIFF=NONE`, then verify with screenshots:
- `V01` Cold launch → Now Playing on restored paused track (confirm real blurred silhouette/glow arrives, not flat dark)
- `V02` Monochrome cover (`Cali Man`, `Mist`, `CRANK`) — bright halo + dark silhouette glow visible
- `V03` Colorful cover (e.g. `BAND4BAND`) — rich artwork-derived ambient glow visible
- `V04` Same-artwork transition (`Cali Man` → `Mist`) — no flat-dark flash
- `V05` Different-artwork transition — clean update to new track's glow
- `V06` Rapid track switching (`A -> B -> A`) — no stale wrong-track glow
- `V07` Close & reopen Now Playing — immediate cached glow
- `V08` Background/foreground resume — glow preserved
- `V09` Home/Search/Library/More smoke + `0` crashes/errors
- `V10` Owner visual comparison against Reference A (`Cali Man`) — **only owner may mark acceptance `PASS`**
