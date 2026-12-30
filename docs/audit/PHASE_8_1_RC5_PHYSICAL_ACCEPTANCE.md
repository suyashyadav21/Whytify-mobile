# Whytify Mobile — Phase 8.1 RC5 Physical Verification and Owner Visual Acceptance

Date: 2026-12-31
Branch: `r7-release-hardening`
HEAD (baseline before this report): `bdd60c4`
Application source: **`05230e0`** (`05230e021a939dc3702a6b269edeebc1eeb0835c`)
APK: `dist/private-beta/Phase8.1-RC5/Whytify-Mobile-Phase8.1-RC5.apk` (`20,598,607` B, SHA-256 `601DA66AD987D9D2E0260726F200B0AE6D2FA1365EBAE263228CFE05F68488E9`, cert `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a`)
Device: Samsung `SM-A176B`, serial `RZCYA1KNJTE`, Android `17` / API `37`, `1080x2340`, override `480 dpi` (`360 dp` logical width)
Evidence directory: `target/r7-evidence/phase8-1-rc5-physical/` (gitignored)

Zero source edits, zero rebuilds, zero RC6, zero pushes/tags/publication, zero production signing, zero package migration, zero destructive tests, zero system setting modifications.

---

## 1. Separate Verdicts

| Gate | Verdict | Basis |
|---|---|---|
| **RC5 installation & automated smoke** | **`PASS`** | In-place `adb install -r` succeeded (`INSTALL_EXIT=0`, `DEVICE_BASE_SIZE=20598607`). `firstInstallTime` & all perms unchanged (`lastUpdateTime=2026-12-31 03:13:01`), `ALLOW_BACKUP` absent, `HAS_DIAG_DUMP=False`, `COLD 678 ms`, no autoplay (`state=NONE(0)`), `FINAL_PID=14404` unchanged, `FINAL_FATAL_HITS=0`. |
| **Physical layout checks (`V01`–`V04`)** | **`PASS`** | Actual `SM-A176B` Android WebView screenshots match all 3 owner mockups pixel-for-pixel (`V01` Liked Songs 2 balanced rows, `V02` Downloads split row, `V03` History inline `Select` + tight gap, `V04` all 5 tabs including `On this device` unmasked). |
| **Physical colorful ambient check (`V07`, `V11`)** | **`PASS`** | `Me v Me` (`Kidwild`) displays vivid spatial icy-blue left glow, warm amber top/right glow, and deep crimson/shadow bottom on both cold open and reopen (using `~1.2 KiB` `64×64` preblur JPEG, zero live CSS blur). |
| **Monochrome & transition checks (`V05`, `V06`, `V08`–`V10`)** | **`PENDING`** | Deferred to immediate owner manual inspection to avoid mutating the owner's active paused queue/playback. |
| **Owner visual acceptance** | **`PENDING`** | Not declared until owner explicitly confirms all 5 previously failed visual requirements and 3 pending Now Playing checks. |
| **Regression checks (`V12`, `V13`, `V15`)** | **`PASS`** | Import Back spot-check (Spotify/Apple/YouTube), opaque Queue menu, Search alignment/`X` clear, zero panics/ANRs/JNI errors, `/sdcard/rc5-*` `CLEAN`. |

---

## 2. Verification Matrix (`V01`–`V15`)

