//! Reacting to messages from the audio bridge.

use super::controller::{
    advance, current_track, on_failure, pause, set_status, with_core, Status, DURATION, MUTED,
    OUTPUT_DEVICES, POSITION, STATUS, VOLUME,
};
use super::engine::{self, AudioEvent, AudioState};
use super::session;
use crate::backend::error::MediaError;
use crate::backend::Coded;
use crate::store;
use dioxus::prelude::*;

/// Apply one message from the audio bridge.
pub fn handle_event(event: AudioEvent) {
    #[cfg(debug_assertions)]
    if !matches!(event, AudioEvent::Time { .. }) {
        eprintln!(
            "[events] handle_event={event:?} core_gen={} status={:?}",
            with_core(|c| c.generation),
            *STATUS.peek()
        );
    }
    if let Some(g) = event.generation() {
        if g != with_core(|c| c.generation) {
            return;
        }
    }
    match event {
        AudioEvent::Time { pos, dur, .. } => on_time(pos, dur),
        AudioEvent::State { s, .. } => on_state(s),
        AudioEvent::Error { g, .. } => {
            if let Some(track) = current_track() {
                let at = *POSITION.peek();
                on_failure(g, &track, at, MediaError::Unavailable.user_message());
            }
        }
        AudioEvent::Vol { v, muted } => {
            *VOLUME.write() = v;
            *MUTED.write() = muted;
        }
        AudioEvent::FxFailed => {
            crate::ui::toast_error(crate::i18n::t("fx.error.unavailable"));
        }
        AudioEvent::Devices { list } => {
            *OUTPUT_DEVICES.write() = list.clone();
            let selected = store::settings().get().output_device.clone();
            if fallback_to_default_device(&selected, &list) {
                crate::features::settings::boot::commit(store::SettingsChange::OutputDevice(
                    String::new(),
                ));
                engine::set_output_device("");
            }
        }
        AudioEvent::DebugDevices { raw } => {
            #[cfg(debug_assertions)]
            eprintln!("AUDIO enumerateDevices raw: {raw:?}");
            let _ = raw;
        }
        AudioEvent::DeviceLost => {
            let s = store::settings().get();
            if s.pause_on_device_change {
                super::controller::pause_from(super::device_watch::PauseSource::DeviceLost);
            }
            let list = OUTPUT_DEVICES.peek().clone();
            if fallback_to_default_device(&s.output_device, &list) {
                crate::features::settings::boot::commit(store::SettingsChange::OutputDevice(
                    String::new(),
                ));
                engine::set_output_device("");
                crate::ui::toast(crate::i18n::t("player.output.fallback"));
            }
        }
    }
}

pub(super) fn fallback_to_default_device(selected: &str, devices: &[engine::AudioDevice]) -> bool {
    !selected.is_empty() && !devices.is_empty() && !devices.iter().any(|d| d.id == selected)
}

fn on_time(pos: f64, dur: Option<f64>) {
    *POSITION.write() = pos;
    if let Some(d) = dur {
        if (*DURATION.peek() - d).abs() > 0.5 {
            *DURATION.write() = d;
        }
    }
    let effective_dur = dur.unwrap_or_else(|| *DURATION.peek());
    session::on_play_tick(pos, effective_dur);
    session::position_tick();
    super::effects::refresh_overlay(pos);
}

fn on_state(state: AudioState) {
    let active = STATUS.peek().is_active();
    match state {
        AudioState::Playing => {
            set_status(Status::Playing);
            session::set_playing(true);
            super::device_watch::notify_playback_started();
            with_core(|c| {
                c.fail_streak = 0;
                c.retried = false;
            });
        }
        AudioState::Buffering if active => {
            session::set_playing(false);
            set_status(Status::Buffering);
        }
        AudioState::Paused if active || *STATUS.peek() == Status::Loading => {
            session::set_playing(false);
            set_status(Status::Paused);
            super::device_watch::notify_engine_paused();
            session::persist_now();
        }
        AudioState::Ended if super::sleep::stop_at_track_end() => pause(),
        AudioState::Ended => {
            session::set_playing(false);
            session::mark_current_podcast_ended();
            super::device_watch::notify_endpoint_synced();
            advance(true);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::fallback_to_default_device;
    use crate::player::engine::AudioDevice;

    #[test]
    fn device_loss_falls_back_only_when_selected_device_is_missing() {
        let list = vec![AudioDevice {
            id: "spkr-1".into(),
            label: "Speakers".into(),
        }];
        assert!(!fallback_to_default_device("", &list));
        assert!(!fallback_to_default_device("spkr-1", &list));
        assert!(fallback_to_default_device("usb-dac", &list));
        assert!(!fallback_to_default_device("usb-dac", &[]));
    }
}
