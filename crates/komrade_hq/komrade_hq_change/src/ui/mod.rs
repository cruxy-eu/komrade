//! The view of what a workspace changes, drawn with gpui: Changes, which is the head of a change over the diff of the
//! file I am at or of every file, or why there is none to show; and the files, which stand at the side of the window.
//!
//! It draws what [`ChangeView`] shows and decides nothing: a click runs a command of the change, through the
//! [`Run`] that the app hands in.

mod code;
mod diff;
mod files;
mod head;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    AnyElement, App, IntoElement, Pixels, ScrollStrategy, UniformListScrollHandle, Window, div,
    point, prelude::*,
};
use komrade_hq_shell::{ChangeRef, Connection, FilePath, RowId};
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::nothing;

use crate::options::FileTree;
use crate::selection::CodePoint;
use crate::state::ChangeCommand;
use crate::view::{ChangeHead, ChangePart, ChangeView, Code};
use crate::words;
use code::Painted;
use diff::{Drawing, ScrollTo, Sight};

pub use files::WIDTH as FILES_WIDTH;

/// What a click of the view does: it runs a command of the change.
pub type Run = Rc<dyn Fn(ChangeCommand, &mut Window, &mut App)>;

/// How the stream of each change that the window looks at stands.
#[derive(Clone)]
pub struct Streams(Rc<[(ChangeRef, Connection)]>);

impl Streams {
    pub fn new(streams: impl IntoIterator<Item = (ChangeRef, Connection)>) -> Self {
        Self(streams.into_iter().collect())
    }

    /// How the one of `change` stands. One that is not followed is not open.
    fn of(&self, change: &ChangeRef) -> Connection {
        let mut streams = self.0.iter();
        streams
            .find(|(it, _)| it == change)
            .map_or(Connection::Connecting, |(_, connection)| *connection)
    }
}

/// What the window has in the main area while the list is hidden.
pub struct WithoutTheList {
    /// At the left of the head.
    pub before: AnyElement,
    /// Under the head: why what is shown is not live, when it is not.
    pub notice: Option<AnyElement>,
}

/// What Changes shows.
#[derive(Clone, Copy)]
pub struct Shown<'a> {
    pub view: &'a ChangeView,
    /// What heads the change I am at.
    pub head: Option<&'a ChangeHead>,
    pub streams: &'a Streams,
    /// Whether the files stand at the side.
    pub files: FileTree,
}

/// What the view of a change holds between two frames: how far its file tree and its code are scrolled, the diff
/// it painted last, and what it painted of every file.
pub struct ChangePane {
    files: UniformListScrollHandle,
    code: UniformListScrollHandle,
    /// The diff that is drawn, with the colours of its syntax, for as long as the state shows that diff.
    painted: Option<Painted>,
    /// The row, the change and the file in its repository whose diff the code shows alone.
    reading: Option<(RowId, Option<ChangeRef>, FilePath)>,
    /// Where the file I am at, or the collapsed folder that holds it, is among the rows of the tree in sight, as the
    /// tree was last scrolled to it.
    in_the_tree: Option<usize>,
    /// What every file painted, and how the code stands with where I am.
    sight: Rc<RefCell<Sight>>,
    /// What a scroll sideways moved by less than a column of the code, for the next one.
    left_over: Rc<Cell<f32>>,
    /// Where the selection was last told the mouse is.
    dragged_to: Rc<Cell<Option<CodePoint>>>,
}

impl Default for ChangePane {
    fn default() -> Self {
        Self::new()
    }
}

impl ChangePane {
    pub fn new() -> Self {
        Self {
            files: UniformListScrollHandle::new(),
            code: UniformListScrollHandle::new(),
            painted: None,
            reading: None,
            in_the_tree: None,
            sight: Rc::default(),
            left_over: Rc::default(),
            dragged_to: Rc::default(),
        }
    }

