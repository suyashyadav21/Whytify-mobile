# Phase 8.4A — RC7 Build and Verification Plan

Date: 2026-12-31
Branch: `r7-release-hardening`
Status: **Planned — NOT executed** (awaiting separate owner approval for RC7 build and device testing)
Primary personal phone: `SM-A176B` (`RZCYA1KNJTE`, Android 17 / API 37, `360 dp`)
Spare isolated test phone: `vivo V2407` (`10BE7Z3PAC000LQ`, Android 15 / API 35, `4096`-byte kernel pages, `384 dp`)

> Do **not** run destructive, backup-replace, wipe, or SAF-grant-revocation tests on `SM-A176B`. All destructive checks run strictly on `vivo V2407` or another synthetic profile with zero personal data.

---

## 1. Pre-Build Host Gate (Before Building RC7)

1. Confirm clean working tree on `r7-release-hardening` containing all 6 Phase 8.4A commits.
2. Run the full host regression suite once cleanly (not filtered):
   - `cargo fmt --check`
   - `cargo clippy -p whytify --all-targets -- -D warnings`
   - `cargo test --bin whytify` (confirm zero failures; expected `575` unit tests minus `7` ignored = `568`+ passed)
   - `cd tools; npm run css` (if styles touched) and `node --test scripts/test-dom.cjs` (`20/20`)
   - `python scripts/verify-native-host.py` (`314/314`)
   - `git diff --check`
3. Confirm zero lingering `GradleDaemon` or `cargo` processes (`gradlew --stop` only if needed; `BUILD01` prevents new ones).

---

## 2. Exact RC7 Build Command & Offline Artifact Checks

Use the updated `scripts/build-android.ps1` (which now scopes `-Dorg.gradle.daemon=false` in `$env:GRADLE_OPTS` around `dx`):

```powershell
.\scripts\build-android.ps1 -Release
```

Verify **`BUILD01`** end-to-end:
- Wrapper returns cleanly to the shell prompt immediately after Gradle finishes (no multi-hour `Tee-Object` EOF hang).
- `$env:GRADLE_OPTS` matches its pre-run state (unset or prior value unchanged).
- Record total elapsed build time and confirm no lingering `GradleDaemon` process.

Align & sign using explicit `--v1-signing-enabled false --v2-signing-enabled true --v3-signing-enabled true` (matching Execution A / `RC`–`RC5` convention so `META-INF/ANDROIDD.*` bloat is avoided and `SHA256SUMS.txt` matches the exact published APK):

```powershell
$sdkBt = "$env:LOCALAPPDATA\Android\Sdk\build-tools\36.0.0" # adjust to installed build-tools
& "$sdkBt\zipalign.exe" -f -P 16 4 <unsigned.apk> <aligned.apk>
& "$sdkBt\apksigner.bat" sign --ks "$env:USERPROFILE\.android\debug.keystore" --ks-pass pass:android --key-pass pass:android --v1-signing-enabled false --v2-signing-enabled true --v3-signing-enabled true --out dist\private-beta\Phase8.4A-RC7\Whytify-Mobile-Phase8.4A-RC7.apk <aligned.apk>
& "$sdkBt\apksigner.bat" verify --print-certs dist\private-beta\Phase8.4A-RC7\Whytify-Mobile-Phase8.4A-RC7.apk
```

Offline artifact checks (must all PASS before any installation):
- Generate `SHA256SUMS.txt` and `README-TESTERS.md` directly from the final signed file (verify hash parity).
- Preserve all prior APKs untouched (`R7.3F`–`R7.4D`, `Phase8.1-RC`–`RC5`, `Phase8.3-RC6`).
- `0/15` forbidden diagnostic/test markers (`R7Diag*`, `Service.dump()`, `TEST_*`).
- `11/11` retained security/runtime markers.
- `4/4` ELF `LOAD` alignment `0x4000` (16 KB) + `zipalign -c -P 16 4`.
- `allowBackup=false`, `SafPickerActivity exported=false`, expected 8 permissions only.

---

## 3. Isolated Destructive & Data-Integrity Verification (`vivo V2407`, API 35)

Record pre-test settings (`SETTINGS_DIFF=NONE` target), verify `SM-A176B` excluded.

