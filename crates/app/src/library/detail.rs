//! Game detail page: hero header, overview card, and record tab.

use std::collections::HashSet;

use super::helpers::*;
use super::*;
use crate::data::{self, Game};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Icon, StyledExt,
    button::Button,
    chart::BarChart,
    date_picker::DatePicker,
    group_box::GroupBox,
    h_flex,
    input::Input,
    tab::{Tab, TabBar},
    v_flex,
};
use rust_i18n::t;

impl LibraryView {
    pub(super) fn stat(
        &self,
        icon: IconName,
        label: impl Into<SharedString>,
        value: String,
        cx: &App,
    ) -> Div {
        let label: SharedString = label.into();
        h_flex()
            .items_center()
            .gap_3()
            .child(
                Icon::new(icon)
                    .size(px(28.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                v_flex()
                    .gap_0p5()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label),
                    )
                    .child(div().text_sm().font_semibold().child(value)),
            )
    }

    /// Resolve a game's banner/hero file: the stored path when it exists,
    /// otherwise probe the cache by id (survives a cleared path).
    pub(super) fn banner_path_for(game: &Game) -> Option<std::path::PathBuf> {
        if !game.banner_path.is_empty() && std::path::Path::new(&game.banner_path).exists() {
            return Some(std::path::PathBuf::from(&game.banner_path));
        }
        crate::images::cached_banner_for(&game.id).map(std::path::PathBuf::from)
    }

    /// Resolve a game's cover file: the stored path when it exists on disk,
    /// otherwise probe the cache directory by id (survives a cleared path).
    pub(super) fn cover_path_for(game: &Game) -> Option<std::path::PathBuf> {
        if !game.cover_path.is_empty() && std::path::Path::new(&game.cover_path).exists() {
            return Some(std::path::PathBuf::from(&game.cover_path));
        }
        crate::images::cached_cover_for(&game.id).map(std::path::PathBuf::from)
    }

