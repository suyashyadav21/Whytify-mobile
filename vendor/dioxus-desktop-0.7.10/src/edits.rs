//! The internal edit queue facilitating native <-> webview communication.
//!
//! Originally, we used long-polling on the wry custom protocol to send edits to the webview.
//! Due to bugs in wry on android, we switched to a websocket connection that the webview connects to.
//! We use the sledgehammer crate to build batches of edits and send them through the websocket to
//! the webview.
//!
//! Using a websocket lets us send binary data to the webview quite efficiently and does encounter
//! many of the issues with regular request/response protocols. Note that the websocket max frame
//! size is quite large (9.22 exabytes), so we can have very large batches without issue.
//!
//! Using websockets does mean we need to handle security and content security policies ourselves.
//! The code here generates a random key that the webview must use to connect to the websocket.
//! We use the initialization script API to setup the websocket connection without leaking the key
//! to the webview itself in case there's untrusted content in the webview.
//!
//! Some operating systems (like iOS) will kill the websocket connection when the device goes to sleep.
//! If this happens, we will automatically switch to a new port and notify the webview of the new location
//! and key. The webview will then reconnect to the new port and continue receiving edits.

use dioxus_interpreter_js::MutationState;
use futures_channel::oneshot;
use futures_util::FutureExt;
use rand::{RngCore, SeedableRng};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::net::{TcpListener, TcpStream};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::AtomicU32;
use std::sync::Mutex;
use std::{
    net::IpAddr,
    sync::{Arc, RwLock},
};
use tokio::sync::Notify;

#[cfg(target_os = "android")]
#[link(name = "log")]
extern "C" {
    fn __android_log_write(
        priority: std::ffi::c_int,
        tag: *const std::ffi::c_char,
        text: *const std::ffi::c_char,
    ) -> std::ffi::c_int;
}

const DIAG_RING_CAPACITY: usize = 128;
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
const DIAG_STUCK_ACK_MS: u64 = 5_000;
const DIAG_HEALTHY_RATE_MASK: u64 = 63; // Log every 64th repetitive healthy event.

#[derive(Clone, Copy, Debug)]
struct DiagEntry {
    seq: u64,
    mono_ms: u64,
    gen: u64,
    kind: &'static str,
    a: u64,
    b: u64,
}

#[derive(Clone, Debug, Default)]
struct DiagSticky {
    doc_seq: u64,
    pending_edit_seq: Option<u64>,
    pending_edit_since_ms: u64,
    pending_edit_bytes: u64,
    pending_edit_doc_seq: u64,
    last_ack_seq: u64,
    last_ack_ms: u64,
    last_ack_age_ms: u64,
    last_poll_enter_ms: u64,
    last_poll_blocked_seq: u64,
    last_poll_block_reason: u8, // 0=none, 1=doc_not_ready, 2=edits_pending
    ws_state: u8,               // 0=none, 1=connected, 2=closed, 3=err_closed
    foreground: bool,
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    watchdog_alerted_seq: u64,
    next_edit_seq: u64,
}

struct DiagInner {
    next_seq: u64,
    healthy_counts: [u64; 3], // 0=event_rx, 1=poll_enter, 2=ws_ack
    ring: VecDeque<DiagEntry>,
    sticky: DiagSticky,
}

struct DiagStore {
    inner: Mutex<DiagInner>,
    condvar: std::sync::Condvar,
    start: std::time::Instant,
}

impl DiagStore {
    fn new() -> Self {
        Self {
            inner: Mutex::new(DiagInner {
                next_seq: 0,
                healthy_counts: [0; 3],
                ring: VecDeque::with_capacity(DIAG_RING_CAPACITY),
                sticky: DiagSticky {
                    foreground: true,
                    ..DiagSticky::default()
                },
            }),
            condvar: std::sync::Condvar::new(),
            start: std::time::Instant::now(),
        }
    }

    fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    fn current_gen() -> u64 {
        #[cfg(target_os = "android")]
        {
            tao::platform::android::prelude::activity_generation()
        }
        #[cfg(not(target_os = "android"))]
        {
            0
        }
    }

    fn write_log(line: &str) {
        #[cfg(target_os = "android")]
        if let Ok(cmsg) = std::ffi::CString::new(line) {
            unsafe {
                __android_log_write(4, c"R7DiagHost".as_ptr(), cmsg.as_ptr());
            }
        }
        #[cfg(not(target_os = "android"))]
        let _ = line;
    }

    fn push_entry(inner: &mut DiagInner, mono_ms: u64, kind: &'static str, a: u64, b: u64) -> DiagEntry {
        inner.next_seq = inner.next_seq.saturating_add(1);
        let entry = DiagEntry {
            seq: inner.next_seq,
            mono_ms,
            gen: Self::current_gen(),
            kind,
            a,
            b,
        };
        if inner.ring.len() == DIAG_RING_CAPACITY {
            inner.ring.pop_front();
        }
        inner.ring.push_back(entry);
        entry
    }

