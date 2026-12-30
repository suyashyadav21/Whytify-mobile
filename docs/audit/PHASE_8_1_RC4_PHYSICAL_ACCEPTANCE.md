# Whytify Mobile — Phase 8.1 RC4 Physical Verification and Release Acceptance

Date: 2026-12-31
Branch: `r7-release-hardening`
HEAD (baseline before this report): `2290e5d`
Application source: **`9e7548a`** (`9e7548a935b9be7749e3e0701eb35f866be9eb58`)
APK: `dist/private-beta/Phase8.1-RC4/Whytify-Mobile-Phase8.1-RC4.apk` (`20,590,415` B, SHA-256 `CBD4DD623B35C3989A0A4FE3A54B68C78FE1DA208A72863850AAD4229A49F17A`, cert `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`)
Device: Samsung `SM-A176B`, serial `RZCYA1KNJTE`, Android `17` / API `37`, `1080x2340`, override `480 dpi` (`360 dp` logical width)
Evidence directory: `target/r7-evidence/phase8-1-rc4-physical/` (gitignored)

Zero source edits, zero APK rebuilds, zero RC5 build, zero pushes/tags/publication, zero production signing, zero package migration, zero destructive tests, zero system setting modifications.

---

## 1. Thirteen Separate Verdicts

| # | Gate | Verdict | Basis |
|---|---|---|---|
| 1 | **RC4 installation** | **`PASS`** | In-place `adb install -r` succeeded (`INSTALL_EXIT=0`). `DEVICE_BASE_SIZE=20590415` exact match. `firstInstallTime` unchanged (`2026-12-15 21:15:23`), `lastUpdateTime=2026-12-31 02:06:16`, `ALLOW_BACKUP` absent, all 8 perms + `ACCESS_LOCAL_NETWORK` preserved. |
| 2 | **Ordinary runtime smoke** | **`PASS`** | `COLD 653 ms` (`WaitTime 657 ms`), `HAS_DIAG_DUMP=False`, no autoplay (`state=NONE(0)`, `position=0`, `custom actions=[]`), Home/Search/Library/More/Queue/Settings responsive, **`PID=8041` unchanged**, **`FINAL_FATAL_HITS=0`**, `SETTINGS_DIFF=NONE`. |
| 3 | **Critical Android Back regression (`RC4-BACK-01`)** | **`PASS` (`RC3-BACK-01` CLOSED)** | **`B01`–`B06`, `B08`, `B09` all `PASS`** (`9/9` full open → provider → keyboard → dismiss → Back → close cycles across Spotify, Apple Music, and YouTube; on-screen `← Back` and `X`; Home → Resume → nav → reopen; zero `AlreadyBorrowedError`/`flow.rs` panic/ANR/freeze). **`B07`** (confirmation state) **`PENDING`** (requires real import/matching; host `VirtualDom` test passed). |
| 4 | **Liked Songs layout (`RC4-02`)** | **`PARTIAL PASS`** | `"Downloaded"` status chip is noticeably smaller, quieter, and clearly non-interactive (no bulky button border), moving `BLOCKKIDS` slightly higher. **However**, on real `SM-A176B` (`360 dp` with Inter Variable + real `Default order ▾` trigger), `Default order ▾` + `Select` still wrap onto Row 3 (`rc4-02-liked-songs.png` vs `v06-liked-songs.png`). Non-blocking polish item; do not patch before owner decides. |
| 5 | **Library tab fade (`RC4-03`)** | **`PASS`** | `History` tab and its active right pill border are **100% bright, crisp, and completely unmasked** at `Playlists`, `Downloads`, and `History` views (`rc4-03-library-playlists.png`, `rc4-03-library-downloads.png`, `rc4-03-library-history.png` vs RC3 `v14-library-history.png`). Zero clipping or horizontal page overflow. |
| 6 | **Previous UI correction preservation** | **`PASS`** | Opaque Queue `⋯` menu (`#1f1e22`, zero bleed-through, Back dismisses), Spotify/Apple/YouTube import layouts + keyboard views, Search `in the end` alignment + thin focus ring + `X` clear (`"Movie soundtracks"` unclipped), Downloads 2-row toolbar, Storage `"this device"`, Privacy `"No developer telemetry"` + zero false `D04` warning. |
| 7 | **Now Playing artwork** | **`PARTIAL PASS`** | Real `ow-np-preblur` gradients confirmed on `STRANGE TRAILS` (`top` `(20,19,18)/(19,18,17)`, `mid` `(24,23,25)/(22,22,25)`, `bot` `(24,21,22)/(26,23,24)`). Monochrome `Cali Man`/`Mist` and rapid `A → B → A` transitions remain **`PENDING`** owner check (no queue mutation performed). |
| 8 | **Owner visual acceptance** | **`PENDING`** | Automated physical verification is not owner visual acceptance. Consolidated checklist below. |
| 9 | **Remaining functional acceptance** | **`PENDING`** | Playback, seek, next/prev, notification/lock-screen, BT, Artist/Album, SAF picker, local media, and disposable playlist persistence remain pending owner testing. |
| 10 | **Private tester readiness** | **`GO` (evaluation only)** | All §11 resumption criteria met: `RC3-BACK-01` closed on real hardware, all safely reachable provider Back cycles passed (`9/9`), zero panics/ANRs/freezes, ordinary runtime smoke passed, zero release-blocking regressions. Companion docs updated; APK unchanged and **not** distributed automatically. |
| 11 | **Isolated verification readiness** | **`PENDING`** | Isolated destructive `D01`–`D05`, `D07` revoke/regrant, and `D08` checks remain pending. |
| 12 | **Production signing readiness** | **`HOLD`** | Dev-signed temporary PoC ID (`com.suyashyadav21.whytify.poc`); production cutover separate. |
| 13 | **Public release readiness** | **`HOLD`** | Blocked on owner visual/functional acceptance, isolated data tests, API 26–36 & 16 KB runtime, provider compliance, and production signing/cutover. |

