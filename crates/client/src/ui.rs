//! UI scaling.
//!
//! Wolfshelf is streamed at 720p/1080p/2K/4K, where GPUI's logical pixels mean
//! very different physical sizes. Every fixed size is therefore expressed
//! through [`scaled`], which multiplies by a factor derived from the window
//! height, and the window's rem size is scaled the same way so the rem-based
//! styles (`text_*`, `gap_*`, `p_2`, …) follow too.
//!
//! Baseline is 1080p (1920x1080), where the factor is 1.0 and one rem is the
//! GPUI default of 16px.

use gpui_kit::{Pixels, Window, px};

/// Reference viewport height the layout was designed at (1080p).
const BASE_HEIGHT: f32 = 1080.0;
/// GPUI's default rem size in pixels.
const BASE_REM: f32 = 16.0;

/// The scale factor for a window of `height` logical pixels.
///
/// Clamped so a tiny window does not collapse the UI and an 8K stream does not
/// make it gigantic.
pub fn factor_for(height: f32) -> f32 {
    (height / BASE_HEIGHT).clamp(0.6, 2.2)
}

/// A design pixel (as laid out at 1080p) converted to the current scale.
///
/// `scaled(16.0)` is 16px at 1080p and 32px at 4K.
pub fn scaled(design_px: f32) -> Pixels {
    px(design_px * current_factor())
}

/// A design length converted to the current scale, as a plain float (for
/// values that are combined before being turned into pixels).
pub fn scaled_value(design_px: f32) -> f32 {
    design_px * current_factor()
}

/// Current scale factor (1.0 before the first frame is rendered).
pub fn current_factor() -> f32 {
    // `try_global` because the very first render happens before `apply`.
    // GPUI globals are per-App, and this is read while building elements.
    GPUI_SCALE.with(|cell| cell.get())
}

thread_local! {
    static GPUI_SCALE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

/// Apply the window-height-derived scale to the window's rem size and to
/// [`scaled`] for the rest of this frame.
pub fn apply(window: &mut Window) {
    let factor = factor_for(window.viewport_size().height.as_f32());
    GPUI_SCALE.with(|cell| cell.set(factor));
    window.set_rem_size(px(BASE_REM * factor));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_height_is_unscaled() {
        assert_eq!(factor_for(1080.0), 1.0);
    }

    #[test]
    fn scales_with_height_and_clamps() {
        assert!((factor_for(2160.0) - 2.0).abs() < 0.001);
        assert!(factor_for(720.0) < 1.0);
        assert_eq!(factor_for(200.0), 0.6);
        assert_eq!(factor_for(8000.0), 2.2);
    }
}
