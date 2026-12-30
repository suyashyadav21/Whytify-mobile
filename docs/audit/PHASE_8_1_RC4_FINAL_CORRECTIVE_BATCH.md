# Whytify Mobile — Phase 8.1 RC4 Final Corrective Batch

Date: 2026-12-31
Branch: `r7-release-hardening`
Baseline HEAD: `54e9971` (RC3 app source `e490b9a`)
RC4 application source commit: **`9e7548a`** (`9e7548a935b9be7749e3e0701eb35f866be9eb58`)
Consolidated ordinary APK: `dist/private-beta/Phase8.1-RC4/Whytify-Mobile-Phase8.1-RC4.apk` (gitignored)
Evidence directory: `target/r7-evidence/phase8-1-rc4/` (gitignored)

Zero pushes, zero tags, zero publication, zero production signing, zero package migration, zero destructive testing, zero automatic device installation, zero desktop regressions, zero live CSS blur/backdrop-filter, zero new dependencies or permissions.

---

## 1. Twelve Separate Verdicts

| # | Gate | Verdict | Basis |
|---|---|---|---|
| 1 | **Android Back root-cause confirmation** | **`CONFIRMED`** | Independently reproduced on host via real `VirtualDom` + `Signal`s (`rc4_pre_fix_match_scrutinee_peek_panics_with_already_borrowed` and `rc4_pre_fix_confirming_match_scrutinee_also_panics`). Under Rust 2021 (`Cargo.toml:4`), `match back_action(*ctx.step.peek(), *ctx.confirming.peek())` holds `ReadableRef` guards across every mutating arm (`StepBack` → `flow.rs:85:14`, `ConfirmClose`, `CancelConfirm`), bypassing compile-time `E0502` because `Signal` is `Copy`. |
| 2 | **Android Back corrective implementation** | **`COMPLETE (`9e7548a`)`** | Copied `let step = *ctx.step.peek(); let confirming = *ctx.confirming.peek();` before `match back_action(step, confirming)` (and before branching in `request_close` and `footer` cancel handler). No `catch_unwind`, restart, suppression, or delay workarounds. Signal-backed `VirtualDom` tests cover all 4 `BackAction` arms, Spotify/Apple/YouTube, repeated Back, reopen/reset, and stale token invalidation. |
| 3 | **Related borrowing audit** | **`PASS` (no additional live conflicts)** | Grepped `match` / `if let` / `if` with `.peek()` / `.read()` across `import/`, `library/`, `player/`, `settings/`, `tracks/playlist_dialog.rs`, and `mobile.rs`. `mobile.rs:871` is an existing regression repro test; `duplicates.rs:611` and `backup.rs:710` mutate only inside `spawn(async move { ... })`; `smart.rs:318` ends its `if let` statement before `pending_commit.set(...)` (`:374`). |
| 4 | **Liked Songs layout correction (`RC4-02`)** | **`COMPLETE (`9e7548a`)`** | Non-interactive compact all-downloaded state renders as quiet `.ow-compact-dl-status` (`role="status"`, `aria-label`, `Icon 14`, `truncate`, zero button border bloat); tightened `.ow-mobile-list-toolbar` spacing. Headless Edge matrix: exact **1 toolbar row (`48 px`)** at `360 dp` (`393`/`412`/`600`/`840 dp`, Gece & Kağıt) with zero overlap/overflow; graceful 2-row wrap at `320 dp` and long locales (`de`, `id`). Downloads toolbar untouched. |
| 5 | **Library tab fade correction (`RC4-03`)** | **`COMPLETE (`9e7548a`)`** | Removed both unconditional `mask-image` rules from `.ow-mobile-library-tabs`. Added event-driven, zero-polling, RTL-safe `data-fade-left` / `data-fade-right` tracking (`scroll` + `ResizeObserver` + `resize` + `requestAnimationFrame` post-`scrollIntoView`, `tol=2 px`, `use_drop` cleanup). Headless Edge verifies zero trailing fade on `History` at max scroll (and `max - 1.2 px` tolerance), zero fade when all tabs fit (`393+ dp`), and exact RTL mirror. |
| 6 | **Host verification** | **`PASS`** | `CSS 230 ms`, `DOM 17/17`, `verify-native-host 314/314`, `fmt --check`, `diff --check`, Clippy `0` `whytify` warnings, **single clean full `cargo test`: `565 passed; 0 failed; 7 ignored` (`28.45 s`)**, ARM64 ordinary & `lifecycle-diagnostics` PASS (`298` pre-existing warnings, `0` new). |
| 7 | **Offline APK verification** | **`PASS`** | `20,590,415` B, SHA-256 `CBD4DD623B35C3989A0A4FE3A54B68C78FE1DA208A72863850AAD4229A49F17A`, `v2`/`v3` dev cert `2edeaecb...feb6a`, Release lint PASS, `allowBackup=false`, `SafPickerActivity exported=false`, 8 perms, `0/15` forbidden diag/test markers, `11/11` retained prod/RC4 markers, ELF `0x4000` (4/4 `LOAD`), `zipalign -c -P 16 -v 4` OK-compressed. |
| 8 | **Physical verification** | **`PASS` (`RC4-BACK-01`/`RC4-03`), `PARTIAL PASS` (`RC4-02`)** | Installed in place on `SM-A176B` (`2026-12-31`). `B01`–`B06`/`B08`/`B09` **`PASS`** (`9/9` cycles, `PID=8041`, `0` panics/ANRs/freezes); `RC4-03` **`PASS`** (`History` unmasked); `RC4-02` **`PARTIAL PASS`** (quieter `"Downloaded"` chip, still Row 3 wrap at `360 dp` with Inter Variable). See [PHASE_8_1_RC4_PHYSICAL_ACCEPTANCE.md](PHASE_8_1_RC4_PHYSICAL_ACCEPTANCE.md). |
| 9 | **Owner acceptance** | **`PENDING`** | Visual checklist and `V08`/`V10` monochrome/transition checks remain pending. |
| 10 | **Private tester readiness** | **`GO` (evaluation only)** | Resumed after physical closure of `RC3-BACK-01` and clean ordinary runtime smoke; APK unchanged and not distributed automatically. |
| 11 | **Production signing readiness** | **`HOLD`** | Dev-signed temporary PoC ID (`com.suyashyadav21.whytify.poc`); production cutover separate. |
| 12 | **Public release readiness** | **`HOLD`** | Blocked on RC4 physical/owner acceptance, isolated `D01`–`D08`/SAF checks, API 26–36 & 16 KB runtime, provider compliance, and production signing/cutover. |

