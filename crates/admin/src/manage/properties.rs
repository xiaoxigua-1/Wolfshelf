//! Game properties editor (management app).

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::{
    ActiveTheme, IndexPath,
    button::{Button, ButtonVariants as _},
    calendar::Date,
    date_picker::{DatePicker, DatePickerState},
    dialog::{DialogAction, DialogClose, DialogFooter},
    group_box::GroupBox,
    h_flex,
    input::{Input, InputState, Textarea, TextareaState},
    scroll::ScrollableElement as _,
    select::{Select, SelectState},
    switch::Switch,
    v_flex,
};
use gpui_kit::{InteractiveElement as _, *};
use rust_i18n::t;
use wolfshelf_core::admin_store::AdminLibrary;
use wolfshelf_core::data;

/// Pick a file or folder into an input.
fn pick_path_into(
    target: Entity<InputState>,
    prompt: String,
    directories: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let receiver = cx.prompt_for_paths(PathPromptOptions {
        files: !directories,
        directories,
        multiple: false,
        prompt: Some(prompt.into()),
    });
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = receiver.await else {
            return;
        };
        let Some(path) = paths.first() else { return };
        let value = path.to_string_lossy().to_string();
        let _ = cx.update_window(handle, move |_, window, cx| {
            let _ = target.update(cx, |state, cx| {
                state.set_value(value, window, cx);
            });
        });
    })
    .detach();
}

/// Render a path as a clickable fake input that opens the native picker.
fn clickable_path(
    value: &str,
    id: &'static str,
    empty_label: String,
    cx: &App,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let text = if value.trim().is_empty() {
        empty_label
    } else {
        value.to_string()
    };
    let muted = cx.theme().muted_foreground;
    h_flex()
        .id(id)
        .h(wolfshelf_ui::scale::scaled(32.0))
        .w_full()
        .min_w_0()
        .items_center()
        .gap_1()
        .px_2()
        .rounded(wolfshelf_ui::scale::scaled(6.0))
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, on_click)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .text_color(muted)
                .child(text),
        )
        .into_any_element()
}