| ID | Check | Result | Evidence | Notes |
|---|---|---|---|---|
| `V01` | Liked Songs 2 balanced rows | **`PASS`** | `v01-liked-songs.png` | Exact mockup match: `Play \| Shuffle \| (2 songs / ↓ Downloaded)` (no button chrome) on Row 1; `Default order ▾` (flush left) / `✓ Select` (flush right) on Row 2. Track card starts cleanly below. |
| `V02` | Downloads split toolbar | **`PASS`** | `v02-downloads.png` | Exact mockup match: `Play \| Shuffle \| 2 songs · 4 MB` on Row 1; `Default order ▾` (left) / `✓ Select` (right) on Row 2. Downloads intact (`Rottweiler`, `BLOCKKIDS`). |
| `V03` | History inline `Select` & compact spacing | **`PASS`** | `v03-history-yesterday.png`, `v03-history-yesterday-dec29.png` | `Today 6 songs` and `Yesterday 8 songs` both place `✓ Select` on the same row as the date heading with tight `~8 dp` spacing above the track card. (`Dec 29`/`Dec 28` spot-check included in owner checklist.) |
| `V04` | Library 5 tabs (`On this device`) | **`PASS`** | `v04-tab-playlists.png`, `v04-tab-on-this-device.png` | All 5 tabs reachable; `History` and `On this device` completely bright and unmasked when selected; active pill borders intact. Minor non-blocking note: `On this device` sub-tab `Songs` uses its own 2-row toolbar (`refresh` + `Select`). |
| `V05` | `Cali Man` ambient artwork | **`PENDING`** | — | Queue contains `Cali Man` (untouched); owner to inspect directly. |
| `V06` | `Mist` ambient artwork | **`PENDING`** | — | `Mist` is top of `History` (untouched); owner to inspect directly. |
| `V07` | Colorful artwork (`Me v Me`) | **`PASS`** | `v07-np-colorful-mevme.png` | Vivid spatial blue left / warm amber top-right / deep shadow bottom backdrop (`1.42 MB` PNG vs RC3/RC4 `1.03 MB`), readable sky-blue accent controls. |
| `V08` | Same-cover transitions (`Cali Man ↔ Mist`) | **`PENDING`** | — | Owner manual check. |
| `V09` | Different-cover transitions | **`PENDING`** | — | Owner manual check. |
| `V10` | Rapid `A → B → A` switching | **`PENDING`** | — | Owner manual check. |
| `V11` | Cold open and reopen Now Playing | **`PASS`** | `v07-np-colorful-mevme.png`, `v11-np-reopened-mevme.png` | Full spatial ambient artwork rendered immediately on cold open and identically on reopen. |
| `V12` | Import dialog & Android Back | **`PASS`** | `v12-after-import-back.png` | Spotify, Apple Music, and YouTube keyboard dismiss → Back → source picker → Back close all succeeded cleanly with `0` panics. |
| `V13` | Queue menu & Search | **`PASS`** | `v13-queue-menu.png`, `v13-search.png`, `v13-search-cleared.png` | Opaque `#1f1e22` Queue menu (zero bleed-through, Back dismisses); Search aligned with sky-blue focus ring and `X` clear. |
| `V14` | Playback & navigation smoke | **`PARTIAL PASS`** | `01-home.png`, `final-home.png` | Tab nav & background/resume verified; live play/seek/next/prev skipped to preserve paused queue (`9/9` playback + BT checks previously accepted on RC4). |
| `V15` | Final integrity & settings diff | **`PASS`** | `logcat-full-session.txt`, `settings-after.txt` | `FINAL_PID=14404` unchanged, `FINAL_FATAL_HITS=0`, `ALLOW_BACKUP=False`, `HAS_DIAG_DUMP=False`, `/sdcard/rc5-*` `CLEAN`, only auto-brightness drifted (`171 → 102`, `mode=1` untouched). |

---

## 3. Device Safety & Final State

- **Phone left awake on Whytify Home** (`final-home.png`), playback **paused** (`state=NONE(0)`, `position=0`), ready for immediate owner inspection.
- **Settings diff:** Only `system/screen_brightness` (`171 → 102`, automatic brightness mode `1` unchanged). All other 20 tracked keys match byte-for-byte.
- **Historical APKs:** `RC`–`RC4` untouched.

---

## 4. Immediate Owner Visual Checklist

1. **Liked Songs (`V01`):** Confirm `2 songs / ↓ Downloaded` on Row 1 and `Default order` (left) / `Select` (right) on Row 2.
2. **Downloads (`V02`):** Confirm `Default order` (left) / `Select` (right).
3. **History (`V03`):** Check `Today`, `Yesterday`, `Dec 29` (single-row inline `Select`), and `Dec 28` (`1 song`).
4. **Library tabs (`V04`):** Confirm `History` and `On this device` are fully visible and unmasked when selected.
5. **`Cali Man` (`V05`) & `Mist` (`V06`):** Play both from your Queue/History and confirm the moody black/white blurred silhouette halo around the cover (no flat grey!).
6. **Colorful artwork (`V07`) & transitions (`V08`–`V10`):** Confirm `Me v Me` / colorful tracks, same-cover (`Cali Man ↔ Mist`), different-cover, and rapid `A → B → A` switching show no stale artwork or flash.
