//! Shared custom title bar used by every Wolfshelf screen (client and admin).
//!
//! Keeping one implementation makes the theme/close controls line up exactly
//! between screens. All sizes are design pixels scaled with [`crate::ui`], and
//! the theme/close buttons use the default button size, matching the shell's
//! home button.

use gpui_kit::assets::IconName;
use gpui_kit::base::InteractiveElementExt as _;
use gpui_kit::component::{
    ActiveTheme, Icon, StyledExt as _, ThemeMode,
    button::{Button, ButtonVariants as _},
    h_flex,
};
use gpui_kit::*;
use rust_i18n::t;

/// Height of the title bar in design pixels.
pub const BAR_HEIGHT: f32 = 50.0;
/// Horizontal padding in design pixels.
const BAR_PADDING: f32 = 12.0;

/// Build the title bar.
///
/// `left` is an optional control group pinned at the start of the bar (the
/// client shell puts its home/select buttons there); the title is centred and
/// the bar always ends with the theme toggle and the close button.
///
/// `on_theme` receives the new `dark` value when the theme toggle is clicked;
/// without it the shared light/dark theme is applied directly.
pub fn render(
    title: impl Into<SharedString>,
    left: Option<AnyElement>,
    on_theme: Option<std::rc::Rc<dyn Fn(bool, &mut App)>>,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
    cx: &mut App,
) -> Div {
    let title = title.into();
    let is_dark = cx.theme().mode == ThemeMode::Dark;
    let danger = cx.theme().danger;

    let mut bar = h_flex()
        .relative()
        .h(crate::scale::scaled(BAR_HEIGHT))
        .flex_shrink_0()
        .items_center()
        .px(crate::scale::scaled(BAR_PADDING))
        .border_b_1()
        .border_color(cx.theme().border);

    if let Some(left) = left {
        bar = bar.child(left);
    }

    bar.child(
        // Drag region. Sits between the control groups so it never covers them.
        div()
            .id("titlebar-drag")
            .flex_1()
            .h_full()
            .on_mouse_down(MouseButton::Left, |_, window, _| {
                window.start_window_move();
            })
            .on_double_click(|_, window, _| window.zoom_window()),
    )
    .child(
        h_flex()
            .items_center()
            .gap_1()
            .child(
                Button::new("toggle-theme")
                    .ghost()
                    .icon(if is_dark {
                        IconName::Sun
                    } else {
                        IconName::Moon
                    })
                    .tooltip(if is_dark {
                        t!("theme.to_light")
                    } else {
                        t!("theme.to_dark")
                    })
                    .on_click(move |_, _, cx| {
                        let dark = cx.theme().mode != ThemeMode::Dark;
                        match &on_theme {
                            Some(on_theme) => on_theme(dark, cx),
                            None => wolfshelf_core::theme::apply_mode(dark, cx),
                        }
                    }),
            )
            .child(
                Button::new("close-app")
                    .ghost()
                    .icon(Icon::new(IconName::CircleX).text_color(danger))
                    .tooltip(t!("common.close"))
                    .on_click(move |_, window, cx| on_close(window, cx)),
            ),
    )
    .child(
        // Centred title. No id/handlers, so it has no hitbox and clicks pass
        // through to the controls underneath.
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(div().text_xl().font_semibold().child(title)),
    )
}
