//! Android content-URI library records. Android owns discovery and descriptor access; Rust owns
//! stable Whytify IDs, bounded artwork conversion, persistence and playback metadata.

#![cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]

use crate::model::{AlbumRef, ArtistRef, Cover, Id, Track};
use crate::store::library::{LocalSource, LocalTrackDetails};
use serde::Deserialize;
use std::path::Path;

const MAX_BATCH_JSON_BYTES: usize = 2 * 1024 * 1024;
const MAX_ARTWORK_BASE64_BYTES: usize = 5 * 1024 * 1024;
const MAX_ARTWORK_BYTES: usize = 4 * 1024 * 1024;
const MAX_ITEMS_PER_BATCH: usize = 100;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct AndroidLibraryPayload {
    pub items: Vec<AndroidLocalItem>,
    pub location_aliases: Vec<AndroidLocationAlias>,
    pub complete: bool,
    pub reconcile_groups: Vec<String>,
    pub permission_denied: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct AndroidLocationAlias {
    pub uri: String,
    pub location_key: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct AndroidLocalItem {
    pub uri: String,
    pub source_group: String,
    pub display_name: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: u64,
    pub genre: Option<String>,
    pub track_number: Option<String>,
    pub year: Option<u16>,
    pub folder: Option<String>,
    pub size_bytes: u64,
    pub modified_ms: u64,
    pub source: LocalSource,
    pub location_key: Option<String>,
    pub artwork_base64: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedLocalItem {
    pub uri: String,
    pub track: Track,
    pub details: LocalTrackDetails,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreparedLibraryBatch {
    pub request_id: u64,
    pub items: Vec<PreparedLocalItem>,
    pub legacy_aliases: Vec<(Id, Id)>,
    pub complete: bool,
    pub reconcile_groups: Vec<String>,
    pub permission_denied: bool,
    pub error: Option<String>,
}

pub fn stable_track_id(uri: &str) -> Option<String> {
    stable_track_id_with_location(uri, None)
}

fn stable_track_id_with_location(uri: &str, location_key: Option<&str>) -> Option<String> {
    if !valid_content_uri(uri) {
        return None;
    }
    use sha2::{Digest, Sha256};
    let identity = location_key
        .filter(|key| valid_location_key(key))
        .map(|key| format!("location:{key}"));
    let digest = Sha256::digest(identity.as_deref().unwrap_or(uri).as_bytes());
    let suffix: String = digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Some(format!("local-android-{suffix}"))
}

fn valid_location_key(key: &str) -> bool {
    !key.trim().is_empty() && key.len() <= 16_384 && !key.chars().any(char::is_control)
}

pub fn matches_search(track: &Track, details: Option<&LocalTrackDetails>, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    let mut haystack = format!("{} {}", track.title, track.artists_label());
    if let Some(album) = &track.album {
        haystack.push(' ');
        haystack.push_str(&album.title);
    }
    if let Some(details) = details {
        if let Some(genre) = &details.genre {
            haystack.push(' ');
            haystack.push_str(genre);
        }
        if let Some(folder) = &details.folder {
            haystack.push(' ');
            haystack.push_str(folder);
        }
    }
    let haystack = haystack.to_lowercase();
    query.split_whitespace().all(|term| haystack.contains(term))
}

pub fn sort_tracks(tracks: &mut [Track]) {
    tracks.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| {
                a.artists_label()
                    .to_lowercase()
                    .cmp(&b.artists_label().to_lowercase())
            })
            .then_with(|| a.id.cmp(&b.id))
    });
}

pub fn scan_error_key(code: &str) -> &'static str {
    match code {
        "scan_busy" => "library.local.scan_busy",
        "scan_limit" => "library.local.scan_limit",
        "access_revoked" => "library.local.scan_unavailable",
        "picker_unavailable" => "library.local.picker_unavailable",
        _ => "library.local.scan_failed",
    }
}

