//! Game library management table.

use std::collections::HashSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, IndexPath, StyledExt, WindowExt as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    h_flex,
    menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem},
    select::{Select, SelectState},
    v_flex,
};
use gpui_kit::{prelude::FluentBuilder as _, *};
use rust_i18n::t;
use wolfshelf_core::admin_store::AdminLibrary;
use wolfshelf_core::data::{self, Game};
use wolfshelf_ui::empty_state;

pub struct GamesView {
    selected: HashSet<String>,
    proton_choice: Entity<SelectState<Vec<String>>>,
    scroll: ScrollHandle,
}

impl GamesView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let proton_choice = cx.new(|cx| {
            SelectState::new(
                vec!["UMU-Proton".to_string(), "GE-Proton".to_string()],
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        Self {
            selected: HashSet::new(),
            proton_choice,
            scroll: ScrollHandle::new(),
        }
    }

    fn games(&self, cx: &App) -> Vec<Game> {
        let mut games = cx.global::<data::GameLibrary>().games.clone();
        games.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        games
    }

    fn toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.selected.remove(id) {
            self.selected.insert(id.to_string());
        }
        cx.notify();
    }

    fn set_all(
        &mut self,
        ids: impl IntoIterator<Item = String>,
        selected: bool,
        cx: &mut Context<Self>,
    ) {
        if selected {
            self.selected.extend(ids);
        } else {
            self.selected.clear();
        }
        cx.notify();
    }

    fn delete(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        for id in &ids {
            data::GameLibrary::remove(cx, id);
            AdminLibrary::remove(id);
            self.selected.remove(id);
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
            cell = cell.w(wolfshelf_ui::scale::scaled(width)).flex_shrink_0();
        } else {
            cell = cell.flex_1().min_w_0();
        }
        cell
    }

    fn targets(&self, single: &str) -> Vec<String> {
        if self.selected.contains(single) {
            self.selected.iter().cloned().collect()
        } else {
            vec![single.to_string()]
        }
    }

    /// Shared menu used by the row's context menu and the "⋯" button.
    fn game_menu(
        menu: PopupMenu,
        _window: &mut Window,
        _cx: &mut Context<PopupMenu>,
        id: String,
        weak: WeakEntity<Self>,
    ) -> PopupMenu {
        let edit_weak = weak.clone();
        let id_edit = id.clone();
        let menu = menu.item(PopupMenuItem::new(t!("admin.games.edit")).on_click(
            move |_, window, cx| {
                if let Some(view) = edit_weak.upgrade() {
                    let id = id_edit.clone();
                    view.update(cx, |view, cx| {
                        view.selected.clear();
                        view.selected.insert(id.clone());
                        cx.notify();
                    });
                    super::manage::properties::prompt_properties(id, window, cx);
                }
            },
        ));

        let refresh_weak = weak.clone();
        let id_refresh = id.clone();
        let menu = menu.item(PopupMenuItem::new(t!("admin.games.refresh")).on_click(
            move |_, window, cx| {
                if let Some(view) = refresh_weak.upgrade() {
                    view.update(cx, |view, cx| {
                        let ids = view.targets(&id_refresh);
                        view.refresh(ids, window, cx);
                    });
                }
            },
        ));

        let delete_weak = weak;
        let id_delete = id;
        menu.separator()
            .item(
                PopupMenuItem::new(t!("admin.games.delete")).on_click(move |_, _, cx| {
                    if let Some(view) = delete_weak.upgrade() {
                        view.update(cx, |view, cx| {
                            let ids = view.targets(&id_delete);
                            view.delete(ids, cx);
                        });
                    }
                }),
            )
    }

    /// Add one game: pick its executable, detect the name/id from the folder
    /// path (vnite-style), confirm them in a dialog, then scrape.
    fn add_single(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t!("add.pick_exe").into()),
        });
        let handle = window.window_handle();
        cx.spawn(async move |_this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(exe) = paths.first().cloned() else {
                return;
            };
            let dir_path = exe
                .parent()
                .map(|dir| dir.to_string_lossy().to_string())
                .unwrap_or_default();
            let exe_path = exe
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            let exe_stem = exe
                .file_stem()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            if exe_stem.is_empty() || dir_path.is_empty() {
                return;
            }
            // Mirror vnite: the folder (walking out of bin/x64) names the
            // game, and a store id anywhere in the path resolves directly.
            let root = wolfshelf_core::exe::infer_root_path(std::path::Path::new(&dir_path));
            let folder = root
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| exe_stem.clone());
            let name = wolfshelf_core::exe::normalize_folder_name(&folder);
            let id = wolfshelf_core::scraper::dlsite::extract_ids(&exe.to_string_lossy())
                .into_iter()
                .next()
                .unwrap_or_default();
            let settings = wolfshelf_core::settings::AdminSettings::load();
            let default_source = if settings.default_source.trim().is_empty() {
                "DLsite".to_string()
            } else {
                settings.default_source.clone()
            };
            let draft = crate::manage::add_game::Draft {
                name: name.clone(),
                id,
                dir_path: dir_path.clone(),
                exe_path: exe_path.clone(),
            };
            let _ = cx.update_window(handle, move |_, window, cx| {
                crate::manage::add_game::open(draft, &default_source, window, cx, {
                    let dir_path = dir_path.clone();
                    let exe_path = exe_path.clone();
                    move |confirmed, window, cx| {
                        add_picked_game(confirmed, dir_path.clone(), exe_path.clone(), window, cx)
                    }
                });
            });
        })
        .detach();
    }

    /// Re-scrape metadata for one or more games, persisting to the TOML.
    fn refresh(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        let games: Vec<Game> = {
            let store = cx.global::<data::GameLibrary>();
            ids.iter()
                .filter_map(|id| store.games.iter().find(|g| &g.id == id).cloned())
                .collect()
        };
        if games.is_empty() {
            return;
        }
        let total = games.len();
        window.push_notification(t!("admin.games.refreshing", count = total).to_string(), cx);
        let handle = window.window_handle();
        cx.spawn(async move |_, cx| {
            let (updated, failed) = cx
                .background_spawn(async move {
                    wolfshelf_core::runtime::block_on(async {
                        let mut updated = Vec::new();
                        let mut failed = 0usize;
                        for game in games {
                            match wolfshelf_core::ops::refresh_metadata(&game).await {
                                Ok(game) => updated.push(game),
                                Err(err) => {
                                    failed += 1;
                                    log::warn!("refresh {} failed: {err}", game.id);
                                }
                            }
                        }
                        (updated, failed)
                    })
                })
                .await;
            let count = updated.len();
            let _ = cx.update_window(handle, move |_, window, cx| {
                if !updated.is_empty() {
                    AdminLibrary::upsert_many(&updated);
                    for game in updated {
                        data::GameLibrary::replace(cx, game);
                    }
                }
                if count == 0 {
                    window.push_notification(
                        t!(
                            "admin.games.refresh_all_failed",
                            count = failed,
                            total = total
                        )
                        .to_string(),
                        cx,
                    );
                } else {
                    window.push_notification(
                        t!("admin.games.refreshed", count = count, failed = failed).to_string(),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    /// Apply the selected Proton version to every selected game.
    fn apply_proton(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            return;
        }
        let proton = self
            .proton_choice
            .read(cx)
            .selected_value()
            .cloned()
            .unwrap_or_else(|| "UMU-Proton".to_string());
        let mut changed = Vec::new();
        for game in cx.global_mut::<data::GameLibrary>().games.iter_mut() {
            if self.selected.contains(&game.id) {
                game.proton_version = proton.clone();
                changed.push(game.clone());
            }
        }
        AdminLibrary::upsert_many(&changed);
        cx.refresh_windows();
        cx.notify();
    }

    fn cover(&self, game: &Game, _cx: &App) -> AnyElement {
        let initials: String = game
            .title
            .split_whitespace()
            .take(2)
            .filter_map(|word| word.chars().next())
            .collect();
        match wolfshelf_core::images::cover_path_for(game) {
            Some(path) => img(path)
                .w(wolfshelf_ui::scale::scaled(28.0))
                .h(wolfshelf_ui::scale::scaled(40.0))
                .flex_shrink_0()
                .rounded(wolfshelf_ui::scale::scaled(4.0))
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => div()
                .w(wolfshelf_ui::scale::scaled(28.0))
                .h(wolfshelf_ui::scale::scaled(40.0))
                .flex_shrink_0()
                .rounded(wolfshelf_ui::scale::scaled(4.0))
                .bg(game.poster)
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_bold()
                .text_color(hsla(0.0, 0.0, 1.0, 0.75))
                .child(initials)
                .into_any_element(),
        }
    }

    fn row(&self, game: &Game, cx: &mut Context<Self>) -> AnyElement {
        let is_selected = self.selected.contains(&game.id);
        let weak = cx.entity().downgrade();
        let id_menu = game.id.clone();
        let id_context = game.id.clone();
        let context_weak = cx.entity().downgrade();
        let id_toggle = game.id.clone();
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
            .rounded(wolfshelf_ui::scale::scaled(6.0))
            .cursor_pointer()
            .when(is_selected, |s| s.bg(cx.theme().secondary))
            .hover(|s| s.bg(cx.theme().secondary_hover))
            .child(
                Checkbox::new(SharedString::from(format!("admin-check-{}", game.id)))
                    .checked(is_selected)
                    .on_change(cx.listener(move |this, _: &bool, _, cx| {
                        this.toggle(&id_toggle, cx);
                    })),
            )
            .child(self.cover(game, cx))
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
                            .w(wolfshelf_ui::scale::scaled(96.0))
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
        let selected_count = self.selected.len();
        let all_selected = count > 0 && games.iter().all(|g| self.selected.contains(&g.id));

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

        let all_ids: Vec<String> = games.iter().map(|g| g.id.clone()).collect();
        let header = h_flex()
            .w_full()
            .items_center()
            .gap_3()
            .px_3()
            .pb_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                Checkbox::new("admin-check-all")
                    .checked(all_selected)
                    .on_change(cx.listener(move |this, checked: &bool, _, cx| {
                        this.set_all(all_ids.clone(), *checked, cx);
                    })),
            )
            .child(div().w(wolfshelf_ui::scale::scaled(28.0)).flex_shrink_0())
            .child(self.header_cell(t!("admin.games.col_name").to_string(), None, cx))
            .child(self.header_cell(t!("admin.games.col_dir").to_string(), None, cx))
            .child(self.header_cell(t!("admin.games.col_proton").to_string(), Some(96.0), cx))
            .child(div().w(wolfshelf_ui::scale::scaled(36.0)).flex_shrink_0());

        let refresh_ids = self.selected.iter().cloned().collect::<Vec<_>>();
        let delete_ids = refresh_ids.clone();
        let bulk_actions = (selected_count > 0).then(|| {
            h_flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(t!("admin.games.selected", count = selected_count).to_string()),
                )
                .child(
                    Button::new("admin-bulk-refresh")
                        .ghost()
                        .label(t!("admin.games.refresh"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.refresh(refresh_ids.clone(), window, cx);
                        })),
                )
                .child(
                    div().w(wolfshelf_ui::scale::scaled(140.0)).child(
                        Select::new(&self.proton_choice)
                            .placeholder(t!("admin.games.proton_placeholder").to_string()),
                    ),
                )
                .child(
                    Button::new("admin-bulk-proton")
                        .ghost()
                        .label(t!("admin.games.apply_proton"))
                        .on_click(cx.listener(|this, _, _, cx| this.apply_proton(cx))),
                )
                .child(
                    Button::new("admin-bulk-delete")
                        .danger()
                        .label(t!("admin.games.delete"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.delete(delete_ids.clone(), cx);
                        })),
                )
        });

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
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_xl()
                                    .font_bold()
                                    .child(t!("admin.games.title")),
                            )
                            .child(wolfshelf_ui::count_label(count, cx))
                            .children(bulk_actions),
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
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_single(window, cx)
                                    })),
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

