#![cfg_attr(not(target_os = "android"), allow(dead_code))]

//! Independent Rust playback runtime (actor) decoupled from Dioxus VirtualDom scheduling.
//!
//! Owns authoritative [`PlaybackState`], serializes UI commands, native Media3 events, and
//! async stream/persistence completions on a dedicated Tokio runtime, and publishes immutable
//! [`PlaybackSnapshot`]s for UI consumers.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, oneshot, watch, Mutex};

use super::device_watch::PauseSource;
use super::effects::TrackLoudness;
use super::engine::{seek_target, AudioEvent, AudioState};
use super::loader::{clear_radio_failure, online_ids, record_radio_failure, PREFETCH_AHEAD};
use super::native_bridge::{AndroidEvent, EventOrder};
use super::policy::{self, Failure};
use super::queue::{fresh_seed, Action, Queue, Repeat};
use super::radio::fresh_tracks;
use super::session::{apply_podcast_progress_with, mark_podcast_ended_with, restore_position_secs};
use super::state::{PlaybackSnapshot, PlaybackState, Status, UiEffect};
use crate::backend::android_local::PreparedLibraryBatch;
use crate::backend::error::MediaError;
use crate::backend::{api, Coded};
use crate::i18n::{t, t_args};
use crate::model::{Id, PlaylistFxPreset, Track};
use crate::store::{self, library, Library, PodcastsStore, Settings, Store};

/// Result of resolving a playable stream URL for a track.
#[derive(Clone, Debug)]
pub enum ResolvedStream {
    DirectUri {
        url: String,
    },
    Url {
        url: String,
        via: Option<String>,
        loudness_lufs: Option<f64>,
        is_local: bool,
    },
    MissingLocal,
    Error {
        message: String,
        is_local: bool,
    },
}

/// Native/engine output adapter used by [`PlaybackActor`].
pub trait PlaybackBackend: Send + Sync {
    fn load(
        &self,
        generation: u64,
        uri: &str,
        start_secs: f64,
        autoplay: bool,
        track: Option<&Track>,
    );
    fn play(&self);
    fn pause(&self);
    fn stop(&self);
    fn seek(&self, seconds: f64);
    fn set_capabilities(&self, can_next: bool, can_prev: bool);
    fn set_next_item(
        &self,
        _expected_current_gen: u64,
        _next_gen: u64,
        _uri: &str,
        _track: &Track,
    ) {
    }
    fn clear_next_item(&self) {}
    fn set_volume(&self, _volume: f64) {}
    fn set_muted(&self, _muted: bool) {}
    fn set_ab_loop(&self, _range: Option<(f64, f64)>) {}
    fn set_output_device(&self, _id: &str) {}
}

/// Async stream/radio/scrobble adapter used by [`PlaybackActor`].
pub trait StreamResolver: Send + Sync {
    fn resolve(
        &self,
        track: Track,
        fresh: bool,
        quality: api::Quality,
    ) -> Pin<Box<dyn Future<Output = ResolvedStream> + Send>>;

    fn local_loudness(
        &self,
        _track_id: String,
    ) -> Pin<Box<dyn Future<Output = Option<TrackLoudness>> + Send>> {
        Box::pin(async { None })
    }

    fn radio_similar(
        &self,
        _track_id: String,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<Track>, String>> + Send>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn prefetch_next(
        &self,
        _online_ids: Vec<String>,
        _local_ids: Vec<String>,
        _quality: api::Quality,
    ) {
    }

    fn record_radio_click(&self, _uuid: String) {}
    fn notify_scrobble_now_playing(&self, _track: Track, _cfg: Settings) {}
    fn record_scrobble(&self, _track: Track, _started_at: u64, _cfg: Settings) {}
    fn remove_podcast_download(&self, _episode_id: String) {}
}

/// Store handles used by [`PlaybackActor`].
#[derive(Clone)]
pub enum StoreSource {
    Global,
    Custom {
        library: Arc<Store<Library>>,
        settings: Arc<Store<Settings>>,
        podcasts: Arc<Store<PodcastsStore>>,
    },
}

impl StoreSource {
    fn library(&self) -> &Store<Library> {
        match self {
            Self::Global => store::library(),
            Self::Custom { library, .. } => library,
        }
    }

    fn settings(&self) -> &Store<Settings> {
        match self {
            Self::Global => store::settings(),
            Self::Custom { settings, .. } => settings,
        }
    }

    fn podcasts(&self) -> &Store<PodcastsStore> {
        match self {
            Self::Global => store::podcasts(),
            Self::Custom { podcasts, .. } => podcasts,
        }
    }

    fn flush_all(&self) {
        match self {
            Self::Global => store::flush_all(),
            Self::Custom {
                library,
                settings,
                podcasts,
            } => {
                let _ = settings.flush();
                let _ = library.flush();
                let _ = podcasts.flush();
            }
        }
    }
}

/// Commands processed sequentially by [`PlaybackActor`].
#[derive(Debug)]
pub enum PlaybackCommand {
    PlayNow {
        tracks: Vec<Track>,
        start: usize,
    },
    PlayPlaylist {
        tracks: Vec<Track>,
        start: usize,
        preset: Option<PlaylistFxPreset>,
    },
    PlayNowAt {
        tracks: Vec<Track>,
        secs: f64,
        autoplay: bool,
    },
    ReplaceUpcoming {
        tracks: Vec<Track>,
    },
    AddNext {
        tracks: Vec<Track>,
    },
    AddLast {
        tracks: Vec<Track>,
    },
    TogglePause(PauseSource),
    Pause(PauseSource),
    Resume,
    StopPlayback,
    Advance {
        auto: bool,
    },
    Next,
    Previous,
    PlayUid(u64),
    QueueSimilar(Track),
    SeekTo(f64),
    SeekBy(f64),
    SetVolume(f64),
    VolumeBy(f64),
    SetMuted(bool),
    ToggleMute,
    ToggleAbLoop,
    ClearAbLoop,
    ToggleShuffle,
    CycleRepeat,
    RemoveUid(u64),
    MoveUidBy {
        uid: u64,
        delta: isize,
    },
    MoveUidBefore {
        uid: u64,
        before: u64,
    },
    ClearQueue,
    ClearLastMediaError,
    ClearSafPicked,
    #[cfg(any(target_os = "android", test))]
    PlayAndroidSaf {
        uri: String,
        display_name: String,
    },
    LocalLibraryPrepared(PreparedLibraryBatch),
    RestoreSession,
    BackupPrepare {
        op_id: u64,
        ack: oneshot::Sender<bool>,
    },
    BackupFinish {
        op_id: u64,
        committed: bool,
        ack: oneshot::Sender<()>,
    },
    SaveBeforeExit(Option<oneshot::Sender<()>>),
    /// Internal async completions scheduled by the actor on its own Tokio runtime:
    LoadResolved {
        generation: u64,
        track: Track,
        start: f64,
        autoplay: bool,
        fresh: bool,
        resolved: ResolvedStream,
        loudness: Option<TrackLoudness>,
    },
    NextPrepared {
        attempt: u64,
        expected_current_gen: u64,
        next_gen: u64,
        track: Track,
        resolved: ResolvedStream,
    },
    PersistDebounced(u64),
    RadioAheadFetched {
        track_id: String,
        tracks: Vec<Track>,
    },
    RadioSimilarFetched {
        seed_id: String,
        result: Result<Vec<Track>, String>,
    },
    EndOfQueueRadioFetched {
        generation: u64,
        result: Result<Vec<Track>, String>,
    },
    #[cfg(test)]
    GetSnapshot(oneshot::Sender<PlaybackSnapshot>),
}

/// Thread-safe handle to the running [`PlaybackActor`].
#[derive(Clone)]
pub struct PlaybackHandle {
    cmd_tx: mpsc::UnboundedSender<PlaybackCommand>,
    snapshot_rx: watch::Receiver<PlaybackSnapshot>,
    effects_rx: Arc<Mutex<mpsc::UnboundedReceiver<UiEffect>>>,
    play_request: Arc<AtomicU64>,
}

impl PlaybackHandle {
    /// Start an actor on a dedicated background OS thread with its own Tokio runtime.
    pub fn start_thread(
        backend: Arc<dyn PlaybackBackend>,
        resolver: Arc<dyn StreamResolver>,
        stores: StoreSource,
        native_rx: Option<mpsc::UnboundedReceiver<AndroidEvent>>,
    ) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (snapshot_tx, snapshot_rx) = watch::channel(PlaybackSnapshot::default());
        let (effects_tx, effects_rx) = mpsc::unbounded_channel();
        let play_request = Arc::new(AtomicU64::new(0));

        let actor_cmd_tx = cmd_tx.clone();
        let actor_play_request = play_request.clone();

        std::thread::Builder::new()
            .name("whytify-playback".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("playback tokio runtime");
                rt.block_on(async move {
                    let mut actor = PlaybackActor::new(
                        backend,
                        resolver,
                        stores,
                        actor_cmd_tx,
                        snapshot_tx,
                        effects_tx,
                        actor_play_request,
                    );
                    actor.run(cmd_rx, native_rx).await;
                });
            })
            .expect("spawn whytify-playback thread");

        Self {
            cmd_tx,
            snapshot_rx,
            effects_rx: Arc::new(Mutex::new(effects_rx)),
            play_request,
        }
    }

    /// Start an actor on the caller's Tokio runtime (useful for async unit tests).
    #[cfg(test)]
    pub fn start_in_runtime(
        backend: Arc<dyn PlaybackBackend>,
        resolver: Arc<dyn StreamResolver>,
        stores: StoreSource,
        native_rx: Option<mpsc::UnboundedReceiver<AndroidEvent>>,
    ) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (snapshot_tx, snapshot_rx) = watch::channel(PlaybackSnapshot::default());
        let (effects_tx, effects_rx) = mpsc::unbounded_channel();
        let play_request = Arc::new(AtomicU64::new(0));

        let mut actor = PlaybackActor::new(
            backend,
            resolver,
            stores,
            cmd_tx.clone(),
            snapshot_tx,
            effects_tx,
            play_request.clone(),
        );
        tokio::spawn(async move {
            actor.run(cmd_rx, native_rx).await;
        });

        Self {
            cmd_tx,
            snapshot_rx,
            effects_rx: Arc::new(Mutex::new(effects_rx)),
            play_request,
        }
    }

    pub fn send(&self, cmd: PlaybackCommand) {
        if matches!(
            cmd,
            PlaybackCommand::PlayNow { .. }
                | PlaybackCommand::PlayPlaylist { .. }
                | PlaybackCommand::PlayNowAt { .. }
        ) {
            self.play_request.fetch_add(1, Ordering::AcqRel);
        }
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn play_request(&self) -> u64 {
        self.play_request.load(Ordering::Acquire)
    }

    pub fn is_latest_play(&self, ticket: u64) -> bool {
        self.play_request.load(Ordering::Acquire) == ticket
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        self.snapshot_rx.borrow().clone()
    }

    pub fn subscribe_snapshots(&self) -> watch::Receiver<PlaybackSnapshot> {
        self.snapshot_rx.clone()
    }

    pub fn effects_rx(&self) -> Arc<Mutex<mpsc::UnboundedReceiver<UiEffect>>> {
        self.effects_rx.clone()
    }

    pub fn save_before_exit_blocking(&self) {
        let (tx, rx) = oneshot::channel();
        if self
            .cmd_tx
            .send(PlaybackCommand::SaveBeforeExit(Some(tx)))
            .is_ok()
        {
            let _ = rx.blocking_recv();
        }
    }
}

struct PlaybackActor {
    backup_op_id: Option<u64>,
    state: PlaybackState,
    order: EventOrder,
    duration_generation: u64,
    last_dur_secs: Option<f64>,
    radio_ahead: Option<(String, Vec<Track>)>,
    radio_ahead_for: Option<String>,
    paused_for_network_recovery: Option<(u64, Track, f64)>,
    lookahead: super::state::LookaheadGuard,
    prepare_next_in_flight: Option<(u64, u64)>,
    lookahead_next_attempt: u64,
    lookahead_failed_for: Option<(u64, String)>,
    high_water_gen: u64,
    local_scan_accumulators: HashMap<u64, LocalScanAccumulator>,
    local_scan_workers: HashMap<u64, mpsc::UnboundedSender<String>>,
    backend: Arc<dyn PlaybackBackend>,
    resolver: Arc<dyn StreamResolver>,
    stores: StoreSource,
    cmd_tx: mpsc::UnboundedSender<PlaybackCommand>,
    snapshot_tx: watch::Sender<PlaybackSnapshot>,
    // Single-slot coalescing guard so `RefreshFxOverlay` can never accumulate unboundedly
    // when the UI consumer is slow or stalled (P07).
    fx_overlay_pending: Arc<std::sync::atomic::AtomicBool>,
    effects_tx: mpsc::UnboundedSender<UiEffect>,
    play_request: Arc<AtomicU64>,
}

#[derive(Default)]
struct LocalScanAccumulator {
    seen: HashSet<Id>,
    legacy_aliases: HashMap<Id, Id>,
    tracks: Vec<Track>,
    details: Vec<crate::store::library::LocalTrackDetails>,
    uris: Vec<(String, String)>,
}

impl PlaybackActor {
    fn new(
        backend: Arc<dyn PlaybackBackend>,
        resolver: Arc<dyn StreamResolver>,
        stores: StoreSource,
        cmd_tx: mpsc::UnboundedSender<PlaybackCommand>,
        snapshot_tx: watch::Sender<PlaybackSnapshot>,
        effects_tx: mpsc::UnboundedSender<UiEffect>,
        play_request: Arc<AtomicU64>,
    ) -> Self {
        Self {
            backup_op_id: None,
            state: PlaybackState::default(),
            order: EventOrder::default(),
            duration_generation: 0,
            last_dur_secs: None,
            radio_ahead: None,
            radio_ahead_for: None,
            paused_for_network_recovery: None,
            lookahead: super::state::LookaheadGuard::default(),
            prepare_next_in_flight: None,
            lookahead_next_attempt: 0,
            lookahead_failed_for: None,
            high_water_gen: 0,
            local_scan_accumulators: HashMap::new(),
            local_scan_workers: HashMap::new(),
            backend,
            resolver,
            stores,
            cmd_tx,
            snapshot_tx,
            fx_overlay_pending: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            effects_tx,
            play_request,
        }
    }

