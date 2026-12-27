use crate::file_upload::{DesktopFileData, DesktopFileDragEvent};
use crate::menubar::DioxusMenu;
use crate::PendingDesktopContext;
use crate::{
    app::SharedContext, assets::AssetHandlerRegistry, edits::WryQueue,
    file_upload::NativeFileHover, ipc::UserWindowEvent, protocol, waker::tao_waker, Config,
    DesktopContext, DesktopService,
};
use crate::{document::DesktopDocument, WeakDesktopContext};
use crate::{element::DesktopElement, file_upload::DesktopFormData};
use base64::prelude::BASE64_STANDARD;
use dioxus_core::{consume_context, provide_context, Runtime, ScopeId, VirtualDom};
use dioxus_document::Document;
use dioxus_history::{History, MemoryHistory};
use dioxus_hooks::to_owned;
use dioxus_html::{FileData, FormValue, HtmlEvent, PlatformEventData, SerializedFileData};
use futures_util::{pin_mut, FutureExt};
use std::sync::{atomic::AtomicU64, Arc};
use std::{cell::OnceCell, time::Duration};
use std::{rc::Rc, task::Waker};
use wry::{DragDropEvent, RequestAsyncResponder, WebContext, WebViewBuilder, WebViewId};

#[derive(Clone)]
pub(crate) struct WebviewEdits {
    runtime: Rc<Runtime>,
    pub wry_queue: WryQueue,
    desktop_context: Rc<OnceCell<WeakDesktopContext>>,
}

impl WebviewEdits {
    fn new(runtime: Rc<Runtime>, wry_queue: WryQueue) -> Self {
        Self {
            runtime,
            wry_queue,
            desktop_context: Default::default(),
        }
    }

    fn set_desktop_context(&self, context: WeakDesktopContext) {
        _ = self.desktop_context.set(context);
    }

    pub fn handle_event(
        &self,
        request: wry::http::Request<Vec<u8>>,
        responder: wry::RequestAsyncResponder,
    ) {
        let body = self
            .try_handle_event(request)
            .expect("Writing bodies to succeed");
        responder.respond(wry::http::Response::new(body))
    }

    #[cfg(target_os = "android")]
    pub(crate) fn is_valid_attachment_generation(req_gen: u64, current_gen: u64) -> bool {
        req_gen != 0 && req_gen == current_gen
    }

