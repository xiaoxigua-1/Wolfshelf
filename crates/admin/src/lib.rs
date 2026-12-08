//! Wolfshelf management app: game library editing, Wolf administration and
//! scraper settings.

rust_i18n::i18n!("../core/locales", fallback = "en");

pub use wolfshelf_core::{
    data, db, exe, images, runtime, scanner, scraper, settings, theme, util, wolf,
};

pub mod config;
pub mod games;
pub mod manage;
pub mod shell;
pub mod users;
pub mod wolf_admin;
