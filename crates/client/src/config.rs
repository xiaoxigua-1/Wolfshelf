//! Settings page: horizontal tabs + grouped config rows (vnite layout §7).

use gpui_kit::component::{
    ActiveTheme, IndexPath, StyledExt, Theme, ThemeMode,
    group_box::GroupBox,
    h_flex,
    input::{Textarea, TextareaState},
    select::{Select, SelectEvent, SelectState},
    switch::Switch,
    tab::{Tab, TabBar},
    v_flex,
};
use gpui_kit::*;
use rust_i18n::t;

pub struct ConfigView {
    pub tab: usize,
    pub dark_mode: bool,
    pub show_recent: bool,
    pub show_playtime: bool,
    pub animations_enabled: bool,
    pub chart_interactions_enabled: bool,
    settings: crate::settings::Settings,
    language: Entity<SelectState<Vec<String>>>,
    theme_css: Entity<TextareaState>,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl ConfigView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = crate::settings::Settings::load();
        let languages = vec![
            "English".to_string(),
            "繁體中文".to_string(),
            "简体中文".to_string(),
            "日本語".to_string(),
        ];
        let language_index = languages
            .iter()
            .position(|l| *l == settings.language)
            .unwrap_or(0);
        let language = cx.new(|cx| {
            SelectState::new(languages, Some(IndexPath::new(language_index)), window, cx)
        });
        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe(
            &language,
            |this, _, event: &SelectEvent<Vec<String>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.settings.language = value.clone();
                    rust_i18n::set_locale(crate::settings::Settings::locale_code(value));
                    this.settings.save();
                    cx.refresh_windows();
                    cx.notify();
                }
            },
        ));
        let theme_css = cx.new(|cx| {
            TextareaState::new(window, cx).default_value(
                ":root {\n  --primary: hsl(223 42% 57%);\n  --radius: 0.625rem;\n}\n\n.dark {\n  --primary: hsl(223 45% 44%);\n}\n",
            )
        });
        Self {
            tab: 0,
            dark_mode: settings.dark_mode,
            show_recent: settings.show_recent,
            show_playtime: settings.show_playtime,
            animations_enabled: settings.animations_enabled,
            chart_interactions_enabled: settings.chart_interactions_enabled,
            settings,
            language,
            theme_css,
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    /// Sync the current UI state into the confy-managed settings and persist.
    fn persist(&mut self, cx: &App) {
        self.settings.dark_mode = self.dark_mode;
        self.settings.show_recent = self.show_recent;
        self.settings.show_playtime = self.show_playtime;
        self.settings.animations_enabled = self.animations_enabled;
        self.settings.chart_interactions_enabled = self.chart_interactions_enabled;
        self.settings.language = self
            .language
            .read(cx)
            .selected_value()
            .cloned()
            .unwrap_or_else(|| "English".to_string());
        self.settings.save();
    }

    fn row(
        &self,
        label: impl Into<SharedString>,
        description: impl Into<SharedString>,
        control: impl IntoElement,
        cx: &App,
    ) -> Div {
        let label: SharedString = label.into();
        let description: SharedString = description.into();
        h_flex()
            .justify_between()
            .items_center()
            .gap_4()
            .py_2()
            .child(
                v_flex()
                    .gap_0p5()
                    .child(div().text_sm().child(label))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(description),
                    ),
            )
            .child(control)
    }

    fn kbd(&self, keys: &'static str, cx: &App) -> Div {
        div()
            .px_2()
            .py_0p5()
            .rounded(crate::ui::scaled(6.0))
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().secondary)
            .text_xs()
            .font_family("monospace")
            .child(keys)
    }
}