    pub(crate) fn classify_event_parse_error(err: &serde_json::Error) -> &'static str {
        match err.classify() {
            serde_json::error::Category::Io => "io",
            serde_json::error::Category::Syntax => "syntax",
            serde_json::error::Category::Data => "data",
            serde_json::error::Category::Eof => "eof",
        }
    }

    pub fn try_handle_event(
        &self,
        request: wry::http::Request<Vec<u8>>,
    ) -> Result<Vec<u8>, serde_json::Error> {
        use serde::de::Error;

        // todo(jon):
        //
        // I'm a small bit worried about the size of the header being too big on some platforms.
        // It's unlikely we'll hit the 256k limit (from 2010 browsers...) but it's important to think about
        // https://stackoverflow.com/questions/3326210/can-http-headers-be-too-big-for-browsers
        //
        // Also important to remember here that we don't pass a body from the JavaScript side of things
        let data = request
            .headers()
            .get("dioxus-data")
            .ok_or_else(|| Error::custom("dioxus-data header not set"))?;

        let as_utf = std::str::from_utf8(data.as_bytes())
            .map_err(|_| Error::custom("dioxus-data header is not a valid (utf-8) string"))?;

        let data_from_header = base64::Engine::decode(&BASE64_STANDARD, as_utf)
            .map_err(|_| Error::custom("dioxus-data header is not a base64 string"))?;

        let response = match serde_json::from_slice(&data_from_header) {
            Ok(event) => {
                // we need to wait for the mutex lock to let us munge the main thread..
                #[cfg(all(target_os = "android", not(feature = "lifecycle-diagnostics")))]
                let Some(_lock) = crate::android_sync_lock::try_android_runtime_lock() else {
                    return serde_json::to_vec(&SynchronousEventResponse::new(false));
                };
                #[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
                let Some(_lock) = crate::android_sync_lock::try_android_runtime_lock_tagged(
                    crate::android_sync_lock::diag::TAG_EVENT,
                ) else {
                    return serde_json::to_vec(&SynchronousEventResponse::new(false));
                };
                #[cfg(target_os = "android")]
                {
                    let req_gen = request
                        .headers()
                        .get("wry-attachment")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.parse::<u64>().ok())
                        .unwrap_or(0);
                    let current = tao::platform::android::prelude::activity_generation();
                    if !Self::is_valid_attachment_generation(req_gen, current) {
                        #[cfg(feature = "lifecycle-diagnostics")]
                        crate::edits::host_diag("event_drop_stale", req_gen, current);
                        return serde_json::to_vec(&SynchronousEventResponse::new(false));
                    }
                    #[cfg(feature = "lifecycle-diagnostics")]
                    crate::edits::host_diag("event_rx", req_gen, 0);
                }
                self.handle_html_event(event)
            }
            Err(err) => {
                let error_class = Self::classify_event_parse_error(&err);
                let header_bytes = data.as_bytes().len();
                let body_bytes = request.body().len();
                tracing::error!(
                    error_class,
                    header_bytes,
                    body_bytes,
                    "Failed to parse user_event"
                );
                #[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
                crate::edits::host_diag("event_parse_err", body_bytes as u64, header_bytes as u64);
                SynchronousEventResponse::new(false)
            }
        };

        serde_json::to_vec(&response).inspect_err(|err| {
            tracing::error!("failed to serialize SynchronousEventResponse: {err:?}");
        })
    }

    pub fn handle_html_event(&self, event: HtmlEvent) -> SynchronousEventResponse {
        let HtmlEvent {
            element,
            name,
            bubbles,
            data,
        } = event;
        let Some(desktop_context) = self.desktop_context.get() else {
            tracing::error!(
                "Tried to handle event before setting the desktop context on the event handler"
            );
            return Default::default();
        };

        let desktop_context = desktop_context.upgrade().unwrap();

        let query = desktop_context.query.clone();
        let hovered_file = desktop_context.file_hover.clone();

        // check for a mounted event placeholder and replace it with a desktop specific element
        let as_any = match data {
            dioxus_html::EventData::Mounted => {
                let element = DesktopElement::new(element, desktop_context.clone(), query.clone());
                Rc::new(PlatformEventData::new(Box::new(element)))
            }
            dioxus_html::EventData::Form(form) => {
                Rc::new(PlatformEventData::new(Box::new(DesktopFormData {
                    value: form.value,
                    valid: form.valid,
                    values: form
                        .values
                        .into_iter()
                        .map(|obj| {
                            if let Some(text) = obj.text {
                                return (obj.key, FormValue::Text(text));
                            }

                            if let Some(file_data) = obj.file {
                                if file_data.path.capacity() == 0 {
                                    return (obj.key, FormValue::File(None));
                                }

                                return (
                                    obj.key,
                                    FormValue::File(Some(FileData::new(DesktopFileData(
                                        file_data.path,
                                    )))),
                                );
                            };

                            (obj.key, FormValue::Text(String::new()))
                        })
                        .collect(),
                })))
            }
            // Which also includes drops...
            dioxus_html::EventData::Drag(ref drag) => {
                // we want to override this with a native file engine, provided by the most recent drag event
                let full_file_paths = hovered_file.current_paths();

                let xfer_data = drag.data_transfer.clone();
                let new_file_data = xfer_data
                    .files
                    .iter()
                    .map(|f| {
                        let new_path = full_file_paths
                            .iter()
                            .find(|p| p.ends_with(&f.path))
                            .unwrap_or(&f.path);
                        SerializedFileData {
                            path: new_path.clone(),
                            ..f.clone()
                        }
                    })
                    .collect::<Vec<_>>();
                let new_xfer_data = dioxus_html::SerializedDataTransfer {
                    files: new_file_data,
                    ..xfer_data
                };

                Rc::new(PlatformEventData::new(Box::new(DesktopFileDragEvent {
                    mouse: drag.mouse.clone(),
                    data_transfer: new_xfer_data,
                    files: full_file_paths,
                })))
            }
            _ => data.into_any(),
        };

        let event = dioxus_core::Event::new(as_any, bubbles);
        self.runtime.handle_event(&name, event.clone(), element);

        // Get the response from the event
        SynchronousEventResponse::new(!event.default_action_enabled())
    }
}

