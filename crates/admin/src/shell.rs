//! Admin shell: Games, Wolf and Config pages.

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, StyledExt,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::*;
use rust_i18n::t;

use crate::config::AdminConfigView;
use crate::games::GamesView;
use crate::users::UsersView;
use crate::wolf_admin::WolfAdminView;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Games,
    Users,
    Wolf,
    Config,
}

pub struct AdminApp {
    page: Page,
    focus_handle: FocusHandle,
    games: Entity<GamesView>,
    users: Entity<UsersView>,
    wolf: Entity<WolfAdminView>,
    config: Entity<AdminConfigView>,
}

impl AdminApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            page: Page::Games,
            focus_handle: cx.focus_handle(),
            games: cx.new(|cx| GamesView::new(window, cx)),
            users: cx.new(|cx| UsersView::new(window, cx)),
            wolf: cx.new(|cx| WolfAdminView::new(window, cx)),
            config: cx.new(|cx| AdminConfigView::new(window, cx)),
        }
    }

    fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page == page {
            return;
        }
        self.page = page;
        if page == Page::Users {
            self.users.update(cx, |users, cx| users.refresh(cx));
        }
        cx.notify();
    }

    fn nav_button(
        &self,
        id: &'static str,
        icon: IconName,
        page: Page,
        tooltip: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id)
            .ghost()
            .icon(icon)
            .tooltip(tooltip.into())
            .toggled(self.page == page)
            .on_click(cx.listener(move |this, _, _, cx| this.navigate(page, cx)))
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> Div {
        v_flex()
            .w(wolfshelf_ui::scale::scaled(56.0))
            .h_full()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .py_2()
            .border_r_1()
            .border_color(cx.theme().border)
            .child(
                v_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .id("admin-logo")
                            .text_2xl()
                            .font_bold()
                            .text_color(cx.theme().primary)
                            .child("W"),
                    )
                    .child(self.nav_button(
                        "nav-games",
                        IconName::LibraryBig,
                        Page::Games,
                        t!("admin.nav.games"),
                        cx,
                    ))
                    .child(self.nav_button(
                        "nav-users",
                        IconName::Users,
                        Page::Users,
                        t!("admin.nav.users"),
                        cx,
                    ))
                    .child(self.nav_button(
                        "nav-wolf",
                        IconName::Gamepad2,
                        Page::Wolf,
                        t!("admin.nav.wolf"),
                        cx,
                    )),
            )
            .child(v_flex().gap_2().items_center().child(self.nav_button(
                "nav-config",
                IconName::Settings,
                Page::Config,
                t!("nav.settings"),
                cx,
            )))
    }

    fn render_titlebar(&self, _window: &mut Window, cx: &mut Context<Self>) -> Div {
        // Same bar as the client: centred title, theme toggle, close button.
        let on_theme = std::rc::Rc::new(|dark: bool, cx: &mut App| {
            let mut settings = wolfshelf_core::settings::AdminSettings::load();
            settings.dark_mode = dark;
            settings.save();
            wolfshelf_core::theme::apply_mode(dark, cx);
        });
        wolfshelf_ui::titlebar::render(
            t!("admin.title"),
            None,
            Some(on_theme),
            |window, _| window.remove_window(),
            cx,
        )
    }

    fn view(&self) -> AnyElement {
        match self.page {
            Page::Games => self.games.clone().into_any_element(),
            Page::Users => self.users.clone().into_any_element(),
            Page::Wolf => self.wolf.clone().into_any_element(),
            Page::Config => self.config.clone().into_any_element(),
        }
    }
}

impl Render for AdminApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Scale the whole UI with the window height so a 720p and a 4K stream
        // look the same size, matching the browse app.
        wolfshelf_ui::scale::apply(window);
        let content = self.view();
        h_flex()
            .id("admin-root")
            .size_full()
            .track_focus(&self.focus_handle)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.render_sidebar(cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.render_titlebar(window, cx))
                    .child(div().flex_1().min_h_0().overflow_hidden().child(content)),
            )
    }
}
