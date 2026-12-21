//! Sound effects: speed, pitch, reverb, bass boost, equalizer, distortion, loudness levelling and
//! crossfade.
//!
//! Pure model (`Fx`, quick presets, semitone math) plus a thin bridge to `assets/fx.js`, which does
//! the DSP in the single hidden `<audio>` element's Web Audio graph. Durations and positions stay in
//! *track time* at any speed: the element's `currentTime`/`duration` are media time, so the seek bar,
//! lyrics and the saved position need no conversion.
//!
//! Persistence: everything but speed and pitch lives in `settings.json`. Speed and
//! pitch are deliberately not saved: every launch starts at normal speed and pitch.

use std::cell::Cell;
use std::time::{Duration, Instant};

use dioxus::prelude::*;
use serde_json::{json, Value};

use super::controller::{self, Status};
use super::{engine, media_keys};
use crate::store::settings::{
    clamp_eq, EqMode, PeqBand, ReplayGainMode, EQ_BANDS, EQ_MAX_DB, FX_BASS_MAX_DB, FX_DRIVE_MAX,
    FX_FADE_MAX, FX_MIX_MAX, PEQ_BANDS_MAX,
};
use crate::store::{self, ReverbPreset, Settings, SettingsChange};

/// The scripts of the effects, appended to the audio bridge in one eval (order matters).
pub const SCRIPTS: &str = concat!(
    include_str!("../../assets/fx_ir.js"),
    "\n",
    include_str!("../../assets/fx_stretch.js"),
    "\n",
    include_str!("../../assets/fx_curves.js"),
    "\n",
    include_str!("../../assets/fx.js")
);

pub const SPEED_MIN: f64 = 0.5;
pub const SPEED_MAX: f64 = 2.0;
pub const SPEED_STEP: f64 = 0.05;
pub const PITCH_MIN: f64 = -12.0;
pub const PITCH_MAX: f64 = 12.0;
/// While the speed is not 1 the system media overlay would drift (it assumes normal speed), so its
/// position is refreshed at least this often.
const OVERLAY_REFRESH: Duration = Duration::from_secs(2);

/// Ratio of two frequencies `semitones` apart (+12 doubles the frequency).
pub fn semitones_to_ratio(semitones: f64) -> f64 {
    (semitones / 12.0).exp2()
}

/// Inverse of [`semitones_to_ratio`]; non-positive ratios give 0.
pub fn ratio_to_semitones(ratio: f64) -> f64 {
    if ratio > 0.0 {
        12.0 * ratio.log2()
    } else {
        0.0
    }
}

/// Unified playback loudness target (LUFS) for measured, streamed, and tagged tracks.
pub const REPLAYGAIN_TARGET_LUFS: f64 = -14.0;
/// Standard ReplayGain tag reference loudness (LUFS).
pub const REPLAYGAIN_TAG_REF_LUFS: f64 = -18.0;
/// Offset added to `-18 LUFS` ReplayGain tags to match the `-14 LUFS` target (+4 dB).
pub const REPLAYGAIN_TAG_TO_TARGET_DB: f64 = REPLAYGAIN_TARGET_LUFS - REPLAYGAIN_TAG_REF_LUFS;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrackLoudness {
    pub track_gain_db: Option<f64>,
    pub album_gain_db: Option<f64>,
    pub track_peak: Option<f64>,
    pub album_peak: Option<f64>,
}

impl TrackLoudness {
    pub const EMPTY: Self = Self {
        track_gain_db: None,
        album_gain_db: None,
        track_peak: None,
        album_peak: None,
    };

    pub fn from_lufs(lufs: f64, peak: Option<f64>) -> Self {
        if !lufs.is_finite() {
            return Self::default();
        }
        Self {
            track_gain_db: Some(REPLAYGAIN_TARGET_LUFS - lufs),
            album_gain_db: None,
            track_peak: peak.filter(|p| p.is_finite() && *p > 0.0),
            album_peak: None,
        }
    }

    /// Convert local `REPLAYGAIN_*` tag gains (referenced to -18 LUFS) to the -14 LUFS target.
    pub fn from_replaygain_tags(
        track_gain_db: Option<f64>,
        album_gain_db: Option<f64>,
        track_peak: Option<f64>,
        album_peak: Option<f64>,
    ) -> Self {
        let shift = |g: Option<f64>| {
            g.filter(|v| v.is_finite())
                .map(|v| v + REPLAYGAIN_TAG_TO_TARGET_DB)
        };
        let valid_peak = |p: Option<f64>| p.filter(|v| v.is_finite() && *v > 0.0);
        Self {
            track_gain_db: shift(track_gain_db),
            album_gain_db: shift(album_gain_db),
            track_peak: valid_peak(track_peak),
            album_peak: valid_peak(album_peak),
        }
    }

