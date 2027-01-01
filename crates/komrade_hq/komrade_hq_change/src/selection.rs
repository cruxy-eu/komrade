//! What I selected of the code, and the text that it holds.
//!
//! A selection is two points of the code, where I pressed and where I am, each a row of the code and a column of
//! its line. A row is a row of the list that the code draws: of the diff of one file, the header of each hunk and
//! then its rows; of every file, the rows of [`AllFiles`]. Laying the code out another way makes other rows, so it
//! ends the selection; scrolling, zooming and drawing only the rows in sight change none. When the files of a change
//! arrive, it is at the rows that hold now what it held, and it ends when it is not certain which ones these are.
//!
//! A selection that holds no character is the mark on a line: a click leaves one.
//!
//! A selection stays on one side of the code: in two columns, the old side or the new one, as a forge does.
//! It holds the code of its lines alone, joined by a line break: no number, no sign and no header of a hunk.

use std::collections::HashMap;
use std::ops::Range;

use komrade_hq_shell::FilePath;
use komrade_review_diff::{Layout, LineKind};

use crate::all_files::{AllFiles, AllFilesRow, HEAD_ROWS, Part};
use crate::view::{Code, CodeCell, CodeRow, DiffView};

/// The side of the code that a point is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The one column of a diff laid out in one: the line that a row shows, old or new.
    Unified,
    /// The old side of a diff in two columns.
    Old,
    /// The new side of a diff in two columns.
    New,
}

impl Side {
    /// This side in `layout`: one column has one side, and in two a point that names none is on the new side.
    pub(crate) fn in_layout(self, layout: Layout) -> Self {
        match (layout, self) {
            (Layout::Unified, _) => Self::Unified,
            (Layout::Split, Self::Unified) => Self::New,
            (Layout::Split, side) => side,
        }
    }

    /// The line that `row` shows on this side.
    pub fn of(self, row: &CodeRow) -> Option<&CodeCell> {
        match self {
            Self::Unified => row.new.as_ref().or(row.old.as_ref()),
            Self::Old => row.old.as_ref(),
            Self::New => row.new.as_ref(),
        }
    }
}

/// A point of the code: a row, a side of it, and a column of its line, counted in characters from its start.
/// A column past the end of its line is the end of the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodePoint {
    pub row: usize,
    pub side: Side,
    pub column: usize,
}

impl CodePoint {
    fn order(&self) -> (usize, usize) {
        (self.row, self.column)
    }
}

/// How far the mouse moves with its button down before that is a drag, in points: less is a click.
pub const DRAGS_FROM: f32 = 4.;

/// Whether the mouse, which moved by `x` and `y` points since its button went down, drags.
pub fn is_a_drag(x: f32, y: f32) -> bool {
    x.hypot(y) >= DRAGS_FROM
}

/// How I pressed the mouse on the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// Once: a selection starts there, and follows the mouse while I drag it.
    Place,
    /// With shift: the selection runs from where it started to there, and follows the mouse while I drag it.
    Extend,
    /// Twice: the word there.
    Word,
    /// Three times: the line there.
    Line,
}

/// Whether a selection follows the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    /// The button is down: the selection runs to where the mouse is.
    Dragging,
    /// The button is up, or the selection was made at once.
    Done,
}

/// What I selected of the code: from where it started, its anchor, to where it ends now, its head.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    anchor: CodePoint,
    head: CodePoint,
    gesture: Gesture,
}

impl Selection {
    /// From `anchor` to `head`, on the side of `anchor`.
    pub(crate) fn new(anchor: CodePoint, head: CodePoint, gesture: Gesture) -> Self {
        Self {
            anchor,
            head: CodePoint {
                side: anchor.side,
                ..head
            },
            gesture,
        }
    }

    pub fn anchor(&self) -> CodePoint {
        self.anchor
    }

    pub fn head(&self) -> CodePoint {
        self.head
    }

    pub fn gesture(&self) -> Gesture {
        self.gesture
    }

    /// The side it is on.
    pub fn side(&self) -> Side {
        self.anchor.side
    }

    /// Whether it holds no character: it starts where it ends.
    pub fn is_empty(&self) -> bool {
        self.anchor.order() == self.head.order()
    }

    /// The same selection, running to `head` now.
    pub(crate) fn to(self, head: CodePoint) -> Self {
        Self::new(self.anchor, head, self.gesture)
    }

