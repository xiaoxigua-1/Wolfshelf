//! App shell: 56px icon rail + 50px custom titlebar + routed content.
//! Mirrors vnite's RootLayout (docs/vnite-ui-design.md §2-4). Plugin nav removed.

use crate::config::ConfigView;
use crate::dialogs::add_game::AddGameView;
use crate::dialogs::batch_add::BatchAddView;
use crate::library::{FilterField, GameFilter, LibraryView, SortBy};
use crate::record::RecordView;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Disableable as _, Icon, Sizable as _, StyledExt, Theme, ThemeMode, WindowExt,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::Input,
    menu::DropdownMenu as _,
    popover::Popover,
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit::{base::InteractiveElementExt as _, *};
use rust_i18n::t;

gpui_kit::actions!(wolfshelf, [AddSingleGame, AddBatchGames, ImportSteam]);

/// Carries the target game id so any menu can request a deletion.
#[derive(Clone, PartialEq, Debug, serde::Deserialize, gpui_kit::Action)]
#[action(namespace = wolfshelf, no_json)]
pub struct DeleteGame {
    pub id: String,
}

/// Carries the target game id so any menu can request a metadata refresh.
#[derive(Clone, PartialEq, Debug, serde::Deserialize, gpui_kit::Action)]
#[action(namespace = wolfshelf, no_json)]
pub struct RefreshGame {
    pub id: String,
}

/// Open a confirmation dialog; on confirm, delete the game from the DB and the
/// in-memory library. Used by the library context menu and the detail menu.
pub fn confirm_delete_game(id: String, title: String, window: &mut Window, cx: &mut App) {
    window.open_alert_dialog(cx, move |alert, _, _| {
        let id = id.clone();
        let title = title.clone();
        alert
            .title(t!("delete.title", title = title).to_string())
            .description(t!("delete.description"))
            .confirm()
            .ok_text(t!("common.delete"))
            .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
            .on_ok(move |_, _, cx| {
                let pool = cx.global::<crate::db::Database>().0.clone();
                let _ = crate::runtime::block_on(crate::db::delete_game(&pool, &id));
                crate::data::GameLibrary::remove(cx, &id);
                true
            })
    });
}

/// Re-scrape metadata for an existing game, update the DB row, and replace the
/// in-memory entry. Uses the game's `source` (DLsite/etc.) and its id/name.
pub fn refresh_game_metadata(id: String, window: &mut Window, cx: &mut App) {
    let Some(game) = cx
        .global::<crate::data::GameLibrary>()
        .games
        .iter()
        .find(|g| g.id == id)
        .cloned()
    else {
        return;
    };
    let source = if game.source.is_empty() {
        "DLsite".to_string()
    } else {
        game.source.clone()
    };
    let query = game.id.clone();
    log::info!("refreshing metadata for {} ({source})", game.id);
    let pool = cx.global::<crate::db::Database>().0.clone();
    let settings = crate::settings::Settings::load();
    let token = Some(settings.bangumi_token.clone()).filter(|t| !t.is_empty());
    let locale = crate::scraper::dlsite::Locale::from_language(&settings.language);
    let handle = window.window_handle();
    // Start from the existing entry so refresh only replaces metadata fields and
    // keeps user-owned state (playtime, score, status, dir, cover).
    let base = game.clone();

    cx.spawn(async move |cx| {
        let updated = cx
            .background_spawn(async move {
                crate::runtime::block_on(async {
                    let meta = match crate::scraper::fetch_metadata(
                        &source,
                        &query,
                        token.clone(),
                        locale,
                    )
                    .await
                    {
                        Ok(Some(meta)) => meta,
                        Ok(None) => return Err("no metadata found".to_string()),
                        Err(err) => return Err(err.to_string()),
                    };
                    let mut game = base;
                    game.title = meta.name.clone();
                    game.original_name = meta.original_name.clone();
                    game.developer = meta.developers.first().cloned().unwrap_or_default();
                    game.release_date = meta.release_date.clone();
                    game.description = crate::scraper::common::strip_html(&meta.description);
                    if !meta.tags.is_empty() {
                        game.tags = meta.tags.iter().take(16).cloned().collect();
                    }
                    // Refresh the cover if it is missing or the cached file is gone.
                    let cover_missing = game.cover_path.is_empty()
                        || !std::path::Path::new(&game.cover_path).exists();
                    if cover_missing
                        && let Ok(url) =
                            crate::scraper::fetch_cover(&source, &game.id, token.clone(), locale)
                                .await
                        && let Some(path) = crate::images::download_cover(&url, &game.id).await
                    {
                        game.cover_path = path;
                    }
                    // Wide hero/banner from the first sample screenshot, if missing.
                    let banner_missing = game.banner_path.is_empty()
                        || !std::path::Path::new(&game.banner_path).exists();
                    if banner_missing
                        && let Ok(url) =
                            crate::scraper::fetch_banner(&source, &game.id, token, locale).await
                        && let Some(path) = crate::images::download_banner(&url, &game.id).await
                    {
                        game.banner_path = path;
                    }
                    let _ = crate::db::upsert_game(&pool, &game).await;
                    Ok(game)
                })
            })
            .await;
        let _ = cx.update_window(handle, move |_, window, cx| match updated {
            Ok(game) => {
                let title = game.title.clone();
                let id = game.id.clone();
                let store = cx.global_mut::<crate::data::GameLibrary>();
                if let Some(existing) = store.games.iter_mut().find(|g| g.id == id) {
                    *existing = game;
                }
                cx.refresh_windows();
                log::info!("refreshed metadata for {title} (cover/banner updated)");
                window.push_notification(
                    t!("notification.metadata_refreshed", title = title).to_string(),
                    cx,
                );
            }
            Err(err) => {
                log::warn!("metadata refresh failed for {id}: {err}");
                window.push_notification(
                    t!("notification.refresh_failed", error = err).to_string(),
                    cx,
                );
            }
        });
    })
    .detach();
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Library,
    Record,
    Config,
}