    fn format_summary(inner: &DiagInner, now_ms: u64, reason: &str) -> String {
        let s = &inner.sticky;
        let pending_seq = s.pending_edit_seq.unwrap_or(0);
        let pending_age = s
            .pending_edit_seq
            .map(|_| now_ms.saturating_sub(s.pending_edit_since_ms))
            .unwrap_or(0);
        format!(
            "kind=diag_summary reason={reason} now_ms={now_ms} doc_seq={doc} ws={ws} fg={fg} pend_seq={pseq} pend_doc={pdoc} pend_age_ms={page} pend_bytes={pbytes} last_ack={lack} last_ack_age_ms={laage} poll_enter_ms={pe} poll_blk_seq={pbs} poll_blk_reason={pbr}",
            doc = s.doc_seq,
            ws = s.ws_state,
            fg = u8::from(s.foreground),
            pseq = pending_seq,
            pdoc = s.pending_edit_doc_seq,
            page = pending_age,
            pbytes = s.pending_edit_bytes,
            lack = s.last_ack_seq,
            laage = s.last_ack_age_ms,
            pe = s.last_poll_enter_ms,
            pbs = s.last_poll_blocked_seq,
            pbr = s.last_poll_block_reason,
        )
    }

    fn record_event(&self, kind: &'static str, a: u64, b: u64, emit_always: bool, rate_bucket: Option<usize>) {
        let now_ms = self.now_ms();
        let line = {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            let should_emit = if emit_always {
                true
            } else if let Some(bucket) = rate_bucket {
                let c = inner.healthy_counts[bucket];
                inner.healthy_counts[bucket] = c.saturating_add(1);
                c & DIAG_HEALTHY_RATE_MASK == 0
            } else {
                true
            };
            if should_emit {
                let entry = Self::push_entry(&mut inner, now_ms, kind, a, b);
                Some(format!(
                    "seq={} ms={} gen={} kind={} a={} b={} doc={}",
                    entry.seq, entry.mono_ms, entry.gen, entry.kind, entry.a, entry.b, inner.sticky.doc_seq
                ))
            } else {
                None
            }
        };
        if let Some(l) = line {
            Self::write_log(&l);
        }
    }

    fn mark_edit_sent(&self, webview_id: u32, bytes: u64) -> u64 {
        let now_ms = self.now_ms();
        let (edit_seq, doc_seq, line) = {
            let Ok(mut inner) = self.inner.lock() else {
                return 0;
            };
            inner.sticky.next_edit_seq = inner.sticky.next_edit_seq.saturating_add(1);
            let seq = inner.sticky.next_edit_seq;
            inner.sticky.pending_edit_seq = Some(seq);
            inner.sticky.pending_edit_since_ms = now_ms;
            inner.sticky.pending_edit_bytes = bytes;
            inner.sticky.pending_edit_doc_seq = inner.sticky.doc_seq;
            let entry = Self::push_entry(&mut inner, now_ms, "edits_send", seq, bytes);
            let msg = format!(
                "seq={} ms={} gen={} kind=edits_send wv={} edit_seq={} bytes={} doc={}",
                entry.seq, entry.mono_ms, entry.gen, webview_id, seq, bytes, inner.sticky.doc_seq
            );
            (seq, inner.sticky.doc_seq, msg)
        };
        self.condvar.notify_all();
        Self::write_log(&line);
        let _ = doc_seq;
        edit_seq
    }

    fn mark_edit_ack(&self, webview_id: u32) {
        let now_ms = self.now_ms();
        let line = {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            let ack_seq = inner.sticky.pending_edit_seq.unwrap_or(inner.sticky.last_ack_seq);
            let age_ms = inner
                .sticky
                .pending_edit_seq
                .map(|_| now_ms.saturating_sub(inner.sticky.pending_edit_since_ms))
                .unwrap_or(0);
            inner.sticky.pending_edit_seq = None;
            inner.sticky.last_ack_seq = ack_seq;
            inner.sticky.last_ack_ms = now_ms;
            inner.sticky.last_ack_age_ms = age_ms;
            let c = inner.healthy_counts[2];
            inner.healthy_counts[2] = c.saturating_add(1);
            if c & DIAG_HEALTHY_RATE_MASK == 0 || age_ms >= 500 {
                let entry = Self::push_entry(&mut inner, now_ms, "ws_ack", ack_seq, age_ms);
                Some(format!(
                    "seq={} ms={} gen={} kind=ws_ack wv={} edit_seq={} age_ms={} doc={}",
                    entry.seq, entry.mono_ms, entry.gen, webview_id, ack_seq, age_ms, inner.sticky.doc_seq
                ))
            } else {
                None
            }
        };
        self.condvar.notify_all();
        if let Some(l) = line {
            Self::write_log(&l);
        }
    }