---

## 2. Critical Gate Results — `RC4-BACK-01` (`B01`–`B09`)

| Check | Result | Evidence | Notes |
|---|---|---|---|
| `B01` Spotify original reproduction | **`PASS`** | `b01-spotify-kb.png`, `b01-spotify-after-kb-dismiss.png`, `b01-spotify-after-back.png` | `mInputShown=true` → 1st Back dismissed Samsung Keyboard → 2nd Back returned cleanly to 2×2 Source Picker (`PID=8041`). |
| `B02` Apple Music | **`PASS`** | `b02-apple-kb.png`, `b02-apple-after-kb-dismiss.png`, `b02-apple-after-back.png` | `mInputShown=true` → dismiss → Back returned cleanly to Source Picker (`PID=8041`). |
| `B03` YouTube / YouTube Music | **`PASS`** | `b03-youtube-kb.png`, `b03-youtube-after-kb-dismiss.png`, `b03-youtube-after-back.png` | `mInputShown=true` → dismiss → Back returned cleanly to Source Picker (`PID=8041`). |
| `B04` Source selection Back | **`PASS`** | `b04-source-closed.png` | Android Back closed dialog cleanly; Library underneath crisp and responsive. |
| `B05` Repeated cycles (`3×` per provider) | **`PASS`** (`9/9`) | `logcat-b01-b08.txt` | 3 complete open → provider → keyboard → dismiss → Back → close cycles each for Spotify, Apple Music, and YouTube. |
| `B06` On-screen `← Back` and `X` | **`PASS`** | `b06-after-x-close.png` | All 3 providers stepped back cleanly via `← Back`; `X` closed cleanly. |
| `B07` Confirmation state | **`PENDING`** | — | Requires active import/matching; retained host `VirtualDom` unit test passes all 4 `BackAction` arms. |
| `B08` Background & resume | **`PASS`** | `b08-resumed-closed.png` | Home → resume → `Home → Search → Library` → open & dismiss Spotify import cleanly. |
| `B09` Process & log integrity | **`PASS`** | `logcat-full-session.txt` | `FINAL_PID=8041` unchanged; **`0` hits** for `panicked`, `AlreadyBorrowed`, `flow.rs`, `FATAL`, `ANR`, `PoisonError`, `SIGABRT`, `JNI DETECTED`. |

