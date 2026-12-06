//! Admin database (game definitions and launch settings).
//!
//! Owned by the management GUI, which is the only process that writes it. The
//! browse GUI opens it read-only; its own play history lives in
//! [`client`] / `wolfshelf-client.db`. Async queries run on the shared tokio
//! runtime via `crate::runtime::block_on` inside `cx.background_spawn`.

use sqlx::Row;
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

use crate::data::{Game, PlayStatus, hue};

pub mod client;
pub mod client_collections;

pub use client::*;
pub use client_collections::*;

pub struct Database(pub SqlitePool);
impl gpui_kit::Global for Database {}

/// Clone the connection pool out of the gpui global.
pub fn pool(cx: &gpui_kit::App) -> SqlitePool {
    cx.global::<Database>().0.clone()
}

/// Path of the admin database (owned by the management app).
pub fn db_path() -> std::path::PathBuf {
    crate::settings::AdminSettings::config_path()
        .and_then(|p| p.parent().map(|d| d.join("wolfshelf.db")))
        .unwrap_or_else(|| std::path::PathBuf::from("wolfshelf.db"))
}

/// Path of the client database (play history and play state).
pub fn client_db_path() -> std::path::PathBuf {
    crate::settings::Settings::config_path()
        .and_then(|p| p.parent().map(|d| d.join("wolfshelf-client.db")))
        .unwrap_or_else(|| std::path::PathBuf::from("wolfshelf-client.db"))
}

/// Open the admin pool read-write (management GUI).
pub async fn open() -> Result<SqlitePool, sqlx::Error> {
    open_admin_at(db_path()).await
}

/// Open the admin database read-only (browse GUI). The SQLite connection is
/// opened with `mode=ro`, so accidental writes fail at the driver level.
pub async fn open_readonly() -> Result<SqlitePool, sqlx::Error> {
    let path = db_path();
    log::debug!("opening admin database read-only at {}", path.display());
    let url = format!("sqlite://{}?mode=ro", path.display());
    SqlitePoolOptions::new()
        .max_connections(2)
        .connect(&url)
        .await
}

/// Open (creating if needed) the pool and ensure the schema exists.
pub async fn open_admin_at(path: std::path::PathBuf) -> Result<SqlitePool, sqlx::Error> {
    log::debug!("opening database at {}", path.display());
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let url = format!("sqlite://{}?mode=rwc", path.display());

    // Run schema + migrations on a dedicated connection, then close it. The
    // query pool is created afterwards so every connection prepares statements
    // against the FINAL schema — this avoids sqlx's stale column-metadata cache
    // after ALTER TABLE (which panicked: values len 14 vs column index 14).
    let migrate = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS games (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            original_name TEXT NOT NULL DEFAULT '',
            developer TEXT NOT NULL DEFAULT '',
            release_date TEXT NOT NULL DEFAULT '',
            description TEXT NOT NULL DEFAULT '',
            tags TEXT NOT NULL DEFAULT '[]',
            status TEXT NOT NULL DEFAULT 'Unplayed',
            score INTEGER NOT NULL DEFAULT 0,
            playtime_secs INTEGER NOT NULL DEFAULT 0,
            last_played TEXT NOT NULL DEFAULT '—',
            poster_hue REAL NOT NULL DEFAULT 0,
            dir_path TEXT NOT NULL DEFAULT '',
            exe_path TEXT NOT NULL DEFAULT '',
            source TEXT NOT NULL DEFAULT '',
            cover_path TEXT NOT NULL DEFAULT '',
            banner_path TEXT NOT NULL DEFAULT '',
            debug_log INTEGER NOT NULL DEFAULT 0,
            proton_version TEXT NOT NULL DEFAULT ''
        )",
    )
    .execute(&migrate)
    .await?;
    // Migration: add cover_path to databases created before the column existed.
    let _ = sqlx::query("ALTER TABLE games ADD COLUMN cover_path TEXT NOT NULL DEFAULT ''")
        .execute(&migrate)
        .await;
    // Migration: add exe_path for the chosen game executable.
    let _ = sqlx::query("ALTER TABLE games ADD COLUMN exe_path TEXT NOT NULL DEFAULT ''")
        .execute(&migrate)
        .await;
    // Migration: add banner_path (wide hero image) to older databases.
    let _ = sqlx::query("ALTER TABLE games ADD COLUMN banner_path TEXT NOT NULL DEFAULT ''")
        .execute(&migrate)
        .await;
    // Migration: per-game Proton debug logging toggle.
    let _ = sqlx::query("ALTER TABLE games ADD COLUMN debug_log INTEGER NOT NULL DEFAULT 0")
        .execute(&migrate)
        .await;
    // Migration: per-game Proton version (umu PROTONPATH).
    let _ = sqlx::query("ALTER TABLE games ADD COLUMN proton_version TEXT NOT NULL DEFAULT ''")
        .execute(&migrate)
        .await;
    // Purge leftover preset/demo games (source = "Mock") from earlier seeding runs.
    sqlx::query("DELETE FROM games WHERE source = 'Mock'")
        .execute(&migrate)
        .await?;
    migrate.close().await;

    // Fresh query pool against the finalized schema.
    let pool = SqlitePoolOptions::new()
        .max_connections(4)
        .connect(&url)
        .await?;
    log::debug!("database ready");
    Ok(pool)
}

