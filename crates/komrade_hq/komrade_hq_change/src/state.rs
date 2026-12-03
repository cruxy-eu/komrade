//! The state of the changes of one window: what each row changes, which row is shown, and the file I am at.

use std::collections::BTreeMap;

use komrade_hq_shell::{FilePath, Focus, Hint, PullRequestRef, RowId};
use komrade_review_diff::Layout;

use crate::files::{ChangedFiles, DiffStyle, Files, ReadFiles};
use crate::keymap;
use crate::view::{self, ChangeView, DiffKey, DiffView, FilesView, Fold};

/// The row whose change is shown, as the rest of the app names it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Subject {
    /// No row is selected.
    #[default]
    Nothing,
    /// A row that has no pull request, so it names no change.
    Row { row: RowId },
    /// A row with a pull request.
    PullRequest {
        row: RowId,
        pull_request: PullRequestRef,
    },
}

impl Subject {
    /// The row, when there is one.
    pub fn row(&self) -> Option<&RowId> {
        match self {
            Self::Nothing => None,
            Self::Row { row } | Self::PullRequest { row, .. } => Some(row),
        }
    }
}

/// What reaches the state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeInput {
    /// Show what `Subject` changes.
    Show(Subject),
    /// What the row `row` changes was said.
    Files { row: RowId, files: ChangedFiles },
    /// The code has room for `columns` columns of its font.
    CodeResized { columns: u32 },
    /// Something I did, by a key or a click.
    Command(ChangeCommand),
}

/// Something I did among the files of a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeCommand {
    /// Go to the file after the one I am at.
    NextFile,
    /// Go to the file before the one I am at.
    PreviousFile,
    /// Go to the file at `path`.
    SelectFile { path: FilePath },
    /// Lay the diff out in `style`.
    LayOut { style: DiffStyle },
    /// Show the lines of the file I am at, or leave its header alone when they are shown.
    ToggleFold,
}

/// What happened among the files of a change that the rest of the app may care about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeEvent {
    /// I came to the file at `path` of the row `row`: its diff is what the window shows.
    FileOpened { row: RowId, path: FilePath },
}

/// What one window holds of the changes of its rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeState {
    subject: Subject,
    /// What each row changes, by the name of the row, as far as it was said.
    files: BTreeMap<RowId, Files>,
    /// The path of the file I am at in the shown row. With none, I am at its first file.
    file: Option<FilePath>,
    diff_style: DiffStyle,
    /// The files whose lines I chose to show or not, by the name of their row and their path.
    /// Any other file is as its path says: collapsed when a tool wrote it.
    folds: BTreeMap<(RowId, FilePath), Fold>,
    /// How many columns of its font the code has room for, once the app said so.
    code_columns: Option<u32>,
    /// What the window shows, as of the last input. An input renews the part of it that it changes.
    view: ChangeView,
    /// How many diffs were laid out: the key of the last one.
    laid_out: u64,
    /// The row and the file that the last event said I came to.
    said: Option<(RowId, FilePath)>,
}

impl Default for ChangeState {
    fn default() -> Self {
        Self::new()
    }
}

impl ChangeState {
    /// A window that shows no row, and was told nothing of any.
    pub fn new() -> Self {
        Self {
            subject: Subject::Nothing,
            files: BTreeMap::new(),
            file: None,
            diff_style: DiffStyle::default(),
            folds: BTreeMap::new(),
            code_columns: None,
            view: ChangeView::NoSelection,
            laid_out: 0,
            said: None,
        }
    }

    /// Takes in one input, and returns what happened that the rest of the app may care about.
    pub fn handle(&mut self, input: ChangeInput) -> Vec<ChangeEvent> {
        match input {
            ChangeInput::Show(subject) => {
                if subject != self.subject {
                    // A row opens on its first file.
                    if subject.row() != self.subject.row() {
                        self.file = None;
                    }
                    self.subject = subject;
                    self.renew();
                }
            }
            ChangeInput::Files { row, files } => {
                let shown = self.subject.row() == Some(&row);
                self.files.insert(row, Files::read(files));
                if shown {
                    self.renew();
                }
            }
            ChangeInput::CodeResized { columns } => {
                self.keeping_the_layout(|change| change.code_columns = Some(columns));
            }
            ChangeInput::Command(command) => self.run(command),
        }
        let at = self.at();
        if at == self.said {
            return Vec::new();
        }
        self.said.clone_from(&at);
        at.map(|(row, path)| ChangeEvent::FileOpened { row, path })
            .into_iter()
            .collect()
    }

    /// What the window shows of the change now.
    pub fn view(&self) -> &ChangeView {
        &self.view
    }

    /// The keys of the change that work while the keys are at `focus`.
    pub fn hints(&self, focus: Focus) -> Vec<Hint> {
        keymap::hints(focus, &self.view)
    }

