# Phase 8.5A — Native ARM64 RC7 acceptance (SM-A176B)

Date: 2027-01-01 (Asia/Calcutta). Baseline: `afbdc0c` on `r7-release-hardening`. Device: **Samsung SM-A176B** (`RZCYA1KNJTE`), native **`arm64-v8a`**, Android 17 / API 37, **4 KiB kernel pages** (`PAGE_SIZE=4096`), `1080×2340`, override density `480` (**360 dp** viewport), `27G` free on `/data`. Evidence folder: `target/r7-evidence/phase8-5a/`.

**Result: PASS on native ARM64 non-destructive acceptance.** Zero crashes, zero JNI errors, zero `AlreadyBorrowedError` panics, zero ANRs (`FINAL_ERROR_HITS=0`). Personal data, playlists, likes, downloads, history (155 songs), local files, saved queue (5 songs), and appearance settings were all preserved across the in-place RC5 → RC7 upgrade. **Private tester readiness: GO (development-signed evaluation only).** Public release remains **HOLD** until the remaining compatibility, security, signing, and cutover gates close.

## 1. Upgrade integrity & artifact verification

- **Artifact:** `dist/private-beta/Phase8.4B-RC7/Whytify-Mobile-Phase8.4B-RC7.apk` (20,614,991 bytes).
- **SHA-256:** `BC7B5B203AC82EBBD939FEBDC040429C0B1E2BF4FDBE8D80FF6B61A7B084666BC` — exact match across disk APK, `SHA256SUMS.txt`, and installed guest `base.apk`.
- **Signing cert:** `2edeaecb1371f5698716765b7a162b1971156526ac8ea47dffab8a67b20feb6a` (`CN=Android Debug`); pre-upgrade RC5 (`601DA66A...88E9`) and post-upgrade RC7 share `signatures=version:3, [bba57d7b]`.
- **In-place upgrade (`adb -s RZCYA1KNJTE install -r`):** `Success`. Never uninstalled or cleared data.
  - `firstInstallTime`: preserved (`2026-12-15 21:15:23`).
  - `lastUpdateTime`: `2026-12-31 03:13:01` → `2027-01-01 02:24:41`.
  - `primaryCpuAbi`: `arm64-v8a`.
  - `versionCode=1`, `versionName=0.3.0`, `minSdk=26`, `targetSdk=35`.
  - `pkgFlags`: `[ HAS_CODE ALLOW_CLEAR_USER_DATA ]` (`ALLOW_BACKUP` absent).
  - All 9 runtime/normal permissions preserved as `granted=true`.

## 2. Personal data preservation — PASS

- **Playlists:** preserved (`Liked` and `New playlist` tiles aligned symmetrically in `05-library-playlists.png`).
- **Liked Songs:** 2 songs (`BLOCKKIDS`, `Rottweiler`), both showing downloaded indicator (`10-library-liked.png`).
- **History:** **155 songs** preserved (`11-library-history.png`).
- **Local music (`On this device`):** preserved (`AUD-20261003-...`, `Aurora Skyline`, `Horizon Echo`, `r231-10min-tone` in `12-library-on-this-device.png` and `13-local-artists.png`).
- **Saved queue:** 5 songs (`The Fate of Ophelia`, `Blank Space`, `Shake It Off`, `Love Story`, `Back To December` in `15-queue.png`).
- **Appearance & accent:** preserved (Gece dark theme + dynamic amber artwork-derived accent from `The Fate of Ophelia`).
- **No unexpected autoplay:** post-upgrade cold launch and post-force-stop cold launch both reported `PlaybackState {state=NONE(0), position=0, speed=0.0}`.

## 3. Native lifecycle & Media3 playback — PASS

- **Cold launch after upgrade:** `LaunchState: COLD`, **`TotalTime: 284 ms`**, `WaitTime: 290 ms`, PID **`16216`**, zero errors.
- **Foreground playback:** `PLAYING(3)`, pos `2,933 ms`, buffered `8,221 ms`, speed `1.0` (`The Fate of Ophelia`).
- **Background playback (`KEYCODE_HOME`):** continued cleanly at `PLAYING(3)`, pos `11,949 ms`, buffered `25,081 ms`, speed `1.0`.
- **Warm/Hot return from background:** `LaunchState: HOT`, **`TotalTime: 104 ms`**, `WaitTime: 113 ms`.
- **Pause:** `PAUSED(2)`, pos `15,604 ms`, speed `0.0`.
- **Next track:** `PLAYING(3)`, `Blank Space, Taylor Swift, 1989 (Deluxe)`.
- **Previous track:** `PLAYING(3)`, `The Fate of Ophelia, Taylor Swift, The Life of a Showgirl`.
- **Screen lock / unlock (`KEYCODE_SLEEP` / `KEYCODE_WAKEUP`):** clean; phone left paused beneath lock screen (uncertain wake screenshot `16-home-final-paused.png` deleted without inspection to avoid keeping lock-screen content).
- **Force-stop → cold launch:** `NONE(0)`, speed `0.0` (no autoplay), PID `17949`, **`FINAL_ERROR_HITS=0`**.
- **Repeated navigation (`Home` → `Search` → `Library` → `More` → `Album` → `Import` + Android Back → `Queue`):** smooth, PID `16216` unchanged, zero crashes/panics/ANRs.

