//! One module per screen. The shell owns `shell`; other milestones add theirs here.

pub mod album;
#[cfg(target_os = "android")]
pub mod android_poc;
pub mod artist;
pub mod discord;
pub mod downloads;
pub mod home;
pub mod import;
pub mod library;
pub mod listen;
pub mod mobile;
pub mod onboarding;
pub mod player;
pub mod podcasts;
pub mod radio;
pub mod search;
pub mod settings;
pub mod share;
pub mod shell;
pub mod stats;
pub mod store_health;
pub mod tracks;
