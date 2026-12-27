use std::path::PathBuf;

use crate::{assets::*, webview::WebviewEdits};
use crate::{document::NATIVE_EVAL_JS, file_upload::FileDialogRequest};
use base64::prelude::BASE64_STANDARD;
use dioxus_core::AnyhowContext;
use dioxus_html::{SerializedFileData, SerializedFormObject};
use dioxus_interpreter_js::unified_bindings::SLEDGEHAMMER_JS;
use dioxus_interpreter_js::NATIVE_JS;
use wry::{
    http::{status::StatusCode, Request, Response},
    RequestAsyncResponder,
};

#[cfg(target_os = "android")]
const BASE_URI: &str = "https://dioxus.index.html/";

#[cfg(target_os = "windows")]
const BASE_URI: &str = "http://dioxus.index.html/";

#[cfg(not(any(target_os = "android", target_os = "windows")))]
const BASE_URI: &str = "dioxus://index.html/";

#[cfg(debug_assertions)]
static DEFAULT_INDEX: &str = include_str!("./assets/dev.index.html");

#[cfg(not(debug_assertions))]
static DEFAULT_INDEX: &str = include_str!("./assets/prod.index.html");

#[allow(clippy::too_many_arguments)] // just for now, should fix this eventually
/// Handle a request from the webview
///
/// - Tries to stream edits if they're requested.
/// - If that doesn't match, tries a user provided asset handler
/// - If that doesn't match, tries to serve a file from the filesystem
pub(super) fn desktop_handler(
    request: Request<Vec<u8>>,
    registered_assets: &RegisteredAssetHandlers,
    proxy: &tao::event_loop::EventLoopProxy<crate::ipc::UserWindowEvent>,
    window_id: tao::window::WindowId,
    responder: RequestAsyncResponder,
    edit_state: &WebviewEdits,
    custom_head: Option<String>,
    custom_index: Option<String>,
    root_name: &str,
    headless: bool,
) {
    // Try to serve the index file first
    if let Some(index_bytes) = index_request(
        &request,
        custom_head,
        custom_index,
        root_name,
        headless,
        edit_state,
    ) {
        return responder.respond(index_bytes);
    }

    // If the request is asking for edits (ie binary protocol streaming), do that
    let trimmed_uri = request.uri().path().trim_matches('/');

    // If the request is asking for an event response, do that
    if trimmed_uri == "__events" {
        return edit_state.handle_event(request, responder);
    }

    // If the request is asking for a file dialog, handle that, returning the list of files selected
    if trimmed_uri == "__file_dialog" {
        if let Err(err) = file_dialog_responder_sync(request, responder) {
            tracing::error!("Failed to handle file dialog request: {err:?}");
        }

        return;
    }

    // todo: we want to move the custom assets onto a different protocol or something
    if let Some(name) = request.uri().path().split('/').nth(1) {
        if registered_assets.has_handler(name) {
            #[cfg(target_os = "android")]
            let generation = request
                .headers()
                .get("wry-attachment")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
            #[cfg(target_os = "android")]
            if generation == 0 || generation != tao::platform::android::prelude::activity_generation()
            {
                return responder.respond(
                    Response::builder()
                        .status(StatusCode::GONE)
                        .body(Vec::new())
                        .unwrap(),
                );
            }
            #[cfg(not(target_os = "android"))]
            let generation = 0;

            let pending = PendingAssetRequest::new(generation, name.to_string(), request, responder);
            let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(pending)));
            if proxy
                .send_event(crate::ipc::UserWindowEvent::AssetRequest {
                    id: window_id,
                    request: slot.clone(),
                })
                .is_err()
            {
                if let Some(pending) = slot.lock().unwrap().take() {
                    pending.respond_status(StatusCode::SERVICE_UNAVAILABLE);
                }
            }
            return;
        }
    }

    match dioxus_asset_resolver::native::serve_asset(request.uri().path()) {
        Ok(res) => responder.respond(res),
        Err(_e) => responder.respond(
            Response::builder()
                .status(StatusCode::INTERNAL_SERVER_ERROR)
                .body(String::from("Failed to serve asset").into_bytes())
                .unwrap(),
        ),
    }
}

