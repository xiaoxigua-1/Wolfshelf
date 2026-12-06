//! Game library management table.

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, StyledExt,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::{prelude::FluentBuilder as _, *};
use rust_i18n::t;
use wolfshelf_core::admin_store::AdminLibrary;
use wolfshelf_core::data::{self, Game};
use wolfshelf_ui::{empty_state, format_duration};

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

    fn row(&self, game: &Game, cx: &mut Context<Self>) -> AnyElement {
        let is_selected = self.selected.as_deref() == Some(game.id.as_str());
        let id_edit = game.id.clone();
        let id_del = game.id.clone();
        let proton = if game.proton_version.trim().is_empty() {
            "UMU-Proton".to_string()
        } else {
            game.proton_version.clone()
        };

        h_flex()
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
                    )
                    .child(
                        div()
                            .w(px(90.0))
                            .flex_shrink_0()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(game.status.label()),
                    )
                    .child(
                        div()
                            .w(px(80.0))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format_duration((game.playtime_hours * 3600.0) as i64)),
                    ),
            )
            .child(
                Button::new(SharedString::from(format!("admin-edit-{}", game.id)))
                    .ghost()
                    .icon(IconName::Ellipsis)
                    .tooltip(t!("admin.games.edit"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.selected = Some(id_edit.clone());
                        super::manage::properties::prompt_properties(id_edit.clone(), window, cx);
                        cx.notify();
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("admin-del-{}", game.id)))
                    .ghost()
                    .icon(IconName::Close)
                    .tooltip(t!("admin.games.delete"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.delete(id_del.clone(), cx);
                    })),
            )
            .into_any_element()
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
            .child(self.header_cell(t!("admin.games.col_status").to_string(), Some(90.0), cx))
            .child(self.header_cell(t!("admin.games.col_playtime").to_string(), Some(80.0), cx))
            .child(div().w(px(72.0)).flex_shrink_0());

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
