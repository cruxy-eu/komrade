//! Where a thread sits: the code that it was written on, and where that is when the file has changed since.
//!
//! `docs/specs/domains/reviewing.md` has the rules, under "Where a thread sits".

use std::collections::BTreeSet;

use crate::patch::{FilePatch, FileStatus, LineRange, Patch, without_return};

/// How many lines before the ones of an anchor, and after them, say which copy of a text it is on.
const AROUND: usize = 3;

/// Something of the old file, of the new one, or of both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sided<T> {
    Old(T),
    New(T),
    Both { old: T, new: T },
}

impl<T> Sided<T> {
    fn as_ref(&self) -> Sided<&T> {
        match self {
            Self::Old(old) => Sided::Old(old),
            Self::New(new) => Sided::New(new),
            Self::Both { old, new } => Sided::Both { old, new },
        }
    }

    fn try_map<U, E>(self, mut to: impl FnMut(T) -> Result<U, E>) -> Result<Sided<U>, E> {
        Ok(match self {
            Self::Old(old) => Sided::Old(to(old)?),
            Self::New(new) => Sided::New(to(new)?),
            Self::Both { old, new } => Sided::Both {
                old: to(old)?,
                new: to(new)?,
            },
        })
    }
}

/// What there is of a file on each side of a change, such as its path or its text. A side without the file has none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FileSides<T> {
    pub old: Option<T>,
    pub new: Option<T>,
}

/// Lines of one side of a file, or a part of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Span {
    pub lines: LineRange,
    /// None when it is on whole lines.
    pub columns: Option<Columns>,
}

/// Where a part of lines starts and ends. A column is a code point, counted from 1, and a tab is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Columns {
    /// The first one of the part, in its first line.
    pub first: u32,
    /// The last one of the part, in its last line.
    pub last: u32,
}

/// What a thread is anchored to: the code as it was when the thread was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchor {
    parts: AnchorParts,
}

/// What an [`Anchor`] is made of, to keep it and to [make it again](Anchor::from_parts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnchorParts {
    /// The path of the file after the change. Of a deleted file, the path it had.
    pub path: String,
    pub at_base: AtBase,
    pub on: Sided<AnchoredLines>,
}

/// What the base had of the file of an anchor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AtBase {
    /// The file, under the same path.
    SamePath,
    /// The file, which the change moved away from this path.
    RenamedFrom(String),
    /// Nothing: the change made the file.
    Nothing,
}

/// The lines of one side that an anchor is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnchoredLines {
    /// The number of its first line.
    pub first: u32,
    /// None when it is on whole lines.
    pub columns: Option<Columns>,
    /// The text of each of its lines, whole also when it is on a part of them.
    pub text: Vec<String>,
    /// The three lines before them, or as many as there were.
    pub before: Vec<String>,
    /// The three lines after them, or as many as there were.
    pub after: Vec<String>,
    pub clues: BTreeSet<Clue>,
    pub stood: Stood,
}

/// How many times the lines before a place and those after it stood in its file, without the blank ones next to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stood {
    pub before: u32,
    pub after: u32,
}

/// What told a place apart in the file that its anchor was written on. Nothing else finds it again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Clue {
    /// Its text stood nowhere else.
    Once,
    /// Nothing else stood between the same lines, whatever its text was. Lines that are all blank do not count.
    Place,
    /// Nowhere did the lines before it and after it stand together, with nothing but blank lines between.
    Apart,
}

/// Where the code of an anchor is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placed {
    At(Sided<Span>),
    /// Its text changed, or it is not clear where it is.
    Outdated,
    /// Nothing stands in its place any more.
    Gone,
}

/// Why nothing can be anchored to a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AnchorError {
    #[error("a place has at least one line")]
    NoLines,
    #[error("the file has no line {line} on that side")]
    LineNotThere { line: u32 },
    #[error("line {line} has no column {column}")]
    ColumnNotThere { line: u32, column: u32 },
    #[error("a part of a line does not end before it starts")]
    EndsBeforeItStarts,
    #[error(
        "a place has at most {most_lines} lines and {most_bytes} bytes, with the lines around it"
    )]
    TooLarge {
        most_lines: usize,
        most_bytes: usize,
    },
    /// Parts that no anchor has, which something else than this crate wrote.
    #[error("these are no lines of an anchor")]
    NotAnAnchor,
}

