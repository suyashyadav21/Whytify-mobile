/* Pure audio output device normalization and loss-detection helpers.
 * Tested under Node by tools/js-tests/audio_devices.test.mjs.
 */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.owAudioDevices = api;
})(typeof self !== 'undefined' ? self : this, function () {
  function normalizeOutputs(rawList) {
    if (!Array.isArray(rawList)) return [];
    var seen = Object.create(null);
    var out = [];
    var n = 0;
    for (var i = 0; i < rawList.length; i++) {
      var d = rawList[i];
      if (!d || d.kind !== 'audiooutput') continue;
      var id = typeof d.deviceId === 'string' ? d.deviceId : '';
      if (!id || seen[id]) continue;
      seen[id] = true;
      n += 1;
      var label = typeof d.label === 'string' ? d.label.trim() : '';
      out.push({ id: id, label: label || ('Output ' + n) });
    }
    return out;
  }

  function resolveDeviceLoss(devices, selectedId) {
    var sel = typeof selectedId === 'string' ? selectedId : '';
    if (!sel) return { lost: false, nextId: '' };
    var found = Array.isArray(devices) && devices.some(function (d) { return d && d.id === sel; });
    return found ? { lost: false, nextId: sel } : { lost: true, nextId: '' };
  }

  return { normalizeOutputs: normalizeOutputs, resolveDeviceLoss: resolveDeviceLoss };
});
