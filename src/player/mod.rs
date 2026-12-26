//! Playback: the pure queue state machine lives in `queue`; `engine` is the bridge to the single
//! hidden `<audio>` element, `controller` owns playback state and the public transport API,
//! `session` saves/restores the queue and `media_keys` connects the Windows media overlay.
pub mod queue;

pub mod ab_loop;
pub mod controller;
pub mod device_watch;
pub mod effects;
pub mod engine;
mod events;
mod loader;
#[cfg(any(target_os = "android", test))]
pub(crate) mod native_bridge;
pub use loader::UNAVAILABLE_RADIO;
#[cfg(target_os = "android")]
pub use loader::{
    known_android_uri_ids, register_android_uri, register_android_uris, try_register_android_uris,
};
pub mod media_keys;
pub mod policy;
mod queue_edit;
mod radio;
#[cfg(any(target_os = "android", test))]
pub mod runtime;
pub mod session;
pub mod sleep;
pub mod state;
