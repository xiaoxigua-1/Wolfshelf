//! "Add game" dialog: confirm the detected name/id and pick the scraper source.
//!
//! Mirrors vnite's GameAdder search step — data source, game name and game id
//! are editable before the metadata is fetched.

use std::rc::Rc;

use gpui_kit::component::{
    ActiveTheme, IndexPath, WindowExt as _,
    button::{Button, ButtonVariants as _},
    dialog::{DialogAction, DialogClose, DialogFooter},
    h_flex,
    input::{Input, InputState},
    select::{Select, SelectState},
    v_flex,
};
use gpui_kit::{
    AnyElement, App, AppContext as _, IntoElement as _, ParentElement as _, Styled as _, Window,
    div,
};
use rust_i18n::t;

use super::SOURCES;

/// What the picker detected for the game being added.
#[derive(Clone)]
pub struct Draft {
    /// Folder name derived search term.
    pub name: String,
    /// Detected store id (e.g. `RJ123456`), possibly empty.
    pub id: String,
    /// The executable's folder and relative executable.
    pub dir_path: String,
    pub exe_path: String,
}

/// The values confirmed in the dialog.
pub struct Confirmed {
    pub source: String,
    pub name: String,
    pub id: String,
}

/// Open the add-game form. `on_confirm` runs with the chosen source/name/id.
pub fn open(
    draft: Draft,
    default_source: &str,
    window: &mut Window,
    cx: &mut App,
    on_confirm: impl Fn(Confirmed, &mut Window, &mut App) + 'static,
) {
    let sources: Vec<String> = SOURCES.iter().map(|source| source.to_string()).collect();
    let selected = sources
        .iter()
        .position(|source| source.eq_ignore_ascii_case(default_source))
        .unwrap_or(0);
    let source_select =
        cx.new(|cx| SelectState::new(sources, Some(IndexPath::new(selected)), window, cx));
    let name_input = cx.new(|cx| InputState::new(window, cx).default_value(draft.name.clone()));
    let id_input = cx.new(|cx| InputState::new(window, cx).default_value(draft.id.clone()));

    let path = if draft.exe_path.is_empty() {
        draft.dir_path.clone()
    } else {
        format!("{}/{}", draft.dir_path, draft.exe_path)
    };
    let on_confirm = Rc::new(on_confirm);

    window.open_dialog(cx, move |dialog, _, cx| {
        let source_select = source_select.clone();
        let name_input = name_input.clone();
        let id_input = id_input.clone();
        let on_confirm = on_confirm.clone();
        let muted = cx.theme().muted_foreground;

        dialog
            .title(t!("admin.games.add_single"))
            .width(wolfshelf_ui::scale::scaled(460.0))
            .child(
                v_flex()
                    .w_full()
                    .gap_3()
                    .child(div().text_xs().text_color(muted).child(path.clone()))
                    .child(field(
                        t!("add.source").to_string(),
                        muted,
                        Select::new(&source_select).into_any_element(),
                    ))
                    .child(field(
                        t!("add.name").to_string(),
                        muted,
                        Input::new(&name_input).into_any_element(),
                    ))
                    .child(field(
                        t!("add.id").to_string(),
                        muted,
                        Input::new(&id_input).into_any_element(),
                    ))
                    .child(div().text_xs().text_color(muted).child(t!("add.id_hint"))),
            )
            .footer(
                DialogFooter::new()
                    .child(DialogClose::new().trigger(|button| button.label(t!("common.cancel"))))
                    .child(
                        DialogAction::new().child(
                            Button::new("confirm-add-game")
                                .primary()
                                .label(t!("common.add")),
                        ),
                    ),
            )
            .on_ok(move |_, window, cx| {
                let source = source_select
                    .read(cx)
                    .selected_value()
                    .cloned()
                    .unwrap_or_else(|| SOURCES[0].to_string());
                on_confirm(
                    Confirmed {
                        source,
                        name: name_input.read(cx).value().trim().to_string(),
                        id: id_input.read(cx).value().trim().to_string(),
                    },
                    window,
                    cx,
                );
                true
            })
    });
}

fn field(label: String, muted: gpui_kit::Hsla, control: AnyElement) -> AnyElement {
    h_flex()
        .w_full()
        .items_center()
        .gap_3()
        .child(
            div()
                .w(wolfshelf_ui::scale::scaled(96.0))
                .flex_shrink_0()
                .text_sm()
                .text_color(muted)
                .child(label),
        )
        .child(div().flex_1().min_w_0().child(control))
        .into_any_element()
}
