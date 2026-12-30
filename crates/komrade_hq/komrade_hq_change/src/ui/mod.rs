//! The view of what a workspace changes, drawn with gpui: Changes, which is the head of a change over the diff of the
//! file I am at or of every file, or why there is none to show; and the files, which stand at the side of the window.
//!
//! It draws what [`ChangeView`] shows and decides nothing: a click runs a command of the change, through the
//! [`Run`] that the app hands in.

mod code;
mod diff;
mod files;
mod head;
pub mod overview;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, IntoElement, Pixels, ScrollStrategy, UniformListScrollHandle, Window, div, point,
    prelude::*, px,
};
use komrade_hq_shell::{ChangeRef, Connection, RowId};
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::nothing;

use crate::selection::CodePoint;
use crate::side::{Listing, SideNote, SideView};
use crate::state::ChangeCommand;
use crate::tree::TreeRow;
use crate::view::{ChangeHead, ChangePart, ChangeView, Code, DiffView, FilesView, InSight};
use crate::words;
use code::Painted;
use diff::{Drawing, ScrollTo, Sight};

pub use files::WIDTH as FILES_WIDTH;
pub use head::files_button;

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

/// What Changes shows.
#[derive(Clone, Copy)]
pub struct Shown<'a> {
    pub view: &'a ChangeView,
    /// What heads the change I am at.
    pub head: Option<&'a ChangeHead>,
    pub streams: &'a Streams,
}

/// What the view of a change holds between two frames: how far its file tree and its code are scrolled, the diff
/// it painted last, and what it painted of every file.
pub struct ChangePane {
    files: UniformListScrollHandle,
    code: UniformListScrollHandle,
    /// The diff that is drawn, with the colours of its syntax, for as long as the state shows that diff.
    painted: Option<Painted>,
    /// The diff of one file that the code last showed alone.
    reading: Option<Reading>,
    /// The row whose files the tree at the side had last, and which of them.
    listed: Option<(Option<RowId>, Listing)>,
    /// What it was last scrolled to.
    in_the_tree: Option<InTheTree>,
    /// What every file painted, and how the code stands with where I am.
    sight: Rc<RefCell<Sight>>,
    /// What a scroll sideways moved by less than a column of the code, for the next one.
    left_over: Rc<Cell<f32>>,
    /// Where the selection was last told the mouse is.
    dragged_to: Rc<Cell<Option<CodePoint>>>,
}

/// The diff that the code shows alone, and whose it is.
struct Reading {
    row: RowId,
    change: Option<ChangeRef>,
    diff: Arc<DiffView>,
}

impl Reading {
    /// The file that `files` shows alone.
    fn of(files: &FilesView) -> Option<Self> {
        let Code::File(diff) = &files.code else {
            return None;
        };
        Some(Self {
            row: files.row.clone(),
            change: files.change.clone(),
            diff: Arc::clone(diff),
        })
    }

    /// Whether `other` is of the same file.
    fn is_of_the_file_of(&self, other: &Self) -> bool {
        let path = |it: &Self| it.diff.head.path_in_repository.clone();
        self.row == other.row && self.change == other.change && path(self) == path(other)
    }
}

/// A row of the tree at the side: the file I am at, or the collapsed folder that holds it. Files that come and go
/// around it while the list stays scroll nothing.
#[derive(Debug, PartialEq, Eq)]
struct InTheTree {
    row: Option<RowId>,
    listing: Listing,
    is_read: bool,
    path: String,
}

impl InTheTree {
    /// The one of `side`, with where it is among the rows in sight.
    fn of(side: &SideView) -> Option<(Self, usize)> {
        let sight = side.tree.sight_of(side.at?)?;
        let path = match side.tree.in_sight(sight)?.0 {
            TreeRow::Folder(folder) => folder.path.to_string(),
            TreeRow::File(file) => file.path.to_string(),
            TreeRow::Unchanged(file) => file.path.to_string(),
        };
        let at = Self {
            row: side.row.clone(),
            listing: side.listing,
            is_read: side.note != Some(SideNote::Reading),
            path,
        };
        Some((at, sight))
    }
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
            listed: None,
            in_the_tree: None,
            sight: Rc::default(),
            left_over: Rc::default(),
            dragged_to: Rc::default(),
        }
    }

    /// The code of one file shows another file from its top, and the code of every file scrolls when the state asks it to
    /// jump. Both stay at what I look at when other rows come or go, from what they showed when
    /// this was called last: the scroll is as of then, or as I scrolled since.
    pub fn show(&mut self, view: &ChangeView) {
        let ChangeView::Files(files) = view else {
            self.reading = None;
            self.sight.borrow_mut().leave();
            return;
        };
        let handle = self.code.0.borrow().base_handle.clone();
        let offset = handle.offset();
        let line = f32::from(diff::line_height(files));
        let in_sight = InSight {
            scrolled: f32::from(-offset.y),
            height: f32::from(handle.bounds().size.height),
        };
        if let Code::AllFiles(all) = &files.code {
            self.reading = None;
            match self.sight.borrow_mut().show(files, all, in_sight, line) {
                Some(ScrollTo::Row(row)) => {
                    self.code.scroll_to_item_strict(row, ScrollStrategy::Top);
                }
                Some(ScrollTo::Offset(y)) => handle.set_offset(point(offset.x, y)),
                None => {}
            }
            return;
        }
        self.sight.borrow_mut().leave();
        let reading = Reading::of(files);
        let before = std::mem::replace(&mut self.reading, reading);
        match (before, &self.reading) {
            (Some(before), Some(now)) if before.is_of_the_file_of(now) => {
                if before.diff.key != now.diff.key {
                    let drawn = Code::File(before.diff);
                    let scrolled = files.scrolled_from(&drawn, in_sight, line);
                    handle.set_offset(point(offset.x, px(-scrolled)));
                }
            }
            (None, None) => {}
            _ => self.code.scroll_to_item(0, ScrollStrategy::Top),
        }
    }

    /// Changes: the head of the change I am at, and the diff under it, or a line that says why there is none.
    /// `column` is how wide a column of the font of the code is, at the zoom I chose.
    pub fn change(
        &mut self,
        shown: Shown<'_>,
        column: Pixels,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<> {
        let Shown {
            view,
            head,
            streams,
        } = shown;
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
                    Code::AllFiles(all) => diff::all_files(
                        &self.code,
                        all,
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
            .min_h_0()
            .flex()
            .flex_col()
            .child(head::head(head, view, theme, run))
            .child(body)
    }

    /// The files at the side, `width` wide. When I am at another file than before, the tree scrolls to it. The tree of
    /// another row, or the other list, starts at its top when I am at no file.
    pub fn files(
        &mut self,
        side: &SideView,
        width: f32,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<> {
        let (at, sight) = InTheTree::of(side).unzip();
        let listed = Some((side.row.clone(), side.listing));
        if self.listed != listed {
            self.listed = listed;
            if sight.is_none() {
                self.files.scroll_to_item(0, ScrollStrategy::Top);
            }
        }
        if self.in_the_tree != at {
            self.in_the_tree = at;
            if let Some(sight) = sight {
                self.files.scroll_to_item(sight, ScrollStrategy::Nearest);
            }
        }
        files::files(&self.files, side, width, theme, run)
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
