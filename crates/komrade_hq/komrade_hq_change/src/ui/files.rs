//! The files at the side: the ones that changed under their folders, nested, each with a mark that says how.

use std::rc::Rc;

use gpui::{
    AnyElement, Div, IntoElement, SharedString, Stateful, UniformListScrollHandle, div, prelude::*,
    px, uniform_list,
};
use komrade_hq_theme::bits::HEAD_HEIGHT;
use komrade_hq_theme::{Icon, Theme};
use komrade_review_diff::FileStatus;

use super::{Run, head};
use crate::options::FileTree;
use crate::state::ChangeCommand;
use crate::tree::{FolderView, TreeRow};
use crate::view::{ChangeView, FileView, FilesView, Fold};
use crate::words;

/// The width of the files of the page.
pub const WIDTH: f32 = 276.;

/// The height of a row of the page.
const ROW: f32 = 28.;

/// How far a folder at the root stands in, and how much further a row does for each folder that holds it.
const PADDING: f32 = 8.;
const IN_FOLDER: f32 = 15.;

/// How far the icon of a file stands behind the chevron of a folder that is as deep.
const PAST_THE_CHEVRON: f32 = 19.;

/// The files of what `view` shows, or none of them while it shows why there are none.
pub(super) fn files(
    scroll: &UniformListScrollHandle,
    view: &ChangeView,
    width: f32,
    theme: &Theme,
    run: &Run,
) -> impl IntoElement + use<> {
    let files = match view {
        ChangeView::Files(files) if !files.tree.rows.is_empty() => Some(files),
        _ => None,
    };
    let count = files.map(|files| {
        div()
            .text_size(theme.small_size)
            .text_color(theme.faint)
            .child(files.count.to_string())
    });
    let head = div()
        .h(px(HEAD_HEIGHT))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .pl(px(18.))
        .pr(px(10.))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(5.))
                .child("Changed")
                .children(count),
        )
        .child(sum(files.map(Box::as_ref), theme))
        .child(
            div()
                .flex_none()
                .child(head::files_button(FileTree::Shown, theme, run)),
        );
    div()
        .w(px(width))
        .flex_none()
        .flex()
        .flex_col()
        .border_l_1()
        .border_color(theme.line)
        .bg(theme.panel)
        .child(head)
        .children(files.map(|files| tree(scroll, files, theme, run)))
}

/// The lines that the whole change gains and loses, or nothing where there is no room for both: they go to a line that is
/// out of sight then, because half of a number reads as another one.
fn sum(files: Option<&FilesView>, theme: &Theme) -> Div {
    const LINE: f32 = 16.;
    // Only what comes after something on a line goes to the next one.
    let first = || div().w(px(0.)).h(px(LINE));
    div()
        .flex_1()
        .min_w_0()
        .h(px(LINE))
        .line_height(px(LINE))
        .overflow_hidden()
        .flex()
        .flex_wrap()
        .child(first())
        .children(files.map(|files| lines(files.added, files.removed, theme)))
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
    .px(px(8.))
    .pb(px(8.))
}

/// Whether a row of the tree is the one I am at: the file, or the collapsed folder that holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Selection {
    At,
    Elsewhere,
}

/// The lines a file or a change gains and loses: `+86 −12`. A side with no line is left out.
pub(super) fn lines(added: u32, removed: u32, theme: &Theme) -> Div {
    let some = |lines: u32| (lines > 0).then_some(lines);
    counts(some(added), some(removed), theme)
}

/// The same with both sides, also one with no line: `+5 −0`.
pub(super) fn lines_of_both_sides(added: u32, removed: u32, theme: &Theme) -> Div {
    counts(Some(added), Some(removed), theme)
}

fn counts(added: Option<u32>, removed: Option<u32>, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .gap(px(6.))
        .font_family(theme.mono.clone())
        .text_size(px(11.))
        .children(added.map(|lines| div().text_color(theme.green).child(words::added(lines))))
        .children(removed.map(|lines| div().text_color(theme.red).child(words::removed(lines))))
}

/// A row that stands in `behind` from the start of a folder that is as deep as it is.
fn entry(depth: usize, behind: f32, selection: Selection, theme: &Theme) -> Div {
    let depth = u16::try_from(depth).unwrap_or(u16::MAX);
    div()
        .h(px(ROW))
        .w_full()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .pl(px(PADDING + behind + IN_FOLDER * f32::from(depth)))
        .pr(px(10.))
        .rounded(px(6.))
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
    entry(folder.depth, 0., selection, theme)
        .id(SharedString::from(format!("folder:{}", folder.path)))
        .text_color(match selection {
            Selection::At => theme.text,
            Selection::Elsewhere => theme.text_2,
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
        .child(chevron.in_colour(theme.faint).size(px(12.)))
        .child(Icon::Folder.in_colour(theme.faint).size(px(15.)))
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
    entry(file.depth, PAST_THE_CHEVRON, selection, theme)
        .id(SharedString::from(format!("file:{}", file.path)))
        .text_color(match selection {
            Selection::At => theme.text,
            Selection::Elsewhere => theme.text_2,
        })
        .on_click({
            let run = Rc::clone(run);
            move |_, window, cx| run(ChangeCommand::SelectFile { path: path.clone() }, window, cx)
        })
        .child(Icon::File.in_colour(theme.faint).size(px(15.)))
        .child(name)
        .children(
            file.unseen
                .then(|| div().flex_none().text_color(theme.yellow).child("•")),
        )
        .child(
            div()
                .ml_auto()
                .flex_none()
                .text_size(px(11.5))
                .text_color(theme.accent_text)
                .child(words::file_mark(&file.status)),
        )
}
