//! Built-in file / folder picker.
//!
//! The desktop portals are not usable here: Wolf streams the app inside a
//! compositor without a window manager that force-fullscreens every toplevel,
//! so the GTK portal dialog loses its header bar and action area. This picker
//! is rendered with gpui-kit like the rest of the app, so it fills the stream
//! correctly at every resolution.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::InteractiveElementExt as _;
use gpui_kit::component::{
    ActiveTheme, Icon, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use crate::scale::scaled;

/// What the picker returns.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A single file.
    File,
    /// A folder (the folder currently shown).
    Directory,
}

/// Picker configuration.
pub struct Options {
    pub kind: Kind,
    pub title: SharedString,
    /// Where to start; falls back to the home directory.
    pub start: Option<PathBuf>,
    /// Lowercase extensions to show in [`Kind::File`] mode (e.g. `["exe"]`).
    /// Empty shows every file.
    pub extensions: Vec<String>,
}

/// Open the picker; `on_pick` runs once the user confirms.
pub fn open(
    options: Options,
    window: &mut Window,
    cx: &mut App,
    on_pick: impl Fn(PathBuf, &mut Window, &mut App) + 'static,
) {
    let title = options.title.clone();
    let view = cx.new(|cx| FilePickerView::new(window, cx, options, Rc::new(on_pick)));
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title(title.clone())
            .width(scaled(640.0))
            // The dialog binds Enter to "confirm"; keep it open so Enter in the
            // path field only navigates the list below.
            .on_ok(|_, _, _| false)
            .child(view.clone())
    });
}

#[derive(Clone)]
struct Entry {
    path: PathBuf,
    name: String,
    is_dir: bool,
}

struct FilePickerView {
    kind: Kind,
    extensions: Vec<String>,
    dir: PathBuf,
    entries: Vec<Entry>,
    selected: Option<PathBuf>,
    path_input: Entity<InputState>,
    error: Option<SharedString>,
    on_pick: Rc<dyn Fn(PathBuf, &mut Window, &mut App)>,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl FilePickerView {
    fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        options: Options,
        on_pick: Rc<dyn Fn(PathBuf, &mut Window, &mut App)>,
    ) -> Self {
        let dir = options
            .start
            .filter(|path| path.is_dir())
            .or_else(|| std::env::var("HOME").ok().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("/"));
        let path_input = cx
            .new(|cx| InputState::new(window, cx).default_value(dir.to_string_lossy().to_string()));
        let mut view = Self {
            kind: options.kind,
            extensions: options.extensions,
            dir,
            entries: Vec::new(),
            selected: None,
            path_input,
            error: None,
            on_pick,
            scroll: ScrollHandle::new(),
            _subscriptions: Vec::new(),
        };
        view.refresh_entries();
        view._subscriptions.push(cx.subscribe(
            &view.path_input,
            |this, _, event: &InputEvent, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.navigate_typed(cx);
                }
            },
        ));
        view
    }

    /// Re-read the current directory.
    fn refresh_entries(&mut self) {
        let mut entries = Vec::new();
        self.error = None;
        match std::fs::read_dir(&self.dir) {
            Ok(read) => {
                for entry in read.flatten() {
                    let path = entry.path();
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.starts_with('.') {
                        continue;
                    }
                    let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
                    // Folder mode only lists folders.
                    if !is_dir && (self.kind == Kind::Directory || !self.matches_filter(&path)) {
                        continue;
                    }
                    entries.push(Entry { path, name, is_dir });
                }
            }
            Err(err) => {
                self.error = Some(format!("{}: {err}", self.dir.display()).into());
            }
        }
        entries.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        self.entries = entries;
        self.selected = None;
    }

    fn matches_filter(&self, path: &Path) -> bool {
        if self.extensions.is_empty() {
            return true;
        }
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| {
                let ext = ext.to_ascii_lowercase();
                self.extensions.iter().any(|wanted| wanted == &ext)
            })
            .unwrap_or(false)
    }

    /// Enter `dir` and keep the path field in sync.
    fn go(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !dir.is_dir() {
            self.error = Some(t!("file_picker.invalid_folder").into());
            cx.notify();
            return;
        }
        self.dir = dir;
        self.refresh_entries();
        let value = self.dir.to_string_lossy().to_string();
        self.path_input
            .update(cx, |state, cx| state.set_value(value, window, cx));
        self.scroll.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    /// Sync the list with what was typed, used on Enter. Never confirms: the
    /// Enter key must navigate, not submit.
    fn navigate_typed(&mut self, cx: &mut Context<Self>) {
        let typed = self.path_input.read(cx).value().trim().to_string();
        if typed.is_empty() {
            return;
        }
        let path = PathBuf::from(&typed);
        if path.is_dir() {
            self.dir = path;
            self.refresh_entries();
            cx.notify();
        } else if path.is_file() && self.kind == Kind::File {
            // Show the file's folder and highlight it in the list.
            if let Some(parent) = path.parent() {
                if parent != self.dir {
                    self.dir = parent.to_path_buf();
                    self.refresh_entries();
                }
            }
            self.selected = Some(path);
            cx.notify();
        } else {
            self.error = Some(t!("file_picker.not_found").into());
            cx.notify();
        }
    }

    /// Click / double click on a row.
    fn activate(
        &mut self,
        path: PathBuf,
        confirm: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if path.is_dir() {
            self.go(path, window, cx);
            return;
        }
        if self.kind == Kind::Directory {
            return;
        }
        self.selected = Some(path);
        if confirm {
            self.confirm(window, cx);
        } else {
            cx.notify();
        }
    }

    /// Confirm the current selection.
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.path_input.read(cx).value().trim().to_string();
        let chosen = match self.kind {
            Kind::Directory => {
                let dir = if typed.is_empty() {
                    self.dir.clone()
                } else {
                    PathBuf::from(&typed)
                };
                dir.is_dir().then_some(dir)
            }
            Kind::File => {
                if !typed.is_empty() && Path::new(&typed).is_file() {
                    Some(PathBuf::from(&typed))
                } else {
                    self.selected.clone()
                }
            }
        };
        match chosen {
            Some(path) => {
                // Close first: the callback may open another dialog (e.g. the
                // add-game form) and that one must stay open.
                window.close_dialog(cx);
                (self.on_pick)(path, window, cx);
            }
            None => {
                self.error = Some(
                    t!(if self.kind == Kind::Directory {
                        "file_picker.pick_folder"
                    } else {
                        "file_picker.pick_file"
                    })
                    .into(),
                );
                cx.notify();
            }
        }
    }

    fn row(&self, ix: usize, entry: &Entry, cx: &mut Context<Self>) -> AnyElement {
        let is_selected = self.selected.as_ref() == Some(&entry.path);
        let path_click = entry.path.clone();
        let path_double = entry.path.clone();
        let muted = cx.theme().muted_foreground;

        h_flex()
            .id(("file-picker-row", ix))
            .w_full()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .rounded(scaled(4.0))
            .cursor_pointer()
            .when(is_selected, |this| this.bg(cx.theme().secondary))
            .hover(|this| this.bg(cx.theme().secondary_hover))
            .child(
                Icon::new(if entry.is_dir {
                    IconName::Folder
                } else {
                    IconName::File
                })
                .size(scaled(14.0))
                .text_color(muted),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .child(entry.name.clone()),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.activate(path_click.clone(), false, window, cx);
            }))
            .on_double_click(cx.listener(move |this, _, window, cx| {
                this.activate(path_double.clone(), true, window, cx);
            }))
            .into_any_element()
    }
}

