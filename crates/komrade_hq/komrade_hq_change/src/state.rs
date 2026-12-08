//! The state of the changes of one window: what each change holds, which row is shown, and the file I am at.

use std::collections::BTreeMap;

use komrade_control_api::{Revision, RunId, StreamMessage};
use komrade_hq_shell::{ChangeRef, FilePath, Focus, Hint, RowId, UnreadCounts};
use komrade_review_api::{
    ChangeContent, ChangeFiles, ContentChange, FetchFailure, Heads, HeadsNow, ReadState,
};
use komrade_review_diff::Layout;

use crate::files::{DiffStyle, Files, ReadFiles, UnseenLines};
use crate::keymap;
use crate::view::{self, ChangeView, DiffKey, DiffView, FilesView, Fold};

/// A message of the stream of one change.
pub type ChangeMessage = StreamMessage<ChangeContent, ContentChange>;

/// The row whose change is shown, as the rest of the app names it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Subject {
    /// No row is selected.
    #[default]
    Nothing,
    /// A row that names no branch, so it names no change.
    Row { row: RowId },
    /// A row that names a change. Whether that change has a pull request is what its stream says.
    Change { row: RowId, change: ChangeRef },
}

impl Subject {
    /// The row, when there is one.
    pub fn row(&self) -> Option<&RowId> {
        match self {
            Self::Nothing => None,
            Self::Row { row } | Self::Change { row, .. } => Some(row),
        }
    }

    /// The change that the row names, when it names one.
    pub fn change(&self) -> Option<&ChangeRef> {
        match self {
            Self::Nothing | Self::Row { .. } => None,
            Self::Change { change, .. } => Some(change),
        }
    }
}

/// What reaches the state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeInput {
    /// Show what `Subject` changes.
    Show(Subject),
    /// The stream of `change` brought a message. A message is far larger than any other input, so it is kept
    /// apart.
    Content {
        change: ChangeRef,
        message: Box<ChangeMessage>,
    },
    /// The lines of `change` that are new since my last look were said.
    /// Review will say them with the files of a change. Until it does, the fixtures say them.
    Unseen {
        change: ChangeRef,
        lines: Vec<UnseenLines>,
    },
    /// The code has room for `columns` columns of its font.
    CodeResized { columns: u32 },
    /// This head counts as unread from now on: the streams of the changes are followed with it.
    Counted(UnreadCounts),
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
    /// I opened `change`, which was unread, so I read it up to `head`: the commit of the head that counts, or of the
    /// one head it has.
    Read { change: ChangeRef, head: String },
}

/// What the state holds of one change: which state of it review said, and its files as they were read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Held {
    /// The run and the revision of what is held, once the stream of the change brought a snapshot.
    said: Option<(RunId, Revision)>,
    files: HeldFiles,
    /// The lines that are new since my last look.
    unseen: Vec<UnseenLines>,
    /// Its heads, and how I stand with it for the head that counts, as its stream last said them.
    heads: HeadsNow,
}

/// How the files of a change stand, with the ones that are there read once.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum HeldFiles {
    /// Review said nothing of them yet.
    #[default]
    NotSaid,
    NoPullRequest,
    Fetching,
    Unavailable(FetchFailure),
    /// The files at one head, compared with one commit.
    At {
        head: String,
        base: String,
        files: Files,
    },
}

impl Held {
    /// Takes in a message of the stream of the change. A change that is not later than what is held is left out,
    /// and so is one that comes before any snapshot. Returns whether the files are other files than they were.
    fn take(&mut self, message: ChangeMessage) -> bool {
        match message {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                self.said = Some((snapshot.run, snapshot.revision));
                self.heads = HeadsNow {
                    heads: snapshot.state.heads,
                    state: snapshot.state.state,
                };
                self.take_files(snapshot.state.files)
            }
            StreamMessage::Change(change) => {
                let Some((_, revision)) = &mut self.said else {
                    return false;
                };
                if change.revision <= *revision {
                    return false;
                }
                *revision = change.revision;
                match change.change {
                    ContentChange::FilesChanged(files) => self.take_files(files),
                    // What the inbox says of the change is drawn from the inbox.
                    ContentChange::PullRequestChanged(_) => false,
                    ContentChange::HeadsChanged(heads) => {
                        self.heads = heads;
                        false
                    }
                    // No row names the change any more. Should one name it again, its stream says each part
                    // of it again, so nothing is held of it until then.
                    ContentChange::Left => {
                        self.unseen.clear();
                        self.heads = HeadsNow::default();
                        std::mem::take(&mut self.files) != HeldFiles::NotSaid
                    }
                }
            }
        }
    }

    /// Takes in how the files stand. The files of a head that is held already are not read again:
    /// a head and the commit it is compared with have one diff.
    fn take_files(&mut self, files: ChangeFiles) -> bool {
        let next = match files {
            ChangeFiles::NoPullRequest => HeldFiles::NoPullRequest,
            ChangeFiles::Fetching { .. } => HeldFiles::Fetching,
            ChangeFiles::Unavailable { reason, .. } => HeldFiles::Unavailable(reason),
            ChangeFiles::Ready(at) => {
                if let HeldFiles::At { head, base, .. } = &self.files
                    && (head, base) == (&at.head, &at.base)
                {
                    return false;
                }
                HeldFiles::At {
                    files: Files::read(&at.files, self.unseen.clone()),
                    head: at.head,
                    base: at.base,
                }
            }
        };
        let changed = next != self.files;
        self.files = next;
        changed
    }

    /// Takes in the lines that are new since my last look.
    fn take_unseen(&mut self, lines: Vec<UnseenLines>) {
        self.unseen = lines;
        if let HeldFiles::At { files, .. } = &mut self.files {
            let read = std::mem::replace(files, Files::Unreadable);
            *files = read.with_unseen(self.unseen.clone());
        }
    }
}