fn row_to_game(row: &sqlx::sqlite::SqliteRow) -> Game {
    let tags_json: String = row.try_get("tags").unwrap_or_else(|_| "[]".into());
    let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
    let status_label: String = row.try_get("status").unwrap_or_else(|_| "Unplayed".into());
    let playtime_secs: i64 = row.try_get("playtime_secs").unwrap_or(0);
    let poster_hue: f64 = row.try_get("poster_hue").unwrap_or(0.0);
    Game {
        id: row.try_get("id").unwrap_or_default(),
        title: row.try_get("title").unwrap_or_default(),
        original_name: row.try_get("original_name").unwrap_or_default(),
        developer: row.try_get("developer").unwrap_or_default(),
        release_date: row.try_get("release_date").unwrap_or_default(),
        playtime_hours: playtime_secs as f64 / 3600.0,
        last_played: row.try_get("last_played").unwrap_or_else(|_| "—".into()),
        score: row.try_get::<i64, _>("score").unwrap_or(0) as u8,
        status: status_label.parse().unwrap_or(PlayStatus::Unplayed),
        tags,
        description: row.try_get("description").unwrap_or_default(),
        poster: hue(poster_hue as f32),
        dir_path: row.try_get("dir_path").unwrap_or_default(),
        exe_path: row.try_get("exe_path").unwrap_or_default(),
        source: row.try_get("source").unwrap_or_default(),
        cover_path: row.try_get("cover_path").unwrap_or_default(),
        banner_path: row.try_get("banner_path").unwrap_or_default(),
        debug_log: row.try_get::<i64, _>("debug_log").unwrap_or(0) != 0,
        proton_version: row.try_get("proton_version").unwrap_or_default(),
    }
}

pub async fn load_games(pool: &SqlitePool) -> Result<Vec<Game>, sqlx::Error> {
    let rows = sqlx::query("SELECT * FROM games ORDER BY title")
        .fetch_all(pool)
        .await?;
    Ok(rows.iter().map(row_to_game).collect())
}

