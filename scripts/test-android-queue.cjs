const { execFileSync } = require('node:child_process');
const fs = require('node:fs');
const assert = require('node:assert/strict');

const app = 'com.suyashyadav21.whytify.poc';
const activity = `${app}/dev.dioxus.main.MainActivity`;
const adb = (...args) => execFileSync('adb', args, { encoding: 'utf8', timeout: 20000 }).trim();
const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
let port;

async function evaluate(expression) {
  const pages = await (await fetch(`http://127.0.0.1:${port}/json`, { signal: AbortSignal.timeout(3000) })).json();
  const page = pages.find((p) => p.url.includes('dioxus.index.html'));
  if (!page) throw Error('No app document');
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    const t = setTimeout(() => reject(Error('WS open timeout')), 3000);
    socket.onopen = () => { clearTimeout(t); resolve(); };
    socket.onerror = (e) => { clearTimeout(t); reject(e); };
  });
  try {
    return await new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(Error('CDP timeout')), 5000);
      socket.onmessage = (event) => {
        const m = JSON.parse(event.data);
        if (m.id === 1) {
          clearTimeout(timer);
          m.result?.exceptionDetails
            ? reject(Error(JSON.stringify(m.result.exceptionDetails)))
            : resolve(m.result?.result?.value);
        }
      };
      socket.send(
        JSON.stringify({
          id: 1,
          method: 'Runtime.evaluate',
          params: { expression, returnByValue: true, awaitPromise: true },
        })
      );
    });
  } finally {
    socket.close();
  }
}

const snapshot = () =>
  evaluate(`({
    text: document.querySelector('#ow-main')?.innerText.slice(0, 1200),
    position: Number(document.querySelector('input[type=range]')?.value),
    max: Number(document.querySelector('input[type=range]')?.max),
    buttons: [...document.querySelectorAll('button')].map(b => b.getAttribute('aria-label') || b.textContent.trim())
  })`);

const clickOnce = (label) =>
  evaluate(`(() => {
    const b = [...document.querySelectorAll('button')].find(
      b => b.textContent.trim() === ${JSON.stringify(label)} || b.getAttribute('aria-label') === ${JSON.stringify(label)}
    );
    if (!b || b.disabled) throw Error('Missing or disabled button: ' + ${JSON.stringify(label)});
    b.click();
    return true;
  })()`);

async function click(label) {
  for (let i = 0; i < 15; i++) {
    try {
      return await clickOnce(label);
    } catch (error) {
      if (!error.message.includes('Missing or disabled button')) throw error;
      await wait(200);
    }
  }
  throw Error(`Button did not settle: ${label}`);
}

async function until(check, label, tries = 40) {
  let last;
  for (let i = 0; i < tries; i++) {
    try {
      last = await snapshot();
      if (check(last)) return last;
    } catch (e) {
      last = e.message;
    }
    await wait(250);
  }
  throw Error(`${label}: ${JSON.stringify(last)}`);
}

