//! Client database (play history and play state).
//!
//! Owned by the browse GUI. The admin GUI never writes it; it may read
//! playtime/status from here for display.

use sqlx::Row;
use sqlx::sqlite::{
    SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions, SqliteSynchronous,
};

use crate::data::PlayStatus;

/// Client database pool stored as a gpui global.
pub struct ClientDatabase(pub SqlitePool);
impl gpui_kit::Global for ClientDatabase {}

/// Clone the client pool out of the gpui global.
pub fn client_pool(cx: &gpui_kit::App) -> SqlitePool {
    cx.global::<ClientDatabase>().0.clone()
}

/// Play-history row (vnite-style session record).
#[derive(Debug, Clone)]
pub struct PlaySession {
    pub id: i64,
    pub game_id: String,
    pub started_at: String,
    pub ended_at: String,
    pub duration_secs: i64,
}

/// Per-game play state that the browse GUI owns (the admin `games` row no
/// longer carries it).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GamePlayState {
    pub playtime_secs: i64,
    pub last_played: String,
    pub status: Option<PlayStatus>,
}

/// Open (creating if needed) a Wolf profile's client database.
pub async fn open_client_for(profile_id: Option<&str>) -> Result<SqlitePool, sqlx::Error> {
    open_client_at(super::client_db_path_for(profile_id)).await
}

async fn open_client_at(path: std::path::PathBuf) -> Result<SqlitePool, sqlx::Error> {
    log::debug!("opening client database at {}", path.display());
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // Apply the pragmas through the connection options so every pooled
    // connection inherits them (a PRAGMA on one connection is not global).
    // WAL + synchronous=NORMAL also keeps the schema's commits cheap: with the
    // default rollback journal each DDL statement fsyncs the file, which made
    // opening the database take seconds on slow storage.
    let options = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(std::time::Duration::from_secs(5));

    let migrate = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options.clone())
        .await?;
    // One multi-statement batch so the schema is committed once instead of
    // once per table/index.
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS play_sessions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            game_id TEXT NOT NULL,
            started_at TEXT NOT NULL,
            ended_at TEXT NOT NULL DEFAULT '',
            duration_secs INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_sessions_game ON play_sessions(game_id);
        CREATE TABLE IF NOT EXISTS game_play_state (
            game_id TEXT PRIMARY KEY,
            playtime_secs INTEGER NOT NULL DEFAULT 0,
            last_played TEXT NOT NULL DEFAULT '—',
            status TEXT NOT NULL DEFAULT 'Unplayed'
        );
        CREATE TABLE IF NOT EXISTS collections (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            sort INTEGER NOT NULL DEFAULT 0,
            sort_by TEXT NOT NULL DEFAULT 'name',
            nav_sort INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS game_collections (
            game_id TEXT NOT NULL,
            collection_id TEXT NOT NULL,
            PRIMARY KEY (game_id, collection_id)
        );
        CREATE INDEX IF NOT EXISTS idx_gc_game ON game_collections(game_id);
        CREATE INDEX IF NOT EXISTS idx_gc_coll ON game_collections(collection_id);
        CREATE TABLE IF NOT EXISTS user_lock (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            password_hash TEXT NOT NULL
        );",
    )
    .execute(&migrate)
    .await?;
    migrate.close().await;

    SqlitePoolOptions::new()
        .max_connections(4)
        .connect_with(options)
        .await
}

/// Play state for every game that has one.
pub async fn load_play_states(
    pool: &SqlitePool,
) -> Result<std::collections::HashMap<String, GamePlayState>, sqlx::Error> {
    let rows =
        sqlx::query("SELECT game_id, playtime_secs, last_played, status FROM game_play_state")
            .fetch_all(pool)
            .await?;
    Ok(rows
        .iter()
        .map(|row| {
            let game_id: String = row.try_get("game_id").unwrap_or_default();
            let status_label: String = row.try_get("status").unwrap_or_else(|_| "Unplayed".into());
            let state = GamePlayState {
                playtime_secs: row.try_get("playtime_secs").unwrap_or(0),
                last_played: row.try_get("last_played").unwrap_or_else(|_| "—".into()),
                status: Some(status_label.parse().unwrap_or(PlayStatus::Unplayed)),
            };
            (game_id, state)
        })
        .collect())
}

/// Insert-or-update a game's play state.
pub async fn save_play_state(
    pool: &SqlitePool,
    game_id: &str,
    state: &GamePlayState,
) -> Result<(), sqlx::Error> {
    let status = state.status.unwrap_or(PlayStatus::Unplayed).to_string();
    sqlx::query(
        "INSERT INTO game_play_state (game_id, playtime_secs, last_played, status)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(game_id) DO UPDATE SET
            playtime_secs=excluded.playtime_secs,
            last_played=excluded.last_played,
            status=excluded.status",
    )
    .bind(game_id)
    .bind(state.playtime_secs)
    .bind(&state.last_played)
    .bind(&status)
    .execute(pool)
    .await?;
    Ok(())
}

/// Update just a game's play status.
pub async fn set_game_status(
    pool: &SqlitePool,
    id: &str,
    status_label: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO game_play_state (game_id, status) VALUES (?1, ?2)
         ON CONFLICT(game_id) DO UPDATE SET status=excluded.status",
    )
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

/// End a session, record its duration, and roll the time into the play state.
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
        "INSERT INTO game_play_state (game_id, playtime_secs, last_played)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(game_id) DO UPDATE SET
            playtime_secs = playtime_secs + excluded.playtime_secs,
            last_played = excluded.last_played",
    )
    .bind(game_id)
    .bind(duration_secs)
    .bind(&display)
    .execute(pool)
    .await?;
    Ok(())
}