/// Add the game confirmed in the add dialog, scraping with its source.
fn add_picked_game(
    confirmed: crate::manage::add_game::Confirmed,
    dir_path: String,
    exe_path: String,
    window: &mut Window,
    cx: &mut App,
) {
    let id = confirmed.id.trim().to_uppercase();
    // A real store id becomes the record id (so refresh/scrape keep working);
    // otherwise the entry is local to the folder.
    let game_id = if id.is_empty() {
        format!("local:{dir_path}")
    } else {
        id.clone()
    };
    let query = if id.is_empty() {
        confirmed.name.clone()
    } else {
        id
    };
    let settings = wolfshelf_core::settings::AdminSettings::load();
    let token = Some(settings.bangumi_token.clone()).filter(|t| !t.is_empty());
    let locale = crate::scraper::dlsite::Locale::from_language(&settings.scraper_language);
    let source = confirmed.source;
    let name = confirmed.name;
    log::info!("adding game {name} from {exe_path} in {dir_path} ({source}, query {query})");
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let outcome = cx
            .background_spawn(async move {
                crate::runtime::block_on(crate::manage::game_from_folder(
                    &source, &query, &name, game_id, dir_path, exe_path, token, locale,
                ))
            })
            .await;
        let _ = cx.update_window(handle, move |_, window, cx| match outcome {
            Ok(game) => {
                let name = game.title.clone();
                wolfshelf_core::admin_store::AdminLibrary::upsert(&game);
                if data::GameLibrary::add(cx, game) {
                    window.push_notification(t!("notification.added", name = name).to_string(), cx);
                } else {
                    window.push_notification(
                        t!("notification.already_added", name = name).to_string(),
                        cx,
                    );
                }
            }
            Err(err) => {
                log::error!("failed to add game: {err}");
                window.push_notification(err, cx);
            }
        });
    })
    .detach();
}