    pub fn has_gain(self, mode: ReplayGainMode) -> bool {
        match mode {
            ReplayGainMode::Off => false,
            ReplayGainMode::Track => self.track_gain_db.is_some_and(f64::is_finite),
            ReplayGainMode::Album => {
                self.album_gain_db.is_some_and(f64::is_finite)
                    || self.track_gain_db.is_some_and(f64::is_finite)
            }
        }
    }
}

/// Everything the user can change. Immutable: every change returns a new value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fx {
    pub speed: f64,
    /// Manual pitch in semitones (ignored while `linked`).
    pub pitch: f64,
    /// Speed and pitch move together (a plain playback-rate change).
    pub linked: bool,
    pub reverb: ReverbPreset,
    /// Reverb wet/dry in percent.
    pub mix: u8,
    /// Bass boost in dB.
    pub bass: u8,
    /// Equalizer gains in dB (see [`EQ_FREQS`]).
    pub eq: [i8; EQ_BANDS],
    /// Graphic 10-band vs Parametric EQ.
    pub eq_mode: EqMode,
    /// Parametric EQ preamp in dB (-12..=12).
    pub peq_preamp: i8,
    /// Parametric EQ bands (first `peq_len` are active).
    pub peq_bands: [PeqBand; PEQ_BANDS_MAX],
    pub peq_len: usize,
    /// Distortion in percent.
    pub drive: u8,
    /// Loudness levelling.
    pub level: bool,
    /// Crossfade length in seconds.
    pub fade: u8,
    /// ReplayGain mode and preamp (persisted), plus current track's loudness (transient).
    pub rg_mode: ReplayGainMode,
    pub rg_preamp: i8,
    pub loudness: TrackLoudness,
}

/// Centre frequencies of the equalizer bands (the first is a low shelf, the last a high shelf).
pub const EQ_FREQS: [u32; EQ_BANDS] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

impl Default for Fx {
    fn default() -> Self {
        Self {
            speed: 1.0,
            pitch: 0.0,
            linked: false,
            reverb: ReverbPreset::Off,
            mix: store::settings::DEFAULT_FX_MIX,
            bass: 0,
            eq: [0; EQ_BANDS],
            eq_mode: EqMode::Graphic,
            peq_preamp: 0,
            peq_bands: [PeqBand::DEFAULT; PEQ_BANDS_MAX],
            peq_len: 0,
            drive: 0,
            level: false,
            fade: 0,
            rg_mode: ReplayGainMode::Off,
            rg_preamp: 0,
            loudness: TrackLoudness::default(),
        }
    }
}

fn snap(v: f64, lo: f64, hi: f64, step: f64) -> f64 {
    let snapped = (v / step).round() * step;
    // Remove float noise such as 0.8500000000000001.
    ((snapped.clamp(lo, hi)) * 1000.0).round() / 1000.0
}

impl Fx {
    /// Remembered effects from the settings; speed and pitch start neutral.
    pub fn from_settings(s: &Settings) -> Self {
        Self::default().with_saved(s)
    }

    /// The remembered part replaced by `s`; speed and pitch are kept (pitch resets when the linked
    /// switch flips, as in [`Fx::with_linked`]).
    pub fn with_saved(self, s: &Settings) -> Self {
        Self {
            pitch: if s.fx_linked == self.linked {
                self.pitch
            } else {
                0.0
            },
            linked: s.fx_linked,
            reverb: s.fx_reverb,
            mix: s.fx_reverb_mix.min(FX_MIX_MAX),
            bass: s.fx_bass_db.min(FX_BASS_MAX_DB),
            eq: clamp_eq(s.fx_eq),
            eq_mode: s.fx_eq_mode,
            peq_preamp: s.fx_peq_preamp_db.clamp(-EQ_MAX_DB, EQ_MAX_DB),
            peq_bands: pack_peq(&s.fx_peq_bands).0,
            peq_len: pack_peq(&s.fx_peq_bands).1,
            drive: s.fx_drive.min(FX_DRIVE_MAX),
            level: s.fx_level,
            fade: s.fx_fade.min(FX_FADE_MAX),
            rg_mode: s.fx_rg_mode,
            rg_preamp: s.fx_rg_preamp_db.clamp(-EQ_MAX_DB, EQ_MAX_DB),
            ..self
        }
    }

    pub fn with_speed(self, speed: f64) -> Self {
        if speed.is_nan() {
            return self;
        }
        Self {
            speed: snap(speed, SPEED_MIN, SPEED_MAX, SPEED_STEP),
            ..self
        }
    }

