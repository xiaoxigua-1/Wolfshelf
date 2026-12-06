//! Client-owned collections and membership.
//!
//! Collections are a browsing concern: the admin GUI only manages games, and
//! the browse GUI is the only writer here.

use sqlx::Row;
use sqlx::sqlite::SqlitePool;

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

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn mem_pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query(
            "CREATE TABLE collections (id TEXT PRIMARY KEY, name TEXT NOT NULL, sort INTEGER NOT NULL DEFAULT 0, sort_by TEXT NOT NULL DEFAULT 'name', nav_sort INTEGER NOT NULL DEFAULT 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE game_collections (game_id TEXT NOT NULL, collection_id TEXT NOT NULL, PRIMARY KEY (game_id, collection_id))",
        )
        .execute(&pool)
        .await
        .unwrap();
        pool
    }

    #[test]
    fn collection_crud_and_membership() {
        crate::runtime::block_on(async {
            let pool = mem_pool().await;
            let c1 = create_collection(&pool, "Favorites").await.unwrap();
            let c2 = create_collection(&pool, "Backlog").await.unwrap();
            assert_ne!(c1.id, c2.id);

            add_game_to_collection(&pool, "g1", &c1.id).await.unwrap();
            add_game_to_collection(&pool, "g1", &c2.id).await.unwrap();
            // Duplicate membership is ignored.
            add_game_to_collection(&pool, "g1", &c1.id).await.unwrap();
            assert_eq!(load_memberships(&pool).await.unwrap().len(), 2);

            rename_collection(&pool, &c1.id, "Favs").await.unwrap();
            let loaded = load_collections(&pool).await.unwrap();
            assert_eq!(loaded[0].name, "Favs");

            set_collection_sort(&pool, &c1.id, "playtime")
                .await
                .unwrap();
            let loaded = load_collections(&pool).await.unwrap();
            assert_eq!(loaded[0].sort_by, "playtime");

            remove_game_from_collection(&pool, "g1", &c1.id)
                .await
                .unwrap();
            assert_eq!(load_memberships(&pool).await.unwrap().len(), 1);

            delete_collection(&pool, &c2.id).await.unwrap();
            assert_eq!(load_memberships(&pool).await.unwrap().len(), 0);
            assert_eq!(load_collections(&pool).await.unwrap().len(), 1);
        });
    }
}
