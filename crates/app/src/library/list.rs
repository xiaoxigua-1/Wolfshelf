//! Library list, showcase poster wall, selection bar, and drag & drop.

use super::*;
use crate::app::menu_item;
use crate::data::{self, Game, PlayStatus};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Icon, StyledExt, button::Button, checkbox::Checkbox, h_flex, input::Input,
    menu::PopupMenuItem, popover::Popover, tooltip::Tooltip, v_flex,
};
use rust_i18n::t;

impl LibraryView {
    pub(super) fn section_header(
        &self,
        label: impl Into<SharedString>,
        count: usize,
        cx: &App,
    ) -> Div {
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

    /// Capitalize only the first character, leaving the rest untouched.
    fn capitalize_first(value: &str) -> String {
        let mut chars = value.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        }
    }

    /// Fixed poster width range so the wall looks the same at 1080p, 2K and
    /// 4K; rows wrap automatically when there is not enough horizontal space.
    fn wall_metrics(window: &Window) -> (f32, f32) {
        let width = (window.viewport_size().width.as_f32() / 9.5).clamp(160.0, 210.0);
        let gap = (width * 0.12).clamp(16.0, 24.0);
        (width, gap)
    }

    pub(super) fn poster(
        &self,
        game: &Game,
        width: f32,
        scope: &str,
        cx: &mut Context<Self>,
    ) -> Div {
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
        let group_name = SharedString::from(format!("poster-{scope}-{id}"));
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
        v_flex().gap_1().w(px(width)).flex_shrink_0().child(
            div()
                .id(SharedString::from(format!("poster-{scope}-{id}")))
                .group(group_name.clone())
                .w_full()
                .aspect_ratio(2.0 / 3.0)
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
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .w_full()
                        .h(px(64.0))
                        .px_2()
                        .pb_2()
                        .flex()
                        .items_end()
                        .bg(linear_gradient(
                            180.0,
                            linear_color_stop(hsla(0.0, 0.0, 0.0, 0.0), 0.0),
                            linear_color_stop(hsla(0.0, 0.0, 0.0, 0.85), 1.0),
                        ))
                        .opacity(0.0)
                        .group_hover(group_name.clone(), |s| s.opacity(1.0))
                        .child(
                            div()
                                .text_xs()
                                .font_medium()
                                .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                                .truncate()
                                .child(game.title.clone()),
                        ),
                )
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
                                    .id(SharedString::from(format!("play-{scope}-{play_id}")))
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
    }

    pub(super) fn render_selection_bar(&self, cx: &mut Context<Self>) -> Div {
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

    /// Wall section header: collapse toggle, optional per-collection sort menu
    /// and drag handle for reordering collections.
    fn wall_section_header(
        &self,
        key: &str,
        label: String,
        count: usize,
        collapsible: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let collapsed = self.wall_collapsed.contains(key);
        let collection_id = key
            .strip_prefix("col:")
            .filter(|id| *id != "__all__")
            .map(str::to_string);

        let key_for_toggle = key.to_string();
        let lead = h_flex()
            .id(SharedString::from(format!("wall-lead-{key}")))
            .items_center()
            .gap_3()
            .child(
                div()
                    .text_base()
                    .font_semibold()
                    .child(Self::capitalize_first(&label)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{count}")),
            );

        let toggle = collapsible.then(|| {
            div()
                .id(SharedString::from(format!("wall-toggle-{key}")))
                .flex_shrink_0()
                .h(px(24.0))
                .px_2()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .cursor_pointer()
                .hover(|s| s.bg(cx.theme().secondary))
                .child(
                    Icon::new(if collapsed {
                        IconName::ChevronRight
                    } else {
                        IconName::ChevronDown
                    })
                    .size(px(16.0))
                    .text_color(cx.theme().muted_foreground),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_wall_group(key_for_toggle.clone(), cx)
                }))
        });

        let header = h_flex()
            .id(SharedString::from(format!("wall-head-{key}")))
            .items_center()
            .gap_3()
            .px_1()
            .child(lead);

        let all_games = key == "col:__all__";
        if collection_id.is_none() && !all_games {
            let header = header.child(div().flex_1());
            return match toggle {
                Some(toggle) => header.child(toggle).into_any_element(),
                None => header.into_any_element(),
            };
        }

        let sort = match &collection_id {
            Some(cid) => cx
                .global::<data::GameLibrary>()
                .collections
                .iter()
                .find(|c| &c.id == cid)
                .map(|c| SortBy::from_id(&c.sort_by))
                .unwrap_or(SortBy::Name),
            None => self.all_games_sort,
        };
        let weak_sort = cx.entity().downgrade();
        let sort_target = collection_id.clone();
        let sort_key = sort_target.clone().unwrap_or_else(|| "__all__".to_string());
        let sort_menu = Popover::new(SharedString::from(format!("wall-sort-{sort_key}")))
            .trigger(
                Button::new(SharedString::from(format!("wall-sort-btn-{sort_key}")))
                    .ghost()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .label(t!("sort.current", sort = sort.label()).to_uppercase())
                    .tooltip(t!("sort.tooltip", sort = sort.label()).to_string()),
            )
            .content(move |_, _, cx| {
                let popover = cx.entity();
                let mut menu = v_flex().min_w(px(170.0)).gap_1();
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
                    let lib = weak_sort.clone();
                    let target = sort_target.clone();
                    let popover = popover.clone();
                    let item_key = sort_target.clone().unwrap_or_else(|| "__all__".to_string());
                    menu = menu.child(menu_item(
                        SharedString::from(format!("wall-sort-{item_key}-{}", by.id_part())),
                        by.label(),
                        cx,
                        move |window, cx| {
                            if let Some(lib) = lib.upgrade() {
                                lib.update(cx, |l, cx| match target.clone() {
                                    Some(cid) => l.set_collection_sort(cid, by, cx),
                                    None => l.set_all_games_sort(by, cx),
                                });
                            }
                            popover.update(cx, |state, cx| state.dismiss(window, cx));
                        },
                    ));
                }
                menu
            });

