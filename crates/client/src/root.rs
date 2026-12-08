//! Window root: the Wolf-profile picker shown before the library, then the
//! main shell once a profile has been chosen.

use gpui_kit::component::{ActiveTheme, StyledExt as _, button::Button, h_flex, v_flex};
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
impl gpui_kit::EventEmitter<ProfilePickerClosed> for ProfileView {}

/// What the picker is doing right now.
enum PickerStage {
    Loading,
    Ready(Vec<UserProfile>),
    Failed(String),
}

pub struct ProfileView {
    stage: PickerStage,
    focus_handle: FocusHandle,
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
        let view = Self {
            stage: PickerStage::Loading,
            focus_handle: cx.focus_handle(),
        };
        view.load_profiles(window, cx);
        view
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

    fn render_stage(&self, cx: &mut Context<Self>) -> AnyElement {
        let metrics = CardMetrics::scaled();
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
    /// Choosing the Wolf user.
    Picker,
    /// The chosen user has a password; waiting for it.
    Lock {
        profile: UserProfile,
        pool: sqlx::SqlitePool,
        lock: Entity<crate::lock::LockView>,
    },
    /// Fully loaded app.
    App(Entity<WolfshelfApp>),
}

/// Window root: picker → (password prompt) → app. The picker stays alive so
/// the app can return to it.
pub struct Root {
    picker: Entity<ProfileView>,
    stage: Stage,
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
                        let lock = cx.new(|cx| {
                            crate::lock::LockView::new(&profile.name, digest, window, cx)
                        });
                        cx.subscribe_in(
                            &lock,
                            window,
                            |this, _, _: &crate::lock::Unlocked, window, cx| {
                                let (profile, pool) = match &this.stage {
                                    Stage::Lock { profile, pool, .. } => {
                                        (profile.clone(), pool.clone())
                                    }
                                    _ => return,
                                };
                                this.enter_app(&profile, pool, window, cx);
                                cx.notify();
                            },
                        )
                        .detach();
                        cx.subscribe_in(
                            &lock,
                            window,
                            |this, _, _: &crate::lock::LockCancelled, window, cx| {
                                this.stage = Stage::Picker;
                                this.picker
                                    .update(cx, |picker, cx| picker.reload(window, cx));
                                cx.notify();
                            },
                        )
                        .detach();
                        this.stage = Stage::Lock {
                            profile,
                            pool,
                            lock,
                        };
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
            |_, _, _: &ProfilePickerClosed, window, _| {
                window.remove_window();
            },
        )
        .detach();
        Self {
            picker,
            stage: Stage::Picker,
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
                this.picker
                    .update(cx, |picker, cx| picker.reload(window, cx));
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
                Stage::Lock { lock, .. } => lock.clone().into_any_element(),
                Stage::App(app) => app.clone().into_any_element(),
            })
    }
}
