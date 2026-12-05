//! SQLite persistence (sqlx) for the game library and play history.
//!
//! The database file lives next to the confy config file. The pool is stored
//! as a gpui Global; async queries run on the shared tokio runtime via
//! `crate::runtime::block_on` inside `cx.background_spawn`.

use sqlx::Row;
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};

use crate::data::{Game, PlayStatus, hue};
use crate::settings::Settings;

/// Play-history row (vnite-style session record).
#[derive(Debug, Clone)]
pub struct PlaySession {
    pub id: i64,
    pub game_id: String,
    pub started_at: String,
    pub ended_at: String,
    pub duration_secs: i64,
}

pub struct Database(pub SqlitePool);
impl gpui_kit::Global for Database {}

/// Clone the connection pool out of the gpui global.
pub fn pool(cx: &gpui_kit::App) -> SqlitePool {
    cx.global::<Database>().0.clone()
}

/// Database file path: sibling of the confy config file.
pub fn db_path() -> std::path::PathBuf {
    Settings::config_path()
        .and_then(|p| p.parent().map(|d| d.join("wolfshelf.db")))
        .unwrap_or_else(|| std::path::PathBuf::from("wolfshelf.db"))
}

/// Open (creating if needed) the pool and ensure the schema exists.
pub async fn open() -> Result<SqlitePool, sqlx::Error> {
    let path = db_path();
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
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS play_sessions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            game_id TEXT NOT NULL,
            started_at TEXT NOT NULL,
            ended_at TEXT NOT NULL DEFAULT '',
            duration_secs INTEGER NOT NULL DEFAULT 0
        )",
    )
    .execute(&migrate)
    .await?;
    sqlx::query("CREATE INDEX IF NOT EXISTS idx_sessions_game ON play_sessions(game_id)")
        .execute(&migrate)
        .await?;
    // User-defined collections (mirrors vnite's gameCollection store) plus a
    // many-to-many membership table so one game can belong to many collections.
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS collections (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            sort INTEGER NOT NULL DEFAULT 0,
            sort_by TEXT NOT NULL DEFAULT 'name',
            nav_sort INTEGER NOT NULL DEFAULT 0
        )",
    )
    .execute(&migrate)
    .await?;
    // Older databases lack the per-collection wall sort mode.
    let _ = sqlx::query("ALTER TABLE collections ADD COLUMN sort_by TEXT NOT NULL DEFAULT 'name'")
        .execute(&migrate)
        .await;
    // Older databases use one order for both the nav and the wall; give the
    // nav its own order, initialized from the existing wall order.
    if sqlx::query("ALTER TABLE collections ADD COLUMN nav_sort INTEGER NOT NULL DEFAULT 0")
        .execute(&migrate)
        .await
        .is_ok()
    {
        let _ = sqlx::query("UPDATE collections SET nav_sort = sort")
            .execute(&migrate)
            .await;
    }
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS game_collections (
            game_id TEXT NOT NULL,
            collection_id TEXT NOT NULL,
            PRIMARY KEY (game_id, collection_id)
        )",
    )
    .execute(&migrate)
    .await?;
    sqlx::query("CREATE INDEX IF NOT EXISTS idx_gc_game ON game_collections(game_id)")
        .execute(&migrate)
        .await?;
    sqlx::query("CREATE INDEX IF NOT EXISTS idx_gc_coll ON game_collections(collection_id)")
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

/// Delete a game and its play history + collection memberships.
pub async fn delete_game(pool: &SqlitePool, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM play_sessions WHERE game_id = ?1")
        .bind(id)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM game_collections WHERE game_id = ?1")
        .bind(id)
        .execute(pool)
        .await?;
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

fn row_to_collection(row: &sqlx::sqlite::SqliteRow) -> Collection {
    Collection {
        id: row.try_get("id").unwrap_or_default(),
        name: row.try_get("name").unwrap_or_default(),
        sort: row.try_get("sort").unwrap_or(0),
        sort_by: row
            .try_get("sort_by")
            .unwrap_or_else(|_| "name".to_string()),
        nav_sort: row.try_get("nav_sort").unwrap_or(0),
    }
}

/// Load all collections ordered by their manual sort key.
pub async fn load_collections(pool: &SqlitePool) -> Result<Vec<Collection>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, name, sort, sort_by, nav_sort FROM collections ORDER BY sort, name",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(row_to_collection).collect())
}

