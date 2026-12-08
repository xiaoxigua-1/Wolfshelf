//! User manager: create and remove Wolf profiles (the users the client offers).

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Icon, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    dialog::DialogClose,
    h_flex,
    input::{Input, InputState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use wolfshelf_core::wolf::ManagedProfile;
use wolfshelf_ui::empty_state;

enum State {
    Loading,
    Ready(Vec<ManagedProfile>),
    Failed(String),
}

pub struct UsersView {
    state: State,
}

impl UsersView {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let view = Self {
            state: State::Loading,
        };
        view.reload(cx);
        view
    }

    /// Reload from Wolf, e.g. when the page becomes visible.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.state = State::Loading;
        self.reload(cx);
        cx.notify();
    }

    /// Fetch the profiles from Wolf.
    fn reload(&self, cx: &mut Context<Self>) {
        let settings = wolfshelf_core::settings::AdminSettings::load();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    wolfshelf_core::runtime::block_on(wolfshelf_core::wolf::list_managed_profiles(
                        &settings,
                    ))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.state = match result {
                    Ok(profiles) => State::Ready(profiles),
                    Err(err) => State::Failed(err.to_string()),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn remove(&mut self, id: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let id = id.clone();
            let name = name.clone();
            let view = view.clone();
            alert
                .title(t!("admin.users.remove_title", name = name).to_string())
                .description(t!("admin.users.remove_desc"))
                .confirm()
                .ok_text(t!("common.delete"))
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    let id = id.clone();
                    let settings = wolfshelf_core::settings::AdminSettings::load();
                    let view = view.clone();
                    let id = id.clone();
                    let id_log = id.clone();
                    cx.spawn(async move |cx| {
                        let result = cx
                            .background_spawn(async move {
                                wolfshelf_core::runtime::block_on(
                                    wolfshelf_core::wolf::remove_profile(&settings, &id),
                                )
                            })
                            .await;
                        if let Err(err) = result {
                            log::error!("failed to remove profile {id_log}: {err}");
                        }
                        let _ = view.update(cx, |this, cx| {
                            this.reload(cx);
                            cx.notify();
                        });
                    })
                    .detach();
                    true
                })
        });
    }

    fn reset_password(
        &mut self,
        id: String,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let id = id.clone();
            let name = name.clone();
            let view = view.clone();
            alert
                .title(t!("admin.users.reset_title", name = name).to_string())
                .description(t!("admin.users.reset_desc"))
                .confirm()
                .ok_text(t!("admin.users.reset"))
                .on_ok(move |_, _, cx| {
                    let id = id.clone();
                    let view = view.clone();
                    wolfshelf_core::user_store::UserSettings::update(&id, |settings| {
                        settings.password_hash = None
                    });
                    let _ = view.update(cx, |this, cx| {
                        this.reload(cx);
                        cx.notify();
                    });
                    true
                })
        });
    }

    fn row(&self, profile: &ManagedProfile, cx: &mut Context<Self>) -> AnyElement {
        let initials: String = profile
            .name
            .split_whitespace()
            .take(2)
            .filter_map(|word| word.chars().next())
            .collect();
        let initials = if initials.is_empty() {
            "?".to_string()
        } else {
            initials.to_uppercase()
        };
        let id_remove = profile.id.clone();
        let name_remove = profile.name.clone();

        h_flex()
            .id(SharedString::from(format!("admin-user-{}", profile.id)))
            .w_full()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded(wolfshelf_ui::scale::scaled(6.0))
            .hover(|s| s.bg(cx.theme().secondary))
            .child(
                div()
                    .size(wolfshelf_ui::scale::scaled(32.0))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(cx.theme().primary)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .font_bold()
                    .text_color(cx.theme().primary_foreground)
                    .child(initials),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .font_medium()
                            .child(profile.name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(profile.id.clone()),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .w(wolfshelf_ui::scale::scaled(120.0))
                            .flex_shrink_0()
                            .items_center()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(if profile.has_password {
                                t!("admin.users.locked").to_string()
                            } else {
                                t!("admin.users.unlocked").to_string()
                            }),
                    )
                    .child(
                        div()
                            .w(wolfshelf_ui::scale::scaled(110.0))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(
                                t!("admin.users.collections", count = profile.collection_count)
                                    .to_string(),
                            ),
                    ),
            )
            .when(profile.has_password, |this| {
                let id = profile.id.clone();
                let name = profile.name.clone();
                this.child(
                    Button::new(SharedString::from(format!(
                        "admin-user-reset-{}",
                        profile.id
                    )))
                    .ghost()
                    .icon(IconName::LockOpen)
                    .tooltip(t!("admin.users.reset"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.reset_password(id.clone(), name.clone(), window, cx);
                    })),
                )
            })
            .child(
                Button::new(SharedString::from(format!(
                    "admin-user-remove-{}",
                    profile.id
                )))
                .ghost()
                .icon(Icon::new(IconName::Trash).text_color(cx.theme().danger))
                .tooltip(t!("admin.users.remove"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.remove(id_remove.clone(), name_remove.clone(), window, cx);
                })),
            )
            .into_any_element()
    }

    fn render_state(&self, cx: &mut Context<Self>) -> AnyElement {
        match &self.state {
            State::Loading => v_flex()
                .items_center()
                .py_16()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(t!("admin.users.loading")),
                )
                .into_any_element(),
            State::Failed(message) => v_flex()
                .items_center()
                .gap_3()
                .py_16()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(message.clone()),
                )
                .child(
                    Button::new("admin-users-retry")
                        .label(t!("common.retry"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.state = State::Loading;
                            this.reload(cx);
                            cx.notify();
                        })),
                )
                .into_any_element(),
            State::Ready(profiles) => {
                if profiles.is_empty() {
                    return empty_state(
                        IconName::Users,
                        t!("admin.users.empty"),
                        t!("admin.users.empty_desc"),
                    )
                    .into_any_element();
                }
                let rows: Vec<AnyElement> = profiles.iter().map(|p| self.row(p, cx)).collect();
                v_flex().w_full().gap_1().children(rows).into_any_element()
            }
        }
    }
}

