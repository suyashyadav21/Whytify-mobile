# Whytify Mobile — Phase 8.1 RC3 Physical Verification and Visual Acceptance

Date: 2026-12-31
Branch: `r7-release-hardening`
HEAD (baseline before this report): `d86d843`
Application source: **`e490b9a`** (`e490b9a3fa71bdb73596b9ee10e9f15b5eb8b114`)
APK: `dist/private-beta/Phase8.1-RC3/Whytify-Mobile-Phase8.1-RC3.apk` (`20,668,438` B, SHA-256 `087367B5C2C16B5711E5F95CF3265479A22E985EF378AD7F92F1C42C62DCC965`, cert `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`)
Device: Samsung `SM-A176B`, serial `RZCYA1KNJTE`, Android `17` / API `37`, `1080x2340`, override `480 dpi` (`360 dp` logical width)
Evidence directory: `target/r7-evidence/phase8-1-rc3-physical/` (gitignored)

> **Follow-up (`9e7548a`, 2026-12-31):** All three defects (`RC3-BACK-01`, `V06` wrap, `V14` trailing fade) are fixed and offline-verified in **Phase 8.1 RC4** (`CBD4DD623B35C3989A0A4FE3A54B68C78FE1DA208A72863850AAD4229A49F17A`). Physical verification of RC4 remains `PENDING`; private tester readiness remains `HOLD`. See [PHASE_8_1_RC4_FINAL_CORRECTIVE_BATCH.md](PHASE_8_1_RC4_FINAL_CORRECTIVE_BATCH.md).

Zero source edits, zero APK rebuilds, zero RC4 build, zero production signing, zero package migration, zero destructive tests, zero pushes/tags/publication, zero system setting modifications.

---

## 1. Ten Separate Verdicts

| # | Gate | Verdict | Basis |
|---|---|---|---|
| 1 | **RC3 installation** | **`PASS`** | In-place `adb install -r` succeeded (`INSTALL_EXIT=0`). `DEVICE_BASE_SIZE=20668438` exact match. `firstInstallTime` unchanged (`2026-12-15 21:15:23`), `lastUpdateTime=2026-12-31 01:00:10`, `ALLOW_BACKUP` absent, all 8 permissions + `ACCESS_LOCAL_NETWORK` preserved, `HAS_DIAG_DUMP=False`. |
| 2 | **Automated runtime smoke** | **`PARTIAL PASS`** | Cold launch `597 ms` (initial) / `460 ms` (recovery), no autoplay (`state=NONE(0)`), Home/Queue/Search/`X`/Storage/Privacy clean, `SETTINGS_DIFF=NONE`. **Failed** on Android `KEYCODE_BACK` inside `ImportDialog` (**`RC3-BACK-01`** deterministic Rust main-thread panic). |
| 3 | **Five UI corrections on physical hardware** | **`PARTIAL PASS`** | `RC3-UI01` (`V01`/`V13`) **PASS**; `RC3-UI02` (`V02`–`V04`) layout **PASS** (Android Back **`FAIL`** via `RC3-BACK-01`); `RC3-UI03` (`V05`) **PASS**; `RC3-UI04` (`V06`) **`PARTIAL PASS`** (`"Downloaded"` pill wraps `Default order`+`Select` to Row 3 at `360 dp`); `RC3-UI05` (`V07`) **PASS**; `V14` **`PARTIAL PASS`** (unconditional right-edge mask slightly darkens `History` `y` at max scroll). |
| 4 | **Now Playing ambient artwork restoration** | **`PARTIAL PASS`** | `V09`/`V11` confirmed real `img.ow-np-preblur` rendering for `STRANGE TRAILS` (distinct RGB gradients matching cover regions). `V08` (`Cali Man` / `Mist` monochrome) and `V10` (track transitions) **`PENDING`** owner check to avoid mutating the owner's queue. |
| 5 | **Owner visual acceptance** | **`PENDING`** | Automated inspection is not owner visual acceptance. Checklist A–G below. |
| 6 | **Remaining manual functional acceptance** | **`PENDING`** | Playback/notification/lock-screen/BT, SAF picker, disposable `D06` saves, and `V08`/`V10` remain pending. |
| 7 | **Private tester readiness** | **`HOLD`** | **Downgraded from evaluation `GO`:** deterministic P0/P1 panic-freeze **`RC3-BACK-01`** (`src/features/import/dialog.rs:33` → `flow.rs:85:14`) permanently freezes the UI on Android Back inside `Bring a playlist` until force-stopped. Fix and rebuild before sharing with testers. |
| 8 | **Isolated data-protection verification readiness** | **`PENDING`** | Isolated destructive `D01`–`D05`, `D07` revoke/regrant, and `D08` checks remain pending. |
| 9 | **Production signing readiness** | **`HOLD`** | Dev-signed PoC ID (`com.suyashyadav21.whytify.poc`); production keystore/cutover not started. |
| 10 | **Public release readiness** | **`HOLD`** | Blocked on `RC3-BACK-01`, `V06` wrap polish, owner visual acceptance, isolated data tests, API 26–36 / 16 KB runtime, provider compliance, and production signing/cutover. |

