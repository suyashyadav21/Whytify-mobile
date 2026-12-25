// Node built-ins only. From repo root. Production sources are read, never patched.
const fs = require("node:fs"), vm = require("node:vm"), path = require("node:path");
const assert = require("node:assert/strict");
const read = p => fs.readFileSync(p, "utf8").replaceAll("\r\n", "\n");
const registry = path.join(process.env.CARGO_HOME || path.join(require("node:os").homedir(), ".cargo"), "registry/src");
const dir = fs.readdirSync(registry).map(x=>path.join(registry,x,"dioxus-interpreter-js-0.7.10/src/js")).find(fs.existsSync);
const src = read(path.join(dir,"native.js"));
const protocol = read("vendor/dioxus-desktop-0.7.10/src/protocol.rs");
const wrap = protocol.slice(protocol.indexOf("(function(interp)"),protocol.indexOf("// Wait for the page to load before sending")).replaceAll("{{","{").replaceAll("}}","}");
const frames = [], logs = [], images = [], ran = [], attrs = new Map(), css = new Map();
const node = {style:{setProperty:(k,v)=>css.set(k,v), removeProperty:k=>css.delete(k)},
  hasAttribute:k=>attrs.has(k),setAttribute:(k,v)=>attrs.set(k,v), removeAttribute:k=>attrs.delete(k)};
const document = {documentElement: node, head:{appendChild(){}}, addEventListener(){}, getElementById(){return {...node,style:{}}}};
class Socket {
  readyState = 1; sent = 0;
  constructor(url){ this.url=url; }
  addEventListener(){}
  send(data){ if(this.readyState===1) this.sent++; }
  receive(data){ this.onmessage({data}); }
}
const ctx = vm.createContext({document, Blob, WebSocket:Socket, JSChannel_:class {},
    requestAnimationFrame:fn=>frames.push(fn), console:{log:s=>logs.push(s)},
    Image:class{constructor(){images.push(this)}},clearTimeout(){},setTimeout(){}});
ctx.window = ctx;
vm.runInContext(src.slice(src.indexOf("class NativeInterpreter"),src.indexOf("export{NativeInterpreter}")) +
    '\nwindow.interpreter = new NativeInterpreter("", false);\n'+wrap,ctx);
