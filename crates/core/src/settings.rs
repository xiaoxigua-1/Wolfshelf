//! Configuration files, persisted with confy (TOML in the platform config dir).
//!
//! Two separate files keep the browse app (client) and the management app
//! (admin) from writing each other's state:
//!
//! - `wolfshelf.toml` — appearance, language and wall/nav ordering (client).
//! - `wolfshelf-admin.toml` — Wolf connection and scraper credentials (admin).

use serde::{Deserialize, Serialize};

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
        confy::load("wolfshelf", None).unwrap_or_default()
    }

    /// Persist to disk (best-effort; errors are logged, not fatal).
    pub fn save(&self) {
        if let Err(err) = confy::store("wolfshelf", None, self) {
            log::error!("failed to save config: {err}");
        }
    }

    /// Path of the config file (used to locate the sibling SQLite database).
    pub fn config_path() -> Option<std::path::PathBuf> {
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
    /// UI language label, also used for metadata scraping.
    pub language: String,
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
            language: "English".to_string(),
            games: Vec::new(),
        }
    }
}

impl AdminSettings {
    pub fn load() -> Self {
        let mut settings: Self = confy::load("wolfshelf-admin", None).unwrap_or_default();
        // Older builds kept the library in a separate `wolfshelf-library.toml`;
        // import it once when the merged file has no games yet.
        if settings.games.is_empty()
            && let Some(games) = Self::legacy_library_games()
        {
            settings.games = games;
            settings.save();
        }
        settings
    }

    /// Read the pre-merge `wolfshelf-library.toml` (a `[[games]]` array).
    fn legacy_library_games() -> Option<Vec<crate::admin_store::GameRecord>> {
        let path = confy::get_configuration_file_path("wolfshelf-admin", None)
            .ok()?
            .parent()?
            .join("wolfshelf-library.toml");
        let text = std::fs::read_to_string(path).ok()?;
        #[derive(serde::Deserialize)]
        struct Legacy {
            #[serde(default)]
            games: Vec<crate::admin_store::GameRecord>,
        }
        let legacy: Legacy = toml::from_str(&text).ok()?;
        (!legacy.games.is_empty()).then_some(legacy.games)
    }

    pub fn save(&self) {
        if let Err(err) = confy::store("wolfshelf-admin", None, self) {
            log::error!("failed to save admin config: {err}");
        }
    }

    pub fn config_path() -> Option<std::path::PathBuf> {
        confy::get_configuration_file_path("wolfshelf-admin", None).ok()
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
}
