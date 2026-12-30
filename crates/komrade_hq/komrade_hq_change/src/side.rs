//! The files at the side: every file of the worktrees of the shown row, or only the ones that changed.
//!
//! A daemon says which files a worktree has, on a stream that is followed only while they are listed, or while I look
//! for one by its name. What is held of them is of the shown row alone.

use std::collections::BTreeMap;
use std::ops::ControlFlow;

use komrade_control_api::{Revision, StreamMessage};
use komrade_hq_shell::{ChangeRef, FilePath, Refusal, RowId, ShownWorktree, WorkspaceLayout};
use komrade_workspaces_api::{FileList, FileListChange};

use crate::every::{EveryFile, Laying, Which, by_name};
use crate::files::{ReadFiles, below};
use crate::finding::{Finding, FoundFiles, FoundIn, Words};
use crate::since::MarksView;
use crate::tree::{FolderPath, TreeView};
use crate::view::Fold;

/// A message of the stream of the files of one worktree.
pub type FilesMessage = StreamMessage<FileList, FileListChange>;

/// Which files are listed at the side.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Listing {
    /// Every file of the worktrees.
    Files,
    /// The ones that changed.
    #[default]
    Changed,
}

/// The files at the side as the window draws them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideView {
    /// The row that they are of, when one is selected.
    pub row: Option<RowId>,
    /// What can be listed, in the order of the head. A row with no worktree has only what changed, and one in which
    /// nothing changed only every file.
    pub lists: &'static [Listing],
    pub listing: Listing,
    /// What changed, when something did.
    pub changed: Option<ChangedView>,
    pub tree: TreeView,
    /// Where the file that I selected is among the rows of the tree, or the one I am at while Changes is in front.
    pub at: Option<usize>,
    /// What there is to say under them.
    pub note: Option<SideNote>,
    /// How I stand with the files that changed, when some did.
    pub marks: Option<MarksView>,
}

impl Default for SideView {
    fn default() -> Self {
        Self {
            row: None,
            lists: &[Listing::Changed],
            listing: Listing::Changed,
            changed: None,
            tree: TreeView::default(),
            at: None,
            note: None,
            marks: None,
        }
    }
}

/// How much changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangedView {
    pub files: usize,
    pub added: u32,
    pub removed: u32,
}

/// Why the side does not list every file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SideNote {
    /// The daemon said nothing of them yet.
    Reading,
    /// The daemon cannot read them, and why.
    Unavailable { reason: String },
    /// The stream of them did not open.
    Refused(Refusal),
    /// Their stream ended and does not open again, so these are the ones that the daemon listed last.
    Outdated(Refusal),
    /// There are more than the daemon lists.
    LeftOut { files: u64 },
}

/// Whose folder it is that I collapsed or expanded: the same one while another row shows it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum FolderOwner {
    Change(ChangeRef),
    /// A worktree that names no change, by its path.
    Worktree(String),
}

/// The folders of the trees that I collapsed or expanded, by their owner and their path in its repository, which is
/// empty for the folder that is the repository.
pub(crate) type Folds = BTreeMap<(FolderOwner, FolderPath), Fold>;

/// What a daemon said of the files of one worktree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct HeldList {
    revision: Option<Revision>,
    said: Said,
    /// The files that it lists, with the ones that changed.
    files: EveryFile,
    /// Why its stream did not open, until it does.
    refused: Option<Refusal>,
}

/// What a daemon said, without the files themselves.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Said {
    #[default]
    Reading,
    Listed {
        left_out: u64,
    },
    Unavailable {
        reason: String,
    },
}

/// Whether other rows may be drawn after a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rows {
    Others,
    TheSame,
}