    pub fn with_pitch(self, pitch: f64) -> Self {
        if pitch.is_nan() {
            return self;
        }
        Self {
            pitch: snap(pitch, PITCH_MIN, PITCH_MAX, 1.0),
            ..self
        }
    }

    /// Linking resets the manual pitch, so unlinking later gives a pure speed change.
    pub fn with_linked(self, linked: bool) -> Self {
        Self {
            linked,
            pitch: 0.0,
            ..self
        }
    }

    pub fn with_reverb(self, reverb: ReverbPreset) -> Self {
        Self { reverb, ..self }
    }

    pub fn with_mix(self, mix: f64) -> Self {
        if mix.is_nan() {
            return self;
        }
        Self {
            mix: mix.clamp(0.0, FX_MIX_MAX as f64).round() as u8,
            ..self
        }
    }

    pub fn with_bass(self, db: f64) -> Self {
        if db.is_nan() {
            return self;
        }
        Self {
            bass: db.clamp(0.0, FX_BASS_MAX_DB as f64).round() as u8,
            ..self
        }
    }

    pub fn with_eq(self, eq: [i8; EQ_BANDS]) -> Self {
        Self {
            eq: clamp_eq(eq),
            ..self
        }
    }

    /// One band changed; out-of-range bands are ignored.
    pub fn with_band(self, band: usize, db: f64) -> Self {
        if band >= EQ_BANDS || db.is_nan() {
            return self;
        }
        let mut eq = self.eq;
        eq[band] = db
            .round()
            .clamp(-f64::from(EQ_MAX_DB), f64::from(EQ_MAX_DB)) as i8;
        Self { eq, ..self }
    }

    pub fn with_eq_mode(self, eq_mode: EqMode) -> Self {
        Self { eq_mode, ..self }
    }

    pub fn with_peq_preamp(self, db: f64) -> Self {
        if db.is_nan() {
            return self;
        }
        Self {
            peq_preamp: db
                .round()
                .clamp(-f64::from(EQ_MAX_DB), f64::from(EQ_MAX_DB)) as i8,
            ..self
        }
    }

    pub fn with_peq_bands(self, bands: &[PeqBand]) -> Self {
        let (peq_bands, peq_len) = pack_peq(bands);
        Self {
            peq_bands,
            peq_len,
            ..self
        }
    }

    pub fn peq_slice(&self) -> &[PeqBand] {
        &self.peq_bands[..self.peq_len.min(PEQ_BANDS_MAX)]
    }

    pub fn with_drive(self, drive: f64) -> Self {
        if drive.is_nan() {
            return self;
        }
        Self {
            drive: drive.clamp(0.0, f64::from(FX_DRIVE_MAX)).round() as u8,
            ..self
        }
    }

    pub fn with_level(self, level: bool) -> Self {
        Self { level, ..self }
    }

    pub fn with_fade(self, secs: f64) -> Self {
        if secs.is_nan() {
            return self;
        }
        Self {
            fade: secs.clamp(0.0, f64::from(FX_FADE_MAX)).round() as u8,
            ..self
        }
    }

    /// Pitch the listener hears relative to the original, in semitones.
    pub fn effective_pitch(&self) -> f64 {
        if self.linked {
            ratio_to_semitones(self.speed)
        } else {
            self.pitch
        }
    }

    /// Semitones the pitch shifter must apply: the wanted pitch ratio divided by the pitch change that
    /// plain resampling at `speed` already causes. Zero when linked (resampling alone is wanted).
    pub fn shifter_semitones(&self) -> f64 {
        if self.linked {
            0.0
        } else {
            ratio_to_semitones(semitones_to_ratio(self.pitch) / self.speed)
        }
    }

    /// Reverb is audible only with a preset and a non-zero mix.
    pub fn reverb_active(&self) -> bool {
        self.reverb != ReverbPreset::Off && self.mix > 0
    }

    fn eq_neutral(&self) -> bool {
        match self.eq_mode {
            EqMode::Graphic => self.eq == [0; EQ_BANDS],
            EqMode::Parametric => {
                self.peq_preamp == 0 && self.peq_slice().iter().all(|b| b.gain_db == 0)
            }
        }
    }

    /// No effect colours the sound (what the effects button's dot and Reset are about).
    pub fn sounds_plain(&self) -> bool {
        self.speed == 1.0
            && self.effective_pitch().abs() < 1e-9
            && !self.reverb_active()
            && self.bass == 0
            && self.eq_neutral()
            && self.drive == 0
    }

    /// Nothing changes the sound: playback stays exactly as without effects.
    pub fn is_neutral(&self) -> bool {
        self.sounds_plain()
            && !self.level
            && self.fade == 0
            && !self.loudness.has_gain(self.rg_mode)
    }

