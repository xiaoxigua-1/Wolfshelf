//! Window root: the Wolf-profile picker shown before the library, then the
//! main shell once a profile has been chosen.

use gpui_kit::component::{
    ActiveTheme, StyledExt as _,
    button::Button,
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use wolfshelf_core::wolf::UserProfile;

use crate::shell::WolfshelfApp;

/// Emitted when the user clicks one of the profile cards.
#[derive(Clone, Debug)]
pub struct ProfileChosen(pub UserProfile);

/// Emitted when the user closes the picker (top-right button).
#[derive(Clone, Debug)]
pub struct ProfilePickerClosed;

impl gpui_kit::EventEmitter<ProfileChosen> for ProfileView {}
/// Emitted when a locked user's password has been verified.
#[derive(Clone, Debug)]
pub struct ProfileUnlocked;

impl gpui_kit::EventEmitter<ProfileUnlocked> for ProfileView {}

/// The user whose password is being asked for.
struct LockedUser {
    profile: UserProfile,
    digest: String,
}
impl gpui_kit::EventEmitter<ProfilePickerClosed> for ProfileView {}

/// What the picker is doing right now.
enum PickerStage {
    Loading,
    Ready(Vec<UserProfile>),
    Failed(String),
}

pub struct ProfileView {
    stage: PickerStage,
    /// Set when the picked user has a password; only that user is shown.
    locked: Option<LockedUser>,
    password: Entity<InputState>,
    error: Option<SharedString>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

/// Sizes derived from the viewport so the cards scale with the resolution.
struct CardMetrics {
    card_width: f32,
    card_height: f32,
    card_padding: f32,
    avatar: f32,
    name_text: f32,
    initial_text: f32,
    gap: f32,
}

impl CardMetrics {
    /// Design sizes at 1080p, scaled with the UI so the cards look the same on
    /// a 720p and a 4K stream.
    fn scaled() -> Self {
        let scale = crate::ui::current_factor();
        let s = |v: f32| v * scale;
        let card_width = s(220.0);
        Self {
            card_width,
            card_height: s(330.0),
            card_padding: s(22.0),
            avatar: s(110.0),
            name_text: s(18.0),
            initial_text: s(40.0),
            gap: s(18.0),
        }
    }
}

impl ProfileView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(t!("config.password"))
        });
        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe(
            &password,
            |this, _, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.error = None;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.submit_password(cx),
                _ => {}
            },
        ));
        let view = Self {
            stage: PickerStage::Loading,
            locked: None,
            password,
            error: None,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        view.load_profiles(window, cx);
        view
    }

    /// Switch to the password prompt for a locked user.
    pub fn begin_unlock(
        &mut self,
        profile: UserProfile,
        digest: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.password
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.error = None;
        self.locked = Some(LockedUser { profile, digest });
        self.password
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    /// Verify the typed password; emits [`ProfileUnlocked`] on success.
    fn submit_password(&mut self, cx: &mut Context<Self>) {
        let Some(locked) = &self.locked else {
            return;
        };
        let value = self.password.read(cx).value().to_string();
        if wolfshelf_core::password::verify(&locked.digest, &value) {
            self.error = None;
            cx.emit(ProfileUnlocked);
        } else {
            log::info!("rejected password for {}", locked.profile.name);
            self.error = Some(t!("lock.wrong").into());
            cx.notify();
        }
    }

    /// Drop the password prompt and go back to the full user list.
    pub fn clear_lock(&mut self, cx: &mut Context<Self>) {
        self.cancel_unlock(cx);
    }

    fn cancel_unlock(&mut self, cx: &mut Context<Self>) {
        self.locked = None;
        self.error = None;
        cx.notify();
    }

    fn load_profiles(&self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = crate::settings::AdminSettings::load();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    crate::runtime::block_on(crate::wolf::list_user_profiles(&settings))
                })
                .await;
            let _ = this.update_in(cx, |this, _, cx| {
                this.stage = match result {
                    Ok(profiles) if !profiles.is_empty() => PickerStage::Ready(profiles),
                    Ok(_) => PickerStage::Failed(t!("profile.none").to_string()),
                    Err(err) => PickerStage::Failed(err.to_string()),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// Show a failure message (e.g. the client database could not be opened).
    fn fail(&mut self, message: String, cx: &mut Context<Self>) {
        self.stage = PickerStage::Failed(message);
        cx.notify();
    }

    /// Re-fetch the profiles (used when coming back from the app so a profile
    /// added in Wolf meanwhile shows up).
    pub fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stage = PickerStage::Loading;
        cx.notify();
        self.load_profiles(window, cx);
    }

    fn retry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stage = PickerStage::Loading;
        cx.notify();
        self.load_profiles(window, cx);
    }

    fn profile_card(
        &self,
        profile: UserProfile,
        metrics: &CardMetrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
        let border = cx.theme().border;
        let hover_bg = cx.theme().secondary;
        let primary = cx.theme().primary;
        let primary_fg = cx.theme().primary_foreground;
        let name = profile.name.clone();
        let click_profile = profile.clone();
        let (card_width, card_height, padding, avatar, name_text, initial_text, gap) = (
            metrics.card_width,
            metrics.card_height,
            metrics.card_padding,
            metrics.avatar,
            metrics.name_text,
            metrics.initial_text,
            metrics.gap,
        );

        v_flex()
            .id(SharedString::from(format!("profile-{}", profile.id)))
            .w(px(card_width))
            .h(px(card_height))
            .gap(px(gap))
            .items_center()
            .justify_center()
            .p(px(padding))
            .rounded(crate::ui::scaled(16.0))
            .border_1()
            .border_color(border)
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg))
            .child(
                div()
                    .size(px(avatar))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(primary)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(initial_text))
                    .font_bold()
                    .text_color(primary_fg)
                    .child(initials),
            )
            .child(
                div()
                    .min_w_0()
                    .text_size(px(name_text))
                    .font_semibold()
                    .child(name),
            )
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(ProfileChosen(click_profile.clone()));
            }))
    }

    /// The locked user's card, without the click handler (they are already
    /// picked; the password field below unlocks them).
    fn locked_card(
        &self,
        locked: &LockedUser,
        metrics: &CardMetrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let profile = &locked.profile;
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
        let (card_width, card_height, padding, avatar, name_text, initial_text, gap) = (
            metrics.card_width,
            metrics.card_height,
            metrics.card_padding,
            metrics.avatar,
            metrics.name_text,
            metrics.initial_text,
            metrics.gap,
        );

        v_flex()
            .id("locked-profile-card")
            .w(px(card_width))
            // Taller than a selectable card: the password field sits at the bottom.
            .h(px(card_height + crate::ui::scaled_value(56.0)))
            .gap(px(gap))
            .items_center()
            .p(px(padding))
            .rounded(crate::ui::scaled(16.0))
            .border_1()
            .border_color(cx.theme().primary)
            // Avatar + name take the free space and stay centred.
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .items_center()
                    .justify_center()
                    .gap(px(gap))
                    .child(
                        div()
                            .size(px(avatar))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(cx.theme().primary)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(initial_text))
                            .font_bold()
                            .text_color(cx.theme().primary_foreground)
                            .child(initials),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(name_text))
                            .font_semibold()
                            .child(profile.name.clone()),
                    ),
            )
            // The password field is anchored to the bottom of the card: the user
            // is already picked, they only need to unlock it.
            .child(
                v_flex()
                    .w_full()
                    .gap_1()
                    .when_some(self.error.clone(), |this, error| {
                        this.child(div().text_xs().text_color(cx.theme().danger).child(error))
                    })
                    .child(Input::new(&self.password)),
            )
    }

    fn render_stage(&self, cx: &mut Context<Self>) -> AnyElement {
        let metrics = CardMetrics::scaled();
        if let Some(locked) = &self.locked {
            return v_flex()
                .items_center()
                .child(self.locked_card(locked, &metrics, cx))
                .into_any_element();
        }
        match &self.stage {
            PickerStage::Loading => v_flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(t!("profile.loading")),
                )
                .into_any_element(),
            PickerStage::Failed(message) => v_flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(message.clone()),
                )
                .child(
                    Button::new("profile-retry")
                        .label(t!("common.retry"))
                        .on_click(cx.listener(|this, _, window, cx| this.retry(window, cx))),
                )
                .into_any_element(),
            PickerStage::Ready(profiles) => {
                let cards: Vec<AnyElement> = profiles
                    .iter()
                    .cloned()
                    .map(|p| self.profile_card(p, &metrics, cx).into_any_element())
                    .collect();
                h_flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(metrics.gap * 1.5))
                    .children(cards)
                    .into_any_element()
            }
        }
    }
}