/// Open the properties editor for a game and persist changes to the library
/// TOML when saved.
pub fn prompt_properties(game_id: String, window: &mut Window, cx: &mut App) {
    let Some(game) = data::GameLibrary::game(cx, &game_id) else {
        return;
    };

    let title_input = cx.new(|cx| InputState::new(window, cx).default_value(game.title.clone()));
    let original_input =
        cx.new(|cx| InputState::new(window, cx).default_value(game.original_name.clone()));
    let developer_input =
        cx.new(|cx| InputState::new(window, cx).default_value(game.developer.clone()));
    let release_input = cx.new(|cx| {
        let mut state = DatePickerState::new(window, cx).date_format("%Y-%m-%d");
        if let Ok(date) = game.release_date.parse::<jiff::civil::Date>() {
            state.set_date(Date::Single(Some(date)), window, cx);
        }
        state
    });
    let tags_input = cx.new(|cx| InputState::new(window, cx).default_value(game.tags.join(", ")));
    let score_input =
        cx.new(|cx| InputState::new(window, cx).default_value(game.score.to_string()));
    let dir_input = cx.new(|cx| InputState::new(window, cx).default_value(game.dir_path.clone()));
    let cover_input =
        cx.new(|cx| InputState::new(window, cx).default_value(game.cover_path.clone()));
    let banner_input =
        cx.new(|cx| InputState::new(window, cx).default_value(game.banner_path.clone()));
    let description_input = cx.new(|cx| {
        TextareaState::new(window, cx)
            .default_value(game.description.clone())
            .auto_grow(3, 14)
    });
    let exe_input = cx.new(|cx| InputState::new(window, cx).default_value(game.exe_path.clone()));
    let debug_log = Rc::new(Cell::new(game.debug_log));
    let proton_index = if game.proton_version.trim().starts_with("GE-Proton") {
        1
    } else {
        0
    };
    let proton_select = cx.new(|cx| {
        SelectState::new(
            vec!["UMU-Proton".to_string(), "GE-Proton".to_string()],
            Some(IndexPath::new(proton_index)),
            window,
            cx,
        )
    });
    let source_list: Vec<String> = crate::manage::SOURCES
        .iter()
        .map(|source| source.to_string())
        .collect();
    let source_index = source_list
        .iter()
        .position(|source| source.eq_ignore_ascii_case(&game.source))
        .unwrap_or(0);
    let source_select =
        cx.new(|cx| SelectState::new(source_list, Some(IndexPath::new(source_index)), window, cx));
    let release_original = game.release_date.clone();
    let release_was_parsable = game.release_date.parse::<jiff::civil::Date>().is_ok();

    let muted = cx.theme().muted_foreground;
    let field = move |label: String, el: AnyElement| {
        h_flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .w(wolfshelf_ui::scale::scaled(110.0))
                    .flex_shrink_0()
                    .text_sm()
                    .text_color(muted)
                    .child(label),
            )
            .child(div().flex_1().min_w_0().child(el))
    };
    let field_top = move |label: String, el: AnyElement| {
        h_flex()
            .items_start()
            .gap_3()
            .child(
                div()
                    .w(wolfshelf_ui::scale::scaled(110.0))
                    .flex_shrink_0()
                    .pt_1p5()
                    .text_sm()
                    .text_color(muted)
                    .child(label),
            )
            .child(div().flex_1().min_w_0().child(el))
    };

    let gid = game_id.clone();
    let title_for_dialog = game.title.clone();
    window.open_dialog(cx, move |dialog, _window, cx| {
        let title_ok = title_input.clone();
        let original_ok = original_input.clone();
        let developer_ok = developer_input.clone();
        let release_ok = release_input.clone();
        let tags_ok = tags_input.clone();
        let score_ok = score_input.clone();
        let dir_ok = dir_input.clone();
        let cover_ok = cover_input.clone();
        let banner_ok = banner_input.clone();
        let description_ok = description_input.clone();
        let exe_ok = exe_input.clone();
        let debug_ok = debug_log.clone();
        let proton_ok = proton_select.clone();
        let source_ok = source_select.clone();
        let gid_ok = gid.clone();
        let release_original = release_original.clone();
        let release_was_parsable = release_was_parsable;

        dialog
            .title(t!("properties.title", title = title_for_dialog).to_string())
            .width(wolfshelf_ui::scale::scaled(640.0))
            .child(
                v_flex()
                    .w_full()
                    .gap_4()
                    .pr_3()
                    .max_h(wolfshelf_ui::scale::scaled(540.0))
                    .overflow_y_scrollbar()
                    .child(
                        GroupBox::new().title(t!("common.information")).child(
                            v_flex()
                                .gap_2()
                                .child(field(
                                    t!("properties.title_field").to_string(),
                                    Input::new(&title_input).into_any_element(),
                                ))
                                .child(field(
                                    t!("properties.original_title").to_string(),
                                    Input::new(&original_input).into_any_element(),
                                ))
                                .child(field(
                                    t!("properties.developer").to_string(),
                                    Input::new(&developer_input).into_any_element(),
                                ))
                                .child(field(
                                    t!("properties.release_date").to_string(),
                                    DatePicker::new(&release_input)
                                        .placeholder("YYYY-MM-DD")
                                        .cleanable(true)
                                        .into_any_element(),
                                ))
                                .child(field(
                                    t!("properties.tags").to_string(),
                                    Input::new(&tags_input).into_any_element(),
                                ))
                                .child(field(
                                    t!("properties.source").to_string(),
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .child(Select::new(&source_select))
                                        .into_any_element(),
                                ))
                                .child(field(
                                    t!("properties.score").to_string(),
                                    Input::new(&score_input).into_any_element(),
                                ))
                                .child(field_top(
                                    t!("properties.description").to_string(),
                                    Textarea::new(&description_input).into_any_element(),
                                )),
                        ),
                    )
                    .child(
                        GroupBox::new().title(t!("properties.media")).child(
                            v_flex()
                                .gap_2()
                                .child(field(
                                    t!("properties.cover").to_string(),
                                    clickable_path(
                                        cover_input.read(cx).value().as_ref(),
                                        "path-cover",
                                        t!("properties.choose_image").to_string(),
                                        cx,
                                        {
                                            let target = cover_input.clone();
                                            move |_, window, cx| {
                                                pick_path_into(
                                                    target.clone(),
                                                    t!("properties.pick_cover").to_string(),
                                                    false,
                                                    window,
                                                    cx,
                                                )
                                            }
                                        },
                                    ),
                                ))
                                .child(field(
                                    t!("properties.banner").to_string(),
                                    clickable_path(
                                        banner_input.read(cx).value().as_ref(),
                                        "path-banner",
                                        t!("properties.choose_image").to_string(),
                                        cx,
                                        {
                                            let target = banner_input.clone();
                                            move |_, window, cx| {
                                                pick_path_into(
                                                    target.clone(),
                                                    t!("properties.pick_banner").to_string(),
                                                    false,
                                                    window,
                                                    cx,
                                                )
                                            }
                                        },
                                    ),
                                )),
                        ),
                    )
                    .child(
                        GroupBox::new().title(t!("properties.launch")).child(
                            v_flex()
                                .gap_2()
                                .child(field(
                                    t!("properties.game_folder").to_string(),
                                    clickable_path(
                                        dir_input.read(cx).value().as_ref(),
                                        "path-dir",
                                        t!("properties.choose_folder").to_string(),
                                        cx,
                                        {
                                            let target = dir_input.clone();
                                            move |_, window, cx| {
                                                pick_path_into(
                                                    target.clone(),
                                                    t!("properties.pick_folder").to_string(),
                                                    true,
                                                    window,
                                                    cx,
                                                )
                                            }
                                        },
                                    ),
                                ))
                                .child(field(
                                    t!("properties.executable").to_string(),
                                    clickable_path(
                                        exe_input.read(cx).value().as_ref(),
                                        "path-exe",
                                        t!("properties.choose_exe").to_string(),
                                        cx,
                                        {
                                            let target = exe_input.clone();
                                            let dir_target = dir_input.clone();
                                            move |_, window, cx| {
                                                pick_exe_into(
                                                    target.clone(),
                                                    dir_target.clone(),
                                                    window,
                                                    cx,
                                                )
                                            }
                                        },
                                    ),
                                ))
                                .child(field(
                                    t!("properties.proton_version").to_string(),
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .child(Select::new(&proton_select))
                                        .into_any_element(),
                                ))
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_3()
                                        .child(
                                            div()
                                                .w(wolfshelf_ui::scale::scaled(110.0))
                                                .flex_shrink_0()
                                                .text_sm()
                                                .text_color(muted)
                                                .child(t!("properties.debug_log")),
                                        )
                                        .child(
                                            h_flex()
                                                .flex_1()
                                                .items_center()
                                                .gap_3()
                                                .child(
                                                    Switch::new("debug-log")
                                                        .checked(debug_log.get())
                                                        .on_change({
                                                            let state = debug_log.clone();
                                                            move |checked: &bool, _, cx| {
                                                                state.set(*checked);
                                                                cx.refresh_windows();
                                                            }
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(muted)
                                                        .child(t!("properties.debug_log_desc")),
                                                ),
                                        ),
                                ),
                        ),
                    ),
            )
            .footer(
                DialogFooter::new()
                    .child(
                        Button::new("properties-refresh")
                            .outline()
                            .icon(IconName::RefreshCw)
                            .label(t!("common.refresh"))
                            .on_click({
                                let fields = MetadataFields {
                                    title: title_input.clone(),
                                    original: original_input.clone(),
                                    developer: developer_input.clone(),
                                    release: release_input.clone(),
                                    tags: tags_input.clone(),
                                    description: description_input.clone(),
                                    cover: cover_input.clone(),
                                    banner: banner_input.clone(),
                                };
                                let source_select = source_select.clone();
                                let gid = gid.clone();
                                move |_, window, cx| {
                                    refresh_from_source(
                                        &fields,
                                        source_select.clone(),
                                        gid.clone(),
                                        window,
                                        cx,
                                    )
                                }
                            }),
                    )
                    .child(DialogClose::new().trigger(|button| button.label(t!("common.cancel"))))
                    .child(
                        DialogAction::new().child(
                            Button::new("properties-save")
                                .primary()
                                .label(t!("common.save")),
                        ),
                    ),
            )
            .on_ok(move |_, _, cx| {
                let Some(mut game) = data::GameLibrary::game(cx, &gid_ok) else {
                    return true;
                };
                let title = title_ok.read(cx).value().trim().to_string();
                game.title = if title.is_empty() {
                    game.id.clone()
                } else {
                    title
                };
                game.original_name = original_ok.read(cx).value().trim().to_string();
                game.developer = developer_ok.read(cx).value().trim().to_string();
                let release = release_ok
                    .read(cx)
                    .date()
                    .start()
                    .map(|date| date.strftime("%Y-%m-%d").to_string())
                    .unwrap_or_default();
                game.release_date = if release.is_empty()
                    && !release_was_parsable
                    && !release_original.is_empty()
                {
                    release_original.clone()
                } else {
                    release
                };
                game.tags = tags_ok
                    .read(cx)
                    .value()
                    .split([',', '，'])
                    .map(str::trim)
                    .filter(|tag| !tag.is_empty())
                    .map(str::to_string)
                    .collect();
                game.score = score_ok
                    .read(cx)
                    .value()
                    .trim()
                    .parse::<u8>()
                    .unwrap_or(game.score)
                    .min(10);
                game.description = description_ok.read(cx).value().to_string();
                game.dir_path = dir_ok.read(cx).value().trim().to_string();
                game.cover_path = cover_ok.read(cx).value().trim().to_string();
                game.banner_path = banner_ok.read(cx).value().trim().to_string();
                game.exe_path = exe_ok.read(cx).value().trim().to_string();
                game.proton_version = proton_ok
                    .read(cx)
                    .selected_value()
                    .cloned()
                    .unwrap_or_else(|| "UMU-Proton".to_string());
                game.debug_log = debug_ok.get();
                game.source = source_ok
                    .read(cx)
                    .selected_value()
                    .cloned()
                    .unwrap_or_else(|| game.source.clone());

                data::GameLibrary::replace(cx, game.clone());
                // Persist into the admin settings TOML owned by this app.
                AdminLibrary::upsert(&game);
                true
            })
    });
}

