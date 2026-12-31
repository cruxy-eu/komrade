//! What the window shows of a change: the files of the shown row, and the diff of the file I am at or of every
//! file.

use std::ops::Range;
use std::sync::Arc;

use komrade_hq_shell::{ChangeRef, FilePath, RowId};
use komrade_kernel::RepositoryCode;
use komrade_review_api::{ChangeSummary, Checks, Concern, FetchFailure, Timestamp, WrittenText};
use komrade_review_diff::{Cell, FileStatus, Hunk, Layout, LineKind, LineRange};

use crate::all_files::{AllFiles, row_at};
use crate::answers::OpenAnswer;
use crate::files::ListedFile;
use crate::options::ChangeOptions;
use crate::selection::{self, CodePoint, Selection, SharedLine, Side};
use crate::since::{FileStands, NewLines, NthNew};
use crate::stamps::StampView;
use crate::tree::TreeView;

/// What the window shows of what the shown row changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeView {
    /// No row is selected.
    NoSelection,
    /// The shown row names no branch, so it names no change, and there is nothing to compare.
    NoBranch,
    /// Review said nothing yet of the change that the shown row names.
    Waiting,
    /// No forge knows a pull request of the change, and no checkout says the commit that it is at.
    NoPullRequest,
    /// The change has no pull request, and nobody says which branch to compare it with.
    NoBase,
    /// The commits of the change are on their way.
    Fetching,
    /// The diff of the change is too large to show.
    TooLarge,
    /// The commits of the change cannot be fetched, and why.
    Unavailable(FetchFailure),
    /// What review said of the change is no patch.
    Unreadable,
    /// The files of the change. They hold far more than why there are none, so they are kept apart.
    Files(Box<FilesView>),
}

/// Why a change shows no files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// Review said nothing of the change yet.
    NotSaid,
    /// No forge knows a pull request of it, and no checkout says the commit that it is at.
    NoPullRequest,
    /// It has no pull request, and nobody says which branch to compare it with.
    NoBase,
    /// Its commits are on their way.
    Fetching,
    /// Its diff is too large to show.
    TooLarge,
    /// Its commits cannot be fetched, and why.
    Unavailable(FetchFailure),
    /// What review said of it is no patch.
    Unreadable,
}

impl From<Missing> for ChangeView {
    fn from(missing: Missing) -> Self {
        match missing {
            Missing::NotSaid => Self::Waiting,
            Missing::NoPullRequest => Self::NoPullRequest,
            Missing::NoBase => Self::NoBase,
            Missing::Fetching => Self::Fetching,
            Missing::TooLarge => Self::TooLarge,
            Missing::Unavailable(why) => Self::Unavailable(why),
            Missing::Unreadable => Self::Unreadable,
        }
    }
}

/// Why one change of several shows no files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoFiles {
    /// There are none to show.
    Missing(Missing),
    /// It has none.
    HasNone,
    /// Only the new files are listed, and none of its files is new.
    NothingNew,
}

/// What heads a change in Changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeHead {
    pub change: ChangeRef,
    /// What its repository is called, when the workspace has several.
    pub repository: Option<String>,
    /// The code of its repository, when a project gives it one: `w`, which makes its pull request `w#12`.
    pub code: Option<RepositoryCode>,
    pub about: About,
    /// When its files were fetched from its checkout. None when they are the ones that were pushed, or are not there.
    pub fetched_at: Option<Timestamp>,
}

/// What review says of a change next to its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum About {
    /// Nothing yet.
    NotSaid,
    /// It has no pull request, and is compared with `base`, when review knows one.
    NoPullRequest { base: Option<String> },
    PullRequest {
        number: u64,
        title: String,
        draft: bool,
        /// Who opened it, when I did not.
        author: Option<String>,
        /// The branch it merges into, when that is none of [`DEFAULT_BRANCHES`].
        base: Option<String>,
        /// How its checks stand, when it has some.
        checks: Option<ChecksMark>,
    },
}

/// What the default branch of a repository is called. Review does not say which one it is, and nearly every pull request
/// merges into it, so a base of one of these names is not said.
pub const DEFAULT_BRANCHES: [&str; 2] = ["main", "master"];

impl From<&ChangeSummary> for About {
    fn from(summary: &ChangeSummary) -> Self {
        match &summary.pull_request {
            Some(pull_request) => Self::PullRequest {
                number: pull_request.number,
                title: pull_request.title.clone(),
                draft: pull_request.draft,
                author: (pull_request.concern != Some(Concern::OpenedByMe))
                    .then(|| pull_request.author.clone()),
                base: summary
                    .base
                    .clone()
                    .filter(|base| !DEFAULT_BRANCHES.contains(&base.as_str())),
                checks: pull_request.checks.and_then(ChecksMark::of),
            },
            None => Self::NoPullRequest {
                base: summary.base.clone(),
            },
        }
    }
}