fn valid_content_uri(uri: &str) -> bool {
    if uri.len() > 16_384
        || uri
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return false;
    }
    let Some(authority) = uri
        .strip_prefix("content://")
        .and_then(|s| s.split('/').next())
    else {
        return false;
    };
    !authority.is_empty() && !authority.contains('@')
}

fn valid_group(group: &str) -> bool {
    group == "media_store"
        || (group.len() == 32
            && group
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

fn clean_group(group: &str, source: LocalSource) -> String {
    match source {
        LocalSource::MediaStore if group == "media_store" => group.to_owned(),
        LocalSource::SafFile | LocalSource::SafFolder
            if valid_group(group) && group != "media_store" =>
        {
            group.to_owned()
        }
        _ => String::new(),
    }
}

pub fn resolve_content_uri(
    uri_map: &std::collections::HashMap<String, String>,
    track_id: &str,
) -> Option<String> {
    uri_map
        .get(track_id)
        .filter(|uri| valid_content_uri(uri))
        .cloned()
}

fn clean(value: Option<String>) -> Option<String> {
    value.and_then(|s| {
        let s = s.trim().trim_matches('\0').trim();
        (!s.is_empty()).then(|| s.chars().take(2048).collect())
    })
}

fn file_stem(display_name: &str) -> String {
    let name = display_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(display_name)
        .trim();
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => stem.to_owned(),
        _ => name.to_owned(),
    }
}

fn parse_track_number(value: Option<String>) -> Option<u32> {
    value?
        .split('/')
        .next()?
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|n| *n > 0)
}

fn artwork_hash(encoded: Option<String>, covers_dir: &Path) -> Option<String> {
    let encoded = encoded?;
    if encoded.len() > MAX_ARTWORK_BASE64_BYTES {
        return None;
    }
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    if bytes.len() > MAX_ARTWORK_BYTES {
        return None;
    }
    super::local_tags::save_cover(&bytes, covers_dir)
}

pub fn prepare_payload(
    request_id: u64,
    json: &str,
    covers_dir: &Path,
) -> Result<PreparedLibraryBatch, String> {
    if json.len() > MAX_BATCH_JSON_BYTES {
        return Err("Local library scan batch exceeded its size limit".into());
    }
    let payload: AndroidLibraryPayload = serde_json::from_str(json)
        .map_err(|_| "Local library scan returned invalid metadata".to_owned())?;
    let permission_denied = payload.permission_denied;
    let mut seen = std::collections::HashSet::new();
    let mut legacy_aliases = std::collections::HashSet::new();
    for alias in payload
        .location_aliases
        .into_iter()
        .take(MAX_ITEMS_PER_BATCH)
    {
        if let Some(pair) = legacy_location_alias(&alias.uri, &alias.location_key) {
            legacy_aliases.insert(pair);
        }
    }
    let mut items = Vec::with_capacity(payload.items.len().min(256));
    for raw in payload.items.into_iter().take(MAX_ITEMS_PER_BATCH) {
        let Some(id) = stable_track_id_with_location(&raw.uri, raw.location_key.as_deref()) else {
            continue;
        };
        if let Some(key) = raw.location_key.as_deref() {
            if let Some(pair) = legacy_location_alias(&raw.uri, key) {
                legacy_aliases.insert(pair);
            }
        }
        if !seen.insert(id.clone()) {
            continue;
        }
        let (name_artist, name_title) =
            super::local_tags::from_file_name(&file_stem(&raw.display_name));
        let title = clean(raw.title).unwrap_or(name_title);
        let artists: Vec<String> = clean(raw.artist)
            .map(|s| super::local_tags::split_artists(&s))
            .filter(|names| !names.is_empty())
            .unwrap_or_else(|| name_artist.into_iter().collect())
            .into_iter()
            .take(32)
            .collect();
        let cover_hash = artwork_hash(raw.artwork_base64, covers_dir);
        let track = Track {
            id: Id::from(id.clone()),
            title: title.into(),
            artists: artists
                .into_iter()
                .map(|name| ArtistRef {
                    id: Id::from(""),
                    name: name.into(),
                })
                .collect(),
            album: clean(raw.album).map(|title| AlbumRef {
                id: Id::from(""),
                title: title.into(),
            }),
            duration_ms: raw.duration_ms,
            cover: cover_hash.map(|hash| Cover {
                url: format!("{}{}", super::local_tags::COVER_SCHEME, hash).into(),
                width: 320,
                height: 320,
            }),
            explicit: false,
            license: None,
            ia_source: None,
        };
        let details = LocalTrackDetails {
            id: Id::from(id),
            source_group: clean_group(&raw.source_group, raw.source),
            genre: clean(raw.genre),
            track_number: parse_track_number(raw.track_number),
            year: raw.year.filter(|year| (1000..=9999).contains(year)),
            folder: clean(raw.folder),
            size_bytes: raw.size_bytes,
            modified_ms: raw.modified_ms,
            source: raw.source,
        };
        items.push(PreparedLocalItem {
            uri: raw.uri,
            track,
            details,
        });
    }
    Ok(PreparedLibraryBatch {
        request_id,
        items,
        legacy_aliases: legacy_aliases.into_iter().collect(),
        complete: payload.complete,
        reconcile_groups: payload
            .reconcile_groups
            .into_iter()
            .filter(|group| valid_group(group) && !(permission_denied && group == "media_store"))
            .take(5_002)
            .collect(),
        permission_denied,
        error: payload.error,
    })
}

