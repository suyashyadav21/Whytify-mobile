# Phase 8.3 — Reconciled Verification Matrix & RC6 Artifact Audit

Date: 2026-12-31
Branch: `r7-release-hardening`
Application source commit: `a7c9b51` (`HEAD 158abc3`)
Primary phone (`SM-A176B`, `RZCYA1KNJTE`): **strictly excluded / untouched**
Spare test phone: `vivo V2407`, serial `10BE7Z3PAC000LQ`, Android `15` / API `35`, `4096`-byte kernel pages (`720x1612`, `300 dpi`)
Prior Execution B report (preserved unmodified): [PHASE_8_3_RC6_BUILD_AND_ISOLATED_VERIFICATION.md](PHASE_8_3_RC6_BUILD_AND_ISOLATED_VERIFICATION.md)

---

## 1. Concurrency Check & Execution Reconciliation (`QA01`)

- **Active processes check (2026-12-31 18:31 +05:30):** Zero `cargo`, `rustc`, `dx`, `java`, `adb`, or `msedge` processes running. Only this Phase 8.4A execution controls the workspace.
- **Root cause of overlapping Phase 8.3 runs:** After the original RC6 build command finished writing `app-release-unsigned.apk` (`15:12:56`) and completed Gradle (`15:13:50`), `GradleDaemon 9.1.0` (`PID 6992`) spawned during `dx build`'s bundling step held the inherited stdout/stderr pipe open for ~3 hours. Execution B released the daemon via `gradlew --stop`, re-signed the same unsigned APK, and ran `D01`–`D08` tests while Execution A was still issuing ADB commands to `10BE7Z3PAC000LQ`.
- **Observed overlap artifacts:** Unexpected screen switches between Execution A's ADB commands (`Storage → Library → Home`, `Settings → Lyrics → Library`, `Liked → Search`) and `"https://example.invalid/playlist/123"` pre-filled by Execution B during Execution A's `New playlist` test. Both reports and raw evidence directories are preserved; results below rely only on unambiguous evidence.

---

## 2. RC6 Artifact Reconciliation

| Artifact | Size (bytes) | SHA-256 | Signing / Notes | Current Status |
|---|---:|---|---|---|
| Unsigned APK (`target/dx/whytify/release/android/app/app/build/outputs/apk/release/app-release-unsigned.apk`) | `20,599,111` | `C8440757D25A4BF1D45E717F648DA8BF031E0D5145DAF4791650342B6FA8ED52` | Unsigned source artifact (identical `1,031` payload entries) | **Present** |
| Execution A signed APK | `20,606,799` | `E4AE88E82E4C375094DEB6C1FA86655E640E861CA8F70B2ACFD8D786FFD4FB35` | `apksigner --v1-signing-enabled false --v2-signing-enabled true --v3-signing-enabled true` | **Unavailable on disk** (overwritten by Execution B; **not** reconstructed) |
| Execution B signed APK (`dist/private-beta/Phase8.3-RC6/Whytify-Mobile-Phase8.3-RC6.apk`) | `20,688,918` | `63FC0889C104B9616D4B01E3E697A6E098DA4A581DC98560F85C29B3B4185427` | `Verifies`, `v1=false`, `v2=true`, `v3=true`, cert `2edeaecb...feb6a`; includes `META-INF/ANDROIDD.{RSA,SF}` + `MANIFEST.MF` (`+82,119` B) | **Present (preserved untouched)** |

### Byte-for-byte payload proof (`zipfile` comparison: unsigned APK vs current on-disk RC6 APK)
- `TOTAL_U=1031`, `TOTAL_B=1034`
- `ONLY_U=[]`
- `ONLY_B=['META-INF/ANDROIDD.RSA', 'META-INF/ANDROIDD.SF', 'META-INF/MANIFEST.MF']` (`1,015` + `41,005` + `39,079` B compressed)
- **`DIFF_PAYLOAD_SIZE_OR_CRC=[]`**
- **`DIFF_COMPRESS=[]`**

