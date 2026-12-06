//! Game library management table.

use gpui_kit::assets::IconName;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::{
    ActiveTheme, StyledExt,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem},
    v_flex,
};
use gpui_kit::{prelude::FluentBuilder as _, *};
use rust_i18n::t;
use wolfshelf_core::admin_store::AdminLibrary;
use wolfshelf_core::data::{self, Game};
use wolfshelf_ui::empty_state;

pub struct GamesView {
    selected: Option<String>,
    scroll: ScrollHandle,
}

impl GamesView {
    pub fn new(_: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            selected: None,
            scroll: ScrollHandle::new(),
        }
    }

    fn games(&self, cx: &App) -> Vec<Game> {
        let mut games = cx.global::<data::GameLibrary>().games.clone();
        games.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        games
    }

    fn delete(&mut self, id: String, cx: &mut Context<Self>) {
        data::GameLibrary::remove(cx, &id);
        let mut library = AdminLibrary::load();
        library.remove(&id);
        library.save();
        if self.selected.as_deref() == Some(id.as_str()) {
            self.selected = None;
        }
        cx.notify();
    }

    fn header_cell(&self, label: String, width: Option<f32>, cx: &App) -> Div {
        let mut cell = div()
            .text_xs()
            .font_semibold()
            .text_color(cx.theme().muted_foreground)
            .child(label);
        if let Some(width) = width {
            cell = cell.w(px(width)).flex_shrink_0();
        } else {
            cell = cell.flex_1().min_w_0();
        }
        cell
    }

    /// Shared menu used by the row's context menu and the "⋯" button.
    fn game_menu(
        menu: PopupMenu,
        _window: &mut Window,
        _cx: &mut Context<PopupMenu>,
        id: String,
        weak: WeakEntity<Self>,
    ) -> PopupMenu {
        let id_edit = id.clone();
        let edit_weak = weak.clone();
        let menu = menu.item(PopupMenuItem::new(t!("admin.games.edit")).on_click(
            move |_, window, cx| {
                if let Some(view) = edit_weak.upgrade() {
                    let id = id_edit.clone();
                    view.update(cx, |view, cx| {
                        view.selected = Some(id.clone());
                        cx.notify();
                    });
                    super::manage::properties::prompt_properties(id, window, cx);
                }
            },
        ));

        let id_refresh = id.clone();
        let refresh_weak = weak.clone();
        let menu = menu.item(PopupMenuItem::new(t!("admin.games.refresh")).on_click(
            move |_, window, cx| {
                if let Some(view) = refresh_weak.upgrade() {
                    view.update(cx, |view, cx| view.refresh(id_refresh.clone(), window, cx));
                }
            },
        ));

        let id_delete = id.clone();
        let delete_weak = weak;
        menu.separator()
            .item(
                PopupMenuItem::new(t!("admin.games.delete")).on_click(move |_, _, cx| {
                    if let Some(view) = delete_weak.upgrade() {
                        let id = id_delete.clone();
                        view.update(cx, |view, cx| view.delete(id, cx));
                    }
                }),
            )
    }

    fn refresh(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(game) = data::GameLibrary::game(cx, &id) else {
            return;
        };
        let handle = window.window_handle();
        cx.spawn(async move |_, cx| {
            let updated = cx
                .background_spawn(async move {
                    wolfshelf_core::runtime::block_on(wolfshelf_core::ops::refresh_metadata(&game))
                })
                .await;
            let _ = cx.update_window(handle, move |_, window, cx| match updated {
                Ok(game) => {
                    let mut library = AdminLibrary::load();
                    library.upsert(&game);
                    library.save();
                    data::GameLibrary::replace(cx, game);
                    window.push_notification(t!("properties.saved"), cx);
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

    fn row(&self, game: &Game, cx: &mut Context<Self>) -> AnyElement {
        let is_selected = self.selected.as_deref() == Some(game.id.as_str());
        let weak = cx.entity().downgrade();
        let id_menu = game.id.clone();
        let id_context = game.id.clone();
        let context_weak = cx.entity().downgrade();
        let proton = if game.proton_version.trim().is_empty() {
            "UMU-Proton".to_string()
        } else {
            game.proton_version.clone()
        };

        let row = h_flex()
            .id(SharedString::from(format!("admin-game-{}", game.id)))
            .w_full()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded(px(6.0))
            .cursor_pointer()
            .when(is_selected, |s| s.bg(cx.theme().secondary))
            .hover(|s| s.bg(cx.theme().secondary_hover))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_medium()
                            .child(game.title.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(if game.dir_path.is_empty() {
                                "—".to_string()
                            } else {
                                game.dir_path.clone()
                            }),
                    )
                    .child(
                        div()
                            .w(px(96.0))
                            .flex_shrink_0()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(proton),
                    ),
            )
            .child({
                let menu_weak = weak.clone();
                let menu_id = id_menu.clone();
                Button::new(SharedString::from(format!("admin-menu-{}", game.id)))
                    .ghost()
                    .icon(IconName::Ellipsis)
                    .tooltip(t!("admin.games.menu"))
                    .dropdown_menu(move |menu, window, cx| {
                        Self::game_menu(menu, window, cx, menu_id.clone(), menu_weak.clone())
                    })
            })
            .context_menu(move |menu, window, cx| {
                Self::game_menu(menu, window, cx, id_context.clone(), context_weak.clone())
            });
        row.into_any_element()
    }
}

impl Render for GamesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let games = self.games(cx);
        let count = games.len();

        let mut list = v_flex().w_full().gap_1();
        if games.is_empty() {
            list = list.child(empty_state(
                IconName::LibraryBig,
                t!("admin.games.empty"),
                t!("admin.games.empty_desc"),
            ));
        } else {
            for game in &games {
                list = list.child(self.row(game, cx));
            }
        }

        let header = h_flex()
            .w_full()
            .items_center()
            .gap_3()
            .px_3()
            .pb_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(self.header_cell(t!("admin.games.col_name").to_string(), None, cx))
            .child(self.header_cell(t!("admin.games.col_dir").to_string(), None, cx))
            .child(self.header_cell(t!("admin.games.col_proton").to_string(), Some(96.0), cx))
            .child(div().w(px(36.0)).flex_shrink_0());

        let handle = window.window_handle();
        let focus = cx.focus_handle();
        v_flex()
            .id("admin-games")
            .size_full()
            .p_5()
            .gap_3()
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_xl().font_bold().child(t!("admin.games.title")))
                            .child(wolfshelf_ui::count_label(count, cx)),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("admin-add-single")
                                    .outline()
                                    .icon(IconName::Plus)
                                    .label(t!("admin.games.add_single"))
                                    .on_click(move |_, _, cx| {
                                        let _ = cx.update_window(handle, |_, window, cx| {
                                            crate::manage::add_game::open(window, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("admin-add-batch")
                                    .outline()
                                    .icon(IconName::FolderOpen)
                                    .label(t!("admin.games.add_batch"))
                                    .on_click(move |_, _, cx| {
                                        let receiver = cx.prompt_for_paths(PathPromptOptions {
                                            files: false,
                                            directories: true,
                                            multiple: false,
                                            prompt: Some(t!("library.choose_folder").into()),
                                        });
                                        let handle = handle;
                                        cx.spawn(async move |cx| {
                                            let Ok(Ok(Some(paths))) = receiver.await else {
                                                return;
                                            };
                                            let Some(dir) = paths.first() else { return };
                                            let dir = dir.to_string_lossy().to_string();
                                            let dir = dir;
                                            let _ = cx.update_window(handle, |_, window, cx| {
                                                crate::manage::batch_add::open(dir, window, cx);
                                            });
                                        })
                                        .detach();
                                    }),
                            ),
                    ),
            )
            .child(
                div()
                    .id("admin-games-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(v_flex().w_full().gap_1().child(header).child(list)),
            )
            .track_focus(&focus)
    }
}