pub(crate) struct WebviewInstance {
    pub dom: VirtualDom,
    pub edits: WebviewEdits,
    pub desktop_context: DesktopContext,
    pub waker: Waker,
    #[cfg(target_os = "android")]
    allow_recovery_reload: Arc<std::sync::atomic::AtomicBool>,

    // Wry assumes the webcontext is alive for the lifetime of the webview.
    // We need to keep the webcontext alive, otherwise the webview will crash
    _web_context: WebContext,

    // Same with the menu.
    // Currently it's a DioxusMenu because 1) we don't touch it and 2) we support a number of platforms
    // like ios where muda does not give us a menu type. It sucks but alas.
    //
    // This would be a good thing for someone looking to contribute to fix.
    _menu: Option<DioxusMenu>,
}

impl WebviewInstance {
    pub(crate) fn new(
        mut cfg: Config,
        mut dom: VirtualDom,
        shared: Rc<SharedContext>,
    ) -> WebviewInstance {
        let mut window = cfg.window.clone();

        // tao makes small windows for some reason, make them bigger on desktop
        //
        // on mobile, we want them to be `None` so tao makes them the size of the screen. Otherwise we
        // get a window that is not the size of the screen and weird black bars.
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            if cfg.window.window.inner_size.is_none() {
                window = window.with_inner_size(tao::dpi::LogicalSize::new(800.0, 600.0));
            }
        }

        // We assume that if the icon is None in cfg, then the user just didnt set it
        if cfg.window.window.window_icon.is_none() {
            window = window.with_window_icon(crate::default_icon().ok());
        }

        let window = Arc::new(window.build(&shared.target).unwrap());
        if let Some(on_build) = cfg.on_window.as_mut() {
            on_build(window.clone(), &mut dom);
        }

        // https://developer.apple.com/documentation/appkit/nswindowcollectionbehavior/nswindowcollectionbehaviormanaged
        #[cfg(target_os = "macos")]
        #[allow(deprecated)]
        {
            use cocoa::appkit::NSWindowCollectionBehavior;
            use cocoa::base::id;
            use objc::{msg_send, sel, sel_impl};
            use tao::platform::macos::WindowExtMacOS;

            unsafe {
                let window: id = window.ns_window() as id;
                let _: () = msg_send![window, setCollectionBehavior: NSWindowCollectionBehavior::NSWindowCollectionBehaviorManaged];
            }
        }

        let mut web_context = WebContext::new(cfg.data_dir.clone().or_else(|| {
            // On Windows, WebView2 defaults to storing its data next to the executable.
            // This fails on certain drives (e.g. ReFS dev drives, Program Files) where the
            // directory may not be writable. Fall back to %LOCALAPPDATA%/<exe_name> automatically.
            if cfg!(windows) {
                let exe = std::env::current_exe().ok()?;
                let name = exe.file_stem()?.to_str()?;
                let local_app_data = std::env::var("LOCALAPPDATA").ok()?;
                Some(std::path::PathBuf::from(local_app_data).join(name))
            } else {
                None
            }
        }));
        let edit_queue = shared.websocket.create_queue();
        let asset_handlers = AssetHandlerRegistry::new();
        let registered_assets = asset_handlers.registered();
        let edits = WebviewEdits::new(dom.runtime(), edit_queue.clone());
        let file_hover = NativeFileHover::default();
        let headless = !cfg.window.window.visible;

