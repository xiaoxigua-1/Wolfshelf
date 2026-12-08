//! Wolfshelf browse app: library, game wall, detail pages, records and the
//! appearance/theme/hotkey settings.

rust_i18n::i18n!("../core/locales", fallback = "en");

// Re-export core modules so the moved GUI code keeps its `crate::data`-style
// paths.
pub use wolfshelf_core::{
    data, db, exe, images, runtime, scanner, scraper, settings, theme, user_store, util, wolf,
};
pub use wolfshelf_ui::scale as ui;

pub mod config;
pub mod library;
pub mod record;
pub mod root;
pub mod shell;
pub mod titlebar;
