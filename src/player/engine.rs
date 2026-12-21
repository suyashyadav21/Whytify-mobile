//! Bridge to the single hidden `<audio>` element (`assets/audio.js`).
//!
//! * Events (JS -> Rust) arrive as JSON objects and are parsed into [`AudioEvent`].
//! * Commands (Rust -> JS) are tiny one-shot `eval` calls (`window.owAudio.cmd({...})`).
//! * Every `load` carries a generation number; events echo it so late events of a replaced
//!   source can be dropped by the controller.

use dioxus::prelude::*;
use serde::Deserialize;
use serde_json::json;

/// The audio bridge script, injected once by [`run_events`].
pub const AUDIO_JS: &str = concat!(
    include_str!("../../assets/audio_devices.js"),
    "\n",
    include_str!("../../assets/ab_loop.js"),
    "\n",
    include_str!("../../assets/audio.js")
);

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AudioDevice {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioState {
    Playing,
    Paused,
    Buffering,
    Ended,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum AudioEvent {
    Time {
        g: u64,
        pos: f64,
        dur: Option<f64>,
    },
    State {
        g: u64,
        s: AudioState,
    },
    Error {
        g: u64,
        #[serde(default)]
        code: u32,
    },
    Vol {
        v: f64,
        muted: bool,
    },
    Devices {
        list: Vec<AudioDevice>,
    },
    DebugDevices {
        raw: Vec<serde_json::Value>,
    },
    DeviceLost,
    /// The sound effects could not start (Web Audio or the pitch worklet is unavailable).
    FxFailed,
}

impl AudioEvent {
    /// Generation the event belongs to (`None` for events that are not tied to a source).
    pub fn generation(&self) -> Option<u64> {
        match self {
            AudioEvent::Time { g, .. }
            | AudioEvent::State { g, .. }
            | AudioEvent::Error { g, .. } => Some(*g),
            AudioEvent::Vol { .. }
            | AudioEvent::Devices { .. }
            | AudioEvent::DebugDevices { .. }
            | AudioEvent::DeviceLost
            | AudioEvent::FxFailed => None,
        }
    }
}

/// Parse one message from the bridge; unknown or malformed messages are ignored.
pub fn parse_event(value: serde_json::Value) -> Option<AudioEvent> {
    serde_json::from_value(value).ok()
}

/// Position after seeking by `delta` seconds, kept inside `0..=duration` (duration 0 = unknown).
pub fn seek_target(position: f64, delta: f64, duration: f64) -> f64 {
    let t = (position + delta).max(0.0);
    if duration > 0.0 {
        t.min(duration)
    } else {
        t
    }
}

/// Keep a volume inside `0.0..=1.0` (NaN becomes 0).
pub fn clamp_volume(v: f64) -> f64 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(0.0, 1.0)
    }
}

/// Send a raw command object to the audio page (used by the effects).
pub(super) fn send(value: serde_json::Value) {
    cmd(value);
}

#[cfg(target_os = "android")]
pub static SAF_PICKED: GlobalSignal<Option<(String, String)>> = Signal::global(|| None);

#[cfg(target_os = "android")]
pub static LAST_MEDIA_ERROR: GlobalSignal<Option<String>> = Signal::global(|| None);

#[cfg(not(target_os = "android"))]
fn cmd(value: serde_json::Value) {
    document::eval(&format!("window.owAudio && window.owAudio.cmd({value});"));
}

#[cfg(target_os = "android")]
fn cmd(value: serde_json::Value) {
    if value.get("c").and_then(|v| v.as_str()) == Some("fx") {
        let fx = *super::effects::FX.peek();
        let (speed, pitch) = super::effects::clamped_playback_params(&fx);
        crate::android::media3_set_playback_params(speed, pitch);
        let user_vol = if *super::controller::MUTED.peek() {
            0.0
        } else {
            *super::controller::VOLUME.peek()
        };
        let gain = super::effects::effective_replaygain_linear(&fx, user_vol) as f32;
        crate::android::media3_set_volume(gain);
        crate::android::media3_set_equalizer(&fx.eq);
        crate::android::media3_set_bass_boost(super::effects::bass_db_to_strength(fx.bass));
    }
}