---

## 2. Critical Defect Found — `RC3-BACK-01` (Deterministic Panic / Freeze)

- **Severity:** **P0/P1 blocker** (downgrades Private Tester Readiness to `HOLD`).
- **Observed symptom (`V12`):** Inside `Library → + Add → Bring from elsewhere → Spotify`, dismissing Samsung Keyboard with Android `KEYCODE_BACK` froze the entire UI permanently. Android Back, on-screen `← Back`, `X` close (`v12-stuck-after-x.png`), and Home → Resume (`v12-after-bg-resume.png`) all failed to recover while `PID=19532` remained alive. Force-stopping was required to recover.
- **Exact logcat capture (`logcat-freeze-capture.txt`, `logcat-post-panic.txt`):**
  ```text
  12-31 01:04:07.829 19532 19532 D Activity: onKeyDown(KEYCODE_BACK), activity=dev.dioxus.main.MainActivity@d1afa6c
  12-31 01:04:07.917 19532 19561 I RustStdoutStderr:
  12-31 01:04:07.917 19532 19561 I RustStdoutStderr: thread 'main' (19562) panicked at src\features\import\flow.rs:85:14:
  12-31 01:04:07.917 19532 19561 I RustStdoutStderr: called `Result::unwrap()` on an `Err` value: AlreadyBorrowed(AlreadyBorrowedError)
  ```
- **Confirmed source root cause (`Cargo.toml` `edition = "2021"`, `src/features/import/dialog.rs:33-44`):**
  ```rust
  fn handle_back(ctx: Ctx) {
      match back_action(*ctx.step.peek(), *ctx.confirming.peek()) {
          BackAction::CancelConfirm => { let mut c = ctx.confirming; c.set(false); }
          BackAction::StepBack => ctx.back(),       // -> flow.rs:85 step.set(next) PANICS!
          BackAction::ConfirmClose => { let mut c = ctx.confirming; c.set(true); }
          BackAction::Close => close(ctx),
      }
  }
  ```
  In Rust edition 2021, temporaries inside a `match` scrutinee (`ReadableRef` guards from `ctx.step.peek()` and `ctx.confirming.peek()`) live until the end of the entire `match` expression, overlapping with every mutating arm (`StepBack` mutates `ctx.step`; `CancelConfirm` and `ConfirmClose` mutate `ctx.confirming`).