(async () => {
  fs.mkdirSync('target/r22-evidence', { recursive: true });
  const originalBluetooth = adb('shell', 'settings', 'get', 'global', 'bluetooth_on');
  const started = adb('shell', "date '+%m-%d %H:%M:%S.000'");
  let pid = adb('shell', 'pidof', app);
  port = adb('forward', 'tcp:0', `localabstract:webview_devtools_remote_${pid}`);
  const results = [];
  const logStep = (name, s) => {
    const queueLine = s.text?.split('\n').find((l) => l.startsWith('Queue: ')) || '';
    const status = s.text?.match(/Media3 \(([^)]+)\)/)?.[1];
    const row = { name, pid, status, position: s.position, queueLine };
    results.push(row);
    console.log(JSON.stringify(row));
  };

  try {
    if (originalBluetooth === '1') {
      adb('shell', 'svc', 'bluetooth', 'disable');
      await wait(1500);
    }

    // 1. Start 3-track queue (ensure Shuffle: Off and Repeat: Off) and verify automatic advancement idx=0 -> idx=1
    let init = await until((s) => s.text?.includes('Whytify PoC'), 'initial document');
    if (init.buttons.includes('Shuffle: On')) await click('Shuffle: On');
    if (init.buttons.includes('Repeat: All')) { await click('Repeat: All'); await click('Repeat: One'); }
    else if (init.buttons.includes('Repeat: One')) { await click('Repeat: One'); }
    await click('Play 3-Track Queue');
    let s = await until((s) => s.text?.includes('idx=0') && s.text?.includes('shuffle=Off') && s.text?.includes('repeat=Off') && s.text?.includes('(Playing)'), 'start fixture 1');
    logStep('start-queue', s);

    s = await until((s) => s.text?.includes('idx=1') && s.text?.includes('(Playing)'), 'auto-advance to fixture 2', 45);
    logStep('auto-advance', s);

    // 2. Play / pause / seek on 20s fixture
    await evaluate(`(() => {
      const el = document.querySelector('input[type=range]');
      el.value = 6;
      el.dispatchEvent(new Event('input', { bubbles: true }));
      el.dispatchEvent(new Event('change', { bubbles: true }));
      return true;
    })()`);
    s = await until((s) => s.position >= 5 && s.text?.includes('(Playing)'), 'seek to 6s');
    logStep('seek-6s', s);

    await click('Pause');
    s = await until((s) => s.text?.includes('(Paused)'), 'pause');
    logStep('pause', s);
    await click('Play');
    s = await until((s) => s.text?.includes('(Playing)'), 'resume');
    logStep('resume', s);

    // 3. Queue mutations during playback: Queue Next, Append Track, Move +2 Up, Remove Next
    await click('Queue Next');
    s = await until((s) => s.text?.includes('Queue: len=4') && s.text?.includes('Inserted Next (20s)'), 'queue next');
    logStep('queue-next', s);

    await click('Append Track');
    s = await until((s) => s.text?.includes('Queue: len=5') && s.text?.includes('Appended Last (20s)'), 'append track');
    logStep('append-track', s);

    await click('Move +2 Up');
    s = await until((s) => s.text?.includes('idx=1') && s.text?.includes('Fixture 3: Long (20s) | Inserted Next (20s)'), 'move +2 up');
    logStep('move-up', s);

    await click('Remove Next');
    s = await until((s) => s.text?.includes('Queue: len=4'), 'remove next');
    logStep('remove-next', s);

    // 4. Native MediaSession transport controls: next / previous / pause / play
    adb('shell', 'cmd', 'media_session', 'dispatch', 'next');
    s = await until((s) => s.text?.includes('idx=2') && s.text?.includes('(Playing)'), 'media_session next');
    logStep('media-session-next', s);

    adb('shell', 'cmd', 'media_session', 'dispatch', 'previous');
    s = await until((s) => s.text?.includes('idx=1') && s.text?.includes('(Playing)'), 'media_session prev');
    logStep('media-session-prev', s);

    // 5. Shuffle & Repeat cycling
    await click('Shuffle: Off');
    s = await until((s) => s.text?.includes('shuffle=On'), 'shuffle on');
    logStep('shuffle-on', s);

    await click('Repeat: Off');
    s = await until((s) => s.text?.includes('repeat=All'), 'repeat all');
    await click('Repeat: All');
    s = await until((s) => s.text?.includes('repeat=One'), 'repeat one');
    logStep('repeat-one', s);

    // 6. Background playback & Activity recreation during playback
    adb('shell', 'input', 'keyevent', 'KEYCODE_HOME');
    await wait(1200);
    adb('shell', 'am', 'start', '-n', activity, '-a', `${app}.TEST_RECREATE`);
    await wait(1200);
    assert.equal(adb('shell', 'pidof', app), pid, 'process changed on recreation');
    s = await until((s) => s.text?.includes('(Playing)') && s.text?.includes('shuffle=On'), 'recreate during playback');
    logStep('recreate-playing', s);

    // 7. Service loss & recovery
    adb('shell', 'am', 'startservice', '-n', `${app}/.WhytifyMediaService`, '-a', `${app}.TEST_DROP_SESSION`);
    await wait(1800);
    s = await until((s) => s.text?.includes('(Paused)'), 'service recovery paused');
    logStep('service-recovery', s);
    await click('Play');
    s = await until((s) => s.text?.includes('(Playing)'), 'recovered play');
    logStep('recovered-play', s);

    // Pause and give persistence a moment before cold restart
    await click('Pause');
    await until((s) => s.text?.includes('(Paused)'), 'pause before cold restart');
    await wait(1000);

    // 8. Cold restart and queue restoration (must restore paused, not auto-play)
    adb('shell', 'am', 'force-stop', app);
    adb('forward', '--remove', `tcp:${port}`);
    port = undefined;
    adb('shell', 'am', 'start', '-n', activity);
    await wait(3500);
    const coldPid = adb('shell', 'pidof', app);
    assert.notEqual(coldPid, pid, 'cold restart reused old pid');
    pid = coldPid;
    port = adb('forward', 'tcp:0', `localabstract:webview_devtools_remote_${pid}`);
    s = await until((s) => s.text?.includes('Queue: len=4') && s.text?.includes('shuffle=On') && s.text?.includes('repeat=One') && s.text?.includes('(Idle)') && s.position >= 2, 'cold restart queue restore');
    logStep('cold-restore-paused', s);

    // Play from restored queue via MediaSession dispatch
    adb('shell', 'cmd', 'media_session', 'dispatch', 'play');
    s = await until((s) => s.text?.includes('(Playing)'), 'play restored queue via MediaSession');
    logStep('cold-restore-play', s);

    const logs = adb('logcat', '-d', '-T', started, '--pid', pid);
    assert.ok(!/Fatal signal|JNI DETECTED ERROR|FATAL EXCEPTION|panicked at/.test(logs), 'crash in cold logcat');
    fs.writeFileSync('target/r22-evidence/queue-results.json', JSON.stringify(results, null, 2));
    console.log('PASS R2.2 multi-track queue & MediaSession acceptance');
  } finally {
    if (originalBluetooth === '1') adb('shell', 'svc', 'bluetooth', 'enable');
    if (port) adb('forward', '--remove', `tcp:${port}`);
  }
})().catch((e) => {
  console.error(e.stack);
  process.exitCode = 1;
});
