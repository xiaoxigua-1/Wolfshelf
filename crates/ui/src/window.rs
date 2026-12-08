//! Window setup shared by both GUIs.

use gpui_kit::{App, Bounds, WindowBounds, point, px, size};

/// Bounds used when the platform reports no display.
const FALLBACK: (f32, f32) = (1280.0, 800.0);

/// Bounds that cover the whole output.
///
/// Wolf streams the app inside its own Wayland compositor, which has no window
/// manager, and GPUI's Wayland backend ignores [`WindowBounds::Fullscreen`]
/// while creating a window (it never sends `set_fullscreen`). Opening a fixed
/// 1280x800 window therefore leaves a blank area whenever the stream is larger
/// than that. A plain window the size of the primary display fills the output
/// at every resolution and keeps [`crate::scale`] working from the real height.
pub fn initial_bounds(cx: &App) -> WindowBounds {
    // The Wayland backend does not report a primary display, so take the first
    // known output (a Wolf stream has exactly one).
    let bounds = cx
        .primary_display()
        .or_else(|| cx.displays().into_iter().next())
        .map(|display| display.bounds())
        .unwrap_or_else(|| {
            Bounds::new(
                point(px(0.0), px(0.0)),
                size(px(FALLBACK.0), px(FALLBACK.1)),
            )
        });
    WindowBounds::Windowed(bounds)
}