impl Render for ConfigView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = TabBar::new("config-tabs")
            .underline()
            .selected_index(self.tab)
            .child(Tab::new().label(t!("config.tab.appearance")))
            .child(Tab::new().label(t!("config.tab.theme")))
            .child(Tab::new().label(t!("config.tab.hotkeys")))
            .child(Tab::new().label(t!("config.tab.about")))
            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                this.tab = *ix;
                cx.notify();
            }));

        let content: AnyElement = match self.tab {
            0 => v_flex()
                .gap_5()
                .child(
                    GroupBox::new()
                        .title(t!("config.tab.appearance"))
                        .child(
                            self.row(
                                t!("config.language"),
                                t!("config.client_language_desc"),
                                div()
                                    .w(crate::ui::scaled(200.0))
                                    .child(Select::new(&self.language)),
                                cx,
                            ),
                        )
                        .child(self.row(
                            t!("config.dark_mode"),
                            t!("config.dark_mode_desc"),
                            Switch::new("dark-mode").checked(self.dark_mode).on_change(
                                cx.listener(|this, checked: &bool, _, cx| {
                                    this.dark_mode = *checked;
                                    this.persist(cx);
                                    Theme::change(
                                        if *checked {
                                            ThemeMode::Dark
                                        } else {
                                            ThemeMode::Light
                                        },
                                        None,
                                        cx,
                                    );
                                    cx.notify();
                                }),
                            ),
                            cx,
                        ))
                        .child(
                            self.row(
                                t!("config.show_recent"),
                                t!("config.show_recent_desc"),
                                Switch::new("show-recent")
                                    .checked(self.show_recent)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        this.show_recent = *checked;
                                        this.persist(cx);
                                        cx.notify();
                                    })),
                                cx,
                            ),
                        )
                        .child(
                            self.row(
                                t!("config.show_playtime"),
                                t!("config.show_playtime_desc"),
                                Switch::new("show-playtime")
                                    .checked(self.show_playtime)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        this.show_playtime = *checked;
                                        this.persist(cx);
                                        cx.notify();
                                    })),
                                cx,
                            ),
                        )
                        .child(
                            self.row(
                                t!("config.animations"),
                                t!("config.animations_desc"),
                                Switch::new("animations")
                                    .checked(self.animations_enabled)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        this.animations_enabled = *checked;
                                        cx.set_reduce_motion(!*checked);
                                        this.persist(cx);
                                        cx.notify();
                                    })),
                                cx,
                            ),
                        )
                        .child(
                            self.row(
                                t!("config.chart_interactions"),
                                t!("config.chart_interactions_desc"),
                                Switch::new("chart-interactions")
                                    .checked(self.chart_interactions_enabled)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        this.chart_interactions_enabled = *checked;
                                        this.persist(cx);
                                        cx.notify();
                                    })),
                                cx,
                            ),
                        ),
                )
                .into_any_element(),
            1 => v_flex()
                .gap_5()
                .child(
                    GroupBox::new()
                        .title(t!("config.custom_css"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .pb_2()
                                .child(t!("config.custom_css_desc")),
                        )
                        .child(
                            div()
                                .h(crate::ui::scaled(300.0))
                                .child(Textarea::new(&self.theme_css)),
                        ),
                )
                .into_any_element(),
            2 => v_flex()
                .gap_5()
                .child(
                    GroupBox::new()
                        .title(t!("config.tab.hotkeys"))
                        .child(self.row(
                            t!("config.hotkey_select_all"),
                            t!("config.library_page"),
                            self.kbd("Ctrl+A", cx),
                            cx,
                        ))
                        .child(self.row(
                            t!("config.hotkey_clear_selection"),
                            t!("config.library_page"),
                            self.kbd("Esc", cx),
                            cx,
                        ))
                        .child(self.row(
                            t!("config.hotkey_switch_tab"),
                            t!("config.records_page"),
                            self.kbd("Ctrl+← / →", cx),
                            cx,
                        ))
                        .child(self.row(
                            t!("config.hotkey_quit"),
                            t!("config.global"),
                            self.kbd("Ctrl+Q", cx),
                            cx,
                        )),
                )
                .into_any_element(),
            3 => v_flex()
                .items_center()
                .gap_2()
                .py_10()
                .child(
                    div()
                        .text_3xl()
                        .font_bold()
                        .text_color(cx.theme().primary)
                        .child("W"),
                )
                .child(div().text_xl().font_bold().child("Wolfshelf"))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(t!("config.about_tagline")),
                )
                .into_any_element(),
            _ => div().into_any_element(),
        };

        div()
            .id("config-page")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                v_flex()
                    .px_6()
                    .pt_8()
                    .pb_6()
                    .gap_5()
                    .child(div().text_2xl().font_bold().child(t!("nav.settings")))
                    .child(tabs)
                    .child(content),
            )
    }
}
