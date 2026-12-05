//! Library page: resizable game list + showcase poster wall + game detail.
//! Mirrors vnite's Library layout (docs/vnite-ui-design.md §5).

use std::collections::{HashMap, HashSet};
use std::error::Error as _;
use std::time::Duration;

use crate::data::{self, Game, PlayStatus};
use gpui_kit::component::{
    Disableable as _, Sizable as _, WindowExt as _,
    button::ButtonVariants as _,
    date_picker::{DatePickerEvent, DatePickerState},
    input::{InputEvent, InputState},
    menu::{ContextMenuExt as _, DropdownMenu as _},
    resizable::{h_resizable, resizable_panel},
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit::{prelude::FluentBuilder as _, *};
use rust_i18n::t;

mod actions;
mod detail;
mod dialogs;
mod helpers;
mod list;

pub use helpers::empty_state;

#[derive(Clone, Copy, PartialEq, Eq, strum::Display, strum::IntoStaticStr)]
pub enum SortBy {
    Name,
    Playtime,
    #[strum(serialize = "last_played")]
    LastPlayed,
    Score,
}

impl SortBy {
    pub fn label(self) -> String {
        match self {
            Self::Name => t!("sort.name").to_string(),
            Self::Playtime => t!("sort.playtime").to_string(),
            Self::LastPlayed => t!("sort.last_played").to_string(),
            Self::Score => t!("sort.score").to_string(),
        }
    }

    pub fn id_part(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Playtime => "playtime",
            Self::LastPlayed => "last_played",
            Self::Score => "score",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "playtime" => Self::Playtime,
            "last_played" => Self::LastPlayed,
            "score" => Self::Score,
            _ => Self::Name,
        }
    }

    pub fn apply(self, games: &mut [Game]) {
        match self {
            Self::Name => games.sort_by(|a, b| a.title.cmp(&b.title)),
            Self::Playtime => games.sort_by(|a, b| b.playtime_hours.total_cmp(&a.playtime_hours)),
            Self::LastPlayed => games.sort_by(|a, b| b.last_played.cmp(&a.last_played)),
            Self::Score => games.sort_by(|a, b| b.score.cmp(&a.score)),
        }
    }
}

/// Which metadata field the library filter applies to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FilterField {
    Developer,
    Source,
    Tag,
}

impl FilterField {
    pub fn label(self) -> String {
        match self {
            Self::Developer => t!("filter.developer").to_string(),
            Self::Source => t!("filter.source").to_string(),
            Self::Tag => t!("filter.tag").to_string(),
        }
    }

    pub fn id_part(self) -> &'static str {
        match self {
            Self::Developer => "developer",
            Self::Source => "source",
            Self::Tag => "tag",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct GameFilter {
    pub field: FilterField,
    pub value: String,
}

impl GameFilter {
    /// OR within a field, AND across fields.
    fn matches_all(filters: &[GameFilter], game: &Game) -> bool {
        for field in [FilterField::Developer, FilterField::Source] {
            let values: Vec<&str> = filters
                .iter()
                .filter(|f| f.field == field)
                .map(|f| f.value.as_str())
                .collect();
            if values.is_empty() {
                continue;
            }
            let matched = match field {
                FilterField::Developer => values
                    .iter()
                    .any(|v| game.developer.eq_ignore_ascii_case(v)),
                FilterField::Source => values.iter().any(|v| game.source.eq_ignore_ascii_case(v)),
                FilterField::Tag => false,
            };
            if !matched {
                return false;
            }
        }
        let tags: Vec<&str> = filters
            .iter()
            .filter(|f| f.field == FilterField::Tag)
            .map(|f| f.value.as_str())
            .collect();
        tags.is_empty() || game.tags.iter().any(|tag| tags.iter().any(|v| tag == v))
    }
}

/// Drag payload carrying a game id from a list row / poster to a collection
/// header (drag & drop onto a collection to add it).
#[derive(Clone)]
struct GameDrag(String);

/// Drag payload for reordering collections (nav or wall section headers).
#[derive(Clone)]
struct CollectionDrag(String);

/// Minimal drag preview: the game's cover thumbnail.
struct GameDragPreview {
    title: String,
}

impl Render for GameDragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded(px(6.0))
            .bg(gpui_kit::hsla(223.0 / 360.0, 0.5, 0.4, 0.95))
            .text_xs()
            .text_color(gpui_kit::hsla(0.0, 0.0, 1.0, 1.0))
            .child(self.title.clone())
    }
}

