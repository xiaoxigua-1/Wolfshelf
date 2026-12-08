//! Shared core: data types, persistence, Wolf integration, scrapers and the
//! tokio runtime used by both Wolfshelf GUIs.

rust_i18n::i18n!("locales", fallback = "en");

pub mod admin_store;
pub mod data;
pub mod db;
pub mod exe;
pub mod images;
pub mod ops;
pub mod password;
pub mod runtime;
pub mod scanner;
pub mod scraper;
pub mod settings;
pub mod theme;
pub mod user_store;
pub mod util;
pub mod wolf;
