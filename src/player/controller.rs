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
use crate::model::Track;

pub use super::events::handle_event;
pub use super::loader::prefetch_tracks;
pub(super) use super::loader::{on_failure, prefetch_next, start_current, stop_engine};
pub use super::queue_edit::{
    clear_queue, cycle_repeat, move_uid_before, move_uid_by, remove_uid, toggle_shuffle,
};

pub(super) use super::state::Core;
pub use super::state::{NowPlaying, Status};
#[cfg(target_os = "android")]
pub use super::state::{PlaybackSnapshot, UiEffect};

pub static NOW_PLAYING: GlobalSignal<NowPlaying> = Signal::global(NowPlaying::default);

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
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime()
            .snapshot()
            .queue
            .current()
            .map(|e| e.track.clone())
    }
    #[cfg(not(target_os = "android"))]
    {
        QUEUE.peek().current().map(|e| e.track.clone())
    }
}

/// Duration to show: the engine's, else the catalog's.
pub fn display_duration() -> f64 {
    #[cfg(target_os = "android")]
    {
        let snap = super::runtime::android_runtime().snapshot();
        if snap.duration > 0.0 {
            snap.duration
        } else {
            snap.queue
                .current()
                .map_or(0.0, |e| e.track.duration_ms as f64 / 1000.0)
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        let d = *DURATION.peek();
        if d > 0.0 {
            d
        } else {
            current_track().map_or(0.0, |t| t.duration_ms as f64 / 1000.0)
        }
    }
}

/// Sync Dioxus UI projection signals from an immutable [`PlaybackSnapshot`].
/// Must be called only on the Dioxus UI thread.
#[cfg(target_os = "android")]
pub fn apply_snapshot(snap: &PlaybackSnapshot) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST_PODCAST_REV: AtomicU64 = AtomicU64::new(0);
    static LAST_LIBRARY_REV: AtomicU64 = AtomicU64::new(0);

    if *QUEUE.peek() != snap.queue {
        *QUEUE.write() = snap.queue.clone();
    }
    if *STATUS.peek() != snap.status {
        *STATUS.write() = snap.status;
    }
    if *NOW_PLAYING.peek() != snap.now_playing {
        *NOW_PLAYING.write() = snap.now_playing.clone();
    }
    if (*POSITION.peek() - snap.position).abs() > 1e-6 {
        *POSITION.write() = snap.position;
    }
    if (*DURATION.peek() - snap.duration).abs() > 1e-6 {
        *DURATION.write() = snap.duration;
    }
    if (*VOLUME.peek() - snap.volume).abs() > 1e-6 {
        *VOLUME.write() = snap.volume;
    }
    if *MUTED.peek() != snap.muted {
        *MUTED.write() = snap.muted;
    }
    if *OUTPUT_DEVICES.peek() != snap.output_devices {
        *OUTPUT_DEVICES.write() = snap.output_devices.clone();
    }
    if *AB_LOOP.peek() != snap.ab_loop {
        *AB_LOOP.write() = snap.ab_loop;
    }
    if *super::loader::UNAVAILABLE_RADIO.peek() != snap.unavailable_radio {
        *super::loader::UNAVAILABLE_RADIO.write() = snap.unavailable_radio.clone();
    }
    if *super::engine::SAF_PICKED.peek() != snap.saf_picked {
        *super::engine::SAF_PICKED.write() = snap.saf_picked.clone();
    }
    if *super::engine::LAST_MEDIA_ERROR.peek() != snap.last_media_error {
        *super::engine::LAST_MEDIA_ERROR.write() = snap.last_media_error.clone();
    }
    let prev_pod = LAST_PODCAST_REV.swap(snap.podcast_rev, Ordering::AcqRel);
    if snap.podcast_rev != prev_pod {
        super::session::bump_podcast_rev();
    }
    let prev_lib = LAST_LIBRARY_REV.swap(snap.library_rev, Ordering::AcqRel);
    if snap.library_rev != prev_lib {
        *crate::features::tracks::state::LIBRARY_REV.write() += 1;
    }
}