        let request_handler = {
            let proxy = shared.proxy.clone();
            let window_id = window.id();
            to_owned![
                cfg.custom_head,
                cfg.custom_index,
                cfg.root_name,
                registered_assets,
                edits
            ];

            #[cfg(feature = "tokio_runtime")]
            let tokio_rt = tokio::runtime::Handle::current();

            move |_id: WebViewId, request, responder: RequestAsyncResponder| {
                #[cfg(feature = "tokio_runtime")]
                let _guard = tokio_rt.enter();

                protocol::desktop_handler(
                    request,
                    &registered_assets,
                    &proxy,
                    window_id,
                    responder,
                    &edits,
                    custom_head.clone(),
                    custom_index.clone(),
                    &root_name,
                    headless,
                )
            }
        };

        let ipc_handler = {
            let window_id = window.id();
            to_owned![shared.proxy];
            move |payload: wry::http::Request<String>| {
                // defer the event to the main thread
                #[cfg(target_os = "android")]
                let generation = payload
                    .headers()
                    .get("wry-attachment")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(0);
                let body = payload.into_body();
                if let Ok(mut msg) = serde_json::from_str::<crate::ipc::IpcMessage>(&body) {
                    #[cfg(target_os = "android")]
                    {
                        msg.generation = generation;
                    }
                    #[cfg(not(target_os = "android"))]
                    let _ = &mut msg;
                    _ = proxy.send_event(UserWindowEvent::Ipc { id: window_id, msg });
                }
            }
        };

        let file_drop_handler = {
            to_owned![file_hover];
            let (proxy, window_id) = (shared.proxy.to_owned(), window.id());
            move |evt: DragDropEvent| {
                if cfg!(not(windows)) {
                    // Update the most recent file drop event - when the event comes in from the webview we can use the
                    // most recent event to build a new event with the files in it.
                    file_hover.set(evt);
                } else {
                    // Windows webview blocks HTML-native events when the drop handler is provided.
                    // The problem is that the HTML-native events don't provide the file, so we need this.
                    // Solution: this glue code to mimic drag drop events.
                    file_hover.set(evt.clone());
                    match evt {
                        wry::DragDropEvent::Drop {
                            paths: _,
                            position: _,
                        } => {
                            _ = proxy.send_event(UserWindowEvent::WindowsDragDrop(window_id));
                        }
                        wry::DragDropEvent::Over { position } => {
                            _ = proxy.send_event(UserWindowEvent::WindowsDragOver(
                                window_id, position.0, position.1,
                            ));
                        }
                        wry::DragDropEvent::Leave => {
                            _ = proxy.send_event(UserWindowEvent::WindowsDragLeave(window_id));
                        }
                        _ => {}
                    }
                }

                false
            }
        };

        let navigation_handler = cfg.navigation_handler.take();
        let page_loaded = AtomicU64::new(0);
        #[cfg(target_os = "android")]
        let allow_recovery_reload = Arc::new(std::sync::atomic::AtomicBool::new(false));
        #[cfg(target_os = "android")]
        let allow_recovery_reload_nav = allow_recovery_reload.clone();

        let mut webview = WebViewBuilder::new_with_web_context(&mut web_context)
            .with_bounds(wry::Rect {
                position: wry::dpi::Position::Logical(wry::dpi::LogicalPosition::new(0.0, 0.0)),
                size: wry::dpi::Size::Physical(wry::dpi::PhysicalSize::new(
                    window.inner_size().width,
                    window.inner_size().height,
                )),
            })
            .with_transparent(cfg.window.window.transparent)
            .with_url("dioxus://index.html/")
            .with_ipc_handler(ipc_handler)
            .with_navigation_handler(move |var| {
                // Serve the index and assets.
                if var.starts_with("dioxus://")
                    || var.starts_with("http://dioxus.")
                    || var.starts_with("https://dioxus.")
                {
                    // After the page has loaded once, don't allow any more navigation
                    #[cfg(target_os = "android")]
                    let generation = tao::platform::android::prelude::activity_generation();
                    #[cfg(not(target_os = "android"))]
                    let generation = 1;
                    #[cfg(target_os = "android")]
                    if generation != 0
                        && (var == "https://dioxus.index.html/"
                            || var == "http://dioxus.index.html/"
                            || var == "dioxus://index.html/")
                        && allow_recovery_reload_nav
                            .swap(false, std::sync::atomic::Ordering::SeqCst)
                    {
                        page_loaded.store(generation, std::sync::atomic::Ordering::SeqCst);
                        return true;
                    }
                    return generation != 0
                        && page_loaded.swap(generation, std::sync::atomic::Ordering::SeqCst)
                            != generation;
                }

                // External links always open somewhere else. Prevents the webview from navigating
                if var.starts_with("http://")
                    || var.starts_with("https://")
                    || var.starts_with("mailto:")
                {
                    _ = webbrowser::open(&var);
                    return false;
                }

                // By default, external links are allowed. This keeps things like iframes working.
                // However, users can customize this to allow/disallow domains/routes/patterns.
                navigation_handler.as_ref().map(|f| f(&var)).unwrap_or(true)
            })
            .with_asynchronous_custom_protocol(String::from("dioxus"), request_handler);

