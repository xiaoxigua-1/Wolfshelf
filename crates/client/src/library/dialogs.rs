//! Per-game context menu and collection prompts for the browse app.

use super::*;
use crate::data::Game;
use gpui_kit::component::{
    input::{Input, InputState},
    menu::{PopupMenu, PopupMenuItem},
};
use rust_i18n::t;

impl LibraryView {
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

        // Enter batch selection with just this game selected.
        let this_select = this.clone();
        let gid_select = game_id.clone();
        menu.item(
            PopupMenuItem::new(t!("selection.select")).on_click(move |_, _, cx| {
                if let Some(view) = this_select.upgrade() {
                    view.update(cx, |v, cx| v.select_only(&gid_select, cx));
                }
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
                .width(crate::ui::scaled(360.0))
                .child(Input::new(&input_for_build))
                .footer(dialog_footer("collection-create-save", t!("common.create")))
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
                .width(crate::ui::scaled(360.0))
                .child(Input::new(&input_for_build))
                .footer(dialog_footer("collection-rename-save", t!("common.rename")))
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