/// Build the index.html file we use for bootstrapping a new app
///
/// We use wry/webview by building a special index.html that forms a bridge between the webview and your rust code
///
/// This is similar to tauri, except we give more power to your rust code and less power to your frontend code.
/// This lets us skip a build/bundle step - your code just works - but limits how your Rust code can actually
/// mess with UI elements. We make this decision since other renderers like LiveView are very separate and can
/// never properly bridge the gap. Eventually of course, the idea is to build a custom CSS/HTML renderer where you
/// *do* have native control over elements, but that still won't work with liveview.
fn index_request(
    request: &Request<Vec<u8>>,
    custom_head: Option<String>,
    custom_index: Option<String>,
    root_name: &str,
    headless: bool,
    edit_state: &WebviewEdits,
) -> Option<Response<Vec<u8>>> {
    // If the request is for the root, we'll serve the index.html file.
    if request.uri().path() != "/" {
        return None;
    }

    #[cfg(all(target_os = "android", not(feature = "lifecycle-diagnostics")))]
    let Some(_lock) = crate::android_sync_lock::try_android_runtime_lock() else {
        return Some(
            Response::builder()
                .status(StatusCode::SERVICE_UNAVAILABLE)
                .body(Vec::new())
                .unwrap(),
        );
    };
    #[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
    let Some(_lock) = crate::android_sync_lock::try_android_runtime_lock_tagged(
        crate::android_sync_lock::diag::TAG_INDEX,
    ) else {
        return Some(
            Response::builder()
                .status(StatusCode::SERVICE_UNAVAILABLE)
                .body(Vec::new())
                .unwrap(),
        );
    };
    #[cfg(target_os = "android")]
    {
        let req_gen = request
            .headers()
            .get("wry-attachment")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        if req_gen == 0 || req_gen != tao::platform::android::prelude::activity_generation() {
            return Some(
                Response::builder()
                    .status(StatusCode::GONE)
                    .body(Vec::new())
                    .unwrap(),
            );
        }
    }

    #[cfg(target_os = "android")]
    edit_state.wry_queue.reset_for_document();

    // Load a custom index file if provided
    let mut index = custom_index.unwrap_or_else(|| DEFAULT_INDEX.to_string());

    // Insert a custom head if provided
    // We look just for the closing head tag. If a user provided a custom index with weird syntax, this might fail
    if let Some(head) = custom_head {
        index.insert_str(index.find("</head>").expect("Head element to exist"), &head);
    }

    // Inject our module loader by looking for a body tag
    // A failure mode here, obviously, is if the user provided a custom index without a body tag
    // Might want to document this
    index.insert_str(
        index.find("</body>").expect("Body element to exist"),
        &module_loader(root_name, headless, edit_state),
    );

    Response::builder()
        .header("Content-Type", "text/html")
        .header("Access-Control-Allow-Origin", "*")
        .body(index.into())
        .ok()
}

