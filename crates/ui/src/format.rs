//! Small formatting helpers shared by both GUIs.

use rust_i18n::t;

/// Local date of an RFC3339 timestamp.
pub fn parse_local_date(raw: &str) -> Option<chrono::NaiveDate> {
    chrono::DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|dt| dt.with_timezone(&chrono::Local).date_naive())
}

/// Human-readable session duration.
pub fn format_duration(secs: i64) -> String {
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

/// Chart-minute label built from [`format_duration`].
pub fn format_chart_minutes(minutes: f64) -> String {
    format_duration((minutes * 60.0).round() as i64)
}