    async fn run(
        &mut self,
        mut cmd_rx: mpsc::UnboundedReceiver<PlaybackCommand>,
        mut native_rx: Option<mpsc::UnboundedReceiver<AndroidEvent>>,
    ) {
        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => {
                    let Some(cmd) = cmd else {
                        #[cfg(feature = "lifecycle-diagnostics")]
                        crate::lifecycle_diagnostics::event("actor_command_channel_closed", 0, self.state.core.generation);
                        break;
                    };
                    #[cfg(feature = "lifecycle-diagnostics")]
                    {
                        let kind = match &cmd {
                            PlaybackCommand::TogglePause(_) => "actor_toggle",
                            PlaybackCommand::Pause(_) => "actor_pause",
                            PlaybackCommand::Resume => "actor_resume",
                            PlaybackCommand::Next => "actor_next",
                            PlaybackCommand::Previous => "actor_previous",
                            PlaybackCommand::PlayNow { .. } | PlaybackCommand::PlayNowAt { .. } | PlaybackCommand::PlayPlaylist { .. } => "actor_play_request",
                            PlaybackCommand::LoadResolved { .. } => "actor_load_resolved",
                            _ => "actor_other",
                        };
                        let revision = self.snapshot_tx.borrow().diagnostic_revision;
                        crate::lifecycle_diagnostics::event(kind, revision, self.state.core.generation);
                    }
                    if let Some(active_op) = self.backup_op_id {
                        match cmd {
                            PlaybackCommand::BackupFinish {
                                op_id,
                                committed,
                                ack,
                            } => {
                                if op_id == active_op {
                                    self.finish_backup_restore(committed);
                                    self.backup_op_id = None;
                                }
                                let _ = ack.send(());
                            }
                            PlaybackCommand::BackupPrepare { ack, .. } => {
                                // Reject overlapping restore attempts explicitly.
                                let _ = ack.send(false);
                            }
                            PlaybackCommand::SaveBeforeExit(Some(ack)) => {
                                // Do not block shutdown callers while suspended; durable restore owns disk.
                                let _ = ack.send(());
                            }
                            _ => {}
                        }
                    } else {
                        self.handle_command(cmd);
                    }
                    self.publish_snapshot();
                }
                ev = async {
                    match native_rx.as_mut() {
                        Some(rx) => rx.recv().await,
                        None => std::future::pending().await,
                    }
                } => {
                    match ev {
                        Some(ev) => {
                            #[cfg(feature = "lifecycle-diagnostics")]
                            match &ev {
                                AndroidEvent::State { gen, sequence, .. } | AndroidEvent::Error { gen, sequence, .. } =>
                                    crate::lifecycle_diagnostics::event_with_native_sequence("actor_native_event", 0, *gen, *sequence),
                                AndroidEvent::Transport { .. } => crate::lifecycle_diagnostics::event("actor_native_transport", 0, self.state.core.generation),
                                _ => {}
                            }
                            if self.backup_op_id.is_none() {
                                self.handle_native_event(ev);
                            }
                            self.publish_snapshot();
                        }
                        None => {
                            native_rx = None;
                        }
                    }
                }
            }
        }
    }

    fn publish_snapshot(&self) {
        #[allow(unused_mut)]
        let mut next = self.state.snapshot();
        #[cfg(feature = "lifecycle-diagnostics")]
        let diagnostic_event = {
            let previous = self.snapshot_tx.borrow();
            next.diagnostic_revision = previous.diagnostic_revision;
            if crate::lifecycle_diagnostics::important_change(&previous, &next) {
                next.diagnostic_revision = crate::lifecycle_diagnostics::revision();
                Some(next.diagnostic_revision)
            } else {
                None
            }
        };
        self.snapshot_tx.send_if_modified(|cur| {
            if *cur == next {
                false
            } else {
                *cur = next;
                true
            }
        });
        #[cfg(feature = "lifecycle-diagnostics")]
        if let Some(revision) = diagnostic_event {
            crate::lifecycle_diagnostics::event(
                "snapshot_publish",
                revision,
                self.state.core.generation,
            );
        }
    }

    fn emit_effect(&self, effect: UiEffect) {
        let _ = self.effects_tx.send(effect);
    }

    fn handle_command(&mut self, cmd: PlaybackCommand) {
        match cmd {
            PlaybackCommand::BackupPrepare { op_id, ack } => {
                if self.backup_op_id.is_some() {
                    let _ = ack.send(false);
                } else {
                    self.state.core.persist_token += 1;
                    self.stop_engine();
                    self.backup_op_id = Some(op_id);
                    let _ = ack.send(true);
                }
            }
            PlaybackCommand::BackupFinish { ack, .. } => {
                // Ignore stale or unmatched BackupFinish when no restore is active.
                let _ = ack.send(());
            }
            PlaybackCommand::PlayNow { tracks, start } => self.play_now(&tracks, start),
            PlaybackCommand::PlayPlaylist {
                tracks,
                start,
                preset,
            } => {
                self.play_now(&tracks, start);
                if let Some(p) = preset {
                    self.emit_effect(UiEffect::ApplyTransientPreset(p));
                }
            }
            PlaybackCommand::PlayNowAt {
                tracks,
                secs,
                autoplay,
            } => self.play_now_at(&tracks, secs, autoplay),
            PlaybackCommand::ReplaceUpcoming { tracks } => self.replace_upcoming(&tracks),
            PlaybackCommand::AddNext { tracks } => self.add_tracks(&tracks, true),
            PlaybackCommand::AddLast { tracks } => self.add_tracks(&tracks, false),
            PlaybackCommand::TogglePause(source) => self.toggle_pause_from(source),
            PlaybackCommand::Pause(source) => self.pause_from(source),
            PlaybackCommand::Resume => {
                if !self.state.status.is_active() {
                    self.toggle_pause_from(PauseSource::Ui);
                }
            }
            PlaybackCommand::StopPlayback => self.stop_engine(),
            PlaybackCommand::Advance { auto } => self.advance(auto),
            PlaybackCommand::Next => {
                self.record_skip_if_early(self.state.position);
                self.advance(false);
            }
            PlaybackCommand::Previous => self.previous(),
            PlaybackCommand::PlayUid(uid) => self.play_uid(uid),
            PlaybackCommand::QueueSimilar(seed) => self.queue_similar(seed),
            PlaybackCommand::SeekTo(secs) => self.seek_to(secs),
            PlaybackCommand::SeekBy(delta) => {
                let target = seek_target(self.state.position, delta, self.state.display_duration());
                self.seek_to(target);
            }
            PlaybackCommand::SetVolume(vol) => self.set_volume(vol),
            PlaybackCommand::VolumeBy(delta) => self.set_volume(self.state.volume + delta),
            PlaybackCommand::SetMuted(muted) => self.set_muted(muted),
            PlaybackCommand::ToggleMute => {
                let (_, next_muted) =
                    super::controller::toggle_mute_state(self.state.volume, self.state.muted);
                self.set_muted(next_muted);
            }
            PlaybackCommand::ToggleAbLoop => self.toggle_ab_loop(),
            PlaybackCommand::ClearAbLoop => self.clear_ab_loop(),
            PlaybackCommand::ToggleShuffle => {
                let on = !self.state.queue.shuffle();
                let next = self.state.queue.set_shuffle(on, fresh_seed());
                self.commit_queue(next);
            }
            PlaybackCommand::CycleRepeat => {
                let next = self.state.queue.cycle_repeat();
                self.commit_queue(next);
            }
            PlaybackCommand::RemoveUid(uid) => self.remove_uid(uid),
            PlaybackCommand::MoveUidBy { uid, delta } => self.move_uid_by(uid, delta),
            PlaybackCommand::MoveUidBefore { uid, before } => self.move_uid_before(uid, before),
            PlaybackCommand::ClearQueue => self.clear_queue(),
            PlaybackCommand::ClearLastMediaError => {
                self.state.last_media_error = None;
            }
            PlaybackCommand::ClearSafPicked => {
                self.state.saf_picked = None;
            }
            #[cfg(any(target_os = "android", test))]
            PlaybackCommand::PlayAndroidSaf { uri, display_name } => {
                self.play_android_saf(&uri, &display_name);
            }
            PlaybackCommand::LocalLibraryPrepared(batch) => {
                self.finish_local_library_batch(batch);
            }
            PlaybackCommand::RestoreSession => self.restore_session(),
            PlaybackCommand::SaveBeforeExit(ack) => {
                self.save_before_exit();
                if let Some(tx) = ack {
                    let _ = tx.send(());
                }
            }
            PlaybackCommand::LoadResolved {
                generation,
                track,
                start,
                autoplay,
                fresh: _,
                resolved,
                loudness,
            } => self.on_load_resolved(generation, track, start, autoplay, resolved, loudness),
            PlaybackCommand::NextPrepared {
                attempt,
                expected_current_gen,
                next_gen,
                track,
                resolved,
            } => self.on_next_prepared(attempt, expected_current_gen, next_gen, track, resolved),
            PlaybackCommand::PersistDebounced(token) => {
                if self.state.core.persist_token == token {
                    self.persist_now();
                }
            }
            PlaybackCommand::RadioAheadFetched { track_id, tracks } => {
                self.radio_ahead = Some((track_id, tracks));
            }
            PlaybackCommand::RadioSimilarFetched { seed_id, result } => {
                if let Ok(list) = result {
                    let still_on_seed = self
                        .state
                        .current_track()
                        .is_some_and(|t| t.id.as_str() == seed_id);
                    if still_on_seed && self.state.status != Status::FindingSimilar {
                        let fresh = fresh_tracks(&self.state.queue, list);
                        if !fresh.is_empty() {
                            let next = self.state.queue.add_last(&fresh);
                            self.commit_queue(next);
                        }
                    }
                }
            }
            PlaybackCommand::EndOfQueueRadioFetched { generation, result } => {
                if self.state.core.generation == generation {
                    self.apply_similar(result);
                }
            }
            #[cfg(test)]
            PlaybackCommand::GetSnapshot(tx) => {
                let _ = tx.send(self.state.snapshot());
            }
        }
    }

    fn handle_native_event(&mut self, ev: AndroidEvent) {
        let mut current = self.state.core.generation;
        if let AndroidEvent::State { gen, .. } = &ev {
            if self.lookahead.staged_gen() == Some(*gen) {
                current = *gen;
            }
        }
        if !self.order.accept(&ev, current) {
            return;
        }
        if current != self.duration_generation {
            self.duration_generation = current;
            self.last_dur_secs = None;
        }
        match ev {
            AndroidEvent::State {
                gen,
                state,
                duration_ms,
                ..
            } => {
                // Consume a seamlessly transitioned pre-staged item exactly once.
                if self.lookahead.staged_gen() == Some(gen) {
                    let step = self.state.queue.next(true);
                    if step.action == Action::Play {
                        if let Some(next_track) = step.queue.current().map(|e| e.track.clone()) {
                            if self.lookahead.consume_auto_transition(
                                self.state.core.generation,
                                gen,
                                next_track.id.as_str(),
                            ) {
                                #[cfg(feature = "lifecycle-diagnostics")]
                                crate::lifecycle_diagnostics::event(
                                    "native_transition_consumed",
                                    self.snapshot_tx.borrow().diagnostic_revision,
                                    gen,
                                );
                                self.mark_current_podcast_ended();
                                self.emit_effect(UiEffect::NotifyEndpointSynced);
                                self.emit_effect(UiEffect::RestoreTransientPreset);
                                self.prepare_next_in_flight = None;
                                self.lookahead_failed_for = None;
                                self.high_water_gen = self.high_water_gen.max(gen);
                                self.state.core.generation = gen;
                                self.state.core.loaded = true;
                                self.state.core.retried = false;
                                self.state.core.fail_streak = 0;
                                self.state.core.ended = false;
                                self.state.core.resume_secs = 0.0;
                                self.state.core.play_tracker.reset();
                                self.state
                                    .core
                                    .scrobble_tracker
                                    .reset(crate::backend::scrobble::now_secs());
                                self.state.last_media_error = None;
                                self.paused_for_network_recovery = None;
                                self.state.position = 0.0;
                                self.state.duration = next_track.duration_ms as f64 / 1000.0;
                                self.last_dur_secs = None;
                                self.commit_queue_without_clearing_next(step.queue);
                            }
                        }
                    }
                }
                if duration_ms > 0 {
                    self.last_dur_secs = Some(duration_ms as f64 / 1000.0);
                }
                let mapped = match state {
                    0 => return,
                    1 => AudioState::Buffering,
                    2 => AudioState::Playing,
                    3 => AudioState::Paused,
                    4 => AudioState::Ended,
                    _ => return,
                };
                self.handle_audio_event(AudioEvent::State { g: gen, s: mapped });
                if let Some(dur) = self.last_dur_secs {
                    let pos = self.state.position;
                    self.handle_audio_event(AudioEvent::Time {
                        g: gen,
                        pos,
                        dur: Some(dur),
                    });
                }
            }
            AndroidEvent::Position { gen, pos_ms, .. } => {
                self.handle_audio_event(AudioEvent::Time {
                    g: gen,
                    pos: pos_ms as f64 / 1000.0,
                    dur: self.last_dur_secs,
                });
            }
            AndroidEvent::Error { gen, message, .. } => {
                let friendly = policy::friendly_playback_error(&message);
                self.state.last_media_error = Some(friendly);
                if gen == self.state.core.generation {
                    if let Some(track) = self.state.current_track() {
                        let at = self.state.position;
                        self.on_failure(gen, &track, at, message);
                        return;
                    }
                }
                self.handle_audio_event(AudioEvent::Error { g: gen, code: 1 });
            }
            AndroidEvent::SafPicked { uri, display_name } => {
                if !uri.is_empty() {
                    self.state.saf_picked = Some((uri.clone(), display_name.clone()));
                    #[cfg(any(target_os = "android", test))]
                    self.play_android_saf(&uri, &display_name);
                }
            }
            #[cfg(any(target_os = "android", test))]
            AndroidEvent::LocalLibraryJson { request_id, json } => {
                self.queue_local_library_json(request_id, json);
            }
            #[cfg(any(target_os = "android", test))]
            AndroidEvent::BackupResult {
                request_id,
                action,
                path,
                error,
            } => {
                crate::features::settings::backup::deliver_android_result(
                    request_id, action, path, error,
                );
            }
            AndroidEvent::Transport { action } => match action {
                1 => {
                    self.paused_for_network_recovery = None;
                    self.record_skip_if_early(self.state.position);
                    self.advance(false);
                }
                2 => {
                    self.paused_for_network_recovery = None;
                    self.previous();
                }
                3 if !self.state.status.is_active() => {
                    self.paused_for_network_recovery = None;
                    self.toggle_pause_from(PauseSource::Ui);
                }
                4 => {
                    #[cfg(any(target_os = "android", test))]
                    crate::features::player::set_snapshot_foreground(false);
                    #[cfg(target_os = "android")]
                    crate::android::set_edits_foreground(false);
                    #[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
                    crate::android::set_host_foreground(false);
                    self.save_before_exit();
                }
                5 if self.state.current_track().is_some() => {
                    self.emit_effect(UiEffect::OpenNowPlaying);
                }
                6 => {
                    // Ordered Activity resume: restore foreground ownership synchronously
                    // and wake background snapshot waiters before triggering reconciliation.
                    #[cfg(any(target_os = "android", test))]
                    crate::features::player::set_snapshot_foreground(true);
                    #[cfg(target_os = "android")]
                    crate::android::set_edits_foreground(true);
                    #[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
                    crate::android::set_host_foreground(true);
                    self.emit_effect(UiEffect::ReconcileSnapshot);
                    if let Some((gen, track, at)) = self.paused_for_network_recovery.take() {
                        if gen == self.state.core.generation
                            && self.state.status == Status::Paused
                            && self.state.current_track().is_some_and(|t| t.id == track.id)
                        {
                            let recovery_gen = self.bump_generation();
                            #[cfg(feature = "lifecycle-diagnostics")]
                            crate::lifecycle_diagnostics::event(
                                "network_recovery_attempt",
                                self.snapshot_tx.borrow().diagnostic_revision,
                                recovery_gen,
                            );
                            self.state.core.retried = true;
                            self.set_status(Status::Loading);
                            self.spawn_load_task(recovery_gen, track, at, true, true);
                        }
                    }
                }
                8 => {
                    // Connectivity return / Doze exit: never alter foreground visibility or
                    // emit UI reconciliation while hidden. Only retry eligible paused playback.
                    if let Some((gen, track, at)) = self.paused_for_network_recovery.take() {
                        if gen == self.state.core.generation
                            && self.state.status == Status::Paused
                            && self.state.current_track().is_some_and(|t| t.id == track.id)
                        {
                            let recovery_gen = self.bump_generation();
                            #[cfg(feature = "lifecycle-diagnostics")]
                            crate::lifecycle_diagnostics::event(
                                "network_recovery_attempt",
                                self.snapshot_tx.borrow().diagnostic_revision,
                                recovery_gen,
                            );
                            self.state.core.retried = true;
                            self.set_status(Status::Loading);
                            self.spawn_load_task(recovery_gen, track, at, true, true);
                        }
                    }
                }
                7 => {
                    // Explicit task removal from Android Recents (when setting is enabled):
                    // preserve the current track/queue/position, cancel lookahead and pending
                    // network recovery, invalidate delayed callbacks by advancing generation
                    // above high_water_gen, sync the shared play_request ticket, and persist
                    // the session without restarting playback.
                    self.paused_for_network_recovery = None;
                    self.invalidate_lookahead();
                    self.bump_generation();
                    self.bump_play_request();
                    self.state.core.loaded = false;
                    if self.state.status.is_active()
                        || matches!(self.state.status, Status::Loading | Status::FindingSimilar)
                    {
                        self.state.status = Status::Paused;
                        self.emit_effect(UiEffect::NotifyEnginePaused);
                    }
                    self.publish_snapshot();
                    self.save_before_exit();
                }
                _ => {}
            },
        }
    }

    fn queue_local_library_json(&mut self, request_id: u64, json: String) {
        #[cfg(all(target_os = "android", debug_assertions))]
        eprintln!(
            "R4Scan actor_receive request={request_id} bytes={} thread={:?}",
            json.len(),
            std::thread::current().id()
        );
        if !self.local_scan_workers.contains_key(&request_id) {
            let (batch_tx, mut batch_rx) = mpsc::unbounded_channel::<String>();
            let cmd_tx = self.cmd_tx.clone();
            let covers_dir = api::data_dir().join("covers");
            tokio::spawn(async move {
                while let Some(json) = batch_rx.recv().await {
                    let result = tokio::task::spawn_blocking({
                        let covers_dir = covers_dir.clone();
                        move || {
                            crate::backend::android_local::prepare_payload(
                                request_id,
                                &json,
                                &covers_dir,
                            )
                        }
                    })
                    .await;
                    let batch = match result {
                        Ok(Ok(batch)) => batch,
                        Ok(Err(error)) => PreparedLibraryBatch {
                            request_id,
                            complete: true,
                            error: Some(error),
                            ..Default::default()
                        },
                        Err(error) => PreparedLibraryBatch {
                            request_id,
                            complete: true,
                            error: Some(format!("Local library processing failed: {error}")),
                            ..Default::default()
                        },
                    };
                    let complete = batch.complete;
                    #[cfg(all(target_os = "android", debug_assertions))]
                    eprintln!(
                        "R4Scan actor_prepared request={request_id} items={} complete={complete} error={} thread={:?}",
                        batch.items.len(),
                        batch.error.is_some(),
                        std::thread::current().id()
                    );
                    if cmd_tx
                        .send(PlaybackCommand::LocalLibraryPrepared(batch))
                        .is_err()
                        || complete
                    {
                        break;
                    }
                }
            });
            self.local_scan_workers.insert(request_id, batch_tx);
        }
        if let Some(worker) = self.local_scan_workers.get(&request_id) {
            let _ = worker.send(json);
        }
    }

    fn finish_local_library_batch(&mut self, batch: PreparedLibraryBatch) {
        let request_id = batch.request_id;
        let accumulated = self.local_scan_accumulators.entry(request_id).or_default();
        for item in batch.items {
            if accumulated.seen.insert(item.track.id.clone()) {
                accumulated.uris.push((item.track.id.to_string(), item.uri));
                accumulated.tracks.push(item.track);
                accumulated.details.push(item.details);
            }
        }
        for (legacy_id, canonical_id) in batch.legacy_aliases {
            accumulated
                .legacy_aliases
                .entry(legacy_id)
                .or_insert(canonical_id);
        }
        if !batch.complete {
            return;
        }
        self.local_scan_workers.remove(&request_id);
        let accumulated = self
            .local_scan_accumulators
            .remove(&request_id)
            .unwrap_or_default();
        let seen_ids: Vec<Id> = accumulated.seen.iter().cloned().collect();
        let seen: HashSet<Id> = seen_ids.iter().cloned().collect();
        let legacy_aliases: Vec<(Id, Id)> = accumulated
            .legacy_aliases
            .iter()
            .filter(|(_, canonical_id)| seen.contains(*canonical_id))
            .map(|(legacy_id, canonical_id)| (legacy_id.clone(), canonical_id.clone()))
            .collect();
        let canonical_tracks: HashMap<Id, Track> = accumulated
            .tracks
            .iter()
            .map(|track| (track.id.clone(), track.clone()))
            .collect();
        let queue_aliases: HashMap<Id, Track> = legacy_aliases
            .iter()
            .filter_map(|(legacy_id, canonical_id)| {
                canonical_tracks
                    .get(canonical_id)
                    .map(|track| (legacy_id.clone(), track.clone()))
            })
            .collect();
        if !queue_aliases.is_empty() {
            let next = self.state.queue.remap_tracks(&queue_aliases);
            if next != self.state.queue {
                self.commit_queue(next);
            }
        }
        #[cfg(target_os = "android")]
        let uri_error = if accumulated.uris.is_empty() {
            None
        } else {
            super::try_register_android_uris(&accumulated.uris)
                .err()
                .map(|_| {
                    eprintln!("D07: android-uris.json persist failed");
                    "uri_persist_failed".to_owned()
                })
        };
        #[cfg(not(target_os = "android"))]
        let uri_error: Option<String> = None;
        #[cfg(all(target_os = "android", debug_assertions))]
        eprintln!(
            "R4Scan actor_emit request={request_id} tracks={} thread={:?}",
            accumulated.tracks.len(),
            std::thread::current().id()
        );
        self.emit_effect(UiEffect::LocalLibraryBatch {
            request_id,
            tracks: accumulated.tracks,
            details: accumulated.details,
            seen_ids,
            legacy_aliases,
            reconcile_groups: batch.reconcile_groups,
            complete: true,
            permission_denied: batch.permission_denied,
            error: batch.error.or(uri_error),
        });
    }

    fn handle_audio_event(&mut self, event: AudioEvent) {
        if let Some(g) = event.generation() {
            if g != self.state.core.generation {
                return;
            }
        }
        match event {
            AudioEvent::Time { pos, dur, .. } => self.on_time(pos, dur),
            AudioEvent::State { s, .. } => self.on_state(s),
            AudioEvent::Error { g, .. } => {
                if let Some(track) = self.state.current_track() {
                    let at = self.state.position;
                    self.on_failure(g, &track, at, MediaError::Unavailable.user_message());
                }
            }
            AudioEvent::Vol { v, muted } => {
                self.state.volume = v;
                self.state.muted = muted;
            }
            AudioEvent::FxFailed => {
                self.emit_effect(UiEffect::ToastError(t("fx.error.unavailable")));
            }
            AudioEvent::Devices { list } => {
                self.state.output_devices = list.clone();
                let selected = self.stores.settings().get().output_device.clone();
                if super::events::fallback_to_default_device(&selected, &list) {
                    let _ = self
                        .stores
                        .settings()
                        .update(|s| s.apply(store::SettingsChange::OutputDevice(String::new())));
                    self.backend.set_output_device("");
                }
            }
            AudioEvent::DebugDevices { .. } => {}
            AudioEvent::DeviceLost => {
                let s = self.stores.settings().get();
                if s.pause_on_device_change {
                    self.pause_from(PauseSource::DeviceLost);
                }
                if super::events::fallback_to_default_device(
                    &s.output_device,
                    &self.state.output_devices,
                ) {
                    let _ = self.stores.settings().update(|cur| {
                        cur.apply(store::SettingsChange::OutputDevice(String::new()))
                    });
                    self.backend.set_output_device("");
                    self.emit_effect(UiEffect::Toast(t("player.output.fallback")));
                }
            }
        }
    }

    fn on_time(&mut self, pos: f64, dur: Option<f64>) {
        self.state.position = pos;
        if let Some(d) = dur {
            if (self.state.duration - d).abs() > 0.5 {
                self.state.duration = d;
            }
        }
        let effective_dur = dur.unwrap_or(self.state.duration);
        self.on_play_tick(pos, effective_dur);
        if effective_dur > 0.0 && effective_dur - pos <= 25.0 {
            self.maybe_prepare_next();
        }
        let now = library::now_ms();
        if policy::persist_due(now, self.state.core.last_persist_ms) {
            self.persist_now();
        }
        // P07: `RefreshFxOverlay` only drives the desktop media-keys overlay when speed != 1.
        // Skip entirely on Android and coalesce to at most one in-flight item elsewhere.
        #[cfg(not(target_os = "android"))]
        if self
            .fx_overlay_pending
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            self.emit_effect(UiEffect::RefreshFxOverlay(pos));
        }
        #[cfg(target_os = "android")]
        let _ = pos;
    }

    fn on_state(&mut self, state: AudioState) {
        let active = self.state.status.is_active();
        match state {
            AudioState::Playing => {
                self.paused_for_network_recovery = None;
                self.state.last_media_error = None;
                self.set_status(Status::Playing);
                self.set_playing(true);
                self.emit_effect(UiEffect::NotifyPlaybackStarted);
                self.state.core.fail_streak = 0;
                self.state.core.retried = false;
                self.maybe_prepare_next();
            }
            AudioState::Buffering if active => {
                self.set_playing(false);
                self.set_status(Status::Buffering);
            }
            AudioState::Paused if active || self.state.status == Status::Loading => {
                self.set_playing(false);
                self.set_status(Status::Paused);
                self.emit_effect(UiEffect::NotifyEnginePaused);
                self.persist_now();
            }
            AudioState::Ended if super::sleep::take_end_of_track_armed() => {
                self.emit_effect(UiEffect::ClearSleep);
                self.pause_from(PauseSource::Ui);
            }
            AudioState::Ended => {
                self.set_playing(false);
                self.mark_current_podcast_ended();
                self.emit_effect(UiEffect::NotifyEndpointSynced);
                self.advance(true);
            }
            _ => {}
        }
    }

    fn set_status(&mut self, status: Status) {
        if status == Status::Playing {
            self.state.core.ended = false;
        }
        self.state.status = status;
    }

    fn commit_queue_without_clearing_next(&mut self, next: Queue) {
        let changed_track = next.current().map(|e| e.track.id.clone())
            != self.state.queue.current().map(|e| e.track.id.clone());
        let (can_next, can_prev) = (
            !next.is_empty()
                && (next.current_index().is_some_and(|i| i + 1 < next.len())
                    || matches!(next.repeat(), Repeat::All)),
            !next.is_empty(),
        );
        self.state.queue = next;
        self.backend.set_capabilities(can_next, can_prev);
        if changed_track {
            self.paused_for_network_recovery = None;
            self.clear_ab_loop();
        }
        self.schedule_persist();
    }

    fn invalidate_lookahead(&mut self) {
        self.prepare_next_in_flight = None;
        self.lookahead_failed_for = None;
        if self.lookahead.staged_gen().is_some() {
            self.lookahead.invalidate();
            self.backend.clear_next_item();
        }
    }

    fn maybe_prepare_next(&mut self) {
        if self.state.status != Status::Playing {
            return;
        }
        let current_gen = self.state.core.generation;
        if current_gen == 0
            || self.lookahead.staged_gen().is_some()
            || self
                .prepare_next_in_flight
                .is_some_and(|(g, _)| g == current_gen)
        {
            return;
        }
        if self.state.queue.repeat() == Repeat::One {
            return;
        }
        let step = self.state.queue.next(true);
        if step.action != Action::Play {
            return;
        }
        let Some(next_track) = step.queue.current().map(|e| e.track.clone()) else {
            return;
        };
        // Skip speculative lookahead where explicit load semantics differ (live radio,
        // podcasts with custom speed/resume, missing local files) or where this exact
        // `(current_gen, track_id)` pair already failed lookahead once.
        if crate::backend::provider::is_radio_id(&next_track.id)
            || crate::backend::provider::is_podcast_id(&next_track.id)
            || (next_track.is_local()
                && self
                    .stores
                    .library()
                    .get()
                    .is_missing_local(next_track.id.as_str()))
            || self
                .lookahead_failed_for
                .as_ref()
                .is_some_and(|(g, id)| *g == current_gen && id == next_track.id.as_str())
        {
            return;
        }
        let next_gen = self.high_water_gen.max(current_gen) + 1;
        self.lookahead_next_attempt = self.lookahead_next_attempt.saturating_add(1);
        let attempt = self.lookahead_next_attempt;
        self.prepare_next_in_flight = Some((current_gen, attempt));
        let quality = self.stores.settings().get().quality();
        let resolver = self.resolver.clone();
        let cmd_tx = self.cmd_tx.clone();
        tokio::spawn(async move {
            let resolved = resolver.resolve(next_track.clone(), false, quality).await;
            let _ = cmd_tx.send(PlaybackCommand::NextPrepared {
                attempt,
                expected_current_gen: current_gen,
                next_gen,
                track: next_track,
                resolved,
            });
        });
    }

    fn on_next_prepared(
        &mut self,
        attempt: u64,
        expected_current_gen: u64,
        next_gen: u64,
        track: Track,
        resolved: ResolvedStream,
    ) {
        if self.prepare_next_in_flight != Some((expected_current_gen, attempt)) {
            return;
        }
        self.prepare_next_in_flight = None;
        if expected_current_gen != self.state.core.generation
            || self.state.status != Status::Playing
            || self.state.queue.repeat() == Repeat::One
        {
            return;
        }
        let step = self.state.queue.next(true);
        if step.action != Action::Play
            || step.queue.current().is_none_or(|e| e.track.id != track.id)
        {
            return;
        }
        let url = match resolved {
            ResolvedStream::DirectUri { url } | ResolvedStream::Url { url, .. } => url,
            ResolvedStream::MissingLocal | ResolvedStream::Error { .. } => {
                self.lookahead_failed_for = Some((expected_current_gen, track.id.to_string()));
                return;
            }
        };
        if self
            .lookahead
            .stage(expected_current_gen, next_gen, track.id.as_str())
        {
            self.high_water_gen = self.high_water_gen.max(next_gen);
            self.backend
                .set_next_item(expected_current_gen, next_gen, &url, &track);
        }
    }

    fn commit_queue(&mut self, next: Queue) {
        self.invalidate_lookahead();
        self.commit_queue_without_clearing_next(next);
    }

    #[cfg(any(target_os = "android", test))]
    fn play_android_saf(&mut self, uri: &str, display_name: &str) {
        let id = format!("android-uri-{}", uuid::Uuid::new_v4());
        #[cfg(target_os = "android")]
        super::register_android_uri(&id, uri);
        let _ = uri;
        let tr = Track {
            id: crate::model::Id::from(id),
            title: if display_name.is_empty() {
                "SAF Audio File".into()
            } else {
                display_name.into()
            },
            artists: vec![crate::model::ArtistRef {
                id: crate::model::Id::from(""),
                name: "Android SAF content://".into(),
            }],
            album: None,
            duration_ms: 0,
            cover: None,
            explicit: false,
            license: None,
            ia_source: None,
        };
        self.play_now(&[tr], 0);
    }

    fn bump_generation(&mut self) -> u64 {
        self.high_water_gen = self.high_water_gen.max(self.state.core.generation) + 1;
        self.state.core.generation = self.high_water_gen;
        self.high_water_gen
    }

    fn bump_play_request(&mut self) -> u64 {
        let next = self.play_request.fetch_add(1, Ordering::AcqRel) + 1;
        self.state.core.play_request = next;
        next
    }

    fn play_now(&mut self, tracks: &[Track], start: usize) {
        self.emit_effect(UiEffect::RestoreTransientPreset);
        self.bump_play_request();
        let next = self.state.queue.play_now(tracks, start, fresh_seed());
        let empty = next.is_empty();
        self.commit_queue(next);
        if empty {
            self.stop_engine();
        } else {
            self.start_current(0.0, true);
        }
    }

    fn play_now_at(&mut self, tracks: &[Track], secs: f64, autoplay: bool) {
        self.emit_effect(UiEffect::RestoreTransientPreset);
        self.bump_play_request();
        let next = self.state.queue.play_now(tracks, 0, fresh_seed());
        let empty = next.is_empty();
        self.commit_queue(next);
        if empty {
            self.stop_engine();
        } else {
            self.start_current(secs, autoplay);
        }
    }

    fn replace_upcoming(&mut self, tracks: &[Track]) {
        let next = self.state.queue.clear_upcoming().add_last(tracks);
        self.commit_queue(next);
        self.prefetch_next();
    }

    fn add_tracks(&mut self, tracks: &[Track], next: bool) {
        if tracks.is_empty() {
            return;
        }
        let was_empty = self.state.queue.is_empty();
        let ended = self.state.core.ended && !self.state.status.is_active();
        let updated = if next {
            self.state.queue.add_next(tracks)
        } else {
            self.state.queue.add_last(tracks)
        };
        self.commit_queue(updated);
        if was_empty {
            let step = self.state.queue.next(false);
            self.commit_queue(step.queue);
            self.start_current(0.0, true);
        } else if ended {
            self.advance(false);
        } else {
            self.prefetch_next();
        }
    }

    fn toggle_pause_from(&mut self, source: PauseSource) {
        let Some(track) = self.state.current_track() else {
            return;
        };
        let is_radio = crate::backend::provider::is_radio_id(&track.id);
        let is_podcast = crate::backend::provider::is_podcast_id(&track.id);
        let is_played = is_podcast
            && self
                .stores
                .podcasts()
                .get()
                .find_episode(&track.id)
                .is_some_and(|(_, e)| e.played);
        let loaded = self.state.core.loaded;
        let resume = self.state.core.resume_secs;
        let ended = self.state.core.ended;
        let position = self.state.position;
        match self.state.status {
            Status::Playing | Status::Buffering => self.pause_from(source),
            Status::Paused | Status::Idle => {
                self.state.core.ended = false;
                match super::controller::resume_action_on_play(
                    is_radio, is_podcast, is_played, ended, loaded,
                ) {
                    super::controller::ResumeOnPlay::RestartFromZero => self.restart(),
                    super::controller::ResumeOnPlay::ResumeLoaded => self.backend.play(),
                    super::controller::ResumeOnPlay::ReloadFromPos => {
                        self.start_current(if is_radio { 0.0 } else { resume.max(position) }, true)
                    }
                }
            }
            Status::Loading | Status::FindingSimilar => self.pause_from(source),
        }
    }

    fn pause_from(&mut self, source: PauseSource) {
        self.paused_for_network_recovery = None;
        if self.state.status.is_active() {
            if source != PauseSource::DeviceWatcher {
                self.emit_effect(UiEffect::NotifyPaused(source));
            }
            self.backend.pause();
            self.set_status(Status::Paused);
            self.persist_now();
        } else if matches!(self.state.status, Status::Loading | Status::FindingSimilar) {
            // Cancel in-flight autoplay resolution or end-of-queue lookup cleanly.
            self.invalidate_lookahead();
            self.bump_generation();
            self.bump_play_request();
            self.state.core.loaded = false;
            if source != PauseSource::DeviceWatcher {
                self.emit_effect(UiEffect::NotifyPaused(source));
            }
            self.backend.pause();
            self.set_status(Status::Paused);
            self.persist_now();
        }
    }

    fn advance(&mut self, auto: bool) {
        let step = self.state.queue.next(auto);
        self.commit_queue(step.queue);
        match step.action {
            Action::Play => self.start_current(0.0, true),
            Action::Restart => self.restart(),
            Action::Stop => self.on_queue_end(),
        }
    }

    fn previous(&mut self) {
        if policy::previous_restarts(self.state.position) {
            self.restart();
            return;
        }
        let step = self.state.queue.previous();
        self.commit_queue(step.queue);
        match step.action {
            Action::Play => self.start_current(0.0, true),
            Action::Restart | Action::Stop => self.restart(),
        }
    }

    fn restart(&mut self) {
        match policy::restart_plan(self.state.core.loaded, self.state.current_track().is_some()) {
            policy::Restart::Seek => {
                self.state.core.play_tracker.reset();
                self.state
                    .core
                    .scrobble_tracker
                    .reset(crate::backend::scrobble::now_secs());
                self.seek_to(0.0);
                self.backend.play();
                if let Some(tr) = self.state.current_track() {
                    let cfg = (*self.stores.settings().get()).clone();
                    self.resolver.notify_scrobble_now_playing(tr, cfg);
                }
            }
            policy::Restart::Reload => self.start_current(0.0, true),
            policy::Restart::Nothing => {}
        }
    }

    fn play_uid(&mut self, uid: u64) {
        let step = self.state.queue.play_uid(uid);
        self.commit_queue(step.queue);
        match step.action {
            Action::Play => self.start_current(0.0, true),
            Action::Restart => self.restart(),
            Action::Stop => {}
        }
    }

    fn seek_to(&mut self, seconds: f64) {
        if self
            .state
            .current_track()
            .is_some_and(|t| crate::backend::provider::is_radio_id(&t.id))
        {
            return;
        }
        let target = seek_target(seconds, 0.0, self.state.display_duration());
        self.state.core.play_tracker.on_seek(target);
        self.state.core.scrobble_tracker.on_seek(target);
        self.state.position = target;
        if self.state.core.loaded {
            if self.state.current_track().is_some_and(|t| {
                crate::backend::provider::is_podcast_id(&t.id) && api::podcast_is_no_range(&t.id)
            }) {
                self.emit_effect(UiEffect::Toast(t("podcasts.no_range_seek")));
                return;
            }
            self.backend.seek(target);
        } else {
            self.state.core.resume_secs = target;
        }
        self.schedule_persist();
    }

    fn set_volume(&mut self, volume: f64) {
        let (v, next_muted) = super::controller::apply_volume_step(volume, 0.0, self.state.muted);
        self.state.volume = v;
        if !next_muted && self.state.muted {
            self.set_muted(false);
        }
        self.backend.set_volume(v);
    }

    fn set_muted(&mut self, muted: bool) {
        self.state.muted = muted;
        self.backend.set_muted(muted);
    }

    fn toggle_ab_loop(&mut self) {
        if self.state.current_track().is_none() {
            return;
        }
        let next = self
            .state
            .ab_loop
            .toggle(self.state.position, self.state.display_duration());
        self.state.ab_loop = next;
        self.backend.set_ab_loop(next.active_range());
    }

    fn clear_ab_loop(&mut self) {
        if self.state.ab_loop != super::ab_loop::AbLoopState::Off {
            self.state.ab_loop = super::ab_loop::AbLoopState::Off;
            self.backend.set_ab_loop(None);
        }
    }

    fn remove_uid(&mut self, uid: u64) {
        let before = self.state.queue.clone();
        let was_active = self.state.status.is_active();
        self.commit_queue(before.remove(uid));
        match super::queue_edit::removal_outcome(&before, uid) {
            super::queue_edit::Removal::PlayFollowing => self.start_current(0.0, was_active),
            super::queue_edit::Removal::Stop => self.stop_engine(),
            super::queue_edit::Removal::Keep => {}
        }
    }

    fn move_uid_by(&mut self, uid: u64, delta: isize) {
        let q = &self.state.queue;
        let Some(from) = q.entries().iter().position(|e| e.uid == uid) else {
            return;
        };
        let to = from
            .saturating_add_signed(delta)
            .min(q.len().saturating_sub(1));
        let next = q.move_entry(from, to);
        self.commit_queue(next);
    }

    fn move_uid_before(&mut self, uid: u64, before: u64) {
        let q = &self.state.queue;
        let Some(to) = super::queue_edit::drop_index(q, uid, before) else {
            return;
        };
        let from = q.entries().iter().position(|e| e.uid == uid).unwrap_or(to);
        let next = q.move_entry(from, to);
        self.commit_queue(next);
    }

    fn clear_queue(&mut self) {
        if self.state.queue.current().is_some() && self.state.status != Status::Idle {
            let next = self.state.queue.clear_upcoming();
            self.commit_queue(next);
        } else {
            let next = self.state.queue.clear();
            self.commit_queue(next);
            self.stop_engine();
        }
    }

    fn start_current(&mut self, start_secs: f64, autoplay: bool) {
        let Some(track) = self.state.current_track() else {
            self.stop_engine();
            return;
        };
        self.high_water_gen = self.high_water_gen.max(self.state.core.generation) + 1;
        self.state.core.generation = self.high_water_gen;
        let generation = self.state.core.generation;
        self.prepare_next_in_flight = None;
        self.lookahead_failed_for = None;
        self.lookahead.on_explicit_load(generation);
        self.backend.clear_next_item();
        self.state.core.loaded = false;
        self.state.core.retried = false;
        self.state.core.play_tracker.reset();
        self.state
            .core
            .scrobble_tracker
            .reset(crate::backend::scrobble::now_secs());
        self.state.core.resume_secs = 0.0;
        self.state.core.ended = false;

        let mut effective_start = start_secs;
        if crate::backend::provider::is_podcast_id(&track.id) {
            api::podcast_clear_no_range(&track.id);
            let pod = self.stores.podcasts().get();
            if effective_start <= 0.0 {
                if let Some((_, ep)) = pod.find_episode(&track.id) {
                    if !ep.played && ep.resume_ms > 0 {
                        effective_start = ep.resume_ms as f64 / 1000.0;
                    }
                }
            }
            if let Some(sp) = pod.feed_speed_for_episode(&track.id) {
                if (f64::from(sp) - 1.0).abs() > 0.01 {
                    self.emit_effect(UiEffect::ApplyTransientSpeed(f64::from(sp)));
                } else {
                    self.emit_effect(UiEffect::RestoreTransientPreset);
                }
            } else {
                self.emit_effect(UiEffect::RestoreTransientPreset);
            }
        } else {
            self.emit_effect(UiEffect::RestoreTransientPreset);
        }

        self.state.position = effective_start;
        self.state.duration = track.duration_ms as f64 / 1000.0;
        self.set_status(Status::Loading);
        self.spawn_load_task(generation, track, effective_start, autoplay, false);
    }

    fn spawn_load_task(
        &self,
        generation: u64,
        track: Track,
        start: f64,
        autoplay: bool,
        fresh: bool,
    ) {
        let resolver = self.resolver.clone();
        let cmd_tx = self.cmd_tx.clone();
        let quality = self.stores.settings().get().quality();
        let is_missing_local = track.is_local()
            && self
                .stores
                .library()
                .get()
                .is_missing_local(track.id.as_str());

        tokio::spawn(async move {
            let resolved = if is_missing_local {
                ResolvedStream::MissingLocal
            } else {
                resolver.resolve(track.clone(), fresh, quality).await
            };
            let loudness = match &resolved {
                ResolvedStream::Url { is_local: true, .. }
                    if !crate::backend::provider::is_non_music_id(&track.id) =>
                {
                    resolver.local_loudness(track.id.to_string()).await
                }
                _ => None,
            };
            let _ = cmd_tx.send(PlaybackCommand::LoadResolved {
                generation,
                track,
                start,
                autoplay,
                fresh,
                resolved,
                loudness,
            });
        });
    }

    fn on_load_resolved(
        &mut self,
        generation: u64,
        track: Track,
        start: f64,
        autoplay: bool,
        resolved: ResolvedStream,
        loudness: Option<TrackLoudness>,
    ) {
        if self.state.core.generation != generation {
            return;
        }
        match resolved {
            ResolvedStream::DirectUri { url } => {
                self.state.core.loaded = true;
                self.emit_effect(UiEffect::SetTrackLoudness(TrackLoudness::default()));
                self.backend
                    .load(generation, &url, start, autoplay, Some(&track));
                if !autoplay {
                    self.set_status(Status::Paused);
                }
            }
            ResolvedStream::MissingLocal => {
                self.state.core.retried = true;
                self.on_failure(generation, &track, start, t("watched.missing_play_error"));
            }
            ResolvedStream::Url {
                url,
                via,
                loudness_lufs,
                is_local,
            } => {
                self.state.core.loaded = true;
                if crate::backend::provider::is_radio_id(&track.id) {
                    clear_radio_failure(track.id.as_str());
                    self.state.unavailable_radio.remove(track.id.as_str());
                }
                if let Some(via) = via.as_deref() {
                    if super::loader::take_fallback_toast(&mut self.state.core, generation) {
                        self.emit_effect(UiEffect::Toast(t_args(
                            "player.playing_via",
                            &[("source", via)],
                        )));
                    }
                }
                let track_loudness = if crate::backend::provider::is_non_music_id(&track.id) {
                    TrackLoudness::default()
                } else if is_local {
                    loudness.unwrap_or_default()
                } else {
                    loudness_lufs
                        .map(|l| TrackLoudness::from_lufs(l, None))
                        .unwrap_or_default()
                };
                self.emit_effect(UiEffect::SetTrackLoudness(track_loudness));
                self.backend
                    .load(generation, &url, start, autoplay, Some(&track));
                if autoplay {
                    let cfg = (*self.stores.settings().get()).clone();
                    if cfg.radio_click_counting {
                        if let Some(uuid) = track.id.strip_prefix("radio-") {
                            self.resolver.record_radio_click(uuid.to_owned());
                        }
                    }
                    self.resolver.notify_scrobble_now_playing(track, cfg);
                } else {
                    self.set_status(Status::Paused);
                }
                self.prefetch_next();
            }
            ResolvedStream::Error { message, is_local } => {
                if is_local {
                    self.state.core.retried = true;
                }
                self.on_failure(generation, &track, start, message);
            }
        }
    }

    fn on_failure(&mut self, generation: u64, track: &Track, start: f64, detail: String) {
        if self.state.core.generation != generation {
            return;
        }
        let step = policy::failure_step(self.state.core.retried, self.state.core.fail_streak);
        if step == Failure::Retry {
            self.state.core.retried = true;
            self.spawn_load_task(generation, track.clone(), start, true, true);
            return;
        }
        let transient_net = policy::is_transient_network_error(&detail);
        let friendly = policy::friendly_playback_error(&detail);
        self.state.last_media_error = Some(friendly.clone());
        self.state.core.fail_streak += 1;
        // Do not rapidly skip through the queue on a shared temporary connectivity issue;
        // pause on the current track so the user's queue position stays intact.
        let skipping = !transient_net
            && step == Failure::Skip
            && (!self.state.queue.upcoming().is_empty()
                || (self.state.queue.repeat() == Repeat::All && self.state.queue.len() > 1));
        let mut msg = format!("\"{}\": {friendly}", track.title);
        if skipping {
            msg = format!("{msg} {}", t("player.skipping"));
        }
        self.emit_effect(UiEffect::ToastError(msg));
        self.state.core.loaded = false;
        if !transient_net
            && crate::backend::provider::is_radio_id(&track.id)
            && record_radio_failure(track.id.as_str(), &detail)
        {
            self.state.unavailable_radio.insert(track.id.to_string());
        }
        if skipping {
            self.advance(false);
        } else {
            if transient_net {
                self.paused_for_network_recovery = Some((generation, track.clone(), start));
            }
            self.set_status(Status::Paused);
        }
    }

    fn prefetch_next(&mut self) {
        if self.state.queue.repeat() == Repeat::One {
            return;
        }
        let near_end = self.state.queue.upcoming().len() <= 1;
        let ids = online_ids(
            self.state.queue.upcoming().iter().map(|e| &e.track),
            PREFETCH_AHEAD,
        );
        let local_next: Vec<String> = self
            .state
            .queue
            .upcoming()
            .iter()
            .filter(|e| e.track.is_local())
            .take(PREFETCH_AHEAD)
            .map(|e| e.track.id.to_string())
            .collect();
        if !ids.is_empty() || !local_next.is_empty() {
            let quality = self.stores.settings().get().quality();
            self.resolver.prefetch_next(ids, local_next, quality);
        }
        if near_end {
            self.prefetch_radio();
        }
    }

    fn prefetch_radio(&mut self) {
        if self.state.queue.upcoming().len() > 1 || self.state.queue.repeat() != Repeat::Off {
            return;
        }
        let seed = self
            .state
            .queue
            .upcoming()
            .last()
            .map(|e| e.track.clone())
            .or_else(|| self.state.current_track());
        let Some(track) = seed else { return };
        if !self.stores.settings().get().autoplay_similar || track.is_local() {
            return;
        }
        let id = track.id.to_string();
        let known = self.radio_ahead.as_ref().is_some_and(|(i, _)| *i == id)
            || self.radio_ahead_for.as_deref() == Some(id.as_str());
        if known {
            return;
        }
        self.radio_ahead_for = Some(id.clone());
        let resolver = self.resolver.clone();
        let cmd_tx = self.cmd_tx.clone();
        tokio::spawn(async move {
            if let Ok(tracks) = resolver.radio_similar(id.clone()).await {
                let _ = cmd_tx.send(PlaybackCommand::RadioAheadFetched {
                    track_id: id,
                    tracks,
                });
            }
        });
    }

    fn queue_similar(&mut self, seed: Track) {
        if seed.is_local() {
            return;
        }
        let seed_id = seed.id.to_string();
        let resolver = self.resolver.clone();
        let cmd_tx = self.cmd_tx.clone();
        tokio::spawn(async move {
            let result = resolver.radio_similar(seed_id.clone()).await;
            let _ = cmd_tx.send(PlaybackCommand::RadioSimilarFetched { seed_id, result });
        });
    }

    fn on_queue_end(&mut self) {
        self.set_status(Status::Paused);
        self.backend.pause();
        self.state.core.ended = true;
        let settings = self.stores.settings().get();
        let Some(track) = self.state.current_track() else {
            return;
        };
        if !settings.autoplay_similar
            || track.is_local()
            || crate::backend::provider::is_non_music_id(&track.id)
        {
            return;
        }
        if let Some((id, list)) = self.radio_ahead.take() {
            if id == track.id.as_str() {
                self.apply_similar(Ok(list));
                return;
            }
            self.radio_ahead = Some((id, list));
        }
        self.set_status(Status::FindingSimilar);
        let generation = self.state.core.generation;
        let track_id = track.id.to_string();
        let resolver = self.resolver.clone();
        let cmd_tx = self.cmd_tx.clone();
        tokio::spawn(async move {
            let result = resolver.radio_similar(track_id).await;
            let _ = cmd_tx.send(PlaybackCommand::EndOfQueueRadioFetched { generation, result });
        });
    }

    fn apply_similar(&mut self, found: Result<Vec<Track>, String>) {
        let fresh = match found {
            Ok(list) => fresh_tracks(&self.state.queue, list),
            Err(e) => {
                self.emit_effect(UiEffect::ToastError(e));
                vec![]
            }
        };
        if fresh.is_empty() {
            self.set_status(Status::Paused);
            self.backend.pause();
            return;
        }
        let next = self.state.queue.add_last(&fresh);
        self.commit_queue(next);
        self.advance(false);
    }

    fn stop_engine(&mut self) {
        self.paused_for_network_recovery = None;
        self.prepare_next_in_flight = None;
        self.lookahead_failed_for = None;
        self.high_water_gen = self.high_water_gen.max(self.state.core.generation) + 1;
        self.state.core.generation = self.high_water_gen;
        self.lookahead.on_explicit_load(self.state.core.generation);
        self.backend.clear_next_item();
        self.state.core.loaded = false;
        self.state.core.resume_secs = 0.0;
        self.backend.stop();
        self.state.position = 0.0;
        self.state.duration = 0.0;
        self.set_status(Status::Idle);
    }

    fn set_playing(&mut self, playing: bool) {
        self.state.core.play_tracker.set_playing(playing);
        self.state.core.scrobble_tracker.set_playing(playing);
    }

    fn update_library(&mut self, f: impl FnOnce(&Library) -> Library) {
        if self.stores.library().update(f).is_err() {
            self.emit_effect(UiEffect::ToastError(t("error.store.write")));
        }
        self.state.library_rev = self.state.library_rev.saturating_add(1);
    }

    fn on_play_tick(&mut self, pos: f64, duration_secs: f64) {
        let play_hit = self.state.core.play_tracker.on_tick(pos, duration_secs);
        let scrobble_ts = self.state.core.scrobble_tracker.on_tick(pos, duration_secs);
        if play_hit {
            if let Some(track) = self.state.current_track() {
                let now = library::now_ms();
                self.update_library(|lib| lib.record_play(&track, now));
            }
        }
        if let Some(started_at) = scrobble_ts {
            if let Some(track) = self.state.current_track() {
                let cfg = (*self.stores.settings().get()).clone();
                self.resolver.record_scrobble(track, started_at, cfg);
            }
        }
        if let Some(track) = self.state.current_track() {
            if crate::backend::provider::is_podcast_id(track.id.as_ref()) {
                self.record_podcast_progress(track.id.as_ref(), pos, duration_secs);
            }
        }
    }

    fn record_podcast_progress(&mut self, id: &str, pos_secs: f64, duration_secs: f64) {
        let pos_ms = (pos_secs.max(0.0) * 1000.0).round() as u64;
        let dur_ms = (duration_secs.max(0.0) * 1000.0).round() as u64;
        let near_end =
            dur_ms > 0 && (pos_ms as f64 / dur_ms as f64) >= crate::store::podcasts::PLAYED_RATIO;
        if !near_end && pos_ms.abs_diff(self.state.last_podcast_saved_ms) < 5_000 {
            return;
        }
        self.state.last_podcast_saved_ms = pos_ms;
        let mut bumped = false;
        let newly_played =
            apply_podcast_progress_with(self.stores.podcasts(), id, pos_ms, dur_ms, || {
                bumped = true
            });
        if bumped {
            self.state.podcast_rev = self.state.podcast_rev.saturating_add(1);
        }
        if newly_played && self.stores.settings().get().podcast_delete_after_played {
            self.resolver.remove_podcast_download(id.to_owned());
        }
    }

    fn mark_current_podcast_ended(&mut self) {
        let Some(track) = self.state.current_track() else {
            return;
        };
        if !crate::backend::provider::is_podcast_id(track.id.as_ref()) {
            return;
        }
        let id = track.id.as_ref();
        let mut bumped = false;
        let newly_played =
            mark_podcast_ended_with(self.stores.podcasts(), id, track.duration_ms, || {
                bumped = true
            });
        if bumped {
            self.state.podcast_rev = self.state.podcast_rev.saturating_add(1);
        }
        if newly_played && self.stores.settings().get().podcast_delete_after_played {
            self.resolver.remove_podcast_download(id.to_owned());
        }
    }

    fn record_skip_if_early(&mut self, position: f64) {
        if !self.state.core.play_tracker.try_record_skip(position) {
            return;
        }
        if let Some(track) = self.state.current_track() {
            self.update_library(|lib| lib.record_skip(&track.id));
        }
    }

    fn schedule_persist(&mut self) {
        self.state.core.persist_token += 1;
        let token = self.state.core.persist_token;
        let cmd_tx = self.cmd_tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(policy::PERSIST_DEBOUNCE_MS)).await;
            let _ = cmd_tx.send(PlaybackCommand::PersistDebounced(token));
        });
    }

    fn persist_now(&mut self) {
        self.state.core.persist_token += 1;
        self.state.core.last_persist_ms = library::now_ms();
        let snapshot = (!self.state.queue.is_empty()).then(|| {
            let duration_ms = self
                .state
                .queue
                .current()
                .map_or(0, |e| e.track.duration_ms);
            self.state.queue.snapshot(policy::snapshot_position_ms(
                self.state.position,
                duration_ms,
            ))
        });
        self.update_library(|lib| lib.set_last_queue(snapshot));
    }

    fn save_before_exit(&mut self) {
        self.persist_now();
        self.stores.flush_all();
    }

    fn restore_session(&mut self) {
        if !self.state.queue.is_empty() || !self.stores.settings().get().resume_queue {
            return;
        }
        let lib = self.stores.library().get();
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
        self.commit_queue(queue);
        self.state.core.resume_secs = secs;
        self.state.position = secs;
        self.state.duration = duration;
    }

    fn finish_backup_restore(&mut self, committed: bool) {
        self.state.core.persist_token += 1;
        self.stop_engine();
        if committed {
            self.state.queue = Queue::default();
            self.state.position = 0.0;
            self.state.duration = 0.0;
            self.backend.set_capabilities(false, false);
            self.restore_session();
            // restore_session schedules a save; the imported file is already durable.
            self.state.core.persist_token += 1;
        }
    }
}