const i = ctx.interpreter;
const connect = () => {i.waitForRequest("local","ok");i.edits.receive("ok");return i.edits};
const tick = () => new Promise(resolve=>setImmediate(resolve));
const bytes = n=>new Blob([Uint8Array.of(n)]);
i.run_from_bytes = b=>ran.push(new Uint8Array(b)[0]);
(async()=>{
 const socket=connect();
 socket.receive(bytes(1)); await tick();
 assert.equal(frames.length,1); assert.equal(socket.sent,0);
 frames.shift()(); assert.equal(socket.sent,1);
 console.log("PASS paused rAF withholds ACK, resumed callback sends it");
 i.run_from_bytes=()=>{throw Error("synthetic mutation")};
 socket.receive(bytes(2)); await tick();
 assert.throws(frames.shift(),/synthetic/);
 assert.equal(socket.sent,1); assert.equal(i.queuedBytes.length,0);
 assert(logs.some(s=>s.includes("run_err")));
 console.log("PASS thrown mutation clears batch, leaves socket open without ACK");
 const rejected = new Promise(resolve=>process.once("unhandledRejection",resolve));
 const blob=bytes(3); blob.arrayBuffer=()=>Promise.reject(Error("synthetic conversion"));
 socket.receive(blob); await tick();
 assert.match((await rejected).message,/synthetic conversion/);
 assert.equal(frames.length,0); assert.equal(socket.sent,1);
 console.log("PASS rejected Blob conversion never schedules or ACKs");
 i.run_from_bytes = b=>ran.push(new Uint8Array(b)[0]);
 socket.receive(bytes(4)); await tick();
 const next=connect();
 next.receive(bytes(5)); await tick();
 frames.shift()();
 assert.deepEqual(ran,[1,4,5]);assert.equal(next.sent,1);
 frames.shift()(); assert.equal(next.sent,2);
 console.log("PASS stale callback applied both batches to one interpreter, sent two ACKs to replacement");
 const before=logs.length;
 for(let j=0;j<400;j++){i.rafEdits(new ArrayBuffer(1));frames.shift()()}
 const after=logs.length;
 i.rafEdits(new ArrayBuffer(1));frames.shift()();
 assert(after>before);
 // Exhaust the non-forced stage budget then show logging stops.
 for(let j=0;j<40;j++){i.rafEdits(new ArrayBuffer(1));frames.shift()()}
 const cap=logs.length;
 i.rafEdits(new ArrayBuffer(1));frames.shift()();
 assert.equal(logs.length,cap);
 next.readyState=3;
 const sent=next.sent;i.markEditsFinished();assert.equal(next.sent,sent);
 console.log("PASS routine wrapper stage logs exhausted, silent closed-send stub returns normally");
 vm.runInContext(read("src/theme/script.rs").split('r#"')[1].split('"#;')[0],ctx);
 const apply=vm.runInContext(read("android/src/main/assets/whytify-dom.js"),ctx);
 for(const a of ["A","B"])apply(JSON.stringify({op:"palette",palette:{url:a,a}}));
 images[1].onload(); images[0].onload(); assert.equal(css.get("--ow-accent"),"B");
 function custom(fixed, motion){
   apply(JSON.stringify({op:"custom",flags:[["data-fixed-accent",fixed],["data-no-motion",!motion]],css:""}));
 }
 custom(true,true);
 assert(!css.has("--ow-accent"));custom(false,true);
 assert.equal(css.get("--ow-accent"),"B");
 apply(JSON.stringify({op:"palette",palette:{url:"C",a:"C"}}));
 apply(JSON.stringify({op:"clear_palette"})); images[2].onload(); assert(!css.has("--ow-accent"));
 console.log("PASS reverse image completions, fixed refresh, clear while loading");
 const active=connect();
 for (const fixed of [false,true]) for(const motion of [true,false]) {
   custom(fixed,motion);
   const acks=active.sent;
   for(let j=0;j<100;j++){
     active.receive(bytes(j));await tick();
     apply(JSON.stringify({op:"palette",palette:{url:"track"+j,a:String(j)}}));
     if(j%2){images.at(-1).onload();images.at(-2).onload()}
     frames.shift()();
     assert.equal(ran.at(-1),j);
   }
   assert.equal(active.sent-acks,100);
   assert.equal(css.get("--ow-accent"),fixed?undefined:"99");
 }
 console.log("PASS 4 x 100 interleaved synthetic playback frames and out-of-order artwork, all ACKed");
 const set=vm.runInContext(read(path.join(dir,"set_attribute.js")).split("export{")[0]+";setAttributeInner",ctx);
 const input={tagName:"INPUT",value:"AB"};
 set(input,"value","A");assert.equal(input.value,"A");
 console.log("PASS delayed controlled value A overwrites newer AB in real setter (injected order)");
 for(const raw of ["SZA / AC⚡DC","A  B ","A+B & 50%","लता","Bjӧrk","曲🎵","e\u0301","", "AB","A"]) {
   let writes=0;
   const field={tagName:"INPUT",get value(){return raw},set value(v){writes++}};
   set(field,"value",raw);
   assert.equal(writes,0);
 }
 console.log("PASS equal-value rerenders avoid setter across Unicode, spaces, punctuation and deletion");
 i.waitForRequest("local","expected");
 const wrong=i.edits;
 wrong.receive("wrong");
 wrong.receive(bytes(90)); await tick();
 assert(logs.some(s=>s.includes("ws_auth_fail")));
 assert.equal(wrong.sent,0); assert.equal(frames.length,0); assert.equal(wrong.readyState,1);
 console.log("PASS failed authentication silently ignores Blob without closing mock socket");
 const timers=[];
 ctx.setTimeout=(fn,ms)=>timers.push({fn,ms});
 const obsolete=connect(), live=connect();
 obsolete.readyState=3; obsolete.onclose({});
 assert.equal(timers.length,1);assert.equal(timers[0].ms,100);
 timers.shift().fn();
 assert.notEqual(i.edits,live);assert.equal(live.readyState,1);
 console.log("PASS obsolete close timer replaces current socket at same URL");
 const pending=connect();
 let resolveBlob;
 const delayed=bytes(91);
 delayed.arrayBuffer=()=>new Promise(resolve=>{resolveBlob=resolve});
 pending.receive(delayed);
 const current=connect();
 resolveBlob(Uint8Array.of(91).buffer);await tick();
 frames.shift()();
 assert.equal(ran.at(-1),91);assert.equal(pending.sent,0);assert.equal(current.sent,1);
 console.log("PASS obsolete Blob conversion alone ACKs replacement before its first payload");
})().catch(e=>{console.error(e);process.exitCode=1});
