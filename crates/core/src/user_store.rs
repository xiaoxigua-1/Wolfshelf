//! Per-user client state stored as a small TOML file.
//!
//! Each Wolf profile gets its own `user-<hash>.toml` holding the
//! password digest, collections and collection membership. These are small,
//! frequently-read values, so a TOML file beats opening SQLite: unlocking a
//! user only reads a few hundred bytes.
//!
//! SQLite is reserved for the play records (sessions and per-game play state),
//! which grow over time.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::data::Collection;

/// confy app name; the default user files live in the client's config dir.
const APP: &str = "wolfshelf";
/// Overrides the directory holding the per-user TOML files.
const ENV_CONFIG_DIR: &str = "WOLFSHELF_USER_CONFIG_DIR";

/// A game's membership in a collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Membership {
    pub game_id: String,
    pub collection_id: String,
}

/// Per-user client state.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UserSettings {
    /// PBKDF2 digest (see [`crate::password`]); `None` = no password.
    pub password_hash: Option<String>,
    /// User-defined collections.
    pub collections: Vec<Collection>,
    /// game ↔ collection membership pairs.
    pub membership: Vec<Membership>,
}

impl UserSettings {
    /// Path of a user's cache directory.
    ///
    /// The client writes its own config directory, while the admin app (often a
    /// container with the client's config mounted in) can point elsewhere with
    /// `WOLFSHELF_USER_CONFIG_DIR`.
    pub fn config_dir() -> std::path::PathBuf {
        resolve_config_dir(std::env::var(ENV_CONFIG_DIR).ok().as_deref())
    }

    /// Config file for a Wolf profile id: `user-<hash>.toml`.
    pub fn config_path(profile_id: &str) -> std::path::PathBuf {
        let hash = crate::util::short_hash(profile_id);
        Self::config_dir().join(format!("user-{hash}.toml"))
    }

    /// Load a user's settings, falling back to defaults on any error.
    pub fn load(profile_id: &str) -> Self {
        confy::load_path(Self::config_path(profile_id)).unwrap_or_default()
    }

    /// Persist a user's settings (best-effort; errors are logged).
    pub fn save(&self, profile_id: &str) {
        if let Err(err) = confy::store_path(Self::config_path(profile_id), self) {
            log::error!("failed to save user config: {err}");
        }
    }

    /// Remove a user's settings file entirely (used when the profile is deleted).
    pub fn delete(profile_id: &str) {
        let _ = std::fs::remove_file(Self::config_path(profile_id));
    }

    /// Load, mutate and save in one step.
    pub fn update(profile_id: &str, change: impl FnOnce(&mut Self)) {
        let mut settings = Self::load(profile_id);
        change(&mut settings);
        settings.save(profile_id);
    }

    /// The stored password digest, if the user has a password.
    pub fn password_hash(&self) -> Option<&str> {
        self.password_hash
            .as_deref()
            .filter(|hash| !hash.is_empty())
    }

    /// Collections ordered by their manual sort key.
    pub fn ordered_collections(&self) -> Vec<Collection> {
        let mut collections = self.collections.clone();
        collections.sort_by(|a, b| (a.sort, &a.name).cmp(&(b.sort, &b.name)));
        collections
    }

    /// Membership as `game_id` → set of collection ids.
    pub fn membership_map(&self) -> std::collections::HashMap<String, HashSet<String>> {
        let mut map: std::collections::HashMap<String, HashSet<String>> =
            std::collections::HashMap::new();
        for pair in &self.membership {
            map.entry(pair.game_id.clone())
                .or_default()
                .insert(pair.collection_id.clone());
        }
        map
    }
}

