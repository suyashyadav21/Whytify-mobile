// Run with Node's built-in runner: node --test scripts/test-dom.cjs
const { test } = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');
const dispatcher = fs.readFileSync('android/src/main/assets/whytify-dom.js', 'utf8');

function page() {
    const attrs = new Map(), nodes = new Map(), properties = new Map();
    const context = vm.createContext({ document: {
        documentElement: {
            setAttribute: (k, v) => attrs.set(k, v),
            removeAttribute: k => attrs.delete(k),
            style: { setProperty: (k, v) => properties.set(k, v) },
        },
        getElementById: id => nodes.get(id),
        createElement: () => ({}),
        head: { appendChild: node => { node.parentNode = context.document.head; nodes.set(node.id, node); }, removeChild: node => nodes.delete(node.id) },
    }, window: {} });
    const apply = data => vm.runInContext(`(${dispatcher})(${JSON.stringify(JSON.stringify(data))});`, context);
    return { apply, attrs, nodes, properties, context };
}

test('theme, accent, power, blur and customization keep their scoped behavior', () => {
    const p = page();
    for (const theme of ['dark', 'light', 'system']) {
        for (const accent of ['indigo', 'teal', 'blue', 'violet', 'rose', 'orange', 'green']) {
            p.apply({ op: 'theme', theme, accent, low_power: true });
            assert.equal(p.attrs.get('data-theme'), theme === 'system' ? undefined : theme);
            assert.equal(p.attrs.get('data-accent'), accent);
        }
    }
    p.apply({ op: 'blur', pixels: 18 });
    p.apply({ op: 'blur', pixels: 999 });
    assert.equal(p.properties.get('--ow-bd-blur'), '18px');
    p.apply({ op: 'custom', css: 'body{color:red}', flags: [['data-fixed-accent', true], ['onclick', true]] });
    assert.equal(p.attrs.get('data-fixed-accent'), '');
    assert.equal(p.attrs.has('onclick'), false);
});

test('malicious strings never execute and unknown operations do nothing', () => {
    const p = page();
    for (const css of ["');globalThis.pwned=true;//", '</style><script>globalThis.pwned=true</script>', '\u2028\u2029"\\\n', 'javascript:globalThis.pwned=true']) {
        p.apply({ op: 'user_css', css });
        assert.equal(p.nodes.get('ow-user-css').textContent, css);
        p.apply({ op: 'capture', id: css, pointer: 1 });
        p.apply({ op: css, source: css });
        assert.equal(p.context.pwned, undefined);
    }
    p.apply({ op: 'theme', theme: "dark');globalThis.pwned=true;//", accent: 'rose' });
    assert.equal(p.attrs.has('data-theme'), false);
    assert.throws(() => vm.runInContext(`(${dispatcher})('invalid json')`, p.context));
    assert.equal(p.context.pwned, undefined);
});

test('menu operations pass structured placement to the fixed bridge', () => {
    const p = page();
    const calls = [];
    p.context.window.ow = {
        menuOpen: (id, placement) => calls.push(['open', id, placement.anchor, placement.align]),
        menuClose: id => calls.push(['close', id]),
    };
    p.apply({ op: 'menu_open', id: 'menu-1', placement: { anchor: 'menu-1-anchor', align: 'end' } });
    p.apply({ op: 'menu_close', id: 'menu-1' });
    p.apply({ op: 'menu_open', id: 1, placement: {} });
    assert.deepEqual(calls, [['open', 'menu-1', 'menu-1-anchor', 'end'], ['close', 'menu-1']]);
});

test('visibility observers accept only fixed structured operations', () => {
    const p = page();
    const calls = [];
    p.context.window.ow = {
        eqWatch: (id, watch) => calls.push(['eq', id, watch]),
        miniObserve: (id, watch) => calls.push(['mini', id, watch]),
    };
    p.apply({ op: 'eq_watch', id: 'eq-1', watch: true });
    p.apply({ op: 'eq_watch', id: 'eq-1', watch: 'true' });
    p.apply({ op: 'mini_observe', id: 'mini-1', watch: true });
    p.apply({ op: 'mini_observe', id: 'mini-1', watch: 1 });
    assert.deepEqual(calls, [['eq', 'eq-1', true], ['mini', 'mini-1', true]]);
});

test('S01: initial_value cannot overwrite newer DOM input; set_input_value updates only INPUT explicitly', () => {
    const os = require('node:os');
    const path = require('node:path');
    const reg = path.join(process.env.CARGO_HOME || path.join(os.homedir(), '.cargo'), 'registry/src');
    const dir = fs.readdirSync(reg).map(x => path.join(reg, x, 'dioxus-interpreter-js-0.7.10/src/js')).find(fs.existsSync);
    const setAttrJs = fs.readFileSync(path.join(dir, 'set_attribute.js'), 'utf8').replace(/export\{setAttributeInner\};?/, '');
    const sandbox = vm.createContext({});
    vm.runInContext(setAttrJs, sandbox);
    const setAttributeInner = sandbox.setAttributeInner;

    const p = page();
    const input = { id: 'ow-mobile-search', tagName: 'INPUT', value: '', defaultValue: '' };
    const div = { id: 'not-input', tagName: 'DIV', value: 'keep' };
    p.nodes.set('ow-mobile-search', input);
    p.nodes.set('not-input', div);

    // 1. Reproduce pre-fix HHello / YYellow / ThiThis failure with controlled `value`:
    input.value = 'Hello';
    setAttributeInner(input, 'value', 'H'); // delayed frame from keystroke 1
    assert.equal(input.value, 'H', 'controlled value overwrites newer DOM input');

    // 2. Verify fix with `initial_value`: delayed frames NEVER overwrite newer DOM input.
    for (const [stale, live] of [['H', 'Hello'], ['Y', 'Yellow'], ['Thi', 'This']]) {
        input.value = live;
        setAttributeInner(input, 'initial_value', stale);
        assert.equal(input.value, live, `initial_value must not overwrite ${live} with ${stale}`);
    }

    // 3. Explicit Clear / suggestion replacement via scoped `set_input_value` works only on INPUT.
    p.apply({ op: 'set_input_value', id: 'ow-mobile-search', value: '' });
    assert.equal(input.value, '');
    p.apply({ op: 'set_input_value', id: 'ow-mobile-search', value: 'R&B %41 🎵' });
    assert.equal(input.value, 'R&B %41 🎵');
    p.apply({ op: 'set_input_value', id: 'not-input', value: 'evil' });
    assert.equal(div.value, 'keep');
    p.apply({ op: 'set_input_value', id: 'ow-mobile-search', value: 123 });
    assert.equal(input.value, 'R&B %41 🎵');
});

