//! The state of the changes of one window: what each change holds, which row is shown, and the file I am at.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use komrade_control_api::{Revision, RunId, StreamMessage};
use komrade_hq_shell::{ChangeRef, FilePath, Focus, Hint, RowId, SelectedBy, UnreadCounts};
use komrade_review_api::{
    ChangeContent, ChangeFiles, ContentChange, FetchFailure, Heads, HeadsNow, ReadState,
};
use komrade_review_diff::Layout;

use crate::files::{DiffStyle, Files, ReadFiles, UnseenLines};
use crate::keymap;
use crate::options::{ChangeOptions, CodeZoom, DiffScope, FileTree};
use crate::selection::{self, CodePoint, Gesture, Press, Selection, Side};
use crate::tree::{FolderPath, TreeRow, TreeView};
use crate::view::{self, ChangeView, Code, DiffKey, FilesView, Fold};
use crate::whole::WholeDiff;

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
    /// Show what `subject` changes. Showing a change that I selected opens it, which reads it. One that the
    /// selection came to by itself is only shown.
    Show { subject: Subject, by: SelectedBy },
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
    /// Show the lines of the file at `path`, or leave its header alone when they are shown.
    ToggleFoldOf { path: FilePath },
    /// Collapse the folder at `path` in the file tree, or expand it when it is collapsed.
    ToggleFolder { path: FolderPath },
    /// Collapse the folder of the file I am at in the file tree, or expand the collapsed folder that holds it.
    ToggleFolderOfFile,
    /// Hide the file tree when it is shown, and show it when it is hidden.
    ToggleFileTree,
    /// Show the file tree or hide it, as `file_tree` says.
    Tree { file_tree: FileTree },
    /// Show the files as `scope` says.
    Scope { scope: DiffScope },
    /// Show every file when the code shows one, and one when it shows every file.
    ToggleScope,
    /// The file at `path` is the one at the top of the code, as I scrolled through every file: I am at it.
    InView { path: FilePath },
    /// Scroll the code `by` columns of its font to the right, or to the left when it is less than nothing.
    Sideways { by: i32 },
    /// Draw the code one size larger.
    ZoomIn,
    /// Draw the code one size smaller.
    ZoomOut,
    /// Draw the code at the size of the mockup.
    ZoomReset,
    /// I pressed the mouse on the code at `at`, as `press` says.
    Press { at: CodePoint, press: Press },
    /// I moved the mouse to `to` with its button down: the selection that follows the mouse runs there.
    Drag { to: CodePoint },
    /// I let go of the mouse.
    Release,
    /// Select the whole of the code: every line of the file, or of every file, on the new side in two columns.
    SelectAll,
    /// Copy what I selected of the code.
    Copy,
}

/// What happened among the files of a change that the rest of the app may care about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeEvent {
    /// I came to the file at `path` of the row `row`: its diff is what the window shows.
    FileOpened { row: RowId, path: FilePath },
    /// I opened `change`, which was unread, so I read it up to `head`: the commit of the head that counts, or of the
    /// one head it has.
    Read { change: ChangeRef, head: String },
    /// I chose to see the files of every change as `options` says, from now on.
    OptionsChanged(ChangeOptions),
    /// I copied `text`, what I selected of the code.
    Copied { text: String },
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
    /// Who selected the change that is shown.
    selected_by: SelectedBy,
    /// What each change holds, by what names it, as far as its stream said it.
    /// It stays when the window looks elsewhere, so a change that is shown again is there at once.
    held: BTreeMap<ChangeRef, Held>,
    /// The path of the file I am at in the shown row. With none, I am at its first file.
    file: Option<FilePath>,
    diff_style: DiffStyle,
    /// The files whose lines I chose to show or not, by the name of their row and their path.
    /// Any other file is as its path says: collapsed when a tool wrote it.
    folds: BTreeMap<(RowId, FilePath), Fold>,
    /// The folders of the file tree that I collapsed, by the name of their row. Any other folder is expanded.
    collapsed: BTreeMap<RowId, BTreeSet<FolderPath>>,
    /// How many columns of its font the code has room for, once the app said so.
    code_columns: Option<u32>,
    /// What the window shows, as of the last input. An input renews the part of it that it changes.
    view: ChangeView,
    /// How many diffs were laid out: the key of the last one.
    laid_out: u64,
    /// How many jumps the code of every file was asked to make: the key of the last one.
    jumps: u64,
    /// The row and the file that the last event said I came to.
    said: Option<(RowId, FilePath)>,
    /// The head that counts as unread.
    counting: UnreadCounts,
    /// The change I opened and did not read yet: opening a change reads it once its stream says which head it
    /// is at.
    opening: Option<ChangeRef>,
    /// How I want the files shown.
    options: ChangeOptions,
    /// How many columns the code is scrolled sideways.
    sideways: u32,
}