#[cfg(target_os = "android")]
mod android_impl {
    use super::*;
    use std::sync::OnceLock;

    struct AndroidPlaybackBackend;

    impl PlaybackBackend for AndroidPlaybackBackend {
        fn load(
            &self,
            generation: u64,
            uri: &str,
            start_secs: f64,
            autoplay: bool,
            track: Option<&Track>,
        ) {
            let (title, artist, album, artwork) = track
                .map(|t| {
                    (
                        t.title.to_string(),
                        t.artists_label(),
                        t.album
                            .as_ref()
                            .map(|a| a.title.to_string())
                            .unwrap_or_default(),
                        t.cover
                            .as_ref()
                            .map(|c| c.url.to_string())
                            .unwrap_or_default(),
                    )
                })
                .unwrap_or_else(|| {
                    (
                        "Whytify PoC".to_string(),
                        "Local Audio".to_string(),
                        String::new(),
                        String::new(),
                    )
                });
            crate::android::media3_load(
                generation,
                uri,
                autoplay,
                (start_secs.max(0.0) * 1000.0) as u64,
                &title,
                &artist,
                &album,
                &artwork,
            );
        }

        fn play(&self) {
            crate::android::media3_play();
        }

        fn pause(&self) {
            crate::android::media3_pause();
        }

