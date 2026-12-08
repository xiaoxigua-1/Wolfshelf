//! Library data model + the app-wide game store (backed by SQLite via `db`).
//! No preset/mock content: the library shows only what is persisted in the DB.

use std::collections::{HashMap, HashSet};

use gpui_kit::{Global, Hsla, hsla};
use rust_i18n::t;

/// Play status — fixed set mirroring vnite's `record.playStatus` (there is no
/// "wishlist" status; a wishlist is a user-defined collection instead).
#[derive(
    Clone, Copy, PartialEq, Eq, Debug, strum::Display, strum::IntoStaticStr, strum::EnumString,
)]
pub enum PlayStatus {
    Unplayed,
    Playing,
    Partial,
    #[strum(serialize = "Finished", serialize = "Completed")]
    Finished,
    Multiple,
    #[strum(serialize = "Shelved", serialize = "On hold", serialize = "Dropped")]
    Shelved,
}

impl PlayStatus {
    pub fn label(self) -> String {
        match self {
            PlayStatus::Unplayed => t!("status.unplayed").to_string(),
            PlayStatus::Playing => t!("status.playing").to_string(),
            PlayStatus::Partial => t!("status.partial").to_string(),
            PlayStatus::Finished => t!("status.finished").to_string(),
            PlayStatus::Multiple => t!("status.multiple").to_string(),
            PlayStatus::Shelved => t!("status.shelved").to_string(),
        }
    }

    /// All statuses in vnite's display order (`DEFAULT_PLAY_STATUS_ORDER`).
    pub const ALL: [PlayStatus; 6] = [
        PlayStatus::Unplayed,
        PlayStatus::Playing,
        PlayStatus::Partial,
        PlayStatus::Finished,
        PlayStatus::Multiple,
        PlayStatus::Shelved,
    ];
}

#[derive(Clone)]
pub struct Game {
    pub id: String,
    pub title: String,
    pub original_name: String,
    pub developer: String,
    pub release_date: String,
    pub playtime_hours: f64,
    pub last_played: String,
    /// 0-10, 0 = unscored
    pub score: u8,
    pub status: PlayStatus,
    pub tags: Vec<String>,
    pub description: String,
    pub poster: Hsla,
    /// Game folder / exe location (vnite dirPath).
    pub dir_path: String,
    /// Chosen executable, relative to `dir_path`; empty = auto-detect.
    pub exe_path: String,
    /// Scraper provider label this entry came from ("DLsite", "Steam", …).
    pub source: String,
    /// Local cached cover image path; empty = no image (placeholder shown).
    pub cover_path: String,
    /// Local cached wide banner/hero image path (vnite background); empty = none.
    pub banner_path: String,
    /// Enable Proton debug logging (PROTON_LOG / PROTON_LOG_DIR) for this game.
    pub debug_log: bool,
    /// umu-launcher PROTONPATH value (version name or path); empty = UMU-Proton.
    pub proton_version: String,
}

/// User-defined collection (mirrors vnite's `gameCollectionDoc` at the model
/// level: id + name + sort). Membership lives in [`GameLibrary::membership`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Collection {
    pub id: String,
    pub name: String,
    /// Manual display order on the game wall.
    pub sort: i64,
    /// Sort mode used by the game wall for this collection (`name`,
    /// `playtime`, `last_played`, `score`).
    pub sort_by: String,
    /// Manual display order in the library nav.
    pub nav_sort: i64,
}

impl Default for Collection {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            sort: 0,
            sort_by: "name".to_string(),
            nav_sort: 0,
        }
    }
}

/// The Wolf profile ("user") the client is acting as. Its id also selects
/// which client database is opened, so each user's play data is separate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveUser {
    pub id: String,
    pub name: String,
}

impl Global for ActiveUser {}

/// App-wide game store, loaded from the admin TOML at startup.
pub struct GameLibrary {
    pub games: Vec<Game>,
    /// User-defined collections, ordered by `sort`.
    pub collections: Vec<Collection>,
    /// game_id -> set of collection_ids it belongs to (many-to-many).
    pub membership: HashMap<String, HashSet<String>>,
}

impl Global for GameLibrary {}

impl GameLibrary {
    /// Add a game unless its id already exists. Returns false on duplicate.
    pub fn add(cx: &mut gpui_kit::App, game: Game) -> bool {
        let store = cx.global_mut::<Self>();
        if store.games.iter().any(|g| g.id == game.id) {
            return false;
        }
        store.games.push(game);
        cx.refresh_windows();
        true
    }