/// How the checks of a pull request stand as one: failed when one is, and passed when all are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksMark {
    Passed,
    Running,
    Failed,
}

impl ChecksMark {
    fn of(checks: Checks) -> Option<Self> {
        match checks {
            Checks { failed: 1.., .. } => Some(Self::Failed),
            Checks { running: 1.., .. } => Some(Self::Running),
            Checks { passed: 1.., .. } => Some(Self::Passed),
            _ => None,
        }
    }
}

/// One change of a workspace of several repositories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangePart {
    pub head: ChangeHead,
    /// Why it shows no files, when it shows none.
    pub no_files: Option<NoFiles>,
}

/// The files of the shown row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesView {
    /// The row whose change this is.
    pub row: RowId,
    /// The change I am at.
    pub change: Option<ChangeRef>,
    /// Each change of a workspace of several repositories, one after the other. Empty for a row that names one.
    pub parts: Arc<[ChangePart]>,
    /// How many files the change has.
    pub count: usize,
    /// How many lines the change adds, over all its files.
    pub added: u32,
    /// How many lines the change removes, over all its files.
    pub removed: u32,
    /// The folders and their files, nested, and the ones that no collapsed folder holds.
    pub tree: TreeView,
    /// Whether the files are drawn at the side, and which of them the code shows.
    pub options: ChangeOptions,
    /// Where the file I am at is among the rows of the tree. A change with no file has none.
    pub at: Option<usize>,
    /// What the code shows.
    pub code: Code,
    /// How many columns of its font the code is scrolled sideways: its lines are never wrapped.
    pub sideways: u32,
    /// What I selected of the code. Laying the code out another way ends it, and opening a file whole does not.
    pub selection: Option<Selection>,
    /// The line that I clicked last to open a file whole or to go back to its diff.
    pub clicked: Option<ClickedLine>,
    /// What I wrote on the code of these files, and is on it now.
    pub stamps: Arc<[StampView]>,
    /// What was said under one of them, while it is open under its line.
    pub answer: Option<Arc<OpenAnswer>>,
    /// The field for my own words, while I write some.
    pub words: Option<WordsField>,
    /// What I did last somewhere in the code.
    pub acted: Option<Acted>,
    /// Whether I did nothing among the files since they opened: what is listed may change by itself until I do.
    pub i_did_nothing: bool,
}

/// The field for my own words on a place of the code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordsField {
    /// What tells it from the field before it.
    pub key: u64,
    /// What it starts with.
    pub words: WrittenText,
    /// The rows of the code that it is about. The field is next to them, and never over them.
    pub rows: Range<usize>,
    pub side: Side,
}

/// Something that I did at a place of the code, which has to be in sight then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Acted {
    /// What tells it from what I did before it.
    pub key: u64,
    pub row: usize,
}

/// A line of the code, in the layout that it had when I clicked it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClickedLine {
    pub(crate) of: DiffKey,
    pub(crate) row: usize,
}

/// The part of the code that is in sight, in points: how far it is scrolled down, and how high it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InSight {
    pub scrolled: f32,
    pub height: f32,
}

impl FilesView {
    /// How far the code has to be scrolled down, in lines that are `line` high, for what I saw of `drawn` to be at the same
    /// height. `drawn` is the code that was scrolled so far, which may be older than the one the state had before this one.
    ///
    /// The line that I clicked in it stays. With none it is the first line in sight, and when a file in sight was opened
    /// whole or closed since, the first one in sight that is in both.
    pub fn scrolled_from(&self, drawn: &Code, in_sight: InSight, line: f32) -> f32 {
        let scrolled = in_sight.scrolled;
        let clicked = self.clicked.filter(|it| Some(it.of) == drawn.key());
        let clicked = clicked.and_then(|ClickedLine { row, .. }| {
            Some((row, self.code.row_from(drawn, on_the_new_side(row))?))
        });
        let kept = clicked.or_else(|| {
            let rows = in_sight.rows(line);
            let is_opened = self.code.opens_or_closes(drawn, rows.clone());
            is_opened.then(|| self.code.first_shared_line(drawn, rows))?
        });
        match (kept, &self.code, drawn) {
            (Some((before, now)), ..) => (scrolled + line * (now as f32 - before as f32)).max(0.),
            (None, Code::AllFiles(now), Code::AllFiles(drawn)) => {
                now.scrolled_from(drawn, scrolled, line)
            }
            // I am at the start of the file, and see what comes there.
            (None, Code::File(now), Code::File(drawn))
                if scrolled <= 0. && now.head.extent == drawn.head.extent =>
            {
                0.
            }
            (None, now, drawn) => {
                let first = row_at(scrolled, line);
                let there = now.row_from(drawn, on_the_new_side(first));
                (scrolled + line * (there.unwrap_or(first) as f32 - first as f32)).max(0.)
            }
        }
    }
}

