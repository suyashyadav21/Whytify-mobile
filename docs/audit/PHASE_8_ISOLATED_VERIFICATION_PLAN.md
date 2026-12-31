# Phase 8 / 8.2 — Isolated Verification Plan

Date: 2026-12-31
Status: **Partially executed on `vivo V2407` (API 35) in Phase 8.3 RC6 — Reconciled; remaining items moved to RC7** (run on a **spare ARM64 test device** or dedicated Android Work Profile with zero personal data)

> **Phase 8.3/8.4A update (2026-12-31):** See [PHASE_8_3_RECONCILED_VERIFICATION_MATRIX.md](PHASE_8_3_RECONCILED_VERIFICATION_MATRIX.md) for strict reconciled `D01`–`D08` outcomes from `vivo V2407` (`10BE7Z3PAC000LQ`) and [PHASE_8_4A_RC7_VERIFICATION_PLAN.md](PHASE_8_4A_RC7_VERIFICATION_PLAN.md) for the exact RC7 re-test checklist (`DATA01`, `D01` `v1` commit, `D03` queue/pos/shuffle/repeat, `D05` duplicate merge/undo, `D07` OS revoke/regrant, `UI01`–`UI07`, `BUILD01`).

Do **not** run destructive, grant-revocation, wipe, or restore tests against the owner's real personal profile on `SM-A176B`.

## 1. Host Environment Note (Emulators)

- Existing host AVD discovered: `Medium_Phone_API_37.0` (`x86_64`, system image `android-37.0/google_apis_playstore/x86_64`).
- Available host memory: ~`7.3 GiB` free / `15.7 GiB` total; free disk on `C:`: ~`64.8 GiB`.
- Limitation: Whytify currently builds `arm64-v8a` only. Running on `x86_64` AVD requires an explicit `x86_64-linux-android` build target (not authorized). Prefer a **spare ARM64 device** or dedicated Work Profile.

## 2. Non-Destructive Ordinary Build Smoke (Next Post-Phase-8.2 Build)

> **Historical note:** Phase 8.1 RC5 (`05230e0`, `601DA66AD987D9D2E0260726F200B0AE6D2FA1365EBAE263228CFE05F68488E9`) already passed physical verification and owner acceptance (**`13 PASS, 0 FAIL, 0 PENDING`**). No Phase 8.2 APK has been built yet.

When the next ordinary build containing Phase 8.2 (`P8.2-UI01`/`UI02`) is separately authorized and built:

1. **Baseline snapshot**: Capture `firstInstallTime`, `lastUpdateTime`, 8 granted permissions, tracked system settings, battery/thermal state.
2. **In-place update**: `adb install -r <apk>`, wait ~3 seconds, verify `firstInstallTime` and all 8 permissions unchanged (`allowBackup` absent in `dumpsys package`).
3. **Startup & continuity**: Launch normally, verify cold startup time, no autoplay, existing playlists/likes/history/queue intact, Cover startup accent intact (no preset/light flash).
4. **Targeted Phase 8.2 UI checks**:
   - Liked Songs across none, partial, queued, active, failed/retry, all-downloaded, 1-song, and empty states (exact 2 balanced rows at `360 dp`, no Row 2 Download wrap, clear interactive vs static distinction).
   - Bring a playlist footer alignment across Spotify, Apple Music, YouTube/YTM, Preview, and Failed (`← Back` flush-start, `Next`/primary flush-right) plus Android `KEYCODE_BACK` regression (`RC3-BACK-01`).
   - Quick Now Playing artwork regression check (`Cali Man`/`Mist`/colorful cover).
5. **Hygiene**: Confirm zero fatal/panic/ANR log lines, restore any touched setting, verify `SETTINGS_DIFF`, remove `/sdcard` temp files.

## 3. Isolated Destructive & Edge-Case Matrix (`D01`–`D08`, Synthetic Profile / Spare ARM64 Device Only)

**Prerequisites:** Dedicated spare ARM64 device or isolated Work Profile containing **zero personal data**, ADB serial explicitly targeted, synthetic fixture directory containing 2 short public-domain/local audio clips (`clip-a.m4a`, `clip-b.m4a`) and 1 unrelated marker file (`foreign-keep.txt`).

