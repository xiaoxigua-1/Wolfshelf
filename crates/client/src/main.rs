//! Wolfshelf browse app entry point.

use gpui_kit::component::TitleBar;
use gpui_kit::*;
use wolfshelf_client::shell;
use wolfshelf_core::{data, db, runtime, settings, theme};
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

            // Game definitions come from the admin app's library TOML
            // (read-only here); play history, play state and collections live
            // in this app's client database.
            let client_pool = runtime::block_on(db::open_client())
                .unwrap_or_else(|err| panic!("failed to open client database: {err}"));

            let mut games = wolfshelf_core::admin_store::AdminLibrary::load().games();
            let play_states =
                runtime::block_on(db::load_play_states(&client_pool)).unwrap_or_default();
            for game in games.iter_mut() {
                if let Some(state) = play_states.get(&game.id) {
                    game.playtime_hours = state.playtime_secs as f64 / 3600.0;
                    game.last_played = state.last_played.clone();
                    if let Some(status) = state.status {
                        game.status = status;
                    }
                }
            }
            let collections: Vec<data::Collection> =
                runtime::block_on(db::load_collections(&client_pool))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|c| data::Collection {
                        id: c.id,
                        name: c.name,
                        sort: c.sort,
                        sort_by: c.sort_by,
                        nav_sort: c.nav_sort,
                    })
                    .collect();
            let mut membership: std::collections::HashMap<
                String,
                std::collections::HashSet<String>,
            > = std::collections::HashMap::new();
            for (game_id, collection_id) in
                runtime::block_on(db::load_memberships(&client_pool)).unwrap_or_default()
            {
                membership.entry(game_id).or_default().insert(collection_id);
            }
            cx.set_global(db::ClientDatabase(client_pool));
            cx.set_global(data::GameLibrary {
                games,
                collections,
                membership,
            });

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
                cx.new(|cx| shell::WolfshelfApp::new(window, cx))
            })
            .expect("failed to open window");
        });
}