/// Create a collection with a fresh id; appended after existing ones.
pub async fn create_collection(pool: &SqlitePool, name: &str) -> Result<Collection, sqlx::Error> {
    let id = format!(
        "col-{}",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    );
    let next_sort: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(sort), 0) + 1 FROM collections")
        .fetch_one(pool)
        .await
        .unwrap_or(1);
    let next_nav_sort: i64 =
        sqlx::query_scalar("SELECT COALESCE(MAX(nav_sort), 0) + 1 FROM collections")
            .fetch_one(pool)
            .await
            .unwrap_or(1);
    sqlx::query(
        "INSERT INTO collections (id, name, sort, sort_by, nav_sort)
         VALUES (?1, ?2, ?3, 'name', ?4)",
    )
    .bind(&id)
    .bind(name)
    .bind(next_sort)
    .bind(next_nav_sort)
    .execute(pool)
    .await?;
    Ok(Collection {
        id,
        name: name.to_string(),
        sort: next_sort,
        sort_by: "name".to_string(),
        nav_sort: next_nav_sort,
    })
}

/// Persist a collection's wall sort mode.
pub async fn set_collection_sort(
    pool: &SqlitePool,
    id: &str,
    sort_by: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE collections SET sort_by = ?2 WHERE id = ?1")
        .bind(id)
        .bind(sort_by)
        .execute(pool)
        .await?;
    Ok(())
}

/// Persist the manual order of all collections.
pub async fn reorder_collections(pool: &SqlitePool, ids: &[String]) -> Result<(), sqlx::Error> {
    for (ix, id) in ids.iter().enumerate() {
        sqlx::query("UPDATE collections SET sort = ?2 WHERE id = ?1")
            .bind(id)
            .bind(ix as i64)
            .execute(pool)
            .await?;
    }
    Ok(())
}

/// Persist explicit wall sort positions (gaps allowed for the All games slot).
pub async fn reorder_collection_positions(
    pool: &SqlitePool,
    positions: &[(String, i64)],
) -> Result<(), sqlx::Error> {
    for (id, position) in positions {
        sqlx::query("UPDATE collections SET sort = ?2 WHERE id = ?1")
            .bind(id)
            .bind(position)
            .execute(pool)
            .await?;
    }
    Ok(())
}

/// Persist the nav-only collection order.
pub async fn reorder_nav_collections(pool: &SqlitePool, ids: &[String]) -> Result<(), sqlx::Error> {
    for (ix, id) in ids.iter().enumerate() {
        sqlx::query("UPDATE collections SET nav_sort = ?2 WHERE id = ?1")
            .bind(id)
            .bind(ix as i64)
            .execute(pool)
            .await?;
    }
    Ok(())
}

/// Rename a collection.
pub async fn rename_collection(pool: &SqlitePool, id: &str, name: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE collections SET name = ?2 WHERE id = ?1")
        .bind(id)
        .bind(name)
        .execute(pool)
        .await?;
    Ok(())
}

