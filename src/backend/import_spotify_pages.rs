//! Spotify lists longer than the embed page: the rest is read from the web player's GraphQL
//! endpoint (`pathfinder`) with the anonymous token the embed page carries. The public Web API
//! (`api.spotify.com/v1`) answers that token with 429 "QUOTA_EXCEEDED", so it is not used.
use super::{capped, SpotifyPlaylist, SpotifyTrack, MAX_TRACKS};
use serde_json::{json, Value};

pub(super) const PATHFINDER: &str = "https://api-partner.spotify.com";
/// Persisted query id of `fetchPlaylist` in Spotify's web player. When Spotify retires it the
/// request fails and the import keeps the first 100 tracks with the usual warning.
const FETCH_PLAYLIST_HASH: &str =
    "19ff1327c29e99c208c86d7a9d8f1929cfdf3d3202a0ff4253c821f1901aa94d";
const PAGE: usize = 100;
const RETRY_BACKOFFS_MS: [u64; 2] = [200, 500];

/// The anonymous access token of the embed page's `__NEXT_DATA__` (token characters only).
pub(super) fn embed_token(html: &str) -> Option<String> {
    const KEY: &str = "\"accessToken\":\"";
    let from = html.find(KEY)? + KEY.len();
    let token = &html[from..from + html[from..].find('"')?];
    let ok = (20..=512).contains(&token.len())
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    ok.then(|| token.to_owned())
}

/// Tracks of one `fetchPlaylist` page and the list's total length.
pub(super) fn parse_page(v: &Value) -> Option<(Vec<SpotifyTrack>, usize)> {
    let content = &v["data"]["playlistV2"]["content"];
    let total = usize::try_from(content["totalCount"].as_u64()?).ok()?;
    let tracks = content["items"]
        .as_array()?
        .iter()
        .filter_map(|item| {
            let t = &item["itemV2"]["data"];
            let title = t["name"].as_str()?.trim();
            let artists: Vec<&str> = t["artists"]["items"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x["profile"]["name"].as_str())
                        .collect()
                })
                .unwrap_or_default();
            (!title.is_empty()).then(|| SpotifyTrack {
                title: capped(title),
                artists: capped(&artists.join(", ")),
                duration_ms: t["trackDuration"]["totalMilliseconds"]
                    .as_u64()
                    .unwrap_or(0),
            })
        })
        .collect();
    Some((tracks, total))
}

async fn fetch_page(
    client: &reqwest::Client,
    base: &str,
    token: &str,
    id: &str,
    offset: usize,
) -> Option<(Vec<SpotifyTrack>, usize)> {
    let variables =
        json!({ "uri": format!("spotify:playlist:{id}"), "offset": offset, "limit": PAGE });
    let extensions =
        json!({ "persistedQuery": { "version": 1, "sha256Hash": FETCH_PLAYLIST_HASH } });
    let response = match client
        .get(format!("{base}/pathfinder/v1/query"))
        .bearer_auth(token)
        .query(&[
            ("operationName", "fetchPlaylist".to_owned()),
            ("variables", variables.to_string()),
            ("extensions", extensions.to_string()),
        ])
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            #[cfg(debug_assertions)]
            eprintln!("import spotify pathfinder: request error at offset {offset}: {e}");
            let _ = e;
            return None;
        }
    };
    if !response.status().is_success() {
        #[cfg(debug_assertions)]
        eprintln!(
            "import spotify pathfinder: HTTP {} at offset {offset}",
            response.status()
        );
        return None;
    }
    let body = match super::read_capped(response, super::MAX_PAGE_BYTES).await {
        Ok(b) => b,
        Err(e) => {
            #[cfg(debug_assertions)]
            eprintln!("import spotify pathfinder: body read error at offset {offset}: {e}");
            let _ = e;
            return None;
        }
    };
    let parsed: Value = match serde_json::from_str(&body) {
        Ok(v) => v,
        Err(e) => {
            #[cfg(debug_assertions)]
            eprintln!("import spotify pathfinder: JSON error at offset {offset}: {e}");
            let _ = e;
            return None;
        }
    };
    let out = parse_page(&parsed);
    if out.is_none() {
        #[cfg(debug_assertions)]
        eprintln!("import spotify pathfinder: unexpected payload shape at offset {offset}");
    }
    out
}

