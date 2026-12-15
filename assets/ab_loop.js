/* Pure A-B loop boundary check for the audio bridge.
 * Tested under Node by tools/js-tests/ab_loop.test.mjs.
 */
(function (root, factory) {
  var api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.owAbLoop = api;
})(typeof self !== 'undefined' ? self : this, function () {
  function loopTarget(loop, currentTime) {
    if (!loop || typeof loop.a !== 'number' || typeof loop.b !== 'number') return null;
    if (!isFinite(loop.a) || !isFinite(loop.b) || !isFinite(currentTime)) return null;
    if (loop.a < 0 || loop.b <= loop.a) return null;
    return currentTime >= loop.b ? loop.a : null;
  }

  return { loopTarget: loopTarget };
});