    fn mark_edit_dropped(&self, webview_id: u32, reason: &'static str) {
        let now_ms = self.now_ms();
        let (line, summary) = {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            let summary = Self::format_summary(&inner, now_ms, reason);
            inner.sticky.pending_edit_seq = None;
            inner.sticky.ws_state = if reason == "ws_err_close" { 3 } else { 2 };
            let entry = Self::push_entry(&mut inner, now_ms, reason, u64::from(webview_id), 0);
            let line = format!(
                "seq={} ms={} gen={} kind={} wv={} doc={}",
                entry.seq, entry.mono_ms, entry.gen, reason, webview_id, inner.sticky.doc_seq
            );
            (line, summary)
        };
        self.condvar.notify_all();
        Self::write_log(&line);
        Self::write_log(&summary);
    }

    fn mark_poll_blocked(&self, reason: u8) {
        let now_ms = self.now_ms();
        let line = {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            let pseq = inner.sticky.pending_edit_seq.unwrap_or(0);
            let changed = inner.sticky.last_poll_block_reason != reason
                || inner.sticky.last_poll_blocked_seq != pseq;
            inner.sticky.last_poll_block_reason = reason;
            inner.sticky.last_poll_blocked_seq = pseq;
            if changed {
                let kind = if reason == 1 {
                    "poll_blocked_doc"
                } else {
                    "poll_blocked_pending"
                };
                let age_ms = inner
                    .sticky
                    .pending_edit_seq
                    .map(|_| now_ms.saturating_sub(inner.sticky.pending_edit_since_ms))
                    .unwrap_or(0);
                let entry = Self::push_entry(&mut inner, now_ms, kind, pseq, age_ms);
                Some(format!(
                    "seq={} ms={} gen={} kind={} edit_seq={} age_ms={} doc={}",
                    entry.seq, entry.mono_ms, entry.gen, kind, pseq, age_ms, inner.sticky.doc_seq
                ))
            } else {
                None
            }
        };
        if let Some(l) = line {
            Self::write_log(&l);
        }
    }

    fn mark_poll_enter(&self) {
        let now_ms = self.now_ms();
        let line = {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            inner.sticky.last_poll_enter_ms = now_ms;
            inner.sticky.last_poll_block_reason = 0;
            let c = inner.healthy_counts[1];
            inner.healthy_counts[1] = c.saturating_add(1);
            if c & DIAG_HEALTHY_RATE_MASK == 0 {
                let doc_seq = inner.sticky.doc_seq;
                let entry = Self::push_entry(&mut inner, now_ms, "poll_enter", doc_seq, 0);
                Some(format!(
                    "seq={} ms={} gen={} kind=poll_enter doc={}",
                    entry.seq, entry.mono_ms, entry.gen, entry.a
                ))
            } else {
                None
            }
        };
        if let Some(l) = line {
            Self::write_log(&l);
        }
    }

    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    fn check_stuck_ack(&self, threshold_ms: u64) -> Option<String> {
        let now_ms = self.now_ms();
        let Ok(mut inner) = self.inner.lock() else {
            return None;
        };
        let pseq = inner.sticky.pending_edit_seq?;
        if !inner.sticky.foreground || inner.sticky.watchdog_alerted_seq == pseq {
            return None;
        }
        let age_ms = now_ms.saturating_sub(inner.sticky.pending_edit_since_ms);
        if age_ms < threshold_ms {
            return None;
        }
        inner.sticky.watchdog_alerted_seq = pseq;
        let _ = Self::push_entry(&mut inner, now_ms, "stuck_ack_watchdog", pseq, age_ms);
        Some(Self::format_summary(&inner, now_ms, "stuck_ack_watchdog"))
    }
}

fn diag_store() -> &'static Arc<DiagStore> {
    static STORE: std::sync::OnceLock<Arc<DiagStore>> = std::sync::OnceLock::new();
    STORE.get_or_init(|| {
        let store = Arc::new(DiagStore::new());
        #[cfg(target_os = "android")]
        {
            let wd = store.clone();
            let _ = std::thread::Builder::new()
                .name("dx-ack-watchdog".into())
                .spawn(move || {
                    let timeout = std::time::Duration::from_millis(DIAG_STUCK_ACK_MS);
                    loop {
                        let guard = match wd.inner.lock() {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                        if guard.sticky.pending_edit_seq.is_none() {
                            let _ = wd.condvar.wait(guard);
                            continue;
                        }
                        let _ = wd.condvar.wait_timeout(guard, timeout);
                        if let Some(summary) = wd.check_stuck_ack(DIAG_STUCK_ACK_MS) {
                            DiagStore::write_log(&summary);
                        }
                    }
                });
        }
        store
    })
}