test('S01: every whytify-dom.js op is allowed by WhytifyAudioBridge.kt and set_input_value is ephemeral', () => {
    const kt = fs.readFileSync('android/src/main/kotlin/com/suyashyadav21/whytify/poc/WhytifyAudioBridge.kt', 'utf8');
    const jsOps = [...dispatcher.matchAll(/case '([a-z_]+)':/g)].map(m => m[1]);
    assert.ok(jsOps.length >= 12, 'expected all whytify-dom.js ops');
    const ephMatch = kt.match(/domEphemeralOps\s*=\s*setOf\(([^)]+)\)/);
    const appMatch = kt.match(/domAppearanceOps\s*=\s*setOf\(([^)]+)\)/);
    assert.ok(ephMatch && appMatch, 'missing domEphemeralOps / domAppearanceOps in WhytifyAudioBridge.kt');
    const ephOps = [...ephMatch[1].matchAll(/"([a-z_]+)"/g)].map(m => m[1]);
    const appOps = [...appMatch[1].matchAll(/"([a-z_]+)"/g)].map(m => m[1]);
    const allowed = new Set([...ephOps, ...appOps]);
    for (const op of jsOps) {
        assert.ok(allowed.has(op), `whytify-dom.js op '${op}' missing from WhytifyAudioBridge.kt allowlist`);
    }
    assert.ok(ephOps.includes('set_input_value'), 'set_input_value must be ephemeral (never replayed in appearance map)');
    assert.equal(appOps.includes('set_input_value'), false);
});

test('S01: clear-button scenarios keep DOM input empty and prevent delayed overwrite', () => {
    const os = require('node:os');
    const path = require('node:path');
    const reg = path.join(process.env.CARGO_HOME || path.join(os.homedir(), '.cargo'), 'registry/src');
    const dir = fs.readdirSync(reg).map(x => path.join(reg, x, 'dioxus-interpreter-js-0.7.10/src/js')).find(fs.existsSync);
    const setAttrJs = fs.readFileSync(path.join(dir, 'set_attribute.js'), 'utf8').replace(/export\{setAttributeInner\};?/, '');
    const sandbox = vm.createContext({});
    vm.runInContext(setAttrJs, sandbox);
    const setAttributeInner = sandbox.setAttributeInner;

    const p = page();
    const input = { id: 'ow-mobile-search', tagName: 'INPUT', value: 'yellow', defaultValue: '' };
    p.nodes.set('ow-mobile-search', input);

    // Clear while focused / mid-search / misspelled / composing / no results.
    p.apply({ op: 'set_input_value', id: 'ow-mobile-search', value: '' });
    assert.equal(input.value, '');

    // Delayed initial_value frame from previous query cannot restore 'yellow'.
    setAttributeInner(input, 'initial_value', 'yellow');
    assert.equal(input.value, '');

    // Repeated clears are idempotent.
    p.apply({ op: 'set_input_value', id: 'ow-mobile-search', value: '' });
    assert.equal(input.value, '');

    // Clear followed immediately by typing preserves exact new text.
    input.value = 'Hello';
    setAttributeInner(input, 'initial_value', '');
    assert.equal(input.value, 'Hello');

    // Explicit suggestion selection replaces draft cleanly.
    p.apply({ op: 'set_input_value', id: 'ow-mobile-search', value: 'Yellow Submarine' });
    assert.equal(input.value, 'Yellow Submarine');
});

test('B5+C2: tab_scroll guards rapid A->B->A rAF and navFeedback handles press/cancel/pending/commit', () => {
    const p = page();
    const rafs = [];
    const timers = [];
    const listeners = {};
    p.context.requestAnimationFrame = fn => rafs.push(fn);
    p.context.setTimeout = (fn, ms) => { timers.push({ fn, ms }); return timers.length; };
    p.context.clearTimeout = () => {};
    p.context.document.addEventListener = (type, fn) => { listeners[type] = fn; };
    const navAttrs = {};
    const navEl = {
        tagName: 'NAV',
        getAttribute(k) { return Object.prototype.hasOwnProperty.call(navAttrs, k) ? navAttrs[k] : null; },
        setAttribute(k, v) { navAttrs[k] = v; },
        removeAttribute(k) { delete navAttrs[k]; },
        parentNode: p.context.document,
    };
    p.context.document.querySelectorAll = (sel) => sel === '[data-nav-has-pending]' ? (navAttrs['data-nav-has-pending'] ? [navEl] : []) : [tabHome, tabSearch];
    const main = { id: 'ow-main', scrollTop: 320 };
    p.nodes.set('ow-main', main);

    const mkTab = (key, current) => {
        const attrs = { 'data-mobile-tab': '', 'data-nav-key': key };
        if (current) attrs['aria-current'] = 'page';
        return {
            attrs,
            getAttribute(k) { return Object.prototype.hasOwnProperty.call(attrs, k) ? attrs[k] : null; },
            setAttribute(k, v) { attrs[k] = v; },
            removeAttribute(k) { delete attrs[k]; },
            parentNode: navEl,
        };
    };
    const tabHome = mkTab('home', true);
    const tabSearch = mkTab('search', false);

    // Rapid A -> B -> A: stale first 'home' rAF must NOT overwrite second 'home' scrollTop.
    p.apply({ op: 'tab_scroll', tab: 'home' });
    const staleHomeRaf = rafs.shift();
    main.scrollTop = 480;
    p.apply({ op: 'tab_scroll', tab: 'search' });
    const staleSearchRaf = rafs.shift();
    main.scrollTop = 120;
    p.apply({ op: 'tab_scroll', tab: 'home' });
    staleHomeRaf();
    staleSearchRaf();
    assert.equal(main.scrollTop, 120, 'stale A or B rAF must not overwrite newer A');
    rafs.shift()();
    assert.equal(main.scrollTop, 480);

    // Unknown tab name is ignored.
    p.apply({ op: 'tab_scroll', tab: 'javascript:alert(1)' });
    assert.equal(rafs.length, 0);

    // C2: drag-away cancels press without setting pending.
    listeners.pointerdown({ button: 0, pointerId: 1, clientX: 10, clientY: 10, target: tabSearch });
    assert.equal(tabSearch.getAttribute('data-nav-press'), 'true');
    listeners.pointermove({ pointerId: 1, clientX: 40, clientY: 10 });
    assert.equal(tabSearch.getAttribute('data-nav-press'), null);
    listeners.pointerup({ pointerId: 1, clientX: 40, clientY: 10, target: tabSearch });
    assert.equal(tabSearch.getAttribute('data-nav-pending'), null);

    // C2: pointerup outside original target cancels without setting pending.
    listeners.pointerdown({ button: 0, pointerId: 10, clientX: 10, clientY: 10, target: tabSearch });
    listeners.pointerup({ pointerId: 10, clientX: 10, clientY: 10, target: tabHome });
    assert.equal(tabSearch.getAttribute('data-nav-pending'), null);

    // C2: clean tap + click sets data-nav-pending without touching aria-current;
    // stale commit or un-committed aria-current does NOT clear pending.
    listeners.pointerdown({ button: 0, pointerId: 2, clientX: 10, clientY: 10, target: tabSearch });
    listeners.pointerup({ pointerId: 2, clientX: 12, clientY: 11, target: tabSearch });
    listeners.click({ target: tabSearch, defaultPrevented: false });
    assert.equal(tabSearch.getAttribute('data-nav-pending'), 'true');
    assert.equal(navEl.getAttribute('data-nav-has-pending'), 'true');
    assert.equal(tabSearch.getAttribute('aria-current'), null, 'aria-current stays Rust-owned');
    p.apply({ op: 'tab_scroll', tab: 'home' }); // stale commit for home must NOT clear search pending
    assert.equal(tabSearch.getAttribute('data-nav-pending'), 'true');
    p.apply({ op: 'tab_scroll', tab: 'search' }); // aria-current not yet updated -> stays pending
    assert.equal(tabSearch.getAttribute('data-nav-pending'), 'true');
    tabSearch.setAttribute('aria-current', 'page');
    tabHome.removeAttribute('aria-current');
    p.apply({ op: 'tab_scroll', tab: 'search' }); // authoritative aria-current + matching commit clears pending
    assert.equal(tabSearch.getAttribute('data-nav-pending'), null);
    assert.equal(navEl.getAttribute('data-nav-has-pending'), null);
    // Reset for subsequent checks.
    tabHome.setAttribute('aria-current', 'page');
    tabSearch.removeAttribute('aria-current');

    // C2: prevented click clears pending immediately.
    listeners.pointerdown({ button: 0, pointerId: 11, clientX: 10, clientY: 10, target: tabSearch });
    listeners.pointerup({ pointerId: 11, clientX: 10, clientY: 10, target: tabSearch });
    listeners.click({ target: tabSearch, defaultPrevented: true });
    assert.equal(tabSearch.getAttribute('data-nav-pending'), null);

    // C2: repeated tap on active tab does not set data-nav-pending.
    listeners.pointerdown({ button: 0, pointerId: 3, clientX: 10, clientY: 10, target: tabHome });
    listeners.pointerup({ pointerId: 3, clientX: 10, clientY: 10, target: tabHome });
    assert.equal(tabHome.getAttribute('data-nav-pending'), null);

    // C2: pointerup with no click clears rapidly via 120ms timer; orphaned click clears via 1500ms fallback.
    listeners.pointerdown({ button: 0, pointerId: 4, clientX: 10, clientY: 10, target: tabSearch });
    listeners.pointerup({ pointerId: 4, clientX: 10, clientY: 10, target: tabSearch });
    assert.equal(tabSearch.getAttribute('data-nav-pending'), 'true');
    const fastTimer = timers.filter(t => t.ms === 120).pop();
    assert.ok(fastTimer, 'expected 120ms missing-click revert timer');
    fastTimer.fn();
    assert.equal(tabSearch.getAttribute('data-nav-pending'), null);

    // Verify tab_scroll is ephemeral in WhytifyAudioBridge.kt.
    const kt = fs.readFileSync('android/src/main/kotlin/com/suyashyadav21/whytify/poc/WhytifyAudioBridge.kt', 'utf8');
    const ephMatch = kt.match(/domEphemeralOps\s*=\s*setOf\(([^)]+)\)/);
    assert.ok(ephMatch && ephMatch[1].includes('"tab_scroll"'));
});