        let header = header.child(sort_menu);
        let drag_target = collection_id
            .clone()
            .or_else(|| all_games.then(|| "__all__".to_string()));
        let header = if let Some(target) = drag_target {
            // Remaining space doubles as the drag affordance: hovering the zone
            // reveals a hamburger, and the whole header is draggable.
            let drag_group = SharedString::from(format!("wall-drag-{key}"));
            let drag_hint = div()
                .id(SharedString::from(format!("wall-drag-hint-{key}")))
                .group(drag_group.clone())
                .flex_1()
                .relative()
                .h(px(24.0))
                .px_2()
                .rounded(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(cx.theme().secondary))
                .tooltip(|window, cx| {
                    Tooltip::new(t!("collection.drag_hint").to_string()).build(window, cx)
                })
                .on_click(cx.listener(|this, _, _, cx| this.start_collection_sort_mode(cx)))
                .child(
                    div()
                        .w_full()
                        .h(px(1.0))
                        .rounded_full()
                        .bg(cx.theme().border)
                        .group_hover(drag_group.clone(), |s| s.h(px(3.0)).bg(cx.theme().primary)),
                )
                .child(
                    div()
                        .absolute()
                        .px_1()
                        .rounded(px(4.0))
                        .bg(cx.theme().secondary)
                        .opacity(0.0)
                        .group_hover(drag_group, |s| s.opacity(1.0))
                        .child(
                            Icon::new(IconName::Menu)
                                .size(px(14.0))
                                .text_color(cx.theme().muted_foreground),
                        ),
                );

            let drag_title = label;
            let drag_row = target.clone();
            let cid_drag = target.clone();
            let cid_drop = target;
            let mode_weak = cx.entity().downgrade();
            let drag_hint =
                drag_hint
                    .cursor_grab()
                    .on_drag(CollectionDrag(cid_drag), move |_, _, _, cx| {
                        let drag_row = drag_row.clone();
                        if let Some(view) = mode_weak.upgrade() {
                            view.update(cx, |view, cx| {
                                view.start_collection_sort_mode(cx);
                                view.collection_sort_dragging = Some(drag_row);
                                cx.notify();
                            });
                        }
                        cx.new(|_| GameDragPreview {
                            title: drag_title.clone(),
                        })
                    });
            header
                .child(drag_hint)
                .drag_over::<CollectionDrag>(move |style, _, _, _| {
                    style.bg(hsla(223.0 / 360.0, 0.6, 0.5, 0.25))
                })
                .on_drop(cx.listener(move |this, drag: &CollectionDrag, _, cx| {
                    this.drop_collection(drag.0.clone(), cid_drop.clone(), cx);
                }))
        } else {
            header.child(div().flex_1())
        };
        match toggle {
            Some(toggle) => header.child(toggle).into_any_element(),
            None => header.into_any_element(),
        }
    }

    /// Full-width collection reorder mode: only collection rows are shown,
    /// reordered locally until "Done" persists the new order.
    pub(super) fn render_collection_sort(&self, cx: &mut Context<Self>) -> AnyElement {
        let collections: Vec<(String, String, usize)> = {
            let store = cx.global::<data::GameLibrary>();
            self.collection_sort_order
                .iter()
                .filter_map(|id| {
                    if id == "__all__" {
                        return Some((
                            id.clone(),
                            t!("library.all_games").to_string(),
                            store.games.len(),
                        ));
                    }
                    let col = store.collections.iter().find(|c| &c.id == id)?;
                    let count = store
                        .membership
                        .values()
                        .filter(|set| set.contains(id))
                        .count();
                    Some((col.id.clone(), col.name.clone(), count))
                })
                .collect()
        };

        let mut rows = v_flex().w_full().gap_1();
        for (id, name, count) in collections {
            let drag_title = name.clone();
            let drag_id = id.clone();
            let weak_drag = cx.entity().downgrade();
            let drag_start_id = id.clone();
            let row = h_flex()
                .id(SharedString::from(format!("collection-sort-row-{id}")))
                .w_full()
                .h(px(40.0))
                .items_center()
                .gap_3()
                .px_3()
                .rounded(px(6.0))
                .bg(cx.theme().secondary)
                .cursor_grab()
                .hover(|s| s.bg(cx.theme().secondary_hover))
                .child(
                    Icon::new(IconName::Menu)
                        .size(px(15.0))
                        .text_color(cx.theme().muted_foreground),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .font_semibold()
                        .child(name),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{count}")),
                )
                .on_drag(CollectionDrag(drag_id), move |_, _, _, cx| {
                    if let Some(view) = weak_drag.upgrade() {
                        view.update(cx, |view, cx| {
                            view.collection_sort_dragging = Some(drag_start_id.clone());
                            view.collection_sort_hover = None;
                            cx.notify();
                        });
                    }
                    cx.new(|_| GameDragPreview {
                        title: drag_title.clone(),
                    })
                })
                .on_drop(cx.listener(|this, _: &CollectionDrag, _, cx| {
                    this.end_collection_drag(cx);
                }));

            let row = if self.collection_sort_dragging.as_deref() == Some(id.as_str()) {
                row.opacity(0.35)
                    .border_1()
                    .border_dashed()
                    .border_color(cx.theme().primary)
            } else {
                row
            };
            rows = rows.child(row);
        }

        let weak_cancel = cx.entity().downgrade();
        let weak_done = cx.entity().downgrade();
        let actions = h_flex()
            .w_full()
            .items_center()
            .justify_center()
            .gap_2()
            .child(
                Button::new("collection-sort-cancel")
                    .ghost()
                    .label(t!("common.cancel"))
                    .on_click(move |_, _, cx| {
                        if let Some(view) = weak_cancel.upgrade() {
                            view.update(cx, |view, cx| view.cancel_collection_sort_mode(cx));
                        }
                    }),
            )
            .child(
                Button::new("collection-sort-done")
                    .primary()
                    .label(t!("common.done"))
                    .on_click(move |_, _, cx| {
                        if let Some(view) = weak_done.upgrade() {
                            view.update(cx, |view, cx| view.finish_collection_sort_mode(cx));
                        }
                    }),
            );

        v_flex()
            .size_full()
            .p_6()
            .gap_4()
            .child(actions)
            .child(
                div()
                    .id("collection-sort-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.collection_sort_scroll)
                    .on_drag_move(cx.listener(
                        |this, event: &DragMoveEvent<CollectionDrag>, _, cx| {
                            if !event.bounds.contains(&event.event.position) {
                                return;
                            }
                            let dragged = event.drag(cx).0.clone();
                            let offset = this.collection_sort_scroll.offset().y;
                            let local_y =
                                (event.event.position.y - event.bounds.top() - offset).as_f32();
                            if local_y < 0.0 {
                                return;
                            }
                            const STEP: f32 = 44.0;
                            const ROW_HEIGHT: f32 = 40.0;
                            let index = (local_y / STEP).floor() as usize;
                            let Some(target) = this.collection_sort_order.get(index).cloned()
                            else {
                                return;
                            };
                            let within = local_y - index as f32 * STEP;
                            let after = within > ROW_HEIGHT / 2.0;
                            if dragged != target {
                                this.live_reorder_collection(&dragged, &target, after, cx);
                            }
                        },
                    ))
                    .child(rows),
            )
            .into_any_element()
    }

    pub(super) fn render_showcase(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let games = self.wall_games(cx);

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
            let groups = self.collection_groups(&games, cx, true);
            let (poster_width, gap) = Self::wall_metrics(window);
            let mut content = v_flex().gap_6();
            for (key, label, members) in groups {
                if members.is_empty() {
                    continue;
                }
                let count = members.len();
                let multi_line = self.wall_multiline.get(&key).copied().unwrap_or(false);
                let collapsed = multi_line && self.wall_collapsed.contains(&key);
                content =
                    content.child(self.wall_section_header(&key, label, count, multi_line, cx));
                let weak = cx.entity().downgrade();
                let key_for_rows = key.clone();
                let mut grid = div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(gap))
                    .gap_y(px(gap * 1.4))
                    .on_children_prepainted(move |bounds, window, cx| {
                        let Some(first) = bounds.first() else {
                            return;
                        };
                        let first_top = first.top().as_f32();
                        let multi = bounds
                            .iter()
                            .any(|b| (b.top().as_f32() - first_top).abs() > 1.0);
                        if let Some(view) = weak.upgrade() {
                            let key = key_for_rows.clone();
                            window.defer(cx, move |_, cx| {
                                let _ = view.update(cx, |view, cx| {
                                    if view.wall_multiline.insert(key.clone(), multi) != Some(multi)
                                    {
                                        cx.notify();
                                    }
                                });
                            });
                        }
                    });
                for game in &members {
                    grid = grid.child(self.poster(game, poster_width, &key, cx));
                }
                if collapsed {
                    grid = grid.h(px(poster_width * 1.5)).overflow_hidden();
                }
                content = content.child(grid);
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

    fn collection_members(
        store: &data::GameLibrary,
        games: &[Game],
        collection_id: &str,
    ) -> Vec<Game> {
        games
            .iter()
            .filter(|g| {
                store
                    .membership
                    .get(&g.id)
                    .is_some_and(|set| set.contains(collection_id))
            })
            .cloned()
            .collect()
    }

    /// Group games into user collections (accordion groups), with a trailing
    /// "Uncategorized" bucket for games that belong to no collection.
    pub(super) fn collection_groups(
        &self,
        games: &[Game],
        cx: &App,
        wall: bool,
    ) -> Vec<(String, String, Vec<Game>)> {
        let store = cx.global::<data::GameLibrary>();
        let mut groups: Vec<(String, String, Vec<Game>)> = Vec::new();
        if wall {
            let mut entries: Vec<(i64, usize, Option<&data::Collection>)> = store
                .collections
                .iter()
                .enumerate()
                .map(|(ix, col)| (col.sort, ix, Some(col)))
                .collect();
            entries.push((self.wall_all_position, usize::MAX, None));
            entries.sort_by_key(|(position, order, _)| (*position, *order));
            for (_, _, entry) in entries {
                match entry {
                    Some(col) => {
                        let mut members = Self::collection_members(&store, games, &col.id);
                        SortBy::from_id(&col.sort_by).apply(&mut members);
                        groups.push((format!("col:{}", col.id), col.name.clone(), members));
                    }
                    None => {
                        let mut all = games.to_vec();
                        self.all_games_sort.apply(&mut all);
                        if !all.is_empty() {
                            groups.push((
                                "col:__all__".to_string(),
                                t!("library.all_games").to_string(),
                                all,
                            ));
                        }
                    }
                }
            }
        } else {
            let mut ordered: Vec<&data::Collection> = store.collections.iter().collect();
            ordered.sort_by_key(|c| (c.nav_sort, c.name.clone()));
            for col in ordered {
                let mut members = Self::collection_members(&store, games, &col.id);
                self.sort.apply(&mut members);
                groups.push((format!("col:{}", col.id), col.name.clone(), members));
            }
            let mut all = games.to_vec();
            self.sort.apply(&mut all);
            if !all.is_empty() {
                groups.push((
                    "col:__all__".to_string(),
                    t!("library.all_games").to_string(),
                    all,
                ));
            }
        }
        groups
    }

    /// Flat list of headers + visible rows (drives both rendering and scroll positioning).
    pub(super) fn list_layout(&self, cx: &App) -> Vec<ListEntry> {
        let games = self.visible_games(cx);
        let groups = self.collection_groups(&games, cx, false);
        let mut entries = Vec::new();
        for (key, label, members) in groups {
            let collapsed = self.collapsed.contains(&key);
            let collection_id = key.strip_prefix("col:").and_then(|rest| {
                if rest == "__all__" {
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
                collection_id: collection_id.clone(),
            });
            if !collapsed {
                for g in members {
                    entries.push(ListEntry::Row(g));
                }
            }
        }
        entries
    }

    /// Child index of the selected game's group, for the PositionButton.
    pub(super) fn selected_row_index(&self, cx: &App) -> Option<usize> {
        let sel = self.selected.as_deref()?;
        let mut group = 0;
        for entry in self.list_layout(cx) {
            match entry {
                ListEntry::Header { .. } => group += 1,
                ListEntry::Row(game) if game.id == sel => return Some(group),
                ListEntry::Row(_) => {}
            }
        }
        None
    }

    /// Build the shared per-game context menu used by the list row, the poster
    /// and the detail page's "⋮" button, so all three stay in sync (vnite
    /// GameNavCM: Start/Stop → Collections → manage → separator → delete).
    /// Filter and sort controls live at the top of the library nav instead of
    /// above the game wall.
    fn render_library_controls(&self, cx: &mut Context<Self>) -> Div {
        let filters = self.filters.clone();
        let sort = self.sort;
        let this = cx.entity().downgrade();

        let mut developers = std::collections::BTreeSet::new();
        let mut sources = std::collections::BTreeSet::new();
        let mut tags = std::collections::BTreeSet::new();
        for game in &cx.global::<data::GameLibrary>().games {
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

        let filter_count = filters.len();
        // Estimate label width so the popover grows with its content while still
        // fitting three columns; very long labels are ellipsized instead of wrapped.
        let text_width = |s: &str| {
            s.chars()
                .map(|c| if c.is_ascii() { 7.5 } else { 14.0 })
                .sum::<f32>()
        };
        let max_value_width = developers
            .iter()
            .chain(sources.iter())
            .chain(tags.iter())
            .map(|v| text_width(v))
            .fold(0.0, f32::max);
        let item_width = (max_value_width + 36.0).clamp(120.0, 258.0);
        let panel_width = item_width * 3.0 + 44.0;
        let weak_filter = this.clone();
        let filter_menu = Popover::new("nav-filter-menu")
            .trigger(
                Button::new("nav-filter")
                    .ghost()
                    .icon(IconName::ListFilter)
                    .tooltip(if filter_count == 0 {
                        t!("filter.tooltip").to_string()
                    } else {
                        t!("filter.active_count", count = filter_count).to_string()
                    })
                    .toggled(filter_count > 0),
            )
            .content(move |_, _, cx| {
                let mut menu = v_flex()
                    .w(px(panel_width))
                    .max_h(px(420.0))
                    .gap_2()
                    .p_2()
                    .overflow_y_scrollbar();
                let mut first_group = true;
                for (field, values) in [
                    (FilterField::Developer, &developers),
                    (FilterField::Source, &sources),
                    (FilterField::Tag, &tags),
                ] {
                    if values.is_empty() {
                        continue;
                    }
                    let mut header = h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .pt_1()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .w(px(3.0))
                                        .h(px(12.0))
                                        .rounded_full()
                                        .bg(cx.theme().primary),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .font_semibold()
                                        .text_color(cx.theme().foreground)
                                        .child(field.label()),
                                ),
                        );
                    if first_group && !filters.is_empty() {
                        let lib = weak_filter.clone();
                        header = header.child(
                            div()
                                .id("nav-filter-clear")
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .text_xs()
                                .cursor_pointer()
                                .text_color(cx.theme().muted_foreground)
                                .hover(|s| s.text_color(cx.theme().primary))
                                .child(t!("filter.clear"))
                                .on_click(move |_, _, cx| {
                                    if let Some(lib) = lib.upgrade() {
                                        lib.update(cx, |l, cx| l.clear_filters(cx));
                                    }
                                }),
                        );
                    }
                    first_group = false;
                    menu = menu.child(header);
                    let mut group = div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .gap_x(px(8.0))
                        .gap_y(px(4.0));
                    for (ix, value) in values.iter().enumerate() {
                        let lib = weak_filter.clone();
                        let game_filter = GameFilter {
                            field,
                            value: value.clone(),
                        };
                        let checked = filters.iter().any(|f| f == &game_filter);
                        let mut cell = div()
                            .id(SharedString::from(format!(
                                "nav-filter-cell-{}-{ix}-{value}",
                                field.id_part()
                            )))
                            .w(px(item_width))
                            .min_w_0();
                        if text_width(value) + 36.0 > item_width {
                            let tip = value.clone();
                            cell = cell.tooltip(move |window, cx| {
                                Tooltip::new(tip.clone()).build(window, cx)
                            });
                        }
                        group = group.child(
                            cell.child(
                                Checkbox::new(SharedString::from(format!(
                                    "nav-filter-{}-{ix}-{value}",
                                    field.id_part()
                                )))
                                .accessibility_label(SharedString::from(value.clone()))
                                .child(div().flex_1().min_w_0().truncate().child(value.clone()))
                                .checked(checked)
                                .on_change(
                                    move |checked: &bool, _, cx| {
                                        if let Some(lib) = lib.upgrade() {
                                            lib.update(cx, |l, cx| {
                                                l.set_filter_enabled(
                                                    game_filter.clone(),
                                                    *checked,
                                                    cx,
                                                )
                                            });
                                        }
                                    },
                                ),
                            ),
                        );
                    }
                    menu = menu.child(group);
                }
                menu
            });

        let weak_sort = this;
        let sort_menu = Popover::new("nav-sort-menu")
            .trigger(
                Button::new("nav-sort")
                    .ghost()
                    .icon(IconName::ArrowUpDown)
                    .tooltip(t!("sort.tooltip", sort = sort.label()).to_string()),
            )
            .content(move |_, _, cx| {
                let popover = cx.entity();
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
                    let lib = weak_sort.clone();
                    let popover = popover.clone();
                    menu = menu.child(menu_item(
                        SharedString::from(format!("nav-sort-{}", by.id_part())),
                        by.label(),
                        cx,
                        move |window, cx| {
                            if let Some(lib) = lib.upgrade() {
                                lib.update(cx, |l, cx| l.set_sort(by, cx));
                            }
                            popover.update(cx, |state, cx| state.dismiss(window, cx));
                        },
                    ));
                }
                menu
            });

        v_flex()
            .gap_1()
            .p_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                Input::new(&self.search)
                    .cleanable(true)
                    .appearance(false)
                    .prefix(Icon::new(IconName::Search).small()),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(filter_menu)
                    .child(sort_menu)
                    .child(div().flex_1()),
            )
    }

    /// Wrap one nav collection (header + visible rows) so the whole group is a
    /// reorder target; the cursor's half of the group decides before/after.
    fn nav_group(
        &self,
        key: String,
        collection_id: Option<String>,
        children: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut base = v_flex();
        if let Some(cid) = collection_id.clone() {
            let weak = cx.entity().downgrade();
            base = base.on_children_prepainted(move |bounds, window, cx| {
                let Some(top) = bounds.iter().map(|b| b.top().as_f32()).reduce(f32::min) else {
                    return;
                };
                let bottom = bounds
                    .iter()
                    .map(|b| b.bottom().as_f32())
                    .reduce(f32::max)
                    .unwrap_or(top);
                if let Some(view) = weak.upgrade() {
                    let cid = cid.clone();
                    window.defer(cx, move |_, cx| {
                        let _ = view.update(cx, |view, cx| {
                            if view.nav_group_bounds.get(&cid).copied() != Some((top, bottom)) {
                                view.nav_group_bounds.insert(cid, (top, bottom));
                            }
                        });
                    });
                }
            });
        }
        let mut group = base
            .id(SharedString::from(format!("nav-group-{key}")))
            .w_full()
            .children(children);
        group = group
            .drag_over::<CollectionDrag>(move |style, _, _, _| {
                style.bg(hsla(223.0 / 360.0, 0.6, 0.5, 0.25))
            })
            .on_drop(cx.listener(|this, drag: &CollectionDrag, _, cx| {
                this.commit_nav_drag(drag.0.clone(), cx)
            }));
        if let Some(cid) = collection_id {
            if cx.has_active_drag()
                && let Some((hovered, after)) = self.nav_drag_hover.as_ref()
                && hovered == &cid
            {
                group = group.relative().child(
                    div()
                        .absolute()
                        .left_0()
                        .w_full()
                        .h(px(2.0))
                        .rounded_full()
                        .bg(cx.theme().primary)
                        .when(*after, |s| s.bottom_0())
                        .when(!*after, |s| s.top_0()),
                );
            }
        }
        group
    }

    pub(super) fn render_list(&self, cx: &mut Context<Self>) -> Div {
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
                        h_flex()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .id("nav-sort-collections")
                                    .px_1()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .text_color(cx.theme().muted_foreground)
                                    .hover(|s| s.text_color(cx.theme().primary))
                                    .tooltip(|window, cx| {
                                        Tooltip::new(t!("collection.sort_title").to_string())
                                            .build(window, cx)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.start_collection_sort_mode(cx)
                                    }))
                                    .child(Icon::new(IconName::Menu).size(px(14.0))),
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
                    ),
            );
        }

        let mut group_children: Vec<AnyElement> = Vec::new();
        let mut group_cid: Option<String> = None;
        let mut group_key = String::new();
        for entry in entries {
            match entry {
                ListEntry::Header {
                    key,
                    label,
                    count,
                    collapsed,
                    collection_id,
                } => {
                    if !group_children.is_empty() {
                        let children = std::mem::take(&mut group_children);
                        let cid = group_cid.take();
                        let group = std::mem::take(&mut group_key);
                        list = list.child(self.nav_group(group, cid, children, cx));
                    }
                    group_key = key.clone();
                    group_cid = collection_id.clone();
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
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(label.to_uppercase()),
                        )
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

                        // Drag the header to reorder collections in the nav only.
                        let drag_title = label.clone();
                        let drag_weak = cx.entity().downgrade();
                        let cid_drag = cid.clone();
                        header = header.on_drag(CollectionDrag(cid_drag), move |_, _, _, cx| {
                            if let Some(view) = drag_weak.upgrade() {
                                view.update(cx, |view, cx| view.clear_nav_drag_hover(cx));
                            }
                            cx.new(|_| GameDragPreview {
                                title: drag_title.clone(),
                            })
                        });

                        let this_weak = cx.entity().downgrade();
                        let cid_menu = cid.clone();
                        let label_for_rename = label.clone();
                        let cid_rename = cid.clone();
                        let el = header
                            .context_menu(move |menu, _window, _cx| {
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
                        group_children.push(el);
                    } else {
                        group_children.push(header.into_any_element());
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
                    group_children.push(
                        row.context_menu(move |menu, window, cx| {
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
                        })
                        .into_any_element(),
                    );
                }
            }
        }
        if !group_children.is_empty() {
            let children = std::mem::take(&mut group_children);
            let cid = group_cid.take();
            let group = std::mem::take(&mut group_key);
            list = list.child(self.nav_group(group, cid, children, cx));
        }

        let drag_weak = cx.entity().downgrade();
        list = list
            .on_drag_move(move |event: &DragMoveEvent<CollectionDrag>, _, cx| {
                let y = event.event.position.y.as_f32();
                let dragged = event.drag(cx).0.clone();
                if let Some(view) = drag_weak.upgrade() {
                    view.update(cx, |view, cx| {
                        let hovered = view
                            .nav_group_bounds
                            .iter()
                            .find(|(_, (top, bottom))| y >= *top && y <= *bottom)
                            .map(|(cid, (top, bottom))| (cid.clone(), *top, *bottom));
                        match hovered {
                            Some((cid, top, bottom)) => {
                                view.set_nav_drag_hover(
                                    dragged.clone(),
                                    cid,
                                    y > (top + bottom) / 2.0,
                                    cx,
                                );
                            }
                            None => view.clear_nav_drag_hover(cx),
                        }
                    });
                }
            })
            .on_drop(cx.listener(|this, drag: &CollectionDrag, _, cx| {
                this.commit_nav_drag(drag.0.clone(), cx);
            }));

        // Relative wrapper with a floating PositionButton (vnite §5.1).
        let mut wrapper = div().relative().flex_1().min_h_0().w_full().child(list);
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
        v_flex()
            .size_full()
            .child(self.render_library_controls(cx))
            .child(wrapper)
    }
}
