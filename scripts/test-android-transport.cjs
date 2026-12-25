// Pure host Node test (no ADB). Exercises the exact Android transport adapter
// embedded in vendor/dioxus-desktop-0.7.10/src/protocol.rs.
const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const path = require('node:path');
const os = require('node:os');

function loadAdapter(opts = {}) {
    const reg = path.join(process.env.CARGO_HOME || path.join(os.homedir(), '.cargo'), 'registry/src');
    const dir = fs.readdirSync(reg).map(x => path.join(reg, x, 'dioxus-interpreter-js-0.7.10/src/js')).find(fs.existsSync);
    const nativeJs = fs.readFileSync(path.join(dir, 'native.js'), 'utf8').replaceAll('\r\n', '\n');
    const protocol = fs.readFileSync('vendor/dioxus-desktop-0.7.10/src/protocol.rs', 'utf8').replaceAll('\r\n', '\n');
    const start = protocol.indexOf('// Paired Android transport adapter (F02/F03/F04):');
    const end = protocol.indexOf('"#;', start);
    assert.ok(start > 0 && end > start, 'missing Android transport adapter in protocol.rs');
    const adapterJs = protocol.slice(start, end);

    const frames = [];
    const timers = [];
    const sockets = [];
    const ran = [];
    class Socket {
        constructor(url) {
            this.url = url;
            this.readyState = 1;
            this.sent = [];
            this.closed = false;
            sockets.push(this);
        }
        addEventListener() {}
        send(data) {
            if (this.readyState !== 1) throw new Error('send on closed socket');
            this.sent.push(data);
        }
        close() {
            this.closed = true;
            this.readyState = 3;
        }
        receive(data) {
            if (this.onmessage) this.onmessage({ data });
        }
    }

    const ctx = vm.createContext({
        document: { hidden: false, addEventListener() {} },
        Blob,
        DataView,
        ArrayBuffer,
        WebSocket: Socket,
        JSChannel_: class {},
        requestAnimationFrame: fn => frames.push(fn),
        setTimeout: (fn, ms) => { const id = timers.length + 1; timers.push({ id, fn, ms, cleared: false }); return id; },
        clearTimeout: id => { const t = timers.find(x => x.id === id); if (t) t.cleared = true; },
        console: { log() {} },
    });
    ctx.window = ctx;
    vm.runInContext(
        nativeJs.slice(nativeJs.indexOf('class NativeInterpreter'), nativeJs.indexOf('export{NativeInterpreter}')) +
        '\nwindow.interpreter = new NativeInterpreter("", false);\n' + adapterJs,
        ctx
    );
    ctx.interpreter.run_from_bytes = opts.run || (b => ran.push(Array.from(new Uint8Array(b))));
    return { interp: ctx.interpreter, frames, timers, sockets, ran };
}

function framedBlob(docSeq, connSeq, editSeq, payload) {
    const buf = new ArrayBuffer(24 + payload.length);
    const view = new DataView(buf);
    view.setUint32(0, docSeq, true);
    view.setUint32(4, 0, true);
    view.setUint32(8, connSeq, true);
    view.setUint32(12, 0, true);
    view.setUint32(16, editSeq, true);
    view.setUint32(20, 0, true);
    new Uint8Array(buf, 24).set(payload);
    return new Blob([buf]);
}

function readAck(buf) {
    assert.equal(buf.byteLength, 25);
    const v = new DataView(buf);
    return {
        doc: v.getUint32(0, true),
        conn: v.getUint32(8, true),
        edit: v.getUint32(16, true),
        status: v.getUint8(24),
    };
}

const tick = () => new Promise(r => setImmediate(r));

test('normal framed mutation sends exact 25-byte Applied ACK', async () => {
    const { interp, frames, sockets, ran } = loadAdapter();
    interp.waitForRequest('ws://127.0.0.1:1/0/k', 'ok');
    const ws = sockets[0];
    ws.receive('ok');
    ws.receive(framedBlob(2, 3, 4, [10, 20]));
    await tick();
    assert.equal(frames.length, 1);
    assert.equal(ws.sent.length, 0);
    frames.shift()();
    assert.deepEqual(ran, [[10, 20]]);
    assert.equal(ws.sent.length, 1);
    assert.deepEqual(readAck(ws.sent[0]), { doc: 2, conn: 3, edit: 4, status: 1 });
});

