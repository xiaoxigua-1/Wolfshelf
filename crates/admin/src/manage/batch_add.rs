//! "Add games in batch" dialog — faithful port of vnite's GameBatchAdder.
//!
//! The native folder picker runs first (from the sidebar menu action); this
//! dialog opens with the chosen folder already scanned. The scan results are
//! shown as a TABLE (vnite GameListTable / GameListItem), one row per folder:
//!
//! | Data source (Select) | Name (editable) | ID (editable) | Status | Add / Delete |
//!
//! Each row carries `dir_path` (the game folder / exe location) shown under the
//! name. Footer has an "Add all" button. The folder scan is real (src/scanner.rs, ported
//! from vnite); metadata fetching is still mock until the scraper is wired in.

use crate::data::{self, GameLibrary};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Disableable as _, Icon, IndexPath, Sizable as _, StyledExt, WindowExt,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    dialog::DialogClose,
    h_flex,
    input::{Input, InputState},
    select::{Select, SelectState},
    v_flex,
};
use gpui_kit::{prelude::FluentBuilder as _, *};
use rust_i18n::t;

/// Scraper providers offered per row (vnite DataSource).
const SOURCES: [&str; 6] = ["DLsite", "Steam", "VNDB", "FANZA", "Getchu", "Bangumi"];

#[derive(Clone, Copy, PartialEq, Eq, strum::Display)]
enum RowStatus {
    Waiting,
    #[allow(dead_code)] // used once real async adding replaces the instant mock
    #[strum(serialize = "Adding…")]
    Loading,
    #[strum(serialize = "Added")]
    Success,
    Error,
    Existed,
}

impl RowStatus {
    fn label(self) -> String {
        match self {
            RowStatus::Waiting => t!("batch.status.waiting").to_string(),
            RowStatus::Loading => t!("batch.status.adding").to_string(),
            RowStatus::Success => t!("batch.status.added").to_string(),
            RowStatus::Error => t!("batch.status.error").to_string(),
            RowStatus::Existed => t!("batch.status.existed").to_string(),
        }
    }
}

struct BatchRow {
    data_id: String,
    /// The game folder / exe location (vnite BatchGameInfo.dirPath).
    dir_path: String,
    /// Detected/chosen executable, relative to `dir_path`.
    exe_path: String,
    source: Entity<SelectState<Vec<String>>>,
    name: Entity<InputState>,
    id: Entity<InputState>,
    status: RowStatus,
}

pub struct BatchAddView {
    path: String,
    rows: Vec<BatchRow>,
    scanning: bool,
    error: Option<String>,
    enable_upscale: bool,
}

