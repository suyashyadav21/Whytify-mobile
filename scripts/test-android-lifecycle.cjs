const {execFileSync} = require('node:child_process');
const fs = require('node:fs');
const assert = require('node:assert/strict');
const app = 'com.suyashyadav21.whytify.poc';
const activity = `${app}/dev.dioxus.main.MainActivity`;
const adb = (...args) => execFileSync('adb', args, {encoding:'utf8', timeout:20000}).trim();
const wait = ms => new Promise(resolve => setTimeout(resolve,ms));
let port;
async function evaluate(expression) {
 const pages = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
 const page = pages.find(p=>p.url.includes('dioxus.index.html'));
 if (!page) throw Error('No app document');
 const socket = new WebSocket(page.webSocketDebuggerUrl);
 await new Promise((resolve,reject)=>{socket.onopen=resolve;socket.onerror=reject;});
 try { return await new Promise((resolve,reject)=>{
  const timer=setTimeout(()=>reject(Error('CDP timeout')),5000);
  socket.onmessage=event=>{const m=JSON.parse(event.data);if(m.id===1){clearTimeout(timer);m.result?.exceptionDetails?reject(Error(JSON.stringify(m.result.exceptionDetails))):resolve(m.result?.result?.value);}};
  socket.send(JSON.stringify({id:1,method:'Runtime.evaluate',params:{expression,returnByValue:true,awaitPromise:true}}));
 }); } finally {socket.close();}
}
const snapshot=()=>evaluate(`({theme:document.documentElement.dataset.theme,accent:document.documentElement.dataset.accent,text:document.querySelector('#ow-main')?.innerText.slice(0,700),position:Number(document.querySelector('input[type=range]')?.value),max:Number(document.querySelector('input[type=range]')?.max),buttons:[...document.querySelectorAll('button')].map(b=>b.getAttribute('aria-label')||b.textContent.trim())})`);
const clickOnce=label=>evaluate(`(()=>{let b=[...document.querySelectorAll('button')].find(b=>b.textContent.trim()===${JSON.stringify(label)}||b.getAttribute('aria-label')===${JSON.stringify(label)});if(!b)throw Error('Missing button');b.click();return true;})()`);
async function click(label) {
 for(let i=0;i<12;i++) {try{return await clickOnce(label);}catch(error){if(!error.message.includes('Missing button'))throw error;await wait(150);}}
 throw Error(`Button did not settle: ${label}`);
}
async function until(check, label) {
 let last;
 for(let i=0;i<40;i++){try{last=await snapshot();if(check(last))return last;}catch(e){last=e.message;}await wait(250);}
 throw Error(`${label}: ${JSON.stringify(last)}`);
}
(async()=>{
 fs.mkdirSync('target/r212-evidence',{recursive:true});
 const originalBluetooth=adb('shell','settings','get','global','bluetooth_on');
 const started=adb('shell',"date '+%m-%d %H:%M:%S.000'");
 const pid=adb('shell','pidof',app);
 port=adb('forward','tcp:0',`localabstract:webview_devtools_remote_${pid}`);
 const results=[];
 const hostLogs=()=>adb('logcat','-d','--pid',pid,'-s','WhytifyHost:I','*:S');
 const generation=()=>Number([...hostLogs().matchAll(/created generation=(\d+)/g)].at(-1)?.[1]);
 const record=(label,s)=>{const r={label,pid,theme:s.theme,accent:s.accent,position:s.position,status:s.text?.match(/Media3 \(([^)]+)\)/)?.[1]};results.push(r);console.log(JSON.stringify(r));};
 const memory=()=>adb('shell','dumpsys','meminfo',app);
 try {
  if(originalBluetooth==='1') {adb('shell','svc','bluetooth','disable');await wait(1500);}
  const initial=await until(s=>s.text?.includes('Whytify PoC'),'initial document');
  assert.ok(initial.text.includes('(Idle)'), 'Start this test after a cold launch');
  await click('Light');await click('Rose');
  await until(s=>s.theme==='light'&&s.accent==='rose','appearance');
  fs.writeFileSync('target/r212-evidence/memory-before.txt',memory());
  const recreate=async(label,check=()=>true)=>{
   const previous=generation();
   adb('shell','am','start','-n',activity,'-a',`${app}.TEST_RECREATE`);
   await wait(900);
   assert.equal(adb('shell','pidof',app),pid,'process changed');
   const s=await until(s=>s.theme==='light'&&s.accent==='rose'&&s.text?.includes('Whytify PoC')&&check(s),label);
   assert.equal(generation(),previous+1,'Activity was not actually recreated');
   const assets=await evaluate(`(async()=>{const r=await fetch('/whytify-dom.js',{cache:'no-store'});return r.ok&&(await r.text()).includes('JSON.parse')&&document.styleSheets.length>0;})()`);
   assert.ok(assets,'packaged JNI asset did not reload');
   record(label,s);return s;
  };
  for(let i=1;i<=10;i++) {
   const mode=i<=3?'idle':i<=6?'playing':i<=8?'paused':'background';
   if(mode!=='idle') {
    await click('Play Bundled WAV');
    await until(s=>s.text?.includes('(Playing)'),'start playback');
    if(mode==='paused') {await until(s=>s.buttons.includes('Pause'),'pause button');await click('Pause');await until(s=>s.text?.includes('(Paused)'),'pause');}
    if(mode==='background') {adb('shell','input','keyevent','KEYCODE_HOME');await wait(700);}
   }
   await recreate(`${i}/10 ${mode}`,s=>mode==='idle'||s.text?.includes(mode==='paused'?'(Paused)':'(Playing)'));
  }
  // Original create-before-destroy task replacement must also retain the process.
  adb('shell','am','start','-f','0x10008000','-n',activity);
  await wait(1000);
  assert.equal(adb('shell','pidof',app),pid);
  record('clear-task replacement',await until(s=>s.text?.includes('Whytify PoC'),'replacement'));
  await click('Play Bundled WAV');await until(s=>s.text?.includes('(Playing)'),'play before seek');
  await evaluate(`(()=>{let s=document.querySelector('input[type=range]');s.value=5;s.dispatchEvent(new Event('input',{bubbles:true}));s.dispatchEvent(new Event('change',{bubbles:true}));return true;})()`);
  await click('Pause');
  const before=await until(s=>s.text?.includes('(Paused)')&&s.position>=4,'seek pause');
  const after=await recreate('paused position recovery',s=>s.text?.includes('(Paused)'));
  assert.ok(Math.abs(before.position-after.position)<1,'position changed across recreation');
  adb('shell','am','startservice','-n',`${app}/.WhytifyMediaService`,'-a',`${app}.TEST_DROP_SESSION`);
  await wait(1800);
  record('service recovery',await until(s=>s.text?.includes('(Paused)')&&s.position>=4,'service recovery'));
  await click('Play');record('recovered service play',await until(s=>s.text?.includes('(Playing)'),'recovered play'));
  await click('Pause');
  for(let i=0;i<3;i++){adb('shell','am','start','-n',activity,'-a',`${app}.TEST_HOST_STATS`);await wait(900);}
  fs.writeFileSync('target/r212-evidence/memory-after.txt',memory());
  const logs=adb('logcat','-d','-T',started,'--pid',pid);
  fs.writeFileSync('target/r212-evidence/logcat.txt',logs);
  fs.writeFileSync('target/r212-evidence/results.json',JSON.stringify(results,null,2));
  assert.ok(!/Fatal signal|JNI DETECTED ERROR|FATAL EXCEPTION|panicked at/.test(logs),'crash in logcat');
  const stats=logs.match(/retained activities=\d+ views=\d+/g)||[];
  console.log('RETIRED OBJECTS',JSON.stringify(stats));
  assert.ok(stats.length&&stats.at(-1)==='retained activities=0 views=0','retired Java references remain');
  const allServiceLogs=adb('logcat','-d','--pid',pid,'-s','WhytifyService:I','*:S');
  assert.equal((allServiceLogs.match(/created instance=/g)||[]).length,2,'extra service instances during recreation');
  const serviceLogs=logs.split('\n').filter(l=>l.includes('WhytifyService'));
  fs.writeFileSync('target/r212-evidence/service-lifecycle.txt',serviceLogs.join('\n'));
  assert.ok(serviceLogs.filter(l=>l.includes('created instance=')).length===1,'unexpected service/controller duplication');
  assert.ok(serviceLogs.some(l=>l.includes('destroyed instance=')),'service was not actually destroyed');
  await click('Dark');await click('Teal');
  adb('shell','input','keyevent','KEYCODE_BACK');await wait(600);
  adb('shell','am','start','-n',activity);await wait(900);
  record('normal Back and relaunch',await until(s=>s.text?.includes('Whytify PoC'),'normal relaunch'));
  adb('shell','am','force-stop',app);
  adb('forward','--remove',`tcp:${port}`);port=undefined;
  adb('shell','am','start','-n',activity);await wait(3500);
  const coldPid=adb('shell','pidof',app);assert.notEqual(coldPid,pid,'cold restart reused old process');
  port=adb('forward','tcp:0',`localabstract:webview_devtools_remote_${coldPid}`);
  const cold=await until(s=>s.text?.includes('(Idle)')&&s.theme==='dark'&&s.accent==='teal','cold relaunch');
  results.push({label:'cold relaunch',pid:coldPid,status:'Idle',theme:cold.theme,accent:cold.accent});
  fs.writeFileSync('target/r212-evidence/cold-logcat.txt',adb('logcat','-d','--pid',coldPid));
  fs.writeFileSync('target/r212-evidence/results.json',JSON.stringify(results,null,2));
  console.log('PASS lifecycle assertions; normal exit/re-entry and cold restart');
 } finally {
  if(originalBluetooth==='1')adb('shell','svc','bluetooth','enable');
  if(port)adb('forward','--remove',`tcp:${port}`);
 }
})().catch(e=>{console.error(e.stack);process.exitCode=1;});