async fn fetch_page_with_retry(
    client: &reqwest::Client,
    base: &str,
    token: &str,
    id: &str,
    offset: usize,
) -> Option<(Vec<SpotifyTrack>, usize)> {
    if let Some(page) = fetch_page(client, base, token, id, offset).await {
        return Some(page);
    }
    for delay_ms in RETRY_BACKOFFS_MS {
        tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
        if let Some(page) = fetch_page(client, base, token, id, offset).await {
            return Some(page);
        }
    }
    None
}

/// `list` (the embed page's first tracks) extended page by page up to [`MAX_TRACKS`]. A failed
/// page ends the reading; the list is then marked incomplete (`rest_failed: true`).
pub(super) async fn read_on(
    client: &reqwest::Client,
    base: &str,
    token: &str,
    id: &str,
    list: SpotifyPlaylist,
) -> SpotifyPlaylist {
    let mut tracks = list.tracks;
    let mut total = None;
    while tracks.len() < MAX_TRACKS {
        let Some((page, all)) = fetch_page_with_retry(client, base, token, id, tracks.len()).await
        else {
            break;
        };
        total = Some(all);
        if page.is_empty() {
            break;
        }
        tracks.extend(page);
        if tracks.len() >= all {
            break;
        }
    }
    tracks.truncate(MAX_TRACKS);
    let complete = total.is_some_and(|all| tracks.len() >= all);
    SpotifyPlaylist {
        tracks,
        complete,
        rest_failed: !complete,
        ..list
    }
}

#[cfg(all(test, private_tests))]
mod tests {
    include!("import_spotify_pages_tests.rs");
}

#[cfg(test)]
mod retry_tests {
    use super::*;
    use axum::{http::StatusCode, routing::get, Json, Router};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    fn dummy_tracks(count: usize, prefix: &str) -> Vec<SpotifyTrack> {
        (0..count)
            .map(|i| SpotifyTrack {
                title: format!("{prefix} {i}"),
                artists: "Artist".into(),
                duration_ms: 180_000,
            })
            .collect()
    }

    async fn mock_pathfinder(fail_count: usize) -> (String, Arc<AtomicUsize>) {
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_c = hits.clone();
        let app = Router::new().route(
            "/pathfinder/v1/query",
            get(move || {
                let hits = hits_c.clone();
                async move {
                    let n = hits.fetch_add(1, Ordering::SeqCst);
                    if n < fail_count {
                        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({})));
                    }
                    let items: Vec<Value> = (0..25)
                        .map(|i| {
                            json!({
                                "itemV2": {
                                    "data": {
                                        "name": format!("Extra {i}"),
                                        "artists": { "items": [{ "profile": { "name": "Artist" } }] },
                                        "trackDuration": { "totalMilliseconds": 180000 }
                                    }
                                }
                            })
                        })
                        .collect();
                    (
                        StatusCode::OK,
                        Json(json!({
                            "data": {
                                "playlistV2": {
                                    "content": {
                                        "totalCount": 125,
                                        "items": items
                                    }
                                }
                            }
                        })),
                    )
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}"), hits)
    }

    #[tokio::test]
    async fn pathfinder_retries_twice_and_recovers_full_playlist() {
        let (base, hits) = mock_pathfinder(2).await;
        let client = reqwest::Client::new();
        let initial = SpotifyPlaylist {
            name: "Big List".into(),
            tracks: dummy_tracks(100, "Track"),
            complete: false,
            rest_failed: false,
        };
        let out = read_on(&client, &base, "tok", "1234567890123456789012", initial).await;
        assert_eq!(hits.load(Ordering::SeqCst), 3);
        assert_eq!(out.tracks.len(), 125);
        assert!(out.complete);
        assert!(!out.rest_failed);
    }

    #[tokio::test]
    async fn pathfinder_marks_rest_failed_after_exhausting_retries() {
        let (base, hits) = mock_pathfinder(5).await;
        let client = reqwest::Client::new();
        let initial = SpotifyPlaylist {
            name: "Big List".into(),
            tracks: dummy_tracks(100, "Track"),
            complete: false,
            rest_failed: false,
        };
        let out = read_on(&client, &base, "tok", "1234567890123456789012", initial).await;
        assert_eq!(hits.load(Ordering::SeqCst), 3);
        assert_eq!(out.tracks.len(), 100);
        assert!(!out.complete);
        assert!(out.rest_failed);
    }
}
