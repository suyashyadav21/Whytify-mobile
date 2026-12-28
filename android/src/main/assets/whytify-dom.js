// Fixed DOM operations. The argument is JSON data, never JavaScript source.
(function(json) {
    'use strict';
    var d = JSON.parse(json), r = document.documentElement;
    function style(id, css) {
        var s = document.getElementById(id);
        if (!s) { s = document.createElement('style'); s.id = id; }
        s.textContent = css;
        document.head.appendChild(s);
    }
    switch (d.op) {
    case 'theme':
        if (!['system', 'dark', 'light'].includes(d.theme) ||
            !['indigo', 'teal', 'blue', 'violet', 'rose', 'orange', 'green'].includes(d.accent)) return;
        if (d.theme === 'system') r.removeAttribute('data-theme');
        else r.setAttribute('data-theme', d.theme);
        r.setAttribute('data-accent', d.accent);
        if (d.low_power) r.setAttribute('data-low-power', '');
        else r.removeAttribute('data-low-power');
        break;
    case 'blur':
        if (d.pixels === 18 || d.pixels === 56) r.style.setProperty('--ow-bd-blur', d.pixels + 'px');
        break;
    case 'palette':
        if (window.__owTheme) window.__owTheme.apply(d.palette);
        break;
    case 'clear_palette':
        if (window.__owTheme) window.__owTheme.clear();
        break;
    case 'custom':
        style('ow-custom', d.css);
        d.flags.forEach(function(f) {
            if (!['data-fixed-accent', 'data-no-cover-bg', 'data-no-border', 'data-no-motion', 'data-lyrics-center'].includes(f[0])) return;
            if (f[1]) r.setAttribute(f[0], ''); else r.removeAttribute(f[0]);
        });
        if (window.__owTheme && window.__owTheme.refresh) window.__owTheme.refresh();
        var u = document.getElementById('ow-user-css');
        if (u) document.head.appendChild(u);
        break;
    case 'user_css': style('ow-user-css', d.css); break;
    case 'capture':
        var s = document.getElementById(d.id);
        try { if (s && Number.isInteger(d.pointer)) s.setPointerCapture(d.pointer); } catch (_) {}
        break;
    case 'menu_open':
        if (typeof d.id === 'string' && d.placement && window.ow) window.ow.menuOpen(d.id, d.placement);
        break;
    case 'menu_close':
        if (typeof d.id === 'string' && window.ow) window.ow.menuClose(d.id);
        break;
    case 'eq_watch':
        if (typeof d.id === 'string' && typeof d.watch === 'boolean' && window.ow) window.ow.eqWatch(d.id, d.watch);
        break;
    case 'mini_observe':
        if (typeof d.id === 'string' && typeof d.watch === 'boolean' && window.ow) window.ow.miniObserve(d.id, d.watch);
        break;
    case 'set_input_value':
        if (typeof d.id === 'string' && typeof d.value === 'string') {
            var inp = document.getElementById(d.id);
            if (inp && inp.tagName === 'INPUT' && inp.value !== d.value) inp.value = d.value;
        }
        break;
    case 'tab_scroll':
        if (typeof d.tab === 'string' && ['home', 'search', 'library', 'more'].includes(d.tab)) {
            // B5 closure: monotonic seq guards rapid A -> B -> A rAF ordering.
            var st = window.__owMobileScroll || (window.__owMobileScroll = { tab: null, seq: 0, top: Object.create(null) });
            var mySeq = ++st.seq;
            var main = document.getElementById('ow-main');
            if (main) {
                if (st.tab !== null && st.tab !== d.tab) st.top[st.tab] = main.scrollTop;
                st.tab = d.tab;
                var target = Object.prototype.hasOwnProperty.call(st.top, d.tab) ? st.top[d.tab] : 0;
                requestAnimationFrame(function() {
                    if (st.seq === mySeq && st.tab === d.tab) main.scrollTop = target;
                });
            } else {
                st.tab = d.tab;
            }
            // C2: reconcile pending visual tab highlight on authoritative Rust route commit.
            if (window.__owNavFeedback && window.__owNavFeedback.onCommit) {
                window.__owNavFeedback.onCommit(d.tab);
            }
            // Install scoped delegated pointer feedback listeners once (CSP-safe, zero eval).
            if (!window.__owNavFeedback && typeof document.addEventListener === 'function') {
                var activePtr = null, navSeq = 0, revertTimer = 0, clickTimer = 0;
                var pending = null;
                var perf = [];
                function clearTimers() {
                    if (revertTimer) { clearTimeout(revertTimer); revertTimer = 0; }
                    if (clickTimer) { clearTimeout(clickTimer); clickTimer = 0; }
                }
                function clearPress() {
                    if (activePtr && activePtr.el) activePtr.el.removeAttribute('data-nav-press');
                    activePtr = null;
                }
                function clearPending() {
                    clearTimers();
                    pending = null;
                    if (typeof document.querySelectorAll === 'function') {
                        var els = document.querySelectorAll('[data-nav-pending]');
                        for (var i = 0; i < els.length; i++) els[i].removeAttribute('data-nav-pending');
                        var navs = document.querySelectorAll('[data-nav-has-pending]');
                        for (var j = 0; j < navs.length; j++) navs[j].removeAttribute('data-nav-has-pending');
                    }
                }
                function findNav(node) {
                    while (node && node !== document) {
                        if (node.tagName === 'NAV') return node;
                        node = node.parentNode;
                    }
                    return null;
                }
                function isInside(parent, node) {
                    while (node && node !== document) {
                        if (node === parent) return true;
                        node = node.parentNode;
                    }
                    return false;
                }
                function findTab(node) {
                    while (node && node !== document) {
                        if (node.getAttribute && node.getAttribute('data-mobile-tab') !== null) return node;
                        node = node.parentNode;
                    }
                    return null;
                }
                function nowMs() {
                    return (window.performance && performance.now) ? performance.now() : Date.now();
                }
                document.addEventListener('pointerdown', function(e) {
                    if (e.button && e.button !== 0) return;
                    var el = findTab(e.target);
                    if (!el) return;
                    clearPress();
                    el.setAttribute('data-nav-press', 'true');
                    activePtr = { id: e.pointerId, x: e.clientX || 0, y: e.clientY || 0, el: el, tDown: nowMs() };
                }, true);
                document.addEventListener('pointermove', function(e) {
                    if (!activePtr || e.pointerId !== activePtr.id) return;
                    var dx = (e.clientX || 0) - activePtr.x, dy = (e.clientY || 0) - activePtr.y;
                    if (dx * dx + dy * dy > 144) clearPress();
                }, true);
                document.addEventListener('pointercancel', function(e) {
                    if (!activePtr || e.pointerId !== activePtr.id) return;
                    clearPress();
                }, true);
                document.addEventListener('pointerup', function(e) {
                    if (!activePtr || e.pointerId !== activePtr.id) return;
                    var info = activePtr;
                    clearPress();
                    if (e.target && !isInside(info.el, e.target)) return;
                    if (info.el.getAttribute && info.el.getAttribute('aria-current') === 'page') return;
                    var key = info.el.getAttribute && info.el.getAttribute('data-nav-key');
                    if (!key) return;
                    var myIntent = ++navSeq;
                    clearPending();
                    pending = { seq: myIntent, key: key, el: info.el, clicked: false };
                    info.el.setAttribute('data-nav-pending', 'true');
                    var nav = findNav(info.el);
                    if (nav && nav.setAttribute) nav.setAttribute('data-nav-has-pending', 'true');
                    if (perf.length >= 64) perf.shift();
                    perf.push({ seq: myIntent, tDown: info.tDown, tUp: nowMs(), tCommit: 0 });
                    // Fast clear if pointerup never produced a click (e.g. gesture canceled).
                    clickTimer = setTimeout(function() {
                        if (navSeq === myIntent && pending && !pending.clicked) clearPending();
                    }, 120);
                    // Last-resort safety fallback for rejected/orphaned navigation.
                    revertTimer = setTimeout(function() {
                        if (navSeq === myIntent) clearPending();
                    }, 1500);
                }, true);
                document.addEventListener('click', function(e) {
                    var el = findTab(e.target);
                    if (!el || !pending) return;
                    if (e.defaultPrevented) { clearPending(); return; }
                    if (pending.el === el) {
                        pending.clicked = true;
                        if (clickTimer) { clearTimeout(clickTimer); clickTimer = 0; }
                    }
                }, true);
                window.__owNavFeedback = {
                    perf: perf,
                    onCommit: function(tabKey) {
                        if (!pending) return;
                        if (perf.length > 0 && perf[perf.length - 1].seq === pending.seq && perf[perf.length - 1].tCommit === 0) {
                            perf[perf.length - 1].tCommit = nowMs();
                        }
                        if (pending.key === tabKey && pending.clicked &&
                            pending.el.getAttribute && pending.el.getAttribute('aria-current') === 'page') {
                            clearPending();
                        }
                    },
                    cancel: clearPending
                };
            }
        }
        break;
    /* R7DIAG_EXP_START */
    case 'diag_exp':
        if (Number.isInteger(d.mode) && d.mode >= 0 && d.mode <= 4) {
            var old = document.getElementById('ow-diag-exp');
            if (d.mode === 0 || d.mode === 2) {
                r.removeAttribute('data-diag-exp');
                if (old && old.parentNode) old.parentNode.removeChild(old);
            } else if (d.mode === 1 || d.mode === 3) {
                r.setAttribute('data-diag-exp', d.mode === 1 ? 'c' : 'ec');
                style('ow-diag-exp',
                    '.ow-mobile-header,.ow-mobile-nav-bottom,.ow-mobile-mini{-webkit-backdrop-filter:none !important;backdrop-filter:none !important;}');
            } else {
                r.setAttribute('data-diag-exp', 'h');
                style('ow-diag-exp',
                    '.ow-mobile-header{-webkit-backdrop-filter:none !important;backdrop-filter:none !important;' +
                    'background:var(--ow-bg) !important;' +
                    'background:linear-gradient(180deg,color-mix(in srgb,var(--ow-bg) 94%,var(--ow-accent) 6%) 0%,color-mix(in srgb,var(--ow-bg) 90%,transparent) 100%) !important;' +
                    'border-bottom:1px solid var(--ow-border) !important;' +
                    'border-bottom:1px solid color-mix(in srgb,var(--ow-border) 60%,transparent) !important;}' +
                    '.ow-mobile-nav-bottom{-webkit-backdrop-filter:none !important;backdrop-filter:none !important;' +
                    'background:var(--ow-glass) !important;' +
                    'background:linear-gradient(180deg,color-mix(in srgb,var(--ow-glass-solid) 92%,var(--ow-accent) 8%) 0%,color-mix(in srgb,var(--ow-bg) 96%,transparent) 100%) !important;' +
                    'border-top:1px solid var(--ow-border) !important;' +
                    'border-top:1px solid color-mix(in srgb,var(--ow-border) 65%,transparent) !important;}' +
                    '.ow-mobile-mini{-webkit-backdrop-filter:none !important;backdrop-filter:none !important;' +
                    'background:var(--ow-glass) !important;' +
                    'background:linear-gradient(135deg,color-mix(in srgb,var(--ow-glass-solid) 88%,var(--ow-accent) 12%) 0%,color-mix(in srgb,var(--ow-glass-solid) 95%,transparent) 100%) !important;' +
                    'border:1px solid var(--ow-border) !important;' +
                    'border:1px solid color-mix(in srgb,var(--ow-border) 75%,transparent) !important;' +
                    'box-shadow:0 4px 12px rgba(0,0,0,.18) !important;}');
            }
        }
        break;
    /* R7DIAG_EXP_END */
    }
})
