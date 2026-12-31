# Phase 8.4A — RC7 Build and Verification Plan

Date: 2026-12-31
Branch: `r7-release-hardening`
Status: **Executed in Phase 8.4B.** See the [build report](PHASE_8_4B_RC7_BUILD_VERIFICATION.md), [emulator results](PHASE_8_4B_RC7_EMULATOR_ACCEPTANCE.md) and [remaining physical plan](PHASE_8_4B_REMAINING_PHYSICAL_ACCEPTANCE_PLAN.md).
Primary personal phone: `SM-A176B` (`RZCYA1KNJTE`, Android 17 / API 37, `360 dp`) — **excluded until explicit owner approval for final physical acceptance**
Routine isolated test target: `emulator-5554` (`Medium_Phone_API_37.0`, Android 17 / API 37, `x86_64` + `libndk_translation.so` ARM64 translation, `4096`-byte pages, `1080×2400` @ `420 dpi`, WebView `145.0.7632.218`) — replaces the spare `vivo V2407` for routine RC7 testing (see [PHASE_8_4B_ANDROID_EMULATOR_PROVISIONING.md](PHASE_8_4B_ANDROID_EMULATOR_PROVISIONING.md)).

> Do **not** run destructive, backup-replace, wipe, or SAF-grant-revocation tests on `SM-A176B`. All destructive and synthetic-data checks run strictly on `emulator-5554` (zero personal data).
> Keep verification tiers strictly separate:
> - **Host-only verification:** `cargo test`, `clippy`, `fmt`, `CSS`, `DOM`, `verify-native-host.py`, headless Edge fixtures.
> - **Emulator runtime verification (ARM64 translation):** UI flows, onboarding, themes, `DATA01`, `D01`–`D08`, SAF/picker lifecycle, destructive synthetic tests. Does **not** prove real-device performance, Bluetooth compatibility, OEM battery behavior, or 16 KB page-size runtime compatibility.
> - **Native physical ARM64 verification (`SM-A176B`):** Final non-destructive acceptance only, after explicit owner approval.

---

## 1. Pre-Build Host Gate & Emulator Lifecycle (Before Building RC7)

1. Confirm clean working tree on `r7-release-hardening`.
2. **Shut down `emulator-5554` before heavy Rust/Gradle compilation** (16 GB host RAM):
   ```powershell
   adb -s emulator-5554 emu kill
   Get-Process -Name 'qemu-system-x86_64','emulator' -ErrorAction SilentlyContinue
   ```
   Confirm zero `qemu-system-x86_64` / `emulator` processes remain before compiling.
3. Run the full host regression suite once cleanly (not filtered):
   - `cargo fmt --check`
   - `cargo clippy -p whytify --all-targets -- -D warnings`
   - `cargo test --bin whytify` (confirm zero failures; expected `575` unit tests minus `7` ignored = `568`+ passed)
   - `cd tools; npm run css` (if styles touched) and `node --test scripts/test-dom.cjs` (`20/20`)
   - `python scripts/verify-native-host.py` (`314/314`)
   - `git diff --check`
4. Confirm zero lingering `GradleDaemon` or `cargo` processes (`gradlew --stop` only if needed; `BUILD01` prevents new ones).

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

## 3. Isolated Destructive & UX Verification (`emulator-5554`, ARM64 Translation)

After RC7 compilation completes and no lingering Gradle process remains, restart `Medium_Phone_API_37.0`:

```powershell
Start-Process -FilePath "$env:LOCALAPPDATA\Android\Sdk\emulator\emulator.exe" -ArgumentList '-avd','Medium_Phone_API_37.0','-netdelay','none','-netspeed','full'
adb -s emulator-5554 wait-for-device
```

Install RC7 exclusively on `emulator-5554` (keeping `SM-A176B` excluded). Run:

1. **`DATA01` (Required release gate):**
   - Import `wrong-types.json` (`"playlists": "NOT_AN_ARRAY"`), plus malformed `"liked": 123`, `"history": {}`, `"settings.theme": 42`, and `"podcasts.feeds": "bad"`.
   - Confirm every one fails immediately with a damaged-backup error, **zero** preview dialog, and **zero** library mutation.