impl HeldList {
    /// Takes in a message of its stream. A change that is not later than what is held is left out, and so is one that
    /// comes before any snapshot.
    fn take(&mut self, message: FilesMessage) -> Rows {
        self.refused = None;
        match message {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                self.revision = Some(snapshot.revision);
                // A daemon that reads them again says so first, and what it said before is shown until it did.
                let is_read_again = snapshot.state == FileList::Reading;
                if is_read_again && matches!(self.said, Said::Listed { .. }) {
                    return Rows::TheSame;
                }
                self.state(snapshot.state);
            }
            StreamMessage::Change(change) => {
                if self.revision.is_none_or(|held| change.revision <= held) {
                    return Rows::TheSame;
                }
                self.revision = Some(change.revision);
                match change.change {
                    FileListChange::Stated { list } => self.state(list),
                    FileListChange::Moved {
                        added,
                        gone,
                        left_out,
                    } => {
                        if !matches!(self.said, Said::Listed { .. }) {
                            return Rows::TheSame;
                        }
                        self.said = Said::Listed { left_out };
                        gone.iter().for_each(|path| self.files.lists_no_more(path));
                        added.iter().for_each(|path| self.files.lists(path));
                    }
                }
            }
        }
        Rows::Others
    }

    /// The whole of what the daemon says is `list`.
    fn state(&mut self, list: FileList) {
        let (said, paths) = match list {
            FileList::Reading => (Said::Reading, Vec::new()),
            FileList::Listed { paths, left_out } => (Said::Listed { left_out }, paths),
            FileList::Unavailable { reason } => (Said::Unavailable { reason }, Vec::new()),
        };
        self.said = said;
        self.files.lists_only(&paths);
    }

    fn note(&self) -> Option<SideNote> {
        match (self.refused, &self.said) {
            (Some(refusal), Said::Listed { .. }) => Some(SideNote::Outdated(refusal)),
            (Some(refusal), Said::Reading | Said::Unavailable { .. }) => {
                Some(SideNote::Refused(refusal))
            }
            (None, Said::Reading) => Some(SideNote::Reading),
            (None, Said::Unavailable { reason }) => Some(SideNote::Unavailable {
                reason: reason.clone(),
            }),
            (None, Said::Listed { left_out: 0 }) => None,
            (None, Said::Listed { left_out }) => Some(SideNote::LeftOut { files: *left_out }),
        }
    }
}

impl SideNote {
    /// Which note of several worktrees is said: the lowest, as only one is.
    fn rank(&self) -> u8 {
        match self {
            Self::Refused(_) | Self::Outdated(_) => 0,
            Self::Unavailable { .. } => 1,
            Self::Reading => 2,
            Self::LeftOut { .. } => 3,
        }
    }
}

/// What the state holds of the files at the side.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Side {
    /// The row whose worktrees these are.
    row: Option<RowId>,
    layout: WorkspaceLayout,
    worktrees: Vec<ShownWorktree>,
    lists: BTreeMap<String, HeldList>,
    /// Which I want to see, when there are both.
    chosen: Listing,
    /// The file that I selected and that did not change, by its path in the tree of every file.
    marked: Option<FilePath>,
    /// The repositories of the shown row: those of its changes in their order, and those of its worktrees that name
    /// none. None once the worktrees or what changed are others, until every file is listed again.
    parts: Option<Vec<Part>>,
    /// The tree of every file, until a row or a fold of it is another one.
    laid: Option<Laid>,
    /// What was found by the words I typed last, until a file or a word is another one.
    found: Option<(Words, FoundFiles)>,
}

/// One repository in the tree of every file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    /// The folder at the root that it is, when the repositories have one each.
    folder: Option<String>,
    owner: FolderOwner,
    files: FilesOf,
}

impl Part {
    /// Those of `folds` that are of it, by their path in it.
    fn of_it<'a>(&self, folds: &'a Folds) -> BTreeMap<&'a str, Fold> {
        let of_it = folds.iter().filter(|((owner, _), _)| *owner == self.owner);
        of_it
            .map(|((_, path), fold)| (path.as_str(), *fold))
            .collect()
    }
}

/// Where the files of a repository are held.
#[derive(Debug, Clone, PartialEq, Eq)]
enum FilesOf {
    /// With what the daemon said of the worktree at this path.
    Worktree(String),
    /// Here: it has no worktree, so these are the ones that changed.
    Change(EveryFile),
}

/// The tree of every file as it was laid out, with the folds it was laid out for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Laid {
    folds: Folds,
    tree: TreeView,
}