/// Construct the inline script that boots up the page and bridges the webview with rust code.
///
/// The arguments here:
/// - root_name: the root element (by Id) that we stream edits into
/// - headless: is this page being loaded but invisible? Important because not all windows are visible and the
///   interpreter can't connect until the window is ready.
/// - port: the port that the websocket server is listening on for edits
/// - webview_id: the id of the webview that we're loading this into. This is used to differentiate between
///   multiple webviews in the same application, so that we can send edits to the correct one.
fn module_loader(root_id: &str, headless: bool, edit_state: &WebviewEdits) -> String {
    let edits_path = edit_state.wry_queue.edits_path();
    let expected_key = edit_state.wry_queue.required_server_key();
    #[cfg(target_os = "android")]
    let android_transport_script = r#"
    // Paired Android transport adapter (F02/F03/F04):
    // - Session-isolated WebSocket and queued batch state (never shared across sockets).
    // - 24-byte LE header (doc_seq, conn_seq, edit_seq) on server->client binary frames.
    // - 25-byte LE ACK (doc_seq, conn_seq, edit_seq, status: 1=Applied, 2=ConvFailed, 3=ApplyFailed).
    // - Closes socket on auth failure; bounded reconnect (max 3) only for the active session.
    (function(interp) {
        var HEADER_BYTES = 24;
        var ACK_BYTES = 25;
        var ACK_APPLIED = 1;
        var ACK_CONV_FAILED = 2;
        var ACK_APPLY_FAILED = 3;
        var MAX_RECONNECTS = 3;
        var activeSession = null;
        var reconnectTimer = null;
        var nextSockId = 0;

        function dAck(kind, rs, sock, force) {
            try {
                if (typeof window.__r7DiagAck === "function") {
                    window.__r7DiagAck(kind, rs, sock, !!force);
                }
            } catch (_) {}
        }

        function encodeAck(docLo, docHi, connLo, connHi, editLo, editHi, status) {
            var buf = new ArrayBuffer(ACK_BYTES);
            var view = new DataView(buf);
            view.setUint32(0, docLo, true);
            view.setUint32(4, docHi, true);
            view.setUint32(8, connLo, true);
            view.setUint32(12, connHi, true);
            view.setUint32(16, editLo, true);
            view.setUint32(20, editHi, true);
            view.setUint8(24, status);
            return buf;
        }

        function sendAck(session, batch, status) {
            if (!session || session !== activeSession || !session.active) return false;
            var ws = session.ws;
            var rs = (ws && typeof ws.readyState === "number") ? ws.readyState : 9;
            if (!ws || rs !== 1) {
                dAck("ack_closed", rs, session.sockId, true);
                return false;
            }
            dAck("ack_send", rs, session.sockId, false);
            try {
                ws.send(encodeAck(batch.docLo, batch.docHi, batch.connLo, batch.connHi, batch.editLo, batch.editHi, status));
                dAck("ack_ok", ws.readyState, session.sockId, false);
                return true;
            } catch (_) {
                dAck("ack_fail", ws.readyState, session.sockId, true);
                try { ws.close(); } catch (__) {}
                return false;
            }
        }

        function retireActiveSession() {
            if (reconnectTimer !== null) {
                clearTimeout(reconnectTimer);
                reconnectTimer = null;
            }
            var prev = activeSession;
            activeSession = null;
            if (prev) {
                prev.active = false;
                prev.queued = [];
                try { if (prev.ws && prev.ws.readyState < 2) prev.ws.close(); } catch (_) {}
            }
        }

        function flushSession(session) {
            if (!session || session !== activeSession || !session.active) return;
            var batches = session.queued;
            session.queued = [];
            for (var i = 0; i < batches.length; i++) {
                if (!session.active || session !== activeSession) return;
                var batch = batches[i];
                var rs = (session.ws && typeof session.ws.readyState === "number") ? session.ws.readyState : 9;
                dAck("flush_start", rs, session.sockId, false);
                try {
                    interp.run_from_bytes(batch.payload);
                    dAck("flush_done", rs, session.sockId, false);
                } catch (e) {
                    dAck("run_err", rs, session.sockId, true);
                    sendAck(session, batch, ACK_APPLY_FAILED);
                    session.active = false;
                    try { if (session.ws && session.ws.readyState < 2) session.ws.close(); } catch (_) {}
                    throw e;
                }
                sendAck(session, batch, ACK_APPLIED);
            }
        }

        function openSession(editsPath, requiredKey, attempt) {
            retireActiveSession();
            var sockId = ++nextSockId;
            var ws = new WebSocket(editsPath);
            var session = {
                sockId: sockId,
                ws: ws,
                url: editsPath,
                authenticated: false,
                active: true,
                queued: [],
                rafScheduled: false,
                attempt: attempt || 0
            };
            activeSession = session;
            interp.edits = ws;
            dAck("ws_open", ws.readyState, sockId, true);
            try { ws.addEventListener("error", function() { dAck("ws_err", ws.readyState, sockId, true); }); } catch (_) {}

            ws.onclose = function() {
                dAck("ws_close", ws.readyState, sockId, true);
                if (session !== activeSession || session.ws !== ws) return;
                session.active = false;
                session.queued = [];
                if (session.attempt >= MAX_RECONNECTS) return;
                var nextAttempt = session.attempt + 1;
                var delayMs = 100 * Math.pow(2, session.attempt);
                reconnectTimer = setTimeout(function() {
                    reconnectTimer = null;
                    if (session !== activeSession || session.ws !== ws) return;
                    if (interp.edits !== ws) return;
                    openSession(editsPath, requiredKey, nextAttempt);
                }, delayMs);
            };

            ws.onmessage = function(event) {
                if (session !== activeSession || !session.active || session.ws !== ws) return;
                var data = event.data;
                if (typeof data === "string") {
                    if (data === requiredKey) {
                        session.authenticated = true;
                        session.attempt = 0;
                        dAck("ws_auth", ws.readyState, sockId, true);
                    } else {
                        dAck("ws_auth_fail", ws.readyState, sockId, true);
                        session.active = false;
                        try { ws.close(); } catch (_) {}
                    }
                    return;
                }
                if (!(data instanceof Blob)) return;
                dAck("blob_rx", ws.readyState, sockId, false);
                if (!session.authenticated) {
                    session.active = false;
                    try { ws.close(); } catch (_) {}
                    return;
                }
                dAck("conv_start", ws.readyState, sockId, false);
                data.arrayBuffer().then(
                    function(buffer) {
                        dAck("conv_done", ws.readyState, sockId, false);
                        if (session !== activeSession || !session.active || session.ws !== ws) return;
                        if (!buffer || buffer.byteLength < HEADER_BYTES) {
                            session.active = false;
                            try { ws.close(); } catch (_) {}
                            return;
                        }
                        var view = new DataView(buffer);
                        var batch = {
                            docLo: view.getUint32(0, true),
                            docHi: view.getUint32(4, true),
                            connLo: view.getUint32(8, true),
                            connHi: view.getUint32(12, true),
                            editLo: view.getUint32(16, true),
                            editHi: view.getUint32(20, true),
                            payload: buffer.slice(HEADER_BYTES)
                        };
                        if ((batch.docLo === 0 && batch.docHi === 0) || (batch.editLo === 0 && batch.editHi === 0)) {
                            session.active = false;
                            try { ws.close(); } catch (_) {}
                            return;
                        }
                        session.queued.push(batch);
                        if (!session.rafScheduled) {
                            session.rafScheduled = true;
                            dAck("raf_sched", ws.readyState, sockId, false);
                            requestAnimationFrame(function() {
                                session.rafScheduled = false;
                                if (session !== activeSession || !session.active || session.ws !== ws) return;
                                flushSession(session);
                            });
                        }
                    },
                    function(err) {
                        dAck("conv_err", ws.readyState, sockId, true);
                        if (session === activeSession && session.active && session.ws === ws) {
                            session.active = false;
                            try { ws.close(); } catch (_) {}
                        }
                        throw err;
                    }
                );
            };
        }

        interp.waitForRequest = function(editsPath, requiredKey) {
            openSession(editsPath, requiredKey, 0);
        };
        interp.rafEdits = function(bytes) {
            // Unframed fallback disabled on Android: all mutations must carry (doc, conn, edit) header.
            if (activeSession && activeSession.active) {
                try { activeSession.ws.close(); } catch (_) {}
                activeSession.active = false;
            }
        };
        interp.flushQueuedBytes = function() {
            if (activeSession) flushSession(activeSession);
        };
        interp.markEditsFinished = function() {
            // ACKs are emitted per-batch with (doc_seq, conn_seq, edit_seq, status) inside flushSession.
        };
    })(window.interpreter);
"#;
    #[cfg(not(target_os = "android"))]
    let android_transport_script = "";
    #[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
    let diag_script = r#"
    // Diagnostic-only acknowledgement tracing wired directly into the active Android transport.
    (function() {
        var _dSeq = 0;
        var _dKindCount = Object.create(null);
        var _dStart = (typeof performance !== "undefined" && performance.now) ? performance.now() : Date.now();
        function dNow() { return Math.floor(((typeof performance !== "undefined" && performance.now) ? performance.now() : Date.now()) - _dStart); }
        function dLog(kind, rs, sock, force) {
            var k = (_dKindCount[kind] || 0) + 1;
            _dKindCount[kind] = k;
            if (!force && ((k & 63) !== 1)) return;
            _dSeq++;
            var s = (typeof sock === "number" && sock >= 0) ? sock : 0;
            var r = (typeof rs === "number" && rs >= 0) ? rs : 9;
            try { console.log("R7DIAG_ACK seq=" + _dSeq + " kind=" + kind + " rs=" + r + " sock=" + s + " mono_ms=" + dNow()); } catch (_) {}
        }
        window.__r7DiagAck = dLog;
        try {
            document.addEventListener("visibilitychange", function() {
                dLog("vis_chg", document.hidden ? 1 : 0, 0, true);
            });
        } catch (_) {}
    })();
"#;
    #[cfg(not(all(target_os = "android", feature = "lifecycle-diagnostics")))]
    let diag_script = "";

    format!(
        r#"
<script type="module">
    // Bring the sledgehammer code
    {SLEDGEHAMMER_JS}

    // And then extend it with our native bindings
    {NATIVE_JS}

    // The native interpreter extends the sledgehammer interpreter with a few extra methods that we use for IPC
    window.interpreter = new NativeInterpreter("{BASE_URI}", {headless});
{diag_script}{android_transport_script}
    // Wait for the page to load before sending the initialize message
    window.onload = function() {{
        let root_element = window.document.getElementById("{root_id}");
        if (root_element != null) {{
            window.interpreter.initialize(root_element);
            window.interpreter.sendIpcMessage("initialize");
        }}
        window.interpreter.waitForRequest("{edits_path}", "{expected_key}");
    }}
</script>
<script type="module">
    // Include the code for eval
    {NATIVE_EVAL_JS}
</script>
"#
    )
}