2. **Remaining `D01`–`D08` & destructive synthetic-data tests:**
   - **`D01` `v1` end-to-end commit:** Valid `v1` backup JSON → confirm `Replace` → `force-stop` → cold launch → legacy playlists restored, missing v2 fields defaulted, zero autoplay.
   - **`D03` full queue/session parity:** Multi-track queue (`tracks`, non-zero `current`, `position_ms > 0`, `shuffle = true`, `repeat != Off`) → export → wipe/mutate → restore → `force-stop` → cold launch → exact parity, paused (no autoplay).
   - **`D05` duplicate merge & undo:** Seed synthetic duplicate tracks → merge → confirm pre-merge recovery backup → immediate undo (exact restore) → merge again → unrelated edit → confirm undo **rejects** and preserves the newer edit.
   - **`D07` OS SAF grant revocation & regrant:** Grant synthetic folder → play clip → revoke persisted access safely → rescan → clean unavailable state without crash/duplicate → regrant → rescan → playback recovers.
   - **`D04` / `D06` / `D08` synthetic checks:** Clean wipe preserving unrelated files, durable playlist creation + restart, and SAF/picker open/cancel/reopen + permission-deny cleanup.
3. **First-run, Home transition & UI verification (`UI01`–`UI07`):**
   - **Fresh-install onboarding (`UI01`, `UI02`, `UI05`):** Both Dark (`Gece`) and Light (`Kağıt`) themes — verify `"No account needed. Your library and preferences stay on your phone."`, compact Welcome card (`Emblem` + inline language picker + `"Find your first song"` + `"Skip for now"`), zero duplicated `HomeQuickGrid`, and 2×2 starter cards (`Liked Songs`, `Discover`, `Import`, `Local music`) with zero clipping.
   - **Empty-history Home (`UI06`):** After `"Skip for now"`, confirm starter grid, tinted 2×2 Moods, real provider discovery shelves, and `Explore podcasts` → `Discover shows`.
   - **Home transitions after listening & card preservation:** Play several tracks/artists/albums → return Home → verify Home transitions to established-user layout cleanly (`HomeQuickGrid`, `Recommended`, `Mixes`, `Recent`, horizontal mood pills) and artist, album, and single cards are preserved intact.
   - **Loading & offline states (`UI07`):** Verify bounded `RowSkeleton`, offline-no-cache notice + `Retry`, offline-with-cache banner + `Retry`, and empty-shelf guard.
   - **Minor layout fixes (`UI03`, `UI04`):** Confirm 1 empty newly created playlist + `New playlist` top edges align (`plTopDelta=0`), and `More` → `"Bring a playlist from somewhere else"` wraps cleanly without ellipsis.

---

## 4. Non-Destructive Final Physical Acceptance (`SM-A176B`, API 37, `360 dp`, Native ARM64)

**Excluded until explicit owner approval.** When approved, in-place update only (`adb install -r` + wait ~3 s):

1. Verify `firstInstallTime`, 8 permissions, `allowBackup` absent, queue/playlists/history preserved, Cover startup accent intact (no preset/light flash), no autoplay, cold startup latency, `0` crashes, `SETTINGS_DIFF=NONE`.
2. **Established-user Home preservation:** Verify 2-column `HomeQuickGrid`, `Recommended`, `Mixes`, `Recent`, `DiscoverRows` horizontal mood pills, `GenreRows`, `Liked`, and `ImportCard` render identically to `RC5`.
3. **Minor UI regressions:** Confirm `P8.2-UI01` (Liked Songs compact Row 2), `P8.2-UI02` (import footer `← Back` flush-start / `Next` flush-end), `UI03` (Playlists top-edge alignment), `UI04` (`More` import subtitle wrap), `RC3-BACK-01` (Android Back in import), and `RC5` Now Playing blurred artwork (`Cali Man`, `Mist`, colourful cover, rapid `A→B→A`, restart).
4. **Desktop wording check (host only):** Confirm desktop `home.welcome.body` and `first_run.subtitle` still say `"on this computer"`.

---

## 5. Remaining Gates Outside RC7 & Emulator Scope

- Real-device performance, Bluetooth compatibility, and OEM battery behavior (cannot be established on `emulator-5554`).
- API `26`–`34` physical/emulator runtime coverage.
- Real `16 KB` kernel page-size runtime load (`emulator-5554` uses `4096`-byte pages).
- Bluetooth A2DP silent-audio investigation (`258e9c6`) if it recurs.
- Refreshed online `cargo-deny` advisory check.
- Offline production keystore generation, signing, `com.suyashyadav21.whytify` cutover, migration guide, and finalized `docs/PRIVACY_NOTICE_DRAFT.md`.