/// How many columns of the font of the code the sign of a line and the room around the numbers take, next to
/// the digits of the numbers.
const SIGN_AND_PADDING: u32 = 4;

/// Whether the code of every file scrolls to the file I am at when it is worked out again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Jumping {
    /// I went to the file, or what was above it in the code changed: it scrolls to its head.
    ToTheFile,
    /// Nothing above what I see changed, or I scrolled there myself: the code stays where it is.
    Stays,
}

impl Default for ChangeState {
    fn default() -> Self {
        Self::new()
    }
}

impl ChangeState {
    /// A window that shows no row, and was told nothing of any.
    pub fn new() -> Self {
        Self::with_options(ChangeOptions::default())
    }

    /// A window as [`new`](Self::new) is, that shows the files of a change as `options` says.
    pub fn with_options(options: ChangeOptions) -> Self {
        Self {
            subject: Subject::Nothing,
            selected_by: SelectedBy::Itself,
            held: BTreeMap::new(),
            file: None,
            diff_style: DiffStyle::default(),
            folds: BTreeMap::new(),
            collapsed: BTreeMap::new(),
            code_columns: None,
            view: ChangeView::NoSelection,
            laid_out: 0,
            jumps: 0,
            said: None,
            counting: UnreadCounts::default(),
            opening: None,
            options,
            sideways: 0,
        }
    }

    /// How I want the files of a change shown now.
    pub fn options(&self) -> ChangeOptions {
        self.options
    }

