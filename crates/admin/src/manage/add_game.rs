//! "Add single game" dialog — vnite GameAdder's 3-step flow:
//! Search → Review → Backgrounds. UI-only: mock candidates/metadata for now;
//! the DLsite scraper (src/scraper/dlsite.rs) will replace the mocks later.

use crate::data::{self, GameLibrary};
use crate::scraper::dlsite::{GameMetadata, RelatedSite, SearchResult};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable as _, StyledExt, WindowExt,
    button::{Button, ButtonVariants as _},
    dialog::DialogClose,
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit::{prelude::FluentBuilder as _, *};
use rust_i18n::t;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Search,
    Review,
    Backgrounds,
}

/// Mock search candidates (stand-ins for DLsite search results).
fn candidates() -> Vec<SearchResult> {
    [
        (
            "RJ01114453",
            "サキュバスカフェ",
            "Succubus Cafe",
            "2023-04-15",
            "Circle M",
        ),
        (
            "RJ01234567",
            "ダンジョンクエスト",
            "Dungeon Quest",
            "2024-01-20",
            "Studio K",
        ),
        (
            "RJ01345678",
            "魔法少女ルナ",
            "Magical Girl Luna",
            "2024-06-01",
            "Moon Soft",
        ),
        (
            "RJ01456789",
            "冒険者ギルド",
            "Adventurer Guild",
            "2025-02-14",
            "Guild Works",
        ),
        (
            "RJ01567890",
            "ネコのパズル",
            "Cat Puzzle",
            "2025-09-30",
            "Neko Lab",
        ),
    ]
    .into_iter()
    .map(|(id, name, orig, date, dev)| SearchResult {
        id: id.to_string(),
        name: format!("{name} ({orig})"),
        release_date: date.to_string(),
        developers: vec![dev.to_string()],
    })
    .collect()
}

fn mock_metadata(result: &SearchResult) -> GameMetadata {
    GameMetadata {
        name: result.name.clone(),
        original_name: result.name.clone(),
        release_date: result.release_date.clone(),
        description: "An adventure packed with exploration, battles and story events. \
                      This is placeholder metadata — the DLsite scraper will fill in the real \
                      description, genres and links once wired up."
            .to_string(),
        developers: result.developers.clone(),
        publishers: result.developers.clone(),
        genres: vec!["Role Playing".to_string(), "Adventure".to_string()],
        tags: vec![
            "RPG".to_string(),
            "Fantasy".to_string(),
            "Story Rich".to_string(),
        ],
        related_sites: vec![RelatedSite {
            label: "DLsite".to_string(),
            url: format!(
                "https://www.dlsite.com/maniax/work/=/product_id/{}.html",
                result.id
            ),
        }],
    }
}

/// Mock background choices (stand-ins for scraped sample images).
const BACKGROUNDS: [(&str, f32); 4] = [
    ("Sample 1", 210.0),
    ("Sample 2", 340.0),
    ("Sample 3", 120.0),
    ("Main visual", 45.0),
];

pub struct AddGameView {
    step: Step,
    keyword: Entity<InputState>,
    results: Vec<SearchResult>,
    searched: bool,
    picked: Option<SearchResult>,
    meta: Option<GameMetadata>,
    /// Chosen game folder (host path).
    folder: Option<String>,
    /// Detected/chosen executable, relative to `folder`.
    exe_path: String,
    selected_bg: usize,
    _subscriptions: Vec<Subscription>,
}

