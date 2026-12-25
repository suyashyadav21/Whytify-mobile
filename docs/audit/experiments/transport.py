"""Run from repo root in an existing MSVC shell. Uses cached .rlibs only."""
from pathlib import Path
import subprocess
import tempfile

desktop = Path("vendor/dioxus-desktop-0.7.10/src")
deps = Path("target/debug/deps")
versions = dict(rand="0.9.", tungstenite="0.28.", base64="0.22.", dioxus_interpreter_js="0.7.10",
                futures_util="", futures_channel="", tokio="", tracing="", subtle="", crossbeam_channel="")
args = []
for name, ver in versions.items():
    matches = (p for p in deps.glob(f"lib{name}-*.rlib")
               if name.replace("_", "-") + "-" + ver in
               (deps / (p.stem[3:] + ".d")).read_text(encoding="utf8")[:500])
    path = max(matches, key=lambda p: p.stat().st_mtime)
    args += ["--extern", f"{name}={path}"]
for name, marker in [("dioxus_core", "vendor/dioxus-core-0.7.10"), ("percent_encoding", "percent-encoding-2.")]:
    path = next(p for p in deps.glob(f"lib{name}-*.rlib")
                if marker in (deps / (p.stem[3:] + ".d")).read_text(encoding="utf8")[:500].replace(chr(92), "/"))
    args += ["--extern", f"{name}={path}"]

# Select actual Android queue/reset/drop paths. Keep host logging/clock shims.
edits = (desktop / "edits.rs").read_text().splitlines()
for i, line in enumerate(edits):
    if i >= 490:
        edits[i] = line.replace('target_os = "android"', 'all()')
lock = (desktop / "android_sync_lock.rs").read_text().replace('target_os = "android"', 'all()')
tao = Path("vendor/tao-0.34.8/src/platform_impl/android/mod.rs").read_text().splitlines()
def part(start, end):
    return "\n".join(tao[start-1:end])