pub(crate) fn host_diag(event: &str, a: u64, b: u64) {
    match event {
        "event_rx" => diag_store().record_event("event_rx", a, b, false, Some(0)),
        "poll_enter" => diag_store().mark_poll_enter(),
        "poll_blocked_pending" => diag_store().mark_poll_blocked(2),
        "poll_blocked_doc" => diag_store().mark_poll_blocked(1),
        "ws_ack" => diag_store().mark_edit_ack(a as u32),
        "ws_connected" => {
            if let Ok(mut inner) = diag_store().inner.lock() {
                inner.sticky.ws_state = 1;
            }
            diag_store().record_event("ws_connected", a, b, true, None);
        }
        "ws_close" => diag_store().mark_edit_dropped(a as u32, "ws_close"),
        "ws_err_close" => diag_store().mark_edit_dropped(a as u32, "ws_err_close"),
        "ws_drop_unacked" => diag_store().mark_edit_dropped(a as u32, "ws_drop_unacked"),
        "doc_reset" => {
            if let Ok(mut inner) = diag_store().inner.lock() {
                inner.sticky.doc_seq = b;
                inner.sticky.pending_edit_seq = None;
            }
            diag_store().condvar.notify_all();
            diag_store().record_event("doc_reset", a, b, true, None);
        }
        "doc_begin" => {
            if let Ok(mut inner) = diag_store().inner.lock() {
                inner.sticky.doc_seq = b;
            }
            diag_store().record_event("doc_begin", a, b, true, None);
        }
        "edits_send" => {
            let _ = diag_store().mark_edit_sent(a as u32, b);
        }
        "ipc_drop_stale" => diag_store().record_event("ipc_drop_stale", a, b, true, None),
        "event_drop_stale" => diag_store().record_event("event_drop_stale", a, b, true, None),
        "init_remount" => diag_store().record_event("init_remount", a, b, true, None),
        "ipc_rx" => diag_store().record_event("ipc_rx", a, b, true, None),
        "poll_req" => diag_store().record_event("poll_req", a, b, false, Some(0)),
        "poll_proxy_err" => diag_store().record_event("poll_proxy_err", a, b, true, None),
        "poll_dispatch" => diag_store().record_event("poll_dispatch", a, b, false, Some(1)),
        "poll_obsolete_window" => {
            diag_store().record_event("poll_obsolete_window", a, b, true, None)
        }
        "poll_wait_pending" => diag_store().record_event("poll_wait_pending", a, b, false, Some(1)),
        "poll_render_done" => diag_store().record_event("poll_render_done", a, b, false, Some(1)),
        _ => diag_store().record_event("other", a, b, true, None),
    }
}

#[no_mangle]
pub extern "C" fn dioxus_desktop_set_host_foreground(fg: u8) {
    let store = diag_store();
    if let Ok(mut inner) = store.inner.lock() {
        inner.sticky.foreground = fg != 0;
    }
    store.condvar.notify_all();
}

#[no_mangle]
pub extern "C" fn dioxus_desktop_dump_host_diag(buf: *mut u8, cap: usize) -> usize {
    if buf.is_null() || cap == 0 {
        return 0;
    }
    let store = diag_store();
    let now_ms = store.now_ms();
    let text = {
        let Ok(inner) = store.inner.lock() else {
            return 0;
        };
        let mut out = DiagStore::format_summary(&inner, now_ms, "dumpsys");
        out.push('\n');
        for e in &inner.ring {
            out.push_str(&format!(
                "seq={} ms={} gen={} kind={} a={} b={}\n",
                e.seq, e.mono_ms, e.gen, e.kind, e.a, e.b
            ));
        }
        out
    };
    let bytes = text.as_bytes();
    let n = bytes.len().min(cap);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, n);
    }
    n
}

/// This handles communication between the requests that the webview makes and the interpreter.
#[derive(Clone)]
pub(crate) struct WryQueue {
    inner: Rc<RefCell<WryQueueInner>>,
}

