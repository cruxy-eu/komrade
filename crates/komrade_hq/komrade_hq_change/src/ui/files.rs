//! The file tree: the files of the selected row under their folders, each with the lines it gains and loses.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, Div, IntoElement, SharedString, Stateful, UniformListScrollHandle, div, prelude::*,
    px, uniform_list,
};
use komrade_hq_theme::{Icon, Theme};
use komrade_review_diff::FileStatus;

use super::Run;
use crate::state::ChangeCommand;
use crate::view::{FileView, FilesView, TreeRow};
use crate::words;

/// The width of the file tree of the mockup.
pub const WIDTH: f32 = 232.;

/// How far a file stands in from its folder.
const IN_FOLDER: f32 = 24.;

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

/// The rows of the tree. Only the ones in sight are drawn, and every row is as high as every other.
fn tree(
    scroll: &UniformListScrollHandle,
    files: &FilesView,
    theme: &Theme,
    run: &Run,
) -> impl IntoElement + use<> {
    let rows = Arc::clone(&files.tree);
    let at = files.at;
    let drawn_in = Rc::new(theme.clone());
    let run = Rc::clone(run);
    uniform_list("files", rows.len(), move |range, _, _| {
        range
            .map(|row| match &rows[row] {
                TreeRow::Folder { path } => folder(path, &drawn_in).into_any_element(),
                TreeRow::File(file) => {
                    let selection = if at == Some(row) {
                        Selection::At
                    } else {
                        Selection::Elsewhere
                    };
                    self::file(file, selection, &drawn_in, &run).into_any_element()
                }
            })
            .collect::<Vec<AnyElement>>()
    })
    .track_scroll(scroll)
    .flex_1()
    .min_h_0()
}

/// Whether a file of the tree is the one I am at.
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

fn entry() -> Div {
    div()
        .w_full()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .px(px(8.))
        .py(px(4.))
        .rounded(px(5.))
        .whitespace_nowrap()
}

fn folder(path: &str, theme: &Theme) -> Div {
    entry()
        .text_color(theme.muted)
        .child(Icon::ChevronDown.in_colour(theme.muted))
        .child(div().min_w_0().truncate().child(path.to_owned()))
}

fn file(file: &FileView, selection: Selection, theme: &Theme, run: &Run) -> Stateful<Div> {
    let path = file.path.clone();
    let name = div().min_w_0().truncate().child(file.name.clone());
    let name = if file.status == FileStatus::Deleted {
        name.line_through()
    } else {
        name
    };
    entry()
        .id(SharedString::from(format!("file:{}", file.path)))
        .cursor_pointer()
        .map(|this| {
            if file.in_folder {
                this.pl(px(IN_FOLDER))
            } else {
                this
            }
        })
        .map(|this| {
            if selection == Selection::At {
                this.bg(theme.select).text_color(theme.text)
            } else {
                this.text_color(theme.text_2)
                    .hover(|style| style.bg(theme.hover))
            }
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
