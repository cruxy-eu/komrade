//! The lines of Display options that are the change's: the file tree, which files the code shows, and how large
//! it is. The app hands them to the menu, which the inbox draws.

use std::rc::Rc;

use gpui::{AnyElement, App, ClickEvent, IntoElement, Window, prelude::*};
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::{Choice, menu_choice, menu_title};

use super::Run;
use crate::options::{ChangeOptions, CodeZoom, DiffScope, FileTree};
use crate::state::ChangeCommand;
use crate::words;

/// The lines of Display options that set how the files of a change are shown, as `options` has them now.
pub fn display_options(options: ChangeOptions, theme: &Theme, run: &Run) -> Vec<AnyElement> {
    let click = |command: ChangeCommand| {
        let run = Rc::clone(run);
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            run(command.clone(), window, cx);
        }
    };
    let choice = |in_effect: bool| {
        if in_effect {
            Choice::InEffect
        } else {
            Choice::Offered
        }
    };
    let tree = |id: &'static str, tree: FileTree| {
        menu_choice(
            id,
            words::file_tree(tree),
            choice(options.file_tree == tree),
            theme,
        )
        .on_click(click(ChangeCommand::Tree { file_tree: tree }))
    };
    let scope = |id: &'static str, scope: DiffScope| {
        menu_choice(
            id,
            words::scope(scope),
            choice(options.scope == scope),
            theme,
        )
        .on_click(click(ChangeCommand::Scope { scope }))
    };
    let size = |id: &'static str, label: &str, command: ChangeCommand, in_effect: bool| {
        menu_choice(id, label, choice(in_effect), theme).on_click(click(command))
    };
    vec![
        menu_title("File tree", theme).into_any_element(),
        tree("file-tree-shown", FileTree::Shown).into_any_element(),
        tree("file-tree-hidden", FileTree::Hidden).into_any_element(),
        menu_title("Files", theme).into_any_element(),
        scope("one-file", DiffScope::OneFile).into_any_element(),
        scope("all-files", DiffScope::AllFiles).into_any_element(),
        menu_title(&words::code_size(options.zoom), theme).into_any_element(),
        size("zoom-in", "Larger  ⌘+", ChangeCommand::ZoomIn, false).into_any_element(),
        size("zoom-out", "Smaller  ⌘−", ChangeCommand::ZoomOut, false).into_any_element(),
        size(
            "zoom-reset",
            "Actual size  ⌘0",
            ChangeCommand::ZoomReset,
            options.zoom == CodeZoom::ACTUAL,
        )
        .into_any_element(),
    ]
}