/// Start the bridge and forward its events to `handler` until the page goes away.
/// Call once, from a long-lived component (the player bar).
#[cfg(not(target_os = "android"))]
pub async fn run_events(mut handler: impl FnMut(AudioEvent)) {
    let mut eval = document::eval(&format!("{AUDIO_JS}\n{}", super::effects::SCRIPTS));
    cmd(json!({ "c": "hello", "debug": cfg!(debug_assertions) }));
    let saved_output = crate::store::settings().get().output_device.clone();
    if !saved_output.is_empty() {
        set_output_device(&saved_output);
    }
    super::effects::push_current();
    while let Ok(value) = eval.recv::<serde_json::Value>().await {
        if let Some(event) = parse_event(value) {
            handler(event);
        }
    }
}

#[cfg(target_os = "android")]
pub async fn run_events(mut handler: impl FnMut(AudioEvent)) {
    use crate::android::AndroidEvent;
    let mut rx = crate::android::init_event_channel();
    let mut last_dur_secs: Option<f64> = None;
    let mut duration_generation = 0;
    let mut order = super::native_bridge::EventOrder::default();
    while let Some(ev) = rx.recv().await {
        let current = super::controller::with_core(|c| c.generation);
        if !order.accept(&ev, current) {
            continue;
        }
        if current != duration_generation {
            duration_generation = current;
            last_dur_secs = None;
        }
        match ev {
            AndroidEvent::State {
                gen,
                state,
                duration_ms,
                ..
            } => {
                if duration_ms > 0 {
                    last_dur_secs = Some(duration_ms as f64 / 1000.0);
                }
                let mapped = match state {
                    0 => continue,
                    1 => AudioState::Buffering,
                    2 => AudioState::Playing,
                    3 => AudioState::Paused,
                    4 => AudioState::Ended,
                    _ => continue,
                };
                handler(AudioEvent::State { g: gen, s: mapped });
                if let Some(dur) = last_dur_secs {
                    let pos = *super::controller::POSITION.peek();
                    handler(AudioEvent::Time {
                        g: gen,
                        pos,
                        dur: Some(dur),
                    });
                }
            }
            AndroidEvent::Position { gen, pos_ms, .. } => {
                handler(AudioEvent::Time {
                    g: gen,
                    pos: pos_ms as f64 / 1000.0,
                    dur: last_dur_secs,
                });
            }
            AndroidEvent::Error { gen, message, .. } => {
                *LAST_MEDIA_ERROR.write() = Some(message);
                handler(AudioEvent::Error { g: gen, code: 1 });
            }
            AndroidEvent::SafPicked { uri, display_name } => {
                if !uri.is_empty() {
                    *SAF_PICKED.write() = Some((uri.clone(), display_name.clone()));
                    super::controller::play_android_saf(&uri, &display_name);
                }
            }
            AndroidEvent::LocalLibraryJson { .. } | AndroidEvent::BackupResult { .. } => {
                // Handled by the independent playback actor / backup channel.
            }
            AndroidEvent::Transport { action } => match action {
                1 => super::controller::next(),
                2 => super::controller::previous(),
                3 => super::controller::resume(),
                4 => super::session::save_before_exit(),
                _ => {}
            },
        }
    }
}

/// Load a new source. `start` is the position (seconds) to jump to once metadata is known.
pub fn load(generation: u64, url: &str, start: f64, autoplay: bool) {
    #[cfg(not(target_os = "android"))]
    cmd(json!({ "c": "load", "g": generation, "url": url, "start": start, "play": autoplay }));
    #[cfg(target_os = "android")]
    {
        let (title, artist, album, artwork) = super::controller::current_track()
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
            url,
            autoplay,
            (start.max(0.0) * 1000.0) as u64,
            &title,
            &artist,
            &album,
            &artwork,
        );
    }
}

pub fn play() {
    #[cfg(not(target_os = "android"))]
    cmd(json!({ "c": "play" }));
    #[cfg(target_os = "android")]
    crate::android::media3_play();
}

pub fn pause() {
    #[cfg(not(target_os = "android"))]
    cmd(json!({ "c": "pause" }));
    #[cfg(target_os = "android")]
    crate::android::media3_pause();
}

/// Unload the source (nothing left to play).
pub fn stop() {
    #[cfg(not(target_os = "android"))]
    cmd(json!({ "c": "stop" }));
    #[cfg(target_os = "android")]
    crate::android::media3_stop();
}