impl FilesView {
    /// Whether a file that was in sight in `drawn` was opened whole since, or shows its diff again.
    #[cfg(all(feature = "ui", target_os = "macos"))]
    pub(crate) fn opens_or_closes_in_sight(
        &self,
        drawn: &Code,
        in_sight: InSight,
        line: f32,
    ) -> bool {
        self.code.opens_or_closes(drawn, in_sight.rows(line))
    }
}

impl InSight {
    /// How far the code has to be scrolled down for `row` to be in sight, in lines that are `line` high, or nothing when it
    /// is. The first `covered` rows are under a head that stays at the top.
    pub fn to_see(self, row: usize, line: f32, covered: usize) -> Option<f32> {
        let top = row as f32 * line;
        let is_in_sight = top >= self.scrolled + covered as f32 * line
            && top + line <= self.scrolled + self.height;
        // What is around it is in sight too then.
        let above = (self.height / 3.).max(covered as f32 * line);
        (!is_in_sight).then(|| (top - above).max(0.))
    }

    /// The rows that are in sight, of lines that are `line` high.
    pub(crate) fn rows(self, line: f32) -> Range<usize> {
        row_at(self.scrolled, line)..row_at(self.scrolled + self.height, line)
    }
}

/// The start of the line at `row`, on the new side.
fn on_the_new_side(row: usize) -> CodePoint {
    CodePoint {
        row,
        side: Side::New,
        column: 0,
    }
}

/// What the code shows of the files of a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Code {
    /// The change has no file.
    NoFile,
    /// The diff of the file I am at, alone. It holds the lines of a file, so it is kept apart.
    File(Arc<DiffView>),
    /// The diff of every file, one after the other, laid out a file at a time as it comes in sight.
    AllFiles(AllFiles),
}

impl Code {
    /// The diff of the file I am at, when the code shows it alone.
    pub fn file(&self) -> Option<&DiffView> {
        match self {
            Self::File(diff) => Some(diff),
            Self::NoFile | Self::AllFiles(_) => None,
        }
    }

    /// The diff of every file, when the code shows them all.
    pub fn all_files(&self) -> Option<&AllFiles> {
        match self {
            Self::AllFiles(all) => Some(all),
            Self::NoFile | Self::File(_) => None,
        }
    }

    /// What tells it from any other that the same state laid out.
    pub fn key(&self) -> Option<DiffKey> {
        match self {
            Self::NoFile => None,
            Self::File(diff) => Some(diff.key),
            Self::AllFiles(all) => Some(all.key()),
        }
    }

    /// Whether a file that `rows` of `before` show was opened whole since, or shows its diff again.
    pub(crate) fn opens_or_closes(&self, before: &Self, rows: Range<usize>) -> bool {
        match (self, before) {
            (Self::File(now), Self::File(before)) => now.head.extent != before.head.extent,
            (Self::AllFiles(now), Self::AllFiles(before)) => now.opens_or_closes(before, rows),
            _ => false,
        }
    }

    /// The first line of `rows` of `before` that this shows too: its row there, and the one that it has here.
    fn first_shared_line(&self, before: &Self, rows: Range<usize>) -> Option<(usize, usize)> {
        match (self, before) {
            (Self::File(now), Self::File(before)) => {
                match selection::first_shared_line(before, now, rows) {
                    SharedLine::At { before, now } => Some((before, now)),
                    SharedLine::NoneOfThem | SharedLine::OtherLines => None,
                }
            }
            (Self::AllFiles(now), Self::AllFiles(before)) => now.first_shared_line(before, rows),
            _ => None,
        }
    }

    /// The row that holds now what `point` of `before` was at, or the nearest line of that file. Nothing when the file is
    /// not there any more.
    pub(crate) fn row_from(&self, before: &Self, point: CodePoint) -> Option<usize> {
        match (self, before) {
            (Self::AllFiles(now), Self::AllFiles(before)) => now
                .has_the_file_of(before, point.row)
                .then(|| now.row_from(before, point.row, point.side)),
            (Self::File(now), Self::File(before))
                if now.head.path_in_repository == before.head.path_in_repository =>
            {
                selection::line_from(before, now, point.row, point.side)
            }
            _ => None,
        }
    }