    /// What was read of what the shown row changes.
    fn shown(&self) -> Option<&ReadFiles> {
        match self.files.get(self.subject.row()?)? {
            Files::Read(read) => Some(read),
            Files::Unreadable => None,
        }
    }

    /// Where the file I am at is among the listed files of `read`: the one I went to, or the first one.
    fn position_in(&self, read: &ReadFiles) -> Option<usize> {
        let went_to = self.file.as_ref().and_then(|path| read.position_of(path));
        went_to.or((read.count() > 0).then_some(0))
    }

    /// How a diff is laid out now.
    fn layout(&self) -> Layout {
        self.diff_style.layout(self.code_columns)
    }

    /// The shown row and the file I am at in it, when the window shows the diff of one.
    fn at(&self) -> Option<(RowId, FilePath)> {
        let ChangeView::Files(files) = &self.view else {
            return None;
        };
        Some((files.row.clone(), files.diff.as_ref()?.path.clone()))
    }

    /// Works out the whole of what the window shows: the row is another one, or what it changes was said.
    fn renew(&mut self) {
        let Some(row) = self.subject.row().cloned() else {
            self.view = ChangeView::NoSelection;
            return;
        };
        let diff = self.lay_out();
        self.view = match (&self.subject, self.files.get(&row)) {
            (Subject::Nothing, _) => ChangeView::NoSelection,
            (Subject::Row { .. }, None) => ChangeView::NoPullRequest,
            (Subject::PullRequest { .. }, None) => ChangeView::Waiting,
            (_, Some(Files::Unreadable)) => ChangeView::Unreadable,
            (_, Some(Files::Read(read))) => ChangeView::Files(FilesView {
                row,
                count: read.count(),
                added: read.added(),
                removed: read.removed(),
                tree: read.tree(),
                at: diff.as_ref().map(|(at, _)| *at),
                diff: diff.map(|(_, diff)| diff),
            }),
        };
    }

    /// Works out the file I am at and its diff, and leaves the rest of what the window shows as it is: I went to
    /// another file, or its diff is laid out another way.
    fn renew_the_diff(&mut self) {
        let diff = self.lay_out();
        if let ChangeView::Files(files) = &mut self.view {
            files.at = diff.as_ref().map(|(at, _)| *at);
            files.diff = diff.map(|(_, diff)| diff);
        }
    }

    /// The diff of the file I am at, laid out under a key of its own, with where that file is in the tree.
    fn lay_out(&mut self) -> Option<(usize, DiffView)> {
        let read = self.shown()?;
        let file = read.file(self.position_in(read)?)?;
        let key = DiffKey(self.laid_out + 1);
        let unseen = read.unseen_in(&file.view.path);
        let row = self.subject.row()?.clone();
        let chosen = self.folds.get(&(row, file.view.path.clone())).copied();
        let fold = chosen.unwrap_or(if file.view.generated {
            Fold::Collapsed
        } else {
            Fold::Expanded
        });
        let diff = view::diff_view(file, unseen, self.layout(), fold, key);
        let at = file.row;
        self.laid_out = key.0;
        Some((at, diff))
    }

    /// Changes what decides the layout of a diff, and lays the diff out again when that is another layout.
    fn keeping_the_layout(&mut self, change: impl FnOnce(&mut Self)) {
        let before = self.layout();
        change(self);
        if self.layout() != before {
            self.renew_the_diff();
        }
    }

    fn run(&mut self, command: ChangeCommand) {
        match command {
            ChangeCommand::NextFile => self.step_file(1),
            ChangeCommand::PreviousFile => self.step_file(-1),
            ChangeCommand::SelectFile { path } => {
                let Some(read) = self.shown() else {
                    return;
                };
                let listed = read.position_of(&path);
                if listed.is_some() && listed != self.position_in(read) {
                    self.file = Some(path);
                    self.renew_the_diff();
                }
            }
            ChangeCommand::LayOut { style } => {
                self.keeping_the_layout(|change| change.diff_style = style);
            }
            ChangeCommand::ToggleFold => {
                let ChangeView::Files(files) = &self.view else {
                    return;
                };
                let Some(diff) = &files.diff else {
                    return;
                };
                let file = (files.row.clone(), diff.path.clone());
                self.folds.insert(file, diff.fold.toggled());
                self.renew_the_diff();
            }
        }
    }

    /// Moves to the file `by` files further in the shown row, and stops at its first and its last file.
    fn step_file(&mut self, by: isize) {
        let Some(read) = self.shown() else {
            return;
        };
        let Some(at) = self.position_in(read) else {
            return;
        };
        let next = at.saturating_add_signed(by).min(read.count() - 1);
        if next == at {
            return;
        }
        let Some(file) = read.file(next) else {
            return;
        };
        self.file = Some(file.view.path.clone());
        self.renew_the_diff();
    }
}