impl Side {
    /// These are the worktrees of `row`. What was held of any other is let go of.
    pub(crate) fn has(
        &mut self,
        row: RowId,
        layout: WorkspaceLayout,
        worktrees: Vec<ShownWorktree>,
    ) {
        if self.row.as_ref() != Some(&row) {
            self.marked = None;
        }
        if self.worktrees != worktrees || self.layout != layout {
            self.parts = None;
        }
        self.lists
            .retain(|path, _| worktrees.iter().any(|it| it.path == *path));
        self.row = Some(row);
        self.layout = layout;
        self.worktrees = worktrees;
    }

    /// How the worktrees of `row` are in its directory. One that these are not of has none.
    pub(crate) fn layout_of(&self, row: Option<&RowId>) -> WorkspaceLayout {
        match row {
            Some(row) if self.row.as_ref() == Some(row) => self.layout,
            _ => WorkspaceLayout::default(),
        }
    }

    /// The worktrees of `row`, or none while it is another one than they are of.
    fn worktrees_of(&self, row: Option<&RowId>) -> &[ShownWorktree] {
        match row {
            Some(row) if self.row.as_ref() == Some(row) => &self.worktrees,
            _ => &[],
        }
    }

    pub(crate) fn hear(&mut self, worktree: &str, message: FilesMessage) {
        if !self.worktrees.iter().any(|it| it.path == worktree) {
            return;
        }
        let held = self.lists.entry(worktree.to_owned()).or_default();
        if held.take(message) == Rows::Others {
            self.laid = None;
            self.found = None;
        }
    }

    pub(crate) fn refused(&mut self, worktree: &str, refusal: Refusal) {
        if self.worktrees.iter().any(|it| it.path == worktree) {
            let held = self.lists.entry(worktree.to_owned()).or_default();
            held.refused = Some(refusal);
        }
    }

    pub(crate) fn choose(&mut self, listing: Listing) {
        self.chosen = listing;
    }

    /// Selects the file at `path` of the tree of every file, which did not change.
    pub(crate) fn mark(&mut self, path: FilePath) {
        self.marked = Some(path);
    }

    /// I am at a file that changed again.
    pub(crate) fn unmark(&mut self) {
        self.marked = None;
    }

    /// The files of the shown row changed, or it is another one.
    pub(crate) fn changed(&mut self) {
        self.parts = None;
    }

    /// Whose folder the one at `path` of the tree of every file is, and its path in the repository of that one.
    pub(crate) fn owner_of(&self, path: &FolderPath) -> Option<(FolderOwner, FolderPath)> {
        self.parts.iter().flatten().find_map(|part| {
            let path = path.in_repository(part.folder.as_deref())?;
            Some((part.owner.clone(), path))
        })
    }

    /// The collapsed folders of the tree of every file that hold the one at `path` of it, which did not change, with the
    /// folders folded as `folds` says.
    pub(crate) fn collapsed_around(
        &self,
        path: &FilePath,
        folds: &Folds,
    ) -> Vec<(FolderOwner, FolderPath)> {
        let path = FolderPath::new(path.as_str());
        let around = self.parts.iter().flatten().find_map(|part| {
            let folder = part.folder.as_deref();
            let path = path.in_repository(folder)?;
            let files = self.files_of(part)?;
            let is_there = files.has_unchanged(path.as_str());
            is_there.then(|| {
                let around = files.collapsed_around(path.as_str(), folder, &part.of_it(folds));
                let whose = |path| (part.owner.clone(), FolderPath::new(path));
                around.into_iter().map(whose).collect()
            })
        });
        around.unwrap_or_default()
    }

