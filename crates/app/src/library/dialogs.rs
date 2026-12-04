//! Properties dialog, collection prompts, and context menus.

use super::*;
use crate::app::menu_item;
use crate::data::{self, Game};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme,
    button::Button,
    calendar::Date,
    date_picker::{DatePicker, DatePickerState},
    dialog::{DialogAction, DialogClose, DialogFooter},
    group_box::GroupBox,
    h_flex,
    input::{Input, InputState, Textarea, TextareaState},
    menu::{PopupMenu, PopupMenuItem},
    popover::Popover,
    switch::Switch,
    v_flex,
};
use rust_i18n::t;

impl LibraryView {
    pub(super) fn pick_path_into(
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
    pub(super) fn clickable_path(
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
    pub(super) fn pick_exe_into(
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
    pub(super) fn prompt_properties(
        &mut self,
        game_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        let debug_log = std::rc::Rc::new(std::cell::Cell::new(game.debug_log));
        let proton_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(game.proton_version.clone())
                .placeholder(t!("properties.proton_placeholder"))
        });
        let proton_versions = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let proton_loaded = std::rc::Rc::new(std::cell::Cell::new(false));
        let versions_for_fetch = proton_versions.clone();
        let loaded_for_fetch = proton_loaded.clone();
        let fetch_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let fetched = cx
                .background_spawn(async {
                    crate::runtime::block_on(crate::proton::ge_proton_versions())
                })
                .await;
            loaded_for_fetch.set(true);
            versions_for_fetch.borrow_mut().extend(fetched);
            let _ = cx.update_window(fetch_handle, |_, _, cx| {
                let _ = this.update(cx, |_, cx| cx.notify());
            });
        })
        .detach();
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
            let debug_ok = debug_log.clone();
            let proton_ok = proton_input.clone();
            let proton_menu_id = format!("proton-menu-{gid}");
            let proton_btn_id = format!("proton-menu-btn-{gid}");
            let proton_gid = gid.clone();
            let proton_menu = Popover::new(SharedString::from(proton_menu_id))
                .trigger(
                    Button::new(SharedString::from(proton_btn_id))
                        .ghost()
                        .icon(IconName::ChevronDown)
                        .tooltip(t!("properties.proton_select").to_string()),
                )
                .content({
                    let input = proton_input.clone();
                    let versions = proton_versions.clone();
                    let loaded = proton_loaded.clone();
                    move |_, _, cx| {
                        let popover = cx.entity();
                        let mut menu = v_flex()
                            .min_w(px(220.0))
                            .max_h(px(300.0))
                            .gap_1()
                            .overflow_y_scrollbar();
                        let latest_input = input.clone();
                        let latest_popover = popover.clone();
                        menu = menu.child(menu_item(
                            SharedString::from(format!("proton-latest-{proton_gid}")),
                            t!("properties.proton_latest"),
                            cx,
                            move |window, cx| {
                                latest_input
                                    .update(cx, |s, cx| s.set_value("GE-Proton", window, cx));
                                latest_popover.update(cx, |state, cx| state.dismiss(window, cx));
                            },
                        ));
                        let umu_input = input.clone();
                        let umu_popover = popover.clone();
                        menu = menu.child(menu_item(
                            SharedString::from(format!("proton-umu-{proton_gid}")),
                            t!("properties.proton_umu"),
                            cx,
                            move |window, cx| {
                                umu_input.update(cx, |s, cx| s.set_value("UMU-Proton", window, cx));
                                umu_popover.update(cx, |state, cx| state.dismiss(window, cx));
                            },
                        ));
                        let list = versions.borrow().clone();
                        if list.is_empty() {
                            menu = menu.child(div().px_2().py_1().text_xs().opacity(0.6).child(
                                if loaded.get() {
                                    t!("properties.proton_unavailable")
                                } else {
                                    t!("properties.proton_loading")
                                },
                            ));
                        } else {
                            for version in list {
                                let input = input.clone();
                                let popover = popover.clone();
                                let value = version.clone();
                                menu = menu.child(menu_item(
                                    SharedString::from(format!("proton-{version}")),
                                    version,
                                    cx,
                                    move |window, cx| {
                                        input.update(cx, |s, cx| {
                                            s.set_value(value.clone(), window, cx)
                                        });
                                        popover.update(cx, |state, cx| state.dismiss(window, cx));
                                    },
                                ));
                            }
                        }
                        menu
                    }
                });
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
                                    ))
                                    .child(field(
                                        t!("properties.proton_version").to_string(),
                                        h_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .child(Input::new(&proton_input)),
                                            )
                                            .child(proton_menu)
                                            .into_any_element(),
                                    ))
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_3()
                                            .child(
                                                div()
                                                    .w(px(110.0))
                                                    .flex_shrink_0()
                                                    .text_sm()
                                                    .text_color(muted)
                                                    .child(t!("properties.debug_log")),
                                            )
                                            .child(
                                                h_flex()
                                                    .flex_1()
                                                    .items_center()
                                                    .gap_3()
                                                    .child(
                                                        Switch::new("debug-log")
                                                            .checked(debug_log.get())
                                                            .on_change({
                                                                let state = debug_log.clone();
                                                                move |checked: &bool, _, cx| {
                                                                    state.set(*checked);
                                                                    cx.refresh_windows();
                                                                }
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(muted)
                                                            .child(t!("properties.debug_log_desc")),
                                                    ),
                                            ),
                                    ),
                            ),
                        ),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            DialogClose::new().trigger(|button| button.label(t!("common.cancel"))),
                        )
                        .child(
                            DialogAction::new().child(
                                Button::new("properties-save")
                                    .primary()
                                    .label(t!("common.save")),
                            ),
                        ),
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
                    game.proton_version = proton_ok.read(cx).value().trim().to_string();
                    game.debug_log = debug_ok.get();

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
    pub(super) fn game_menu(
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
        menu = menu.submenu(
            t!("collection.add"),
            window,
            cx,
            move |menu, _window, _cx| {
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
                menu.item(PopupMenuItem::new(t!("collection.new_ellipsis")).on_click(
                    move |_, window, cx| {
                        if let Some(view) = this_new.upgrade() {
                            let gid = gid_new.clone();
                            view.update(cx, |v, cx| v.prompt_new_collection(Some(gid), window, cx));
                        }
                    },
                ))
            },
        );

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
    pub(super) fn prompt_new_collection(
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
                .footer(
                    DialogFooter::new()
                        .child(
                            DialogClose::new().trigger(|button| button.label(t!("common.cancel"))),
                        )
                        .child(
                            DialogAction::new().child(
                                Button::new("collection-create-save")
                                    .primary()
                                    .label(t!("common.create")),
                            ),
                        ),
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
    pub(super) fn prompt_rename_collection(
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
                .footer(
                    DialogFooter::new()
                        .child(
                            DialogClose::new().trigger(|button| button.label(t!("common.cancel"))),
                        )
                        .child(
                            DialogAction::new().child(
                                Button::new("collection-rename-save")
                                    .primary()
                                    .label(t!("common.rename")),
                            ),
                        ),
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
}
