//! A patch as files, hunks and lines: text in the unified format, read once.

use std::str::FromStr;

use crate::path::{self, Side};

/// The diff of a change: its files, in the order the patch has them.
///
/// It is read from text in the unified format, as git writes it for `git diff`: a header for each file, and its
/// hunks under it. A patch that another tool wrote, with a `---` and a `+++` line before the hunks of each file,
/// reads as well. What stands before the first file is left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Patch {
    files: Vec<FilePatch>,
}

/// What can be wrong with the text of a [`Patch`]. A line is counted from 1.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PatchError {
    #[error("line {line} of the patch starts a hunk, and no file comes before it")]
    HunkWithoutFile { line: usize },
    #[error("line {line} of the patch is no header of a hunk")]
    NotAHunkHeader { line: usize },
    #[error("the hunk at line {line} of the patch has other lines than its header counts")]
    HunkMiscounted { line: usize },
    #[error("the file at line {line} of the patch has no path")]
    FileWithoutPath { line: usize },
}

/// The text is not the file that the patch is about, as it is after the change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the text is not the file after the change of the patch")]
pub struct NotTheFile;

/// What a change does to one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePatch {
    path: String,
    status: FileStatus,
    binary: bool,
    hunks: Vec<Hunk>,
}

/// What became of a file in a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileStatus {
    /// The change made it.
    Added,
    /// The change removed it.
    Deleted,
    /// It is where it was, with other content or another mode.
    Modified,
    /// The change moved it here from `from`.
    Renamed { from: String },
    /// The change made it as a copy of `from`.
    Copied { from: String },
}

/// The one side of a change that a file is on, when it is on one alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnlySide {
    Old,
    New,
}

impl FileStatus {
    /// The side that the file is on, when the other one has none. Its patch has every line of it then.
    pub fn only_side(&self) -> Option<OnlySide> {
        match self {
            Self::Added => Some(OnlySide::New),
            Self::Deleted => Some(OnlySide::Old),
            Self::Modified | Self::Renamed { .. } | Self::Copied { .. } => None,
        }
    }
}

/// A run of lines of a file: where it starts, counted from 1, and how many lines it has.
///
/// An empty run has no first line, and git writes its start as the line before it: 0 in a file that is not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LineRange {
    pub start: u32,
    pub count: u32,
}

impl LineRange {
    /// How many lines of the file come before it.
    pub(crate) fn lines_before(self) -> usize {
        // An empty run starts at the line before it.
        let before = match self.count {
            0 => self.start,
            _ => self.start.saturating_sub(1),
        };
        before as usize
    }
}

/// One piece of a file that changed, with the lines around it that did not.
///
/// Its lines are the ones its header counts: as many of the old file as [`Hunk::old_lines`] says, and as many of the new
/// file as [`Hunk::new_lines`] says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    old: LineRange,
    new: LineRange,
    section: String,
    lines: Vec<Line>,
}

/// One line of a hunk, without the end of the line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub kind: LineKind,
    pub text: String,
}

/// What a change does to a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// It is in the old file and in the new one.
    Context,
    /// It is in the new file alone.
    Added,
    /// It is in the old file alone.
    Removed,
}

impl Patch {
    /// Reads `text` as a patch.
    ///
    /// # Errors
    ///
    /// A [`PatchError`] when a hunk has no file, a header that cannot be read, or other lines than its header
    /// counts, and when nothing says which file a header is about.
    pub fn parse(text: &str) -> Result<Self, PatchError> {
        let files = Self::split(text)?.into_iter().map(|(file, _)| file);
        Ok(Self {
            files: files.collect(),
        })
    }