    /// What is drawn at the side of `showing`, with the folders folded as `folds` says.
    pub(crate) fn view(&mut self, showing: &Showing<'_>, folds: &Folds) -> SideView {
        let has_worktrees = !self.worktrees_of(showing.row).is_empty();
        let has_changed = showing.changed.is_some() || showing.is_waiting;
        let (lists, listing): (&'static [Listing], Listing) = match (has_worktrees, has_changed) {
            (false, _) => (&[Listing::Changed], Listing::Changed),
            (true, false) => (&[Listing::Files], Listing::Files),
            (true, true) => (&[Listing::Files, Listing::Changed], self.chosen),
        };
        let view = SideView {
            row: showing.row.cloned(),
            lists,
            listing,
            changed: showing.changed,
            ..SideView::default()
        };
        if listing == Listing::Changed {
            return SideView {
                tree: showing.tree.cloned().unwrap_or_default(),
                at: showing.at,
                ..view
            };
        }
        self.tell_the_parts(showing);
        let tree = self.laid_out(folds);
        SideView {
            at: self.at(showing).and_then(|path| tree.row_of(&path)),
            tree,
            note: self.note(showing.row),
            ..view
        }
    }

    /// The files of `showing` that have every one of `words`, looked for again only when one of either is another one.
    pub(crate) fn find(&mut self, words: Option<&Words>, showing: &Showing<'_>) -> FoundFiles {
        let Some(words) = words else {
            self.found = None;
            return FoundFiles::default();
        };
        self.tell_the_parts(showing);
        let note = self.note(showing.row);
        let is_known = matches!(&self.found, Some((by, _)) if by == words);
        if !is_known {
            let parts = self.parts_by_name();
            let mut finding = Finding::by(words);
            let in_order = [
                (Which::Changed, FoundIn::Name),
                (Which::Changed, FoundIn::Path),
                (Which::Unchanged, FoundIn::Name),
                (Which::Unchanged, FoundIn::Path),
            ];
            let in_order = in_order.into_iter();
            let mut every = in_order.flat_map(|those| parts.iter().map(move |part| (those, part)));
            // That it breaks off is what it found too.
            let _ = every.try_for_each(|(those, part)| match self.files_of(part) {
                Some(files) => finding.look_through(files, part.folder.as_deref(), those),
                None => ControlFlow::Continue(()),
            });
            self.found = Some((words.clone(), finding.found()));
        }
        let found = self.found.as_ref().map(|(_, found)| found.clone());
        found.unwrap_or_default().or_say(note)
    }

    /// Works out what the repositories of the row are, once they may be others.
    fn tell_the_parts(&mut self, showing: &Showing<'_>) {
        if self.parts.is_none() {
            self.parts = Some(self.parts_of(showing));
            self.laid = None;
            self.found = None;
        }
    }

    /// Why not every file of `row` is there, when one is not.
    fn note(&self, row: Option<&RowId>) -> Option<SideNote> {
        let notes = self.worktrees_of(row).iter().map(|worktree| {
            let held = self.lists.get(&worktree.path);
            held.map_or(Some(SideNote::Reading), HeldList::note)
        });
        notes.flatten().min_by_key(SideNote::rank)
    }

    /// The repositories in the order in which they are listed.
    fn parts_by_name(&self) -> Vec<&Part> {
        let mut parts: Vec<&Part> = self.parts.iter().flatten().collect();
        let name = |part: &Part| part.folder.clone().unwrap_or_default();
        parts.sort_by(|one, other| by_name(&name(one), &name(other)));
        parts
    }

    /// The tree of every file, laid out again only when it is another one.
    fn laid_out(&mut self, folds: &Folds) -> TreeView {
        if let Some(laid) = self.laid.as_ref().filter(|laid| laid.folds == *folds) {
            return laid.tree.clone();
        }
        let mut laying = Laying::default();
        for part in self.parts_by_name() {
            if let Some(files) = self.files_of(part) {
                laying.add(files, part.folder.as_deref(), &part.of_it(folds));
            }
        }
        let tree = TreeView {
            shown: (0..laying.rows.len()).collect(),
            rows: laying.rows.into(),
        };
        self.laid = Some(Laid {
            folds: folds.clone(),
            tree: tree.clone(),
        });
        tree
    }

    fn files_of<'a>(&'a self, part: &'a Part) -> Option<&'a EveryFile> {
        match &part.files {
            FilesOf::Worktree(path) => self.lists.get(path).map(|held| &held.files),
            FilesOf::Change(files) => Some(files),
        }
    }