pub fn seek(seconds: f64) {
    #[cfg(not(target_os = "android"))]
    cmd(json!({ "c": "seek", "pos": seconds.max(0.0) }));
    #[cfg(target_os = "android")]
    crate::android::media3_seek((seconds.max(0.0) * 1000.0) as u64);
}

pub fn set_volume(volume: f64) {
    #[cfg(not(target_os = "android"))]
    cmd(json!({ "c": "volume", "v": clamp_volume(volume) }));
    #[cfg(target_os = "android")]
    {
        let fx = *super::effects::FX.peek();
        let gain = super::effects::effective_replaygain_linear(&fx, clamp_volume(volume)) as f32;
        crate::android::media3_set_volume(gain);
    }
}

pub fn set_muted(muted: bool) {
    #[cfg(not(target_os = "android"))]
    cmd(json!({ "c": "mute", "on": muted }));
    #[cfg(target_os = "android")]
    {
        let vol = if muted {
            0.0
        } else {
            *super::controller::VOLUME.peek()
        };
        let fx = *super::effects::FX.peek();
        let gain = super::effects::effective_replaygain_linear(&fx, clamp_volume(vol)) as f32;
        crate::android::media3_set_volume(gain);
    }
}

pub fn set_output_device(id: &str) {
    cmd(json!({ "c": "output", "id": id }));
}

pub fn set_ab_loop(range: Option<(f64, f64)>) {
    match range {
        Some((a, b)) => cmd(json!({ "c": "ab_loop", "a": a, "b": b })),
        None => cmd(
            json!({ "c": "ab_loop", "a": serde_json::Value::Null, "b": serde_json::Value::Null }),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bridge_messages() {
        let ev = parse_event(json!({"t":"time","g":3,"pos":12.5,"dur":200.0}));
        assert_eq!(
            ev,
            Some(AudioEvent::Time {
                g: 3,
                pos: 12.5,
                dur: Some(200.0)
            })
        );
        let ev = parse_event(json!({"t":"time","g":3,"pos":0,"dur":null}));
        assert_eq!(ev.and_then(|e| e.generation()), Some(3));
        let ev = parse_event(json!({"t":"state","g":1,"s":"buffering"}));
        assert_eq!(
            ev,
            Some(AudioEvent::State {
                g: 1,
                s: AudioState::Buffering
            })
        );
        assert_eq!(
            parse_event(json!({"t":"vol","v":0.5,"muted":true})),
            Some(AudioEvent::Vol {
                v: 0.5,
                muted: true
            })
        );
        assert_eq!(
            parse_event(json!({"t":"device_lost","g":9})),
            Some(AudioEvent::DeviceLost)
        );
        assert_eq!(
            parse_event(json!({"t":"error","g":2})).and_then(|e| e.generation()),
            Some(2)
        );
        assert_eq!(
            parse_event(json!({"t":"fx_failed","g":9})),
            Some(AudioEvent::FxFailed)
        );
        assert_eq!(
            parse_event(json!({"t":"devices","g":1,"list":[{"id":"default","label":"Output 1"}]})),
            Some(AudioEvent::Devices {
                list: vec![AudioDevice {
                    id: "default".into(),
                    label: "Output 1".into(),
                }]
            })
        );
    }

    #[test]
    fn ignores_unknown_messages() {
        assert_eq!(parse_event(json!({"t":"nope"})), None);
        assert_eq!(parse_event(json!("text")), None);
        assert_eq!(parse_event(json!({"t":"state","g":1,"s":"weird"})), None);
    }

    #[test]
    fn seek_target_stays_in_range() {
        assert_eq!(seek_target(10.0, 5.0, 100.0), 15.0);
        assert_eq!(seek_target(2.0, -5.0, 100.0), 0.0);
        assert_eq!(seek_target(98.0, 5.0, 100.0), 100.0);
        assert_eq!(seek_target(98.0, 5.0, 0.0), 103.0);
    }

    #[test]
    fn volume_is_clamped() {
        assert_eq!(clamp_volume(1.7), 1.0);
        assert_eq!(clamp_volume(-1.0), 0.0);
        assert_eq!(clamp_volume(f64::NAN), 0.0);
        assert_eq!(clamp_volume(0.4), 0.4);
    }
}