impl BatchAddView {
    pub fn new(path: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Real scan on a background thread (vnite scans async with progress);
        // rows are built when it finishes. The UI shows a spinner meanwhile.
        let root = path.clone();
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            log::info!("scanning game folders under {root}");
            let result = cx
                .background_spawn(async move {
                    let result = crate::scanner::scan_game_folders(
                        std::path::Path::new(&root),
                        &crate::scanner::ScanOptions::default(),
                    )
                    .map(|folders| {
                        folders
                            .into_iter()
                            .map(|folder| {
                                let exe = crate::exe::find_best_exe(std::path::Path::new(
                                    &folder.dir_path,
                                ))
                                .unwrap_or_default();
                                (folder, exe)
                            })
                            .collect::<Vec<_>>()
                    });
                    match &result {
                        Ok(folders) => log::info!("scan found {} game folders", folders.len()),
                        Err(err) => log::error!("scan failed: {err}"),
                    }
                    result
                })
                .await;
            let _ = cx.update_window(handle, move |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.scanning = false;
                    match result {
                        Ok(folders) => this.build_rows(folders, window, cx),
                        Err(err) => this.error = Some(err.to_string()),
                    }
                    cx.notify();
                });
            });
        })
        .detach();
        Self {
            path,
            rows: Vec::new(),
            scanning: true,
            error: None,
            enable_upscale: false,
        }
    }

    /// Turn scanned folders into table rows. RJ/RE/VJ ids found anywhere in the
    /// path prefill the ID column (vnite's DLsite findIdInName); folders whose
    /// game is already in the library start as Existed (vnite dedup by path).
    fn build_rows(
        &mut self,
        folders: Vec<(crate::scanner::ScannedFolder, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let existing: Vec<String> = cx
            .global::<GameLibrary>()
            .games
            .iter()
            .map(|g| g.id.clone())
            .collect();
        self.rows = folders
            .into_iter()
            .enumerate()
            .map(|(ix, (folder, exe_path))| {
                let id_init = crate::scraper::dlsite::extract_ids(&folder.dir_path)
                    .into_iter()
                    .next()
                    .unwrap_or_default();
                let existed = (!id_init.is_empty() && existing.contains(&id_init))
                    || existing.contains(&format!("local:{}", folder.dir_path));
                let name_init = folder.name.clone();
                let source = cx.new(|cx| {
                    SelectState::new(
                        SOURCES.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                        Some(IndexPath::default()),
                        window,
                        cx,
                    )
                });
                let name = cx.new(|cx| InputState::new(window, cx).default_value(name_init));
                let id = cx.new(|cx| {
                    InputState::new(window, cx)
                        .default_value(id_init)
                        .placeholder("RJ…")
                });
                BatchRow {
                    data_id: format!("row-{ix}"),
                    dir_path: folder.dir_path,
                    exe_path,
                    source,
                    name,
                    id,
                    status: if existed {
                        RowStatus::Existed
                    } else {
                        RowStatus::Waiting
                    },
                }
            })
            .collect();
    }

    /// Fetch real metadata from the selected provider, persist to SQLite, and
    /// add to the in-memory library. Runs the network + DB work off the UI thread.
    fn add_row(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(ix) else { return };
        if matches!(
            row.status,
            RowStatus::Success | RowStatus::Existed | RowStatus::Loading
        ) {
            return;
        }
        let source = row
            .source
            .read(cx)
            .selected_value()
            .cloned()
            .unwrap_or_else(|| "DLsite".to_string());
        let name = row.name.read(cx).value().to_string();
        let id = row.id.read(cx).value().trim().to_uppercase();
        let dir_path = row.dir_path.clone();
        let exe_path = row.exe_path.clone();
        let query = if id.is_empty() {
            name.clone()
        } else {
            id.clone()
        };
        let game_id = if id.is_empty() {
            format!("local:{dir_path}")
        } else {
            id.clone()
        };
        let settings = crate::settings::AdminSettings::load();
        let client_settings = crate::settings::Settings::load();
        let token = Some(settings.bangumi_token.clone()).filter(|t| !t.is_empty());
        let locale = crate::scraper::dlsite::Locale::from_language(&client_settings.language);
        self.rows[ix].status = RowStatus::Loading;
        cx.notify();
        log::info!("adding batch row {ix}: id={game_id} source={source} query={query}");

        cx.spawn(async move |this, cx| {
            // Network + DB on the background executor; returns the game to cache.
            let outcome = cx
                .background_spawn(async move {
                    crate::runtime::block_on(async {
                        match crate::scraper::fetch_metadata(&source, &query, token.clone(), locale)
                            .await
                        {
                            Ok(Some(meta)) => {
                                let mut game = data::game_from_dlsite(&game_id, &meta, None);
                                game.dir_path = dir_path;
                                game.exe_path = exe_path.clone();
                                game.source = source.clone();
                                // Fetch + cache the cover image (best-effort).
                                if let Ok(url) = crate::scraper::fetch_cover(
                                    &source,
                                    &game_id,
                                    token.clone(),
                                    locale,
                                )
                                .await
                                    && let Some(path) =
                                        crate::images::download_cover(&url, &game_id).await
                                {
                                    game.cover_path = path;
                                }
                                // Wide hero/banner from the first sample screenshot.
                                if let Ok(url) = crate::scraper::fetch_banner(
                                    &source,
                                    &game_id,
                                    token.clone(),
                                    locale,
                                )
                                .await
                                    && let Some(path) =
                                        crate::images::download_banner(&url, &game_id).await
                                {
                                    game.banner_path = path;
                                }
                                Ok(game)
                            }
                            Ok(None) => {
                                // No match: fall back to a local entry.
                                let mut game = data::local_game(game_id, name);
                                game.dir_path = dir_path;
                                game.exe_path = exe_path.clone();
                                Ok(game)
                            }
                            Err(err) => Err(err.to_string()),
                        }
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let status = match outcome {
                    Ok(game) => {
                        {
                            let mut library = wolfshelf_core::admin_store::AdminLibrary::load();
                            library.upsert(&game);
                            library.save();
                        }
                        if GameLibrary::add(cx, game) {
                            RowStatus::Success
                        } else {
                            RowStatus::Existed
                        }
                    }
                    Err(err) => {
                        log::error!("batch row {ix} failed: {err}");
                        RowStatus::Error
                    }
                };
                if let Some(row) = this.rows.get_mut(ix) {
                    row.status = status;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn add_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pending: Vec<usize> = (0..self.rows.len())
            .filter(|&ix| matches!(self.rows[ix].status, RowStatus::Waiting | RowStatus::Error))
            .collect();
        let count = pending.len();
        for ix in pending {
            self.add_row(ix, cx);
        }
        if count > 0 {
            window.push_notification(t!("notification.adding", count = count).to_string(), cx);
        }
        cx.notify();
    }

    fn remove_row(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix < self.rows.len() {
            self.rows.remove(ix);
            cx.notify();
        }
    }

    /// Open a file picker to override the executable for one row.
    fn pick_exe(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(ix) else { return };
        let dir = row.dir_path.clone();
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t!("add.pick_exe").into()),
        });
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(path) = paths.first() else { return };
            let rel = crate::exe::relative_to_dir(std::path::Path::new(&dir), path);
            let _ = cx.update_window(handle, move |_, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    if let Some(row) = this.rows.get_mut(ix) {
                        row.exe_path = rel;
                        cx.notify();
                    }
                });
            });
        })
        .detach();
    }

    fn pending_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|r| matches!(r.status, RowStatus::Waiting | RowStatus::Error))
            .count()
    }
}