impl WryQueue {
    pub(crate) fn with_mutation_state_mut<O: 'static>(
        &self,
        callback: impl FnOnce(&mut MutationState) -> O,
    ) -> O {
        let mut inner = self.inner.borrow_mut();
        callback(&mut inner.mutation_state)
    }

    #[cfg(target_os = "android")]
    pub(crate) fn reset_for_document(&self) {
        let mut inner = self.inner.borrow_mut();
        inner.document_seq = inner.document_seq.saturating_add(1);
        let doc_seq = inner.document_seq;
        inner.edits_in_progress = None;
        inner.mutation_state = MutationState::default();
        inner.document_ready = false;
        let id = inner.location.webview_id;
        host_diag("doc_reset", u64::from(id), doc_seq);
        let retired = inner.websocket.connections.write().unwrap().remove(&id);
        drop(inner);
        if let Some(WebviewConnectionState::Connected { shutdown, .. }) = retired {
            let _ = shutdown.shutdown(std::net::Shutdown::Both);
        }
    }

    #[cfg(target_os = "android")]
    pub(crate) fn begin_document(&self) {
        let mut inner = self.inner.borrow_mut();
        inner.document_seq = inner.document_seq.saturating_add(1);
        inner.document_ready = true;
        let id = inner.location.webview_id;
        let doc_seq = inner.document_seq;
        host_diag("doc_begin", u64::from(id), doc_seq);
    }

    /// Send a list of mutations to the webview
    pub(crate) fn send_edits(&self) {
        let mut myself = self.inner.borrow_mut();
        let webview_id = myself.location.webview_id;
        let serialized_edits = myself.mutation_state.export_memory();
        let len = serialized_edits.len() as u64;
        let receiver = myself.websocket.send_edits(webview_id, serialized_edits);
        #[cfg(target_os = "android")]
        host_diag("edits_send", u64::from(webview_id), len);
        #[cfg(not(target_os = "android"))]
        let _ = len;
        myself.edits_in_progress = Some(receiver);
    }

    /// Wait until all pending edits have been rendered in the webview
    pub(crate) fn poll_edits_flushed(
        &self,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<()> {
        let mut self_mut = self.inner.borrow_mut();
        #[cfg(target_os = "android")]
        if !self_mut.document_ready {
            host_diag("poll_blocked_doc", 0, 0);
            return std::task::Poll::Pending;
        }
        if let Some(receiver) = self_mut.edits_in_progress.as_mut() {
            receiver.poll_unpin(cx).map(|_| ())
        } else {
            std::task::Poll::Ready(())
        }
    }

    /// Check if there is a new location for the websocket edits server.
    pub(crate) fn poll_new_edits_location(
        &self,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<()> {
        let mut self_mut = self.inner.borrow_mut();
        let poll = self_mut
            .server_location_changed_future
            .as_mut()
            .poll_unpin(cx);
        if poll.is_ready() {
            // If the future is ready, we need to reset it to wait for the next change
            self_mut.server_location_changed_future =
                owned_notify_future(self_mut.server_location_changed.clone());
        }
        poll
    }

    /// Get the websocket path that the webview should connect to in order to receive edits
    pub(crate) fn edits_path(&self) -> String {
        let WebviewWebsocketLocation {
            webview_id, server, ..
        } = &self.inner.borrow().location;
        let server = server.lock().unwrap();
        let port = server.port;
        let key = &server.client_key;
        let key_hex = encode_key_string(key);
        format!("ws://127.0.0.1:{port}/{webview_id}/{key_hex}")
    }

    /// Get the key the client should expect from the server when connecting to the websocket.
    pub(crate) fn required_server_key(&self) -> String {
        let server = &self.inner.borrow().location.server;
        let server = server.lock().unwrap();
        encode_key_string(&server.server_key)
    }
}

pub(crate) struct WryQueueInner {
    location: WebviewWebsocketLocation,
    websocket: EditWebsocket,
    // If this webview is currently waiting for an edit to be flushed. We don't run the virtual dom while this is true to avoid running effects before the dom has been updated
    edits_in_progress: Option<oneshot::Receiver<()>>,
    // The socket may be killed by the OS while running. If it does, this channel will receive the new server location
    server_location_changed: Arc<Notify>,
    server_location_changed_future: Pin<Box<dyn Future<Output = ()>>>,
    mutation_state: MutationState,
    #[cfg(target_os = "android")]
    document_ready: bool,
    #[cfg(target_os = "android")]
    document_seq: u64,
}

/// The location of a webview websocket connection. This is used to identify the webview and the port it is connected to.
#[derive(Clone)]
pub(crate) struct WebviewWebsocketLocation {
    /// The id of the webview that this websocket is connected to
    webview_id: u32,
    server: Arc<Mutex<ServerLocation>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ServerLocation {
    /// The port the websocket is on
    port: u16,
    /// A key that every websocket connection that originates from this application will use to identify itself.
    /// We use this to make sure no external applications can connect to our websocket and receive UI updates.
    client_key: [u8; KEY_SIZE],
    /// The key that the server must respond with for the client to connect to the websocket
    server_key: [u8; KEY_SIZE],
}

/// Start a new server on an available port on localhost. Return the server location and the TCP listener that is bound to the port.
pub(crate) fn start_server() -> (ServerLocation, TcpListener) {
    let client_key = create_secure_key();
    let server_key = create_secure_key();
    let server = TcpListener::bind((IpAddr::from([127, 0, 0, 1]), 0))
        .expect("Failed to bind local TCP listener for edit socket");
    let port = server.local_addr().unwrap().port();
    let location = ServerLocation {
        port,
        client_key,
        server_key,
    };
    (location, server)
}

/// The websocket listener that the webview will connect to in order to receive edits and send requests. There
/// is only one websocket listener per application even if there are multiple windows so we don't use all the
/// open ports.
#[derive(Clone)]
pub(crate) struct EditWebsocket {
    current_location: Arc<Mutex<ServerLocation>>,
    max_webview_id: Arc<AtomicU32>,
    connections: Arc<RwLock<HashMap<u32, WebviewConnectionState>>>,
    server_location: Arc<Notify>,
}

impl EditWebsocket {
    pub(crate) fn start() -> Self {
        let connections = Arc::new(RwLock::new(HashMap::new()));

        let notify = Arc::new(Notify::new());
        let (location, server) = start_server();
        let current_location = Arc::new(Mutex::new(location));

        let connections_ = connections.clone();
        let current_location_ = current_location.clone();
        let notify_ = notify.clone();
        std::thread::spawn(move || {
            Self::accept_loop(notify_, server, current_location_, connections_)
        });

        Self {
            connections,
            max_webview_id: Default::default(),
            current_location,
            server_location: notify,
        }
    }

    /// Accepts incoming websocket connections and handles them in a loop.
    ///
    /// New sockets are accepted and then put in to a new thread to handle the connection.
    /// This is implemented using traditional sync code to allow us to be independent of the async runtime.
    fn accept_loop(
        notify: Arc<Notify>,
        mut server: TcpListener,
        current_location: Arc<Mutex<ServerLocation>>,
        connections: Arc<RwLock<HashMap<u32, WebviewConnectionState>>>,
    ) {
        loop {
            // Accept connections until we hit an error
            while let Ok((stream, _)) = server.accept() {
                Self::handle_connection(stream, current_location.clone(), connections.clone());
            }

            // Switch ports and reconnect on a different port if the server is killed by the OS. This
            // will happen if an IOS device goes to sleep
            //
            // For security, it is important that the keys are also regenerated when the server is restarted.
            // The client may try to reconnect to the old port that is now being used by an attacker who steals the client
            // key and uses it to read the edits from the new port.
            let (location, new_server) = start_server();
            notify.notify_waiters();
            *current_location.lock().unwrap() = location;
            server = new_server;
        }
    }

    fn handle_connection(
        stream: TcpStream,
        server_location: Arc<Mutex<ServerLocation>>,
        connections: Arc<RwLock<HashMap<u32, WebviewConnectionState>>>,
    ) {
        use tungstenite::handshake::server::{Request, Response};

        let current_server_location = { *server_location.lock().unwrap() };
        let hex_encoded_client_key = encode_key_string(&current_server_location.client_key);
        let hex_encoded_server_key = encode_key_string(&current_server_location.server_key);
        let mut location = None;

        #[allow(clippy::result_large_err)]
        let on_request = |req: &Request, res| {
            // Try to parse the webview id and key from the path
            let path = req.uri().path();

            // The path should have two parts `/webview_id/key`
            let mut segments = path.trim_matches('/').split('/');
            let webview_id = segments
                .next()
                .and_then(|s| s.parse::<u32>().ok())
                .ok_or_else(|| {
                    Response::builder()
                        .status(400)
                        .body(Some("Bad Request: Invalid webview ID".to_string()))
                        .unwrap()
                })?;
            let key = segments.next().ok_or_else(|| {
                Response::builder()
                    .status(400)
                    .body(Some("Bad Request: Missing key".to_string()))
                    .unwrap()
            })?;

            // Make sure the key matches the expected key.
            // VERY IMPORTANT: We cannot use normal string comparison here because it reveals information
            // about the key based on timing information. Instead we use a constant time comparison method.
            let key_matches: bool =
                subtle::ConstantTimeEq::ct_eq(hex_encoded_client_key.as_ref(), key.as_bytes())
                    .into();
            if !key_matches {
                return Err(Response::builder()
                    .status(403)
                    .body(Some("Forbidden: Invalid key".to_string()))
                    .unwrap());
            }

            location = Some(WebviewWebsocketLocation {
                webview_id,
                server: server_location,
            });

            Ok(res)
        };

        // Accept the websocket connection while reading the path and setting the location
        let mut websocket = match tungstenite::accept_hdr(stream, on_request) {
            Ok(ws) => ws,
            Err(e) => {
                tracing::error!("Error accepting websocket connection: {}", e);
                return;
            }
        };

        // Immediately send the key to authenticate the server
        websocket
            .send(tungstenite::Message::Text(hex_encoded_server_key.into()))
            .unwrap();

        let location = match location {
            Some(loc) => loc,
            None => {
                tracing::error!("WebSocket connection without a valid webview ID");
                return;
            }
        };

        // Handle the websocket connection in a separate thread
        let (edits_outgoing, edits_incoming_rx) = std::sync::mpsc::channel::<MsgPair>();

        let connections_ = connections.clone();
        let connection_token = Arc::new(());
        let token = connection_token.clone();
        let shutdown = websocket.get_ref().try_clone().expect("clone edit socket");
        // Spawn a task to handle the websocket connection
        std::thread::spawn(move || {
            let mut queued_message = None;
            // Wait until there are edits ready to send
            'connection: while let Ok(msg) = edits_incoming_rx.recv() {
                let data = msg.edits.clone();
                queued_message = Some(msg);
                // Send the edits to the webview
                if let Err(e) = websocket.send(tungstenite::Message::Binary(data.into())) {
                    tracing::error!("Error sending edits to webview: {}", e);
                    break 'connection;
                }

                // Wait for the webview to apply the edits
                loop {
                    match websocket.read() {
                        // We expect the webview to send a binary message when it has applied the edits
                        // This is a signal that we can continue processing
                        Ok(tungstenite::Message::Binary(_)) => {
                            host_diag("ws_ack", u64::from(location.webview_id), 0);
                            break;
                        }
                        // If the websocket closes or errors, never emit a fake ack or keep a dead
                        // reader thread alive waiting on a destroyed renderer.
                        Ok(tungstenite::Message::Close(_)) => {
                            host_diag("ws_close", u64::from(location.webview_id), 0);
                            break 'connection;
                        }
                        Ok(_) => {}
                        Err(_) => {
                            host_diag("ws_err_close", u64::from(location.webview_id), 0);
                            break 'connection;
                        }
                    }
                }

                let msg = queued_message.take().expect("Message should be set here");

                // Notify that the edits have been applied
                if msg.response.send(()).is_err() {
                    tracing::error!("Error sending edits applied notification");
                }
            }
            tracing::trace!("Webview {} closed the connection", location.webview_id);
            let mut connection = WebviewConnectionState::default();
            #[cfg(target_os = "android")]
            if queued_message.is_some() {
                // Do not re-queue an unacked message into Pending on Android: if the renderer
                // died, holding its oneshot sender alive blocks poll_vdom() permanently.
                host_diag("ws_drop_unacked", u64::from(location.webview_id), 0);
                drop(queued_message);
            }
            #[cfg(not(target_os = "android"))]
            if let Some(msg) = queued_message {
                connection.add_message_pair(msg);
            }
            let mut slots = connections_.write().unwrap();
            let owns_slot = matches!(slots.get(&location.webview_id), Some(WebviewConnectionState::Connected { token: current, .. }) if Arc::ptr_eq(current, &token));
            if owns_slot {
                slots.insert(location.webview_id, connection);
            }
        });

        host_diag("ws_connected", u64::from(location.webview_id), 0);
        let mut connections = connections.write().unwrap();
        match connections.remove(&location.webview_id) {
            // If there are pending edits, send them to the new connection
            Some(WebviewConnectionState::Pending { mut pending }) => {
                while let Some(pair) = pending.pop_front() {
                    _ = edits_outgoing.send(pair);
                }
            }

            // If the webview was already connected, never send edits from the old connection to
            // the new connection. This should never happen
            Some(WebviewConnectionState::Connected { shutdown, .. }) => {
                let _ = shutdown.shutdown(std::net::Shutdown::Both);
            }

            None => {}
        }

        connections.insert(
            location.webview_id,
            WebviewConnectionState::Connected {
                edits_outgoing,
                shutdown,
                token: connection_token,
            },
        );
    }

    pub(crate) fn create_queue(&self) -> WryQueue {
        let webview_id = self
            .max_webview_id
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let server = self.current_location.clone();
        let server_location = self.server_location.clone();
        WryQueue {
            inner: Rc::new(RefCell::new(WryQueueInner {
                server_location_changed: server_location.clone(),
                server_location_changed_future: owned_notify_future(server_location),
                location: WebviewWebsocketLocation { webview_id, server },
                websocket: self.clone(),
                edits_in_progress: None,
                mutation_state: MutationState::default(),
                #[cfg(target_os = "android")]
                document_ready: false,
                #[cfg(target_os = "android")]
                document_seq: 0,
            })),
        }
    }

    fn send_edits(&mut self, webview: u32, edits: Vec<u8>) -> oneshot::Receiver<()> {
        let mut connections_mut = self.connections.write().unwrap();
        let connection = connections_mut.entry(webview).or_default();
        connection.add_message(edits)
    }
}

/// The state of a webview websocket connection. This may be pending while the webview is booting.
/// If it is, we queue up edits until the webview is ready to receive them.
enum WebviewConnectionState {
    Pending {
        pending: VecDeque<MsgPair>,
    },
    Connected {
        edits_outgoing: std::sync::mpsc::Sender<MsgPair>,
        shutdown: TcpStream,
        token: Arc<()>,
    },
}

impl Default for WebviewConnectionState {
    fn default() -> Self {
        WebviewConnectionState::Pending {
            pending: VecDeque::new(),
        }
    }
}

impl WebviewConnectionState {
    /// Add a message to the active connection or queue and return a receiver that will be resolved
    /// when the webview has applied the edits.
    fn add_message(&mut self, edits: Vec<u8>) -> oneshot::Receiver<()> {
        let (response_sender, response_receiver) = oneshot::channel();
        let pair = MsgPair {
            edits,
            response: response_sender,
        };
        self.add_message_pair(pair);
        response_receiver
    }

    /// Add a message pair to the connection state. The receiver in the message pair will be resolved
    /// when the webview has applied the edits.
    fn add_message_pair(&mut self, pair: MsgPair) {
        match self {
            WebviewConnectionState::Pending { pending: queue } => {
                queue.push_back(pair);
            }
            WebviewConnectionState::Connected { edits_outgoing, .. } => {
                _ = edits_outgoing.send(pair);
            }
        }
    }
}

struct MsgPair {
    edits: Vec<u8>,
    response: oneshot::Sender<()>,
}

const KEY_SIZE: usize = 256;
type EncodedKey = [u8; KEY_SIZE];

/// Base64 encode the key to a string to be used in the websocket URL.
fn encode_key_string(key: &EncodedKey) -> String {
    base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE, key)
}

