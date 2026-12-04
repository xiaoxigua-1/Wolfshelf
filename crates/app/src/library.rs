//! Library page: resizable game list + showcase poster wall + game detail.
//! Mirrors vnite's Library layout (docs/vnite-ui-design.md §5).

use std::collections::{HashMap, HashSet};
use std::error::Error as _;
use std::time::Duration;

use crate::data::{self, Game, PlayStatus};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Disableable as _, Icon, Sizable as _, StyledExt, WindowExt as _,
    button::{Button, ButtonVariants as _},
    calendar::Date,
    chart::BarChart,
    date_picker::{DatePicker, DatePickerEvent, DatePickerState},
    dialog::DialogButtonProps,
    group_box::GroupBox,
    h_flex,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem},
    popover::Popover,
    resizable::{h_resizable, resizable_panel},
    scroll::ScrollableElement as _,
    tab::{Tab, TabBar},
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::{prelude::FluentBuilder as _, *};
use rust_i18n::t;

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
    fn matches(&self, game: &Game) -> bool {
        match self.field {
            FilterField::Developer => game.developer.eq_ignore_ascii_case(&self.value),
            FilterField::Source => game.source.eq_ignore_ascii_case(&self.value),
            FilterField::Tag => game.tags.iter().any(|tag| tag == &self.value),
        }
    }
}

