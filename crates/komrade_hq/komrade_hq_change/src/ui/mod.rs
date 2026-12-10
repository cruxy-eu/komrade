//! The view of a change, drawn with gpui: the file tree, when it is shown, beside the diff of the file I am at or
//! of every file, or why there is none to show.
//!
//! It draws what [`ChangeView`] shows and decides nothing: a click runs a command of the change, through the
//! [`Run`] that the app hands in.

mod code;
mod diff;
mod files;
mod options;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    App, IntoElement, Pixels, ScrollStrategy, UniformListScrollHandle, Window, div, prelude::*,
};
use komrade_hq_shell::{Connection, FilePath, RowId};
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::nothing;

use crate::options::FileTree;
use crate::selection::CodePoint;
use crate::state::ChangeCommand;
use crate::view::{ChangeView, Code};
use crate::words;
use code::Painted;
use diff::{Drawing, Sight};

pub use options::display_options;

pub use files::WIDTH as FILES_WIDTH;

/// What a click of the view does: it runs a command of the change.
pub type Run = Rc<dyn Fn(ChangeCommand, &mut Window, &mut App)>;

/// What the view of a change holds between two frames: how far its file tree and its code are scrolled, the diff
/// it painted last, and what it painted of every file.
pub struct ChangePane {
    files: UniformListScrollHandle,
    code: UniformListScrollHandle,
    /// The diff that is drawn, with the colours of its syntax, for as long as the state shows that diff.
    painted: Option<Painted>,
    /// The row and the file whose diff the code shows alone.
    reading: Option<(RowId, FilePath)>,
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
    /// shows another file from its top, and the code of every file scrolls when the state asks it to jump.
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
                if let Some(jump) = self.sight.borrow_mut().show(whole) {
                    self.code.scroll_to_item(jump.row, ScrollStrategy::Top);
                }
            }
            Code::File(_) | Code::NoFile => {
                self.sight.borrow_mut().leave();
                let reading = files
                    .code
                    .file()
                    .map(|diff| (files.row.clone(), diff.head.path.clone()));
                if self.reading != reading {
                    self.reading = reading;
                    self.code.scroll_to_item(0, ScrollStrategy::Top);
                }
            }
        }
    }

    /// What `view` shows: the files beside the diff, or a line that says why there are none.
    /// `stream` is how the stream of the shown change stands, and `column` how wide a column of the font of the code
    /// is, at the zoom I chose.
    pub fn change(
        &mut self,
        view: &ChangeView,
        stream: Connection,
        column: Pixels,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<> {
        self.show(view);
        self.paint(view, theme);
        let part = div().flex_1().min_h_0().flex();
        match view {
            ChangeView::Files(changed) => {
                let tree = (changed.options.file_tree == FileTree::Shown)
                    .then(|| files::files(&self.files, changed, theme, run));
                let drawing = Rc::new(Drawing::of(changed, column, theme, &self.dragged_to));
                let code = match &changed.code {
                    Code::Whole(whole) => diff::whole(
                        &self.code,
                        changed,
                        whole,
                        &self.sight,
                        &drawing,
                        &self.left_over,
                        run,
                    )
                    .into_any_element(),
                    Code::File(_) | Code::NoFile => diff::diff(
                        &self.code,
                        changed,
                        changed.code.file(),
                        self.painted.as_ref(),
                        &drawing,
                        &self.left_over,
                        run,
                    )
                    .into_any_element(),
                };
                part.children(tree).child(code)
            }
            other => {
                let (line, under) = words::no_files(other, stream).unwrap_or_default();
                part.child(nothing(line, under, theme))
            }
        }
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
