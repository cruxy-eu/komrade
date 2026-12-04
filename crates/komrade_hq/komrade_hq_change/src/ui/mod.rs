//! The view of a change, drawn with gpui: the file tree beside the diff of the file I am at, or why there is none
//! to show.
//!
//! It draws what [`ChangeView`] shows and decides nothing: a click runs a command of the change, through the
//! [`Run`] that the app hands in.

mod code;
mod diff;
mod files;

use std::rc::Rc;

use gpui::{App, IntoElement, ScrollStrategy, UniformListScrollHandle, Window, div, prelude::*};
use komrade_hq_shell::{Connection, FilePath, RowId};
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::nothing;

use crate::state::ChangeCommand;
use crate::view::ChangeView;
use crate::words;
use code::Painted;

pub use files::WIDTH as FILES_WIDTH;

/// What a click of the view does: it runs a command of the change.
pub type Run = Rc<dyn Fn(ChangeCommand, &mut Window, &mut App)>;

/// What the view of a change holds between two frames: how far its file tree and its code are scrolled, and the
/// diff it painted last.
pub struct ChangePane {
    files: UniformListScrollHandle,
    code: UniformListScrollHandle,
    /// The diff that is drawn, with the colours of its syntax, for as long as the state shows that diff.
    painted: Option<Painted>,
    /// The row and the file whose diff the code shows.
    reading: Option<(RowId, FilePath)>,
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
        }
    }

    /// When I am at another file than before, scrolls the file tree so that it is in sight, and shows its code
    /// from the top.
    pub fn show(&mut self, view: &ChangeView) {
        let reading = reading(view);
        if self.reading == reading {
            return;
        }
        self.reading = reading;
        self.code.scroll_to_item(0, ScrollStrategy::Top);
        if let ChangeView::Files(files) = view
            && let Some(at) = files.at
        {
            self.files.scroll_to_item(at, ScrollStrategy::Nearest);
        }
    }

    /// What `view` shows: the files beside the diff, or a line that says why there are none.
    /// `stream` is how the stream of the shown change stands.
    pub fn change(
        &mut self,
        view: &ChangeView,
        stream: Connection,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<> {
        self.paint(view, theme);
        let part = div().flex_1().min_h_0().flex();
        match view {
            ChangeView::Files(changed) => part
                .child(files::files(&self.files, changed, theme, run))
                .child(diff::diff(
                    &self.code,
                    changed.diff.as_ref(),
                    self.painted.as_ref(),
                    theme,
                    run,
                )),
            other => {
                let (line, under) = words::no_files(other, stream).unwrap_or_default();
                part.child(nothing(line, under, theme))
            }
        }
    }

    /// Paints the diff that `view` shows. It is painted once for as long as the state shows it.
    fn paint(&mut self, view: &ChangeView, theme: &Theme) {
        let diff = match view {
            ChangeView::Files(files) => files.diff.as_ref(),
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

/// The shown row and the file I am at in it, when the view shows the diff of one.
fn reading(view: &ChangeView) -> Option<(RowId, FilePath)> {
    let ChangeView::Files(files) = view else {
        return None;
    };
    Some((files.row.clone(), files.diff.as_ref()?.path.clone()))
}
