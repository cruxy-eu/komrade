//! What the window shows of a change: the files of the shown row, and the diff of the file I am at.

use komrade_review_diff::{Cell, FilePatch, FileStatus, Hunk, Layout, LineKind, LineRange};

use crate::files::{self, Files, UnseenLines};
use crate::state::{ChangeState, Subject};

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
    /// The folders and their files, in the order they are drawn.
    pub tree: Vec<TreeRow>,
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
    /// Whether it is the file I am at.
    pub selected: bool,
    /// Whether it has a line that is new since my last look.
    pub unseen: bool,
}

/// The diff of one file, laid out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffView {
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
    pub text: String,
}

pub(crate) fn of(change: &ChangeState) -> ChangeView {
    match (change.subject(), change.shown_files()) {
        (Subject::Nothing, _) => ChangeView::NoSelection,
        (Subject::Row { .. }, None) => ChangeView::NoPullRequest,
        (Subject::PullRequest { .. }, None) => ChangeView::Waiting,
        (_, Some(Files::Unreadable)) => ChangeView::Unreadable,
        (subject, Some(files @ Files::Read { patch, unseen })) => {
            let at = change.file_in(files);
            let mut tree = Vec::new();
            for (folder, files) in files::in_folders(patch) {
                if !folder.is_empty() {
                    tree.push(TreeRow::Folder {
                        path: folder.to_owned(),
                    });
                }
                tree.extend(
                    files
                        .into_iter()
                        .map(|file| TreeRow::File(file_view(file, at, unseen))),
                );
            }
            let layout = change.layout();
            ChangeView::Files(FilesView {
                row: subject.row().unwrap_or_default().to_owned(),
                count: patch.files().len(),
                added: patch.files().iter().map(FilePatch::added).sum(),
                removed: patch.files().iter().map(FilePatch::removed).sum(),
                tree,
                diff: patch
                    .files()
                    .iter()
                    .find(|file| Some(file.path()) == at)
                    .map(|file| diff_view(file, layout, unseen)),
            })
        }
    }
}

fn file_view(file: &FilePatch, at: Option<&str>, unseen: &[UnseenLines]) -> FileView {
    let (folder, name) = files::folder_and_name(file.path());
    FileView {
        path: file.path().to_owned(),
        name: name.to_owned(),
        in_folder: !folder.is_empty(),
        status: file.status().clone(),
        added: file.added(),
        removed: file.removed(),
        selected: at == Some(file.path()),
        unseen: unseen.iter().any(|lines| lines.path == file.path()),
    }
}

fn diff_view(file: &FilePatch, layout: Layout, unseen: &[UnseenLines]) -> DiffView {
    let unseen: Vec<&UnseenLines> = unseen
        .iter()
        .filter(|lines| lines.path == file.path())
        .collect();
    DiffView {
        path: file.path().to_owned(),
        status: file.status().clone(),
        added: file.added(),
        removed: file.removed(),
        binary: file.is_binary(),
        layout,
        hunks: file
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
        text: cell.text.to_owned(),
    }
}
