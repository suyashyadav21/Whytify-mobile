//! Saving and restoring the play session: debounced queue snapshots, resume at start-up and the
//! play history entry. Everything is written through the library store.

use std::time::Duration;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;

use super::controller::{self, with_core, DURATION, POSITION, QUEUE};
use super::policy;
use super::queue::{fresh_seed, Queue};
use crate::features::tracks::state::update_library;
use crate::store::{self, library};

/// Write the queue and position to disk after a short quiet time (restarts the timer on each call).
pub fn schedule_persist() {
    let token = with_core(|c| {
        c.persist_token += 1;
        c.persist_token
    });
    spawn_forever(async move {
        tokio::time::sleep(Duration::from_millis(policy::PERSIST_DEBOUNCE_MS)).await;
        if with_core(|c| c.persist_token) == token {
            persist_now();
        }
    });
}

/// Write the queue and position right now.
pub fn persist_now() {
    with_core(|c| {
        c.persist_token += 1;
        c.last_persist_ms = library::now_ms();
    });
    let queue = QUEUE.peek();
    let snapshot = (!queue.is_empty()).then(|| {
        let duration_ms = queue.current().map_or(0, |e| e.track.duration_ms);
        queue.snapshot(policy::snapshot_position_ms(*POSITION.peek(), duration_ms))
    });
    drop(queue);
    update_library(|lib| lib.set_last_queue(snapshot));
}

/// Save the queue and write every store now. The window loop ends with `process::exit`, so
/// nothing runs after the window closes: call this before it does.
pub fn save_before_exit() {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().save_before_exit_blocking();
    }
    #[cfg(not(target_os = "android"))]
    {
        persist_now();
        store::flush_all();
    }
}

/// Called with every time update from the engine: saves the position now and then.
pub fn position_tick() {
    let now = library::now_ms();
    if policy::persist_due(now, with_core(|c| c.last_persist_ms)) {
        persist_now();
    }
}

/// A Next press this early in a song counts as a skip (if not already recorded as a play).
pub const SKIP_WITHIN_SECS: f64 = 12.0;
/// Real listening seconds required before a play is recorded (or half the track for short tracks).
pub const PLAY_THRESHOLD_SECS: f64 = 30.0;
/// Maximum real listening seconds required for a scrobble (half the track, capped at 4 minutes).
pub const SCROBBLE_MAX_SECS: f64 = 240.0;
pub const SCROBBLE_MIN_TRACK_SECS: f64 = 30.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrobbleTracker {
    pub listen_secs: f64,
    pub last_pos: Option<f64>,
    pub playing: bool,
    pub started_at: u64,
    pub scrobbled: bool,
}

