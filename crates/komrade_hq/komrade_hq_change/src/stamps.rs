//! What stands on the code of a change: the place that a stamp would be on, and the stamps and words that are there.
//!
//! The mark is a selection that holds no character, so one function says what a stamp would be on: [`place_of`].

use std::ops::Range;

use komrade_hq_shell::{ChangeRef, FilePath};
use komrade_review_api::{
    Columns, Place, Sits, Span, StampKind, Stands, ThreadNow, Threads, WrittenText,
};
use komrade_review_diff::{Layout, LineKind};

use crate::all_files::HEAD_ROWS;
use crate::answers::{Talk, meet};
use crate::selection::{CodePoint, Gesture, Selection, Side};
use crate::view::{Code, CodeCell, CodeRow, DiffView, FilesView};

/// A place of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlaceIn {
    /// The change of the file, when the code shows those of several.
    pub(crate) change: Option<ChangeRef>,
    /// The path of the file in its repository.
    pub(crate) path: FilePath,
    pub(crate) place: Place,
    /// The rows of the code that it is on.
    pub(crate) rows: Range<usize>,
}

/// Why a selection is no place for a stamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoPlace {
    /// It holds no code.
    NoCode,
    SeveralFiles,
    SeveralHunks,
}

/// Where a selection starts and ends among the lines of a file, without the blanks at its ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ends {
    first: End,
    last: End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct End {
    /// Which line of the diff.
    line: usize,
    /// Which of the ends of a character it is at.
    column: usize,
}

/// Where a stamp on `selection` of `code` would be: on exactly that, and on the line of a mark.
pub(crate) fn place_of(code: &Code, selection: Selection) -> Result<PlaceIn, NoPlace> {
    match code {
        Code::NoFile => Err(NoPlace::NoCode),
        Code::File(diff) => {
            let ends = Ends::of(diff, 0, selection).ok_or(NoPlace::NoCode)?;
            ends.place(None, diff, 0, selection.side())
        }
        Code::AllFiles(all) => {
            let found = |file: usize| {
                let first = all.first_row(file)? + HEAD_ROWS;
                let diff = all.lay_out(file)?;
                let ends = Ends::of(&diff, first, selection)?;
                Some((file, first, diff, ends))
            };
            let mut files = all.files_in(selection.rows());
            let (file, first, diff, ends) = files.find_map(found).ok_or(NoPlace::NoCode)?;
            // `files` goes on after the first one.
            if files.any(|file| found(file).is_some()) {
                return Err(NoPlace::SeveralFiles);
            }
            let change = all.change_of(file).cloned();
            ends.place(change, &diff, first, selection.side())
        }
    }
}

impl Ends {
    /// The ones of `selection` in `diff`, whose first line is the row `first` of the code. None when it holds nothing but
    /// blanks there.
    fn of(diff: &DiffView, first: usize, selection: Selection) -> Option<Self> {
        let rows = selection.rows();
        let side = selection.side();
        let lines = diff.lines().enumerate();
        let in_it = rows.start.saturating_sub(first)..rows.end.saturating_sub(first);
        let mut cells = lines
            .take(in_it.end)
            .skip(in_it.start)
            .filter_map(|(line, row)| Some((line, side.of(row?)?)));
        if selection.is_empty() {
            let (line, cell) = cells.next()?;
            let written = written_in(&cell.text).unwrap_or(0..0);
            return Some(Self {
                first: End {
                    line,
                    column: written.start,
                },
                last: End {
                    line,
                    column: written.end,
                },
            });
        }
        let mut ends: Option<Self> = None;
        for (line, cell) in cells {
            let characters: Vec<char> = cell.text.chars().collect();
            let Some(columns) = selection.columns_on(first + line, side, characters.len()) else {
                continue;
            };
            let from = columns.start;
            let written = characters[columns].iter().enumerate();
            let mut written = written.filter(|(_, it)| !it.is_whitespace());
            let Some((start, _)) = written.next() else {
                continue;
            };
            let end = written.next_back().map_or(start, |(end, _)| end);
            let last = End {
                line,
                column: from + end + 1,
            };
            let first = End {
                line,
                column: from + start,
            };
            ends = Some(Self {
                first: ends.map_or(first, |it| it.first),
                last,
            });
        }
        ends
    }