impl Anchor {
    /// How many lines an anchor can be on.
    pub const MOST_LINES: usize = 1_000;

    /// How long the text of its lines and of those around them can be on one side, in bytes.
    pub const MOST_BYTES: usize = 128 * 1024;

    const TOO_LARGE: AnchorError = AnchorError::TooLarge {
        most_lines: Self::MOST_LINES,
        most_bytes: Self::MOST_BYTES,
    };

    /// Anchors to `place` in `file`, whose whole text is `texts`.
    ///
    /// An unchanged line is on both sides, and the anchor names the new one. Old lines stay old ones when the change
    /// took one of them out, or put a line between them.
    /// A part that leaves out nothing but blanks at the ends is on whole lines.
    ///
    /// # Errors
    ///
    /// An [`AnchorError`] when the place is not in the file, or is too large.
    pub fn new(
        file: &FilePatch,
        place: Sided<Span>,
        texts: FileSides<&str>,
    ) -> Result<Self, AnchorError> {
        let old = |span| AnchoredLines::read(span, &lines_of(texts.old));
        let new = |span| AnchoredLines::read(span, &lines_of(texts.new));
        let on = match place {
            Sided::Old(span) => {
                // The place is checked first: a patch does not say how long the file is.
                let read = old(span)?;
                match unchanged(file, span.lines) {
                    Some(lines) => Sided::New(new(Span { lines, ..span })?),
                    None => Sided::Old(read),
                }
            }
            Sided::New(span) => Sided::New(new(span)?),
            Sided::Both { old: o, new: n } => Sided::Both {
                old: old(o)?,
                new: new(n)?,
            },
        };
        Self::from_parts(AnchorParts {
            path: file.path().to_owned(),
            at_base: match file.status() {
                FileStatus::Modified | FileStatus::Deleted => AtBase::SamePath,
                FileStatus::Renamed { from } => AtBase::RenamedFrom(from.clone()),
                FileStatus::Added | FileStatus::Copied { .. } => AtBase::Nothing,
            },
            on,
        })
    }

    /// The anchor that [`parts`](Self::parts) are of.
    ///
    /// # Errors
    ///
    /// An [`AnchorError`] when they are of none.
    pub fn from_parts(parts: AnchorParts) -> Result<Self, AnchorError> {
        parts.on.as_ref().try_map(AnchoredLines::check)?;
        Ok(Self { parts })
    }

    pub fn parts(&self) -> &AnchorParts {
        &self.parts
    }

    /// The place it was written on.
    pub fn place(&self) -> Sided<Span> {
        match &self.parts.on {
            Sided::Old(old) => Sided::Old(old.span()),
            Sided::New(new) => Sided::New(new.span()),
            Sided::Both { old, new } => Sided::Both {
                old: old.span(),
                new: new.span(),
            },
        }
    }

    /// The paths of its file in the change as `patch` has it: the old one at the base, the new one at the head.
    /// They follow a rename that `patch` knows. A file that `patch` does not have is the same on both sides, and may
    /// be on neither.
    pub fn paths_in<'a>(&'a self, patch: &'a Patch) -> FileSides<&'a str> {
        let AnchorParts { path, at_base, .. } = &self.parts;
        let (at_base, renamed_from) = match at_base {
            AtBase::SamePath | AtBase::Nothing => (path, None),
            AtBase::RenamedFrom(from) => (from, Some(from.as_str())),
        };
        let is_from_there = |file: &&FilePatch| match file.status() {
            FileStatus::Renamed { from } => from == at_base,
            FileStatus::Modified | FileStatus::Deleted => file.path() == at_base,
            // A copy is another file.
            FileStatus::Added | FileStatus::Copied { .. } => false,
        };
        let same_path = patch.files().iter().find(|file| file.path() == path);
        let file = same_path.or_else(|| patch.files().iter().find(is_from_there));
        let Some(file) = file else {
            return FileSides {
                old: Some(at_base),
                new: Some(at_base),
            };
        };
        let path = file.path();
        match file.status() {
            FileStatus::Added => FileSides {
                // Git may call a file that was moved and changed a deleted one and an added one.
                old: renamed_from,
                new: Some(path),
            },
            FileStatus::Deleted => FileSides {
                old: Some(path),
                new: None,
            },
            FileStatus::Modified => FileSides {
                old: Some(path),
                new: Some(path),
            },
            FileStatus::Renamed { from } | FileStatus::Copied { from } => FileSides {
                old: Some(from),
                new: Some(path),
            },
        }
    }