test('Phase 7.6: permanent Hybrid Glass H CSS contract, Low Power, removed diag_exp, gestures, import & home grid', () => {
    const kt = fs.readFileSync('android/src/main/kotlin/com/suyashyadav21/whytify/poc/WhytifyAudioBridge.kt', 'utf8');
    const buildPs = fs.readFileSync('scripts/build-android.ps1', 'utf8');
    const tailwind = fs.readFileSync('tools/tailwind.css', 'utf8');
    const compiled = fs.readFileSync('assets/main.css', 'utf8');

    // Temporary A/C/E/E+C/H experiment controls are removed; core diagnostics remain.
    assert.ok(!dispatcher.includes('diag_exp'), 'whytify-dom.js must not retain diag_exp');
    assert.ok(!kt.includes('diagExpPayload'), 'Kotlin bridge must not retain diagExpPayload');
    assert.ok(!kt.includes('domDiagOps'), 'Kotlin bridge must not retain domDiagOps');
    assert.ok(!buildPs.includes('R7DIAG_EXP_START'), 'build-android.ps1 must not retain experiment markers');
    assert.ok(kt.includes('private fun replayDomState('), 'appearance replay must stay intact');
    assert.ok(kt.includes('R7DIAG_DUMP_DECL'), 'Service.dump marker must stay intact in Kotlin bridge');
    assert.ok(buildPs.includes('nativeDumpHostDiagnostics'), 'Service.dump host diagnostics must stay intact in build-android.ps1');
    assert.ok(buildPs.includes('R7DIAG_SERVICE_DUMP'), 'Service.dump injection must stay intact');

    // Permanent H rules exist in both source and compiled CSS with zero live chrome backdrop-filter.
    const mobileRs = fs.readFileSync('src/features/mobile.rs', 'utf8');
    assert.ok(!mobileRs.includes('ow-mobile-mini ow-glass'), 'MiniPlayer must not pair ow-mobile-mini with ow-glass');
    assert.ok(tailwind.includes('.ow-mobile-shell .ow-mobile-header,\n.ow-mobile-shell .ow-mobile-nav-bottom,\n.ow-mobile-shell .ow-mobile-mini {\n  -webkit-backdrop-filter: none;\n  backdrop-filter: none;\n}')
        || tailwind.replace(/\r\n/g, '\n').includes('.ow-mobile-shell .ow-mobile-header,\n.ow-mobile-shell .ow-mobile-nav-bottom,\n.ow-mobile-shell .ow-mobile-mini {\n  -webkit-backdrop-filter: none;\n  backdrop-filter: none;\n}'),
        'mobile chrome must explicitly disable backdrop-filter at (0,2,0) specificity');
    assert.ok(compiled.includes('.ow-mobile-shell .ow-mobile-mini') && compiled.includes('backdrop-filter:none'), 'compiled CSS must carry explicit backdrop-filter:none override');
    const twLf = tailwind.replace(/\r\n/g, '\n');
    for (const sel of ['.ow-mobile-header', '.ow-mobile-nav-bottom', '.ow-mobile-mini']) {
        const idx = twLf.indexOf(`\n${sel} {`);
        assert.ok(idx >= 0, `missing standalone ${sel} rule in tailwind.css`);
        const block = twLf.slice(idx, twLf.indexOf('}', idx));
        assert.ok(!block.includes('backdrop-filter: blur'), `${sel} must NOT contain live backdrop-filter blur`);
        assert.ok(block.includes('color-mix('), `${sel} must use color-mix theme tinting`);
        assert.ok(compiled.includes(sel), `compiled assets/main.css missing ${sel}`);
    }
    assert.ok(tailwind.includes('background: var(--ow-bg);'), 'header must keep non-color-mix fallback');
    assert.ok(tailwind.includes('background: var(--ow-glass);'), 'nav/mini must keep non-color-mix fallback');
    assert.ok(tailwind.includes('box-shadow: 0 4px 12px rgba(0, 0, 0, .18);'), 'accepted H mini-player shadow preserved');
    assert.ok(tailwind.includes(':root[data-low-power] .ow-mobile-shell .ow-glass'), 'Low Power .ow-glass blur-off preserved');

    // Phase 7.6 new CSS contracts + preserved Settings bottom padding & reduced-motion.
    assert.ok(compiled.includes('.ow-np-art-drag'), 'Now Playing artwork swipe drag CSS compiled');
    assert.ok(compiled.includes('.ow-import-source-tile'), 'Import provider tile alignment CSS compiled');
    assert.ok(compiled.includes('.ow-quick-card'), 'Home quick-access card CSS compiled');
    assert.ok(compiled.includes('11rem'), 'Settings #ow-main mini-player bottom padding preserved');
    assert.ok(compiled.includes('prefers-reduced-motion'), 'reduced-motion rules preserved');
    assert.ok(tailwind.includes(':root[data-low-power] .ow-np-art-drag'), 'Low Power disables artwork drag transition');
});

