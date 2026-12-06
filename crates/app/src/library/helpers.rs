//! Small shared helpers used across the library modules.

use super::*;
use crate::data::PlayStatus;
use gpui_kit::assets::IconName;

impl LibraryView {
    pub(super) fn status_icon(status: PlayStatus) -> (IconName, Hsla) {
        match status {
            PlayStatus::Unplayed => (IconName::Circle, hsla(0.0, 0.0, 0.55, 1.0)),
            PlayStatus::Playing => (IconName::CirclePlay, hsla(150.0 / 360.0, 0.6, 0.45, 1.0)),
            PlayStatus::Partial => (IconName::CircleDot, hsla(200.0 / 360.0, 0.6, 0.55, 1.0)),
            PlayStatus::Finished => (IconName::CircleCheck, hsla(223.0 / 360.0, 0.6, 0.6, 1.0)),
            PlayStatus::Multiple => (IconName::Repeat, hsla(280.0 / 360.0, 0.5, 0.6, 1.0)),
            PlayStatus::Shelved => (IconName::CirclePause, hsla(0.0, 0.0, 0.55, 1.0)),
        }
    }
}

/// One bar of the per-game playtime chart.
pub(super) struct RecordChartPoint {
    pub(super) label: String,
    pub(super) minutes: f64,
    pub(super) group: usize,
}