/// Drag payload carrying a game id from a list row / poster to a collection
/// header (drag & drop onto a collection to add it).
#[derive(Clone)]
struct GameDrag(String);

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
    pub filter: Option<GameFilter>,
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
    collapsed: HashSet<String>,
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
            filter: None,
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
            collapsed: HashSet::new(),
            showcase_scroll: ScrollHandle::new(),
            list_scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        // Status is an auto-derived view of Wolf's actual lobby/container state:
        // sync once now and then poll, so games stopped outside the app (crash,
        // Wolf UI, …) also clear their status.
        view.sync_wolf_status(cx);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(3)).await;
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
    fn pick_path_into(
        target: Entity<InputState>,
        prompt: String,
        directories: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: !directories,
            directories,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        let handle = window.window_handle();
        cx.spawn(async move |cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(path) = paths.first() else { return };
            let value = path.to_string_lossy().to_string();
            let _ = cx.update_window(handle, move |_, window, cx| {
                target.update(cx, |state, cx| state.set_value(value, window, cx));
                cx.refresh_windows();
            });
        })
        .detach();
    }

    /// A read-only field that looks like an input but opens `on_click` when
    /// clicked (used for native path pickers).
    fn clickable_path(
        value: SharedString,
        id: &'static str,
        placeholder: String,
        cx: &App,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let empty = value.is_empty();
        let hover_bg = cx.theme().secondary;
        let label = if empty {
            SharedString::from(placeholder)
        } else {
            value
        };
        div()
            .id(id)
            .h(px(32.0))
            .w_full()
            .px_3()
            .flex()
            .items_center()
            .rounded(px(6.0))
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .cursor_pointer()
            .hover(move |style| style.bg(hover_bg))
            .text_sm()
            .text_color(if empty {
                cx.theme().muted_foreground
            } else {
                cx.theme().foreground
            })
            .truncate()
            .child(label)
            .on_click(on_click)
            .into_any_element()
    }

    /// Pick an executable and store it relative to the game folder.
    fn pick_exe_into(
        target: Entity<InputState>,
        dir_target: Entity<InputState>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t!("properties.pick_exe").into()),
        });
        let handle = window.window_handle();
        cx.spawn(async move |cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(chosen) = paths.first().cloned() else {
                return;
            };
            let _ = cx.update_window(handle, move |_, window, cx| {
                let dir = dir_target.read(cx).value().to_string();
                let rel = crate::exe::relative_to_dir(std::path::Path::new(&dir), &chosen);
                target.update(cx, |state, cx| state.set_value(rel, window, cx));
                cx.refresh_windows();
            });
        })
        .detach();
    }

    /// vnite-style Properties dialog: edit metadata, media paths and launch
    /// settings (including the executable) in one form. Metadata is editable
    /// even when scraping returned nothing.
    fn prompt_properties(&mut self, game_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(game) = data::GameLibrary::game(cx, &game_id) else {
            return;
        };

        let title_input =
            cx.new(|cx| InputState::new(window, cx).default_value(game.title.clone()));
        let original_input =
            cx.new(|cx| InputState::new(window, cx).default_value(game.original_name.clone()));
        let developer_input =
            cx.new(|cx| InputState::new(window, cx).default_value(game.developer.clone()));
        let release_input = cx.new(|cx| {
            let mut state = DatePickerState::new(window, cx).date_format("%Y-%m-%d");
            if let Ok(date) = game.release_date.parse::<jiff::civil::Date>() {
                state.set_date(Date::Single(Some(date)), window, cx);
            }
            state
        });
        let tags_input =
            cx.new(|cx| InputState::new(window, cx).default_value(game.tags.join(", ")));
        let score_input =
            cx.new(|cx| InputState::new(window, cx).default_value(game.score.to_string()));
        let dir_input =
            cx.new(|cx| InputState::new(window, cx).default_value(game.dir_path.clone()));
        let cover_input =
            cx.new(|cx| InputState::new(window, cx).default_value(game.cover_path.clone()));
        let banner_input =
            cx.new(|cx| InputState::new(window, cx).default_value(game.banner_path.clone()));
        let description_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .default_value(game.description.clone())
                .auto_grow(3, 14)
        });

        let exe_input =
            cx.new(|cx| InputState::new(window, cx).default_value(game.exe_path.clone()));
        let release_original = game.release_date.clone();
        let release_was_parsable = game.release_date.parse::<jiff::civil::Date>().is_ok();

        let muted = cx.theme().muted_foreground;
        let field = move |label: String, el: AnyElement| {
            h_flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .w(px(110.0))
                        .flex_shrink_0()
                        .text_sm()
                        .text_color(muted)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().child(el))
        };
        let field_top = move |label: String, el: AnyElement| {
            h_flex()
                .items_start()
                .gap_3()
                .child(
                    div()
                        .w(px(110.0))
                        .flex_shrink_0()
                        .pt_1p5()
                        .text_sm()
                        .text_color(muted)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().child(el))
        };

        let gid = game_id.clone();
        let title_for_dialog = game.title.clone();
        window.open_dialog(cx, move |dialog, _window, cx| {
            let title_ok = title_input.clone();
            let original_ok = original_input.clone();
            let developer_ok = developer_input.clone();
            let release_ok = release_input.clone();
            let tags_ok = tags_input.clone();
            let score_ok = score_input.clone();
            let dir_ok = dir_input.clone();
            let cover_ok = cover_input.clone();
            let banner_ok = banner_input.clone();
            let description_ok = description_input.clone();
            let exe_ok = exe_input.clone();
            let gid_ok = gid.clone();
            let release_original = release_original.clone();
            let release_was_parsable = release_was_parsable;

            dialog
                .title(t!("properties.title", title = title_for_dialog).to_string())
                .width(px(640.0))
                .child(
                    v_flex()
                        .w_full()
                        .gap_4()
                        .pr_3()
                        .max_h(px(540.0))
                        .overflow_y_scrollbar()
                        .child(
                            GroupBox::new().title(t!("common.information")).child(
                                v_flex()
                                    .gap_2()
                                    .child(field(
                                        t!("properties.title_field").to_string(),
                                        Input::new(&title_input).into_any_element(),
                                    ))
                                    .child(field(
                                        t!("properties.original_title").to_string(),
                                        Input::new(&original_input).into_any_element(),
                                    ))
                                    .child(field(
                                        t!("properties.developer").to_string(),
                                        Input::new(&developer_input).into_any_element(),
                                    ))
                                    .child(field(
                                        t!("properties.release_date").to_string(),
                                        DatePicker::new(&release_input)
                                            .placeholder("YYYY-MM-DD")
                                            .cleanable(true)
                                            .into_any_element(),
                                    ))
                                    .child(field(
                                        t!("properties.tags").to_string(),
                                        Input::new(&tags_input).into_any_element(),
                                    ))
                                    .child(field(
                                        t!("properties.score").to_string(),
                                        Input::new(&score_input).into_any_element(),
                                    ))
                                    .child(field_top(
                                        t!("properties.description").to_string(),
                                        Textarea::new(&description_input).into_any_element(),
                                    )),
                            ),
                        )
                        .child(
                            GroupBox::new().title(t!("properties.media")).child(
                                v_flex()
                                    .gap_2()
                                    .child(field(
                                        t!("properties.cover").to_string(),
                                        Self::clickable_path(
                                            cover_input.read(cx).value(),
                                            "path-cover",
                                            t!("properties.choose_image").to_string(),
                                            cx,
                                            {
                                                let target = cover_input.clone();
                                                move |_, window, cx| {
                                                    Self::pick_path_into(
                                                        target.clone(),
                                                        t!("properties.pick_cover").to_string(),
                                                        false,
                                                        window,
                                                        cx,
                                                    )
                                                }
                                            },
                                        ),
                                    ))
                                    .child(field(
                                        t!("properties.banner").to_string(),
                                        Self::clickable_path(
                                            banner_input.read(cx).value(),
                                            "path-banner",
                                            t!("properties.choose_image").to_string(),
                                            cx,
                                            {
                                                let target = banner_input.clone();
                                                move |_, window, cx| {
                                                    Self::pick_path_into(
                                                        target.clone(),
                                                        t!("properties.pick_banner").to_string(),
                                                        false,
                                                        window,
                                                        cx,
                                                    )
                                                }
                                            },
                                        ),
                                    )),
                            ),
                        )
                        .child(
                            GroupBox::new().title(t!("properties.launch")).child(
                                v_flex()
                                    .gap_2()
                                    .child(field(
                                        t!("properties.game_folder").to_string(),
                                        Self::clickable_path(
                                            dir_input.read(cx).value(),
                                            "path-dir",
                                            t!("properties.choose_folder").to_string(),
                                            cx,
                                            {
                                                let target = dir_input.clone();
                                                move |_, window, cx| {
                                                    Self::pick_path_into(
                                                        target.clone(),
                                                        t!("properties.pick_folder").to_string(),
                                                        true,
                                                        window,
                                                        cx,
                                                    )
                                                }
                                            },
                                        ),
                                    ))
                                    .child(field(
                                        t!("properties.executable").to_string(),
                                        Self::clickable_path(
                                            exe_input.read(cx).value(),
                                            "path-exe",
                                            t!("properties.choose_exe").to_string(),
                                            cx,
                                            {
                                                let target = exe_input.clone();
                                                let dir_target = dir_input.clone();
                                                move |_, window, cx| {
                                                    Self::pick_exe_into(
                                                        target.clone(),
                                                        dir_target.clone(),
                                                        window,
                                                        cx,
                                                    )
                                                }
                                            },
                                        ),
                                    )),
                            ),
                        ),
                )
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(t!("common.save"))
                        .show_cancel(true),
                )
                .on_ok(move |_, _, cx| {
                    let Some(mut game) = data::GameLibrary::game(cx, &gid_ok) else {
                        return true;
                    };
                    let title = title_ok.read(cx).value().trim().to_string();
                    game.title = if title.is_empty() {
                        game.id.clone()
                    } else {
                        title
                    };
                    game.original_name = original_ok.read(cx).value().trim().to_string();
                    game.developer = developer_ok.read(cx).value().trim().to_string();
                    let release = release_ok
                        .read(cx)
                        .date()
                        .start()
                        .map(|date| date.strftime("%Y-%m-%d").to_string())
                        .unwrap_or_default();
                    game.release_date = if release.is_empty()
                        && !release_was_parsable
                        && !release_original.is_empty()
                    {
                        release_original.clone()
                    } else {
                        release
                    };
                    game.tags = tags_ok
                        .read(cx)
                        .value()
                        .split([',', '，'])
                        .map(str::trim)
                        .filter(|tag| !tag.is_empty())
                        .map(str::to_string)
                        .collect();
                    game.score = score_ok
                        .read(cx)
                        .value()
                        .trim()
                        .parse::<u8>()
                        .unwrap_or(game.score)
                        .min(10);
                    game.description = description_ok.read(cx).value().to_string();
                    game.dir_path = dir_ok.read(cx).value().trim().to_string();
                    game.cover_path = cover_ok.read(cx).value().trim().to_string();
                    game.banner_path = banner_ok.read(cx).value().trim().to_string();
                    game.exe_path = exe_ok.read(cx).value().trim().to_string();

                    data::GameLibrary::replace(cx, game.clone());
                    let pool = cx.global::<crate::db::Database>().0.clone();
                    cx.background_spawn(async move {
                        if let Err(err) =
                            crate::runtime::block_on(crate::db::upsert_game(&pool, &game))
                        {
                            log::error!("failed to save game properties: {err}");
                        }
                    })
                    .detach();
                    true
                })
        });
    }

    /// Start a game: launch its docker runner through the Wolf API. The
    /// "Playing" status is only applied once Wolf confirms the lobby/container
    /// started, so status always reflects Wolf's real state.
    fn start_game(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(game) = cx
            .global::<data::GameLibrary>()
            .games
            .iter()
            .find(|g| g.id == id)
            .cloned()
        else {
            log::warn!("start_game: unknown game id {id}");
            return;
        };
        let game_id = game.id.clone();
        let settings = crate::settings::Settings::load();
        log::info!("starting game {game_id}");
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    crate::runtime::block_on(crate::wolf::start_game(&settings, &game))
                })
                .await;
            match result {
                Ok(()) => {
                    let _ = this.update(cx, |view, cx| {
                        view.running.insert(game_id.clone());
                        view.update_game_status(&game_id, PlayStatus::Playing, cx);
                        view.sync_wolf_status(cx);
                    });
                }
                Err(err) => {
                    // Include the underlying cause chain (reqwest hides the
                    // real reason behind "error sending request").
                    let mut msg = err.to_string();
                    let mut source = err.source();
                    while let Some(cause) = source {
                        msg.push_str(": ");
                        msg.push_str(&cause.to_string());
                        source = cause.source();
                    }
                    log::error!("failed to start game {game_id}: {msg}");
                }
            }
        })
        .detach();
    }

    /// Stop a game by asking Wolf to stop its lobby (which stops the container).
    fn stop_game(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(game) = cx
            .global::<data::GameLibrary>()
            .games
            .iter()
            .find(|g| g.id == id)
            .cloned()
        else {
            log::warn!("stop_game: unknown game id {id}");
            return;
        };
        let game_id = game.id.clone();
        let settings = crate::settings::Settings::load();
        log::info!("stopping game {game_id}");
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    crate::runtime::block_on(crate::wolf::stop_game(&settings, &game))
                })
                .await;
            match result {
                Ok(()) => {
                    let _ = this.update(cx, |view, cx| {
                        view.running.remove(&game_id);
                        // Not running: no status (more statuses will come later).
                        view.update_game_status(&game_id, PlayStatus::Unplayed, cx);
                        view.sync_wolf_status(cx);
                    });
                }
                Err(err) => log::error!("failed to stop game {game_id}: {err}"),
            }
        })
        .detach();
    }

    /// Re-join a running game's lobby with the current session (after the
    /// Moonlight client reconnected).
    fn reconnect_game(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(game) = cx
            .global::<data::GameLibrary>()
            .games
            .iter()
            .find(|g| g.id == id)
            .cloned()
        else {
            return;
        };
        let game_id = game.id.clone();
        let settings = crate::settings::Settings::load();
        log::info!("reconnecting game {game_id}");
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    crate::runtime::block_on(crate::wolf::reconnect_game(&settings, &game))
                })
                .await;
            match result {
                Ok(()) => {
                    let _ = this.update(cx, |view, cx| {
                        view.running.insert(game_id.clone());
                        view.update_game_status(&game_id, PlayStatus::Playing, cx);
                        view.sync_wolf_status(cx);
                    });
                }
                Err(err) => log::error!("failed to reconnect game {game_id}: {err}"),
            }
        })
        .detach();
    }

    /// Reconcile Wolf's running games with the tracked play sessions, starting
    /// sessions for games that just started and ending/recording those that
    /// stopped. Also derives `Playing` status from Wolf's actual state.
    fn sync_wolf_status(&mut self, cx: &mut Context<Self>) {
        if self.syncing {
            return;
        }
        let ids: Vec<String> = cx
            .global::<data::GameLibrary>()
            .games
            .iter()
            .map(|g| g.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        self.syncing = true;
        let prev_active: HashSet<String> = self.sessions.keys().cloned().collect();
        let pool = cx.global::<crate::db::Database>().0.clone();
        cx.spawn(async move |this, cx| {
            let reconcile = cx
                .background_spawn(async move { reconcile_sessions(&pool, &ids, &prev_active) })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.syncing = false;
                if let Some(reconcile) = reconcile {
                    view.apply_reconcile(reconcile, cx);
                }
            });
        })
        .detach();
    }

    fn apply_reconcile(&mut self, reconcile: Reconcile, cx: &mut Context<Self>) {
        let running: HashSet<String> = reconcile.running.into_iter().collect();
        let started: Vec<String> = running
            .iter()
            .filter(|id| !self.running.contains(*id))
            .cloned()
            .collect();
        // Any game marked Playing that Wolf no longer reports as running is stale
        // (stopped/crashed outside the app, or an old status from a prior run).
        let stale: Vec<String> = cx
            .global::<data::GameLibrary>()
            .games
            .iter()
            .filter(|g| g.status == PlayStatus::Playing && !running.contains(&g.id))
            .map(|g| g.id.clone())
            .collect();
        self.running = running;
        self.sessions = reconcile.active;
        for id in started {
            log::debug!("wolf reports running game {id}");
            self.update_game_status(&id, PlayStatus::Playing, cx);
        }
        for id in stale {
            log::debug!("wolf no longer reports game {id}; clearing status");
            self.update_game_status(&id, PlayStatus::Unplayed, cx);
        }
        let mut reload_history: Option<String> = None;
        for (id, secs) in reconcile.ended {
            if secs > 0 {
                log::info!("recorded {secs}s of playtime for {id}");
                data::GameLibrary::add_playtime(cx, &id, secs);
            }
            self.history.remove(&id);
            if self.selected.as_deref() == Some(id.as_str()) {
                reload_history = Some(id);
            }
        }
        if let Some(id) = reload_history {
            self.load_history(id, cx);
        }
        cx.notify();
    }

    /// Load a game's play history for the Record tab.
    fn load_history(&mut self, game_id: String, cx: &mut Context<Self>) {
        let pool = cx.global::<crate::db::Database>().0.clone();
        let gid = game_id.clone();
        cx.spawn(async move |this, cx| {
            let list = cx
                .background_spawn(async move {
                    crate::runtime::block_on(crate::db::sessions_for_game(&pool, &gid))
                })
                .await;
            if let Ok(list) = list {
                let _ = this.update(cx, |view, cx| {
                    view.history.insert(game_id, list);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn set_filter(&mut self, filter: Option<GameFilter>, cx: &mut Context<Self>) {
        self.filter = filter;
        cx.notify();
    }

    pub fn set_sort(&mut self, sort: SortBy, cx: &mut Context<Self>) {
        self.sort = sort;
        cx.notify();
    }

    fn toggle_group(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&key) {
            self.collapsed.insert(key);
        }
        cx.notify();
    }

    fn select_game(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(id.to_string());
        self.detail_tab = 0;
        self.record_start.clear();
        self.record_end.clear();
        self.record_min.clear();
        self.record_start_picker.update(cx, |state, cx| {
            state.set_date(Date::Single(None), window, cx)
        });
        self.record_end_picker.update(cx, |state, cx| {
            state.set_date(Date::Single(None), window, cx)
        });
        self.record_min_input
            .update(cx, |state, cx| state.set_value("", window, cx));

        // Default the Record chart range to the game's recorded history.
        let handle = window.window_handle();
        let pool = cx.global::<crate::db::Database>().0.clone();
        let gid = id.to_string();
        let gid_check = gid.clone();
        let start_picker = self.record_start_picker.clone();
        let end_picker = self.record_end_picker.clone();
        cx.spawn(async move |this, cx| {
            let range = cx
                .background_spawn(async move {
                    crate::runtime::block_on(crate::db::session_date_range(&pool, &gid))
                })
                .await;
            let Ok((start_raw, end_raw)) = range else {
                return;
            };
            let start_str = start_raw
                .as_deref()
                .and_then(parse_local_date)
                .map(|date| date.format("%Y-%m-%d").to_string())
                .unwrap_or_default();
            let end_str = end_raw
                .as_deref()
                .and_then(parse_local_date)
                .map(|date| date.format("%Y-%m-%d").to_string())
                .unwrap_or_default();
            let start_date = start_str.parse::<jiff::civil::Date>().ok();
            let end_date = end_str.parse::<jiff::civil::Date>().ok();

            let applied = this
                .update(cx, |view, cx| {
                    if view.selected.as_deref() != Some(gid_check.as_str()) {
                        return false;
                    }
                    view.record_start = start_str;
                    view.record_end = end_str;
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !applied {
                return;
            }

            if let Some(date) = start_date {
                let _ = cx.update_window(handle, move |_, window, cx| {
                    let _ = start_picker.update(cx, |state, cx| {
                        state.set_date(Date::Single(Some(date)), window, cx)
                    });
                });
            }
            if let Some(date) = end_date {
                let _ = cx.update_window(handle, move |_, window, cx| {
                    let _ = end_picker.update(cx, |state, cx| {
                        state.set_date(Date::Single(Some(date)), window, cx)
                    });
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub fn start_selection(&mut self, cx: &mut Context<Self>) {
        self.selecting = true;
        self.selection.clear();
        self.selection_anchor = None;
        cx.notify();
    }

    pub fn cancel_selection(&mut self, cx: &mut Context<Self>) {
        self.selecting = false;
        self.selection.clear();
        self.selection_anchor = None;
        cx.notify();
    }

    /// Click handling shared by nav rows and wall posters: Shift selects a
    /// contiguous range from the last anchor, Ctrl/Cmd toggles, otherwise a
    /// plain click opens the game (or toggles when already selecting).
    fn handle_game_click(
        &mut self,
        id: &str,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.modifiers();
        if modifiers.shift {
            if !self.selecting {
                self.selecting = true;
                self.selection.clear();
            }
            let ids = self.flat_game_ids(cx);
            let anchor = self.selection_anchor.clone();
            match anchor {
                Some(anchor) => {
                    let a = ids.iter().position(|x| *x == anchor);
                    let b = ids.iter().position(|x| x == id);
                    match (a, b) {
                        (Some(a), Some(b)) => {
                            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                            self.selection = ids[lo..=hi].iter().cloned().collect();
                        }
                        _ => {
                            // Anchor is no longer visible; start a new one here.
                            self.selection.insert(id.to_string());
                            self.selection_anchor = Some(id.to_string());
                        }
                    }
                }
                None => {
                    self.selection.insert(id.to_string());
                    self.selection_anchor = Some(id.to_string());
                }
            }
            cx.notify();
            return;
        }
        if modifiers.control || modifiers.platform {
            if !self.selecting {
                self.selecting = true;
                self.selection.clear();
            }
            self.toggle_selected(id, cx);
            self.selection_anchor = Some(id.to_string());
            return;
        }
        if self.selecting {
            self.toggle_selected(id, cx);
            self.selection_anchor = Some(id.to_string());
        } else {
            self.selection_anchor = Some(id.to_string());
            self.select_game(id, window, cx);
        }
    }

    /// Game ids in the visible list order (headers skipped), for Shift ranges.
    fn flat_game_ids(&self, cx: &App) -> Vec<String> {
        self.list_layout(cx)
            .into_iter()
            .filter_map(|entry| match entry {
                ListEntry::Row(game) => Some(game.id),
                ListEntry::Header { .. } => None,
            })
            .collect()
    }

    /// Start selection mode with just this game selected (context menu).
    fn select_only(&mut self, id: &str, cx: &mut Context<Self>) {
        self.selecting = true;
        self.selection.clear();
        self.selection.insert(id.to_string());
        self.selection_anchor = Some(id.to_string());
        cx.notify();
    }

    fn toggle_selected(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.selection.remove(id) {
            self.selection.insert(id.to_string());
        }
        cx.notify();
    }

    fn select_all_visible(&mut self, cx: &mut Context<Self>) {
        self.selection = self
            .visible_games(cx)
            .into_iter()
            .map(|game| game.id)
            .collect();
        self.selection_anchor = None;
        cx.notify();
    }

    fn unselect_all(&mut self, cx: &mut Context<Self>) {
        self.selection.clear();
        self.selection_anchor = None;
        cx.notify();
    }

    fn add_selected_to_collection(&mut self, collection_id: String, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.selection.iter().cloned().collect();
        for id in ids {
            self.add_game_to_collection(id, collection_id.clone(), cx);
        }
        self.selection.clear();
        self.selecting = false;
        cx.notify();
    }

    fn confirm_delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.selection.len();
        if count == 0 {
            return;
        }
        let ids: Vec<String> = self.selection.iter().cloned().collect();
        let weak = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let ids = ids.clone();
            let weak = weak.clone();
            alert
                .title(t!("batch_delete.title", count = count).to_string())
                .description(t!("batch_delete.desc"))
                .confirm()
                .ok_text(t!("common.delete"))
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    let pool = cx.global::<crate::db::Database>().0.clone();
                    let ids_bg = ids.clone();
                    cx.background_spawn(async move {
                        for id in ids_bg {
                            if let Err(err) =
                                crate::runtime::block_on(crate::db::delete_game(&pool, &id))
                            {
                                log::error!("failed to delete game {id}: {err}");
                            }
                        }
                    })
                    .detach();
                    for id in &ids {
                        data::GameLibrary::remove(cx, id);
                    }
                    if let Some(view) = weak.upgrade() {
                        view.update(cx, |view, cx| {
                            if view.selected.as_ref().is_some_and(|id| ids.contains(id)) {
                                view.selected = None;
                            }
                            view.selection.clear();
                            view.selecting = false;
                            cx.notify();
                        });
                    }
                    true
                })
        });
    }

    /// Add a game to a collection (memory + DB).
    fn add_game_to_collection(
        &mut self,
        game_id: String,
        collection_id: String,
        cx: &mut Context<Self>,
    ) {
        data::GameLibrary::add_membership(cx, &game_id, &collection_id);
        let pool = cx.global::<crate::db::Database>().0.clone();
        cx.background_spawn(async move {
            let _ = crate::runtime::block_on(crate::db::add_game_to_collection(
                &pool,
                &game_id,
                &collection_id,
            ));
        })
        .detach();
        cx.notify();
    }

    /// Remove a game from a collection (memory + DB).
    fn remove_game_from_collection(
        &mut self,
        game_id: String,
        collection_id: String,
        cx: &mut Context<Self>,
    ) {
        data::GameLibrary::remove_membership(cx, &game_id, &collection_id);
        let pool = cx.global::<crate::db::Database>().0.clone();
        cx.background_spawn(async move {
            let _ = crate::runtime::block_on(crate::db::remove_game_from_collection(
                &pool,
                &game_id,
                &collection_id,
            ));
        })
        .detach();
        cx.notify();
    }

    /// Create a collection, optionally adding a game to it right away.
    fn create_collection(
        &mut self,
        name: String,
        add_game: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let pool = cx.global::<crate::db::Database>().0.clone();
        let game = add_game.clone();
        cx.spawn(async move |this, cx| {
            let created = cx
                .background_spawn(async move {
                    crate::runtime::block_on(crate::db::create_collection(&pool, &name))
                        .ok()
                        .map(|c| (c.id, c.name, c.sort))
                })
                .await;
            let Some((id, name, sort)) = created else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                data::GameLibrary::add_collection(
                    cx,
                    data::Collection {
                        id: id.clone(),
                        name,
                        sort,
                    },
                );
                if let Some(game_id) = game {
                    this.add_game_to_collection(game_id, id, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Rename a collection (memory + DB).
    fn rename_collection(&mut self, id: String, name: String, cx: &mut Context<Self>) {
        data::GameLibrary::rename_collection(cx, &id, &name);
        let pool = cx.global::<crate::db::Database>().0.clone();
        cx.background_spawn(async move {
            let _ = crate::runtime::block_on(crate::db::rename_collection(&pool, &id, &name));
        })
        .detach();
        cx.notify();
    }

    /// Delete a collection and its memberships (memory + DB).
    fn delete_collection(&mut self, id: String, cx: &mut Context<Self>) {
        data::GameLibrary::remove_collection(cx, &id);
        let pool = cx.global::<crate::db::Database>().0.clone();
        cx.background_spawn(async move {
            let _ = crate::runtime::block_on(crate::db::delete_collection(&pool, &id));
        })
        .detach();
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
                    && self.filter.as_ref().is_none_or(|f| f.matches(g))
            })
            .collect();
        match self.sort {
            SortBy::Name => games.sort_by(|a, b| a.title.cmp(&b.title)),
            SortBy::Playtime => games.sort_by(|a, b| b.playtime_hours.total_cmp(&a.playtime_hours)),
            SortBy::LastPlayed => games.sort_by(|a, b| b.last_played.cmp(&a.last_played)),
            SortBy::Score => games.sort_by(|a, b| b.score.cmp(&a.score)),
        }
        games
    }

    fn section_header(&self, label: impl Into<SharedString>, count: usize, cx: &App) -> Div {
        let label: SharedString = label.into();
        h_flex()
            .items_center()
            .gap_3()
            .child(div().text_sm().font_semibold().child(label))
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{count}")),
            )
            .child(
                div()
                    .flex_1()
                    .border_t_1()
                    .border_dashed()
                    .border_color(cx.theme().border),
            )
    }

    fn poster(&self, game: &Game, big: bool, cx: &mut Context<Self>) -> Div {
        let id = game.id.clone();
        let selecting = self.selecting;
        let is_selection = self.selection.contains(&id);
        let menu_id = id.clone();
        let menu_game = game.clone();
        let menu_running = self.running.contains(&id);
        let play_id = id.clone();
        let menu_weak = cx.entity().downgrade();
        let initials: String = game
            .title
            .split_whitespace()
            .take(2)
            .filter_map(|w| w.chars().next())
            .collect();
        let width = if big { px(333.0) } else { px(148.0) };
        // Render the cached cover image when available; otherwise a placeholder.
        let art: AnyElement = if let Some(path) = Self::cover_path_for(game) {
            img(path)
                .w_full()
                .h_full()
                .object_fit(ObjectFit::Cover)
                .rounded(px(10.0))
                .into_any_element()
        } else {
            div()
                .w_full()
                .h_full()
                .rounded(px(10.0))
                .bg(game.poster)
                .flex()
                .items_center()
                .justify_center()
                .text_2xl()
                .font_bold()
                .text_color(hsla(0.0, 0.0, 1.0, 0.75))
                .child(initials)
                .into_any_element()
        };
        v_flex()
            .gap_1()
            .w(width)
            .flex_shrink_0()
            .child(
                div()
                    .id(SharedString::from(format!("poster-{id}")))
                    .group("poster")
                    .w(width)
                    .h(px(222.0))
                    .rounded(px(10.0))
                    .overflow_hidden()
                    .border_2()
                    .border_color(gpui_kit::transparent_black())
                    .hover(|s| s.border_color(cx.theme().primary))
                    .when(is_selection, |s| s.border_color(cx.theme().primary))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(art)
                    .when(selecting, |s| {
                        s.child(
                            div()
                                .absolute()
                                .top_2()
                                .left_2()
                                .size(px(22.0))
                                .rounded(px(6.0))
                                .border_2()
                                .border_color(hsla(0.0, 0.0, 1.0, 0.8))
                                .bg(if is_selection {
                                    cx.theme().primary
                                } else {
                                    hsla(0.0, 0.0, 0.0, 0.55)
                                })
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(is_selection, |s| {
                                    s.child(
                                        Icon::new(IconName::Check)
                                            .size(px(14.0))
                                            .text_color(hsla(0.0, 0.0, 1.0, 1.0)),
                                    )
                                }),
                        )
                    })
                    .when(menu_running && !selecting, |s| {
                        // Wolf-UI style play button, shown only while the game is
                        // running: click to reconnect into the live stream.
                        s.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .w_full()
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    div()
                                        .id(SharedString::from(format!("play-{play_id}")))
                                        .size(px(46.0))
                                        .rounded_full()
                                        .bg(hsla(0.0, 0.0, 0.0, 0.6))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(cx.theme().primary))
                                        .child(
                                            Icon::new(IconName::Play)
                                                .size(px(22.0))
                                                .text_color(hsla(0.0, 0.0, 1.0, 1.0)),
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.reconnect_game(play_id.clone(), cx);
                                        })),
                                ),
                        )
                    })
                    .on_click(cx.listener(move |this, event, window, cx| {
                        this.handle_game_click(&id, event, window, cx)
                    }))
                    .context_menu(move |menu, window, cx| {
                        let collections: Vec<(String, String)> = cx
                            .global::<data::GameLibrary>()
                            .collections
                            .iter()
                            .map(|c| (c.id.clone(), c.name.clone()))
                            .collect();
                        let membership = cx
                            .global::<data::GameLibrary>()
                            .membership
                            .get(&menu_id)
                            .cloned()
                            .unwrap_or_default();
                        Self::game_menu(
                            menu,
                            window,
                            cx,
                            &menu_game,
                            menu_running,
                            &collections,
                            &membership,
                            &menu_weak,
                        )
                    }),
            )
            .child(
                div()
                    .w_full()
                    .text_xs()
                    .font_medium()
                    .truncate()
                    .child(game.title.clone()),
            )
    }

    fn render_selection_bar(&self, cx: &mut Context<Self>) -> Div {
        let count = self.selection.len();
        let collections: Vec<(String, String)> = cx
            .global::<data::GameLibrary>()
            .collections
            .iter()
            .map(|c| (c.id.clone(), c.name.clone()))
            .collect();
        let hover_bg = cx.theme().secondary;
        let weak_add = cx.entity().downgrade();
        let add_menu = Popover::new("batch-collection")
            .trigger(
                Button::new("batch-add")
                    .outline()
                    .label(t!("collection.add"))
                    .disabled(count == 0),
            )
            .content(move |_, _, _| {
                let mut menu = v_flex().min_w(px(180.0)).gap_1();
                menu = menu.child(
                    div()
                        .px_2()
                        .pt_1()
                        .text_xs()
                        .opacity(0.6)
                        .child(t!("collection.title")),
                );
                if collections.is_empty() {
                    menu.child(
                        div()
                            .px_2()
                            .py_1()
                            .text_sm()
                            .opacity(0.6)
                            .child(t!("collection.empty")),
                    )
                } else {
                    for (cid, name) in collections.iter().cloned() {
                        let weak = weak_add.clone();
                        menu = menu.child(
                            div()
                                .id(SharedString::from(format!("batch-add-{cid}")))
                                .px_2()
                                .py_1p5()
                                .rounded(px(6.0))
                                .text_sm()
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover_bg))
                                .child(name)
                                .on_click(move |_, _, cx| {
                                    if let Some(view) = weak.upgrade() {
                                        view.update(cx, |view, cx| {
                                            view.add_selected_to_collection(cid.clone(), cx)
                                        });
                                    }
                                }),
                        );
                    }
                    menu
                }
            });
        let weak_all = cx.entity().downgrade();
        let weak_none = cx.entity().downgrade();
        let weak_refresh = cx.entity().downgrade();
        let weak_delete = cx.entity().downgrade();
        let weak_cancel = cx.entity().downgrade();

        h_flex()
            .h(px(44.0))
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .px_5()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .text_sm()
                    .font_semibold()
                    .child(t!("selection.count", count = count).to_string()),
            )
            .child(
                Button::new("batch-select-all")
                    .ghost()
                    .label(t!("selection.select_all"))
                    .on_click(move |_, _, cx| {
                        if let Some(view) = weak_all.upgrade() {
                            view.update(cx, |view, cx| view.select_all_visible(cx));
                        }
                    }),
            )
            .child(
                Button::new("batch-unselect-all")
                    .ghost()
                    .label(t!("selection.unselect_all"))
                    .disabled(count == 0)
                    .on_click(move |_, _, cx| {
                        if let Some(view) = weak_none.upgrade() {
                            view.update(cx, |view, cx| view.unselect_all(cx));
                        }
                    }),
            )
            .child(div().flex_1())
            .child(
                Button::new("batch-refresh")
                    .ghost()
                    .label(t!("metadata.refresh"))
                    .disabled(count == 0)
                    .on_click(move |_, window, cx| {
                        if let Some(view) = weak_refresh.upgrade() {
                            let ids: Vec<String> = {
                                let view = view.read(cx);
                                view.selection.iter().cloned().collect()
                            };
                            for id in ids {
                                crate::app::refresh_game_metadata(id, window, cx);
                            }
                        }
                    }),
            )
            .child(add_menu)
            .child(
                Button::new("batch-delete")
                    .danger()
                    .label(t!("common.delete"))
                    .disabled(count == 0)
                    .on_click(move |_, window, cx| {
                        if let Some(view) = weak_delete.upgrade() {
                            view.update(cx, |view, cx| view.confirm_delete_selected(window, cx));
                        }
                    }),
            )
            .child(
                Button::new("batch-cancel")
                    .ghost()
                    .label(t!("common.cancel"))
                    .on_click(move |_, _, cx| {
                        if let Some(view) = weak_cancel.upgrade() {
                            view.update(cx, |view, cx| view.cancel_selection(cx));
                        }
                    }),
            )
    }

    fn render_showcase(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let games = self.visible_games(cx);

        let content: AnyElement = if games.is_empty() {
            v_flex()
                .items_center()
                .justify_center()
                .py_16()
                .gap_2()
                .child(Icon::new(IconName::Gamepad2).size(px(48.0)).opacity(0.4))
                .child(
                    div()
                        .text_base()
                        .font_semibold()
                        .child(t!("library.no_games")),
                )
                .child(
                    div()
                        .text_xs()
                        .opacity(0.6)
                        .child(t!("library.no_games_desc")),
                )
                .into_any_element()
        } else {
            // Steam-style wall: one section per collection (its games laid out
            // directly beneath the collection name), with the "Uncategorized"
            // games in a trailing section at the very bottom. Empty collections
            // are skipped here (they still show in the sidebar as drop targets).
            let groups = self.collection_groups(&games, cx);
            let mut content = v_flex().gap_6();
            for (_key, label, members) in groups {
                if members.is_empty() {
                    continue;
                }
                let count = members.len();
                let mut grid = div().flex().flex_wrap().gap_x(px(24.0)).gap_y(px(40.0));
                for game in &members {
                    grid = grid.child(self.poster(game, false, cx));
                }
                content = content
                    .child(self.section_header(label, count, cx))
                    .child(grid);
            }
            content.into_any_element()
        };

        div()
            .id("showcase")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.showcase_scroll)
            .child(v_flex().p_5().child(content))
    }

    /// Group games into user collections (accordion groups), with a trailing
    /// "Uncategorized" bucket for games that belong to no collection.
    fn collection_groups(&self, games: &[Game], cx: &App) -> Vec<(String, String, Vec<Game>)> {
        let store = cx.global::<data::GameLibrary>();
        let mut groups: Vec<(String, String, Vec<Game>)> = Vec::new();
        for col in &store.collections {
            let members: Vec<Game> = games
                .iter()
                .filter(|g| {
                    store
                        .membership
                        .get(&g.id)
                        .is_some_and(|set| set.contains(&col.id))
                })
                .cloned()
                .collect();
            groups.push((format!("col:{}", col.id), col.name.clone(), members));
        }
        let other: Vec<Game> = games
            .iter()
            .filter(|g| {
                store
                    .membership
                    .get(&g.id)
                    .map(|set| set.is_empty())
                    .unwrap_or(true)
            })
            .cloned()
            .collect();
        if !other.is_empty() {
            groups.push((
                "col:__other__".to_string(),
                t!("library.uncategorized").to_string(),
                other,
            ));
        }
        groups
    }

    /// Flat list of headers + visible rows (drives both rendering and scroll positioning).
    fn list_layout(&self, cx: &App) -> Vec<ListEntry> {
        let games = self.visible_games(cx);
        let groups = self.collection_groups(&games, cx);
        let mut entries = Vec::new();
        for (key, label, members) in groups {
            let collapsed = self.collapsed.contains(&key);
            let collection_id = key.strip_prefix("col:").and_then(|rest| {
                if rest == "__other__" {
                    None
                } else {
                    Some(rest.to_string())
                }
            });
            entries.push(ListEntry::Header {
                key,
                label,
                count: members.len(),
                collapsed,
                collection_id,
            });
            if !collapsed {
                for g in members {
                    entries.push(ListEntry::Row(g));
                }
            }
        }
        entries
    }

    /// Child index of the selected game's row, for the PositionButton.
    fn selected_row_index(&self, cx: &App) -> Option<usize> {
        let sel = self.selected.as_deref()?;
        self.list_layout(cx)
            .iter()
            .position(|e| matches!(e, ListEntry::Row(g) if g.id == sel))
    }

    /// Build the shared per-game context menu used by the list row, the poster
    /// and the detail page's "⋮" button, so all three stay in sync (vnite
    /// GameNavCM: Start/Stop → Collections → manage → separator → delete).
    fn game_menu(
        menu: PopupMenu,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
        game: &Game,
        running: bool,
        collections: &[(String, String)],
        membership: &std::collections::HashSet<String>,
        this: &WeakEntity<Self>,
    ) -> PopupMenu {
        let game_id = game.id.clone();
        let in_collections: Vec<String> = membership.iter().cloned().collect();

        // Start / Stop game.
        let this_start = this.clone();
        let gid = game_id.clone();
        let mut menu = menu.item(
            PopupMenuItem::new(if running {
                t!("game.stop")
            } else {
                t!("game.start")
            })
            .on_click(move |_, _, cx| {
                if let Some(view) = this_start.upgrade() {
                    view.update(cx, |v, cx| {
                        if running {
                            v.stop_game(gid.clone(), cx);
                        } else {
                            v.start_game(gid.clone(), cx);
                        }
                    });
                }
            }),
        );

        // Reconnect into the running lobby (after a Moonlight reconnect).
        if running {
            let this_reconnect = this.clone();
            let gid_reconnect = game_id.clone();
            menu = menu.item(
                PopupMenuItem::new(t!("game.reconnect")).on_click(move |_, _, cx| {
                    if let Some(view) = this_reconnect.upgrade() {
                        view.update(cx, |v, cx| v.reconnect_game(gid_reconnect.clone(), cx));
                    }
                }),
            );
        }

        // Add to collection (only collections the game is not already in).
        let this_add = this.clone();
        let gid_add = game_id.clone();
        let add_list: Vec<(String, String)> = collections
            .iter()
            .filter(|(id, _)| !membership.contains(id))
            .cloned()
            .collect();
        let add_has_items = !add_list.is_empty();
        menu = menu.submenu(t!("collection.add"), window, cx, move |menu, window, cx| {
            let mut menu = menu;
            for (cid, name) in add_list.iter().cloned() {
                let this = this_add.clone();
                let gid = gid_add.clone();
                menu = menu.item(PopupMenuItem::new(name).on_click(move |_, _, cx| {
                    if let Some(view) = this.upgrade() {
                        view.update(cx, |v, cx| {
                            v.add_game_to_collection(gid.clone(), cid.clone(), cx);
                        });
                    }
                }));
            }
            if add_has_items {
                menu = menu.separator();
            }
            // "New collection…" creates one and adds this game to it.
            let this_new = this_add.clone();
            let gid_new = gid_add.clone();
            menu.item(
                PopupMenuItem::new(t!("collection.new_ellipsis")).on_click(move |_, window, cx| {
                    if let Some(view) = this_new.upgrade() {
                        let gid = gid_new.clone();
                        view.update(cx, |v, cx| v.prompt_new_collection(Some(gid), window, cx));
                    }
                }),
            )
        });

        // Remove from collection (only collections the game is in).
        if !in_collections.is_empty() {
            let this_rm = this.clone();
            let gid_rm = game_id.clone();
            let rm_list: Vec<(String, String)> = collections
                .iter()
                .filter(|(id, _)| membership.contains(id))
                .cloned()
                .collect();
            menu = menu.submenu(t!("collection.remove"), window, cx, move |menu, _, _| {
                let mut menu = menu;
                for (cid, name) in rm_list.iter().cloned() {
                    let this = this_rm.clone();
                    let gid = gid_rm.clone();
                    menu = menu.item(PopupMenuItem::new(name).on_click(move |_, _, cx| {
                        if let Some(view) = this.upgrade() {
                            view.update(cx, |v, cx| {
                                v.remove_game_from_collection(gid.clone(), cid.clone(), cx);
                            });
                        }
                    }));
                }
                menu
            });
        }

        menu = menu.separator();

        // Refresh metadata.
        let gid_refresh = game_id.clone();
        menu = menu.item(PopupMenuItem::new(t!("metadata.refresh")).on_click(
            move |_, window, cx| {
                crate::app::refresh_game_metadata(gid_refresh.clone(), window, cx);
            },
        ));

        // Edit metadata, media and launch settings (incl. executable).
        let this_props = this.clone();
        let gid_props = game_id.clone();
        menu = menu.item(PopupMenuItem::new(t!("game.properties")).on_click(
            move |_, window, cx| {
                if let Some(view) = this_props.upgrade() {
                    let gid = gid_props.clone();
                    view.update(cx, |v, cx| v.prompt_properties(gid, window, cx));
                }
            },
        ));

        // Enter batch selection with just this game selected.
        let this_select = this.clone();
        let gid_select = game_id.clone();
        menu = menu.item(
            PopupMenuItem::new(t!("selection.select")).on_click(move |_, _, cx| {
                if let Some(view) = this_select.upgrade() {
                    view.update(cx, |v, cx| v.select_only(&gid_select, cx));
                }
            }),
        );

        // Delete.
        let title = game.title.clone();
        let gid_del = game_id.clone();
        menu.item(
            PopupMenuItem::new(t!("common.delete")).on_click(move |_, window, cx| {
                crate::app::confirm_delete_game(gid_del.clone(), title.clone(), window, cx);
            }),
        )
    }

    /// Open a small dialog to name a new collection; optionally add `add_game`
    /// to it right away. Used by the context menus' "New collection…".
    fn prompt_new_collection(
        &mut self,
        add_game: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("collection.name_placeholder")));
        let weak = cx.entity().downgrade();
        let add_game_for_ok = add_game.clone();
        let input_for_build = input.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title(t!("collection.new"))
                .width(px(360.0))
                .child(Input::new(&input_for_build))
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(t!("common.create"))
                        .show_cancel(true),
                )
                .on_ok({
                    let input = input.clone();
                    let weak = weak.clone();
                    let add_game = add_game_for_ok.clone();
                    move |_, _, cx| {
                        let name = input.read(cx).value().trim().to_string();
                        if name.is_empty() {
                            return false;
                        }
                        if let Some(view) = weak.upgrade() {
                            view.update(cx, |v, cx| {
                                v.create_collection(name.clone(), add_game.clone(), cx);
                            });
                        }
                        true
                    }
                })
        });
    }

    /// Rename dialog for an existing collection.
    fn prompt_rename_collection(
        &mut self,
        id: String,
        current: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(current.clone()));
        let weak = cx.entity().downgrade();
        let input_for_build = input.clone();
        let id_for_ok = id.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title(t!("collection.rename"))
                .width(px(360.0))
                .child(Input::new(&input_for_build))
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(t!("common.rename"))
                        .show_cancel(true),
                )
                .on_ok({
                    let input = input.clone();
                    let weak = weak.clone();
                    let id = id_for_ok.clone();
                    move |_, _, cx| {
                        let name = input.read(cx).value().trim().to_string();
                        if name.is_empty() {
                            return false;
                        }
                        if let Some(view) = weak.upgrade() {
                            view.update(cx, |v, cx| {
                                v.rename_collection(id.clone(), name.clone(), cx);
                            });
                        }
                        true
                    }
                })
        });
    }

    fn status_icon(status: PlayStatus) -> (IconName, Hsla) {
        match status {
            PlayStatus::Unplayed => (IconName::Circle, hsla(0.0, 0.0, 0.55, 1.0)),
            PlayStatus::Playing => (IconName::CirclePlay, hsla(150.0 / 360.0, 0.6, 0.45, 1.0)),
            PlayStatus::Partial => (IconName::CircleDot, hsla(200.0 / 360.0, 0.6, 0.55, 1.0)),
            PlayStatus::Finished => (IconName::CircleCheck, hsla(223.0 / 360.0, 0.6, 0.6, 1.0)),
            PlayStatus::Multiple => (IconName::Repeat, hsla(280.0 / 360.0, 0.5, 0.6, 1.0)),
            PlayStatus::Shelved => (IconName::CirclePause, hsla(0.0, 0.0, 0.55, 1.0)),
        }
    }

    fn render_list(&self, cx: &mut Context<Self>) -> Div {
        let entries = self.list_layout(cx);
        // Collections + per-game membership, for the shared context menu.
        let collections: Vec<(String, String)> = cx
            .global::<data::GameLibrary>()
            .collections
            .iter()
            .map(|c| (c.id.clone(), c.name.clone()))
            .collect();
        let membership_all = cx.global::<data::GameLibrary>().membership.clone();
        let mut list = div()
            .id("library-list")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll)
            .p_2();

        // Steam-style collection accordion: every collection is a collapsible
        // group with its games listed directly beneath; status shows as an icon
        // on the right of each row. Games in no collection fall into a trailing
        // "Uncategorized" group. Header adds a "New" button for empty groups.
        {
            let this_weak = cx.entity().downgrade();
            list = list.child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .pb_1()
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(cx.theme().muted_foreground)
                            .child(t!("collection.title")),
                    )
                    .child(
                        div()
                            .id("nav-new-collection")
                            .px_2()
                            .py_0p5()
                            .rounded_full()
                            .text_xs()
                            .cursor_pointer()
                            .text_color(cx.theme().muted_foreground)
                            .hover(|s| s.text_color(cx.theme().primary))
                            .child(t!("collection.new_button"))
                            .on_click(move |_, window, cx| {
                                if let Some(view) = this_weak.upgrade() {
                                    view.update(cx, |v, cx| {
                                        v.prompt_new_collection(None, window, cx)
                                    });
                                }
                            }),
                    ),
            );
        }

        for entry in entries {
            match entry {
                ListEntry::Header {
                    key,
                    label,
                    count,
                    collapsed,
                    collection_id,
                } => {
                    let chevron = if collapsed {
                        IconName::ChevronRight
                    } else {
                        IconName::ChevronDown
                    };
                    let mut header = div()
                        .id(SharedString::from(format!("grp-{key}")))
                        .h_flex()
                        .gap_1()
                        .items_center()
                        .px_2()
                        .py_1()
                        .mt_1()
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .text_xs()
                        .font_semibold()
                        .text_color(cx.theme().muted_foreground)
                        .hover(|s| s.text_color(cx.theme().foreground))
                        .child(Icon::new(chevron).size(px(12.0)))
                        .child(div().flex_1().min_w_0().truncate().child(label.clone()))
                        .child(div().opacity(0.6).child(format!("{count}")))
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.toggle_group(key.clone(), cx)),
                        );

                    // User-defined collections: rename/delete menu + drop target.
                    if let Some(cid) = collection_id {
                        // Drop a dragged game onto this collection header.
                        let cid_drop = cid.clone();
                        header = header
                            .drag_over::<GameDrag>(move |style, _, _, _| {
                                style.bg(hsla(223.0 / 360.0, 0.6, 0.5, 0.25))
                            })
                            .on_drop(cx.listener(move |this, drag: &GameDrag, _, cx| {
                                this.add_game_to_collection(drag.0.clone(), cid_drop.clone(), cx);
                            }));

                        let this_weak = cx.entity().downgrade();
                        let cid_menu = cid.clone();
                        let label_for_rename = label.clone();
                        let cid_rename = cid.clone();
                        let el = header
                            .context_menu(move |menu, window, cx| {
                                let this_r = this_weak.clone();
                                let cid_r = cid_rename.clone();
                                let label_r = label_for_rename.clone();
                                let this_d = this_weak.clone();
                                let cid_d = cid_menu.clone();
                                menu.item(PopupMenuItem::new(t!("collection.rename")).on_click(
                                    move |_, window, cx| {
                                        if let Some(view) = this_r.upgrade() {
                                            view.update(cx, |v, cx| {
                                                v.prompt_rename_collection(
                                                    cid_r.clone(),
                                                    label_r.clone(),
                                                    window,
                                                    cx,
                                                );
                                            });
                                        }
                                    },
                                ))
                                .separator()
                                .item(
                                    PopupMenuItem::new(t!("collection.delete")).on_click(
                                        move |_, window, cx| {
                                            let this = this_d.clone();
                                            let cid = cid_d.clone();
                                            window.open_alert_dialog(cx, move |alert, _, _| {
                                                let this = this.clone();
                                                let cid = cid.clone();
                                                alert
                                                    .title(t!("collection.delete_title"))
                                                    .description(t!("collection.delete_desc"))
                                                    .confirm()
                                                    .ok_text(t!("common.delete"))
                                                    .on_ok(move |_, _, cx| {
                                                        if let Some(view) = this.upgrade() {
                                                            view.update(cx, |v, cx| {
                                                                v.delete_collection(cid.clone(), cx)
                                                            });
                                                        }
                                                        true
                                                    })
                                            });
                                        },
                                    ),
                                )
                            })
                            .into_any_element();
                        list = list.child(el);
                    } else {
                        list = list.child(header);
                    }
                }
                ListEntry::Row(game) => {
                    let id = game.id.clone();
                    let selected = self.selected.as_deref() == Some(id.as_str());
                    let selecting = self.selecting;
                    let is_selection = self.selection.contains(&id);
                    let running = self.running.contains(&id);
                    let membership = membership_all.get(&id).cloned().unwrap_or_default();
                    let drag_title = game.title.clone();
                    let mut row = div()
                        .id(SharedString::from(format!("nav-{id}")))
                        .h_flex()
                        .gap_2()
                        .items_center()
                        .px_2()
                        .py_1()
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(cx.theme().secondary))
                        .when(selected, |s| s.bg(cx.theme().secondary))
                        .when(is_selection, |s| s.bg(cx.theme().secondary))
                        .when(selecting, |s| {
                            s.child(
                                div()
                                    .size(px(16.0))
                                    .flex_shrink_0()
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(if is_selection {
                                        cx.theme().primary
                                    } else {
                                        cx.theme().border
                                    })
                                    .bg(if is_selection {
                                        cx.theme().primary
                                    } else {
                                        gpui_kit::transparent_black()
                                    })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(is_selection, |s| {
                                        s.child(
                                            Icon::new(IconName::Check)
                                                .size(px(11.0))
                                                .text_color(hsla(0.0, 0.0, 1.0, 1.0)),
                                        )
                                    }),
                            )
                        })
                        .on_drag(GameDrag(id.clone()), move |_, _, _, cx| {
                            cx.new(|_| GameDragPreview {
                                title: drag_title.clone(),
                            })
                        })
                        .child({
                            if let Some(path) = Self::cover_path_for(&game) {
                                img(path)
                                    .w(px(18.0))
                                    .h(px(18.0))
                                    .flex_shrink_0()
                                    .rounded(px(5.0))
                                    .object_fit(ObjectFit::Cover)
                                    .into_any_element()
                            } else {
                                div()
                                    .w(px(18.0))
                                    .h(px(18.0))
                                    .rounded(px(5.0))
                                    .flex_shrink_0()
                                    .bg(game.poster)
                                    .into_any_element()
                            }
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .truncate()
                                .child(game.title.clone()),
                        )
                        // Only running games show a status (Playing); idle
                        // games show nothing.
                        .when(running, |s| {
                            let (icon, color) = Self::status_icon(PlayStatus::Playing);
                            s.child(Icon::new(icon).size(px(14.0)).text_color(color))
                        })
                        .on_click(cx.listener(move |this, event, window, cx| {
                            this.handle_game_click(&id, event, window, cx)
                        }));
                    if selected {
                        row = row.font_semibold();
                    }
                    let this_weak = cx.entity().downgrade();
                    let menu_game = game.clone();
                    let menu_collections = collections.clone();
                    let menu_membership = membership.clone();
                    list = list.child(row.context_menu(move |menu, window, cx| {
                        Self::game_menu(
                            menu,
                            window,
                            cx,
                            &menu_game,
                            running,
                            &menu_collections,
                            &menu_membership,
                            &this_weak,
                        )
                    }));
                }
            }
        }

        // Relative wrapper with a floating PositionButton (vnite §5.1).
        let mut wrapper = div().relative().size_full().child(list);
        if self.selected.is_some() {
            wrapper = wrapper.child(
                div()
                    .id("position-btn")
                    .absolute()
                    .bottom_4()
                    .right_4()
                    .w(px(32.0))
                    .h(px(32.0))
                    .rounded_full()
                    .bg(cx.theme().secondary)
                    .border_1()
                    .border_color(cx.theme().border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(cx.theme().primary))
                    .child(Icon::new(IconName::LocateFixed).size(px(16.0)))
                    .tooltip(|window, cx| {
                        Tooltip::new(t!("library.scroll_to_selected").to_string()).build(window, cx)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(ix) = this.selected_row_index(cx) {
                            this.list_scroll.scroll_to_item(ix);
                            cx.notify();
                        }
                    })),
            );
        }
        wrapper
    }

    /// A vnite-style record card: leading icon + (label / value) column.
    fn stat(&self, icon: IconName, label: impl Into<SharedString>, value: String, cx: &App) -> Div {
        let label: SharedString = label.into();
        h_flex()
            .items_center()
            .gap_3()
            .child(
                Icon::new(icon)
                    .size(px(28.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                v_flex()
                    .gap_0p5()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label),
                    )
                    .child(div().text_sm().font_semibold().child(value)),
            )
    }

    /// Resolve a game's banner/hero file: the stored path when it exists,
    /// otherwise probe the cache by id (survives a cleared path).
    fn banner_path_for(game: &Game) -> Option<std::path::PathBuf> {
        if !game.banner_path.is_empty() && std::path::Path::new(&game.banner_path).exists() {
            return Some(std::path::PathBuf::from(&game.banner_path));
        }
        crate::images::cached_banner_for(&game.id).map(std::path::PathBuf::from)
    }

    /// Resolve a game's cover file: the stored path when it exists on disk,
    /// otherwise probe the cache directory by id (survives a cleared path).
    fn cover_path_for(game: &Game) -> Option<std::path::PathBuf> {
        if !game.cover_path.is_empty() && std::path::Path::new(&game.cover_path).exists() {
            return Some(std::path::PathBuf::from(&game.cover_path));
        }
        crate::images::cached_cover_for(&game.id).map(std::path::PathBuf::from)
    }

    /// Cover art at a fixed size: the cached image when available, otherwise a
    /// deterministic colored placeholder with the game's initials.
    fn cover_art(&self, game: &Game, w: Pixels, h: Pixels) -> AnyElement {
        if let Some(path) = Self::cover_path_for(game) {
            img(path)
                .w(w)
                .h(h)
                .flex_shrink_0()
                .rounded(px(10.0))
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        } else {
            let initials: String = game
                .title
                .split_whitespace()
                .take(2)
                .filter_map(|word| word.chars().next())
                .collect();
            div()
                .w(w)
                .h(h)
                .flex_shrink_0()
                .rounded(px(10.0))
                .bg(game.poster)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_xl()
                        .font_bold()
                        .text_color(hsla(0.0, 0.0, 1.0, 0.75))
                        .child(initials),
                )
                .into_any_element()
        }
    }

    fn render_detail(&self, game: &Game, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = game.id.clone();
        let menu_game = game.clone();
        let is_running = self.running.contains(&id);
        let menu_weak = cx.entity().downgrade();

        let start_id = id.clone();
        let reconnect_id = id.clone();
        let stop_id = id.clone();

        let start_button = Button::new("start-game")
            .primary()
            .icon(IconName::Play)
            .label(t!("game.start"))
            .w(px(170.0))
            .h(px(40.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.start_game(start_id.clone(), cx);
            }));

        let reconnect_button = Button::new("reconnect-game")
            .primary()
            .icon(IconName::Repeat)
            .label(t!("game.reconnect"))
            .w(px(150.0))
            .h(px(40.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.reconnect_game(reconnect_id.clone(), cx);
            }));

        let stop_button = Button::new("stop-game")
            .danger()
            .icon(IconName::Square)
            .label(t!("game.stop"))
            .w(px(140.0))
            .h(px(40.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.stop_game(stop_id.clone(), cx);
            }));

        let actions = h_flex()
            .gap_2()
            .when(is_running, |s| s.child(reconnect_button).child(stop_button))
            .when(!is_running, |s| s.child(start_button));

        let header = v_flex()
            .w_full()
            .px_7()
            .pt_6()
            .pb_5()
            .gap_5()
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_end()
                    .gap_4()
                    .child(
                        v_flex()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .text_2xl()
                                    .font_bold()
                                    .truncate()
                                    .child(game.title.clone()),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .truncate()
                                    .child(game.original_name.clone()),
                            )
                            .child(
                                h_flex().gap_3().mt_2().child(actions).child(
                                    Button::new("manage-game")
                                        .ghost()
                                        .icon(IconName::Ellipsis)
                                        .tooltip(t!("game.manage"))
                                        .dropdown_menu(move |menu, window, cx| {
                                            let collections: Vec<(String, String)> = cx
                                                .global::<data::GameLibrary>()
                                                .collections
                                                .iter()
                                                .map(|c| (c.id.clone(), c.name.clone()))
                                                .collect();
                                            let membership = cx
                                                .global::<data::GameLibrary>()
                                                .membership
                                                .get(&menu_game.id)
                                                .cloned()
                                                .unwrap_or_default();
                                            Self::game_menu(
                                                menu,
                                                window,
                                                cx,
                                                &menu_game,
                                                is_running,
                                                &collections,
                                                &membership,
                                                &menu_weak,
                                            )
                                        }),
                                ),
                            ),
                    )
                    .child(
                        // Cover is bottom-aligned with the action buttons and
                        // lifts up into the banner (vnite header).
                        div()
                            .mt(px(-72.0))
                            .child(self.cover_art(game, px(113.0), px(170.0))),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_start()
                    .flex_wrap()
                    .items_center()
                    .gap_8()
                    .pt_2()
                    .child(self.stat(
                        IconName::Calendar,
                        t!("stat.last_played"),
                        game.last_played.to_string(),
                        cx,
                    ))
                    .child(self.stat(
                        IconName::Clock,
                        t!("stat.playtime"),
                        t!("unit.hours", value = format!("{:.1}", game.playtime_hours)).to_string(),
                        cx,
                    ))
                    .child(self.stat(
                        IconName::Star,
                        t!("stat.score"),
                        if game.score > 0 {
                            t!("unit.score", score = game.score).to_string()
                        } else {
                            "—".to_string()
                        },
                        cx,
                    ))
                    .child(self.stat(
                        Self::status_icon(game.status).0,
                        t!("stat.status"),
                        game.status.label(),
                        cx,
                    )),
            );

        // Four equal-width tabs spanning the content area (vnite detail tabs).
        let tabs = TabBar::new("detail-tabs")
            .underline()
            .selected_index(self.detail_tab)
            .child(Tab::new().flex_1().label(t!("tab.overview")))
            .child(Tab::new().flex_1().label(t!("tab.record")))
            .child(Tab::new().flex_1().label(t!("common.save")))
            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                this.detail_tab = *ix;
                if *ix == 1
                    && let Some(id) = this.selected.clone()
                {
                    this.load_history(id, cx);
                }
                cx.notify();
            }));

        let content = match self.detail_tab {
            0 => self.render_overview(game, cx),
            1 => self.render_record_tab(game, cx),
            _ => empty_state(
                IconName::Save,
                t!("save.empty_title"),
                t!("save.empty_desc"),
            ),
        };

        // vnite-style hero: the wide banner sits above the header (content is
        // pushed down), fading into the page background so the title/description
        // are never covered. vnite sizes it at ~55vh; use a generous fixed height.
        let banner_block: Option<AnyElement> = Self::banner_path_for(game).map(|path| {
            let bg = cx.theme().background;
            div()
                .w_full()
                .h(px(460.0))
                .relative()
                .overflow_hidden()
                .child(img(path).w_full().h_full().object_fit(ObjectFit::Cover))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w_full()
                        .h_full()
                        .bg(linear_gradient(
                            180.0,
                            linear_color_stop(hsla(bg.h, bg.s, bg.l, 0.0), 0.45),
                            linear_color_stop(hsla(bg.h, bg.s, bg.l, 1.0), 1.0),
                        )),
                )
                .into_any_element()
        });

        let mut page = v_flex().w_full();
        if let Some(banner) = banner_block {
            page = page.child(banner);
        }
        page = page
            .child(header)
            .child(div().w_full().px_7().child(tabs))
            .child(div().w_full().px_7().pt_4().pb_7().child(content));

        div()
            .id("game-detail")
            .size_full()
            .overflow_y_scroll()
            .child(page)
    }

    fn render_overview(&self, game: &Game, cx: &mut Context<Self>) -> Div {
        let description: AnyElement = if game.description.trim().is_empty() {
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(t!("detail.no_description"))
                .into_any_element()
        } else {
            div()
                .text_sm()
                .line_height(relative(1.7))
                .child(game.description.clone())
                .into_any_element()
        };

        let tags: AnyElement = if game.tags.is_empty() {
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(t!("detail.no_tags"))
                .into_any_element()
        } else {
            let mut row = h_flex().flex_wrap().gap_2();
            for tag in &game.tags {
                let tag_value = tag.clone();
                row = row.child(
                    div()
                        .id(SharedString::from(format!("tag-{tag_value}")))
                        .px_2()
                        .py_0p5()
                        .rounded_full()
                        .bg(cx.theme().secondary)
                        .text_xs()
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.75))
                        .child(tag.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_filter(
                                Some(GameFilter {
                                    field: FilterField::Tag,
                                    value: tag_value.clone(),
                                }),
                                cx,
                            );
                            this.go_home(cx);
                        })),
                );
            }
            row.into_any_element()
        };

        let related: AnyElement =
            if game.source.eq_ignore_ascii_case("DLsite") && !game.id.is_empty() {
                v_flex()
                    .gap_1()
                    .child(site_row(format!("DLsite — {}", game.id)))
                    .into_any_element()
            } else if !game.source.trim().is_empty() && !game.source.eq_ignore_ascii_case("Local") {
                v_flex()
                    .gap_1()
                    .child(site_row(game.source.clone()))
                    .into_any_element()
            } else {
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("detail.no_related"))
                    .into_any_element()
            };

        // Information card (vnite Overview §Information): a label/value grid.
        // vnite uses `grid-cols-[auto_1fr]` so every value is always visible;
        // the shared DescriptionList (3 fixed columns, 120px labels) clipped
        // values inside the old narrow side panel, so build the rows directly.
        let info = v_flex()
            .gap_2()
            .child(Self::info_row(
                t!("detail.original_name"),
                game.original_name.clone(),
                cx,
            ))
            .child(Self::info_row(
                t!("properties.developer").to_string(),
                game.developer.clone(),
                cx,
            ))
            .child(Self::info_row(
                t!("properties.release_date").to_string(),
                game.release_date.clone(),
                cx,
            ))
            .child(Self::info_row(
                t!("properties.source"),
                game.source.clone(),
                cx,
            ))
            .child(Self::info_row(
                t!("properties.executable").to_string(),
                if game.exe_path.trim().is_empty() {
                    t!("properties.auto_detect").to_string()
                } else {
                    game.exe_path.clone()
                },
                cx,
            ))
            .child(Self::info_row(t!("stat.status"), game.status.label(), cx))
            .child(Self::info_row(
                t!("stat.playtime"),
                t!("unit.hours", value = format!("{:.1}", game.playtime_hours)).to_string(),
                cx,
            ));

        // vnite Overview layout: a 3:1 two-column grid. The wide left column
        // holds Description + Tags; the narrow right column holds Information +
        // Related sites (vnite: `grid-cols-1 lg:grid-cols-4` with the left span
        // 3 and the right span 1). Each side is its own vertical stack.
        h_flex()
            .w_full()
            .items_start()
            .gap_5()
            .child(
                v_flex()
                    .flex_grow(3.0)
                    .flex_basis(relative(0.0))
                    .min_w_0()
                    .gap_5()
                    .child(
                        GroupBox::new()
                            .title(t!("properties.description"))
                            .child(description),
                    )
                    .child(GroupBox::new().title(t!("properties.tags")).child(tags)),
            )
            .child(
                v_flex()
                    .flex_grow(1.0)
                    .flex_basis(relative(0.0))
                    .min_w_0()
                    .gap_5()
                    .child(GroupBox::new().title(t!("common.information")).child(info))
                    .child(GroupBox::new().title(t!("detail.related")).child(related)),
            )
    }

    /// One label/value row for the Information card (vnite `grid-cols-[auto_1fr]`).
    fn info_row(label: impl Into<SharedString>, value: String, cx: &App) -> Div {
        let label: SharedString = label.into();
        let shown = if value.trim().is_empty() {
            "—".to_string()
        } else {
            value
        };
        h_flex()
            .w_full()
            .items_start()
            .gap_3()
            .child(
                div()
                    .w(px(120.0))
                    .flex_shrink_0()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(label),
            )
            .child(div().flex_1().min_w_0().text_sm().child(shown))
    }

    fn render_record_tab(&self, game: &Game, cx: &App) -> Div {
        let Some(sessions) = self.history.get(&game.id) else {
            return empty_state(
                IconName::Clock,
                t!("record.loading"),
                t!("record.loading_desc"),
            );
        };

        // vnite aggregates record.dailyPlayTimes by day; do the same from our
        // session rows (local date of the session start).
        let mut per_day: std::collections::BTreeMap<chrono::NaiveDate, i64> =
            std::collections::BTreeMap::new();
        for session in sessions {
            if session.duration_secs <= 0 {
                continue;
            }
            if let Ok(started) = chrono::DateTime::parse_from_rfc3339(&session.started_at) {
                let date = started.with_timezone(&chrono::Local).date_naive();
                *per_day.entry(date).or_insert(0) += session.duration_secs;
            }
        }
        if per_day.is_empty() {
            return empty_state(
                IconName::Clock,
                t!("record.no_data"),
                t!("record.no_data_desc"),
            );
        }

        let days: Vec<(chrono::NaiveDate, i64)> = per_day.into_iter().collect();
        let play_days = days.len();
        let total: i64 = days.iter().map(|(_, secs)| *secs).sum();
        let average = total / play_days as i64;
        let (best_date, best_secs) = days
            .iter()
            .max_by_key(|(_, secs)| *secs)
            .cloned()
            .expect("days is non-empty");
        let first = days.first().map(|(date, _)| *date).unwrap_or(best_date);
        let last = days.last().map(|(date, _)| *date).unwrap_or(best_date);

        let record_card = GroupBox::new().title(t!("tab.record")).child(
            v_flex()
                .w_full()
                .gap_1p5()
                .child(
                    div().text_sm().child(
                        t!(
                            "record.summary",
                            total = format_duration(total),
                            days = play_days,
                            average = format_duration(average)
                        )
                        .to_string(),
                    ),
                )
                .child(
                    div().text_sm().child(
                        t!(
                            "record.most_immersed",
                            date = best_date.format("%Y-%m-%d").to_string(),
                            duration = format_duration(best_secs)
                        )
                        .to_string(),
                    ),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(
                            t!(
                                "record.first_last",
                                first = first.format("%Y-%m-%d").to_string(),
                                last = last.format("%Y-%m-%d").to_string()
                            )
                            .to_string(),
                        ),
                ),
        );

        // vnite's ChartCard: date range + optional minimum minutes (day view).
        let parse_date =
            |text: &str| chrono::NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").ok();
        let start_text = self.record_start.trim();
        let end_text = self.record_end.trim();
        let start_filter = parse_date(start_text);
        let end_filter = parse_date(end_text);
        let start = start_filter.unwrap_or(first);
        let end = end_filter.unwrap_or(last);

        let mut help: Option<String> = None;
        if !start_text.is_empty() && start_filter.is_none() {
            help = Some(t!("record.invalid_start").to_string());
        } else if !end_text.is_empty() && end_filter.is_none() {
            help = Some(t!("record.invalid_end").to_string());
        } else if start > end {
            help = Some(t!("record.start_after_end").to_string());
        } else if start < first || end > last {
            help = Some(
                t!(
                    "record.available_range",
                    first = first.format("%Y-%m-%d").to_string(),
                    last = last.format("%Y-%m-%d").to_string()
                )
                .to_string(),
            );
        }

        let in_range: Vec<(chrono::NaiveDate, i64)> = days
            .iter()
            .filter(|(date, _)| *date >= start && *date <= end)
            .cloned()
            .collect();
        let range_days = in_range.len();
        let range_months = in_range
            .iter()
            .map(|(date, _)| (chrono::Datelike::year(date), chrono::Datelike::month(date)))
            .collect::<HashSet<_>>()
            .len();
        let by_month = range_days > 60 || (range_days > 30 && range_months > 3);

        let min_minutes: f64 = self
            .record_min
            .trim()
            .parse::<f64>()
            .unwrap_or(0.0)
            .max(0.0);

        let mut points: Vec<RecordChartPoint> = Vec::new();
        let mut group = 0usize;
        if by_month {
            let mut months: std::collections::BTreeMap<(i32, u32), i64> =
                std::collections::BTreeMap::new();
            for (date, secs) in &in_range {
                *months
                    .entry((chrono::Datelike::year(date), chrono::Datelike::month(date)))
                    .or_insert(0) += secs;
            }
            for ((year, month), secs) in months {
                points.push(RecordChartPoint {
                    label: format!("{year}-{month:02}"),
                    minutes: secs as f64 / 60.0,
                    group: 0,
                });
            }
        } else {
            let mut last_month: Option<(i32, u32)> = None;
            for (date, secs) in &in_range {
                // vnite's `minMinutes` filter applies to the daily view only.
                if (*secs as f64 / 60.0) <= min_minutes {
                    continue;
                }
                let month = (chrono::Datelike::year(date), chrono::Datelike::month(date));
                if let Some(prev) = last_month
                    && prev != month
                {
                    group = 1 - group;
                }
                last_month = Some(month);
                points.push(RecordChartPoint {
                    label: date.format("%m-%d").to_string(),
                    minutes: *secs as f64 / 60.0,
                    group,
                });
            }
        }

        let mut filters = h_flex()
            .items_center()
            .gap_2()
            .child(
                DatePicker::new(&self.record_start_picker)
                    .placeholder(t!("record.from"))
                    .cleanable(true)
                    .w(px(150.0)),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("–"),
            )
            .child(
                DatePicker::new(&self.record_end_picker)
                    .placeholder(t!("record.to"))
                    .cleanable(true)
                    .w(px(150.0)),
            );
        if !by_month {
            filters = filters
                .child(div().w(px(1.0)).h(px(22.0)).bg(cx.theme().border))
                .child(Input::new(&self.record_min_input).w(px(76.0)))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(t!("record.min_per_day")),
                );
        }

        let message = help.or_else(|| {
            if in_range.is_empty() {
                Some(t!("record.no_range_data").to_string())
            } else if points.is_empty() {
                Some(t!("record.no_days_min").to_string())
            } else {
                None
            }
        });

        let chart_body: AnyElement = if let Some(message) = message {
            div()
                .w_full()
                .py_6()
                .flex()
                .justify_center()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(message)
                .into_any_element()
        } else {
            let primary = cx.theme().primary;
            let secondary = cx.theme().secondary;
            let settings = crate::settings::Settings::load();
            let bar_width = if by_month { 40.0 } else { 12.0 };
            let tick_labels = points.len().clamp(2, 12);
            div()
                .w_full()
                .h(px(220.0))
                .child(
                    BarChart::new(points)
                        .id("detail-playtime")
                        .band(|point: &RecordChartPoint| point.label.clone())
                        .value(|point: &RecordChartPoint| point.minutes)
                        .label(|point: &RecordChartPoint| point.label.clone())
                        .fill(move |point: &RecordChartPoint, _, _, _| {
                            if by_month || point.group == 0 {
                                primary
                            } else {
                                secondary
                            }
                        })
                        .corner_radii(Corners::all(px(3.0)))
                        .max_band_width(px(bar_width))
                        .value_axis(true)
                        .value_tick_count(4)
                        .value_tick_format(|minutes| format_chart_minutes(minutes))
                        .grid(true)
                        .grid_dashed(true)
                        .band_tick_count(tick_labels)
                        .tooltip_title(|point: &RecordChartPoint| point.label.clone().into())
                        .tooltip_value(|_: &RecordChartPoint, minutes| {
                            format_chart_minutes(minutes).into()
                        })
                        .interactive(settings.chart_interactions_enabled)
                        .appear(settings.animations_enabled),
                )
                .into_any_element()
        };

        let chart_card = GroupBox::new().title(t!("record.chart_title")).child(
            v_flex()
                .w_full()
                .gap_3()
                .child(filters)
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(
                            t!(
                                "record.chart_footer",
                                start = start.format("%Y-%m-%d").to_string(),
                                end = end.format("%Y-%m-%d").to_string(),
                                unit = if by_month {
                                    t!("record.month").to_string()
                                } else {
                                    t!("record.day").to_string()
                                },
                                first = first.format("%Y-%m-%d").to_string(),
                                last = last.format("%Y-%m-%d").to_string()
                            )
                            .to_string(),
                        ),
                )
                .child(chart_body),
        );

        v_flex()
            .w_full()
            .gap_5()
            .child(record_card)
            .child(chart_card)
    }
}

