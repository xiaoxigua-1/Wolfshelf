//! Management app entry point.

use gpui_kit::component::TitleBar;
use gpui_kit::*;
use wolfshelf_admin::shell;
use wolfshelf_core::{admin_store, data, runtime, settings, theme};

gpui_kit::actions!(wolfshelf, [Quit]);

fn main() {
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("info,wolfshelf=debug"),
    )
    .init();
    log::info!("starting wolfshelf-admin");

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            theme::init(cx);

            let settings = settings::AdminSettings::load();
            rust_i18n::set_locale(settings::Settings::locale_code(&settings.language));
            cx.set_reduce_motion(true);

            // The management app owns the library TOML that the browse app
            // reads (via WOLFSHELF_LIBRARY_FILE).
            let library = admin_store::AdminLibrary::load();
            log::info!("loaded {} games", library.games.len());
            cx.set_global(data::GameLibrary {
                games: library.games(),
                collections: Vec::new(),
                membership: std::collections::HashMap::new(),
            });
            let _ = runtime::block_on(std::future::ready(()));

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
                cx.new(|cx| shell::AdminApp::new(window, cx))
            })
            .expect("failed to open window");
        });
}
