//! App shell: 56px icon rail + 50px custom titlebar + routed content.
//! Mirrors vnite's RootLayout (docs/vnite-ui-design.md §2-4). Plugin nav removed.

use crate::config::ConfigView;
use crate::library::LibraryView;
use crate::record::RecordView;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, StyledExt, WindowExt,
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

/// Open a Wolf profile's client database. Returns the pool plus the profile's
/// password digest, if one is set.
pub fn open_profile_db(profile_id: &str) -> Result<(sqlx::SqlitePool, Option<String>), String> {
    let pool =
        wolfshelf_core::runtime::block_on(wolfshelf_core::db::open_client_for(Some(profile_id)))
            .map_err(|err| format!("failed to open client database: {err}"))?;
    let hash = wolfshelf_core::runtime::block_on(wolfshelf_core::db::load_password_hash(&pool))
        .unwrap_or(None);
    Ok((pool, hash))
}

/// Load a profile's library into the app globals. Call only after the user is
/// authenticated (or when no password is set).
pub fn start_session(
    profile_id: &str,
    profile_name: &str,
    pool: sqlx::SqlitePool,
    cx: &mut App,
) -> Result<(), String> {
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
        let selecting = self.page == Page::Library && self.library.read(cx).selecting;
        let weak = cx.entity().downgrade();

        let mut left = h_flex().gap_2().items_center().child(
            Button::new("back-to-users")
                .ghost()
                .icon(IconName::House)
                .tooltip(t!("nav.select_user"))
                .on_click(move |_, _, cx| {
                    if let Some(app) = weak.upgrade() {
                        app.update(cx, |_, cx| cx.emit(BackToUsers));
                    }
                }),
        );

        if self.page == Page::Library {
            let lib_select = self.library.downgrade();
            left = left.child(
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

        let weak = cx.entity().downgrade();
        crate::titlebar::render(
            t!("shell.title"),
            Some(left.into_any_element()),
            move |_, cx| {
                if let Some(app) = weak.upgrade() {
                    app.update(cx, |_, cx| cx.emit(CloseApp));
                }
            },
            cx,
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