/// A flat entry in the library list: a collapsible group header or a game row.
enum ListEntry {
    Header {
        key: String,
        label: String,
        count: usize,
        collapsed: bool,
        /// `Some(id)` when this header is a user-defined collection (enables
        /// rename/delete context menu + drop target); `None` otherwise.
        collection_id: Option<String>,
    },
    Row(Game),
}

/// An in-progress play session tracked while a game is running.
struct ActiveSession {
    id: i64,
    started_at: chrono::DateTime<chrono::Utc>,
}

/// Result of reconciling the tracked sessions with Wolf + the database.
struct Reconcile {
    running: Vec<String>,
    active: HashMap<String, ActiveSession>,
    /// (game_id, recorded seconds) for sessions that just ended.
    ended: Vec<(String, i64)>,
}

pub struct LibraryView {
    pub search: Entity<InputState>,
    pub query: String,
    pub filters: Vec<GameFilter>,
    pub sort: SortBy,
    pub selected: Option<String>,
    /// Batch-selection mode (checkbox overlays on rows/posters).
    pub selecting: bool,
    pub selection: HashSet<String>,
    /// Anchor for shift-click range selection.
    selection_anchor: Option<String>,
    pub detail_tab: usize,
    pub running: HashSet<String>,
    /// In-progress play sessions (game id -> session row + start time).
    sessions: HashMap<String, ActiveSession>,
    /// Cached per-game play history for the Record tab.
    history: HashMap<String, Vec<crate::db::PlaySession>>,
    /// Record tab chart filters (empty = unbounded / no minimum).
    record_start: String,
    record_end: String,
    record_min: String,
    record_start_picker: Entity<DatePickerState>,
    record_end_picker: Entity<DatePickerState>,
    record_min_input: Entity<InputState>,
    /// Guard against overlapping Wolf reconciliation requests.
    syncing: bool,
    /// A Wolf event arrived while a reconciliation was in flight.
    sync_pending: bool,
    /// Collapsed group keys in the nav list.
    collapsed: HashSet<String>,
    /// Collapsed group keys on the game wall (independent of the nav).
    wall_collapsed: HashSet<String>,
    /// Sort mode for the wall's All games section.
    all_games_sort: SortBy,
    /// Position of the All games section among the wall's collections.
    wall_all_position: i64,
    /// Whether each wall group wraps onto more than one poster row.
    wall_multiline: HashMap<String, bool>,
    /// Collection and half currently hovered while dragging in the nav.
    nav_drag_hover: Option<(String, bool)>,
    /// Measured bounds of nav groups (collection id -> top, bottom).
    nav_group_bounds: HashMap<String, (f32, f32)>,
    /// Full-screen collection reorder mode and its working order.
    pub collection_sort_mode: bool,
    collection_sort_order: Vec<String>,
    /// Detail-view history for the titlebar back/forward buttons.
    detail_back: Vec<Option<String>>,
    detail_forward: Vec<Option<String>>,
    /// Collection currently being dragged in sort mode.
    collection_sort_dragging: Option<String>,
    /// Last hovered (target id, insert-after) so repeated moves are ignored.
    collection_sort_hover: Option<(String, bool)>,
    collection_sort_scroll: ScrollHandle,
    showcase_scroll: ScrollHandle,
    list_scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl LibraryView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t!("library.search")));
        let record_start_picker =
            cx.new(|cx| DatePickerState::new(window, cx).date_format("%Y-%m-%d"));
        let record_end_picker =
            cx.new(|cx| DatePickerState::new(window, cx).date_format("%Y-%m-%d"));
        let record_min_input = cx.new(|cx| InputState::new(window, cx).placeholder("0"));
        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe(&search, |this, state, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.query = state.read(cx).value().to_string();
                cx.notify();
            }
        }));
        subscriptions.push(cx.subscribe(
            &record_start_picker,
            |this, _, event: &DatePickerEvent, cx| {
                let DatePickerEvent::Change(value) = event;
                this.record_start = value
                    .start()
                    .map(|dt| dt.strftime("%Y-%m-%d").to_string())
                    .unwrap_or_default();
                cx.notify();
            },
        ));
        subscriptions.push(cx.subscribe(
            &record_end_picker,
            |this, _, event: &DatePickerEvent, cx| {
                let DatePickerEvent::Change(value) = event;
                this.record_end = value
                    .start()
                    .map(|dt| dt.strftime("%Y-%m-%d").to_string())
                    .unwrap_or_default();
                cx.notify();
            },
        ));
        subscriptions.push(cx.subscribe(&record_min_input, |this, state, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.record_min = state.read(cx).value().to_string();
                cx.notify();
            }
        }));
        let mut view = Self {
            search,
            query: String::new(),
            filters: Vec::new(),
            sort: SortBy::Name,
            selected: None,
            selecting: false,
            selection: HashSet::new(),
            selection_anchor: None,
            detail_tab: 0,
            running: HashSet::new(),
            sessions: HashMap::new(),
            history: HashMap::new(),
            record_start: String::new(),
            record_end: String::new(),
            record_min: String::new(),
            record_start_picker,
            record_end_picker,
            record_min_input,
            syncing: false,
            sync_pending: false,
            collapsed: HashSet::new(),
            wall_collapsed: HashSet::new(),
            all_games_sort: SortBy::from_id(&crate::settings::Settings::load().wall_all_sort),
            wall_all_position: crate::settings::Settings::load().wall_all_position,
            wall_multiline: HashMap::new(),
            nav_drag_hover: None,
            nav_group_bounds: HashMap::new(),
            collection_sort_mode: false,
            collection_sort_order: Vec::new(),
            detail_back: Vec::new(),
            detail_forward: Vec::new(),
            collection_sort_dragging: None,
            collection_sort_hover: None,
            collection_sort_scroll: ScrollHandle::new(),
            showcase_scroll: ScrollHandle::new(),
            list_scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        // Status is an auto-derived view of Wolf's actual lobby/container state:
        // sync once, then reconcile whenever Wolf publishes a lobby/container
        // event (the SSE watcher also syncs after every reconnect).
        view.sync_wolf_status(cx);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<()>();
        crate::wolf::spawn_event_watcher(tx);
        cx.spawn(async move |this, cx| {
            while rx.recv().await.is_some() {
                // Give Wolf's state room to settle before the full reconcile.
                cx.background_executor()
                    .timer(Duration::from_millis(600))
                    .await;
                if this
                    .update(cx, |view, cx| view.sync_wolf_status(cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        view
    }

    pub fn go_home(&mut self, cx: &mut Context<Self>) {
        self.selected = None;
        self.selecting = false;
        self.selection.clear();
        self.selection_anchor = None;
        cx.notify();
    }

    /// Status auto-update interface. Status is derived from play events rather
    /// than changed by hand, so this is the single place that writes it
    /// (memory + DB). Call it from the play lifecycle hooks below.
    fn update_game_status(&mut self, id: &str, status: PlayStatus, cx: &mut Context<Self>) {
        log::debug!("game {id} status -> {status}");
        data::GameLibrary::set_status(cx, id, status);
        let pool = cx.global::<crate::db::Database>().0.clone();
        let id = id.to_string();
        let label = status.label();
        cx.background_spawn(async move {
            let _ = crate::runtime::block_on(crate::db::set_game_status(&pool, &id, &label));
        })
        .detach();
        cx.notify();
    }

    /// Open the native picker and write the chosen path into `target`.
    pub fn set_filter(&mut self, filter: Option<GameFilter>, cx: &mut Context<Self>) {
        self.filters = filter.into_iter().collect();
        cx.notify();
    }

    /// Set a checkbox filter's state explicitly.
    pub fn set_filter_enabled(
        &mut self,
        filter: GameFilter,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let pos = self.filters.iter().position(|f| f == &filter);
        match (enabled, pos) {
            (true, None) => self.filters.push(filter),
            (false, Some(pos)) => {
                self.filters.remove(pos);
            }
            _ => return,
        }
        cx.notify();
    }

    pub fn clear_filters(&mut self, cx: &mut Context<Self>) {
        if !self.filters.is_empty() {
            self.filters.clear();
            cx.notify();
        }
    }

    pub fn set_sort(&mut self, sort: SortBy, cx: &mut Context<Self>) {
        self.sort = sort;
        cx.notify();
    }

    pub(super) fn set_all_games_sort(&mut self, sort: SortBy, cx: &mut Context<Self>) {
        self.all_games_sort = sort;
        let mut settings = crate::settings::Settings::load();
        settings.wall_all_sort = sort.id_part().to_string();
        settings.save();
        cx.notify();
    }

    fn toggle_group(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&key) {
            self.collapsed.insert(key);
        }
        cx.notify();
    }

    fn toggle_wall_group(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.wall_collapsed.remove(&key) {
            self.wall_collapsed.insert(key);
        }
        cx.notify();
    }

    fn visible_games(&self, cx: &App) -> Vec<Game> {
        let q = self.query.trim().to_lowercase();
        let mut games: Vec<Game> = cx
            .global::<data::GameLibrary>()
            .games
            .clone()
            .into_iter()
            .filter(|g| {
                (q.is_empty()
                    || g.title.to_lowercase().contains(&q)
                    || g.original_name.to_lowercase().contains(&q))
                    && GameFilter::matches_all(&self.filters, g)
            })
            .collect();
        self.sort.apply(&mut games);
        games
    }

    /// Games shown on the wall: only the search query applies; the nav filter
    /// and nav sort do not affect the wall (each collection sorts itself).
    fn wall_games(&self, cx: &App) -> Vec<Game> {
        let q = self.query.trim().to_lowercase();
        cx.global::<data::GameLibrary>()
            .games
            .iter()
            .filter(|g| {
                q.is_empty()
                    || g.title.to_lowercase().contains(&q)
                    || g.original_name.to_lowercase().contains(&q)
            })
            .cloned()
            .collect()
    }
}

impl Render for LibraryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected.as_deref().and_then(|id| {
            cx.global::<data::GameLibrary>()
                .games
                .iter()
                .find(|g| g.id == id)
                .cloned()
        });

        let content: AnyElement = if self.collection_sort_mode {
            self.render_collection_sort(cx)
        } else if self.selecting {
            self.render_showcase(window, cx).into_any_element()
        } else {
            match &selected {
                Some(game) => {
                    let game = game.clone();
                    self.render_detail(&game, window, cx).into_any_element()
                }
                None => self.render_showcase(window, cx).into_any_element(),
            }
        };

        let mut right = v_flex().size_full();
        if self.selecting && !self.collection_sort_mode {
            right = right.child(self.render_selection_bar(cx));
        }
        right = right.child(div().flex_1().min_h_0().overflow_hidden().child(content));

        h_resizable("library-split")
            .child(
                resizable_panel()
                    .size(px(270.0))
                    .size_range(px(0.0)..px(400.0))
                    .child(self.render_list(cx)),
            )
            .child(resizable_panel().child(right))
    }
}
