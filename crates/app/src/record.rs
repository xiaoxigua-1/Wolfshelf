//! Record page: playtime statistics (vnite layout §6).

use std::collections::HashMap;
use std::time::Duration;

use chrono::{Datelike, Local};
use crate::data;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable as _, StyledExt,
    group_box::GroupBox,
    h_flex,
    tab::{Tab, TabBar},
    v_flex,
};
use gpui_kit::*;

pub struct RecordView {
    pub tab: usize,
    scroll: ScrollHandle,
    sessions: Vec<crate::db::PlaySession>,
    loaded: bool,
}

impl RecordView {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            tab: 0,
            scroll: ScrollHandle::new(),
            sessions: Vec::new(),
            loaded: false,
        };
        view.load_sessions(cx);
        view
    }

    /// Reload recorded sessions (called when the Record page becomes visible).
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.load_sessions(cx);
    }

    fn load_sessions(&mut self, cx: &mut Context<Self>) {
        let pool = cx.global::<crate::db::Database>().0.clone();
        cx.spawn(async move |this, cx| {
            let sessions = cx
                .background_spawn(async move {
                    crate::runtime::block_on(crate::db::all_sessions(&pool))
                })
                .await;
            match sessions {
                Ok(sessions) => {
                    let _ = this.update(cx, |view, cx| {
                        log::debug!("record: loaded {} sessions", sessions.len());
                        view.sessions = sessions;
                        view.loaded = true;
                        cx.notify();
                    });
                }
                Err(err) => log::error!("record: failed to load sessions: {err}"),
            }
        })
        .detach();
    }
}

pub fn stat_card(
    id: impl Into<ElementId>,
    icon: IconName,
    label: &'static str,
    value: String,
    cx: &App,
) -> Stateful<Div> {
    v_flex()
        .id(id)
        .flex_1()
        .gap_2()
        .p_4()
        .rounded(px(10.0))
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().secondary)
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .text_color(cx.theme().muted_foreground)
                .child(Icon::new(icon).small())
                .child(div().text_xs().child(label)),
        )
        .child(div().text_2xl().font_bold().child(value))
}

/// Parse a session's RFC3339 start time into the local timezone.
fn session_time(session: &crate::db::PlaySession) -> Option<chrono::DateTime<Local>> {
    chrono::DateTime::parse_from_rfc3339(&session.started_at)
        .ok()
        .map(|dt| dt.with_timezone(&Local))
}

fn months_back(year: i32, month: u32, back: i32) -> (i32, u32) {
    let total = year * 12 + month as i32 - 1 - back;
    (total.div_euclid(12), (total.rem_euclid(12) + 1) as u32)
}

/// Minutes played per month over the last 12 months.
fn yearly_buckets(sessions: &[crate::db::PlaySession]) -> Vec<(String, f64)> {
    let now = Local::now();
    let mut map: HashMap<(i32, u32), f64> = HashMap::new();
    for session in sessions {
        if let Some(dt) = session_time(session) {
            *map.entry((dt.year(), dt.month())).or_default() +=
                session.duration_secs as f64 / 60.0;
        }
    }
    (0..12)
        .rev()
        .map(|back| {
            let (year, month) = months_back(now.year(), now.month(), back);
            (
                format!("{year}-{month:02}"),
                map.get(&(year, month)).copied().unwrap_or(0.0),
            )
        })
        .collect()
}

/// Minutes played per day in the current month.
fn monthly_buckets(sessions: &[crate::db::PlaySession]) -> Vec<(String, f64)> {
    let now = Local::now();
    let mut map: HashMap<u32, f64> = HashMap::new();
    for session in sessions {
        if let Some(dt) = session_time(session)
            && dt.year() == now.year()
            && dt.month() == now.month()
        {
            *map.entry(dt.day()).or_default() += session.duration_secs as f64 / 60.0;
        }
    }
    (1..=31)
        .filter(|day| chrono::NaiveDate::from_ymd_opt(now.year(), now.month(), *day).is_some())
        .map(|day| {
            (
                format!("{day:02}"),
                map.get(&day).copied().unwrap_or(0.0),
            )
        })
        .collect()
}

/// Minutes played per day over the last 7 days.
fn weekly_buckets(sessions: &[crate::db::PlaySession]) -> Vec<(String, f64)> {
    let today = Local::now().date_naive();
    let mut map: HashMap<chrono::NaiveDate, f64> = HashMap::new();
    for session in sessions {
        if let Some(dt) = session_time(session) {
            *map.entry(dt.date_naive()).or_default() += session.duration_secs as f64 / 60.0;
        }
    }
    (0..7)
        .rev()
        .map(|back| {
            let date = today - chrono::Duration::days(back as i64);
            (
                date.format("%m-%d").to_string(),
                map.get(&date).copied().unwrap_or(0.0),
            )
        })
        .collect()
}

fn format_minutes(minutes: f64) -> String {
    if minutes >= 60.0 {
        format!("{:.1}h", minutes / 60.0)
    } else {
        format!("{minutes:.0}m")
    }
}

fn bar_chart(buckets: &[(String, f64)], cx: &App) -> Div {
    let max = buckets
        .iter()
        .map(|(_, minutes)| *minutes)
        .fold(0.0, f64::max)
        .max(1.0);
    let mut bars = h_flex().w_full().items_end().gap_1().h(px(190.0));
    for (label, minutes) in buckets {
        let height = ((minutes / max) as f32 * 120.0).max(if *minutes > 0.0 { 2.0 } else { 0.0 });
        bars = bars.child(
            v_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .justify_end()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format_minutes(*minutes)),
                )
                .child(
                    div()
                        .w_full()
                        .max_w(px(28.0))
                        .h(px(height))
                        .rounded(px(3.0))
                        .bg(if *minutes > 0.0 {
                            cx.theme().primary
                        } else {
                            cx.theme().secondary
                        }),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .truncate()
                        .child(label.clone()),
                ),
        );
    }
    bars
}

