# Releasing Whytify

**Every publish step is performed by the repository owner.** The release workflow only creates a **draft** GitHub Release; nothing leaves your machine until you push.

## 1. GitHub repository settings to enable by hand

Before making `https://github.com/suyashyadav21/Whytify` public (or before the first release), enable these in **Settings**:

- **Code security → Private vulnerability reporting**: Enable (required by [SECURITY.md](../SECURITY.md)).
- **Code security → Dependabot alerts**: Enable.
- **Code security → Secret scanning** (and push protection if available): Enable.
- **Branches → Branch protection rule for `main`**: Require a pull request before merging and require the `CI / check` and `CI / deny` status checks to pass.

## 2. Test release on a private repo first (`v0.3.0-rc1`)

Before publishing `v0.3.0` publicly, you can verify the entire release pipeline end-to-end on the private repository:

1. Push `main` and a pre-release tag `v0.3.0-rc1` (the release workflow accepts `-rc1` pre-release suffixes matching `Cargo.toml` `0.3.0`).
2. Watch the **Release** workflow on GitHub Actions (`windows-latest`).
   - Expect roughly **20–30 minutes** on a cold cache and **10–15 minutes** with a warm `Swatinem/rust-cache` (matching a ~21-minute local release build).
3. Confirm a **Draft** release is created with `Whytify-0.3.0-windows-x64-setup.exe`, `Whytify-0.3.0-windows-x64-portable.zip`, and `SHA256SUMS.txt`.
4. Download the draft assets, verify checksums locally, and delete the draft + `v0.3.0-rc1` tag once verified.

## 3. Local release build & verification

Run the release script locally (requires MSVC Build Tools, Rust `1.95`, Node.js 22+, `cargo-deny`, and Inno Setup 6):

```powershell
.\scripts\build-release.ps1
```

This runs CSS freshness, `cargo fmt`, `cargo clippy`, `cargo test`, `node --test tools/js-tests`, `cargo deny check bans licenses sources`, `node scripts/gen-notices.mjs --check`, and `cargo build --release --locked`, then writes `dist\Whytify-<ver>-windows-x64-portable.zip`, `dist\Whytify-<ver>-windows-x64-setup.exe`, and `dist\SHA256SUMS.txt`.

## 4. Tagging and publishing a release

1. Update `version` in `Cargo.toml` (for example `0.3.0`).
2. Move `[Unreleased]` entries in `CHANGELOG.md` under the new version heading with the release date.
3. Run `cargo check --locked` (or update `Cargo.lock` for the `whytify` version) and `.\scripts\build-release.ps1`.
4. Commit the release prep on `main`.
5. Create and push an annotated tag matching `Cargo.toml`:
   ```powershell
   git tag -a v0.3.0 -m "Release v0.3.0"
   git push origin main v0.3.0
   ```
6. Open **Releases** on GitHub, review the **Draft** release created by `release.yml`, edit the release notes (mentioning the SmartScreen unsigned-build notice), and click **Publish release**.
7. Download the published assets and verify checksums:
   ```powershell
   Get-FileHash .\Whytify-0.3.0-windows-x64-setup.exe -Algorithm SHA256
   Get-FileHash .\Whytify-0.3.0-windows-x64-portable.zip -Algorithm SHA256
   ```

## 5. Android Production Cutover & Offline Signing Plan (Phase 8)

> **Status: NOT executed.** The development PoC remains `com.suyashyadav21.whytify.poc` (`Whytify PoC`) signed with a local development keystore. Do not generate production keys, store passwords, or cut over the package ID until separately approved.

### 5.1 Pre-cutover checklist

1. Refresh `cargo-deny` advisory database online (`cargo deny check advisories bans licenses sources`) — local offline DB in Phase 8 was dated `2026-12-11`.
2. Close remaining mandatory physical checks in `docs/audit/PHASE_8_ISOLATED_VERIFICATION_PLAN.md` (Phase 8 diagnostic smoke on `SM-A176B`, ordinary Beta smoke, API 26–36 compatibility checks, isolated destructive/SAF/BT checks).
3. Review and finalize `docs/PRIVACY_NOTICE_DRAFT.md` against `docs/PRIVACY.md` and actual shipped features.
4. Confirm version code (`versionCode` integer monotonically incremented per release) and semantic `versionName`.
5. Confirm `lifecycle-diagnostics` feature is **NOT** enabled for public release APKs/AABs.

### 5.2 Offline production keystore generation (owner-only, outside repository)

Perform offline on a trusted machine owned by the repository maintainer. **Never** commit keystores, passwords, or `key.properties` into Git.

- Generate a dedicated release upload keystore (RSA 4096 or EC P-256, PKCS12 format) into a secure directory outside `C:\Projects\Whytify-mobile`.
- Record encrypted offline backups of both the `.jks`/`.p12` file and credentials in a password manager / cold backup.
- Record only the **public SHA-256 signing certificate fingerprint** in release notes.

### 5.3 Package ID cutover (`com.suyashyadav21.whytify.poc` → `com.suyashyadav21.whytify`)

Changing `applicationId` creates a **separate Android app** — Android will not upgrade in place from `com.suyashyadav21.whytify.poc`. Users migrating from PoC/Beta must export a backup JSON from the PoC app and import it into the production app. See the full exact file-and-line checklist in [PHASE_8_1_FINAL_CORRECTIVE_HARDENING.md](audit/PHASE_8_1_FINAL_CORRECTIVE_HARDENING.md) §8.

Files requiring coordinated updates at cutover:
- `Dioxus.toml` (`[application.android]` / `package_name` / display name `Whytify`).
- `android/src/main/kotlin/com/suyashyadav21/whytify/poc/` → `.../whytify/` (package declarations + JNI class name strings in `src/android.rs` and `Java_com_suyashyadav21_whytify_...` exported symbols).
- `android/proguard-rules.pro` keep rules.
- `scripts/build-android.ps1` overlay paths, manifest injection (`WhytifyMediaService`, `SafPickerActivity`), and `ACTION_OPEN_NOW_PLAYING` constant.
- `docs/PRIVACY.md`, `docs/BUILD.md`, and `AGENTS.md` (update hard rule after approval).

### 5.4 Release build & verification gates

1. Build using Temurin JDK 17 (`JAVA_HOME`) without `-LifecycleDiagnostics`.
2. Sign using offline Gradle properties / environment variables (never hardcoded).
3. Verify offline with `apksigner verify --print-certs`, `aapt dump badging`, `aapt dump xmltree` (`allowBackup=0x0`, `fullBackupContent`, `dataExtractionRules`, `singleTask`, 8 permissions, no `debuggable`, no `R4SafGrantRevocationReceiver`), `llvm-readelf.exe -l` (16 KB `0x4000` alignment on all `LOAD` segments of `libmain.so`), and DEX/SO scan confirming zero `R7Diag*` / `nativeDumpHostDiagnostics` / `TEST_*` markers.
4. Compute and publish `SHA256SUMS.txt`.
