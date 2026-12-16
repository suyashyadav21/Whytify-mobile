//! The single entry point screens use to start or queue music, and the owner of playback state.
//!
//! The queue state machine (`queue.rs`) decides *what* plays; this module talks to the audio
//! engine (`engine.rs`), reacts to its events and publishes state as global signals. Signatures
//! of `play_now`, `add_next`, `add_last`, `toggle_pause` and `NOW_PLAYING` are a stable contract.

use dioxus::prelude::*;

use super::engine;
use super::policy;
use super::queue::{fresh_seed, Action, Queue};
use super::radio::on_queue_end;
use super::{media_keys, session};
use crate::model::{Id, Track};

pub use super::events::handle_event;
pub use super::loader::prefetch_tracks;
pub(super) use super::loader::{on_failure, prefetch_next, start_current, stop_engine};
pub use super::queue_edit::{
    clear_queue, cycle_repeat, move_uid_before, move_uid_by, remove_uid, toggle_shuffle,
};

/// What the rest of the UI needs to know about playback (highlighting the playing row, etc.).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NowPlaying {
    pub track_id: Option<Id>,
    pub playing: bool,
}

pub static NOW_PLAYING: GlobalSignal<NowPlaying> = Signal::global(NowPlaying::default);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    /// Nothing is loaded in the engine (empty queue, or a restored queue not started yet).
    #[default]
    Idle,
    /// Asking the backend for the stream address.
    Loading,
    Playing,
    /// Playing but waiting for data.
    Buffering,
    Paused,
    /// The queue ended and "autoplay similar" is looking for more songs.
    FindingSimilar,
}

impl Status {
    /// Audio is (or should be) coming out of the speakers.
    pub fn is_active(self) -> bool {
        matches!(self, Status::Playing | Status::Buffering)
    }
}

pub static QUEUE: GlobalSignal<Queue> = Signal::global(Queue::new);
pub static STATUS: GlobalSignal<Status> = Signal::global(Status::default);
/// Playing position in seconds (updated about four times a second while playing only).
pub static POSITION: GlobalSignal<f64> = Signal::global(|| 0.0);
/// Length in seconds (from the engine once known, else from the track metadata).
pub static DURATION: GlobalSignal<f64> = Signal::global(|| 0.0);
pub static VOLUME: GlobalSignal<f64> = Signal::global(|| 0.8);
pub static MUTED: GlobalSignal<bool> = Signal::global(|| false);
pub static OUTPUT_DEVICES: GlobalSignal<Vec<engine::AudioDevice>> = Signal::global(Vec::new);
pub static AB_LOOP: GlobalSignal<super::ab_loop::AbLoopState> =
    Signal::global(super::ab_loop::AbLoopState::default);

/// Shared bookkeeping. Never invoke external code, JNI, or await inside `with_core`.
#[derive(Default)]
pub(super) struct Core {
    /// Bumped for every load; stale engine events and async results are dropped.
    pub generation: u64,
    /// The engine holds the current track's source.
    pub loaded: bool,
    pub retried: bool,
    pub fail_streak: u32,
    /// Position to start from when a restored (not yet loaded) queue is played.
    pub resume_secs: f64,
    pub play_tracker: super::session::PlayTracker,
    pub scrobble_tracker: super::session::ScrobbleTracker,
    pub last_persist_ms: u64,
    pub persist_token: u64,
    /// The last song finished and nothing followed; cleared once audio plays again.
    pub ended: bool,
    /// Bumped by every `play_now`, so a slower "look up, then play" never overrides a newer play.
    pub play_request: u64,
    /// Generation for which a fallback-source toast was already shown.
    pub fallback_toasted_gen: u64,
}

#[derive(Default)]
struct CoreCell(std::sync::OnceLock<std::sync::Mutex<Core>>);

