//! Real headphone / output removal detection via Windows Core Audio (`IMMNotificationClient`).
//!
//! Pure state machine (`DeviceWatchState`) is OS-agnostic and unit-tested with fake events.
//! On Windows, a dedicated COM thread registers `IMMNotificationClient` only while
//! `pause_on_device_change` is enabled and posts events over a channel to an app-side consumer.

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use dioxus::prelude::ReadableExt;
use sha2::{Digest, Sha256};

pub const STARTUP_SETTLE_MS: u64 = 3_000;
pub const RESUME_SETTLE_MS: u64 = 4_000;
pub const SLEEP_JUMP_THRESHOLD_MS: u64 = 5_000;
pub const PAIRING_WINDOW_MS: u64 = 1_500;
pub const ENGINE_PAUSE_GRACE_MS: u64 = 2_000;
pub const MEDIA_SESSION_BEFORE_MS: u64 = 2_000;
pub const MEDIA_SESSION_AFTER_MS: u64 = 1_500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseSource {
    Ui,
    InAppShortcut,
    GlobalHotkey,
    MediaSession,
    DeviceLost,
    DeviceWatcher,
}

impl PauseSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ui => "ui",
            Self::InAppShortcut => "in_app_shortcut",
            Self::GlobalHotkey => "global_hotkey",
            Self::MediaSession => "media_session",
            Self::DeviceLost => "device_lost",
            Self::DeviceWatcher => "device_watcher",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioRole {
    Console,
    Multimedia,
    Communications,
}

