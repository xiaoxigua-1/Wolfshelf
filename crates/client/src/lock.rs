//! Password prompt shown after picking a user that has a password set.
//!
//! The digest lives in that user's client database; this view only asks for
//! the password and compares it. Emits [`Unlocked`] on success.

use gpui_kit::component::{
    ActiveTheme,
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

/// Emitted once the correct password has been entered.
#[derive(Clone, Debug)]
pub struct Unlocked;

impl gpui_kit::EventEmitter<Unlocked> for LockView {}
/// Emitted when the user cancels and wants to pick another user.
#[derive(Clone, Debug)]
pub struct LockCancelled;

impl gpui_kit::EventEmitter<LockCancelled> for LockView {}

pub struct LockView {
    user_name: SharedString,
    password: Entity<InputState>,
    digest: String,
    error: Option<SharedString>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl LockView {
    pub fn new(
        user_name: impl Into<SharedString>,
        digest: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(t!("config.password"))
        });
        password.update(cx, |state, cx| state.focus(window, cx));

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe(&password, |this, _, event: &InputEvent, cx| {
            // Any edit clears the previous error and re-enables the button.
            if matches!(event, InputEvent::Change) {
                this.error = None;
                cx.notify();
            }
        }));
        // Enter submits.
        subscriptions.push(cx.subscribe(&password, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.submit(cx);
            }
        }));

        Self {
            user_name: user_name.into(),
            password,
            digest,
            error: None,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let value = self.password.read(cx).value().to_string();
        if wolfshelf_core::password::verify(&self.digest, &value) {
            self.error = None;
            cx.emit(Unlocked);
        } else {
            log::info!("rejected password for {}", self.user_name);
            self.error = Some(t!("lock.wrong").into());
            cx.notify();
        }
    }
}

impl Render for LockView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::apply(window);
        let weak = cx.entity().downgrade();
        v_flex()
            .id("lock-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .child(crate::titlebar::render(
                t!("lock.title", name = self.user_name.clone()),
                None,
                move |_, cx| {
                    // Closing from the title bar behaves like cancelling.
                    if let Some(lock) = weak.upgrade() {
                        lock.update(cx, |_, cx| cx.emit(LockCancelled));
                    }
                },
                cx,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .justify_center()
                    .gap_4()
                    .child(
                        div()
                            .w(crate::ui::scaled(280.0))
                            .child(Input::new(&self.password)),
                    )
                    .when_some(self.error.clone(), |this, error| {
                        this.child(div().text_sm().text_color(cx.theme().danger).child(error))
                    })
                    .child(
                        gpui_kit::component::h_flex()
                            .gap_2()
                            .child(
                                Button::new("lock-cancel")
                                    .ghost()
                                    .label(t!("common.cancel"))
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(LockCancelled))),
                            )
                            .child(
                                Button::new("lock-unlock")
                                    .primary()
                                    .label(t!("lock.unlock"))
                                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
                            ),
                    ),
            )
    }
}
