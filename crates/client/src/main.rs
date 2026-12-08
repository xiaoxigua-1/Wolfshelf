//! Wolfshelf browse app entry point.

use gpui_kit::component::TitleBar;
use gpui_kit::*;
use wolfshelf_client::root;
use wolfshelf_core::{settings, theme};
use wolfshelf_ui as _;

gpui_kit::actions!(wolfshelf, [Quit]);

fn main() {
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("info,wolfshelf=debug"),
    )
    .init();
    log::info!("starting wolfshelf");

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            theme::init(cx);

            let settings = settings::Settings::load();
            rust_i18n::set_locale(settings::Settings::locale_code(&settings.language));
            cx.set_reduce_motion(!settings.animations_enabled);

            cx.bind_keys([KeyBinding::new("ctrl-q", Quit, None)]);
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.activate(true);

            let options = WindowOptions {
                titlebar: Some(TitleBar::title_bar_options()),
                app_owns_titlebar_drag: true,
                window_min_size: Some(size(px(960.0), px(600.0))),
                window_bounds: Some(WindowBounds::Fullscreen(Bounds::new(
                    point(px(0.0), px(0.0)),
                    size(px(1280.0), px(800.0)),
                ))),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| root::Root::new(window, cx))
            })
            .expect("failed to open window");
        });
}