| ID | Setup / Fixture | Action / Command | Expected Result | Cleanup |
|---|---|---|---|---|
| `D01` | Synthetic library state `A` | Export backup JSON → mutate `A → B` → restore `A` → mutate `B → A` → force-stop & cold launch | Export snapshot matches committed `A`; post-restore writes keep `A` intact across restart (no delayed pre-restore overwrite) | Delete synthetic backup file |
| `D02` | Synthetic backup JSON | Start restore → immediately press Home / cancel picker / kill Activity during restore | `PlaybackActor` suspension clears on error/cancel/early return; app remains responsive on reopen | Verify normal playback control |
| `D03` | Synthetic podcast subscription | Trigger save / flush / halt with mock or offline feed | `PODCASTS` participates cleanly in `store::health` / `flush_all` / `halt_all` | Remove synthetic subscription |
| `D04` | Seeded playlists + `android-uris.json` + unrelated `foreign-keep.txt` | Trigger **Settings → Storage → Delete all my data**; separately test interrupted wipe (`.whytify-wipe-pending` present) | Owned files & `android-uris.json` removed; `foreign-keep.txt` untouched; no resurrection from in-flight writer; interrupted wipe shows warning `Banner` on Privacy screen with manual retry only | Wipe test profile / uninstall test profile app |
| `D05` | Duplicate tracks in synthetic library | Merge duplicates → mutate unrelated like/queue → trigger Undo | Undo refuses to clobber intervening unrelated changes; reports conflict cleanly | Remove synthetic tracks |
| `D06` | Read-only / write-failing synthetic store (fault-injected debug build only) | Save playlist, smart playlist, album add, duplicate merge/undo, backup pre-merge | Dialogs stay open with retry option; zero false success toasts | Restore writable test dir |
| `D07` | SAF folder grant on synthetic audio folder | Grant folder → revoke grant in Android Settings (or debug receiver on debug build) → rescan → regrant → rescan | Missing-media state shown without duplicates/crashes; regrant recovers cleanly; original audio files untouched | Remove test folder & profile |
| `D08` | Fresh test profile (`READ_MEDIA_AUDIO` ungranted) | Open file/folder picker → cancel immediately; separately trigger permission prompt and recreate/destroy Activity | `permissionPending` / `pickerPending` resets cleanly; scan state clears; app stays responsive | Reset test profile |

**Cross-check `P05` Bluetooth silence:** If silence recurs on a paired A2DP headset, capture `adb -s <serial> shell dumpsys audio` **before** resetting sound effects, then isolate one effect at a time (EQ, Bass Boost, ReplayGain, speed, pitch).

**Global post-test cleanup:** Compare pre-test vs post-test system settings (`SETTINGS_DIFF`), delete `/sdcard` temporary files, uninstall synthetic test app / remove Work Profile only after owner confirmation, leave personal profile completely untouched.

## 4. API 26–36 Verification Checklist

If spare ARM64 devices or approved ARM64 emulators become available for API 26, 29, 31, 33, 35:

- Verify cold launch without `NoSuchMethodError` (`getCurrentWindowMetrics` on API 26–29).
- Verify SAF-only library import on API 26–32 (zero legacy storage permission requests).
- Verify `READ_MEDIA_AUDIO` + `POST_NOTIFICATIONS` prompts on API 33+.
- Verify edge-to-edge inset clearance and system bar contrast on API 35.
- Verify `android:allowBackup="false"` behavior and absence of `ALLOW_BACKUP` flag.
- Verify 16 KB page-size runtime load on a real 16 KB kernel environment.

## 5. Ordinary Public-Release Gate

Before public release cutover (`com.suyashyadav21.whytify`, `1.0.0`, `versionCode 1`):

1. Complete physical verification of the next ordinary build containing Phase 8.2 corrections.
2. Execute §3 (`D01`–`D08`) on a spare ARM64 device or Work Profile.
3. Verify offline-generated production keystore signing, package migration backup/restore flow alongside `.poc`, refreshed online `cargo-deny`, and finalized `docs/PRIVACY_NOTICE_DRAFT.md`.
4. Confirm zero `R7Diag*` / `Service.dump()` / `TEST_*` markers in the release APK/AAB.