/// Pick an executable relative to the game folder.
fn pick_exe_into(
    target: Entity<InputState>,
    dir: Entity<InputState>,
    window: &mut Window,
    cx: &mut App,
) {
    let folder = dir.read(cx).value().trim().to_string();
    let receiver = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(t!("properties.pick_exe").into()),
    });
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = receiver.await else {
            return;
        };
        let Some(path) = paths.first() else { return };
        let rel = if folder.is_empty() {
            path.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        } else {
            wolfshelf_core::exe::relative_to_dir(std::path::Path::new(&folder), path)
        };
        let _ = cx.update_window(handle, move |_, window, cx| {
            let _ = target.update(cx, |state, cx| {
                state.set_value(rel, window, cx);
                cx.notify();
            });
        });
    })
    .detach();
}

/// The metadata inputs a refresh writes back into.
#[derive(Clone)]
struct MetadataFields {
    title: Entity<InputState>,
    original: Entity<InputState>,
    developer: Entity<InputState>,
    release: Entity<DatePickerState>,
    tags: Entity<InputState>,
    description: Entity<TextareaState>,
    cover: Entity<InputState>,
    banner: Entity<InputState>,
}

impl MetadataFields {
    /// Fill the inputs from a freshly scraped game.
    fn fill(&self, game: &data::Game, window: &mut Window, cx: &mut App) {
        self.title.update(cx, |state, cx| {
            state.set_value(game.title.clone(), window, cx)
        });
        self.original.update(cx, |state, cx| {
            state.set_value(game.original_name.clone(), window, cx)
        });
        self.developer.update(cx, |state, cx| {
            state.set_value(game.developer.clone(), window, cx)
        });
        if let Ok(date) = game.release_date.parse::<jiff::civil::Date>() {
            self.release.update(cx, |state, cx| {
                state.set_date(Date::Single(Some(date)), window, cx)
            });
        }
        self.tags.update(cx, |state, cx| {
            state.set_value(game.tags.join(", "), window, cx)
        });
        self.description.update(cx, |state, cx| {
            state.set_value(game.description.clone(), window, cx)
        });
        if !game.cover_path.trim().is_empty() {
            self.cover.update(cx, |state, cx| {
                state.set_value(game.cover_path.clone(), window, cx)
            });
        }
        if !game.banner_path.trim().is_empty() {
            self.banner.update(cx, |state, cx| {
                state.set_value(game.banner_path.clone(), window, cx)
            });
        }
    }
}