/// One bar of the per-game playtime chart.
struct RecordChartPoint {
    label: String,
    minutes: f64,
    group: usize,
}

fn format_chart_minutes(minutes: f64) -> String {
    format_duration((minutes * 60.0).round() as i64)
}

/// Local date of an RFC3339 timestamp.
fn parse_local_date(raw: &str) -> Option<chrono::NaiveDate> {
    chrono::DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|dt| dt.with_timezone(&chrono::Local).date_naive())
}

/// Human-readable session duration.
fn format_duration(secs: i64) -> String {
    let secs = secs.max(0);
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    if hours > 0 {
        t!("unit.duration_hm", hours = hours, minutes = minutes).to_string()
    } else if minutes > 0 {
        t!("unit.minutes", value = minutes).to_string()
    } else {
        t!("unit.seconds", value = secs).to_string()
    }
}

/// Reconcile Wolf's live lobbies with the `play_sessions` table.
///
/// - Running game with an open session: resume it.
/// - Running game without: start a new session.
/// - Open session whose game stopped: end it (recording the elapsed time) when
///   it was being tracked by this process, otherwise close it with 0 seconds
///   (the end time is unknown after a restart).
fn reconcile_sessions(
    pool: &sqlx::SqlitePool,
    game_ids: &[String],
    prev_active: &HashSet<String>,
) -> Option<Reconcile> {
    let settings = crate::settings::Settings::load();
    let running = crate::runtime::block_on(crate::wolf::running_games(&settings, game_ids)).ok()?;
    let running_set: HashSet<String> = running.iter().cloned().collect();
    let open = crate::runtime::block_on(crate::db::open_sessions(pool)).unwrap_or_default();
    let now = chrono::Utc::now();

    let mut active: HashMap<String, ActiveSession> = HashMap::new();
    let mut ended = Vec::new();
    for session in open {
        let started_at = chrono::DateTime::parse_from_rfc3339(&session.started_at)
            .map(|d| d.with_timezone(&chrono::Utc))
            .unwrap_or(now);
        if running_set.contains(&session.game_id) {
            active.insert(
                session.game_id.clone(),
                ActiveSession {
                    id: session.id,
                    started_at,
                },
            );
            continue;
        }
        // Game is no longer running. Only count time if we were tracking it.
        let duration = if prev_active.contains(&session.game_id) {
            (now - started_at).num_seconds().max(0)
        } else {
            log::warn!(
                "closing orphan session {} for {} (end time unknown)",
                session.id,
                session.game_id
            );
            0
        };
        match crate::runtime::block_on(crate::db::end_session(
            pool,
            session.id,
            &session.game_id,
            duration,
        )) {
            Ok(()) => {
                log::info!(
                    "ended play session {} for {} ({}s)",
                    session.id,
                    session.game_id,
                    duration
                );
                if duration > 0 {
                    ended.push((session.game_id, duration));
                }
            }
            Err(err) => log::error!("failed to end session {}: {err}", session.id),
        }
    }

    for game_id in &running_set {
        if active.contains_key(game_id) {
            continue;
        }
        match crate::runtime::block_on(crate::db::start_session(pool, game_id)) {
            Ok(id) => {
                log::info!("started play session {id} for {game_id}");
                active.insert(
                    game_id.clone(),
                    ActiveSession {
                        id,
                        started_at: now,
                    },
                );
            }
            Err(err) => log::error!("failed to start session for {game_id}: {err}"),
        }
    }

    Some(Reconcile {
        running,
        active,
        ended,
    })
}