    /// Message for `assets/fx.js`.
    pub fn to_message(self) -> Value {
        let peq: Vec<Value> = self
            .peq_slice()
            .iter()
            .map(|b| {
                json!({
                    "type": b.filter_type.id(),
                    "freq": b.freq_hz,
                    "gain": b.gain_db,
                    "q": f64::from(b.q_x10) / 10.0,
                })
            })
            .collect();
        json!({
            "c": "fx",
            "speed": self.speed,
            "pitch": self.pitch,
            "shift": self.shifter_semitones(),
            "linked": self.linked,
            "reverb": self.reverb.id(),
            "mix": f64::from(self.mix) / 100.0,
            "bass": f64::from(self.bass),
            "eq": self.eq,
            "eqMode": match self.eq_mode { EqMode::Graphic => "graphic", EqMode::Parametric => "parametric" },
            "peqPreamp": self.peq_preamp,
            "peqBands": peq,
            "drive": f64::from(self.drive) / 100.0,
            "level": self.level,
            "fade": self.fade,
            "rgMode": self.rg_mode.id(),
            "rgPreamp": self.rg_preamp,
            "rgTrackDb": self.loudness.track_gain_db,
            "rgAlbumDb": self.loudness.album_gain_db,
            "rgTrackPeak": self.loudness.track_peak,
            "rgAlbumPeak": self.loudness.album_peak,
        })
    }
}

/// Compute ExoPlayer scalar volume `[0.0, 1.0]` combining user volume and ReplayGain normalization.
///
/// NOTE: ExoPlayer's `setVolume` is a scalar multiplier capped at `1.0`, so positive ReplayGain
/// adjustments above unity cannot be fully applied when user volume is already at maximum.
/// Non-finite loudness or peak metadata safely falls back to neutral gain (`1.0`).
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub fn effective_replaygain_linear(fx: &Fx, user_volume: f64) -> f64 {
    let vol = if user_volume.is_finite() {
        user_volume.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let (raw_gain_db, raw_peak) = match fx.rg_mode {
        ReplayGainMode::Off => return vol,
        ReplayGainMode::Track => (fx.loudness.track_gain_db, fx.loudness.track_peak),
        ReplayGainMode::Album => (
            fx.loudness.album_gain_db.or(fx.loudness.track_gain_db),
            fx.loudness.album_peak.or(fx.loudness.track_peak),
        ),
    };
    let Some(gain_db) = raw_gain_db.filter(|v| v.is_finite()) else {
        return vol;
    };
    let preamp = f64::from(fx.rg_preamp).clamp(-12.0, 12.0);
    let mut linear = 10f64.powf((gain_db + preamp) / 20.0);
    if !linear.is_finite() || linear < 0.0 {
        return vol;
    }
    if let Some(peak) = raw_peak.filter(|p| p.is_finite() && *p > 0.0) {
        linear = linear.min(1.0 / peak);
    }
    (vol * linear).clamp(0.0, 1.0)
}

/// Safe `(speed, pitch_ratio)` for Media3 `PlaybackParameters`, rejecting non-finite values.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub fn clamped_playback_params(fx: &Fx) -> (f32, f32) {
    let speed = if fx.speed.is_finite() {
        fx.speed.clamp(SPEED_MIN, SPEED_MAX)
    } else {
        1.0
    };
    let pitch_st = fx.effective_pitch();
    let pitch_ratio = if pitch_st.is_finite() {
        semitones_to_ratio(pitch_st.clamp(PITCH_MIN, PITCH_MAX))
    } else {
        1.0
    };
    (speed as f32, pitch_ratio as f32)
}

/// Standard Whytify 10-band graphic equalizer center frequencies (Hz).
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub const EQ_CENTER_HZ: [u32; EQ_BANDS] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

/// Map Whytify's 10-band EQ gains (dB) to arbitrary native device band center frequencies (Hz)
/// using logarithmic frequency interpolation, converted to millibels and clamped to `[min_mb, max_mb]`.
/// Preserves the user's original 10-band settings untouched.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub fn map_eq_bands_to_device(
    gains_db: &[i8; EQ_BANDS],
    device_centers_hz: &[u32],
    min_mb: i16,
    max_mb: i16,
) -> Vec<i16> {
    if device_centers_hz.is_empty() || min_mb > max_mb {
        return Vec::new();
    }
    let log_centers: [f64; EQ_BANDS] = EQ_CENTER_HZ.map(|hz| (hz as f64).ln());
    device_centers_hz
        .iter()
        .map(|&hz| {
            let db = if hz == 0 || hz <= EQ_CENTER_HZ[0] {
                f64::from(gains_db[0])
            } else if hz >= EQ_CENTER_HZ[EQ_BANDS - 1] {
                f64::from(gains_db[EQ_BANDS - 1])
            } else {
                let target = (hz as f64).ln();
                let mut out = f64::from(gains_db[EQ_BANDS - 1]);
                for i in 0..(EQ_BANDS - 1) {
                    if target >= log_centers[i] && target <= log_centers[i + 1] {
                        let t = (target - log_centers[i]) / (log_centers[i + 1] - log_centers[i]);
                        out = f64::from(gains_db[i]) * (1.0 - t) + f64::from(gains_db[i + 1]) * t;
                        break;
                    }
                }
                out
            };
            let mb = (db * 100.0)
                .round()
                .clamp(f64::from(min_mb), f64::from(max_mb));
            mb as i16
        })
        .collect()
}

