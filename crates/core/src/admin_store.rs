//! Admin-owned game library stored as a single TOML file.
//!
//! The library is small (hundreds of entries), so a plain TOML document is
//! faster to work with than a database and keeps the management app's state
//! inspectable. The browse app opens the same file read-only; its path can be
//! overridden with `WOLFSHELF_LIBRARY_FILE`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::data::{Game, PlayStatus, hue_from_id};

/// Persisted form of a game. Poster colour is derived from the id, so it is
/// not stored.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GameRecord {
    pub id: String,
    pub title: String,
    pub original_name: String,
    pub developer: String,
    pub release_date: String,
    pub score: u8,
    pub status: String,
    pub tags: Vec<String>,
    pub description: String,
    pub dir_path: String,
    pub exe_path: String,
    pub source: String,
    pub cover_path: String,
    pub banner_path: String,
    pub debug_log: bool,
    pub proton_version: String,
}

impl Default for GameRecord {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            original_name: String::new(),
            developer: String::new(),
            release_date: String::new(),
            score: 0,
            status: PlayStatus::Unplayed.to_string(),
            tags: Vec::new(),
            description: String::new(),
            dir_path: String::new(),
            exe_path: String::new(),
            source: String::new(),
            cover_path: String::new(),
            banner_path: String::new(),
            debug_log: false,
            proton_version: String::new(),
        }
    }
}

impl GameRecord {
    pub fn from_game(game: &Game) -> Self {
        Self {
            id: game.id.clone(),
            title: game.title.clone(),
            original_name: game.original_name.clone(),
            developer: game.developer.clone(),
            release_date: game.release_date.clone(),
            score: game.score,
            status: game.status.to_string(),
            tags: game.tags.clone(),
            description: game.description.clone(),
            dir_path: game.dir_path.clone(),
            exe_path: game.exe_path.clone(),
            source: game.source.clone(),
            cover_path: game.cover_path.clone(),
            banner_path: game.banner_path.clone(),
            debug_log: game.debug_log,
            proton_version: game.proton_version.clone(),
        }
    }

    /// Playtime and play status come from the browse app's store, so they are
    /// left at their defaults here and overlaid by the caller.
    pub fn to_game(&self) -> Game {
        Game {
            poster: hue_from_id(&self.id),
            id: self.id.clone(),
            title: self.title.clone(),
            original_name: self.original_name.clone(),
            developer: self.developer.clone(),
            release_date: self.release_date.clone(),
            playtime_hours: 0.0,
            last_played: "—".to_string(),
            score: self.score,
            status: self.status.parse().unwrap_or(PlayStatus::Unplayed),
            tags: self.tags.clone(),
            description: self.description.clone(),
            dir_path: self.dir_path.clone(),
            exe_path: self.exe_path.clone(),
            source: self.source.clone(),
            cover_path: self.cover_path.clone(),
            banner_path: self.banner_path.clone(),
            debug_log: self.debug_log,
            proton_version: self.proton_version.clone(),
        }
    }
}

/// The admin library document.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AdminLibrary {
    pub games: Vec<GameRecord>,
}

impl AdminLibrary {
    /// Load the library, or an empty one when the file does not exist yet.
    pub fn load() -> Self {
        let path = library_path();
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|err| {
                log::error!("failed to parse {}: {err}", path.display());
                Self::default()
            }),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(err) => {
                log::error!("failed to read {}: {err}", path.display());
                Self::default()
            }
        }
    }

    /// Persist the library, creating parent directories as needed.
    pub fn save(&self) {
        let path = library_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match toml::to_string_pretty(self) {
            Ok(text) => {
                if let Err(err) = std::fs::write(&path, text) {
                    log::error!("failed to write {}: {err}", path.display());
                }
            }
            Err(err) => log::error!("failed to serialize library: {err}"),
        }
    }

    pub fn games(&self) -> Vec<Game> {
        self.games.iter().map(GameRecord::to_game).collect()
    }

    pub fn upsert(&mut self, game: &Game) {
        let record = GameRecord::from_game(game);
        match self.games.iter_mut().find(|g| g.id == record.id) {
            Some(existing) => *existing = record,
            None => self.games.push(record),
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.games.retain(|g| g.id != id);
    }
}

/// Path of the admin library file. `WOLFSHELF_LIBRARY_FILE` overrides the
/// default (sibling of the admin config file), which is how the browse app is
/// pointed at the management app's library.
pub fn library_path() -> PathBuf {
    if let Ok(raw) = std::env::var("WOLFSHELF_LIBRARY_FILE") {
        let raw = raw.trim();
        if !raw.is_empty() {
            return PathBuf::from(raw);
        }
    }
    crate::settings::AdminSettings::config_path()
        .and_then(|p| p.parent().map(|d| d.join("wolfshelf-library.toml")))
        .unwrap_or_else(|| PathBuf::from("wolfshelf-library.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::local_game;

    #[test]
    fn record_roundtrips_game_fields() {
        let mut game = local_game("g1".into(), "Test".into());
        game.dir_path = "/games/test".into();
        game.proton_version = "GE-Proton".into();
        game.debug_log = true;
        game.tags = vec!["RPG".into()];

        let record = GameRecord::from_game(&game);
        let back = record.to_game();
        assert_eq!(back.id, "g1");
        assert_eq!(back.dir_path, "/games/test");
        assert_eq!(back.proton_version, "GE-Proton");
        assert!(back.debug_log);
        assert_eq!(back.tags, vec!["RPG".to_string()]);
    }

    #[test]
    fn upsert_and_remove() {
        let mut lib = AdminLibrary::default();
        let game = local_game("g1".into(), "One".into());
        lib.upsert(&game);
        assert_eq!(lib.games().len(), 1);

        let mut renamed = game.clone();
        renamed.title = "Renamed".into();
        lib.upsert(&renamed);
        assert_eq!(lib.games().len(), 1);
        assert_eq!(lib.games()[0].title, "Renamed");

        lib.remove("g1");
        assert!(lib.games().is_empty());
    }

    #[test]
    fn toml_roundtrip() {
        let mut lib = AdminLibrary::default();
        lib.upsert(&local_game("g1".into(), "Test".into()));
        let text = toml::to_string_pretty(&lib).unwrap();
        let back: AdminLibrary = toml::from_str(&text).unwrap();
        assert_eq!(back.games.len(), 1);
        assert_eq!(back.games[0].title, "Test");
    }
}
