//! Local file loudness measurement (EBU R128 / ITU-R BS.1770) and separate disk cache.
//!
//! Never scans the library: files are measured one at a time at low priority only when played or
//! prefetched, using bounded streaming decode, and cached in `loudness-cache.json` keyed by
//! `(path, size, mtime_ms)`.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::UNIX_EPOCH;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

const CACHE_FILE: &str = "loudness-cache.json";
const MAX_ENTRIES: usize = 4096;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CachedLoudness {
    pub size: u64,
    pub mtime_ms: u64,
    pub lufs: f64,
    pub peak: f64,
}

#[derive(Clone)]
pub struct LoudnessCache {
    file: PathBuf,
    entries: Arc<Mutex<HashMap<String, CachedLoudness>>>,
    /// Ensures at most one file is measured at a time.
    measure_lock: Arc<tokio::sync::Mutex<()>>,
}

fn file_stamp(path: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let size = meta.len();
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64);
    Some((size, mtime_ms))
}

fn cache_key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

impl LoudnessCache {
    pub fn open(data_dir: &Path) -> Self {
        let file = data_dir.join(CACHE_FILE);
        let entries: HashMap<String, CachedLoudness> = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            file,
            entries: Arc::new(Mutex::new(entries)),
            measure_lock: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    pub fn get(&self, path: &Path) -> Option<(f64, f64)> {
        let (size, mtime_ms) = file_stamp(path)?;
        let key = cache_key(path);
        let map = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = map.get(&key)?;
        if entry.size == size && entry.mtime_ms == mtime_ms && entry.lufs.is_finite() {
            Some((entry.lufs, entry.peak))
        } else {
            None
        }
    }

    pub fn put(&self, path: &Path, size: u64, mtime_ms: u64, lufs: f64, peak: f64) {
        if !lufs.is_finite() || !peak.is_finite() {
            return;
        }
        let key = cache_key(path);
        let snapshot = {
            let mut map = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
            if map.len() >= MAX_ENTRIES && !map.contains_key(&key) {
                if let Some(first) = map.keys().next().cloned() {
                    map.remove(&first);
                }
            }
            map.insert(
                key,
                CachedLoudness {
                    size,
                    mtime_ms,
                    lufs,
                    peak,
                },
            );
            serde_json::to_vec(&*map).ok()
        };
        if let Some(bytes) = snapshot {
            if let Some(parent) = self.file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let tmp = self
                .file
                .with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4()));
            if std::fs::write(&tmp, bytes).is_ok() {
                if std::fs::rename(&tmp, &self.file).is_err() {
                    let _ = std::fs::remove_file(&tmp);
                }
            } else {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }

    /// Remove any cached measurement for `path` and persist the cache.
    pub fn invalidate(&self, path: &Path) {
        let key = cache_key(path);
        let snapshot = {
            let mut map = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
            if map.remove(&key).is_none() {
                return;
            }
            serde_json::to_vec(&*map).ok()
        };
        if let Some(bytes) = snapshot {
            let tmp = self
                .file
                .with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4()));
            if std::fs::write(&tmp, bytes).is_ok() {
                if std::fs::rename(&tmp, &self.file).is_err() {
                    let _ = std::fs::remove_file(&tmp);
                }
            } else {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }

    /// Measure `path` at low priority (one file at a time) if not already cached.
    pub async fn measure_if_needed(&self, path: PathBuf) -> Option<(f64, f64)> {
        if let Some(hit) = self.get(&path) {
            return Some(hit);
        }
        let _guard = self.measure_lock.lock().await;
        if let Some(hit) = self.get(&path) {
            return Some(hit);
        }
        let this = self.clone();
        tokio::task::spawn_blocking(move || {
            let (size, mtime_ms) = file_stamp(&path)?;
            let (lufs, peak) = measure_file(&path).ok()?;
            this.put(&path, size, mtime_ms, lufs, peak);
            Some((lufs, peak))
        })
        .await
        .ok()
        .flatten()
    }
}

/// Stream-decode `path` with bounded memory and compute EBU R128 integrated loudness (LUFS) + peak.
pub fn measure_file(path: &Path) -> Result<(f64, f64), String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| e.to_string())?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| "no audio track".to_owned())?;
    let track_id = track.id;
    let audio_params = match &track.codec_params {
        Some(CodecParameters::Audio(p)) => p,
        _ => return Err("no audio codec parameters".to_owned()),
    };
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(audio_params, &AudioDecoderOptions::default())
        .map_err(|e| e.to_string())?;

    let mut r128: Option<ebur128::EbuR128> = None;
    let mut sample_buf: Vec<f32> = Vec::new();
    let mut max_peak: f64 = 0.0;
    let mut packets: u32 = 0;

    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                break;
            }
            Err(SymphoniaError::ResetRequired) => break,
            Err(e) => return Err(e.to_string()),
        };
        if packet.track_id != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(e) => return Err(e.to_string()),
        };
        let spec = decoded.spec();
        let channels = spec.channels().count() as u32;
        if channels == 0 || decoded.frames() == 0 {
            continue;
        }
        let rate = spec.rate();
        let meter = match r128.as_mut() {
            Some(m) => m,
            None => {
                let m = ebur128::EbuR128::new(
                    channels,
                    rate,
                    ebur128::Mode::I | ebur128::Mode::SAMPLE_PEAK,
                )
                .map_err(|e| format!("{e:?}"))?;
                r128.insert(m)
            }
        };
        let needed = decoded.frames() * channels as usize;
        if sample_buf.len() < needed {
            sample_buf.resize(needed, 0.0);
        }
        decoded.copy_to_slice_interleaved(&mut sample_buf[..needed]);
        let samples = &sample_buf[..needed];
        for &s in samples {
            let abs = f64::from(s.abs());
            if abs > max_peak {
                max_peak = abs;
            }
        }
        meter
            .add_frames_f32(samples)
            .map_err(|e| format!("{e:?}"))?;
        packets = packets.wrapping_add(1);
        if packets.is_multiple_of(64) {
            std::thread::yield_now();
        }
    }

    let meter = r128.ok_or_else(|| "empty audio stream".to_owned())?;
    let lufs = meter.loudness_global().map_err(|e| format!("{e:?}"))?;
    if !lufs.is_finite() {
        return Err("non-finite loudness".into());
    }
    Ok((lufs, max_peak))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn write_sine_wav(path: &Path, freq_hz: f64, secs: f64, rate: u32) {
        let frames = (secs * f64::from(rate)) as u32;
        let channels: u16 = 2;
        let bits: u16 = 16;
        let data_bytes = frames * u32::from(channels) * u32::from(bits / 8);
        let mut out = Vec::with_capacity(44 + data_bytes as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * u32::from(channels) * u32::from(bits / 8)).to_le_bytes());
        out.extend_from_slice(&(channels * (bits / 8)).to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_bytes.to_le_bytes());
        for i in 0..frames {
            let s = (2.0 * PI * freq_hz * f64::from(i) / f64::from(rate)).sin();
            let q = (s * 32767.0).round() as i16;
            out.extend_from_slice(&q.to_le_bytes());
            out.extend_from_slice(&q.to_le_bytes());
        }
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn stereo_full_scale_997hz_sine_measures_near_0_lufs() {
        let dir = std::env::temp_dir().join(format!("wt-lufs-sine-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("sine997.wav");
        write_sine_wav(&wav, 997.0, 2.0, 44_100);
        let (lufs, peak) = measure_file(&wav).unwrap();
        // Two identical 0 dBFS channels sum to 0.00 LUFS under ITU-R BS.1770 (mono is -3.01).
        assert!(
            lufs.abs() < 0.35,
            "expected ~0.00 LUFS for stereo 997 Hz full-scale sine, got {lufs}"
        );
        assert!((peak - 1.0).abs() < 0.01, "expected peak ~ 1.0, got {peak}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "manual timing check for audio loudness measurement"]
    fn bench_four_minute_wav_measurement() {
        if let Some(file) = std::env::var_os("WHYTIFY_BENCH_FILE") {
            let path = PathBuf::from(&file);
            let start = std::time::Instant::now();
            let (lufs, peak) = measure_file(&path).unwrap();
            let elapsed = start.elapsed();
            eprintln!(
                "{} measured in {:.1} ms (lufs={lufs:.2}, peak={peak:.3})",
                path.display(),
                elapsed.as_secs_f64() * 1000.0
            );
            return;
        }
        let dir = std::env::temp_dir().join(format!("wt-lufs-bench-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("four_min.wav");
        write_sine_wav(&wav, 997.0, 240.0, 44_100);
        let start = std::time::Instant::now();
        let (lufs, peak) = measure_file(&wav).unwrap();
        let elapsed = start.elapsed();
        eprintln!(
            "4-min 44.1kHz stereo WAV measured in {:.1} ms (lufs={lufs:.2}, peak={peak:.3})",
            elapsed.as_secs_f64() * 1000.0
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cache_invalidates_when_size_or_mtime_changes() {
        let dir = std::env::temp_dir().join(format!("wt-lufs-cache-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let audio = dir.join("song.wav");
        std::fs::write(&audio, b"12345").unwrap();
        let (size, mtime) = file_stamp(&audio).unwrap();

        let cache = LoudnessCache::open(&dir);
        cache.put(&audio, size, mtime, -14.2, 0.95);
        assert_eq!(cache.get(&audio), Some((-14.2, 0.95)));

        // Different size -> cache miss.
        std::fs::write(&audio, b"123456").unwrap();
        assert_eq!(cache.get(&audio), None);

        // Restore size, simulate different mtime in cache -> cache miss.
        std::fs::write(&audio, b"12345").unwrap();
        let (size2, mtime2) = file_stamp(&audio).unwrap();
        cache.put(&audio, size2, mtime2 + 1000, -14.2, 0.95);
        assert_eq!(cache.get(&audio), None);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