    /// The place that is between them in `diff`, whose first line is the row `first` of the code.
    fn place(
        self,
        change: Option<ChangeRef>,
        diff: &DiffView,
        first: usize,
        side: Side,
    ) -> Result<PlaceIn, NoPlace> {
        let lines = self.first.line..self.last.line + 1;
        let rows = diff.lines().take(lines.end).skip(lines.start);
        let rows: Option<Vec<&CodeRow>> = rows.collect();
        // The header of a hunk is between them.
        let rows = rows.ok_or(NoPlace::SeveralHunks)?;
        let (old, new) = sides_of(&rows, side);
        let place = Place {
            old: self.span(&rows, &old),
            new: self.span(&rows, &new),
        };
        if place == Place::default() {
            return Err(NoPlace::NoCode);
        }
        Ok(PlaceIn {
            change,
            path: diff.head.path_in_repository.clone(),
            place,
            rows: first + lines.start..first + lines.end,
        })
    }

    /// The lines `cells` of one side of `rows`, each with where its row is among them. It is on a part of them when these
    /// ends leave out more than blanks.
    fn span(self, rows: &[&CodeRow], cells: &[(usize, &CodeCell)]) -> Option<Span> {
        let (&(top, first), &(bottom, last)) = (cells.first()?, cells.last()?);
        let first_written = written_in(&first.text).map_or(0, |it| it.start);
        let last_written = written_in(&last.text).map_or(0, |it| it.end);
        let from = match top {
            0 => self.first.column,
            _ => first_written,
        };
        let to = match bottom + 1 == rows.len() {
            true => self.last.column,
            false => last_written,
        };
        let is_a_part = from > first_written || to < last_written;
        let columns = Columns {
            first: number(from) + 1,
            last: number(to),
        };
        Some(Span {
            start: first.number,
            count: (last.number + 1).saturating_sub(first.number),
            // A blank line has no part.
            columns: (is_a_part && to > 0).then_some(columns),
        })
    }
}

/// The lines of the old file and those of the new one that `rows` have on `side`, each with where its row is among them. A
/// line that did not change is one of the new file.
#[expect(clippy::type_complexity, reason = "the two sides of one thing")]
fn sides_of<'a>(
    rows: &[&'a CodeRow],
    side: Side,
) -> (Vec<(usize, &'a CodeCell)>, Vec<(usize, &'a CodeCell)>) {
    let of = |side: Side| {
        let rows = rows.iter().enumerate();
        rows.filter_map(move |(at, row)| Some((at, side.of(row)?)))
    };
    let of = |side: Side| of(side).collect::<Vec<_>>();
    match side {
        Side::New => (Vec::new(), of(Side::New)),
        Side::Old => {
            let old = of(Side::Old);
            let is_context = |it: &(usize, &CodeCell)| it.1.kind == LineKind::Context;
            if !old.iter().all(is_context) {
                return (old, Vec::new());
            }
            // Lines that did not change, unless something was added between them.
            let new = of(Side::New);
            match new.len() == old.len() {
                true => (Vec::new(), new),
                false => (old, Vec::new()),
            }
        }
        Side::Unified => of(Side::Unified)
            .into_iter()
            .partition(|(_, cell)| cell.kind == LineKind::Removed),
    }
}

/// The columns of `text` without the blanks at its ends. None when it is blank.
fn written_in(text: &str) -> Option<Range<usize>> {
    let end = text.trim_end().chars().count();
    let start = text.chars().take_while(|it| it.is_whitespace()).count();
    (start < end).then_some(start..end)
}

