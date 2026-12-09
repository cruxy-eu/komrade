//! The diff of every file of a change, one after the other, as rows of one height that the code scrolls through.
//!
//! A change may have a thousand files and a hundred thousand lines, so nothing here is laid out up front: what is
//! worked out for the whole change is where each file starts, from the number of rows of each that was counted
//! when the files arrived. Finding the file of a row is a search over those starts, and the lines of a file are
//! laid out when it comes in sight, by whoever draws it, one file at a time.

use std::ops::Range;
use std::sync::Arc;

use komrade_review_diff::Layout;

use crate::files::ReadFiles;
use crate::view::{self, DiffKey, DiffView, FileHead, Fold};

/// The diff of every file of a change, one after the other, each under its head.
///
/// Each file takes its head, then its lines or a note that says why they are not shown, then a gap before the
/// next file. Every row is as high as every other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WholeDiff {
    /// What tells this layout of the change from any other that the same state worked out.
    key: DiffKey,
    files: Arc<ReadFiles>,
    layout: Layout,
    /// Whether the lines of each listed file are shown.
    folds: Arc<[Fold]>,
    /// The first row of each listed file, and after the last one the number of rows.
    starts: Arc<[usize]>,
    /// The listed file I am at.
    at: usize,
    /// Where the code scrolls to.
    jump: Jump,
}

/// Where the code of the whole diff scrolls to: the first row of a file, the head of the one I went to.
///
/// Each jump that the state asks for is another one, also to the same row, so whoever draws the code scrolls when
/// the jump is not the one it took last, and leaves the scroll to me between two jumps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Jump {
    pub(crate) key: u64,
    pub row: usize,
}

/// One row of the whole diff: of which listed file, and which part of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WholeRow {
    /// Where the file is among the listed files.
    pub file: usize,
    pub part: Part,
}

/// A part of a file in the whole diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Its head: its path, what it gains and loses, and what became of it.
    Head,
    /// The line at this place among its laid out lines: the header of each hunk, then its rows.
    Line(usize),
    /// What stands where its lines would be, when it shows none: it is collapsed, no text, or no line changed.
    Note,
    /// The space after it.
    Gap,
}

impl WholeDiff {
    /// The diff of every file of `files` in `layout`, each shown or not as `folds` says, at the listed file `at`.
    pub(crate) fn new(
        files: Arc<ReadFiles>,
        layout: Layout,
        folds: Arc<[Fold]>,
        at: usize,
        jumps: u64,
        key: DiffKey,
    ) -> Self {
        let mut starts = Vec::with_capacity(files.count() + 1);
        let mut row = 0;
        starts.push(row);
        for (position, fold) in folds.iter().enumerate() {
            row += 2 + body_rows(&files, position, layout, *fold);
            starts.push(row);
        }
        let starts: Arc<[usize]> = starts.into();
        let jump = Jump {
            key: jumps,
            row: starts.get(at).copied().unwrap_or_default(),
        };
        Self {
            key,
            files,
            layout,
            folds,
            starts,
            at,
            jump,
        }
    }

    /// How many rows the whole diff has.
    pub fn rows(&self) -> usize {
        self.starts.last().copied().unwrap_or_default()
    }

    /// How many files it has.
    pub fn count(&self) -> usize {
        self.folds.len()
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// Where the file I am at is among the listed files.
    pub fn at(&self) -> usize {
        self.at
    }

    pub fn jump(&self) -> Jump {
        self.jump
    }

    /// The first row of the listed file `file`: its head.
    pub fn first_row(&self, file: usize) -> Option<usize> {
        self.starts
            .get(file)
            .copied()
            .filter(|_| file < self.count())
    }

    /// The file and the part of it at `row`. It costs a search over where the files start, and nothing else.
    pub fn row(&self, row: usize) -> Option<WholeRow> {
        if row >= self.rows() {
            return None;
        }
        let file = self.starts.partition_point(|start| *start <= row) - 1;
        let within = row - self.starts[file];
        let last = self.starts[file + 1] - self.starts[file] - 1;
        let part = match within {
            0 => Part::Head,
            _ if within == last => Part::Gap,
            _ if shows_lines(&self.files, file, self.layout, self.folds[file]) => {
                Part::Line(within - 1)
            }
            _ => Part::Note,
        };
        Some(WholeRow { file, part })
    }

    /// The listed files that `rows` show some part of.
    pub fn files_in(&self, rows: Range<usize>) -> Range<usize> {
        let end = rows.end.min(self.rows());
        match (
            self.row(rows.start),
            end.checked_sub(1).and_then(|last| self.row(last)),
        ) {
            (Some(first), Some(last)) => first.file..last.file + 1,
            _ => 0..0,
        }
    }

    /// The head of the listed file `file`.
    pub fn head(&self, file: usize) -> Option<FileHead> {
        let listed = self.files.file(file)?;
        Some(view::file_head(listed, *self.folds.get(file)?))
    }

    /// The diff of the listed file `file`, laid out: the one file that this lays out, with what is new in it since
    /// my last look. A collapsed file has no lines to lay out.
    pub fn lay_out(&self, file: usize) -> Option<DiffView> {
        let listed = self.files.file(file)?;
        let unseen = self.files.unseen_in(&listed.view.path);
        Some(view::diff_view(
            listed,
            unseen,
            self.layout,
            *self.folds.get(file)?,
            self.key,
        ))
    }

    /// Whether the lines of each file of `other`, laid out, are the ones of this: the same files in the same
    /// layout. Whether a file is shown is its head's to say.
    pub fn lays_out_as(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.files, &other.files) && self.layout == other.layout
    }

    /// I am at the listed file `at` now.
    pub(crate) fn set_at(&mut self, at: usize) {
        self.at = at;
    }

    /// The code scrolls to the head of the file I am at, as the jump `jumps`.
    pub(crate) fn jump_to_at(&mut self, jumps: u64) {
        self.jump = Jump {
            key: jumps,
            row: self.starts[self.at],
        };
    }

    /// Keeps the jump of `before`, so the code does not scroll.
    pub(crate) fn keep_the_jump_of(&mut self, before: &Self) {
        self.jump = before.jump;
    }
}

/// Whether the file at `position` shows lines in `layout` when it is folded as `fold` says: it is expanded, is
/// text, and has a hunk.
fn shows_lines(files: &ReadFiles, position: usize, layout: Layout, fold: Fold) -> bool {
    let text = files
        .file(position)
        .is_some_and(|listed| !listed.patch.is_binary());
    fold == Fold::Expanded && text && files.hunk_rows(position, layout) > 0
}

/// How many rows the file at `position` takes between its head and its gap: its lines, or one note.
fn body_rows(files: &ReadFiles, position: usize, layout: Layout, fold: Fold) -> usize {
    if shows_lines(files, position, layout, fold) {
        files.hunk_rows(position, layout)
    } else {
        1
    }
}