/// Re-scrape the game from the chosen source and fill the dialog's inputs.
fn refresh_from_source(
    fields: &MetadataFields,
    source_select: Entity<SelectState<Vec<String>>>,
    game_id: String,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(mut game) = data::GameLibrary::game(cx, &game_id) else {
        return;
    };
    let source = source_select
        .read(cx)
        .selected_value()
        .cloned()
        .unwrap_or_else(|| crate::manage::SOURCES[0].to_string());
    // Local entries have a synthetic id; let a corrected title drive the search.
    if game.id.starts_with("local:") {
        let title = fields.title.read(cx).value().trim().to_string();
        if !title.is_empty() {
            game.title = title;
        }
    }
    let fields = fields.clone();
    let handle = window.window_handle();
    log::info!("refreshing {game_id} from {source}");
    cx.spawn(async move |cx| {
        let outcome = cx
            .background_spawn(async move {
                wolfshelf_core::runtime::block_on(
                    wolfshelf_core::ops::refresh_metadata_with_source(&game, &source),
                )
            })
            .await;
        let _ = cx.update_window(handle, move |_, window, cx| match outcome {
            Ok(game) => {
                fields.fill(&game, window, cx);
                window.push_notification(t!("properties.refreshed").to_string(), cx);
            }
            Err(err) => {
                log::error!("refresh failed: {err}");
                window.push_notification(err, cx);
            }
        });
    })
    .detach();
}
