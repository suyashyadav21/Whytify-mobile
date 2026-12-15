//! Playlist export to M3U8 and CSV (with Excel UTF-8 BOM and formula-injection protection).

use std::path::PathBuf;

use crate::backend::provider::{route_id, ProviderId};
use crate::backend::providers::archive;
use crate::i18n::{t, t_args};
use crate::model::{Playlist, Track};
use crate::ui::{toast_error, toast_success};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    M3u8,
    Csv,
}

fn is_safe_id(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Neutralize spreadsheet formula injection (`=`, `+`, `-`, `@`, `\t`, `\r`).
/// Safe track IDs (`[A-Za-z0-9_-]+`, such as YouTube IDs starting with `-` or `_`) are left intact.
pub fn neutralize_csv_cell(s: &str, is_id: bool) -> String {
    if is_id && is_safe_id(s) {
        return s.to_owned();
    }
    if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_owned()
    }
}

fn csv_escape(cell: &str) -> String {
    if cell.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", cell.replace('"', "\"\""))
    } else {
        cell.to_owned()
    }
}

fn clean_extinf(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}

fn source_label(track: &Track) -> &'static str {
    match route_id(&track.id) {
        Some(ProviderId::YouTube) => "YouTube Music",
        Some(ProviderId::SoundCloud) => "SoundCloud",
        Some(ProviderId::Local) => "Local",
        Some(ProviderId::Audius) => "Audius",
        Some(ProviderId::Jamendo) => "Jamendo",
        Some(ProviderId::InternetArchive) => "Internet Archive",
        Some(ProviderId::Radio) => "Radio",
        Some(ProviderId::Podcast) => "Podcast",
        None => "Unknown",
    }
}

/// Resolve the exportable path or URL for a track (`None` when only a comment can be written).
pub fn track_url(
    track: &Track,
    resolve_local: &impl Fn(&str) -> Option<PathBuf>,
) -> Option<String> {
    match route_id(&track.id) {
        Some(ProviderId::Local) => {
            resolve_local(&track.id).map(|p| p.to_string_lossy().into_owned())
        }
        Some(ProviderId::YouTube) => {
            Some(format!("https://music.youtube.com/watch?v={}", track.id))
        }
        Some(ProviderId::InternetArchive) => {
            archive::decode_track_id(&track.id, track.ia_source.as_ref())
                .map(|(ident, _)| format!("https://archive.org/details/{ident}"))
        }
        Some(ProviderId::Jamendo) => track
            .id
            .strip_prefix("jamendo-")
            .map(|raw| format!("https://www.jamendo.com/track/{raw}")),
        Some(
            ProviderId::SoundCloud | ProviderId::Audius | ProviderId::Radio | ProviderId::Podcast,
        )
        | None => None,
    }
}

/// Format `playlist` as UTF-8 M3U8.
pub fn format_m3u8(playlist: &Playlist, resolve_local: impl Fn(&str) -> Option<PathBuf>) -> String {
    let mut out = String::from("#EXTM3U\n");
    out.push_str(&format!("#PLAYLIST:{}\n", clean_extinf(&playlist.name)));
    for t in &playlist.tracks {
        if crate::backend::provider::is_non_music_id(t.id.as_ref()) {
            continue;
        }
        let secs = if t.duration_ms > 0 {
            (t.duration_ms / 1000) as i64
        } else {
            -1
        };
        let artist = clean_extinf(&t.artists_label());
        let title = clean_extinf(&t.title);
        let label = if artist.is_empty() {
            title.clone()
        } else {
            format!("{artist} - {title}")
        };
        out.push_str(&format!("#EXTINF:{secs},{label}\n"));
        match track_url(t, &resolve_local) {
            Some(loc) => {
                if route_id(&t.id) == Some(ProviderId::InternetArchive) {
                    out.push_str(&format!("# whytify-id: {}\n", t.id));
                }
                out.push_str(&loc);
                out.push('\n');
            }
            None if t.is_local() => {
                out.push_str(&format!("# missing local file: {}\n", t.id));
            }
            None => {
                out.push_str(&format!(
                    "# whytify-source: {} {} | {label}\n",
                    source_label(t),
                    t.id
                ));
            }
        }
    }
    out
}

fn format_duration(ms: u64) -> String {
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins}:{secs:02}")
}

/// Format `playlist` as UTF-8 CSV with BOM for Excel and formula-injection neutralization.
pub fn format_csv(playlist: &Playlist, resolve_local: impl Fn(&str) -> Option<PathBuf>) -> String {
    let mut out = String::from("\u{FEFF}title,artist,album,duration,source,id,url\r\n");
    for t in &playlist.tracks {
        if crate::backend::provider::is_non_music_id(t.id.as_ref()) {
            continue;
        }
        let artist = t.artists_label();
        let album = t
            .album
            .as_ref()
            .map(|a| a.title.as_str())
            .unwrap_or_default();
        let dur = format_duration(t.duration_ms);
        let src = source_label(t);
        let url = track_url(t, &resolve_local).unwrap_or_default();
        let cols = [
            csv_escape(&neutralize_csv_cell(&t.title, false)),
            csv_escape(&neutralize_csv_cell(&artist, false)),
            csv_escape(&neutralize_csv_cell(album, false)),
            csv_escape(&neutralize_csv_cell(&dur, false)),
            csv_escape(&neutralize_csv_cell(src, false)),
            csv_escape(&neutralize_csv_cell(&t.id, true)),
            csv_escape(&neutralize_csv_cell(&url, false)),
        ];
        out.push_str(&cols.join(","));
        out.push_str("\r\n");
    }
    out
}

