//! Authoritative playback state, immutable UI snapshots, and UI-thread effect descriptors.
//!
//! No Dioxus signals or `!Send` UI handles live here; background runtimes mutate [`PlaybackState`]
//! and publish [`PlaybackSnapshot`]s for UI consumers.

#[cfg(any(target_os = "android", test))]
use super::ab_loop::AbLoopState;
#[cfg(any(target_os = "android", test))]
use super::device_watch::PauseSource;
#[cfg(any(target_os = "android", test))]
use super::effects::TrackLoudness;
#[cfg(any(target_os = "android", test))]
use super::engine::AudioDevice;
#[cfg(any(target_os = "android", test))]
use super::queue::Queue;
use super::session::{PlayTracker, ScrobbleTracker};
use crate::model::Id;
#[cfg(any(target_os = "android", test))]
use crate::model::{PlaylistFxPreset, Track};
#[cfg(any(target_os = "android", test))]
use std::collections::HashSet;

/// What the rest of the UI needs to know about playback (highlighting the playing row, etc.).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NowPlaying {
    pub track_id: Option<Id>,
    pub playing: bool,
}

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

/// Shared bookkeeping. Never invoke external code, JNI, or await while holding a lock on this.
#[derive(Default)]
pub struct Core {
    /// Bumped for every load; stale engine events and async results are dropped.
    pub generation: u64,
    /// The engine holds the current track's source.
    pub loaded: bool,
    pub retried: bool,
    pub fail_streak: u32,
    /// Position to start from when a restored (not yet loaded) queue is played.
    pub resume_secs: f64,
    pub play_tracker: PlayTracker,
    pub scrobble_tracker: ScrobbleTracker,
    pub last_persist_ms: u64,
    pub persist_token: u64,
    /// The last song finished and nothing followed; cleared once audio plays again.
    pub ended: bool,
    /// Bumped by every `play_now`, so a slower "look up, then play" never overrides a newer play.
    pub play_request: u64,
    /// Generation for which a fallback-source toast was already shown.
    pub fallback_toasted_gen: u64,
}

/// Authoritative playback state owned by the playback runtime (Android/tests) or controller.
#[cfg(any(target_os = "android", test))]
pub struct PlaybackState {
    pub core: Core,
    pub queue: Queue,
    pub status: Status,
    pub position: f64,
    pub duration: f64,
    pub volume: f64,
    pub muted: bool,
    pub output_devices: Vec<AudioDevice>,
    pub ab_loop: AbLoopState,
    pub unavailable_radio: HashSet<String>,
    pub saf_picked: Option<(String, String)>,
    pub last_media_error: Option<String>,
    pub podcast_rev: u64,
    pub library_rev: u64,
    pub last_podcast_saved_ms: u64,
}

#[cfg(any(target_os = "android", test))]
impl Default for PlaybackState {
    fn default() -> Self {
        Self {
            core: Core::default(),
            queue: Queue::new(),
            status: Status::default(),
            position: 0.0,
            duration: 0.0,
            volume: 0.8,
            muted: false,
            output_devices: Vec::new(),
            ab_loop: AbLoopState::default(),
            unavailable_radio: HashSet::new(),
            saf_picked: None,
            last_media_error: None,
            podcast_rev: 0,
            library_rev: 0,
            last_podcast_saved_ms: 0,
        }
    }
}

#[cfg(any(target_os = "android", test))]
impl PlaybackState {
    pub fn current_track(&self) -> Option<Track> {
        self.queue.current().map(|e| e.track.clone())
    }

    pub fn display_duration(&self) -> f64 {
        if self.duration > 0.0 {
            self.duration
        } else {
            self.current_track()
                .map_or(0.0, |t| t.duration_ms as f64 / 1000.0)
        }
    }

    pub fn now_playing(&self) -> NowPlaying {
        NowPlaying {
            track_id: self.queue.current().map(|e| e.track.id.clone()),
            playing: self.status.is_active(),
        }
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        PlaybackSnapshot {
            #[cfg(feature = "lifecycle-diagnostics")]
            diagnostic_revision: 0,
            queue: self.queue.clone(),
            status: self.status,
            now_playing: self.now_playing(),
            position: self.position,
            duration: self.duration,
            volume: self.volume,
            muted: self.muted,
            ab_loop: self.ab_loop,
            unavailable_radio: self.unavailable_radio.clone(),
            saf_picked: self.saf_picked.clone(),
            last_media_error: self.last_media_error.clone(),
            output_devices: self.output_devices.clone(),
            podcast_rev: self.podcast_rev,
            library_rev: self.library_rev,
        }
    }
}