    /// The same selection, with each of its rows where `row` says it is now, or none when that is nowhere.
    pub(crate) fn moved(self, row: impl Fn(CodePoint) -> Option<usize>) -> Option<Self> {
        let to = |point: CodePoint| {
            Some(CodePoint {
                row: row(point)?,
                ..point
            })
        };
        Some(Self {
            anchor: to(self.anchor)?,
            head: to(self.head)?,
            ..self
        })
    }

    /// The same selection, as `gesture` says it follows the mouse.
    pub(crate) fn with(self, gesture: Gesture) -> Self {
        Self { gesture, ..self }
    }

    /// Where it starts and where it ends, in the order of the code.
    fn ordered(&self) -> (CodePoint, CodePoint) {
        if self.head.order() < self.anchor.order() {
            (self.head, self.anchor)
        } else {
            (self.anchor, self.head)
        }
    }

    /// The rows it covers, from its first to its last.
    pub fn rows(&self) -> Range<usize> {
        let (start, end) = self.ordered();
        start.row..end.row + 1
    }

    /// The columns it holds of the line of `row` on `side`, a line of `length` characters: none when the line is
    /// not in it, and an empty range for a line in it that it holds no character of, such as an empty line.
    pub fn columns_on(&self, row: usize, side: Side, length: usize) -> Option<Range<usize>> {
        let (start, end) = self.ordered();
        if side != self.side() || row < start.row || row > end.row {
            return None;
        }
        let from = if row == start.row {
            start.column.min(length)
        } else {
            0
        };
        let to = if row == end.row {
            end.column.min(length)
        } else {
            length
        };
        Some(from..to.max(from))
    }

    /// The code it holds of `code`: the part of each of its lines that it covers, one line after the other, joined by
    /// a line break. A row with no line on its side, such as the header of a hunk or the head of a file, adds
    /// nothing. Among every file, each file it covers is laid out once.
    pub(crate) fn text(&self, code: &Code) -> String {
        let mut lines = Vec::new();
        match code {
            Code::NoFile => {}
            Code::File(diff) => self.lines_of(diff, 0, &mut lines),
            Code::AllFiles(all) => {
                for file in all.files_in(self.rows()) {
                    let first = all.first_row(file).map(|head| head + HEAD_ROWS);
                    if let (Some(first), Some(diff)) = (first, all.lay_out(file)) {
                        self.lines_of(&diff, first, &mut lines);
                    }
                }
            }
        }
        lines.join("\n")
    }

    /// Adds what it holds of the lines of `diff`, whose first line is the row `first` of the code.
    fn lines_of(&self, diff: &DiffView, first: usize, lines: &mut Vec<String>) {
        let rows = self.rows();
        let side = self.side();
        let skipped = rows.start.saturating_sub(first);
        for (at, row) in diff.lines().enumerate().skip(skipped) {
            let row_of_the_code = first + at;
            if row_of_the_code >= rows.end {
                break;
            }
            let Some(cell) = row.and_then(|row| side.of(row)) else {
                continue;
            };
            let length = cell.text.chars().count();
            if let Some(columns) = self.columns_on(row_of_the_code, side, length) {
                lines.push(cell.text[bytes(&cell.text, columns)].to_owned());
            }
        }
    }
}

/// The bytes of `text` that its characters `columns` are.
pub fn bytes(text: &str, columns: Range<usize>) -> Range<usize> {
    let byte = |column: usize| {
        text.char_indices()
            .nth(column)
            .map_or(text.len(), |(byte, _)| byte)
    };
    let start = byte(columns.start);
    start..byte(columns.end).max(start)
}

/// The column of the character that starts at the byte `byte` of `text`, or of the one it is in.
pub fn column(text: &str, byte: usize) -> usize {
    text.char_indices().take_while(|(at, _)| *at < byte).count()
}

/// The line of `row` of `code` on `side`. Among every file, it lays out the file of that row.
pub(crate) fn line_of(code: &Code, row: usize, side: Side) -> Option<String> {
    let text = |diff: &DiffView, at: usize| {
        let row = diff.lines().nth(at)??;
        side.of(row).map(|cell| cell.text.to_string())
    };
    match code {
        Code::NoFile => None,
        Code::File(diff) => text(diff, row),
        Code::AllFiles(all) => line_of_every_file(all, row, text),
    }
}

fn line_of_every_file(
    all: &AllFiles,
    row: usize,
    text: impl Fn(&DiffView, usize) -> Option<String>,
) -> Option<String> {
    let found = all.row(row)?;
    let AllFilesRow::File {
        file,
        part: Part::Line(at),
    } = found
    else {
        return None;
    };
    text(&all.lay_out(file)?, at)
}