/// Create a secure key for the websocket connection.
/// Returns the key as a byte array and a hex-encoded string representation of the key.
fn create_secure_key() -> EncodedKey {
    // Helper function to assert that the RNG is a CryptoRng - make sure we use a secure RNG
    fn assert_crypto_random<R: rand::CryptoRng>(val: R) -> R {
        val
    }

    let mut secure_rng = assert_crypto_random(rand::rngs::StdRng::from_os_rng());
    let mut expected_key: EncodedKey = [0u8; KEY_SIZE];
    secure_rng.fill_bytes(&mut expected_key);
    expected_key
}

#[test]
fn test_key_encoding_length() {
    let mut rand = rand::rngs::StdRng::from_os_rng();
    for _ in 0..100 {
        let mut key: EncodedKey = [0u8; KEY_SIZE];
        rand.fill_bytes(&mut key);
        let encoded = encode_key_string(&key);
        // The encoded key length should be the same regardless of the value of the key
        assert_eq!(encoded.len(), 344);
    }
}

// Take an Arc<Notify> and create a future that waits for the notify to be triggered.
fn owned_notify_future(notify: Arc<Notify>) -> Pin<Box<dyn Future<Output = ()>>> {
    let mut notify_owned = Box::pin(async move {
        let notified = notify.notified();

        // The future should be after this statement once it is polled bellow
        tokio::task::yield_now().await;
        notified.await;
    });

    // Start tracking notify before the output future is polled
    _ = (&mut notify_owned).now_or_never();
    notify_owned
}

