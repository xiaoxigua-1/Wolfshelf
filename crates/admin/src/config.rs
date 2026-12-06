//! Management settings: Wolf connection and scraper credentials.

use gpui_kit::component::{
    ActiveTheme, IndexPath, StyledExt,
    button::{Button, ButtonVariants as _},
    group_box::GroupBox,
    h_flex,
    input::{Input, InputState},
    select::{Select, SelectEvent, SelectState},
    tab::{Tab, TabBar},
    v_flex,
};
use gpui_kit::{InteractiveElement as _, *};
use rust_i18n::t;
use wolfshelf_core::settings::{AdminSettings, Settings};

pub struct AdminConfigView {
    tab: usize,
    admin: AdminSettings,
    bangumi_token: Entity<InputState>,
    wolf_api_url: Entity<InputState>,
    wolf_socket: Entity<InputState>,
    wolf_image: Entity<InputState>,
    language: Entity<SelectState<Vec<String>>>,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl AdminConfigView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let admin = AdminSettings::load();
        let bangumi_token = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("config.bangumi_placeholder"))
                .default_value(admin.bangumi_token.clone())
        });
        let wolf_api_url = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("http://127.0.0.1:47989")
                .default_value(admin.wolf_api_url.clone())
        });
        let wolf_socket = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("config.wolf_socket_placeholder"))
                .default_value(admin.wolf_socket.clone())
        });
        let wolf_image = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("config.wolf_image_placeholder"))
                .default_value(admin.wolf_image.clone())
        });

        let languages = vec![
            "English".to_string(),
            "繁體中文".to_string(),
            "简体中文".to_string(),
            "日本語".to_string(),
        ];
        let client_settings = Settings::load();
        let language_index = languages
            .iter()
            .position(|l| *l == client_settings.language)
            .unwrap_or(0);
        let language = cx.new(|cx| {
            SelectState::new(languages, Some(IndexPath::new(language_index)), window, cx)
        });
        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe(
            &language,
            |this, _, event: &SelectEvent<Vec<String>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    // The language lives in the browse app's settings file.
                    let mut settings = Settings::load();
                    settings.language = value.clone();
                    settings.save();
                    this.admin.language = value.clone();
                    this.admin.save();
                    rust_i18n::set_locale(Settings::locale_code(value));
                    cx.refresh_windows();
                    cx.notify();
                }
            },
        ));

        Self {
            tab: 0,
            admin,
            bangumi_token,
            wolf_api_url,
            wolf_socket,
            wolf_image,
            language,
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    fn persist(&mut self, cx: &App) {
        self.admin.bangumi_token = self.bangumi_token.read(cx).value().trim().to_string();
        self.admin.wolf_api_url = self.wolf_api_url.read(cx).value().trim().to_string();
        self.admin.wolf_socket = self.wolf_socket.read(cx).value().trim().to_string();
        self.admin.wolf_image = self.wolf_image.read(cx).value().trim().to_string();
        self.admin.save();
    }

    fn row(
        &self,
        label: impl Into<SharedString>,
        description: impl Into<SharedString>,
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
                    .gap_1()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().font_medium().child(label.into()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(description.into()),
                    ),
            )
            .child(control)
    }
}

impl Render for AdminConfigView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = TabBar::new("admin-config-tabs")
            .underline()
            .selected_index(self.tab)
            .child(Tab::new().label(t!("config.tab.wolf")))
            .child(Tab::new().label(t!("config.tab.scrapers")))
            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                this.tab = *ix;
                cx.notify();
            }));

        let content: AnyElement = match self.tab {
            0 => v_flex()
                .gap_5()
                .child(
                    GroupBox::new()
                        .title(t!("config.tab.wolf"))
                        .child(
                            self.row(
                                t!("config.wolf_socket"),
                                t!("config.wolf_socket_desc"),
                                div()
                                    .w(px(300.0))
                                    .child(Input::new(&self.wolf_socket).cleanable(true)),
                                cx,
                            ),
                        )
                        .child(
                            self.row(
                                t!("config.wolf_api"),
                                t!("config.wolf_api_desc"),
                                div()
                                    .w(px(300.0))
                                    .child(Input::new(&self.wolf_api_url).cleanable(true)),
                                cx,
                            ),
                        )
                        .child(
                            self.row(
                                t!("config.wolf_image"),
                                t!("config.wolf_image_desc"),
                                div()
                                    .w(px(300.0))
                                    .child(Input::new(&self.wolf_image).cleanable(true)),
                                cx,
                            ),
                        )
                        .child(
                            h_flex().justify_end().pt_2().child(
                                Button::new("admin-save-wolf")
                                    .primary()
                                    .label(t!("common.save"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.persist(cx);
                                        cx.notify();
                                    })),
                            ),
                        ),
                )
                .into_any_element(),
            _ => v_flex()
                .gap_5()
                .child(
                    GroupBox::new()
                        .title(t!("config.bangumi"))
                        .child(
                            self.row(
                                t!("config.bangumi_token"),
                                t!("config.bangumi_token_desc"),
                                div()
                                    .w(px(280.0))
                                    .child(Input::new(&self.bangumi_token).cleanable(true)),
                                cx,
                            ),
                        )
                        .child(self.row(
                            t!("config.language"),
                            t!("config.language_desc"),
                            div().w(px(200.0)).child(Select::new(&self.language)),
                            cx,
                        ))
                        .child(
                            h_flex().justify_end().pt_2().child(
                                Button::new("admin-save-token")
                                    .primary()
                                    .label(t!("common.save"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.persist(cx);
                                        cx.notify();
                                    })),
                            ),
                        ),
                )
                .into_any_element(),
        };

        div()
            .id("admin-config")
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