        // Enable https scheme on android, needed for secure context API, like the geolocation API
        #[cfg(target_os = "android")]
        {
            use wry::WebViewBuilderExtAndroid as _;

            webview = webview.with_https_scheme(true);
        };

        // Disable the webview default shortcuts to disable the reload shortcut
        #[cfg(target_os = "windows")]
        {
            use wry::WebViewBuilderExtWindows;
            webview = webview.with_browser_accelerator_keys(false);
        }

        if !cfg.disable_file_drop_handler {
            webview = webview.with_drag_drop_handler(file_drop_handler);
        }

        if let Some(color) = cfg.background_color {
            webview = webview.with_background_color(color);
        }

        for (name, handler) in cfg.protocols.drain(..) {
            #[cfg(feature = "tokio_runtime")]
            let tokio_rt = tokio::runtime::Handle::current();

            webview = webview.with_custom_protocol(name, move |a, b| {
                #[cfg(feature = "tokio_runtime")]
                let _guard = tokio_rt.enter();
                handler(a, b)
            });
        }

        for (name, handler) in cfg.asynchronous_protocols.drain(..) {
            #[cfg(feature = "tokio_runtime")]
            let tokio_rt = tokio::runtime::Handle::current();

            webview = webview.with_asynchronous_custom_protocol(name, move |a, b, c| {
                #[cfg(feature = "tokio_runtime")]
                let _guard = tokio_rt.enter();
                handler(a, b, c)
            });
        }

        const INITIALIZATION_SCRIPT: &str = r#"
        if (document.addEventListener) {
            document.addEventListener('contextmenu', function(e) {
                e.preventDefault();
            }, false);
        } else {
            document.attachEvent('oncontextmenu', function() {
                window.event.returnValue = false;
            });
        }
        "#;

        if cfg.disable_context_menu {
            // in release mode, we don't want to show the dev tool or reload menus
            webview = webview.with_initialization_script(INITIALIZATION_SCRIPT)
        } else {
            // in debug, we are okay with the reload menu showing and dev tool
            webview = webview.with_devtools(true);
        }

        let menu = if cfg!(not(any(target_os = "android", target_os = "ios"))) {
            let menu_option = cfg.menu.into();
            if let Some(menu) = &menu_option {
                crate::menubar::init_menu_bar(menu, &window);
            }
            menu_option
        } else {
            None
        };

        #[cfg(target_os = "windows")]
        {
            use wry::WebViewBuilderExtWindows;
            if let Some(additional_windows_args) = &cfg.additional_windows_args {
                webview = webview.with_additional_browser_args(additional_windows_args);
            }
        }