/// Insert or update a game (keyed by id).
pub async fn upsert_game(pool: &SqlitePool, game: &Game) -> Result<(), sqlx::Error> {
    let tags = serde_json::to_string(&game.tags).unwrap_or_else(|_| "[]".into());
    sqlx::query(
        "INSERT INTO games (id, title, original_name, developer, release_date, description,
            tags, status, score, playtime_secs, last_played, poster_hue, dir_path, exe_path, source, cover_path, banner_path, debug_log, proton_version)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)
         ON CONFLICT(id) DO UPDATE SET
            title=excluded.title, original_name=excluded.original_name,
            developer=excluded.developer, release_date=excluded.release_date,
            description=excluded.description, tags=excluded.tags, status=excluded.status,
            score=excluded.score, last_played=excluded.last_played,
            poster_hue=excluded.poster_hue, dir_path=excluded.dir_path, exe_path=excluded.exe_path,
            source=excluded.source,
            cover_path=excluded.cover_path,
            banner_path=excluded.banner_path,
            debug_log=excluded.debug_log,
            proton_version=excluded.proton_version",
    )
    .bind(&game.id)
    .bind(&game.title)
    .bind(&game.original_name)
    .bind(&game.developer)
    .bind(&game.release_date)
    .bind(&game.description)
    .bind(&tags)
    .bind(game.status.to_string())
    .bind(game.score as i64)
    .bind((game.playtime_hours * 3600.0) as i64)
    .bind(&game.last_played)
    .bind(game.poster.h as f64 * 360.0)
    .bind(&game.dir_path)
    .bind(&game.exe_path)
    .bind(&game.source)
    .bind(&game.cover_path)
    .bind(&game.banner_path)
    .bind(game.debug_log as i64)
    .bind(&game.proton_version)
    .execute(pool)
    .await?;
    Ok(())
}

/// Delete a game row. Collection membership and play history live in the
/// client database, so callers there remove them separately.
pub async fn delete_game(pool: &SqlitePool, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM games WHERE id = ?1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Collections (user-defined grouping; many-to-many with games)
// ---------------------------------------------------------------------------

/// A user-defined collection (vnite `gameCollectionDoc`: id, name, manual
/// order and the wall sort mode chosen for it).
#[derive(Debug, Clone)]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub sort: i64,
    pub sort_by: String,
    pub nav_sort: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::local_game;

    async fn mem_pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        // Reuse the schema by opening against a temp file is overkill; inline here.
        sqlx::query("CREATE TABLE games (id TEXT PRIMARY KEY, title TEXT NOT NULL, original_name TEXT NOT NULL DEFAULT '', developer TEXT NOT NULL DEFAULT '', release_date TEXT NOT NULL DEFAULT '', description TEXT NOT NULL DEFAULT '', tags TEXT NOT NULL DEFAULT '[]', status TEXT NOT NULL DEFAULT 'Unplayed', score INTEGER NOT NULL DEFAULT 0, playtime_secs INTEGER NOT NULL DEFAULT 0, last_played TEXT NOT NULL DEFAULT '—', poster_hue REAL NOT NULL DEFAULT 0, dir_path TEXT NOT NULL DEFAULT '', exe_path TEXT NOT NULL DEFAULT '', source TEXT NOT NULL DEFAULT '', cover_path TEXT NOT NULL DEFAULT '', banner_path TEXT NOT NULL DEFAULT '', debug_log INTEGER NOT NULL DEFAULT 0, proton_version TEXT NOT NULL DEFAULT '')").execute(&pool).await.unwrap();
        pool
    }

    #[test]
    fn upsert_and_load_roundtrip() {
        crate::runtime::block_on(async {
            let pool = mem_pool().await;
            let mut game = local_game("g1".into(), "Test Game".into());
            game.tags = vec!["RPG".into(), "Indie".into()];
            game.score = 8;
            game.dir_path = "/games/test".into();
            game.source = "Steam".into();
            game.debug_log = true;
            game.proton_version = "GE-Proton9-27".into();
            upsert_game(&pool, &game).await.unwrap();
            let loaded = load_games(&pool).await.unwrap();
            assert_eq!(loaded.len(), 1);
            assert_eq!(loaded[0].title, "Test Game");
            assert_eq!(loaded[0].tags, vec!["RPG", "Indie"]);
            assert_eq!(loaded[0].score, 8);
            assert_eq!(loaded[0].dir_path, "/games/test");
            assert_eq!(loaded[0].source, "Steam");
            assert!(loaded[0].debug_log);
            assert_eq!(loaded[0].proton_version, "GE-Proton9-27");
            // Upsert again updates, not duplicates.
            game.title = "Renamed".into();
            upsert_game(&pool, &game).await.unwrap();
            let loaded2 = load_games(&pool).await.unwrap();
            assert_eq!(loaded2.len(), 1);
            assert_eq!(loaded2[0].title, "Renamed");
        });
    }
}
