const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const script = fs.readFileSync('src/lifecycle_diagnostics.js', 'utf8');

test('only numeric revisions are acknowledged and the event budget is bounded', () => {
    const logs = [], callbacks = [], handlers = {};
    let revision = '17';
    const marker = { getAttribute: () => revision };
    const ctx = vm.createContext({
        console: { info: line => logs.push(line) },
        performance: { now: () => 123 },
        requestAnimationFrame: fn => fn(),
        MutationObserver: class { constructor(fn) { callbacks.push(fn); } observe() {} disconnect() {} },
        document: { documentElement: {}, visibilityState: 'visible', getElementById: () => marker, addEventListener: (type, fn) => { handlers[type] = fn; } },
    });
    vm.runInContext(script, ctx);
    assert.match(logs[0], /^R7DIAG_JS seq=1 kind=dom_frame rev=17 mono_ms=123$/);
    handlers.click({ target: { textContent: 'private track name' } });
    assert.match(logs[1], /^R7DIAG_JS seq=2 kind=ui_click rev=17 mono_ms=123$/);
    assert.equal(logs.some(line => line.includes('private track name')), false);
    revision = '17 secret'; callbacks[0]();
    assert.equal(logs.length, 2);
    revision = '18';
    for (let i = 0; i < 3000; i++) callbacks[0]();
    assert.equal(logs.length, 2048);
});
