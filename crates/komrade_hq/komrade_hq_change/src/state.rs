//! The state of the changes of one window: what each row changes, which row is shown, and the file I am at.

use std::collections::BTreeMap;

use komrade_hq_shell::{Focus, Hint};
use komrade_review_diff::Layout;

use crate::files::{ChangedFiles, DiffStyle, Files};
use crate::keymap;
use crate::view::{self, ChangeView};

/// The row whose change is shown, as the rest of the app names it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Subject {
    /// No row is selected.
    #[default]
    Nothing,
    /// A row that has no pull request, so it names no change.
    Row { row: String },
    /// A row with a pull request.
    PullRequest { row: String },
}

impl Subject {
    /// The name of the row, when there is one.
    pub fn row(&self) -> Option<&str> {
        match self {
            Self::Nothing => None,
            Self::Row { row } | Self::PullRequest { row } => Some(row),
        }
    }
}

/// What reaches the state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeInput {
    /// Show what `Subject` changes.
    Show(Subject),
    /// What the row `row` changes was said.
    Files { row: String, files: ChangedFiles },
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
    SelectFile { path: String },
    /// Lay the diff out in `style`.
    LayOut { style: DiffStyle },
}

/// What happened among the files of a change that the rest of the app may care about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeEvent {
    /// I came to the file at `path` of the row `row`: its diff is what the window shows.
    FileOpened { row: String, path: String },
}

/// What one window holds of the changes of its rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeState {
    subject: Subject,
    /// What each row changes, by the name of the row, as far as it was said.
    files: BTreeMap<String, Files>,
    /// The path of the file I am at in the shown row. With none, I am at its first file.
    file: Option<String>,
    diff_style: DiffStyle,
    /// How many columns of its font the code has room for, once the app said so.
    code_columns: Option<u32>,
    /// What the window shows, as of the last input.
    view: ChangeView,
    /// The row and the file that the last event said I came to.
    said: Option<(String, String)>,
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
            code_columns: None,
            view: ChangeView::NoSelection,
            said: None,
        }
    }

    /// Takes in one input, and returns what happened that the rest of the app may care about.
    pub fn handle(&mut self, input: ChangeInput) -> Vec<ChangeEvent> {
        match input {
            ChangeInput::Show(subject) => {
                // A row opens on its first file.
                if subject.row() != self.subject.row() {
                    self.file = None;
                }
                self.subject = subject;
            }
            ChangeInput::Files { row, files } => {
                self.files.insert(row, Files::read(files));
            }
            ChangeInput::CodeResized { columns } => self.code_columns = Some(columns),
            ChangeInput::Command(command) => self.run(command),
        }
        self.view = view::of(self);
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

    pub(crate) fn subject(&self) -> &Subject {
        &self.subject
    }

    /// What was said of what the shown row changes.
    pub(crate) fn shown_files(&self) -> Option<&Files> {
        self.files.get(self.subject.row()?)
    }

    /// The path of the file I am at among `files`: the one I went to, or the first one.
    pub(crate) fn file_in<'a>(&self, files: &'a Files) -> Option<&'a str> {
        let paths = files.paths();
        let went_to = paths
            .iter()
            .find(|path| Some(**path) == self.file.as_deref());
        went_to.or(paths.first()).copied()
    }

    /// How a diff is laid out now.
    pub(crate) fn layout(&self) -> Layout {
        self.diff_style.layout(self.code_columns)
    }

    /// The shown row and the file I am at in it, when the window shows the diff of one.
    fn at(&self) -> Option<(String, String)> {
        let files = self.shown_files()?;
        let path = self.file_in(files)?;
        Some((self.subject.row()?.to_owned(), path.to_owned()))
    }

    fn run(&mut self, command: ChangeCommand) {
        match command {
            ChangeCommand::NextFile => self.step_file(1),
            ChangeCommand::PreviousFile => self.step_file(-1),
            ChangeCommand::SelectFile { path } => {
                let listed = self
                    .shown_files()
                    .is_some_and(|files| files.paths().contains(&path.as_str()));
                if listed {
                    self.file = Some(path);
                }
            }
            ChangeCommand::LayOut { style } => self.diff_style = style,
        }
    }

    /// Moves to the file `by` files further in the shown row, and stops at its first and its last file.
    fn step_file(&mut self, by: isize) {
        let Some(files) = self.shown_files() else {
            return;
        };
        let paths = files.paths();
        let Some(last) = paths.len().checked_sub(1) else {
            return;
        };
        let at = self
            .file
            .as_deref()
            .and_then(|file| paths.iter().position(|path| *path == file))
            .unwrap_or(0);
        self.file = Some(paths[at.saturating_add_signed(by).min(last)].to_owned());
    }
}