fn file_dialog_responder_sync(
    request: wry::http::Request<Vec<u8>>,
    responder: wry::RequestAsyncResponder,
) -> dioxus_core::Result<()> {
    // Handle the file dialog request
    // We can't use the body, just the headers
    let header = request
        .headers()
        .get("x-dioxus-data")
        .context("Failed to get x-dioxus-data header")?;

    let data_from_header = base64::Engine::decode(&BASE64_STANDARD, header.as_bytes())
        .context("Failed to decode x-dioxus-data header from base64")?;

    let file_dialog: FileDialogRequest = serde_json::from_slice(&data_from_header)
        .context("Failed to parse x-dioxus-data header as JSON")?;

    #[cfg(feature = "tokio_runtime")]
    tokio::spawn(async move {
        let file_list = file_dialog.get_file_event_async().await;
        _ = respond_to_file_dialog(file_dialog, file_list, responder);
    });

    #[cfg(not(feature = "tokio_runtime"))]
    {
        let file_list = file_dialog.get_file_event_sync();
        respond_to_file_dialog(file_dialog, file_list, responder)?;
    }

    Ok(())
}

fn respond_to_file_dialog(
    mut file_dialog: FileDialogRequest,
    file_list: Vec<PathBuf>,
    responder: wry::RequestAsyncResponder,
) -> dioxus_core::Result<()> {
    // Get the position of the entry we're updating, so we can insert new entries in the same place
    // If we can't find it, just append to the end. This is usually due to the input not being in a form element.
    let position_of_entry = file_dialog
        .values
        .iter()
        .position(|x| x.key == file_dialog.target_name)
        .unwrap_or(file_dialog.values.len());

    // Remove any existing entries
    file_dialog
        .values
        .retain(|x| x.key != file_dialog.target_name);

    // And then insert the new ones
    for path in file_list {
        let file = std::fs::metadata(&path).context("Failed to get file metadata")?;
        file_dialog.values.insert(
            position_of_entry,
            SerializedFormObject {
                key: file_dialog.target_name.clone(),
                text: None,
                file: Some(SerializedFileData {
                    size: file.len(),
                    last_modified: file
                        .modified()
                        .context("Failed to get file modified time")?
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis())
                        .unwrap_or_default() as _,
                    content_type: Some(
                        dioxus_asset_resolver::native::get_mime_from_ext(
                            path.extension().and_then(|s| s.to_str()),
                        )
                        .to_string(),
                    ),
                    contents: Default::default(),
                    path,
                }),
            },
        );
    }

    // And then respond with the updated file dialog
    let response_data = serde_json::to_vec(&file_dialog)
        .context("Failed to serialize FileDialogRequest to JSON")?;

    responder.respond(
        Response::builder()
            .status(StatusCode::OK)
            .header("Content-Type", "application/json")
            .body(response_data)
            .context("Failed to build response")?,
    );

    Ok(())
}
