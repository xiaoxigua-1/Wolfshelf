//! Record page: playtime statistics (vnite layout §6).

use std::time::Duration;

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
}

impl RecordView {
    pub fn new(_: &mut Window, _: &mut Context<Self>) -> Self {
        Self {
            tab: 0,
            scroll: ScrollHandle::new(),
        }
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
            // Time-based reports need recorded play history (not yet captured).
            _ => crate::library::empty_state(
                IconName::ChartColumn,
                "No play history yet",
                "This report will be generated from your recorded gaming sessions.",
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
