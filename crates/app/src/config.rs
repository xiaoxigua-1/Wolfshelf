//! Settings page: horizontal tabs + grouped config rows (vnite layout §7).

use gpui_kit::component::{
    ActiveTheme, IndexPath, StyledExt, Theme, ThemeMode,
    button::{Button, ButtonVariants as _},
    group_box::GroupBox,
    h_flex,
    input::{Input, InputState, Textarea, TextareaState},
    select::{Select, SelectState},
    switch::Switch,
    tab::{Tab, TabBar},
    v_flex,
};
use gpui_kit::*;

pub struct ConfigView {
    pub tab: usize,
    pub launch_at_startup: bool,
    pub close_to_tray: bool,
    pub dark_mode: bool,
    pub show_recent: bool,
    pub show_playtime: bool,
    pub animations_enabled: bool,
    pub chart_interactions_enabled: bool,
    settings: crate::settings::Settings,
    bangumi_token: Entity<InputState>,
    wolf_api_url: Entity<InputState>,
    wolf_socket: Entity<InputState>,
    wolf_image: Entity<InputState>,
    language: Entity<SelectState<Vec<String>>>,
    theme_css: Entity<TextareaState>,
    scroll: ScrollHandle,
}

impl ConfigView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = crate::settings::Settings::load();
        let bangumi_token = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Optional Bangumi access token")
                .default_value(settings.bangumi_token.clone())
        });
        let language = cx.new(|cx| {
            SelectState::new(
                vec![
                    "English".to_string(),
                    "繁體中文".to_string(),
                    "简体中文".to_string(),
                    "日本語".to_string(),
                ],
                Some(IndexPath::default()),
                window,
                cx,
            )
        });
        let theme_css = cx.new(|cx| {
            TextareaState::new(window, cx).default_value(
                ":root {\n  --primary: hsl(223 42% 57%);\n  --radius: 0.625rem;\n}\n\n.dark {\n  --primary: hsl(223 45% 44%);\n}\n",
            )
        });
        let wolf_api_url = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("http://127.0.0.1:47989")
                .default_value(settings.wolf_api_url.clone())
        });
        let wolf_socket = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("${XDG_RUNTIME_DIR}/wolf/wolf.sock")
                .default_value(settings.wolf_socket.clone())
        });
        let wolf_image = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Leave empty until a galgame image exists")
                .default_value(settings.wolf_image.clone())
        });
        Self {
            tab: 0,
            launch_at_startup: settings.launch_at_startup,
            close_to_tray: settings.close_to_tray,
            dark_mode: settings.dark_mode,
            show_recent: settings.show_recent,
            show_playtime: settings.show_playtime,
            animations_enabled: settings.animations_enabled,
            chart_interactions_enabled: settings.chart_interactions_enabled,
            settings,
            bangumi_token,
            wolf_api_url,
            wolf_socket,
            wolf_image,
            language,
            theme_css,
            scroll: ScrollHandle::new(),
        }
    }

    /// Sync the current UI state into the confy-managed settings and persist.
    fn persist(&mut self, cx: &App) {
        self.settings.launch_at_startup = self.launch_at_startup;
        self.settings.close_to_tray = self.close_to_tray;
        self.settings.dark_mode = self.dark_mode;
        self.settings.show_recent = self.show_recent;
        self.settings.show_playtime = self.show_playtime;
        self.settings.animations_enabled = self.animations_enabled;
        self.settings.chart_interactions_enabled = self.chart_interactions_enabled;
        self.settings.bangumi_token = self.bangumi_token.read(cx).value().trim().to_string();
        self.settings.wolf_api_url = self.wolf_api_url.read(cx).value().trim().to_string();
        self.settings.wolf_socket = self.wolf_socket.read(cx).value().trim().to_string();
        self.settings.wolf_image = self.wolf_image.read(cx).value().trim().to_string();
        self.settings.save();
    }

    fn row(
        &self,
        label: &'static str,
        description: &'static str,
        control: impl IntoElement,
        cx: &App,
    ) -> Div {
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
            .rounded(px(6.0))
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
            .child(Tab::new().label("General"))
            .child(Tab::new().label("Appearance"))
            .child(Tab::new().label("Theme"))
            .child(Tab::new().label("Hotkeys"))
            .child(Tab::new().label("Wolf"))
            .child(Tab::new().label("Scrapers"))
            .child(Tab::new().label("About"))
            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                this.tab = *ix;
                cx.notify();
            }));

        let content: AnyElement = match self.tab {
            0 => v_flex()
                .gap_5()
                .child(
                    GroupBox::new()
                        .title("General")
                        .child(self.row(
                            "Language",
                            "Interface language",
                            div().w(px(200.0)).child(Select::new(&self.language)),
                            cx,
                        ))
                        .child(
                            self.row(
                                "Launch at startup",
                                "Start Wolfshelf when you log in",
                                Switch::new("launch-startup")
                                    .checked(self.launch_at_startup)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        this.launch_at_startup = *checked;
                                        this.persist(cx);
                                        cx.notify();
                                    })),
                                cx,
                            ),
                        )
                        .child(
                            self.row(
                                "Close to tray",
                                "Keep running in the background when the window closes",
                                Switch::new("close-tray")
                                    .checked(self.close_to_tray)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        this.close_to_tray = *checked;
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
                        .title("Appearance")
                        .child(self.row(
                            "Dark mode",
                            "Use the dark theme",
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
                                "Show recent games",
                                "Show the recent games row on the library home",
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
                                "Show playtime in list",
                                "Display total playtime next to each game",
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
                                "Enable animations",
                                "Animate chart loading, tab switches, and other motion",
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
                                "Enable chart interactions",
                                "Show tooltips and hover highlights on charts",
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
            2 => v_flex()
                .gap_5()
                .child(
                    GroupBox::new()
                        .title("Custom theme CSS")
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .pb_2()
                                .child(
                                    "Override theme tokens with CSS, like vnite's theme editor.",
                                ),
                        )
                        .child(div().h(px(300.0)).child(Textarea::new(&self.theme_css))),
                )
                .into_any_element(),
            3 => v_flex()
                .gap_5()
                .child(
                    GroupBox::new()
                        .title("Hotkeys")
                        .child(self.row(
                            "Select all games",
                            "Library page",
                            self.kbd("Ctrl+A", cx),
                            cx,
                        ))
                        .child(self.row("Clear selection", "Library page", self.kbd("Esc", cx), cx))
                        .child(self.row(
                            "Switch report tab",
                            "Records page",
                            self.kbd("Ctrl+← / →", cx),
                            cx,
                        ))
                        .child(self.row("Quit", "Global", self.kbd("Ctrl+Q", cx), cx)),
                )
                .into_any_element(),
            4 => v_flex()
                .gap_5()
                .child(
                    GroupBox::new()
                        .title("Wolf")
                        .child(self.row(
                            "Socket path",
                            "UNIX socket for the Wolf API — empty uses $XDG_RUNTIME_DIR/wolf/wolf.sock",
                            div()
                                .w(px(300.0))
                                .child(Input::new(&self.wolf_socket).cleanable(true)),
                            cx,
                        ))
                        .child(self.row(
                            "API URL",
                            "HTTP fallback when no socket is available",
                            div()
                                .w(px(300.0))
                                .child(Input::new(&self.wolf_api_url).cleanable(true)),
                            cx,
                        ))
                        .child(self.row(
                            "Launch image",
                            "Docker image used to launch games (empty until a galgame image exists)",
                            div()
                                .w(px(300.0))
                                .child(Input::new(&self.wolf_image).cleanable(true)),
                            cx,
                        ))
                        .child(
                            h_flex().justify_end().pt_2().child(
                                Button::new("save-wolf")
                                    .primary()
                                    .label("Save")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.persist(cx);
                                        cx.notify();
                                    })),
                            ),
                        ),
                )
                .into_any_element(),
            5 => v_flex()
                .gap_5()
                .child(
                    GroupBox::new()
                        .title("Bangumi")
                        .child(
                            self.row(
                                "Access token",
                                "Optional — anonymous works without it (next.bgm.tv/demo/access-token)",
                                div().w(px(280.0)).child(Input::new(&self.bangumi_token).cleanable(true)),
                                cx,
                            ),
                        )
                        .child(
                            h_flex().justify_end().pt_2().child(
                                Button::new("save-token")
                                    .primary()
                                    .label("Save")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.persist(cx);
                                        cx.notify();
                                    })),
                            ),
                        ),
                )
                .into_any_element(),
            _ => v_flex()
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
                        .child("v0.1.0 — a game library manager, built with gpui-kit"),
                )
                .into_any_element(),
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
                    .child(div().text_2xl().font_bold().child("Settings"))
                    .child(tabs)
                    .child(content),
            )
    }
}