fn legacy_location_alias(uri: &str, location_key: &str) -> Option<(Id, Id)> {
    let legacy = stable_track_id(uri)?;
    let canonical = stable_track_id_with_location(uri, Some(location_key))?;
    (legacy != canonical).then(|| (Id::from(legacy), Id::from(canonical)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_uri_identity_is_stable_and_does_not_merge_distinct_recordings() {
        let a = stable_track_id("content://media/external/audio/media/41").unwrap();
        let again = stable_track_id("content://media/external/audio/media/41").unwrap();
        let b = stable_track_id("content://media/external/audio/media/42").unwrap();
        assert_eq!(a, again);
        assert_ne!(a, b);
        assert!(a.starts_with("local-android-"));
        assert_eq!(stable_track_id("file:///sdcard/music/a.mp3"), None);
        assert_eq!(stable_track_id("content://@host/a"), None);
    }

    #[test]
    fn canonical_location_identity_merges_uri_forms_without_merging_distinct_files() {
        let media_store = stable_track_id_with_location(
            "content://media/external/audio/media/41",
            Some("external:primary:Music/song.mp3"),
        )
        .unwrap();
        let saf = stable_track_id_with_location(
            "content://com.android.externalstorage.documents/document/primary%3AMusic%2Fsong.mp3",
            Some("external:primary:Music/song.mp3"),
        )
        .unwrap();
        let other_recording = stable_track_id_with_location(
            "content://media/external/audio/media/42",
            Some("external:primary:Music/live-version.mp3"),
        )
        .unwrap();

        assert_eq!(media_store, saf);
        assert_ne!(media_store, other_recording);
        assert_eq!(
            stable_track_id_with_location("content://media/external/audio/media/41", Some("  "),),
            stable_track_id("content://media/external/audio/media/41")
        );
    }

    #[test]
    fn persisted_uri_lookup_rejects_non_content_sources() {
        let map = std::collections::HashMap::from([
            (
                "local-good".to_owned(),
                "content://media/audio/1".to_owned(),
            ),
            (
                "local-bad".to_owned(),
                "file:///sdcard/music/1.mp3".to_owned(),
            ),
        ]);
        assert_eq!(
            resolve_content_uri(&map, "local-good").as_deref(),
            Some("content://media/audio/1")
        );
        assert_eq!(resolve_content_uri(&map, "local-bad"), None);
        assert_eq!(resolve_content_uri(&map, "unknown"), None);
    }

    #[test]
    fn source_groups_are_limited_to_media_store_or_hashed_saf_ids() {
        assert!(valid_group("media_store"));
        assert!(valid_group("0123456789abcdef0123456789abcdef"));
        assert!(!valid_group("folder://user-data"));
        assert_eq!(
            clean_group("0123456789abcdef0123456789abcdef", LocalSource::SafFolder),
            "0123456789abcdef0123456789abcdef"
        );
        assert_eq!(clean_group("media_store", LocalSource::SafFile), "");
    }

    #[test]
    fn metadata_uses_filename_fallbacks_and_keeps_extended_fields() {
        let json = r#"{"items":[{"uri":"content://media/external/audio/media/7","source_group":"media_store","display_name":"Lale - Song.flac","duration_ms":180000,"genre":"Rock","track_number":"03/12","year":2022,"folder":"Music/Album","source":"media_store"}],"complete":true,"reconcile_groups":["media_store"]}"#;
        let batch = prepare_payload(1, json, Path::new("unused-covers")).unwrap();
        let item = &batch.items[0];
        assert_eq!(item.track.title.as_str(), "Song");
        assert_eq!(item.track.artists[0].name.as_str(), "Lale");
        assert_eq!(item.track.duration_ms, 180_000);
        assert_eq!(item.details.genre.as_deref(), Some("Rock"));
        assert_eq!(item.details.track_number, Some(3));
        assert_eq!(item.details.year, Some(2022));
        assert_eq!(item.details.folder.as_deref(), Some("Music/Album"));
        assert!(batch.complete);
    }

    #[test]
    fn duplicate_uri_rows_are_deduplicated_and_accessible_saf_groups_remain_reconcilable() {
        let group = "0123456789abcdef0123456789abcdef";
        let json = format!(
            r#"{{"items":[{{"uri":"content://docs/item/1","source_group":"{group}","display_name":"one.mp3"}},{{"uri":"content://docs/item/1","source_group":"{group}","display_name":"one.mp3"}}],"permission_denied":true,"complete":true,"reconcile_groups":["{group}"]}}"#
        );
        let batch = prepare_payload(1, &json, Path::new("unused-covers")).unwrap();
        assert_eq!(batch.items.len(), 1);
        assert!(batch.permission_denied);
        assert_eq!(batch.reconcile_groups, [group]);
    }

    #[test]
    fn file_and_folder_imports_share_location_identity_but_distinct_recordings_remain() {
        let json = r#"{"items":[
            {"uri":"content://docs/file/one","source_group":"0123456789abcdef0123456789abcdef","display_name":"song.mp3","title":"Same title","location_key":"external:primary:Music/song.mp3"},
            {"uri":"content://media/external/audio/media/41","source_group":"media_store","display_name":"song.mp3","title":"Same title","location_key":"external:primary:Music/song.mp3"},
            {"uri":"content://docs/file/two","source_group":"abcdef0123456789abcdef0123456789","display_name":"song.mp3","title":"Same title","location_key":"external:primary:Music/live-version.mp3"}
        ],"complete":true}"#;

        let batch = prepare_payload(1, json, Path::new("unused-covers")).unwrap();

        assert_eq!(batch.items.len(), 2);
        assert_ne!(batch.items[0].track.id, batch.items[1].track.id);
    }

    #[test]
    fn scan_emits_uri_aliases_only_for_locations_seen_in_the_same_scan() {
        let json = r#"{"items":[
            {"uri":"content://docs/file/one","source_group":"0123456789abcdef0123456789abcdef","display_name":"song.mp3","location_key":"external:primary:Music/song.mp3"},
            {"uri":"content://media/external/audio/media/41","source_group":"media_store","display_name":"song.mp3","location_key":"external:primary:Music/song.mp3"},
            {"uri":"content://docs/file/two","source_group":"0123456789abcdef0123456789abcdef","display_name":"live.mp3","location_key":"external:primary:Music/live.mp3"}
        ],"location_aliases":[{"uri":"content://docs/file/two-alt","location_key":"external:primary:Music/live.mp3"}],"complete":true}"#;
        let batch = prepare_payload(1, json, Path::new("unused-covers")).unwrap();
        let song = stable_track_id_with_location(
            "content://docs/file/one",
            Some("external:primary:Music/song.mp3"),
        )
        .unwrap();
        let old_song = stable_track_id("content://docs/file/one").unwrap();
        let old_media_store = stable_track_id("content://media/external/audio/media/41").unwrap();
        let live = stable_track_id_with_location(
            "content://docs/file/two",
            Some("external:primary:Music/live.mp3"),
        )
        .unwrap();
        let old_live_alt = stable_track_id("content://docs/file/two-alt").unwrap();

        assert_eq!(batch.items.len(), 2);
        assert_eq!(batch.legacy_aliases.len(), 4);
        assert!(batch
            .legacy_aliases
            .contains(&(Id::from(old_song), Id::from(song.clone()))));
        assert!(batch
            .legacy_aliases
            .contains(&(Id::from(old_media_store), Id::from(song))));
        assert!(batch
            .legacy_aliases
            .contains(&(Id::from(old_live_alt), Id::from(live.clone()))));
        assert!(batch.legacy_aliases.contains(&(
            Id::from(stable_track_id("content://docs/file/two").unwrap()),
            Id::from(live),
        )));
    }

    #[test]
    fn media_store_permission_denial_never_reconciles_that_source() {
        let json =
            r#"{"permission_denied":true,"complete":true,"reconcile_groups":["media_store"]}"#;
        let batch = prepare_payload(1, json, Path::new("unused-covers")).unwrap();
        assert!(batch.permission_denied);
        assert!(batch.reconcile_groups.is_empty());
    }

    #[test]
    fn malformed_and_oversized_payloads_are_rejected() {
        assert!(prepare_payload(1, "not json", Path::new("."))
            .unwrap_err()
            .contains("invalid metadata"));
        let huge = " ".repeat(MAX_BATCH_JSON_BYTES + 1);
        assert!(prepare_payload(1, &huge, Path::new("."))
            .unwrap_err()
            .contains("size limit"));
    }

    #[test]
    fn local_search_covers_metadata_and_sorting_is_stable() {
        let details = LocalTrackDetails {
            genre: Some("Ambient".into()),
            folder: Some("Music/Soundtracks".into()),
            ..Default::default()
        };
        let track = Track {
            id: "local-android-a".into(),
            title: "Blue Hour".into(),
            artists: vec![ArtistRef {
                id: Id::from(""),
                name: "Nila".into(),
            }],
            album: Some(AlbumRef {
                id: Id::from(""),
                title: "Night Drive".into(),
            }),
            ..Default::default()
        };
        assert!(matches_search(
            &track,
            Some(&details),
            "ambient soundtracks"
        ));
        assert!(matches_search(&track, None, "nila night"));
        assert!(!matches_search(&track, None, "classical"));

        let mut tracks = vec![
            Track {
                title: "Zulu".into(),
                ..track.clone()
            },
            Track {
                title: "Alpha".into(),
                ..track.clone()
            },
        ];
        sort_tracks(&mut tracks);
        assert_eq!(tracks[0].title.as_str(), "Alpha");
    }

    #[test]
    fn scan_failures_map_to_known_localized_messages() {
        assert_eq!(scan_error_key("scan_busy"), "library.local.scan_busy");
        assert_eq!(scan_error_key("scan_limit"), "library.local.scan_limit");
        assert_eq!(
            scan_error_key("access_revoked"),
            "library.local.scan_unavailable"
        );
        assert_eq!(
            scan_error_key("unexpected native text"),
            "library.local.scan_failed"
        );
    }
}