test('thrown mutation sends ApplyFailed ACK, stops batch drain, closes socket, and rethrows', async () => {
    let calls = 0;
    const { interp, frames, sockets } = loadAdapter({
        run: () => { calls++; throw new Error('boom'); },
    });
    interp.waitForRequest('ws://127.0.0.1:1/0/k', 'ok');
    const ws = sockets[0];
    ws.receive('ok');
    ws.receive(framedBlob(2, 3, 1, [1]));
    ws.receive(framedBlob(2, 3, 2, [2]));
    await tick();
    assert.throws(frames.shift(), /boom/);
    assert.equal(calls, 1, 'must stop draining remaining batches after throw');
    assert.equal(ws.sent.length, 1);
    assert.deepEqual(readAck(ws.sent[0]), { doc: 2, conn: 3, edit: 1, status: 3 });
    assert.equal(ws.closed, true);
});

test('auth failure and unauthenticated Blob close socket immediately', async () => {
    const { interp, sockets } = loadAdapter();
    interp.waitForRequest('ws://127.0.0.1:1/0/k', 'expected');
    sockets[0].receive('wrong');
    assert.equal(sockets[0].closed, true);

    interp.waitForRequest('ws://127.0.0.1:1/0/k', 'expected');
    sockets[1].receive(framedBlob(1, 1, 1, [9]));
    assert.equal(sockets[1].closed, true);
});

test('stale socket, old onclose timer, and delayed Blob conversion cannot affect replacement', async () => {
    const { interp, frames, timers, sockets, ran } = loadAdapter();
    interp.waitForRequest('ws://127.0.0.1:1/0/k', 'ok');
    const oldWs = sockets[0];
    oldWs.receive('ok');

    let resolveOld;
    const delayed = framedBlob(1, 1, 1, [99]);
    delayed.arrayBuffer = () => new Promise(r => { resolveOld = r; });
    oldWs.receive(delayed);

    // Replace socket before old Blob resolves.
    interp.waitForRequest('ws://127.0.0.1:1/0/k', 'ok');
    const liveWs = sockets[1];
    liveWs.receive('ok');
    assert.equal(oldWs.closed, true);

    // Late onclose on obsolete socket must not schedule a reconnect.
    oldWs.onclose({});
    assert.equal(timers.filter(t => !t.cleared).length, 0);

    // Late Blob resolution on obsolete socket must not apply or ACK replacement.
    resolveOld(framedBlob(1, 1, 1, [99]).arrayBuffer ? new ArrayBuffer(25) : new ArrayBuffer(25));
    await tick();
    assert.equal(frames.length, 0);
    assert.equal(liveWs.sent.length, 0);
    assert.deepEqual(ran, []);

    // Live socket still works normally.
    liveWs.receive(framedBlob(2, 2, 1, [7]));
    await tick();
    frames.shift()();
    assert.deepEqual(ran, [[7]]);
    assert.deepEqual(readAck(liveWs.sent[0]), { doc: 2, conn: 2, edit: 1, status: 1 });
});

test('truncated frame and zero doc/edit IDs close socket without ACKing', async () => {
    const { interp, frames, sockets } = loadAdapter();
    interp.waitForRequest('ws://127.0.0.1:1/0/k', 'ok');
    sockets[0].receive('ok');
    sockets[0].receive(new Blob([new Uint8Array(10)]));
    await tick();
    assert.equal(sockets[0].closed, true);
    assert.equal(frames.length, 0);

    interp.waitForRequest('ws://127.0.0.1:1/0/k', 'ok');
    sockets[1].receive('ok');
    sockets[1].receive(framedBlob(0, 1, 1, [1]));
    await tick();
    assert.equal(sockets[1].closed, true);
    assert.equal(frames.length, 0);
});

test('reconnect attempts are bounded to 3 with exponential backoff', () => {
    const { interp, timers, sockets } = loadAdapter();
    interp.waitForRequest('ws://127.0.0.1:1/0/k', 'ok');
    for (let i = 0; i < 4; i++) {
        sockets.at(-1).onclose({});
        const pending = timers.filter(t => !t.cleared);
        if (pending.length > 0) {
            const next = pending.at(-1);
            next.cleared = true;
            next.fn();
        }
    }
    assert.equal(sockets.length, 4, 'initial + at most 3 reconnect attempts');
    assert.deepEqual(timers.map(t => t.ms), [100, 200, 400]);
});
