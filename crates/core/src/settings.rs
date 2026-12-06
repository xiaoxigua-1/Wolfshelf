//! User configuration, persisted with confy (TOML in the platform config dir).
//!
//! `confy::load("wolfshelf", None)` reads `~/.config/wolfshelf/wolfshelf.toml`
//! on Linux (platform-appropriate elsewhere); missing/corrupt files fall back
//! to defaults. Every mutation is written back with `confy::store`.

use serde::{Deserialize, Serialize};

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
    /// Optional Bangumi personal access token; empty = anonymous.
    pub bangumi_token: String,
    /// Default scraper provider label for the batch dialog.
    pub default_source: String,
    /// Wolf API base URL (e.g. `http://127.0.0.1:47989`), used when no socket.
    pub wolf_api_url: String,
    /// Path to Wolf's UNIX socket (empty → `$XDG_RUNTIME_DIR/wolf/wolf.sock`).
    pub wolf_socket: String,
    /// Docker image used to launch games; left empty until a galgame image exists.
    pub wolf_image: String,
    /// Sort mode for the game wall's synthetic All games section.
    pub wall_all_sort: String,
    /// Position of the All games section among the wall's collections.
    pub wall_all_position: i64,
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
            bangumi_token: String::new(),
            default_source: "DLsite".to_string(),
            wolf_api_url: "http://127.0.0.1:47989".to_string(),
            wolf_socket: String::new(),
            wolf_image: String::new(),
            wall_all_sort: "name".to_string(),
            wall_all_position: 1_000_000,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let s = Settings::default();
        assert!(s.dark_mode);
        assert!(s.bangumi_token.is_empty());
        assert_eq!(s.default_source, "DLsite");
    }

    #[test]
    fn roundtrips_through_serde() {
        let s = Settings {
            bangumi_token: "tok".into(),
            dark_mode: false,
            ..Default::default()
        };
        let text = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(back.bangumi_token, "tok");
        assert!(!back.dark_mode);
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        // serde(default) lets partial configs load without every key.
        let back: Settings = serde_json::from_str(r#"{"dark_mode": false}"#).unwrap();
        assert!(!back.dark_mode);
        assert_eq!(back.default_source, "DLsite");
    }
}
