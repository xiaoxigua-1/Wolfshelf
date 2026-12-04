//! Small shared helpers used across the library modules.

use super::*;
use crate::data::PlayStatus;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, StyledExt, h_flex, v_flex};
use rust_i18n::t;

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

pub(super) fn format_chart_minutes(minutes: f64) -> String {
    format_duration((minutes * 60.0).round() as i64)
}

/// Local date of an RFC3339 timestamp.
pub(super) fn parse_local_date(raw: &str) -> Option<chrono::NaiveDate> {
    chrono::DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|dt| dt.with_timezone(&chrono::Local).date_naive())
}

/// Human-readable session duration.
pub(super) fn format_duration(secs: i64) -> String {
    let secs = secs.max(0);
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    if hours > 0 {
        t!("unit.duration_hm", hours = hours, minutes = minutes).to_string()
    } else if minutes > 0 {
        t!("unit.minutes", value = minutes).to_string()
    } else {
        t!("unit.seconds", value = secs).to_string()
    }
}

/// Reconcile Wolf's live lobbies with the `play_sessions` table.
///
/// - Running game with an open session: resume it.
/// - Running game without: start a new session.
/// - Open session whose game stopped: end it (recording the elapsed time) when
///   it was being tracked by this process, otherwise close it with 0 seconds
///   (the end time is unknown after a restart).

pub(super) fn site_row(name: impl Into<SharedString>) -> Stateful<Div> {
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