        fn stop(&self) {
            crate::android::media3_stop();
        }

        fn seek(&self, seconds: f64) {
            crate::android::media3_seek((seconds.max(0.0) * 1000.0) as u64);
        }

        fn set_capabilities(&self, can_next: bool, can_prev: bool) {
            crate::android::media3_set_capabilities(can_next, can_prev);
        }

        fn set_next_item(
            &self,
            expected_current_gen: u64,
            next_gen: u64,
            uri: &str,
            track: &Track,
        ) {
            let album = track
                .album
                .as_ref()
                .map(|a| a.title.to_string())
                .unwrap_or_default();
            let artwork = track
                .cover
                .as_ref()
                .map(|c| c.url.to_string())
                .unwrap_or_default();
            crate::android::media3_set_next_item(
                expected_current_gen,
                next_gen,
                uri,
                &track.title,
                &track.artists_label(),
                &album,
                &artwork,
            );
        }

        fn clear_next_item(&self) {
            crate::android::media3_clear_next_item();
        }
    }

    struct AndroidStreamResolver;

    impl StreamResolver for AndroidStreamResolver {
        fn resolve(
            &self,
            track: Track,
            fresh: bool,
            quality: api::Quality,
        ) -> Pin<Box<dyn Future<Output = ResolvedStream> + Send>> {
            Box::pin(async move {
                if let Some(url) = super::super::loader::resolve_android_uri(track.id.as_str()) {
                    return ResolvedStream::DirectUri { url };
                }
                if let Some((ident, file)) = &track.ia_source {
                    crate::backend::providers::archive::register_source(&track.id, ident, file);
                }
                let result = if fresh {
                    match api::stream_fresh(&track.id, quality).await {
                        Err(e)
                            if !track.is_local()
                                && !crate::backend::provider::is_non_music_id(&track.id) =>
                        {
                            api::stream_fallback(&track, quality).await.map_err(|_| e)
                        }
                        other => other,
                    }
                } else {
                    api::stream(&track.id, quality).await
                };
                match result {
                    Ok(stream) => ResolvedStream::Url {
                        url: stream.url,
                        via: stream.via,
                        loudness_lufs: stream.loudness_lufs,
                        is_local: track.is_local(),
                    },
                    Err(e) => ResolvedStream::Error {
                        message: e.user_message(),
                        is_local: track.is_local(),
                    },
                }
            })
        }

