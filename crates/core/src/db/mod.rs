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

use std::path::{Path, PathBuf};

/// Path of a Wolf profile's client database. One database per Wolf profile
/// keeps each user's play history, status and collections separate.
pub fn client_db_path_for(profile_id: Option<&str>) -> std::path::PathBuf {
    let base = crate::settings::Settings::config_path()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    let name = match profile_id.filter(|id| !id.trim().is_empty()) {
        Some(id) => format!("wolfshelf-client-{}.db", crate::util::short_hash(id)),
        None => "wolfshelf-client.db".to_string(),
    };
    base.join(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_profile_gets_its_own_database() {
        let a = client_db_path_for(Some("profile-a"));
        let b = client_db_path_for(Some("profile-b"));
        assert_ne!(a, b);
        assert_eq!(a, client_db_path_for(Some("profile-a")));
        assert_ne!(a.file_name(), b.file_name());
        assert!(a.to_string_lossy().contains("wolfshelf-client-"));
        assert_eq!(
            client_db_path_for(None).file_name().unwrap(),
            "wolfshelf-client.db"
        );
        assert_eq!(client_db_path_for(Some("  ")), client_db_path_for(None));
    }
}