    /// Reads `text` as a patch, and returns each of its files with the part of `text` that is about it:
    /// the patch of that file alone, which reads by itself.
    ///
    /// The parts are in the order of the patch. What stands before the first file is in none of them.
    ///
    /// # Errors
    ///
    /// As [`parse`](Self::parse).
    pub fn split(text: &str) -> Result<Vec<(FilePatch, &str)>, PatchError> {
        let lines: Vec<&str> = text.lines().collect();
        let mut files: Vec<(FilePatch, usize, usize)> = Vec::new();
        let mut open: Option<Draft> = None;
        let mut at = 0;
        while let Some(&line) = lines.get(at) {
            let number = at + 1;
            if let Some(sides) = line.strip_prefix(GIT_HEADER) {
                close(open.take(), at, &mut files)?;
                open = Some(Draft {
                    named: path::of_both_sides(sides),
                    ..Draft::at(number)
                });
                at += 1;
            } else if let Some((old, new)) = sides(line, lines.get(at + 1)) {
                // Git names the sides of a file once, before its hunks. In a patch of another tool nothing else
                // starts a file, so sides that come after hunks start the next one.
                if open.as_ref().is_none_or(|file| !file.hunks.is_empty()) {
                    close(open.take(), at, &mut files)?;
                }
                let file = open.get_or_insert_with(|| Draft::at(number));
                file.old = Some(old);
                file.new = Some(new);
                at += 2;
            } else if line.starts_with(HUNK) {
                let Some(file) = &mut open else {
                    return Err(PatchError::HunkWithoutFile { line: number });
                };
                let (hunk, after) = hunk(&lines, at)?;
                file.hunks.push(hunk);
                file.last_hunk = number;
                at = after;
            } else if line == SIGNATURE {
                close(open.take(), at, &mut files)?;
                at += 1;
            } else {
                if let Some(file) = &mut open {
                    file.take_header(line)?;
                }
                at += 1;
            }
        }
        close(open, lines.len(), &mut files)?;
        // Where each line starts in `text`, and where the text ends: a part is cut out of the text as it is.
        let starts: Vec<usize> = text
            .split_inclusive('\n')
            .scan(0, |start, line| {
                let at = *start;
                *start += line.len();
                Some(at)
            })
            .chain([text.len()])
            .collect();
        Ok(files
            .into_iter()
            .map(|(file, first, end)| (file, &text[starts[first]..starts[end]]))
            .collect())
    }

    pub fn files(&self) -> &[FilePatch] {
        &self.files
    }
}

impl FromStr for Patch {
    type Err = PatchError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl FilePatch {
    /// The path of the file after the change. Of a deleted file, the path it had.
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn status(&self) -> &FileStatus {
        &self.status
    }

    /// The path that the base has the file at, or none when the change made it. A copy is a file of its own.
    ///
    /// Two diffs of one change have the same file where this is the same, also when it has another name in each.
    pub fn path_at_base(&self) -> Option<&str> {
        match &self.status {
            FileStatus::Added | FileStatus::Copied { .. } => None,
            FileStatus::Deleted | FileStatus::Modified => Some(&self.path),
            FileStatus::Renamed { from } => Some(from),
        }
    }

    /// Whether the patch says that the file is no text. Such a file has no hunks.
    pub fn is_binary(&self) -> bool {
        self.binary
    }

    pub fn hunks(&self) -> &[Hunk] {
        &self.hunks
    }

    /// The same change with every line of the file around it: one hunk, from its first line to its last. `text` is the
    /// whole file after the change. A file with no line in it has no hunk.
    ///
    /// # Errors
    ///
    /// [`NotTheFile`] when `text` has other lines where the patch says what they are after the change.
    pub fn whole(&self, text: &str) -> Result<Self, NotTheFile> {
        let file: Vec<&str> = text.lines().map(without_return).collect();
        let mut lines = Vec::with_capacity(file.len());
        // How many lines of the file after the change are in `lines`.
        let mut taken = 0;
        let context = |text: &&str| Line {
            kind: LineKind::Context,
            text: (*text).to_owned(),
        };
        for hunk in &self.hunks {
            let first = hunk.new.lines_before();
            let around = file.get(taken..first).ok_or(NotTheFile)?;
            lines.extend(around.iter().map(context));
            taken = first;
            for line in &hunk.lines {
                if line.kind != LineKind::Removed {
                    if file.get(taken) != Some(&without_return(&line.text)) {
                        return Err(NotTheFile);
                    }
                    taken += 1;
                }
                lines.push(line.clone());
            }
        }
        lines.extend(file[taken..].iter().map(context));
        let range = |other: LineKind| {
            let count = lines.iter().filter(|line| line.kind != other).count();
            let count = u32::try_from(count).unwrap_or(u32::MAX);
            LineRange {
                start: count.min(1),
                count,
            }
        };
        let hunk = Hunk {
            old: range(LineKind::Added),
            new: range(LineKind::Removed),
            section: String::new(),
            lines,
        };
        Ok(Self {
            hunks: match hunk.lines.is_empty() {
                true => Vec::new(),
                false => vec![hunk],
            },
            ..self.clone()
        })
    }

    /// The number in the new file of line `old` of the old one, or none when the change took that line out.
    ///
    /// The patch does not say how long the file is, so a line past its end has a number too.
    pub fn new_line_of(&self, old: u32) -> Option<u32> {
        if old == 0 || self.status.only_side().is_some() {
            return None;
        }
        // How many lines of each file were passed.
        let (mut old_lines, mut new_lines) = (0, 0);
        let old = old as usize;
        for hunk in &self.hunks {
            if old <= hunk.old.lines_before() {
                break;
            }
            (old_lines, new_lines) = (hunk.old.lines_before(), hunk.new.lines_before());
            for line in &hunk.lines {
                old_lines += usize::from(line.kind != LineKind::Added);
                new_lines += usize::from(line.kind != LineKind::Removed);
                if old_lines == old && line.kind != LineKind::Added {
                    let stayed = line.kind == LineKind::Context;
                    return stayed.then(|| u32::try_from(new_lines).ok()).flatten();
                }
            }
        }
        u32::try_from(new_lines + (old - old_lines)).ok()
    }

    /// How many of the old `lines` the change took out.
    pub fn removed_in(&self, lines: LineRange) -> u32 {
        let first = lines.lines_before();
        let range = first..first.saturating_add(lines.count as usize);
        let mut removed = 0;
        for hunk in &self.hunks {
            let mut at = hunk.old.lines_before();
            for line in &hunk.lines {
                if line.kind == LineKind::Removed && range.contains(&at) {
                    removed += 1;
                }
                at += usize::from(line.kind != LineKind::Added);
            }
        }
        removed
    }

    /// How many lines the change adds to the file.
    pub fn added(&self) -> u32 {
        self.hunks.iter().map(Hunk::added).sum()
    }

    /// How many lines the change removes from the file.
    pub fn removed(&self) -> u32 {
        self.hunks.iter().map(Hunk::removed).sum()
    }
}

impl Hunk {
    /// The lines of the old file that the hunk covers.
    pub fn old_lines(&self) -> LineRange {
        self.old
    }