        fn local_loudness(
            &self,
            track_id: String,
        ) -> Pin<Box<dyn Future<Output = Option<TrackLoudness>> + Send>> {
            Box::pin(async move { api::local_loudness(&track_id, true).await })
        }

        fn radio_similar(
            &self,
            track_id: String,
        ) -> Pin<Box<dyn Future<Output = Result<Vec<Track>, String>> + Send>> {
            Box::pin(async move { api::radio(&track_id).await.map_err(|e| e.user_message()) })
        }

        fn prefetch_next(
            &self,
            online_ids: Vec<String>,
            local_ids: Vec<String>,
            quality: api::Quality,
        ) {
            if !online_ids.is_empty() {
                api::prefetch(&online_ids, quality);
            }
            for id in local_ids {
                api::prefetch_local_loudness(&id);
            }
        }

        fn record_radio_click(&self, uuid: String) {
            api::radio_record_click(uuid);
        }

        fn notify_scrobble_now_playing(&self, track: Track, cfg: Settings) {
            api::notify_scrobble_now_playing(&track, cfg);
        }

        fn record_scrobble(&self, track: Track, started_at: u64, cfg: Settings) {
            api::record_scrobble(&track, started_at, cfg);
        }

        fn remove_podcast_download(&self, episode_id: String) {
            tokio::spawn(async move {
                let _ = api::remove_download(&episode_id).await;
            });
        }
    }

