// Synthetic browser geometry checks. Run after generating assets/main.css.
// These exercise the shared CSS and placement bridge, not the Android runtime.
const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const { spawnSync } = require('node:child_process');
const { pathToFileURL } = require('node:url');

const edge = process.env.WHYTIFY_TEST_BROWSER || 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe';
const available = fs.existsSync(edge);
const css = fs.readFileSync('assets/main.css', 'utf8');
const bridge = fs.readFileSync('src/ui/js.rs', 'utf8').match(/pub const BRIDGE_JS: &str = r#"([\s\S]*?)"#;/)[1];

function render(inner, zoom = 1) {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'whytify-layout-'));
    const child = `<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><style>${css}</style>${inner}<script>${bridge}</script>`;
    fs.writeFileSync(path.join(dir, 'child.html'), child);
    const parent = `<!doctype html><iframe id="f" src="child.html" style="width:320px;height:700px;border:0"></iframe><pre id="result"></pre><script>f.onload=()=>{let d=f.contentDocument,w=f.contentWindow;d.documentElement.style.setProperty('--ow-ui-scale','${zoom}');w.runCheck();result.textContent=d.getElementById('out').textContent}</script>`;
    fs.writeFileSync(path.join(dir, 'parent.html'), parent);
    const result = spawnSync(edge, ['--headless', '--disable-gpu', '--no-first-run', '--allow-file-access-from-files', `--user-data-dir=${path.join(dir, 'profile')}`, '--window-size=600,900', '--dump-dom', pathToFileURL(path.join(dir, 'parent.html')).href], { encoding: 'utf8', maxBuffer: 8 * 1024 * 1024 });
    assert.equal(result.status, 0, result.stderr);
    const match = result.stdout.match(/<pre id="result">([^<]+)<\/pre>/);
    assert.ok(match, 'browser did not return layout measurements');
    const measurements = JSON.parse(match[1].replace(/&quot;/g, '"').replace(/&amp;/g, '&'));
    if (path.dirname(path.resolve(dir)) === path.resolve(os.tmpdir()) && path.basename(dir).startsWith('whytify-layout-')) {
        try { fs.rmSync(dir, { recursive: true, force: true }); } catch (_) { /* Edge may still release files asynchronously. */ }
    }
    return measurements;
}

test('menu escapes clipped ancestors and dismisses on outside click', { skip: !available }, () => {
    const html = `<div style="height:100px;overflow:hidden;transform:translateY(0)"><span id="m-anchor" style="float:right"><button>Menu</button><dialog id="m" role="menu" class="fixed min-w-[220px] max-w-[calc(100vw-16px)] p-1.5 ow-glass" style="visibility:hidden;left:8px;top:8px;right:auto;bottom:auto;margin:0"><button id="m-dismiss" hidden>Close</button><button role="menuitem">Action</button></dialog></span></div><pre id="out"></pre><script>function runCheck(){let dismissed=false;document.getElementById('m-dismiss').onclick=()=>{dismissed=true;ow.menuClose('m')};ow.menuOpen('m',{anchor:'m-anchor',align:'end'});let e=document.getElementById('m'),r=e.getBoundingClientRect(),top=document.elementFromPoint(r.left+10,r.top+10).closest('dialog')===e;e.dispatchEvent(new MouseEvent('click',{bubbles:true,clientX:0,clientY:innerHeight-1}));out.textContent=JSON.stringify({left:r.left,right:r.right,visible:getComputedStyle(e).visibility,top,dismissed})}</script>`;
    const r = render(html);
    assert.ok(r.left >= 0 && r.right <= 320);
    assert.equal(r.top, true);
    assert.equal(r.dismissed, true);
});

test('player clearance adapts to zoom and keeps the last action visible', { skip: !available }, () => {
    const html = `<div class="ow-mobile-shell relative flex h-[100dvh] w-full overflow-hidden"><div style="display:flex;flex-direction:column;flex:1"><header style="height:56px;flex:none"></header><main id="ow-main" class="ow-mobile-main min-h-0 flex-1 overflow-y-auto" data-has-mini-player="true"><div style="height:1200px"></div><button id="last">Final action</button></main><nav class="ow-mobile-nav-bottom" style="flex:none"></nav></div><section id="mini-1" class="ow-mobile-mini ow-glass fixed z-20 flex items-center gap-1 rounded-xl border border-line px-2"><button class="ow-mini-open flex min-w-0 min-h-12 flex-1 items-center">Track title and artist</button><button class="ow-mini-btn">Like</button><button class="ow-mini-btn">Play</button></section></div><pre id="out"></pre><script>function runCheck(){ow.miniObserve('mini-1',true);let m=document.getElementById('ow-main');m.scrollTop=m.scrollHeight;let p=document.getElementById('mini-1').getBoundingClientRect(),a=document.getElementById('last').getBoundingClientRect(),shell=document.querySelector('.ow-mobile-shell').getBoundingClientRect();out.textContent=JSON.stringify({height:p.height,lastBottom:a.bottom,miniTop:p.top,shellBottom:shell.bottom})}</script>`;
    for (const zoom of [1, 1.5]) {
        const r = render(html, zoom);
        assert.ok(r.lastBottom <= r.miniTop);
        assert.ok(Math.abs(r.shellBottom - 700) < 2);
        assert.ok(r.height >= 64 && r.height <= 96);
    }
});

test('switch thumb stays within track and stacked settings have a small gap', { skip: !available }, () => {
    const html = `<div class="ow-mobile-shell"><div class="ow-mobile-settings"><div class="ow-card-glass"><div class="flex flex-col items-stretch gap-3"><div class="min-w-[200px] flex-1"><div id="heading">Font</div></div><div id="control">Option</div></div></div></div><button id="s" class="ow-switch relative inline-flex h-[26px] w-[46px] flex-none items-center rounded-full" role="switch" aria-checked="true"><span class="ow-switch-thumb inline-block h-5 w-5 rounded-full"></span></button></div><pre id="out"></pre><script>function runCheck(){let a=s.getBoundingClientRect(),b=s.firstElementChild.getBoundingClientRect();out.textContent=JSON.stringify({left:b.left-a.left,right:a.right-b.right,gap:control.getBoundingClientRect().top-heading.getBoundingClientRect().bottom})}</script>`;
    const r = render(html);
    assert.ok(r.left >= 0 && r.right >= 0);
    assert.ok(r.gap >= 0 && r.gap <= 16);
});