    /// The selection `selection` of `before`, at the same lines of this. None when they are not there any more, or when it is
    /// not certain which ones they are: what a stamp is on is never another thing than I selected.
    pub(crate) fn selection_from(&self, before: &Self, selection: Selection) -> Option<Selection> {
        let (rows, side) = (selection.rows(), selection.side());
        let start = match (self, before) {
            (Self::AllFiles(now), Self::AllFiles(before)) => {
                now.rows_from(before, rows.clone(), side)?
            }
            (Self::File(now), Self::File(before))
                if now.head.path_in_repository == before.head.path_in_repository =>
            {
                match now.layout == before.layout && now.hunks == before.hunks {
                    true => rows.start,
                    false => selection::same_lines(before, now, rows.clone(), side)?,
                }
            }
            _ => return None,
        };
        selection.moved(|point| Some(start + (point.row - rows.start)))
    }

    /// The head of the file I am at.
    pub fn head(&self) -> Option<FileHead> {
        match self {
            Self::NoFile => None,
            Self::File(diff) => Some(diff.head.clone()),
            Self::AllFiles(all) => all.head(all.at()?),
        }
    }
}

/// One file of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileView {
    /// What names it in the tree. In a workspace of several repositories it starts with the name of its repository.
    pub path: FilePath,
    /// Its path in its repository.
    pub path_in_repository: FilePath,
    /// Its name in its folder.
    pub name: String,
    /// How many folders hold it. A file at the root is held by none.
    pub depth: usize,
    pub status: FileStatus,
    pub added: u32,
    pub removed: u32,
    /// How I stand with it.
    pub stands: FileStands,
    /// Whether a tool wrote it, as its path tells. The diff of such a file starts collapsed.
    pub generated: bool,
}

/// The diff of one file, laid out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffView {
    /// What tells this diff from any other that the same state laid out.
    pub key: DiffKey,
    /// What heads it: the file, and how its lines are shown.
    pub head: FileHead,
    /// How its hunks are laid out.
    pub layout: Layout,
    /// Its hunks, laid out. A collapsed file has none: its lines are laid out when they are shown.
    pub hunks: Vec<HunkView>,
}

impl DiffView {
    /// Its lines as the code draws them, one row each: the header of each hunk, which has no code, and then its
    /// rows.
    pub fn lines(&self) -> impl Iterator<Item = Option<&CodeRow>> {
        self.hunks
            .iter()
            .flat_map(|hunk| std::iter::once(None).chain(hunk.rows.iter().map(Some)))
    }
}

/// What heads the diff of one file: what the change does to it, and how its lines are shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileHead {
    /// What names it in the tree.
    pub path: FilePath,
    /// Its path in its repository.
    pub path_in_repository: FilePath,
    pub status: FileStatus,
    pub added: u32,
    pub removed: u32,
    /// Whether the file is no text. It has no hunks then.
    pub binary: bool,
    /// Whether a tool wrote the file, as its path tells.
    pub generated: bool,
    /// Whether its lines are shown.
    pub fold: Fold,
    /// Which of its lines are shown then.
    pub extent: Extent,
    /// Whether its code is read for the colours of its syntax.
    pub syntax: Syntax,
    /// How wide the numbers of its lines are, on each side it has.
    pub gutter: Gutter,
    /// How I stand with the file.
    pub stands: FileStands,
    /// Where it is among the files that are new, when it is told apart as one.
    pub nth: Option<NthNew>,
}

/// How many digits the numbers of the lines of a file have, on each side: a file that a change made has no old
/// side, and one that it removed no new side. A column of numbers is as wide as its widest number.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Gutter {
    pub old: Option<u32>,
    pub new: Option<u32>,
}

impl Gutter {
    /// How many columns the numbers take, over the sides that `layout` puts on one row: both in one column, and
    /// the wider of the two in two.
    pub(crate) fn columns(self, layout: Layout) -> u32 {
        let (old, new) = (self.old.unwrap_or(0), self.new.unwrap_or(0));
        match layout {
            Layout::Unified => old + new,
            Layout::Split => old.max(new),
        }
    }
}

/// Which lines of a file are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    /// The ones that changed, with some around them, as its diff has them.
    Changes,
    /// Every line, with what changed marked among them.
    Whole,
}

impl Extent {
    pub(crate) fn is_whole(self) -> bool {
        match self {
            Self::Changes => false,
            Self::Whole => true,
        }
    }
}

