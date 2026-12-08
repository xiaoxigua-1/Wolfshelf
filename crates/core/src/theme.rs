//! Vnite-inspired theme tokens on top of the gpui-kit theme.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, hsla, px};

/// Apply Wolfshelf design tokens (see docs/vnite-ui-design.md §9):
/// radius 10px, vnite blue primary, dark mode by default.
pub fn init(cx: &mut App) {
    apply_mode(true, cx);
}

/// Switch between the light and dark theme, re-applying the Wolfshelf tokens
/// (loading a theme config would otherwise reset them to the defaults).
pub fn apply_mode(dark: bool, cx: &mut App) {
    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );
    Theme::update(cx, |theme| {
        theme.radius = px(10.0);
        if dark {
            // vnite dark primary: hsl(223 45% 44%)
            theme.primary = hsla(223.0 / 360.0, 0.45, 0.44, 1.0);
            theme.primary_hover = hsla(223.0 / 360.0, 0.45, 0.50, 1.0);
            theme.primary_active = hsla(223.0 / 360.0, 0.45, 0.38, 1.0);
        } else {
            // vnite light primary: hsl(223 42% 57%)
            theme.primary = hsla(223.0 / 360.0, 0.42, 0.57, 1.0);
            theme.primary_hover = hsla(223.0 / 360.0, 0.42, 0.63, 1.0);
            theme.primary_active = hsla(223.0 / 360.0, 0.42, 0.51, 1.0);
        }
    });
}