    static ANDROID_RUNTIME: OnceLock<PlaybackHandle> = OnceLock::new();

    /// Return the single process-wide Android playback runtime, starting it once on first call.
    pub fn android_runtime() -> &'static PlaybackHandle {
        ANDROID_RUNTIME.get_or_init(|| {
            let rx = crate::android::init_event_channel();
            let handle = PlaybackHandle::start_thread(
                Arc::new(AndroidPlaybackBackend),
                Arc::new(AndroidStreamResolver),
                StoreSource::Global,
                Some(rx),
            );
            handle.send(PlaybackCommand::RestoreSession);
            handle
        })
    }
}

#[cfg(target_os = "android")]
pub use android_impl::android_runtime;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::native_bridge::EventChannel;
    use std::sync::Mutex as StdMutex;

    #[derive(Clone, Debug, PartialEq)]
    enum BackendCall {
        Load {
            gen: u64,
            uri: String,
            start_secs: f64,
            autoplay: bool,
        },
        Play,
        Pause,
        Stop,
        Seek(f64),
        Capabilities(bool, bool),
    }

    #[derive(Default)]
    struct MockBackend {
        calls: StdMutex<Vec<BackendCall>>,
        next_items: StdMutex<Vec<(u64, u64, String)>>,
        clears: StdMutex<usize>,
    }

    impl MockBackend {
        fn take_calls(&self) -> Vec<BackendCall> {
            std::mem::take(&mut *self.calls.lock().unwrap())
        }

        fn loads(&self) -> Vec<(u64, String, f64, bool)> {
            self.calls
                .lock()
                .unwrap()
                .iter()
                .filter_map(|c| match c {
                    BackendCall::Load {
                        gen,
                        uri,
                        start_secs,
                        autoplay,
                    } => Some((*gen, uri.clone(), *start_secs, *autoplay)),
                    _ => None,
                })
                .collect()
        }
    }

    impl PlaybackBackend for MockBackend {
        fn load(
            &self,
            generation: u64,
            uri: &str,
            start_secs: f64,
            autoplay: bool,
            _track: Option<&Track>,
        ) {
            self.calls.lock().unwrap().push(BackendCall::Load {
                gen: generation,
                uri: uri.to_owned(),
                start_secs,
                autoplay,
            });
        }

        fn play(&self) {
            self.calls.lock().unwrap().push(BackendCall::Play);
        }

        fn pause(&self) {
            self.calls.lock().unwrap().push(BackendCall::Pause);
        }

        fn stop(&self) {
            self.calls.lock().unwrap().push(BackendCall::Stop);
        }

        fn seek(&self, seconds: f64) {
            self.calls.lock().unwrap().push(BackendCall::Seek(seconds));
        }

        fn set_capabilities(&self, can_next: bool, can_prev: bool) {
            self.calls
                .lock()
                .unwrap()
                .push(BackendCall::Capabilities(can_next, can_prev));
        }

        fn set_next_item(
            &self,
            expected_current_gen: u64,
            next_gen: u64,
            uri: &str,
            _track: &Track,
        ) {
            self.next_items
                .lock()
                .unwrap()
                .push((expected_current_gen, next_gen, uri.to_owned()));
        }

        fn clear_next_item(&self) {
            *self.clears.lock().unwrap() += 1;
        }
    }

    struct MockResolver;

    impl StreamResolver for MockResolver {
        fn resolve(
            &self,
            track: Track,
            _fresh: bool,
            _quality: api::Quality,
        ) -> Pin<Box<dyn Future<Output = ResolvedStream> + Send>> {
            Box::pin(async move {
                ResolvedStream::DirectUri {
                    url: format!("mock://{}", track.id),
                }
            })
        }
    }

    fn test_track(id: &str, duration_ms: u64) -> Track {
        Track {
            id: id.into(),
            title: id.into(),
            duration_ms,
            ..Default::default()
        }
    }

    fn temp_stores(prefix: &str) -> (std::path::PathBuf, StoreSource) {
        let dir = std::env::temp_dir().join(format!(
            "whytify_runtime_test_{prefix}_{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = Arc::new(Store::<Settings>::open(dir.clone()));
        let _ = settings.update(|s: &Settings| {
            let mut next = s.clone();
            next.resume_queue = true;
            next
        });
        let stores = StoreSource::Custom {
            library: Arc::new(Store::open(dir.clone())),
            settings,
            podcasts: Arc::new(Store::open(dir.clone())),
        };
        (dir, stores)
    }

    fn sync_snapshot(handle: &PlaybackHandle) -> PlaybackSnapshot {
        let (tx, rx) = oneshot::channel();
        handle.send(PlaybackCommand::GetSnapshot(tx));
        rx.blocking_recv().expect("actor alive")
    }

    fn wait_for_loads(backend: &MockBackend, expected: usize) -> Vec<(u64, String, f64, bool)> {
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            let loads = backend.loads();
            if loads.len() >= expected {
                return loads;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for {expected} loads, got {loads:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn playback_completion_advances_without_active_ui() {
        let (dir, stores) = temp_stores("no_ui");
        let backend = Arc::new(MockBackend::default());
        let channel = EventChannel::new();
        let rx = channel.subscribe();
        let handle =
            PlaybackHandle::start_thread(backend.clone(), Arc::new(MockResolver), stores, Some(rx));

        handle.send(PlaybackCommand::PlayNow {
            tracks: vec![test_track("t1", 20_000), test_track("t2", 20_000)],
            start: 0,
        });

        let loads = wait_for_loads(&backend, 1);
        assert_eq!(loads[0].0, 1);
        assert_eq!(loads[0].1, "mock://t1");

        // Simulate Media3 Playing -> Ended without any Dioxus UI mounted.
        channel.emit(AndroidEvent::State {
            gen: 1,
            sequence: 1,
            state: 2,
            duration_ms: 20_000,
        });
        channel.emit(AndroidEvent::State {
            gen: 1,
            sequence: 2,
            state: 4,
            duration_ms: 20_000,
        });

        let loads = wait_for_loads(&backend, 2);
        // `maybe_prepare_next()` may reserve `gen = 2` on `Playing` before `Ended` arrives,
        // so the explicit fallback advance is strictly greater than the prior generation.
        assert!(loads[1].0 > loads[0].0);
        assert_eq!(loads[1].1, "mock://t2");

        let snap = sync_snapshot(&handle);
        assert_eq!(snap.queue.current_index(), Some(1));
        assert_eq!(
            snap.queue.current().map(|e| e.track.id.as_str()),
            Some("t2")
        );
        drop(handle);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn playback_actor_queue_mutations_do_not_require_a_dioxus_runtime() {
        let (dir, stores) = temp_stores("queue_without_ui_runtime");
        let backend = Arc::new(MockBackend::default());
        let handle =
            PlaybackHandle::start_thread(backend.clone(), Arc::new(MockResolver), stores, None);

        handle.send(PlaybackCommand::AddLast {
            tracks: vec![test_track("local-1", 20_000), test_track("local-2", 20_000)],
        });

        let loads = wait_for_loads(&backend, 1);
        assert_eq!(loads[0].1, "mock://local-1");
        let snapshot = sync_snapshot(&handle);
        assert_eq!(snapshot.queue.len(), 2);
        assert_eq!(snapshot.queue.current_index(), Some(0));

        drop(handle);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn playback_actor_handles_native_errors_and_skip_translation_without_dioxus() {
        let (dir, stores) = temp_stores("native_error_without_ui_runtime");
        let backend = Arc::new(MockBackend::default());
        let channel = EventChannel::new();
        let rx = channel.subscribe();
        let handle =
            PlaybackHandle::start_thread(backend.clone(), Arc::new(MockResolver), stores, Some(rx));

        handle.send(PlaybackCommand::PlayNow {
            tracks: vec![test_track("error-1", 20_000), test_track("error-2", 20_000)],
            start: 0,
        });
        wait_for_loads(&backend, 1);

        channel.emit(AndroidEvent::Error {
            gen: 1,
            sequence: 1,
            message: "decoder failure".into(),
        });
        wait_for_loads(&backend, 2); // the actor retries once
        channel.emit(AndroidEvent::Error {
            gen: 1,
            sequence: 2,
            message: "decoder failure".into(),
        });
        let loads = wait_for_loads(&backend, 3); // translated error skips to the next track

        assert_eq!(loads[2].0, 2);
        assert_eq!(loads[2].1, "mock://error-2");
        assert_eq!(
            sync_snapshot(&handle)
                .queue
                .current()
                .map(|entry| entry.track.id.as_str()),
            Some("error-2")
        );

        drop(handle);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn repeat_all_advances_and_wraps_across_tracks() {
        let (dir, stores) = temp_stores("repeat_all");
        let backend = Arc::new(MockBackend::default());
        let channel = EventChannel::new();
        let rx = channel.subscribe();
        let handle =
            PlaybackHandle::start_thread(backend.clone(), Arc::new(MockResolver), stores, Some(rx));

        handle.send(PlaybackCommand::PlayNow {
            tracks: vec![
                test_track("a", 20_000),
                test_track("b", 20_000),
                test_track("c", 20_000),
            ],
            start: 0,
        });
        // Off -> All
        handle.send(PlaybackCommand::CycleRepeat);
        wait_for_loads(&backend, 1);

        let mut seq = 0u64;
        let mut active_gen = wait_for_loads(&backend, 1)[0].0;
        for (step_idx, expected_idx, expected_id) in [(1usize, 1, "b"), (2, 2, "c"), (3, 0, "a")] {
            seq += 1;
            channel.emit(AndroidEvent::State {
                gen: active_gen,
                sequence: seq,
                state: 2,
                duration_ms: 20_000,
            });
            seq += 1;
            channel.emit(AndroidEvent::State {
                gen: active_gen,
                sequence: seq,
                state: 4,
                duration_ms: 20_000,
            });
            let loads = wait_for_loads(&backend, step_idx + 1);
            assert!(loads[step_idx].0 > active_gen);
            active_gen = loads[step_idx].0;
            assert_eq!(loads[step_idx].1, format!("mock://{expected_id}"));
            let snap = sync_snapshot(&handle);
            assert_eq!(snap.queue.current_index(), Some(expected_idx));
            assert_eq!(snap.queue.repeat(), Repeat::All);
        }

        drop(handle);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn repeat_one_restarts_current_track_without_advancing() {
        let (dir, stores) = temp_stores("repeat_one");
        let backend = Arc::new(MockBackend::default());
        let channel = EventChannel::new();
        let rx = channel.subscribe();
        let handle =
            PlaybackHandle::start_thread(backend.clone(), Arc::new(MockResolver), stores, Some(rx));

        handle.send(PlaybackCommand::PlayNow {
            tracks: vec![test_track("a", 20_000), test_track("b", 20_000)],
            start: 0,
        });
        handle.send(PlaybackCommand::CycleRepeat); // Off -> All
        handle.send(PlaybackCommand::CycleRepeat); // All -> One
        wait_for_loads(&backend, 1);
        let _ = backend.take_calls();

        channel.emit(AndroidEvent::State {
            gen: 1,
            sequence: 1,
            state: 2,
            duration_ms: 20_000,
        });
        channel.emit(AndroidEvent::State {
            gen: 1,
            sequence: 2,
            state: 4,
            duration_ms: 20_000,
        });

        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            let calls = backend.calls.lock().unwrap().clone();
            if calls.contains(&BackendCall::Seek(0.0)) && calls.contains(&BackendCall::Play) {
                assert!(!calls.iter().any(|c| matches!(c, BackendCall::Load { .. })));
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for repeat-one restart, got {calls:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let snap = sync_snapshot(&handle);
        assert_eq!(snap.queue.current_index(), Some(0));
        assert_eq!(snap.queue.repeat(), Repeat::One);

        drop(handle);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stale_and_duplicate_completion_events_are_rejected() {
        let (dir, stores) = temp_stores("stale_dup");
        let backend = Arc::new(MockBackend::default());
        let channel = EventChannel::new();
        let rx = channel.subscribe();
        let handle =
            PlaybackHandle::start_thread(backend.clone(), Arc::new(MockResolver), stores, Some(rx));

        handle.send(PlaybackCommand::PlayNow {
            tracks: vec![
                test_track("t1", 20_000),
                test_track("t2", 20_000),
                test_track("t3", 20_000),
            ],
            start: 0,
        });
        wait_for_loads(&backend, 1);

        // Stale generation 99 and 0 must be ignored.
        channel.emit(AndroidEvent::State {
            gen: 99,
            sequence: 1,
            state: 4,
            duration_ms: 20_000,
        });
        assert_eq!(sync_snapshot(&handle).queue.current_index(), Some(0));

        // Valid Playing + Ended on gen=1 advances to t2 (gen=2).
        channel.emit(AndroidEvent::State {
            gen: 1,
            sequence: 2,
            state: 2,
            duration_ms: 20_000,
        });
        channel.emit(AndroidEvent::State {
            gen: 1,
            sequence: 3,
            state: 4,
            duration_ms: 20_000,
        });
        wait_for_loads(&backend, 2);

        // Duplicate Ended on gen=1 or out-of-order seq on gen=2 must not advance to t3.
        channel.emit(AndroidEvent::State {
            gen: 1,
            sequence: 4,
            state: 4,
            duration_ms: 20_000,
        });
        channel.emit(AndroidEvent::State {
            gen: 2,
            sequence: 5,
            state: 2,
            duration_ms: 20_000,
        });
        channel.emit(AndroidEvent::State {
            gen: 2,
            sequence: 5, // duplicate sequence
            state: 4,
            duration_ms: 20_000,
        });

        let snap = sync_snapshot(&handle);
        assert_eq!(snap.queue.current_index(), Some(1));
        assert_eq!(backend.loads().len(), 2);

        drop(handle);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn concurrent_ui_and_native_transport_commands_stay_consistent() {
        let (dir, stores) = temp_stores("concurrent");
        let backend = Arc::new(MockBackend::default());
        let channel = Arc::new(EventChannel::new());
        let rx = channel.subscribe();
        let handle =
            PlaybackHandle::start_thread(backend.clone(), Arc::new(MockResolver), stores, Some(rx));

        let tracks: Vec<Track> = (0..10)
            .map(|i| test_track(&format!("t{i}"), 30_000))
            .collect();
        handle.send(PlaybackCommand::PlayNow { tracks, start: 0 });
        handle.send(PlaybackCommand::CycleRepeat); // Off -> All
        wait_for_loads(&backend, 1);

        std::thread::scope(|scope| {
            for worker in 0..4 {
                let h = handle.clone();
                let ch = channel.clone();
                scope.spawn(move || {
                    for i in 0..25 {
                        match (worker + i) % 4 {
                            0 => h.send(PlaybackCommand::Next),
                            1 => h.send(PlaybackCommand::SeekTo(f64::from(i))),
                            2 => ch.emit(AndroidEvent::Transport { action: 1 }),
                            _ => h.send(PlaybackCommand::TogglePause(PauseSource::Ui)),
                        }
                    }
                });
            }
        });

        let snap = sync_snapshot(&handle);
        assert_eq!(snap.queue.len(), 10);
        assert!(snap.queue.current_index().is_some_and(|i| i < 10));
        assert_eq!(snap.queue.repeat(), Repeat::All);

        drop(handle);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn local_library_scan_batches_do_not_block_playback_commands() {
        let (dir, stores) = temp_stores("local_scan_actor");
        let backend = Arc::new(MockBackend::default());
        let channel = EventChannel::new();
        let rx = channel.subscribe();
        let handle =
            PlaybackHandle::start_thread(backend.clone(), Arc::new(MockResolver), stores, Some(rx));

        channel.emit(AndroidEvent::LocalLibraryJson {
            request_id: 91,
            json: r#"{"items":[{"uri":"content://media/external/audio/media/9","source_group":"media_store","display_name":"Artist - Offline Track.flac","duration_ms":90000,"source":"media_store"}],"complete":true,"reconcile_groups":["media_store"]}"#.to_owned(),
        });
        handle.send(PlaybackCommand::PlayNow {
            tracks: vec![test_track("online-during-scan", 30_000)],
            start: 0,
        });

        wait_for_loads(&backend, 1);
        assert_eq!(
            sync_snapshot(&handle)
                .queue
                .current()
                .map(|entry| entry.track.id.as_str()),
            Some("online-during-scan")
        );

        let effects = handle.effects_rx();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut imported = false;
        while std::time::Instant::now() < deadline {
            let next = effects.blocking_lock().try_recv();
            match next {
                Ok(UiEffect::LocalLibraryBatch {
                    tracks, complete, ..
                }) => {
                    assert!(complete);
                    assert_eq!(tracks.len(), 1);
                    assert_eq!(tracks[0].title.as_str(), "Offline Track");
                    imported = true;
                    break;
                }
                Ok(_) | Err(mpsc::error::TryRecvError::Empty) => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => panic!("local scan effect channel closed: {error}"),
            }
        }
        assert!(imported, "local library batch was not processed");

        drop(handle);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn session_state_persists_and_restores_idle_without_autoplay() {
        let (dir, stores) = temp_stores("session");
        {
            let backend = Arc::new(MockBackend::default());
            let handle = PlaybackHandle::start_thread(
                backend.clone(),
                Arc::new(MockResolver),
                stores.clone(),
                None,
            );
            handle.send(PlaybackCommand::PlayNow {
                tracks: vec![
                    test_track("s1", 60_000),
                    test_track("s2", 60_000),
                    test_track("s3", 60_000),
                ],
                start: 1,
            });
            wait_for_loads(&backend, 1);
            handle.send(PlaybackCommand::CycleRepeat); // Off -> All
            handle.send(PlaybackCommand::SeekTo(17.5));
            handle.save_before_exit_blocking();
        }

        let backend2 = Arc::new(MockBackend::default());
        let handle2 =
            PlaybackHandle::start_thread(backend2.clone(), Arc::new(MockResolver), stores, None);
        handle2.send(PlaybackCommand::RestoreSession);
        let snap = sync_snapshot(&handle2);

        assert_eq!(snap.queue.len(), 3);
        assert_eq!(snap.queue.current_index(), Some(1));
        assert_eq!(snap.queue.repeat(), Repeat::All);
        assert_eq!(snap.status, Status::Idle);
        assert!((snap.position - 17.5).abs() < 1e-6);
        assert!(backend2.loads().is_empty(), "restore must not autoplay");

        drop(handle2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn multiple_snapshot_subscribers_do_not_duplicate_event_consumers() {
        let (dir, stores) = temp_stores("single_consumer");
        let backend = Arc::new(MockBackend::default());
        let channel = EventChannel::new();
        let rx = channel.subscribe();
        let handle =
            PlaybackHandle::start_thread(backend.clone(), Arc::new(MockResolver), stores, Some(rx));

        let sub1 = handle.subscribe_snapshots();
        let sub2 = handle.subscribe_snapshots();

        handle.send(PlaybackCommand::PlayNow {
            tracks: vec![test_track("x1", 20_000), test_track("x2", 20_000)],
            start: 0,
        });
        wait_for_loads(&backend, 1);

        channel.emit(AndroidEvent::State {
            gen: 1,
            sequence: 1,
            state: 2,
            duration_ms: 20_000,
        });
        channel.emit(AndroidEvent::State {
            gen: 1,
            sequence: 2,
            state: 4,
            duration_ms: 20_000,
        });

        wait_for_loads(&backend, 2);
        let snap = sync_snapshot(&handle);
        assert_eq!(snap.queue.current_index(), Some(1));
        assert_eq!(backend.loads().len(), 2);
        assert_eq!(sub1.borrow().queue.current_index(), Some(1));
        assert_eq!(sub2.borrow().queue.current_index(), Some(1));

        drop(handle);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn next_track_preparation_stages_consumes_once_and_invalidates_on_queue_change() {
        let (dir, stores) = temp_stores("lookahead_stage_consume");
        let backend = Arc::new(MockBackend::default());
        let channel = EventChannel::new();
        let rx = channel.subscribe();
        let handle =
            PlaybackHandle::start_thread(backend.clone(), Arc::new(MockResolver), stores, Some(rx));

        handle.send(PlaybackCommand::PlayNow {
            tracks: vec![
                test_track("t1", 30_000),
                test_track("t2", 30_000),
                test_track("t3", 30_000),
            ],
            start: 0,
        });
        wait_for_loads(&backend, 1);

        // Starting playback triggers functional next-track preparation for t2.
        channel.emit(AndroidEvent::State {
            gen: 1,
            sequence: 1,
            state: 2,
            duration_ms: 30_000,
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while backend.next_items.lock().unwrap().is_empty() && std::time::Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        let staged = backend.next_items.lock().unwrap().clone();
        assert_eq!(staged.len(), 1);
        assert_eq!(staged[0].0, 1);
        let next_gen = staged[0].1;
        assert!(next_gen > 1);
        assert!(staged[0].2.contains("t2"));

        // Native transition to staged next_gen advances queue to t2 exactly once without reload.
        channel.emit(AndroidEvent::State {
            gen: next_gen,
            sequence: 2,
            state: 2,
            duration_ms: 30_000,
        });
        let deadline2 = std::time::Instant::now() + Duration::from_secs(2);
        let mut snap = sync_snapshot(&handle);
        while snap.queue.current_index() != Some(1) && std::time::Instant::now() < deadline2 {
            std::thread::sleep(Duration::from_millis(10));
            snap = sync_snapshot(&handle);
        }
        assert_eq!(snap.queue.current_index(), Some(1));
        assert_eq!(backend.loads().len(), 1);

        // Duplicate state event for the same generation must not advance again.
        channel.emit(AndroidEvent::State {
            gen: next_gen,
            sequence: 3,
            state: 2,
            duration_ms: 30_000,
        });
        let snap2 = sync_snapshot(&handle);
        assert_eq!(snap2.queue.current_index(), Some(1));

        // Changing repeat/queue invalidates any staged item.
        handle.send(PlaybackCommand::CycleRepeat);
        let _ = sync_snapshot(&handle);
        assert!(*backend.clears.lock().unwrap() >= 1);

        drop(handle);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn consecutive_prepared_transitions_never_reload_or_double_advance() {
        let (dir, stores) = temp_stores("lookahead_consecutive");
        let backend = Arc::new(MockBackend::default());
        let channel = EventChannel::new();
        let rx = channel.subscribe();
        let handle =
            PlaybackHandle::start_thread(backend.clone(), Arc::new(MockResolver), stores, Some(rx));

        handle.send(PlaybackCommand::PlayNow {
            tracks: vec![
                test_track("c1", 30_000),
                test_track("c2", 30_000),
                test_track("c3", 30_000),
                test_track("c4", 30_000),
            ],
            start: 0,
        });
        wait_for_loads(&backend, 1);

        let mut seq = 0u64;
        let mut active_gen = 1u64;
        for expected_idx in 1usize..=3 {
            seq += 1;
            channel.emit(AndroidEvent::State {
                gen: active_gen,
                sequence: seq,
                state: 2,
                duration_ms: 30_000,
            });
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            while backend.next_items.lock().unwrap().len() < expected_idx
                && std::time::Instant::now() < deadline
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            let staged = backend.next_items.lock().unwrap().clone();
            assert_eq!(staged.len(), expected_idx);
            let next_gen = staged[expected_idx - 1].1;
            assert!(next_gen > active_gen);
            assert!(staged[expected_idx - 1]
                .2
                .contains(&format!("c{}", expected_idx + 1)));

            seq += 1;
            channel.emit(AndroidEvent::State {
                gen: next_gen,
                sequence: seq,
                state: 2,
                duration_ms: 30_000,
            });
            let deadline2 = std::time::Instant::now() + Duration::from_secs(2);
            let mut snap = sync_snapshot(&handle);
            while snap.queue.current_index() != Some(expected_idx)
                && std::time::Instant::now() < deadline2
            {
                std::thread::sleep(Duration::from_millis(10));
                snap = sync_snapshot(&handle);
            }
            assert_eq!(snap.queue.current_index(), Some(expected_idx));
            assert_eq!(backend.loads().len(), 1);
            active_gen = next_gen;
        }

        drop(handle);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn snapshot_fg_test_guard() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
        LOCK.get_or_init(|| std::sync::Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn transient_network_pause_recovers_once_and_explicit_pause_cancels_recovery() {
        let _fg = snapshot_fg_test_guard();
        let (dir, stores) = temp_stores("net_recovery");
        let backend = Arc::new(MockBackend::default());
        let channel = EventChannel::new();
        let rx = channel.subscribe();
        let handle =
            PlaybackHandle::start_thread(backend.clone(), Arc::new(MockResolver), stores, Some(rx));

        handle.send(PlaybackCommand::PlayNow {
            tracks: vec![test_track("n1", 30_000), test_track("n2", 30_000)],
            start: 0,
        });
        wait_for_loads(&backend, 1);

        // First transient error triggers one immediate retry; second pauses in place.
        channel.emit(AndroidEvent::Error {
            gen: 1,
            sequence: 1,
            message: "ERROR_CODE_IO_NETWORK_CONNECTION_FAILED: UnknownHostException".into(),
        });
        wait_for_loads(&backend, 2);
        let _ = sync_snapshot(&handle);
        channel.emit(AndroidEvent::Error {
            gen: 1,
            sequence: 2,
            message: "ERROR_CODE_IO_NETWORK_CONNECTION_FAILED: UnknownHostException".into(),
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        let mut snap = sync_snapshot(&handle);
        while snap.status != Status::Paused && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
            snap = sync_snapshot(&handle);
        }
        assert_eq!(snap.status, Status::Paused);
        assert_eq!(snap.queue.current_index(), Some(0));

        // Network/Doze exit event triggers one bounded recovery attempt.
        channel.emit(AndroidEvent::Transport { action: 6 });
        wait_for_loads(&backend, 3);
        let _ = sync_snapshot(&handle);
        // Second trigger in the same episode does nothing (no loop).
        channel.emit(AndroidEvent::Transport { action: 6 });
        let _ = sync_snapshot(&handle);
        assert_eq!(backend.loads().len(), 3);

        // Explicit user pause clears any pending recovery.
        channel.emit(AndroidEvent::Error {
            gen: 1,
            sequence: 3,
            message: "ERROR_CODE_IO_NETWORK_CONNECTION_FAILED: UnknownHostException".into(),
        });
        let _ = sync_snapshot(&handle);
        handle.send(PlaybackCommand::Pause(PauseSource::Ui));
        let _ = sync_snapshot(&handle);
        channel.emit(AndroidEvent::Transport { action: 6 });
        let _ = sync_snapshot(&handle);
        assert_eq!(backend.loads().len(), 3);

        drop(handle);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn notification_tap_emits_open_now_playing_only_when_track_exists() {
        let (dir, stores) = temp_stores("notif_tap");
        let backend = Arc::new(MockBackend::default());
        let channel = EventChannel::new();
        let rx = channel.subscribe();
        let handle =
            PlaybackHandle::start_thread(backend.clone(), Arc::new(MockResolver), stores, Some(rx));

        let effects = handle.effects_rx();
        let drain_fx = || {
            let mut out = Vec::new();
            let mut rx = effects.blocking_lock();
            while let Ok(ev) = rx.try_recv() {
                out.push(ev);
            }
            out
        };

        // Idle: no track -> no OpenNowPlaying effect.
        channel.emit(AndroidEvent::Transport { action: 5 });
        let _ = sync_snapshot(&handle);
        assert!(drain_fx()
            .into_iter()
            .all(|e| e != UiEffect::OpenNowPlaying));

        // Loaded track: emits OpenNowPlaying without reloading or starting autoplay.
        handle.send(PlaybackCommand::PlayNow {
            tracks: vec![test_track("p1", 30_000)],
            start: 0,
        });
        wait_for_loads(&backend, 1);
        let _ = drain_fx();
        channel.emit(AndroidEvent::Transport { action: 5 });
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        let mut saw_open = false;
        while !saw_open && std::time::Instant::now() < deadline {
            saw_open = drain_fx()
                .into_iter()
                .any(|e| e == UiEffect::OpenNowPlaying);
            if !saw_open {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        assert!(saw_open, "expected OpenNowPlaying after notification tap");
        assert_eq!(backend.loads().len(), 1);

        drop(handle);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn task_removal_pauses_preserves_position_and_blocks_stale_callbacks() {
        let (dir, stores) = temp_stores("task_removed");
        let backend = Arc::new(MockBackend::default());
        let channel = EventChannel::new();
        let rx = channel.subscribe();
        let handle =
            PlaybackHandle::start_thread(backend.clone(), Arc::new(MockResolver), stores, Some(rx));

        handle.send(PlaybackCommand::PlayNow {
            tracks: vec![test_track("t1", 60_000), test_track("t2", 60_000)],
            start: 0,
        });
        wait_for_loads(&backend, 1);

        // Simulate active playback at 18.5 s.
        channel.emit(AndroidEvent::State {
            gen: 1,
            sequence: 1,
            state: 2,
            duration_ms: 60_000,
        });
        channel.emit(AndroidEvent::Position {
            gen: 1,
            sequence: 2,
            pos_ms: 18_500,
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        let mut snap_before = sync_snapshot(&handle);
        while (snap_before.status != Status::Playing || (snap_before.position - 18.5).abs() >= 0.01)
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(10));
            snap_before = sync_snapshot(&handle);
        }
        assert_eq!(snap_before.status, Status::Playing);
        assert!((snap_before.position - 18.5).abs() < 0.01);

        // Swipe away from Recents: native captures position and emits action=7.
        channel.emit(AndroidEvent::Transport { action: 7 });
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        let mut snap_after = sync_snapshot(&handle);
        while snap_after.status != Status::Paused && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
            snap_after = sync_snapshot(&handle);
        }
        assert_eq!(snap_after.status, Status::Paused);
        assert!((snap_after.position - 18.5).abs() < 0.01);
        assert_eq!(snap_after.queue.current_index(), Some(0));

        // Delayed STOPPED / position=0 callbacks for the old generation must not overwrite it.
        channel.emit(AndroidEvent::Position {
            gen: 1,
            sequence: 3,
            pos_ms: 0,
        });
        channel.emit(AndroidEvent::State {
            gen: 1,
            sequence: 4,
            state: 4,
            duration_ms: 60_000,
        });
        let snap_final = sync_snapshot(&handle);
        assert_eq!(snap_final.status, Status::Paused);
        assert_eq!(snap_final.queue.current_index(), Some(0));
        assert!((snap_final.position - 18.5).abs() < 0.01);

        // Ordinary pause/stop lifecycle (action=4) does not stop active playback.
        handle.send(PlaybackCommand::PlayNow {
            tracks: vec![test_track("t3", 60_000)],
            start: 0,
        });
        wait_for_loads(&backend, 2);
        let t3_gen = backend.loads().last().unwrap().0;
        channel.emit(AndroidEvent::State {
            gen: t3_gen,
            sequence: 5,
            state: 2,
            duration_ms: 60_000,
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        let mut snap_bg = sync_snapshot(&handle);
        while snap_bg.status != Status::Playing && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
            snap_bg = sync_snapshot(&handle);
        }
        channel.emit(AndroidEvent::Transport { action: 4 });
        let snap_bg_after = sync_snapshot(&handle);
        assert_eq!(snap_bg_after.status, Status::Playing);

        drop(handle);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn network_recovery_never_falsifies_foreground_and_resume_wakes_waiters() {
        let _fg = snapshot_fg_test_guard();
        let (dir, stores) = temp_stores("f06_fg_ownership");
        let backend = Arc::new(MockBackend::default());
        let channel = EventChannel::new();
        let rx = channel.subscribe();
        let handle =
            PlaybackHandle::start_thread(backend.clone(), Arc::new(MockResolver), stores, Some(rx));

        let fx = handle.effects_rx();
        let drain_fx = || {
            let mut guard = fx.try_lock().unwrap();
            let mut out = Vec::new();
            while let Ok(e) = guard.try_recv() {
                out.push(e);
            }
            out
        };

        // Start playback then stop Activity (action=4) -> background.
        handle.send(PlaybackCommand::PlayNow {
            tracks: vec![test_track("fg1", 60_000)],
            start: 0,
        });
        wait_for_loads(&backend, 1);
        let gen = backend.loads()[0].0;
        channel.emit(AndroidEvent::State {
            gen,
            sequence: 1,
            state: 2,
            duration_ms: 60_000,
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while sync_snapshot(&handle).status != Status::Playing
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = drain_fx();

        channel.emit(AndroidEvent::Transport { action: 4 });
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while crate::features::player::is_snapshot_foreground()
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!crate::features::player::is_snapshot_foreground());

        // Connectivity / Doze recovery (action=8) while hidden must keep foreground=false
        // and must not emit UiEffect::ReconcileSnapshot.
        channel.emit(AndroidEvent::Transport { action: 8 });
        std::thread::sleep(Duration::from_millis(30));
        let _ = sync_snapshot(&handle);
        assert!(!crate::features::player::is_snapshot_foreground());
        assert!(drain_fx()
            .into_iter()
            .all(|e| e != UiEffect::ReconcileSnapshot));

        // Register a waiter BEFORE resume (action=6) to verify F08 wakeup without new snapshot.
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let woken = rt.block_on(async {
            let notify = crate::features::player::snapshot_fg_notified();
            tokio::pin!(notify);
            // Poll once to register waiter.
            assert!(futures_util::poll!(&mut notify).is_pending());

            // Ordered Activity resume (action=6) sets foreground=true, emits ReconcileSnapshot,
            // and wakes the waiting snapshot consumer immediately.
            channel.emit(AndroidEvent::Transport { action: 6 });
            tokio::time::timeout(Duration::from_secs(2), &mut notify)
                .await
                .is_ok()
        });
        assert!(woken, "resume did not wake background snapshot waiter");
        assert!(crate::features::player::is_snapshot_foreground());
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        let mut saw_reconcile = false;
        while !saw_reconcile && std::time::Instant::now() < deadline {
            saw_reconcile = drain_fx()
                .into_iter()
                .any(|e| e == UiEffect::ReconcileSnapshot);
            if !saw_reconcile {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        assert!(saw_reconcile);

        drop(handle);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn d02_backup_prepare_rejects_overlap_and_stale_finish_cannot_resume() {
        let (dir, stores) = temp_stores("d02_overlap");
        let backend = Arc::new(MockBackend::default());
        let channel = EventChannel::new();
        let rx = channel.subscribe();
        let handle =
            PlaybackHandle::start_thread(backend, Arc::new(MockResolver), stores, Some(rx));

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            // Prepare op 10 succeeds.
            let (tx1, rx1) = tokio::sync::oneshot::channel();
            handle.send(PlaybackCommand::BackupPrepare {
                op_id: 10,
                ack: tx1,
            });
            assert!(rx1.await.unwrap());

            // Overlapping prepare op 11 must be rejected.
            let (tx2, rx2) = tokio::sync::oneshot::channel();
            handle.send(PlaybackCommand::BackupPrepare {
                op_id: 11,
                ack: tx2,
            });
            assert!(!rx2.await.unwrap());

            // Stale finish for op 99 must NOT unsuspend op 10.
            let (ftx_stale, frx_stale) = tokio::sync::oneshot::channel();
            handle.send(PlaybackCommand::BackupFinish {
                op_id: 99,
                committed: false,
                ack: ftx_stale,
            });
            frx_stale.await.unwrap();

            // Verify still suspended: another prepare (op 12) is still rejected.
            let (tx3, rx3) = tokio::sync::oneshot::channel();
            handle.send(PlaybackCommand::BackupPrepare {
                op_id: 12,
                ack: tx3,
            });
            assert!(!rx3.await.unwrap());

            // Matching finish for op 10 resumes the actor cleanly without autoplay.
            let (ftx_ok, frx_ok) = tokio::sync::oneshot::channel();
            handle.send(PlaybackCommand::BackupFinish {
                op_id: 10,
                committed: true,
                ack: ftx_ok,
            });
            frx_ok.await.unwrap();
            assert!(!handle.snapshot_rx.borrow().status.is_active());

            // Actor is usable again for a subsequent restore attempt (op 13).
            let (tx4, rx4) = tokio::sync::oneshot::channel();
            handle.send(PlaybackCommand::BackupPrepare {
                op_id: 13,
                ack: tx4,
            });
            assert!(rx4.await.unwrap());

            // Failed restore (committed=false) also releases suspension safely.
            let (ftx_fail, frx_fail) = tokio::sync::oneshot::channel();
            handle.send(PlaybackCommand::BackupFinish {
                op_id: 13,
                committed: false,
                ack: ftx_fail,
            });
            frx_fail.await.unwrap();
            assert!(!handle.snapshot_rx.borrow().status.is_active());
        });

        drop(handle);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn p07_one_hour_of_ticks_never_accumulates_unbounded_overlay_effects() {
        let (dir, stores) = temp_stores("p07_bounded_fx");
        let backend = Arc::new(MockBackend::default());
        let channel = EventChannel::new();
        let rx = channel.subscribe();
        let handle =
            PlaybackHandle::start_thread(backend.clone(), Arc::new(MockResolver), stores, Some(rx));

        handle.send(PlaybackCommand::PlayNow {
            tracks: vec![test_track("p07", 3_600_000)],
            start: 0,
        });
        let gen = wait_for_loads(&backend, 1)[0].0;
        channel.emit(AndroidEvent::State {
            gen,
            sequence: 1,
            state: 2,
            duration_ms: 3_600_000,
        });

        // Simulate 1 virtual hour at 4 ticks/sec (14,400 position updates) with no UI draining.
        let fx = handle.effects_rx();
        for i in 1..=1_000u64 {
            channel.emit(AndroidEvent::Position {
                gen,
                sequence: i + 1,
                pos_ms: i * 250,
            });
        }
        let _ = sync_snapshot(&handle);
        let mut overlay_count = 0usize;
        {
            let mut guard = fx.blocking_lock();
            while let Ok(ev) = guard.try_recv() {
                if matches!(ev, UiEffect::RefreshFxOverlay(_)) {
                    overlay_count += 1;
                }
            }
        }
        assert!(
            overlay_count <= 1,
            "P07 regression: accumulated {overlay_count} RefreshFxOverlay effects"
        );
        drop(handle);
        let _ = std::fs::remove_dir_all(dir);
    }
}
