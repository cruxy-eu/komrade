//! The file tree: the files of the selected row under their folders, nested, each with the lines it gains and loses.

use std::rc::Rc;

use gpui::{
    AnyElement, Div, IntoElement, SharedString, Stateful, UniformListScrollHandle, div, prelude::*,
    px, uniform_list,
};
use komrade_hq_theme::{Icon, Theme};
use komrade_review_diff::FileStatus;

use super::Run;
use crate::state::ChangeCommand;
use crate::tree::{FolderView, TreeRow};
use crate::view::{FileView, FilesView, Fold};
use crate::words;

/// The width of the file tree of the mockup.
pub const WIDTH: f32 = 232.;

/// How far a row stands in from the start of its own row, as in the mockup.
const PADDING: f32 = 8.;

/// How far a row stands in from the folder that holds it: a file in a folder at the root stands in 24, as in the
/// mockup.
const IN_FOLDER: f32 = 16.;

pub(super) fn files(
    scroll: &UniformListScrollHandle,
    files: &FilesView,
    theme: &Theme,
    run: &Run,
) -> impl IntoElement + use<> {
    let head = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .pt(px(2.))
        .pb(px(8.))
        .px(px(8.))
        .text_size(theme.small_size)
        .text_color(theme.muted)
        .child(words::files(files.count))
        .child(lines(files.added, files.removed, theme));
    let tree = self::tree(scroll, files, theme, run);
    div()
        .w(px(WIDTH))
        .flex_none()
        .flex()
        .flex_col()
        .px(px(6.))
        .py(px(10.))
        .border_r_1()
        .border_color(theme.line)
        .text_size(px(12.5))
        .child(head)
        .child(tree)
}

/// The rows of the tree that are in sight. Only the ones on the screen are drawn, and every row is as high as every
/// other.
fn tree(
    scroll: &UniformListScrollHandle,
    files: &FilesView,
    theme: &Theme,
    run: &Run,
) -> impl IntoElement + use<> {
    let tree = files.tree.clone();
    let at = files.at.and_then(|at| tree.sight_of(at));
    let drawn_in = Rc::new(theme.clone());
    let run = Rc::clone(run);
    uniform_list("files", tree.shown.len(), move |range, _, _| {
        range
            .filter_map(|sight| {
                let (row, fold) = tree.in_sight(sight)?;
                let selection = if at == Some(sight) {
                    Selection::At
                } else {
                    Selection::Elsewhere
                };
                Some(match row {
                    TreeRow::Folder(folder) => {
                        self::folder(folder, fold, selection, &drawn_in, &run).into_any_element()
                    }
                    TreeRow::File(file) => {
                        self::file(file, selection, &drawn_in, &run).into_any_element()
                    }
                })
            })
            .collect::<Vec<AnyElement>>()
    })
    .track_scroll(scroll)
    .flex_1()
    .min_h_0()
}

/// Whether a row of the tree is the one I am at: the file, or the collapsed folder that holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Selection {
    At,
    Elsewhere,
}

/// The lines a file or a change gains and loses: `+86 −12`. A side with no line is left out.
pub(super) fn lines(added: u32, removed: u32, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .gap(px(6.))
        .font_family(theme.mono.clone())
        .text_size(px(11.))
        .children((added > 0).then(|| div().text_color(theme.green).child(words::added(added))))
        .children((removed > 0).then(|| div().text_color(theme.red).child(words::removed(removed))))
}

fn entry(depth: usize, selection: Selection, theme: &Theme) -> Div {
    let depth = u16::try_from(depth).unwrap_or(u16::MAX);
    div()
        .w_full()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .pl(px(PADDING + IN_FOLDER * f32::from(depth)))
        .pr(px(PADDING))
        .py(px(4.))
        .rounded(px(5.))
        .whitespace_nowrap()
        .cursor_pointer()
        .map(|this| match selection {
            Selection::At => this.bg(theme.select),
            Selection::Elsewhere => this.hover(|style| style.bg(theme.hover)),
        })
}

fn folder(
    folder: &FolderView,
    fold: Fold,
    selection: Selection,
    theme: &Theme,
    run: &Run,
) -> Stateful<Div> {
    let path = folder.path.clone();
    let chevron = match fold {
        Fold::Expanded => Icon::ChevronDown,
        Fold::Collapsed => Icon::Chevron,
    };
    entry(folder.depth, selection, theme)
        .id(SharedString::from(format!("folder:{}", folder.path)))
        .text_color(match selection {
            Selection::At => theme.text,
            Selection::Elsewhere => theme.muted,
        })
        .on_click({
            let run = Rc::clone(run);
            move |_, window, cx| {
                run(
                    ChangeCommand::ToggleFolder { path: path.clone() },
                    window,
                    cx,
                )
            }
        })
        .child(chevron.in_colour(theme.muted))
        .child(div().min_w_0().truncate().child(folder.name.clone()))
}

fn file(file: &FileView, selection: Selection, theme: &Theme, run: &Run) -> Stateful<Div> {
    let path = file.path.clone();
    let name = div().min_w_0().truncate().child(file.name.clone());
    let name = if file.status == FileStatus::Deleted {
        name.line_through()
    } else {
        name
    };
    entry(file.depth, selection, theme)
        .id(SharedString::from(format!("file:{}", file.path)))
        .text_color(match selection {
            Selection::At => theme.text,
            Selection::Elsewhere => theme.text_2,
        })
        .on_click({
            let run = Rc::clone(run);
            move |_, window, cx| run(ChangeCommand::SelectFile { path: path.clone() }, window, cx)
        })
        .child(name)
        .children(
            file.unseen
                .then(|| div().flex_none().text_color(theme.yellow).child("•")),
        )
        .child(
            div()
                .ml_auto()
                .child(lines(file.added, file.removed, theme)),
        )
}