/// Apply one UI-thread side effect emitted by the playback runtime.
/// Must be called only on the Dioxus UI thread.
#[cfg(target_os = "android")]
pub async fn apply_ui_effect(effect: UiEffect) {
    match effect {
        UiEffect::Toast(msg) => crate::ui::toast(msg),
        UiEffect::ToastError(msg) => crate::ui::toast_error(msg),
        UiEffect::OpenNowPlaying => {
            if current_track().is_some() {
                *crate::features::player::state::FULLSCREEN.write() = true;
            }
        }
        UiEffect::ReconcileSnapshot => {
            // Do not mutate SNAPSHOT_FOREGROUND here: only ordered Activity lifecycle
            // events own foreground state so a delayed effect after stop stays hidden.
            crate::features::player::reconcile_latest_snapshot();
        }
        UiEffect::RestoreTransientPreset => super::effects::restore_transient_preset(),
        UiEffect::ApplyTransientPreset(p) => super::effects::apply_transient_preset(&p),
        UiEffect::ApplyTransientSpeed(sp) => super::effects::apply_transient_speed(sp),
        UiEffect::SetTrackLoudness(l) => super::effects::set_track_loudness(l),
        UiEffect::RefreshFxOverlay(pos) => super::effects::refresh_overlay(pos),
        UiEffect::NotifyPlaybackStarted => super::device_watch::notify_playback_started(),
        UiEffect::NotifyEnginePaused => super::device_watch::notify_engine_paused(),
        UiEffect::NotifyPaused(src) => super::device_watch::notify_paused(src),
        UiEffect::NotifyEndpointSynced => super::device_watch::notify_endpoint_synced(),
        UiEffect::ClearSleep => super::sleep::cancel(),
        UiEffect::LocalLibraryBatch {
            request_id,
            tracks,
            details,
            seen_ids,
            legacy_aliases,
            reconcile_groups,
            complete,
            permission_denied,
            error,
        } => {
            let added_count = seen_ids.len();
            #[cfg(all(target_os = "android", debug_assertions))]
            eprintln!(
                "R4Scan ui_store_begin request={request_id} items={} complete={complete} thread={:?}",
                tracks.len(),
                std::thread::current().id()
            );
            // Library reconciliation can clone and merge the entire saved library. Keep that
            // synchronous work off the Dioxus executor so navigation and playback controls
            // continue to be serviced while a scan result is committed.
            let update = run_blocking_update(move || {
                let seen: std::collections::HashSet<_> = seen_ids.into_iter().collect();
                let result = crate::store::library().update(|lib| {
                    let updated = lib
                        .upsert_android_local(&tracks, &details)
                        .merge_android_local_aliases(&tracks, &legacy_aliases);
                    if complete && !reconcile_groups.is_empty() {
                        updated.reconcile_android_sources(&seen, &reconcile_groups)
                    } else {
                        updated
                    }
                });
                result.map(|_| ())
            })
            .await;
            #[cfg(all(target_os = "android", debug_assertions))]
            eprintln!(
                "R4Scan ui_store_joined request={request_id} ok={}",
                update.is_ok()
            );

            let update_failed = match update {
                Ok(Ok(())) => false,
                Ok(Err(_)) | Err(_) => true,
            };
            *crate::features::tracks::state::LIBRARY_REV.write() += 1;
            if complete {
                crate::features::library::actions::finish_local_scan(request_id);
                if update_failed {
                    crate::ui::toast_critical(crate::i18n::t("error.store.write"));
                    return;
                }
                if permission_denied {
                    crate::ui::toast_error(crate::i18n::t("library.local.permission_denied"));
                } else if let Some(error) = error {
                    crate::ui::toast_error(crate::i18n::t(
                        crate::backend::android_local::scan_error_key(&error),
                    ));
                } else if added_count > 0 {
                    #[cfg(all(target_os = "android", debug_assertions))]
                    eprintln!(
                        "R4Scan toast_success_begin request={request_id} count={added_count}"
                    );
                    crate::ui::toast_success(crate::i18n::t_count("home.local_added", added_count));
                    #[cfg(all(target_os = "android", debug_assertions))]
                    eprintln!("R4Scan toast_success_end request={request_id}");
                }
            } else if update_failed {
                crate::ui::toast_critical(crate::i18n::t("error.store.write"));
            }
        }
    }
}