/// Where the line `at` of the diff `before` of a file is in `now`, another diff of that file: the line that is the same on
/// `side`, and the nearest one when there is none. When only one of them is the whole file, and they are
/// of the same lines, its number alone says which: another line may have the same text. Nothing while `now` shows no line.
pub(crate) fn line_from(before: &DiffView, now: &DiffView, at: usize, side: Side) -> Option<usize> {
    // The header of a hunk is where the first line of its hunk is.
    let (skipped, was) = before
        .lines()
        .skip(at)
        .enumerate()
        .find_map(|(skipped, row)| Some((skipped, cell_near(row?, side)?)))?;
    let is_by_number = before.head.extent != now.head.extent && have_the_same_lines(before, now);
    let near = |(place, row): (usize, Option<&CodeRow>)| {
        let cell = match before.layout == now.layout {
            true => {
                cell_near(row?, side)
                    .filter(|(old_or_new, _)| *old_or_new == was.0)?
                    .1
            }
            // In two columns a removed line is in the row of the one that replaced it.
            false => was.0.of(row?)?,
        };
        let is_other = !is_by_number && cell.text != was.1.text;
        Some((is_other, cell.number.abs_diff(was.1.number), place))
    };
    let nearest = now.lines().enumerate().filter_map(near).min();
    let line = match nearest {
        Some((_, _, place)) => place,
        // The file has no line on that side any more.
        None => now.lines().count().checked_sub(1)?.min(at),
    };
    let is_a_header = |place: usize| matches!(now.lines().nth(place), Some(None));
    Some(match line.checked_sub(1) {
        Some(header) if skipped > 0 && is_a_header(header) => header,
        _ => line,
    })
}

/// A line that two diffs of one file both have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SharedLine {
    /// Where it is in each.
    At { before: usize, now: usize },
    /// None of the lines that were looked at.
    NoneOfThem,
    /// The same number is another line in each, as after a push that moved the lines.
    OtherLines,
}

/// The first line of the diff `before` among `lines` that `now`, another diff of that file, has too. A line is told by its
/// number, on the new side when it is there, so it says nothing of two diffs of other lines.
pub(crate) fn first_shared_line(
    before: &DiffView,
    now: &DiffView,
    lines: Range<usize>,
) -> SharedLine {
    if !have_the_same_lines(before, now) {
        return SharedLine::OtherLines;
    }
    let named = now.lines().enumerate();
    let there: HashMap<_, _> = named
        .filter_map(|(place, row)| Some((name_of(row?)?.0, place)))
        .collect();
    let mut seen = before.lines().enumerate().take(lines.end).skip(lines.start);
    let shared = seen.find_map(|(place, row)| Some((place, *there.get(&name_of(row?)?.0)?)));
    shared.map_or(SharedLine::NoneOfThem, |(before, now)| SharedLine::At {
        before,
        now,
    })
}

/// Whether each line that both `before` and `now` have, two diffs of one file, has the same text in both. After a push
/// that moved the lines, the same number is another line.
fn have_the_same_lines(before: &DiffView, now: &DiffView) -> bool {
    let there: HashMap<_, _> = now.lines().flatten().filter_map(name_of).collect();
    let mut lines = before.lines().flatten().filter_map(name_of);
    lines.all(|(name, text)| there.get(&name).is_none_or(|now| *now == text))
}

/// What names the line of `row` in its file, whether it is one of the new side and its number, and its text.
fn name_of(row: &CodeRow) -> Option<((bool, u32), &str)> {
    let (side, cell) = cell_near(row, Side::New)?;
    Some(((side == Side::New, cell.number), &cell.text))
}

/// Whether a selection of `rows` of `code` holds the same text once the listed file `file`, at `path`, is opened whole: it
/// holds nothing of that file, or lines of one hunk of it alone. Lines come in around each hunk.
pub(crate) fn outlasts_the_opening(
    code: &Code,
    rows: Range<usize>,
    file: usize,
    path: &FilePath,
) -> bool {
    let is_in_one_hunk = |diff: &DiffView, rows: Range<usize>| {
        let mut held = diff.lines().skip(rows.start).take(rows.len());
        held.all(|row| row.is_some())
    };
    match code {
        Code::NoFile => true,
        Code::File(diff) => diff.head.path != *path || is_in_one_hunk(diff, rows),
        Code::AllFiles(all) => match all.lines_in(file, &rows) {
            None => true,
            Some(lines) => {
                let diff = all.lay_out(file).filter(|_| all.holds_all_of(file, &rows));
                diff.is_some_and(|diff| !diff.hunks.is_empty() && is_in_one_hunk(&diff, lines))
            }
        },
    }
}

