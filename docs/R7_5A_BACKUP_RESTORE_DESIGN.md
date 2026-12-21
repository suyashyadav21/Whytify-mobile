# R7.5A — Reusable Backup & Restore Design (SAF Migration PoC → Production)

**Status:** Offline Implementation Complete (Pending Transitional PoC Release APK & Device Verification)
**Date:** 2026-12-22
**Branch:** `r7-release-hardening`  
**Implementation:** `src/store/backup.rs` (`whytify-backup` v2, backward-compatible v1 reader, `MAX_BYTES = 64 MiB` streaming cap, strict URL/credential sanitization, derived `BackupPreview`, deterministic `Merge`/`Replace`), `src/store/backup_tx.rs` (durable `.backup-tx/` crash-safe transaction + startup rollback), `SafPickerActivity.kt` / `WhytifyAudioBridge.kt` / `src/android.rs` (SAF `ACTION_CREATE_DOCUMENT` / `ACTION_OPEN_DOCUMENT` streaming to cache temp files), and `src/features/settings/backup.rs` (`Settings -> Storage -> Backup` UI with preview dialog, Merge default, and two-step Replace confirmation).

> **Why Required:** Changing `com.suyashyadav21.whytify.poc` → `com.suyashyadav21.whytify` creates a separate Android app. Android does not migrate app-private `files/whytify/` data or persisted SAF URI grants across different application IDs.

---

## 1. Persistent Store Audit (All Current Stores in `src/store/`)

| Store File | Included in Backup? | Notes |
|---|---|---|
| `settings.json` (`Settings`) | **Yes** | Theme, accent, low-power, EQ/BassBoost/ReplayGain, quality, provider opt-ins, radio/podcast toggles. **Exclude** any future secrets/tokens. |
| `library.json` (`Library`) | **Yes** | Playlists, folders, smart playlists, likes, listening history, stats, `local_details` metadata, stable local IDs (`local-android-*`). |
| `podcasts.json` (`PodcastsStore`) | **Yes** | Subscribed RSS feed URLs, episodes, `played`, `resume_ms`, per-feed speed. |
| `session.json` (saved queue) | **Yes (new v2 field)** | Track list, current index, position (`ms`), shuffle, repeat. **Never autoplay on restore.** |
| `radio` favorites | **Yes** | Already persisted inside `library.json`. |
| `android-uris.json` | **No (Excluded)** | Persisted SAF `content://` grants are scoped to the PoC app ID and are invalid in the production app. |
| `spotify-auth.json` / keyring secrets | **No (Excluded)** | Credentials/tokens must never enter backups. |
| `cache/`, `covers/`, `lyrics/`, `palette.json` | **No (Excluded)** | Disposable, regenerable caches. |
| `downloads/` & user audio files | **No (Excluded)** | Audio binaries and downloaded media are not embedded; users re-authorize local folders via SAF and re-download authorized offline media. |

---

## 2. Backup Schema (`whytify-backup` Version 2)

Extends the existing `src/store/backup.rs` format (preserving backward-compatible reading of `version: 1` backups!):

```json
{
  "format": "whytify-backup",
  "version": 2,
  "exported_ms": 1797362737207,
  "app_id": "com.suyashyadav21.whytify.poc",
  "settings": { "...versioned Settings document (sanitized)..." },
  "library": { "...versioned Library document (playlists, likes, history, stats, local_details, radio favorites)..." },
  "podcasts": { "...versioned PodcastsStore document..." },
  "queue_session": {
    "tracks": [ "...Track objects..." ],
    "current_index": 0,
    "position_ms": 0,
    "shuffle": false,
    "repeat": "off"
  },
  "counts": {
    "playlists": 0,
    "likes": 0,
    "history": 0,
    "local_tracks": 0,
    "podcasts": 0,
    "queue_tracks": 0
  }
}
```

### Strict Validation Rules (On Import)
- File size `<= 64 MiB` (`backup::MAX_BYTES`).
- `format == "whytify-backup"`; `version` in `1..=2` (newer versions rejected with `BackupError::Newer`).
- Reject malformed JSON, missing `settings`/`library`, negative/out-of-bounds queue index, or absurd record counts (e.g., `> 100,000` history entries or `> 10,000` playlists).
- Strip any unexpected keys containing credentials (`client_id`, `token`, `secret`, `auth`) on both export and import.
- Never allow imported `settings.jamendo_client_id` or `spotify_client_id` to leak into logs or preview text (Jamendo Client ID omitted from backup by default).

---

## 3. Android SAF Export & Import Flow

### Export (In Transitional PoC APK & Production APK)
1. User taps **Settings → Storage / Backup → Export backup**.
2. Android opens `Intent.ACTION_CREATE_DOCUMENT` (`application/json`, suggested filename `whytify-backup-YYYY-MM-DD.json`).
3. Kotlin streams the validated JSON bytes written by Rust to the selected SAF URI (`ContentResolver.openOutputStream`). No broad storage permissions requested.

### Import (Preview + Confirm + Atomic Rollback)
1. User taps **Settings → Storage / Backup → Import backup**.
2. Android opens `Intent.ACTION_OPEN_DOCUMENT` (`application/json`, `*/*` fallback).
3. Rust reads bytes (capped at `64 MiB`), parses & validates via `from_backup_v2()`, and builds an **Import Preview**:
   - Count of playlists, likes, history entries, local tracks, podcast feeds, and queue tracks.
   - Explicit notice listing what **cannot** be migrated: downloaded audio files, cached lyrics/artwork, credentials, and SAF folder permissions (local tracks appear as `Missing` until the user re-selects those folders in Local Library).
4. User chooses **Merge (non-destructive, default)** or **Replace** (requires explicit confirmation dialog).
   - **Merge:** Deduplicates playlists by ID/name+tracks, likes/radio favorites by ID, history/stats folded cleanly, podcast feeds by `feed_url`. Existing data is never wiped.
   - **Replace:** Saves an automatic pre-import rollback snapshot (`*.pre-import.bak`) before atomically replacing `settings.json`, `library.json`, `podcasts.json`, and `session.json` (in `Idle`/paused state — **never autoplay**).
5. If any write fails mid-import, restore from the in-process rollback snapshot and surface a localized error.

---

## 4. Local Track Reconciliation After Migration
- Because `local_details` uses canonical storage-location identity (added in R4), once the user grants SAF access to their music folder(s) inside the production `com.suyashyadav21.whytify` app, the next scan automatically matches existing playlists/likes/history to the newly granted `content://` URIs without duplicating tracks.

---

## 5. Rollout Sequence (After Approval)
1. Implement `backup.rs` v2 + `Merge`/`Replace` + rollback tests on host.
2. Add SAF `ACTION_CREATE_DOCUMENT` / `ACTION_OPEN_DOCUMENT` methods to `SafPickerActivity.kt` & `src/android.rs` + wire `Settings -> Backup`.
3. Build **one transitional PoC APK** (`com.suyashyadav21.whytify.poc`) with Export enabled; export your real backup.
4. Cut over App ID to `com.suyashyadav21.whytify` (`versionName = "1.0.0"`, `versionCode = 1`), sign with dedicated offline production keystore, install side-by-side (do **not** uninstall PoC!).
5. Import backup into production app, re-select music folders via SAF, verify playlists/likes/history/queue/settings match before removing PoC.
