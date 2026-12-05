//! Wolf lifecycle, play-session reconciliation, selection and collection mutations.

use super::helpers::*;
use super::*;
use crate::data::{self, PlayStatus};
use gpui_kit::component::calendar::Date;
use rust_i18n::t;
use std::collections::{HashMap, HashSet};

impl LibraryView {
    pub(super) fn start_game(&mut self, id: String, cx: &mut Context<Self>) {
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
    pub(super) fn stop_game(&mut self, id: String, cx: &mut Context<Self>) {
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
    pub(super) fn reconnect_game(&mut self, id: String, cx: &mut Context<Self>) {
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
    pub(super) fn sync_wolf_status(&mut self, cx: &mut Context<Self>) {
        if self.syncing {
            self.sync_pending = true;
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
                if view.sync_pending {
                    view.sync_pending = false;
                    view.sync_wolf_status(cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn apply_reconcile(&mut self, reconcile: Reconcile, cx: &mut Context<Self>) {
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
    pub(super) fn load_history(&mut self, game_id: String, cx: &mut Context<Self>) {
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

    pub(super) fn select_game(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.as_deref() != Some(id) {
            self.detail_back.push(self.selected.clone());
            self.detail_forward.clear();
        }
        self.open_game_detail(id, window, cx);
    }

    pub(crate) fn can_go_back(&self) -> bool {
        !self.detail_back.is_empty()
    }

    pub(crate) fn can_go_forward(&self) -> bool {
        !self.detail_forward.is_empty()
    }

    pub(crate) fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(previous) = self.detail_back.pop() else {
            return;
        };
        self.detail_forward.push(self.selected.take());
        match previous {
            Some(id) => self.open_game_detail(&id, window, cx),
            None => {
                self.selected = None;
                self.detail_tab = 0;
                cx.notify();
            }
        }
    }

    pub(crate) fn go_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(next) = self.detail_forward.pop() else {
            return;
        };
        self.detail_back.push(self.selected.take());
        match next {
            Some(id) => self.open_game_detail(&id, window, cx),
            None => {
                self.selected = None;
                self.detail_tab = 0;
                cx.notify();
            }
        }
    }

    fn open_game_detail(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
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
    pub(super) fn handle_game_click(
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
    pub(super) fn flat_game_ids(&self, cx: &App) -> Vec<String> {
        self.list_layout(cx)
            .into_iter()
            .filter_map(|entry| match entry {
                ListEntry::Row(game) => Some(game.id),
                ListEntry::Header { .. } => None,
            })
            .collect()
    }

    /// Start selection mode with just this game selected (context menu).
    pub(super) fn select_only(&mut self, id: &str, cx: &mut Context<Self>) {
        self.selecting = true;
        self.selection.clear();
        self.selection.insert(id.to_string());
        self.selection_anchor = Some(id.to_string());
        cx.notify();
    }

    pub(super) fn toggle_selected(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.selection.remove(id) {
            self.selection.insert(id.to_string());
        }
        cx.notify();
    }

    pub(super) fn select_all_visible(&mut self, cx: &mut Context<Self>) {
        self.selection = self
            .visible_games(cx)
            .into_iter()
            .map(|game| game.id)
            .collect();
        self.selection_anchor = None;
        cx.notify();
    }

    pub(super) fn unselect_all(&mut self, cx: &mut Context<Self>) {
        self.selection.clear();
        self.selection_anchor = None;
        cx.notify();
    }

    pub(super) fn add_selected_to_collection(
        &mut self,
        collection_id: String,
        cx: &mut Context<Self>,
    ) {
        let ids: Vec<String> = self.selection.iter().cloned().collect();
        for id in ids {
            self.add_game_to_collection(id, collection_id.clone(), cx);
        }
        self.selection.clear();
        self.selecting = false;
        cx.notify();
    }

    pub(super) fn confirm_delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
    pub(super) fn add_game_to_collection(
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
    pub(super) fn remove_game_from_collection(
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
    pub(super) fn create_collection(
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
                        .map(|c| (c.id, c.name, c.sort, c.sort_by, c.nav_sort))
                })
                .await;
            let Some((id, name, sort, sort_by, nav_sort)) = created else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                data::GameLibrary::add_collection(
                    cx,
                    data::Collection {
                        id: id.clone(),
                        name,
                        sort,
                        sort_by,
                        nav_sort,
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
    pub(super) fn rename_collection(&mut self, id: String, name: String, cx: &mut Context<Self>) {
        data::GameLibrary::rename_collection(cx, &id, &name);
        let pool = cx.global::<crate::db::Database>().0.clone();
        cx.background_spawn(async move {
            let _ = crate::runtime::block_on(crate::db::rename_collection(&pool, &id, &name));
        })
        .detach();
        cx.notify();
    }

    /// Delete a collection and its memberships (memory + DB).
    pub(super) fn delete_collection(&mut self, id: String, cx: &mut Context<Self>) {
        data::GameLibrary::remove_collection(cx, &id);
        let pool = cx.global::<crate::db::Database>().0.clone();
        cx.background_spawn(async move {
            let _ = crate::runtime::block_on(crate::db::delete_collection(&pool, &id));
        })
        .detach();
        cx.notify();
    }

    /// Set the wall sort mode for one collection (memory + DB).
    pub(super) fn set_collection_sort(&mut self, id: String, sort: SortBy, cx: &mut Context<Self>) {
        data::GameLibrary::set_collection_sort(cx, &id, sort.id_part());
        let pool = cx.global::<crate::db::Database>().0.clone();
        let sort_by = sort.id_part().to_string();
        cx.background_spawn(async move {
            let _ = crate::runtime::block_on(crate::db::set_collection_sort(&pool, &id, &sort_by));
        })
        .detach();
        cx.notify();
    }

    /// Move a collection to the dragged position and persist the new order.
    pub(super) fn reorder_collection(
        &mut self,
        dragged: String,
        target: String,
        cx: &mut Context<Self>,
    ) {
        data::GameLibrary::reorder_collection(cx, &dragged, &target);
        let ids: Vec<String> = cx
            .global::<data::GameLibrary>()
            .collections
            .iter()
            .map(|c| c.id.clone())
            .collect();
        let pool = cx.global::<crate::db::Database>().0.clone();
        cx.background_spawn(async move {
            let _ = crate::runtime::block_on(crate::db::reorder_collections(&pool, &ids));
        })
        .detach();
        cx.notify();
    }

    /// Reorder collections in the nav only (the wall keeps its own order).
    pub(super) fn reorder_nav_collection(
        &mut self,
        dragged: String,
        target: String,
        after: bool,
        cx: &mut Context<Self>,
    ) {
        if dragged == target || self.nav_drag_hover.as_ref() == Some(&(target.clone(), after)) {
            return;
        }
        let mut ids: Vec<String> = {
            let store = cx.global::<data::GameLibrary>();
            let mut collections: Vec<&data::Collection> = store.collections.iter().collect();
            collections.sort_by_key(|c| (c.nav_sort, c.name.clone()));
            collections.iter().map(|c| c.id.clone()).collect()
        };
        if !move_in_order(&mut ids, &dragged, &target, after) {
            return;
        }
        data::GameLibrary::apply_nav_collection_order(cx, &ids);
        let pool = cx.global::<crate::db::Database>().0.clone();
        cx.background_spawn(async move {
            let _ = crate::runtime::block_on(crate::db::reorder_nav_collections(&pool, &ids));
        })
        .detach();
        cx.notify();
    }

    /// Show where a dragged nav collection would land, but only when that
    /// drop would actually change the order.
    pub(super) fn set_nav_drag_hover(
        &mut self,
        dragged: String,
        target: String,
        after: bool,
        cx: &mut Context<Self>,
    ) {
        let mut ids: Vec<String> = {
            let store = cx.global::<data::GameLibrary>();
            let mut collections: Vec<&data::Collection> = store.collections.iter().collect();
            collections.sort_by_key(|c| (c.nav_sort, c.name.clone()));
            collections.iter().map(|c| c.id.clone()).collect()
        };
        let original = ids.clone();
        if !move_in_order(&mut ids, &dragged, &target, after) || ids == original {
            if self.nav_drag_hover.take().is_some() {
                cx.notify();
            }
            return;
        }
        if self.nav_drag_hover.as_ref() == Some(&(target.clone(), after)) {
            return;
        }
        self.nav_drag_hover = Some((target, after));
        cx.notify();
    }

    /// Commit the drop using the recorded insertion half, then clear it.
    pub(super) fn commit_nav_drag(&mut self, dragged: String, cx: &mut Context<Self>) {
        let Some((target, after)) = self.nav_drag_hover.clone() else {
            return;
        };
        self.nav_drag_hover = None;
        self.reorder_nav_collection(dragged, target, after, cx);
        cx.notify();
    }

    pub(super) fn clear_nav_drag_hover(&mut self, cx: &mut Context<Self>) {
        if self.nav_drag_hover.take().is_some() {
            cx.notify();
        }
    }

    /// Drop handler for a dragged collection: reorders in the working list
    /// while sort mode is active, otherwise persists immediately.
    pub(super) fn drop_collection(
        &mut self,
        dragged: String,
        target: String,
        cx: &mut Context<Self>,
    ) {
        if self.collection_sort_mode {
            self.move_collection_in_sort_mode(&dragged, &target, cx);
        } else {
            self.reorder_collection(dragged, target, cx);
        }
        self.collection_sort_dragging = None;
        self.collection_sort_hover = None;
        cx.notify();
    }

    /// Enter the dedicated collection reorder mode.
    pub(super) fn start_collection_sort_mode(&mut self, cx: &mut Context<Self>) {
        let mut entries: Vec<(i64, usize, String)> = {
            let store = cx.global::<data::GameLibrary>();
            store
                .collections
                .iter()
                .enumerate()
                .map(|(ix, col)| (col.sort, ix, col.id.clone()))
                .collect()
        };
        entries.push((self.wall_all_position, usize::MAX, "__all__".to_string()));
        entries.sort_by_key(|(position, order, _)| (*position, *order));
        self.collection_sort_order = entries.into_iter().map(|(_, _, id)| id).collect();
        self.collection_sort_dragging = None;
        self.collection_sort_hover = None;
        self.collection_sort_mode = true;
        cx.notify();
    }

    /// Reorder the working list while in collection sort mode (not persisted
    /// until Done is pressed).
    pub(super) fn move_collection_in_sort_mode(
        &mut self,
        dragged: &str,
        target: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(from) = self
            .collection_sort_order
            .iter()
            .position(|id| id == dragged)
        else {
            return;
        };
        let Some(to) = self
            .collection_sort_order
            .iter()
            .position(|id| id == target)
        else {
            return;
        };
        if from == to {
            return;
        }
        let item = self.collection_sort_order.remove(from);
        self.collection_sort_order
            .insert(to.min(self.collection_sort_order.len()), item);
        cx.notify();
    }

    /// Live reorder: insert the dragged collection before/after the hovered
    /// row based on which half of the row the pointer is over.
    pub(super) fn live_reorder_collection(
        &mut self,
        dragged: &str,
        target: &str,
        after: bool,
        cx: &mut Context<Self>,
    ) {
        if dragged == target
            || self.collection_sort_hover.as_ref() == Some(&(target.to_string(), after))
        {
            return;
        }
        let Some(from) = self
            .collection_sort_order
            .iter()
            .position(|id| id == dragged)
        else {
            return;
        };
        let item = self.collection_sort_order.remove(from);
        let Some(target_ix) = self
            .collection_sort_order
            .iter()
            .position(|id| id == target)
        else {
            self.collection_sort_order.insert(from, item);
            return;
        };
        let insert_at = (target_ix + usize::from(after)).min(self.collection_sort_order.len());
        let changed = insert_at != from;
        self.collection_sort_order.insert(insert_at, item);
        self.collection_sort_hover = Some((target.to_string(), after));
        if changed {
            cx.notify();
        }
    }

    /// End a sort-mode drag; the live hover pass already placed the item.
    pub(super) fn end_collection_drag(&mut self, cx: &mut Context<Self>) {
        self.collection_sort_dragging = None;
        self.collection_sort_hover = None;
        cx.notify();
    }

    /// Persist the working collection order and leave sort mode.
    pub(super) fn finish_collection_sort_mode(&mut self, cx: &mut Context<Self>) {
        let order = self.collection_sort_order.clone();
        let mut positions: Vec<(String, i64)> = Vec::new();
        let mut all_position = self.wall_all_position;
        for (ix, id) in order.iter().enumerate() {
            if id == "__all__" {
                all_position = ix as i64;
            } else {
                positions.push((id.clone(), ix as i64));
            }
        }
        self.wall_all_position = all_position;
        let mut settings = crate::settings::Settings::load();
        settings.wall_all_position = all_position;
        settings.save();
        data::GameLibrary::apply_wall_order(cx, &positions);
        let pool = cx.global::<crate::db::Database>().0.clone();
        cx.background_spawn(async move {
            let _ = crate::runtime::block_on(crate::db::reorder_collection_positions(
                &pool, &positions,
            ));
        })
        .detach();
        self.collection_sort_mode = false;
        self.collection_sort_order.clear();
        self.collection_sort_dragging = None;
        self.collection_sort_hover = None;
        cx.notify();
    }

    /// Leave sort mode without saving.
    pub(crate) fn cancel_collection_sort_mode(&mut self, cx: &mut Context<Self>) {
        self.collection_sort_mode = false;
        self.collection_sort_order.clear();
        self.collection_sort_dragging = None;
        self.collection_sort_hover = None;
        cx.notify();
    }
}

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

/// Move `dragged` next to `target` in a nav order; `after` selects the far side.
fn move_in_order(ids: &mut Vec<String>, dragged: &str, target: &str, after: bool) -> bool {
    if dragged == target {
        return false;
    }
    let Some(from) = ids.iter().position(|id| id == dragged) else {
        return false;
    };
    ids.remove(from);
    let Some(to) = ids.iter().position(|id| id == target) else {
        ids.insert(from, dragged.to_string());
        return false;
    };
    let insert_at = (to + usize::from(after)).min(ids.len());
    ids.insert(insert_at, dragged.to_string());
    true
}

#[cfg(test)]
mod tests {
    use super::move_in_order;

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn moves_down_after_and_before() {
        let mut order = ids(&["a", "b", "c", "d"]);
        assert!(move_in_order(&mut order, "a", "c", true));
        assert_eq!(order, ids(&["b", "c", "a", "d"]));

        let mut order = ids(&["a", "b", "c", "d"]);
        assert!(move_in_order(&mut order, "a", "c", false));
        assert_eq!(order, ids(&["b", "a", "c", "d"]));
    }

    #[test]
    fn adjacent_no_op_sides_are_unchanged() {
        // First item over the second's upper half.
        let mut order = ids(&["a", "b", "c"]);
        let original = order.clone();
        assert!(move_in_order(&mut order, "a", "b", false));
        assert_eq!(order, original);

        // Last item over the second-last's lower half.
        let mut order = ids(&["a", "b", "c", "d"]);
        let original = order.clone();
        assert!(move_in_order(&mut order, "d", "c", true));
        assert_eq!(order, original);
    }

    #[test]
    fn moves_up_after_and_before() {
        let mut order = ids(&["a", "b", "c", "d"]);
        assert!(move_in_order(&mut order, "d", "b", true));
        assert_eq!(order, ids(&["a", "b", "d", "c"]));

        let mut order = ids(&["a", "b", "c", "d"]);
        assert!(move_in_order(&mut order, "d", "b", false));
        assert_eq!(order, ids(&["a", "d", "b", "c"]));
    }
}
