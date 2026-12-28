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
    const buildPs = fs.readFileSync('scripts/build-android.ps1', 'utf8');
    const diagGated = buildPs.includes(`'emptySet() // R7DIAG_DOM_OPS' = 'setOf("diag_exp")'`);
    for (const op of jsOps) {
        if (op === 'diag_exp') {
            assert.ok(diagGated, 'diag_exp must be injected only by -LifecycleDiagnostics in build-android.ps1');
            assert.equal(allowed.has(op), false, 'diag_exp must stay excluded from always-on allowlist');
        } else {
            assert.ok(allowed.has(op), `whytify-dom.js op '${op}' missing from WhytifyAudioBridge.kt allowlist`);
        }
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

test('R7.3N: diag_exp handles A/C/E/E+C/H with fixed CSS, rejects invalid, and strips cleanly for ordinary Release', () => {
    const p = page();
    const kt = fs.readFileSync('android/src/main/kotlin/com/suyashyadav21/whytify/poc/WhytifyAudioBridge.kt', 'utf8');
    assert.ok(kt.includes('domDiagOps: Set<String> = emptySet() // R7DIAG_DOM_OPS'), 'ordinary builds must keep domDiagOps empty');
    const ephMatch = kt.match(/domEphemeralOps\s*=\s*setOf\(([^)]+)\)/);
    assert.ok(ephMatch && !ephMatch[1].includes('"diag_exp"'), 'diag_exp must NOT be in always-on domEphemeralOps');

    // Invalid / string / out-of-range rejected
    p.apply({ op: 'diag_exp', mode: '1' });
    p.apply({ op: 'diag_exp', mode: 5 });
    p.apply({ op: 'diag_exp', mode: 1.5 });
    assert.equal(p.attrs.get('data-diag-exp'), undefined);
    assert.equal(p.nodes.get('ow-diag-exp'), undefined);

    // C (1) and E+C (3): chrome blur disabled, no arbitrary CSS
    p.apply({ op: 'diag_exp', mode: 1 });
    assert.equal(p.attrs.get('data-diag-exp'), 'c');
    assert.ok(p.nodes.get('ow-diag-exp').textContent.includes('backdrop-filter:none'));
    p.apply({ op: 'diag_exp', mode: 3 });
    assert.equal(p.attrs.get('data-diag-exp'), 'ec');
    assert.ok(p.nodes.get('ow-diag-exp').textContent.includes('.ow-mobile-header'));

    // H (4): refined hybrid glass chrome using opaque theme tokens, color-mix fallbacks & zero live backdrop-filter
    p.apply({ op: 'diag_exp', mode: 4 });
    assert.equal(p.attrs.get('data-diag-exp'), 'h');
    const hCss = p.nodes.get('ow-diag-exp').textContent;
    assert.ok(hCss.includes('backdrop-filter:none'));
    assert.ok(hCss.includes('--ow-accent'));
    assert.ok(hCss.includes('--ow-bg'));
    assert.ok(hCss.includes('--ow-glass-solid'));
    assert.ok(hCss.includes('background:var(--ow-glass) !important;'), 'H must include non-color-mix fallback for Chromium <111');
    assert.ok(hCss.includes('background:var(--ow-bg) !important;'), 'H header must include non-color-mix fallback for Chromium <111');
    assert.ok(!hCss.includes('--ow-surface'), 'H must NOT mix translucent 5-8% --ow-surface tokens without blur');
    assert.ok(hCss.includes('--ow-border'));
    assert.ok(!hCss.includes('will-change'));
    assert.ok(kt.includes('private fun replayDomState('), 'Kotlin replay must read authoritative state on mainHandler');

    // A (0) and E (2): control CSS cleared
    p.apply({ op: 'diag_exp', mode: 2 });
    assert.equal(p.attrs.get('data-diag-exp'), undefined);
    assert.equal(p.nodes.get('ow-diag-exp'), undefined);
    p.apply({ op: 'diag_exp', mode: 0 });
    assert.equal(p.attrs.get('data-diag-exp'), undefined);

    // Simulate ordinary Release strip in build-android.ps1 (exact marker check)
    const buildPs = fs.readFileSync('scripts/build-android.ps1', 'utf8');
    assert.ok(buildPs.includes("R7DIAG_EXP_START") && buildPs.includes("R7DIAG_EXP_END"));
    const stripped = dispatcher.replace(/\s*\/\* R7DIAG_EXP_START \*\/[\s\S]*?\/\* R7DIAG_EXP_END \*\//g, '');
    assert.ok(!stripped.includes('diag_exp'), 'stripped ordinary JS must not contain diag_exp');
    assert.ok(!stripped.includes('ow-diag-exp'), 'stripped ordinary JS must not contain ow-diag-exp');
    assert.doesNotThrow(() => new vm.Script(`(${stripped})`));
});