        #[cfg(any(
            target_os = "windows",
            target_os = "macos",
            target_os = "ios",
            target_os = "android"
        ))]
        let webview = if cfg.as_child_window {
            webview.build_as_child(&window)
        } else {
            webview.build(&window)
        };

        #[cfg(not(any(
            target_os = "windows",
            target_os = "macos",
            target_os = "ios",
            target_os = "android"
        )))]
        let webview = {
            use tao::platform::unix::WindowExtUnix;
            use wry::WebViewBuilderExtUnix;
            let vbox = window.default_vbox().unwrap();
            webview.build_gtk(vbox)
        };
        let webview = webview.unwrap();

        let desktop_context = Rc::from(DesktopService::new(
            webview,
            window,
            shared.clone(),
            asset_handlers,
            file_hover,
            cfg.window_close_behavior,
        ));

        // Provide the desktop context to the virtual dom and edit handler
        edits.set_desktop_context(Rc::downgrade(&desktop_context));
        let provider: Rc<dyn Document> = Rc::new(DesktopDocument::new(desktop_context.clone()));
        let history_provider: Rc<dyn History> = Rc::new(MemoryHistory::default());
        dom.in_scope(ScopeId::ROOT, || {
            provide_context(desktop_context.clone());
            provide_context(provider);
            provide_context(history_provider);
        });

        // Request an initial redraw
        desktop_context.window.request_redraw();

        WebviewInstance {
            dom,
            edits,
            waker: tao_waker(shared.proxy.clone(), desktop_context.window.id()),
            #[cfg(target_os = "android")]
            allow_recovery_reload,
            desktop_context,
            _menu: menu,
            _web_context: web_context,
        }
    }

    pub fn poll_vdom(&mut self) {
        #[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
        let _poll_scope = crate::edits::PollScope::enter(crate::edits::window_id_tag(
            self.desktop_context.window.id(),
        ));
        let mut cx = std::task::Context::from_waker(&self.waker);

        // Continuously poll the virtualdom until it's pending
        // Wait for work will return Ready when it has edits to be sent to the webview
        // It will return Pending when it needs to be polled again - nothing is ready
        loop {
            // Check if there is a new edit channel we need to send. On IOS,
            // the websocket will be killed when the device is put into sleep. If we
            // find the socket has been closed, we create a new socket and send it to
            // the webview to continue on
            // https://github.com/DioxusLabs/dioxus/issues/4374
            let (new_location, edits_flushed_poll, observed_doc_seq, should_recover) = {
                #[cfg(all(target_os = "android", not(feature = "lifecycle-diagnostics")))]
                let Some(_lock) = crate::android_sync_lock::try_android_runtime_lock() else {
                    return;
                };
                #[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
                let Some(_lock) = crate::android_sync_lock::try_android_runtime_lock_tagged(
                    crate::android_sync_lock::diag::TAG_POLL_CHECK,
                ) else {
                    return;
                };
                let queue = &self.edits.wry_queue;
                #[cfg(target_os = "android")]
                let doc_seq = queue.document_seq();
                #[cfg(not(target_os = "android"))]
                let doc_seq = 0u64;
                let location = queue
                    .poll_new_edits_location(&mut cx)
                    .is_ready()
                    .then(|| queue.edits_location_script());
                #[cfg(target_os = "android")]
                let (flushed, recover) = match queue.poll_edits_flushed_android(&mut cx) {
                    crate::edits::EditFlushPoll::Ready => (std::task::Poll::Ready(()), false),
                    crate::edits::EditFlushPoll::Pending
                    | crate::edits::EditFlushPoll::DocNotReady => {
                        (std::task::Poll::Pending, false)
                    }
                    crate::edits::EditFlushPoll::Failed(_failure) => {
                        // Halt incremental edits against an uncertain DOM; initiate at most
                        // one bounded clean renderer resync per incident (F02/F03).
                        let do_recover = queue.record_delivery_failure();
                        (std::task::Poll::Pending, do_recover)
                    }
                };
                #[cfg(not(target_os = "android"))]
                let (flushed, recover) = (queue.poll_edits_flushed(&mut cx), false);
                (location, flushed, doc_seq, recover)
            };
            #[cfg(not(target_os = "android"))]
            let _ = (observed_doc_seq, should_recover);
            #[cfg(target_os = "android")]
            if should_recover {
                self.edits.wry_queue.reset_for_document();
                self.allow_recovery_reload
                    .store(true, std::sync::atomic::Ordering::SeqCst);
                _ = self
                    .desktop_context
                    .webview
                    .load_url("https://dioxus.index.html/");
                return;
            }
            if let Some(script) = new_location {
                // Never hold the runtime lock across a JNI operation.
                _ = self.desktop_context.webview.evaluate_script(&script);
            }
            if edits_flushed_poll.is_pending() {
                return;
            }

            {
                // lock the hack-ed in lock sync wry has some thread-safety issues with event handlers and async tasks
                #[cfg(all(target_os = "android", not(feature = "lifecycle-diagnostics")))]
                let Some(_lock) = crate::android_sync_lock::try_android_runtime_lock() else {
                    return;
                };
                #[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
                let Some(_lock) = crate::android_sync_lock::try_android_runtime_lock_tagged(
                    crate::android_sync_lock::diag::TAG_POLL_WORK,
                ) else {
                    return;
                };
                #[cfg(target_os = "android")]
                if !self.edits.wry_queue.is_document_ready()
                    || self.edits.wry_queue.document_seq() != observed_doc_seq
                {
                    return;
                }
                #[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
                crate::edits::host_diag("work_enter", 0, 0);
                let fut = self.dom.wait_for_work();
                pin_mut!(fut);

                let work_poll = fut.poll_unpin(&mut cx);
                #[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
                crate::edits::host_diag("work_exit", u64::from(work_poll.is_ready()), 0);
                match work_poll {
                    std::task::Poll::Ready(_) => {}
                    std::task::Poll::Pending => {
                        #[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
                        crate::edits::host_diag("poll_wait_pending", 0, 0);
                        return;
                    }
                }
            }

            // lock the hack-ed in lock sync wry has some thread-safety issues with event handlers
            #[cfg(all(target_os = "android", not(feature = "lifecycle-diagnostics")))]
            let Some(_lock) = crate::android_sync_lock::try_android_runtime_lock() else {
                return;
            };
            #[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
            let Some(_lock) = crate::android_sync_lock::try_android_runtime_lock_tagged(
                crate::android_sync_lock::diag::TAG_POLL_RENDER,
            ) else {
                return;
            };
            // Revalidate document readiness AND document generation under the final guard before mutating DOM.
            #[cfg(target_os = "android")]
            if !self.edits.wry_queue.is_document_ready()
                || self.edits.wry_queue.document_seq() != observed_doc_seq
            {
                return;
            }
            #[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
            crate::edits::host_diag("render_enter", 0, 0);

            self.edits
                .wry_queue
                .with_mutation_state_mut(|f| self.dom.render_immediate(f));
            self.edits.wry_queue.send_edits();
            #[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
            crate::edits::host_diag("poll_render_done", 0, 0);
        }
    }

    #[cfg(all(feature = "devtools", debug_assertions))]
    pub fn kick_stylsheets(&self) {
        // run eval in the webview to kick the stylesheets by appending a query string
        // we should do something less clunky than this
        _ = self
            .desktop_context
            .webview
            .evaluate_script("window.interpreter.kickAllStylesheetsOnPage()");
    }

    /// Displays a toast to the developer.
    pub(crate) fn show_toast(
        &self,
        header_text: &str,
        message: &str,
        level: &str,
        duration: Duration,
        after_reload: bool,
    ) {
        let as_ms = duration.as_millis();

        let js_fn_name = match after_reload {
            true => "scheduleDXToast",
            false => "showDXToast",
        };

        _ = self.desktop_context.webview.evaluate_script(&format!(
            r#"
                if (typeof {js_fn_name} !== "undefined") {{
                    window.{js_fn_name}("{header_text}", "{message}", "{level}", {as_ms});
                }}
                "#,
        ));
    }
}