impl Render for FilePickerView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = v_flex()
            .id("file-picker-list")
            .w_full()
            .gap_0p5()
            .h(scaled(340.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        if self.entries.is_empty() {
            list = list.child(
                div()
                    .p_4()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("file_picker.empty")),
            );
        }
        for (ix, entry) in self.entries.clone().iter().enumerate() {
            list = list.child(self.row(ix, entry, cx));
        }

        let name_hint = match self.kind {
            Kind::Directory => t!("file_picker.folder_hint").to_string(),
            Kind::File if self.selected.is_some() => self
                .selected
                .as_ref()
                .map(|path| path.to_string_lossy().to_string())
                .unwrap_or_default(),
            Kind::File => t!("file_picker.file_hint").to_string(),
        };

        v_flex()
            .w_full()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("file-picker-up")
                            .ghost()
                            .icon(IconName::ArrowUp)
                            .tooltip(t!("file_picker.up"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(parent) = this.dir.parent() {
                                    this.go(parent.to_path_buf(), window, cx);
                                }
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.path_input).cleanable(true)),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .rounded(scaled(6.0))
                    .border_1()
                    .border_color(cx.theme().border)
                    .p_1()
                    .child(list),
            )
            .child(
                div()
                    .w_full()
                    .truncate()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(name_hint),
            )
            .when_some(self.error.clone(), |this, error| {
                this.child(div().text_xs().text_color(cx.theme().danger).child(error))
            })
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .pt_1()
                    .child(
                        Button::new("file-picker-cancel")
                            .outline()
                            .label(t!("common.cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("file-picker-select")
                            .primary()
                            .label(t!("file_picker.select"))
                            .on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))),
                    ),
            )
    }
}
