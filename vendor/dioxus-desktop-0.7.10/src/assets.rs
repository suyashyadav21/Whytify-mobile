use dioxus_core::Callback;
use rustc_hash::{FxHashMap, FxHashSet};
use std::{
    cell::RefCell,
    fmt,
    rc::Rc,
    sync::{Arc, RwLock},
};
use wry::{
    http::{status::StatusCode, Request, Response},
    RequestAsyncResponder,
};

/// A request for an asset within dioxus-desktop.
pub type AssetRequest = Request<Vec<u8>>;

pub struct AssetHandler {
    f: Callback<(AssetRequest, RequestAsyncResponder)>,
}

/// Thread-safe index of registered custom asset handler names.
///
/// Only handler names (`String`) are shared with WebView worker threads;
/// the actual `!Send`/`!Sync` `Callback`s remain exclusively on the runtime thread.
#[derive(Clone, Default)]
pub struct RegisteredAssetHandlers {
    names: Arc<RwLock<FxHashSet<String>>>,
}

impl RegisteredAssetHandlers {
    #[allow(dead_code)]
    pub fn has_handler(&self, name: &str) -> bool {
        self.names
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains(name)
    }

    fn insert(&self, name: String) {
        self.names
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(name);
    }

    fn remove(&self, name: &str) {
        self.names
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(name);
    }
}

/// Owned, `Send`-safe custom asset request dispatched from a WebView worker thread
/// to the Dioxus runtime thread.
///
/// Dropping this without responding automatically replies with `503 Service Unavailable`
/// so synchronous platform bridges (such as Android `RequestAsyncResponder`) never hang
/// or panic on channel disconnect during shutdown or detachment.
pub struct PendingAssetRequest {
    pub generation: u64,
    pub name: String,
    pub request: Option<AssetRequest>,
    responder: Option<RequestAsyncResponder>,
}

impl fmt::Debug for PendingAssetRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingAssetRequest")
            .field("generation", &self.generation)
            .field("name", &self.name)
            .finish()
    }
}

impl PendingAssetRequest {
    pub fn new(
        generation: u64,
        name: String,
        request: AssetRequest,
        responder: RequestAsyncResponder,
    ) -> Self {
        Self {
            generation,
            name,
            request: Some(request),
            responder: Some(responder),
        }
    }

    pub fn into_parts(mut self) -> (String, Option<AssetRequest>, Option<RequestAsyncResponder>) {
        (
            std::mem::take(&mut self.name),
            self.request.take(),
            self.responder.take(),
        )
    }

    pub fn respond_status(mut self, status: StatusCode) {
        if let Some(responder) = self.responder.take() {
            responder.respond(Response::builder().status(status).body(Vec::new()).unwrap());
        }
    }
}

impl Drop for PendingAssetRequest {
    fn drop(&mut self) {
        if let Some(responder) = self.responder.take() {
            responder.respond(
                Response::builder()
                    .status(StatusCode::SERVICE_UNAVAILABLE)
                    .body(Vec::new())
                    .unwrap(),
            );
        }
    }
}

#[derive(Clone)]
pub struct AssetHandlerRegistry {
    handlers: Rc<RefCell<FxHashMap<String, AssetHandler>>>,
    registered: RegisteredAssetHandlers,
}

impl AssetHandlerRegistry {
    pub fn new() -> Self {
        AssetHandlerRegistry {
            handlers: Default::default(),
            registered: RegisteredAssetHandlers::default(),
        }
    }

    pub fn registered(&self) -> RegisteredAssetHandlers {
        self.registered.clone()
    }

    #[allow(dead_code)]
    pub fn has_handler(&self, name: &str) -> bool {
        self.handlers.borrow().contains_key(name)
    }

    pub fn try_handle_request(
        &self,
        name: &str,
        request: AssetRequest,
        responder: RequestAsyncResponder,
    ) -> Result<(), (AssetRequest, RequestAsyncResponder)> {
        // Clone the callback and drop the RefCell borrow before invoking user code
        // so re-entrant register_handler / remove_handler calls do not panic.
        let handler = self
            .handlers
            .borrow()
            .get(name)
            .map(|handler| handler.f.clone());
        if let Some(handler) = handler {
            handler.call((request, responder));
            Ok(())
        } else {
            Err((request, responder))
        }
    }

    #[allow(dead_code)]
    pub fn handle_request(
        &self,
        name: &str,
        request: AssetRequest,
        responder: RequestAsyncResponder,
    ) {
        let _ = self.try_handle_request(name, request, responder);
    }

    pub fn register_handler(
        &self,
        name: String,
        f: Callback<(AssetRequest, RequestAsyncResponder)>,
    ) {
        self.handlers
            .borrow_mut()
            .insert(name.clone(), AssetHandler { f });
        self.registered.insert(name);
    }

    pub fn remove_handler(&self, name: &str) -> Option<AssetHandler> {
        let removed = self.handlers.borrow_mut().remove(name);
        self.registered.remove(name);
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn registered_names_sync_across_worker_threads() {
        let registry = AssetHandlerRegistry::new();
        let shared = registry.registered();
        assert!(!shared.has_handler("art"));

        shared.insert("art".to_string());
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let shared = shared.clone();
                thread::spawn(move || {
                    for _ in 0..500 {
                        assert!(shared.has_handler("art"));
                        assert!(!shared.has_handler("missing"));
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }

        shared.remove("art");
        assert!(!shared.has_handler("art"));
    }

    #[test]
    fn register_replace_and_remove_sync_with_shared_index() {
        let mut dom = dioxus_core::VirtualDom::new(|| dioxus_core::VNode::empty());
        dom.rebuild_in_place();
        let registry = AssetHandlerRegistry::new();
        let shared = registry.registered();

        dom.in_scope(dioxus_core::ScopeId::ROOT, || {
            let cb1 = Callback::new(|(_req, _resp): (AssetRequest, RequestAsyncResponder)| {});
            let cb2 = Callback::new(|(_req, _resp): (AssetRequest, RequestAsyncResponder)| {});
            registry.register_handler("art".to_string(), cb1);
            assert!(registry.has_handler("art"));
            assert!(shared.has_handler("art"));

            // Replacement keeps the shared index active and drops the prior callback on runtime thread.
            registry.register_handler("art".to_string(), cb2);
            assert!(registry.has_handler("art"));
            assert!(shared.has_handler("art"));

            assert!(registry.remove_handler("art").is_some());
            assert!(!registry.has_handler("art"));
            assert!(!shared.has_handler("art"));
        });
    }
}
