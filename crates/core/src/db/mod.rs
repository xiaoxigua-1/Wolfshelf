//! SQLite persistence.
//!
//! Only the browse app stores data in SQLite (play history, play state and
//! collections). Game definitions live in the admin app's TOML file. Async
//! queries run on the shared tokio runtime via `crate::runtime::block_on`
//! inside `cx.background_spawn`.

pub mod client;
pub mod client_collections;

pub use client::*;
pub use client_collections::*;

/// Path of the client database (play history, play state and collections).
pub fn client_db_path() -> std::path::PathBuf {
    crate::settings::Settings::config_path()
        .and_then(|p| p.parent().map(|d| d.join("wolfshelf-client.db")))
        .unwrap_or_else(|| std::path::PathBuf::from("wolfshelf-client.db"))
}