/// Map Whytify's `0..=12` bass boost slider to Android `BassBoost` strength (`0..=1000`).
/// NOTE: Android `BassBoost` strength is a relative device effect strength, not an exact dB gain.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub fn bass_db_to_strength(bass_db: u8) -> u16 {
    let clamped = bass_db.min(FX_BASS_MAX_DB);
    ((u32::from(clamped) * 1000) / u32::from(FX_BASS_MAX_DB)) as u16
}

pub fn pack_peq(bands: &[PeqBand]) -> ([PeqBand; PEQ_BANDS_MAX], usize) {
    let mut arr = [PeqBand::default(); PEQ_BANDS_MAX];
    let len = bands.len().min(PEQ_BANDS_MAX);
    for (i, b) in bands.iter().take(len).enumerate() {
        arr[i] = b.sanitize();
    }
    (arr, len)
}

/// A one-tap combination. `key` is the i18n key of its name.
#[derive(Clone, Copy, Debug)]
pub struct QuickPreset {
    pub id: &'static str,
    pub key: &'static str,
    pub fx: Fx,
}

const fn quick(
    id: &'static str,
    key: &'static str,
    speed: f64,
    linked: bool,
    reverb: ReverbPreset,
    mix: u8,
    bass: u8,
) -> QuickPreset {
    QuickPreset {
        id,
        key,
        fx: Fx {
            speed,
            pitch: 0.0,
            linked,
            reverb,
            mix,
            bass,
            eq: [0; EQ_BANDS],
            eq_mode: EqMode::Graphic,
            peq_preamp: 0,
            peq_bands: [PeqBand::DEFAULT; PEQ_BANDS_MAX],
            peq_len: 0,
            drive: 0,
            level: false,
            fade: 0,
            rg_mode: ReplayGainMode::Off,
            rg_preamp: 0,
            loudness: TrackLoudness::EMPTY,
        },
    }
}

impl Fx {
    /// The remembered part of `other` (everything but speed, pitch, and per-track loudness).
    fn with_remembered(self, other: &Fx) -> Self {
        Self {
            speed: self.speed,
            pitch: self.pitch,
            loudness: self.loudness,
            ..*other
        }
    }

    /// A quick preset's sound on top of the equalizer, distortion, levelling and crossfade.
    pub fn with_quick(self, q: Fx) -> Self {
        Self {
            speed: q.speed,
            pitch: q.pitch,
            linked: q.linked,
            reverb: q.reverb,
            mix: q.mix,
            bass: q.bass,
            ..self
        }
    }

    /// Back to the original sound; levelling and crossfade are listening preferences and stay.
    pub fn reset(self) -> Self {
        Self {
            level: self.level,
            fade: self.fade,
            ..Self::default()
        }
    }

    pub fn to_playlist_preset(self) -> crate::model::PlaylistFxPreset {
        crate::model::PlaylistFxPreset {
            reverb: self.reverb,
            mix: self.mix,
            bass: self.bass,
            linked: self.linked,
            eq: self.eq,
            eq_mode: self.eq_mode,
            peq_preamp_db: self.peq_preamp,
            peq_bands: self.peq_slice().to_vec(),
            drive: self.drive,
            level: self.level,
            fade: self.fade,
        }
    }

    pub fn with_playlist_preset(self, p: &crate::model::PlaylistFxPreset) -> Self {
        let (peq_bands, peq_len) = pack_peq(&p.peq_bands);
        Self {
            linked: p.linked,
            reverb: p.reverb,
            mix: p.mix.min(FX_MIX_MAX),
            bass: p.bass.min(FX_BASS_MAX_DB),
            eq: clamp_eq(p.eq),
            eq_mode: p.eq_mode,
            peq_preamp: p.peq_preamp_db.clamp(-EQ_MAX_DB, EQ_MAX_DB),
            peq_bands,
            peq_len,
            drive: p.drive.min(FX_DRIVE_MAX),
            level: p.level,
            fade: p.fade.min(FX_FADE_MAX),
            ..self
        }
    }
}

