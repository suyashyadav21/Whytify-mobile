# R7 transitional PoC device acceptance

Build: `target/r7-evidence/transitional-apk/app-release-dev-signed.apk` (source `c3d9f1b`; built 2026-12-21 21:24:47 UTC). This artifact is blocked from device acceptance by the cross-writer restore race recorded in `PROJECT_STATUS.md`; rebuild after correction. Preserve R4/R5/R6 evidence. Do not test Replace against the real library.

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