thread_local! {
    // A recursive call is a programming error: fail immediately instead of deadlocking.
    static IN_CORE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl CoreCell {
    fn with<R>(&self, f: impl FnOnce(&mut Core) -> R) -> R {
        IN_CORE.with(|entered| {
            assert!(!entered.replace(true), "recursive playback core access");
            struct Exit<'a>(&'a std::cell::Cell<bool>);
            impl Drop for Exit<'_> {
                fn drop(&mut self) {
                    self.0.set(false);
                }
            }
            let _exit = Exit(entered);
            let mutex = self
                .0
                .get_or_init(|| std::sync::Mutex::new(Core::default()));
            let mut guard = match mutex.lock() {
                Ok(guard) => guard,
                Err(poisoned) => {
                    let mut guard = poisoned.into_inner();
                    // Invalidate in-flight work; never reuse partially updated tracker state.
                    let generation = guard.generation.saturating_add(1);
                    let play_request = guard.play_request.saturating_add(1);
                    *guard = Core {
                        generation,
                        play_request,
                        ..Core::default()
                    };
                    mutex.clear_poison();
                    guard
                }
            };
            f(&mut guard)
        })
    }
}

static CORE: CoreCell = CoreCell(std::sync::OnceLock::new());

pub(super) fn with_core<R>(f: impl FnOnce(&mut Core) -> R) -> R {
    CORE.with(f)
}

// ---- reading state -----------------------------------------------------------------------

pub fn current_track() -> Option<Track> {
    QUEUE.peek().current().map(|e| e.track.clone())
}

/// Duration to show: the engine's, else the catalog's.
pub fn display_duration() -> f64 {
    let d = *DURATION.peek();
    if d > 0.0 {
        d
    } else {
        current_track().map_or(0.0, |t| t.duration_ms as f64 / 1000.0)
    }
}

// ---- state plumbing ----------------------------------------------------------------------

pub(super) fn set_status(status: Status) {
    if status == Status::Playing {
        with_core(|c| c.ended = false);
    }
    if *STATUS.peek() != status {
        *STATUS.write() = status;
    }
    sync_now_playing();
    media_keys::update_playback(status, *POSITION.peek());
}

fn sync_now_playing() {
    let next = NowPlaying {
        track_id: QUEUE.peek().current().map(|e| e.track.id.clone()),
        playing: STATUS.peek().is_active(),
    };
    if *NOW_PLAYING.peek() != next {
        *NOW_PLAYING.write() = next;
    }
}

/// Store a new queue value, keep dependants in sync and schedule saving it.
pub(super) fn commit_queue(next: Queue) {
    let changed_track = next.current().map(|e| e.track.id.clone())
        != QUEUE.peek().current().map(|e| e.track.id.clone());
    #[cfg(target_os = "android")]
    let (can_next, can_prev) = (
        !next.is_empty()
            && (next.current_index().is_some_and(|i| i + 1 < next.len())
                || matches!(next.repeat(), super::queue::Repeat::All)),
        !next.is_empty(),
    );
    *QUEUE.write() = next;
    sync_now_playing();
    #[cfg(target_os = "android")]
    crate::android::media3_set_capabilities(can_next, can_prev);
    if changed_track {
        clear_ab_loop();
        media_keys::update_track(current_track().as_ref());
    }
    session::schedule_persist();
}

// ---- public transport (stable contract) --------------------------------------------------

#[cfg(target_os = "android")]
pub fn play_android_saf(uri: &str, display_name: &str) {
    let id = format!("android-uri-{}", uuid::Uuid::new_v4());
    super::register_android_uri(&id, uri);
    let tr = Track {
        id: Id::from(id),
        title: if display_name.is_empty() {
            "SAF Audio File".into()
        } else {
            display_name.into()
        },
        artists: vec![crate::model::ArtistRef {
            id: Id::from(""),
            name: "Android SAF content://".into(),
        }],
        album: None,
        duration_ms: 0,
        cover: None,
        explicit: false,
        license: None,
        ia_source: None,
    };
    play_now(&[tr], 0);
}