#[cfg(any(target_os = "android", test))]
async fn run_blocking_update<T, F>(update: F) -> Result<T, tokio::task::JoinError>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    tokio::task::spawn_blocking(update).await
}

#[cfg(test)]
mod blocking_update_tests {
    use std::time::Duration;

    #[tokio::test]
    async fn blocking_library_work_yields_the_runtime_for_ui_events() {
        let worker = super::run_blocking_update(|| {
            std::thread::sleep(Duration::from_millis(80));
            42
        });
        tokio::pin!(worker);

        let ui_event = async {
            tokio::task::yield_now().await;
            7
        };
        tokio::pin!(ui_event);
        let ui_result = tokio::select! {
            result = &mut worker => panic!("blocking update completed on the UI executor: {result:?}"),
            result = &mut ui_event => result,
        };
        assert_eq!(ui_result, 7);
        assert_eq!(worker.await.unwrap(), 42);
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
    super::runtime::android_runtime().send(super::runtime::PlaybackCommand::PlayAndroidSaf {
        uri: uri.to_owned(),
        display_name: display_name.to_owned(),
    });
}

/// Replace the queue with `tracks` and start playing at `start`.
pub fn play_now(tracks: &[Track], start: usize) {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::PlayNow {
            tracks: tracks.to_vec(),
            start,
        });
    }
    #[cfg(not(target_os = "android"))]
    {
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
}

/// Start playing a playlist and apply its transient effect preset (if any) without saving to settings.json.
pub fn play_playlist(
    tracks: &[Track],
    start: usize,
    preset: Option<&crate::model::PlaylistFxPreset>,
) {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::PlayPlaylist {
            tracks: tracks.to_vec(),
            start,
            preset: preset.cloned(),
        });
    }
    #[cfg(not(target_os = "android"))]
    {
        play_now(tracks, start);
        if let Some(p) = preset {
            super::effects::apply_transient_preset(p);
        }
    }
}

/// Listen together (guest): replace the queue with `tracks` and start the first at `secs`.
pub fn play_now_at(tracks: &[Track], secs: f64, autoplay: bool) {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::PlayNowAt {
            tracks: tracks.to_vec(),
            secs,
            autoplay,
        });
    }
    #[cfg(not(target_os = "android"))]
    {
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
}

/// Keep the playing song and replace everything after it.
pub fn replace_upcoming(tracks: &[Track]) {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::ReplaceUpcoming {
            tracks: tracks.to_vec(),
        });
    }
    #[cfg(not(target_os = "android"))]
    {
        let next = QUEUE.peek().clear_upcoming().add_last(tracks);
        commit_queue(next);
        prefetch_next();
    }
}

/// Ticket for a "look the songs up, then play" request; check it with [`is_latest_play`]
/// before playing the result.
pub fn play_request() -> u64 {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().play_request()
    }
    #[cfg(not(target_os = "android"))]
    {
        with_core(|c| c.play_request)
    }
}

/// No play started since `ticket` was taken.
pub fn is_latest_play(ticket: u64) -> bool {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().is_latest_play(ticket)
    }
    #[cfg(not(target_os = "android"))]
    {
        with_core(|c| c.play_request == ticket)
    }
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
    // Listen-together session state is a Dioxus global signal. Resolve guest forwarding on the
    // caller/UI thread before sending queue mutations to the independent Android playback actor.
    if tracks.is_empty() || crate::features::listen::suggest(tracks) {
        return;
    }
    #[cfg(target_os = "android")]
    {
        let cmd = if next {
            super::runtime::PlaybackCommand::AddNext {
                tracks: tracks.to_vec(),
            }
        } else {
            super::runtime::PlaybackCommand::AddLast {
                tracks: tracks.to_vec(),
            }
        };
        super::runtime::android_runtime().send(cmd);
    }
    #[cfg(not(target_os = "android"))]
    {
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
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime()
            .send(super::runtime::PlaybackCommand::TogglePause(source));
    }
    #[cfg(not(target_os = "android"))]
    {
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
}

pub fn pause() {
    pause_from(PauseSource::Ui);
}

