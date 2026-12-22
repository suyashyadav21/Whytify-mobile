// Feature-gated marker only: no track data, no timer or network access.
(function () {
  let count = 0;
  let renderedRevision = 0;
  function log(kind, revision) {
    if (count >= 2048) return;
    count++;
    console.info('R7DIAG_JS seq=' + count + ' kind=' + kind + ' rev=' + revision + ' mono_ms=' + Math.round(performance.now()));
  }
  document.addEventListener('visibilitychange', function () {
    log(document.visibilityState === 'visible' ? 'visible' : 'hidden', 0);
  });
  document.addEventListener('click', function () { log('ui_click', renderedRevision); }, true);
  document.addEventListener('pointerup', function () { log('ui_pointerup', renderedRevision); }, true);
  function attach() {
    const marker = document.getElementById('ow-diagnostic-revision');
    if (!marker) return false;
    function acknowledge() {
      const rev = marker.getAttribute('data-revision');
      if (!/^\d+$/.test(rev || '')) return;
      requestAnimationFrame(function () { renderedRevision = rev; log('dom_frame', rev); });
    }
    new MutationObserver(acknowledge).observe(marker, { attributes: true, attributeFilter: ['data-revision'] });
    acknowledge();
    return true;
  }
  if (!attach()) {
    const wait = new MutationObserver(function () { if (attach()) wait.disconnect(); });
    wait.observe(document.documentElement, { childList: true, subtree: true });
  }
})();
