//! Vnite-inspired theme tokens on top of the gpui-kit theme.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, hsla, px};

/// Apply Wolfshelf design tokens (see docs/vnite-ui-design.md §9):
/// radius 10px, vnite blue primary, dark mode by default.
pub fn init(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.radius = px(10.0);
        // vnite dark primary: hsl(223 45% 44%)
        theme.primary = hsla(223.0 / 360.0, 0.45, 0.44, 1.0);
        theme.primary_hover = hsla(223.0 / 360.0, 0.45, 0.50, 1.0);
        theme.primary_active = hsla(223.0 / 360.0, 0.45, 0.38, 1.0);
    });
}
