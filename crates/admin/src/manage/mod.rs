//! Batch-add and properties dialogs for the management app.

pub mod add_game;
pub mod batch_add;
pub mod properties;

use crate::data::{self, Game};
use crate::scraper::dlsite::Locale;

/// Scraper providers offered in the add flow (vnite DataSource).
pub const SOURCES: [&str; 6] = ["DLsite", "Steam", "VNDB", "FANZA", "Getchu", "Bangumi"];

/// Build and enrich a game record from a folder + exe.
///
/// Tries the scraper with `query` (a known id or the game name); when nothing
/// matches, falls back to a plain local entry. Cover and banner are downloaded
/// best-effort.
pub async fn game_from_folder(
    source: &str,
    query: &str,
    fallback_name: &str,
    game_id: String,
    dir_path: String,
    exe_path: String,
    token: Option<String>,
    locale: Locale,
) -> Result<Game, String> {
    match crate::scraper::fetch_metadata(source, query, token.clone(), locale).await {
        Ok(Some(meta)) => {
            let mut game = data::game_from_dlsite(&game_id, &meta, None);
            game.dir_path = dir_path;
            game.exe_path = exe_path;
            game.source = source.to_string();
            if let Ok(url) =
                crate::scraper::fetch_cover(source, &game_id, token.clone(), locale).await
                && let Some(path) = crate::images::download_cover(&url, &game_id).await
            {
                game.cover_path = path;
            }
            if let Ok(url) = crate::scraper::fetch_banner(source, &game_id, token, locale).await
                && let Some(path) = crate::images::download_banner(&url, &game_id).await
            {
                game.banner_path = path;
            }
            Ok(game)
        }
        Ok(None) => {
            let mut game = data::local_game(game_id, fallback_name.to_string());
            game.dir_path = dir_path;
            game.exe_path = exe_path;
            Ok(game)
        }
        Err(err) => Err(err.to_string()),
    }
}
