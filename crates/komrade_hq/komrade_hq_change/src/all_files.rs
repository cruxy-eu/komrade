//! The diff of every file of a change, one after the other, as rows of one height that the code scrolls through.
//!
//! A change may have a thousand files and a hundred thousand lines, so nothing here is laid out up front: what is
//! worked out for the whole change is where each file starts, from the number of rows of each that was counted
//! when the files arrived. Finding the file of a row is a search over those starts, and the lines of a file are
//! laid out when it comes in sight, by whoever draws it, one file at a time.

use std::ops::Range;
use std::sync::Arc;

use komrade_hq_shell::{ChangeRef, FilePath};
use komrade_review_diff::Layout;

use crate::files::ReadFiles;
use crate::gap::DrawnRows;
use crate::selection::{
    SharedLine, Side, first_shared_line as line_that_both_have, line_from, same_lines,
};
use crate::view::{self, DiffKey, DiffView, FileHead, Fold};

/// The diff of every file of a change, one after the other, each under its head.
///
/// Each file takes its head, then its lines or a note that says why they are not shown. Every row is as high as every
/// other, and a head has room above its words, so it takes [`HEAD_ROWS`] of them.
/// In a workspace of several repositories the files of each change are together, under a row for the head of that change.
/// The head of the change I am at stands above the code too, and that one may be further down than the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllFiles {
    /// What tells this layout of the change from any other that the same state worked out.
    key: DiffKey,
    files: Arc<ReadFiles>,
    /// The changes whose files these are, one after the other.
    changes: Arc<[ChangeRef]>,
    layout: Layout,
    /// Whether the lines of each listed file are shown.
    folds: Arc<[Fold]>,
    /// What stands one after the other.
    blocks: Arc<[Block]>,
    /// The first row of each block, and after the last one the number of rows.
    starts: Arc<[usize]>,
    /// Which block each listed file is.
    of_files: Arc<[usize]>,
    /// Where I am. A row whose one change has no file has nowhere to be.
    at: Option<Place>,
    /// Where the code scrolls to.
    jump: Jump,
}

/// How many rows the head of a file takes.
pub const HEAD_ROWS: usize = 2;

/// The head of a file that stays at the top while I scroll through its lines.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StuckHead {
    /// The listed file.
    pub file: usize,
    /// How far it is under the start of the code.
    pub top: f32,
}

/// The row at the top while the code, of lines that are `line` high, is scrolled down by `scrolled`.
pub(crate) fn row_at(scrolled: f32, line: f32) -> usize {
    // One above the start is at the start.
    (scrolled / line).floor() as usize
}

/// Where I can be in the diff of every file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// At the listed file here among the listed files.
    File(usize),
    /// At a change that has no files to show, by where it is among the changes.
    NoFiles(usize),
}

/// What stands between two others in the diff of every file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Block {
    /// The head of a change of several, by where it is among the changes.
    Change(usize),
    /// Why a change has no files to show.
    NoFiles(usize),
    /// A listed file.
    File(usize),
}

/// Where the code of every file scrolls to: the first row of a file, the head of the one I went to, or the head of
/// a change.
///
/// Each jump that the state asks for is another one, also to the same row, so whoever draws the code scrolls when
/// the jump is not the one it took last, and leaves the scroll to me between two jumps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Jump {
    pub(crate) key: u64,
    pub row: usize,
}

/// Where the diff of every file starts out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum At {
    /// At a listed file that I went to.
    File(usize),
    /// At the start of a change, by where that is among the changes.
    Change(usize),
}

/// One row of the diff of every file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllFilesRow {
    /// A part of a file, by where that is among the listed files.
    File { file: usize, part: Part },
    /// The head of a change of a workspace of several repositories, by where that is among the changes.
    Change { change: usize },
    /// Why that change has no files to show.
    NoFiles { change: usize },
    /// The space before the head of a change that is not the first.
    Gap,
}

