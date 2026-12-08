//! Configuration files, persisted with confy (TOML in the platform config dir).
//!
//! Both apps share one directory so a single mount serves the pair; separate
//! file names keep them (and each user) from writing each other's state:
//!
//! - `default-config.toml` — appearance, language and wall/nav ordering
//!   (client); confy's default name.
//! - `wolfshelf-admin.toml` — Wolf connection, appearance, scraper credentials
//!   and the game library (admin, read-only for the client).
//! - `user-<hash>.toml` — per-Wolf-user settings in the same directory:
//!   password digest, collections and membership (see [`crate::user_store`]).
//!
//! The client's database and image cache live in that directory too.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The admin settings, kept beside the client's config.
const ADMIN_FILE_NAME: &str = "wolfshelf-admin.toml";

/// Settings owned by the browse app (`wolfshelf`), including the collection
/// orders it maintains itself because it never writes the admin database.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dark_mode: bool,
    pub show_recent: bool,
    pub show_playtime: bool,
    /// Whether UI animations (chart loading, tab transitions, …) are enabled.
    pub animations_enabled: bool,
    /// Whether charts respond to hover (tooltips/highlight).
    pub chart_interactions_enabled: bool,
    /// UI language label (matches the Config page Select).
    pub language: String,
    /// Sort mode for the game wall's synthetic All games section.
    pub wall_all_sort: String,
    /// Position of the All games section among the wall's collections.
    pub wall_all_position: i64,
    /// Explicit wall ordering of collection ids; missing ids fall back to the
    /// collection's own `sort` value.
    pub wall_order: Vec<String>,
    /// Explicit nav ordering of collection ids; missing ids fall back to the
    /// collection's own `nav_sort` value.
    pub nav_order: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dark_mode: true,
            show_recent: true,
            show_playtime: true,
            animations_enabled: true,
            chart_interactions_enabled: true,
            language: "English".to_string(),
            wall_all_sort: "name".to_string(),
            wall_all_position: 1_000_000,
            wall_order: Vec::new(),
            nav_order: Vec::new(),
        }
    }
}

impl Settings {
    /// rust-i18n locale code for a UI language label.
    pub fn locale_code(language: &str) -> &'static str {
        let language = language.trim().to_lowercase();
        if language.contains('繁') || language.contains("traditional") || language == "zh-tw" {
            "zh-TW"
        } else if language.contains('简')
            || language.contains('簡')
            || language.contains("simplified")
            || language == "zh-cn"
        {
            "zh-CN"
        } else if language.contains("日本")
            || language.contains("japanese")
            || language == "ja"
            || language == "jp"
        {
            "ja"
        } else {
            "en"
        }
    }

    /// Load from disk, falling back to defaults on any error.
    pub fn load() -> Self {
        Self::config_path()
            .and_then(|path| confy::load_path(path).ok())
            .unwrap_or_default()
    }

    /// Persist to disk (best-effort; errors are logged, not fatal).
    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            log::error!("could not determine the client config path");
            return;
        };
        if let Err(err) = confy::store_path(path, self) {
            log::error!("failed to save config: {err}");
        }
    }

    /// Path of the config file (used to locate the sibling SQLite database).
    pub fn config_path() -> Option<PathBuf> {
        confy::get_configuration_file_path("wolfshelf", None).ok()
    }
}

/// Settings owned by the management app (`wolfshelf-admin`): Wolf connection
/// details and scraper credentials.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AdminSettings {
    /// Optional Bangumi personal access token; empty = anonymous.
    pub bangumi_token: String,
    /// Default scraper provider label for the batch dialog.
    pub default_source: String,
    /// Wolf API base URL (e.g. `http://127.0.0.1:47989`), used when no socket.
    pub wolf_api_url: String,
    /// Path to Wolf's UNIX socket (empty → `$XDG_RUNTIME_DIR/wolf/wolf.sock`).
    pub wolf_socket: String,
    /// Docker image used to launch games.
    pub wolf_image: String,
    /// Language used when fetching game metadata.
    pub scraper_language: String,
    /// Interface language (independent of the scraper language).
    pub ui_language: String,
    /// Whether the management UI uses the dark theme.
    pub dark_mode: bool,
    /// Game library records (see `admin_store::GameRecord`).
    pub games: Vec<crate::admin_store::GameRecord>,
}

impl Default for AdminSettings {
    fn default() -> Self {
        Self {
            bangumi_token: String::new(),
            default_source: "DLsite".to_string(),
            wolf_api_url: "http://127.0.0.1:47989".to_string(),
            wolf_socket: String::new(),
            wolf_image: String::new(),
            scraper_language: "English".to_string(),
            ui_language: "English".to_string(),
            dark_mode: true,
            games: Vec::new(),
        }
    }
}

impl AdminSettings {
    pub fn load() -> Self {
        confy::load_path(Self::config_path()).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Err(err) = confy::store_path(Self::config_path(), self) {
            log::error!("failed to save admin config: {err}");
        }
    }

    /// Path of the admin config: beside the client config, so both apps only
    /// need one config directory mounted.
    pub fn config_path() -> PathBuf {
        Settings::config_path()
            .and_then(|path| path.parent().map(|dir| dir.join(ADMIN_FILE_NAME)))
            .unwrap_or_else(|| PathBuf::from(ADMIN_FILE_NAME))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let s = Settings::default();
        assert!(s.dark_mode);
        assert!(s.wall_order.is_empty());
        let admin = AdminSettings::default();
        assert!(admin.bangumi_token.is_empty());
        assert_eq!(admin.default_source, "DLsite");
    }

    #[test]
    fn roundtrips_through_serde() {
        let admin = AdminSettings {
            bangumi_token: "tok".into(),
            ..Default::default()
        };
        let text = serde_json::to_string(&admin).unwrap();
        let back: AdminSettings = serde_json::from_str(&text).unwrap();
        assert_eq!(back.bangumi_token, "tok");

        let s = Settings {
            dark_mode: false,
            nav_order: vec!["a".into()],
            ..Default::default()
        };
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(!back.dark_mode);
        assert_eq!(back.nav_order, vec!["a".to_string()]);
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        // serde(default) lets partial configs load without every key.
        let back: AdminSettings = serde_json::from_str(r#"{"default_source": "Steam"}"#).unwrap();
        assert_eq!(back.default_source, "Steam");
        assert_eq!(back.wolf_api_url, "http://127.0.0.1:47989");
    }

    #[test]
    fn admin_config_lives_beside_the_client_config() {
        let client = Settings::config_path().expect("config dir should resolve");
        assert_eq!(
            AdminSettings::config_path(),
            client.parent().unwrap().join(ADMIN_FILE_NAME)
        );
    }
}