    /// Where its code is in `texts`, the whole file at the base and at the head, under [its paths](Self::paths_in).
    ///
    /// No text says that the file is not there. A file that cannot be read decides nothing, so its anchors are not
    /// placed until it is read.
    ///
    /// Whoever holds the file that it was written on takes [its own place](Self::place) there: two places with the same
    /// lines around them are outdated here, also in that file.
    ///
    /// On both sides, the new lines decide, and old lines that have no place are left out.
    pub fn placed_in(&self, patch: &Patch, texts: FileSides<&str>) -> Placed {
        let place = match &self.parts.on {
            Sided::Old(old) => {
                self.placed(patch, texts.old, |file| old.placed_in(file).map(Sided::Old))
            }
            Sided::New(new) => {
                self.placed(patch, texts.new, |file| new.placed_in(file).map(Sided::New))
            }
            // It starts within one line and ends within another, so no side is a part of one line.
            Sided::Both { old, new } => self.placed(patch, texts.new, |file| {
                let new = new.lines_in(file)?;
                let old = old.lines_in(&lines_of(texts.old));
                Ok(old.map_or(Sided::New(new), |old| Sided::Both { old, new }))
            }),
        };
        match place {
            Ok(place) => Placed::At(place),
            Err(Lost::Outdated) => Placed::Outdated,
            Err(Lost::Gone) => Placed::Gone,
        }
    }

    fn placed(
        &self,
        patch: &Patch,
        text: Option<&str>,
        place: impl FnOnce(&[&str]) -> Result<Sided<Span>, Lost>,
    ) -> Result<Sided<Span>, Lost> {
        match (text, &self.parts.at_base) {
            (Some(_), _) => place(&lines_of(text)),
            // The diff says that it is not there, and cannot say that it has another name now.
            (None, AtBase::Nothing) => Err(Lost::Outdated),
            (None, _) if patch.files().iter().any(is_made) => Err(Lost::Outdated),
            (None, _) => Err(Lost::Gone),
        }
    }
}

/// Whether the change made `file`, so that code of another one may be in it.
fn is_made(file: &FilePatch) -> bool {
    match file.status() {
        FileStatus::Added | FileStatus::Copied { .. } => true,
        FileStatus::Modified | FileStatus::Deleted | FileStatus::Renamed { .. } => false,
    }
}

/// Why lines have no place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lost {
    Outdated,
    Gone,
}

impl AnchoredLines {
    fn read(span: Span, file: &[&str]) -> Result<Self, AnchorError> {
        let LineRange { start, count } = span.lines;
        if count == 0 {
            return Err(AnchorError::NoLines);
        }
        if start == 0 {
            return Err(AnchorError::LineNotThere { line: 0 });
        }
        let from = span.lines.lines_before();
        let to = from.checked_add(count as usize);
        let Some(text) = to.and_then(|to| file.get(from..to)) else {
            let line = start.max(number(file.len()).saturating_add(1));
            return Err(AnchorError::LineNotThere { line });
        };
        let end = from + text.len();
        let after = &file[end..file.len().min(end + AROUND)];
        let mut lines = Self {
            first: start,
            columns: span.columns,
            text: owned(text),
            before: owned(&file[from.saturating_sub(AROUND)..from]),
            after: owned(after),
            clues: BTreeSet::new(),
            stood: Stood {
                before: 0,
                after: 0,
            },
        };
        // Before anything is compared with the whole file.
        lines.check_size()?;
        lines.check_columns()?;
        if lines.leaves_out_blanks_alone() {
            lines.columns = None;
        }
        lines.look_at(file);
        Ok(lines)
    }

    /// Notes what tells its place apart in `file`, the one it was written on.
    fn look_at(&mut self, file: &[&str]) {
        let says_something = self
            .before
            .iter()
            .chain(&self.after)
            .any(|it| !is_blank(it));
        let clues = [
            (Clue::Once, only(self.copies_in(file)).is_some()),
            (
                Clue::Place,
                says_something && only(self.places_in(file)).is_some(),
            ),
            (Clue::Apart, !self.is_closed_in(file)),
        ];
        self.clues = clues.into_iter().filter(|it| it.1).map(|it| it.0).collect();
        self.stood = self.standing_in(file);
    }

