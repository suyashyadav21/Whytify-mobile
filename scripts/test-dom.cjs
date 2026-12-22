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