/// Whether the lines of a file are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fold {
    /// Its header, and its lines under it.
    Expanded,
    /// Its header alone, with what it gains and loses.
    Collapsed,
}

impl Fold {
    pub(crate) fn is_collapsed(self) -> bool {
        match self {
            Self::Expanded => false,
            Self::Collapsed => true,
        }
    }

    /// The other one.
    pub(crate) fn toggled(self) -> Self {
        match self {
            Self::Expanded => Self::Collapsed,
            Self::Collapsed => Self::Expanded,
        }
    }

    /// How a file starts: collapsed when a tool wrote it.
    pub(crate) fn of(file: &FileView) -> Self {
        if file.generated {
            Self::Collapsed
        } else {
            Self::Expanded
        }
    }
}

/// Whether the code of a diff is read for the colours of its syntax.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Syntax {
    Coloured,
    /// The diff has more lines than [`HIGHLIGHTED_UP_TO_LINES`], and is drawn in one colour.
    Plain,
}

impl Syntax {
    /// Whether a diff of `lines` lines is read for its colours.
    pub(crate) fn of(lines: usize) -> Self {
        if lines > HIGHLIGHTED_UP_TO_LINES {
            Self::Plain
        } else {
            Self::Coloured
        }
    }
}

/// How many lines the diff of one file may have and still be read for the colours of its syntax.
///
/// Reading code takes the longer the more of it there is, and the window waits for it.
/// It is a constant until the settings exist, and a setting from then on.
pub const HIGHLIGHTED_UP_TO_LINES: usize = 5_000;

/// What tells one diff from another: the state gives each diff that it lays out a key of its own.
///
/// Two diffs of one state that have the same key are the same diff, so whoever draws a diff need not compare its
/// lines to know whether it is the one it drew before.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiffKey(pub(crate) u64);

/// One hunk of a diff, laid out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HunkView {
    /// The lines of the old file that it covers.
    pub old: LineRange,
    /// The lines of the new file that it covers.
    pub new: LineRange,
    /// What git found it to be in, such as the function around it. Empty when it found nothing.
    pub section: String,
    pub rows: Vec<CodeRow>,
}

/// One row of a hunk: what it shows of the old file, and of the new one.
///
/// In one column, a row has both for a line that did not change, and one of them for a line that did.
/// In two columns, a row has a removed line and the added line that replaced it, or one of them next to nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeRow {
    pub old: Option<CodeCell>,
    pub new: Option<CodeCell>,
}

/// One line on one side of a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeCell {
    /// The number of the line in the file of its side.
    pub number: u32,
    pub kind: LineKind,
    /// Whether the line is new since my last look.
    pub unseen: bool,
    pub text: Arc<str>,
}

/// The head of `file`, with its lines shown or not as `fold` says.
pub(crate) fn file_head(file: ListedFile<'_>, fold: Fold) -> FileHead {
    FileHead {
        path: file.view.path.clone(),
        path_in_repository: file.view.path_in_repository.clone(),
        status: file.view.status.clone(),
        added: file.view.added,
        removed: file.view.removed,
        binary: file.patch.is_binary(),
        generated: file.view.generated,
        fold,
        extent: file.extent,
        syntax: Syntax::of(file.lines),
        gutter: file.gutter,
        stands: file.view.stands,
        nth: file.nth,
    }
}

/// The diff of `file` in `layout`, under `key`, with its lines shown or not as `fold` says.
pub(crate) fn diff_view(
    file: ListedFile<'_>,
    news: Option<&NewLines>,
    layout: Layout,
    fold: Fold,
    key: DiffKey,
) -> DiffView {
    let hunks = match fold {
        Fold::Collapsed => Vec::new(),
        Fold::Expanded => file
            .patch
            .hunks()
            .iter()
            .map(|hunk| hunk_view(hunk, layout, news))
            .collect(),
    };
    DiffView {
        key,
        head: file_head(file, fold),
        layout,
        hunks,
    }
}

fn hunk_view(hunk: &Hunk, layout: Layout, news: Option<&NewLines>) -> HunkView {
    let cell = |cell: Cell<'_>| CodeCell {
        number: cell.number,
        kind: cell.kind,
        unseen: news.is_some_and(|lines| lines.have(cell.kind, cell.number)),
        text: cell.text.into(),
    };
    HunkView {
        old: hunk.old_lines(),
        new: hunk.new_lines(),
        section: hunk.section().to_owned(),
        rows: hunk
            .laid_out(layout)
            .into_iter()
            .map(|row| CodeRow {
                old: row.old.map(cell),
                new: row.new.map(cell),
            })
            .collect(),
    }
}