/// How many lines before and after a selection say which one of several copies it is.
const AROUND_A_SELECTION: usize = 3;

/// Where the lines `lines` of the diff `before` start in `now`, a diff of the same file at another head: the only ones that
/// are the same on `side`, or the only ones with the same lines around them. None when they are not there, when it is not
/// certain which ones they are, and when the header of a hunk is among them.
pub(crate) fn same_lines(
    before: &DiffView,
    now: &DiffView,
    lines: Range<usize>,
    side: Side,
) -> Option<usize> {
    if before.layout != now.layout {
        return None;
    }
    // The header of a hunk is no line, so what is around a selection ends there.
    let texts = |diff: &DiffView| -> Vec<Option<(bool, Option<String>)>> {
        let rows = diff.lines().map(|row| {
            let cell = side.of(row?);
            let is_old = cell.is_some_and(|cell| cell.kind == LineKind::Removed);
            Some((is_old, cell.map(|cell| cell.text.to_string())))
        });
        rows.collect()
    };
    let (was, is) = (texts(before), texts(now));
    let held = was.get(lines.clone())?;
    if held.is_empty() || held.iter().any(Option::is_none) {
        return None;
    }
    (0..=AROUND_A_SELECTION).find_map(|around| {
        let above = was[..lines.start].iter().rev().take(around);
        let above = above.take_while(|it| it.is_some()).count();
        let below = was[lines.end..].iter().take(around);
        let below = below.take_while(|it| it.is_some()).count();
        let run = &was[lines.start - above..lines.end + below];
        let mut there = is.windows(run.len()).enumerate();
        let mut there = there.by_ref().filter(|(_, it)| *it == run);
        let (at, _) = there.next()?;
        let copies = was.windows(run.len()).filter(|it| *it == run).count();
        (there.next().is_none() && copies == 1).then_some(at + above)
    })
}

/// The line that `row` shows on `side`, or on the other one when it has none there, with the side it is on.
fn cell_near(row: &CodeRow, side: Side) -> Option<(Side, &CodeCell)> {
    let old = row.old.as_ref().map(|cell| (Side::Old, cell));
    let new = row.new.as_ref().map(|cell| (Side::New, cell));
    match side {
        Side::Old => old.or(new),
        Side::Unified | Side::New => new.or(old),
    }
}

/// The columns of the word at `column` of `line`: the run of characters of the same kind around it, where a kind
/// is a letter, a digit or `_`, a space, or anything else.
pub(crate) fn word_at(line: &str, column: usize) -> Range<usize> {
    let characters: Vec<char> = line.chars().collect();
    let Some(last) = characters.len().checked_sub(1) else {
        return 0..0;
    };
    let at = column.min(last);
    let kind = Kind::of(characters[at]);
    let start = characters[..at]
        .iter()
        .rposition(|character| Kind::of(*character) != kind)
        .map_or(0, |before| before + 1);
    let end = characters[at..]
        .iter()
        .position(|character| Kind::of(*character) != kind)
        .map_or(characters.len(), |after| at + after);
    start..end
}

/// The kind of a character, as a word is told from what is around it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Space,
    Other,
}

impl Kind {
    fn of(character: char) -> Self {
        if character.is_alphanumeric() || character == '_' {
            Self::Word
        } else if character.is_whitespace() {
            Self::Space
        } else {
            Self::Other
        }
    }
}

#[cfg(test)]
mod tests {
    use komrade_hq_shell::{RowId, SelectedBy};

    use super::*;
    use crate::every::steps;
    use crate::{
        ChangeCommand, ChangeInput, ChangeOptions, ChangeState, ChangeView, DiffScope, Subject,
        fixtures,
    };

