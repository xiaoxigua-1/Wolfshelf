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
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::*;

pub struct RecordView {
    pub tab: usize,
    scroll: ScrollHandle,
    sessions: Vec<crate::db::PlaySession>,
    loaded: bool,
    chart_interactions: bool,
}

impl RecordView {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            tab: 0,
            scroll: ScrollHandle::new(),
            sessions: Vec::new(),
            loaded: false,
            chart_interactions: crate::settings::Settings::load().chart_interactions_enabled,
        };
        view.load_sessions(cx);
        view
    }

    /// Reload recorded sessions (called when the Record page becomes visible).
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.chart_interactions =
            crate::settings::Settings::load().chart_interactions_enabled;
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
            let label = chrono::NaiveDate::from_ymd_opt(year, month, 1)
                .map(|date| date.format("%b").to_string())
                .unwrap_or_else(|| format!("{month:02}"));
            (
                label,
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

const PLOT_HEIGHT: f32 = 200.0;

fn playtime_chart(
    buckets: &[(String, f64)],
    bar_width: f32,
    label_every: usize,
    interactive: bool,
    cx: &App,
) -> Div {
    let max = buckets
        .iter()
        .map(|(_, minutes)| *minutes)
        .fold(0.0, f64::max)
        .max(1.0);
    let grid = cx.theme().border;

    // Horizontal grid lines at 0/25/50/75/100%.
    let mut grid_lines = div().absolute().top_0().left_0().w_full().h_full();
    for i in 0..=4 {
        let top = PLOT_HEIGHT * i as f32 / 4.0;
        grid_lines = grid_lines.child(
            div()
                .absolute()
                .top(px(top))
                .left_0()
                .w_full()
                .h(px(1.0))
                .bg(hsla(grid.h, grid.s, grid.l, 0.35)),
        );
    }

    let mut bars = h_flex()
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .h_full()
        .items_end()
        .gap_1();
    for (label, minutes) in buckets {
        let height =
            ((*minutes / max) as f32 * PLOT_HEIGHT).max(if *minutes > 0.0 { 2.0 } else { 0.0 });
        let tip = format!("{label}: {}", format_minutes(*minutes));
        let mut bar = div()
            .id(SharedString::from(format!("bar-{label}")))
            .w_full()
            .max_w(px(bar_width))
            .h(px(height))
            .rounded(px(3.0))
            .bg(if *minutes > 0.0 {
                cx.theme().primary
            } else {
                cx.theme().secondary
            });
        if interactive {
            bar = bar
                .hover(|s| s.opacity(0.8))
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx));
        }
        bars = bars.child(
            v_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .justify_end()
                .items_center()
                .child(bar),
        );
    }

    let mut x_labels = h_flex().w_full().gap_1();
    for (index, (label, _)) in buckets.iter().enumerate() {
        let show = index % label_every == 0 || index + 1 == buckets.len();
        x_labels = x_labels.child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .truncate()
                .child(if show { label.clone() } else { String::new() }),
        );
    }

    let mut y_axis = v_flex()
        .w(px(44.0))
        .h(px(PLOT_HEIGHT))
        .flex_shrink_0()
        .justify_between()
        .items_end();
    for i in (0..=4).rev() {
        y_axis = y_axis.child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(format_minutes(max * i as f64 / 4.0)),
        );
    }

    h_flex()
        .w_full()
        .gap_2()
        .child(y_axis)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(PLOT_HEIGHT))
                        .child(grid_lines)
                        .child(bars),
                )
                .child(x_labels),
        )
}

fn time_report(
    tab: usize,
    buckets: Vec<(String, f64)>,
    interactive: bool,
    cx: &App,
) -> AnyElement {
    let now = Local::now();
    let (title, subtitle, bar_width, label_every) = match tab {
        1 => {
            let (year, month) = months_back(now.year(), now.month(), 11);
            let start = chrono::NaiveDate::from_ymd_opt(year, month, 1)
                .map(|d| d.format("%b %Y").to_string())
                .unwrap_or_default();
            (
                "Playtime by month",
                format!("{start} – {}", now.format("%b %Y")),
                34.0,
                1,
            )
        }
        2 => (
            "Playtime by day",
            now.format("%B %Y").to_string(),
            12.0,
            5,
        ),
        _ => ("Playtime by day", "last 7 days".to_string(), 34.0, 1),
    };
    let total: f64 = buckets.iter().map(|(_, minutes)| *minutes).sum();
    let active = buckets.iter().filter(|(_, minutes)| *minutes > 0.0).count();
    let best = buckets
        .iter()
        .cloned()
        .fold((String::new(), 0.0_f64), |best, item| {
            if item.1 > best.1 { item } else { best }
        });
    let best_value = if best.1 > 0.0 {
        format!("{} · {}", best.0, format_minutes(best.1))
    } else {
        "—".to_string()
    };

    v_flex()
        .gap_5()
        .child(
            h_flex()
                .gap_4()
                .child(stat_card(
                    format!("rep-total-{tab}"),
                    IconName::Clock,
                    "Total playtime",
                    format_minutes(total),
                    cx,
                ))
                .child(stat_card(
                    format!("rep-periods-{tab}"),
                    IconName::Calendar,
                    "Periods played",
                    format!("{active}"),
                    cx,
                ))
                .child(stat_card(
                    format!("rep-best-{tab}"),
                    IconName::Star,
                    "Best period",
                    best_value,
                    cx,
                )),
        )
        .child(
            GroupBox::new().title(title).child(
                v_flex()
                    .w_full()
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("{} total · {subtitle}", format_minutes(total))),
                    )
                    .child(playtime_chart(
                        &buckets,
                        bar_width,
                        label_every,
                        interactive,
                        cx,
                    )),
            ),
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
                    let buckets = match self.tab {
                        1 => yearly_buckets(&self.sessions),
                        2 => monthly_buckets(&self.sessions),
                        _ => weekly_buckets(&self.sessions),
                    };
                    time_report(self.tab, buckets, self.chart_interactions, cx)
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
