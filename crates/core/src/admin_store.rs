//! Admin-owned game records, stored inside the admin settings TOML.
//!
//! The library is small (hundreds of entries), so plain TOML is faster to work
//! with than a database and keeps the management app's state inspectable. The
//! records live under `[[games]]` in `wolfshelf-admin.toml`; the browse app
//! reads that file read-only (path overridable via `WOLFSHELF_LIBRARY_FILE`).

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

    /// Playtime and play status belong to each browse client, so they are left
    /// at their defaults here and overlaid by the caller.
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
            status: PlayStatus::Unplayed,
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

/// Read/write access to the games inside the admin settings file.
pub struct AdminLibrary;

impl AdminLibrary {
    /// Load every game from the admin settings file.
    pub fn load() -> Vec<Game> {
        crate::settings::AdminSettings::load()
            .games
            .iter()
            .map(GameRecord::to_game)
            .collect()
    }

    /// Insert or update one game in the admin settings file.
    pub fn upsert(game: &Game) -> bool {
        let mut settings = crate::settings::AdminSettings::load();
        let record = GameRecord::from_game(game);
        let existed = match settings.games.iter_mut().find(|g| g.id == record.id) {
            Some(existing) => {
                *existing = record;
                true
            }
            None => {
                settings.games.push(record);
                false
            }
        };
        settings.save();
        existed
    }

    /// Remove a game from the admin settings file.
    pub fn remove(id: &str) {
        let mut settings = crate::settings::AdminSettings::load();
        settings.games.retain(|g| g.id != id);
        settings.save();
    }

    /// Upsert many games in one write.
    pub fn upsert_many(games: &[Game]) {
        let mut settings = crate::settings::AdminSettings::load();
        for game in games {
            let record = GameRecord::from_game(game);
            match settings.games.iter_mut().find(|g| g.id == record.id) {
                Some(existing) => *existing = record,
                None => settings.games.push(record),
            }
        }
        settings.save();
    }
}

/// Path of the library, kept for callers that want to point the browse app at
/// the admin file explicitly.
pub fn library_path() -> PathBuf {
    if let Ok(raw) = std::env::var("WOLFSHELF_LIBRARY_FILE") {
        let raw = raw.trim();
        if !raw.is_empty() {
            return PathBuf::from(raw);
        }
    }
    crate::settings::AdminSettings::config_path()
        .unwrap_or_else(|| PathBuf::from("wolfshelf-admin.toml"))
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
    fn upsert_replaces_existing_record() {
        let mut games: Vec<GameRecord> = Vec::new();
        let mut push = |record: GameRecord| match games.iter_mut().find(|g| g.id == record.id) {
            Some(existing) => *existing = record,
            None => games.push(record),
        };
        let game = local_game("g1".into(), "One".into());
        push(GameRecord::from_game(&game));
        let mut renamed = game.clone();
        renamed.title = "Renamed".into();
        push(GameRecord::from_game(&renamed));

        assert_eq!(games.len(), 1);
        assert_eq!(games[0].title, "Renamed");
    }

    #[test]
    fn admin_settings_holds_games() {
        let mut settings = crate::settings::AdminSettings::default();
        settings.games.push(GameRecord::from_game(&local_game(
            "g1".into(),
            "One".into(),
        )));
        let text = toml::to_string_pretty(&settings).unwrap();
        let back: crate::settings::AdminSettings = toml::from_str(&text).unwrap();
        assert_eq!(back.games.len(), 1);
        assert_eq!(back.games[0].title, "One");
    }
}
