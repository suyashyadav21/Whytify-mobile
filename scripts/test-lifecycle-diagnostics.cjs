const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const script = fs.readFileSync('src/lifecycle_diagnostics.js', 'utf8');

const path = require('node:path');
const os = require('node:os');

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

test('R7DIAG_ACK wrapper matches build-android allowlist, preserves errors, and tracks socket IDs', async () => {
    const reg = path.join(process.env.CARGO_HOME || path.join(os.homedir(), '.cargo'), 'registry/src');
    const dir = fs.readdirSync(reg).map(x => path.join(reg, x, 'dioxus-interpreter-js-0.7.10/src/js')).find(fs.existsSync);
    const nativeJs = fs.readFileSync(path.join(dir, 'native.js'), 'utf8').replaceAll('\r\n', '\n');
    const protocol = fs.readFileSync('vendor/dioxus-desktop-0.7.10/src/protocol.rs', 'utf8').replaceAll('\r\n', '\n');
    const start = protocol.indexOf('// Diagnostic-only acknowledgement tracing');
    const end = protocol.indexOf('"#;', start);
    assert.ok(start > 0 && end > start);
    const wrap = protocol.slice(start, end);
    const ps = fs.readFileSync('scripts/build-android.ps1', 'utf8');
    const ackRegexMatch = ps.match(/\$diagAckRegex = '([^']+)'/);
    assert.ok(ackRegexMatch, 'missing $diagAckRegex in build-android.ps1');
    const ackRegex = new RegExp('^' + ackRegexMatch[1] + '$');

    const frames = [], logs = [], ran = [];
    class Socket {
        constructor(url) { this.url = url; this.readyState = 1; this.sent = 0; }
        addEventListener() {}
        send() { if (this.readyState === 1) this.sent++; }
        receive(data) { this.onmessage({ data }); }
    }
    const ctx = vm.createContext({
        document: { hidden: false, addEventListener() {} },
        Blob,
        WebSocket: Socket,
        JSChannel_: class {},
        requestAnimationFrame: fn => frames.push(fn),
        console: { log: s => logs.push(s) },
        setTimeout() {},
    });
    ctx.window = ctx;
    vm.runInContext(
        nativeJs.slice(nativeJs.indexOf('class NativeInterpreter'), nativeJs.indexOf('export{NativeInterpreter}')) +
        '\nwindow.interpreter = new NativeInterpreter("", false);\n' + wrap,
        ctx
    );
    const interp = ctx.interpreter;
    const tick = () => new Promise(r => setImmediate(r));
    interp.run_from_bytes = b => ran.push(new Uint8Array(b)[0]);
    interp.waitForRequest('local', 'secret-key');
    const ws = interp.edits;
    ws.receive('wrong-key-secret');
    ws.receive('secret-key');
    ws.receive(new Blob([Uint8Array.of(1)]));
    await tick();
    frames.shift()();
    assert.deepEqual(ran, [1]);

    // Verify the wrapper logs conv_err AND rethrows the exact rejection error without swallowing it.
    let rethrown = null;
    const errBlob = new Blob([Uint8Array.of(2)]);
    errBlob.arrayBuffer = () => ({
        then(onOk, onErr) {
            void onOk;
            try { onErr(new Error('conv-secret')); } catch (e) { rethrown = e; }
            return { then() { return this; } };
        },
    });
    ws.receive(errBlob);
    await tick();
    assert.match(rethrown?.message || '', /conv-secret/);

    interp.run_from_bytes = () => { throw new Error('run-secret'); };
    ws.receive(new Blob([Uint8Array.of(3)]));
    await tick();
    assert.throws(frames.shift(), /run-secret/);

    ws.readyState = 3;
    interp.markEditsFinished();

    // Independent sampling: flooding one kind must not silence another kind or forced events.
    interp.run_from_bytes = () => {};
    for (let i = 0; i < 100; i++) {
        interp.rafEdits(new ArrayBuffer(1));
        frames.shift()();
    }

    for (const line of logs) {
        assert.match(line, ackRegex, 'line failed allowlist: ' + line);
        assert.equal(line.includes('secret'), false, 'secret leaked: ' + line);
        assert.equal(line.includes('local'), false, 'url leaked: ' + line);
    }
    for (const kind of ['ws_open', 'ws_auth_fail', 'ws_auth', 'blob_rx', 'conv_start', 'conv_done', 'conv_err', 'raf_sched', 'flush_start', 'flush_done', 'run_err', 'ack_send', 'ack_ok', 'ack_closed']) {
        assert.ok(logs.some(l => l.includes(`kind=${kind} `)), `missing kind=${kind}`);
    }
});
