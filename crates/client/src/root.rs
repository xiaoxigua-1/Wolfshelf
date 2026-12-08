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

impl gpui_kit::EventEmitter<ProfileChosen> for ProfileView {}

/// What the picker is doing right now.
enum Stage {
    Loading,
    Ready(Vec<UserProfile>),
    Failed(String),
}

pub struct ProfileView {
    stage: Stage,
    focus_handle: FocusHandle,
}

impl ProfileView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let view = Self {
            stage: Stage::Loading,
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
                    Ok(profiles) if !profiles.is_empty() => Stage::Ready(profiles),
                    Ok(_) => Stage::Failed(t!("profile.none").to_string()),
                    Err(err) => Stage::Failed(err.to_string()),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// Show a failure message (e.g. the client database could not be opened).
    fn fail(&mut self, message: String, cx: &mut Context<Self>) {
        self.stage = Stage::Failed(message);
        cx.notify();
    }

    fn retry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stage = Stage::Loading;
        cx.notify();
        self.load_profiles(window, cx);
    }

    fn profile_card(&self, profile: UserProfile, cx: &mut Context<Self>) -> impl IntoElement {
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
        let name = profile.name.clone();
        let click_profile = profile.clone();

        v_flex()
            .id(SharedString::from(format!("profile-{}", profile.id)))
            .w(px(184.0))
            .gap_3()
            .items_center()
            .p_4()
            .rounded(px(12.0))
            .border_1()
            .border_color(border)
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg))
            .child(
                div()
                    .size(px(64.0))
                    .rounded_full()
                    .bg(cx.theme().primary)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xl()
                    .font_bold()
                    .text_color(cx.theme().primary_foreground)
                    .child(initials),
            )
            .child(
                v_flex()
                    .gap_0p5()
                    .items_center()
                    .child(div().text_sm().font_semibold().child(name))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(t!("profile.enter")),
                    ),
            )
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(ProfileChosen(click_profile.clone()));
            }))
    }

    fn render_stage(&self, cx: &mut Context<Self>) -> AnyElement {
        match &self.stage {
            Stage::Loading => v_flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(t!("profile.loading")),
                )
                .into_any_element(),
            Stage::Failed(message) => v_flex()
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
            Stage::Ready(profiles) => {
                let cards: Vec<AnyElement> = profiles
                    .iter()
                    .cloned()
                    .map(|p| self.profile_card(p, cx).into_any_element())
                    .collect();
                h_flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_4()
                    .children(cards)
                    .into_any_element()
            }
        }
    }
}

impl Render for ProfileView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("profile-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_6()
            .child(
                v_flex()
                    .items_center()
                    .gap_1()
                    .child(div().text_2xl().font_bold().child(t!("profile.title")))
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(t!("profile.subtitle")),
                    ),
            )
            .child(self.render_stage(cx))
    }
}

/// Window root: shows the profile picker until one is chosen, then the app.
pub struct Root {
    stage: RootStage,
    focus_handle: FocusHandle,
}

enum RootStage {
    Picking(Entity<ProfileView>),
    App(Entity<WolfshelfApp>),
}

impl Root {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let picker = cx.new(|cx| ProfileView::new(window, cx));
        cx.subscribe_in(
            &picker,
            window,
            |this, _, event: &ProfileChosen, window, cx| {
                if matches!(this.stage, RootStage::App(_)) {
                    return;
                }
                let profile = event.0.clone();
                match crate::shell::start_session(&profile.id, &profile.name, cx) {
                    Ok(()) => {
                        let app = cx.new(|cx| WolfshelfApp::new(window, cx));
                        this.stage = RootStage::App(app);
                    }
                    Err(err) => {
                        log::error!("failed to open client database for {profile:?}: {err}");
                        if let RootStage::Picking(picker) = &this.stage {
                            picker.update(cx, |picker, cx| picker.fail(err, cx));
                        }
                    }
                }
                cx.notify();
            },
        )
        .detach();
        Self {
            stage: RootStage::Picking(picker),
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Render for Root {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("root")
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(match &self.stage {
                RootStage::Picking(picker) => picker.clone().into_any_element(),
                RootStage::App(app) => app.clone().into_any_element(),
            })
    }
}