pub struct WolfshelfApp {
    page: Page,
    back: Vec<Page>,
    forward: Vec<Page>,
    focus_handle: FocusHandle,
    library: Entity<LibraryView>,
    record: Entity<RecordView>,
    config: Entity<ConfigView>,
}

impl WolfshelfApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            page: Page::Library,
            back: Vec::new(),
            forward: Vec::new(),
            focus_handle: cx.focus_handle(),
            library: cx.new(|cx| LibraryView::new(window, cx)),
            record: cx.new(|cx| RecordView::new(window, cx)),
            config: cx.new(|cx| ConfigView::new(window, cx)),
        }
    }

    fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page == page {
            return;
        }
        self.back.push(self.page);
        self.forward.clear();
        self.page = page;
        if page == Page::Record {
            self.record.update(cx, |view, cx| view.reload(cx));
        }
        cx.notify();
    }

    fn go_back(&mut self, cx: &mut Context<Self>) {
        if let Some(page) = self.back.pop() {
            self.forward.push(self.page);
            self.page = page;
            cx.notify();
        }
    }

    fn go_forward(&mut self, cx: &mut Context<Self>) {
        if let Some(page) = self.forward.pop() {
            self.back.push(self.page);
            self.page = page;
            cx.notify();
        }
    }

    fn nav_button(
        &self,
        id: &'static str,
        icon: IconName,
        page: Page,
        tooltip: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Button {
        let tooltip: SharedString = tooltip.into();
        Button::new(id)
            .ghost()
            .icon(icon)
            .tooltip(tooltip)
            .toggled(self.page == page)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.navigate(page, cx);
                if page == Page::Library {
                    this.library.update(cx, |lib, cx| lib.go_home(cx));
                }
            }))
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> Div {
        // vnite Sidebar add-game DropdownMenu: nested submenus
        // Add game → single / batch, Import from third party → Steam.
        let focus = self.focus_handle.clone();
        let add_menu = Button::new("add-game")
            .ghost()
            .icon(IconName::Plus)
            .tooltip(t!("add.title"))
            .dropdown_menu_with_anchor(gpui_kit::Anchor::RightCenter, move |menu, window, cx| {
                menu.action_context(focus.clone())
                    .submenu(t!("add.title"), window, cx, |menu, _, _| {
                        menu.menu_with_icon(
                            t!("add.single"),
                            Icon::new(IconName::Plus),
                            Box::new(AddSingleGame),
                        )
                        .menu_with_icon(
                            t!("add.batch"),
                            Icon::new(IconName::FolderOpen),
                            Box::new(AddBatchGames),
                        )
                    })
                    .submenu(t!("add.import"), window, cx, |menu, _, _| {
                        menu.menu_with_icon(
                            "Steam",
                            Icon::new(IconName::Gamepad2),
                            Box::new(ImportSteam),
                        )
                    })
            });

        v_flex()
            .w(px(56.0))
            .h_full()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .py_2()
            .border_r_1()
            .border_color(cx.theme().border)
            .child(
                v_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .id("logo")
                            .text_2xl()
                            .font_bold()
                            .text_color(cx.theme().primary)
                            .cursor_pointer()
                            .child("W")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.navigate(Page::Library, cx);
                                this.library.update(cx, |lib, cx| lib.go_home(cx));
                            })),
                    )
                    .child(self.nav_button(
                        "nav-library",
                        IconName::LibraryBig,
                        Page::Library,
                        t!("nav.library"),
                        cx,
                    ))
                    .child(self.nav_button(
                        "nav-record",
                        IconName::ChartColumn,
                        Page::Record,
                        t!("nav.records"),
                        cx,
                    )),
            )
            .child(
                v_flex()
                    .gap_2()
                    .items_center()
                    .child(add_menu)
                    .child(self.nav_button(
                        "nav-config",
                        IconName::Settings,
                        Page::Config,
                        t!("nav.settings"),
                        cx,
                    )),
            )
    }

    fn render_titlebar(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let is_dark = cx.theme().mode == ThemeMode::Dark;
        let library = self.library.read(cx);

        let mut bar = h_flex()
            .h(px(50.0))
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .px_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                Button::new("back")
                    .ghost()
                    .icon(IconName::ArrowLeft)
                    .disabled(self.back.is_empty())
                    .on_click(cx.listener(|this, _, _, cx| this.go_back(cx))),
            )
            .child(
                Button::new("forward")
                    .ghost()
                    .icon(IconName::ArrowRight)
                    .disabled(self.forward.is_empty())
                    .on_click(cx.listener(|this, _, _, cx| this.go_forward(cx))),
            );

        if self.page == Page::Library {
            let filter = library.filter.clone();
            let sort = library.sort;
            let lib_filter = self.library.downgrade();
            let lib_sort = self.library.downgrade();
            let lib_home = self.library.downgrade();
            let lib_select = self.library.downgrade();
            let selecting = library.selecting;

            let mut developers = std::collections::BTreeSet::new();
            let mut sources = std::collections::BTreeSet::new();
            let mut tags = std::collections::BTreeSet::new();
            for game in &cx.global::<crate::data::GameLibrary>().games {
                if !game.developer.trim().is_empty() {
                    developers.insert(game.developer.clone());
                }
                if !game.source.trim().is_empty() {
                    sources.insert(game.source.clone());
                }
                for tag in &game.tags {
                    if !tag.trim().is_empty() {
                        tags.insert(tag.clone());
                    }
                }
            }
            let hover_bg = cx.theme().secondary;
            let filter_for_menu = filter.clone();

            let filter_menu = Popover::new("filter-menu")
                .trigger(
                    Button::new("filter")
                        .ghost()
                        .icon(IconName::ListFilter)
                        .tooltip(match &filter {
                            Some(f) => {
                                t!("filter.active", field = f.field.label(), value = f.value)
                                    .to_string()
                            }
                            None => t!("filter.tooltip").to_string(),
                        })
                        .toggled(filter.is_some()),
                )
                .content(move |_, _, cx| {
                    let mut menu = v_flex()
                        .min_w(px(230.0))
                        .max_h(px(360.0))
                        .gap_1()
                        .overflow_y_scrollbar();
                    let lib = lib_filter.clone();
                    menu = menu.child(menu_item(
                        "filter-all",
                        t!("filter.all"),
                        cx,
                        move |_, cx| {
                            if let Some(lib) = lib.upgrade() {
                                lib.update(cx, |l, cx| l.set_filter(None, cx));
                            }
                        },
                    ));
                    for (field, values) in [
                        (FilterField::Developer, &developers),
                        (FilterField::Source, &sources),
                        (FilterField::Tag, &tags),
                    ] {
                        if values.is_empty() {
                            continue;
                        }
                        menu = menu.child(
                            div()
                                .px_2()
                                .pt_1()
                                .text_xs()
                                .opacity(0.6)
                                .child(field.label()),
                        );
                        for value in values {
                            let lib = lib_filter.clone();
                            let game_filter = GameFilter {
                                field,
                                value: value.clone(),
                            };
                            let active = filter_for_menu.as_ref() == Some(&game_filter);
                            let mut item = div()
                                .id(SharedString::from(format!(
                                    "filter-{}-{value}",
                                    field.id_part()
                                )))
                                .px_2()
                                .py_1()
                                .rounded(px(6.0))
                                .text_sm()
                                .cursor_pointer();
                            if active {
                                item = item.bg(hover_bg);
                            }
                            menu = menu.child(
                                item.hover(move |s| s.bg(hover_bg))
                                    .child(value.clone())
                                    .on_click(move |_, _, cx| {
                                        if let Some(lib) = lib.upgrade() {
                                            lib.update(cx, |l, cx| {
                                                l.set_filter(Some(game_filter.clone()), cx)
                                            });
                                        }
                                    }),
                            );
                        }
                    }
                    menu
                });

            let sort_menu = Popover::new("sort-menu")
                .trigger(
                    Button::new("sort")
                        .ghost()
                        .icon(IconName::ArrowUpDown)
                        .tooltip(t!("sort.tooltip", sort = sort.label()).to_string()),
                )
                .content(move |_, _, cx| {
                    let mut menu = v_flex().min_w(px(180.0)).gap_1();
                    menu = menu.child(
                        div()
                            .px_2()
                            .pt_1()
                            .text_xs()
                            .opacity(0.6)
                            .child(t!("sort.by")),
                    );
                    for by in [
                        SortBy::Name,
                        SortBy::Playtime,
                        SortBy::LastPlayed,
                        SortBy::Score,
                    ] {
                        let lib = lib_sort.clone();
                        menu = menu.child(menu_item(
                            SharedString::from(format!("sort-{}", by.id_part())),
                            by.label(),
                            cx,
                            move |_, cx| {
                                if let Some(lib) = lib.upgrade() {
                                    lib.update(cx, |l, cx| l.set_sort(by, cx));
                                }
                            },
                        ));
                    }
                    menu
                });

            bar = bar
                .child(
                    div().w(px(250.0)).child(
                        Input::new(&library.search)
                            .cleanable(true)
                            .appearance(false)
                            .prefix(Icon::new(IconName::Search).small()),
                    ),
                )
                .child(
                    Button::new("library-home")
                        .ghost()
                        .icon(IconName::House)
                        .tooltip(t!("library.home"))
                        .on_click(move |_, _, cx| {
                            if let Some(lib) = lib_home.upgrade() {
                                lib.update(cx, |l, cx| l.go_home(cx));
                            }
                        }),
                )
                .child(filter_menu)
                .child(sort_menu)
                .child(
                    Button::new("select-mode")
                        .ghost()
                        .icon(IconName::Check)
                        .tooltip(if selecting {
                            t!("selection.exit")
                        } else {
                            t!("selection.enter")
                        })
                        .toggled(selecting)
                        .on_click(move |_, _, cx| {
                            if let Some(lib) = lib_select.upgrade() {
                                lib.update(cx, |lib, cx| {
                                    if lib.selecting {
                                        lib.cancel_selection(cx)
                                    } else {
                                        lib.start_selection(cx)
                                    }
                                });
                            }
                        }),
                );
        }

        // Draggable spacer (window move region).
        bar = bar.child(
            div()
                .id("titlebar-drag")
                .flex_1()
                .h_full()
                .on_mouse_down(MouseButton::Left, |_, window, _| {
                    window.start_window_move();
                })
                .on_double_click(|_, window, _| window.zoom_window()),
        );

        // Right-side status + utilities.
        bar = bar
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .px_2()
                    .py_1()
                    .rounded(px(6.0))
                    .bg(cx.theme().secondary)
                    .child(div().w(px(8.0)).h(px(8.0)).rounded_full().bg(hsla(
                        150.0 / 360.0,
                        0.6,
                        0.45,
                        1.0,
                    )))
                    .child(div().text_xs().child(t!("app.idle"))),
            )
            .child(
                Button::new("view-logs")
                    .ghost()
                    .icon(IconName::FileText)
                    .tooltip(t!("logs.view"))
                    .on_click(|_, window, cx| {
                        window.open_dialog(cx, |dialog, _, _| {
                            dialog.title(t!("logs.title")).child(
                                v_flex()
                                    .gap_1()
                                    .text_xs()
                                    .font_family("monospace")
                                    .child("[INFO] wolfshelf started")
                                    .child("[INFO] library loaded: 18 games")
                                    .child("[INFO] monitor: idle"),
                            )
                        });
                    }),
            )
            .child(
                Button::new("toggle-theme")
                    .ghost()
                    .icon(if is_dark {
                        IconName::Sun
                    } else {
                        IconName::Moon
                    })
                    .tooltip(if is_dark {
                        t!("theme.to_light")
                    } else {
                        t!("theme.to_dark")
                    })
                    .on_click(move |_, _, cx| {
                        Theme::change(
                            if is_dark {
                                ThemeMode::Light
                            } else {
                                ThemeMode::Dark
                            },
                            None,
                            cx,
                        );
                    }),
            );

        // Window controls (always visible).
        let maximized = window.is_maximized();
        bar.child(
            h_flex()
                .ml_2()
                .child(window_button("win-min", IconName::Minus, false, |window| {
                    window.minimize_window();
                }))
                .child(window_button(
                    "win-max",
                    if maximized {
                        IconName::WindowRestore
                    } else {
                        IconName::WindowMaximize
                    },
                    false,
                    |window| window.zoom_window(),
                ))
                .child(window_button(
                    "win-close",
                    IconName::Close,
                    true,
                    |window| {
                        window.remove_window();
                    },
                )),
        )
    }
}