fn number(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// What selects `place` of the diff `diff`, whose first line is the row `first` of the code: a mark on one line or on the
/// first one of a place on both sides, and a selection of anything else.
pub(crate) fn selection_of(diff: &DiffView, first: usize, place: &Place) -> Option<Selection> {
    let (side, span) = match (place.old, place.new) {
        (Some(old), _) => (Side::Old, old),
        (None, Some(new)) => (Side::New, new),
        (None, None) => return None,
    };
    let is_on_both = place.old.is_some() && place.new.is_some();
    let line = |number: u32| {
        let mut lines = diff.lines().enumerate();
        lines.find_map(|(line, row)| {
            let cell = side.of(row?).filter(|cell| cell.number == number)?;
            Some((first + line, cell))
        })
    };
    let side = match diff.layout {
        Layout::Unified => Side::Unified,
        Layout::Split => side,
    };
    let point = |row, column| CodePoint { row, side, column };
    let select = |from, to| Some(Selection::new(from, to, Gesture::Done));
    let (top, _) = line(span.start)?;
    if is_on_both || (span.count == 1 && span.columns.is_none()) {
        return select(point(top, 0), point(top, 0));
    }
    let (bottom, text) = line(span.start + span.count.saturating_sub(1))?;
    let (from, to) = match span.columns {
        Some(Columns { first, last }) => (first.saturating_sub(1) as usize, last as usize),
        None => (0, text.text.chars().count()),
    };
    select(point(top, from), point(bottom, to))
}

/// What a stamp asks for, as its colour says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asks {
    Change,
    Answer,
    /// That something stays.
    Nothing,
    /// What my words say.
    MyWords,
}

/// How strongly a stamp is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strength {
    /// It waits for me: it was not sent, or an agent answered it.
    Full,
    /// It is on its way, or with the agent.
    Faint,
}

/// What a stamp of `kind` asks for. Words alone have none.
pub(crate) fn asks(kind: Option<StampKind>) -> Asks {
    match kind {
        Some(
            StampKind::Delete
            | StampKind::PutBack
            | StampKind::Move
            | StampKind::Bad
            | StampKind::Overdone
            | StampKind::Rename
            | StampKind::Test,
        ) => Asks::Change,
        Some(StampKind::Why | StampKind::ProveIt) => Asks::Answer,
        Some(StampKind::Keep) => Asks::Nothing,
        Some(StampKind::Unknown) | None => Asks::MyWords,
    }
}

/// A stamp or words of mine on the code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StampView {
    pub change: ChangeRef,
    /// The path of its file in its repository.
    pub path: FilePath,
    /// Its number within the change.
    pub number: u32,
    /// None for words alone.
    pub kind: Option<StampKind>,
    pub words: Option<WrittenText>,
    pub place: Place,
    pub strength: Strength,
    /// What was said under it.
    pub talk: Talk,
}

impl StampView {
    /// The one that `it` is on the code of `change`. One that is resolved, or that has no place now, is not on it.
    pub(crate) fn of(change: &ChangeRef, it: &ThreadNow) -> Option<Self> {
        let Sits::At { path, place } = &it.sits else {
            return None;
        };
        let comment = &it.thread.comment;
        let talk = Talk::of(&it.thread);
        Some(Self {
            change: change.clone(),
            path: FilePath::new(path.clone()),
            number: comment.number,
            kind: comment.stamp.as_ref().map(|stamp| stamp.kind),
            words: comment.words.as_ref().map(|words| words.text.clone()),
            place: place.clone(),
            strength: match (&it.thread.stands, talk) {
                (Stands::Resolved { .. }, _) => return None,
                (Stands::NotSent, _) | (_, Talk::WaitsForMe) => Strength::Full,
                (
                    Stands::OnItsWay | Stands::Sent { .. },
                    Talk::Nothing | Talk::MineNotSent | Talk::MineOnItsWay | Talk::WithTheAgent,
                ) => Strength::Faint,
            },
            talk,
        })
    }

    pub fn asks(&self) -> Asks {
        asks(self.kind)
    }

