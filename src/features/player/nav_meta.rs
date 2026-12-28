//! Safe album/single and artist navigation resolution from Now Playing (P76-04 & P76-05).
//! Uses authoritative provider-aware identifiers first, falls back to exact-match async lookup
//! on tap only, and rejects stale completions when the active track changes or another tap occurs.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use dioxus::prelude::ReadableExt;

use crate::backend::api::SearchKind;
use crate::backend::provider::{is_non_music_id, route_id, ProviderId};
use crate::model::{SearchResults, Track};

static ACTIVE_NP_NAV_REQ: AtomicU64 = AtomicU64::new(0);
static PENDING_NAV_KEY: OnceLock<Mutex<Option<(u64, String)>>> = OnceLock::new();

fn pending_nav_key() -> &'static Mutex<Option<(u64, String)>> {
    PENDING_NAV_KEY.get_or_init(|| Mutex::new(None))
}

struct PendingNavGuard(u64);

impl Drop for PendingNavGuard {
    fn drop(&mut self) {
        let mut slot = pending_nav_key().lock().unwrap_or_else(|e| e.into_inner());
        if matches!(slot.as_ref(), Some((t, _)) if *t == self.0) {
            *slot = None;
        }
    }
}

/// Captured intent at the moment the user taps Now Playing artwork or an artist name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavIntent {
    pub ticket: u64,
    pub track_id: String,
    pub origin_route: String,
    pub target_key: String,
}

/// Cancel any in-flight Now Playing metadata lookup (e.g. overlay dismissed or track changed).
pub fn invalidate_pending_nav() {
    ACTIVE_NP_NAV_REQ.fetch_add(1, Ordering::AcqRel);
    let mut slot = pending_nav_key().lock().unwrap_or_else(|e| e.into_inner());
    *slot = None;
}

/// Reserve a lookup slot for `target_key`. Returns `None` if an identical lookup is already in
/// flight (coalesces rapid duplicate taps without spawning repeated network requests).
pub fn try_begin_nav_request(
    track_id: &str,
    origin_route: &str,
    target_key: &str,
) -> Option<NavIntent> {
    let mut slot = pending_nav_key().lock().unwrap_or_else(|e| e.into_inner());
    if matches!(slot.as_ref(), Some((_, key)) if key == target_key) {
        return None;
    }
    let ticket = ACTIVE_NP_NAV_REQ.fetch_add(1, Ordering::AcqRel) + 1;
    *slot = Some((ticket, target_key.to_owned()));
    Some(NavIntent {
        ticket,
        track_id: track_id.to_owned(),
        origin_route: origin_route.to_owned(),
        target_key: target_key.to_owned(),
    })
}

/// Verify that the completed async lookup is still wanted:
/// - request token is still the latest,
/// - Now Playing overlay is still open,
/// - user has not navigated away from the originating route,
/// - active track has not changed.
pub fn should_apply_intent(
    intent: &NavIntent,
    fullscreen_open: bool,
    current_route: &str,
    current_track_id: Option<&str>,
) -> bool {
    fullscreen_open
        && ACTIVE_NP_NAV_REQ.load(Ordering::Acquire) == intent.ticket
        && current_route == intent.origin_route
        && current_track_id == Some(intent.track_id.as_str())
}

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

/// Extract an authoritative YouTube album/single ID only from an exact `track.id` match in
/// YouTube search results (preserves provider namespace separation).
pub fn match_album_from_results(target_track_id: &str, results: &SearchResults) -> Option<String> {
    if route_id(target_track_id) != Some(ProviderId::YouTube) {
        return None;
    }
    results
        .tracks
        .iter()
        .find(|t| t.id == target_track_id && route_id(&t.id) == Some(ProviderId::YouTube))
        .and_then(|t| t.album.as_ref())
        .map(|a| a.id.trim().to_owned())
        .filter(|id| !id.is_empty() && !id.starts_with("local-") && !is_non_music_id(id))
}

/// Extract an authoritative YouTube artist ID only from a unique exact case-insensitive name match.
pub fn match_artist_from_results(target_name: &str, results: &SearchResults) -> Option<String> {
    let want = target_name.trim().to_lowercase();
    if want.is_empty() {
        return None;
    }
    let mut matched = results.artists.iter().filter(|a| {
        let id = a.id.trim();
        !id.is_empty()
            && !id.starts_with("local-")
            && !is_non_music_id(id)
            && a.name.trim().to_lowercase() == want
    });
    let first = matched.next()?;
    if matched.next().is_some() {
        // Ambiguous duplicate exact names — refuse to guess silently.
        return None;
    }
    Some(first.id.to_string())
}

#[cfg(test)]
pub fn begin_nav_request() -> u64 {
    ACTIVE_NP_NAV_REQ.fetch_add(1, Ordering::AcqRel) + 1
}