impl AllFilesRow {
    /// The listed file that it is of.
    pub fn file(self) -> Option<usize> {
        match self {
            Self::File { file, .. } => Some(file),
            Self::Change { .. } | Self::NoFiles { .. } | Self::Gap => None,
        }
    }

    /// Which part of its file it is.
    pub fn part(self) -> Option<Part> {
        match self {
            Self::File { part, .. } => Some(part),
            Self::Change { .. } | Self::NoFiles { .. } | Self::Gap => None,
        }
    }
}

/// A part of a file in the diff of every file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Its head: its path, what it gains and loses, and what became of it. Each of its rows is that.
    Head,
    /// The line at this place among its laid out lines: the header of each hunk, then its rows.
    Line(usize),
    /// What stands where its lines would be, when it shows none: it is collapsed, no text, or no line changed.
    Note,
}

impl AllFiles {
    /// The diff of every file of `files` in `layout`, each shown or not as `folds` says, at `at`.
    pub(crate) fn new(
        files: Arc<ReadFiles>,
        changes: Arc<[ChangeRef]>,
        layout: Layout,
        folds: Arc<[Fold]>,
        at: At,
        jumps: u64,
        key: DiffKey,
    ) -> Self {
        let mut blocks = Vec::with_capacity(files.count());
        for change in 0..files.changes() {
            let listed = files.of_change(change);
            blocks.extend((files.changes() > 1).then_some(Block::Change(change)));
            // The one change of a row that has no files is not shown as every file.
            blocks.extend(
                (listed.is_empty() && files.changes() > 1).then_some(Block::NoFiles(change)),
            );
            blocks.extend(listed.map(Block::File));
        }
        let mut starts = Vec::with_capacity(blocks.len() + 1);
        let mut of_files = Vec::with_capacity(files.count());
        let mut row = 0;
        starts.push(row);
        for (place, block) in blocks.iter().enumerate() {
            row += match *block {
                // Only the first one has nothing before it to keep away from.
                Block::Change(0) | Block::NoFiles(_) => 1,
                Block::Change(_) => 2,
                Block::File(file) => {
                    of_files.push(place);
                    HEAD_ROWS + body_rows(&files, file, layout, folds[file])
                }
            };
            starts.push(row);
        }
        let mut all = Self {
            key,
            files,
            changes,
            layout,
            folds,
            blocks: blocks.into(),
            starts: starts.into(),
            of_files: of_files.into(),
            at: None,
            jump: Jump { key: jumps, row: 0 },
        };
        let row = match at {
            At::File(file) => {
                all.at = Some(Place::File(file));
                all.first_row(file)
            }
            At::Change(change) => {
                all.at = all.start_of(change);
                all.first_row_of_the_change(change)
            }
        };
        all.jump.row = row.unwrap_or_default();
        all
    }

    /// Where I am at the start of the change `change`.
    fn start_of(&self, change: usize) -> Option<Place> {
        let first = self.files.of_change(change).next();
        let without = self.blocks.contains(&Block::NoFiles(change));
        first
            .map(Place::File)
            .or(without.then_some(Place::NoFiles(change)))
    }

    /// The row that the change `change` starts at, after its head: what is at the top of the code is named above it.
    fn first_row_of_the_change(&self, change: usize) -> Option<usize> {
        let is_its_start = |block: &Block| match *block {
            Block::Change(_) => false,
            Block::NoFiles(of) => of == change,
            Block::File(file) => {
                let listed = self.files.of_change(change);
                !listed.is_empty() && listed.start == file
            }
        };
        let block = self.blocks.iter().position(is_its_start)?;
        self.starts.get(block).copied()
    }

    /// How many rows the diff of every file has.
    pub fn rows(&self) -> usize {
        self.starts.last().copied().unwrap_or_default()
    }

    /// How many files it has.
    pub fn count(&self) -> usize {
        self.folds.len()
    }