impl ScrobbleTracker {
    pub fn reset(&mut self, started_at: u64) {
        *self = Self {
            started_at,
            ..Self::default()
        };
    }

    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
        if !playing {
            self.last_pos = None;
        }
    }

    pub fn on_seek(&mut self, new_pos: f64) {
        self.last_pos = self.playing.then_some(new_pos);
    }

    pub fn threshold_secs(duration_secs: f64) -> f64 {
        if duration_secs > 0.0 && duration_secs.is_finite() {
            (duration_secs * 0.5).min(SCROBBLE_MAX_SECS)
        } else {
            SCROBBLE_MAX_SECS
        }
    }

    /// Accumulate active playback time and return `Some(started_at)` once the scrobble threshold
    /// is reached for a track >= 30 s.
    pub fn on_tick(&mut self, pos: f64, duration_secs: f64) -> Option<u64> {
        if !self.playing || self.scrobbled || duration_secs < SCROBBLE_MIN_TRACK_SECS {
            return None;
        }
        if let Some(prev) = self.last_pos {
            let delta = pos - prev;
            if delta > 0.0 && delta <= 5.0 {
                self.listen_secs += delta;
            }
        }
        self.last_pos = Some(pos);
        if self.listen_secs >= Self::threshold_secs(duration_secs) {
            self.scrobbled = true;
            Some(self.started_at)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayTracker {
    pub listen_secs: f64,
    pub last_pos: Option<f64>,
    pub playing: bool,
    pub recorded_play: bool,
    pub recorded_skip: bool,
}

impl PlayTracker {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
        if !playing {
            self.last_pos = None;
        }
    }

    pub fn on_seek(&mut self, new_pos: f64) {
        self.last_pos = self.playing.then_some(new_pos);
    }

    pub fn threshold_secs(duration_secs: f64) -> f64 {
        if duration_secs > 0.0 && duration_secs.is_finite() {
            (duration_secs * 0.5).min(PLAY_THRESHOLD_SECS)
        } else {
            PLAY_THRESHOLD_SECS
        }
    }

    /// Accumulate continuous playback ticks; returns `true` once when the play threshold is crossed.
    pub fn on_tick(&mut self, pos: f64, duration_secs: f64) -> bool {
        if !self.playing || self.recorded_play || self.recorded_skip || !pos.is_finite() {
            return false;
        }
        if let Some(prev) = self.last_pos {
            let delta = pos - prev;
            if delta > 0.0 && delta <= 2.0 {
                self.listen_secs += delta;
            }
        }
        self.last_pos = Some(pos);
        if self.listen_secs >= Self::threshold_secs(duration_secs) {
            self.recorded_play = true;
            return true;
        }
        false
    }

    /// Returns `true` if pressing Next at `position` should be recorded as a skip.
    /// Never records a skip if a play was already recorded for this listen.
    pub fn try_record_skip(&mut self, position: f64) -> bool {
        if position >= SKIP_WITHIN_SECS || self.recorded_play || self.recorded_skip {
            return false;
        }
        self.recorded_skip = true;
        true
    }
}

pub fn set_playing(playing: bool) {
    with_core(|c| {
        c.play_tracker.set_playing(playing);
        c.scrobble_tracker.set_playing(playing);
    });
}

pub fn on_play_tick(pos: f64, duration_secs: f64) {
    let (play_hit, scrobble_ts) = with_core(|c| {
        (
            c.play_tracker.on_tick(pos, duration_secs),
            c.scrobble_tracker.on_tick(pos, duration_secs),
        )
    });
    if play_hit {
        if let Some(track) = controller::current_track() {
            let now = library::now_ms();
            update_library(|lib| lib.record_play(&track, now));
        }
    }
    if let Some(started_at) = scrobble_ts {
        if let Some(track) = controller::current_track() {
            let cfg = (*store::settings().get()).clone();
            crate::backend::api::record_scrobble(&track, started_at, cfg);
        }
    }
    if let Some(track) = controller::current_track() {
        if crate::backend::provider::is_podcast_id(track.id.as_ref()) {
            record_podcast_progress(track.id.as_ref(), pos, duration_secs);
        }
    }
}

pub static PODCAST_REV: dioxus::prelude::GlobalSignal<u64> = dioxus::prelude::Signal::global(|| 0);

pub fn bump_podcast_rev() {
    *PODCAST_REV.write() += 1;
}

pub fn apply_podcast_progress_with(
    pod_store: &crate::store::Store<crate::store::PodcastsStore>,
    id: &str,
    pos_ms: u64,
    dur_ms: u64,
    on_bump: impl FnOnce(),
) -> bool {
    let mut newly_played = false;
    let _ = pod_store.update(|s| {
        let mut next = s.clone();
        newly_played = next.record_progress(id, pos_ms, dur_ms);
        next
    });
    on_bump();
    newly_played
}

pub fn mark_podcast_ended_with(
    pod_store: &crate::store::Store<crate::store::PodcastsStore>,
    id: &str,
    fallback_dur_ms: u64,
    on_bump: impl FnOnce(),
) -> bool {
    let mut newly_played = false;
    let _ = pod_store.update(|s| {
        let mut next = s.clone();
        let dur = next
            .find_episode(id)
            .map_or(fallback_dur_ms.max(1), |(_, e)| e.duration_ms.max(1));
        newly_played = next.record_progress(id, dur, dur);
        next
    });
    on_bump();
    newly_played
}

pub fn mark_current_podcast_ended() {
    let Some(track) = controller::current_track() else {
        return;
    };
    if !crate::backend::provider::is_podcast_id(track.id.as_ref()) {
        return;
    }
    let id = track.id.as_ref();
    let newly_played =
        mark_podcast_ended_with(store::podcasts(), id, track.duration_ms, bump_podcast_rev);
    if newly_played && store::settings().get().podcast_delete_after_played {
        let ep_id = id.to_owned();
        dioxus::prelude::spawn(async move {
            let _ = crate::backend::api::remove_download(&ep_id).await;
        });
    }
}

fn record_podcast_progress(id: &str, pos_secs: f64, duration_secs: f64) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST_SAVED_MS: AtomicU64 = AtomicU64::new(0);

    let pos_ms = (pos_secs.max(0.0) * 1000.0).round() as u64;
    let dur_ms = (duration_secs.max(0.0) * 1000.0).round() as u64;
    let near_end =
        dur_ms > 0 && (pos_ms as f64 / dur_ms as f64) >= crate::store::podcasts::PLAYED_RATIO;
    let prev = LAST_SAVED_MS.load(Ordering::Relaxed);
    if !near_end && pos_ms.abs_diff(prev) < 5_000 {
        return;
    }
    LAST_SAVED_MS.store(pos_ms, Ordering::Relaxed);

    let newly_played =
        apply_podcast_progress_with(store::podcasts(), id, pos_ms, dur_ms, bump_podcast_rev);
    if newly_played && store::settings().get().podcast_delete_after_played {
        let ep_id = id.to_owned();
        dioxus::prelude::spawn(async move {
            let _ = crate::backend::api::remove_download(&ep_id).await;
        });
    }
}