/// Pick the user config directory: the env override when set, otherwise the
/// client's config directory.
fn resolve_config_dir(override_dir: Option<&str>) -> std::path::PathBuf {
    if let Some(dir) = override_dir.filter(|dir| !dir.trim().is_empty()) {
        return std::path::PathBuf::from(dir);
    }
    confy::get_configuration_file_path(APP, None)
        .ok()
        .and_then(|path| path.parent().map(std::path::Path::to_path_buf))
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

/// Create a collection appended at the end of both orders.
pub fn create_collection(profile_id: &str, name: &str) -> Collection {
    let mut created = None;
    UserSettings::update(profile_id, |settings| {
        let id = format!(
            "col-{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        );
        let sort = settings
            .collections
            .iter()
            .map(|c| c.sort)
            .max()
            .unwrap_or(0)
            + 1;
        let nav_sort = settings
            .collections
            .iter()
            .map(|c| c.nav_sort)
            .max()
            .unwrap_or(0)
            + 1;
        let collection = Collection {
            id,
            name: name.to_string(),
            sort,
            sort_by: "name".to_string(),
            nav_sort,
        };
        settings.collections.push(collection.clone());
        created = Some(collection);
    });
    created.expect("collection is always created")
}

/// Rename a collection.
pub fn rename_collection(profile_id: &str, id: &str, name: &str) {
    UserSettings::update(profile_id, |settings| {
        if let Some(collection) = settings.collections.iter_mut().find(|c| c.id == id) {
            collection.name = name.to_string();
        }
    });
}

/// Delete a collection and its memberships.
pub fn delete_collection(profile_id: &str, id: &str) {
    UserSettings::update(profile_id, |settings| {
        settings.collections.retain(|c| c.id != id);
        settings.membership.retain(|m| m.collection_id != id);
    });
}

/// Persist a collection's wall sort mode.
pub fn set_collection_sort(profile_id: &str, id: &str, sort_by: &str) {
    UserSettings::update(profile_id, |settings| {
        if let Some(collection) = settings.collections.iter_mut().find(|c| c.id == id) {
            collection.sort_by = sort_by.to_string();
        }
    });
}

/// Persist the wall order of collections (by the given id order).
pub fn reorder_collections(profile_id: &str, ids: &[String]) {
    set_positions(profile_id, ids, |c, position| c.sort = position);
}

/// Persist explicit wall positions (gaps allowed for the All games slot).
pub fn reorder_collection_positions(profile_id: &str, positions: &[(String, i64)]) {
    UserSettings::update(profile_id, |settings| {
        for (id, position) in positions {
            if let Some(collection) = settings.collections.iter_mut().find(|c| &c.id == id) {
                collection.sort = *position;
            }
        }
    });
}

/// Persist the nav-only order of collections.
pub fn reorder_nav_collections(profile_id: &str, ids: &[String]) {
    set_positions(profile_id, ids, |c, position| c.nav_sort = position);
}

fn set_positions(profile_id: &str, ids: &[String], set: impl Fn(&mut Collection, i64)) {
    UserSettings::update(profile_id, |settings| {
        for (position, id) in ids.iter().enumerate() {
            if let Some(collection) = settings.collections.iter_mut().find(|c| &c.id == id) {
                set(collection, position as i64);
            }
        }
    });
}

/// Add a game to a collection (idempotent).
pub fn add_game_to_collection(profile_id: &str, game_id: &str, collection_id: &str) {
    UserSettings::update(profile_id, |settings| {
        let pair = Membership {
            game_id: game_id.to_string(),
            collection_id: collection_id.to_string(),
        };
        if !settings.membership.contains(&pair) {
            settings.membership.push(pair);
        }
    });
}

/// Remove a game from a collection.
pub fn remove_game_from_collection(profile_id: &str, game_id: &str, collection_id: &str) {
    UserSettings::update(profile_id, |settings| {
        settings
            .membership
            .retain(|m| !(m.game_id == game_id && m.collection_id == collection_id));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unique profile id per test run so tests never share a config file.
    fn test_profile(name: &str) -> String {
        format!(
            "test-{name}-{}",
            crate::util::short_hash(&std::process::id().to_string())
        )
    }

    #[test]
    fn config_dir_can_be_overridden() {
        assert_eq!(
            resolve_config_dir(Some("/srv/wolfshelf/users")),
            std::path::PathBuf::from("/srv/wolfshelf/users")
        );
        assert_eq!(resolve_config_dir(Some("  ")), resolve_config_dir(None));
    }

    #[test]
    fn delete_removes_the_file() {
        let profile = test_profile("delete");
        create_collection(&profile, "Temp");
        let path = confy_config_path(&profile);
        assert!(path.exists(), "expected {path:?} to exist");
        UserSettings::delete(&profile);
        assert!(!path.exists());
        assert!(UserSettings::load(&profile).collections.is_empty());
    }

    #[test]
    fn toml_file_is_named_per_user() {
        let profile = test_profile("path");
        let path = confy_config_path(&profile);
        assert!(
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("user-"),
            "unexpected file name: {path:?}"
        );
        assert_eq!(
            path.parent(),
            crate::settings::Settings::config_path().unwrap().parent()
        );
    }

    #[test]
    fn collection_crud_and_membership() {
        let profile = test_profile("collections");
        let _ = std::fs::remove_file(confy_config_path(&profile));

        let c1 = create_collection(&profile, "Favorites");
        let c2 = create_collection(&profile, "Backlog");
        assert_ne!(c1.id, c2.id);

        add_game_to_collection(&profile, "g1", &c1.id);
        add_game_to_collection(&profile, "g1", &c2.id);
        add_game_to_collection(&profile, "g1", &c1.id); // idempotent
        assert_eq!(UserSettings::load(&profile).membership.len(), 2);

        rename_collection(&profile, &c1.id, "Favs");
        assert_eq!(
            UserSettings::load(&profile).ordered_collections()[0].name,
            "Favs"
        );

        set_collection_sort(&profile, &c1.id, "playtime");
        assert_eq!(
            UserSettings::load(&profile).ordered_collections()[0].sort_by,
            "playtime"
        );

        remove_game_from_collection(&profile, "g1", &c1.id);
        assert_eq!(UserSettings::load(&profile).membership.len(), 1);

        delete_collection(&profile, &c2.id);
        let settings = UserSettings::load(&profile);
        assert_eq!(settings.collections.len(), 1);
        assert!(settings.membership.is_empty());
        assert_eq!(settings.membership_map().len(), 0);

        let _ = std::fs::remove_file(confy_config_path(&profile));
    }

    #[test]
    fn reorders_set_positions() {
        let profile = test_profile("reorder");
        let _ = std::fs::remove_file(confy_config_path(&profile));
        let a = create_collection(&profile, "A");
        let b = create_collection(&profile, "B");

        reorder_collections(&profile, &[b.id.clone(), a.id.clone()]);
        let ordered = UserSettings::load(&profile).ordered_collections();
        assert_eq!(ordered[0].id, b.id);

        reorder_nav_collections(&profile, &[b.id.clone(), a.id.clone()]);
        let settings = UserSettings::load(&profile);
        let a_record = settings.collections.iter().find(|c| c.id == a.id).unwrap();
        let b_record = settings.collections.iter().find(|c| c.id == b.id).unwrap();
        assert!(b_record.nav_sort < a_record.nav_sort);

        let _ = std::fs::remove_file(confy_config_path(&profile));
    }

    #[test]
    fn password_hash_is_stored_and_cleared() {
        let profile = test_profile("password");
        let _ = std::fs::remove_file(confy_config_path(&profile));

        assert!(UserSettings::load(&profile).password_hash().is_none());
        let digest = crate::password::hash("secret");
        UserSettings::update(&profile, |settings| {
            settings.password_hash = Some(digest.clone())
        });
        assert_eq!(
            UserSettings::load(&profile).password_hash(),
            Some(digest.as_str())
        );

        UserSettings::update(&profile, |settings| settings.password_hash = None);
        assert!(UserSettings::load(&profile).password_hash().is_none());

        let _ = std::fs::remove_file(confy_config_path(&profile));
    }

    fn confy_config_path(profile_id: &str) -> std::path::PathBuf {
        UserSettings::config_path(profile_id)
    }
}