    /// The path in the tree of every file of the one I am at: one that I selected and that did not change, or the one
    /// that `showing` is at.
    fn at(&self, showing: &Showing<'_>) -> Option<FilePath> {
        let parts = self.parts.as_deref()?;
        if let Some(marked) = &self.marked {
            let is_there = parts.iter().any(|part| {
                let folder = part.folder.as_deref();
                let path = FolderPath::new(marked.as_str()).in_repository(folder);
                let files = self.files_of(part);
                path.zip(files)
                    .is_some_and(|(path, files)| files.has_unchanged(path.as_str()))
            });
            return is_there.then(|| marked.clone());
        }
        // The changes are the first of the parts.
        let (change, path) = showing.file?;
        Some(match &parts.get(change)?.folder {
            Some(folder) => below(folder, path),
            None => path.clone(),
        })
    }

    /// The repositories of the shown row, each told which of its files changed.
    fn parts_of(&mut self, showing: &Showing<'_>) -> Vec<Part> {
        let mut parts: Vec<Part> = Vec::new();
        let worktrees = self.worktrees_of(showing.row).to_vec();
        for (at, (change, name)) in showing.changes.iter().enumerate() {
            let changed = showing.read.into_iter().flat_map(|read| {
                let files = read.of_change(at).filter_map(|file| read.file(file));
                files.map(|file| (file.view.path_in_repository.to_string(), file.view.clone()))
            });
            let changed = changed.collect();
            let mut of_the_row = worktrees.iter();
            let files = match of_the_row.find(|it| it.change.as_ref() == Some(*change)) {
                Some(worktree) => {
                    let held = self.lists.entry(worktree.path.clone()).or_default();
                    held.files.changed_are(changed);
                    FilesOf::Worktree(worktree.path.clone())
                }
                None => {
                    let mut files = EveryFile::default();
                    files.changed_are(changed);
                    FilesOf::Change(files)
                }
            };
            parts.push(Part {
                folder: Some(name.clone()),
                owner: FolderOwner::Change((*change).clone()),
                files,
            });
        }
        for worktree in &worktrees {
            let is_of_a_change =
                |change: &ChangeRef| showing.changes.iter().any(|it| it.0 == change);
            if worktree.change.as_ref().is_some_and(is_of_a_change) {
                continue;
            }
            let held = self.lists.entry(worktree.path.clone()).or_default();
            held.files.changed_are(BTreeMap::new());
            let directory = worktree.path.trim_end_matches('/').rsplit('/').next();
            let name = directory.unwrap_or(&worktree.path);
            let is_taken = parts.iter().any(|it| it.folder.as_deref() == Some(name));
            parts.push(Part {
                // No two repositories are one folder.
                folder: Some(match is_taken {
                    true => worktree.path.trim_matches('/').replace('/', " "),
                    false => name.to_owned(),
                }),
                owner: FolderOwner::Worktree(worktree.path.clone()),
                files: FilesOf::Worktree(worktree.path.clone()),
            });
        }
        if let ([only], WorkspaceLayout::IsWorktree) =
            (parts.as_mut_slice(), self.layout_of(showing.row))
        {
            only.folder = None;
        }
        parts
    }

    /// The paths of the worktrees of `row`.
    pub(crate) fn paths_of(&self, row: Option<&RowId>) -> Vec<String> {
        let worktrees = self.worktrees_of(row).iter();
        worktrees.map(|it| it.path.clone()).collect()
    }
}