/// Immutable projection of [`PlaybackState`] consumed by Dioxus UI components.
#[cfg(any(target_os = "android", test))]
#[derive(Clone, Debug, PartialEq)]
pub struct PlaybackSnapshot {
    #[cfg(feature = "lifecycle-diagnostics")]
    pub diagnostic_revision: u64,
    pub queue: Queue,
    pub status: Status,
    pub now_playing: NowPlaying,
    pub position: f64,
    pub duration: f64,
    pub volume: f64,
    pub muted: bool,
    pub ab_loop: AbLoopState,
    pub unavailable_radio: HashSet<String>,
    pub saf_picked: Option<(String, String)>,
    pub last_media_error: Option<String>,
    pub output_devices: Vec<AudioDevice>,
    pub podcast_rev: u64,
    pub library_rev: u64,
}

#[cfg(any(target_os = "android", test))]
impl Default for PlaybackSnapshot {
    fn default() -> Self {
        PlaybackState::default().snapshot()
    }
}

/// One-shot UI-thread side effects emitted by the playback runtime.
#[cfg(any(target_os = "android", test))]
#[derive(Clone, Debug, PartialEq)]
pub enum UiEffect {
    Toast(String),
    ToastError(String),
    OpenNowPlaying,
    ReconcileSnapshot,
    RestoreTransientPreset,
    ApplyTransientPreset(PlaylistFxPreset),
    ApplyTransientSpeed(f64),
    SetTrackLoudness(TrackLoudness),
    RefreshFxOverlay(f64),
    NotifyPlaybackStarted,
    NotifyEnginePaused,
    NotifyPaused(PauseSource),
    NotifyEndpointSynced,
    ClearSleep,
    #[cfg(any(target_os = "android", test))]
    LocalLibraryBatch {
        request_id: u64,
        tracks: Vec<Track>,
        details: Vec<crate::store::library::LocalTrackDetails>,
        seen_ids: Vec<Id>,
        legacy_aliases: Vec<(Id, Id)>,
        reconcile_groups: Vec<String>,
        complete: bool,
        permission_denied: bool,
        error: Option<String>,
    },
}

/// Strictly guarded single-lookahead state machine for gapless Media3 playback.
/// Ensures at most one next track is staged, rejects stale generations or track mismatches,
/// and consumes an automatic transition at most once to prevent double advancement.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LookaheadGuard {
    current_gen: u64,
    next_gen: Option<u64>,
    next_track_id: Option<String>,
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
impl LookaheadGuard {
    pub fn on_explicit_load(&mut self, gen: u64) {
        self.current_gen = gen;
        self.next_gen = None;
        self.next_track_id = None;
    }

    pub fn stage(&mut self, expected_current_gen: u64, next_gen: u64, track_id: &str) -> bool {
        if expected_current_gen != self.current_gen
            || next_gen <= self.current_gen
            || track_id.is_empty()
        {
            return false;
        }
        self.next_gen = Some(next_gen);
        self.next_track_id = Some(track_id.to_owned());
        true
    }

    pub fn invalidate(&mut self) {
        self.next_gen = None;
        self.next_track_id = None;
    }

    pub fn consume_auto_transition(&mut self, from_gen: u64, to_gen: u64, track_id: &str) -> bool {
        if from_gen != self.current_gen {
            return false;
        }
        if self.next_gen != Some(to_gen) || self.next_track_id.as_deref() != Some(track_id) {
            return false;
        }
        self.current_gen = to_gen;
        self.next_gen = None;
        self.next_track_id = None;
        true
    }

    pub fn staged_gen(&self) -> Option<u64> {
        self.next_gen
    }
}

#[cfg(test)]
mod lookahead_tests {
    use super::LookaheadGuard;

    #[test]
    fn lookahead_enforces_generations_invalidation_and_single_consume() {
        let mut g = LookaheadGuard::default();
        g.on_explicit_load(10);
        assert!(!g.stage(9, 11, "track-b"));
        assert!(!g.stage(10, 10, "track-b"));
        assert!(!g.stage(10, 11, ""));
        assert!(g.stage(10, 11, "track-b"));
        assert_eq!(g.staged_gen(), Some(11));

        // Mismatched track or generation cannot consume.
        assert!(!g.consume_auto_transition(10, 11, "track-other"));
        assert!(!g.consume_auto_transition(9, 11, "track-b"));
        // Valid transition consumes once (duplicate Ended rejected).
        assert!(g.consume_auto_transition(10, 11, "track-b"));
        assert!(!g.consume_auto_transition(10, 11, "track-b"));
        assert_eq!(g.staged_gen(), None);

        // Queue/shuffle/repeat invalidation clears lookahead.
        assert!(g.stage(11, 12, "track-c"));
        g.invalidate();
        assert!(!g.consume_auto_transition(11, 12, "track-c"));
    }
}
