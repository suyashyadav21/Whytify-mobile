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
        head: { appendChild: node => nodes.set(node.id, node) },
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

test('B5: tab_scroll saves/restores per-tab scroll safely and ignores stale rAF callbacks', () => {
    const p = page();
    const rafs = [];
    p.context.requestAnimationFrame = fn => rafs.push(fn);
    const main = { id: 'ow-main', scrollTop: 320 };
    p.nodes.set('ow-main', main);

    // Seed initial tab 'home', then switch to 'search' (saves 320 for home).
    p.apply({ op: 'tab_scroll', tab: 'home' });
    rafs.shift()();
    assert.equal(main.scrollTop, 0);
    main.scrollTop = 480;
    p.apply({ op: 'tab_scroll', tab: 'search' });
    const staleSearchRaf = rafs.shift();
    // Switch back to 'home' BEFORE search's rAF fires — stale callback must NOT overwrite home.
    main.scrollTop = 999;
    p.apply({ op: 'tab_scroll', tab: 'home' });
    staleSearchRaf();
    assert.equal(main.scrollTop, 999);
    rafs.shift()();
    assert.equal(main.scrollTop, 480);

    // Unknown tab name is ignored.
    p.apply({ op: 'tab_scroll', tab: 'javascript:alert(1)' });
    assert.equal(rafs.length, 0);

    // Verify tab_scroll is ephemeral in WhytifyAudioBridge.kt.
    const kt = fs.readFileSync('android/src/main/kotlin/com/suyashyadav21/whytify/poc/WhytifyAudioBridge.kt', 'utf8');
    const ephMatch = kt.match(/domEphemeralOps\s*=\s*setOf\(([^)]+)\)/);
    assert.ok(ephMatch && ephMatch[1].includes('"tab_scroll"'));
});