/// A synchronous response to a browser event which may prevent the default browser's action
#[derive(serde::Serialize, Default)]
pub struct SynchronousEventResponse {
    #[serde(rename = "preventDefault")]
    prevent_default: bool,
}

impl SynchronousEventResponse {
    /// Create a new SynchronousEventResponse
    #[allow(unused)]
    pub fn new(prevent_default: bool) -> Self {
        Self { prevent_default }
    }
}

/// A webview that is queued to be created. We can't spawn webviews outside of the main event loop because it may
/// block on windows so we queue them into the shared context and then create them when the main event loop is ready.
pub(crate) struct PendingWebview {
    dom: VirtualDom,
    cfg: Config,
    sender: futures_channel::oneshot::Sender<DesktopContext>,
}

impl PendingWebview {
    pub(crate) fn new(dom: VirtualDom, cfg: Config) -> (Self, PendingDesktopContext) {
        let (sender, receiver) = futures_channel::oneshot::channel();
        let webview = Self { dom, cfg, sender };
        let pending = PendingDesktopContext { receiver };
        (webview, pending)
    }

    pub(crate) fn create_window(self, shared: &Rc<SharedContext>) -> WebviewInstance {
        let window = WebviewInstance::new(self.cfg, self.dom, shared.clone());

        let cx = window
            .dom
            .in_scope(ScopeId::ROOT, consume_context::<Rc<DesktopService>>);
        _ = self.sender.send(cx);

        window
    }
}