1. **`DATA01` (Required release gate):**
   - Import `wrong-types.json` (`"playlists": "NOT_AN_ARRAY"`), plus malformed `"liked": 123`, `"history": {}`, `"settings.theme": 42`, and `"podcasts.feeds": "bad"`.
   - Confirm every one fails immediately with a damaged-backup error, **zero** preview dialog, and **zero** library mutation.
2. **`D01` `v1` end-to-end commit:**
   - Import valid `v1` backup JSON → confirm `Replace` → `force-stop` → cold launch.
   - Verify legacy playlists restored, missing v2 fields default safely, and zero autoplay.
3. **`D03` full queue/session parity:**
   - Seed a multi-track queue (`tracks`, non-zero `current`, `position_ms > 0`, `shuffle = true`, `repeat != Off`) → export → wipe/mutate → restore → `force-stop` → cold launch.
   - Verify exact track list, active index, approximate seek position, shuffle/repeat states, and **paused** state (no autoplay).
4. **`D05` duplicate merge & undo:**
   - Seed synthetic duplicate tracks → merge duplicates → confirm pre-merge recovery backup created → test immediate undo (exact restore) → merge again → make an unrelated like/playlist edit → confirm undo **rejects** and preserves the newer edit.
5. **`D07` OS SAF grant revocation & regrant:**
   - Grant synthetic folder → play clip → revoke persisted access safely (Settings or approved debug helper, never clearing unrelated data) → rescan → confirm clean unavailable/revoked state without crash/duplicate → regrant → rescan → confirm playback recovers.
6. **Fresh-install UX (`UI01`, `UI02`, `UI05`, `UI06`, `UI07`):**
   - Fresh profile (`Gece` dark, then `Kağıt` light + custom accent):
     - Confirm `"No account needed. Your library and preferences stay on your phone."` (`UI01`).
     - Confirm compact Welcome card (`Emblem` + inline language picker + `"Find your first song"` + `"Skip for now"`), zero duplicated `HomeQuickGrid`, and 2×2 starter cards (`Liked Songs`, `Discover`, `Import`, `Local music`) with zero clipping (`UI02`, `UI05`).
     - Tap `"Skip for now"` → confirm starter grid, tinted 2×2 Moods, real provider shelves (when online), and `Explore podcasts` → `Discover shows` (`UI06`).
     - Test offline-no-cache notice + `Retry`, offline-with-cache banner + `Retry`, and bounded loading skeleton (`UI07`) without mutating device Wi-Fi globally unless temporarily toggled inside `try/finally` with explicit permission.
   - Test `UI03` (1 empty newly created playlist + `New playlist` card top edges aligned) and `UI04` (`More` → `"Bring a playlist from somewhere else"` wraps cleanly without ellipsis).

---

## 4. Non-Destructive Regression Verification (`SM-A176B`, API 37, `360 dp`)

In-place update only (`adb install -r` + wait ~3 s):

1. Verify `firstInstallTime`, 8 permissions, `allowBackup` absent, queue/playlists/history preserved, Cover startup accent intact (no preset/light flash), no autoplay, cold startup latency, `0` crashes, `SETTINGS_DIFF=NONE`.
2. **Established-user Home preservation:** Verify 2-column `HomeQuickGrid`, `Recommended`, `Mixes`, `Recent`, `DiscoverRows` horizontal mood pills, `GenreRows`, `Liked`, and `ImportCard` render identically to `RC5`.
3. **Minor UI regressions:** Confirm `P8.2-UI01` (Liked Songs compact Row 2), `P8.2-UI02` (import footer `← Back` flush-start / `Next` flush-end), `UI03` (Playlists top-edge alignment), `UI04` (`More` import subtitle wrap), `RC3-BACK-01` (Android Back in import), and `RC5` Now Playing blurred artwork (`Cali Man`, `Mist`, colourful cover, rapid `A→B→A`, restart).
4. **Desktop wording check (host only):** Confirm desktop `home.welcome.body` and `first_run.subtitle` still say `"on this computer"`.

---

## 5. Remaining Gates Outside RC7

- API `26`–`34` physical/emulator runtime coverage.
- Real `16 KB` kernel page-size runtime load (`vivo V2407` has `4096`-byte pages).
- Bluetooth A2DP silent-audio investigation (`258e9c6`) if it recurs.
- Refreshed online `cargo-deny` advisory check.
- Offline production keystore generation, signing, `com.suyashyadav21.whytify` cutover, migration guide, and finalized `docs/PRIVACY_NOTICE_DRAFT.md`.
