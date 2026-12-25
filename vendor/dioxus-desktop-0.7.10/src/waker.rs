use crate::ipc::UserWindowEvent;
use futures_util::task::ArcWake;
use std::sync::Arc;
use tao::{event_loop::EventLoopProxy, window::WindowId};

/// Create a waker that will send a poll event to the event loop.
///
/// This lets the VirtualDom "come up for air" and process events while the main thread is blocked by the WebView.
///
/// All IO and multithreading lives on other threads. Thanks to tokio's work stealing approach, the main thread can never
/// claim a task while it's blocked by the event loop.
pub fn tao_waker(proxy: EventLoopProxy<UserWindowEvent>, id: WindowId) -> std::task::Waker {
    struct DomHandle {
        proxy: EventLoopProxy<UserWindowEvent>,
        id: WindowId,
    }

    // this should be implemented by most platforms, but ios is missing this until
    // https://github.com/tauri-apps/wry/issues/830 is resolved
    unsafe impl Send for DomHandle {}
    unsafe impl Sync for DomHandle {}

    impl ArcWake for DomHandle {
        fn wake_by_ref(arc_self: &Arc<Self>) {
            #[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
            crate::edits::host_diag("poll_req_start", crate::edits::window_id_tag(arc_self.id), 0);
            let res = arc_self
                .proxy
                .send_event(UserWindowEvent::Poll(arc_self.id));
            #[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
            match res {
                Ok(()) => crate::edits::host_diag(
                    "poll_req_ok",
                    crate::edits::window_id_tag(arc_self.id),
                    0,
                ),
                Err(_) => crate::edits::host_diag(
                    "poll_proxy_err",
                    crate::edits::window_id_tag(arc_self.id),
                    0,
                ),
            }
            #[cfg(not(all(target_os = "android", feature = "lifecycle-diagnostics")))]
            let _ = res;
        }
    }

    futures_util::task::waker(Arc::new(DomHandle { id, proxy }))
}