**Conclusion:** Both signed RC6 artifacts originated from the exact same unsigned build (`C8440757...8ED52`), and every single application entry (DEX, `libmain.so`, CSS, JS, fonts, resources) is byte-for-byte identical. The size difference is strictly `META-INF/` JAR signature files added by Execution B's default `apksigner` invocation.

### Companion file consistency
- `dist/private-beta/Phase8.3-RC6/README-TESTERS.md` matches the on-disk Execution B APK (`20,688,918` B, `63FC0889...5427`).
- **`dist/private-beta/Phase8.3-RC6/SHA256SUMS.txt` MISMATCH:** still holds Execution A's hash (`E4AE88E8...FB35`). Left untouched in Phase 8.4A per instruction not to overwrite current RC6 files; will be superseded cleanly at RC7.
- All 9 earlier historical APKs (`R7.3F`–`R7.4D`, `Phase8.1-RC`–`RC5`) verified intact byte-for-byte.

### Test attribution note
- Execution A ran initial install, cold-launch check, `P8.2-UI02` import footers, `RC3-BACK-01` Back checks, partial `D08` cancel/bg-resume, and partial `D06` playlist creation (`d06-after-restart.png`) before Execution B overwrote the APK.
- Execution B ran the `D01`–`D08` SAF/backup/wipe/theme suite against `63FC0889...5427` (exact same `1,031` payload entries).

---

## 3. Reconciled `D01`–`D08` Acceptance Matrix (Strict Evidence Basis)