/// Remove all play history for a deleted game.
pub async fn delete_game_history(pool: &SqlitePool, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM play_sessions WHERE game_id = ?1")
        .bind(id)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM game_play_state WHERE game_id = ?1")
        .bind(id)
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
    Ok(rows.iter().map(session_from_row).collect())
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
    Ok(rows.iter().map(session_from_row).collect())
}

/// All completed sessions (for the time-series reports).
pub async fn all_sessions(pool: &SqlitePool) -> Result<Vec<PlaySession>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, game_id, started_at, ended_at, duration_secs FROM play_sessions
         WHERE ended_at != '' ORDER BY started_at",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(session_from_row).collect())
}

fn session_from_row(row: &sqlx::sqlite::SqliteRow) -> PlaySession {
    PlaySession {
        id: row.try_get("id").unwrap_or(0),
        game_id: row.try_get("game_id").unwrap_or_default(),
        started_at: row.try_get("started_at").unwrap_or_default(),
        ended_at: row.try_get("ended_at").unwrap_or_default(),
        duration_secs: row.try_get("duration_secs").unwrap_or(0),
    }
}

/// The stored password digest for this user, or `None` when no password is set.
pub async fn load_password_hash(pool: &SqlitePool) -> Result<Option<String>, sqlx::Error> {
    let row: Option<(String,)> = sqlx::query_as("SELECT password_hash FROM user_lock WHERE id = 1")
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|(hash,)| hash))
}

/// Set (or replace) this user's password digest.
pub async fn save_password_hash(pool: &SqlitePool, hash: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO user_lock (id, password_hash) VALUES (1, ?1)
         ON CONFLICT(id) DO UPDATE SET password_hash = excluded.password_hash",
    )
    .bind(hash)
    .execute(pool)
    .await?;
    Ok(())
}

/// Remove the password, so the user is no longer prompted.
pub async fn clear_password_hash(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM user_lock WHERE id = 1")
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime;

    async fn mem_pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query(
            "CREATE TABLE play_sessions (id INTEGER PRIMARY KEY AUTOINCREMENT, game_id TEXT NOT NULL, started_at TEXT NOT NULL, ended_at TEXT NOT NULL DEFAULT '', duration_secs INTEGER NOT NULL DEFAULT 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE game_play_state (game_id TEXT PRIMARY KEY, playtime_secs INTEGER NOT NULL DEFAULT 0, last_played TEXT NOT NULL DEFAULT '—', status TEXT NOT NULL DEFAULT 'Unplayed')",
        )
        .execute(&pool)
        .await
        .unwrap();
        pool
    }

    #[test]
    fn password_lock_roundtrips() {
        runtime::block_on(async {
            let pool = mem_pool().await;
            sqlx::query(
                "CREATE TABLE user_lock (id INTEGER PRIMARY KEY CHECK (id = 1), password_hash TEXT NOT NULL)",
            )
            .execute(&pool)
            .await
            .unwrap();

            assert_eq!(load_password_hash(&pool).await.unwrap(), None);
            let hash = crate::password::hash("secret");
            save_password_hash(&pool, &hash).await.unwrap();
            let stored = load_password_hash(&pool).await.unwrap().unwrap();
            assert!(crate::password::verify(&stored, "secret"));

            clear_password_hash(&pool).await.unwrap();
            assert_eq!(load_password_hash(&pool).await.unwrap(), None);
        });
    }

    #[test]
    fn session_accumulates_playtime() {
        runtime::block_on(async {
            let pool = mem_pool().await;
            let sid = start_session(&pool, "g1").await.unwrap();
            end_session(&pool, sid, "g1", 3600).await.unwrap();
            let sid2 = start_session(&pool, "g1").await.unwrap();
            end_session(&pool, sid2, "g1", 1800).await.unwrap();

            let states = load_play_states(&pool).await.unwrap();
            assert_eq!(states["g1"].playtime_secs, 5400);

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
    fn status_is_written_to_play_state() {
        runtime::block_on(async {
            let pool = mem_pool().await;
            set_game_status(&pool, "g1", "Finished").await.unwrap();
            let states = load_play_states(&pool).await.unwrap();
            assert_eq!(states["g1"].status, Some(PlayStatus::Finished));
        });
    }

    #[test]
    fn saving_state_roundtrips() {
        runtime::block_on(async {
            let pool = mem_pool().await;
            let state = GamePlayState {
                playtime_secs: 120,
                last_played: "2026-01-01 10:00".into(),
                status: Some(PlayStatus::Playing),
            };
            save_play_state(&pool, "g1", &state).await.unwrap();
            let states = load_play_states(&pool).await.unwrap();
            assert_eq!(states["g1"], state);
        });
    }
}

#[cfg(test)]
mod open_speed {
    use super::*;
    use std::path::Path;

    #[test]
    fn schema_creation_is_fast() {
        // Use the real config directory: it has the slow fsync that made the
        // schema creation take ~9s with the rollback journal.
        let dir = crate::settings::Settings::config_path()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(std::env::temp_dir)
            .join("wolfshelf-open-speed");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.db");
        let start = std::time::Instant::now();
        crate::runtime::block_on(async {
            let pool = open_client_at(path.clone()).await.unwrap();
            pool.close().await;
        });
        let first = start.elapsed();
        let start = std::time::Instant::now();
        crate::runtime::block_on(async {
            let pool = open_client_at(path).await.unwrap();
            pool.close().await;
        });
        let second = start.elapsed();
        println!("first open: {first:?}, reopen: {second:?}");
        assert!(
            second < std::time::Duration::from_secs(2),
            "reopen too slow: {second:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