---

## 2. Exact Source Changes (`9e7548a`, 7 files, `+317 / -16`)

- `src/features/import/dialog.rs`: Copied `step` / `confirming` before `match back_action(...)` (`handle_back`), `request_close`, and `footer` cancel handler. Added 3 real `VirtualDom` signal-backed unit tests (`rc4_pre_fix_match_scrutinee_peek_panics_with_already_borrowed`, `rc4_pre_fix_confirming_match_scrutinee_also_panics`, `rc4_handle_back_covers_all_arms_providers_reopen_and_stale_cancellation`).
- `src/features/import/flow.rs`: Added `#[cfg(test)]` helpers `cancel_and_token_for_test` and `is_current_for_test`.
- `src/features/downloads/button.rs`: Replaced bulky bordered button chrome on compact all-downloaded `role="status"` span with quiet `.ow-compact-dl-status` (`aria-label`, `Icon 14`, `truncate`). Active download button (`44 dp+`), in-progress ring (`48×48`), and desktop layout unchanged.
- `src/features/library/tabs.rs`: Added deterministic `ow-tablist-{group}` ID, JSON-quoted safe `tab_fade_script` (`ResizeObserver`, passive `scroll`, `window.resize`, `tol=2 px`, RTL `direction==='rtl'`, post-`scrollIntoView` `requestAnimationFrame`), and `use_drop` cleanup (`__owTabFade.destroy()`).
- `tools/tailwind.css` & `assets/main.css` (Tailwind v4.3.5, `230 ms`): `.ow-compact-dl-status` + tighter `.ow-mobile-list-toolbar` spacing; removed both unconditional `mask-image` declarations on `.ow-mobile-library-tabs` and replaced with `[data-fade-left]` / `[data-fade-right]` mask rules.
- `scripts/test-dom.cjs`: Added `RC4` contract test (`17/17 pass`).

---

## 3. Related Borrowing Audit Results

