# Phase 8.7A — Public Release Readiness Audit

Date: 2027-01-01 (Asia/Calcutta). Branch: `r7-release-hardening`. Baseline: `9a87b6d` (Phase 8.6D).  
**Verdict: `GO` for owner-approved publication (Phase 8.7B). Nothing pushed, merged, tagged, or published.**

## 1. Verified publication assets (`dist/release/v1.0.0/`)

Publish **only** these 2 files:
1. **`Whytify-v1.0.0-arm64.apk`** (`20,701,206` bytes)
   - SHA-256: **`22605735EC426F2623647023A104A2257B3DA3608C1A4B538FDBC05D4E81F798`**
   - Signature: `Verifies`, `v2=true`, `v3=true`, `1` signer, **RSA 4096**, cert **`8ede08a7d5c22479e29eec25c276d3fad5c5eac36607b97e84891cef2d38e340`**
   - Alignment: `zipalign -c -P 16 4` **PASS (`0`)**
   - Identity: `com.suyashyadav21.whytify`, `1.0.0` / `versionCode=1`, `minSdk=26`, `targetSdk=35`, `arm64-v8a`
2. **`SHA256SUMS.txt`** (`MATCH=True`)

**Do NOT publish:** unsigned APK, aligned intermediate, development RC APKs, keystore, keystore backups, personal backups, raw test evidence, or private logs.

## 2. Repository security, hygiene & license audit

- **Tracked files (`904`):** **`0`** keystores, `.env`, APKs, AABs, private keys, or `target/`/`dist/` outputs. (Only 4 synthetic `android/res/raw/poc_fixture*.wav` test chimes are tracked.)
- **Secret pattern scan (`git grep`):** **`0`** matching files.
- **Full Git history scan (`git log --all --name-only`):** **`0`** keystores, `.env`, `.pem`, `.key`, `.apk`, or `.aab` files ever committed.
- **Licenses & notices:** `LICENSE` (MIT, `Copyright (c) 2026 meganek31` + `Copyright (c) 2026 Suyash Yadav`), `NOTICE.md` (OpenWave attribution), and `THIRD_PARTY_NOTICES.md` (`429,742` B) all intact.
- **Privacy docs:** `docs/PRIVACY_NOTICE_DRAFT.md` promoted via `git mv` → **`docs/PRIVACY_MOBILE.md`** (external to APK; effective date pending publication). Desktop `docs/PRIVACY.md` preserved untouched.
- **Security policy:** Updated **`SECURITY.md`** from stale desktop `0.x` / `Whytify` URL to Android `1.0.x` / `Whytify-mobile`, conditional Private Vulnerability Reporting, and explicit public-issue warning.

## 3. Public README & screenshots

- Rewrote **`README.md`** for public Android `v1.0.0` release with logo, verified feature list, install/checksum/cert verification commands, privacy/security links, known limitations, tech stack, build-from-source, contributing, and MIT/OpenWave attribution.
- Added **4 clean, synthetic, zero-personal-data screenshots** directly from signed `Whytify v1.0.0` into **`docs/assets/screenshots/`**:
  - `home-welcome-gece.png`
  - `appearance-kagit.png`
  - `library-gece.png`
  - `local-audio-gece.png`
- Excluded all personal-library screenshots, notifications, listening history, and private paths.

## 4. Git branch & remote state

- Local branch: **`r7-release-hardening`** (strictly **`218` commits ahead, `0` behind** `main`; `MAIN_IS_ANCESTOR=0`).
- **Fast-forward merge possible:** **Yes** (`git merge --ff-only r7-release-hardening`).
- Tags: **none** (`v1.0.0` does not exist locally or remotely).
- Remote: `origin https://github.com/suyashyadav21/Whytify-mobile.git` (plus 7 Dependabot branches untouched).

## 5. Exact owner-operated publication commands (Phase 8.7B — DO NOT run until ready)

```powershell
# 1. Verify clean tree & set actual publication date in docs/PRIVACY_MOBILE.md first!
git status
git checkout main
git merge --ff-only r7-release-hardening

# 2. Push main
git push origin main

# 3. Create & push annotated release tag
git tag -a v1.0.0 -m "Whytify Mobile v1.0.0"
git push origin v1.0.0
```

Then on GitHub → **Releases → Draft a new release**:
1. Select tag **`v1.0.0`**, title **`Whytify Mobile v1.0.0`**.
2. Paste contents of **`docs/releases/v1.0.0.md`**.
3. Attach **only**:
   - `dist\release\v1.0.0\Whytify-v1.0.0-arm64.apk`
   - `dist\release\v1.0.0\SHA256SUMS.txt`
4. Click **Publish release**.

## 6. Remaining owner decisions before Phase 8.7B

1. Set the actual **effective date** in `docs/PRIVACY_MOBILE.md` on publication day.
2. Confirm GitHub **Private Vulnerability Reporting** is enabled in repository Settings → Code security.
3. Explicitly approve merging `r7-release-hardening` → `main`, pushing, tagging `v1.0.0`, and publishing the GitHub Release.
4. *(Optional)* Disconnect/release Samsung RTL `localhost:40830` if not already done.
