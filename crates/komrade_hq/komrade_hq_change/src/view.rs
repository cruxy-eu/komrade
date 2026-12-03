//! What the window shows of a change: the files of the shown row, and the diff of the file I am at.

use std::sync::Arc;

use komrade_review_diff::{Cell, FileStatus, Hunk, Layout, LineKind, LineRange};

use crate::files::{ListedFile, UnseenLines};

/// What the window shows of what the shown row changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeView {
    /// No row is selected.
    NoSelection,
    /// The shown row has no pull request, so it names no change.
    NoPullRequest,
    /// Nothing said yet what the shown row changes.
    Waiting,
    /// What was said of the shown row is no patch.
    Unreadable,
    Files(FilesView),
}

/// The files of the shown row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesView {
    /// The name of the row whose change this is.
    pub row: String,
    /// How many files the change has.
    pub count: usize,
    /// How many lines the change adds, over all its files.
    pub added: u32,
    /// How many lines the change removes, over all its files.
    pub removed: u32,
    /// The folders and their files, in the order they are drawn. It is one value for as long as nothing says
    /// again what the row changes.
    pub tree: Arc<[TreeRow]>,
    /// Where the file I am at is in the tree. A change with no file has none.
    pub at: Option<usize>,
    /// The diff of the file I am at. A change with no file has none.
    pub diff: Option<DiffView>,
}

/// One row of the file tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeRow {
    /// A folder, by its whole path. The files after it, up to the next folder, are in it.
    Folder {
        path: String,
    },
    File(FileView),
}

/// One file of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileView {
    pub path: String,
    /// Its name in its folder.
    pub name: String,
    /// Whether it is listed under the row of a folder. A file at the root is not.
    pub in_folder: bool,
    pub status: FileStatus,
    pub added: u32,
    pub removed: u32,
    /// Whether it has a line that is new since my last look.
    pub unseen: bool,
}

/// The diff of one file, laid out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffView {
    /// What tells this diff from any other that the same state laid out.
    pub key: DiffKey,
    pub path: String,
    pub status: FileStatus,
    pub added: u32,
    pub removed: u32,
    /// Whether the file is no text. It has no hunks then.
    pub binary: bool,
    /// How its hunks are laid out.
    pub layout: Layout,
    pub hunks: Vec<HunkView>,
}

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

/// The diff of `file` in `layout`, under `key`.
pub(crate) fn diff_view<'a>(
    file: ListedFile<'_>,
    unseen: impl Iterator<Item = &'a UnseenLines>,
    layout: Layout,
    key: DiffKey,
) -> DiffView {
    let unseen: Vec<&UnseenLines> = unseen.collect();
    DiffView {
        key,
        path: file.view.path.clone(),
        status: file.view.status.clone(),
        added: file.view.added,
        removed: file.view.removed,
        binary: file.patch.is_binary(),
        layout,
        hunks: file
            .patch
            .hunks()
            .iter()
            .map(|hunk| hunk_view(hunk, layout, &unseen))
            .collect(),
    }
}

fn hunk_view(hunk: &Hunk, layout: Layout, unseen: &[&UnseenLines]) -> HunkView {
    let seen = |cell: Cell<'_>| code_cell(cell, false);
    // What is new since my last look is told by the lines of the new file, so a line of the old one is never new.
    let perhaps_unseen = |cell: Cell<'_>| {
        let added = cell.kind == LineKind::Added;
        let unseen = unseen
            .iter()
            .any(|lines| (lines.first..=lines.last).contains(&cell.number));
        code_cell(cell, added && unseen)
    };
    HunkView {
        old: hunk.old_lines(),
        new: hunk.new_lines(),
        section: hunk.section().to_owned(),
        rows: hunk
            .laid_out(layout)
            .into_iter()
            .map(|row| CodeRow {
                old: row.old.map(seen),
                new: row.new.map(perhaps_unseen),
            })
            .collect(),
    }
}

fn code_cell(cell: Cell<'_>, unseen: bool) -> CodeCell {
    CodeCell {
        number: cell.number,
        kind: cell.kind,
        unseen,
        text: cell.text.into(),
    }
}