fn safe_filename(name: &str, ext: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let stem = cleaned.trim();
    let base = if stem.is_empty() { "playlist" } else { stem };
    format!("{base}.{ext}")
}

/// Open the native save dialog and export `playlist` as M3U8 or CSV.
pub fn export_playlist(playlist: Playlist, format: ExportFormat) {
    dioxus::prelude::spawn(async move {
        let (ext, filter_name) = match format {
            ExportFormat::M3u8 => ("m3u8", "M3U8 Playlist"),
            ExportFormat::Csv => ("csv", "CSV (Excel)"),
        };
        let suggested = safe_filename(&playlist.name, ext);
        #[cfg(target_os = "android")]
        {
            let _ = (filter_name, suggested);
            return;
        }
        #[cfg(not(target_os = "android"))]
        {
            let Some(handle) = rfd::AsyncFileDialog::new()
                .set_file_name(&suggested)
                .add_filter(filter_name, &[ext])
                .save_file()
                .await
            else {
                return;
            };
            let content = match format {
                ExportFormat::M3u8 => format_m3u8(&playlist, crate::backend::api::local_path),
                ExportFormat::Csv => format_csv(&playlist, crate::backend::api::local_path),
            };
            let path = handle.path().to_path_buf();
            match tokio::fs::write(&path, content.as_bytes()).await {
                Ok(()) => {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&suggested);
                    let msg = t_args("playlist.export.saved", &[("file", name)]);
                    if format == ExportFormat::M3u8 {
                        toast_success(format!("{msg} — {}", t("playlist.export.m3u8.note")));
                    } else {
                        toast_success(msg);
                    }
                }
                Err(e) => toast_error(format!("{}: {e}", t("playlist.export.failed"))),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AlbumRef, ArtistRef};

    fn sample_playlist() -> Playlist {
        Playlist {
            id: "pl-1".into(),
            name: "Mix & Café".into(),
            tracks: vec![
                Track {
                    id: "-VT5ynFP32Y".into(),
                    title: "Song, \"One\"\nLine2".into(),
                    artists: vec![ArtistRef {
                        id: "".into(),
                        name: "=HYPERLINK(\"http://evil\")".into(),
                    }],
                    album: Some(AlbumRef {
                        id: "".into(),
                        title: "+Album@Test".into(),
                    }),
                    duration_ms: 185_000,
                    ..Default::default()
                },
                Track {
                    id: "local-1".into(),
                    title: "東京ドライブ".into(),
                    artists: vec![ArtistRef {
                        id: "".into(),
                        name: "-Artist".into(),
                    }],
                    duration_ms: 62_000,
                    ..Default::default()
                },
                Track {
                    id: "sc-99".into(),
                    title: "Cloud Track".into(),
                    duration_ms: 90_000,
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn m3u8_exports_paths_youtube_urls_non_latin_and_comments() {
        let pl = sample_playlist();
        let out = format_m3u8(&pl, |id| {
            (id == "local-1").then(|| PathBuf::from(r"C:\Music\東京.flac"))
        });
        assert!(out.starts_with("#EXTM3U\n"));
        assert!(out.contains("https://music.youtube.com/watch?v=-VT5ynFP32Y\n"));
        assert!(out.contains(r"C:\Music\東京.flac"));
        assert!(out.contains("#EXTINF:62,-Artist - 東京ドライブ\n"));
        assert!(out.contains("# whytify-source: SoundCloud sc-99 | Cloud Track\n"));
    }

    #[test]
    fn csv_has_bom_quotes_newlines_non_latin_and_neutralizes_formulas_without_altering_ids() {
        let pl = sample_playlist();
        let out = format_csv(&pl, |id| {
            (id == "local-1").then(|| PathBuf::from(r"C:\Music\東京.flac"))
        });
        assert!(out.starts_with('\u{FEFF}'));
        assert!(out.contains("title,artist,album,duration,source,id,url\r\n"));
        // Quotes, commas, and newlines escaped per RFC 4180.
        assert!(out.contains("\"Song, \"\"One\"\"\nLine2\""));
        // Formula injection neutralized on free-text columns.
        assert!(out.contains("\"'=HYPERLINK(\"\"http://evil\"\")\""));
        assert!(out.contains("'+Album@Test"));
        assert!(out.contains("'-Artist"));
        // Safe YouTube ID starting with '-' must NOT be prefixed with '.
        assert!(out.contains(",-VT5ynFP32Y,https://music.youtube.com/watch?v=-VT5ynFP32Y"));
        // Non-Latin title and local path preserved.
        assert!(out.contains("東京ドライブ"));
        assert!(out.contains(r"C:\Music\東京.flac"));
    }

    #[test]
    fn exports_skip_radio_and_podcasts() {
        let mut pl = sample_playlist();
        pl.tracks.push(Track {
            id: "radio-123e4567-e89b-12d3-a456-426614174000".into(),
            title: "Live FM".into(),
            ..Default::default()
        });
        pl.tracks.push(Track {
            id: "pod-0123456789abcdef".into(),
            title: "Episode 1".into(),
            ..Default::default()
        });
        let m3u8 = format_m3u8(&pl, |_| None);
        let csv = format_csv(&pl, |_| None);
        assert!(!m3u8.contains("Live FM"));
        assert!(!m3u8.contains("Episode 1"));
        assert!(!csv.contains("Live FM"));
        assert!(!csv.contains("Episode 1"));
    }
}
