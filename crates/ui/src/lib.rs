//! Shared UI building blocks used by both Wolfshelf GUIs.

rust_i18n::i18n!("../core/locales", fallback = "en");

pub mod file_picker;
mod format;
pub mod scale;
pub mod titlebar;
mod widgets;
pub mod window;

pub use format::*;
pub use widgets::*;