pub const QUICK_PRESETS: [QuickPreset; 4] = [
    quick(
        "normal",
        "fx.quick.normal",
        1.0,
        false,
        ReverbPreset::Off,
        30,
        0,
    ),
    quick(
        "slowed",
        "fx.quick.slowed",
        0.85,
        true,
        ReverbPreset::Hall,
        45,
        3,
    ),
    quick(
        "nightcore",
        "fx.quick.nightcore",
        1.25,
        true,
        ReverbPreset::Off,
        30,
        0,
    ),
    quick(
        "concert",
        "fx.quick.concert",
        1.0,
        false,
        ReverbPreset::Salon,
        35,
        2,
    ),
];

/// Id of the quick preset that equals `fx` (the reverb mix is ignored while the reverb is off).
pub fn matching_quick(fx: &Fx) -> Option<&'static str> {
    QUICK_PRESETS
        .iter()
        .find(|q| {
            let same_mix = !q.fx.reverb_active() && !fx.reverb_active() || q.fx.mix == fx.mix;
            q.fx.speed == fx.speed
                && q.fx.pitch == fx.pitch
                && q.fx.linked == fx.linked
                && q.fx.reverb == fx.reverb
                && same_mix
                && q.fx.bass == fx.bass
        })
        .map(|q| q.id)
}

/// Current effects (shared by the player bar button and the popover).
pub static FX: GlobalSignal<Fx> = Signal::global(|| Fx::from_settings(&store::settings().get()));

/// Pure in-memory state for transient per-playlist effect presets.
/// Never touches `settings.json`, and clears its backup if the user edits effects manually.
#[derive(Default)]
pub struct TransientPresetState {
    backup: Option<Fx>,
}

impl TransientPresetState {
    pub fn apply(&mut self, current: Fx, preset: &crate::model::PlaylistFxPreset) -> Fx {
        if self.backup.is_none() {
            self.backup = Some(current);
        }
        current.with_playlist_preset(preset)
    }

    pub fn apply_speed(&mut self, current: Fx, speed: f64) -> Fx {
        if self.backup.is_none() {
            self.backup = Some(current);
        }
        current.with_speed(speed)
    }

    pub fn on_manual_edit(&mut self) {
        self.backup = None;
    }

    pub fn restore(&mut self) -> Option<Fx> {
        self.backup.take()
    }
}

thread_local! {
    static TRANSIENT: std::cell::RefCell<TransientPresetState> =
        std::cell::RefCell::new(TransientPresetState::default());
}

/// Change the effects: updates the signal, tells the audio page and remembers the persistent part.
/// Manual edits cancel any pending transient playlist preset restore.
pub fn update(change: impl FnOnce(Fx) -> Fx) {
    let prev = *FX.peek();
    let next = change(prev);
    if next == prev {
        return;
    }
    TRANSIENT.with(|s| s.borrow_mut().on_manual_edit());
    *FX.write() = next;
    engine::send(next.to_message());
    remember(&next);
}

/// Set per-track ReplayGain loudness (at track start only, never mid-track).
pub fn set_track_loudness(loudness: TrackLoudness) {
    let prev = *FX.peek();
    if prev.loudness == loudness {
        return;
    }
    let next = Fx { loudness, ..prev };
    *FX.write() = next;
    engine::send(next.to_message());
}

/// Apply a playlist's preset transiently in memory without writing `settings.json`.
pub fn apply_transient_preset(preset: &crate::model::PlaylistFxPreset) {
    let cur = *FX.peek();
    let next = TRANSIENT.with(|s| s.borrow_mut().apply(cur, preset));
    if next != cur {
        *FX.write() = next;
        engine::send(next.to_message());
    }
}

/// Apply a podcast's preferred speed transiently in memory without writing `settings.json`.
pub fn apply_transient_speed(speed: f64) {
    let cur = *FX.peek();
    let next = TRANSIENT.with(|s| s.borrow_mut().apply_speed(cur, speed));
    if next != cur {
        *FX.write() = next;
        engine::send(next.to_message());
    }
}

/// Restore the user's pre-playlist effects in memory (no-op if none or if edited manually).
pub fn restore_transient_preset() {
    let Some(saved) = TRANSIENT.with(|s| s.borrow_mut().restore()) else {
        return;
    };
    if *FX.peek() != saved {
        *FX.write() = saved;
        engine::send(saved.to_message());
    }
}

/// Send the current state to a freshly started audio page (no-op while everything is neutral).
pub fn push_current() {
    let fx = *FX.peek();
    if !fx.is_neutral() {
        engine::send(fx.to_message());
    }
}