impl AudioRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Console => "eConsole",
            Self::Multimedia => "eMultimedia",
            Self::Communications => "eCommunications",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceEvent {
    PlaybackStarted {
        active_id: Option<String>,
        now_ms: u64,
    },
    ActiveEndpointSynced {
        active_id: Option<String>,
        now_ms: u64,
    },
    DeviceStateChanged {
        id: String,
        usable: bool,
        now_ms: u64,
    },
    DeviceRemoved {
        id: String,
        now_ms: u64,
    },
    DefaultRenderChanged {
        role: AudioRole,
        new_id: Option<String>,
        now_ms: u64,
    },
    Heartbeat {
        now_ms: u64,
    },
    Paused {
        source: PauseSource,
        now_ms: u64,
    },
    EnginePaused {
        now_ms: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchDecision {
    Pause(&'static str),
    PauseAlreadyDone(&'static str),
    Ignore(&'static str),
}

/// Short 8-hex-char hash of an endpoint ID for safe debug logging.
pub fn short_id(id: &str) -> String {
    let mut h = Sha256::new();
    h.update(id.as_bytes());
    let digest = h.finalize();
    digest[..4].iter().map(|b| format!("{b:02x}")).collect()
}

/// Pure, COM-free state machine for output-device disconnect detection.
#[derive(Clone, Debug)]
pub struct DeviceWatchState {
    pub active_id: Option<String>,
    unhealthy_ids: HashSet<String>,
    pending_old: Option<(String, u64)>,
    settle_until_ms: u64,
    last_heartbeat_ms: Option<u64>,
    last_user_pause_ms: Option<u64>,
    last_engine_pause_ms: Option<u64>,
    last_media_pause_ms: Option<u64>,
    last_disconnect_ms: Option<u64>,
    toast_shown_for_disconnect: bool,
}

impl DeviceWatchState {
    pub fn new(initial_active_id: Option<String>, start_ms: u64) -> Self {
        Self {
            active_id: initial_active_id,
            unhealthy_ids: HashSet::new(),
            pending_old: None,
            settle_until_ms: start_ms.saturating_add(STARTUP_SETTLE_MS),
            last_heartbeat_ms: Some(start_ms),
            last_user_pause_ms: None,
            last_engine_pause_ms: None,
            last_media_pause_ms: None,
            last_disconnect_ms: None,
            toast_shown_for_disconnect: false,
        }
    }

    fn decide_disconnect_action(
        &mut self,
        now_ms: u64,
        enabled: bool,
        is_playing: bool,
        pause_reason: &'static str,
    ) -> WatchDecision {
        if !enabled {
            return WatchDecision::Ignore("setting_off");
        }
        if is_playing {
            self.last_engine_pause_ms = None;
            self.last_media_pause_ms = None;
            self.last_disconnect_ms = Some(now_ms);
            self.toast_shown_for_disconnect = true;
            return WatchDecision::Pause(pause_reason);
        }
        let engine_paused_recently = self.last_engine_pause_ms.is_some_and(|e| {
            now_ms.saturating_sub(e) <= ENGINE_PAUSE_GRACE_MS
                && self.last_user_pause_ms.is_none_or(|u| e > u)
        });
        if engine_paused_recently {
            self.last_engine_pause_ms = None;
            self.last_disconnect_ms = Some(now_ms);
            self.toast_shown_for_disconnect = true;
            return WatchDecision::Pause(pause_reason);
        }
        let media_paused_recently = self.last_media_pause_ms.is_some_and(|m| {
            now_ms.saturating_sub(m) <= MEDIA_SESSION_BEFORE_MS
                && self.last_user_pause_ms.is_none_or(|u| m > u)
        });
        if media_paused_recently {
            self.last_media_pause_ms = None;
            self.last_disconnect_ms = None;
            self.toast_shown_for_disconnect = true;
            return WatchDecision::PauseAlreadyDone("media_session_before_removal");
        }
        self.last_disconnect_ms = Some(now_ms);
        self.toast_shown_for_disconnect = false;
        WatchDecision::Ignore("not_playing")
    }

    pub fn handle(&mut self, ev: DeviceEvent, enabled: bool, is_playing: bool) -> WatchDecision {
        match ev {
            DeviceEvent::PlaybackStarted { active_id, now_ms } => {
                if active_id.is_some() {
                    self.active_id = active_id;
                }
                self.pending_old = None;
                self.last_engine_pause_ms = None;
                self.last_media_pause_ms = None;
                self.last_disconnect_ms = None;
                self.toast_shown_for_disconnect = false;
                self.last_heartbeat_ms = Some(now_ms);
                WatchDecision::Ignore("playback_started")
            }
            DeviceEvent::Paused { source, now_ms } => match source {
                PauseSource::MediaSession => {
                    let after_disconnect = enabled
                        && !self.toast_shown_for_disconnect
                        && self
                            .last_disconnect_ms
                            .is_some_and(|d| now_ms.saturating_sub(d) <= MEDIA_SESSION_AFTER_MS);
                    if after_disconnect {
                        self.toast_shown_for_disconnect = true;
                        self.last_disconnect_ms = None;
                        self.last_media_pause_ms = None;
                        WatchDecision::PauseAlreadyDone("media_session_after_removal")
                    } else {
                        self.last_media_pause_ms = Some(now_ms);
                        WatchDecision::Ignore("media_session_paused")
                    }
                }
                PauseSource::DeviceWatcher => WatchDecision::Ignore("device_watcher_paused"),
                PauseSource::Ui
                | PauseSource::InAppShortcut
                | PauseSource::GlobalHotkey
                | PauseSource::DeviceLost => {
                    self.last_user_pause_ms = Some(now_ms);
                    self.last_engine_pause_ms = None;
                    self.last_media_pause_ms = None;
                    self.last_disconnect_ms = None;
                    self.toast_shown_for_disconnect = false;
                    WatchDecision::Ignore("user_paused")
                }
            },
            DeviceEvent::EnginePaused { now_ms } => {
                self.last_engine_pause_ms = Some(now_ms);
                WatchDecision::Ignore("engine_paused")
            }
            DeviceEvent::ActiveEndpointSynced { active_id, now_ms } => {
                if !is_playing && active_id.is_some() {
                    self.active_id = active_id;
                }
                self.last_heartbeat_ms = Some(now_ms);
                WatchDecision::Ignore("synced")
            }
            DeviceEvent::Heartbeat { now_ms } => {
                let jumped = self
                    .last_heartbeat_ms
                    .is_some_and(|prev| now_ms.saturating_sub(prev) >= SLEEP_JUMP_THRESHOLD_MS);
                self.last_heartbeat_ms = Some(now_ms);
                if jumped {
                    self.settle_until_ms = self
                        .settle_until_ms
                        .max(now_ms.saturating_add(RESUME_SETTLE_MS));
                    self.pending_old = None;
                    WatchDecision::Ignore("sleep_resume_settle")
                } else {
                    WatchDecision::Ignore("heartbeat")
                }
            }
            DeviceEvent::DeviceStateChanged { id, usable, now_ms } => {
                if usable {
                    self.unhealthy_ids.remove(&id);
                    return WatchDecision::Ignore("device_became_usable");
                }
                self.on_endpoint_lost(&id, now_ms, enabled, is_playing)
            }
            DeviceEvent::DeviceRemoved { id, now_ms } => {
                self.on_endpoint_lost(&id, now_ms, enabled, is_playing)
            }
            DeviceEvent::DefaultRenderChanged {
                role,
                new_id,
                now_ms,
            } => {
                // Chromium/WebView2 AudioManagerWin follows the `eConsole` role.
                if role != AudioRole::Console {
                    return WatchDecision::Ignore("non_console_role");
                }
                if now_ms < self.settle_until_ms {
                    self.active_id = new_id;
                    self.pending_old = None;
                    return WatchDecision::Ignore("settle_window");
                }
                if new_id == self.active_id {
                    return WatchDecision::Ignore("same_default");
                }
                let prev = self.active_id.take();
                self.active_id = new_id;
                let Some(old_id) = prev else {
                    return WatchDecision::Ignore("no_previous_active");
                };
                if self.unhealthy_ids.contains(&old_id) {
                    self.pending_old = None;
                    self.decide_disconnect_action(
                        now_ms,
                        enabled,
                        is_playing,
                        "default_changed_after_removal",
                    )
                } else {
                    // Could be a manual switch (old stays healthy) or DefaultChanged arriving
                    // slightly before StateChanged/Removed within PAIRING_WINDOW_MS.
                    self.pending_old = Some((old_id, now_ms));
                    WatchDecision::Ignore("manual_or_pending_default_change")
                }
            }
        }
    }

    fn on_endpoint_lost(
        &mut self,
        id: &str,
        now_ms: u64,
        enabled: bool,
        is_playing: bool,
    ) -> WatchDecision {
        self.unhealthy_ids.insert(id.to_owned());
        let matches_active = self.active_id.as_deref() == Some(id);
        let matches_pending = self.pending_old.as_ref().is_some_and(|(old_id, at_ms)| {
            old_id == id && now_ms.saturating_sub(*at_ms) <= PAIRING_WINDOW_MS
        });
        if matches_pending {
            self.pending_old = None;
        }
        if !matches_active && !matches_pending {
            return WatchDecision::Ignore("non_active_device");
        }
        if now_ms < self.settle_until_ms {
            return WatchDecision::Ignore("settle_window");
        }
        self.decide_disconnect_action(now_ms, enabled, is_playing, "active_device_disconnected")
    }
}

#[cfg(debug_assertions)]
fn debug_log_event(ev: &DeviceEvent, decision: WatchDecision) {
    let (kind, role, id) = match ev {
        DeviceEvent::PlaybackStarted { active_id, .. } => (
            "playback_started",
            "eConsole",
            active_id
                .as_deref()
                .map(short_id)
                .unwrap_or_else(|| "-".into()),
        ),
        DeviceEvent::ActiveEndpointSynced { active_id, .. } => (
            "synced",
            "eConsole",
            active_id
                .as_deref()
                .map(short_id)
                .unwrap_or_else(|| "-".into()),
        ),
        DeviceEvent::DeviceStateChanged { id, usable, .. } => (
            if *usable {
                "state_usable"
            } else {
                "state_unusable"
            },
            "-",
            short_id(id),
        ),
        DeviceEvent::DeviceRemoved { id, .. } => ("removed", "-", short_id(id)),
        DeviceEvent::DefaultRenderChanged { role, new_id, .. } => (
            "default_changed",
            role.as_str(),
            new_id
                .as_deref()
                .map(short_id)
                .unwrap_or_else(|| "-".into()),
        ),
        DeviceEvent::EnginePaused { .. } => ("engine_paused", "-", "-".into()),
        DeviceEvent::Paused { source, .. } => ("paused", source.as_str(), "-".into()),
        DeviceEvent::Heartbeat { .. } => return,
    };
    let (act, reason) = match decision {
        WatchDecision::Pause(r) => ("pause", r),
        WatchDecision::PauseAlreadyDone(r) => ("pause_already_done", r),
        WatchDecision::Ignore(r) => ("ignore", r),
    };
    eprintln!("[device-watch] event={kind} role={role} id={id} decision={act} reason={reason}");
}

#[cfg(not(debug_assertions))]
fn debug_log_event(_ev: &DeviceEvent, _decision: WatchDecision) {}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Process a batch of events through `state`:
/// - `on_pause()` is invoked when `WatchDecision::Pause(_)` fires (which also implies a toast),
/// - `on_toast()` is invoked when `WatchDecision::PauseAlreadyDone(_)` fires (no duplicate pause).
pub fn process_events_with_toast(
    state: &mut DeviceWatchState,
    events: impl IntoIterator<Item = DeviceEvent>,
    enabled: bool,
    mut is_playing: bool,
    mut on_pause: impl FnMut(),
    mut on_toast: impl FnMut(),
) -> usize {
    let mut actions = 0usize;
    for ev in events {
        let decision = state.handle(ev.clone(), enabled, is_playing);
        debug_log_event(&ev, decision);
        match decision {
            WatchDecision::Pause(_) => {
                is_playing = false;
                actions += 1;
                on_pause();
            }
            WatchDecision::PauseAlreadyDone(_) => {
                is_playing = false;
                actions += 1;
                on_toast();
            }
            WatchDecision::Ignore(_) => {}
        }
    }
    actions
}

struct WatcherHandle {
    stop_tx: std::sync::mpsc::Sender<()>,
    join: Option<std::thread::JoinHandle<()>>,
}

static WATCHER: OnceLock<Mutex<Option<WatcherHandle>>> = OnceLock::new();
static EVENT_TX: OnceLock<Mutex<Option<tokio::sync::mpsc::UnboundedSender<DeviceEvent>>>> =
    OnceLock::new();

fn send_event(ev: DeviceEvent) {
    if let Some(lock) = EVENT_TX.get() {
        if let Ok(guard) = lock.lock() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(ev);
            }
        }
    }
}

pub fn notify_playback_started() {
    let active_id = current_default_console_id().or_else(|| {
        #[cfg(debug_assertions)]
        {
            std::env::var("WHYTIFY_SIMULATE_DEVICE_REMOVAL")
                .ok()
                .map(|_| "sim-endpoint".to_owned())
        }
        #[cfg(not(debug_assertions))]
        {
            None
        }
    });
    send_event(DeviceEvent::PlaybackStarted {
        active_id: active_id.clone(),
        now_ms: now_ms(),
    });
    #[cfg(debug_assertions)]
    maybe_schedule_simulated_removal(active_id);
}

pub fn notify_paused(source: PauseSource) {
    send_event(DeviceEvent::Paused {
        source,
        now_ms: now_ms(),
    });
}

pub fn notify_engine_paused() {
    send_event(DeviceEvent::EnginePaused { now_ms: now_ms() });
}

#[cfg(debug_assertions)]
fn maybe_schedule_simulated_removal(active_id: Option<String>) {
    static SIM_ARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let Ok(secs_str) = std::env::var("WHYTIFY_SIMULATE_DEVICE_REMOVAL") else {
        return;
    };
    let Ok(secs) = secs_str.trim().parse::<u64>() else {
        return;
    };
    if SIM_ARMED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let id = active_id.unwrap_or_else(|| "sim-endpoint".to_owned());
    dioxus::prelude::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
        send_event(DeviceEvent::DeviceStateChanged {
            id,
            usable: false,
            now_ms: now_ms(),
        });
    });
}

pub fn notify_endpoint_synced() {
    let active_id = current_default_console_id();
    send_event(DeviceEvent::ActiveEndpointSynced {
        active_id,
        now_ms: now_ms(),
    });
}

/// Start or stop the native Windows Core Audio watcher live when `pause_on_device_change` changes.
pub fn sync_enabled(enabled: bool) {
    if enabled {
        start();
    } else {
        stop();
    }
}

#[cfg(test)]
pub fn is_watcher_running() -> bool {
    WATCHER
        .get()
        .is_some_and(|l| l.lock().unwrap_or_else(|e| e.into_inner()).is_some())
}

pub async fn run_consumer_loop_with_toast(
    mut ev_rx: tokio::sync::mpsc::UnboundedReceiver<DeviceEvent>,
    initial_id: Option<String>,
    start_ms: u64,
    enabled: impl Fn() -> bool,
    is_playing: impl Fn() -> bool,
    mut on_pause: impl FnMut(),
    mut on_toast: impl FnMut(),
) {
    let mut state = DeviceWatchState::new(initial_id, start_ms);
    while let Some(ev) = ev_rx.recv().await {
        process_events_with_toast(
            &mut state,
            [ev],
            enabled(),
            is_playing(),
            &mut on_pause,
            &mut on_toast,
        );
    }
}

pub fn start_thread_with_channel() -> Option<tokio::sync::mpsc::UnboundedReceiver<DeviceEvent>> {
    let lock = WATCHER.get_or_init(|| Mutex::new(None));
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_some() {
        return None;
    }
    let (ev_tx, ev_rx) = tokio::sync::mpsc::unbounded_channel::<DeviceEvent>();
    let tx_lock = EVENT_TX.get_or_init(|| Mutex::new(None));
    *tx_lock.lock().unwrap_or_else(|e| e.into_inner()) = Some(ev_tx);

    let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
    let join = std::thread::Builder::new()
        .name("whytify-device-watch".into())
        .spawn(move || {
            run_platform_loop(stop_rx);
        })
        .ok();

    *guard = Some(WatcherHandle { stop_tx, join });
    Some(ev_rx)
}

pub fn start() {
    let Some(ev_rx) = start_thread_with_channel() else {
        return;
    };

    dioxus::prelude::spawn(async move {
        let initial_id = current_default_console_id().or_else(|| {
            #[cfg(debug_assertions)]
            {
                std::env::var("WHYTIFY_SIMULATE_DEVICE_REMOVAL")
                    .ok()
                    .map(|_| "sim-endpoint".to_owned())
            }
            #[cfg(not(debug_assertions))]
            {
                None
            }
        });
        run_consumer_loop_with_toast(
            ev_rx,
            initial_id,
            now_ms(),
            || crate::store::settings().get().pause_on_device_change,
            || super::controller::STATUS.peek().is_active(),
            || {
                super::controller::pause_from(PauseSource::DeviceWatcher);
                crate::ui::toast(crate::i18n::t("player.device_disconnected_pause"));
                #[cfg(debug_assertions)]
                eprintln!("[device-watch] consumer: pause() called, toast queued");
            },
            || {
                crate::ui::toast(crate::i18n::t("player.device_disconnected_pause"));
                #[cfg(debug_assertions)]
                eprintln!("[device-watch] consumer: pause_already_done, toast queued");
            },
        )
        .await;
    });
}

pub fn stop() {
    if let Some(lock) = WATCHER.get() {
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut handle) = guard.take() {
            let _ = handle.stop_tx.send(());
            if let Some(j) = handle.join.take() {
                let _ = j.join();
            }
        }
    }
    if let Some(tx_lock) = EVENT_TX.get() {
        *tx_lock.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

#[cfg(windows)]
fn current_default_console_id() -> Option<String> {
    win_com::default_console_endpoint_id()
}

#[cfg(not(windows))]
fn current_default_console_id() -> Option<String> {
    None
}

#[cfg(windows)]
fn run_platform_loop(stop_rx: std::sync::mpsc::Receiver<()>) {
    win_com::run(stop_rx);
}

#[cfg(not(windows))]
fn run_platform_loop(stop_rx: std::sync::mpsc::Receiver<()>) {
    while stop_rx
        .recv_timeout(std::time::Duration::from_secs(1))
        .is_err()
    {
        send_event(DeviceEvent::Heartbeat { now_ms: now_ms() });
    }
}

#[cfg(windows)]
mod win_com {
    use super::{now_ms, send_event, AudioRole, DeviceEvent};
    use std::time::Duration;
    use windows::core::{implement, PCWSTR, PWSTR};
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Media::Audio::{
        eConsole, eMultimedia, eRender, EDataFlow, ERole, IMMDeviceEnumerator,
        IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
        DEVICE_STATE_DISABLED, DEVICE_STATE_NOTPRESENT, DEVICE_STATE_UNPLUGGED,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED,
    };

    fn pwstr_to_string(p: PCWSTR) -> Option<String> {
        if p.is_null() {
            return None;
        }
        unsafe { p.to_string().ok() }
    }

    pub fn default_console_endpoint_id() -> Option<String> {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            let did_init = hr.is_ok();
            let res = (|| -> Option<String> {
                let enumerator: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
                let dev = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
                let id_ptr: PWSTR = dev.GetId().ok()?;
                let id = pwstr_to_string(PCWSTR(id_ptr.0));
                CoTaskMemFree(Some(id_ptr.0.cast()));
                id
            })();
            if did_init {
                CoUninitialize();
            }
            res
        }
    }

    #[implement(IMMNotificationClient)]
    struct Client;

    impl IMMNotificationClient_Impl for Client_Impl {
        fn OnDeviceStateChanged(
            &self,
            pwstrdeviceid: &PCWSTR,
            dwnewstate: windows::Win32::Media::Audio::DEVICE_STATE,
        ) -> windows::core::Result<()> {
            let _ = std::panic::catch_unwind(|| {
                if let Some(id) = pwstr_to_string(*pwstrdeviceid) {
                    let usable = dwnewstate == DEVICE_STATE_ACTIVE;
                    let is_known_loss = matches!(
                        dwnewstate,
                        DEVICE_STATE_DISABLED | DEVICE_STATE_NOTPRESENT | DEVICE_STATE_UNPLUGGED
                    );
                    if usable || is_known_loss {
                        send_event(DeviceEvent::DeviceStateChanged {
                            id,
                            usable,
                            now_ms: now_ms(),
                        });
                    }
                }
            });
            Ok(())
        }

        fn OnDeviceAdded(&self, _pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }

        fn OnDeviceRemoved(&self, pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
            let _ = std::panic::catch_unwind(|| {
                if let Some(id) = pwstr_to_string(*pwstrdeviceid) {
                    send_event(DeviceEvent::DeviceRemoved {
                        id,
                        now_ms: now_ms(),
                    });
                }
            });
            Ok(())
        }

        fn OnDefaultDeviceChanged(
            &self,
            flow: EDataFlow,
            role: ERole,
            pwstrdefaultdeviceid: &PCWSTR,
        ) -> windows::core::Result<()> {
            let _ = std::panic::catch_unwind(|| {
                if flow != eRender {
                    return;
                }
                let mapped_role = if role == eConsole {
                    AudioRole::Console
                } else if role == eMultimedia {
                    AudioRole::Multimedia
                } else {
                    AudioRole::Communications
                };
                let new_id = pwstr_to_string(*pwstrdefaultdeviceid);
                send_event(DeviceEvent::DefaultRenderChanged {
                    role: mapped_role,
                    new_id,
                    now_ms: now_ms(),
                });
            });
            Ok(())
        }

        fn OnPropertyValueChanged(
            &self,
            _pwstrdeviceid: &PCWSTR,
            _key: &PROPERTYKEY,
        ) -> windows::core::Result<()> {
            Ok(())
        }
    }

    pub fn run(stop_rx: std::sync::mpsc::Receiver<()>) {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            if hr.is_err() {
                #[cfg(debug_assertions)]
                eprintln!("[device-watch] CoInitializeEx failed: {hr:?}");
                return;
            }
            let enumerator: Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL);
            let Ok(enumerator) = enumerator else {
                #[cfg(debug_assertions)]
                eprintln!("[device-watch] CoCreateInstance(MMDeviceEnumerator) failed");
                CoUninitialize();
                return;
            };
            let client: IMMNotificationClient = Client.into();
            if let Err(e) = enumerator.RegisterEndpointNotificationCallback(&client) {
                #[cfg(debug_assertions)]
                eprintln!("[device-watch] RegisterEndpointNotificationCallback failed: {e:?}");
                CoUninitialize();
                return;
            }

            while stop_rx.recv_timeout(Duration::from_secs(1)).is_err() {
                send_event(DeviceEvent::Heartbeat { now_ms: now_ms() });
            }

            let _ = enumerator.UnregisterEndpointNotificationCallback(&client);
            drop(client);
            drop(enumerator);
            CoUninitialize();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_removed_pauses_in_both_event_orders() {
        // Order A: StateChanged(unusable) -> DefaultChanged(new)
        let mut s = DeviceWatchState::new(Some("hp-1".into()), 0);
        let d1 = s.handle(
            DeviceEvent::DeviceStateChanged {
                id: "hp-1".into(),
                usable: false,
                now_ms: 4_000,
            },
            true,
            true,
        );
        assert!(matches!(d1, WatchDecision::Pause(_)));
        let d2 = s.handle(
            DeviceEvent::DefaultRenderChanged {
                role: AudioRole::Console,
                new_id: Some("spk-1".into()),
                now_ms: 4_050,
            },
            true,
            false,
        );
        assert!(matches!(d2, WatchDecision::Ignore(_)));
        assert_eq!(s.active_id.as_deref(), Some("spk-1"));

        // Order B: DefaultChanged(new) -> StateChanged(unusable) within 1.5s pairing window
        let mut s2 = DeviceWatchState::new(Some("hp-1".into()), 0);
        let d3 = s2.handle(
            DeviceEvent::DefaultRenderChanged {
                role: AudioRole::Console,
                new_id: Some("spk-1".into()),
                now_ms: 4_000,
            },
            true,
            true,
        );
        assert!(matches!(d3, WatchDecision::Ignore(_)));
        let d4 = s2.handle(
            DeviceEvent::DeviceStateChanged {
                id: "hp-1".into(),
                usable: false,
                now_ms: 4_500,
            },
            true,
            true,
        );
        assert!(matches!(d4, WatchDecision::Pause(_)));
    }

    #[test]
    fn pairing_window_edges_inside_and_outside_1500ms() {
        let mut inside = DeviceWatchState::new(Some("hp-1".into()), 0);
        inside.handle(
            DeviceEvent::DefaultRenderChanged {
                role: AudioRole::Console,
                new_id: Some("spk-1".into()),
                now_ms: 5_000,
            },
            true,
            true,
        );
        // Just inside 1500 ms (at +1499 ms): pauses!
        assert!(matches!(
            inside.handle(
                DeviceEvent::DeviceRemoved {
                    id: "hp-1".into(),
                    now_ms: 6_499,
                },
                true,
                true,
            ),
            WatchDecision::Pause(_)
        ));

        let mut outside = DeviceWatchState::new(Some("hp-1".into()), 0);
        outside.handle(
            DeviceEvent::DefaultRenderChanged {
                role: AudioRole::Console,
                new_id: Some("spk-1".into()),
                now_ms: 5_000,
            },
            true,
            true,
        );
        // Just outside 1500 ms (at +1501 ms): does NOT pause!
        assert!(matches!(
            outside.handle(
                DeviceEvent::DeviceRemoved {
                    id: "hp-1".into(),
                    now_ms: 6_501,
                },
                true,
                true,
            ),
            WatchDecision::Ignore(_)
        ));
    }

    #[test]
    fn manual_default_change_updates_active_id_and_later_removal_of_new_device_pauses() {
        let mut s = DeviceWatchState::new(Some("spk-1".into()), 0);
        // Manual switch to hp-2 while spk-1 stays healthy -> no pause, active_id becomes hp-2.
        assert!(matches!(
            s.handle(
                DeviceEvent::DefaultRenderChanged {
                    role: AudioRole::Console,
                    new_id: Some("hp-2".into()),
                    now_ms: 5_000,
                },
                true,
                true,
            ),
            WatchDecision::Ignore(_)
        ));
        assert_eq!(s.active_id.as_deref(), Some("hp-2"));
        // Later unplugging hp-2 pauses!
        assert!(matches!(
            s.handle(
                DeviceEvent::DeviceStateChanged {
                    id: "hp-2".into(),
                    usable: false,
                    now_ms: 8_000,
                },
                true,
                true,
            ),
            WatchDecision::Pause(_)
        ));
    }

    #[test]
    fn new_device_plug_non_active_removal_settle_paused_and_disabled_do_not_pause() {
        let mut s = DeviceWatchState::new(Some("hp-1".into()), 0);
        // Startup settle window (< 3000 ms) -> ignore.
        assert!(matches!(
            s.handle(
                DeviceEvent::DeviceRemoved {
                    id: "hp-1".into(),
                    now_ms: 1_000,
                },
                true,
                true,
            ),
            WatchDecision::Ignore(_)
        ));
        // Sleep/resume heartbeat jump (>= 5000 ms) -> 4s settle window.
        let mut s_sleep = DeviceWatchState::new(Some("hp-1".into()), 0);
        s_sleep.handle(DeviceEvent::Heartbeat { now_ms: 4_000 }, true, true);
        s_sleep.handle(DeviceEvent::Heartbeat { now_ms: 15_000 }, true, true);
        assert!(matches!(
            s_sleep.handle(
                DeviceEvent::DeviceRemoved {
                    id: "hp-1".into(),
                    now_ms: 17_000,
                },
                true,
                true,
            ),
            WatchDecision::Ignore(_)
        ));

        // New device plugged in -> ignore.
        assert!(matches!(
            s.handle(
                DeviceEvent::DeviceStateChanged {
                    id: "usb-2".into(),
                    usable: true,
                    now_ms: 5_000,
                },
                true,
                true,
            ),
            WatchDecision::Ignore(_)
        ));
        // Non-active device removed -> ignore.
        assert!(matches!(
            s.handle(
                DeviceEvent::DeviceRemoved {
                    id: "usb-2".into(),
                    now_ms: 5_100,
                },
                true,
                true,
            ),
            WatchDecision::Ignore(_)
        ));
        // Already paused -> ignore.
        assert!(matches!(
            s.handle(
                DeviceEvent::DeviceRemoved {
                    id: "hp-1".into(),
                    now_ms: 5_200,
                },
                true,
                false,
            ),
            WatchDecision::Ignore(_)
        ));
        // Setting OFF -> ignore.
        assert!(matches!(
            s.handle(
                DeviceEvent::DeviceRemoved {
                    id: "hp-1".into(),
                    now_ms: 5_300,
                },
                false,
                true,
            ),
            WatchDecision::Ignore(_)
        ));
    }

    #[test]
    fn consumer_processes_events_for_music_radio_and_podcasts_and_pauses_once() {
        let mut s = DeviceWatchState::new(Some("bt-jbl".into()), 0);
        let mut pauses = 0usize;
        let count = process_events_with_toast(
            &mut s,
            [
                DeviceEvent::PlaybackStarted {
                    active_id: Some("bt-jbl".into()),
                    now_ms: 4_000,
                },
                DeviceEvent::DeviceStateChanged {
                    id: "bt-jbl".into(),
                    usable: false,
                    now_ms: 5_000,
                },
                // Duplicate default-changed right after pause must not pause twice.
                DeviceEvent::DefaultRenderChanged {
                    role: AudioRole::Console,
                    new_id: Some("spk-1".into()),
                    now_ms: 5_050,
                },
            ],
            true,
            true,
            || pauses += 1,
            || {},
        );
        assert_eq!(count, 1);
        assert_eq!(pauses, 1);
    }

    #[test]
    fn bluetooth_stereo_to_hands_free_switch_does_not_pause() {
        let mut s = DeviceWatchState::new(Some("bt-jbl-stereo".into()), 0);
        // Call app starts and Windows switches default to Hands-Free without removing Stereo.
        let d = s.handle(
            DeviceEvent::DefaultRenderChanged {
                role: AudioRole::Console,
                new_id: Some("bt-jbl-hfp".into()),
                now_ms: 5_000,
            },
            true,
            true,
        );
        assert!(matches!(d, WatchDecision::Ignore(_)));
        assert_eq!(s.active_id.as_deref(), Some("bt-jbl-hfp"));
    }

    #[tokio::test]
    async fn async_consumer_loop_receives_fake_events_and_pauses_via_channel() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use std::sync::Arc;

        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let playing = Arc::new(AtomicBool::new(true));
        let pauses = Arc::new(AtomicUsize::new(0));
        let p_flag = playing.clone();
        let p_cnt = pauses.clone();

        let task = tokio::spawn(async move {
            run_consumer_loop_with_toast(
                rx,
                Some("hp-1".into()),
                0,
                || true,
                move || p_flag.load(Ordering::SeqCst),
                move || {
                    playing.store(false, Ordering::SeqCst);
                    p_cnt.fetch_add(1, Ordering::SeqCst);
                },
                || {},
            )
            .await;
        });

        tx.send(DeviceEvent::DeviceStateChanged {
            id: "hp-1".into(),
            usable: false,
            now_ms: 5_000,
        })
        .unwrap();
        drop(tx);
        task.await.unwrap();
        assert_eq!(pauses.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn com_listener_registers_and_unregisters_live() {
        stop();
        assert!(!is_watcher_running());
        let rx = start_thread_with_channel();
        assert!(rx.is_some());
        assert!(is_watcher_running());
        stop();
        assert!(!is_watcher_running());
    }

    #[test]
    fn engine_pause_within_2s_before_removal_still_toasts_once_but_user_pause_does_not() {
        // Case 1: engine pauses itself when BT disconnects, then StateChanged arrives 500ms later.
        let mut s = DeviceWatchState::new(Some("bt-jbl".into()), 0);
        s.handle(DeviceEvent::EnginePaused { now_ms: 4_000 }, true, false);
        let d = s.handle(
            DeviceEvent::DeviceStateChanged {
                id: "bt-jbl".into(),
                usable: false,
                now_ms: 4_500,
            },
            true,
            false,
        );
        assert!(matches!(d, WatchDecision::Pause(_)));
        // Second removal event does not fire again.
        let d2 = s.handle(
            DeviceEvent::DeviceRemoved {
                id: "bt-jbl".into(),
                now_ms: 4_600,
            },
            true,
            false,
        );
        assert_eq!(d2, WatchDecision::Ignore("not_playing"));

        // Case 2: user paused manually -> removal 500ms later must NOT toast/pause again.
        let mut s2 = DeviceWatchState::new(Some("bt-jbl".into()), 0);
        s2.handle(
            DeviceEvent::Paused {
                source: PauseSource::Ui,
                now_ms: 4_000,
            },
            true,
            false,
        );
        let d3 = s2.handle(
            DeviceEvent::DeviceStateChanged {
                id: "bt-jbl".into(),
                usable: false,
                now_ms: 4_500,
            },
            true,
            false,
        );
        assert_eq!(d3, WatchDecision::Ignore("not_playing"));

        // Case 3: setting OFF -> reason is "setting_off".
        let mut s3 = DeviceWatchState::new(Some("bt-jbl".into()), 0);
        assert_eq!(
            s3.handle(
                DeviceEvent::DeviceRemoved {
                    id: "bt-jbl".into(),
                    now_ms: 5_000,
                },
                false,
                true,
            ),
            WatchDecision::Ignore("setting_off")
        );
    }

    #[test]
    fn media_session_pause_and_removal_both_orders_and_manual_pauses_never_toast() {
        // Order A: MediaSession pause arrives BEFORE active-endpoint removal (within 2s) ->
        // toast once with PauseAlreadyDone, no duplicate pause.
        let mut s1 = DeviceWatchState::new(Some("bt-jbl".into()), 0);
        let mut pauses = 0usize;
        let mut already_done_toasts = 0usize;
        process_events_with_toast(
            &mut s1,
            [
                DeviceEvent::Paused {
                    source: PauseSource::MediaSession,
                    now_ms: 4_000,
                },
                DeviceEvent::DeviceStateChanged {
                    id: "bt-jbl".into(),
                    usable: false,
                    now_ms: 5_900,
                },
            ],
            true,
            false,
            || pauses += 1,
            || already_done_toasts += 1,
        );
        assert_eq!(pauses, 0);
        assert_eq!(already_done_toasts, 1);

        // Outside 2s window -> ignored as not_playing, no toast.
        let mut s1_late = DeviceWatchState::new(Some("bt-jbl".into()), 0);
        s1_late.handle(
            DeviceEvent::Paused {
                source: PauseSource::MediaSession,
                now_ms: 4_000,
            },
            true,
            false,
        );
        assert_eq!(
            s1_late.handle(
                DeviceEvent::DeviceStateChanged {
                    id: "bt-jbl".into(),
                    usable: false,
                    now_ms: 6_100,
                },
                true,
                false,
            ),
            WatchDecision::Ignore("not_playing")
        );

        // Order B1: Removal fires while playing (pauses + toasts), then MediaSession pause
        // arrives 200ms later -> must NOT toast a second time.
        let mut s2 = DeviceWatchState::new(Some("bt-jbl".into()), 0);
        let mut p2 = 0usize;
        let mut already_done_2 = 0usize;
        process_events_with_toast(
            &mut s2,
            [
                DeviceEvent::DeviceStateChanged {
                    id: "bt-jbl".into(),
                    usable: false,
                    now_ms: 4_000,
                },
                DeviceEvent::Paused {
                    source: PauseSource::MediaSession,
                    now_ms: 4_200,
                },
            ],
            true,
            true,
            || p2 += 1,
            || already_done_2 += 1,
        );
        assert_eq!(p2, 1);
        assert_eq!(already_done_2, 0);

        // Order B2: Removal arrived while !is_playing (not_playing), then MediaSession pause
        // arrives within 1.5s -> shows toast once with PauseAlreadyDone.
        let mut s3 = DeviceWatchState::new(Some("bt-jbl".into()), 0);
        assert_eq!(
            s3.handle(
                DeviceEvent::DeviceStateChanged {
                    id: "bt-jbl".into(),
                    usable: false,
                    now_ms: 4_000,
                },
                true,
                false,
            ),
            WatchDecision::Ignore("not_playing")
        );
        assert_eq!(
            s3.handle(
                DeviceEvent::Paused {
                    source: PauseSource::MediaSession,
                    now_ms: 5_400,
                },
                true,
                false,
            ),
            WatchDecision::PauseAlreadyDone("media_session_after_removal")
        );

        // UI, InAppShortcut, and GlobalHotkey pauses never show the disconnect toast.
        for src in [
            PauseSource::Ui,
            PauseSource::InAppShortcut,
            PauseSource::GlobalHotkey,
        ] {
            let mut s = DeviceWatchState::new(Some("bt-jbl".into()), 0);
            s.handle(
                DeviceEvent::Paused {
                    source: src,
                    now_ms: 4_000,
                },
                true,
                false,
            );
            assert_eq!(
                s.handle(
                    DeviceEvent::DeviceStateChanged {
                        id: "bt-jbl".into(),
                        usable: false,
                        now_ms: 4_500,
                    },
                    true,
                    false,
                ),
                WatchDecision::Ignore("not_playing")
            );
        }
    }
}