/// Delete a collection and all its memberships.
pub async fn delete_collection(pool: &SqlitePool, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM game_collections WHERE collection_id = ?1")
        .bind(id)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM collections WHERE id = ?1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Add a game to a collection (idempotent).
pub async fn add_game_to_collection(
    pool: &SqlitePool,
    game_id: &str,
    collection_id: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT OR IGNORE INTO game_collections (game_id, collection_id) VALUES (?1, ?2)")
        .bind(game_id)
        .bind(collection_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Remove a game from a collection.
pub async fn remove_game_from_collection(
    pool: &SqlitePool,
    game_id: &str,
    collection_id: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM game_collections WHERE game_id = ?1 AND collection_id = ?2")
        .bind(game_id)
        .bind(collection_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Load every (game_id, collection_id) membership pair.
pub async fn load_memberships(pool: &SqlitePool) -> Result<Vec<(String, String)>, sqlx::Error> {
    let rows = sqlx::query("SELECT game_id, collection_id FROM game_collections")
        .fetch_all(pool)
        .await?;
    Ok(rows
        .iter()
        .map(|r| {
            (
                r.try_get::<String, _>("game_id").unwrap_or_default(),
                r.try_get::<String, _>("collection_id").unwrap_or_default(),
            )
        })
        .collect())
}

/// Update just a game's play status (single-column update).
pub async fn set_game_status(
    pool: &SqlitePool,
    id: &str,
    status_label: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE games SET status = ?2 WHERE id = ?1")
        .bind(id)
        .bind(status_label)
        .execute(pool)
        .await?;
    Ok(())
}

/// Begin a play session; returns its row id.
pub async fn start_session(pool: &SqlitePool, game_id: &str) -> Result<i64, sqlx::Error> {
    let now = chrono::Utc::now().to_rfc3339();
    let result = sqlx::query("INSERT INTO play_sessions (game_id, started_at) VALUES (?1, ?2)")
        .bind(game_id)
        .bind(&now)
        .execute(pool)
        .await?;
    Ok(result.last_insert_rowid())
}

/// End a session, record its duration, and roll the time into the game total.
pub async fn end_session(
    pool: &SqlitePool,
    session_id: i64,
    game_id: &str,
    duration_secs: i64,
) -> Result<(), sqlx::Error> {
    let now = chrono::Utc::now();
    let ended_at = now.to_rfc3339();
    let display = now.format("%Y-%m-%d %H:%M").to_string();
    sqlx::query("UPDATE play_sessions SET ended_at=?1, duration_secs=?2 WHERE id=?3")
        .bind(&ended_at)
        .bind(duration_secs)
        .bind(session_id)
        .execute(pool)
        .await?;
    sqlx::query(
        "UPDATE games SET playtime_secs = playtime_secs + ?1, last_played = ?2 WHERE id = ?3",
    )
    .bind(duration_secs)
    .bind(&display)
    .bind(game_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Sessions that were started but never ended (e.g. the app was closed while a
/// game was running). Used to resume or reconcile on startup.
pub async fn open_sessions(pool: &SqlitePool) -> Result<Vec<PlaySession>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, game_id, started_at, ended_at, duration_secs FROM play_sessions
         WHERE ended_at = '' ORDER BY started_at DESC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| PlaySession {
            id: r.try_get("id").unwrap_or(0),
            game_id: r.try_get("game_id").unwrap_or_default(),
            started_at: r.try_get("started_at").unwrap_or_default(),
            ended_at: r.try_get("ended_at").unwrap_or_default(),
            duration_secs: r.try_get("duration_secs").unwrap_or(0),
        })
        .collect())
}

/// First and last recorded session timestamps for a game (RFC3339).
pub async fn session_date_range(
    pool: &SqlitePool,
    game_id: &str,
) -> Result<(Option<String>, Option<String>), sqlx::Error> {
    let row: (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT MIN(started_at), MAX(started_at) FROM play_sessions
         WHERE game_id = ?1 AND duration_secs > 0",
    )
    .bind(game_id)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn sessions_for_game(
    pool: &SqlitePool,
    game_id: &str,
) -> Result<Vec<PlaySession>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, game_id, started_at, ended_at, duration_secs FROM play_sessions
         WHERE game_id = ?1 ORDER BY started_at DESC",
    )
    .bind(game_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| PlaySession {
            id: r.try_get("id").unwrap_or(0),
            game_id: r.try_get("game_id").unwrap_or_default(),
            started_at: r.try_get("started_at").unwrap_or_default(),
            ended_at: r.try_get("ended_at").unwrap_or_default(),
            duration_secs: r.try_get("duration_secs").unwrap_or(0),
        })
        .collect())
}

/// All completed sessions (for the time-series reports).
pub async fn all_sessions(pool: &SqlitePool) -> Result<Vec<PlaySession>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, game_id, started_at, ended_at, duration_secs FROM play_sessions
         WHERE ended_at != '' ORDER BY started_at",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| PlaySession {
            id: r.try_get("id").unwrap_or(0),
            game_id: r.try_get("game_id").unwrap_or_default(),
            started_at: r.try_get("started_at").unwrap_or_default(),
            ended_at: r.try_get("ended_at").unwrap_or_default(),
            duration_secs: r.try_get("duration_secs").unwrap_or(0),
        })
        .collect())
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
        sqlx::query("CREATE TABLE play_sessions (id INTEGER PRIMARY KEY AUTOINCREMENT, game_id TEXT NOT NULL, started_at TEXT NOT NULL, ended_at TEXT NOT NULL DEFAULT '', duration_secs INTEGER NOT NULL DEFAULT 0)").execute(&pool).await.unwrap();
        sqlx::query("CREATE TABLE collections (id TEXT PRIMARY KEY, name TEXT NOT NULL, sort INTEGER NOT NULL DEFAULT 0, sort_by TEXT NOT NULL DEFAULT 'name', nav_sort INTEGER NOT NULL DEFAULT 0)").execute(&pool).await.unwrap();
        sqlx::query("CREATE TABLE game_collections (game_id TEXT NOT NULL, collection_id TEXT NOT NULL, PRIMARY KEY (game_id, collection_id))").execute(&pool).await.unwrap();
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

    #[test]
    fn session_accumulates_playtime() {
        crate::runtime::block_on(async {
            let pool = mem_pool().await;
            let game = local_game("g1".into(), "Test".into());
            upsert_game(&pool, &game).await.unwrap();
            let sid = start_session(&pool, "g1").await.unwrap();
            end_session(&pool, sid, "g1", 3600).await.unwrap();
            let sid2 = start_session(&pool, "g1").await.unwrap();
            end_session(&pool, sid2, "g1", 1800).await.unwrap();
            let loaded = load_games(&pool).await.unwrap();
            assert_eq!(loaded[0].playtime_hours, 1.5); // 5400s
            let sessions = sessions_for_game(&pool, "g1").await.unwrap();
            assert_eq!(sessions.len(), 2);
            assert_eq!(sessions.iter().map(|s| s.duration_secs).sum::<i64>(), 5400);

            let (start, end) = session_date_range(&pool, "g1").await.unwrap();
            assert!(start.is_some() && end.is_some());
            let (none_start, none_end) = session_date_range(&pool, "missing").await.unwrap();
            assert!(none_start.is_none() && none_end.is_none());
        });
    }

    #[test]
    fn collection_crud_and_membership() {
        crate::runtime::block_on(async {
            let pool = mem_pool().await;
            let g = local_game("g1".into(), "Game".into());
            upsert_game(&pool, &g).await.unwrap();

            let c1 = create_collection(&pool, "Favorites").await.unwrap();
            let c2 = create_collection(&pool, "Backlog").await.unwrap();
            assert_ne!(c1.id, c2.id);
            let loaded = load_collections(&pool).await.unwrap();
            assert_eq!(loaded.len(), 2);
            // Ordered by sort: Favorites (1) before Backlog (2).
            assert_eq!(loaded[0].name, "Favorites");

            // A game can belong to many collections.
            add_game_to_collection(&pool, "g1", &c1.id).await.unwrap();
            add_game_to_collection(&pool, "g1", &c2.id).await.unwrap();
            // Idempotent.
            add_game_to_collection(&pool, "g1", &c1.id).await.unwrap();
            let memberships = load_memberships(&pool).await.unwrap();
            assert_eq!(memberships.len(), 2);

            remove_game_from_collection(&pool, "g1", &c1.id)
                .await
                .unwrap();
            assert_eq!(load_memberships(&pool).await.unwrap().len(), 1);

            rename_collection(&pool, &c2.id, "Later").await.unwrap();
            let loaded = load_collections(&pool).await.unwrap();
            assert!(loaded.iter().any(|c| c.name == "Later"));

            set_collection_sort(&pool, &c1.id, "playtime")
                .await
                .unwrap();
            let loaded = load_collections(&pool).await.unwrap();
            assert_eq!(loaded[0].sort_by, "playtime");

            // The nav order is independent of the wall order.
            reorder_nav_collections(&pool, &[c2.id.clone(), c1.id.clone()])
                .await
                .unwrap();
            let loaded = load_collections(&pool).await.unwrap();
            let nav_c1 = loaded.iter().find(|c| c.id == c1.id).unwrap();
            let nav_c2 = loaded.iter().find(|c| c.id == c2.id).unwrap();
            assert_eq!((nav_c2.nav_sort, nav_c1.nav_sort), (0, 1));
            assert!(nav_c1.sort < nav_c2.sort, "wall order must stay unchanged");

            reorder_collections(&pool, &[c2.id.clone(), c1.id.clone()])
                .await
                .unwrap();
            let loaded = load_collections(&pool).await.unwrap();
            assert_eq!(loaded[0].id, c2.id);
            assert_eq!(loaded[1].id, c1.id);

            // Deleting a collection clears its memberships.
            delete_collection(&pool, &c2.id).await.unwrap();
            assert_eq!(load_memberships(&pool).await.unwrap().len(), 0);
            assert_eq!(load_collections(&pool).await.unwrap().len(), 1);
        });
    }

    #[test]
    fn set_status_updates_row() {
        crate::runtime::block_on(async {
            let pool = mem_pool().await;
            let g = local_game("g1".into(), "Game".into());
            upsert_game(&pool, &g).await.unwrap();
            set_game_status(&pool, "g1", "Finished").await.unwrap();
            let loaded = load_games(&pool).await.unwrap();
            assert_eq!(loaded[0].status, crate::data::PlayStatus::Finished);
        });
    }
}