- **Control verification (`PID=23105`):** After force-stop and cold relaunch (`COLD 460 ms`), tapping **on-screen `← Back`** (which calls `ctx.back()` directly, bypassing `handle_back()`) cleanly returned `Apple Music → Source picker → YouTube / YouTube Music → X` close with **`RECOVERY_FATAL_COUNT=0`**.
- **Required fix (next corrective patch — NOT applied in this verification turn):** Copy `let step = *ctx.step.peek(); let confirming = *ctx.confirming.peek();` before `match back_action(step, confirming)`, and add unit tests exercising every `BackAction` arm (`CancelConfirm`, `StepBack`, `ConfirmClose`, `Close`).

---

## 3. Verification Matrix (`V01`–`V15`)

| Check | Result | Evidence | Notes |
|---|---|---|---|
| `V01` Queue menu opaque | **`PASS`** | `v01-queue-list.png`, `v01-queue-menu-open.png`, `v01-queue-menu-row2.png` | Solid `#1f1e22`, zero bleed-through, all 4 actions crisp (`Move up` disabled row 1 / enabled row 2), `Remove from queue` red, stays in viewport, `23 songs` intact. |
| `V02` Import Spotify layout | **`PASS` (layout)** | `v02-import-source-picker.png`, `v02-import-spotify.png` | 2×2 source picker clean; Spotify has full-width URL input stacked above full-width `Paste from clipboard`, balanced 2-col `← Back` / `Next` footer. |
| `V03` Import Apple Music layout | **`PASS` (layout)** | `v03-import-apple.png` | Recaptured cleanly on `PID=23105` (no `KEYCODE_BACK`); full-width input + stacked `Paste from clipboard` + balanced footer. |
| `V04` Import YouTube/YTM layout | **`PASS` (layout)** | `v04-import-youtube.png` | Recaptured cleanly on `PID=23105` after on-screen `← Back` from Apple Music; identical clean stacked layout, `X` closed cleanly. |
| `V05` Search `in the end` | **`PASS`** | `v05-search-in-the-end.png`, `v05-search-cleared.png` | Razor-sharp L/R alignment, full-width `Songs | Artists | Albums | Playlists` tabs (no clipping), thin `1 px` golden focus ring, `X` clear restores suggestions. |
| `V06` Liked Songs toolbar | **`PARTIAL PASS`** | `v06-liked-songs.png` | Row 1 clean (`Play`/`Shuffle`/`2 songs`), **but** when all liked songs are downloaded, the wider `"Downloaded"` pill wraps `Default order` + `Select` onto **Row 3** at `360 dp` (`480 dpi` override). |
| `V07` Downloads toolbar | **`PASS`** | `v07-downloads.png` | Exact 2 compact rows (`Play`/`Shuffle`/`2 songs · 4 MB`; `Default order`/`Select`), downloaded icons intact. |
| `V08` Now Playing monochrome (`Cali Man` / `Mist`) | **`PENDING`** | — | Deferred to owner checklist to avoid mutating owner's queue. |
| `V09` Now Playing settled ambient | **`PASS` (subtle cover)** | `v09-np-settled.png` | Real `img.ow-np-preblur` rendering (`STRANGE TRAILS`: top `(20,18,18)`, sides `(25,25,27)`, bottom `(22,19,20)`). |
| `V10` Now Playing transitions | **`PENDING`** | — | Deferred to owner checklist to avoid mutating owner's queue. |
| `V11` Now Playing cold open | **`PASS` (subtle cover)** | `v11-np-initial.png` | Real `img.ow-np-preblur` present immediately on open. |
| `V12` Import dialog + keyboard + Android Back | **`FAIL`** | `v12-import-keyboard.png`, `v12-stuck-after-x.png`, `v12-after-bg-resume.png`, `logcat-freeze-capture.txt` | Keyboard layout itself is clean (`v12-import-keyboard.png`), **but Android `KEYCODE_BACK` triggers deterministic `RC3-BACK-01` panic-freeze** (`flow.rs:85:14`). |
| `V13` Queue menu Back & tap-outside | **`PASS`** | `v13-after-back.png`, `v13-after-outside-tap.png`, `v15-library-add-menu.png` | Back dismisses only the menu; tap-outside dismisses cleanly; zero queue mutation. `+ Add` menu is also 100% opaque. |
| `V14` Library tab scrolling | **`PARTIAL PASS`** | `v14-library-playlists.png`, `v14-library-history.png` | `History` auto-scrolls cleanly into view; minor polish: unconditional trailing `mask-image` slightly darkens `y` and right active pill edge at max `scrollLeft`. |
| `V15` Nav, Privacy/Storage copy, crashes, settings | **`PASS`** | `v15-settings-top.png`, `v15-settings-storage.png`, `v15-settings-privacy.png`, `final-home.png`, `settings-after.txt` | Storage shows `"Copies kept on this device so songs start fast."` Privacy shows `"No developer telemetry"` + `"this device"` + zero false `D04` warning. Recovery `PID=23105`: `0` panics/crashes. `SETTINGS_DIFF=NONE`. |