fn menu_item(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    cx: &App,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let hover_bg = cx.theme().secondary;
    div()
        .id(id)
        .px_2()
        .py_1p5()
        .rounded(px(6.0))
        .text_sm()
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .child(label)
        .on_click(move |_, window, cx| on_click(window, cx))
}

fn window_button(
    id: &'static str,
    icon: IconName,
    danger: bool,
    action: impl Fn(&mut Window) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(36.0))
        .h(px(30.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| {
            if danger {
                s.bg(hsla(0.0, 0.7, 0.5, 0.8))
                    .text_color(hsla(0.0, 0.0, 1.0, 1.0))
            } else {
                s.bg(hsla(0.0, 0.0, 0.5, 0.25))
            }
        })
        .child(Icon::new(icon).small())
        .on_click(move |_, window, _| action(window))
}

impl Render for WolfshelfApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content: AnyElement = match self.page {
            Page::Library => self.library.clone().into_any_element(),
            Page::Record => self.record.clone().into_any_element(),
            Page::Config => self.config.clone().into_any_element(),
        };

        div()
            .id("wolfshelf-root")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|_, _: &AddSingleGame, window, cx| {
                let view = cx.new(|cx| AddGameView::new(window, cx));
                window.open_dialog(cx, move |dialog, window, _| {
                    // ~45vw like vnite's search step, clamped for small/large windows.
                    let width = (window.viewport_size().width * 0.45)
                        .max(px(480.0))
                        .min(px(680.0));
                    dialog
                        .title(t!("add.title"))
                        .width(width)
                        .child(view.clone())
                });
            }))
            .on_action(cx.listener(|_, _: &AddBatchGames, window, cx| {
                // vnite flow: native folder picker first, then the batch
                // dialog opens with the chosen folder already scanned.
                let receiver = cx.prompt_for_paths(PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some(t!("library.choose_folder").into()),
                });
                let handle = window.window_handle();
                cx.spawn(async move |_, cx| {
                    let Ok(Ok(Some(paths))) = receiver.await else {
                        return; // cancelled or picker error
                    };
                    let Some(dir) = paths.first() else { return };
                    let dir = dir.to_string_lossy().to_string();
                    let _ = cx.update_window(handle, |_, window, cx| {
                        let view = cx.new(|cx| BatchAddView::new(dir.clone(), window, cx));
                        window.open_dialog(cx, move |dialog, window, _| {
                            // vnite uses 70vw × 70vh; clamp for small/large windows.
                            let width = (window.viewport_size().width * 0.72)
                                .max(px(640.0))
                                .min(px(1000.0));
                            dialog
                                .title(t!("add.batch"))
                                .width(width)
                                .child(view.clone())
                        });
                    });
                })
                .detach();
            }))
            .on_action(cx.listener(|_, _: &ImportSteam, window, cx| {
                window.push_notification(t!("app.steam_not_ready"), cx);
            }))
            .on_action(cx.listener(|_, action: &RefreshGame, window, cx| {
                refresh_game_metadata(action.id.clone(), window, cx);
            }))
            .on_action(cx.listener(|_, action: &DeleteGame, window, cx| {
                let id = action.id.clone();
                let title = cx
                    .global::<crate::data::GameLibrary>()
                    .games
                    .iter()
                    .find(|g| g.id == id)
                    .map(|g| g.title.clone())
                    .unwrap_or_else(|| id.clone());
                confirm_delete_game(id, title, window, cx);
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && this.page == Page::Library {
                    let selecting = this.library.read(cx).selecting;
                    if selecting {
                        this.library
                            .update(cx, |library, cx| library.cancel_selection(cx));
                    }
                }
            }))
            .size_full()
            .flex()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.render_sidebar(cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.render_titlebar(window, cx))
                    .child(div().flex_1().min_h_0().overflow_hidden().child(content)),
            )
    }
}