    fn check(&self) -> Result<(), AnchorError> {
        self.check_size()?;
        self.check_columns()?;
        let before = (self.first as usize).checked_sub(1);
        let before = before.ok_or(AnchorError::LineNotThere { line: 0 })?;
        let last = self.first.checked_add(number(self.text.len()) - 1);
        let mut lines = self.text.iter().chain(&self.before).chain(&self.after);
        let is_one = last.is_some()
            && self.before.len() == before.min(AROUND)
            && self.after.len() <= AROUND
            && !self.leaves_out_blanks_alone()
            && lines.all(|line| !line.contains('\n'));
        is_one.then_some(()).ok_or(AnchorError::NotAnAnchor)
    }

    fn check_size(&self) -> Result<(), AnchorError> {
        let lines = self.text.iter().chain(&self.before).chain(&self.after);
        let bytes: usize = lines.map(String::len).sum();
        if self.text.len() > Anchor::MOST_LINES || bytes > Anchor::MOST_BYTES {
            return Err(Anchor::TOO_LARGE);
        }
        Ok(())
    }

    fn check_columns(&self) -> Result<(), AnchorError> {
        let (Some(top), Some(bottom)) = (self.text.first(), self.text.last()) else {
            return Err(AnchorError::NoLines);
        };
        let Some(Columns { first, last }) = self.columns else {
            return Ok(());
        };
        let last_line = self.first.saturating_add(number(self.text.len() - 1));
        for (line, text, column) in [(self.first, top, first), (last_line, bottom, last)] {
            if column == 0 || column as usize > text.chars().count() {
                return Err(AnchorError::ColumnNotThere { line, column });
            }
        }
        if self.text.len() == 1 && last < first {
            return Err(AnchorError::EndsBeforeItStarts);
        }
        Ok(())
    }

    /// Whether it is on a part that holds everything of its lines but blanks at the ends.
    fn leaves_out_blanks_alone(&self) -> bool {
        let (Some(columns), Some(top), Some(bottom)) =
            (self.columns, self.text.first(), self.text.last())
        else {
            return false;
        };
        let mut before = top.chars().take((columns.first as usize).saturating_sub(1));
        let mut after = bottom.chars().skip(columns.last as usize);
        before.all(char::is_whitespace) && after.all(char::is_whitespace)
    }

    fn span(&self) -> Span {
        self.span_at(self.first)
    }

    fn span_at(&self, start: u32) -> Span {
        let count = number(self.text.len());
        Span {
            lines: LineRange { start, count },
            columns: self.columns,
        }
    }

    fn placed_in(&self, file: &[&str]) -> Result<Span, Lost> {
        self.lines_in(file)
            .or_else(|lost| match self.part_in(file) {
                Some(part) => part,
                None => Err(lost),
            })
    }

    /// Where the same lines are now.
    fn lines_in(&self, file: &[&str]) -> Result<Span, Lost> {
        let mut copies = self.copies_in(file).peekable();
        if copies.peek().is_none() {
            return Err(match self.is_gone_from(file) {
                true => Lost::Gone,
                false => Lost::Outdated,
            });
        }
        let once = only(copies).filter(|_| self.clues.contains(&Clue::Once));
        let in_place = || {
            let at = self.place_in(file)?;
            starts_with(&file[at..], &self.text).then_some(at)
        };
        let at = once.or_else(in_place).ok_or(Lost::Outdated)?;
        Ok(self.span_at(number(at + 1)))
    }

    /// The one place that stands between the same lines, whatever its text is now. None when it is not clear: another
    /// place did so before or does now, or those lines stand together somewhere, as they do once its own text is gone.
    fn place_in(&self, file: &[&str]) -> Option<usize> {
        if !self.clues.contains(&Clue::Place) || self.is_closed_in(file) {
            return None;
        }
        only(self.places_in(file))
    }

    /// Where its part of a line is in the line that took the place of its own one: the line between the same lines.
    /// None when no line did.
    fn part_in(&self, file: &[&str]) -> Option<Result<Span, Lost>> {
        let (Some(columns), [was]) = (self.columns, self.text.as_slice()) else {
            return None;
        };
        let at = self.place_in(file)?;
        let part = part_now(columns, was, file.get(at)?);
        Some(part.map(|columns| Span {
            columns: Some(columns),
            ..self.span_at(number(at + 1))
        }))
    }