Scanned `match` / `if let` / `if` lines with `.peek()` or `.read()` across `src/features/import/`, `src/features/library/`, `src/features/player/`, `src/features/settings/`, `src/features/tracks/playlist_dialog.rs`, and `src/features/mobile.rs`:
- **`src/features/import/dialog.rs:33` (`RC3-BACK-01`):** **CONFIRMED live panic** on `StepBack`, `ConfirmClose`, and `CancelConfirm` — **FIXED**.
- **`src/features/mobile.rs:871`:** Already inside the `u02_repro_if_let_peek_clone_then_write_panics_on_real_global_signal` unit test (production `consume_skip_target` already drops its guard via `slot.take()`).
- **`src/features/library/duplicates.rs:611` & `src/features/settings/backup.rs:710`:** Mutations occur inside `spawn(async move { ... })`, after the synchronous `if let` guard drops.
- **`src/features/library/smart.rs:318`:** `let (gen, saved_id) = if let Some(pending) = pending_commit.peek().clone() { ... } else { ... };` completes before `pending_commit.set(...)` at line `374`.
- **Plain `if` conditions (`dialog.rs:53/56/169`, `state.rs:73-77`, `new_dialog.rs:22/30/33`, `mobile.rs:80/89/214`):** Safe under Rust 2021 drop order (`dialog.rs:53/56/169` also explicitly bound to locals for clarity).

---

## 4. Rendered Layout Verification (Headless Edge — Synthetic HTML Fixture)

*Fixture uses compiled `assets/main.css` and verified `tab_fade_script` logic. Not physical Android WebView verification.*
Evidence: `target/r7-evidence/phase8-1-rc4/rendered-layout-measurements.json`, `target/r7-evidence/phase8-1-rc4/rc4-layout-composite.png`.

| Case | Toolbar H (Rows) | First Song Top | `dl` W×H | `Sort` W×H | `Select` W×H | Overlap / Overflow |
|---|---|---|---|---|---|---|
| `360 dp` All Downloaded EN `1.0x` (Gece & Kağıt) | **`48 px` (1 row)** | `130 px` | `105×30` | `123×48` | `78×48` | `false / false` |
| `393` / `412` / `600` / `840 dp` All Downloaded EN `1.0x` | **`48 px` (1 row)** | `130 px` | `105×30` | `123×48` | `78×48` | `false / false` |
| `320 dp` All Downloaded EN `1.0x` | `86 px` (2 rows) | `168 px` | `105×30` | `123×48` | `78×48` | `false / false` |
| `360 dp` All Downloaded DE (`Heruntergeladen`) | `86 px` (2 rows) | `168 px` | `128×30` | `167×48` | `109×48` | `false / false` |
| `360 dp` All Downloaded ID (`Sudah diunduh`) | `86 px` (2 rows) | `168 px` | `119×30` | `130×48` | `67×48` | `false / false` |
| `360 dp` None / Partial Downloaded EN | **`48 px` (1 row)** | `130 px` | `107×48` | `123×48` | `78×48` | `false / false` |
| `360 dp` Downloading (progress ring) | **`48 px` (1 row)** | `130 px` | `48×48` | `123×48` | `78×48` | `false / false` |
| `360 dp` 1 Song All Downloaded | **`30 px` (1 row)** | `112 px` | `105×30` | — | — | `false / false` |
| `360 dp` Empty | `0 px` (0 rows) | `0 px` | — | — | — | `false / false` |

*Note on `1.3x` / `2.0x` font scaling:* Headless Edge applied `font-size: 130%/200%` to the fixture shell; Tailwind's `text-sm`/`text-xs` utility classes use `rem` (bound to `:root`), so real Android `font_scale` (which scales root `rem`) will wrap naturally via `flex-wrap` with zero clipping.

**Library Tabs (`RC4-03`):**
- `320 dp` LTR (`scrollW=327`, `clientW=284`, `max=43`): `init` `l=null, r=true` · `mid` `l=true, r=true` · `end` `l=true, r=null` (**`History` 100% unmasked**) · `endTol (max-1.2px)` `l=true, r=null`.
- `360 dp` LTR (`max=3`): `init` `r=true` · `end` `l=true, r=null` · `endTol` `l=null, r=null`.
- `393` / `412` / `600` / `840 dp` LTR (`max=0`): `l=null, r=null, mask=false`.
- `360 dp` RTL (`max=3`): `init` `l=true, r=null` · `end` `l=null, r=true` (exact mirror).

**Import Link Preservation (`360 dp`):** `inputW=326`, `pasteW=326`, `stacked=true`.

---

## 5. Consolidated Host Verification