    /// When I am at another file than before, scrolls the file tree so that it is in sight. The code of one file
    /// shows another file from its top, and the code of every file scrolls when the state asks it to jump, and stays at
    /// what I look at when other rows come or go.
    pub fn show(&mut self, view: &ChangeView) {
        let ChangeView::Files(files) = view else {
            self.reading = None;
            self.in_the_tree = None;
            self.sight.borrow_mut().leave();
            return;
        };
        let in_the_tree = files.at.and_then(|at| files.tree.sight_of(at));
        if self.in_the_tree != in_the_tree {
            self.in_the_tree = in_the_tree;
            if let Some(at) = in_the_tree {
                self.files.scroll_to_item(at, ScrollStrategy::Nearest);
            }
        }
        match &files.code {
            Code::Whole(whole) => {
                self.reading = None;
                let handle = self.code.0.borrow().base_handle.clone();
                let offset = handle.offset();
                let line = diff::line_height(files);
                match self.sight.borrow_mut().show(whole, offset.y, line) {
                    Some(ScrollTo::Row(row)) => {
                        self.code.scroll_to_item_strict(row, ScrollStrategy::Top);
                    }
                    Some(ScrollTo::Offset(y)) => handle.set_offset(point(offset.x, y)),
                    None => {}
                }
            }
            Code::File(_) | Code::NoFile => {
                self.sight.borrow_mut().leave();
                let reading = files.code.file().map(|diff| {
                    let path = diff.head.path_in_repository.clone();
                    (files.row.clone(), files.change.clone(), path)
                });
                if self.reading != reading {
                    self.reading = reading;
                    self.code.scroll_to_item(0, ScrollStrategy::Top);
                }
            }
        }
    }

    /// Changes: the head of the change I am at, and the diff under it, or a line that says why there is none.
    /// `column` is how wide a column of the font of the code is, at the zoom I chose, and `without_the_list` is there while the
    /// list is hidden.
    pub fn change(
        &mut self,
        without_the_list: Option<WithoutTheList>,
        shown: Shown<'_>,
        column: Pixels,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<> {
        let Shown {
            view,
            head,
            streams,
            files,
        } = shown;
        let (before, notice) = match without_the_list {
            Some(WithoutTheList { before, notice }) => (Some(before), notice),
            None => (None, None),
        };
        self.show(view);
        self.paint(view, theme);
        let stream = head.map_or(Connection::Connecting, |head| streams.of(&head.change));
        let body = match view {
            ChangeView::Files(changed) => {
                let drawing = Rc::new(Drawing::of(
                    changed,
                    streams,
                    column,
                    theme,
                    &self.dragged_to,
                ));
                match &changed.code {
                    Code::Whole(whole) => diff::whole(
                        &self.code,
                        whole,
                        &self.sight,
                        &drawing,
                        &self.left_over,
                        run,
                    )
                    .into_any_element(),
                    Code::File(diff) => diff::diff(
                        &self.code,
                        diff,
                        self.painted.as_ref(),
                        &drawing,
                        &self.left_over,
                        run,
                    )
                    .into_any_element(),
                    Code::NoFile => {
                        let here = |part: &&ChangePart| Some(&part.head) == head;
                        let missing = changed.parts.iter().find(here).and_then(|it| it.missing);
                        let (line, under) = missing
                            .map_or(words::NO_FILE, |missing| words::missing(missing, stream));
                        nothing(line, under, theme).into_any_element()
                    }
                }
            }
            other => {
                let (line, under) = words::no_files(other, stream).unwrap_or_default();
                nothing(line, under, theme).into_any_element()
            }
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(head::head(before, head, view, files, theme, run))
            .children(notice)
            .child(body)
    }

    /// The files at the side of what `view` shows, `width` wide.
    pub fn files(
        &self,
        view: &ChangeView,
        width: f32,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<> {
        files::files(&self.files, view, width, theme, run)
    }

    /// Paints the diff of one file that `view` shows. It is painted once for as long as the state shows it.
    fn paint(&mut self, view: &ChangeView, theme: &Theme) {
        let diff = match view {
            ChangeView::Files(files) => files.code.file(),
            ChangeView::NoSelection
            | ChangeView::NoBranch
            | ChangeView::Waiting
            | ChangeView::NoPullRequest
            | ChangeView::Fetching
            | ChangeView::Unavailable(_)
            | ChangeView::Unreadable => None,
        };
        let painted = self.painted.take().zip(diff);
        self.painted = match painted {
            Some((painted, diff)) if painted.is_of(diff) => Some(painted),
            _ => diff.map(|diff| Painted::of(diff, theme)),
        };
    }
}