/// Called when the user presses Next at `position` seconds.
pub fn record_skip_if_early(position: f64) {
    if !with_core(|c| c.play_tracker.try_record_skip(position)) {
        return;
    }
    if let Some(track) = controller::current_track() {
        update_library(|lib| lib.record_skip(&track.id));
    }
}

pub fn restore_position_secs(queue: &Queue, snapshot: &crate::player::queue::QueueSnapshot) -> f64 {
    let is_radio = queue
        .current()
        .is_some_and(|e| crate::backend::provider::is_radio_id(e.track.id.as_ref()));
    if is_radio {
        0.0
    } else {
        snapshot.position_ms as f64 / 1000.0
    }
}

/// Restore the last queue (paused, nothing loaded yet) when "resume queue" is on.
pub fn restore() {
    #[cfg(target_os = "android")]
    {
        super::runtime::android_runtime().send(super::runtime::PlaybackCommand::RestoreSession);
    }
    #[cfg(not(target_os = "android"))]
    {
        if !QUEUE.peek().is_empty() || !store::settings().get().resume_queue {
            return;
        }
        let lib = store::library().get();
        let Some(snapshot) = lib.last_queue.as_ref() else {
            return;
        };
        if snapshot.tracks.is_empty() || snapshot.current.is_none() {
            return;
        }
        let queue = Queue::restore(snapshot, fresh_seed());
        let secs = restore_position_secs(&queue, snapshot);
        let duration = queue
            .current()
            .map_or(0.0, |e| e.track.duration_ms as f64 / 1000.0);
        controller::commit_queue(queue);
        with_core(|c| c.resume_secs = secs);
        *POSITION.write() = secs;
        *DURATION.write() = duration;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_track_records_play_after_30s_not_on_seek() {
        let mut pt = PlayTracker::default();
        pt.set_playing(true);
        // Simulate 10s of normal 1s ticks.
        for s in 0..=10 {
            assert!(!pt.on_tick(f64::from(s), 180.0));
        }
        // Seeking forward to 100s must NOT count as 90s of listening.
        pt.on_seek(100.0);
        assert!(!pt.on_tick(100.0, 180.0));
        assert!((pt.listen_secs - 10.0).abs() < 1e-6);
        // 19 more seconds -> 29s total: still false.
        for s in 101..=119 {
            assert!(!pt.on_tick(f64::from(s), 180.0));
        }
        // 30th second crosses threshold once.
        assert!(pt.on_tick(120.0, 180.0));
        assert!(!pt.on_tick(121.0, 180.0));
        // Cannot also record a skip even if position were < 12s.
        assert!(!pt.try_record_skip(5.0));
    }

    #[test]
    fn short_track_records_play_at_half_duration_and_pause_does_not_count() {
        let mut pt = PlayTracker::default();
        pt.set_playing(true);
        for s in 0..=9 {
            assert!(!pt.on_tick(f64::from(s), 20.0));
        }
        // Pause around threshold: ticks while paused are ignored and resume needs remaining 1s.
        pt.set_playing(false);
        assert!(!pt.on_tick(15.0, 20.0));
        pt.set_playing(true);
        assert!(!pt.on_tick(9.0, 20.0));
        // 10th second = half of 20s -> play recorded!
        assert!(pt.on_tick(10.0, 20.0));
        // Even though pos=10s < SKIP_WITHIN_SECS (12s), skip must NOT be recorded too.
        assert!(!pt.try_record_skip(10.0));
    }

    #[test]
    fn early_skip_records_skip_and_blocks_subsequent_play() {
        let mut pt = PlayTracker::default();
        pt.set_playing(true);
        for s in 0..=5 {
            assert!(!pt.on_tick(f64::from(s), 180.0));
        }
        assert!(pt.try_record_skip(5.0));
        assert!(!pt.try_record_skip(6.0));
        for s in 6..=40 {
            assert!(!pt.on_tick(f64::from(s), 180.0));
        }
    }

    #[test]
    fn scrobble_tracker_handles_half_and_4min_cap_seek_pause_and_repeat() {
        let mut st = ScrobbleTracker::default();
        st.reset(1_700_000_000);
        st.set_playing(true);

        // Short (<30 s) track never scrobbles.
        for s in 0..=25 {
            assert_eq!(st.on_tick(f64::from(s), 29.0), None);
        }

        // 180 s track requires 90 s (half).
        st.reset(1_700_000_100);
        st.set_playing(true);
        for s in 0..=50 {
            assert_eq!(st.on_tick(f64::from(s), 180.0), None);
        }
        // Seeking forward to 150 s does not add listen time.
        st.on_seek(150.0);
        assert_eq!(st.on_tick(150.0, 180.0), None);
        // Pausing does not accumulate listen time.
        st.set_playing(false);
        assert_eq!(st.on_tick(160.0, 180.0), None);
        st.set_playing(true);
        // Listen 40 more seconds (150..=190 -> total 50 + 40 = 90 s) -> triggers scrobble!
        let mut fired = None;
        for s in 150..=195 {
            if let Some(ts) = st.on_tick(f64::from(s), 180.0) {
                fired = Some(ts);
            }
        }
        assert_eq!(fired, Some(1_700_000_100));
        // Does not double-fire for the same listen.
        assert_eq!(st.on_tick(196.0, 180.0), None);

        // Repeat resets tracker and allows scrobbling again.
        st.reset(1_700_000_500);
        st.set_playing(true);
        let mut second = None;
        for s in 0..=250 {
            if let Some(ts) = st.on_tick(f64::from(s), 600.0) {
                second = Some(ts);
            }
        }
        // 600 s track caps threshold at 240 s (4 minutes).
        assert_eq!(second, Some(1_700_000_500));
    }

    #[test]
    fn restore_keeps_radio_and_podcast_positions_safe() {
        use crate::model::Track;
        use crate::player::queue::QueueSnapshot;

        let radio_snap = QueueSnapshot {
            tracks: vec![Track {
                id: "radio-123e4567-e89b-12d3-a456-426614174000".into(),
                title: "Live".into(),
                ..Default::default()
            }],
            current: Some(0),
            position_ms: 42_000,
            ..Default::default()
        };
        let rq = Queue::restore(&radio_snap, 1);
        assert_eq!(restore_position_secs(&rq, &radio_snap), 0.0);

        let pod_snap = QueueSnapshot {
            tracks: vec![Track {
                id: "pod-0123456789abcdef".into(),
                title: "Ep".into(),
                duration_ms: 1_200_000,
                ..Default::default()
            }],
            current: Some(0),
            position_ms: 95_000,
            ..Default::default()
        };
        let pq = Queue::restore(&pod_snap, 1);
        assert_eq!(restore_position_secs(&pq, &pod_snap), 95.0);
    }

    #[test]
    fn podcast_progress_and_end_update_store_and_bump_rev() {
        use crate::store::podcasts::{episode_id, PodcastEpisode, PodcastFeed};
        use crate::store::{PodcastsStore, Store};

        let d = std::env::temp_dir().join(format!("wt-pod-rev-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        let st = Store::<PodcastsStore>::open(&d);
        let ep_id = episode_id("https://example.com/rss", "ep1");
        st.update(|s| {
            let mut next = s.clone();
            next.upsert_feed(PodcastFeed {
                url: "https://example.com/rss".into(),
                title: "Show".into(),
                episodes: vec![PodcastEpisode {
                    id: ep_id.clone(),
                    guid: "ep1".into(),
                    title: "Ep 1".into(),
                    duration_ms: 100_000,
                    ..Default::default()
                }],
                ..Default::default()
            });
            next
        })
        .unwrap();

        let mut bumps = 0usize;
        assert!(!apply_podcast_progress_with(
            &st,
            &ep_id,
            20_000,
            100_000,
            || bumps += 1
        ));
        assert_eq!(bumps, 1);
        assert_eq!(st.get().find_episode(&ep_id).unwrap().1.resume_ms, 20_000);

        assert!(apply_podcast_progress_with(
            &st,
            &ep_id,
            95_000,
            100_000,
            || bumps += 1
        ));
        assert_eq!(bumps, 2);
        assert!(st.get().find_episode(&ep_id).unwrap().1.played);

        st.update(|s| {
            let mut next = s.clone();
            next.set_played(&ep_id, false);
            next
        })
        .unwrap();
        assert!(mark_podcast_ended_with(&st, &ep_id, 100_000, || bumps += 1));
        assert_eq!(bumps, 3);
        assert!(st.get().find_episode(&ep_id).unwrap().1.played);

        let _ = std::fs::remove_dir_all(&d);
    }
}
