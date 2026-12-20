//! Library screens: `/library/:tab`, `/playlist/:id` and the sidebar playlist list.

pub mod actions;
pub mod cover;
mod downloads_tab;
pub mod duplicates;
pub mod export;
pub mod logic;
pub mod new_dialog;
pub mod page;
pub mod playlist_page;
pub mod playlists_tab;
pub mod sidebar_list;
pub mod smart;
pub mod song_tabs;
pub mod tabs;
pub mod title_editor;

pub fn local_tab_label() -> String {
    if cfg!(target_os = "android") {
        crate::i18n::t("library.tab.local.android")
    } else {
        crate::i18n::t("library.tab.local")
    }
}

pub fn local_empty_title() -> String {
    if cfg!(target_os = "android") {
        crate::i18n::t("library.empty.local.title.android")
    } else {
        crate::i18n::t("library.empty.local.title")
    }
}

pub fn local_add_files_label() -> String {
    if cfg!(target_os = "android") {
        crate::i18n::t("library.local.add_file")
    } else {
        crate::i18n::t("library.add.local")
    }
}

pub fn local_add_folder_label() -> String {
    if cfg!(target_os = "android") {
        crate::i18n::t("library.local.add_folder")
    } else {
        crate::i18n::t("library.add.local_folder")
    }
}

pub use duplicates::DuplicatesPage;
pub use new_dialog::open_new_playlist;
pub use page::Library;
pub use playlist_page::Playlist;
pub use sidebar_list::SidebarPlaylists;
pub use smart::SmartPlaylistPage as SmartPlaylist;