---

## 4. Minor UI Polish Follow-Ups (Bundle with `RC3-BACK-01` Fix)

1. **`V06` (`RC3-UI04`):** `"Downloaded"` state pill forces `Default order` + `Select` onto Row 3 on `360 dp` (`480 dpi` override on `SM-A176B`). Keep compact label/flex so Row 2 stays single-row even when all tracks are downloaded.
2. **`V14` (Library tabs):** Remove/disable trailing `mask-image` fade once the tab strip reaches max `scrollLeft` (or use a scroll-position class) so `History` isn't darkened.

---

## 5. Pre/Post Device Safety Summary

- **Pre-install:** `package-before.txt`, `settings-before.txt` (`firstInstallTime=2026-12-15 21:15:23`, `lastUpdateTime=2026-12-30 20:34:10`, `ALLOW_BACKUP` absent, 8 perms + `ACCESS_LOCAL_NETWORK`).
- **Post-install:** `package-after.txt`, `cold-launch.txt` (`597 ms` initial cold, `460 ms` recovery cold, `lastUpdateTime=2026-12-31 01:00:10`, `DEVICE_BASE_SIZE=20668438`, `HAS_DIAG_DUMP=False`, no autoplay).
- **Settings diff:** **`SETTINGS_DIFF=NONE`** across all 21 tracked keys (only `;` vs space formatting difference in `wm_density` script output; actual values `Physical density: 450`, `Override density: 480` unchanged).
- **Leftover cleanup:** `/sdcard/rc3-*` verified `CLEAN`.
- **Final device state:** Awake on Whytify Home (`final-home.png`), `PID=23105`, `RECOVERY_FATAL_COUNT=0`, queue & library intact.

---

## 6. Owner Manual Visual Acceptance Checklist (`A`–`G`)

1. **A — Queue menu:** Open Now Playing → Queue → `⋯` menu on row 1 and row 2; confirm solid dark menu with no bleed-through and clean Back/tap-outside dismissal.
2. **B — Search:** Search `in the end`; confirm alignment, tabs, thin gold focus ring, and `X` clear.
3. **C — Liked Songs & Downloads:** Inspect both tabs; note whether the `V06` `"Downloaded"` Row 3 wrap bothers you at your normal font/display scale.
4. **D — Library tabs:** Switch `Playlists → Liked → Downloads → History`; confirm auto-scroll and note whether the `V14` trailing fade over `History` is noticeable.
5. **E — Import dialogs (use on-screen `← Back` / `X` only — do NOT press Android Back until `RC3-BACK-01` is fixed!):** Inspect Spotify, Apple Music, and YouTube/YTM layout & keyboard spacing.
6. **F — Now Playing ambient (`V08`/`V10`):** Play `Cali Man`, `Mist`, and a colorful track; confirm blurred artwork glow appears on all three and transitions smoothly (both cold open and track switch).
7. **G — Settings copy:** Confirm `Storage` says `"this device"` and `Privacy` says `"No developer telemetry"` with no warning banner.
