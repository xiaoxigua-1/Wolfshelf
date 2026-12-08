//! Small dialog to choose the scraper source before fetching metadata.

use std::rc::Rc;

use gpui_kit::component::{
    ActiveTheme, IndexPath, WindowExt as _,
    button::{Button, ButtonVariants as _},
    dialog::{DialogAction, DialogClose, DialogFooter},
    select::{Select, SelectState},
    v_flex,
};
use gpui_kit::{App, AppContext as _, ParentElement as _, SharedString, Styled as _, Window, div};
use rust_i18n::t;

use super::SOURCES;

/// Open the source picker. `on_confirm` runs with the selected source once the
/// dialog is confirmed.
pub fn open(
    title: impl Into<SharedString>,
    initial: &str,
    window: &mut Window,
    cx: &mut App,
    on_confirm: impl Fn(String, &mut Window, &mut App) + 'static,
) {
    let title = title.into();
    let sources: Vec<String> = SOURCES.iter().map(|source| source.to_string()).collect();
    let selected = sources
        .iter()
        .position(|source| source.eq_ignore_ascii_case(initial))
        .unwrap_or(0);
    let select = cx.new(|cx| SelectState::new(sources, Some(IndexPath::new(selected)), window, cx));
    let on_confirm = Rc::new(on_confirm);

    window.open_dialog(cx, move |dialog, _, cx| {
        let select = select.clone();
        let on_confirm = on_confirm.clone();
        dialog
            .title(title.clone())
            .width(wolfshelf_ui::scale::scaled(320.0))
            .child(
                v_flex()
                    .w_full()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(t!("properties.source")),
                    )
                    .child(Select::new(&select)),
            )
            .footer(
                DialogFooter::new()
                    .child(DialogClose::new().trigger(|button| button.label(t!("common.cancel"))))
                    .child(
                        DialogAction::new().child(
                            Button::new("confirm-source")
                                .primary()
                                .label(t!("common.add")),
                        ),
                    ),
            )
            .on_ok(move |_, window, cx| {
                let source = select
                    .read(cx)
                    .selected_value()
                    .cloned()
                    .unwrap_or_else(|| SOURCES[0].to_string());
                on_confirm(source, window, cx);
                true
            })
    });
}