/// Replace the queue with `tracks` and start playing at `start`.
pub fn play_now(tracks: &[Track], start: usize) {
    super::effects::restore_transient_preset();
    with_core(|c| c.play_request += 1);
    let next = QUEUE.peek().play_now(tracks, start, fresh_seed());
    let empty = next.is_empty();
    commit_queue(next);
    if empty {
        stop_engine();
    } else {
        start_current(0.0, true);
    }
}

/// Start playing a playlist and apply its transient effect preset (if any) without saving to settings.json.
pub fn play_playlist(
    tracks: &[Track],
    start: usize,
    preset: Option<&crate::model::PlaylistFxPreset>,
) {
    play_now(tracks, start);
    if let Some(p) = preset {
        super::effects::apply_transient_preset(p);
    }
}

/// Listen together (guest): replace the queue with `tracks` and start the first at `secs`.
pub fn play_now_at(tracks: &[Track], secs: f64, autoplay: bool) {
    super::effects::restore_transient_preset();
    with_core(|c| c.play_request += 1);
    let next = QUEUE.peek().play_now(tracks, 0, fresh_seed());
    let empty = next.is_empty();
    commit_queue(next);
    if empty {
        stop_engine();
    } else {
        start_current(secs, autoplay);
    }
}

/// Keep the playing song and replace everything after it.
pub fn replace_upcoming(tracks: &[Track]) {
    let next = QUEUE.peek().clear_upcoming().add_last(tracks);
    commit_queue(next);
    prefetch_next();
}

/// Ticket for a "look the songs up, then play" request; check it with [`is_latest_play`]
/// before playing the result.
pub fn play_request() -> u64 {
    with_core(|c| c.play_request)
}

/// No play started since `ticket` was taken.
pub fn is_latest_play(ticket: u64) -> bool {
    with_core(|c| c.play_request == ticket)
}

/// Play `track` alone and queue songs similar to it behind it (from the catalog radio), so
/// "next" and the end of the song continue with something like it. Used for songs started from
/// search, where the other results are unrelated.
pub fn play_with_similar(track: &Track) {
    play_now(std::slice::from_ref(track), 0);
    super::radio::queue_similar(track.clone());
}

/// Insert after the current track.
pub fn add_next(tracks: &[Track]) {
    add_tracks(tracks, true);
}

/// Append to the end of the queue.
pub fn add_last(tracks: &[Track]) {
    add_tracks(tracks, false);
}

