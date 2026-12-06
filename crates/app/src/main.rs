mod app;
mod config;
mod dialogs;
mod library;
mod record;

// Shared core modules live in the `wolfshelf-core` crate; keep the existing
// `crate::data`-style paths working while the GUI binary is split up.
use wolfshelf_core::{data, db, exe, images, runtime, scanner, scraper, settings, theme, wolf};

use gpui_kit::component::TitleBar;
use gpui_kit::*;

rust_i18n::i18n!("../core/locales", fallback = "en");

gpui_kit::actions!(wolfshelf, [Quit]);

fn main() {
    // RUST_LOG overrides this default; debug is on for our crate by default so
    // the library/Wolf flows are debuggable out of the box.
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

            // Disable all UI animations when the user turned them off; GPUI
            // animations (with_animation) automatically respect reduce_motion.
            cx.set_reduce_motion(!settings.animations_enabled);

            // The browse app reads game definitions from the admin database
            // (opened read-only) and owns play history, play state and
            // collections in its own client database.
            let admin_pool = match runtime::block_on(db::open_readonly()) {
                Ok(pool) => pool,
                Err(err) => {
                    log::error!("failed to open admin database: {err}");
                    panic!("failed to open admin database: {err}");
                }
            };
            let client_pool = match runtime::block_on(db::open_client()) {
                Ok(pool) => pool,
                Err(err) => {
                    log::error!("failed to open client database: {err}");
                    panic!("failed to open client database: {err}");
                }
            };
            let mut games = runtime::block_on(db::load_games(&admin_pool)).unwrap_or_default();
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
            cx.set_global(db::Database(admin_pool));
            cx.set_global(db::ClientDatabase(client_pool));
            log::debug!(
                "loaded library: {} games, {} collections",
                games.len(),
                collections.len()
            );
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
                cx.new(|cx| app::WolfshelfApp::new(window, cx))
            })
            .expect("failed to open window");
        });
}

#[cfg(test)]
mod locale_tests {
    #[test]
    fn locale_files_are_loaded() {
        rust_i18n::set_locale("zh-TW");
        assert_eq!(rust_i18n::t!("nav.library"), "遊戲庫");
        rust_i18n::set_locale("zh-CN");
        assert_eq!(rust_i18n::t!("nav.library"), "游戏库");
        rust_i18n::set_locale("ja");
        assert_eq!(rust_i18n::t!("nav.library"), "ライブラリ");
        rust_i18n::set_locale("en");
        assert_eq!(rust_i18n::t!("nav.library"), "Library");
    }
}