    /// Remove a game from the in-memory cache (DB deletion is done separately).
    pub fn remove(cx: &mut gpui_kit::App, id: &str) {
        let store = cx.global_mut::<Self>();
        store.games.retain(|g| g.id != id);
        store.membership.remove(id);
        cx.refresh_windows();
    }

    /// Find a game by id (cloned).
    pub fn game(cx: &gpui_kit::App, id: &str) -> Option<Game> {
        cx.global::<Self>()
            .games
            .iter()
            .find(|g| g.id == id)
            .cloned()
    }

    /// Collections a game belongs to (ids).
    pub fn collections_of(cx: &gpui_kit::App, game_id: &str) -> HashSet<String> {
        cx.global::<Self>()
            .membership
            .get(game_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Games in a collection, in the source `games` order (filtered by id).
    pub fn games_in_collection(store: &Self, collection_id: &str) -> Vec<Game> {
        store
            .games
            .iter()
            .filter(|g| {
                store
                    .membership
                    .get(&g.id)
                    .is_some_and(|set| set.contains(collection_id))
            })
            .cloned()
            .collect()
    }

    /// Update a game's status in memory (DB write is done separately).
    pub fn set_status(cx: &mut gpui_kit::App, id: &str, status: PlayStatus) {
        let store = cx.global_mut::<Self>();
        if let Some(game) = store.games.iter_mut().find(|g| g.id == id) {
            game.status = status;
        }
        cx.refresh_windows();
    }

    /// Replace a game's editable fields in memory (DB write is separate).
    pub fn replace(cx: &mut gpui_kit::App, game: Game) {
        let store = cx.global_mut::<Self>();
        if let Some(existing) = store.games.iter_mut().find(|g| g.id == game.id) {
            *existing = game;
        }
        cx.refresh_windows();
    }

    /// Add recorded playtime (seconds) and stamp `last_played` in memory.
    pub fn add_playtime(cx: &mut gpui_kit::App, id: &str, seconds: i64) {
        let now = chrono::Utc::now().format("%Y-%m-%d %H:%M").to_string();
        let store = cx.global_mut::<Self>();
        if let Some(game) = store.games.iter_mut().find(|g| g.id == id) {
            game.playtime_hours += seconds as f64 / 3600.0;
            game.last_played = now;
        }
        cx.refresh_windows();
    }

    /// Add a game to a collection in memory.
    pub fn add_membership(cx: &mut gpui_kit::App, game_id: &str, collection_id: &str) {
        cx.global_mut::<Self>()
            .membership
            .entry(game_id.to_string())
            .or_default()
            .insert(collection_id.to_string());
        cx.refresh_windows();
    }

    /// Remove a game from a collection in memory.
    pub fn remove_membership(cx: &mut gpui_kit::App, game_id: &str, collection_id: &str) {
        if let Some(set) = cx.global_mut::<Self>().membership.get_mut(game_id) {
            set.remove(collection_id);
        }
        cx.refresh_windows();
    }

    /// Insert a new collection in memory (kept sorted by `sort`).
    pub fn add_collection(cx: &mut gpui_kit::App, collection: Collection) {
        let store = cx.global_mut::<Self>();
        store.collections.push(collection);
        store.collections.sort_by_key(|c| c.sort);
        cx.refresh_windows();
    }

    /// Rename a collection in memory.
    pub fn rename_collection(cx: &mut gpui_kit::App, id: &str, name: &str) {
        if let Some(c) = cx
            .global_mut::<Self>()
            .collections
            .iter_mut()
            .find(|c| c.id == id)
        {
            c.name = name.to_string();
        }
        cx.refresh_windows();
    }

    /// Remove a collection and its memberships in memory.
    pub fn remove_collection(cx: &mut gpui_kit::App, id: &str) {
        let store = cx.global_mut::<Self>();
        store.collections.retain(|c| c.id != id);
        for set in store.membership.values_mut() {
            set.remove(id);
        }
        cx.refresh_windows();
    }

    /// Update a collection's wall sort mode in memory.
    pub fn set_collection_sort(cx: &mut gpui_kit::App, id: &str, sort_by: &str) {
        if let Some(c) = cx
            .global_mut::<Self>()
            .collections
            .iter_mut()
            .find(|c| c.id == id)
        {
            c.sort_by = sort_by.to_string();
        }
        cx.refresh_windows();
    }

    /// Move `dragged` to `target`'s position in the manual collection order.
    /// Dragging downward lands after the target; dragging upward lands before.
    pub fn reorder_collection(cx: &mut gpui_kit::App, dragged: &str, target: &str) {
        let store = cx.global_mut::<Self>();
        let Some(from) = store.collections.iter().position(|c| c.id == dragged) else {
            return;
        };
        let Some(to) = store.collections.iter().position(|c| c.id == target) else {
            return;
        };
        if from == to {
            return;
        }
        let item = store.collections.remove(from);
        store
            .collections
            .insert(to.min(store.collections.len()), item);
        for (ix, collection) in store.collections.iter_mut().enumerate() {
            collection.sort = ix as i64;
        }
        cx.refresh_windows();
    }

    /// Collection id/name pairs for menus.
    pub fn collection_options(cx: &gpui_kit::App) -> Vec<(String, String)> {
        cx.global::<Self>()
            .collections
            .iter()
            .map(|c| (c.id.clone(), c.name.clone()))
            .collect()
    }

    /// Apply wall sort positions (collection ids with their new `sort` value).
    pub fn apply_wall_order(cx: &mut gpui_kit::App, positions: &[(String, i64)]) {
        let store = cx.global_mut::<Self>();
        for (id, position) in positions {
            if let Some(collection) = store.collections.iter_mut().find(|c| &c.id == id) {
                collection.sort = *position;
            }
        }
        store.collections.sort_by_key(|c| c.sort);
        cx.refresh_windows();
    }

    /// Apply the nav-only collection order without changing the wall order.
    pub fn apply_nav_collection_order(cx: &mut gpui_kit::App, ids: &[String]) {
        let store = cx.global_mut::<Self>();
        for (ix, id) in ids.iter().enumerate() {
            if let Some(collection) = store.collections.iter_mut().find(|c| &c.id == id) {
                collection.nav_sort = ix as i64;
            }
        }
        cx.refresh_windows();
    }
}

pub fn hue(h: f32) -> Hsla {
    hsla(h / 360.0, 0.42, 0.38, 1.0)
}

/// Deterministic poster hue from a game id (for games without artwork).
pub fn hue_from_id(id: &str) -> Hsla {
    let hash = id
        .bytes()
        .fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
    hue((hash % 360) as f32)
}

/// Build a library entry from scraped DLsite metadata.
pub fn game_from_dlsite(
    id: &str,
    meta: &crate::scraper::dlsite::GameMetadata,
    score: Option<f64>,
) -> Game {
    // The overview renders plain text; strip HTML from the scraped description.
    let description = strip_html(&meta.description);
    Game {
        id: id.to_string(),
        title: meta.name.clone(),
        original_name: meta.original_name.clone(),
        developer: meta.developers.first().cloned().unwrap_or_default(),
        release_date: meta.release_date.clone(),
        playtime_hours: 0.0,
        last_played: "—".to_string(),
        score: score.map(|s| s.round().clamp(0.0, 10.0) as u8).unwrap_or(0),
        status: PlayStatus::Unplayed,
        tags: meta.tags.iter().take(8).cloned().collect(),
        description,
        poster: hue_from_id(id),
        dir_path: String::new(),
        exe_path: String::new(),
        source: "DLsite".to_string(),
        cover_path: String::new(),
        banner_path: String::new(),
        debug_log: false,
        proton_version: String::new(),
    }
}

/// A local (unscraped) game entry.
pub fn local_game(id: String, title: String) -> Game {
    Game {
        poster: hue_from_id(&id),
        id,
        title,
        original_name: String::new(),
        developer: "Local".to_string(),
        release_date: String::new(),
        playtime_hours: 0.0,
        last_played: "—".to_string(),
        score: 0,
        status: PlayStatus::Unplayed,
        tags: vec!["Local".to_string()],
        description: String::new(),
        dir_path: String::new(),
        exe_path: String::new(),
        source: "Local".to_string(),
        cover_path: String::new(),
        banner_path: String::new(),
        debug_log: false,
        proton_version: String::new(),
    }
}

fn strip_html(html: &str) -> String {
    use std::sync::OnceLock;
    static TAG: OnceLock<regex::Regex> = OnceLock::new();
    static WS: OnceLock<regex::Regex> = OnceLock::new();
    let tag = TAG.get_or_init(|| regex::Regex::new(r"<[^>]+>").unwrap());
    let ws = WS.get_or_init(|| regex::Regex::new(r"\s{2,}").unwrap());
    let text = tag.replace_all(html, " ");
    ws.replace_all(text.trim(), " ").into_owned()
}