trace = r"""
use std::task::{Context, Wake, Waker};
use std::time::Duration;
use std::thread;
use std::sync::mpsc;
struct Pulse(mpsc::Sender<()>);
impl Wake for Pulse {
    fn wake(self: Arc<Self>) { let _ = self.0.send(()); }
}

fn main() {
    let q = EditWebsocket::start().create_queue();
    let (tx, rx) = mpsc::channel();
    let wk = Waker::from(Arc::new(Pulse(tx)));
    let mut cx = Context::from_waker(&wk);
    let bound = Duration::from_secs(3);
    q.reset_for_document();
    assert!(q.poll_edits_flushed(&mut cx).is_pending());
    q.begin_document();
    let connect = || {
        let (mut ws, _) = tungstenite::connect(q.edits_path()).expect("local socket");
        if let tungstenite::stream::MaybeTlsStream::Plain(s) = ws.get_mut() {
            s.set_read_timeout(Some(bound)).unwrap();
        }
        assert_eq!(ws.read().unwrap().into_text().unwrap().as_str(), q.required_server_key());
        ws
    };
    let mut ws = connect();
    q.send_edits();
    assert!(ws.read().unwrap().is_binary());
    assert!(q.poll_edits_flushed(&mut cx).is_pending());
    assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    assert!(q.poll_edits_flushed(&mut cx).is_pending());
    ws.send(tungstenite::Message::Binary(Vec::new().into())).unwrap();
    rx.recv_timeout(bound).unwrap();
    assert!(q.poll_edits_flushed(&mut cx).is_ready());
    println!("PASS live frame pending twice, delayed ACK woke queue");
    q.send_edits();
    assert!(ws.read().unwrap().is_binary());
    assert!(q.poll_edits_flushed(&mut cx).is_pending());
    drop(ws);
    rx.recv_timeout(bound).unwrap();
    assert!(q.poll_edits_flushed(&mut cx).is_ready());
    println!("PASS disconnect without ACK also reported Ready");
    q.reset_for_document();
    q.begin_document();
    let mut ws = connect();
    q.send_edits();
    assert!(ws.read().unwrap().is_binary());
    assert!(q.poll_edits_flushed(&mut cx).is_pending());
    q.reset_for_document();
    assert!(q.poll_edits_flushed(&mut cx).is_pending());
    q.begin_document();
    assert!(q.poll_edits_flushed(&mut cx).is_ready());
    let mut fresh = connect();
    q.send_edits();
    assert!(fresh.read().unwrap().is_binary());
    fresh.send(tungstenite::Message::Binary(Vec::new().into())).unwrap();
    let deadline = std::time::Instant::now() + bound;
    while q.poll_edits_flushed(&mut cx).is_pending() {
        rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())).unwrap();
    }
    println!("PASS reset while pending, new document acknowledged");
    // Keep this connection live. Model the interpreter's stale conversion
    // completing on a replacement socket before any new server payload.
    fresh.send(tungstenite::Message::Binary(Vec::new().into())).unwrap();
    q.send_edits();
    assert!(fresh.read().unwrap().is_binary());
    let deadline = std::time::Instant::now() + bound;
    while q.poll_edits_flushed(&mut cx).is_pending() {
        rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())).unwrap();
    }
    println!("PASS prequeued old ACK resolves the next real edit with no reply to that edit");

    // Register the WryQueue oneshot with a channel proxy. A real socket ACK
    // triggers the proxy, then the simulated lifecycle result wins the OS turn.
    let (queue,receiver) = crossbeam_channel::unbounded();
    let (done,posted) = mpsc::channel();
    let harness = Harness{receiver};
    let proxy = Waker::from(Arc::new(ConfirmedProxy(queue,done)));
    let mut app_cx = Context::from_waker(&proxy);
    q.send_edits();
    assert!(fresh.read().unwrap().is_binary());
    assert!(q.poll_edits_flushed(&mut app_cx).is_pending());
    fresh.send(tungstenite::Message::Binary(Vec::new().into())).unwrap();
    posted.recv_timeout(bound).unwrap();
    assert_eq!(harness.step(Poll::Event{ident:0}),0);
    assert_eq!(harness.step(Poll::Timeout),0);
    assert_eq!(harness.receiver.len(),1);
    assert_eq!(harness.step(Poll::Wake),1);
    assert!(q.poll_edits_flushed(&mut app_cx).is_ready());
    println!("PASS real ACK posts Poll but injected lifecycle then timeout strand it until Wake");
    let guard = android_runtime_lock();
    let (tx, rx) = mpsc::channel();
    let waiter = thread::spawn(move || {
        tx.send(false).unwrap();
        let _guard = android_runtime_lock();
        tx.send(true).unwrap();
    });
    assert!(!rx.recv_timeout(bound).unwrap());
    assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());
    drop(guard);
    assert!(rx.recv_timeout(bound).unwrap());
    waiter.join().unwrap();
    println!("PASS actual runtime mutex delays second entrant until release");
    check_tao();
    check_router();
}
"""
# Reuse Tao's actual result mapping and drain arm. Model a coalesced wake by
# supplying a lifecycle fd result. No claim about frequency on a real looper.
tao_test = """
mod ndk_glue {
 pub const NDK_GLUE_LOOPER_EVENT_PIPE_IDENT:i32=0;
 pub const NDK_GLUE_LOOPER_INPUT_QUEUE_IDENT:i32=1;
}
enum Poll { Event{ident:i32}, Timeout, Wake, Callback }
""" + part(32,49) + """
struct Harness { receiver: crossbeam_channel::Receiver<u32> }
impl Harness {
 fn step(&self, result:Poll) -> usize {
    let mut calls = 0;
    macro_rules! call_event_handler { ($($t:tt)*) => { calls += 1 }; }
    match poll(result) {
""" + part(295,304) + """
      _ => {}
    }
    calls
 }
}
struct Proxy(crossbeam_channel::Sender<u32>);
struct ConfirmedProxy(crossbeam_channel::Sender<u32>,mpsc::Sender<()>);
impl Wake for ConfirmedProxy {
 fn wake(self:Arc<Self>) {self.0.try_send(1).unwrap();self.1.send(()).unwrap();}
}
impl Wake for Proxy {
 fn wake(self:Arc<Self>) {self.0.try_send(1).unwrap();}
}
fn check_tao() {
 use dioxus_core::{ScopeId,VNode,VirtualDom};
 let (tx, receiver) = crossbeam_channel::unbounded();
 let h = Harness{receiver};
 let wk = Waker::from(Arc::new(Proxy(tx)));
 let mut cx = Context::from_waker(&wk);
 let mut dom=VirtualDom::new(||Ok(VNode::placeholder()));
 dom.rebuild_in_place();
 let _runtime = dioxus_core::RuntimeGuard::new(dom.runtime());
 assert!(std::pin::pin!(dom.wait_for_work()).poll(&mut cx).is_pending());
 dom.runtime().needs_update(ScopeId::ROOT);
 assert_eq!(h.step(Poll::Event{ident:0}),0);
 assert_eq!(h.receiver.len(),1);
 dom.runtime().needs_update(ScopeId::ROOT);
 assert_eq!(h.receiver.len(),1, "second dirty signal did not generate a second wake");
 assert_eq!(h.step(Poll::Wake),1);
 assert!(std::pin::pin!(dom.wait_for_work()).poll(&mut cx).is_ready());
 dom.render_immediate_to_vec();
 for _ in 0..20 { dom.remount_in_empty_renderer(&mut dioxus_core::Mutations::default()); }
 println!("PASS real VDOM dirty twice, one wake. Injected fd result strands it until Wake. 20 remounts");
}
"""
router = next((Path.home()/".cargo/registry/src").glob("*/dioxus-router-0.7.10/src/lib.rs"))
tao_test += "use percent_encoding::AsciiSet;\n" + "\n".join(router.read_text().splitlines()[104:110])
tao_test += """
fn check_router() {
    let q = percent_encoding::utf8_percent_encode("R&B %41", QUERY_ASCII_SET).to_string();
    assert_eq!(percent_encoding::percent_decode_str(&q).decode_utf8().unwrap(), "R&B A");
    println!("PASS pinned query codec changes literal %41 to A");
}
"""
with tempfile.TemporaryDirectory() as tmp:
    source = Path(tmp) / "audit.rs"
    binary = source.with_suffix(".exe")
    source.write_text("\n".join(edits) + "\n" + lock + trace + tao_test, encoding="utf8")
    subprocess.run(["rustc", "--edition=2021", "-Awarnings", "-L", f"dependency={deps}",
                    *args, str(source), "-o", str(binary)], check=True)
    subprocess.run([str(binary)], timeout=15, check=True)