fn site_row(name: impl Into<SharedString>) -> Stateful<Div> {
    let name: SharedString = name.into();
    h_flex()
        .id(name.clone())
        .gap_2()
        .items_center()
        .px_1()
        .py_1()
        .rounded(px(6.0))
        .cursor_pointer()
        .text_sm()
        .child(Icon::new(IconName::ExternalLink).small())
        .child(name)
}

pub fn empty_state(
    icon: IconName,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
) -> Div {
    let title: SharedString = title.into();
    let description: SharedString = description.into();
    v_flex()
        .items_center()
        .justify_center()
        .py_16()
        .gap_2()
        .child(Icon::new(icon).size(px(40.0)).opacity(0.4))
        .child(div().text_base().font_semibold().child(title))
        .child(div().text_xs().opacity(0.6).child(description))
}

impl Render for LibraryView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected.as_deref().and_then(|id| {
            cx.global::<data::GameLibrary>()
                .games
                .iter()
                .find(|g| g.id == id)
                .cloned()
        });

        let content: AnyElement = if self.selecting {
            self.render_showcase(cx).into_any_element()
        } else {
            match &selected {
                Some(game) => {
                    let game = game.clone();
                    self.render_detail(&game, cx).into_any_element()
                }
                None => self.render_showcase(cx).into_any_element(),
            }
        };

        let mut right = v_flex().size_full();
        if self.selecting {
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
