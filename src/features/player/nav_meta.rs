//! Safe album/single and artist navigation resolution from Now Playing (P76-04 & P76-05).
//! Uses authoritative provider-aware identifiers first, falls back to exact-match async lookup
//! on tap only, and rejects stale completions when the active track changes or another tap occurs.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::backend::api::SearchKind;
use crate::backend::provider::{is_non_music_id, route_id, ProviderId};
use crate::model::{SearchResults, Track};

static ACTIVE_NP_NAV_REQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReleaseNav {
    Album(String),
    LookupSong,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArtistNav {
    Artist(String),
    LookupByName(String),
    Unavailable,
}

/// True when `id` belongs to the online YouTube catalog where `Route::Album`/`Route::Artist`
/// resolve natively (never local files, radio streams, or podcast episodes).
pub fn supports_catalog_detail(track: &Track) -> bool {
    !track.is_local()
        && !is_non_music_id(&track.id)
        && route_id(&track.id) == Some(ProviderId::YouTube)
}

/// Immediate classification for tapping the Now Playing artwork.
pub fn classify_release(track: &Track) -> ReleaseNav {
    if !supports_catalog_detail(track) {
        return ReleaseNav::Unavailable;
    }
    if let Some(album) = track.album.as_ref() {
        let id = album.id.as_str().trim();
        if !id.is_empty() && !id.starts_with("local-") && !is_non_music_id(id) {
            return ReleaseNav::Album(id.to_owned());
        }
    }
    if track.title.trim().is_empty() {
        ReleaseNav::Unavailable
    } else {
        ReleaseNav::LookupSong
    }
}

/// Immediate classification for tapping an individual artist name in Now Playing.
pub fn classify_artist(track: &Track, artist_index: usize) -> ArtistNav {
    if !supports_catalog_detail(track) {
        return ArtistNav::Unavailable;
    }
    let Some(artist) = track.artists.get(artist_index) else {
        return ArtistNav::Unavailable;
    };
    let id = artist.id.as_str().trim();
    if !id.is_empty() && !id.starts_with("local-") && !is_non_music_id(id) {
        return ArtistNav::Artist(id.to_owned());
    }
    let name = artist.name.trim();
    if name.is_empty() {
        ArtistNav::Unavailable
    } else {
        ArtistNav::LookupByName(name.to_owned())
    }
}

/// Extract an authoritative album/single ID only from an exact `track.id` match in search results.
pub fn match_album_from_results(target_track_id: &str, results: &SearchResults) -> Option<String> {
    results
        .tracks
        .iter()
        .find(|t| t.id == target_track_id)
        .and_then(|t| t.album.as_ref())
        .map(|a| a.id.trim().to_owned())
        .filter(|id| !id.is_empty() && !id.starts_with("local-") && !is_non_music_id(id))
}

/// Extract an authoritative artist ID only from a unique exact case-insensitive name match.
pub fn match_artist_from_results(target_name: &str, results: &SearchResults) -> Option<String> {
    let want = target_name.trim().to_lowercase();
    if want.is_empty() {
        return None;
    }
    let mut matched = results
        .artists
        .iter()
        .filter(|a| !a.id.is_empty() && a.name.trim().to_lowercase() == want);
    let first = matched.next()?;
    if matched.next().is_some() {
        // Ambiguous duplicate exact names — refuse to guess silently.
        return None;
    }
    Some(first.id.to_string())
}

pub fn begin_nav_request() -> u64 {
    ACTIVE_NP_NAV_REQ.fetch_add(1, Ordering::AcqRel) + 1
}

pub fn should_apply_nav(
    ticket: u64,
    requested_track_id: &str,
    current_track_id: Option<&str>,
) -> bool {
    ACTIVE_NP_NAV_REQ.load(Ordering::Acquire) == ticket
        && current_track_id == Some(requested_track_id)
}

/// Open the release (album/single) page for the currently playing track without interrupting
/// playback, queue, position, or effects. Closes the Now Playing overlay cleanly.
pub fn open_release(track: Track, nav: dioxus::router::Navigator) {
    use super::state::FULLSCREEN;
    use crate::routes::Route;
    use crate::ui::toast;

    match classify_release(&track) {
        ReleaseNav::Album(id) => {
            *FULLSCREEN.write() = false;
            nav.push(Route::Album { id });
        }
        ReleaseNav::LookupSong => {
            let ticket = begin_nav_request();
            let req_track_id = track.id.to_string();
            let query = format!("{} {}", track.title.trim(), track.artists_label())
                .trim()
                .to_owned();
            dioxus::prelude::spawn(async move {
                let res = crate::backend::api::search(SearchKind::Track, &query).await;
                let cur_id = crate::player::controller::current_track().map(|t| t.id.to_string());
                if !should_apply_nav(ticket, &req_track_id, cur_id.as_deref()) {
                    return;
                }
                match res
                    .ok()
                    .and_then(|r| match_album_from_results(&req_track_id, &r))
                {
                    Some(id) => {
                        *FULLSCREEN.write() = false;
                        nav.push(Route::Album { id });
                    }
                    None => toast("Album or single details unavailable for this track."),
                }
            });
        }
        ReleaseNav::Unavailable => toast("Album or single details unavailable for this track."),
    }
}

/// Open the artist page for a tapped artist in Now Playing without interrupting playback.
pub fn open_artist_at(track: Track, artist_index: usize, nav: dioxus::router::Navigator) {
    use super::state::FULLSCREEN;
    use crate::routes::Route;
    use crate::ui::toast;

    match classify_artist(&track, artist_index) {
        ArtistNav::Artist(id) => {
            *FULLSCREEN.write() = false;
            nav.push(Route::Artist { id });
        }
        ArtistNav::LookupByName(name) => {
            let ticket = begin_nav_request();
            let req_track_id = track.id.to_string();
            dioxus::prelude::spawn(async move {
                let res = crate::backend::api::search(SearchKind::Artist, &name).await;
                let cur_id = crate::player::controller::current_track().map(|t| t.id.to_string());
                if !should_apply_nav(ticket, &req_track_id, cur_id.as_deref()) {
                    return;
                }
                match res.ok().and_then(|r| match_artist_from_results(&name, &r)) {
                    Some(id) => {
                        *FULLSCREEN.write() = false;
                        nav.push(Route::Artist { id });
                    }
                    None => toast("Artist page unavailable for this track."),
                }
            });
        }
        ArtistNav::Unavailable => toast("Artist page unavailable for this track."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AlbumRef, ArtistItem, ArtistRef};

    fn yt_track(id: &str, album_id: Option<&str>, artists: Vec<(&str, &str)>) -> Track {
        Track {
            id: id.into(),
            title: "sun to me".into(),
            album: album_id.map(|a| AlbumRef {
                id: a.into(),
                title: "sun to me".into(),
            }),
            artists: artists
                .into_iter()
                .map(|(aid, name)| ArtistRef {
                    id: aid.into(),
                    name: name.into(),
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn resolves_authoritative_album_single_and_artist_ids() {
        let t = yt_track(
            "dQw4w9WgXcQ",
            Some("MPREb_single123"),
            vec![("UC_mgk1", "mgk"), ("UC_guest2", "Guest")],
        );
        assert_eq!(
            classify_release(&t),
            ReleaseNav::Album("MPREb_single123".into())
        );
        assert_eq!(classify_artist(&t, 0), ArtistNav::Artist("UC_mgk1".into()));
        assert_eq!(
            classify_artist(&t, 1),
            ArtistNav::Artist("UC_guest2".into())
        );
        assert_eq!(classify_artist(&t, 2), ArtistNav::Unavailable);
    }

    #[test]
    fn rejects_local_radio_podcast_and_non_youtube_providers() {
        let local = yt_track("local-abc123", Some("MPRE_fake"), vec![("UC1", "A")]);
        let radio = yt_track(
            "radio-12345678-1234-1234-1234-1234567890ab",
            Some("MPRE_fake"),
            vec![("UC1", "A")],
        );
        let pod = yt_track(
            "pod-0123456789abcdef",
            Some("MPRE_fake"),
            vec![("UC1", "A")],
        );
        let sc = yt_track("sc-123456", Some("MPRE_fake"), vec![("UC1", "A")]);
        for t in [local, radio, pod, sc] {
            assert_eq!(classify_release(&t), ReleaseNav::Unavailable);
            assert_eq!(classify_artist(&t, 0), ArtistNav::Unavailable);
        }
    }

    #[test]
    fn missing_ids_trigger_lookup_and_exact_matching_rejects_loose_or_ambiguous_hits() {
        let t = yt_track("dQw4w9WgXcQ", None, vec![("", "mgk")]);
        assert_eq!(classify_release(&t), ReleaseNav::LookupSong);
        assert_eq!(
            classify_artist(&t, 0),
            ArtistNav::LookupByName("mgk".into())
        );

        let mut results = SearchResults::default();
        results
            .tracks
            .push(yt_track("OTHER_ID123", Some("MPRE_wrong"), vec![]));
        assert_eq!(match_album_from_results("dQw4w9WgXcQ", &results), None);
        results
            .tracks
            .push(yt_track("dQw4w9WgXcQ", Some("MPRE_exact"), vec![]));
        assert_eq!(
            match_album_from_results("dQw4w9WgXcQ", &results),
            Some("MPRE_exact".into())
        );

        results.artists.push(ArtistItem {
            id: "UC_mgk_like".into(),
            name: "mgk fan".into(),
            cover: None,
        });
        assert_eq!(match_artist_from_results("mgk", &results), None);
        results.artists.push(ArtistItem {
            id: "UC_mgk".into(),
            name: "MGK".into(),
            cover: None,
        });
        assert_eq!(
            match_artist_from_results("mgk", &results),
            Some("UC_mgk".into())
        );
        // Duplicate exact names stay ambiguous and return None.
        results.artists.push(ArtistItem {
            id: "UC_mgk_dup".into(),
            name: "mgk".into(),
            cover: None,
        });
        assert_eq!(match_artist_from_results("mgk", &results), None);
    }

    #[test]
    fn stale_ticket_or_changed_track_is_rejected() {
        let t1 = begin_nav_request();
        assert!(should_apply_nav(t1, "trackA", Some("trackA")));
        assert!(!should_apply_nav(t1, "trackA", Some("trackB")));
        assert!(!should_apply_nav(t1, "trackA", None));
        let t2 = begin_nav_request();
        assert!(!should_apply_nav(t1, "trackA", Some("trackA")));
        assert!(should_apply_nav(t2, "trackB", Some("trackB")));
    }
}
