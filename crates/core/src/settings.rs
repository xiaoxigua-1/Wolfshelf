//! Configuration files, persisted with confy (TOML in the platform config dir).
//!
//! Both apps share one directory so a single mount serves the pair; separate
//! file names keep them (and each user) from writing each other's state:
//!
//! - `wolfshelf-admin.toml` — Wolf connection, appearance, scraper credentials
//!   and the game library (admin, read-only for the client).
//! - `user-<hash>.toml` — everything per-Wolf-user: appearance, language,
//!   wall/nav ordering, password digest, collections and membership (see
//!   [`crate::user_store`]).
//!
//! The databases and the cover cache live in that directory too.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// confy app name; only used to locate the config directory.
const APP: &str = "wolfshelf";
/// The admin settings, kept beside the per-user files.
const ADMIN_FILE_NAME: &str = "wolfshelf-admin.toml";

/// Directory holding everything the apps persist: the admin TOML, the
/// per-user TOMLs, the per-profile databases and the cover cache.
pub fn config_dir() -> PathBuf {
    confy::get_configuration_file_path(APP, None)
        .ok()
        .and_then(|path| path.parent().map(std::path::Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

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
        config_dir().join(ADMIN_FILE_NAME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_defaults_are_sane() {
        let admin = AdminSettings::default();
        assert!(admin.bangumi_token.is_empty());
        assert_eq!(admin.default_source, "DLsite");
        assert!(admin.dark_mode);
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
    }

    #[test]
    fn locale_codes_cover_the_ui_languages() {
        assert_eq!(locale_code("繁體中文"), "zh-TW");
        assert_eq!(locale_code("简体中文"), "zh-CN");
        assert_eq!(locale_code("日本語"), "ja");
        assert_eq!(locale_code("English"), "en");
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        // serde(default) lets partial configs load without every key.
        let back: AdminSettings = serde_json::from_str(r#"{"default_source": "Steam"}"#).unwrap();
        assert_eq!(back.default_source, "Steam");
        assert_eq!(back.wolf_api_url, "http://127.0.0.1:47989");
    }

    #[test]
    fn admin_config_lives_in_the_shared_config_dir() {
        assert_eq!(
            AdminSettings::config_path(),
            config_dir().join(ADMIN_FILE_NAME)
        );
    }
}