#[cfg(test)]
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
pub fn open_release(track: Track, origin_route: String, nav: dioxus::router::Navigator) {
    use super::state::FULLSCREEN;
    use crate::routes::Route;
    use crate::ui::toast;

    match classify_release(&track) {
        ReleaseNav::Album(id) => {
            invalidate_pending_nav();
            *FULLSCREEN.write() = false;
            nav.push(Route::Album { id });
        }
        ReleaseNav::LookupSong => {
            let req_track_id = track.id.to_string();
            let target_key = format!("youtube:release:{req_track_id}");
            let Some(intent) = try_begin_nav_request(&req_track_id, &origin_route, &target_key)
            else {
                // Duplicate tap while the same release lookup is already running.
                return;
            };
            let query = format!("{} {}", track.title.trim(), track.artists_label())
                .trim()
                .to_owned();
            dioxus::prelude::spawn(async move {
                let _guard = PendingNavGuard(intent.ticket);
                let res = crate::backend::api::search(SearchKind::Track, &query).await;
                let fs_open = *FULLSCREEN.peek();
                let cur_route = crate::features::mobile::CURRENT_MOBILE_ROUTE.peek().clone();
                let cur_id = crate::player::controller::current_track().map(|t| t.id.to_string());
                if !should_apply_intent(&intent, fs_open, &cur_route, cur_id.as_deref()) {
                    return;
                }
                match res
                    .ok()
                    .and_then(|r| match_album_from_results(&intent.track_id, &r))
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
pub fn open_artist_at(
    track: Track,
    artist_index: usize,
    origin_route: String,
    nav: dioxus::router::Navigator,
) {
    use super::state::FULLSCREEN;
    use crate::routes::Route;
    use crate::ui::toast;

    match classify_artist(&track, artist_index) {
        ArtistNav::Artist(id) => {
            invalidate_pending_nav();
            *FULLSCREEN.write() = false;
            nav.push(Route::Artist { id });
        }
        ArtistNav::LookupByName(name) => {
            let req_track_id = track.id.to_string();
            let target_key = format!("youtube:artist:{}:{}", req_track_id, name.to_lowercase());
            let Some(intent) = try_begin_nav_request(&req_track_id, &origin_route, &target_key)
            else {
                return;
            };
            dioxus::prelude::spawn(async move {
                let _guard = PendingNavGuard(intent.ticket);
                let res = crate::backend::api::search(SearchKind::Artist, &name).await;
                let fs_open = *FULLSCREEN.peek();
                let cur_route = crate::features::mobile::CURRENT_MOBILE_ROUTE.peek().clone();
                let cur_id = crate::player::controller::current_track().map(|t| t.id.to_string());
                if !should_apply_intent(&intent, fs_open, &cur_route, cur_id.as_deref()) {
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
        let audius = yt_track("audius-D7KyD", Some("MPRE_fake"), vec![("UC1", "A")]);
        let jamendo = yt_track("jamendo-1847291", Some("MPRE_fake"), vec![("UC1", "A")]);
        let ia = yt_track("ia-gd1977_01", Some("MPRE_fake"), vec![("UC1", "A")]);
        for t in [local, radio, pod, sc, audius, jamendo, ia] {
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
        // Provider namespace separation: non-YouTube track IDs never resolve through YouTube route.
        results
            .tracks
            .push(yt_track("audius-abc123", Some("MPRE_cross"), vec![]));
        assert_eq!(match_album_from_results("audius-abc123", &results), None);
        results
            .tracks
            .push(yt_track("dQw4w9WgXcQ", Some("MPRE_exact"), vec![]));
        assert_eq!(
            match_album_from_results("dQw4w9WgXcQ", &results),
            Some("MPRE_exact".into())
        );

        // Local/non-music artist IDs are rejected even on exact name match.
        results.artists.push(ArtistItem {
            id: "local-artist-1".into(),
            name: "mgk".into(),
            cover: None,
        });
        assert_eq!(match_artist_from_results("mgk", &results), None);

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

    #[test]
    fn stale_intent_rejects_closed_overlay_route_change_and_coalesces_duplicate_taps() {
        invalidate_pending_nav();
        let i1 =
            try_begin_nav_request("dQw4w9WgXcQ", "/", "youtube:release:dQw4w9WgXcQ").expect("i1");
        // Rapid duplicate tap on same target is coalesced (no second network request).
        assert_eq!(
            try_begin_nav_request("dQw4w9WgXcQ", "/", "youtube:release:dQw4w9WgXcQ"),
            None
        );
        let _guard = PendingNavGuard(i1.ticket);
        assert!(should_apply_intent(&i1, true, "/", Some("dQw4w9WgXcQ")));
        // Dismissed Now Playing overlay invalidates pending navigation.
        assert!(!should_apply_intent(&i1, false, "/", Some("dQw4w9WgXcQ")));
        // Navigating to another route invalidates pending navigation.
        assert!(!should_apply_intent(
            &i1,
            true,
            "/search",
            Some("dQw4w9WgXcQ")
        ));
        // Track change invalidates pending navigation.
        assert!(!should_apply_intent(&i1, true, "/", Some("OTHER_ID123")));
        // Explicit invalidation cancels the intent and clears the coalescing key.
        invalidate_pending_nav();
        assert!(!should_apply_intent(&i1, true, "/", Some("dQw4w9WgXcQ")));
        drop(_guard);
        let i2 = try_begin_nav_request("dQw4w9WgXcQ", "/", "youtube:release:dQw4w9WgXcQ")
            .expect("i2 after invalidate");
        assert!(should_apply_intent(&i2, true, "/", Some("dQw4w9WgXcQ")));
        invalidate_pending_nav();
    }
}