- `npm run css` (`tailwindcss v4.3.5`): **`EXIT=0`** (`230 ms`)
- `node --test scripts/test-dom.cjs`: **`EXIT=0`** (**`17/17 pass`**, `440.7 ms`)
- `python scripts/verify-native-host.py`: **`EXIT=0`** (**`314/314 verified`**)
- `cargo fmt --check`: **`EXIT=0`**
- `git diff --check`: **`EXIT=0`**
- `cargo clippy -p whytify --all-targets -- -D warnings`: **`EXIT=0`** (`0` `whytify` warnings; pre-existing `wry` 1 / `dioxus-desktop` 3 unchanged)
- `cargo test` (single clean full run on final source): **`EXIT=0`** (**`565 passed; 0 failed; 7 ignored`**, `28.45 s`)
- `cargo check --target aarch64-linux-android` (NDK `28.2.13676358`): **`EXIT=0`** (`298` pre-existing warnings, `0` new)
- `cargo check --target aarch64-linux-android --features lifecycle-diagnostics`: **`EXIT=0`** (`298` pre-existing warnings, `0` new)

---

## 6. Ordinary RC4 Release APK Identity & Offline Security Verification

- Build command: `scripts\build-android.ps1 -Release` (Temurin JDK 17, **no** `-LifecycleDiagnostics`, **`27m 43s`**, Gradle `2m 19s`)
- APK: `dist/private-beta/Phase8.1-RC4/Whytify-Mobile-Phase8.1-RC4.apk`
- Size: **`20,590,415` bytes** (`zipalign -f -P 16 4` directly without `-p`; `classes.dex` `2,704,216` B uncomp / `1,328,386` B comp; `libmain.so` `29,214,408` B uncomp / `12,583,846` B comp)
- SHA-256: **`CBD4DD623B35C3989A0A4FE3A54B68C78FE1DA208A72863850AAD4229A49F17A`**
- Signing: `Verifies`, `v1=false`, **`v2=true`**, **`v3=true`**, cert SHA-256 **`2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`**
- Release lint: `lintVitalAnalyzeRelease`, `lintVitalRelease` **`PASS`** (zero exclusions)
- Package / manifest: `com.suyashyadav21.whytify.poc`, `v0.3.0` (`1`), `minSdk=26`, `targetSdk=35`, `arm64-v8a`, `allowBackup=false`, `fullBackupContent`, `dataExtractionRules`, `networkSecurityConfig`, `debuggable` absent, `MainActivity launchMode=2` (`singleTask`), `SafPickerActivity exported=false`, exact **8 permissions**
- Marker scan: **`0/15` forbidden diagnostic/test markers**; **`11/11` retained markers present** (including `ow-compact-dl-status`, `data-fade-right`, `data-fade-left`)
- `16 KB`: **4/4 ELF `LOAD` segments `0x4000`**; `zipalign -c -P 16 -v 4` **`1330684 lib/arm64-v8a/libmain.so (OK - compressed)`**, `Verification successful`
- Companion files written in `dist/private-beta/Phase8.1-RC4/`: `SHA256SUMS.txt`, `README-TESTERS.md`, `KNOWN-ISSUES.md`, `BUG-REPORT-TEMPLATE.md` (marked awaiting physical verification — **HOLD**).

### Historical Artifacts Preserved Byte-for-Byte
- `Phase8.1-RC`: `20,656,150` B — `26823962D3CB62D4E8FD11FA043695683122909DF12887C09448409630D5D69B` (`OK=True`)
- `Phase8.1-RC2`: `20,660,246` B — `D15D7E56340EEFCB786E2B40E0B022F5F5EF774E7F7C3CAEBB03716E798E23CA` (`OK=True`)
- `Phase8.1-RC3`: `20,668,438` B — `087367B5C2C16B5711E5F95CF3265479A22E985EF378AD7F92F1C42C62DCC965` (`OK=True`)

---

## 7. Physical Acceptance Checklist (Do NOT Install Automatically)

When owner authorizes `adb install -r "dist/private-beta/Phase8.1-RC4/Whytify-Mobile-Phase8.1-RC4.apk"`:
- **Critical Back regression (`RC4-01`):** Spotify link → Android Back; Apple Music link → Android Back; YouTube/YTM link → Android Back; keyboard open → dismiss → Android Back; Source picker → Android Back closes; Confirmation open/cancel; repeated open/close cycles; on-screen `← Back` and `X`; Home → Resume responsiveness; zero panic/ANR/freeze.
- **Visual corrections (`RC4-02`, `RC4-03`):** Liked Songs all-downloaded toolbar fits cleanly on 2 rows at `SM-A176B` density (`360 dp`); Downloads preserved; Library `History` tab has zero trailing fade at max scroll; Queue menu opaque; Search & Import layouts intact.
- **Remaining owner acceptance:** Monochrome `Cali Man` / `Mist` ambient artwork, colorful artwork, rapid `A → B → A` switching, cold Now Playing open/reopen, playback/notification controls, Bluetooth when connected.