    pub(crate) fn key(&self) -> DiffKey {
        self.key
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// The changes whose files it has, one after the other.
    pub fn changes(&self) -> &[ChangeRef] {
        &self.changes
    }

    /// Where the file I am at is among the listed files. A change with no file has none.
    pub fn at(&self) -> Option<usize> {
        match self.at? {
            Place::File(file) => Some(file),
            Place::NoFiles(_) => None,
        }
    }

    /// The change that the listed file `file` is of.
    pub fn change_of(&self, file: usize) -> Option<&ChangeRef> {
        self.files.file(file)?;
        self.changes.get(self.files.change_of(file))
    }

    /// Where the file at `path` of `change` is among the listed files.
    pub(crate) fn find(&self, change: &ChangeRef, path: &FilePath) -> Option<usize> {
        let change = self.changes.iter().position(|it| it == change)?;
        self.files.position_in(change, path)
    }

    /// Where I am in it.
    pub fn place(&self) -> Option<Place> {
        self.at
    }

    pub fn jump(&self) -> Jump {
        self.jump
    }

    /// The first row of the listed file `file`: its head.
    pub fn first_row(&self, file: usize) -> Option<usize> {
        self.starts.get(*self.of_files.get(file)?).copied()
    }

    /// Every row of the listed file `file`.
    fn rows_of(&self, file: usize) -> Option<Range<usize>> {
        let block = *self.of_files.get(file)?;
        Some(self.starts[block]..self.starts[block + 1])
    }

    /// The head that stays at the top while the code, of lines that are `line` high, is scrolled down by `scrolled`: that
    /// of the file whose rows are there. The rows are drawn as `drawn`.
    pub fn stuck_head(&self, drawn: DrawnRows, scrolled: f32, line: f32) -> Option<StuckHead> {
        let file = self.row(drawn.at_the_top(scrolled, line))?.file()?;
        let rows = self.rows_of(file)?;
        // The head of the next file pushes it out.
        let lowest = line * (drawn.place_of(rows.end) - HEAD_ROWS) as f32;
        Some(StuckHead {
            file,
            top: scrolled
                .min(lowest)
                .max(line * drawn.place_of(rows.start) as f32),
        })
    }

    /// The first row that I see while the code is scrolled down by `scrolled`: the head that stays at the top hides the
    /// ones it lies over.
    fn first_in_sight(&self, scrolled: f32, line: f32) -> usize {
        let top = row_at(scrolled, line);
        let file = self.row(top).and_then(AllFilesRow::file);
        let first = match file.and_then(|file| self.rows_of(file)) {
            // The head is where it belongs, and hides nothing.
            Some(rows) if scrolled <= line * rows.start as f32 => top,
            Some(rows) => (top + HEAD_ROWS).min(rows.end),
            None => top,
        };
        first.min(self.rows().saturating_sub(1))
    }

    /// Whether a file that `rows` of `before` show was opened whole since, or shows its diff again.
    pub(crate) fn opens_or_closes(&self, before: &Self, rows: Range<usize>) -> bool {
        let extent = |all: &Self, file| all.files.file(file).map(|file| file.extent);
        before.files_in(rows).any(|file| {
            let now = self.where_the_file_is(before, file);
            now.is_some_and(|now| extent(self, now) != extent(before, file))
        })
    }

    /// The first line of `rows` of `before` that this shows too: its row there, and the one that it has here. The head of a
    /// file that stays at the top hides the first of them. A file with no lines to show stays where its head is.
    pub(crate) fn first_shared_line(
        &self,
        before: &Self,
        rows: Range<usize>,
    ) -> Option<(usize, usize)> {
        let at_the_top = before.row(rows.start)?.file();
        for file in before.files_in(rows.clone()) {
            let there = self.where_the_file_is(before, file)?;
            let (first, first_now) = (before.first_row(file)?, self.first_row(there)?);
            let hidden = match at_the_top == Some(file) && first < rows.start {
                true => rows.start + HEAD_ROWS,
                false => rows.start,
            };
            let lines = first + HEAD_ROWS;
            let from = hidden.saturating_sub(lines);
            let to = rows.end.saturating_sub(lines);
            let (was, now) = (before.lay_out(file)?, self.lay_out(there)?);
            if was.hunks.is_empty() {
                return None;
            }
            match line_that_both_have(&was, &now, from..to) {
                SharedLine::At { before, now } => {
                    return Some((lines + before, first_now + HEAD_ROWS + now));
                }
                SharedLine::NoneOfThem => {}
                SharedLine::OtherLines => return None,
            }
        }
        None
    }

    /// The part of `rows` that the lines of the listed file `file` take, counted from the first of them.
    pub(crate) fn lines_in(&self, file: usize, rows: &Range<usize>) -> Option<Range<usize>> {
        let of_the_file = self.rows_of(file)?;
        let lines = of_the_file.start + HEAD_ROWS;
        let is_apart = rows.end <= of_the_file.start || of_the_file.end <= rows.start;
        (!is_apart).then(|| rows.start.saturating_sub(lines)..rows.end.saturating_sub(lines))
    }

    /// Whether `rows` start and end among the rows of the listed file `file`, under its head.
    pub(crate) fn holds_all_of(&self, file: usize, rows: &Range<usize>) -> bool {
        self.rows_of(file)
            .is_some_and(|it| it.start + HEAD_ROWS <= rows.start && rows.end <= it.end)
    }

    /// How far the code has to be scrolled down now to show what I saw first in `before`, scrolled down by `scrolled`, at
    /// the same height. When the file of that is gone, what comes for it goes to the top.
    pub fn scrolled_from(&self, before: &Self, scrolled: f32, line: f32) -> f32 {
        let first = before.first_in_sight(scrolled, line);
        let now = line * self.row_from(before, first, Side::New) as f32;
        if !self.has_the_file_of(before, first) {
            return now;
        }
        (now + scrolled - line * first as f32).max(0.)
    }

    /// The file and the part of it at `row`. It costs a search over where the files start, and nothing else.
    pub fn row(&self, row: usize) -> Option<AllFilesRow> {
        let block = self.block_of(row)?;
        let within = row - self.starts[block];
        let file = match self.blocks[block] {
            Block::Change(change) if row + 1 == self.starts[block + 1] => {
                return Some(AllFilesRow::Change { change });
            }
            Block::Change(_) => return Some(AllFilesRow::Gap),
            Block::NoFiles(change) => return Some(AllFilesRow::NoFiles { change }),
            Block::File(file) => file,
        };
        let part = match within {
            _ if within < HEAD_ROWS => Part::Head,
            _ if shows_lines(&self.files, file, self.layout, self.folds[file]) => {
                Part::Line(within - HEAD_ROWS)
            }
            _ => Part::Note,
        };
        Some(AllFilesRow::File { file, part })
    }

    /// The block that `row` is of.
    fn block_of(&self, row: usize) -> Option<usize> {
        (row < self.rows()).then(|| self.starts.partition_point(|start| *start <= row) - 1)
    }

    /// The listed files that `rows` show some part of.
    pub fn files_in(&self, rows: Range<usize>) -> Range<usize> {
        let last = rows.end.min(self.rows()).checked_sub(1);
        let (Some(first), Some(last)) = (
            self.block_of(rows.start),
            last.and_then(|row| self.block_of(row)),
        ) else {
            return 0..0;
        };
        let blocks = self.blocks.get(first..=last).unwrap_or_default();
        let mut files = blocks.iter().filter_map(|block| match block {
            Block::File(file) => Some(*file),
            Block::Change(_) | Block::NoFiles(_) => None,
        });
        match files.next() {
            Some(first) => first..files.next_back().unwrap_or(first) + 1,
            None => 0..0,
        }
    }

    /// Where I am while the code shows `rows`: at what its top row is of, and at the last of all when I scrolled to the
    /// end of the code, where what is short never comes to the top.
    pub fn in_view(&self, rows: Range<usize>) -> Option<Place> {
        let is_at_the_end = rows.start > 0 && rows.end >= self.rows();
        let block = if is_at_the_end {
            self.blocks.len().checked_sub(1)?
        } else {
            self.block_of(rows.start)?
        };
        match self.blocks[block] {
            Block::Change(change) | Block::NoFiles(change) => self.start_of(change),
            Block::File(file) => Some(Place::File(file)),
        }
    }

    /// The changes that have files and that `rows` show the whole of, from the head of their first file to the end of
    /// their last, by where each is among the changes.
    pub fn whole_in(&self, rows: Range<usize>) -> Vec<usize> {
        let is_whole = |change: &usize| {
            let files = self.files.of_change(*change);
            let (Some(first), Some(last)) = (files.clone().next(), files.last()) else {
                return false;
            };
            let end = self.starts[self.of_files[last] + 1];
            self.first_row(first).is_some_and(|row| row >= rows.start) && end <= rows.end
        };
        (0..self.files.changes()).filter(is_whole).collect()
    }

    /// The row that shows now what the row `row` of `before` showed. When that is another file than it was, it is the
    /// nearest line of it, by what a line has on `side`; when the file is gone, the head of the next one that its change
    /// still has, or of the one before it; and when the change is gone, the start of the next one, or the end.
    pub fn row_from(&self, before: &Self, row: usize, side: Side) -> usize {
        let last = self.rows().saturating_sub(1);
        let Some(block) = before.block_of(row) else {
            return last;
        };
        let within = row - before.starts[block];
        let was_in = match before.blocks[block] {
            Block::Change(change) | Block::NoFiles(change) => change,
            Block::File(file) => before.files.change_of(file),
        };
        let mut later = before.changes[was_in..].iter();
        let still_there =
            later.find_map(|change| self.changes.iter().position(|now| now == change));
        let Some(change) = still_there else {
            return last;
        };
        let start = || self.first_row_of_the_change(change).unwrap_or(last);
        if self.changes[change] != before.changes[was_in] {
            return start();
        }
        let file = match before.blocks[block] {
            Block::Change(_) => {
                let head = Block::Change(change);
                let head = self.blocks.iter().position(|block| *block == head);
                return head.map_or_else(start, |head| self.starts[head + 1] - 1);
            }
            Block::NoFiles(_) if self.blocks.contains(&Block::NoFiles(change)) => {
                return start() + within;
            }
            Block::NoFiles(_) => return start(),
            Block::File(file) => file,
        };
        let Some(now) = self.files.nearest_in(change, &before.files, file) else {
            return start();
        };
        let head = self.starts[self.of_files[now]];
        if !self.is_the_file_of(now, before, file) {
            return head;
        }
        match before.row(row).and_then(AllFilesRow::part) {
            Some(Part::Line(at)) => self
                .line_from(now, before, file, at, side)
                .map_or(head + HEAD_ROWS, |line| head + HEAD_ROWS + line),
            Some(Part::Note) => head + HEAD_ROWS,
            Some(Part::Head) => head + within,
            None => head,
        }
    }

    /// Where `rows` of `before`, a selection on `side`, are now: nowhere when its lines are not the same ones any more, or
    /// when it is not certain which ones these are.
    pub(crate) fn rows_from(&self, before: &Self, rows: Range<usize>, side: Side) -> Option<usize> {
        let files = before.files_in(rows.clone());
        let now = |file| self.where_the_file_is(before, file);
        let is_as_it_was = |file: usize| {
            now(file).is_some_and(|now| {
                self.layout == before.layout
                    && self.folds[now] == before.folds[file]
                    && self.has_the_patch_of(now, before, file)
            })
        };
        if files.is_empty() {
            return Some(self.row_from(before, rows.start, side));
        }
        let first = files.start;
        let stay_together = || {
            files
                .clone()
                .all(|it| now(it) == now(first).map(|now| now + it - first))
        };
        if files.clone().all(is_as_it_was) && stay_together() {
            return Some(self.row_from(before, rows.start, side));
        }
        if files.len() > 1 {
            return None;
        }
        let lines = |all: &Self, file| Some(all.first_row(file)? + HEAD_ROWS);
        let (was, is) = (lines(before, first)?, lines(self, now(first)?)?);
        let held = rows.start.checked_sub(was)?..rows.end - was;
        let (before, there) = (before.lay_out(first)?, self.lay_out(now(first)?)?);
        Some(is + same_lines(&before, &there, held, side)?)
    }

    /// Whether the file that `row` of `before` is of is still there. A row that is of no file is of nothing that can go.
    pub(crate) fn has_the_file_of(&self, before: &Self, row: usize) -> bool {
        let Some(file) = before.row(row).and_then(AllFilesRow::file) else {
            return true;
        };
        self.where_the_file_is(before, file).is_some()
    }

    /// Where the listed file `file` of `before` is among the listed files, when it is still there.
    fn where_the_file_is(&self, before: &Self, file: usize) -> Option<usize> {
        let change = &before.changes[before.files.change_of(file)];
        let change = self.changes.iter().position(|now| now == change)?;
        let path = &before.files.file(file)?.view.path_in_repository;
        self.files.position_in(change, path)
    }

    /// Whether the listed file `now` has the path that `file` has in `before`. Both are of the same change.
    fn is_the_file_of(&self, now: usize, before: &Self, file: usize) -> bool {
        let path = |all: &Self, at| {
            let listed = all.files.file(at)?;
            Some(listed.view.path_in_repository.clone())
        };
        path(self, now) == path(before, file)
    }

    /// Where the line `at` of the listed file `file` of `before` is among the lines of `now`, the same file.
    fn line_from(
        &self,
        now: usize,
        before: &Self,
        file: usize,
        at: usize,
        side: Side,
    ) -> Option<usize> {
        if !shows_lines(&self.files, now, self.layout, self.folds[now]) {
            return None;
        }
        if self.layout == before.layout && self.has_the_patch_of(now, before, file) {
            return Some(at);
        }
        line_from(&before.lay_out(file)?, &self.lay_out(now)?, at, side)
    }

    /// Whether the change does to the listed file `now` what `before` says it does to `file`.
    fn has_the_patch_of(&self, now: usize, before: &Self, file: usize) -> bool {
        match (self.files.file(now), before.files.file(file)) {
            (Some(now), Some(before)) => now.patch == before.patch,
            _ => false,
        }
    }

    /// Whether each row of it is what the same row of `other` is.
    #[cfg(all(feature = "ui", target_os = "macos"))]
    pub(crate) fn has_the_rows_of(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.starts, &other.starts)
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
        #[cfg(test)]
        crate::every::steps::take_one();
        Some(view::diff_view(
            listed,
            self.files.news_of(file),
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

    /// I am at `at` now.
    pub(crate) fn set_at(&mut self, at: Place) {
        self.at = Some(at);
    }

    /// The code scrolls to the head of the file I am at, as the jump `jumps`.
    pub(crate) fn jump_to_at(&mut self, jumps: u64) {
        self.jump = Jump {
            key: jumps,
            row: self
                .at()
                .and_then(|at| self.first_row(at))
                .unwrap_or_default(),
        };
    }

    /// Keeps the jump of `before`, at the row that shows now what it went to, so the code stays at what it shows.
    pub(crate) fn keep_the_jump_of(&mut self, before: &Self) {
        self.jump = Jump {
            key: before.jump.key,
            row: self.row_from(before, before.jump.row, Side::New),
        };
    }
}

/// Whether the file at `position` shows lines in `layout` when it is folded as `fold` says: it is expanded, is
/// text, and has a hunk.
fn shows_lines(files: &ReadFiles, position: usize, layout: Layout, fold: Fold) -> bool {
    let text = files
        .file(position)
        .is_some_and(|listed| !listed.patch.is_binary());
    match fold {
        Fold::Expanded => text && files.hunk_rows(position, layout) > 0,
        Fold::Collapsed => false,
    }
}

/// How many rows the file at `position` takes under its head: its lines, or one note.
fn body_rows(files: &ReadFiles, position: usize, layout: Layout, fold: Fold) -> usize {
    if shows_lines(files, position, layout, fold) {
        files.hunk_rows(position, layout)
    } else {
        1
    }
}
