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

#[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
#[link(name = "log")]
extern "C" {
    fn __android_log_write(
        priority: std::ffi::c_int,
        tag: *const std::ffi::c_char,
        text: *const std::ffi::c_char,
    ) -> std::ffi::c_int;
}

#[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
pub(crate) use diag::{host_diag, PollScope};

#[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
pub(crate) fn window_id_tag(id: tao::window::WindowId) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish() & 0xffff_ffff
}

#[cfg(feature = "lifecycle-diagnostics")]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
mod diag {
    use super::*;

    pub(crate) const DIAG_RING_CAPACITY: usize = 128;
    pub(crate) const DIAG_FAILURE_RING_CAPACITY: usize = 16;
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) const DIAG_STUCK_ACK_MS: u64 = 5_000;
    pub(crate) const DIAG_HEALTHY_RATE_MASK: u64 = 63; // Sample every 64th repetitive event per bucket.

    // Edit diagnostic lifecycle stages (monotonic; Applied=6 is reserved for Phase 2 wire confirmation).
    pub(crate) const EDIT_STAGE_NONE: u8 = 0;
    pub(crate) const EDIT_STAGE_QUEUED: u8 = 1;
    pub(crate) const EDIT_STAGE_WRITTEN: u8 = 2;
    pub(crate) const EDIT_STAGE_ACKED: u8 = 3;
    pub(crate) const EDIT_STAGE_DROPPED: u8 = 4;
    pub(crate) const EDIT_STAGE_CANCELED: u8 = 5;

    // Independent per-kind sampling buckets so noisy events never starve other kinds.
    pub(crate) const BUCKET_EVENT_RX: usize = 0;
    pub(crate) const BUCKET_POLL_REQ_START: usize = 1;
    pub(crate) const BUCKET_POLL_REQ_OK: usize = 2;
    pub(crate) const BUCKET_POLL_DISPATCH: usize = 3;
    pub(crate) const BUCKET_POLL_ENTER: usize = 4;
    pub(crate) const BUCKET_POLL_WAIT_PENDING: usize = 5;
    pub(crate) const BUCKET_POLL_RENDER_DONE: usize = 6;
    pub(crate) const BUCKET_WORK_ENTER: usize = 7;
    pub(crate) const BUCKET_WORK_EXIT: usize = 8;
    pub(crate) const BUCKET_RENDER_ENTER: usize = 9;
    pub(crate) const BUCKET_WS_ACK: usize = 10;
    pub(crate) const BUCKET_COUNT: usize = 11;

    #[derive(Clone, Copy, Debug)]
    pub(crate) struct DiagEntry {
        pub(crate) seq: u64,
        pub(crate) mono_ms: u64,
        pub(crate) gen: u64,
        pub(crate) kind: &'static str,
        pub(crate) a: u64,
        pub(crate) b: u64,
    }

    #[derive(Clone, Debug, Default)]
    pub(crate) struct DiagCounters {
        pub(crate) edits_queued: u64,
        pub(crate) edits_written: u64,
        pub(crate) edits_acked: u64,
        pub(crate) edits_dropped: u64,
        pub(crate) edits_canceled: u64,
        pub(crate) stale_completions: u64,
        pub(crate) doc_resets: u64,
        pub(crate) doc_begins: u64,
        pub(crate) ws_connects: u64,
        pub(crate) ws_closes: u64,
        pub(crate) ws_err_closes: u64,
        pub(crate) poll_req_start: u64,
        pub(crate) poll_req_ok: u64,
        pub(crate) poll_proxy_err: u64,
        pub(crate) poll_dispatch: u64,
        pub(crate) poll_enter: u64,
        pub(crate) poll_exit: u64,
        pub(crate) poll_wait_pending: u64,
        pub(crate) poll_render_done: u64,
        pub(crate) poll_obsolete_window: u64,
        pub(crate) event_rx: u64,
        pub(crate) event_drop_stale: u64,
        pub(crate) event_parse_err: u64,
        pub(crate) ipc_rx: u64,
        pub(crate) ipc_drop_stale: u64,
    }

    #[derive(Clone, Debug, Default)]
    pub(crate) struct DiagSticky {
        pub(crate) doc_seq: u64,
        pub(crate) doc_ready: bool,
        pub(crate) active_conn_seq: u64,
        pub(crate) pending_edit_seq: Option<u64>,
        pub(crate) pending_edit_stage: u8,
        pub(crate) pending_edit_since_ms: u64,
        pub(crate) pending_edit_written_ms: u64,
        pub(crate) pending_edit_bytes: u64,
        pub(crate) pending_edit_doc_seq: u64,
        pub(crate) pending_edit_conn_seq: u64,
        pub(crate) last_ack_seq: u64,
        pub(crate) last_ack_ms: u64,
        pub(crate) last_ack_latency_ms: u64,
        pub(crate) last_poll_window: u64,
        pub(crate) last_poll_enter_ms: u64,
        pub(crate) last_poll_exit_ms: u64,
        pub(crate) poll_in_flight: bool,
        pub(crate) work_enter_ms: u64,
        pub(crate) work_exit_ms: u64,
        pub(crate) render_enter_ms: u64,
        pub(crate) render_exit_ms: u64,
        pub(crate) last_poll_blocked_seq: u64,
        pub(crate) last_poll_blocked_since_ms: u64,
        pub(crate) last_poll_block_reason: u8, // 0=none, 1=doc_not_ready, 2=edits_pending
        pub(crate) ws_state: u8,               // 0=none, 1=connected, 2=closed, 3=err_closed
        pub(crate) foreground: bool,
        #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
        pub(crate) watchdog_alerted_seq: u64,
        pub(crate) next_edit_seq: u64,
        pub(crate) next_conn_seq: u64,
    }

    pub(crate) struct DiagInner {
        pub(crate) next_seq: u64,
        pub(crate) bucket_counts: [u64; BUCKET_COUNT],
        pub(crate) counters: DiagCounters,
        pub(crate) ring: VecDeque<DiagEntry>,
        pub(crate) failures: VecDeque<DiagEntry>,
        pub(crate) sticky: DiagSticky,
    }

    pub(crate) struct DiagStore {
        pub(crate) inner: Mutex<DiagInner>,
        pub(crate) condvar: std::sync::Condvar,
        pub(crate) start: std::time::Instant,
    }

    impl DiagStore {
        pub(crate) fn new() -> Self {
            Self {
                inner: Mutex::new(DiagInner {
                    next_seq: 0,
                    bucket_counts: [0; BUCKET_COUNT],
                    counters: DiagCounters::default(),
                    ring: VecDeque::with_capacity(DIAG_RING_CAPACITY),
                    failures: VecDeque::with_capacity(DIAG_FAILURE_RING_CAPACITY),
                    sticky: DiagSticky {
                        foreground: true,
                        ..DiagSticky::default()
                    },
                }),
                condvar: std::sync::Condvar::new(),
                start: std::time::Instant::now(),
            }
        }

        pub(crate) fn now_ms(&self) -> u64 {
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

        pub(crate) fn write_log(line: &str) {
            #[cfg(target_os = "android")]
            if let Ok(cmsg) = std::ffi::CString::new(line) {
                unsafe {
                    __android_log_write(4, c"R7DiagHost".as_ptr(), cmsg.as_ptr());
                }
            }
            #[cfg(not(target_os = "android"))]
            let _ = line;
        }

        fn push_entry(
            inner: &mut DiagInner,
            mono_ms: u64,
            kind: &'static str,
            a: u64,
            b: u64,
        ) -> DiagEntry {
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

        fn push_failure(
            inner: &mut DiagInner,
            mono_ms: u64,
            kind: &'static str,
            a: u64,
            b: u64,
        ) -> DiagEntry {
            let entry = Self::push_entry(inner, mono_ms, kind, a, b);
            if inner.failures.len() == DIAG_FAILURE_RING_CAPACITY {
                inner.failures.pop_front();
            }
            inner.failures.push_back(entry);
            entry
        }

        pub(crate) fn format_summary(inner: &DiagInner, now_ms: u64, reason: &str) -> String {
            let s = &inner.sticky;
            let c = &inner.counters;
            let pending_seq = s.pending_edit_seq.unwrap_or(0);
            let pending_age = s
                .pending_edit_seq
                .map(|_| now_ms.saturating_sub(s.pending_edit_since_ms))
                .unwrap_or(0);
            let since_last_ack = if s.last_ack_seq > 0 {
                now_ms.saturating_sub(s.last_ack_ms)
            } else {
                0
            };
            let poll_blk_age = if s.last_poll_block_reason != 0 {
                now_ms.saturating_sub(s.last_poll_blocked_since_ms)
            } else {
                0
            };

            let mut out = format!(
                "kind=diag_summary reason={reason} now_ms={now_ms} doc_seq={doc} doc_ready={dready} conn_seq={conn} ws={ws} fg={fg} pend_seq={pseq} pend_stage={pst} pend_doc={pdoc} pend_conn={pconn} pend_age_ms={page} pend_bytes={pbytes} last_ack={lack} last_ack_lat_ms={lalat} since_last_ack_ms={slack} poll_wv={pwv} poll_in_flight={pif} poll_enter_ms={pe} poll_exit_ms={px} work_enter_ms={we} work_exit_ms={wx} render_enter_ms={re} render_exit_ms={rx} poll_blk_seq={pbs} poll_blk_reason={pbr} poll_blk_age_ms={pba}",
                doc = s.doc_seq,
                dready = u8::from(s.doc_ready),
                conn = s.active_conn_seq,
                ws = s.ws_state,
                fg = u8::from(s.foreground),
                pseq = pending_seq,
                pst = s.pending_edit_stage,
                pdoc = s.pending_edit_doc_seq,
                pconn = s.pending_edit_conn_seq,
                page = pending_age,
                pbytes = s.pending_edit_bytes,
                lack = s.last_ack_seq,
                lalat = s.last_ack_latency_ms,
                slack = since_last_ack,
                pwv = s.last_poll_window,
                pif = u8::from(s.poll_in_flight),
                pe = s.last_poll_enter_ms,
                px = s.last_poll_exit_ms,
                we = s.work_enter_ms,
                wx = s.work_exit_ms,
                re = s.render_enter_ms,
                rx = s.render_exit_ms,
                pbs = s.last_poll_blocked_seq,
                pbr = s.last_poll_block_reason,
                pba = poll_blk_age,
            );
            out.push_str(&format!(
                "\ncounters eq={eq} ew={ew} ea={ea} ed={ed} ec={ec} stale={stale} doc_r={dr} doc_b={db} ws_c={wc} ws_cl={wcl} ws_e={we} pr_s={prs} pr_ok={pro} pr_e={pre} pd={pd} pe={pe} px={px} pw={pw} prd={prd} pob={pob} ev={ev} ev_st={evs} ev_pe={evp} ipc={ipc} ipc_st={ipcs}",
                eq = c.edits_queued,
                ew = c.edits_written,
                ea = c.edits_acked,
                ed = c.edits_dropped,
                ec = c.edits_canceled,
                stale = c.stale_completions,
                dr = c.doc_resets,
                db = c.doc_begins,
                wc = c.ws_connects,
                wcl = c.ws_closes,
                we = c.ws_err_closes,
                prs = c.poll_req_start,
                pro = c.poll_req_ok,
                pre = c.poll_proxy_err,
                pd = c.poll_dispatch,
                pe = c.poll_enter,
                px = c.poll_exit,
                pw = c.poll_wait_pending,
                prd = c.poll_render_done,
                pob = c.poll_obsolete_window,
                ev = c.event_rx,
                evs = c.event_drop_stale,
                evp = c.event_parse_err,
                ipc = c.ipc_rx,
                ipcs = c.ipc_drop_stale,
            ));

            #[cfg(target_os = "android")]
            {
                let lock = crate::android_sync_lock::diag::snapshot();
                out.push_str(&format!(
                    "\nlock held={held} tag={tag} waiters={waiters} enter_ms={em} acq_ms={am} rel_ms={rm} wait_us={wu} max_wait_us={mwu} hold_us={hu} max_hold_us={mhu}",
                    held = u8::from(lock.held),
                    tag = lock.holder_tag,
                    waiters = lock.waiters,
                    em = lock.last_wait_enter_ms,
                    am = lock.last_acquired_ms,
                    rm = lock.last_released_ms,
                    wu = lock.last_wait_us,
                    mwu = lock.max_wait_us,
                    hu = lock.last_hold_us,
                    mhu = lock.max_hold_us,
                ));
                let tao = tao::platform::android::diag_snapshot();
                out.push_str(&format!(
                    "\ntao send_s={ss} send_ok={so} send_err={se} wake={wk} q={q} os_code={oc} os_ms={om} turns={t} drained={d} drain_ms={dm} cb_t={ct} iq_t={it} to_t={tt} wk_t={wt} mode={m}",
                    ss = tao.send_started,
                    so = tao.send_ok,
                    se = tao.send_err,
                    wk = tao.wake_called,
                    q = tao.queue_depth,
                    oc = tao.last_os_poll_code,
                    om = tao.last_os_poll_ms,
                    t = tao.poll_turns,
                    d = tao.user_events_drained,
                    dm = tao.last_user_dispatch_ms,
                    ct = tao.callback_pipe_turns,
                    it = tao.input_queue_turns,
                    tt = tao.timeout_turns,
                    wt = tao.wake_turns,
                    m = tao.last_poll_mode,
                ));
            }

            out
        }

        pub(crate) fn record_event(
            &self,
            kind: &'static str,
            a: u64,
            b: u64,
            emit_always: bool,
            is_failure: bool,
            rate_bucket: Option<usize>,
        ) {
            let now_ms = self.now_ms();
            let line = {
                let Ok(mut inner) = self.inner.lock() else {
                    return;
                };
                match kind {
                    "event_rx" => inner.counters.event_rx = inner.counters.event_rx.saturating_add(1),
                    "event_drop_stale" => {
                        inner.counters.event_drop_stale =
                            inner.counters.event_drop_stale.saturating_add(1);
                    }
                    "event_parse_err" => {
                        inner.counters.event_parse_err =
                            inner.counters.event_parse_err.saturating_add(1);
                    }
                    "ipc_rx" => inner.counters.ipc_rx = inner.counters.ipc_rx.saturating_add(1),
                    "ipc_drop_stale" => {
                        inner.counters.ipc_drop_stale =
                            inner.counters.ipc_drop_stale.saturating_add(1);
                    }
                    "poll_req_start" => {
                        inner.counters.poll_req_start =
                            inner.counters.poll_req_start.saturating_add(1);
                    }
                    "poll_req_ok" => {
                        inner.counters.poll_req_ok = inner.counters.poll_req_ok.saturating_add(1);
                    }
                    "poll_proxy_err" => {
                        inner.counters.poll_proxy_err =
                            inner.counters.poll_proxy_err.saturating_add(1);
                    }
                    "poll_dispatch" => {
                        inner.counters.poll_dispatch =
                            inner.counters.poll_dispatch.saturating_add(1);
                    }
                    "poll_obsolete_window" => {
                        inner.counters.poll_obsolete_window =
                            inner.counters.poll_obsolete_window.saturating_add(1);
                    }
                    "poll_wait_pending" => {
                        inner.counters.poll_wait_pending =
                            inner.counters.poll_wait_pending.saturating_add(1);
                    }
                    "poll_render_done" => {
                        inner.counters.poll_render_done =
                            inner.counters.poll_render_done.saturating_add(1);
                        inner.sticky.render_exit_ms = now_ms;
                    }
                    "work_enter" => inner.sticky.work_enter_ms = now_ms,
                    "work_exit" => inner.sticky.work_exit_ms = now_ms,
                    "render_enter" => inner.sticky.render_enter_ms = now_ms,
                    _ => {}
                }
                let should_emit = if emit_always || is_failure {
                    true
                } else if let Some(bucket) = rate_bucket {
                    let c = inner.bucket_counts[bucket];
                    inner.bucket_counts[bucket] = c.saturating_add(1);
                    c & DIAG_HEALTHY_RATE_MASK == 0
                } else {
                    true
                };
                if should_emit {
                    let entry = if is_failure {
                        Self::push_failure(&mut inner, now_ms, kind, a, b)
                    } else {
                        Self::push_entry(&mut inner, now_ms, kind, a, b)
                    };
                    Some(format!(
                        "seq={} ms={} gen={} kind={} a={} b={} doc={}",
                        entry.seq,
                        entry.mono_ms,
                        entry.gen,
                        entry.kind,
                        entry.a,
                        entry.b,
                        inner.sticky.doc_seq
                    ))
                } else {
                    None
                }
            };
            if let Some(l) = line {
                Self::write_log(&l);
            }
        }

        pub(crate) fn next_conn_seq(&self) -> u64 {
            let Ok(mut inner) = self.inner.lock() else {
                return 0;
            };
            inner.sticky.next_conn_seq = inner.sticky.next_conn_seq.saturating_add(1);
            inner.sticky.next_conn_seq
        }

        pub(crate) fn mark_ws_connected(&self, webview_id: u32, conn_seq: u64) {
            let now_ms = self.now_ms();
            let line = {
                let Ok(mut inner) = self.inner.lock() else {
                    return;
                };
                inner.counters.ws_connects = inner.counters.ws_connects.saturating_add(1);
                if conn_seq >= inner.sticky.active_conn_seq {
                    inner.sticky.active_conn_seq = conn_seq;
                    inner.sticky.ws_state = 1;
                }
                let entry = Self::push_entry(
                    &mut inner,
                    now_ms,
                    "ws_connected",
                    u64::from(webview_id),
                    conn_seq,
                );
                format!(
                    "seq={} ms={} gen={} kind=ws_connected wv={} conn={} doc={}",
                    entry.seq, entry.mono_ms, entry.gen, webview_id, conn_seq, inner.sticky.doc_seq
                )
            };
            Self::write_log(&line);
        }

        /// Allocate and record an edit BEFORE publishing to the worker queue so a fast
        /// worker ACK or drop can never race ahead of queue registration.
        pub(crate) fn mark_edit_queued(&self, webview_id: u32, doc_seq: u64, bytes: u64) -> u64 {
            let now_ms = self.now_ms();
            let (edit_seq, line) = {
                let Ok(mut inner) = self.inner.lock() else {
                    return 0;
                };
                inner.sticky.next_edit_seq = inner.sticky.next_edit_seq.saturating_add(1);
                let seq = inner.sticky.next_edit_seq;
                inner.counters.edits_queued = inner.counters.edits_queued.saturating_add(1);
                inner.sticky.pending_edit_seq = Some(seq);
                inner.sticky.pending_edit_stage = EDIT_STAGE_QUEUED;
                inner.sticky.pending_edit_since_ms = now_ms;
                inner.sticky.pending_edit_written_ms = 0;
                inner.sticky.pending_edit_bytes = bytes;
                inner.sticky.pending_edit_doc_seq = doc_seq;
                inner.sticky.pending_edit_conn_seq = 0;
                let entry = Self::push_entry(&mut inner, now_ms, "edits_queued", seq, bytes);
                let msg = format!(
                    "seq={} ms={} gen={} kind=edits_queued wv={} edit_seq={} bytes={} doc={}",
                    entry.seq, entry.mono_ms, entry.gen, webview_id, seq, bytes, doc_seq
                );
                (seq, msg)
            };
            self.condvar.notify_all();
            Self::write_log(&line);
            edit_seq
        }

        pub(crate) fn mark_edit_written(
            &self,
            webview_id: u32,
            edit_seq: u64,
            doc_seq: u64,
            conn_seq: u64,
        ) {
            let now_ms = self.now_ms();
            let line = {
                let Ok(mut inner) = self.inner.lock() else {
                    return;
                };
                inner.counters.edits_written = inner.counters.edits_written.saturating_add(1);
                if inner.sticky.pending_edit_seq == Some(edit_seq)
                    && inner.sticky.pending_edit_doc_seq == doc_seq
                    && inner.sticky.pending_edit_stage < EDIT_STAGE_WRITTEN
                {
                    inner.sticky.pending_edit_stage = EDIT_STAGE_WRITTEN;
                    inner.sticky.pending_edit_written_ms = now_ms;
                    inner.sticky.pending_edit_conn_seq = conn_seq;
                    None
                } else {
                    inner.counters.stale_completions =
                        inner.counters.stale_completions.saturating_add(1);
                    let entry =
                        Self::push_failure(&mut inner, now_ms, "stale_write", edit_seq, conn_seq);
                    Some(format!(
                        "seq={} ms={} gen={} kind=stale_write wv={} edit_seq={} conn={} doc={}",
                        entry.seq, entry.mono_ms, entry.gen, webview_id, edit_seq, conn_seq, doc_seq
                    ))
                }
            };
            if let Some(l) = line {
                Self::write_log(&l);
            }
        }

        pub(crate) fn mark_edit_ack(
            &self,
            webview_id: u32,
            edit_seq: u64,
            doc_seq: u64,
            conn_seq: u64,
        ) {
            let now_ms = self.now_ms();
            let line = {
                let Ok(mut inner) = self.inner.lock() else {
                    return;
                };
                let matches_pending = inner.sticky.pending_edit_seq == Some(edit_seq)
                    && inner.sticky.pending_edit_doc_seq == doc_seq;
                if !matches_pending {
                    inner.counters.stale_completions =
                        inner.counters.stale_completions.saturating_add(1);
                    let entry =
                        Self::push_failure(&mut inner, now_ms, "stale_ack", edit_seq, conn_seq);
                    Some(format!(
                        "seq={} ms={} gen={} kind=stale_ack wv={} edit_seq={} conn={} doc={} pend={}",
                        entry.seq,
                        entry.mono_ms,
                        entry.gen,
                        webview_id,
                        edit_seq,
                        conn_seq,
                        doc_seq,
                        inner.sticky.pending_edit_seq.unwrap_or(0)
                    ))
                } else {
                    let latency_ms = now_ms.saturating_sub(inner.sticky.pending_edit_since_ms);
                    inner.counters.edits_acked = inner.counters.edits_acked.saturating_add(1);
                    inner.sticky.pending_edit_seq = None;
                    inner.sticky.pending_edit_stage = EDIT_STAGE_ACKED;
                    inner.sticky.pending_edit_conn_seq = conn_seq;
                    inner.sticky.last_ack_seq = edit_seq;
                    inner.sticky.last_ack_ms = now_ms;
                    inner.sticky.last_ack_latency_ms = latency_ms;
                    if inner.sticky.last_poll_block_reason == 2 {
                        inner.sticky.last_poll_block_reason = 0;
                        inner.sticky.last_poll_blocked_seq = 0;
                        inner.sticky.last_poll_blocked_since_ms = 0;
                    }
                    let c = inner.bucket_counts[BUCKET_WS_ACK];
                    inner.bucket_counts[BUCKET_WS_ACK] = c.saturating_add(1);
                    if c & DIAG_HEALTHY_RATE_MASK == 0 || latency_ms >= 500 {
                        let entry =
                            Self::push_entry(&mut inner, now_ms, "ws_ack", edit_seq, latency_ms);
                        Some(format!(
                            "seq={} ms={} gen={} kind=ws_ack wv={} edit_seq={} lat_ms={} conn={} doc={}",
                            entry.seq,
                            entry.mono_ms,
                            entry.gen,
                            webview_id,
                            edit_seq,
                            latency_ms,
                            conn_seq,
                            doc_seq
                        ))
                    } else {
                        None
                    }
                }
            };
            self.condvar.notify_all();
            if let Some(l) = line {
                Self::write_log(&l);
            }
        }

        pub(crate) fn mark_edit_dropped(
            &self,
            webview_id: u32,
            edit_seq: u64,
            doc_seq: u64,
            conn_seq: u64,
            reason: &'static str,
        ) {
            let now_ms = self.now_ms();
            let (line, summary) = {
                let Ok(mut inner) = self.inner.lock() else {
                    return;
                };
                let is_active_conn = conn_seq == 0 || conn_seq >= inner.sticky.active_conn_seq;
                let matches_pending = edit_seq != 0
                    && inner.sticky.pending_edit_seq == Some(edit_seq)
                    && inner.sticky.pending_edit_doc_seq == doc_seq;
                if reason == "ws_err_close" || reason == "ws_send_err" {
                    inner.counters.ws_err_closes = inner.counters.ws_err_closes.saturating_add(1);
                } else if reason == "ws_close" {
                    inner.counters.ws_closes = inner.counters.ws_closes.saturating_add(1);
                }

                if !is_active_conn && !matches_pending {
                    inner.counters.stale_completions =
                        inner.counters.stale_completions.saturating_add(1);
                    let entry =
                        Self::push_failure(&mut inner, now_ms, "stale_drop", edit_seq, conn_seq);
                    let line = format!(
                        "seq={} ms={} gen={} kind=stale_drop reason={} wv={} edit_seq={} conn={} active_conn={}",
                        entry.seq,
                        entry.mono_ms,
                        entry.gen,
                        reason,
                        webview_id,
                        edit_seq,
                        conn_seq,
                        inner.sticky.active_conn_seq
                    );
                    (line, None)
                } else {
                    let summary = Self::format_summary(&inner, now_ms, reason);
                    if matches_pending {
                        inner.counters.edits_dropped =
                            inner.counters.edits_dropped.saturating_add(1);
                        inner.sticky.pending_edit_seq = None;
                        inner.sticky.pending_edit_stage = EDIT_STAGE_DROPPED;
                        if inner.sticky.last_poll_block_reason == 2 {
                            inner.sticky.last_poll_block_reason = 0;
                            inner.sticky.last_poll_blocked_seq = 0;
                            inner.sticky.last_poll_blocked_since_ms = 0;
                        }
                    }
                    if is_active_conn {
                        inner.sticky.ws_state =
                            if reason == "ws_err_close" || reason == "ws_send_err" {
                                3
                            } else {
                                2
                            };
                    }
                    let entry = Self::push_failure(&mut inner, now_ms, reason, edit_seq, conn_seq);
                    let line = format!(
                        "seq={} ms={} gen={} kind={} wv={} edit_seq={} conn={} doc={}",
                        entry.seq,
                        entry.mono_ms,
                        entry.gen,
                        reason,
                        webview_id,
                        edit_seq,
                        conn_seq,
                        doc_seq
                    );
                    (line, Some(summary))
                }
            };
            self.condvar.notify_all();
            Self::write_log(&line);
            if let Some(s) = summary {
                Self::write_log(&s);
            }
        }

        pub(crate) fn mark_doc_reset(&self, webview_id: u32, doc_seq: u64) {
            let now_ms = self.now_ms();
            let line = {
                let Ok(mut inner) = self.inner.lock() else {
                    return;
                };
                inner.counters.doc_resets = inner.counters.doc_resets.saturating_add(1);
                inner.sticky.doc_seq = doc_seq;
                inner.sticky.doc_ready = false;
                if inner.sticky.pending_edit_seq.is_some() {
                    inner.counters.edits_canceled = inner.counters.edits_canceled.saturating_add(1);
                    inner.sticky.pending_edit_seq = None;
                    inner.sticky.pending_edit_stage = EDIT_STAGE_CANCELED;
                }
                inner.sticky.last_poll_block_reason = 1;
                inner.sticky.last_poll_blocked_seq = 0;
                inner.sticky.last_poll_blocked_since_ms = now_ms;
                let entry =
                    Self::push_entry(&mut inner, now_ms, "doc_reset", u64::from(webview_id), doc_seq);
                format!(
                    "seq={} ms={} gen={} kind=doc_reset wv={} doc={}",
                    entry.seq, entry.mono_ms, entry.gen, webview_id, doc_seq
                )
            };
            self.condvar.notify_all();
            Self::write_log(&line);
        }

        pub(crate) fn mark_doc_begin(&self, webview_id: u32, doc_seq: u64) {
            let now_ms = self.now_ms();
            let line = {
                let Ok(mut inner) = self.inner.lock() else {
                    return;
                };
                inner.counters.doc_begins = inner.counters.doc_begins.saturating_add(1);
                inner.sticky.doc_seq = doc_seq;
                inner.sticky.doc_ready = true;
                if inner.sticky.last_poll_block_reason == 1 {
                    inner.sticky.last_poll_block_reason = 0;
                    inner.sticky.last_poll_blocked_seq = 0;
                    inner.sticky.last_poll_blocked_since_ms = 0;
                }
                let entry =
                    Self::push_entry(&mut inner, now_ms, "doc_begin", u64::from(webview_id), doc_seq);
                format!(
                    "seq={} ms={} gen={} kind=doc_begin wv={} doc={}",
                    entry.seq, entry.mono_ms, entry.gen, webview_id, doc_seq
                )
            };
            Self::write_log(&line);
        }

        pub(crate) fn mark_poll_blocked(&self, reason: u8, edit_seq: u64) {
            let now_ms = self.now_ms();
            let line = {
                let Ok(mut inner) = self.inner.lock() else {
                    return;
                };
                let pseq = if reason == 1 {
                    0
                } else if edit_seq != 0 {
                    edit_seq
                } else {
                    inner.sticky.pending_edit_seq.unwrap_or(0)
                };
                let changed = inner.sticky.last_poll_block_reason != reason
                    || inner.sticky.last_poll_blocked_seq != pseq;
                if changed {
                    inner.sticky.last_poll_block_reason = reason;
                    inner.sticky.last_poll_blocked_seq = pseq;
                    inner.sticky.last_poll_blocked_since_ms = now_ms;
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
                        entry.seq,
                        entry.mono_ms,
                        entry.gen,
                        kind,
                        pseq,
                        age_ms,
                        inner.sticky.doc_seq
                    ))
                } else {
                    None
                }
            };
            if let Some(l) = line {
                Self::write_log(&l);
            }
        }

        pub(crate) fn clear_poll_blocked(&self) {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            if inner.sticky.last_poll_block_reason != 0 || inner.sticky.last_poll_blocked_seq != 0 {
                inner.sticky.last_poll_block_reason = 0;
                inner.sticky.last_poll_blocked_seq = 0;
                inner.sticky.last_poll_blocked_since_ms = 0;
            }
        }

        pub(crate) fn mark_poll_enter(&self, window_tag: u64) {
            let now_ms = self.now_ms();
            let line = {
                let Ok(mut inner) = self.inner.lock() else {
                    return;
                };
                inner.counters.poll_enter = inner.counters.poll_enter.saturating_add(1);
                inner.sticky.last_poll_window = window_tag;
                inner.sticky.last_poll_enter_ms = now_ms;
                inner.sticky.poll_in_flight = true;
                let c = inner.bucket_counts[BUCKET_POLL_ENTER];
                inner.bucket_counts[BUCKET_POLL_ENTER] = c.saturating_add(1);
                if c & DIAG_HEALTHY_RATE_MASK == 0 {
                    let doc_seq = inner.sticky.doc_seq;
                    let entry = Self::push_entry(&mut inner, now_ms, "poll_enter", window_tag, doc_seq);
                    Some(format!(
                        "seq={} ms={} gen={} kind=poll_enter wv={} doc={}",
                        entry.seq, entry.mono_ms, entry.gen, entry.a, entry.b
                    ))
                } else {
                    None
                }
            };
            if let Some(l) = line {
                Self::write_log(&l);
            }
        }

        pub(crate) fn mark_poll_exit(&self) {
            let now_ms = self.now_ms();
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            inner.counters.poll_exit = inner.counters.poll_exit.saturating_add(1);
            inner.sticky.last_poll_exit_ms = now_ms;
            inner.sticky.poll_in_flight = false;
        }

        #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
        pub(crate) fn check_stuck_ack(&self, threshold_ms: u64) -> Option<String> {
            let now_ms = self.now_ms();
            let Ok(mut inner) = self.inner.lock() else {
                return None;
            };
            let pseq = inner.sticky.pending_edit_seq?;
            if !inner.sticky.foreground
                || inner.sticky.watchdog_alerted_seq == pseq
                || (inner.sticky.pending_edit_stage != EDIT_STAGE_QUEUED
                    && inner.sticky.pending_edit_stage != EDIT_STAGE_WRITTEN)
            {
                return None;
            }
            let age_ms = now_ms.saturating_sub(inner.sticky.pending_edit_since_ms);
            if age_ms < threshold_ms {
                return None;
            }
            inner.sticky.watchdog_alerted_seq = pseq;
            let _ = Self::push_failure(&mut inner, now_ms, "stuck_ack_watchdog", pseq, age_ms);
            Some(Self::format_summary(&inner, now_ms, "stuck_ack_watchdog"))
        }
    }

    pub(crate) struct PollScope;

    impl PollScope {
        pub(crate) fn enter(window_tag: u64) -> Self {
            diag_store().mark_poll_enter(window_tag);
            Self
        }
    }

    impl Drop for PollScope {
        fn drop(&mut self) {
            diag_store().mark_poll_exit();
        }
    }

    pub(crate) fn diag_store() -> &'static Arc<DiagStore> {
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
                                drop(wd.condvar.wait(guard));
                                continue;
                            }
                            drop(wd.condvar.wait_timeout(guard, timeout));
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
            "event_rx" => diag_store().record_event(
                "event_rx",
                a,
                b,
                false,
                false,
                Some(BUCKET_EVENT_RX),
            ),
            "event_drop_stale" => {
                diag_store().record_event("event_drop_stale", a, b, true, true, None);
            }
            "event_parse_err" => {
                diag_store().record_event("event_parse_err", a, b, true, true, None);
            }
            "ipc_rx" => diag_store().record_event("ipc_rx", a, b, true, false, None),
            "ipc_drop_stale" => {
                diag_store().record_event("ipc_drop_stale", a, b, true, true, None);
            }
            "init_remount" => diag_store().record_event("init_remount", a, b, true, false, None),
            "poll_req_start" => diag_store().record_event(
                "poll_req_start",
                a,
                b,
                false,
                false,
                Some(BUCKET_POLL_REQ_START),
            ),
            "poll_req_ok" => diag_store().record_event(
                "poll_req_ok",
                a,
                b,
                false,
                false,
                Some(BUCKET_POLL_REQ_OK),
            ),
            "poll_proxy_err" => {
                diag_store().record_event("poll_proxy_err", a, b, true, true, None);
            }
            "poll_dispatch" => diag_store().record_event(
                "poll_dispatch",
                a,
                b,
                false,
                false,
                Some(BUCKET_POLL_DISPATCH),
            ),
            "poll_obsolete_window" => {
                diag_store().record_event("poll_obsolete_window", a, b, true, true, None);
            }
            "poll_wait_pending" => diag_store().record_event(
                "poll_wait_pending",
                a,
                b,
                false,
                false,
                Some(BUCKET_POLL_WAIT_PENDING),
            ),
            "poll_render_done" => diag_store().record_event(
                "poll_render_done",
                a,
                b,
                false,
                false,
                Some(BUCKET_POLL_RENDER_DONE),
            ),
            "work_enter" => diag_store().record_event(
                "work_enter",
                a,
                b,
                false,
                false,
                Some(BUCKET_WORK_ENTER),
            ),
            "work_exit" => diag_store().record_event(
                "work_exit",
                a,
                b,
                false,
                false,
                Some(BUCKET_WORK_EXIT),
            ),
            "render_enter" => diag_store().record_event(
                "render_enter",
                a,
                b,
                false,
                false,
                Some(BUCKET_RENDER_ENTER),
            ),
            "runtime_lock_poisoned" => {
                diag_store().record_event("runtime_lock_poisoned", a, b, true, true, None);
            }
            _ => diag_store().record_event("other", a, b, true, false, None),
        }
    }

    pub(crate) fn format_dump(store: &DiagStore, reason: &str) -> String {
        let now_ms = store.now_ms();
        let Ok(inner) = store.inner.lock() else {
            return String::new();
        };
        let mut out = DiagStore::format_summary(&inner, now_ms, reason);
        out.push_str("\nfailures:\n");
        for e in &inner.failures {
            out.push_str(&format!(
                "seq={} ms={} gen={} kind={} a={} b={}\n",
                e.seq, e.mono_ms, e.gen, e.kind, e.a, e.b
            ));
        }
        out.push_str("ring:\n");
        for e in &inner.ring {
            out.push_str(&format!(
                "seq={} ms={} gen={} kind={} a={} b={}\n",
                e.seq, e.mono_ms, e.gen, e.kind, e.a, e.b
            ));
        }
        out
    }
}

