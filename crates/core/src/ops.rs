//! Shared game operations used by both GUIs.

use crate::data::Game;
use crate::scraper::dlsite::Locale;
use crate::settings::AdminSettings;

/// Re-scrape a game's metadata (and fill in missing cover/banner images).
///
/// Returns the updated game without touching persistence, so each app can
/// store it in the place it owns.
pub async fn refresh_metadata(game: &Game) -> Result<Game, String> {
    let source = if game.source.is_empty() {
        "DLsite".to_string()
    } else {
        game.source.clone()
    };
    refresh_metadata_with_source(game, &source).await
}

/// Re-scrape a game's metadata from a caller-chosen source.
pub async fn refresh_metadata_with_source(game: &Game, source: &str) -> Result<Game, String> {
    let source = if source.trim().is_empty() {
        "DLsite".to_string()
    } else {
        source.to_string()
    };
    // Local entries carry a synthetic `local:<dir>` id; search by title there.
    let query = if game.id.starts_with("local:") {
        game.title.clone()
    } else {
        game.id.clone()
    };
    let admin = AdminSettings::load();
    let token = Some(admin.bangumi_token.clone()).filter(|t| !t.is_empty());
    // Scraped metadata follows the admin app's language setting.
    let locale = Locale::from_language(&admin.scraper_language);
    log::info!("refreshing metadata for {} ({source})", game.id);

    let meta = crate::scraper::fetch_metadata(&source, &query, token.clone(), locale)
        .await
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "no metadata found".to_string())?;

    let mut game = game.clone();
    game.source = source.clone();
    game.title = meta.name.clone();
    game.original_name = meta.original_name.clone();
    game.developer = meta.developers.first().cloned().unwrap_or_default();
    game.release_date = meta.release_date.clone();
    game.description = crate::scraper::common::strip_html(&meta.description);
    if !meta.tags.is_empty() {
        game.tags = meta.tags.iter().take(16).cloned().collect();
    }

    let cover_missing =
        game.cover_path.is_empty() || !std::path::Path::new(&game.cover_path).exists();
    if cover_missing
        && let Ok(url) = crate::scraper::fetch_cover(&source, &game.id, token.clone(), locale).await
        && let Some(path) = crate::images::download_cover(&url, &game.id).await
    {
        game.cover_path = path;
    }

    let banner_missing =
        game.banner_path.is_empty() || !std::path::Path::new(&game.banner_path).exists();
    if banner_missing
        && let Ok(url) = crate::scraper::fetch_banner(&source, &game.id, token, locale).await
        && let Some(path) = crate::images::download_banner(&url, &game.id).await
    {
        game.banner_path = path;
    }

    Ok(game)
}