test('Phase 7.8: Now Playing artist button spacing, single-column mobile hero, artist ordering, header Back, and Home Liked Songs label', () => {
    const tailwind = fs.readFileSync('tools/tailwind.css', 'utf8');
    const compiled = fs.readFileSync('assets/main.css', 'utf8');
    const heroRs = fs.readFileSync('src/features/tracks/hero.rs', 'utf8');
    const artistRs = fs.readFileSync('src/features/artist/page.rs', 'utf8');
    const mobileRs = fs.readFileSync('src/features/mobile.rs', 'utf8');
    const npRs = fs.readFileSync('src/features/player/mobile.rs', 'utf8');
    const homeRs = fs.readFileSync('src/features/home/page.rs', 'utf8');
    const enJson = JSON.parse(fs.readFileSync('assets/locales/en.json', 'utf8'));
    const trJson = JSON.parse(fs.readFileSync('assets/locales/tr.json', 'utf8'));

    // P78-01 / C01: inline artist button excluded from EVERY 48dp button min-height selector
    // (both .ow-mobile-shell and .ow-mobile-now-playing) so cascade cannot inflate height to 49dp.
    assert.ok(npRs.includes('ow-np-artist-btn'), 'NowPlayingSubtitle uses ow-np-artist-btn');
    const ruleRe = /([^{}]+)\{([^{}]*min-height\s*:\s*48px[^{}]*)\}/g;
    let m;
    let checkedRules = 0;
    while ((m = ruleRe.exec(tailwind)) !== null) {
        const cleanSelectors = m[1].replace(/\/\*[\s\S]*?\*\//g, '');
        for (const sel of cleanSelectors.split(',').map(s => s.trim())) {
            if (/^\.(ow-mobile-shell|ow-mobile-now-playing)\s+button\b/.test(sel)) {
                checkedRules++;
                assert.ok(
                    sel.includes(':not(.ow-np-artist-btn)'),
                    `C01 cascade conflict: selector '${sel}' enforces min-height:48px without excluding .ow-np-artist-btn`,
                );
            }
        }
    }
    assert.ok(checkedRules >= 2, 'expected both .ow-mobile-shell and .ow-mobile-now-playing 48px rules checked');
    assert.ok(compiled.includes('.ow-np-artist-btn'), 'compiled CSS includes ow-np-artist-btn');

    // C04 & C05: compact Artist & Album/Single mobile hero + shared TrackList header_title.
    assert.ok(compiled.includes('.ow-artist-page .ow-detail-hero-art'), 'compact mobile artist art compiled');
    assert.ok(compiled.includes('.ow-tracklist-head'), 'compact TrackList header_title row compiled');
    assert.equal(enJson['detail.save_short'], 'Save');
    assert.equal(enJson['detail.saved_short'], 'Saved');
    assert.equal(enJson['tracks.heading'], 'Tracks');
    assert.ok(enJson['detail.save_to_library'].includes('Save to my library'), 'desktop save label preserved');
    assert.ok(typeof trJson['detail.save_short'] === 'string' && trJson['detail.saved_short']);

    // P78-02 & P78-03 / R7.4B: semantic hero hooks + single-column mobile rules + tablet 2-col restore.
    assert.ok(heroRs.includes('ow-detail-hero-art') && heroRs.includes('ow-detail-hero-actions') && heroRs.includes('ow-hero-btn'));
    assert.ok(compiled.includes('.ow-mobile-shell .ow-detail-hero'));
    assert.ok(compiled.includes('.ow-mobile-shell .ow-detail-hero-art'));
    assert.ok(compiled.includes('.ow-playlist-title-btn') && compiled.includes('.ow-smart-title-wrap'));
    assert.ok(compiled.includes('.ow-artist-songs-section'));
    assert.ok(artistRs.includes('ow-artist-sections') && artistRs.includes('ow-artist-songs-section') && artistRs.includes('ow-artist-bio-section'));
    // R7.4B: Artist order is now emitted in actual DOM via artist_section_order (not CSS order).
    assert.ok(artistRs.includes('artist_section_order(cfg!(target_os = "android"))'), 'Artist uses actual DOM ordering per platform');
    assert.ok(artistRs.includes('["songs", "albums", "bio"]') && artistRs.includes('["bio", "songs", "albums"]'));
    assert.ok(!tailwind.includes('.ow-artist-bio-section { order: 3; }'), 'CSS order workaround removed');

    // P78-04 / R7.4B: MobileShell uses shows_mobile_header_back; Playlist & SmartPlaylist suppressed too.
    const routesRs = fs.readFileSync('src/routes.rs', 'utf8');
    assert.ok(mobileRs.includes('route.shows_mobile_header_back()'));
    assert.ok(routesRs.includes('Route::Playlist { .. }') && routesRs.includes('Route::SmartPlaylist { .. }'));

    // R7.4B: Mobile-specific Local import copy uses "this device" while preserving desktop copy.
    const linkStepRs = fs.readFileSync('src/features/import/link_step.rs', 'utf8');
    assert.ok(linkStepRs.includes('local_source_help_key(cfg!(target_os = "android"))'));
    assert.ok(enJson['import.source.files.help'].includes('this computer'), 'desktop copy preserved');
    assert.ok(enJson['import.source.files.help.android'].includes('this device'), 'mobile copy uses this device');
    assert.ok(trJson['import.source.files.help'].includes('bilgisayar'), 'desktop Turkish copy preserved');
    assert.ok(trJson['import.source.files.help.android'].includes('cihaz'), 'mobile Turkish copy uses cihaz');

    // P78-05: Scoped Home Liked Songs label; Library tab label untouched.
    assert.ok(homeRs.includes('t("home.quick.liked")'));
    assert.equal(enJson['home.quick.liked'], 'Liked Songs');
    assert.equal(enJson['library.tab.liked'], 'Liked', 'Library tab label must stay unchanged');
    assert.ok(typeof trJson['home.quick.liked'] === 'string' && trJson['home.quick.liked'].length > 0);
});

test('R7.4D: D01 Cover boot refresh, D02 NewPlaylistDialog mounted & full-tile button, and v24 robot cleanup', () => {
    const mobileRs = fs.readFileSync('src/features/mobile.rs', 'utf8');
    const coverRs = fs.readFileSync('src/features/library/cover.rs', 'utf8');
    const playerStateRs = fs.readFileSync('src/features/player/state.rs', 'utf8');
    const themeScriptRs = fs.readFileSync('src/theme/script.rs', 'utf8');
    const buildPs = fs.readFileSync('scripts/build-android.ps1', 'utf8');

    // D02: NewPlaylistDialog must be mounted in MobileShell AND handled by close_top_overlay().
    assert.ok(mobileRs.includes('crate::features::library::new_dialog::NewPlaylistDialog {}'), 'MobileShell must mount NewPlaylistDialog');
    assert.ok(mobileRs.includes('OPEN_NEW_PLAYLIST.read()'), 'can_handle_back must include OPEN_NEW_PLAYLIST');
    assert.ok(mobileRs.includes('OPEN_IMPORT.read()'), 'can_handle_back must include OPEN_IMPORT');
    assert.ok(playerStateRs.includes('crate::features::library::new_dialog::handle_android_back()'), 'close_top_overlay must dismiss NewPlaylistDialog');

    // D02: NewPlaylistCard must be a single full-tile <button> (no fragile after:inset-0 stretched link).
    const cardMatch = coverRs.match(/pub fn NewPlaylistCard[\s\S]*?\n\}/);
    assert.ok(cardMatch, 'NewPlaylistCard definition found');
    const cardBody = cardMatch[0];
    assert.ok(cardBody.includes('data-new-playlist-card'), 'NewPlaylistCard exposes test hook');
    assert.ok(cardBody.includes('button {') && cardBody.includes('ow-new-playlist-card'), 'NewPlaylistCard root is a button');
    assert.ok(!cardBody.includes('after:inset-0'), 'NewPlaylistCard must not rely on pseudo-element stretched link');

    // D01: window.__owTheme.refresh() strips inline cover accent vars when switching to fixed accent before img.onload.
    assert.ok(themeScriptRs.includes("else if(r.hasAttribute('data-fixed-accent'))"));

    // Launcher icon fix: build script removes Dioxus API 24+ robot foreground vector.
    assert.ok(buildPs.includes('drawable-v24\\ic_launcher_foreground.xml'));
});

