//! Record page: playtime statistics (vnite layout §6).

use std::collections::HashMap;
use std::time::Duration;

use crate::data;
use chrono::{Datelike, Local};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable as _, StyledExt,
    chart::{AreaChart, BarChart},
    group_box::GroupBox,
    h_flex,
    tab::{Tab, TabBar},
    v_flex,
};
use gpui_kit::*;
use rust_i18n::t;

pub struct RecordView {
    pub tab: usize,
    scroll: ScrollHandle,
    sessions: Vec<crate::db::PlaySession>,
    loaded: bool,
    chart_interactions: bool,
    chart_animations: bool,
}

impl RecordView {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = crate::settings::Settings::load();
        let mut view = Self {
            tab: 0,
            scroll: ScrollHandle::new(),
            sessions: Vec::new(),
            loaded: false,
            chart_interactions: settings.chart_interactions_enabled,
            chart_animations: settings.animations_enabled,
        };
        view.load_sessions(cx);
        view
    }

    /// Reload recorded sessions (called when the Record page becomes visible).
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let settings = crate::settings::Settings::load();
        self.chart_interactions = settings.chart_interactions_enabled;
        self.chart_animations = settings.animations_enabled;
        self.load_sessions(cx);
    }

    fn load_sessions(&mut self, cx: &mut Context<Self>) {
        let pool = crate::db::client_pool(cx);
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
    label: impl Into<SharedString>,
    value: String,
    cx: &App,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    v_flex()
        .id(id)
        .flex_1()
        .gap_2()
        .p_4()
        .rounded(crate::ui::scaled(10.0))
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
            *map.entry((dt.year(), dt.month())).or_default() += session.duration_secs as f64 / 60.0;
        }
    }
    (0..12)
        .rev()
        .map(|back| {
            let (year, month) = months_back(now.year(), now.month(), back);
            let label = chrono::NaiveDate::from_ymd_opt(year, month, 1)
                .map(|date| date.format("%b").to_string())
                .unwrap_or_else(|| format!("{month:02}"));
            (label, map.get(&(year, month)).copied().unwrap_or(0.0))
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
        .map(|day| (format!("{day:02}"), map.get(&day).copied().unwrap_or(0.0)))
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
        t!("unit.hours", value = format!("{:.1}", minutes / 60.0)).to_string()
    } else {
        t!("unit.minutes", value = format!("{:.0}", minutes)).to_string()
    }
}

const PLOT_HEIGHT: f32 = 240.0;

fn playtime_bars(
    id: &'static str,
    tab: usize,
    buckets: &[(String, f64)],
    bar_width: f32,
    tick_count: usize,
    interactive: bool,
    animate: bool,
    cx: &App,
) -> AnyElement {
    let primary = cx.theme().primary;
    let data = buckets.to_vec();
    div()
        .w_full()
        .h(crate::ui::scaled(PLOT_HEIGHT))
        .child(
            BarChart::new(data)
                .id(id)
                .appear_key(tab)
                .band(|(label, _): &(String, f64)| label.clone())
                .value(|(_, minutes): &(String, f64)| *minutes)
                .label(|(label, _): &(String, f64)| label.clone())
                .fill(move |_, _, _, _| primary)
                .corner_radii(Corners::all(crate::ui::scaled(3.0)))
                .max_band_width(crate::ui::scaled(bar_width))
                .value_axis(true)
                .value_tick_count(4)
                .value_tick_format(|value| format_minutes(value))
                .grid(true)
                .grid_dashed(true)
                .band_tick_count(tick_count)
                .tooltip_title(|(label, _): &(String, f64)| label.clone().into())
                .tooltip_value(|_: &(String, f64), value| format_minutes(value).into())
                .interactive(interactive)
                .appear(animate),
        )
        .into_any_element()
}

fn playtime_area(
    id: &'static str,
    tab: usize,
    buckets: &[(String, f64)],
    tick_count: usize,
    interactive: bool,
    animate: bool,
    cx: &App,
) -> AnyElement {
    let primary = cx.theme().primary;
    let data = buckets.to_vec();
    div()
        .w_full()
        .h(crate::ui::scaled(PLOT_HEIGHT))
        .child(
            AreaChart::new(data)
                .id(id)
                .appear_key(tab)
                .x(|(label, _): &(String, f64)| label.clone())
                .y(|(_, minutes): &(String, f64)| *minutes)
                .stroke(primary)
                .fill(primary.opacity(0.3))
                .grid(true)
                .grid_dashed(true)
                .y_axis(true)
                .y_tick_count(4)
                .y_tick_format(|value| format_minutes(value))
                .x_tick_count(tick_count)
                .tooltip_title(|(label, _): &(String, f64)| label.clone().into())
                .tooltip_value(|_: &(String, f64), _, value| format_minutes(value).into())
                .interactive(interactive)
                .appear(animate),
        )
        .into_any_element()
}

