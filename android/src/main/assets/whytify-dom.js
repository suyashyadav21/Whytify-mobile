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
            var main = document.getElementById('ow-main');
            if (!main) break;
            var st = window.__owMobileScroll || (window.__owMobileScroll = { tab: null, top: Object.create(null) });
            if (st.tab !== null && st.tab !== d.tab) st.top[st.tab] = main.scrollTop;
            st.tab = d.tab;
            var target = Object.prototype.hasOwnProperty.call(st.top, d.tab) ? st.top[d.tab] : 0;
            requestAnimationFrame(function() { if (st.tab === d.tab) main.scrollTop = target; });
        }
        break;
    }
})