/// What the state shows of the row, for the side to be about.
pub(crate) struct Showing<'a> {
    pub(crate) row: Option<&'a RowId>,
    /// The changes of the row, with what the repository of each is called among them.
    pub(crate) changes: Vec<(&'a ChangeRef, String)>,
    /// What was read of their files.
    pub(crate) read: Option<&'a ReadFiles>,
    /// Whether review said nothing yet of one of them.
    pub(crate) is_waiting: bool,
    pub(crate) changed: Option<ChangedView>,
    /// The tree of what changed.
    pub(crate) tree: Option<&'a TreeView>,
    /// Where the file I am at is in it, while Changes is in front.
    pub(crate) at: Option<usize>,
    /// The same file, by where its change is among them and its path in the repository of that.
    pub(crate) file: Option<(usize, &'a FilePath)>,
}

#[cfg(test)]
mod tests {
    use komrade_control_api::{Change, RunId, Snapshot};

    use super::*;
    use crate::every::steps;

    const FILES: usize = 100_000;

    /// How many steps one push may take. With 100,000 files, sorting takes more than a million.
    const A_FEW: usize = 1_000;

    fn showing(row: &RowId) -> Showing<'_> {
        Showing {
            row: Some(row),
            changes: Vec::new(),
            read: None,
            is_waiting: false,
            changed: None,
            tree: None,
            at: None,
            file: None,
        }
    }

    fn moved(revision: u64, added: &str, gone: &str) -> FilesMessage {
        StreamMessage::Change(Change {
            revision: Revision::new(revision),
            change: FileListChange::Moved {
                added: vec![added.to_owned()],
                gone: vec![gone.to_owned()],
                left_out: 0,
            },
        })
    }

    #[test]
    fn a_push_about_one_of_100_000_files_takes_a_few_steps_and_not_one_for_each_file() {
        let row = RowId::new("worktree:/work/large");
        let path = "/work/large".to_owned();
        let worktree = ShownWorktree {
            path: path.clone(),
            change: None,
        };
        let mut side = Side::default();
        side.has(row.clone(), WorkspaceLayout::IsWorktree, vec![worktree]);
        let mut paths: Vec<String> = (0..FILES)
            .map(|file| format!("crate_{:03}/src/file_{:03}.rs", file / 1_000, file % 1_000))
            .collect();
        paths.sort_unstable();
        let state = FileList::Listed { paths, left_out: 0 };
        let first = StreamMessage::Snapshot(Snapshot {
            run: RunId::from_random_bits(1),
            revision: Revision::new(1),
            state,
        });
        let folds = Folds::new();
        let on_opening = steps::of(|| {
            side.hear(&path, first);
            side.view(&showing(&row), &folds);
        });
        assert!(on_opening > FILES, "the steps are counted: {on_opening}");

        let pushed = moved(2, "crate_050/src/new.rs", "crate_050/src/file_007.rs");
        let on_a_push = steps::of(|| {
            side.hear(&path, pushed);
            side.view(&showing(&row), &folds);
        });
        assert!(on_a_push < A_FEW, "{on_a_push} steps for one file");

        let on_a_change = steps::of(|| {
            side.changed();
            side.view(&showing(&row), &folds);
        });
        assert!(
            on_a_change < A_FEW,
            "{on_a_change} steps when review speaks"
        );

        let while_nothing_changes = steps::of(|| {
            side.view(&showing(&row), &folds);
        });
        assert_eq!(while_nothing_changes, 0);

        let words = Words::of("crate_099 file_999");
        let on_a_word = steps::of(|| {
            let found = side.find(Some(&words), &showing(&row));
            assert_eq!(found.files.len(), 1);
        });
        // Once for the names, and once for the whole paths.
        assert!(on_a_word <= 2 * FILES, "{on_a_word} steps for one search");
        let while_i_type_nothing = steps::of(|| {
            side.find(Some(&words), &showing(&row));
        });
        assert_eq!(while_i_type_nothing, 0);
        let of_many = Words::of("file");
        let of_many = steps::of(|| {
            side.find(Some(&of_many), &showing(&row));
        });
        assert!(of_many < A_FEW, "{of_many} steps to fill the list");

        let expanded = Folds::from([(
            (
                FolderOwner::Worktree(path),
                FolderPath::new("crate_050/src"),
            ),
            Fold::Expanded,
        )]);
        let rows = side.view(&showing(&row), &expanded).tree.rows;
        let has = |name: &str| {
            let is_it = |row: &crate::tree::TreeRow| matches!(row, crate::tree::TreeRow::Unchanged(file) if file.name == name);
            rows.iter().any(is_it)
        };
        assert!(has("new.rs") && has("file_008.rs") && !has("file_007.rs"));
    }
}