#[cfg(test)]
mod diag_tests {
    use super::*;

    #[test]
    fn ring_buffer_is_bounded_and_preserves_sticky_pending_state() {
        let store = DiagStore::new();
        let edit_seq = store.mark_edit_sent(1, 4096);
        assert_eq!(edit_seq, 1);

        // Push far more healthy events than DIAG_RING_CAPACITY.
        for i in 0..(DIAG_RING_CAPACITY * 10) as u64 {
            store.record_event("event_rx", i, 0, true, None);
        }

        let inner = store.inner.lock().unwrap();
        assert_eq!(inner.ring.len(), DIAG_RING_CAPACITY);
        assert_eq!(inner.sticky.pending_edit_seq, Some(1));
        assert_eq!(inner.sticky.pending_edit_bytes, 4096);
    }

    #[test]
    fn connected_socket_without_ack_triggers_one_shot_watchdog_when_foreground() {
        let store = DiagStore::new();
        let _ = store.mark_edit_sent(1, 128);
        std::thread::sleep(std::time::Duration::from_millis(20));

        let alert = store.check_stuck_ack(10);
        assert!(alert.is_some());
        let text = alert.unwrap();
        assert!(text.contains("reason=stuck_ack_watchdog"));
        assert!(text.contains("pend_seq=1"));

        // Second check for the same pending edit must not spam (one-shot).
        assert!(store.check_stuck_ack(10).is_none());
    }