| ID | Subtest | Reconciled Status | Evidence & Honest Scope | Classification |
|---|---|---|---|---|
| **D01** | Export JSON (`p83-state-a.json`), Merge, Replace, cold restart persistence | **PASS — physically verified** | `p83-d01-restarted-playlists.png` + Execution B logs | Required release gate (core met) |
| **D01** | Cancel export without false success | **PASS — physically verified** | Execution A `12-after-export-cancel.png` | Required release gate (met) |
| **D01** | Restore valid `v1` backup end-to-end (confirm, not only preview) | **PARTIAL PASS** | `p83-b2-v1-preview.png` opened preview and was cancelled; full commit/restart only host-verified (`data01_` test) | **Pending physical RC7** |
| **D01** | Export secret/prohibited-URL stripping | **PASS — physically verified** | `prohibited-urls-v2.json` → re-export `p83-exported-sanitized.json` stripped all `MUST_BE_STRIPPED_*` and 4 unsafe URLs | Required release gate (met) |
| **D02** | Reject `invalid-json`, `wrong-format`, `unsupported-version-99`, `missing-fields`, `bad-queue-index` | **PASS — physically verified** | `ui-neg-*.xml` error messages, zero preview, zero mutation | Required release gate (met) |
| **D02** | Reject `wrong-types.json` (`"playlists": "NOT_AN_ARRAY"`) | **FAIL on RC6 → FIXED in Phase 8.4A (`DATA01`)** | `ui-neg-wrong-types.json.xml` tolerated malformed field into `Import backup (v2)` preview showing `0 playlists`. Fixed via `versioned::decode_strict` in Phase 8.4A (re-verify physically in RC7). | **Required RC7 re-test** |
| **D02** | Oversized (`>64 MiB`) stream rejection | **PASS — host verified only** | `backup::tests::rejects_invalid_schema_newer_version_bad_queue_and_oversized_stream` (`read_bounded`) | Justified host-only (avoids disk bloat) |
| **D03** | Podcast store restore & restart persistence | **PASS — physically verified** | `p83-d03-podcasts-page.png` (`Subscriptions (1)`, `Phase83 Synthetic Cast`) | Required release gate (met) |
| **D03** | Full queue/session restoration (`tracks`, `current`, `position_ms`, `shuffle`, `repeat`, paused, no autoplay) | **PARTIAL PASS** | Restore paused / zero autoplay observed; exact multi-track queue index, `position_ms`, shuffle, and repeat parity not independently asserted on device | **Pending physical RC7** |
| **D04** | Clean wipe of seeded playlists/local library + `foreign-keep.txt` untouched | **PASS — physically verified** | `ui-d04-post-wipe-*.xml`; 14 fixtures & `Through Time.flac` intact | Required release gate (core met) |
| **D04** | Interrupted wipe (`.whytify-wipe-pending`) / locked-file recovery & Privacy warning banner | **PASS — host verified only** | `wipe::tests` + `d04_` tests (`763d539`) | Justified host-only (safe non-root constraint) |
| **D05** | Non-clobbering backup Merge (`Phase83 Mix A` + `Phase83 Merged Mix`) | **PASS — physically verified** | Execution B `D05` run | Required release gate (core met) |
| **D05** | Duplicate merge, pre-merge recovery backup, immediate undo, undo rejection after intervening edit | **PASS — host verified only** | Synthetic fixtures lacked duplicate titles; host `d05_` tests pass | **Pending physical RC7** (with duplicate fixture) |
| **D06** | Normal durable playlist creation & immediate `force-stop` persistence | **PASS — physically verified** | Execution A `d06-after-create.png` + `d06-after-restart.png` | Required release gate (core met) |
| **D06** | Disk write-failure injection & retry | **PASS — host verified only** | `d06_` tests (`1611ea9`) | Justified host-only (no unsafe disk exhaustion) |
| **D07** | SAF folder grant, scan (`foreign-keep.txt` ignored), Media3 playback, cold restart (no autoplay) | **PASS — physically verified** | `dumpsys media_session state=PLAYING(3)`, `uid=10259`, persisted post-restart | Required release gate (core met) |
| **D07** | Actual OS SAF grant revocation & regrant recovery | **PENDING** | Host `d07_uri_map_persists_atomically...` passes; no safe per-folder revocation executed on non-root V2407 | **Pending physical (debug helper / spare Settings)** |
| **D08** | Picker open/cancel/reopen, Back, bg-resume, `READ_MEDIA_AUDIO` deny cleanup | **PASS — physically verified** | `D08_PERM_DENY_OK: True`, Execution A `12-after-export-cancel.png` | Required release gate (core met) |
| **D08** | Full Activity recreation during picker & stale callback rejection | **PASS — host verified only** | `d08_picker_per_request_routing...` (did not toggle `Don't keep activities`) | Justified host-only / residual |

---

## 4. UI & Compatibility Findings Carried Into Phase 8.4A

- **Passed on `vivo V2407` (API 35):** `P8.2-UI01` (Liked Songs empty/1-song/2-song partial), `P8.2-UI02` (`← Back` flush-start `x1=60`, `Next` flush-end `x2=660`, `153×50.1 dp`), `RC3-BACK-01` (zero panics), `Dark`/`Light` themes & API 35 system-bar contrast, Queue menu opacity, Search/`X`, Privacy copy, `SETTINGS_DIFF=NONE`, `0` Whytify crashes.
- **Confirmed defects fixed in Phase 8.4A:** `DATA01` (strict external backup decode), `UI01` (`"on this computer"` wording), `UI02` (clipped Home quick-action cards), `UI03` (playlist card vs `New playlist` vertical misalignment), `UI04` (`More` import subtitle truncation), `UI05` (oversized Welcome card), `UI06` (sparse fresh-install Home), `UI07` (offline/loading/error discovery states), `BUILD01` (Gradle daemon pipe hang).
- **Still pending outside Phase 8.4A:** API 26–34 runtime coverage, real 16 KB kernel page-size runtime load (`V2407` uses `4096` B), `SM-A176B` (`360 dp`, API 37) verification of Phase 8.2 + 8.4A UI edits, offline production signing & `com.suyashyadav21.whytify` cutover.
