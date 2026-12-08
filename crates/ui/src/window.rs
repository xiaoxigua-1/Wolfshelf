//! Window setup shared by both GUIs.

use gpui_kit::{App, Bounds, Size, WindowBounds, point, px, size};

/// Bounds used when neither the stream size nor a display is known.
const FALLBACK: (f32, f32) = (1280.0, 800.0);

/// Padding `gpui-component` adds around the window content on Linux.
const CLIENT_BORDER: f32 = 20.0;

/// The Moonlight stream resolution, as Wolf passes it to the app container.
fn stream_size() -> Option<Size<gpui_kit::Pixels>> {
    parse_stream_size(
        std::env::var("GAMESCOPE_WIDTH").ok().as_deref(),
        std::env::var("GAMESCOPE_HEIGHT").ok().as_deref(),
    )
}

/// Parse the `GAMESCOPE_*` env values; missing, non-numeric or non-positive
/// values mean "unknown".
fn parse_stream_size(width: Option<&str>, height: Option<&str>) -> Option<Size<gpui_kit::Pixels>> {
    let width = width?.trim().parse::<f32>().ok()?;
    let height = height?.trim().parse::<f32>().ok()?;
    (width > 0.0 && height > 0.0).then(|| size(px(width), px(height)))
}

/// Bounds that cover the whole output.
///
/// Wolf streams the app inside its own Wayland compositor, which has no window
/// manager, and GPUI's Wayland backend ignores [`WindowBounds::Fullscreen`]
/// while creating a window (it never sends `set_fullscreen`). A fixed window
/// would leave a blank area whenever the stream is larger than it, so use the
/// resolution Moonlight asked for (`GAMESCOPE_WIDTH`/`GAMESCOPE_HEIGHT`, which
/// Wolf always exports) and fall back to the display bounds.
pub fn initial_bounds(cx: &App) -> WindowBounds {
    // Wayland reports no primary display, so take the first known output (a
    // Wolf stream has exactly one) as the fallback size.
    let display = cx
        .primary_display()
        .or_else(|| cx.displays().into_iter().next());

    let bounds = if let Some(stream) = stream_size() {
        // Wolf's compositor runs at scale 1, so the stream resolution is the
        // logical size too. `gpui-component` pads the content by `CLIENT_BORDER`
        // on every side for its client-side border, so ask for that extra space
        // to keep the usable area at the stream resolution.
        let width = stream.width.as_f32() + CLIENT_BORDER * 2.0;
        let height = stream.height.as_f32() + CLIENT_BORDER * 2.0;
        Bounds::new(point(px(0.0), px(0.0)), size(px(width), px(height)))
    } else if let Some(display) = display {
        display.bounds()
    } else {
        Bounds::new(
            point(px(0.0), px(0.0)),
            size(px(FALLBACK.0), px(FALLBACK.1)),
        )
    };

    WindowBounds::Windowed(bounds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_stream_resolution() {
        let parsed = parse_stream_size(Some("1920"), Some("1080")).unwrap();
        assert_eq!(parsed.width.as_f32(), 1920.0);
        assert_eq!(parsed.height.as_f32(), 1080.0);
    }

    #[test]
    fn rejects_missing_or_invalid_values() {
        assert!(parse_stream_size(None, Some("1080")).is_none());
        assert!(parse_stream_size(Some("abc"), Some("1080")).is_none());
        assert!(parse_stream_size(Some("0"), Some("1080")).is_none());
    }
}
