//! Reusable widget builders.

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable, StyledExt, button::{Button, ButtonVariants as _},
    dialog::{DialogAction, DialogClose, DialogFooter},
    h_flex, v_flex,
};
use gpui_kit::*;
use rust_i18n::t;

/// Generic hoverable menu row used by every popover/menu in both GUIs.
pub fn menu_item(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    cx: &App,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let hover_bg = cx.theme().secondary;
    div()
        .id(id)
        .px_2()
        .py_1p5()
        .rounded(px(6.0))
        .text_sm()
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .child(label)
        .on_click(move |_, window, cx| on_click(window, cx))
}

pub fn empty_state(
    icon: IconName,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
) -> Div {
    let title: SharedString = title.into();
    let description: SharedString = description.into();
    v_flex()
        .items_center()
        .justify_center()
        .py_16()
        .gap_2()
        .child(Icon::new(icon).size(px(40.0)).opacity(0.4))
        .child(div().text_base().font_semibold().child(title))
        .child(div().text_xs().opacity(0.6).child(description))
}

pub fn site_row(name: impl Into<SharedString>) -> Stateful<Div> {
    let name: SharedString = name.into();
    h_flex()
        .id(name.clone())
        .gap_2()
        .items_center()
        .px_1()
        .py_1()
        .rounded(px(6.0))
        .cursor_pointer()
        .text_sm()
        .child(Icon::new(IconName::ExternalLink).small())
        .child(name)
}

/// Standard Cancel / primary action footer shared by all dialogs.
pub fn dialog_footer(
    save_id: &'static str,
    save_label: impl Into<SharedString>,
) -> DialogFooter {
    DialogFooter::new()
        .child(DialogClose::new().trigger(|button| button.label(t!("common.cancel"))))
        .child(DialogAction::new().child(Button::new(save_id).primary().label(save_label)))
}

/// Count badge shown next to collection / section headers.
pub fn count_label(count: usize, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(format!("{count}"))
}
