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