impl AddGameView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let keyword =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("add.search_placeholder")));
        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe(&keyword, |this, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.run_search(cx);
            }
        }));
        Self {
            step: Step::Search,
            keyword,
            results: Vec::new(),
            searched: false,
            picked: None,
            meta: None,
            folder: None,
            exe_path: String::new(),
            selected_bg: 0,
            _subscriptions: subscriptions,
        }
    }

    /// Let the user pick the game folder (the executable is auto-detected on
    /// add and can be changed afterwards).
    fn browse_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t!("add.pick_folder").into()),
        });
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(dir) = paths.first() else { return };
            let dir = dir.to_string_lossy().to_string();
            let scan = dir.clone();
            let exe = cx
                .background_spawn(async move {
                    crate::exe::find_best_exe(std::path::Path::new(&scan)).unwrap_or_default()
                })
                .await;
            let _ = cx.update_window(handle, move |_, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.folder = Some(dir);
                    this.exe_path = exe;
                    cx.notify();
                });
            });
        })
        .detach();
    }

    /// Open a file picker to override the executable for the chosen folder.
    fn pick_exe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.folder.clone() else {
            return;
        };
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
            let rel = crate::exe::relative_to_dir(std::path::Path::new(&folder), path);
            let _ = cx.update_window(handle, move |_, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.exe_path = rel;
                    cx.notify();
                });
            });
        })
        .detach();
    }

    /// Mock search: filter candidates by keyword; an embedded RJ/RE/VJ id
    /// resolves directly (mirrors vnite's findIdInName behavior).
    fn run_search(&mut self, cx: &mut Context<Self>) {
        let query = self.keyword.read(cx).value().trim().to_lowercase();
        let ids = crate::scraper::dlsite::extract_ids(&query);
        self.results = candidates()
            .into_iter()
            .filter(|r| {
                query.is_empty()
                    || ids.iter().any(|id| &r.id == id)
                    || r.name.to_lowercase().contains(&query)
                    || r.id.to_lowercase().contains(&query)
            })
            .collect();
        self.searched = true;
        log::debug!("add-game search {query:?}: {} results", self.results.len());
        cx.notify();
    }

    fn pick(&mut self, result: SearchResult, cx: &mut Context<Self>) {
        log::debug!("add-game picked {} ({})", result.name, result.id);
        self.meta = Some(mock_metadata(&result));
        self.picked = Some(result);
        self.step = Step::Review;
        cx.notify();
    }

    fn add_to_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(picked), Some(meta)) = (&self.picked, &self.meta) else {
            return;
        };
        let mut game = data::game_from_dlsite(&picked.id, meta, None);
        // The chosen background drives the placeholder poster color.
        game.poster = data::hue(BACKGROUNDS[self.selected_bg].1);
        // Folder chosen on the Review step; the executable is auto-detected
        // (shown inline) and can be overridden by clicking it.
        game.dir_path = self.folder.clone().unwrap_or_default();
        game.exe_path = self.exe_path.clone();
        let game_id = game.id.clone();
        let source = game.source.clone();
        let settings = crate::settings::AdminSettings::load();
        let token = Some(settings.bangumi_token.clone()).filter(|t| !t.is_empty());
        let locale = crate::scraper::dlsite::Locale::from_language(&settings.scraper_language);
        let handle = window.window_handle();
        log::info!("adding game {game_id} from {source}");
        // Fetch cover + wide banner in the background, then add and persist.
        cx.spawn(async move |_this, cx| {
            let (cover, banner) = cx
                .background_spawn(async move {
                    crate::runtime::block_on(async {
                        let mut cover = String::new();
                        let mut banner = String::new();
                        if let Ok(url) =
                            crate::scraper::fetch_cover(&source, &game_id, token.clone(), locale)
                                .await
                            && let Some(path) = crate::images::download_cover(&url, &game_id).await
                        {
                            cover = path;
                        }
                        if let Ok(url) =
                            crate::scraper::fetch_banner(&source, &game_id, token, locale).await
                            && let Some(path) = crate::images::download_banner(&url, &game_id).await
                        {
                            banner = path;
                        }
                        (cover, banner)
                    })
                })
                .await;
            log::debug!(
                "fetched images: cover={} banner={}",
                !cover.is_empty(),
                !banner.is_empty()
            );
            let _ = cx.update_window(handle, move |_, window, cx| {
                game.cover_path = cover;
                game.banner_path = banner;
                let name = game.title.clone();
                // Persist into the admin settings TOML this app owns.
                wolfshelf_core::admin_store::AdminLibrary::upsert(&game);
                if GameLibrary::add(cx, game) {
                    window.push_notification(t!("notification.added", name = name).to_string(), cx);
                } else {
                    window.push_notification(
                        t!("notification.already_added", name = name).to_string(),
                        cx,
                    );
                }
                window.close_dialog(cx);
            });
        })
        .detach();
    }

    fn step_header(&self, cx: &App) -> Div {
        let steps = [
            (Step::Search, t!("add.step_search")),
            (Step::Review, t!("add.step_review")),
            (Step::Backgrounds, t!("add.step_background")),
        ];
        let mut row = h_flex().gap_2().items_center();
        for (ix, (step, label)) in steps.into_iter().enumerate() {
            if ix > 0 {
                row = row.child(
                    Icon::new(IconName::ChevronRight)
                        .size(wolfshelf_ui::scale::scaled(12.0))
                        .opacity(0.5),
                );
            }
            let active = self.step == step;
            row = row.child(
                div()
                    .text_xs()
                    .when(active, |s| s.font_semibold().text_color(cx.theme().primary))
                    .when(!active, |s| s.text_color(cx.theme().muted_foreground))
                    .child(label),
            );
        }
        row
    }

    fn render_search(&self, cx: &mut Context<Self>) -> Div {
        let mut list = v_flex()
            .id("search-results")
            .gap_1()
            .max_h(wolfshelf_ui::scale::scaled(320.0))
            .overflow_y_scroll();
        if self.searched && self.results.is_empty() {
            list = list.child(
                div()
                    .py_6()
                    .text_center()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("add.no_results")),
            );
        }
        for result in self.results.clone() {
            let id = result.id.clone();
            list = list.child(
                div()
                    .id(SharedString::from(format!("result-{id}")))
                    .h_flex()
                    .gap_3()
                    .items_center()
                    .px_3()
                    .py_2()
                    .rounded(wolfshelf_ui::scale::scaled(8.0))
                    .border_1()
                    .border_color(cx.theme().border)
                    .cursor_pointer()
                    .hover(|s| s.bg(cx.theme().secondary))
                    .child(
                        div()
                            .w(wolfshelf_ui::scale::scaled(90.0))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(result.id.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .truncate()
                            .child(result.name.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(result.developers.first().cloned().unwrap_or_default()),
                    )
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .size(wolfshelf_ui::scale::scaled(14.0))
                            .opacity(0.5),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(r) = this.results.iter().find(|r| r.id == id) {
                            this.pick(r.clone(), cx);
                        }
                    })),
            );
        }

        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&self.keyword).cleanable(true)),
                    )
                    .child(
                        Button::new("do-search")
                            .primary()
                            .icon(IconName::Search)
                            .label(t!("common.search"))
                            .on_click(cx.listener(|this, _, _, cx| this.run_search(cx))),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("add.mock_note")),
            )
            .child(list)
    }

    fn render_review(&self, cx: &mut Context<Self>) -> Div {
        let Some(meta) = &self.meta else {
            return v_flex();
        };
        let mut tags = h_flex().flex_wrap().gap_2();
        for tag in &meta.tags {
            tags = tags.child(
                div()
                    .px_2()
                    .py_0p5()
                    .rounded_full()
                    .bg(cx.theme().secondary)
                    .text_xs()
                    .child(tag.clone()),
            );
        }
        v_flex()
            .gap_3()
            .child(div().text_xl().font_bold().child(meta.name.clone()))
            .child(
                h_flex()
                    .gap_6()
                    .text_sm()
                    .child(field(t!("add.release"), meta.release_date.clone(), cx))
                    .child(field(
                        t!("properties.developer"),
                        meta.developers.first().cloned().unwrap_or_default(),
                        cx,
                    ))
                    .child(field(
                        t!("add.id"),
                        self.picked
                            .as_ref()
                            .map(|p| p.id.clone())
                            .unwrap_or_default(),
                        cx,
                    )),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(t!("properties.game_folder")),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div().flex_1().min_w_0().truncate().text_sm().child(
                                    self.folder
                                        .clone()
                                        .unwrap_or_else(|| t!("add.no_folder").to_string()),
                                ),
                            )
                            .child(
                                Button::new("browse-folder")
                                    .small()
                                    .outline()
                                    .icon(IconName::FolderOpen)
                                    .label(t!("common.browse"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.browse_folder(window, cx)
                                    })),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(t!("properties.executable")),
                    )
                    .child(
                        div()
                            .id("pick-exe")
                            .px_2()
                            .py_1()
                            .rounded(wolfshelf_ui::scale::scaled(6.0))
                            .border_1()
                            .border_color(cx.theme().border)
                            .text_sm()
                            .truncate()
                            .cursor_pointer()
                            .hover(|s| s.bg(cx.theme().secondary))
                            .when(self.exe_path.is_empty(), |s| {
                                s.text_color(cx.theme().muted_foreground)
                            })
                            .child(if self.exe_path.is_empty() {
                                t!("add.choose_exe").to_string()
                            } else {
                                self.exe_path.clone()
                            })
                            .on_click(cx.listener(|this, _, window, cx| this.pick_exe(window, cx))),
                    ),
            )
            .child(tags)
            .child(
                div()
                    .id("review-desc")
                    .max_h(wolfshelf_ui::scale::scaled(160.0))
                    .overflow_y_scroll()
                    .text_sm()
                    .line_height(relative(1.6))
                    .child(meta.description.clone()),
            )
    }

    fn render_backgrounds(&self, cx: &mut Context<Self>) -> Div {
        let mut grid = h_flex().flex_wrap().gap_3();
        for (ix, (label, hue)) in BACKGROUNDS.into_iter().enumerate() {
            let selected = self.selected_bg == ix;
            grid = grid.child(
                v_flex()
                    .id(ix)
                    .gap_1()
                    .cursor_pointer()
                    .child(
                        div()
                            .w(wolfshelf_ui::scale::scaled(140.0))
                            .h(wolfshelf_ui::scale::scaled(90.0))
                            .rounded(wolfshelf_ui::scale::scaled(8.0))
                            .bg(data::hue(hue))
                            .border_2()
                            .border_color(if selected {
                                cx.theme().primary
                            } else {
                                gpui_kit::transparent_black()
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(selected, |s| {
                                s.child(
                                    Icon::new(IconName::Check).text_color(hsla(0.0, 0.0, 1.0, 0.9)),
                                )
                            }),
                    )
                    .child(div().text_xs().text_center().child(label))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_bg = ix;
                        cx.notify();
                    })),
            );
        }
        v_flex()
            .gap_3()
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("add.background_note")),
            )
            .child(grid)
    }

    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let mut row = h_flex().justify_end().gap_2().pt_2();
        match self.step {
            Step::Search => {
                row = row.child(
                    DialogClose::new().child(
                        Button::new("cancel-add")
                            .label(t!("common.cancel"))
                            .outline(),
                    ),
                );
            }
            Step::Review => {
                row = row
                    .child(
                        Button::new("back-search")
                            .label(t!("common.back"))
                            .outline()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.step = Step::Search;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("to-backgrounds")
                            .primary()
                            .label(t!("add.choose_background"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.step = Step::Backgrounds;
                                cx.notify();
                            })),
                    );
            }
            Step::Backgrounds => {
                row = row
                    .child(
                        Button::new("back-review")
                            .label(t!("common.back"))
                            .outline()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.step = Step::Review;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("confirm-add")
                            .primary()
                            .icon(IconName::Plus)
                            .label(t!("add.confirm"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.add_to_library(window, cx)),
                            ),
                    );
            }
        }
        row
    }
}

fn field(label: impl Into<SharedString>, value: String, cx: &App) -> Div {
    let label: SharedString = label.into();
    v_flex()
        .gap_0p5()
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(label),
        )
        .child(div().text_sm().child(value))
}

impl Render for AddGameView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.step {
            Step::Search => self.render_search(cx),
            Step::Review => self.render_review(cx),
            Step::Backgrounds => self.render_backgrounds(cx),
        };
        v_flex()
            .gap_4()
            .w_full()
            .child(self.step_header(cx))
            .child(content)
            .child(self.footer(cx))
    }
}

/// Open the add-game dialog.
pub fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| AddGameView::new(window, cx));
    window.open_dialog(cx, move |dialog, window, _| {
        let width = (window.viewport_size().width * 0.45)
            .max(wolfshelf_ui::scale::scaled(480.0))
            .min(wolfshelf_ui::scale::scaled(680.0));
        dialog
            .title(t!("add.title"))
            .width(width)
            .child(view.clone())
    });
}