fn time_report(
    tab: usize,
    buckets: Vec<(String, f64)>,
    interactive: bool,
    animate: bool,
    cx: &App,
) -> AnyElement {
    let now = Local::now();
    let (title, subtitle, bar_width, tick_count) = match tab {
        1 => {
            let (year, month) = months_back(now.year(), now.month(), 11);
            let start = chrono::NaiveDate::from_ymd_opt(year, month, 1)
                .map(|d| d.format("%b %Y").to_string())
                .unwrap_or_default();
            (
                t!("record.by_month_title"),
                format!("{start} – {}", now.format("%b %Y")),
                34.0,
                12,
            )
        }
        2 => (
            t!("record.by_day_title"),
            now.format("%B %Y").to_string(),
            12.0,
            7,
        ),
        _ => (
            t!("record.by_day_title"),
            t!("record.last_7_days").to_string(),
            34.0,
            7,
        ),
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

    let chart = if tab == 3 {
        playtime_area(
            "playtime-area",
            tab,
            &buckets,
            tick_count,
            interactive,
            animate,
            cx,
        )
    } else {
        playtime_bars(
            "playtime-bars",
            tab,
            &buckets,
            bar_width,
            tick_count,
            interactive,
            animate,
            cx,
        )
    };

    v_flex()
        .gap_5()
        .child(
            h_flex()
                .gap_4()
                .child(stat_card(
                    format!("rep-total-{tab}"),
                    IconName::Clock,
                    t!("record.total_playtime"),
                    format_minutes(total),
                    cx,
                ))
                .child(stat_card(
                    format!("rep-periods-{tab}"),
                    IconName::Calendar,
                    t!("record.periods_played"),
                    format!("{active}"),
                    cx,
                ))
                .child(stat_card(
                    format!("rep-best-{tab}"),
                    IconName::Star,
                    t!("record.best_period"),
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
                    .child(chart),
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
            .child(Tab::new().label(t!("tab.overview")))
            .child(Tab::new().label(t!("record.tab.yearly")))
            .child(Tab::new().label(t!("record.tab.monthly")))
            .child(Tab::new().label(t!("record.tab.weekly")))
            .child(Tab::new().label(t!("record.tab.scores")))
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
                    wolfshelf_ui::empty_state(
                        IconName::Clock,
                        t!("record.empty_title"),
                        t!("record.empty_desc"),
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
                                        .w(crate::ui::scaled(20.0))
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(format!("{}", ix + 1)),
                                )
                                .child(
                                    div()
                                        .w(crate::ui::scaled(180.0))
                                        .text_sm()
                                        .truncate()
                                        .child(g.title.clone()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .h(crate::ui::scaled(8.0))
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
                                        .w(crate::ui::scaled(70.0))
                                        .text_right()
                                        .text_sm()
                                        .child(
                                            t!(
                                                "unit.hours",
                                                value = format!("{:.1}", g.playtime_hours)
                                            )
                                            .to_string(),
                                        ),
                                ),
                        );
                    }
                    GroupBox::new()
                        .title(t!("record.most_played"))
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
                                t!("record.total_playtime"),
                                t!("unit.hours", value = format!("{:.0}", total_hours)).to_string(),
                                cx,
                            ))
                            .child(stat_card(
                                "st-games",
                                IconName::Gamepad2,
                                t!("record.games_tracked"),
                                format!("{}", games.len()),
                                cx,
                            ))
                            .child(stat_card(
                                "st-score",
                                IconName::Star,
                                t!("record.average_score"),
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
                    wolfshelf_ui::empty_state(
                        IconName::ChartColumn,
                        t!("record.loading"),
                        t!("record.loading_desc"),
                    )
                    .into_any_element()
                } else {
                    let buckets = match self.tab {
                        1 => yearly_buckets(&self.sessions),
                        2 => monthly_buckets(&self.sessions),
                        _ => weekly_buckets(&self.sessions),
                    };
                    time_report(
                        self.tab,
                        buckets,
                        self.chart_interactions,
                        self.chart_animations,
                        cx,
                    )
                }
            }
            _ => wolfshelf_ui::empty_state(
                IconName::Star,
                t!("record.scores_empty"),
                t!("record.scores_empty_desc"),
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
                    .child(div().text_2xl().font_bold().child(t!("nav.records")))
                    .child(tabs)
                    .child(content),
            )
    }
}
