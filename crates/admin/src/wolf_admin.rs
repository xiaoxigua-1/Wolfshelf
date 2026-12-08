//! Wolf administration: apps, lobbies, sessions and image availability.

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, StyledExt,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::{InteractiveElement as _, *};
use rust_i18n::t;
use wolf_api::{Runner, StopLobbyEvent};
use wolfshelf_core::settings::AdminSettings;
use wolfshelf_ui::empty_state;

#[derive(Default, Clone)]
struct WolfSnapshot {
    reachable: bool,
    image_ok: bool,
    apps: Vec<String>,
    lobbies: Vec<(String, String, String)>,
    sessions: Vec<String>,
}

pub struct WolfAdminView {
    snapshot: WolfSnapshot,
    loading: bool,
    scroll: ScrollHandle,
}

impl WolfAdminView {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            snapshot: WolfSnapshot::default(),
            loading: true,
            scroll: ScrollHandle::new(),
        };
        view.reload(cx);
        view
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        let settings = AdminSettings::load();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let snapshot = cx
                .background_spawn(async move {
                    wolfshelf_core::runtime::block_on(async move {
                        let mut snapshot = WolfSnapshot::default();
                        let client = match wolfshelf_core::wolf::admin_client(&settings) {
                            Ok(client) => client,
                            Err(err) => {
                                log::warn!("wolf admin: {err}");
                                return snapshot;
                            }
                        };
                        snapshot.reachable = true;
                        if let Ok(apps) = client.list_apps().await {
                            snapshot.image_ok = !settings.wolf_image.trim().is_empty()
                                && client
                                    .inspect_image(settings.wolf_image.trim())
                                    .await
                                    .is_ok();
                            snapshot.apps = apps
                                .into_iter()
                                .map(|app| match app.runner {
                                    Runner::Docker { image, .. } => {
                                        format!("{} — {}", app.title, image)
                                    }
                                    Runner::Process { run_cmd } => {
                                        format!("{} — {}", app.title, run_cmd)
                                    }
                                })
                                .collect();
                        }
                        if let Ok(lobbies) = client.list_lobbies().await {
                            snapshot.lobbies = lobbies
                                .into_iter()
                                .map(|lobby| {
                                    let runner = match lobby.runner {
                                        Runner::Docker { name, .. } => name,
                                        Runner::Process { run_cmd } => run_cmd,
                                    };
                                    (lobby.id, lobby.name, runner)
                                })
                                .collect();
                        }
                        if let Ok(sessions) = client.list_sessions().await {
                            snapshot.sessions = sessions
                                .into_iter()
                                .map(|session| {
                                    format!(
                                        "{} × {} @ {}Hz",
                                        session.video_width,
                                        session.video_height,
                                        session.video_refresh_rate
                                    )
                                })
                                .collect();
                        }
                        snapshot
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.snapshot = snapshot;
                this.loading = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn stop_lobby(&mut self, lobby_id: String, cx: &mut Context<Self>) {
        let settings = AdminSettings::load();
        cx.spawn(async move |this, cx| {
            cx.background_spawn(async move {
                wolfshelf_core::runtime::block_on(async move {
                    if let Ok(client) = wolfshelf_core::wolf::admin_client(&settings) {
                        let _ = client
                            .stop_lobby(&StopLobbyEvent {
                                lobby_id,
                                pin: None,
                            })
                            .await;
                    }
                })
            })
            .await;
            let _ = this.update(cx, |this, cx| this.reload(cx));
        })
        .detach();
    }

    fn section(&self, title: String, rows: Vec<AnyElement>, empty: String, cx: &App) -> Div {
        let body = if rows.is_empty() {
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(empty)
                .into_any_element()
        } else {
            v_flex().gap_1().children(rows).into_any_element()
        };
        v_flex()
            .w_full()
            .gap_2()
            .border_1()
            .border_color(cx.theme().border)
            .rounded(wolfshelf_ui::scale::scaled(8.0))
            .p_3()
            .child(div().text_sm().font_semibold().child(title))
            .child(body)
    }
}

impl Render for WolfAdminView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.loading {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(t!("common.loading")),
                )
                .into_any_element();
        }

        if !self.snapshot.reachable {
            return v_flex()
                .size_full()
                .p_5()
                .child(empty_state(
                    IconName::Gamepad2,
                    t!("admin.wolf.title"),
                    t!("admin.wolf.unreachable"),
                ))
                .into_any_element();
        }

        let app_rows: Vec<AnyElement> = self
            .snapshot
            .apps
            .iter()
            .map(|app| {
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(app.clone())
                    .into_any_element()
            })
            .collect();

        let lobby_rows: Vec<AnyElement> = self
            .snapshot
            .lobbies
            .iter()
            .map(|(id, name, runner)| {
                let lobby_id = id.clone();
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .child(format!("{name} — {runner}")),
                    )
                    .child(
                        Button::new(SharedString::from(format!("stop-lobby-{id}")))
                            .ghost()
                            .label(t!("admin.wolf.stop_lobby"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.stop_lobby(lobby_id.clone(), cx);
                            })),
                    )
                    .into_any_element()
            })
            .collect();

        let session_rows: Vec<AnyElement> = self
            .snapshot
            .sessions
            .iter()
            .map(|session| {
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(session.clone())
                    .into_any_element()
            })
            .collect();

        let image_status = if self.snapshot.image_ok {
            t!("admin.wolf.image_ok").to_string()
        } else {
            t!("admin.wolf.image_missing").to_string()
        };
        let image_color = if self.snapshot.image_ok {
            cx.theme().success
        } else {
            cx.theme().danger
        };

        v_flex()
            .id("admin-wolf")
            .size_full()
            .p_5()
            .gap_3()
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_xl().font_bold().child(t!("admin.wolf.title")))
                    .child(
                        Button::new("wolf-refresh")
                            .outline()
                            .icon(IconName::Repeat)
                            .label(t!("admin.wolf.refresh"))
                            .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(t!("admin.wolf.image")),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_medium()
                            .text_color(image_color)
                            .child(image_status),
                    ),
            )
            .child(
                div()
                    .id("admin-wolf-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(
                        v_flex()
                            .w_full()
                            .gap_3()
                            .child(self.section(
                                t!("admin.wolf.apps").to_string(),
                                app_rows,
                                t!("admin.wolf.empty_apps").to_string(),
                                cx,
                            ))
                            .child(self.section(
                                t!("admin.wolf.lobbies").to_string(),
                                lobby_rows,
                                t!("admin.wolf.empty_lobbies").to_string(),
                                cx,
                            ))
                            .child(self.section(
                                t!("admin.wolf.sessions").to_string(),
                                session_rows,
                                t!("admin.wolf.empty_sessions").to_string(),
                                cx,
                            )),
                    ),
            )
            .into_any_element()
    }
}
