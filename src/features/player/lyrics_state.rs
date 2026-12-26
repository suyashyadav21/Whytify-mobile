//! Fetching lyrics. Nothing is requested unless the user opted in, and only when a lyrics view
//! is on screen (views call [`request`] when they mount or the song changes).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;

use crate::backend::api;
use crate::backend::lyrics::LyricsQuery;
use crate::backend::Coded;
use crate::model::{Id, Lyrics, Track};
use crate::store::{self, SettingsChange};

#[derive(Clone, Debug, PartialEq)]
pub enum LyricsView {
    Idle,
    /// The opt-in is off: nothing was sent anywhere.
    Disabled,
    Loading,
    Ready(Arc<Lyrics>),
    NotFound,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct LyricsEntry {
    pub track_id: Option<Id>,
    pub view: LyricsView,
}

pub static LYRICS: GlobalSignal<LyricsEntry> = Signal::global(|| LyricsEntry {
    track_id: None,
    view: LyricsView::Idle,
});
/// Bumped when the opt-in changes so views re-read the setting.
pub static LYRICS_SETTING_REV: GlobalSignal<u64> = Signal::global(|| 0);

pub fn lyrics_enabled() -> bool {
    let _ = *LYRICS_SETTING_REV.read();
    store::settings().get().lyrics_enabled
}

/// Monotonic ticket invalidating stale lyrics / translation completions (U04).
static ACTIVE_LYRICS_REQ: AtomicU64 = AtomicU64::new(0);
static ACTIVE_TRANS_REQ: AtomicU64 = AtomicU64::new(0);

fn should_publish_lyrics(
    active_req: u64,
    req_id: u64,
    current_id: Option<&Id>,
    track_id: &Id,
    allow_without_opt_in: bool,
    enabled: bool,
) -> bool {
    active_req == req_id && current_id == Some(track_id) && (allow_without_opt_in || enabled)
}

fn set_if_current(req_id: u64, track_id: &Id, view: LyricsView, allow_without_opt_in: bool) {
    let active = ACTIVE_LYRICS_REQ.load(Ordering::SeqCst);
    let enabled = store::settings().get().lyrics_enabled;
    let current = LYRICS.peek().track_id.clone();
    if should_publish_lyrics(
        active,
        req_id,
        current.as_ref(),
        track_id,
        allow_without_opt_in,
        enabled,
    ) {
        LYRICS.write().view = view;
    }
}

/// The id when the track streams from YouTube (not a local file or a SoundCloud song).
fn youtube_id(track: &Track) -> Option<&str> {
    let id = track.id.as_str();
    (crate::backend::media::video_key(id) && !id.starts_with("sc-")).then_some(id)
}

/// Whether a lookup is worth making for this track (local files without artist are skipped so
/// file names are never sent anywhere).
fn lookup_allowed(track: &Track) -> bool {
    !(track.is_local() && track.artists.is_empty())
}

/// Make sure lyrics for `track` are loaded (or loading). `force` retries after a failure.
pub fn request(track: &Track, force: bool) {
    let enabled = store::settings().get().lyrics_enabled;
    let current = LYRICS.peek().clone();
    let same = current.track_id.as_ref() == Some(&track.id);
    let settled = match current.view {
        LyricsView::Loading | LyricsView::Ready(_) | LyricsView::NotFound => enabled,
        LyricsView::Disabled => !enabled,
        LyricsView::Failed(_) => !force,
        LyricsView::Idle => false,
    };
    if same && settled {
        return;
    }
    let view = if track.is_local() {
        // A `.lrc` next to the file is read from disk whatever the online setting says.
        LyricsView::Loading
    } else if !enabled {
        LyricsView::Disabled
    } else if !lookup_allowed(track) {
        LyricsView::NotFound
    } else {
        LyricsView::Loading
    };
    let req_id = ACTIVE_LYRICS_REQ.fetch_add(1, Ordering::SeqCst) + 1;
    let fetch = view == LyricsView::Loading;
    *LYRICS.write() = LyricsEntry {
        track_id: Some(track.id.clone()),
        view,
    };
    if fetch {
        spawn_forever(fetch_task(track.clone(), req_id));
    }
}

async fn fetch_task(track: Track, req_id: u64) {
    if track.is_local() {
        if let Ok(Some(l)) = api::local_lyrics(&track.id).await {
            set_if_current(req_id, &track.id, LyricsView::Ready(Arc::new(l)), true);
            return;
        }
        if !store::settings().get().lyrics_enabled {
            set_if_current(req_id, &track.id, LyricsView::Disabled, true);
            return;
        }
        if !lookup_allowed(&track) {
            set_if_current(req_id, &track.id, LyricsView::NotFound, true);
            return;
        }
    }
    if ACTIVE_LYRICS_REQ.load(Ordering::SeqCst) != req_id || !store::settings().get().lyrics_enabled
    {
        return;
    }
    let (artist, album, duration) = query_parts(&track);
    let query = LyricsQuery {
        title: &track.title,
        artist: &artist,
        album: album.as_deref(),
        duration_secs: duration,
        video_id: youtube_id(&track),
    };
    let view = match api::lyrics(true, &query).await {
        Ok(Some(l)) if !l.is_empty() => LyricsView::Ready(Arc::new(l)),
        Ok(_) => LyricsView::NotFound,
        Err(e) => LyricsView::Failed(e.user_message()),
    };
    set_if_current(req_id, &track.id, view, false);
}

/// Artist label, album and duration (s) of a lookup, owned so a query can borrow them.
fn query_parts(track: &Track) -> (String, Option<String>, Option<f64>) {
    let album = track.album.as_ref().map(|a| a.title.to_string());
    let duration = (track.duration_ms > 0).then(|| track.duration_ms as f64 / 1000.0);
    (track.artists_label(), album, duration)
}

/// The "Translate" toggle of the lyrics pane (off at every start).
pub static TRANSLATE: GlobalSignal<bool> = Signal::global(|| false);
/// Translated lines of one song: (track, language, lines). Empty lines while it loads.
type Translation = (Id, &'static str, Arc<Vec<String>>);
static TRANSLATION: GlobalSignal<Option<Translation>> = Signal::global(|| None);

/// The translation of `track_id` in the UI language, when ready and matching `lines` lines.
pub fn translation_for(track_id: &Id, lines: usize) -> Option<Arc<Vec<String>>> {
    if !*TRANSLATE.read() {
        return None;
    }
    let lang = crate::i18n::language().code();
    match TRANSLATION.read().as_ref() {
        Some((id, l, t)) if id == track_id && *l == lang && t.len() == lines => Some(t.clone()),
        _ => None,
    }
}

/// Whether the translation slot holds (or is loading) `track_id` in `lang`.
fn pending_or_done(track_id: &Id, lang: &str) -> bool {
    TRANSLATION
        .peek()
        .as_ref()
        .is_some_and(|(id, l, _)| id == track_id && *l == lang)
}

/// Translate `lines` of `track` into the UI language (once per song and language).
pub fn request_translation(track: &Track, lines: Vec<String>) {
    let lang = crate::i18n::language().code();
    if pending_or_done(&track.id, lang) {
        return;
    }
    let req_id = ACTIVE_TRANS_REQ.fetch_add(1, Ordering::SeqCst) + 1;
    *TRANSLATION.write() = Some((track.id.clone(), lang, Arc::new(vec![])));
    let track = track.clone();
    spawn_forever(async move {
        let (artist, album, duration) = query_parts(&track);
        let query = LyricsQuery {
            title: &track.title,
            artist: &artist,
            album: album.as_deref(),
            duration_secs: duration,
            video_id: youtube_id(&track),
        };
        let res = api::translate_lyrics(&query, lines, lang).await;
        if ACTIVE_TRANS_REQ.load(Ordering::SeqCst) != req_id
            || !*TRANSLATE.peek()
            || !pending_or_done(&track.id, lang)
        {
            return;
        }
        match res {
            Ok(t) => {
                *TRANSLATION.write() = Some((track.id.clone(), lang, Arc::new(t)));
            }
            Err(_) => {
                *TRANSLATION.write() = None;
                *TRANSLATE.write() = false;
                crate::ui::toast_error(crate::i18n::t("lyrics.translate.failed"));
            }
        }
    });
}

/// The user pressed "Etkinleştir": flip the setting and look the lyrics up.
pub fn enable(track: Option<&Track>) {
    let result = store::settings().update(|s| s.apply(SettingsChange::LyricsEnabled(true)));
    if result.is_err() {
        crate::ui::toast_error(crate::i18n::t("error.store.write"));
    }
    *LYRICS_SETTING_REV.write() += 1;
    if let Some(track) = track {
        request(track, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn u04_stale_or_disabled_lyrics_completion_is_rejected() {
        let id_a = Id::from("track-a");
        let id_b = Id::from("track-b");

        // Valid active completion publishes.
        assert!(should_publish_lyrics(5, 5, Some(&id_a), &id_a, false, true));
        // Same track, user disabled lyrics mid-flight -> rejected.
        assert!(!should_publish_lyrics(
            5,
            5,
            Some(&id_a),
            &id_a,
            false,
            false
        ));
        // Offline local `.lrc` still publishes even when online lyrics are disabled.
        assert!(should_publish_lyrics(5, 5, Some(&id_a), &id_a, true, false));
        // A -> B -> A stale ticket from first A -> rejected.
        assert!(!should_publish_lyrics(
            7,
            5,
            Some(&id_a),
            &id_a,
            false,
            true
        ));
        // Switched to track B -> rejected.
        assert!(!should_publish_lyrics(
            5,
            5,
            Some(&id_b),
            &id_a,
            false,
            true
        ));
    }
}