    #[test]
    fn copying_every_line_of_a_large_change_lays_out_each_file_once() {
        let mut change = ChangeState::with_options(ChangeOptions {
            scope: DiffScope::AllFiles,
            ..ChangeOptions::default()
        });
        let of = fixtures::changes().remove(0).change;
        change.handle(ChangeInput::Show {
            subject: Subject::one(RowId::new("worktree:/work/acme/widgets"), of.clone()),
            by: SelectedBy::Me,
        });
        let large = fixtures::large(fixtures::LARGE_FILES, fixtures::LARGE_LINES_PER_FILE);
        change.handle(ChangeInput::Content {
            change: of,
            message: Box::new(large),
        });
        change.handle(ChangeInput::Command(ChangeCommand::SelectAll));

        let ChangeView::Files(files) = change.view() else {
            panic!("the files of the change are shown");
        };
        let selection = files.selection.expect("every line is selected");
        let laid_out = steps::of(|| {
            selection.text(&files.code);
        });

        assert_eq!(laid_out, fixtures::LARGE_FILES);
    }

    fn point(row: usize, column: usize) -> CodePoint {
        CodePoint {
            row,
            side: Side::Unified,
            column,
        }
    }

    #[test]
    fn a_selection_backwards_holds_what_the_same_one_forwards_does() {
        let forwards = Selection::new(point(2, 3), point(5, 1), Gesture::Done);
        let backwards = Selection::new(point(5, 1), point(2, 3), Gesture::Done);

        for row in 0..7 {
            assert_eq!(
                forwards.columns_on(row, Side::Unified, 10),
                backwards.columns_on(row, Side::Unified, 10)
            );
        }
        assert_eq!(forwards.rows(), 2..6);
    }

    #[test]
    fn a_selection_holds_the_end_of_its_first_line_the_whole_of_the_ones_between_and_the_start_of_its_last()
     {
        let selection = Selection::new(point(2, 3), point(4, 1), Gesture::Done);

        assert_eq!(selection.columns_on(1, Side::Unified, 10), None);
        assert_eq!(selection.columns_on(2, Side::Unified, 10), Some(3..10));
        assert_eq!(selection.columns_on(3, Side::Unified, 10), Some(0..10));
        assert_eq!(selection.columns_on(3, Side::Unified, 0), Some(0..0));
        assert_eq!(selection.columns_on(4, Side::Unified, 10), Some(0..1));
        assert_eq!(selection.columns_on(5, Side::Unified, 10), None);
    }

    #[test]
    fn a_column_past_the_end_of_a_line_is_its_end() {
        let selection = Selection::new(point(1, 40), point(1, usize::MAX), Gesture::Done);

        assert_eq!(selection.columns_on(1, Side::Unified, 12), Some(12..12));
    }

    #[test]
    fn a_selection_stays_on_the_side_it_started_on() {
        let old = CodePoint {
            row: 1,
            side: Side::Old,
            column: 0,
        };
        let new = CodePoint {
            row: 3,
            side: Side::New,
            column: 2,
        };
        let selection = Selection::new(old, new, Gesture::Dragging);

        assert_eq!(selection.head().side, Side::Old);
        assert_eq!(selection.columns_on(2, Side::Old, 5), Some(0..5));
        assert_eq!(selection.columns_on(2, Side::New, 5), None);
    }

    #[test]
    fn a_selection_that_starts_where_it_ends_holds_nothing() {
        assert!(Selection::new(point(1, 4), point(1, 4), Gesture::Dragging).is_empty());
        assert!(!Selection::new(point(1, 4), point(1, 5), Gesture::Dragging).is_empty());
    }

    #[test]
    fn one_column_has_one_side_and_two_have_the_new_side_unless_the_old_is_named() {
        assert_eq!(Side::Old.in_layout(Layout::Unified), Side::Unified);
        assert_eq!(Side::Unified.in_layout(Layout::Split), Side::New);
        assert_eq!(Side::Old.in_layout(Layout::Split), Side::Old);
    }

    #[test]
    fn a_word_is_the_run_of_characters_of_its_kind() {
        let line = "    let greeting = format!(\"{name}\");";

        let word = |column| {
            let columns = word_at(line, column);
            &line[bytes(line, columns)]
        };

        assert_eq!(word(5), "let");
        assert_eq!(word(10), "greeting");
        assert_eq!(word(1), "    ");
        assert_eq!(word(25), "!(\"{");
        assert_eq!(
            word(200),
            "}\");",
            "past the end of the line is its last word"
        );
        assert_eq!(word_at("", 3), 0..0);
    }

    #[test]
    fn columns_count_characters_and_not_bytes() {
        let line = "naïve → done";

        assert_eq!(&line[bytes(line, 0..5)], "naïve");
        assert_eq!(&line[bytes(line, 6..7)], "→");
        assert_eq!(&line[bytes(line, 8..100)], "done");
        assert_eq!(column(line, line.find("done").expect("in the line")), 8);
    }
}
