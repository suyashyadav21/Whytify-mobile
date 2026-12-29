//! Application routes (SPEC section 2). All pages render inside the `Shell` layout.
//!
//! To replace a placeholder page, change the component imported below to your own function with the
//! same name and props.

use dioxus::prelude::*;

use crate::features::library::{DuplicatesPage, SmartPlaylist};
use crate::features::podcasts::PodcastsPage;
use crate::features::radio::RadioPage;
use crate::features::shell::pages::{
    Album, Artist, Home, Library, More, Playlist, Search, Settings, Stats,
};
use crate::features::shell::Shell;

#[derive(Routable, Clone, PartialEq, Debug)]
#[rustfmt::skip]
pub enum Route {
    #[redirect("/library", || Route::Library { tab: "playlists".to_string() })]
    #[redirect("/settings", || Route::Settings { section: "general".to_string() })]
    #[layout(Shell)]
        #[route("/")]
        Home {},
        // `?:..q` takes the whole query as the text: `?:q` splits on `&`, so "R&B" became "R".
        // shortcut: a literal "%41"-style escape typed in the box is decoded once, rare in searches.
        #[route("/search?:..q")]
        Search { q: String },
        #[route("/more")]
        More {},
        /// `tab`: playlists | liked | history | local
        #[route("/library/:tab")]
        Library { tab: String },
        #[route("/playlist/:id")]
        Playlist { id: String },
        #[route("/smart/:id")]
        SmartPlaylist { id: String },
        #[route("/duplicates")]
        DuplicatesPage {},
        #[route("/album/:id")]
        Album { id: String },
        #[route("/artist/:id")]
        Artist { id: String },
        /// `section`: general | playback | lyrics | storage | privacy | shortcuts | about
        #[route("/settings/:section")]
        Settings { section: String },
        #[route("/stats")]
        Stats {},
        #[route("/radio")]
        RadioPage {},
        #[route("/podcasts")]
        PodcastsPage {},
}

impl Route {
    /// Build a `Route::Search` that preserves literal `%XX` sequences across Dioxus's
    /// query-string serializer/parser (which otherwise decodes `%41` into `A`).
    pub fn search_route(raw: &str) -> Self {
        Self::Search {
            q: raw.replace('%', "%25"),
        }
    }

    /// Detail pages show a "← Geri" button and respond to Esc.
    pub fn is_detail(&self) -> bool {
        matches!(
            self,
            Route::Playlist { .. }
                | Route::SmartPlaylist { .. }
                | Route::DuplicatesPage {}
                | Route::Album { .. }
                | Route::Artist { .. }
        )
    }

    /// Mobile header Back arrow is suppressed on detail-hero routes (`Album`, `Artist`,
    /// `Playlist`, `SmartPlaylist`) so the global header stays aligned with Home and only the
    /// single in-page Back button is shown (P78-04, R7.4B).
    pub fn shows_mobile_header_back(&self) -> bool {
        self.is_detail()
            && !matches!(
                self,
                Route::Album { .. }
                    | Route::Artist { .. }
                    | Route::Playlist { .. }
                    | Route::SmartPlaylist { .. }
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detail_routes() {
        assert!(Route::Playlist { id: "a".into() }.is_detail());
        assert!(!Route::Home {}.is_detail());
        assert!(!Route::Search { q: String::new() }.is_detail());
    }

    #[test]
    fn detail_hero_routes_suppress_duplicate_mobile_header_back() {
        assert!(!Route::Album { id: "MPRE1".into() }.shows_mobile_header_back());
        assert!(!Route::Artist { id: "UC1".into() }.shows_mobile_header_back());
        assert!(!Route::Playlist { id: "pl1".into() }.shows_mobile_header_back());
        assert!(!Route::SmartPlaylist { id: "sp1".into() }.shows_mobile_header_back());
        // DuplicatesPage remains unchanged (no DetailHero).
        assert!(Route::DuplicatesPage {}.shows_mobile_header_back());
        assert!(!Route::Home {}.shows_mobile_header_back());
    }

    #[test]
    fn paths_parse() {
        let r: Route = "/library/liked".parse().expect("route");
        assert_eq!(
            r,
            Route::Library {
                tab: "liked".into()
            }
        );
        let r: Route = "/search?abc".parse().expect("route");
        assert_eq!(r, Route::Search { q: "abc".into() });
    }

    #[test]
    fn search_text_round_trips() {
        for q in [
            "R&B",
            "R&B %41",
            "%25",
            "%2F",
            "a=b%c",
            "50% off",
            "a+b",
            "ç ğ ü",
            "🎵 Hello",
            "",
            "a?b#c",
        ] {
            let route = Route::search_route(q);
            let back: Route = route.to_string().parse().expect("route");
            assert_eq!(back, Route::Search { q: q.into() }, "{q:?}");
        }
    }
}