    /// The columns that it has of the line `number` of `side`, a line of `length` characters: none when it is not on it.
    fn columns_on(&self, side: Side, number: u32, length: usize) -> Option<Covers> {
        let span = match side {
            Side::Old => self.place.old?,
            Side::New | Side::Unified => self.place.new?,
        };
        let last = span.start + span.count.saturating_sub(1);
        if !(span.start..=last).contains(&number) {
            return None;
        }
        let Some(columns) = span.columns else {
            return Some(Covers::TheLine);
        };
        let from = match number == span.start {
            true => (columns.first.saturating_sub(1) as usize).min(length),
            false => 0,
        };
        let to = match number == last {
            true => (columns.last as usize).min(length),
            false => length,
        };
        Some(Covers::Part(from..to.max(from)))
    }

    /// Whether the line `number` of `side` is the one that says what it is.
    fn starts_on(&self, side: Side, number: u32) -> bool {
        match (side, self.place.old, self.place.new) {
            (Side::Old, Some(old), _) => old.start == number,
            (Side::New | Side::Unified, None, Some(new)) => new.start == number,
            _ => false,
        }
    }

    /// How much it is on, to tell the smaller one of two.
    pub(crate) fn size(&self) -> (u32, u32) {
        let spans = [self.place.old, self.place.new].into_iter().flatten();
        let lines = spans.clone().map(|it| it.count).sum();
        let columns = spans.filter_map(|it| it.columns);
        let columns = columns.map(|it| it.last.saturating_sub(it.first));
        (lines, columns.min().unwrap_or(u32::MAX))
    }
}

/// What a stamp covers of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Covers {
    TheLine,
    Part(Range<usize>),
}

/// A stamp on one line of the code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnLine<'a> {
    pub stamp: &'a StampView,
    pub covers: Covers,
    /// Whether this line says which stamp it is, with its letter and its word.
    pub is_first: bool,
}

/// The stamps of `stamps`, those of one file, on the line that `cell` is on `side` of its file.
pub fn on_line<'a>(
    stamps: impl IntoIterator<Item = &'a StampView>,
    side: Side,
    number: u32,
    length: usize,
) -> Vec<OnLine<'a>> {
    let stamps = stamps.into_iter();
    let on_it = stamps.filter_map(|stamp| {
        Some(OnLine {
            covers: stamp.columns_on(side, number, length)?,
            is_first: stamp.starts_on(side, number),
            stamp,
        })
    });
    on_it.collect()
}

/// The one of `stamps` that has the bar or the letter at a line that is whole in it: one that was not sent goes first, or
/// another would hide that there is something to send, and then one that an agent answered.
pub fn at_the_numbers<'a, 'b>(
    stamps: impl IntoIterator<Item = &'b OnLine<'a>>,
) -> Option<&'b OnLine<'a>>
where
    'a: 'b,
{
    let stamps = stamps.into_iter();
    let on_the_line = stamps.filter(|it| it.covers == Covers::TheLine);
    on_the_line.min_by_key(|it| match (it.stamp.strength, it.stamp.talk) {
        (
            Strength::Full,
            Talk::Nothing | Talk::MineNotSent | Talk::MineOnItsWay | Talk::WithTheAgent,
        ) => 0,
        (Strength::Full, Talk::WaitsForMe) => 1,
        (Strength::Faint, _) => 2,
    })
}

/// The smallest stamp whose part of the line at `point` of `code` is there. One on whole lines is chosen by its letter or
/// its word alone, or a click on the text would never mark that line.
pub(crate) fn stamp_at(files: &FilesView, point: CodePoint) -> Option<&StampView> {
    let (path, change, sides) = match &files.code {
        Code::NoFile => return None,
        Code::File(diff) => (
            diff.head.path_in_repository.clone(),
            files.change.as_ref(),
            sides_at(diff, point.row, point.side)?,
        ),
        Code::AllFiles(all) => {
            let file = all.row(point.row)?.file()?;
            let line = point.row.checked_sub(all.first_row(file)? + HEAD_ROWS)?;
            let diff = all.lay_out(file)?;
            let sides = sides_at(&diff, line, point.side)?;
            let path = diff.head.path_in_repository.clone();
            (path, all.change_of(file), sides)
        }
    };
    let of_the_file = |it: &&StampView| it.path == path && Some(&it.change) == change;
    let there = files.stamps.iter().filter(of_the_file).filter(|stamp| {
        sides.iter().any(|(side, number, length)| {
            let covers = stamp.columns_on(*side, *number, *length);
            matches!(covers, Some(Covers::Part(part)) if part.contains(&point.column))
        })
    });
    there.min_by_key(|it| it.size())
}