    /// Takes in one input, and returns what happened that the rest of the app may care about.
    pub fn handle(&mut self, input: ChangeInput) -> Vec<ChangeEvent> {
        let mut events = Vec::new();
        match input {
            ChangeInput::Show { subject, by } => {
                let is_another = subject.change() != self.subject.change();
                match by {
                    SelectedBy::Me if is_another || self.selected_by == SelectedBy::Itself => {
                        self.opening = subject.change().cloned();
                        self.selected_by = by;
                    }
                    SelectedBy::Itself if is_another => {
                        self.opening = None;
                        self.selected_by = by;
                    }
                    SelectedBy::Me | SelectedBy::Itself => {}
                }
                if subject != self.subject {
                    // A row opens on its first file, at the start of its lines.
                    if subject.row() != self.subject.row() {
                        self.file = None;
                        self.sideways = 0;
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
            ChangeInput::Command(command) => events.extend(self.run(command)),
        }
        events.extend(self.read_on_opening());
        self.keep_the_lines_in_sight();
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
    fn shown(&self) -> Option<&Arc<ReadFiles>> {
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

    /// Whether the lines of `file` of the row `row` are shown: as I chose, or as its path says.
    fn fold_of(&self, row: &RowId, file: &view::FileView) -> Fold {
        let chosen = self.folds.get(&(row.clone(), file.path.clone())).copied();
        chosen.unwrap_or(Fold::of(file))
    }

    /// Whether the lines of each listed file of `read` are shown, in the row `row`.
    fn folds_in(&self, row: &RowId, read: &ReadFiles) -> Arc<[Fold]> {
        let mut folds: Vec<Fold> = (0..read.count())
            .filter_map(|position| read.file(position))
            .map(|file| Fold::of(file.view))
            .collect();
        for ((of, path), fold) in &self.folds {
            if of == row
                && let Some(position) = read.position_of(path)
            {
                folds[position] = *fold;
            }
        }
        folds.into()
    }

    /// The shown row and the file I am at in it, when the window shows the files of a change that has one.
    fn at(&self) -> Option<(RowId, FilePath)> {
        let ChangeView::Files(files) = &self.view else {
            return None;
        };
        let TreeRow::File(file) = files.tree.rows.get(files.at?)? else {
            return None;
        };
        Some((files.row.clone(), file.path.clone()))
    }

    /// Works out the whole of what the window shows: the row is another one, or what it changes was said.
    fn renew(&mut self) {
        let Some(row) = self.subject.row().cloned() else {
            self.view = ChangeView::NoSelection;
            return;
        };
        let (at, code) = self.lay_out();
        let options = self.options;
        let tree = self.shown().map(|read| self.tree_of(&row, read));
        self.view = match (&self.subject, self.held_files()) {
            (Subject::Nothing, _) => ChangeView::NoSelection,
            (Subject::Row { .. }, _) => ChangeView::NoBranch,
            (Subject::Change { .. }, None | Some(HeldFiles::NotSaid)) => ChangeView::Waiting,
            (_, Some(HeldFiles::NoPullRequest)) => ChangeView::NoPullRequest,
            (_, Some(HeldFiles::Fetching)) => ChangeView::Fetching,
            (_, Some(HeldFiles::Unavailable(why))) => ChangeView::Unavailable(*why),
            (_, Some(HeldFiles::At { files, .. })) => match files {
                Files::Unreadable => ChangeView::Unreadable,
                Files::Read(read) => ChangeView::Files(Box::new(FilesView {
                    row,
                    count: read.count(),
                    added: read.added(),
                    removed: read.removed(),
                    tree: tree.unwrap_or_else(|| read.tree(&BTreeSet::new())),
                    options,
                    at,
                    code,
                    sideways: self.sideways,
                    selection: None,
                })),
            },
        };
    }

    /// Works out what the code shows, and leaves the rest of what the window shows as it is: the diff of the file
    /// I am at is laid out another way, or every file is shown another way.
    fn renew_the_code(&mut self, jumping: Jumping) {
        let (at, mut code) = self.lay_out();
        let ChangeView::Files(files) = &mut self.view else {
            return;
        };
        if let (Jumping::Stays, Code::Whole(whole), Code::Whole(before)) =
            (jumping, &mut code, &files.code)
        {
            whole.keep_the_jump_of(before);
        }
        files.at = at;
        files.code = code;
        files.options = self.options;
        files.selection = None;
    }

    /// Where the file I am at is in the tree, and what the code shows: the diff of that file alone, laid out under a
    /// key of its own, or every file, from where each starts.
    fn lay_out(&mut self) -> (Option<usize>, Code) {
        let (Some(read), Some(row)) = (self.shown().cloned(), self.subject.row().cloned()) else {
            return (None, Code::NoFile);
        };
        let Some((position, file)) = self
            .position_in(&read)
            .and_then(|position| Some((position, read.file(position)?)))
        else {
            return (None, Code::NoFile);
        };
        self.laid_out += 1;
        let key = DiffKey(self.laid_out);
        let code = match self.options.scope {
            DiffScope::OneFile => {
                let fold = self.fold_of(&row, file.view);
                let unseen = read.unseen_in(&file.view.path);
                Code::File(Box::new(view::diff_view(
                    file,
                    unseen,
                    self.layout(),
                    fold,
                    key,
                )))
            }
            DiffScope::AllFiles => {
                self.jumps += 1;
                let folds = self.folds_in(&row, &read);
                Code::Whole(WholeDiff::new(
                    Arc::clone(&read),
                    self.layout(),
                    folds,
                    position,
                    self.jumps,
                    key,
                ))
            }
        };
        (Some(file.row), code)
    }

    /// The file tree of `read` in the row `row`, with the folders I collapsed there collapsed.
    fn tree_of(&self, row: &RowId, read: &ReadFiles) -> TreeView {
        match self.collapsed.get(row) {
            Some(collapsed) => read.tree(collapsed),
            None => read.tree(&BTreeSet::new()),
        }
    }

    /// Works out which rows of the file tree are in sight, and leaves the rest of what the window shows as it is.
    fn renew_the_tree(&mut self) {
        let (Some(read), Some(row)) = (self.shown().cloned(), self.subject.row().cloned()) else {
            return;
        };
        let tree = self.tree_of(&row, &read);
        if let ChangeView::Files(files) = &mut self.view {
            files.tree = tree;
        }
    }

    /// Expands every folder that holds the row `at` of the file tree, so that the row is in sight.
    fn reveal(&mut self, read: &ReadFiles, at: usize) {
        let Some(collapsed) = self
            .subject
            .row()
            .and_then(|row| self.collapsed.get_mut(row))
        else {
            return;
        };
        let mut expanded = false;
        for folder in read.folders_of(at) {
            expanded |= collapsed.remove(folder);
        }
        if expanded {
            self.renew_the_tree();
        }
    }

    /// Collapses the folder at `path` of the shown row, or expands it when it is collapsed.
    fn toggle_folder(&mut self, path: FolderPath) {
        let (Some(read), Some(row)) = (self.shown(), self.subject.row()) else {
            return;
        };
        if !read.has_folder(&path) {
            return;
        }
        let collapsed = self.collapsed.entry(row.clone()).or_default();
        if !collapsed.remove(&path) {
            collapsed.insert(path);
        }
        self.renew_the_tree();
    }

    /// Collapses the folder of the file I am at, or expands the collapsed folder that holds it out of sight.
    fn toggle_folder_of_file(&mut self) {
        let (Some(read), ChangeView::Files(files)) = (self.shown(), &self.view) else {
            return;
        };
        let Some(at) = files.at else {
            return;
        };
        let in_sight = files
            .tree
            .sight_of(at)
            .and_then(|sight| files.tree.in_sight(sight));
        let folder = match in_sight {
            Some((TreeRow::Folder(holder), _)) => Some(holder.path.clone()),
            Some((TreeRow::File(_), _)) | None => read.folder_of(at).cloned(),
        };
        if let Some(folder) = folder {
            self.toggle_folder(folder);
        }
    }

    /// Changes what decides the layout of a diff, and lays the diff out again when that is another layout.
    fn keeping_the_layout(&mut self, change: impl FnOnce(&mut Self)) {
        let before = self.layout();
        change(self);
        if self.layout() != before {
            self.renew_the_code(Jumping::ToTheFile);
        }
    }

    fn run(&mut self, command: ChangeCommand) -> Option<ChangeEvent> {
        match command {
            ChangeCommand::NextFile => self.step_file(1),
            ChangeCommand::PreviousFile => self.step_file(-1),
            ChangeCommand::SelectFile { path } => self.go_to(path, Jumping::ToTheFile),
            ChangeCommand::InView { path } => {
                if self.options.scope == DiffScope::AllFiles {
                    self.go_to(path, Jumping::Stays);
                }
            }
            ChangeCommand::LayOut { style } => {
                self.keeping_the_layout(|change| change.diff_style = style);
            }
            ChangeCommand::ToggleFold => {
                if let Some((_, path)) = self.at() {
                    self.toggle_fold(path);
                }
            }
            ChangeCommand::ToggleFoldOf { path } => self.toggle_fold(path),
            ChangeCommand::ToggleFolder { path } => self.toggle_folder(path),
            ChangeCommand::ToggleFolderOfFile => self.toggle_folder_of_file(),
            ChangeCommand::ToggleFileTree => {
                return self.show_the_tree(self.options.file_tree.toggled());
            }
            ChangeCommand::Tree { file_tree } => return self.show_the_tree(file_tree),
            ChangeCommand::Sideways { by } => {
                self.sideways = self.sideways.saturating_add_signed(by);
            }
            ChangeCommand::ZoomIn => return self.zoom(self.options.zoom.larger()),
            ChangeCommand::ZoomOut => return self.zoom(self.options.zoom.smaller()),
            ChangeCommand::ZoomReset => return self.zoom(CodeZoom::ACTUAL),
            ChangeCommand::ToggleScope => return self.show_files(self.options.scope.toggled()),
            ChangeCommand::Scope { scope } => return self.show_files(scope),
            ChangeCommand::Press { at, press } => self.press(at, press),
            ChangeCommand::Drag { to } => self.select(|selection| match selection.gesture() {
                Gesture::Dragging => Some(selection.to(to)),
                Gesture::Done => Some(selection),
            }),
            ChangeCommand::Release => {
                self.select(|selection| Some(selection.with(Gesture::Done)));
            }
            ChangeCommand::SelectAll => self.select_all(),
            ChangeCommand::Copy => return self.copy(),
        }
        None
    }

    /// The files that the window shows, when it shows the code of a change.
    fn showing_code(&mut self) -> Option<&mut FilesView> {
        match &mut self.view {
            ChangeView::Files(files) if !matches!(files.code, Code::NoFile) => Some(files),
            _ => None,
        }
    }

    /// Changes the selection as `change` says, when there is one.
    fn select(&mut self, change: impl FnOnce(Selection) -> Option<Selection>) {
        if let Some(files) = self.showing_code() {
            files.selection = files.selection.and_then(change);
        }
    }

    /// Selects from where I pressed the mouse, as I pressed it.
    fn press(&mut self, at: CodePoint, press: Press) {
        let layout = self.layout();
        let Some(files) = self.showing_code() else {
            return;
        };
        let at = CodePoint {
            side: at.side.in_layout(layout),
            ..at
        };
        let line = |files: &FilesView| selection::line_of(&files.code, at.row, at.side);
        let on_the_line = |columns: std::ops::Range<usize>| {
            Selection::new(
                CodePoint {
                    column: columns.start,
                    ..at
                },
                CodePoint {
                    column: columns.end,
                    ..at
                },
                Gesture::Done,
            )
        };
        files.selection = match (press, files.selection) {
            (Press::Extend, Some(selection)) => Some(selection.to(at).with(Gesture::Dragging)),
            (Press::Place | Press::Extend, _) => Some(Selection::new(at, at, Gesture::Dragging)),
            (Press::Word, _) => {
                line(files).map(|line| on_the_line(selection::word_at(&line, at.column)))
            }
            (Press::Line, _) => line(files).map(|line| on_the_line(0..line.chars().count())),
        };
    }

    /// Selects every line of the code.
    fn select_all(&mut self) {
        let side = Side::Unified.in_layout(self.layout());
        let Some(files) = self.showing_code() else {
            return;
        };
        let rows = match &files.code {
            Code::NoFile => 0,
            Code::File(diff) => diff.lines().count(),
            Code::Whole(whole) => whole.rows(),
        };
        let Some(last) = rows.checked_sub(1) else {
            return;
        };
        let point = |row, column| CodePoint { row, side, column };
        files.selection = Some(Selection::new(
            point(0, 0),
            point(last, usize::MAX),
            Gesture::Done,
        ));
    }

    /// What I selected of the code, to copy, when I selected some.
    fn copy(&self) -> Option<ChangeEvent> {
        let ChangeView::Files(files) = &self.view else {
            return None;
        };
        let selection = files.selection.filter(|selection| !selection.is_empty())?;
        Some(ChangeEvent::Copied {
            text: selection.text(&files.code),
        })
    }

    /// Shows the file tree or hides it.
    fn show_the_tree(&mut self, file_tree: FileTree) -> Option<ChangeEvent> {
        if file_tree == self.options.file_tree {
            return None;
        }
        self.options.file_tree = file_tree;
        if let ChangeView::Files(files) = &mut self.view {
            files.options = self.options;
        }
        Some(ChangeEvent::OptionsChanged(self.options))
    }

    /// Draws the code at `zoom`. The app measures the code again in columns of that size.
    fn zoom(&mut self, zoom: CodeZoom) -> Option<ChangeEvent> {
        if zoom == self.options.zoom {
            return None;
        }
        self.options.zoom = zoom;
        if let ChangeView::Files(files) = &mut self.view {
            files.options = self.options;
        }
        Some(ChangeEvent::OptionsChanged(self.options))
    }

    /// Scrolls the code back sideways as far as it has to for its longest line to end in sight, and no further:
    /// the lines are never wrapped, and the code never scrolls past the end of the longest.
    fn keep_the_lines_in_sight(&mut self) {
        self.sideways = self.sideways.min(self.furthest_sideways());
        if let ChangeView::Files(files) = &mut self.view {
            files.sideways = self.sideways;
        }
    }

    /// How far the code may scroll sideways: by as many columns as its longest line has beyond the room of the
    /// code next to its numbers. Every file is as wide as the longest line of the change, so its numbers do not
    /// jump as I scroll down.
    fn furthest_sideways(&self) -> u32 {
        let (Some(read), ChangeView::Files(files)) = (self.shown(), &self.view) else {
            return 0;
        };
        let layout = self.layout();
        let (widest, gutter) = match &files.code {
            Code::NoFile => return 0,
            Code::File(diff) => {
                let at = self.position_in(read).unwrap_or_default();
                (read.widest_in(at), diff.head.gutter)
            }
            Code::Whole(_) => (read.widest(), read.widest_gutter()),
        };
        let room = self.code_columns.unwrap_or(0);
        let side = match layout {
            Layout::Unified => room,
            Layout::Split => room / 2,
        };
        let text = side.saturating_sub(gutter.columns(layout) + SIGN_AND_PADDING);
        u32::try_from(widest)
            .unwrap_or(u32::MAX)
            .saturating_sub(text)
    }

    /// Shows the files as `scope` says, from the file I am at.
    fn show_files(&mut self, scope: DiffScope) -> Option<ChangeEvent> {
        if scope == self.options.scope {
            return None;
        }
        self.options.scope = scope;
        self.renew_the_code(Jumping::ToTheFile);
        Some(ChangeEvent::OptionsChanged(self.options))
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
        let Some(file) = read.file(next).filter(|_| next != at) else {
            return;
        };
        let path = file.view.path.clone();
        self.go_to(path, Jumping::ToTheFile);
    }

    /// Goes to the file at `path` of the shown row, when it has one and I am elsewhere.
    /// The diff of that file alone is laid out; among every file, only where I am changes.
    fn go_to(&mut self, path: FilePath, jumping: Jumping) {
        let Some(read) = self.shown().cloned() else {
            return;
        };
        let listed = read.position_of(&path);
        if listed.is_none() || listed == self.position_in(&read) {
            return;
        }
        self.file = Some(path);
        let Some((position, file)) =
            listed.and_then(|position| Some((position, read.file(position)?)))
        else {
            return;
        };
        self.reveal(&read, file.row);
        let jumps = self.jumps + 1;
        let ChangeView::Files(files) = &mut self.view else {
            return;
        };
        let Code::Whole(whole) = &mut files.code else {
            // Another file alone shows from the start of its lines.
            self.sideways = 0;
            self.renew_the_code(jumping);
            return;
        };
        whole.set_at(position);
        files.at = Some(file.row);
        if jumping == Jumping::ToTheFile {
            whole.jump_to_at(jumps);
            self.jumps = jumps;
        }
    }

    /// Shows the lines of the file at `path` of the shown row, or hides them when they are shown.
    /// Among every file, the code scrolls to the head of the file I am at, whose lines may be the ones above what I
    /// see; a file further down moves nothing that I see.
    fn toggle_fold(&mut self, path: FilePath) {
        let (Some(read), Some(row)) = (self.shown().cloned(), self.subject.row().cloned()) else {
            return;
        };
        let Some(position) = read.position_of(&path) else {
            return;
        };
        let Some(file) = read.file(position) else {
            return;
        };
        let fold = self.fold_of(&row, file.view).toggled();
        self.folds.insert((row, path), fold);
        let at = self.position_in(&read) == Some(position);
        match (at, self.options.scope) {
            (true, _) => self.renew_the_code(Jumping::ToTheFile),
            (false, DiffScope::AllFiles) => self.renew_the_code(Jumping::Stays),
            // The code shows another file alone: this one shows as I left it when I go to it.
            (false, DiffScope::OneFile) => {}
        }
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