test('R7.5 Batch 1: OPT-1 preblurred backdrop, OPT-2 DPR-safe thumbs, OPT-3 content-visibility, and R7.5-UI01 SmartPlaylistDialog', () => {
    const tailwind = fs.readFileSync('tools/tailwind.css', 'utf8');
    const compiled = fs.readFileSync('assets/main.css', 'utf8');
    const themeScript = fs.readFileSync('src/theme/script.rs', 'utf8');
    const mediaRs = fs.readFileSync('src/ui/media.rs', 'utf8');
    const smartRs = fs.readFileSync('src/features/library/smart.rs', 'utf8');
    const songTabsRs = fs.readFileSync('src/features/library/song_tabs.rs', 'utf8');

    // OPT-1: mobile backdrop disables live blur filter and persistent will-change.
    assert.ok(themeScript.includes('data-preblurred') && themeScript.includes('preblur_only'));
    assert.ok(compiled.includes('html:has(.ow-mobile-shell) .ow-bd-layer') && compiled.includes('filter:none'));
    assert.ok(!tailwind.match(/html:has\(\.ow-mobile-shell\)\s*\.ow-bd-layer\s*\{[^}]*blur\(/), 'mobile bd-layer must not use live blur()');

    // OPT-2: Cover routes small fixed thumbnails through thumb_url().
    assert.ok(mediaRs.includes('crate::backend::thumb_url(&resolved, px)'));

    // OPT-3: content-visibility: auto compiled and scoped to .ow-mobile-shell (sticky/overlay untouched).
    assert.ok(compiled.includes('content-visibility:auto'));
    assert.ok(compiled.includes('.ow-home-shelf') && compiled.includes('.ow-history-group'));
    assert.ok(songTabsRs.includes('"ow-history-group mb-2 mt-5"') && songTabsRs.includes('"mb-2 mt-3"'), 'first History day group stays eager');

    // R7.5-UI01: no invalid border-hairline tokens remain in SmartPlaylistDialog; mobile grid rules compiled.
    assert.ok(!smartRs.includes('border-hairline'), 'invalid border-hairline token must be removed from smart.rs');
    assert.ok(smartRs.includes('ow-smart-dialog') && smartRs.includes('ow-smart-match'));
    assert.ok(compiled.includes('.ow-smart-dialog') && compiled.includes('.ow-smart-match'));
    assert.ok(compiled.includes('.ow-smart-meta-row'));
});

test('R7.5 Batch 2 OPT-4: mobile overlays and sibling ToastHost drop live backdrop-filter blur while desktop stays untouched', () => {
    const tailwind = fs.readFileSync('tools/tailwind.css', 'utf8');
    const compiled = fs.readFileSync('assets/main.css', 'utf8');
    const npRs = fs.readFileSync('src/features/player/mobile.rs', 'utf8');

    // Desktop .ow-glass keeps its live blur untouched.
    assert.ok(tailwind.includes('backdrop-filter: blur(24px) saturate(1.5);'), 'desktop .ow-glass blur preserved');
    // Mobile overlays AND sibling ToastHost (via html:has) must NOT apply live backdrop-filter blur.
    assert.ok(compiled.includes('html:has(.ow-mobile-shell) .ow-glass'), 'sibling ToastHost covered by html:has rule');
    assert.ok(!tailwind.match(/\.ow-mobile-shell\s+\.ow-glass\s*\{[^}]*blur\(/), 'mobile .ow-glass must not use live blur()');
    assert.ok(tailwind.includes('.ow-mobile-shell .ow-mobile-now-playing img.ow-np-preblur'), 'NowPlaying preblur rule present');
    assert.ok(npRs.includes('android_preblurred_cover(&url)') && npRs.includes('ow-np-preblur'), 'NowPlaying uses preblurred cover on Android');
});

test('R7.5 Batch 2 UI02: SmartPlaylistDialog Sort/Limit stay 42px and remove button never wraps onto own row', () => {
    const tailwind = fs.readFileSync('tools/tailwind.css', 'utf8');
    const compiled = fs.readFileSync('assets/main.css', 'utf8');
    const smartRs = fs.readFileSync('src/features/library/smart.rs', 'utf8');

    // Defect 1: .ow-smart-ctrl must NOT apply flex-basis:120px inside flex-col Sort/Limit labels.
    const ctrlBlock = tailwind.match(/\.ow-smart-dialog \.ow-smart-ctrl\s*\{([^}]*)\}/);
    assert.ok(ctrlBlock, 'found .ow-smart-ctrl block');
    assert.ok(!ctrlBlock[1].includes('flex:'), '.ow-smart-ctrl must not set flex-basis vertically on flex-col labels');
    assert.ok(ctrlBlock[1].includes('height: 42px'), '.ow-smart-ctrl fixes height to 42px');
    assert.ok(compiled.includes('.ow-smart-meta-row .ow-smart-ctrl'), 'compiled CSS scopes meta-row ctrl override');

    // Defect 2: rule fields live in a dedicated wrapper beside the pinned 44px remove column.
    assert.ok(smartRs.includes('ow-smart-rule-fields'), 'smart.rs wraps rule controls in .ow-smart-rule-fields');
    assert.ok(compiled.includes('.ow-smart-rule-row:has(.ow-smart-remove-btn)'), 'compiled CSS uses 2-col grid when remove btn exists');
    assert.ok(compiled.includes('grid-template-columns:minmax(0,1fr) 44px'), 'remove btn stays pinned in trailing 44px column');
});

test('Phase 8.1 RC2: NowPlaying static preblur ignores Android default LOW_POWER with ordinary/diag parity', () => {
    const themeRs = fs.readFileSync('src/theme/mod.rs', 'utf8');
    const npRs = fs.readFileSync('src/features/player/mobile.rs', 'utf8');
    const paletteNetRs = fs.readFileSync('src/backend/palette_net.rs', 'utf8');
    const themeJs = fs.readFileSync('src/theme/script.rs', 'utf8');

    // Static preblur publish/resolve/request must NOT short-circuit on LOW_POWER (Android defaults true).
    const pubFn = themeRs.slice(themeRs.indexOf('fn publish_preblur'), themeRs.indexOf('fn clear_preblur_if_mismatch'));
    const curFn = themeRs.slice(themeRs.indexOf('pub fn current_preblur_for'), themeRs.indexOf('pub fn request_preblur_if_missing'));
    const reqFn = themeRs.slice(themeRs.indexOf('pub fn request_preblur_if_missing'), themeRs.indexOf('pub fn should_clear_palette'));
    assert.ok(!pubFn.includes('LOW_POWER'), 'publish_preblur must not suppress static preblur on LOW_POWER');
    assert.ok(!curFn.includes('LOW_POWER'), 'current_preblur_for must not suppress static preblur on LOW_POWER');
    assert.ok(!reqFn.includes('LOW_POWER'), 'request_preblur_if_missing must not suppress static preblur on LOW_POWER');

    // App-wide .ow-bd-layer keeps honoring data-low-power and prefers-reduced-motion.
    assert.ok(themeJs.includes("r.hasAttribute('data-low-power')") && themeJs.includes('prefers-reduced-motion'));

    // Real preblur <img> branch is distinct from fallback radial-gradient <div> and has zero diag gating.
    assert.ok(npRs.includes('class: "ow-np-preblur absolute inset-0 h-full w-full object-cover opacity-80"'));
    assert.ok(npRs.includes('radial-gradient(circle at 50% 28%'));
    assert.ok(!npRs.slice(npRs.indexOf('if let Some(url) = cover.clone()'), npRs.indexOf('bg-[rgba(8,7,12,var(--ow-sa-d,.36))]')).includes('lifecycle-diagnostics'));
    assert.ok(!themeRs.includes('lifecycle-diagnostics'));
    assert.ok(!paletteNetRs.includes('lifecycle-diagnostics'));

    // Single-flight waiter and normalized key keep concurrent requests deduped without live blur.
    assert.ok(paletteNetRs.includes('fn blurred_key(url: &str) -> String') && paletteNetRs.includes('url_key(&small_url(url))'));
    assert.ok(paletteNetRs.includes('BlurredFlightSlot::Wait(mut rx)') && paletteNetRs.includes('rx.wait_for(|&done| done)'));
});

test('Phase 8.1 RC3: opaque mobile menus, stacked import link, aligned search, compact toolbars, and library tabs', () => {
    const tailwind = fs.readFileSync('tools/tailwind.css', 'utf8');
    const queueRs = fs.readFileSync('src/features/player/queue_list.rs', 'utf8');
    const importLinkRs = fs.readFileSync('src/features/import/link_step.rs', 'utf8');
    const importDialogRs = fs.readFileSync('src/features/import/dialog.rs', 'utf8');
    const searchRs = fs.readFileSync('src/features/search/page.rs', 'utf8');
    const songTabsRs = fs.readFileSync('src/features/library/song_tabs.rs', 'utf8');
    const downloadsRs = fs.readFileSync('src/features/library/downloads_tab.rs', 'utf8');
    const listRs = fs.readFileSync('src/features/tracks/list.rs', 'utf8');
    const libTabsRs = fs.readFileSync('src/features/library/tabs.rs', 'utf8');
    const enJson = JSON.parse(fs.readFileSync('assets/locales/en.json', 'utf8'));

    // RC3-UI01: Mobile menus are opaque (--ow-glass-solid) with zero live blur; Queue uses shared DropdownMenu.
    assert.ok(tailwind.includes('dialog[role="menu"].ow-glass'));
    assert.ok(tailwind.match(/dialog\[role="menu"\]\.ow-glass\s*\{[^}]*var\(--ow-glass-solid\)/));
    assert.ok(!queueRs.includes('bg-surface p-1.5 shadow-[var(--ow-shadow-pop)]'), 'transparent Queue div menu removed');
    assert.ok(queueRs.includes('DropdownMenu') && queueRs.includes('queue.play_now') && queueRs.includes('queue.move_up') && queueRs.includes('queue.move_down') && queueRs.includes('queue.remove'));

    // RC3-UI02: Import link step stacks vertically on mobile with full-width input and paste button.
    assert.ok(importDialogRs.includes('ow-import-dialog') && importDialogRs.includes('ow-import-footer-btn'));
    assert.ok(importLinkRs.includes('ow-import-link-stack') && importLinkRs.includes('ow-import-paste-btn'));
    assert.ok(tailwind.includes('.ow-import-link-stack') && tailwind.includes('flex-direction: column;'));

    // RC3-UI03: Search aligns boundaries, uses full-width non-wrapping tabs, and thin focus indicator.
    assert.ok(searchRs.includes('ow-mobile-search-page') && searchRs.includes('ow-mobile-search-input') && searchRs.includes('ow-mobile-search-tabs'));
    assert.ok(tailwind.includes('.ow-mobile-search-input input:focus-visible') && tailwind.includes('outline: 1px solid var(--ow-accent-text);'));

    // RC3-UI04 & UI05 (refined in P8.2-UI01): Liked Songs keeps download control inside PlayBar meta_below;
    // Downloads keeps compact two-row mobile toolbar.
    assert.ok(listRs.includes('ow-mobile-list-toolbar') && listRs.includes('compact_controls'));
    assert.ok(songTabsRs.includes('ow-mobile-playbar') && songTabsRs.includes('LikedDownloadMeta'));
    assert.ok(downloadsRs.includes('ow-mobile-playbar'));

    // Library tabs: scroll selected tab into view + subtle right-edge fade affordance.
    assert.ok(libTabsRs.includes('scrollIntoView') && tailwind.includes('.ow-mobile-library-tabs'));

    // §12 Mobile-scoped copy corrections (this device + honest telemetry statement).
    assert.strictEqual(enJson['settings.storage.cache_title.help.android'], 'Copies kept on this device so songs start fast.');
    assert.ok(enJson['settings.privacy.headline.android'].includes('telemetry'));
    assert.ok(enJson['settings.privacy.body.android'].includes('this device'));
    assert.ok(enJson['settings.privacy.except.android'].includes('leave this device'));
});

test('RC4: Import Back borrow guard, Liked Songs compact Downloaded status, and scroll-aware Library tab fades', () => {
    const tailwind = fs.readFileSync('tools/tailwind.css', 'utf8');
    const compiled = fs.readFileSync('assets/main.css', 'utf8');
    const importDialogRs = fs.readFileSync('src/features/import/dialog.rs', 'utf8');
    const dlBtnRs = fs.readFileSync('src/features/downloads/button.rs', 'utf8');
    const libTabsRs = fs.readFileSync('src/features/library/tabs.rs', 'utf8');

    // RC4-01: handle_back copies step/confirming before match (never peek() inside match scrutinee).
    assert.ok(!importDialogRs.includes('match back_action(*ctx.step.peek(), *ctx.confirming.peek())'));
    assert.ok(importDialogRs.includes('let step = *ctx.step.peek();'));
    assert.ok(importDialogRs.includes('let confirming = *ctx.confirming.peek();'));
    assert.ok(importDialogRs.includes('match back_action(step, confirming)'));

    // RC4-02: compact all-downloaded status is quiet role="status" chip, not bulky button chrome.
    assert.ok(dlBtnRs.includes('ow-compact-dl-status'));
    assert.ok(tailwind.includes('.ow-mobile-shell .ow-mobile-list-toolbar .ow-compact-dl-status'));
    assert.ok(compiled.includes('.ow-compact-dl-status'));

    // RC4-03: scroll-aware edge fades replace unconditional mask-image, with ResizeObserver & unmount cleanup.
    assert.ok(libTabsRs.includes('data-fade-right') && libTabsRs.includes('data-fade-left'));
    assert.ok(libTabsRs.includes('ResizeObserver') && libTabsRs.includes('use_drop') && libTabsRs.includes('direction===\'rtl\''));
    assert.ok(libTabsRs.includes('__owTabFade.destroy'));
    const tabBlock = tailwind.replace(/\r\n/g, '\n');
    const unconditionalMatch = tabBlock.match(/\.ow-mobile-library-tabs\s*\{[^}]*mask-image:/);
    assert.strictEqual(unconditionalMatch, null, 'unconditional mask-image must be removed from .ow-mobile-library-tabs');
    assert.ok(
        (compiled.includes('[data-fade-right="true"]') || compiled.includes('[data-fade-right=true]')) &&
        (compiled.includes('[data-fade-left="true"]') || compiled.includes('[data-fade-left=true]')),
    );
});

test('RC5: Liked Songs PlayBar metadata, split Downloads toolbar, History inline header Select, and desktop-matched NP preblur', () => {
    const tailwind = fs.readFileSync('tools/tailwind.css', 'utf8');
    const compiled = fs.readFileSync('assets/main.css', 'utf8');
    const songTabsRs = fs.readFileSync('src/features/library/song_tabs.rs', 'utf8');
    const listRs = fs.readFileSync('src/features/tracks/list.rs', 'utf8');
    const dlBtnRs = fs.readFileSync('src/features/downloads/button.rs', 'utf8');
    const npRs = fs.readFileSync('src/features/player/mobile.rs', 'utf8');
    const palNetRs = fs.readFileSync('src/backend/palette_net.rs', 'utf8');

    // RC5-UI01 (extended in P8.2-UI01): Download status/action nests under song count inside PlayBar metadata column.
    assert.ok(dlBtnRs.includes('pub fn DownloadedStatus()') && dlBtnRs.includes('pub fn LikedDownloadMeta('));
    assert.ok(songTabsRs.includes('meta_below: Option<Element>') && songTabsRs.includes('LikedDownloadMeta'));
    assert.ok(tailwind.includes('.ow-mobile-playbar-meta .ow-compact-dl-status'));

    // RC5-UI02: Shared split toolbar puts Sort left and Select right (48dp target).
    assert.ok(listRs.includes('ow-mobile-list-toolbar-split'));
    assert.ok(compiled.includes('.ow-mobile-list-toolbar-split'));

    // RC5-UI03: History multi-song date groups merge date + count + Select via TrackList header_title.
    assert.ok(songTabsRs.includes('header_title: merge_select.then_some(group_header)'));
    assert.ok(songTabsRs.includes('ow-history-group'), 'History content-visibility class preserved');

    // RC5-UI04: Desktop-matched preblur parameters (64px, s=2.4, saturate 1.1, brightness 0.55, scale 1.35, --ow-sa-d scrim).
    assert.ok(palNetRs.includes('const BLUR_DIM: u32 = 64;') && palNetRs.includes('const BLUR_SIGMA: f32 = 2.4;'));
    assert.ok(palNetRs.includes('BLUR_SATURATE: f32 = 1.10') && palNetRs.includes('BLUR_BRIGHTNESS: f32 = 0.55'));
    assert.ok(palNetRs.includes('resize_to_fill'), 'object-cover aspect preservation');
    assert.ok(npRs.includes('bg-[rgba(8,7,12,var(--ow-sa-d,.36))]') && npRs.includes('opacity-80'));
    assert.ok(!npRs.includes('bg-[rgba(8,7,12,.72)]'), 'heavy 72% black scrim removed');
    assert.ok(tailwind.includes('transform: scale(1.35);') && compiled.includes('scale(1.35)'));
});

test('Phase 8.2: Liked Songs conditional toolbar in PlayBar and flush-start/end import dialog footer', () => {
    const tailwind = fs.readFileSync('tools/tailwind.css', 'utf8');
    const compiled = fs.readFileSync('assets/main.css', 'utf8');
    const songTabsRs = fs.readFileSync('src/features/library/song_tabs.rs', 'utf8');
    const dlBtnRs = fs.readFileSync('src/features/downloads/button.rs', 'utf8');
    const dlModRs = fs.readFileSync('src/features/downloads/mod.rs', 'utf8');
    const importDialogRs = fs.readFileSync('src/features/import/dialog.rs', 'utf8');

    // P8.2-UI01: LikedTab always passes download state into PlayBar::meta_below (never compact_controls).
    const likedStart = songTabsRs.indexOf('pub fn LikedTab()');
    const likedEnd = songTabsRs.indexOf('pub fn LocalTab()', likedStart);
    const likedBody = songTabsRs.slice(likedStart, likedEnd);
    assert.ok(likedBody.includes('LikedDownloadMeta'));
    assert.ok(!likedBody.includes('compact_controls:'), 'LikedTab must never push Download onto Row 2');
    assert.ok(dlModRs.includes('pub struct ListProgress') && dlModRs.includes('pub fn list_progress_detail'));
    assert.ok(dlBtnRs.includes('ow-mobile-dl-meta-btn') && dlBtnRs.includes('ow-mobile-dl-meta-retry'));
    assert.ok(dlBtnRs.includes('DownloadedStatus {}'), 'all-downloaded static state preserved');
    assert.ok(tailwind.includes('.ow-mobile-playbar-meta .ow-mobile-dl-meta-btn::after'));
    assert.ok(tailwind.includes(':not(.ow-mobile-dl-meta-btn)'));
    assert.ok(compiled.includes('.ow-mobile-dl-meta-btn'));

    // P8.2-UI02: Import dialog footer aligns Back/Cancel/Close flush-start and Next/Confirm/Retry flush-end.
    assert.ok(importDialogRs.includes('ow-import-footer-back') && importDialogRs.includes('ow-import-footer-next'));
    assert.ok(tailwind.includes('.ow-import-footer-back') && tailwind.includes('padding-inline: 0 12px;'));
    assert.ok(tailwind.includes('.ow-import-footer-next') && tailwind.includes('margin-inline-start: auto;'));
    assert.ok(compiled.includes('.ow-import-footer-back') && compiled.includes('.ow-import-footer-next'));
    assert.ok(!tailwind.includes('grid-template-columns: repeat(2, minmax(0, 1fr));\n  gap: 10px;\n}\n.ow-mobile-shell .ow-import-dialog'));

    // RC3-BACK-01 borrow fix remains intact in handle_back.
    assert.ok(importDialogRs.includes('let step = *ctx.step.peek();'));
    assert.ok(importDialogRs.includes('let confirming = *ctx.confirming.peek();'));
    assert.ok(importDialogRs.includes('match back_action(step, confirming)'));
});

test('Phase 8.4A: strict backup decode, compact Android welcome/starter Home, playlist align, More wrap, and BUILD01', () => {
    const tailwind = fs.readFileSync('tools/tailwind.css', 'utf8');
    const compiled = fs.readFileSync('assets/main.css', 'utf8');
    const versionedRs = fs.readFileSync('src/store/versioned.rs', 'utf8');
    const backupRs = fs.readFileSync('src/store/backup.rs', 'utf8');
    const welcomeRs = fs.readFileSync('src/features/home/welcome.rs', 'utf8');
    const homePageRs = fs.readFileSync('src/features/home/page.rs', 'utf8');
    const discoverRs = fs.readFileSync('src/features/home/discover.rs', 'utf8');
    const playlistsRs = fs.readFileSync('src/features/library/playlists_tab.rs', 'utf8');
    const coverRs = fs.readFileSync('src/features/library/cover.rs', 'utf8');
    const mobileRs = fs.readFileSync('src/features/mobile.rs', 'utf8');
    const buildPs1 = fs.readFileSync('scripts/build-android.ps1', 'utf8');
    const enJson = JSON.parse(fs.readFileSync('assets/locales/en.json', 'utf8'));

    // DATA01: strict external backup validation without salvage fallback.
    assert.ok(versionedRs.includes('pub(crate) fn decode_strict'));
    assert.ok(backupRs.includes('decode_strict::<Library>') && backupRs.includes('validate_settings_field_types'));

    // UI01: Android wording updated while desktop wording preserved.
    assert.strictEqual(enJson['home.welcome.body'], 'No account needed. Everything stays on this computer.');
    assert.strictEqual(enJson['home.welcome.body.android'], 'No account needed. Your library and preferences stay on your phone.');
    assert.strictEqual(enJson['first_run.subtitle.android'], 'No account needed. Your library and preferences stay on your phone.');

    // UI02/UI05/UI06/UI07: compact welcome, 2x2 starter cards (never .ow-tile), compact moods, offline states.
    assert.ok(welcomeRs.includes('ow-mobile-welcome') && welcomeRs.includes('ow-mobile-starter-grid'));
    assert.ok(welcomeRs.includes('home.welcome.find_first') && !welcomeRs.slice(welcomeRs.indexOf('if cfg!(target_os = "android")')).includes('ow-tile'));
    assert.ok(homePageRs.includes('mobile_starter') && homePageRs.includes('ExplorePodcastsEntry'));
    assert.ok(discoverRs.includes('compact_moods: bool') && discoverRs.includes('home.discover.offline') && discoverRs.includes('home.discover.cached_offline'));
    assert.ok(tailwind.includes('.ow-mobile-starter-card') && compiled.includes('.ow-mobile-starter-card'));
    assert.ok(compiled.includes('.ow-mood-tint-0'));

    // UI03: playlist cards align along top edge without spacer hacks.
    assert.ok(playlistsRs.includes('items-start') && coverRs.includes('justify-start'));

    // UI04: More import card wraps naturally without truncation.
    const impStart = mobileRs.indexOf('OPEN_IMPORT.write() = true');
    const impSlice = mobileRs.slice(impStart, impStart + 500);
    assert.ok(!impSlice.includes('block truncate text-sm') && !impSlice.includes('block truncate text-xs'));

    // BUILD01: GRADLE_OPTS scoped in try/finally around dx.
    assert.ok(buildPs1.includes('-Dorg.gradle.daemon=false') && buildPs1.includes('Remove-Item Env:GRADLE_OPTS'));
});