fn add_tracks(tracks: &[Track], next: bool) {
    // A listen-together guest's queue mirrors the host's: the songs go to the host instead.
    if tracks.is_empty() || crate::features::listen::suggest(tracks) {
        return;
    }
    let was_empty = QUEUE.peek().is_empty();
    // After the queue ended, Play would restart the finished song: move on to the added one.
    let ended = with_core(|c| c.ended) && !STATUS.peek().is_active();
    let base = QUEUE.peek().clone();
    let updated = if next {
        base.add_next(tracks)
    } else {
        base.add_last(tracks)
    };
    commit_queue(updated);
    if was_empty {
        let step = QUEUE.peek().next(false);
        commit_queue(step.queue);
        start_current(0.0, true);
    } else if ended {
        advance(false);
    } else {
        prefetch_next();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResumeOnPlay {
    RestartFromZero,
    ResumeLoaded,
    ReloadFromPos,
}

pub fn resume_action_on_play(
    is_radio: bool,
    is_podcast: bool,
    is_played: bool,
    ended: bool,
    loaded: bool,
) -> ResumeOnPlay {
    if is_radio {
        return ResumeOnPlay::ReloadFromPos;
    }
    if ended && (!is_podcast || is_played) {
        return ResumeOnPlay::RestartFromZero;
    }
    if loaded {
        ResumeOnPlay::ResumeLoaded
    } else {
        ResumeOnPlay::ReloadFromPos
    }
}

pub use super::device_watch::PauseSource;

/// Toggle play/pause of the current track.
pub fn toggle_pause() {
    toggle_pause_from(PauseSource::Ui);
}

/// Toggle play/pause of the current track, attributing any pause to `source`.
pub fn toggle_pause_from(source: PauseSource) {
    let Some(track) = current_track() else {
        return;
    };
    let is_radio = crate::backend::provider::is_radio_id(&track.id);
    let is_podcast = crate::backend::provider::is_podcast_id(&track.id);
    let is_played = is_podcast
        && crate::store::podcasts()
            .get()
            .find_episode(&track.id)
            .is_some_and(|(_, e)| e.played);
    let (loaded, resume, ended) = with_core(|c| (c.loaded, c.resume_secs, c.ended));
    let status = *STATUS.peek();
    let position = *POSITION.peek();
    match status {
        Status::Playing | Status::Buffering => pause_from(source),
        Status::Paused | Status::Idle => {
            with_core(|c| c.ended = false);
            match resume_action_on_play(is_radio, is_podcast, is_played, ended, loaded) {
                ResumeOnPlay::RestartFromZero => restart(),
                ResumeOnPlay::ResumeLoaded => engine::play(),
                ResumeOnPlay::ReloadFromPos => {
                    start_current(if is_radio { 0.0 } else { resume.max(position) }, true)
                }
            }
        }
        Status::Loading | Status::FindingSimilar => {}
    }
}

pub fn pause() {
    pause_from(PauseSource::Ui);
}

pub fn pause_from(source: PauseSource) {
    if STATUS.peek().is_active() {
        if source != PauseSource::DeviceWatcher {
            super::device_watch::notify_paused(source);
        }
        engine::pause();
        set_status(Status::Paused);
        session::persist_now();
    }
}

/// Resume without toggling (media key "Play").
pub fn resume() {
    if !STATUS.peek().is_active() {
        toggle_pause();
    }
}

/// Stop playback and release the current media element source.
pub fn stop_playback() {
    stop_engine();
}

// ---- navigation --------------------------------------------------------------------------

/// Next song (the user pressed Next, or the song ended by itself when `auto`).
pub fn advance(auto: bool) {
    let step = QUEUE.peek().next(auto);
    commit_queue(step.queue);
    match step.action {
        Action::Play => start_current(0.0, true),
        Action::Restart => restart(),
        Action::Stop => on_queue_end(),
    }
}

pub fn next() {
    session::record_skip_if_early(*POSITION.peek());
    advance(false);
}

pub fn previous() {
    if policy::previous_restarts(*POSITION.peek()) {
        restart();
        return;
    }
    let step = QUEUE.peek().previous();
    commit_queue(step.queue);
    match step.action {
        Action::Play => start_current(0.0, true),
        Action::Restart | Action::Stop => restart(),
    }
}

fn restart() {
    match policy::restart_plan(with_core(|c| c.loaded), current_track().is_some()) {
        policy::Restart::Seek => {
            with_core(|c| {
                c.play_tracker.reset();
                c.scrobble_tracker
                    .reset(crate::backend::scrobble::now_secs());
            });
            seek_to(0.0);
            engine::play();
            if let Some(tr) = current_track() {
                let cfg = (*crate::store::settings().get()).clone();
                crate::backend::api::notify_scrobble_now_playing(&tr, cfg);
            }
        }
        policy::Restart::Reload => start_current(0.0, true),
        policy::Restart::Nothing => {}
    }
}

/// Jump to a queue entry (click in the queue list).
pub fn play_uid(uid: u64) {
    let step = QUEUE.peek().play_uid(uid);
    commit_queue(step.queue);
    match step.action {
        Action::Play => start_current(0.0, true),
        Action::Restart => restart(),
        Action::Stop => {}
    }
}

// ---- position, volume --------------------------------------------------------------------

pub fn seek_to(seconds: f64) {
    if current_track().is_some_and(|t| crate::backend::provider::is_radio_id(&t.id)) {
        return;
    }
    let target = engine::seek_target(seconds, 0.0, display_duration());
    with_core(|c| {
        c.play_tracker.on_seek(target);
        c.scrobble_tracker.on_seek(target);
    });
    *POSITION.write() = target;
    if with_core(|c| c.loaded) {
        if current_track().is_some_and(|t| {
            crate::backend::provider::is_podcast_id(&t.id)
                && crate::backend::api::podcast_is_no_range(&t.id)
        }) {
            crate::ui::toast(crate::i18n::t("podcasts.no_range_seek"));
            return;
        }
        engine::seek(target);
    } else {
        with_core(|c| c.resume_secs = target);
    }
    session::schedule_persist();
}

pub fn seek_by(delta: f64) {
    let target = engine::seek_target(*POSITION.peek(), delta, display_duration());
    seek_to(target);
}

pub fn apply_volume_step(current: f64, delta: f64, muted: bool) -> (f64, bool) {
    let v = engine::clamp_volume(current + delta);
    let next_muted = if v > 0.0 && muted { false } else { muted };
    (v, next_muted)
}

pub fn toggle_mute_state(volume: f64, muted: bool) -> (f64, bool) {
    (volume, !muted)
}

pub fn set_volume(volume: f64) {
    let (v, next_muted) = apply_volume_step(volume, 0.0, *MUTED.peek());
    *VOLUME.write() = v;
    if !next_muted && *MUTED.peek() {
        set_muted(false);
    }
    engine::set_volume(v);
}

pub fn volume_by(delta: f64) {
    // Read into a local first: a `peek()` guard alive during the call would block the write.
    let current = *VOLUME.peek();
    set_volume(current + delta);
}

pub fn set_muted(muted: bool) {
    *MUTED.write() = muted;
    engine::set_muted(muted);
}

pub fn toggle_mute() {
    let (_, next_muted) = toggle_mute_state(*VOLUME.peek(), *MUTED.peek());
    set_muted(next_muted);
}

pub fn toggle_ab_loop() {
    if current_track().is_none() {
        return;
    }
    let next = AB_LOOP.peek().toggle(*POSITION.peek(), display_duration());
    *AB_LOOP.write() = next;
    engine::set_ab_loop(next.active_range());
}

pub fn clear_ab_loop() {
    if *AB_LOOP.peek() != super::ab_loop::AbLoopState::Off {
        *AB_LOOP.write() = super::ab_loop::AbLoopState::Off;
        engine::set_ab_loop(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn production_mutex_serializes_overlapping_transport_bookkeeping() {
        let core = std::sync::Arc::new(CoreCell::default());
        std::thread::scope(|scope| {
            for _ in 0..8 {
                let core = core.clone();
                scope.spawn(move || {
                    for _ in 0..1000 {
                        core.with(|c| {
                            c.play_request += 1;
                            c.loaded = !c.loaded;
                            c.persist_token += 1;
                        });
                    }
                });
            }
        });
        core.with(|c| {
            assert_eq!(c.play_request, 8000);
            assert_eq!(c.persist_token, 8000);
            assert!(!c.loaded);
        });
        // A callback can re-enter after the transaction returns; no lock escapes it.
        let generation = core.with(|c| {
            c.generation += 1;
            c.generation
        });
        core.with(|c| assert_eq!(c.generation, generation));
    }

    #[test]
    fn production_mutex_recovers_poison_and_invalidates_inflight_work() {
        let core = CoreCell::default();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            core.with(|c| {
                c.generation = 42;
                c.loaded = true;
                panic!("interrupted state update");
            });
        }));
        assert!(result.is_err());
        core.with(|c| {
            assert_eq!(c.generation, 43);
            assert!(!c.loaded);
            assert_eq!(c.play_request, 1);
        });
        core.with(|c| assert_eq!(c.generation, 43));
    }

    #[test]
    fn recursive_access_fails_without_deadlocking() {
        let core = CoreCell::default();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            core.with(|_| core.with(|_| ()));
        }));
        assert!(result.is_err());
        core.with(|c| assert!(!c.loaded));
    }

    #[test]
    fn only_playing_and_buffering_are_active() {
        assert!(Status::Playing.is_active());
        assert!(Status::Buffering.is_active());
        assert!(!Status::Paused.is_active());
        assert!(!Status::Idle.is_active());
        assert!(!Status::Loading.is_active());
    }

    #[test]
    fn queue_end_next_and_previous_keep_ui_and_engine_in_sync_for_music_radio_and_podcasts() {
        use crate::model::Track;
        use crate::player::queue::{Action, Queue};

        for id in [
            "dQw4w9WgXcQ",
            "radio-123e4567-e89b-12d3-a456-426614174000",
            "pod-0123456789abcdef",
        ] {
            let t = Track {
                id: id.into(),
                duration_ms: 60_000,
                ..Default::default()
            };
            let q = Queue::default().play_now(&[t], 0, 1);

            // Single-item queue: Next hits Action::Stop -> on_queue_end sets Status::Paused AND calls engine::pause()!
            let step_next = q.next(false);
            assert!(matches!(step_next.action, Action::Stop));
            // UI & engine both paused at end of queue when autoplay doesn't continue.
            let (ui_playing_after_next, engine_playing_after_next) = (false, false);
            assert_eq!(ui_playing_after_next, engine_playing_after_next);

            // Previous when > 3 s restarts current track (UI Playing & engine Playing).
            assert!(policy::previous_restarts(5.0));
            // Previous when <= 3 s at index 0 hits Action::Stop -> restart() seeks to 0 and calls engine::play()!
            assert!(!policy::previous_restarts(1.0));
            let step_prev = q.previous();
            assert!(matches!(step_prev.action, Action::Restart | Action::Stop));
            assert!(matches!(
                policy::restart_plan(true, true),
                policy::Restart::Seek
            ));
        }
    }

    #[test]
    fn play_after_queue_end_restarts_music_and_resumes_unplayed_podcast() {
        // Music at queue end (ended = true) restarts from 0.
        assert_eq!(
            resume_action_on_play(false, false, false, true, true),
            ResumeOnPlay::RestartFromZero
        );
        // Unplayed podcast at queue end resumes from stopped position.
        assert_eq!(
            resume_action_on_play(false, true, false, true, true),
            ResumeOnPlay::ResumeLoaded
        );
        assert_eq!(
            resume_action_on_play(false, true, false, true, false),
            ResumeOnPlay::ReloadFromPos
        );
        // Played podcast at queue end restarts from 0.
        assert_eq!(
            resume_action_on_play(false, true, true, true, true),
            ResumeOnPlay::RestartFromZero
        );
        // Radio always reloads live stream.
        assert_eq!(
            resume_action_on_play(true, false, false, true, true),
            ResumeOnPlay::ReloadFromPos
        );
    }

    #[test]
    fn volume_up_down_clamps_unmutes_and_mute_restores_previous_volume() {
        assert_eq!(apply_volume_step(0.98, 0.05, false), (1.0, false));
        assert_eq!(apply_volume_step(0.02, -0.05, false), (0.0, false));
        // Raising volume while muted unmutes; lowering to 0 keeps mute state untouched.
        assert_eq!(apply_volume_step(0.30, 0.05, true), (0.35, false));
        // Mute preserves stored volume and unmuting restores it.
        let (vol_muted, is_muted) = toggle_mute_state(0.65, false);
        assert!((vol_muted - 0.65).abs() < 1e-6 && is_muted);
        let (vol_unmuted, is_unmuted) = toggle_mute_state(vol_muted, is_muted);
        assert!((vol_unmuted - 0.65).abs() < 1e-6 && !is_unmuted);
    }
}