    #[test]
    fn background_mode_suppresses_stuck_ack_alert_and_resume_resolves_cleanly() {
        let store = DiagStore::new();
        {
            let mut inner = store.inner.lock().unwrap();
            inner.sticky.foreground = false;
        }
        let _ = store.mark_edit_sent(1, 256);
        std::thread::sleep(std::time::Duration::from_millis(20));

        // Expected suspension during background must not raise a stuck-ack alert.
        assert!(store.check_stuck_ack(10).is_none());

        // Resume + delayed ack clears sticky state cleanly.
        {
            let mut inner = store.inner.lock().unwrap();
            inner.sticky.foreground = true;
        }
        store.mark_edit_ack(1);
        let inner = store.inner.lock().unwrap();
        assert_eq!(inner.sticky.pending_edit_seq, None);
        assert_eq!(inner.sticky.last_ack_seq, 1);
        assert!(inner.sticky.last_ack_age_ms >= 10);
    }

    #[test]
    fn disconnect_clears_pending_edit_and_records_ws_state() {
        let store = DiagStore::new();
        let _ = store.mark_edit_sent(2, 512);
        store.mark_edit_dropped(2, "ws_err_close");

        let inner = store.inner.lock().unwrap();
        assert_eq!(inner.sticky.pending_edit_seq, None);
        assert_eq!(inner.sticky.ws_state, 3);
    }

    #[test]
    fn unacked_oneshot_keeps_poll_pending_until_ack_or_sender_drop() {
        use std::task::{Context, Poll};
        let (tx, mut rx) = oneshot::channel::<()>();
        let waker = futures_util::task::noop_waker();
        let mut cx = Context::from_waker(&waker);

        // Live WebSocket with no JS ack (e.g. run_from_bytes threw before markEditsFinished):
        // pending future stays Pending indefinitely.
        assert_eq!(rx.poll_unpin(&mut cx).map(|_| ()), Poll::Pending);

        // Once sender is dropped (disconnect / error close), wait unblocks to Ready(()).
        drop(tx);
        assert_eq!(rx.poll_unpin(&mut cx).map(|_| ()), Poll::Ready(()));
    }
}