## 4. Accessibility-tree discrepancy — RESOLVED

The Phase 8.4C sparse `Dioxus app` / `WebView` dump **reproduced on native hardware immediately after cold launch**:

- `01-home-after-upgrade.xml` (`2,356` bytes): returned only the `android.webkit.WebView` shell (`NAF="true"`, zero children) **while Home rendered cleanly and responded normally to touch/swipes**.
- `05-library-playlists.xml` (`17,518` bytes): after navigating to Library, `uiautomator dump` returned the full child hierarchy.

**Verdict:** Accessibility-tree publication laziness / timing on initial WebView load — **not** an app freeze or ANR.

## 5. Visual acceptance & screenshot index (`target/r7-evidence/phase8-5a/`)

All screenshots verified by content before naming:

- **Established Home (top, 360 dp):** `01-home-after-upgrade.png` — **PASS**. Balanced 2×3 quick-access grid (`Liked Songs`, `EsDeeKid`, `Rebel`, `Omens`, `Taylor Swift`, `Coldplay`), circular artist avatars vs square album art, zero clipped starter cards, `Recommended for you`, warm amber artwork-derived accent, mini-player paused.
- **Established Home (scrolled):** `02-home-scrolled-1.png` (`Mixes for you`, `Recently played`), `03-home-scrolled-2.png` (`New albums & singles`, `Trending`), `04-home-scrolled-3.png` (`New music videos`, `Video charts`) — **PASS**.
- **Library Playlists:** `05-library-playlists.png` — **PASS** (`Liked` and `New playlist` tiles aligned).
- **Search:** `06-search.png` — **PASS** (`Movie soundtracks` unclipped).
- **More:** `07-more.png` — **PASS** (`Bring a playlist from somewhere else` / `Paste a Spotify or YouTube link.` fully wrapped, `Queue: 5 songs`).
- **Album page (`Omens`):** `08-album-omens.png` — **PASS** (single Back button; renamed from initial `08-artist-page.png` after visual check).
- **Now Playing:** `09-now-playing.png` — **PASS** (sharp cover, warm amber blurred ambient background, clean slider and controls).
- **Library Liked:** `10-library-liked.png` — **PASS** (`2 songs` + `↓ Downloaded` stacked under PlayBar meta, split Row 2 `Default order` / `Select`).
- **Library History:** `11-library-history.png` — **PASS** (`155 songs`, `Yesterday` / `6 songs` / `Select` inline).
- **Library `On this device` (scrolled):** `12-library-on-this-device.png` — **PASS** (full unmasked label after horizontal swipe).
- **Library `On this device → Artists`:** `13-local-artists.png` — **PASS** (`<unknown>` group populated).
- **Import chooser + Android Back:** `14-import-chooser.png` — **PASS** (2×2 aligned grid; `KEYCODE_BACK` dismissed cleanly with zero panic).
- **Queue panel:** `15-queue.png` — **PASS** (opaque panel, 5 saved songs).

## 6. Device settings & safety

- `SETTINGS_DIFF`: `secure=0`, `global=0`, `system=2` keys drifted via Android auto-brightness only (`screen_brightness: 170 → 191`, `auto_brightness_transition_time: 18 → 0`). No settings were modified by automation.
- No destructive tests run (no wipe, no backup replacement, no permission revocation, no fresh install).
- No unrelated notifications, personal files, or lock-screen images retained (`16-home-final-paused.png` deleted).
- Device left paused (`NONE(0)`, speed `0.0`).

## 7. Remaining manual owner checks & release blockers

- **Manual owner checks (optional/interactive):**
  - Audible Bluetooth A2DP playback check.
  - Same-cover vs different-cover ambient accent transitions & Kağıt light-theme visual glance (owner's Gece theme preserved).
  - Dedicated artist-page tap (e.g., `EsDeeKid` / `Taylor Swift`) and live `Song mixes` card tap.
  - YouTube / Apple Music import link-step navigation (chooser + Back passed here).
  - Reduced-motion check, stale-cache Retry banner (without disrupting personal connectivity).
- **Prior retained evidence:** 568 host tests (0 failed, 7 ignored), RC7 build/APK integrity, 11 malformed backup rejections, v2 round-trip, wipe/foreign-file preservation, duplicate undo, SAF revoke/regrant, fresh-install Home visual acceptance.
- **Public release blockers (remain HOLD):**
  - **16 KiB kernel runtime execution** (`SM-A176B` runs `4096`-byte pages).
  - **Android API 26–36 coverage matrix**.
  - **Production signing keystore & package ID cutover** (`com.suyashyadav21.whytify`).
  - Final privacy & dependency advisory checks per `docs/RELEASING.md`.

## 8. Restrictions verified

No emulator operations, no `vivo` operations, no source modifications, no RC8, no APK build, no full `cargo test` rerun, no uninstall or data clearing, no destructive tests, no production signing, no package migration, and no Git push.