fn remember(fx: &Fx) {
    let cur = store::settings().get();
    let saved = Fx::default().with_saved(&cur);
    if saved == saved.with_remembered(fx) {
        return;
    }
    let fx = *fx;
    let saved = store::settings().update(|s| {
        s.apply(SettingsChange::FxReverb(fx.reverb))
            .apply(SettingsChange::FxReverbMix(fx.mix))
            .apply(SettingsChange::FxBassDb(fx.bass))
            .apply(SettingsChange::FxLinked(fx.linked))
            .apply(SettingsChange::FxEq(fx.eq))
            .apply(SettingsChange::FxEqMode(fx.eq_mode))
            .apply(SettingsChange::FxPeqPreampDb(fx.peq_preamp))
            .apply(SettingsChange::FxPeqBands(fx.peq_slice().to_vec()))
            .apply(SettingsChange::FxDrive(fx.drive))
            .apply(SettingsChange::FxLevel(fx.level))
            .apply(SettingsChange::FxFade(fx.fade))
            .apply(SettingsChange::FxRgMode(fx.rg_mode))
            .apply(SettingsChange::FxRgPreampDb(fx.rg_preamp))
    });
    if let Err(e) = saved {
        eprintln!("settings: could not save the sound effects: {e}");
    }
}

thread_local! {
    static LAST_OVERLAY: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Whether the system media overlay needs a fresh position now.
pub fn overlay_due(speed: f64, last: Option<Instant>, now: Instant) -> bool {
    speed != 1.0 && last.is_none_or(|t| now.duration_since(t) >= OVERLAY_REFRESH)
}

/// Called with every position tick: keeps the overlay's timeline right when the speed is not 1.
pub fn refresh_overlay(position: f64) {
    let speed = FX.peek().speed;
    let status = *controller::STATUS.peek();
    let now = Instant::now();
    if status != Status::Playing || !overlay_due(speed, LAST_OVERLAY.get(), now) {
        return;
    }
    LAST_OVERLAY.set(Some(now));
    media_keys::update_playback(status, position);
}

// Local-only tests (see build.rs); `include!` keeps rustfmt from looking for the file.
#[cfg(all(test, private_tests))]
mod tests {
    include!("effects_tests.rs");
}

#[cfg(test)]
mod peq_tests {
    use super::*;
    use crate::store::settings::PeqType;

    #[test]
    fn parametric_eq_neutral_bypass_and_message() {
        let fx = Fx::default().with_eq_mode(EqMode::Parametric);
        assert!(fx.is_neutral());
        let boosted = fx.with_peq_preamp(4.0).with_peq_bands(&[PeqBand {
            filter_type: PeqType::LowShelf,
            freq_hz: 80,
            gain_db: 6,
            q_x10: 7,
        }]);
        assert!(!boosted.is_neutral());
        let msg = boosted.to_message();
        assert_eq!(msg["eqMode"], "parametric");
        assert_eq!(msg["peqPreamp"], 4);
        assert_eq!(msg["peqBands"][0]["type"], "lowshelf");
        assert_eq!(msg["peqBands"][0]["freq"], 80);
    }

    #[test]
    fn transient_playlist_preset_never_writes_settings_and_respects_manual_edits() {
        use crate::model::PlaylistFxPreset;
        use crate::store::versioned::Store;

        let d = std::env::temp_dir().join(format!("wt-plfx-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        let store = Store::<Settings>::open(&d);
        store
            .update(|s| s.apply(SettingsChange::FxBassDb(2)))
            .unwrap();
        store.flush().unwrap();

        let initial = Fx::from_settings(&store.get());
        assert_eq!(initial.bass, 2);

        let preset = PlaylistFxPreset {
            bass: 9,
            reverb: ReverbPreset::Hall,
            mix: 50,
            ..Default::default()
        };
        let mut state = TransientPresetState::default();
        let active = state.apply(initial, &preset);
        assert_eq!(active.bass, 9);
        assert_eq!(active.reverb, ReverbPreset::Hall);

        // Crash / quit case: reopening settings.json on disk still has the user's original bass=2.
        let reopened = Store::<Settings>::open(&d);
        assert_eq!(Fx::from_settings(&reopened.get()).bass, 2);
        assert_eq!(Fx::from_settings(&reopened.get()).reverb, ReverbPreset::Off);

        // Switching away without manual edits restores original Fx.
        assert_eq!(state.restore(), Some(initial));
        assert_eq!(state.restore(), None);

        // Manual edit while preset is active cancels restore so it is never overwritten.
        let _active2 = state.apply(initial, &preset);
        state.on_manual_edit();
        assert_eq!(state.restore(), None);

        // Podcast transient speed: applies speed without touching settings, restores on music.
        let mut pod_state = TransientPresetState::default();
        let pod_fx = pod_state.apply_speed(initial, 1.5);
        assert!((pod_fx.speed - 1.5).abs() < 1e-6);
        assert_eq!(pod_state.restore(), Some(initial));
        let _ = pod_state.apply_speed(initial, 1.5);
        pod_state.on_manual_edit();
        assert_eq!(pod_state.restore(), None);

        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn replaygain_neutral_bypass_depends_on_mode_and_track_gain() {
        let mut fx = Fx::default();
        assert!(fx.is_neutral());
        fx.rg_mode = ReplayGainMode::Track;
        assert!(
            fx.is_neutral(),
            "Track mode with no track gain must preserve neutral bypass"
        );
        fx.loudness = TrackLoudness::from_lufs(-12.0, None);
        assert!(
            !fx.is_neutral(),
            "Track mode with track gain must activate Web Audio"
        );
        fx.rg_mode = ReplayGainMode::Off;
        assert!(fx.is_neutral(), "Off mode must stay neutral even with gain");
    }

    #[test]
    fn replaygain_tags_convert_from_minus_18_ref_to_minus_14_target() {
        // A track at -12 LUFS has an -18 LUFS ReplayGain tag of -6 dB.
        // Converted to our -14 LUFS target, both tagged and measured yield -2 dB.
        let tagged =
            TrackLoudness::from_replaygain_tags(Some(-6.0), Some(-5.5), Some(0.95), Some(0.98));
        let measured = TrackLoudness::from_lufs(-12.0, Some(0.95));
        assert_eq!(tagged.track_gain_db, Some(-2.0));
        assert_eq!(tagged.album_gain_db, Some(-1.5));
        assert_eq!(tagged.track_gain_db, measured.track_gain_db);
        assert_eq!(tagged.track_peak, measured.track_peak);
    }

    #[test]
    fn android_replaygain_and_playback_params_are_bounded() {
        let mut fx = Fx::default();
        assert_eq!(clamped_playback_params(&fx), (1.0, 1.0));
        fx.speed = f64::NAN;
        fx.pitch = f64::INFINITY;
        assert_eq!(clamped_playback_params(&fx), (1.0, 1.0));
        fx.speed = 3.0;
        fx.pitch = -24.0;
        let (sp, pr) = clamped_playback_params(&fx);
        assert!((sp - 2.0).abs() < 1e-6);
        assert!((pr - 0.5).abs() < 1e-6);

        let mut rg = Fx {
            rg_mode: ReplayGainMode::Track,
            loudness: TrackLoudness {
                track_gain_db: Some(f64::NAN),
                ..Default::default()
            },
            ..Default::default()
        };
        assert!((effective_replaygain_linear(&rg, 0.8) - 0.8).abs() < 1e-6);

        rg.loudness.track_gain_db = Some(-6.0);
        assert!((effective_replaygain_linear(&rg, 1.0) - 0.501_187).abs() < 1e-3);
        rg.loudness.track_gain_db = Some(6.0);
        assert!((effective_replaygain_linear(&rg, 1.0) - 1.0).abs() < 1e-6);

        rg.loudness.track_gain_db = Some(0.0);
        rg.loudness.track_peak = Some(2.0);
        assert!((effective_replaygain_linear(&rg, 1.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn eq_log_interpolation_and_bass_strength_mapping() {
        let gains = [6, 4, 2, 0, 0, 0, 0, 2, 4, 6];
        let device = [60, 230, 910, 3600, 14000];
        let mapped = map_eq_bands_to_device(&gains, &device, -1500, 1500);
        assert_eq!(mapped.len(), 5);
        assert!(mapped[0] > 350 && mapped[0] < 450); // near 64 Hz (+4 dB)
        assert!(mapped[4] > 500 && mapped[4] <= 600); // between 8k (+4) and 16k (+6)

        // Millibel clamping.
        let extreme = [12, 12, 12, 0, 0, 0, 0, -12, -12, -12];
        let clamped = map_eq_bands_to_device(&extreme, &[32, 16000], -1000, 1000);
        assert_eq!(clamped, vec![1000, -1000]);
        assert!(map_eq_bands_to_device(&gains, &[], -1500, 1500).is_empty());
        assert!(map_eq_bands_to_device(&gains, &[100], 500, -500).is_empty());

        // Bass boost strength mapping (0..=12 -> 0..=1000).
        assert_eq!(bass_db_to_strength(0), 0);
        assert_eq!(bass_db_to_strength(6), 500);
        assert_eq!(bass_db_to_strength(12), 1000);
        assert_eq!(bass_db_to_strength(99), 1000);
    }
}