---

## 3. Visual & Regression Summary

| Check | Result | Evidence | Notes |
|---|---|---|---|
| `RC4-02` Liked Songs all-downloaded toolbar | **`PARTIAL PASS`** | `rc4-02-liked-songs.png` | Quieter non-interactive `"Downloaded"` chip (`role="status"`), slightly tighter vertical height, **but** real `Inter Variable` + `Default order ▾` + `Select` still wrap to Row 3 at `360 dp` (`480 dpi` override). Note: moving `"Downloaded"` next to `"2 songs"` in `PlayBar` would eliminate Row 3 in a future tiny polish if desired. |
| `RC4-03` Library tab fade | **`PASS`** | `rc4-03-library-playlists.png`, `rc4-03-library-downloads.png`, `rc4-03-library-history.png` | `History` and active pill border 100% bright/unmasked; zero overflow. |
| Downloads toolbar | **`PASS`** | `rc4-03-library-downloads.png` | Exact 2-row layout preserved (`Play`/`Shuffle`/`2 songs · 4 MB`; `Default order`/`Select`). |
| Queue `⋯` menu opacity & Back | **`PASS`** | `reg-queue-menu-open.png` | Solid `#1f1e22`, zero bleed-through, Back dismisses only menu, `23 songs` intact. |
| Search `in the end` & `X` clear | **`PASS`** | `reg-search-in-the-end.png`, `reg-search-cleared.png` | Aligned bounds, full-width tabs, thin gold focus ring, `X` clears cleanly, `"Movie soundtracks"` unclipped. |
| Settings Storage & Privacy copy | **`PASS`** | `reg-settings-storage.png`, `reg-settings-privacy.png` | `"Copies kept on this device so songs start fast."` · `"No developer telemetry"` + `"this device"` · zero false `D04` warning. |
| Now Playing ambient (`STRANGE TRAILS`) | **`PARTIAL PASS`** | `np-the-night-we-met.png` | Real preblur gradients confirmed; monochrome `Cali Man`/`Mist` and transitions `PENDING` owner check. |

---

## 4. Device Safety & Cleanup

- **Pre/post settings diff:** **`SETTINGS_DIFF=NONE`** across all 21 tracked keys.
- **Package continuity:** `firstInstallTime=2026-12-15 21:15:23` unchanged; `lastUpdateTime` `01:00:10` → `02:06:16`; zero permission diffs; `ALLOW_BACKUP` absent.
- **Temporary files:** `/sdcard/rc4-*` verified `CLEAN`.
- **Final device state:** Awake on **Whytify Home** (`final-home.png`), `PID=8041`, `FINAL_FATAL_HITS=0`, library & queue intact.

---

## 5. Consolidated Owner Checklist

1. **Back regression spot-check:** Open *Bring a playlist* → Spotify / Apple Music / YouTube → tap URL input → dismiss keyboard → press Android Back twice. Confirm smooth step-back & close.
2. **Liked Songs (`RC4-02`):** Inspect the smaller `"Downloaded"` chip and tell us whether Row 3 wrapping (`Default order` + `Select`) at `360 dp` bothers you (if yes, moving the chip next to `2 songs` makes it strictly 2 rows).
3. **Library tabs (`RC4-03`):** Switch `Playlists → Liked → Downloads → History` and confirm `History` is crisp with zero trailing fade.
4. **Now Playing ambient (`V08`/`V10`):** Play `Cali Man`, `Mist`, and a colorful track; test cold open, reopen, same-cover transition, different-cover transition, and rapid `A → B → A` switching.
5. **Playback & controls:** Play/pause, seek, next/previous, natural track advance, background playback, notification controls & tap → Now Playing, lock-screen controls & unlock responsiveness.
6. **Navigation & local media:** Artist and Album pages; SAF picker open, cancel, reopen, and Android Back; existing local media playback; disposable playlist create/restart persistence.
7. **Bluetooth:** Audio & headset controls when paired.