fn time_report(
    title: &'static str,
    subtitle: &'static str,
    buckets: Vec<(String, f64)>,
    cx: &App,
) -> AnyElement {
    let total: f64 = buckets.iter().map(|(_, minutes)| *minutes).sum();
    GroupBox::new()
        .title(title)
        .child(
            v_flex()
                .w_full()
                .gap_3()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{} total · {subtitle}", format_minutes(total))),
                )
                .child(bar_chart(&buckets, cx)),
        )
        .into_any_element()
}

impl Render for RecordView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let games = cx.global::<data::GameLibrary>().games.clone();
        let total_hours: f64 = games.iter().map(|g| g.playtime_hours).sum();
        let scored: Vec<u8> = games
            .iter()
            .filter(|g| g.score > 0)
            .map(|g| g.score)
            .collect();
        let avg = if scored.is_empty() {
            0.0
        } else {
            scored.iter().map(|s| *s as f64).sum::<f64>() / scored.len() as f64
        };

        let tabs = TabBar::new("record-tabs")
            .underline()
            .selected_index(self.tab)
            .child(Tab::new().label("Overview"))
            .child(Tab::new().label("Yearly"))
            .child(Tab::new().label("Monthly"))
            .child(Tab::new().label("Weekly"))
            .child(Tab::new().label("Scores"))
            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                this.tab = *ix;
                cx.notify();
            }));

        let content = match self.tab {
            0 => {
                // "Most played" derived from the real (DB-backed) library.
                let mut played: Vec<&data::Game> =
                    games.iter().filter(|g| g.playtime_hours > 0.0).collect();
                played.sort_by(|a, b| b.playtime_hours.total_cmp(&a.playtime_hours));
                let max = played.first().map(|g| g.playtime_hours).unwrap_or(1.0);
                let most_played: AnyElement = if played.is_empty() {
                    crate::library::empty_state(
                        IconName::Clock,
                        "No play history yet",
                        "Playtime appears here once you record gaming sessions.",
                    )
                    .into_any_element()
                } else {
                    let mut top = v_flex().gap_2();
                    for (ix, g) in played.into_iter().take(5).enumerate() {
                        let ratio = g.playtime_hours as f32 / max as f32;
                        top = top.child(
                            h_flex()
                                .gap_3()
                                .items_center()
                                .child(
                                    div()
                                        .w(px(20.0))
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(format!("{}", ix + 1)),
                                )
                                .child(
                                    div()
                                        .w(px(180.0))
                                        .text_sm()
                                        .truncate()
                                        .child(g.title.clone()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .h(px(8.0))
                                        .rounded_full()
                                        .bg(cx.theme().secondary)
                                        .child(
                                            // Animated "loading" growth; automatically
                                            // renders statically when reduce_motion is on.
                                            div()
                                                .h_full()
                                                .rounded_full()
                                                .bg(cx.theme().primary)
                                                .with_animation(
                                                    ("most-played-bar", ix),
                                                    Animation::new(Duration::from_millis(650))
                                                        .with_easing(ease_in_out),
                                                    move |bar, delta| {
                                                        bar.w(relative(ratio * delta))
                                                    },
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .w(px(70.0))
                                        .text_right()
                                        .text_sm()
                                        .child(format!("{:.1} h", g.playtime_hours)),
                                ),
                        );
                    }
                    GroupBox::new()
                        .title("Most played")
                        .child(top)
                        .into_any_element()
                };
                v_flex()
                    .gap_5()
                    .child(
                        h_flex()
                            .gap_4()
                            .child(stat_card(
                                "st-hours",
                                IconName::Clock,
                                "Total playtime",
                                format!("{:.0} h", total_hours),
                                cx,
                            ))
                            .child(stat_card(
                                "st-games",
                                IconName::Gamepad2,
                                "Games tracked",
                                format!("{}", games.len()),
                                cx,
                            ))
                            .child(stat_card(
                                "st-score",
                                IconName::Star,
                                "Average score",
                                format!("{:.1}", avg),
                                cx,
                            )),
                    )
                    .child(most_played)
                    .into_any_element()
            }
            // Time-based reports from recorded play sessions.
            1 | 2 | 3 => {
                if !self.loaded {
                    crate::library::empty_state(
                        IconName::ChartColumn,
                        "Loading play history…",
                        "Reading recorded sessions.",
                    )
                    .into_any_element()
                } else {
                    let (title, subtitle, buckets) = match self.tab {
                        1 => (
                            "Playtime by month",
                            "last 12 months",
                            yearly_buckets(&self.sessions),
                        ),
                        2 => (
                            "Playtime by day",
                            "this month",
                            monthly_buckets(&self.sessions),
                        ),
                        _ => (
                            "Playtime by day",
                            "last 7 days",
                            weekly_buckets(&self.sessions),
                        ),
                    };
                    time_report(title, subtitle, buckets, cx)
                }
            }
            _ => crate::library::empty_state(
                IconName::Star,
                "No score history yet",
                "Scores will appear here once games are rated.",
            )
            .into_any_element(),
        };

        div()
            .id("record-page")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                v_flex()
                    .px_6()
                    .pt_8()
                    .pb_6()
                    .gap_5()
                    .child(div().text_2xl().font_bold().child("Records"))
                    .child(tabs)
                    .child(content),
            )
    }
}