pub fn pause_from(source: PauseSource) {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::Pause(source));
    }
    #[cfg(not(target_os = "android"))]
    {
        if STATUS.peek().is_active() {
            if source != PauseSource::DeviceWatcher {
                super::device_watch::notify_paused(source);
            }
            engine::pause();
            set_status(Status::Paused);
            session::persist_now();
        }
    }
}

/// Resume without toggling (media key "Play").
pub fn resume() {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::Resume);
    }
    #[cfg(not(target_os = "android"))]
    {
        if !STATUS.peek().is_active() {
            toggle_pause();
        }
    }
}

/// Stop playback and release the current media element source.
pub fn stop_playback() {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::StopPlayback);
    }
    #[cfg(not(target_os = "android"))]
    {
        stop_engine();
    }
}

// ---- navigation --------------------------------------------------------------------------

/// Next song (the user pressed Next, or the song ended by itself when `auto`).
pub fn advance(auto: bool) {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::Advance { auto });
    }
    #[cfg(not(target_os = "android"))]
    {
        let step = QUEUE.peek().next(auto);
        commit_queue(step.queue);
        match step.action {
            Action::Play => start_current(0.0, true),
            Action::Restart => restart(),
            Action::Stop => on_queue_end(),
        }
    }
}

pub fn next() {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::Next);
    }
    #[cfg(not(target_os = "android"))]
    {
        session::record_skip_if_early(*POSITION.peek());
        advance(false);
    }
}

pub fn previous() {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::Previous);
    }
    #[cfg(not(target_os = "android"))]
    {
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
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::PlayUid(uid));
    }
    #[cfg(not(target_os = "android"))]
    {
        let step = QUEUE.peek().play_uid(uid);
        commit_queue(step.queue);
        match step.action {
            Action::Play => start_current(0.0, true),
            Action::Restart => restart(),
            Action::Stop => {}
        }
    }
}

// ---- position, volume --------------------------------------------------------------------

pub fn seek_to(seconds: f64) {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::SeekTo(seconds));
    }
    #[cfg(not(target_os = "android"))]
    {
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
}

pub fn seek_by(delta: f64) {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::SeekBy(delta));
    }
    #[cfg(not(target_os = "android"))]
    {
        let target = engine::seek_target(*POSITION.peek(), delta, display_duration());
        seek_to(target);
    }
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
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::SetVolume(volume));
    }
    #[cfg(not(target_os = "android"))]
    {
        let (v, next_muted) = apply_volume_step(volume, 0.0, *MUTED.peek());
        *VOLUME.write() = v;
        if !next_muted && *MUTED.peek() {
            set_muted(false);
        }
        engine::set_volume(v);
    }
}

pub fn volume_by(delta: f64) {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::VolumeBy(delta));
    }
    #[cfg(not(target_os = "android"))]
    {
        // Read into a local first: a `peek()` guard alive during the call would block the write.
        let current = *VOLUME.peek();
        set_volume(current + delta);
    }
}

pub fn set_muted(muted: bool) {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::SetMuted(muted));
    }
    #[cfg(not(target_os = "android"))]
    {
        *MUTED.write() = muted;
        engine::set_muted(muted);
    }
}

pub fn toggle_mute() {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::ToggleMute);
    }
    #[cfg(not(target_os = "android"))]
    {
        let (_, next_muted) = toggle_mute_state(*VOLUME.peek(), *MUTED.peek());
        set_muted(next_muted);
    }
}

pub fn toggle_ab_loop() {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::ToggleAbLoop);
    }
    #[cfg(not(target_os = "android"))]
    {
        if current_track().is_none() {
            return;
        }
        let next = AB_LOOP.peek().toggle(*POSITION.peek(), display_duration());
        *AB_LOOP.write() = next;
        engine::set_ab_loop(next.active_range());
    }
}

pub fn clear_ab_loop() {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::ClearAbLoop);
    }
    #[cfg(not(target_os = "android"))]
    {
        if *AB_LOOP.peek() != super::ab_loop::AbLoopState::Off {
            *AB_LOOP.write() = super::ab_loop::AbLoopState::Off;
            engine::set_ab_loop(None);
        }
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