/// What one window holds of the changes of its rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeState {
    subject: Subject,
    /// What each change holds, by what names it, as far as its stream said it.
    /// It stays when the window looks elsewhere, so a change that is shown again is there at once.
    held: BTreeMap<ChangeRef, Held>,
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
    /// The head that counts as unread.
    counting: UnreadCounts,
    /// The change I opened and did not read yet: opening a change reads it once its stream says which head it
    /// is at.
    opening: Option<ChangeRef>,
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
            held: BTreeMap::new(),
            file: None,
            diff_style: DiffStyle::default(),
            folds: BTreeMap::new(),
            code_columns: None,
            view: ChangeView::NoSelection,
            laid_out: 0,
            said: None,
            counting: UnreadCounts::default(),
            opening: None,
        }
    }

    /// Takes in one input, and returns what happened that the rest of the app may care about.
    pub fn handle(&mut self, input: ChangeInput) -> Vec<ChangeEvent> {
        match input {
            ChangeInput::Show(subject) => {
                if subject.change() != self.subject.change() {
                    self.opening = subject.change().cloned();
                }
                if subject != self.subject {
                    // A row opens on its first file.
                    if subject.row() != self.subject.row() {
                        self.file = None;
                    }
                    self.subject = subject;
                    self.renew();
                }
            }
            ChangeInput::Content { change, message } => {
                let shown = self.subject.change() == Some(&change);
                let other_files = self.held.entry(change).or_default().take(*message);
                if shown && other_files {
                    self.renew();
                }
            }
            ChangeInput::Unseen { change, lines } => {
                let shown = self.subject.change() == Some(&change);
                self.held.entry(change).or_default().take_unseen(lines);
                if shown {
                    self.renew();
                }
            }
            ChangeInput::CodeResized { columns } => {
                self.keeping_the_layout(|change| change.code_columns = Some(columns));
            }
            ChangeInput::Counted(counting) => self.counting = counting,
            ChangeInput::Command(command) => self.run(command),
        }
        let mut events: Vec<ChangeEvent> = self.read_on_opening().into_iter().collect();
        let at = self.at();
        if at != self.said {
            self.said.clone_from(&at);
            events.extend(at.map(|(row, path)| ChangeEvent::FileOpened { row, path }));
        }
        events
    }

    /// The change I opened, read up to its head, once its stream says how I stand with it.
    /// A change that is read already, or has no head to read, is read by opening it too: nothing is said then.
    fn read_on_opening(&mut self) -> Option<ChangeEvent> {
        let change = self.opening.as_ref()?;
        let held = self.held.get(change)?;
        held.said?;
        let opened = self.opening.take()?;
        if !matches!(held.heads.state, Some(ReadState::Unread { .. })) {
            return None;
        }
        let head = counted(&held.heads.heads, self.counting)?;
        Some(ChangeEvent::Read {
            change: opened,
            head,
        })
    }

    /// What the window shows of the change now.
    pub fn view(&self) -> &ChangeView {
        &self.view
    }

    /// The keys of the change that work while the keys are at `focus`.
    pub fn hints(&self, focus: Focus) -> Vec<Hint> {
        keymap::hints(focus, &self.view)
    }

    /// How the files of the shown change stand, as far as review said.
    fn held_files(&self) -> Option<&HeldFiles> {
        let held = self.held.get(self.subject.change()?)?;
        Some(&held.files)
    }

    /// What was read of what the shown row changes.
    fn shown(&self) -> Option<&ReadFiles> {
        match self.held_files()? {
            HeldFiles::At {
                files: Files::Read(read),
                ..
            } => Some(read),
            _ => None,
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
        self.view = match (&self.subject, self.held_files()) {
            (Subject::Nothing, _) => ChangeView::NoSelection,
            (Subject::Row { .. }, _) => ChangeView::NoBranch,
            (Subject::Change { .. }, None | Some(HeldFiles::NotSaid)) => ChangeView::Waiting,
            (_, Some(HeldFiles::NoPullRequest)) => ChangeView::NoPullRequest,
            (_, Some(HeldFiles::Fetching)) => ChangeView::Fetching,
            (_, Some(HeldFiles::Unavailable(why))) => ChangeView::Unavailable(*why),
            (_, Some(HeldFiles::At { files, .. })) => match files {
                Files::Unreadable => ChangeView::Unreadable,
                Files::Read(read) => ChangeView::Files(FilesView {
                    row,
                    count: read.count(),
                    added: read.added(),
                    removed: read.removed(),
                    tree: read.tree(),
                    at: diff.as_ref().map(|(at, _)| *at),
                    diff: diff.map(|(_, diff)| diff),
                }),
            },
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

/// The commit of the head that counts as unread when `counting` does, or of the other one when the change has only
/// that.
fn counted(heads: &Heads, counting: UnreadCounts) -> Option<String> {
    let (first, second) = match counting {
        UnreadCounts::Pushed => (&heads.pushed, &heads.local),
        UnreadCounts::Here => (&heads.local, &heads.pushed),
    };
    first
        .as_ref()
        .or(second.as_ref())
        .map(|head| head.commit.clone())
}