    /// Whether nothing stands in its place in `file`, which has no copy of it.
    fn is_gone_from(&self, file: &[&str]) -> bool {
        if file.iter().all(is_blank) {
            return true;
        }
        if self.stands_indented_in(file) {
            return false;
        }
        // When either side stands more often, its own text may have become the same as that side.
        let now = self.standing_in(file);
        let is_no_more = now.before <= self.stood.before && now.after <= self.stood.after;
        self.clues.contains(&Clue::Apart) && self.is_closed_in(file) && is_no_more
    }

    /// Whether its text stands in `file` with any blanks at the ends of its lines: code that moves mostly gets another
    /// indentation.
    fn stands_indented_in(&self, file: &[&str]) -> bool {
        let mut there = file.windows(self.text.len());
        there.any(|there| {
            let mut lines = there.iter().zip(&self.text);
            lines.all(|(there, line)| there.trim() == line.trim())
        })
    }

    /// The lines before it and after it, without the blank ones next to it. None when three blank lines are all that one
    /// side has, which says nothing of where it was.
    fn neighbours(&self) -> Option<(&[String], &[String])> {
        let before = self.before.iter().rposition(|line| !is_blank(line));
        let before = &self.before[..before.map_or(0, |last| last + 1)];
        let after = self.after.iter().position(|line| !is_blank(line));
        let after = &self.after[after.unwrap_or(self.after.len())..];
        let says_nothing = before.is_empty() && self.before.len() == AROUND
            || after.is_empty() && self.after.len() == AROUND;
        (!says_nothing).then_some((before, after))
    }

    /// Whether the lines before it and after it stand together somewhere in `file`, with nothing but blank lines
    /// between. Where the file started or ended next to it, it has to start or to end there.
    fn is_closed_in(&self, file: &[&str]) -> bool {
        let Some((before, after)) = self.neighbours() else {
            return false;
        };
        let closes = |at: usize| {
            let rest = &file[at..];
            let blank = rest.iter().take_while(|line| is_blank(line)).count();
            let rest = &rest[blank..];
            match after {
                [] => rest.is_empty(),
                after => starts_with(rest, after),
            }
        };
        match before {
            [] => closes(0),
            before => (0..=file.len()).any(|at| ends_with(&file[..at], before) && closes(at)),
        }
    }

    fn standing_in(&self, file: &[&str]) -> Stood {
        let (before, after) = self.neighbours().unwrap_or_default();
        let count = |lines: &[String]| number(standing(file, lines).count());
        Stood {
            before: count(before),
            after: count(after),
        }
    }

    /// Where each copy of its lines starts in `file`. Two of them may overlap.
    fn copies_in(&self, file: &[&str]) -> impl Iterator<Item = usize> {
        standing(file, &self.text)
    }

    /// Where as many lines as it has stand between the same lines, whatever they are. Where the file started or ended
    /// next to it, it has to start or to end there.
    fn places_in(&self, file: &[&str]) -> impl Iterator<Item = usize> {
        let count = self.text.len();
        let starts = 0..(file.len() + 1).saturating_sub(count);
        starts.filter(move |at| {
            let (before, after) = (&file[..*at], &file[at + count..]);
            ends_with(before, &self.before)
                && starts_with(after, &self.after)
                && (self.before.len() == AROUND || before.len() == self.before.len())
                && (self.after.len() == AROUND || after.len() == self.after.len())
        })
    }
}

/// Where `lines` stand in `file`.
fn standing(file: &[&str], lines: &[String]) -> impl Iterator<Item = usize> {
    (0..file.len()).filter(move |at| starts_with(&file[*at..], lines))
}