/// Status pill (vnite StatusBadge): outline=waiting, green=added, blue=existed,
/// red=error, gray=loading.
fn status_pill(status: RowStatus, cx: &App) -> Div {
    let (bg, fg, border) = match status {
        RowStatus::Waiting => (
            gpui_kit::transparent_black(),
            cx.theme().muted_foreground,
            true,
        ),
        RowStatus::Loading => (cx.theme().secondary, cx.theme().muted_foreground, false),
        RowStatus::Success => (
            hsla(150.0 / 360.0, 0.55, 0.42, 1.0),
            hsla(0.0, 0.0, 1.0, 1.0),
            false,
        ),
        RowStatus::Existed => (
            hsla(223.0 / 360.0, 0.55, 0.5, 1.0),
            hsla(0.0, 0.0, 1.0, 1.0),
            false,
        ),
        RowStatus::Error => (hsla(0.0, 0.65, 0.5, 1.0), hsla(0.0, 0.0, 1.0, 1.0), false),
    };
    div()
        .px_2()
        .py_0p5()
        .rounded_full()
        .bg(bg)
        .text_color(fg)
        .text_xs()
        .when(border, |s| s.border_1().border_color(cx.theme().border))
        .child(status.label())
}

/// Column flex weights (vnite: source 1/6, name 1/3, id 1/6, status 1/6, actions 1/6).
const W_SOURCE: f32 = 1.0;
const W_NAME: f32 = 2.0;
const W_EXE: f32 = 1.4;
const W_ID: f32 = 1.0;
const W_STATUS: f32 = 1.0;
const W_ACTIONS: f32 = 1.3;

fn cell(weight: f32) -> Div {
    div().flex_grow(weight).flex_basis(relative(0.)).min_w_0()
}

