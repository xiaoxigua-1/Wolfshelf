//! App shell: 56px icon rail + 50px custom titlebar + routed content.
//! Mirrors vnite's RootLayout (docs/vnite-ui-design.md §2-4). Plugin nav removed.

use crate::config::ConfigView;
use crate::library::LibraryView;
use crate::record::RecordView;
use gpui_kit::assets::IconName;
use gpui_kit::base::InteractiveElementExt as _;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable as _, StyledExt, Theme, ThemeMode, WindowExt,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::*;
use rust_i18n::t;

/// Emitted when the user asks to go back to the Wolf user picker.
#[derive(Clone, Debug)]
pub struct BackToUsers;

impl gpui_kit::EventEmitter<BackToUsers> for WolfshelfApp {}

/// Emitted when the user closes the app from its title bar.
#[derive(Clone, Debug)]
pub struct CloseApp;

impl gpui_kit::EventEmitter<CloseApp> for WolfshelfApp {}

/// Open the client database for a Wolf profile and load its library: game
/// definitions from the admin TOML, then this user's play state, collections
/// and membership from their own client database.
pub fn start_session(profile_id: &str, profile_name: &str, cx: &mut App) -> Result<(), String> {
    let pool =
        wolfshelf_core::runtime::block_on(wolfshelf_core::db::open_client_for(Some(profile_id)))
            .map_err(|err| format!("failed to open client database: {err}"))?;

    let mut games = wolfshelf_core::admin_store::AdminLibrary::load();
    let play_states =
        wolfshelf_core::runtime::block_on(wolfshelf_core::db::load_play_states(&pool))
            .unwrap_or_default();
    for game in games.iter_mut() {
        if let Some(state) = play_states.get(&game.id) {
            game.playtime_hours = state.playtime_secs as f64 / 3600.0;
            game.last_played = state.last_played.clone();
            if let Some(status) = state.status {
                game.status = status;
            }
        }
    }
    let collections: Vec<wolfshelf_core::data::Collection> =
        wolfshelf_core::runtime::block_on(wolfshelf_core::db::load_collections(&pool))
            .unwrap_or_default()
            .into_iter()
            .map(|c| wolfshelf_core::data::Collection {
                id: c.id,
                name: c.name,
                sort: c.sort,
                sort_by: c.sort_by,
                nav_sort: c.nav_sort,
            })
            .collect();
    let mut membership: std::collections::HashMap<String, std::collections::HashSet<String>> =
        std::collections::HashMap::new();
    for (game_id, collection_id) in
        wolfshelf_core::runtime::block_on(wolfshelf_core::db::load_memberships(&pool))
            .unwrap_or_default()
    {
        membership.entry(game_id).or_default().insert(collection_id);
    }

    cx.set_global(wolfshelf_core::data::ActiveUser {
        id: profile_id.to_string(),
        name: profile_name.to_string(),
    });
    cx.set_global(wolfshelf_core::db::ClientDatabase(pool));
    cx.set_global(wolfshelf_core::data::GameLibrary {
        games,
        collections,
        membership,
    });
    Ok(())
}

/// Reload the game library from the admin app's TOML file and re-apply this
/// app's own play state. Metadata editing/refreshing happens in the admin app.
pub fn reload_library(window: &mut Window, cx: &mut App) {
    let mut games = wolfshelf_core::admin_store::AdminLibrary::load();
    let client_pool = wolfshelf_core::db::client_pool(cx);
    let play_states =
        wolfshelf_core::runtime::block_on(wolfshelf_core::db::load_play_states(&client_pool))
            .unwrap_or_default();
    for game in games.iter_mut() {
        if let Some(state) = play_states.get(&game.id) {
            game.playtime_hours = state.playtime_secs as f64 / 3600.0;
            game.last_played = state.last_played.clone();
            if let Some(status) = state.status {
                game.status = status;
            }
        }
    }
    let count = games.len();
    let store = cx.global_mut::<wolfshelf_core::data::GameLibrary>();
    store.games = games;
    // Drop membership entries for games that no longer exist.
    let ids: std::collections::HashSet<String> = store.games.iter().map(|g| g.id.clone()).collect();
    store.membership.retain(|id, _| ids.contains(id));
    cx.refresh_windows();
    log::info!("reloaded library from admin TOML: {count} games");
    window.push_notification(t!("library.reloaded", count = count).to_string(), cx);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Library,
    Record,
    Config,
}