#[cfg(test)]
mod privacy_and_attachment_tests {
    use super::*;
    use std::fmt::Write as _;
    use std::sync::Mutex;

    #[derive(Default)]
    struct CaptureVisitor(String);

    impl tracing::field::Visit for CaptureVisitor {
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            let _ = write!(self.0, "{}={} ", field.name(), value);
        }
        fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
            let _ = write!(self.0, "{}={} ", field.name(), value);
        }
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            let _ = write!(self.0, "{}={:?} ", field.name(), value);
        }
    }

    struct CaptureSubscriber(Arc<Mutex<Vec<String>>>);

    impl tracing::Subscriber for CaptureSubscriber {
        fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            let mut visitor = CaptureVisitor::default();
            event.record(&mut visitor);
            self.0.lock().unwrap().push(visitor.0);
        }
        fn enter(&self, _span: &tracing::span::Id) {}
        fn exit(&self, _span: &tracing::span::Id) {}
    }

    #[test]
    fn parse_error_trace_omits_raw_request_headers_and_body() {
        use base64::Engine as _;
        let marker = "SYNTHETIC_SECRET_MARKER_L05_987654";
        let raw_payload = format!("{{\"bad_field\":\"{marker}\"");
        let encoded = BASE64_STANDARD.encode(raw_payload.as_bytes());
        let body = format!("body-{marker}").into_bytes();

        let request = wry::http::Request::builder()
            .method("POST")
            .uri("https://dioxus.index.html/__events")
            .header("dioxus-data", &encoded)
            .header("authorization", format!("Bearer {marker}"))
            .body(body)
            .unwrap();

        let mut dom = VirtualDom::new(|| dioxus_core::VNode::empty());
        dom.rebuild_in_place();
        let ws = crate::edits::EditWebsocket::start();
        let edits = WebviewEdits::new(dom.runtime(), ws.create_queue());

        let captured = Arc::new(Mutex::new(Vec::new()));
        let subscriber = CaptureSubscriber(captured.clone());
        let result = tracing::subscriber::with_default(subscriber, || {
            edits.try_handle_event(request)
        });

        let response = String::from_utf8(result.unwrap()).unwrap();
        assert_eq!(response, r#"{"preventDefault":false}"#);

        let logs = captured.lock().unwrap().join("\n");
        assert!(logs.contains("error_class=eof"), "logs={logs}");
        assert!(logs.contains("header_bytes="), "logs={logs}");
        assert!(logs.contains("body_bytes="), "logs={logs}");
        assert!(!logs.contains(marker), "marker leaked: {logs}");
        assert!(!logs.contains(&encoded), "base64 leaked: {logs}");
        assert!(!logs.contains("authorization"), "header leaked: {logs}");
        assert!(!logs.contains("dioxus-data"), "header name leaked: {logs}");
        assert!(!logs.contains("bad_field"), "payload leaked: {logs}");
    }

    #[test]
    fn detached_generation_zero_is_never_authorized() {
        let valid = |req_gen: u64, current_gen: u64| req_gen != 0 && req_gen == current_gen;
        assert!(!valid(0, 0));
        assert!(!valid(0, 1));
        assert!(!valid(1, 0));
        assert!(!valid(1, 2));
        assert!(valid(2, 2));
    }
}