/// Where the part `columns` of the line `was` is in the line `now`. The first rule that fits decides.
fn part_now(columns: Columns, was: &str, now: &str) -> Result<Columns, Lost> {
    let (was, now): (Vec<char>, Vec<char>) = (was.chars().collect(), now.chars().collect());
    let (start, end) = (columns.first as usize - 1, columns.last as usize);
    let (before, part, after) = (&was[..start], &was[start..end], &was[end..]);
    let there = Occurrences::of(part, &was, start);
    let at = |start: usize, len: usize| Columns {
        first: number(start + 1),
        last: number(start + len),
    };

    // Blanks and punctuation stand around anything.
    if before.iter().chain(after).copied().any(is_of_a_word) {
        if is_closed(before, &now, after) {
            return Err(Lost::Gone);
        }
        let between = now
            .strip_prefix(before)
            .and_then(|rest| rest.strip_suffix(after));
        if let Some(between) = between {
            let range = start..start + between.len();
            let inside = there.within(&now).into_iter();
            let inside = inside.filter(|at| range.contains(at) && at + part.len() <= range.end);
            return Ok(match only(inside) {
                Some(inside) => at(inside, part.len()),
                None => at(start, between.len()),
            });
        }
    }

    let (then, now) = (there.within(&was), there.within(&now));
    let same = match now.as_slice() {
        [at] => Some(*at),
        now if now.len() == then.len() => {
            let nth = then.iter().position(|at| *at == start);
            nth.and_then(|nth| now.get(nth).copied())
        }
        _ => None,
    };
    same.map(|start| at(start, part.len()))
        .ok_or(Lost::Outdated)
}

/// How a part of a line is looked for: as a whole word when it was one.
struct Occurrences<'a> {
    part: &'a [char],
    is_word: bool,
}

impl<'a> Occurrences<'a> {
    fn of(part: &'a [char], was: &[char], start: usize) -> Self {
        Self {
            part,
            is_word: part.iter().copied().all(is_of_a_word) && stands_alone(was, start, part.len()),
        }
    }

    fn within(&self, line: &[char]) -> Vec<usize> {
        let windows = line.windows(self.part.len()).enumerate();
        let same = windows.filter(|(_, there)| *there == self.part);
        same.map(|(at, _)| at)
            .filter(|at| !self.is_word || stands_alone(line, *at, self.part.len()))
            .collect()
    }
}

/// Whether no word goes on before the `len` characters at `at`, nor after them.
fn stands_alone(line: &[char], at: usize, len: usize) -> bool {
    let before = at.checked_sub(1).and_then(|at| line.get(at));
    let after = line.get(at + len);
    !before.into_iter().chain(after).copied().any(is_of_a_word)
}

/// Whether nothing but blanks is left in `now` between `before` and `after`. The blanks next to the part may have gone
/// with it.
fn is_closed(before: &[char], now: &[char], after: &[char]) -> bool {
    let blank = |c: &char| c.is_whitespace();
    let kept = before.len() - before.iter().rev().take_while(|c| blank(c)).count();
    let left_out = after.iter().take_while(|c| blank(c)).count();
    now.strip_prefix(&before[..kept])
        .and_then(|rest| rest.strip_suffix(&after[left_out..]))
        .is_some_and(|between| between.iter().all(blank))
}

fn is_of_a_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The new lines that the old `lines` of `file` are, when the change left all of them as they were and together.
fn unchanged(file: &FilePatch, lines: LineRange) -> Option<LineRange> {
    let last = lines.start.checked_add(lines.count.checked_sub(1)?)?;
    let (start, end) = (file.new_line_of(lines.start)?, file.new_line_of(last)?);
    let stayed = end.checked_sub(start) == Some(lines.count - 1) && file.removed_in(lines) == 0;
    stayed.then_some(LineRange { start, ..lines })
}

fn lines_of(text: Option<&str>) -> Vec<&str> {
    let lines = text.unwrap_or_default().lines();
    lines.map(without_return).collect()
}

fn owned(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| (*line).to_owned()).collect()
}

fn is_blank(line: impl AsRef<str>) -> bool {
    line.as_ref().chars().all(char::is_whitespace)
}

fn starts_with(lines: &[&str], with: &[String]) -> bool {
    lines.len() >= with.len() && lines.iter().zip(with).all(|(line, with)| line == with)
}

fn ends_with(lines: &[&str], with: &[String]) -> bool {
    let start = lines.len().checked_sub(with.len());
    start.is_some_and(|start| starts_with(&lines[start..], with))
}

/// The one that there is, when there is one alone.
fn only(mut all: impl Iterator<Item = usize>) -> Option<usize> {
    let first = all.next()?;
    all.next().is_none().then_some(first)
}

/// A count of lines or of characters. A file that a [`LineRange`] cannot count has no more numbers.
fn number(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}
