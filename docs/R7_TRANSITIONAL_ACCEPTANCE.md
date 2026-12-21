# R7 transitional PoC device acceptance

Historical blocked build: `target/r7-evidence/transitional-apk/app-release-dev-signed.apk` (source `c3d9f1b`; built 2026-12-21 21:24:47 UTC; SHA-256 `0FFB0CEAAE591EE65ED7EDC12835FE4D53AF9B8EEF72684884D351AE56079450`). This artifact is **superseded and unsuitable for backup acceptance** because ordinary store writes could race restore. Preserve it and R4/R5/R6 evidence. Do not test Replace against the real library.

Corrected APK: `target/r7-evidence/corrected-transitional-apk/app-release-dev-signed.apk` (source `a6d3f2b`; signed 2026-12-21 21:49:18 UTC; 20,053,932 bytes; SHA-256 `473C3CD9E0F578AA0784AA039F6970A3DF75FB148AE2DD3AD072A730A0DFEE16`). The process-wide persistence gate covers store updates, debounced/explicit writes, draining pending saves, backup commit and in-memory replacement. Android's PlaybackActor suspends during restore, drops stale delayed persistence, and reconciles the imported session in Idle. The transaction marker distinguishes committing from committed; unreadable markers and failed rollback retain recovery files. Host verification: formatting and Clippy passed; 488 tests passed, 7 ignored. JDK 17 Release lint passed with no issues. Signature, signer continuity, alignment, PoC identity and native/JNI packaging verified. Device behavior remains untested pending approval.

## R7.3B visual review

- [ ] Home header logo; Search and History track rows; Library `+ Add` menu; compact On this device layout.
- [ ] Pill switches; Appearance overflow; Android Playback and About text.
- [ ] Mini-player Like, Previous, Play/Pause, Next; Now Playing artwork quality and thumbnail fallback.
- [ ] Navigation, buttons, toggles, sheets, and artwork animations; reduced motion and Low Power Mode.
- [ ] Portrait, large text, and landscape: no clipping, overlap, or inaccessible controls.

## R7.5A Backup & Restore

- [ ] SAF export picker opens and cancellation leaves library unchanged.
- [ ] Export JSON successfully, then inspect its schema and counts without sharing personal contents.
- [ ] SAF import picker opens and cancellation leaves library unchanged.
- [ ] Import preview shows validated counts; Merge default and two-step Replace confirmation are clear.
- [ ] Repeated Merge of a synthetic backup does not duplicate playlists, inflate statistics, autoplay, or lose personal data.
- [ ] Never run Replace against the real library.

After the installed APK passes acceptance, export the actual migration backup through Settings > Storage > Backup to a user-selected SAF document. Keep it outside the repository and verify that the file exists and is nonempty before any later app-ID migration. The backup is unencrypted; choose a private location. Reauthorize local folders through SAF after migration.