impl Render for BatchAddView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Body height adapts to the viewport (vnite uses 70vh for the dialog).
        let body_max_h = (window.viewport_size().height * 0.55).max(px(200.0));
        if self.scanning {
            return v_flex()
                .w_full()
                .items_center()
                .gap_3()
                .py_10()
                .child(gpui_kit::component::spinner::Spinner::new())
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(t!("batch.scanning", path = self.path).to_string()),
                );
        }
        if let Some(err) = &self.error {
            return v_flex()
                .w_full()
                .items_center()
                .gap_2()
                .py_10()
                .child(Icon::new(IconName::CircleAlert).text_color(cx.theme().danger))
                .child(div().text_sm().child(err.clone()));
        }
        // Header row.
        let header = h_flex()
            .gap_3()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .text_xs()
            .font_semibold()
            .text_color(cx.theme().muted_foreground)
            .child(cell(W_SOURCE).child(t!("batch.source")))
            .child(cell(W_NAME).child(t!("batch.name")))
            .child(cell(W_EXE).child(t!("batch.exe")))
            .child(cell(W_ID).child(t!("batch.id")))
            .child(cell(W_STATUS).child(t!("stat.status")))
            .child(cell(W_ACTIONS).child(t!("batch.actions")));

        // Body rows (scrollable).
        let mut body = v_flex()
            .id("batch-table")
            .max_h(body_max_h)
            .overflow_y_scroll();
        if self.rows.is_empty() {
            body = body.child(
                div()
                    .py_8()
                    .text_center()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("batch.no_folders")),
            );
        }
        for ix in 0..self.rows.len() {
            let row = &self.rows[ix];
            let status = row.status;
            let busy = matches!(
                status,
                RowStatus::Loading | RowStatus::Success | RowStatus::Existed
            );
            let dir_path = row.dir_path.clone();
            let row_id = row.data_id.clone();
            let add_label = if status == RowStatus::Error {
                t!("common.retry")
            } else {
                t!("common.add")
            };

            body = body.child(
                h_flex()
                    .id(SharedString::from(row_id))
                    .gap_3()
                    .px_3()
                    .py_2()
                    .items_center()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(cell(W_SOURCE).child(Select::new(&row.source).small().disabled(busy)))
                    .child(
                        cell(W_NAME).child(
                            v_flex()
                                .gap_0p5()
                                .child(Input::new(&row.name).small().disabled(busy))
                                .child(
                                    div()
                                        .text_xs()
                                        .truncate()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(dir_path),
                                ),
                        ),
                    )
                    .child(
                        cell(W_EXE).child(
                            div()
                                .id(SharedString::from(format!("exe-{ix}")))
                                .px_1()
                                .py_0p5()
                                .rounded(px(4.0))
                                .text_xs()
                                .truncate()
                                .cursor_pointer()
                                .hover(|s| s.bg(cx.theme().secondary))
                                .when(row.exe_path.is_empty(), |s| {
                                    s.text_color(cx.theme().muted_foreground)
                                })
                                .child(if row.exe_path.is_empty() {
                                    t!("add.choose_exe").to_string()
                                } else {
                                    row.exe_path.clone()
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.pick_exe(ix, window, cx)
                                })),
                        ),
                    )
                    .child(cell(W_ID).child(Input::new(&row.id).small().disabled(busy)))
                    .child(cell(W_STATUS).child(status_pill(status, cx)))
                    .child(
                        cell(W_ACTIONS).child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new(SharedString::from(format!("add-{ix}")))
                                        .small()
                                        .label(add_label)
                                        .disabled(busy)
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| this.add_row(ix, cx)),
                                        ),
                                )
                                .child(
                                    Button::new(SharedString::from(format!("del-{ix}")))
                                        .small()
                                        .outline()
                                        .icon(IconName::Close)
                                        .tooltip(t!("common.remove"))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.remove_row(ix, cx)
                                        })),
                                ),
                        ),
                    ),
            );
        }

        let pending = self.pending_count();

        v_flex()
            .gap_3()
            .w_full()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(IconName::FolderOpen).small())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .truncate()
                            .text_color(cx.theme().muted_foreground)
                            .child(self.path.clone()),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("batch.hint")),
            )
            .child(
                v_flex()
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded(px(8.0))
                    .child(header)
                    .child(body),
            )
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .pt_1()
                    .child(
                        Checkbox::new("upscale")
                            .label(t!("batch.upscale").to_string())
                            .checked(self.enable_upscale)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.enable_upscale = *checked;
                                cx.notify();
                            })),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                DialogClose::new().child(
                                    Button::new("cancel-batch")
                                        .label(t!("common.close"))
                                        .outline(),
                                ),
                            )
                            .child(
                                Button::new("add-all")
                                    .primary()
                                    .icon(IconName::Plus)
                                    .label(t!("batch.add_all_count", count = pending).to_string())
                                    .disabled(pending == 0)
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.add_all(window, cx)),
                                    ),
                            ),
                    ),
            )
    }
}

/// Open the batch add dialog for a scanned folder.
pub fn open(dir: String, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| BatchAddView::new(dir, window, cx));
    window.open_dialog(cx, move |dialog, window, _| {
        let width = (window.viewport_size().width * 0.72)
            .max(px(640.0))
            .min(px(1000.0));
        dialog
            .title(t!("add.batch"))
            .width(width)
            .child(view.clone())
    });
}