impl Render for ProfileView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::apply(window);
        let weak = cx.entity().downgrade();
        v_flex()
            .id("profile-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && this.locked.is_some() {
                    this.cancel_unlock(cx);
                }
            }))
            .size_full()
            .child(crate::titlebar::render(
                t!("profile.title"),
                None,
                move |_, cx| {
                    if let Some(picker) = weak.upgrade() {
                        picker.update(cx, |_, cx| cx.emit(ProfilePickerClosed));
                    }
                },
                cx,
            ))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(self.render_stage(cx)),
            )
    }
}

/// What the window is currently showing.
enum Stage {
    /// Choosing the Wolf user (and unlocking them if they have a password).
    Picker,
    /// Fully loaded app.
    App(Entity<WolfshelfApp>),
}

/// Window root: picker → (password prompt) → app. The picker stays alive so
/// the app can return to it.
pub struct Root {
    picker: Entity<ProfileView>,
    stage: Stage,
    /// While the picker asks for a password, the already-opened database of
    /// that user waits here.
    pending_db: Option<(UserProfile, sqlx::SqlitePool)>,
    focus_handle: FocusHandle,
}

impl Root {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let picker = cx.new(|cx| ProfileView::new(window, cx));
        cx.subscribe_in(
            &picker,
            window,
            |this, _, event: &ProfileChosen, window, cx| {
                if !matches!(this.stage, Stage::Picker) {
                    return;
                }
                let profile = event.0.clone();
                let (pool, hash) = match crate::shell::open_profile_db(&profile.id) {
                    Ok(opened) => opened,
                    Err(err) => {
                        log::error!("failed to open client database for {profile:?}: {err}");
                        this.picker.update(cx, |picker, cx| picker.fail(err, cx));
                        cx.notify();
                        return;
                    }
                };

                match hash {
                    Some(digest) => {
                        // The picker narrows to that user and asks for the
                        // password; the opened database waits until it verifies.
                        this.pending_db = Some((profile.clone(), pool));
                        this.picker.update(cx, |picker, cx| {
                            picker.begin_unlock(profile, digest, window, cx)
                        });
                    }
                    None => this.enter_app(&profile, pool, window, cx),
                }
                cx.notify();
            },
        )
        .detach();
        cx.subscribe_in(
            &picker,
            window,
            |this, _, _: &ProfileUnlocked, window, cx| {
                let Some((profile, pool)) = this.pending_db.take() else {
                    return;
                };
                this.enter_app(&profile, pool, window, cx);
                cx.notify();
            },
        )
        .detach();
        cx.subscribe_in(
            &picker,
            window,
            |_, _, _: &ProfilePickerClosed, window, _| {
                window.remove_window();
            },
        )
        .detach();
        Self {
            picker,
            stage: Stage::Picker,
            pending_db: None,
            focus_handle: cx.focus_handle(),
        }
    }

    fn enter_app(
        &mut self,
        profile: &UserProfile,
        pool: sqlx::SqlitePool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(err) = crate::shell::start_session(&profile.id, &profile.name, pool, cx) {
            log::error!("failed to load session for {profile:?}: {err}");
            self.picker.update(cx, |picker, cx| picker.fail(err, cx));
            self.stage = Stage::Picker;
            return;
        }
        let app = cx.new(|cx| WolfshelfApp::new(window, cx));
        cx.subscribe_in(
            &app,
            window,
            |this, _, _: &crate::shell::BackToUsers, window, cx| {
                this.stage = Stage::Picker;
                this.pending_db = None;
                this.picker.update(cx, |picker, cx| {
                    picker.clear_lock(cx);
                    picker.reload(window, cx);
                });
                cx.notify();
            },
        )
        .detach();
        cx.subscribe_in(
            &app,
            window,
            |_, _, _: &crate::shell::CloseApp, window, _| {
                window.remove_window();
            },
        )
        .detach();
        self.stage = Stage::App(app);
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Scale the whole UI with the window height so a 720p and a 4K stream
        // look the same size.
        crate::ui::apply(window);
        div()
            .id("root")
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(match &self.stage {
                Stage::Picker => self.picker.clone().into_any_element(),
                Stage::App(app) => app.clone().into_any_element(),
            })
    }
}