    /// The lines of the new file that the hunk covers.
    pub fn new_lines(&self) -> LineRange {
        self.new
    }

    /// What git found the hunk to be in, such as the function around it. Empty when it found nothing.
    pub fn section(&self) -> &str {
        &self.section
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// How many lines the hunk adds.
    pub fn added(&self) -> u32 {
        self.count(LineKind::Added)
    }

    /// How many lines the hunk removes.
    pub fn removed(&self) -> u32 {
        self.count(LineKind::Removed)
    }

    fn count(&self, kind: LineKind) -> u32 {
        let lines = self.lines.iter().filter(|line| line.kind == kind);
        // A hunk has as many lines as its two ranges count, and each count is a `u32`.
        u32::try_from(lines.count()).unwrap_or(u32::MAX)
    }
}

/// Whether bytes of `text` were lost when it was read: it is no UTF-8, and each of them became the sign for that.
pub(crate) fn has_lost_bytes(text: &str) -> bool {
    text.contains(char::REPLACEMENT_CHARACTER)
}

/// `line` without the return that ends it in a file with the line ends of Windows: a line of a patch has none.
pub(crate) fn without_return(line: &str) -> &str {
    line.strip_suffix('\r').unwrap_or(line)
}

const GIT_HEADER: &str = "diff --git ";
const OLD_SIDE: &str = "--- ";
const NEW_SIDE: &str = "+++ ";
pub(crate) const HUNK: &str = "@@";
const NO_NEWLINE: char = '\\';
/// The line before the signature of a patch that was written as a mail.
const SIGNATURE: &str = "-- ";

/// The two sides of a file, when `line` and the one after it name them.
fn sides(line: &str, next: Option<&&str>) -> Option<(Side, Side)> {
    let old = line.strip_prefix(OLD_SIDE)?;
    let new = next?.strip_prefix(NEW_SIDE)?;
    Some((path::side(old), path::side(new)))
}

/// A file while its header and its hunks are read.
#[derive(Debug, Default)]
struct Draft {
    /// The line of the patch it starts at.
    line: usize,
    /// The line of the patch its last hunk starts at.
    last_hunk: usize,
    /// The one path of its `diff --git` line.
    named: Option<String>,
    old: Option<Side>,
    new: Option<Side>,
    /// Where its header says it was moved or copied from, and where to.
    from: Option<String>,
    to: Option<String>,
    added: bool,
    deleted: bool,
    copied: bool,
    binary: bool,
    hunks: Vec<Hunk>,
}

impl Draft {
    fn at(line: usize) -> Self {
        Self {
            line,
            ..Self::default()
        }
    }

    /// Takes in a line that is no hunk and names no side: a line of the file's header, or one that says nothing
    /// this reads.
    fn take_header(&mut self, line: &str) -> Result<(), PatchError> {
        // Every line of a hunk is read with its hunk, so a line of a diff out here is one too many.
        if !self.hunks.is_empty() && line.starts_with([' ', '+', '-']) {
            return Err(PatchError::HunkMiscounted {
                line: self.last_hunk,
            });
        }
        if line.starts_with("new file mode ") {
            self.added = true;
        } else if line.starts_with("deleted file mode ") {
            self.deleted = true;
        } else if let Some(from) = line.strip_prefix("rename from ") {
            self.from = Some(path::name(from));
        } else if let Some(to) = line.strip_prefix("rename to ") {
            self.to = Some(path::name(to));
        } else if let Some(from) = line.strip_prefix("copy from ") {
            self.from = Some(path::name(from));
            self.copied = true;
        } else if let Some(to) = line.strip_prefix("copy to ") {
            self.to = Some(path::name(to));
        } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
            self.binary = true;
        }
        Ok(())
    }