    /// Cover art at a fixed size: the cached image when available, otherwise a
    /// deterministic colored placeholder with the game's initials.
    pub(super) fn cover_art(&self, game: &Game, w: Pixels, h: Pixels) -> AnyElement {
        if let Some(path) = Self::cover_path_for(game) {
            img(path)
                .w(w)
                .h(h)
                .flex_shrink_0()
                .rounded(px(10.0))
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        } else {
            let initials: String = game
                .title
                .split_whitespace()
                .take(2)
                .filter_map(|word| word.chars().next())
                .collect();
            div()
                .w(w)
                .h(h)
                .flex_shrink_0()
                .rounded(px(10.0))
                .bg(game.poster)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_xl()
                        .font_bold()
                        .text_color(hsla(0.0, 0.0, 1.0, 0.75))
                        .child(initials),
                )
                .into_any_element()
        }
    }

    /// Cover size for the detail header, scaled from the window width so it
    /// stays readable on small windows and gets larger on high-resolution ones.
    fn cover_metrics(window: &Window) -> (Pixels, Pixels) {
        let width = (window.viewport_size().width.as_f32() * 0.11).clamp(150.0, 230.0);
        (px(width), px(width * 1.5))
    }

    pub(super) fn render_detail(
        &self,
        game: &Game,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (cover_w, cover_h) = Self::cover_metrics(window);

        let id = game.id.clone();
        let menu_game = game.clone();
        let is_running = self.running.contains(&id);
        let menu_weak = cx.entity().downgrade();

        let start_id = id.clone();
        let reconnect_id = id.clone();
        let stop_id = id.clone();

        let start_button = Button::new("start-game")
            .primary()
            .icon(IconName::Play)
            .label(t!("game.start"))
            .w(px(170.0))
            .h(px(40.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.start_game(start_id.clone(), cx);
            }));

        let reconnect_button = Button::new("reconnect-game")
            .primary()
            .icon(IconName::Repeat)
            .label(t!("game.reconnect"))
            .w(px(150.0))
            .h(px(40.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.reconnect_game(reconnect_id.clone(), cx);
            }));

        let stop_button = Button::new("stop-game")
            .danger()
            .icon(IconName::Square)
            .label(t!("game.stop"))
            .w(px(140.0))
            .h(px(40.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.stop_game(stop_id.clone(), cx);
            }));

        let actions = h_flex()
            .gap_2()
            .when(is_running, |s| s.child(reconnect_button).child(stop_button))
            .when(!is_running, |s| s.child(start_button));

        let header = v_flex()
            .w_full()
            .px_7()
            .pt_2()
            .pb_5()
            .gap_5()
            .child(
                h_flex()
                    .w_full()
                    .relative()
                    .justify_between()
                    .items_start()
                    .gap_4()
                    .pr(cover_w + px(24.0))
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .text_2xl()
                                    .font_bold()
                                    .truncate()
                                    .child(game.title.clone()),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .truncate()
                                    .child(game.original_name.clone()),
                            )
                            .child(
                                h_flex().gap_3().mt_2().child(actions).child(
                                    Button::new("manage-game")
                                        .ghost()
                                        .icon(IconName::Ellipsis)
                                        .tooltip(t!("game.manage"))
                                        .dropdown_menu(move |menu, window, cx| {
                                            let collections: Vec<(String, String)> = cx
                                                .global::<data::GameLibrary>()
                                                .collections
                                                .iter()
                                                .map(|c| (c.id.clone(), c.name.clone()))
                                                .collect();
                                            let membership = cx
                                                .global::<data::GameLibrary>()
                                                .membership
                                                .get(&menu_game.id)
                                                .cloned()
                                                .unwrap_or_default();
                                            Self::game_menu(
                                                menu,
                                                window,
                                                cx,
                                                &menu_game,
                                                is_running,
                                                &collections,
                                                &membership,
                                                &menu_weak,
                                            )
                                        }),
                                ),
                            ),
                    )
                    .child(
                        // Cover is anchored to the action row's bottom and
                        // grows upward into the banner instead of pushing the
                        // stats area down.
                        div()
                            .absolute()
                            .right_0()
                            .bottom_0()
                            .child(self.cover_art(game, cover_w, cover_h)),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_start()
                    .flex_wrap()
                    .items_center()
                    .gap_8()
                    .pt_2()
                    .child(self.stat(
                        IconName::Calendar,
                        t!("stat.last_played"),
                        game.last_played.to_string(),
                        cx,
                    ))
                    .child(self.stat(
                        IconName::Clock,
                        t!("stat.playtime"),
                        t!("unit.hours", value = format!("{:.1}", game.playtime_hours)).to_string(),
                        cx,
                    ))
                    .child(self.stat(
                        IconName::Star,
                        t!("stat.score"),
                        if game.score > 0 {
                            t!("unit.score", score = game.score).to_string()
                        } else {
                            "—".to_string()
                        },
                        cx,
                    ))
                    .child(self.stat(
                        Self::status_icon(game.status).0,
                        t!("stat.status"),
                        game.status.label(),
                        cx,
                    )),
            );

        // Four equal-width tabs spanning the content area (vnite detail tabs).
        let tabs = TabBar::new("detail-tabs")
            .underline()
            .selected_index(self.detail_tab)
            .child(Tab::new().flex_1().label(t!("tab.overview")))
            .child(Tab::new().flex_1().label(t!("tab.record")))
            .child(Tab::new().flex_1().label(t!("common.save")))
            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                this.detail_tab = *ix;
                if *ix == 1
                    && let Some(id) = this.selected.clone()
                {
                    this.load_history(id, cx);
                }
                cx.notify();
            }));

        let content = match self.detail_tab {
            0 => self.render_overview(game, cx),
            1 => self.render_record_tab(game, cx),
            _ => empty_state(
                IconName::Save,
                t!("save.empty_title"),
                t!("save.empty_desc"),
            ),
        };

        // vnite-style hero: the wide banner sits above the header (content is
        // pushed down), fading into the page background so the title/description
        // are never covered. vnite sizes it at ~55vh; use a generous fixed height.
        let banner_block: Option<AnyElement> = Self::banner_path_for(game).map(|path| {
            let bg = cx.theme().background;
            div()
                .w_full()
                .h(px(460.0))
                .relative()
                .overflow_hidden()
                .child(img(path).w_full().h_full().object_fit(ObjectFit::Cover))
                .child(
                    // Fade only the bottom of the banner so it meets the game
                    // title below instead of leaving a long solid dark band.
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .w_full()
                        .h(px(190.0))
                        .bg(linear_gradient(
                            180.0,
                            linear_color_stop(hsla(bg.h, bg.s, bg.l, 0.0), 0.0),
                            linear_color_stop(hsla(bg.h, bg.s, bg.l, 1.0), 1.0),
                        )),
                )
                .into_any_element()
        });

        let mut page = v_flex().w_full();
        if let Some(banner) = banner_block {
            page = page.child(banner);
        }
        page = page
            .child(header)
            .child(div().w_full().px_7().child(tabs))
            .child(div().w_full().px_7().pt_4().pb_7().child(content));

        div()
            .id("game-detail")
            .size_full()
            .overflow_y_scroll()
            .child(page)
    }

    pub(super) fn render_overview(&self, game: &Game, cx: &mut Context<Self>) -> Div {
        let description: AnyElement = if game.description.trim().is_empty() {
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(t!("detail.no_description"))
                .into_any_element()
        } else {
            div()
                .text_sm()
                .line_height(relative(1.7))
                .child(game.description.clone())
                .into_any_element()
        };

        let tags: AnyElement = if game.tags.is_empty() {
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(t!("detail.no_tags"))
                .into_any_element()
        } else {
            let mut row = h_flex().flex_wrap().gap_2();
            for tag in &game.tags {
                let tag_value = tag.clone();
                row = row.child(
                    div()
                        .id(SharedString::from(format!("tag-{tag_value}")))
                        .px_2()
                        .py_0p5()
                        .rounded_full()
                        .bg(cx.theme().secondary)
                        .text_xs()
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.75))
                        .child(tag.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_filter(
                                Some(GameFilter {
                                    field: FilterField::Tag,
                                    value: tag_value.clone(),
                                }),
                                cx,
                            );
                            this.go_home(cx);
                        })),
                );
            }
            row.into_any_element()
        };

        let related: AnyElement =
            if game.source.eq_ignore_ascii_case("DLsite") && !game.id.is_empty() {
                v_flex()
                    .gap_1()
                    .child(site_row(format!("DLsite — {}", game.id)))
                    .into_any_element()
            } else if !game.source.trim().is_empty() && !game.source.eq_ignore_ascii_case("Local") {
                v_flex()
                    .gap_1()
                    .child(site_row(game.source.clone()))
                    .into_any_element()
            } else {
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("detail.no_related"))
                    .into_any_element()
            };

        // Information card (vnite Overview §Information): a label/value grid.
        // vnite uses `grid-cols-[auto_1fr]` so every value is always visible;
        // the shared DescriptionList (3 fixed columns, 120px labels) clipped
        // values inside the old narrow side panel, so build the rows directly.
        let info = v_flex()
            .gap_2()
            .child(Self::info_row(
                t!("detail.original_name"),
                game.original_name.clone(),
                cx,
            ))
            .child(Self::info_row(
                t!("properties.developer").to_string(),
                game.developer.clone(),
                cx,
            ))
            .child(Self::info_row(
                t!("properties.release_date").to_string(),
                game.release_date.clone(),
                cx,
            ))
            .child(Self::info_row(
                t!("properties.source"),
                game.source.clone(),
                cx,
            ))
            .child(Self::info_row(
                t!("properties.executable").to_string(),
                if game.exe_path.trim().is_empty() {
                    t!("properties.auto_detect").to_string()
                } else {
                    game.exe_path.clone()
                },
                cx,
            ))
            .child(Self::info_row(t!("stat.status"), game.status.label(), cx))
            .child(Self::info_row(
                t!("stat.playtime"),
                t!("unit.hours", value = format!("{:.1}", game.playtime_hours)).to_string(),
                cx,
            ));

        // vnite Overview layout: a 3:1 two-column grid. The wide left column
        // holds Description + Tags; the narrow right column holds Information +
        // Related sites (vnite: `grid-cols-1 lg:grid-cols-4` with the left span
        // 3 and the right span 1). Each side is its own vertical stack.
        h_flex()
            .w_full()
            .items_start()
            .gap_5()
            .child(
                v_flex()
                    .flex_grow(3.0)
                    .flex_basis(relative(0.0))
                    .min_w_0()
                    .gap_5()
                    .child(
                        GroupBox::new()
                            .title(t!("properties.description"))
                            .child(description),
                    )
                    .child(GroupBox::new().title(t!("properties.tags")).child(tags)),
            )
            .child(
                v_flex()
                    .flex_grow(1.0)
                    .flex_basis(relative(0.0))
                    .min_w_0()
                    .gap_5()
                    .child(GroupBox::new().title(t!("common.information")).child(info))
                    .child(GroupBox::new().title(t!("detail.related")).child(related)),
            )
    }

    /// One label/value row for the Information card (vnite `grid-cols-[auto_1fr]`).
    pub(super) fn info_row(label: impl Into<SharedString>, value: String, cx: &App) -> Div {
        let label: SharedString = label.into();
        let shown = if value.trim().is_empty() {
            "—".to_string()
        } else {
            value
        };
        h_flex()
            .w_full()
            .items_start()
            .gap_3()
            .child(
                div()
                    .w(px(120.0))
                    .flex_shrink_0()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(label),
            )
            .child(div().flex_1().min_w_0().text_sm().child(shown))
    }

    /// Vibrant chart palette for grouping bars by year / month blocks.
    fn chart_palette(cx: &App) -> [Hsla; 6] {
        let theme = cx.theme();
        [
            theme.primary,
            theme.green,
            theme.warning,
            theme.magenta,
            theme.cyan,
            theme.red,
        ]
    }

    pub(super) fn render_record_tab(&self, game: &Game, cx: &App) -> Div {
        let Some(sessions) = self.history.get(&game.id) else {
            return empty_state(
                IconName::Clock,
                t!("record.loading"),
                t!("record.loading_desc"),
            );
        };

        // vnite aggregates record.dailyPlayTimes by day; do the same from our
        // session rows (local date of the session start).
        let mut per_day: std::collections::BTreeMap<chrono::NaiveDate, i64> =
            std::collections::BTreeMap::new();
        for session in sessions {
            if session.duration_secs <= 0 {
                continue;
            }
            if let Ok(started) = chrono::DateTime::parse_from_rfc3339(&session.started_at) {
                let date = started.with_timezone(&chrono::Local).date_naive();
                *per_day.entry(date).or_insert(0) += session.duration_secs;
            }
        }
        if per_day.is_empty() {
            return empty_state(
                IconName::Clock,
                t!("record.no_data"),
                t!("record.no_data_desc"),
            );
        }

        let days: Vec<(chrono::NaiveDate, i64)> = per_day.into_iter().collect();
        let play_days = days.len();
        let total: i64 = days.iter().map(|(_, secs)| *secs).sum();
        let average = total / play_days as i64;
        let (best_date, best_secs) = days
            .iter()
            .max_by_key(|(_, secs)| *secs)
            .cloned()
            .expect("days is non-empty");
        let first = days.first().map(|(date, _)| *date).unwrap_or(best_date);
        let last = days.last().map(|(date, _)| *date).unwrap_or(best_date);

        let record_card = GroupBox::new().title(t!("tab.record")).child(
            v_flex()
                .w_full()
                .gap_1p5()
                .child(
                    div().text_sm().child(
                        t!(
                            "record.summary",
                            total = format_duration(total),
                            days = play_days,
                            average = format_duration(average)
                        )
                        .to_string(),
                    ),
                )
                .child(
                    div().text_sm().child(
                        t!(
                            "record.most_immersed",
                            date = best_date.format("%Y-%m-%d").to_string(),
                            duration = format_duration(best_secs)
                        )
                        .to_string(),
                    ),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(
                            t!(
                                "record.first_last",
                                first = first.format("%Y-%m-%d").to_string(),
                                last = last.format("%Y-%m-%d").to_string()
                            )
                            .to_string(),
                        ),
                ),
        );

        // vnite's ChartCard: date range + optional minimum minutes (day view).
        let parse_date =
            |text: &str| chrono::NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").ok();
        let start_text = self.record_start.trim();
        let end_text = self.record_end.trim();
        let start_filter = parse_date(start_text);
        let end_filter = parse_date(end_text);
        let start = start_filter.unwrap_or(first);
        let end = end_filter.unwrap_or(last);

        let mut help: Option<String> = None;
        if !start_text.is_empty() && start_filter.is_none() {
            help = Some(t!("record.invalid_start").to_string());
        } else if !end_text.is_empty() && end_filter.is_none() {
            help = Some(t!("record.invalid_end").to_string());
        } else if start > end {
            help = Some(t!("record.start_after_end").to_string());
        } else if start < first || end > last {
            help = Some(
                t!(
                    "record.available_range",
                    first = first.format("%Y-%m-%d").to_string(),
                    last = last.format("%Y-%m-%d").to_string()
                )
                .to_string(),
            );
        }

        let in_range: Vec<(chrono::NaiveDate, i64)> = days
            .iter()
            .filter(|(date, _)| *date >= start && *date <= end)
            .cloned()
            .collect();
        let range_days = in_range.len();
        let range_months = in_range
            .iter()
            .map(|(date, _)| (chrono::Datelike::year(date), chrono::Datelike::month(date)))
            .collect::<HashSet<_>>()
            .len();
        let by_month = range_days > 60 || (range_days > 30 && range_months > 3);

        let min_minutes: f64 = self
            .record_min
            .trim()
            .parse::<f64>()
            .unwrap_or(0.0)
            .max(0.0);

        let mut points: Vec<RecordChartPoint> = Vec::new();
        let mut group = 0usize;
        let mut group_labels: Vec<String> = Vec::new();
        if by_month {
            let mut months: std::collections::BTreeMap<(i32, u32), i64> =
                std::collections::BTreeMap::new();
            for (date, secs) in &in_range {
                *months
                    .entry((chrono::Datelike::year(date), chrono::Datelike::month(date)))
                    .or_insert(0) += secs;
            }
            let mut last_year: Option<i32> = None;
            for ((year, month), secs) in months {
                if last_year != Some(year) {
                    if last_year.is_some() {
                        group += 1;
                    }
                    group_labels.push(year.to_string());
                    last_year = Some(year);
                }
                points.push(RecordChartPoint {
                    label: format!("{year}-{month:02}"),
                    minutes: secs as f64 / 60.0,
                    group,
                });
            }
        } else {
            let mut last_month: Option<(i32, u32)> = None;
            for (date, secs) in &in_range {
                // vnite's `minMinutes` filter applies to the daily view only.
                if (*secs as f64 / 60.0) <= min_minutes {
                    continue;
                }
                let month = (chrono::Datelike::year(date), chrono::Datelike::month(date));
                if last_month != Some(month) {
                    if last_month.is_some() {
                        group += 1;
                    }
                    group_labels.push(format!("{:04}-{:02}", month.0, month.1));
                    last_month = Some(month);
                }
                points.push(RecordChartPoint {
                    label: date.format("%m-%d").to_string(),
                    minutes: *secs as f64 / 60.0,
                    group,
                });
            }
        }

        let palette = Self::chart_palette(cx);
        let legend: AnyElement = if group_labels.len() > 1 {
            let mut row = h_flex().flex_wrap().items_center().gap_3();
            for (ix, label) in group_labels.iter().enumerate() {
                row = row.child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .size(px(8.0))
                                .rounded_full()
                                .bg(palette[ix % palette.len()]),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(label.clone()),
                        ),
                );
            }
            row.into_any_element()
        } else {
            div().into_any_element()
        };

        let mut filters = h_flex()
            .items_center()
            .gap_2()
            .child(
                DatePicker::new(&self.record_start_picker)
                    .placeholder(t!("record.from"))
                    .cleanable(true)
                    .w(px(150.0)),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("–"),
            )
            .child(
                DatePicker::new(&self.record_end_picker)
                    .placeholder(t!("record.to"))
                    .cleanable(true)
                    .w(px(150.0)),
            );
        if !by_month {
            filters = filters
                .child(div().w(px(1.0)).h(px(22.0)).bg(cx.theme().border))
                .child(Input::new(&self.record_min_input).w(px(76.0)))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(t!("record.min_per_day")),
                );
        }

        let message = help.or_else(|| {
            if in_range.is_empty() {
                Some(t!("record.no_range_data").to_string())
            } else if points.is_empty() {
                Some(t!("record.no_days_min").to_string())
            } else {
                None
            }
        });

        let chart_body: AnyElement = if let Some(message) = message {
            div()
                .w_full()
                .py_6()
                .flex()
                .justify_center()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(message)
                .into_any_element()
        } else {
            let settings = crate::settings::Settings::load();
            let bar_width = if by_month { 40.0 } else { 12.0 };
            let tick_labels = points.len().clamp(2, 12);
            div()
                .w_full()
                .h(px(220.0))
                .child(
                    BarChart::new(points)
                        .id("detail-playtime")
                        .band(|point: &RecordChartPoint| point.label.clone())
                        .value(|point: &RecordChartPoint| point.minutes)
                        .label(|point: &RecordChartPoint| point.label.clone())
                        .fill(move |point: &RecordChartPoint, _, _, _| {
                            palette[point.group % palette.len()]
                        })
                        .corner_radii(Corners::all(px(3.0)))
                        .max_band_width(px(bar_width))
                        .value_axis(true)
                        .value_tick_count(4)
                        .value_tick_format(|minutes| format_chart_minutes(minutes))
                        .grid(true)
                        .grid_dashed(true)
                        .band_tick_count(tick_labels)
                        .tooltip_title(|point: &RecordChartPoint| point.label.clone().into())
                        .tooltip_value(|_: &RecordChartPoint, minutes| {
                            format_chart_minutes(minutes).into()
                        })
                        .interactive(settings.chart_interactions_enabled)
                        .appear(settings.animations_enabled),
                )
                .into_any_element()
        };

        let chart_card = GroupBox::new().title(t!("record.chart_title")).child(
            v_flex()
                .w_full()
                .gap_3()
                .child(filters)
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(
                            t!(
                                "record.chart_footer",
                                start = start.format("%Y-%m-%d").to_string(),
                                end = end.format("%Y-%m-%d").to_string(),
                                unit = if by_month {
                                    t!("record.month").to_string()
                                } else {
                                    t!("record.day").to_string()
                                },
                                first = first.format("%Y-%m-%d").to_string(),
                                last = last.format("%Y-%m-%d").to_string()
                            )
                            .to_string(),
                        ),
                )
                .child(legend)
                .child(chart_body),
        );

        v_flex()
            .w_full()
            .gap_5()
            .child(record_card)
            .child(chart_card)
    }
}