impl Render for UsersView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("admin-users")
            .size_full()
            .p_5()
            .gap_3()
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_xl().font_bold().child(t!("admin.users.title")))
                            .child(wolfshelf_ui::count_label(
                                match &self.state {
                                    State::Ready(profiles) => profiles.len(),
                                    _ => 0,
                                },
                                cx,
                            )),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("admin-users-add")
                                    .primary()
                                    .icon(IconName::Plus)
                                    .tooltip(t!("admin.users.add"))
                                    .on_click(cx.listener(|_, _, window, cx| {
                                        open_add(cx.entity().downgrade(), window, cx)
                                    })),
                            )
                            .child(
                                Button::new("admin-users-reload")
                                    .ghost()
                                    .icon(IconName::RefreshCw)
                                    .tooltip(t!("admin.users.reload"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.state = State::Loading;
                                        this.reload(cx);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .id("admin-users-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(self.render_state(cx)),
            )
    }
}

/// Open the "add user" dialog. On success the manager list is reloaded.
fn open_add(users: WeakEntity<UsersView>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| AddUserView::new(window, cx, users));
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title(t!("admin.users.add"))
            .width(wolfshelf_ui::scale::scaled(420.0))
            .child(view.clone())
    });
}

struct AddUserView {
    name: Entity<InputState>,
    error: Option<SharedString>,
    users: WeakEntity<UsersView>,
}

impl AddUserView {
    fn new(window: &mut Window, cx: &mut Context<Self>, users: WeakEntity<UsersView>) -> Self {
        let name = cx
            .new(|cx| InputState::new(window, cx).placeholder(t!("admin.users.name_placeholder")));
        Self {
            name,
            error: None,
            users,
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.error = Some(t!("admin.users.name_required").into());
            cx.notify();
            return;
        }
        let settings = wolfshelf_core::settings::AdminSettings::load();
        let users = self.users.clone();
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    wolfshelf_core::runtime::block_on(wolfshelf_core::wolf::add_profile(
                        &settings, &name,
                    ))
                })
                .await;
            match result {
                Ok(_) => {
                    let _ = cx.update_window(handle, move |_, window, cx| {
                        let _ = users.update(cx, |users, cx| users.refresh(cx));
                        window.close_dialog(cx);
                    });
                }
                Err(err) => {
                    let _ = this.update(cx, |this, cx| {
                        this.error = Some(err.to_string().into());
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }
}

impl Render for AddUserView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_3()
            .child(Input::new(&self.name))
            .when_some(self.error.clone(), |this, error| {
                this.child(div().text_xs().text_color(cx.theme().danger).child(error))
            })
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .pt_2()
                    .child(
                        DialogClose::new().child(
                            Button::new("cancel-add-user")
                                .label(t!("common.cancel"))
                                .outline(),
                        ),
                    )
                    .child(
                        Button::new("confirm-add-user")
                            .primary()
                            .label(t!("admin.users.add"))
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
    }
}
