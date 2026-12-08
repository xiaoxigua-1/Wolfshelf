//! Small reusable UI pieces shared by the library list, wall and detail page.

use super::*;
use crate::data::Game;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Icon, StyledExt, button::Button, h_flex, popover::Popover, tag::Tag,
    tooltip::Tooltip, v_flex,
};
use rust_i18n::t;

/// Popover used by the wall's collection headers to pick a sort mode.
pub(super) fn sort_menu(
    sort_key: String,
    current: SortBy,
    target: Option<String>,
    cx: &mut Context<LibraryView>,
) -> Popover {
    let weak = cx.entity().downgrade();
    Popover::new(SharedString::from(format!("sort-{sort_key}")))
        .trigger(
            Button::new(SharedString::from(format!("sort-btn-{sort_key}")))
                .ghost()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .label(t!("sort.current", sort = current.label()).to_uppercase())
                .tooltip(t!("sort.tooltip", sort = current.label()).to_string()),
        )
        .content(move |_, _, cx| {
            let popover = cx.entity();
            let mut menu = v_flex().min_w(crate::ui::scaled(170.0)).gap_1();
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
                let lib = weak.clone();
                let target = target.clone();
                let popover = popover.clone();
                menu = menu.child(menu_item(
                    SharedString::from(format!("sort-{sort_key}-{}", by.id_part())),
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
        })
}

/// Persistent divider that acts as the wall drag handle; the line thickens
/// and the hamburger appears while hovered.
pub(super) fn drag_handle(key: &str, cx: &mut Context<LibraryView>) -> Stateful<Div> {
    let group = SharedString::from(format!("drag-{key}"));
    div()
        .id(SharedString::from(format!("drag-hint-{key}")))
        .group(group.clone())
        .flex_1()
        .relative()
        .h(crate::ui::scaled(24.0))
        .px_2()
        .rounded(crate::ui::scaled(4.0))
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
                .h(crate::ui::scaled(1.0))
                .rounded_full()
                .bg(cx.theme().border)
                .group_hover(group.clone(), |s| {
                    s.h(crate::ui::scaled(3.0)).bg(cx.theme().primary)
                }),
        )
        .child(
            div()
                .absolute()
                .px_1()
                .rounded(crate::ui::scaled(4.0))
                .bg(cx.theme().secondary)
                .opacity(0.0)
                .group_hover(group, |s| s.opacity(1.0))
                .child(
                    Icon::new(IconName::Menu)
                        .size(crate::ui::scaled(14.0))
                        .text_color(cx.theme().muted_foreground),
                ),
        )
}

/// One draggable row in the full-width collection sort mode.
pub(super) fn collection_sort_row(
    id: String,
    name: String,
    count: usize,
    dimmed: bool,
    cx: &mut Context<LibraryView>,
) -> Stateful<Div> {
    let drag_title = name.clone();
    let drag_id = id.clone();
    let weak = cx.entity().downgrade();
    let drag_start_id = id.clone();
    let row = h_flex()
        .id(SharedString::from(format!("collection-sort-row-{id}")))
        .w_full()
        .h(crate::ui::scaled(40.0))
        .items_center()
        .gap_3()
        .px_3()
        .rounded(crate::ui::scaled(6.0))
        .bg(cx.theme().secondary)
        .cursor_grab()
        .hover(|s| s.bg(cx.theme().secondary_hover))
        .child(
            Icon::new(IconName::Menu)
                .size(crate::ui::scaled(15.0))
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
        .child(wolfshelf_ui::count_label(count, cx))
        .on_drag(CollectionDrag(drag_id), move |_, _, _, cx| {
            if let Some(view) = weak.upgrade() {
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
        .on_drop(cx.listener(|this, _: &CollectionDrag, _, cx| this.end_collection_drag(cx)));

    if dimmed {
        row.opacity(0.35)
            .border_1()
            .border_dashed()
            .border_color(cx.theme().primary)
    } else {
        row
    }
}

/// A filter value rendered as a toggleable tag.
pub(super) fn filter_tag(
    field: FilterField,
    value: String,
    ix: usize,
    checked: bool,
    max_width: f32,
    needs_tooltip: bool,
    weak: WeakEntity<LibraryView>,
) -> Stateful<Div> {
    let game_filter = GameFilter {
        field,
        value: value.clone(),
    };
    let tag = if checked {
        Tag::primary()
    } else {
        Tag::secondary().outline()
    };
    let mut cell = div()
        .id(SharedString::from(format!(
            "filter-cell-{}-{ix}-{value}",
            field.id_part()
        )))
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            if let Some(lib) = weak.upgrade() {
                lib.update(cx, |l, cx| {
                    l.set_filter_enabled(game_filter.clone(), !checked, cx)
                });
            }
        })
        .child(tag.child(div().max_w(px(max_width)).truncate().child(value.clone())));
    if needs_tooltip {
        cell = cell.tooltip(move |window, cx| Tooltip::new(value.clone()).build(window, cx));
    }
    cell
}

/// Cover image, or a colored placeholder with the game's initials. The caller
/// supplies the box size; this fills it completely.
pub(super) fn game_cover(game: &Game, large_text: bool) -> AnyElement {
    if let Some(path) = LibraryView::cover_path_for(game) {
        return img(path)
            .w_full()
            .h_full()
            .object_fit(ObjectFit::Cover)
            .rounded(crate::ui::scaled(10.0))
            .into_any_element();
    }
    let mut initials = div()
        .font_bold()
        .text_color(hsla(0.0, 0.0, 1.0, 0.75))
        .child(game_initials(game));
    initials = if large_text {
        initials.text_2xl()
    } else {
        initials.text_xl()
    };
    div()
        .w_full()
        .h_full()
        .rounded(crate::ui::scaled(10.0))
        .bg(game.poster)
        .flex()
        .items_center()
        .justify_center()
        .child(initials)
        .into_any_element()
}

/// First letters of the first two words, used by cover placeholders.
pub(super) fn game_initials(game: &Game) -> String {
    game.title
        .split_whitespace()
        .take(2)
        .filter_map(|word| word.chars().next())
        .collect()
}
