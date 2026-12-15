/* Whytify effect math that needs no Web Audio: distortion curve, loudness levelling and the
 * equalizer layout. Pure, so tests/js/fx_curves.test.mjs can check it under Node.
 */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.owFxCurves = api;
})(typeof self !== 'undefined' ? self : this, function () {
  /* Ids and order match EQ_FREQS in src/player/effects.rs. */
  var EQ_FREQS = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
  var LEVEL_TARGET_DB = -17;
  var LEVEL_RANGE_DB = 9;
  var SILENCE_DB = -50;

  function eqType(i) { return i === 0 ? 'lowshelf' : i === EQ_FREQS.length - 1 ? 'highshelf' : 'peaking'; }

  /* Soft clip (1+k)x / (1+k|x|); drive 0..1. */
  function shape(x, drive) {
    var k = drive * 50;
    return (1 + k) * x / (1 + k * Math.abs(x));
  }

  function curve(drive, n) {
    var out = new Float32Array(n);
    for (var i = 0; i < n; i++) out[i] = shape(i * 2 / (n - 1) - 1, drive);
    return out;
  }

  /* Gain that brings a mid-level signal (0.25) back to where it was before the clipper. */
  function makeup(drive) { return drive > 0 ? 0.25 / shape(0.25, drive) : 1; }

  function rmsDb(samples) {
    var sum = 0;
    for (var i = 0; i < samples.length; i++) sum += samples[i] * samples[i];
    var rms = Math.sqrt(sum / Math.max(1, samples.length));
    return rms > 0 ? 20 * Math.log10(rms) : -Infinity;
  }

  /* Next smoothed loudness (dB) and the gain (linear) that moves it to the target. Silence keeps
   * the previous estimate so quiet intros and pauses do not pump the volume up. */
  function level(prevDb, nowDb) {
    var est = nowDb < SILENCE_DB ? prevDb : prevDb === null ? nowDb : prevDb + (nowDb - prevDb) * 0.08;
    if (est === null) return { db: null, gain: 1 };
    var adjust = Math.max(-LEVEL_RANGE_DB, Math.min(LEVEL_RANGE_DB, LEVEL_TARGET_DB - est));
    return { db: est, gain: Math.pow(10, adjust / 20) };
  }

  /* Crossfade gain at `pos` of a `dur`-second song played at `rate`: down to 0 over the last `fade`
   * seconds, up from 0 over the first min(fade, 4). Songs shorter than three fades are left alone. */
  function fadeGain(pos, dur, rate, fade) {
    if (!(fade > 0) || !isFinite(dur) || dur < fade * 3) return 1;
    var r = rate > 0 ? rate : 1;
    var out = (dur - pos) / r / fade;
    var into = pos / r / Math.min(fade, 4);
    return Math.max(0, Math.min(1, out, into));
  }

  function dbToLinear(db) {
    return Math.pow(10, Math.max(-24, Math.min(24, +db || 0)) / 20);
  }

  function preampGain(preampDb) {
    return dbToLinear(Math.max(-12, Math.min(12, +preampDb || 0)));
  }

  /* Clipping guard for parametric EQ: sums positive band boosts (or takes peak if narrow) and
   * adds preamp; if net positive boost > 0 dB, attenuates so output cannot clip digitally. */
  function peqGuardGain(preampDb, bands) {
    var pre = Math.max(-12, Math.min(12, +preampDb || 0));
    var maxBoost = 0;
    if (Array.isArray(bands)) {
      for (var i = 0; i < bands.length; i++) {
        var b = bands[i];
        var g = b && typeof b.gain === 'number' ? Math.max(-12, Math.min(12, b.gain)) : 0;
        if (g > 0) maxBoost += g;
      }
    }
    var netBoost = pre + Math.min(24, maxBoost);
    return netBoost > 0 ? Math.pow(10, -netBoost / 20) : 1;
  }

  /* ReplayGain linear multiplier.
   * Album mode falls back to Track when albumDb is null.
   * When peak is known (> 0), caps gain so peak * linear <= 1.0 (0 dBFS).
   * When no peak is known (e.g. streams), caps positive gain at +3 dB. */
  function replayGainLinear(trackDb, albumDb, mode, preampDb, trackPeak, albumPeak) {
    if (mode !== 'track' && mode !== 'album') return { active: false, gain: 1 };
    var useAlbum = mode === 'album' && typeof albumDb === 'number' && isFinite(albumDb);
    var gainDb = useAlbum ? albumDb : trackDb;
    if (typeof gainDb !== 'number' || !isFinite(gainDb)) return { active: false, gain: 1 };
    var peak = useAlbum ? albumPeak : trackPeak;
    var pre = Math.max(-12, Math.min(12, +preampDb || 0));
    var totalDb = gainDb + pre;
    if (typeof peak === 'number' && isFinite(peak) && peak > 0) {
      var maxDb = -20 * Math.log10(peak);
      totalDb = Math.min(totalDb, maxDb);
    } else {
      totalDb = Math.min(totalDb, 3);
    }
    totalDb = Math.max(-24, totalDb);
    return { active: true, gain: Math.pow(10, totalDb / 20) };
  }

  function shouldLevelRun(fxLevel, rgActive) {
    return !!fxLevel && !rgActive;
  }

  return {
    fadeGain: fadeGain, EQ_FREQS: EQ_FREQS, eqType: eqType, shape: shape,
    curve: curve, makeup: makeup, rmsDb: rmsDb, level: level,
    dbToLinear: dbToLinear, preampGain: preampGain, peqGuardGain: peqGuardGain,
    replayGainLinear: replayGainLinear, shouldLevelRun: shouldLevelRun
  };
});