#[cfg(feature = "lifecycle-diagnostics")]
#[no_mangle]
pub extern "C" fn dioxus_desktop_set_host_foreground(fg: u8) {
    let store = diag::diag_store();
    if let Ok(mut inner) = store.inner.lock() {
        inner.sticky.foreground = fg != 0;
    }
    store.condvar.notify_all();
}

#[cfg(feature = "lifecycle-diagnostics")]
#[no_mangle]
pub extern "C" fn dioxus_desktop_dump_host_diag(buf: *mut u8, cap: usize) -> usize {
    if buf.is_null() || cap == 0 {
        return 0;
    }
    let text = diag::format_dump(diag::diag_store(), "dumpsys");
    let bytes = text.as_bytes();
    let n = if bytes.len() <= cap {
        bytes.len()
    } else {
        // Truncate cleanly at a line boundary when bounded by the caller buffer.
        bytes[..cap]
            .iter()
            .rposition(|&b| b == b'\n')
            .map(|i| i + 1)
            .unwrap_or(cap)
    };
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, n);
    }
    n
}

    // Always compiled on Android (independent of lifecycle-diagnostics) so F02 timeout
    // clock only runs while the Activity is genuinely visible in the foreground.
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    const EDIT_HEADER_BYTES: usize = 24;
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    const EDIT_ACK_BYTES: usize = 25;
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    const HANDSHAKE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    const MAX_CONCURRENT_HANDSHAKES: usize = 8;
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    const EDIT_ACK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    const MAX_RECOVERY_ATTEMPTS: u32 = 2;

    static EDITS_FOREGROUND: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(true);
    static EDITS_RESUME_EPOCH_MS: std::sync::atomic::AtomicU64 =
        std::sync::atomic::AtomicU64::new(0);
    static EDITS_CLOCK_START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

    // Independent foreground timeout wakeup (works with lifecycle-diagnostics disabled).
    // Parks completely idle when no edit or recovery deadline is armed (zero polling loop).
    #[derive(Clone)]
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    struct AckTimerArm {
        token: u64,
        sent_ms: u64,
        waker: std::task::Waker,
    }

    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    struct AckTimerState {
        armed: Option<AckTimerArm>,
        next_token: u64,
    }

    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    struct AckTimer {
        state: Mutex<AckTimerState>,
        cv: std::sync::Condvar,
    }

    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    impl AckTimer {
        fn new() -> Arc<Self> {
            Self::with_timeout(EDIT_ACK_TIMEOUT)
        }

        fn with_timeout(timeout: std::time::Duration) -> Arc<Self> {
            let timer = Arc::new(Self {
                state: Mutex::new(AckTimerState {
                    armed: None,
                    next_token: 0,
                }),
                cv: std::sync::Condvar::new(),
            });
            let worker = timer.clone();
            let _ = std::thread::Builder::new()
                .name("dx-edit-timeout".into())
                .spawn(move || {
                    let timeout_ms = timeout.as_millis() as u64;
                    loop {
                        let arm = {
                            let guard = match worker.state.lock() {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                            match guard.armed.clone() {
                                Some(a) => a,
                                None => {
                                    drop(worker.cv.wait(guard));
                                    continue;
                                }
                            }
                        };
                        if !is_edits_foreground() {
                            // Park until foreground resume notifies cv; never fire while hidden.
                            if let Ok(guard) = worker.state.lock() {
                                if guard.armed.as_ref().is_some_and(|a| a.token == arm.token) {
                                    drop(worker.cv.wait(guard));
                                }
                            }
                            continue;
                        }
                        let age = visible_age_ms(arm.sent_ms, edits_now_ms());
                        if age >= timeout_ms {
                            let should_wake = if let Ok(mut guard) = worker.state.lock() {
                                if guard.armed.as_ref().is_some_and(|a| a.token == arm.token) {
                                    guard.armed = None;
                                    true
                                } else {
                                    false
                                }
                            } else {
                                false
                            };
                            if should_wake {
                                arm.waker.wake_by_ref();
                            }
                            continue;
                        }
                        let remaining = std::time::Duration::from_millis(timeout_ms - age);
                        if let Ok(guard) = worker.state.lock() {
                            if guard.armed.as_ref().is_some_and(|a| a.token == arm.token) {
                                drop(worker.cv.wait_timeout(guard, remaining));
                            }
                        }
                    }
                });
            timer
        }

        fn arm(&self, sent_ms: u64, waker: std::task::Waker) -> u64 {
            let token = if let Ok(mut guard) = self.state.lock() {
                guard.next_token = guard.next_token.saturating_add(1);
                let token = guard.next_token;
                guard.armed = Some(AckTimerArm {
                    token,
                    sent_ms,
                    waker,
                });
                token
            } else {
                0
            };
            self.cv.notify_all();
            token
        }

        fn disarm(&self) {
            if let Ok(mut guard) = self.state.lock() {
                guard.armed = None;
            }
            self.cv.notify_all();
        }

        fn notify_foreground_change(&self) {
            self.cv.notify_all();
        }
    }

    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    fn ack_timer() -> &'static Arc<AckTimer> {
        static TIMER: std::sync::OnceLock<Arc<AckTimer>> = std::sync::OnceLock::new();
        TIMER.get_or_init(AckTimer::new)
    }

    #[inline]
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) fn edits_now_ms() -> u64 {
        EDITS_CLOCK_START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_millis() as u64
    }

    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) fn is_edits_foreground() -> bool {
        EDITS_FOREGROUND.load(std::sync::atomic::Ordering::Acquire)
    }

    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) fn set_edits_foreground_flag(foreground: bool) {
        let prev = EDITS_FOREGROUND.swap(foreground, std::sync::atomic::Ordering::AcqRel);
        if foreground && !prev {
            // Grant a fresh visible grace period upon resume so legitimate delayed ACKs
            // from background rAF suspension do not immediately trigger recovery.
            EDITS_RESUME_EPOCH_MS.store(edits_now_ms(), std::sync::atomic::Ordering::Release);
            ack_timer().notify_foreground_change();
        }
    }

    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) fn visible_age_ms(sent_ms: u64, now_ms: u64) -> u64 {
        if !is_edits_foreground() {
            return 0;
        }
        let resume_ms = EDITS_RESUME_EPOCH_MS.load(std::sync::atomic::Ordering::Acquire);
        let effective_start = sent_ms.max(resume_ms);
        now_ms.saturating_sub(effective_start)
    }

    #[no_mangle]
    pub extern "C" fn dioxus_desktop_set_edits_foreground(fg: u8) {
        set_edits_foreground_flag(fg != 0);
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) enum AckStatus {
        Applied = 1,
        ConvFailed = 2,
        ApplyFailed = 3,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) struct AckFrame {
        pub(crate) doc_seq: u64,
        pub(crate) conn_seq: u64,
        pub(crate) edit_seq: u64,
        pub(crate) status: AckStatus,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) enum EditFailure {
        Canceled,
        Disconnected,
        ConvFailed,
        ApplyFailed,
        InvalidAck,
        Timeout,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) enum EditDeliveryOutcome {
        Applied,
        Failed(EditFailure),
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) enum EditFlushPoll {
        Ready,
        Pending,
        DocNotReady,
        Failed(EditFailure),
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) enum RecoveryState {
        Healthy,
        Invalidated,
        Recovering,
        Exhausted,
    }

    #[derive(Clone, Copy, Debug)]
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) struct RecoveryController {
        state: RecoveryState,
        attempts: u32,
        max_attempts: u32,
    }

    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    impl RecoveryController {
        pub(crate) fn new(max_attempts: u32) -> Self {
            Self {
                state: RecoveryState::Healthy,
                attempts: 0,
                max_attempts,
            }
        }

        pub(crate) fn state(&self) -> RecoveryState {
            self.state
        }

        pub(crate) fn attempts(&self) -> u32 {
            self.attempts
        }

        pub(crate) fn can_send_incremental(&self) -> bool {
            self.state == RecoveryState::Healthy
        }

        /// Transition to Invalidated and return true iff a fresh bounded recovery should start.
        pub(crate) fn record_failure(&mut self) -> bool {
            self.state = RecoveryState::Invalidated;
            if self.attempts < self.max_attempts {
                self.attempts = self.attempts.saturating_add(1);
                self.state = RecoveryState::Recovering;
                true
            } else {
                self.state = RecoveryState::Exhausted;
                false
            }
        }

        /// A verified Applied ACK on a fresh document restores Healthy state.
        pub(crate) fn mark_healthy(&mut self) {
            self.state = RecoveryState::Healthy;
            self.attempts = 0;
        }
    }

    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) fn encode_edit_frame(
        doc_seq: u64,
        conn_seq: u64,
        edit_seq: u64,
        payload: &[u8],
    ) -> Vec<u8> {
        let mut out = Vec::with_capacity(EDIT_HEADER_BYTES + payload.len());
        out.extend_from_slice(&doc_seq.to_le_bytes());
        out.extend_from_slice(&conn_seq.to_le_bytes());
        out.extend_from_slice(&edit_seq.to_le_bytes());
        out.extend_from_slice(payload);
        out
    }

    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) fn decode_ack_frame(bytes: &[u8]) -> Option<AckFrame> {
        if bytes.len() != EDIT_ACK_BYTES {
            return None;
        }
        let doc_seq = u64::from_le_bytes(bytes[0..8].try_into().ok()?);
        let conn_seq = u64::from_le_bytes(bytes[8..16].try_into().ok()?);
        let edit_seq = u64::from_le_bytes(bytes[16..24].try_into().ok()?);
        let status = match bytes[24] {
            1 => AckStatus::Applied,
            2 => AckStatus::ConvFailed,
            3 => AckStatus::ApplyFailed,
            _ => return None,
        };
        Some(AckFrame {
            doc_seq,
            conn_seq,
            edit_seq,
            status,
        })
    }

    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) fn validate_ack_frame(
        bytes: &[u8],
        expected_doc_seq: u64,
        expected_conn_seq: u64,
        expected_edit_seq: u64,
    ) -> Option<AckStatus> {
        if expected_doc_seq == 0 || expected_conn_seq == 0 || expected_edit_seq == 0 {
            return None;
        }
        let frame = decode_ack_frame(bytes)?;
        if frame.doc_seq == expected_doc_seq
            && frame.conn_seq == expected_conn_seq
            && frame.edit_seq == expected_edit_seq
        {
            Some(frame.status)
        } else {
            None
        }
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
        inner.edits_in_progress_since_ms = 0;
        if inner.recovery.state() == RecoveryState::Recovering {
            inner.recovery_started_ms = edits_now_ms();
        } else {
            inner.recovery_started_ms = 0;
        }
        ack_timer().disarm();
        inner.edits_in_progress_seq = 0;
        inner.mutation_state = MutationState::default();
        inner.document_ready = false;
        let id = inner.location.webview_id;
        #[cfg(feature = "lifecycle-diagnostics")]
        diag::diag_store().mark_doc_reset(id, doc_seq);
        #[cfg(not(feature = "lifecycle-diagnostics"))]
        let _ = (id, doc_seq);
        let retired = inner.websocket.connections.write().unwrap().remove(&id);
        drop(inner);
        if let Some(WebviewConnectionState::Connected { shutdown, .. }) = retired {
            let _ = shutdown.shutdown(std::net::Shutdown::Both);
        }
    }

    #[cfg(target_os = "android")]
    pub(crate) fn is_document_ready(&self) -> bool {
        self.inner.borrow().document_ready
    }

    #[cfg(target_os = "android")]
    pub(crate) fn document_seq(&self) -> u64 {
        self.inner.borrow().document_seq
    }

    #[cfg(target_os = "android")]
    pub(crate) fn can_send_incremental(&self) -> bool {
        self.inner.borrow().recovery.can_send_incremental()
    }

    #[cfg(target_os = "android")]
    pub(crate) fn record_delivery_failure(&self) -> bool {
        let (do_recover, attempts) = {
            let mut inner = self.inner.borrow_mut();
            let r = inner.recovery.record_failure();
            if r {
                inner.recovery_started_ms = edits_now_ms();
            } else {
                inner.recovery_started_ms = 0;
                ack_timer().disarm();
            }
            (r, inner.recovery.attempts())
        };
        #[cfg(feature = "lifecycle-diagnostics")]
        diag::diag_store().record_event(
            if do_recover {
                "recovery_start"
            } else {
                "recovery_exhausted"
            },
            u64::from(attempts),
            0,
            true,
            !do_recover,
            None,
        );
        let _ = attempts;
        do_recover
    }

    #[cfg(target_os = "android")]
    pub(crate) fn begin_document(&self) {
        let mut inner = self.inner.borrow_mut();
        inner.document_seq = inner.document_seq.saturating_add(1);
        inner.document_ready = true;
        // Keep RecoveryState::Recovering until the first verified Applied ACK arrives so
        // repeated immediate failures hit the MAX_RECOVERY_ATTEMPTS circuit breaker (F02).
        let id = inner.location.webview_id;
        let doc_seq = inner.document_seq;
        #[cfg(feature = "lifecycle-diagnostics")]
        diag::diag_store().mark_doc_begin(id, doc_seq);
        #[cfg(not(feature = "lifecycle-diagnostics"))]
        let _ = (id, doc_seq);
    }

    /// Send the initial remount batch for a freshly initialized document. Permitted while
    /// `Healthy` or `Recovering` (never while `Invalidated` or `Exhausted`).
    #[cfg(target_os = "android")]
    pub(crate) fn send_initial_edits(&self) {
        let allowed = matches!(
            self.inner.borrow().recovery.state(),
            RecoveryState::Healthy | RecoveryState::Recovering
        );
        if !allowed {
            return;
        }
        self.send_edits_inner();
    }

    /// Send a list of mutations to the webview
    pub(crate) fn send_edits(&self) {
        #[cfg(target_os = "android")]
        if !self.inner.borrow().recovery.can_send_incremental() {
            return;
        }
        self.send_edits_inner();
    }

    fn send_edits_inner(&self) {
        let mut myself = self.inner.borrow_mut();
        let webview_id = myself.location.webview_id;
        let serialized_edits = myself.mutation_state.export_memory();
        #[cfg(target_os = "android")]
        let doc_seq = myself.document_seq;
        #[cfg(not(target_os = "android"))]
        let doc_seq = 0u64;
        #[cfg(feature = "lifecycle-diagnostics")]
        let edit_seq = {
            let len = serialized_edits.len() as u64;
            diag::diag_store().mark_edit_queued(webview_id, doc_seq, len)
        };
        #[cfg(not(feature = "lifecycle-diagnostics"))]
        let edit_seq = myself.next_edit_seq();
        let receiver = myself
            .websocket
            .send_edits(webview_id, serialized_edits, edit_seq, doc_seq);
        myself.edits_in_progress_seq = edit_seq;
        #[cfg(target_os = "android")]
        {
            myself.edits_in_progress_since_ms = edits_now_ms();
        }
        myself.edits_in_progress = Some(receiver);
    }

    /// Android typed flush status (distinguishes Ready, Pending, DocNotReady, and explicit Failure).
    #[cfg(target_os = "android")]
    pub(crate) fn poll_edits_flushed_android(
        &self,
        cx: &mut std::task::Context<'_>,
    ) -> EditFlushPoll {
        let mut self_mut = self.inner.borrow_mut();
        if !self_mut.document_ready {
            // Do not allow a stalled reload/initialize to remain in Recovering forever.
            if self_mut.recovery.state() == RecoveryState::Recovering
                && self_mut.recovery_started_ms != 0
            {
                let now = edits_now_ms();
                if visible_age_ms(self_mut.recovery_started_ms, now)
                    >= EDIT_ACK_TIMEOUT.as_millis() as u64
                {
                    ack_timer().disarm();
                    #[cfg(feature = "lifecycle-diagnostics")]
                    diag::diag_store().record_event("edit_timeout", 0, 1, true, true, None);
                    return EditFlushPoll::Failed(EditFailure::Timeout);
                }
                ack_timer().arm(self_mut.recovery_started_ms, cx.waker().clone());
            }
            #[cfg(feature = "lifecycle-diagnostics")]
            diag::diag_store().mark_poll_blocked(1, 0);
            return EditFlushPoll::DocNotReady;
        }
        let active_seq = self_mut.edits_in_progress_seq;
        let sent_ms = self_mut.edits_in_progress_since_ms;
        if let Some(receiver) = self_mut.edits_in_progress.as_mut() {
            match receiver.poll_unpin(cx) {
                std::task::Poll::Ready(Ok(EditDeliveryOutcome::Applied)) => {
                    ack_timer().disarm();
                    let was_recovering = self_mut.recovery.state() == RecoveryState::Recovering;
                    self_mut.edits_in_progress = None;
                    self_mut.edits_in_progress_since_ms = 0;
                    self_mut.recovery_started_ms = 0;
                    self_mut.recovery.mark_healthy();
                    #[cfg(feature = "lifecycle-diagnostics")]
                    {
                        diag::diag_store().clear_poll_blocked();
                        if was_recovering {
                            diag::diag_store().record_event(
                                "recovery_ok",
                                active_seq,
                                self_mut.document_seq,
                                true,
                                false,
                                None,
                            );
                        }
                    }
                    let _ = was_recovering;
                    EditFlushPoll::Ready
                }
                std::task::Poll::Ready(Ok(EditDeliveryOutcome::Failed(failure))) => {
                    ack_timer().disarm();
                    self_mut.edits_in_progress = None;
                    self_mut.edits_in_progress_since_ms = 0;
                    #[cfg(feature = "lifecycle-diagnostics")]
                    diag::diag_store().clear_poll_blocked();
                    EditFlushPoll::Failed(failure)
                }
                std::task::Poll::Ready(Err(_canceled)) => {
                    ack_timer().disarm();
                    // Never treat a canceled/dropped sender as Applied on Android (F03).
                    self_mut.edits_in_progress = None;
                    self_mut.edits_in_progress_since_ms = 0;
                    #[cfg(feature = "lifecycle-diagnostics")]
                    diag::diag_store().clear_poll_blocked();
                    EditFlushPoll::Failed(EditFailure::Canceled)
                }
                std::task::Poll::Pending => {
                    if visible_age_ms(sent_ms, edits_now_ms()) >= EDIT_ACK_TIMEOUT.as_millis() as u64
                    {
                        ack_timer().disarm();
                        self_mut.edits_in_progress = None;
                        self_mut.edits_in_progress_since_ms = 0;
                        #[cfg(feature = "lifecycle-diagnostics")]
                        {
                            diag::diag_store().clear_poll_blocked();
                            diag::diag_store().record_event(
                                "edit_timeout",
                                active_seq,
                                self_mut.document_seq,
                                true,
                                true,
                                None,
                            );
                        }
                        EditFlushPoll::Failed(EditFailure::Timeout)
                    } else {
                        // Arm independent timeout wakeup so recovery fires even with zero
                        // further input, snapshots, or WebSocket traffic.
                        ack_timer().arm(sent_ms, cx.waker().clone());
                        #[cfg(feature = "lifecycle-diagnostics")]
                        diag::diag_store().mark_poll_blocked(2, active_seq);
                        let _ = active_seq;
                        EditFlushPoll::Pending
                    }
                }
            }
        } else {
            ack_timer().disarm();
            #[cfg(feature = "lifecycle-diagnostics")]
            diag::diag_store().clear_poll_blocked();
            EditFlushPoll::Ready
        }
    }

    /// Wait until all pending edits have been rendered in the webview
    #[cfg(not(target_os = "android"))]
    pub(crate) fn poll_edits_flushed(
        &self,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<()> {
        let mut self_mut = self.inner.borrow_mut();
        #[cfg(feature = "lifecycle-diagnostics")]
        let active_seq = self_mut.edits_in_progress_seq;
        if let Some(receiver) = self_mut.edits_in_progress.as_mut() {
            let poll = receiver.poll_unpin(cx).map(|_| ());
            #[cfg(feature = "lifecycle-diagnostics")]
            if poll.is_pending() {
                diag::diag_store().mark_poll_blocked(2, active_seq);
            } else {
                diag::diag_store().clear_poll_blocked();
            }
            poll
        } else {
            #[cfg(feature = "lifecycle-diagnostics")]
            diag::diag_store().clear_poll_blocked();
            std::task::Poll::Ready(())
        }
    }

    /// Check if there is a new location for the websocket edits server.
    pub(crate) fn poll_new_edits_location(
        &self,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<()> {
        let mut self_mut = self.inner.borrow_mut();
        let current_version = self_mut.location.server.lock().unwrap().version;
        if current_version != self_mut.observed_location_version {
            return std::task::Poll::Ready(());
        }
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

    /// Read `(version, edits_path, required_server_key)` under a single lock acquisition (F04).
    pub(crate) fn edits_location_script(&self) -> String {
        let mut inner = self.inner.borrow_mut();
        let (version, port, client_key, server_key) = {
            let server = inner.location.server.lock().unwrap();
            (server.version, server.port, server.client_key, server.server_key)
        };
        inner.observed_location_version = version;
        let webview_id = inner.location.webview_id;
        let key_hex = encode_key_string(&client_key);
        let expected_key = encode_key_string(&server_key);
        format!(
            "window.interpreter.waitForRequest(\"ws://127.0.0.1:{port}/{webview_id}/{key_hex}\", \"{expected_key}\");"
        )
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
    edits_in_progress: Option<oneshot::Receiver<EditDeliveryOutcome>>,
    edits_in_progress_seq: u64,
    #[cfg(target_os = "android")]
    edits_in_progress_since_ms: u64,
    #[cfg(not(feature = "lifecycle-diagnostics"))]
    local_edit_seq: u64,
    observed_location_version: u64,
    // The socket may be killed by the OS while running. If it does, this channel will receive the new server location
    server_location_changed: Arc<Notify>,
    server_location_changed_future: Pin<Box<dyn Future<Output = ()>>>,
    mutation_state: MutationState,
    #[cfg(target_os = "android")]
    document_ready: bool,
    #[cfg(target_os = "android")]
    document_seq: u64,
    #[cfg(target_os = "android")]
    recovery: RecoveryController,
    #[cfg(target_os = "android")]
    recovery_started_ms: u64,
}

impl WryQueueInner {
    #[cfg(not(feature = "lifecycle-diagnostics"))]
    fn next_edit_seq(&mut self) -> u64 {
        self.local_edit_seq = self.local_edit_seq.saturating_add(1);
        self.local_edit_seq
    }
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
    /// Monotonic version bumped on every listener restart (F04).
    version: u64,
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
        version: 1,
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
    next_conn_seq: Arc<std::sync::atomic::AtomicU64>,
    connections: Arc<RwLock<HashMap<u32, WebviewConnectionState>>>,
    server_location: Arc<Notify>,
}

impl EditWebsocket {
    pub(crate) fn start() -> Self {
        let connections = Arc::new(RwLock::new(HashMap::new()));

        let notify = Arc::new(Notify::new());
        let (location, server) = start_server();
        let current_location = Arc::new(Mutex::new(location));
        let next_conn_seq = Arc::new(std::sync::atomic::AtomicU64::new(0));

        let connections_ = connections.clone();
        let current_location_ = current_location.clone();
        let notify_ = notify.clone();
        let next_conn_seq_ = next_conn_seq.clone();
        std::thread::spawn(move || {
            Self::accept_loop(
                notify_,
                server,
                current_location_,
                connections_,
                next_conn_seq_,
            )
        });

        Self {
            connections,
            max_webview_id: Default::default(),
            next_conn_seq,
            current_location,
            server_location: notify,
        }
    }

    /// Accepts incoming websocket connections and handles them in a loop.
    ///
    /// New sockets are accepted and then handed off to a bounded handshake thread so a
    /// stalled or malformed peer can never block the listener accept loop (F04).
    fn accept_loop(
        notify: Arc<Notify>,
        mut server: TcpListener,
        current_location: Arc<Mutex<ServerLocation>>,
        connections: Arc<RwLock<HashMap<u32, WebviewConnectionState>>>,
        next_conn_seq: Arc<std::sync::atomic::AtomicU64>,
    ) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let active_handshakes = Arc::new(AtomicUsize::new(0));
        loop {
            // Accept connections until we hit an error
            while let Ok((stream, _)) = server.accept() {
                if active_handshakes.load(Ordering::Acquire) >= MAX_CONCURRENT_HANDSHAKES {
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                    continue;
                }
                active_handshakes.fetch_add(1, Ordering::AcqRel);
                let active = active_handshakes.clone();
                let loc = current_location.clone();
                let conns = connections.clone();
                let conn_counter = next_conn_seq.clone();
                let _ = std::thread::Builder::new()
                    .name("dx-ws-handshake".into())
                    .spawn(move || {
                        struct HandshakeGuard(Arc<AtomicUsize>);
                        impl Drop for HandshakeGuard {
                            fn drop(&mut self) {
                                self.0.fetch_sub(1, Ordering::AcqRel);
                            }
                        }
                        let _guard = HandshakeGuard(active);
                        Self::handle_connection(stream, loc, conns, conn_counter);
                    });
            }

            // Switch ports and reconnect on a different port if the server is killed by the OS. This
            // will happen if an IOS device goes to sleep.
            // Publish the new location tuple atomically (with bumped version) BEFORE notifying
            // waiters so observers never read a stale port/key pair (F04).
            let (mut location, new_server) = start_server();
            {
                let mut current = current_location.lock().unwrap();
                location.version = current.version.saturating_add(1);
                *current = location;
            }
            notify.notify_waiters();
            server = new_server;
        }
    }

    fn handle_connection(
        stream: TcpStream,
        server_location: Arc<Mutex<ServerLocation>>,
        connections: Arc<RwLock<HashMap<u32, WebviewConnectionState>>>,
        next_conn_seq: Arc<std::sync::atomic::AtomicU64>,
    ) {
        use tungstenite::handshake::server::{Request, Response};

        // Bound handshake reads/writes only; cleared before normal edit frames (F04).
        let _ = stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
        let _ = stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT));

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

        // Immediately send the key to authenticate the server (fail closed without panicking).
        if let Err(e) = websocket.send(tungstenite::Message::Text(hex_encoded_server_key.into())) {
            tracing::error!("Error sending edit server key: {}", e);
            return;
        }

        // Clear handshake-only deadlines before steady-state framing so hidden WebViews
        // are never disconnected by an idle read timeout (F04).
        let _ = websocket.get_ref().set_read_timeout(None);
        let _ = websocket.get_ref().set_write_timeout(None);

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
        let shutdown = match websocket.get_ref().try_clone() {
            Ok(sock) => sock,
            Err(e) => {
                tracing::error!("Error cloning edit socket handle: {}", e);
                return;
            }
        };
        #[cfg_attr(
            not(any(target_os = "android", feature = "lifecycle-diagnostics")),
            allow(unused_variables)
        )]
        let conn_seq = next_conn_seq
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            .saturating_add(1);
        // Spawn a task to handle the websocket connection
        std::thread::spawn(move || {
            let mut queued_message: Option<MsgPair> = None;
            // Wait until there are edits ready to send
            'connection: while let Ok(msg) = edits_incoming_rx.recv() {
                let edit_seq = msg.edit_seq;
                let doc_seq = msg.doc_seq;
                #[cfg(target_os = "android")]
                let wire_bytes = encode_edit_frame(doc_seq, conn_seq, edit_seq, &msg.edits);
                #[cfg(not(target_os = "android"))]
                let wire_bytes = msg.edits.clone();
                queued_message = Some(msg);
                // Send the edits to the webview
                if let Err(e) = websocket.send(tungstenite::Message::Binary(wire_bytes.into())) {
                    tracing::error!("Error sending edits to webview: {}", e);
                    #[cfg(feature = "lifecycle-diagnostics")]
                    diag::diag_store().mark_edit_dropped(
                        location.webview_id,
                        edit_seq,
                        doc_seq,
                        conn_seq,
                        "ws_send_err",
                    );
                    if let Some(failed) = queued_message.take() {
                        let _ = failed
                            .response
                            .send(EditDeliveryOutcome::Failed(EditFailure::Disconnected));
                    }
                    break 'connection;
                }
                #[cfg(feature = "lifecycle-diagnostics")]
                diag::diag_store().mark_edit_written(
                    location.webview_id,
                    edit_seq,
                    doc_seq,
                    conn_seq,
                );

                // Wait for the webview to apply the edits
                #[cfg_attr(not(target_os = "android"), allow(unused_mut))]
                let mut delivery_outcome = EditDeliveryOutcome::Applied;
                loop {
                    match websocket.read() {
                        // On Android, validate exact (doc_seq, conn_seq, edit_seq, status) ACK frame (F03).
                        #[cfg(target_os = "android")]
                        Ok(tungstenite::Message::Binary(reply)) => {
                            match validate_ack_frame(&reply, doc_seq, conn_seq, edit_seq) {
                                Some(AckStatus::Applied) => {
                                    #[cfg(feature = "lifecycle-diagnostics")]
                                    diag::diag_store().mark_edit_ack(
                                        location.webview_id,
                                        edit_seq,
                                        doc_seq,
                                        conn_seq,
                                    );
                                    delivery_outcome = EditDeliveryOutcome::Applied;
                                    break;
                                }
                                Some(AckStatus::ConvFailed) => {
                                    #[cfg(feature = "lifecycle-diagnostics")]
                                    diag::diag_store().mark_edit_dropped(
                                        location.webview_id,
                                        edit_seq,
                                        doc_seq,
                                        conn_seq,
                                        "ws_conv_err",
                                    );
                                    if let Some(failed) = queued_message.take() {
                                        let _ = failed.response.send(EditDeliveryOutcome::Failed(
                                            EditFailure::ConvFailed,
                                        ));
                                    }
                                    break 'connection;
                                }
                                Some(AckStatus::ApplyFailed) => {
                                    #[cfg(feature = "lifecycle-diagnostics")]
                                    diag::diag_store().mark_edit_dropped(
                                        location.webview_id,
                                        edit_seq,
                                        doc_seq,
                                        conn_seq,
                                        "ws_apply_err",
                                    );
                                    if let Some(failed) = queued_message.take() {
                                        let _ = failed.response.send(EditDeliveryOutcome::Failed(
                                            EditFailure::ApplyFailed,
                                        ));
                                    }
                                    break 'connection;
                                }
                                None => {
                                    // Reject malformed, duplicate, or mismatched ACKs without
                                    // completing the pending mutation (F03).
                                    #[cfg(feature = "lifecycle-diagnostics")]
                                    diag::diag_store().record_event(
                                        "invalid_ack",
                                        edit_seq,
                                        conn_seq,
                                        true,
                                        true,
                                        None,
                                    );
                                }
                            }
                        }
                        #[cfg(not(target_os = "android"))]
                        Ok(tungstenite::Message::Binary(_)) => {
                            #[cfg(feature = "lifecycle-diagnostics")]
                            diag::diag_store().mark_edit_ack(
                                location.webview_id,
                                edit_seq,
                                doc_seq,
                                conn_seq,
                            );
                            break;
                        }
                        // If the websocket closes or errors, never emit a fake ack or keep a dead
                        // reader thread alive waiting on a destroyed renderer.
                        Ok(tungstenite::Message::Close(_)) => {
                            #[cfg(feature = "lifecycle-diagnostics")]
                            diag::diag_store().mark_edit_dropped(
                                location.webview_id,
                                edit_seq,
                                doc_seq,
                                conn_seq,
                                "ws_close",
                            );
                            #[cfg(target_os = "android")]
                            if let Some(failed) = queued_message.take() {
                                let _ = failed.response.send(EditDeliveryOutcome::Failed(
                                    EditFailure::Disconnected,
                                ));
                            }
                            break 'connection;
                        }
                        Ok(_) => {}
                        Err(_) => {
                            #[cfg(feature = "lifecycle-diagnostics")]
                            diag::diag_store().mark_edit_dropped(
                                location.webview_id,
                                edit_seq,
                                doc_seq,
                                conn_seq,
                                "ws_err_close",
                            );
                            #[cfg(target_os = "android")]
                            if let Some(failed) = queued_message.take() {
                                let _ = failed.response.send(EditDeliveryOutcome::Failed(
                                    EditFailure::Disconnected,
                                ));
                            }
                            break 'connection;
                        }
                    }
                }

                let msg = queued_message.take().expect("Message should be set here");

                // Notify with exact delivery outcome (never a fake Applied on failure).
                if msg.response.send(delivery_outcome).is_err() {
                    tracing::error!("Error sending edits applied notification");
                }
            }
            tracing::trace!("Webview {} closed the connection", location.webview_id);
            let mut connection = WebviewConnectionState::default();
            #[cfg(target_os = "android")]
            if let Some(msg) = queued_message.take() {
                // Do not re-queue an unacked message into Pending on Android: report explicit
                // failure instead of holding its oneshot sender alive forever.
                #[cfg(feature = "lifecycle-diagnostics")]
                diag::diag_store().mark_edit_dropped(
                    location.webview_id,
                    msg.edit_seq,
                    msg.doc_seq,
                    conn_seq,
                    "ws_drop_unacked",
                );
                let _ = msg
                    .response
                    .send(EditDeliveryOutcome::Failed(EditFailure::Disconnected));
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

        #[cfg(feature = "lifecycle-diagnostics")]
        diag::diag_store().mark_ws_connected(location.webview_id, conn_seq);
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
        let observed_location_version = server.lock().unwrap().version;
        let server_location = self.server_location.clone();
        WryQueue {
            inner: Rc::new(RefCell::new(WryQueueInner {
                server_location_changed: server_location.clone(),
                server_location_changed_future: owned_notify_future(server_location),
                location: WebviewWebsocketLocation { webview_id, server },
                websocket: self.clone(),
                edits_in_progress: None,
                edits_in_progress_seq: 0,
                #[cfg(target_os = "android")]
                edits_in_progress_since_ms: 0,
                #[cfg(not(feature = "lifecycle-diagnostics"))]
                local_edit_seq: 0,
                observed_location_version,
                mutation_state: MutationState::default(),
                #[cfg(target_os = "android")]
                document_ready: false,
                #[cfg(target_os = "android")]
                document_seq: 0,
                #[cfg(target_os = "android")]
                recovery: RecoveryController::new(MAX_RECOVERY_ATTEMPTS),
                #[cfg(target_os = "android")]
                recovery_started_ms: 0,
            })),
        }
    }

    fn send_edits(
        &mut self,
        webview: u32,
        edits: Vec<u8>,
        edit_seq: u64,
        doc_seq: u64,
    ) -> oneshot::Receiver<EditDeliveryOutcome> {
        let mut connections_mut = self.connections.write().unwrap();
        let connection = connections_mut.entry(webview).or_default();
        connection.add_message(edits, edit_seq, doc_seq)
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
    fn add_message(
        &mut self,
        edits: Vec<u8>,
        edit_seq: u64,
        doc_seq: u64,
    ) -> oneshot::Receiver<EditDeliveryOutcome> {
        let (response_sender, response_receiver) = oneshot::channel();
        let pair = MsgPair {
            edits,
            response: response_sender,
            edit_seq,
            doc_seq,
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
    response: oneshot::Sender<EditDeliveryOutcome>,
    edit_seq: u64,
    doc_seq: u64,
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

#[cfg(test)]
mod phase2_protocol_tests {
    use super::*;

    fn make_ack(doc_seq: u64, conn_seq: u64, edit_seq: u64, status: u8) -> Vec<u8> {
        let mut buf = Vec::with_capacity(EDIT_ACK_BYTES);
        buf.extend_from_slice(&doc_seq.to_le_bytes());
        buf.extend_from_slice(&conn_seq.to_le_bytes());
        buf.extend_from_slice(&edit_seq.to_le_bytes());
        buf.push(status);
        buf
    }

    #[test]
    fn edit_frame_header_roundtrips_and_preserves_payload() {
        let payload = [1u8, 2, 3, 4, 5];
        let frame = encode_edit_frame(11, 22, 33, &payload);
        assert_eq!(frame.len(), EDIT_HEADER_BYTES + payload.len());
        assert_eq!(u64::from_le_bytes(frame[0..8].try_into().unwrap()), 11);
        assert_eq!(u64::from_le_bytes(frame[8..16].try_into().unwrap()), 22);
        assert_eq!(u64::from_le_bytes(frame[16..24].try_into().unwrap()), 33);
        assert_eq!(&frame[24..], &payload);
    }

    #[test]
    fn ack_validation_rejects_malformed_stale_and_mismatched_frames() {
        // Valid Applied, ConvFailed, ApplyFailed.
        assert_eq!(
            validate_ack_frame(&make_ack(2, 3, 4, 1), 2, 3, 4),
            Some(AckStatus::Applied)
        );
        assert_eq!(
            validate_ack_frame(&make_ack(2, 3, 4, 2), 2, 3, 4),
            Some(AckStatus::ConvFailed)
        );
        assert_eq!(
            validate_ack_frame(&make_ack(2, 3, 4, 3), 2, 3, 4),
            Some(AckStatus::ApplyFailed)
        );

        // Wrong doc, wrong conn, wrong edit.
        assert_eq!(validate_ack_frame(&make_ack(1, 3, 4, 1), 2, 3, 4), None);
        assert_eq!(validate_ack_frame(&make_ack(2, 2, 4, 1), 2, 3, 4), None);
        assert_eq!(validate_ack_frame(&make_ack(2, 3, 3, 1), 2, 3, 4), None);

        // Malformed length, empty legacy ACK, invalid status, zero IDs.
        assert_eq!(validate_ack_frame(&[], 2, 3, 4), None);
        assert_eq!(validate_ack_frame(&[0u8; 24], 2, 3, 4), None);
        assert_eq!(validate_ack_frame(&[0u8; 26], 2, 3, 4), None);
        assert_eq!(validate_ack_frame(&make_ack(2, 3, 4, 0), 2, 3, 4), None);
        assert_eq!(validate_ack_frame(&make_ack(2, 3, 4, 4), 2, 3, 4), None);
        assert_eq!(validate_ack_frame(&make_ack(0, 3, 4, 1), 0, 3, 4), None);
        assert_eq!(validate_ack_frame(&make_ack(2, 0, 4, 1), 2, 0, 4), None);
        assert_eq!(validate_ack_frame(&make_ack(2, 3, 0, 1), 2, 3, 0), None);
    }

    #[test]
    fn recovery_controller_bounds_attempts_and_resets_only_on_verified_healthy() {
        let mut rc = RecoveryController::new(2);
        assert_eq!(rc.state(), RecoveryState::Healthy);
        assert!(rc.can_send_incremental());

        // First failure enters Recovering (attempt 1); incremental edits halted.
        assert!(rc.record_failure());
        assert_eq!(rc.state(), RecoveryState::Recovering);
        assert_eq!(rc.attempts(), 1);
        assert!(!rc.can_send_incremental());

        // Second failure without verified ACK enters Recovering (attempt 2).
        assert!(rc.record_failure());
        assert_eq!(rc.state(), RecoveryState::Recovering);
        assert_eq!(rc.attempts(), 2);

        // Third consecutive failure hits circuit breaker -> Exhausted (no infinite reload).
        assert!(!rc.record_failure());
        assert_eq!(rc.state(), RecoveryState::Exhausted);
        assert!(!rc.can_send_incremental());

        // Verified Applied ACK restores Healthy and resets attempts.
        rc.mark_healthy();
        assert_eq!(rc.state(), RecoveryState::Healthy);
        assert_eq!(rc.attempts(), 0);
        assert!(rc.can_send_incremental());
    }

    fn fg_test_guard() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
        LOCK.get_or_init(|| std::sync::Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn visible_age_pauses_in_background_and_grants_fresh_grace_on_resume() {
        let _fg = fg_test_guard();
        set_edits_foreground_flag(false);
        assert_eq!(visible_age_ms(0, 60_000), 0);

        set_edits_foreground_flag(true);
        let resume_now = edits_now_ms();
        // Edit sent long before resume gets fresh grace from resume_now.
        assert_eq!(visible_age_ms(0, resume_now), 0);
        assert!(visible_age_ms(0, resume_now.saturating_add(100)) <= 100);
    }

    #[test]
    fn listener_location_script_updates_observed_version_atomically() {
        let ws = EditWebsocket::start();
        let q = ws.create_queue();
        let v1 = q.inner.borrow().observed_location_version;
        assert!(v1 >= 1);
        let script = q.edits_location_script();
        assert!(script.contains("ws://127.0.0.1:"));
        assert_eq!(q.inner.borrow().observed_location_version, v1);
    }

    #[test]
    fn canceled_outcome_never_maps_to_applied() {
        let (tx, mut rx) = oneshot::channel::<EditDeliveryOutcome>();
        drop(tx);
        let waker = futures_util::task::noop_waker();
        let mut cx = std::task::Context::from_waker(&waker);
        assert!(matches!(
            rx.poll_unpin(&mut cx),
            std::task::Poll::Ready(Err(_))
        ));
    }

    #[test]
    fn ack_timer_wakes_independently_when_foreground_and_disarms_cleanly() {
        let _fg = fg_test_guard();
        struct CountWake(std::sync::atomic::AtomicUsize);
        impl std::task::Wake for CountWake {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }

        set_edits_foreground_flag(true);
        let counter = Arc::new(CountWake(std::sync::atomic::AtomicUsize::new(0)));
        let waker = std::task::Waker::from(counter.clone());
        let timer = AckTimer::with_timeout(std::time::Duration::from_millis(60));

        // Arm with current timestamp -> wakes after ~60ms without any external Poll.
        let now_ms = edits_now_ms();
        timer.arm(now_ms, waker.clone());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while counter.0.load(std::sync::atomic::Ordering::SeqCst) == 0
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(counter.0.load(std::sync::atomic::Ordering::SeqCst), 1);

        // Background mode suppresses wakeup even after timeout elapses.
        set_edits_foreground_flag(false);
        timer.arm(edits_now_ms(), waker);
        std::thread::sleep(std::time::Duration::from_millis(90));
        assert_eq!(counter.0.load(std::sync::atomic::Ordering::SeqCst), 1);
        timer.disarm();
        set_edits_foreground_flag(true);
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

#[cfg(all(test, feature = "lifecycle-diagnostics"))]
mod diag_tests {
    use super::diag::*;
    use super::*;

    #[test]
    fn ring_buffer_is_bounded_and_preserves_sticky_pending_state() {
        let store = DiagStore::new();
        let edit_seq = store.mark_edit_queued(1, 1, 4096);
        assert_eq!(edit_seq, 1);

        // Push far more healthy events than DIAG_RING_CAPACITY.
        for i in 0..(DIAG_RING_CAPACITY * 10) as u64 {
            store.record_event("event_rx", i, 0, true, false, None);
        }

        let inner = store.inner.lock().unwrap();
        assert_eq!(inner.ring.len(), DIAG_RING_CAPACITY);
        assert_eq!(inner.sticky.pending_edit_seq, Some(1));
        assert_eq!(inner.sticky.pending_edit_stage, EDIT_STAGE_QUEUED);
        assert_eq!(inner.sticky.pending_edit_bytes, 4096);
        assert_eq!(inner.counters.event_rx, (DIAG_RING_CAPACITY * 10) as u64);
    }

    #[test]
    fn connected_socket_without_ack_triggers_one_shot_watchdog_when_foreground() {
        let store = DiagStore::new();
        let seq = store.mark_edit_queued(1, 1, 128);
        store.mark_edit_written(1, seq, 1, 1);
        std::thread::sleep(std::time::Duration::from_millis(20));

        let alert = store.check_stuck_ack(10);
        assert!(alert.is_some());
        let text = alert.unwrap();
        assert!(text.contains("reason=stuck_ack_watchdog"));
        assert!(text.contains("pend_seq=1"));
        assert!(text.contains("pend_stage=2"));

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
        let seq = store.mark_edit_queued(1, 1, 256);
        store.mark_edit_written(1, seq, 1, 1);
        std::thread::sleep(std::time::Duration::from_millis(20));

        // Expected suspension during background must not raise a stuck-ack alert.
        assert!(store.check_stuck_ack(10).is_none());

        // Resume + delayed ack clears sticky state cleanly and separates latency from idle age.
        {
            let mut inner = store.inner.lock().unwrap();
            inner.sticky.foreground = true;
        }
        store.mark_edit_ack(1, seq, 1, 1);
        std::thread::sleep(std::time::Duration::from_millis(15));
        let dump = format_dump(&store, "test");
        let inner = store.inner.lock().unwrap();
        assert_eq!(inner.sticky.pending_edit_seq, None);
        assert_eq!(inner.sticky.pending_edit_stage, EDIT_STAGE_ACKED);
        assert_eq!(inner.sticky.last_ack_seq, 1);
        assert!(inner.sticky.last_ack_latency_ms >= 10);
        assert!(dump.contains("last_ack_lat_ms="));
        assert!(dump.contains("since_last_ack_ms="));
    }

    #[test]
    fn disconnect_clears_pending_edit_and_records_ws_state() {
        let store = DiagStore::new();
        let c1 = store.next_conn_seq();
        store.mark_ws_connected(2, c1);
        let seq = store.mark_edit_queued(2, 1, 512);
        store.mark_edit_written(2, seq, 1, c1);
        store.mark_edit_dropped(2, seq, 1, c1, "ws_err_close");

        let inner = store.inner.lock().unwrap();
        assert_eq!(inner.sticky.pending_edit_seq, None);
        assert_eq!(inner.sticky.pending_edit_stage, EDIT_STAGE_DROPPED);
        assert_eq!(inner.sticky.ws_state, 3);
        assert_eq!(inner.counters.edits_dropped, 1);
    }

    #[test]
    fn stale_worker_ack_and_drop_cannot_overwrite_new_document_or_socket() {
        let store = DiagStore::new();
        store.mark_doc_begin(1, 1);
        let c1 = store.next_conn_seq();
        store.mark_ws_connected(1, c1);
        let e1 = store.mark_edit_queued(1, 1, 100);
        store.mark_edit_written(1, e1, 1, c1);

        // Document resets and starts a replacement socket and edit.
        store.mark_doc_reset(1, 2);
        store.mark_doc_begin(1, 3);
        let c2 = store.next_conn_seq();
        store.mark_ws_connected(1, c2);
        let e2 = store.mark_edit_queued(1, 3, 200);
        store.mark_edit_written(1, e2, 3, c2);

        // Stale ACK and stale error close from old worker (e1, doc=1, conn=c1).
        store.mark_edit_ack(1, e1, 1, c1);
        store.mark_edit_dropped(1, e1, 1, c1, "ws_err_close");

        let inner = store.inner.lock().unwrap();
        assert_eq!(inner.sticky.pending_edit_seq, Some(e2));
        assert_eq!(inner.sticky.pending_edit_doc_seq, 3);
        assert_eq!(inner.sticky.pending_edit_stage, EDIT_STAGE_WRITTEN);
        assert_eq!(inner.sticky.ws_state, 1);
        assert_eq!(inner.sticky.active_conn_seq, c2);
        assert_eq!(inner.counters.stale_completions, 2);
        assert_eq!(inner.counters.edits_canceled, 1);
        assert_eq!(inner.failures.len(), 2);
    }

    #[test]
    fn fast_ack_before_publication_return_correlates_cleanly_and_clears_poll_block() {
        let store = DiagStore::new();
        store.mark_doc_begin(1, 1);
        let c1 = store.next_conn_seq();
        store.mark_ws_connected(1, c1);
        let e1 = store.mark_edit_queued(1, 1, 64);
        store.mark_poll_blocked(2, e1);
        // Simulate worker completing before caller inspects anything further.
        store.mark_edit_written(1, e1, 1, c1);
        store.mark_edit_ack(1, e1, 1, c1);

        let inner = store.inner.lock().unwrap();
        assert_eq!(inner.sticky.pending_edit_seq, None);
        assert_eq!(inner.sticky.last_ack_seq, e1);
        assert_eq!(inner.sticky.last_poll_block_reason, 0);
        assert_eq!(inner.sticky.last_poll_blocked_seq, 0);
        assert_eq!(inner.counters.edits_queued, 1);
        assert_eq!(inner.counters.edits_written, 1);
        assert_eq!(inner.counters.edits_acked, 1);
    }

    #[test]
    fn failures_survive_over_ten_thousand_routine_events() {
        let store = DiagStore::new();
        store.record_event("poll_proxy_err", 42, 0, true, true, None);
        for i in 0..10_500u64 {
            store.record_event("event_rx", i, 0, false, false, Some(BUCKET_EVENT_RX));
            store.record_event("poll_req_start", i, 0, false, false, Some(BUCKET_POLL_REQ_START));
        }

        let dump = format_dump(&store, "stress");
        let inner = store.inner.lock().unwrap();
        assert_eq!(inner.ring.len(), DIAG_RING_CAPACITY);
        assert_eq!(inner.failures.len(), 1);
        assert_eq!(inner.failures[0].kind, "poll_proxy_err");
        assert_eq!(inner.counters.event_rx, 10_500);
        assert_eq!(inner.counters.poll_req_start, 10_500);
        assert!(dump.contains("poll_proxy_err"));
        assert!(dump.len() <= 16 * 1024);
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