pub struct WolfshelfApp {
    page: Page,
    focus_handle: FocusHandle,
    library: Entity<LibraryView>,
    record: Entity<RecordView>,
    config: Entity<ConfigView>,
}

impl WolfshelfApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            page: Page::Library,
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
        self.page = page;
        if page == Page::Record {
            self.record.update(cx, |view, cx| view.reload(cx));
        }
        cx.notify();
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
        v_flex()
            .w(crate::ui::scaled(56.0))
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
            .child(v_flex().gap_2().items_center().child(self.nav_button(
                "nav-config",
                IconName::Settings,
                Page::Config,
                t!("nav.settings"),
                cx,
            )))
    }

    fn render_titlebar(&self, cx: &mut Context<Self>) -> Div {
        let is_dark = cx.theme().mode == ThemeMode::Dark;
        let selecting = self.page == Page::Library && self.library.read(cx).selecting;

        let left = h_flex().gap_2().items_center().child(
            Button::new("back-to-users")
                .ghost()
                .icon(IconName::House)
                .tooltip(t!("nav.select_user"))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(BackToUsers))),
        );

        let left = if self.page == Page::Library {
            let lib_select = self.library.downgrade();
            left.child(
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
            )
        } else {
            left
        };

        h_flex()
            .relative()
            .h(crate::ui::scaled(50.0))
            .flex_shrink_0()
            .items_center()
            .px_3()
            .border_b_1()
            .border_color(cx.theme().border)
            // Controls stay in normal flow so they keep receiving clicks.
            .child(left)
            // Draggable spacer between the two control groups.
            .child(
                div()
                    .id("titlebar-drag")
                    .flex_1()
                    .h_full()
                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                        window.start_window_move();
                    })
                    .on_double_click(|_, window, _| window.zoom_window()),
            )
            // Right side: theme toggle + close (styled like the user picker's).
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("toggle-theme")
                            .ghost()
                            .with_size(gpui_kit::component::Size::Size(crate::ui::scaled(44.0)))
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
                            .on_click(|_, _, cx| {
                                Theme::change(
                                    if cx.theme().mode == ThemeMode::Dark {
                                        ThemeMode::Light
                                    } else {
                                        ThemeMode::Dark
                                    },
                                    None,
                                    cx,
                                );
                            }),
                    )
                    .child(
                        Button::new("close-app")
                            .ghost()
                            .with_size(gpui_kit::component::Size::Size(crate::ui::scaled(44.0)))
                            .icon(Icon::new(IconName::CircleX).text_color(cx.theme().danger))
                            .tooltip(t!("common.close"))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(CloseApp))),
                    ),
            )
            // Centred title. No id/handlers, so it has no hitbox and clicks pass
            // through to the controls underneath.
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().text_xl().font_semibold().child(t!("shell.title"))),
            )
    }
}

impl Render for WolfshelfApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::apply(window);
        let content: AnyElement = match self.page {
            Page::Library => self.library.clone().into_any_element(),
            Page::Record => self.record.clone().into_any_element(),
            Page::Config => self.config.clone().into_any_element(),
        };

        div()
            .id("wolfshelf-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && this.page == Page::Library {
                    let (sorting, selecting) = {
                        let library = this.library.read(cx);
                        (library.collection_sort_mode, library.selecting)
                    };
                    if sorting {
                        this.library
                            .update(cx, |library, cx| library.cancel_collection_sort_mode(cx));
                    } else if selecting {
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
                    .child(self.render_titlebar(cx))
                    .child(div().flex_1().min_h_0().overflow_hidden().child(content)),
            )
    }
}
