/* Whytify audio bridge: the ONE hidden <audio> element.
 * Rust runs this script through document::eval; every event is sent back with dioxus.send(object).
 * Commands arrive as window.owAudio.cmd({c: "...", ...}). Nothing here polls: while paused no timer
 * runs, and "timeupdate" (browser driven, ~4 Hz) is the only periodic message while playing.
 */
(function () {
  if (window.owAudio && window.owAudio.dispose) window.owAudio.dispose();

  var a = document.getElementById('ow-audio');
  if (!a) {
    a = document.createElement('audio');
    a.id = 'ow-audio';
    a.preload = 'auto';
    a.setAttribute('aria-hidden', 'true');
    a.style.display = 'none';
    document.body.appendChild(a);
  }

  /* CORS-enabled loads: required by the sound effects (a cross-origin element routed through Web Audio is
   * silent otherwise). The loopback proxy answers with Access-Control-Allow-Origin for this page's origin only. */
  a.crossOrigin = 'anonymous';

  var gen = 0;          /* load generation, echoed in every event so Rust can drop stale ones */
  var suppress = false; /* true between load() and "loadstart": ignore events of the old source */
  var pendingStart = 0;
  var wantPlay = false;
  var lastTime = 0;
  var outputs = -1;
  var selectedOutput = '';
  var debugDevices = false;
  var abLoop = null;
  var abRaf = 0;

  function send(o) { o.g = gen; try { dioxus.send(o); } catch (e) { /* page is going away */ } }
  function store(k, v) { try { localStorage.setItem(k, String(v)); } catch (e) { /* storage may be blocked */ } }
  function read(k) { try { return localStorage.getItem(k); } catch (e) { return null; } }
  function finite(n) { return typeof n === 'number' && isFinite(n) && n > 0 ? n : null; }
  function time(force) {
    var now = Date.now();
    if (!force && now - lastTime < 240) return;
    lastTime = now;
    send({ t: 'time', pos: a.currentTime || 0, dur: finite(a.duration) });
  }
  function volume() { send({ t: 'vol', v: a.volume, muted: a.muted }); }

  function stopAbRaf() {
    if (abRaf) { cancelAnimationFrame(abRaf); abRaf = 0; }
  }
  function checkAbLoop() {
    if (!abLoop || suppress || !window.owAbLoop) return;
    var jump = window.owAbLoop.loopTarget(abLoop, a.currentTime);
    if (jump !== null) {
      try { a.currentTime = jump; } catch (e) { /* ignore */ }
      time(true);
    }
  }
  function stepAbRaf() {
    abRaf = 0;
    if (!abLoop || a.paused) return;
    checkAbLoop();
    abRaf = requestAnimationFrame(stepAbRaf);
  }
  function syncAbRaf() {
    if (abLoop && !a.paused && !abRaf) abRaf = requestAnimationFrame(stepAbRaf);
    else if (!abLoop || a.paused) stopAbRaf();
  }
  function setAbLoop(aPos, bPos) {
    if (typeof aPos === 'number' && typeof bPos === 'number' && bPos > aPos) {
      abLoop = { a: aPos, b: bPos };
      checkAbLoop();
    } else {
      abLoop = null;
    }
    syncAbRaf();
  }

  var on = {
    timeupdate: function () { if (!suppress) { checkAbLoop(); time(false); } },
    durationchange: function () { if (!suppress) time(true); },
    loadedmetadata: function () {
      if (suppress) return;
      if (pendingStart > 0) { try { a.currentTime = pendingStart; } catch (e) { /* not seekable yet */ } }
      pendingStart = 0;
      time(true);
      if (wantPlay) { start(); }
    },
    playing: function () { if (!suppress) { syncAbRaf(); send({ t: 'state', s: 'playing' }); } },
    pause: function () { if (!suppress && !a.ended) { stopAbRaf(); send({ t: 'state', s: 'paused' }); } },
    waiting: function () { if (!suppress && !a.paused) send({ t: 'state', s: 'buffering' }); },
    ended: function () { if (!suppress) { stopAbRaf(); send({ t: 'state', s: 'ended' }); } },
    error: function () {
      if (suppress || !a.getAttribute('src')) return;
      send({ t: 'error', code: a.error ? a.error.code : 0 });
    },
    loadstart: function () { suppress = false; },
    volumechange: volume
  };
  Object.keys(on).forEach(function (k) { a.addEventListener(k, on[k]); });

  function start() {
    var p = a.play();
    if (p && p.catch) p.catch(function (e) {
      if (e && e.name === 'AbortError') return; /* a newer load() replaced this one */
      send({ t: 'error', code: 0 });
    });
  }

  /* Output device enumeration & removal detection (never requests microphone permission). */
  function refreshDevices(checkLoss) {
    if (!navigator.mediaDevices || !navigator.mediaDevices.enumerateDevices) return Promise.resolve();
    return navigator.mediaDevices.enumerateDevices().then(function (list) {
      if (debugDevices) {
        send({
          t: 'debug_devices',
          raw: list.map(function (d) {
            return { kind: d.kind, hasId: !!d.deviceId, hasLabel: !!d.label };
          })
        });
      }
      var outs = window.owAudioDevices ? window.owAudioDevices.normalizeOutputs(list) : [];
      send({ t: 'devices', list: outs });
      if (checkLoss) {
        var lost = (outputs >= 0 && outs.length < outputs) ||
          (window.owAudioDevices && window.owAudioDevices.resolveDeviceLoss(outs, selectedOutput).lost);
        if (lost) send({ t: 'device_lost' });
      }
      outputs = outs.length;
    }, function () { /* ignore */ });
  }
  function onDevices() { refreshDevices(true); }
  function setOutput(id) {
    selectedOutput = typeof id === 'string' ? id : '';
    window.owAudio.sinkId = selectedOutput;
    if (typeof a.setSinkId === 'function') {
      a.setSinkId(selectedOutput).catch(function () { /* unsupported or device gone */ });
    }
    if (window.owFx && window.owFx.setSinkId) window.owFx.setSinkId(selectedOutput);
  }
  if (navigator.mediaDevices && navigator.mediaDevices.addEventListener) {
    navigator.mediaDevices.addEventListener('devicechange', onDevices);
    refreshDevices(false);
  }

  /* Sleep timer: lower the volume to silence over `secs`, pause, then put the volume back.
   * A newer fade or 'fade_cancel' stops a running one and restores its starting volume. */
  var fade = null;
  function fadeCancel() {
    if (!fade) return;
    clearInterval(fade.id);
    a.volume = fade.from;
    fade = null;
  }
  function fadePause(secs) {
    fadeCancel();
    var f = { from: a.volume, step: 0, id: 0 }, steps = 20;
    f.id = setInterval(function () {
      f.step++;
      a.volume = f.from * (1 - f.step / steps);
      if (f.step >= steps) { fadeCancel(); a.pause(); }
    }, Math.max(10, secs * 1000 / steps));
    fade = f;
  }

  var saved = parseFloat(read('ow.volume'));
  a.volume = isFinite(saved) ? Math.min(1, Math.max(0, saved)) : 0.8;
  a.muted = read('ow.muted') === 'true';

  window.owAudio = {
    el: a,
    send: function (o) { try { dioxus.send(o); } catch (e) { /* page is going away */ } },
    cmd: function (m) {
      switch (m.c) {
        case 'load':
          gen = m.g; suppress = true; wantPlay = !!m.play; pendingStart = m.start || 0;
          setAbLoop(null, null);
          a.pause();
          a.src = m.url;
          a.load();
          break;
        case 'play': start(); break;
        case 'pause': a.pause(); break;
        case 'stop': setAbLoop(null, null); suppress = true; wantPlay = false; a.pause(); a.removeAttribute('src'); a.load(); break;
        case 'seek': try { a.currentTime = Math.max(0, m.pos); } catch (e) { /* ignore */ } time(true); break;
        case 'volume': a.volume = Math.min(1, Math.max(0, m.v)); store('ow.volume', a.volume); break;
        case 'mute': a.muted = !!m.on; store('ow.muted', a.muted); break;
        case 'hello': debugDevices = !!m.debug; volume(); refreshDevices(false); break;
        case 'output': setOutput(m.id); break;
        case 'ab_loop': setAbLoop(m.a, m.b); break;
        case 'fx': if (window.owFx) window.owFx.apply(m); break;
        case 'fade_pause': fadePause(m.secs); break;
        case 'fade_cancel': fadeCancel(); break;
      }
    },
    dispose: function () {
      stopAbRaf();
      fadeCancel();
      Object.keys(on).forEach(function (k) { a.removeEventListener(k, on[k]); });
      if (navigator.mediaDevices && navigator.mediaDevices.removeEventListener) {
        navigator.mediaDevices.removeEventListener('devicechange', onDevices);
      }
    }
  };
  volume();
})();