/// The lines of the files that the line `line` of `diff` shows on `side`, each with its number and its length.
fn sides_at(diff: &DiffView, line: usize, side: Side) -> Option<Vec<(Side, u32, usize)>> {
    let row = diff.lines().nth(line)??;
    let sides = match side {
        Side::Unified => vec![Side::Old, Side::New],
        side => vec![side],
    };
    let sides = sides.into_iter().filter_map(|side| {
        let cell = side.of(row)?;
        Some((side, cell.number, cell.text.chars().count()))
    });
    Some(sides.collect())
}

/// Whether something that I wrote is on a line of `place` of the file at `path`, and is not resolved.
pub(crate) fn is_partly_on(threads: &Threads, path: &FilePath, place: &Place) -> bool {
    let Threads::Ready { threads } = threads else {
        return false;
    };
    threads
        .iter()
        .any(|it| match (&it.sits, &it.thread.stands) {
            (_, Stands::Resolved { .. }) => false,
            (
                Sits::At {
                    path: at,
                    place: on,
                },
                _,
            ) => at == path.as_str() && meet(on, place),
            (Sits::Outdated { .. } | Sits::Gone { .. } | Sits::NotKnown, _) => false,
        })
}

/// What selects `place` of the file at `path` of `change`, as `code` shows it.
pub(crate) fn selects(
    code: &Code,
    change: &ChangeRef,
    path: &FilePath,
    place: &Place,
) -> Option<Selection> {
    match code {
        Code::NoFile => None,
        Code::File(diff) => selection_of(diff, 0, place),
        Code::AllFiles(all) => {
            let file = all.find(change, path)?;
            let first = all.first_row(file)? + HEAD_ROWS;
            selection_of(&all.lay_out(file)?, first, place)
        }
    }
}

/// Selects what the stamp `number` of `change` is on in the code of `files`, and says what that is.
pub(crate) fn choose(files: &mut FilesView, change: &ChangeRef, number: u32) -> Option<Place> {
    let mut stamps = files.stamps.iter();
    let stamp = stamps.find(|it| it.change == *change && it.number == number)?;
    let place = stamp.place.clone();
    files.selection = Some(selects(&files.code, change, &stamp.path, &place)?);
    Some(place)
}

/// What I wrote at a place of the code, as a key finds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing<'a> {
    Nothing,
    NotSent(&'a ThreadNow),
    /// It does not change now.
    OnItsWay,
    Sent(&'a ThreadNow),
}

impl<'a> Standing<'a> {
    /// What stands at `place` of the file at `path`: what was not sent goes before what is on its way, and that before what
    /// was sent.
    pub(crate) fn at(threads: &'a Threads, path: &FilePath, place: &Place) -> Self {
        let Threads::Ready { threads } = threads else {
            return Self::Nothing;
        };
        let is_there = |it: &&ThreadNow| matches!(&it.sits, Sits::At { path: at, place: on } if at == path.as_str() && on == place);
        let mut found = Self::Nothing;
        for it in threads.iter().filter(is_there) {
            match (&it.thread.stands, found) {
                (Stands::NotSent, _) => return Self::NotSent(it),
                (Stands::OnItsWay, _) => found = Self::OnItsWay,
                (Stands::Sent { .. }, Self::Nothing | Self::Sent(_)) => found = Self::Sent(it),
                (Stands::Sent { .. } | Stands::Resolved { .. }, _) => {}
            }
        }
        found
    }
}
