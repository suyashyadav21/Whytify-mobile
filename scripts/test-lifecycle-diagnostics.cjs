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

test('R7DIAG_ACK active Android transport tracing matches build-android allowlist and preserves errors', async () => {
    const reg = path.join(process.env.CARGO_HOME || path.join(os.homedir(), '.cargo'), 'registry/src');
    const dir = fs.readdirSync(reg).map(x => path.join(reg, x, 'dioxus-interpreter-js-0.7.10/src/js')).find(fs.existsSync);
    const nativeJs = fs.readFileSync(path.join(dir, 'native.js'), 'utf8').replaceAll('\r\n', '\n');
    const protocol = fs.readFileSync('vendor/dioxus-desktop-0.7.10/src/protocol.rs', 'utf8').replaceAll('\r\n', '\n');

    const adapterStart = protocol.indexOf('// Paired Android transport adapter (F02/F03/F04):');
    const adapterEnd = protocol.indexOf('"#;', adapterStart);
    assert.ok(adapterStart > 0 && adapterEnd > adapterStart, 'missing Android transport adapter');
    const adapterJs = protocol.slice(adapterStart, adapterEnd);

    const diagStart = protocol.indexOf('// Diagnostic-only acknowledgement tracing wired directly into the active Android transport.');
    const diagEnd = protocol.indexOf('"#;', diagStart);
    assert.ok(diagStart > 0 && diagEnd > diagStart, 'missing diagnostic script');
    const diagJs = protocol.slice(diagStart, diagEnd);

    // Ensure diag_script is injected before android_transport_script in module_loader.
    assert.ok(protocol.indexOf('{diag_script}{android_transport_script}') > 0, 'diag_script must precede android_transport_script');

    const ps = fs.readFileSync('scripts/build-android.ps1', 'utf8');
    const ackRegexMatch = ps.match(/\$diagAckRegex = '([^']+)'/);
    assert.ok(ackRegexMatch, 'missing $diagAckRegex in build-android.ps1');
    const ackRegex = new RegExp('^' + ackRegexMatch[1] + '$');

    const frames = [], logs = [], ran = [], sockets = [];
    class Socket {
        constructor(url) { this.url = url; this.readyState = 1; this.sent = 0; this.closed = false; sockets.push(this); }
        addEventListener() {}
        send() { if (this.readyState !== 1) throw new Error('closed-secret'); this.sent++; }
        close() { this.closed = true; this.readyState = 3; }
        receive(data) { this.onmessage({ data }); }
    }
    function framedBlob(docSeq, connSeq, editSeq, payload) {
        const buf = new ArrayBuffer(24 + payload.length);
        const view = new DataView(buf);
        view.setUint32(0, docSeq, true);
        view.setUint32(8, connSeq, true);
        view.setUint32(16, editSeq, true);
        new Uint8Array(buf, 24).set(payload);
        return new Blob([buf]);
    }
    const ctx = vm.createContext({
        document: { hidden: false, addEventListener() {} },
        Blob,
        DataView,
        ArrayBuffer,
        WebSocket: Socket,
        JSChannel_: class {},
        requestAnimationFrame: fn => frames.push(fn),
        console: { log: s => logs.push(s) },
        setTimeout() {},
        clearTimeout() {},
    });
    ctx.window = ctx;
    vm.runInContext(
        nativeJs.slice(nativeJs.indexOf('class NativeInterpreter'), nativeJs.indexOf('export{NativeInterpreter}')) +
        '\nwindow.interpreter = new NativeInterpreter("", false);\n' + diagJs + '\n' + adapterJs,
        ctx
    );
    const interp = ctx.interpreter;
    const tick = () => new Promise(r => setImmediate(r));
    interp.run_from_bytes = b => ran.push(new Uint8Array(b)[0]);

    // 1. Auth failure logs ws_auth_fail and closes socket.
    interp.waitForRequest('ws://local/secret', 'secret-key');
    sockets[0].receive('wrong-key-secret');
    assert.equal(sockets[0].closed, true);

    // 2. Valid session: auth + framed mutation + Apply ACK.
    interp.waitForRequest('ws://local/secret', 'secret-key');
    const ws = sockets[1];
    ws.receive('secret-key');
    ws.receive(framedBlob(1, 1, 1, [1]));
    await tick();
    frames.shift()();
    assert.deepEqual(ran, [1]);

    // 3. conv_err logs and rethrows without swallowing.
    let rethrown = null;
    const errBlob = framedBlob(1, 1, 2, [2]);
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
    assert.equal(ws.closed, true);

    // 4. run_err logs, emits ApplyFailed ACK, closes socket, and rethrows.
    interp.waitForRequest('ws://local/secret', 'secret-key');
    const ws2 = sockets[2];
    ws2.receive('secret-key');
    interp.run_from_bytes = () => { throw new Error('run-secret'); };
    ws2.receive(framedBlob(1, 2, 1, [3]));
    await tick();
    assert.throws(frames.shift(), /run-secret/);
    assert.equal(ws2.closed, true);

    // 5. ack_closed when socket closes before flush runs.
    interp.waitForRequest('ws://local/secret', 'secret-key');
    const ws3 = sockets[3];
    ws3.receive('secret-key');
    interp.run_from_bytes = () => {};
    ws3.receive(framedBlob(1, 3, 1, [4]));
    await tick();
    ws3.readyState = 3;
    frames.shift()();

    // 6. ack_fail when send() throws.
    interp.waitForRequest('ws://local/secret', 'secret-key');
    const ws4 = sockets[4];
    ws4.receive('secret-key');
    ws4.send = () => { throw new Error('send-secret'); };
    ws4.receive(framedBlob(1, 4, 1, [5]));
    await tick();
    frames.shift()();
    assert.equal(ws4.closed, true);

    // 7. Independent sampling: flooding one kind must not silence another kind or forced events.
    interp.waitForRequest('ws://local/secret', 'secret-key');
    const ws5 = sockets[5];
    ws5.receive('secret-key');
    for (let i = 1; i <= 100; i++) {
        ws5.receive(framedBlob(1, 5, i, [i & 255]));
        await tick();
        frames.shift()();
    }

    for (const line of logs) {
        assert.match(line, ackRegex, 'line failed allowlist: ' + line);
        assert.equal(line.includes('secret'), false, 'secret leaked: ' + line);
        assert.equal(line.includes('local'), false, 'url leaked: ' + line);
    }
    for (const kind of ['ws_open', 'ws_auth_fail', 'ws_auth', 'blob_rx', 'conv_start', 'conv_done', 'conv_err', 'raf_sched', 'flush_start', 'flush_done', 'run_err', 'ack_send', 'ack_ok', 'ack_fail', 'ack_closed']) {
        assert.ok(logs.some(l => l.includes(`kind=${kind} `)), `missing kind=${kind}`);
    }
});