    fn close(self) -> Result<FilePatch, PatchError> {
        let path_of = |side: Option<Side>| match side {
            Some(Side::Path(path)) => Some(path),
            Some(Side::Nowhere) | None => None,
        };
        let added = self.added || self.old == Some(Side::Nowhere);
        let deleted = self.deleted || self.new == Some(Side::Nowhere);
        let old = self.from.or(path_of(self.old)).or(self.named.clone());
        let new = self.to.or(path_of(self.new)).or(self.named);
        let (path, status) = match (old, new) {
            (Some(old), _) if deleted => (old, FileStatus::Deleted),
            (_, Some(new)) if added => (new, FileStatus::Added),
            (Some(from), Some(new)) if from != new && self.copied => {
                (new, FileStatus::Copied { from })
            }
            (Some(from), Some(new)) if from != new => (new, FileStatus::Renamed { from }),
            (_, Some(path)) | (Some(path), None) => (path, FileStatus::Modified),
            (None, None) => return Err(PatchError::FileWithoutPath { line: self.line }),
        };
        Ok(FilePatch {
            path,
            status,
            binary: self.binary,
            hunks: self.hunks,
        })
    }
}

/// Closes the file that is open, when one is: its lines end before the line `end`, counted from 0.
fn close(
    open: Option<Draft>,
    end: usize,
    files: &mut Vec<(FilePatch, usize, usize)>,
) -> Result<(), PatchError> {
    if let Some(file) = open {
        let first = file.line - 1;
        files.push((file.close()?, first, end));
    }
    Ok(())
}

/// Reads the hunk whose header is the line `at` of `lines`, and returns it with the line that comes after it.
fn hunk(lines: &[&str], at: usize) -> Result<(Hunk, usize), PatchError> {
    let header = at + 1;
    let (old, new, section) = lines
        .get(at)
        .and_then(|line| hunk_header(line))
        .ok_or(PatchError::NotAHunkHeader { line: header })?;
    let miscounted = || PatchError::HunkMiscounted { line: header };
    let (mut old_left, mut new_left) = (old.count, new.count);
    let mut body = Vec::new();
    let mut at = at + 1;
    while (old_left, new_left) != (0, 0) {
        let Some(line) = lines.get(at) else {
            return Err(miscounted());
        };
        at += 1;
        let mut text = line.chars();
        let kind = match text.next() {
            // A tool that strips the blanks at the end of a line leaves nothing of an empty line of context.
            Some(' ') | None => LineKind::Context,
            Some('+') => LineKind::Added,
            Some('-') => LineKind::Removed,
            Some(NO_NEWLINE) => continue,
            Some(_) => return Err(miscounted()),
        };
        let counted = match kind {
            LineKind::Context => old_left.checked_sub(1).zip(new_left.checked_sub(1)),
            LineKind::Added => new_left.checked_sub(1).map(|new_left| (old_left, new_left)),
            LineKind::Removed => old_left.checked_sub(1).map(|old_left| (old_left, new_left)),
        };
        (old_left, new_left) = counted.ok_or_else(miscounted)?;
        body.push(Line {
            kind,
            text: text.as_str().to_owned(),
        });
    }
    // That a file does not end with a newline is said after its last line, and is no line of the hunk.
    while lines
        .get(at)
        .is_some_and(|line| line.starts_with(NO_NEWLINE))
    {
        at += 1;
    }
    let hunk = Hunk {
        old,
        new,
        section: section.to_owned(),
        lines: body,
    };
    Ok((hunk, at))
}

/// The two ranges and the section of `@@ -38,14 +38,32 @@ impl Stream`.
fn hunk_header(line: &str) -> Option<(LineRange, LineRange, &str)> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, section) = rest.split_once(" @@")?;
    let section = section.strip_prefix(' ').unwrap_or(section);
    Some((line_range(old)?, line_range(new)?, section))
}

/// A range as a header writes it: `38,14`, or `38` for one line.
fn line_range(written: &str) -> Option<LineRange> {
    let (start, count) = match written.split_once(',') {
        Some((start, count)) => (start.parse().ok()?, count.parse().ok()?),
        None => (written.parse().ok()?, 1),
    };
    // Every line of the range has a number.
    u32::checked_add(start, count)?;
    Some(LineRange { start, count })
}
