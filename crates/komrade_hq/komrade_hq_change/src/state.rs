//! The state of the changes of one window: what each change holds, which row is shown, and the file I am at.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use komrade_control_api::{Revision, RunId, StreamMessage};
use komrade_hq_prose::WebPage;
use komrade_hq_shell::{
    Attention, ChangeRef, FilePath, Focus, Offer, Page, Refusal, RowId, SelectedBy, Sends, SentBy,
    ShownWorktree, StepId, Toast, ToastSubject, ToastTone, UnreadCounts, WorkspaceLayout, Zoom,
    command_for, offered,
};
use komrade_kernel::{Repository, RepositoryCode};
use komrade_review_api::{
    ChangeContent, ChangeFiles, ChangeSummary, ContentChange, FetchFailure, FileAtHead, Heads,
    HeadsNow, ReadFileError, ReadState, StampKind, Threads, Timestamp, WrittenText,
};
use komrade_review_diff::{FilePatch, Layout};

use crate::all_files::{AllFiles, At, Place};
use crate::answers::AnswerCommand;
use crate::commands::{self, COMMANDS, STAMPS};
use crate::drafting::{Does, Heard, NotWritten, Spot, Write, Wrote, path_of};
use crate::files::{DiffStyle, Files, Listings, ReadFiles};
use crate::finding::{FoundFiles, Words};
use crate::finishing::FinishingCommand;
use crate::list::{Agents, ListAt, ListCommand, StampsView, Toward};
use crate::marking::{ChangeMark, Marking, NotMarked};
use crate::options::{ChangeOptions, DiffScope, FileTree, OpensOn, OverviewLayout};
use crate::overview::{Overview, OverviewCommand, OverviewEvent, OverviewView};
use crate::ring::{Opens, RingInput};
use crate::selection::{self, CodePoint, Gesture, Press, Selection, Side, outlasts_the_opening};
use crate::side::{
    ChangedView, FilesMessage, FolderOwner, Folds, Listing, Showing, Side as Beside, SideView,
};
use crate::since::{Marks, Narrowing, Shows};
use crate::stamping::{self, KeysAre, MovedBy, RingAbout, ShownChange, Stamping, There};
use crate::stamps::{self, NoPlace, StampView};
use crate::tree::{FolderPath, FolderView, TreeRow, TreeView};
use crate::undoing::{ForHistory, MarkWas, Operation, Refusals, StepNews};
use crate::view::{
    self, About, ChangeHead, ChangePart, ChangeView, ClickedLine, Code, DiffKey, Extent, FilesView,
    Fold, Missing, NoFiles,
};
use crate::words;

mod answers;
mod new_files;
mod reviewing;

use reviewing::{Newer, OtherCode};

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
    /// A row that names a change, or a workspace of several repositories, which names one for each. Whether a change has
    /// a pull request is what its stream says.
    Changes {
        row: RowId,
        changes: Vec<ChangeRef>,
        /// The one to go to. With none, a repository that names no change is selected: I stay at the change I am at, or
        /// start at the first.
        at: Option<ChangeRef>,
    },
}

impl Subject {
    /// The row `row`, which names `change` alone.
    pub fn one(row: RowId, change: ChangeRef) -> Self {
        Self::Changes {
            row,
            changes: vec![change.clone()],
            at: Some(change),
        }
    }

    /// The row, when there is one.
    pub fn row(&self) -> Option<&RowId> {
        match self {
            Self::Nothing => None,
            Self::Row { row } | Self::Changes { row, .. } => Some(row),
        }
    }

    /// The changes that the row names.
    pub fn changes(&self) -> &[ChangeRef] {
        match self {
            Self::Nothing | Self::Row { .. } => &[],
            Self::Changes { changes, .. } => changes,
        }
    }

    /// The change to go to, when the row names one.
    pub fn at(&self) -> Option<&ChangeRef> {
        match self {
            Self::Nothing | Self::Row { .. } => None,
            Self::Changes { at, .. } => at.as_ref(),
        }
    }
}

/// What reaches the state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeInput {
    /// Show what `subject` changes. Showing a change that I selected opens it, which reads it. One that the
    /// selection came to by itself is only shown.
    /// The same changes at another one of them go to the first file of that one, unless I am in it already.
    /// While the row stays, the code stays where it is too, whatever changes join it or leave it.
    Show { subject: Subject, by: SelectedBy },
    /// The window came to the front, or left it. Only a window in front reads a change: what I would have read in one
    /// that is not is read when it comes back, if I am at it or see the whole of it then.
    Window(Attention),
    /// The tab of Changes of the workspace that `row` names came to the front, or another one of it did. Only a change
    /// whose tab is in front is read: going to that tab myself opens the change I am at, and when what was in front of
    /// it goes by itself nothing is read until I go there. An app that never says it has Changes always in sight.
    Tab {
        row: RowId,
        tab: Attention,
        by: SelectedBy,
    },
    /// These repositories of the shown row have a code. Review says it with the rows of the inbox, and not on the stream
    /// of a change.
    Coded(BTreeMap<Repository, RepositoryCode>),
    /// Which changes of the row that is shown next are known to have no pull request, so no overview to open on.
    WithoutPullRequest(Vec<ChangeRef>),
    /// The stream of `change` brought a message. A message is far larger than any other input, so it is kept
    /// apart.
    Content {
        change: ChangeRef,
        message: Box<ChangeMessage>,
    },
    /// These are the worktrees of `row`. The [`Show`](Self::Show) of that row follows. A row without any has only what
    /// changed at the side.
    Worktrees {
        row: RowId,
        /// With a folder for each repository, those are at the top of what is listed there, also when there is one.
        layout: WorkspaceLayout,
        worktrees: Vec<ShownWorktree>,
    },
    /// The stream of the files of the worktree at `worktree` brought a message.
    Files {
        worktree: String,
        message: Box<FilesMessage>,
    },
    /// The stream of the files of the worktree at `worktree` did not open.
    FilesRefused { worktree: String, refusal: Refusal },
    /// What came of [`ChangeEvent::MarkAsked`]. The mark itself comes on the stream of its change.
    Marked(Result<MarkWas, NotMarked>),
    /// What came of [`ChangeEvent::WholeFileAsked`]: what `head` has at `path`, or why nobody says it.
    FileRead {
        change: ChangeRef,
        head: String,
        path: FilePath,
        read: Result<FileAtHead, NotRead>,
    },
    /// These can be sent what I write on the code of a row.
    Agents(Agents),
    /// I pressed the button of a toast about this, which goes to what it says.
    ShowWhatIsSaid(ToastSubject),
    /// I took the toast about this away.
    Dismissed(ToastSubject),
    /// What came of [`ChangeEvent::WriteAsked`].
    Written(Result<Wrote, NotWritten>),
    /// Take back this step, or set it again. What comes of it is told as [`StepNews::Came`].
    Sets(Box<Sends<Operation>>),
    /// Take back this step, which review did not answer yet. What comes of it is told the same way, unless the step
    /// changed nothing.
    TakeBack(StepId),
    /// These changes left the inbox. Until that is said, one that review does not know may only be new to its daemon.
    Gone(Vec<ChangeRef>),
    /// I cannot go to this change, as the inbox does not list it.
    NotListed(ChangeRef),
    /// The code is no longer in front: something is over it, or the keys went elsewhere. A ring over it closes.
    CodeLeft,
    /// The code has room for `columns` columns of its font.
    CodeResized { columns: u32 },
    /// This head counts as unread from now on: the streams of the changes are followed with it.
    Counted(UnreadCounts),
    /// The stream of this change ended, or did not open. Until it says something again, nobody knows how the change stands.
    StreamEnded { change: ChangeRef },
    /// I look for a file by these words, or no longer by any. All that comes of it is in [`ChangeState::found`]: what else
    /// the window shows stays as it is until I choose a file.
    LooksFor(Option<String>),
    /// Something I did, by a key or a click.
    Command(ChangeCommand),
}

/// Why no file was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotRead {
    /// Review says why.
    Refused(ReadFileError),
    /// Review gave no answer.
    NotAnswered { reason: String },
}

/// Something I did among the files of a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeCommand {
    /// Go to the file at `path`.
    SelectFile { path: FilePath },
    /// Select the file at `path` at the side, which did not change, in the tree of every file, and show that when it is
    /// not. It opens nothing.
    SelectUnchanged { path: FilePath },
    /// List every file at the side, or only the ones that changed.
    List { listing: Listing },
    /// List only the files that changed, and every file when only those are listed. It shows the files at the side.
    ToggleListing,
    /// Lay the diff out in `style`.
    LayOut { style: DiffStyle },
    /// Lay the diff out in two columns when it is in one, and in one when it is in two.
    ToggleLayout,
    /// Show the lines of the file I am at, or leave its header alone when they are shown.
    ToggleFold,
    /// Show the lines of the file at `path`, or leave its header alone when they are shown.
    ToggleFoldOf { path: FilePath },
    /// Show the whole of the file I am at, or its diff when the whole of it is shown.
    ToggleWhole,
    /// The same for the file that the header of a hunk at `row` of the code is of, which I clicked.
    ToggleWholeAt { row: usize },
    /// Collapse the folder at `path` in the file tree, or expand it when it is collapsed.
    ToggleFolder { path: FolderPath },
    /// Collapse the folder of the file I am at in the file tree, or expand the collapsed folder that holds it.
    ToggleFolderOfFile,
    /// Hide the files at the side when they are shown, and show them when they are hidden.
    ToggleFileTree,
    /// Show every file when the code shows one, and one when it shows every file.
    ToggleScope,
    /// I scrolled the code while it would go to the first new file by itself.
    Scrolled,
    /// List the files that are new since my last look, or every one.
    Show { shows: Shows },
    /// List every file when only the new ones are listed, and only those when every one is.
    ToggleNew,
    /// I have seen the change I am at.
    MarkSeen,
    /// I viewed the file I am at, or take that back.
    ToggleViewed,
    /// The same for the file at `path`.
    ToggleViewedOf { path: FilePath },
    /// The file at `path` is the one in view, as I scrolled through every file: I am at it.
    InView { path: FilePath },
    /// The change `change`, which has no files to show, is what is in view, as I scrolled through every file.
    ChangeInView { change: ChangeRef },
    /// Among every file, the whole of what each of `changes` does is in sight at once, and of no other change.
    /// In a workspace that I selected that opens it, as coming to it does.
    WholeInSight { changes: Vec<ChangeRef> },
    /// Scroll the code `by` columns of its font to the right, or to the left when it is less than nothing.
    Sideways { by: i32 },
    /// Draw the code one size larger.
    ZoomIn,
    /// Draw the code one size smaller.
    ZoomOut,
    /// Draw the code at the size of the mockup.
    ZoomReset,
    /// Draw the code one size larger, and after the largest one at the smallest.
    ZoomRound,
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
    /// End what I selected of the code, and the mark on a line.
    EndSelection,
    /// I saw that the field for my words closed by itself, and type no more of them.
    SeeTheFieldClosed,
    /// Set this stamp on what I selected, or on the marked line.
    Stamp { kind: StampKind },
    /// Take off the stamp or the words that are there. One that was sent is resolved.
    TakeOff,
    /// Write words of my own there, next to its stamp or without one.
    WriteWords,
    /// The field for them has `words` now.
    WordsTyped { words: WrittenText },
    /// Keep what is in the field. Without any words, the ones that were there go.
    KeepWords,
    /// Leave the field, and the words as they were.
    LeaveWords,
    /// Select what the stamp `number` of `change` is on, which I clicked.
    ChooseStamp { change: ChangeRef, number: u32 },
    /// Something in the list of the stamps.
    InTheList(ListCommand),
    /// Send what was not sent of every change of the row.
    Send,
    /// Something in the strip that finishes a review.
    Finishing(FinishingCommand),
    /// Say words of my own there.
    Speak,
    /// I pressed the right button on `on`: the ring of the stamps opens.
    OpenRing { on: RingOn, opens: Opens },
    /// Something happens to the ring while it is there.
    Ring(RingInput),
    /// Something with what was said under a stamp.
    Answer(AnswerCommand),
    /// Open the overview of the change I am at, or go back to the code when it is open.
    ToggleOverview,
    /// Go back from the overview: to the one that I came from through its stack, and without one to the code.
    LeaveTheOverview,
    /// Open the overview at the stack of the change. Without a stack it does nothing.
    GoToTheStack,
    /// Something in the overview.
    InTheOverview(OverviewCommand),
    /// Open the overview over the code from now on, or in the place of it.
    LayOutTheOverview { layout: OverviewLayout },
    /// Open the changes that I come to on `opens_on`, from now on. The one I am at stays as it is.
    OpenChangesOn { opens_on: OpensOn },
}

/// Why no ring opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoRing {
    /// The code shows the start of the stamp alone, or that is gone by now.
    NotAllThere,
    /// A stamp there would not change, or there is no code.
    NothingToChange,
}

/// What the right button was pressed on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RingOn {
    Code(CodePoint),
    /// The letter or the word of the stamp `number` of `change`.
    Stamp {
        change: ChangeRef,
        number: u32,
    },
    /// The row of `thread` of `change` in the list.
    Row {
        change: ChangeRef,
        thread: u32,
    },
}

impl ChangeInput {
    /// Whose doing it is.
    fn by(&self) -> SelectedBy {
        match self {
            Self::Show { by, .. } | Self::Tab { by, .. } => *by,
            Self::Command(_)
            | Self::ShowWhatIsSaid(_)
            | Self::Dismissed(_)
            | Self::Sets(_)
            | Self::TakeBack(_) => SelectedBy::Me,
            Self::Window(_)
            | Self::Coded(_)
            | Self::WithoutPullRequest(_)
            | Self::Content { .. }
            | Self::Worktrees { .. }
            | Self::Files { .. }
            | Self::FilesRefused { .. }
            | Self::Marked(_)
            | Self::FileRead { .. }
            | Self::Agents(_)
            | Self::Written(_)
            | Self::Gone(_)
            | Self::NotListed(_)
            | Self::CodeLeft
            | Self::CodeResized { .. }
            | Self::Counted(_)
            | Self::StreamEnded { .. }
            | Self::LooksFor(_) => SelectedBy::Itself,
        }
    }

    /// Whether I did something that nobody does who types on without looking.
    fn says_that_i_look(&self) -> bool {
        match self {
            Self::Command(command) => command.says_that_i_look(),
            Self::Dismissed(about) => *about == stamping::about_the_field(),
            other => other.by() == SelectedBy::Me,
        }
    }
}

impl ChangeCommand {
    /// Whether I type with it, in a field.
    pub fn is_typing(&self) -> bool {
        match self {
            Self::WordsTyped { .. } => true,
            Self::Finishing(command) => command.is_typing(),
            Self::SelectFile { .. }
            | Self::SelectUnchanged { .. }
            | Self::List { .. }
            | Self::ToggleListing
            | Self::LayOut { .. }
            | Self::ToggleLayout
            | Self::ToggleFold
            | Self::ToggleFoldOf { .. }
            | Self::ToggleWhole
            | Self::ToggleWholeAt { .. }
            | Self::ToggleFolder { .. }
            | Self::ToggleFolderOfFile
            | Self::ToggleFileTree
            | Self::ToggleScope
            | Self::Scrolled
            | Self::Show { .. }
            | Self::ToggleNew
            | Self::MarkSeen
            | Self::ToggleViewed
            | Self::ToggleViewedOf { .. }
            | Self::InView { .. }
            | Self::ChangeInView { .. }
            | Self::WholeInSight { .. }
            | Self::Sideways { .. }
            | Self::ZoomIn
            | Self::ZoomOut
            | Self::ZoomReset
            | Self::ZoomRound
            | Self::Press { .. }
            | Self::Drag { .. }
            | Self::Release
            | Self::SelectAll
            | Self::Copy
            | Self::EndSelection
            | Self::SeeTheFieldClosed
            | Self::Stamp { .. }
            | Self::TakeOff
            | Self::WriteWords
            | Self::KeepWords
            | Self::LeaveWords
            | Self::ChooseStamp { .. }
            | Self::InTheList(_)
            | Self::Send
            | Self::Speak
            | Self::OpenRing { .. }
            | Self::Ring(_)
            | Self::Answer(_)
            | Self::ToggleOverview
            | Self::LeaveTheOverview
            | Self::GoToTheStack
            | Self::InTheOverview(_)
            | Self::LayOutTheOverview { .. }
            | Self::OpenChangesOn { .. } => false,
        }
    }

    /// Who sends it.
    pub fn sent_by(&self) -> SentBy {
        match self {
            Self::InView { .. } | Self::ChangeInView { .. } | Self::WholeInSight { .. } => {
                SentBy::TheView
            }
            Self::SelectFile { .. }
            | Self::SelectUnchanged { .. }
            | Self::List { .. }
            | Self::ToggleListing
            | Self::LayOut { .. }
            | Self::ToggleLayout
            | Self::ToggleFold
            | Self::ToggleFoldOf { .. }
            | Self::ToggleWhole
            | Self::ToggleWholeAt { .. }
            | Self::ToggleFolder { .. }
            | Self::ToggleFolderOfFile
            | Self::ToggleFileTree
            | Self::ToggleScope
            | Self::Scrolled
            | Self::Show { .. }
            | Self::ToggleNew
            | Self::MarkSeen
            | Self::ToggleViewed
            | Self::ToggleViewedOf { .. }
            | Self::Sideways { .. }
            | Self::ZoomIn
            | Self::ZoomOut
            | Self::ZoomReset
            | Self::ZoomRound
            | Self::Press { .. }
            | Self::Drag { .. }
            | Self::Release
            | Self::SelectAll
            | Self::Copy
            | Self::EndSelection
            | Self::SeeTheFieldClosed
            | Self::Stamp { .. }
            | Self::TakeOff
            | Self::WriteWords
            | Self::WordsTyped { .. }
            | Self::KeepWords
            | Self::LeaveWords
            | Self::ChooseStamp { .. }
            | Self::InTheList(_)
            | Self::Send
            | Self::Finishing(_)
            | Self::Speak
            | Self::OpenRing { .. }
            | Self::Ring(_)
            | Self::Answer(_)
            | Self::ToggleOverview
            | Self::LeaveTheOverview
            | Self::GoToTheStack
            | Self::InTheOverview(_)
            | Self::LayOutTheOverview { .. }
            | Self::OpenChangesOn { .. } => SentBy::Me,
        }
    }

    /// Whether I did something among the files with it, so that they stay as they are from then on.
    fn is_mine_among_the_files(&self) -> bool {
        // The overview covers the files.
        let is_about_the_overview = matches!(
            self,
            Self::ToggleOverview
                | Self::LeaveTheOverview
                | Self::GoToTheStack
                | Self::InTheOverview(_)
                | Self::LayOutTheOverview { .. }
                | Self::OpenChangesOn { .. }
        );
        self.sent_by() == SentBy::Me && !is_about_the_overview
    }

    fn says_that_i_look(&self) -> bool {
        match self {
            // The window says these as it scrolls.
            Self::InView { .. }
            | Self::ChangeInView { .. }
            | Self::WholeInSight { .. }
            | Self::Sideways { .. }
            | Self::Scrolled
            // These have a key with `⌘`, as I press in a field too.
            | Self::ZoomIn
            | Self::ZoomOut
            | Self::ZoomReset
            | Self::SelectAll
            | Self::Copy
            | Self::WordsTyped { .. }
            | Self::InTheList(ListCommand::Nothing) => false,
            Self::Finishing(command) => command.says_that_i_look(),
            Self::SelectFile { .. }
            | Self::SelectUnchanged { .. }
            | Self::List { .. }
            | Self::ToggleListing
            | Self::LayOut { .. }
            | Self::ToggleLayout
            | Self::ToggleFold
            | Self::ToggleFoldOf { .. }
            | Self::ToggleWhole
            | Self::ToggleWholeAt { .. }
            | Self::ToggleFolder { .. }
            | Self::ToggleFolderOfFile
            | Self::ToggleFileTree
            | Self::ToggleScope
            | Self::Show { .. }
            | Self::ToggleNew
            | Self::MarkSeen
            | Self::ToggleViewed
            | Self::ToggleViewedOf { .. }
            | Self::ZoomRound
            | Self::Press { .. }
            | Self::Drag { .. }
            | Self::Release
            | Self::EndSelection
            | Self::SeeTheFieldClosed
            | Self::Stamp { .. }
            | Self::TakeOff
            | Self::WriteWords
            | Self::KeepWords
            | Self::LeaveWords
            | Self::ChooseStamp { .. }
            | Self::InTheList(_)
            | Self::Speak
            | Self::OpenRing { .. }
            | Self::Ring(_)
            | Self::Answer(_)
            | Self::ToggleOverview
            | Self::LeaveTheOverview
            | Self::GoToTheStack
            | Self::InTheOverview(_)
            | Self::LayOutTheOverview { .. }
            | Self::OpenChangesOn { .. }
            | Self::Send => true,
        }
    }
}

/// What happened among the files of a change that the rest of the app may care about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeEvent {
    /// I came to the file at `path` of the row `row`: its diff is what the window shows.
    FileOpened { row: RowId, path: FilePath },
    /// I chose a file at the side of the window: its diff is to be in front.
    FileChosen,
    /// I came to the files of `change`, another one of the shown row, by scrolling or by choosing a file.
    CameTo { change: ChangeRef },
    /// I opened `change`, which was unread, so I read it up to `head`: the commit of the head that counts, or of the
    /// one head it has.
    Read { change: ChangeRef, head: String },
    /// Every file of `worktrees` is listed at the side now or looked through for a name, and of no other worktree. With
    /// none, only what changed is listed, or the side is hidden.
    LooksAtFilesOf { worktrees: Vec<String> },
    /// I chose to see the files of every change as `options` says, from now on.
    OptionsChanged(ChangeOptions),
    /// I asked for the whole of the file at `path` of `change`, as its `head` has it. The answer is
    /// [`ChangeInput::FileRead`].
    WholeFileAsked {
        change: ChangeRef,
        head: String,
        path: FilePath,
    },
    /// The window says this for a while.
    Say(Toast),
    /// The window need not say any more what it says about this.
    Unsay(ToastSubject),
    /// I copied `text`, what I selected of the code.
    Copied { text: String },
    /// What became of the steps that I can take back.
    Step(StepNews),
    /// Review is to set or take back this mark. The answer is [`ChangeInput::Marked`].
    MarkAsked(ChangeMark),
    /// Review is to do `write`. The answer is [`ChangeInput::Written`], and nothing else is asked before it is there.
    WriteAsked(Write),
    /// I want to see `change`, wherever its row is. I may be at it already.
    GoesToChange { change: ChangeRef },
    /// The list of the stamps is open, and has the keys.
    ListOpened,
    /// The field for my own words is there, and has the keys.
    FieldOpened,
    /// It is gone.
    FieldLeft,
    /// The overview is open, and has the keys.
    OverviewOpened,
    /// The strip that finishes a review is open, and has the keys.
    ReviewOpened,
    /// I want this page in the browser.
    PageOpened { page: WebPage },
    /// Review is to ask its forges again.
    ForgeAsked,
}

/// What is in front of Changes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum InChanges {
    #[default]
    TheCode,
    TheOverview {
        /// The changes from whose overviews I came to this one, the last one at the end.
        came_from: Vec<ChangeRef>,
    },
}

impl InChanges {
    /// The overview, to which I came from no other one.
    fn the_overview() -> Self {
        Self::TheOverview {
            came_from: Vec::new(),
        }
    }

    fn covers_the_code(&self) -> bool {
        match self {
            Self::TheCode => false,
            Self::TheOverview { .. } => true,
        }
    }
}

/// On my way to the overview of another change of the stack.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Going {
    to: ChangeRef,
    /// The one to come back to. There is none on the way back.
    from: Option<ChangeRef>,
}

/// What the state holds of one change: which state of it review said, and its files as they were read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Held {
    /// The run and the revision of what is held, once the stream of the change brought a snapshot.
    said: Option<(RunId, Revision)>,
    /// Whether that is how the change stands now.
    is: HeldIs,
    /// Its pull request, or the branch it is compared with.
    summary: ChangeSummary,
    files: HeldFiles,
    /// What the stream said of its files and of what I wrote, while its code stayed as I was reviewing it.
    newer: Option<Newer>,
    /// Its heads, and how I stand with it for the head that counts, as its stream last said them.
    heads: HeadsNow,
    overview: Overview,
}

/// How old what is held of a change is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum HeldIs {
    /// From a stream that ended, if anything is held at all: I left the change, the daemon went away, or the other head
    /// counts now. What happened to the change since is not in it.
    #[default]
    FromBefore,
    /// Said by the stream that is open.
    Current,
}

/// How the files of a change stand, with the ones that are there read once.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum HeldFiles {
    /// Review said nothing of them yet.
    #[default]
    NotSaid,
    NoPullRequest,
    NoBase,
    Fetching,
    TooLarge,
    Unavailable(FetchFailure),
    /// The files at one head, compared with one commit.
    At {
        head: String,
        base: String,
        /// When that head was fetched from the checkout of the change, when it is the one of that.
        fetched_at: Option<Timestamp>,
        files: Files,
    },
}

/// How a file stands that I asked for the whole of.
#[derive(Debug, Clone, PartialEq, Eq)]
enum WholeFile {
    /// Its text is on its way.
    Asked(Asking),
    /// The change of the file, with every line around it. A file with a higher `opened` was opened later.
    Open { patch: Arc<FilePatch>, opened: u64 },
    /// It is whole, and its lines were let go of: they are read again when its change is shown.
    LetGo,
    /// The same, and nobody answered when they were read again. They are once the stream of its change begins anew.
    NotAnswered,
}

/// Why the text of a file was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asking {
    /// I opened it, by a click on the header above the line `clicked` or by the key.
    ToOpen { clicked: Option<ClickedLine> },
    /// It was whole, and its change is shown again.
    Again,
}

/// How many files of changes that are not shown keep the lines that I opened.
const WHOLE_FILES_KEPT: usize = 16;

impl Held {
    /// Takes in a message of the stream of the change. A change that is not later than what is held is left out,
    /// and so is one that comes before any snapshot. What it says of what I wrote goes to `heard`, and `other` says what
    /// becomes of other code than is held.
    fn take(&mut self, message: ChangeMessage, heard: &mut Heard, other: OtherCode) -> Took {
        match message {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                self.said = Some((snapshot.run, snapshot.revision));
                self.is = HeldIs::Current;
                self.summary = snapshot.state.summary;
                self.overview.begin(snapshot.state.content, &self.summary);
                self.heads = HeadsNow {
                    heads: snapshot.state.heads,
                    state: snapshot.state.state,
                    last_verdict: snapshot.state.last_verdict,
                };
                let took = self.take_or_hold(snapshot.state.files, other, heard);
                self.hear_or_hold(snapshot.state.threads, heard);
                took
            }
            StreamMessage::Change(change) => {
                let Some((_, revision)) = &mut self.said else {
                    return Took::NothingOfItsFiles;
                };
                if change.revision <= *revision {
                    return Took::NothingOfItsFiles;
                }
                *revision = change.revision;
                match change.change {
                    ContentChange::FilesChanged(files) => self.take_or_hold(files, other, heard),
                    ContentChange::FilesMarked(marked) => {
                        if let Some(newer) = &mut self.newer {
                            newer.is_marked(&marked);
                        }
                        self.take_marks(
                            (&marked.head, &marked.base),
                            marked.fetched_at,
                            Marks::of(marked.marks),
                        )
                    }
                    ContentChange::PullRequestChanged(summary) => {
                        self.summary = *summary;
                        Took::NothingOfItsFiles
                    }
                    ContentChange::ContentChanged(now) => {
                        self.overview.take(*now, &self.summary);
                        Took::NothingOfItsFiles
                    }
                    ContentChange::HeadsChanged(heads) => {
                        self.heads = heads;
                        Took::NothingOfItsFiles
                    }
                    ContentChange::ThreadsChanged { threads } => {
                        self.hear_or_hold(threads, heard);
                        Took::NothingOfItsFiles
                    }
                    // No row names the change any more. Should one name it again, its stream says each part
                    // of it again, so nothing is held of it until then.
                    ContentChange::Left => {
                        self.summary = ChangeSummary::default();
                        self.heads = HeadsNow::default();
                        self.overview = Overview::default();
                        self.newer = None;
                        heard.hear(Threads::default());
                        match std::mem::take(&mut self.files) {
                            HeldFiles::NotSaid => Took::NothingOfItsFiles,
                            _ => Took::OtherFiles,
                        }
                    }
                }
            }
        }
    }

    /// Takes in how the files stand. The files of a head that is held already are not read again:
    /// a head and the commit it is compared with have one diff.
    fn take_files(&mut self, files: ChangeFiles) -> Took {
        let next = match files {
            ChangeFiles::NoPullRequest => HeldFiles::NoPullRequest,
            ChangeFiles::NoBase { .. } => HeldFiles::NoBase,
            // Its head moved: the files at the one before it stay until the new ones are there.
            ChangeFiles::Fetching { .. } if matches!(self.files, HeldFiles::At { .. }) => {
                return Took::NothingOfItsFiles;
            }
            ChangeFiles::Fetching { .. } => HeldFiles::Fetching,
            ChangeFiles::TooLarge { .. } => HeldFiles::TooLarge,
            ChangeFiles::Unavailable { reason, .. } => HeldFiles::Unavailable(reason),
            ChangeFiles::Ready(at) => {
                let marks = Marks::of(at.marks);
                if let HeldFiles::At { head, base, .. } = &self.files
                    && (head, base) == (&at.head, &at.base)
                {
                    return self.take_marks((&at.head, &at.base), at.fetched_at, marks);
                }
                HeldFiles::At {
                    files: Files::read(&at.files, marks),
                    head: at.head,
                    base: at.base,
                    fetched_at: at.fetched_at,
                }
            }
        };
        if next == self.files {
            return Took::NothingOfItsFiles;
        }
        self.files = next;
        Took::OtherFiles
    }

    /// Takes in when the files of `of`, a head and what it is compared with, were fetched, and how I stand with them. Those
    /// of another one are not of the files that are held.
    fn take_marks(
        &mut self,
        of: (&String, &String),
        fetched_at: Option<Timestamp>,
        marks: Marks,
    ) -> Took {
        let HeldFiles::At {
            head,
            base,
            fetched_at: at,
            files,
        } = &mut self.files
        else {
            return Took::NothingOfItsFiles;
        };
        if (&*head, &*base) != of {
            return Took::NothingOfItsFiles;
        }
        *at = fetched_at;
        let Files::Read(files) = files else {
            return Took::NothingOfItsFiles;
        };
        if *files.marks() == marks {
            return Took::NothingOfItsFiles;
        }
        **files = files.marked(marks);
        Took::Marks
    }

    /// The head that its files are of.
    fn head(&self) -> Option<&str> {
        match &self.files {
            HeldFiles::At { head, .. } => Some(head),
            HeldFiles::NotSaid
            | HeldFiles::NoPullRequest
            | HeldFiles::NoBase
            | HeldFiles::Fetching
            | HeldFiles::TooLarge
            | HeldFiles::Unavailable(_) => None,
        }
    }

    /// When that head was fetched from the checkout of the change, when it is the one of that.
    fn fetched_at(&self) -> Option<Timestamp> {
        match &self.files {
            HeldFiles::At { fetched_at, .. } => *fetched_at,
            HeldFiles::NotSaid
            | HeldFiles::NoPullRequest
            | HeldFiles::NoBase
            | HeldFiles::Fetching
            | HeldFiles::TooLarge
            | HeldFiles::Unavailable(_) => None,
        }
    }

    /// Whether its files are still to come.
    fn is_to_be_said(&self) -> bool {
        match &self.files {
            HeldFiles::NotSaid | HeldFiles::Fetching => true,
            HeldFiles::NoPullRequest
            | HeldFiles::NoBase
            | HeldFiles::TooLarge
            | HeldFiles::Unavailable(_)
            | HeldFiles::At { .. } => false,
        }
    }

    /// Its files at `paths` have something of mine that was not sent. Whether that lists other ones among the new ones.
    fn has_unsent(&mut self, paths: &BTreeSet<FilePath>) -> bool {
        let HeldFiles::At {
            files: Files::Read(files),
            ..
        } = &mut self.files
        else {
            return false;
        };
        let Some(another) = files.with_unsent(paths) else {
            return false;
        };
        **files = another;
        true
    }

    /// What was read of its files, or why there are none to show.
    fn listings(&self) -> Result<&Listings, Missing> {
        match &self.files {
            HeldFiles::NotSaid => Err(Missing::NotSaid),
            HeldFiles::NoPullRequest => Err(Missing::NoPullRequest),
            HeldFiles::NoBase => Err(Missing::NoBase),
            HeldFiles::Fetching => Err(Missing::Fetching),
            HeldFiles::TooLarge => Err(Missing::TooLarge),
            HeldFiles::Unavailable(why) => Err(Missing::Unavailable(*why)),
            HeldFiles::At { files, .. } => match files {
                Files::Read(read) => Ok(read),
                Files::Unreadable => Err(Missing::Unreadable),
            },
        }
    }
}

/// What a message of the stream of a change says that is new about its files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Took {
    NothingOfItsFiles,
    /// They are the same, and I stand with them in another way.
    Marks,
    OtherFiles,
}

/// What one window holds of the changes of its rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeState {
    subject: Subject,
    /// Who selected the shown row.
    selected_by: SelectedBy,
    /// Who went last to the change of it to go to: when that one left, the selection came to another by itself.
    went_by: SelectedBy,
    /// What each change holds, by what names it, as far as its stream said it.
    /// It stays when the window looks elsewhere, so a change that is shown again is there at once. One that left the inbox
    /// goes, once the shown row does not name it.
    held: BTreeMap<ChangeRef, Held>,
    /// The change I am at, one of those that the shown row names.
    on: Option<ChangeRef>,
    /// What was read of the changes of the shown row, as one. None while there is nothing to show.
    shown: Option<Arc<ReadFiles>>,
    /// The same with every file of them, also while only the new ones are listed.
    all: Option<Arc<ReadFiles>>,
    /// Whether the new files alone are listed.
    narrowing: Narrowing,
    marking: Marking,
    refusals: Refusals,
    /// The changes that left, as the inbox or their own stream says, until I go to them or their stream says something of
    /// them while I look. One that is back elsewhere stays among them until then. Nothing is held of one that is not shown,
    /// and an undo on it is refused for good.
    gone: BTreeSet<ChangeRef>,
    /// The path of the file I went to, in the repository of the change I am at. With none, I am at the first one of it.
    file: Option<FilePath>,
    diff_style: DiffStyle,
    /// The code of each repository that has one, as far as the shown row says it.
    codes: BTreeMap<Repository, RepositoryCode>,
    /// The files whose lines I chose to show or not, by their change and their path in its repository.
    /// Any other file is as its path says: collapsed when a tool wrote it.
    folds: BTreeMap<(ChangeRef, FilePath), Fold>,
    /// The files that I asked for the whole of, by their change and their path in its repository. Each is of the files
    /// that are held of its change: when other ones come, its diff is shown again.
    whole_files: BTreeMap<(ChangeRef, FilePath), WholeFile>,
    /// How many files were opened whole.
    opened_whole: u64,
    /// The folders at the side that I collapsed or expanded. Any other one is expanded when something in it changed.
    folders: Folds,
    /// The files at the side.
    beside: Beside,
    /// What the window shows of them, as of the last input.
    side: SideView,
    /// The words that I look for a file by, while I do.
    looks_for: Option<Words>,
    /// The files that have them, as of the last input.
    found: FoundFiles,
    /// The worktrees whose files the last event said are listed.
    looking_at: Vec<String>,
    /// I chose a file at the side while Changes was not in front: what is listed stays when it comes there.
    chose_a_file: bool,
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
    /// The changes I opened and did not read yet: opening a change reads it once its stream says which head it
    /// is at.
    opening: BTreeSet<ChangeRef>,
    /// The changes of the shown row that I opened since I selected it.
    opened: BTreeSet<ChangeRef>,
    attention: Attention,
    /// The row whose tabs are drawn, and whether Changes is in front of them, once the app said so.
    tab: Option<(RowId, Attention)>,
    /// The changes whose whole is in sight in the code as it is laid out now.
    in_sight: Vec<ChangeRef>,
    /// The changes of the shown row that had no pull request when it was selected, as far as that was known.
    without_pull_request: Vec<ChangeRef>,
    /// The change that I came to among the files while the window was behind another one.
    came_to_behind: Option<ChangeRef>,
    /// How I want the files shown.
    options: ChangeOptions,
    shows: InChanges,
    /// Where I am on my way to, until its row is in front.
    going: Option<Going>,
    /// How many columns the code is scrolled sideways.
    sideways: u32,
    /// What I write on the code.
    stamping: Stamping,
    /// What the window says of it next to the code.
    stamps: StampsView,
    /// The stamp whose code I want to see, while its file is opened whole for that.
    goes_to: Option<(ChangeRef, u32)>,
}

/// How many columns of the font of the code the sign of a line and the room around the numbers take, next to
/// the digits of the numbers.
const SIGN_AND_PADDING: u32 = 5;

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
            went_by: SelectedBy::Itself,
            held: BTreeMap::new(),
            on: None,
            shown: None,
            all: None,
            narrowing: Narrowing::default(),
            marking: Marking::default(),
            refusals: Refusals::default(),
            gone: BTreeSet::new(),
            file: None,
            diff_style: DiffStyle::default(),
            codes: BTreeMap::new(),
            folds: BTreeMap::new(),
            whole_files: BTreeMap::new(),
            opened_whole: 0,
            folders: Folds::new(),
            beside: Beside::default(),
            side: SideView::default(),
            looks_for: None,
            found: FoundFiles::default(),
            looking_at: Vec::new(),
            chose_a_file: false,
            code_columns: None,
            view: ChangeView::NoSelection,
            laid_out: 0,
            jumps: 0,
            said: None,
            counting: UnreadCounts::default(),
            opening: BTreeSet::new(),
            opened: BTreeSet::new(),
            attention: Attention::default(),
            tab: None,
            in_sight: Vec::new(),
            without_pull_request: Vec::new(),
            came_to_behind: None,
            options,
            shows: InChanges::default(),
            going: None,
            sideways: 0,
            stamping: Stamping::default(),
            stamps: StampsView::default(),
            goes_to: None,
        }
    }

    /// How I want the files of a change shown now.
    pub fn options(&self) -> ChangeOptions {
        self.options
    }

    /// What the keys are meant for once `input` closed the field for my words. A push alone does that under my hands. Whatever
    /// else takes the field away is my own doing, also where nobody says so, as when I go to another tab.
    fn keys_when_closed_by(&self, input: &ChangeInput) -> KeysAre {
        match input {
            ChangeInput::Content { .. }
            | ChangeInput::Marked(_)
            | ChangeInput::Worktrees { .. }
            | ChangeInput::Files { .. }
            | ChangeInput::FilesRefused { .. }
            | ChangeInput::FileRead { .. }
            | ChangeInput::Coded(_)
            | ChangeInput::WithoutPullRequest(_)
            | ChangeInput::Agents(_)
            | ChangeInput::Written(_)
            | ChangeInput::Gone(_)
            | ChangeInput::NotListed(_)
            | ChangeInput::Counted(_)
            | ChangeInput::StreamEnded { .. } => KeysAre::MyWords,
            // The row that I am at has other changes now, as when another branch of its stack was pushed.
            ChangeInput::Show {
                subject,
                by: SelectedBy::Itself,
            } if subject.row() == self.subject.row() => KeysAre::MyWords,
            ChangeInput::Show { .. }
            | ChangeInput::Tab { .. }
            | ChangeInput::Window(_)
            | ChangeInput::Command(_)
            | ChangeInput::ShowWhatIsSaid(_)
            | ChangeInput::Dismissed(_)
            | ChangeInput::LooksFor(_)
            | ChangeInput::Sets(_)
            | ChangeInput::TakeBack(_)
            | ChangeInput::CodeLeft
            | ChangeInput::CodeResized { .. } => KeysAre::Commands,
        }
    }

    /// Takes in one input, and returns what happened that the rest of the app may care about.
    pub fn handle(&mut self, input: ChangeInput) -> Vec<ChangeEvent> {
        let mut events = Vec::new();
        let moved_by = match input {
            ChangeInput::Command(_) => MovedBy::Me,
            _ => MovedBy::TheFiles,
        };
        let when_closed = self.keys_when_closed_by(&input);
        let were = self.stamping.keys();
        if input.says_that_i_look() {
            self.stamping.i_am_here();
        }
        let was_writing = self.stamping.field();
        let was_listed = self.stamping.is_listed();
        let was_covered = self.shows.covers_the_code();
        let mut opened_covered = was_covered;
        match input {
            ChangeInput::Agents(agents) => self.stamping.has_agents(agents),
            ChangeInput::Written(answer) => {
                let seen = self.subject.changes();
                let refusals = &mut self.refusals;
                let written = self
                    .stamping
                    .was_written(answer, seen, refusals, &self.gone);
                events.extend(written);
                // What goes along with a review is worked out from what I saw, and that may be another one below.
                events.extend(self.write_on());
                let before = self.before();
                if self.list_what_was_not_sent() && before.shows.takes_in_what_was_not_sent() {
                    self.renew_the_list(&before, Jumping::Stays);
                }
            }
            ChangeInput::ShowWhatIsSaid(about) => {
                let change = self.stamping.shows(&about);
                self.turn_to_what_i_want_to_see();
                events.extend(change.map(|change| ChangeEvent::GoesToChange { change }));
            }
            // It said that I look.
            ChangeInput::Dismissed(_) => {}
            ChangeInput::Show { subject, by } => {
                for change in subject.changes() {
                    self.gone.remove(change);
                }
                self.stamping.goes_to(subject.changes());
                let going = self.going.take();
                let arrives = going.filter(|it| subject.at() == Some(&it.to));
                match arrives {
                    Some(Going { from, .. }) => match &mut self.shows {
                        InChanges::TheOverview { came_from } => came_from.extend(from),
                        InChanges::TheCode => {}
                    },
                    None if subject.row() != self.subject.row() => {
                        self.shows = self.opens_on(&subject);
                        // That it opens on the overview takes the keys from nowhere: only my command does.
                        opened_covered = self.shows.covers_the_code();
                    }
                    None => {}
                }
                self.show(subject, by);
                self.turn_to_what_i_want_to_see();
                self.let_go_of_what_is_gone();
            }
            ChangeInput::Window(attention) => {
                self.attention = attention;
                match attention {
                    Attention::Behind => self.stamping.close_the_ring(),
                    Attention::InFront => {}
                }
                self.come_in_sight();
            }
            ChangeInput::Tab { row, tab, by } => self.tab_is(row, tab, by),
            ChangeInput::Coded(codes) => self.codes = codes,
            ChangeInput::WithoutPullRequest(changes) => self.without_pull_request = changes,
            ChangeInput::Content { change, message } => {
                let is_shown = self.subject.changes().contains(&change);
                let before = is_shown.then(|| self.before());
                // What waited since before it left takes it for one that is back, until this says that it left.
                let has_left = matches!(
                    &*message,
                    StreamMessage::Change(change) if change.change == ContentChange::Left
                );
                if has_left {
                    self.gone.insert(change.clone());
                } else if is_shown {
                    self.gone.remove(&change);
                }
                if let StreamMessage::Snapshot(_) = &*message {
                    self.may_read_again(&change);
                }
                let other = self.other_code_of(&change);
                let heard = self.stamping.heard(&change);
                let held = self.held.entry(change.clone()).or_default();
                let took = held.take(*message, heard, other);
                self.took(&change, took, before);
            }
            ChangeInput::Marked(answer) => {
                let asked = self.marking.answered(&answer, &self.refusals, &self.gone);
                events.push(self.was_marked(asked.as_ref(), answer));
            }
            ChangeInput::Sets(sends) => {
                let Sends {
                    step,
                    goes,
                    operation,
                    other,
                } = *sends;
                let history = ForHistory { step, goes };
                match (operation, other) {
                    (Operation::Mark(marks), Operation::Mark(other)) => {
                        self.marking.push_for(history, *marks, *other);
                    }
                    (operation, other) => self.stamping.writes_for(history, operation, other),
                }
            }
            ChangeInput::NotListed(change) => {
                self.going.take_if(|it| it.to == change);
                self.stamping.cannot_see(&change);
            }
            ChangeInput::Gone(changes) => {
                self.gone.extend(changes);
                self.let_go_of_what_is_gone();
            }
            // It is one of either.
            ChangeInput::TakeBack(step) => {
                self.marking.push_back_of(step);
                self.stamping.takes_back(step);
            }
            ChangeInput::Worktrees {
                row,
                layout,
                worktrees,
            } => {
                // The ones of another row come before that is shown.
                let is_shown = self.subject.row() == Some(&row);
                let before = self.layout_of_the_row();
                self.beside.has(row, layout, worktrees);
                if !is_shown || layout == before {
                    return events;
                }
                self.renew(Jumping::Stays);
            }
            ChangeInput::Files { worktree, message } => self.beside.hear(&worktree, *message),
            ChangeInput::FilesRefused { worktree, refusal } => {
                self.beside.refused(&worktree, refusal);
            }
            ChangeInput::FileRead {
                change,
                head,
                path,
                read,
            } => events.extend(self.file_was_read(change, &head, path, read)),
            ChangeInput::CodeLeft => self.stamping.close_the_ring(),
            ChangeInput::CodeResized { columns } => {
                self.keeping_the_layout(|change| change.code_columns = Some(columns));
                self.select_what_i_write_on();
            }
            // Each stream opens anew, and says how I stand with the other head.
            ChangeInput::Counted(counting) if counting != self.counting => {
                self.counting = counting;
                for held in self.held.values_mut() {
                    held.is = HeldIs::FromBefore;
                }
            }
            ChangeInput::Counted(_) => {}
            ChangeInput::StreamEnded { change } => {
                if let Some(held) = self.held.get_mut(&change) {
                    held.is = HeldIs::FromBefore;
                }
            }
            ChangeInput::LooksFor(query) => {
                self.looks_for = query.as_deref().map(Words::of);
                self.renew_the_side();
                events.extend(self.looks_at_other_files());
                return events;
            }
            ChangeInput::Command(command) => {
                let goes = matches!(
                    command,
                    ChangeCommand::SelectFile { .. }
                        | ChangeCommand::InView { .. }
                        | ChangeCommand::ChangeInView { .. }
                );
                self.goes_to = None;
                self.going = None;
                self.stamping.want_to_see_nothing();
                if command.is_mine_among_the_files() {
                    self.narrowing.did_something();
                }
                events.extend(self.run(command));
                if goes {
                    events.extend(self.came_to_another());
                }
            }
        }
        if was_covered {
            self.come_in_sight();
        }
        let code = self.with_code_in_front();
        self.stamping.follow_the_review(&code, when_closed);
        self.let_newer_code_in();
        events.extend(self.read_again());
        self.let_go_of_whole_files();
        events.extend(self.read_on_opening());
        self.keep_the_lines_in_sight();
        self.head_the_parts();
        self.go_on_to_the_stamp();
        // What wants to come over the code waits until I am back at it.
        let seen = self.subject.row().filter(|_| self.code_is_in_front());
        self.stamping.stays_at(seen);
        self.stamping.follow_the_answer(self.subject.changes());
        if let Some(row) = seen {
            let changes = self.subject.changes();
            self.stamping.open_what_i_want_to_see(row, changes);
        }
        let there = self.there().ok().filter(|_| self.is_in_front());
        self.stamping.follow_the_words(there, moved_by, when_closed);
        // What I type goes somewhere else now.
        if !self.is_in_front() {
            self.stamping.i_am_here();
        }
        let selected = self.selected().filter(|_| self.code_is_in_front());
        self.stamping.follow_the_ring(selected, moved_by);
        events.extend(self.write_on());
        events.extend(self.stamping.what_ended_since());
        events.extend(self.stamping.says_what_the_keys_are(were));
        events.extend(self.marking.go_on().map(ChangeEvent::MarkAsked));
        let news = self.marking.news().into_iter().chain(self.stamping.news());
        events.extend(news.map(ChangeEvent::Step));
        let is_writing = self.stamping.field();
        if was_writing != is_writing {
            events.push(match is_writing {
                Some(_) => ChangeEvent::FieldOpened,
                None => ChangeEvent::FieldLeft,
            });
        }
        if !was_listed && self.stamping.is_listed() {
            events.push(ChangeEvent::ListOpened);
        }
        if self.shows.covers_the_code() && !opened_covered {
            events.push(ChangeEvent::OverviewOpened);
        }
        self.stamps = self.view_of_the_stamps();
        if let ChangeView::Files(files) = &mut self.view {
            self.stamping.show(self.subject.changes(), files);
            files.change.clone_from(&self.on);
            files.i_did_nothing = self.narrowing.did_nothing();
        }
        let at = self.at();
        if at != self.said {
            self.said.clone_from(&at);
            self.beside.unmark();
            events.extend(at.map(|(row, path)| ChangeEvent::FileOpened { row, path }));
        }
        self.renew_the_side();
        events.extend(self.looks_at_other_files());
        events
    }

    /// Works out what is at the side.
    fn renew_the_side(&mut self) {
        let files = match &self.view {
            ChangeView::Files(files) => Some(files),
            _ => None,
        };
        let changes = self.subject.changes();
        let is_said = |change| !matches!(self.read(change, Shows::All), Err(Missing::NotSaid));
        let changed = files.filter(|files| files.count > 0);
        let at = files.filter(|_| self.is_in_front());
        let at = at.and_then(|files| files.at);
        let row = files.and_then(|files| files.tree.rows.get(at?));
        let showing = Showing {
            row: self.subject.row(),
            changes: changes.iter().zip(names(changes)).collect(),
            read: self.all.as_deref(),
            is_waiting: !changes.iter().all(is_said),
            changed: changed.map(|files| ChangedView {
                files: files.count,
                added: files.added,
                removed: files.removed,
            }),
            tree: files.map(|files| &files.tree),
            at,
            file: match row {
                Some(TreeRow::File(file)) => self.shown.as_deref().and_then(|read| {
                    let position = read.position_of(&file.path)?;
                    Some((read.change_of(position), &file.path_in_repository))
                }),
                _ => None,
            },
        };
        self.side = self.beside.view(&showing, &self.folders);
        self.found = self.beside.find(self.looks_for.as_ref(), &showing);
        self.side.marks = self.marks_view();
    }

    /// The worktrees whose every file is in sight at the side now, or looked through for a name, when they are others than
    /// before.
    fn looks_at_other_files(&mut self) -> Option<ChangeEvent> {
        let lists_every_file =
            self.options.file_tree == FileTree::Shown && self.side.listing == Listing::Files;
        let worktrees = match lists_every_file || self.looks_for.is_some() {
            true => self.beside.paths_of(self.subject.row()),
            false => Vec::new(),
        };
        if worktrees == self.looking_at {
            return None;
        }
        self.looking_at.clone_from(&worktrees);
        Some(ChangeEvent::LooksAtFilesOf { worktrees })
    }

    /// The files at the side.
    pub fn side(&self) -> &SideView {
        &self.side
    }

    /// The files that have the words I look for one by.
    pub fn found(&self) -> &FoundFiles {
        &self.found
    }

    /// What there is to say on `page` of the palette under what [`offers`](Self::offers) has for it.
    pub fn note_on(&self, page: &Page) -> Option<String> {
        let note = self.found.note.as_ref();
        note.filter(|_| *page == Page::FILES).map(words::found_note)
    }

    /// Shows what `subject` changes, which `by` selected.
    fn show(&mut self, subject: Subject, by: SelectedBy) {
        let same_row = subject.row() == self.subject.row();
        let mut before = self.before();
        let changes = subject.changes();
        let on = subject
            .at()
            .or_else(|| {
                let stays = |on: &&ChangeRef| same_row && changes.contains(on);
                self.on.as_ref().filter(stays)
            })
            .or(changes.first())
            .cloned();
        let goes_to_another = on != self.on;
        if !same_row {
            self.opening.clear();
            self.opened.clear();
            self.came_to_behind = None;
            self.chose_a_file = false;
        }
        self.opening.retain(|change| changes.contains(change));
        self.opened.retain(|change| changes.contains(change));
        // The stream of a change goes on while the shown row names it, and opens anew when one names it again.
        let followed = self.subject.changes();
        for change in changes.iter().filter(|it| !followed.contains(it)) {
            if let Some(held) = self.held.get_mut(change) {
                held.is = HeldIs::FromBefore;
            }
        }
        if by == SelectedBy::Me {
            let is_new = !same_row || goes_to_another || self.went_by == SelectedBy::Itself;
            if let Some(change) = subject.at().filter(|_| is_new) {
                self.open(change.clone());
            }
        }
        // A row that I selected stays mine when another of its repositories is selected by itself.
        if !same_row || by == SelectedBy::Me {
            self.selected_by = by;
        }
        self.went_by = by;
        if subject == self.subject {
            // What was in sight while I only passed the row is read once I chose it.
            self.come_in_sight();
            return;
        }
        // A row opens on its first file, at the start of its lines.
        if !same_row {
            self.sideways = 0;
        }
        if !same_row || (goes_to_another && changes.len() > 1) {
            self.file = None;
        }
        let is_a_part = same_row && changes == self.subject.changes() && changes.len() > 1;
        self.on = on;
        self.subject = subject;
        self.list_what_was_not_sent();
        if !same_row {
            self.open_on_its_files();
            self.renew(Jumping::ToTheFile);
            return;
        }
        if goes_to_another {
            before.file = None;
        }
        match (is_a_part, goes_to_another) {
            (true, true) => self.go_to_the_change(),
            (true, false) => {}
            (false, false) => self.renew_the_list(&before, Jumping::Stays),
            (false, true) => self.renew_the_list(&before, Jumping::ToTheFile),
        }
    }

    /// Whether the main area shows the changes of the shown row: their tab is in front.
    pub fn is_in_front(&self) -> bool {
        match &self.tab {
            Some((row, tab)) => *tab == Attention::InFront && self.subject.row() == Some(row),
            None => true,
        }
    }

    /// Whether the code is what the main area shows, and not the overview.
    pub fn code_is_in_front(&self) -> bool {
        match self.shows {
            InChanges::TheCode => self.is_in_front(),
            InChanges::TheOverview { .. } => false,
        }
    }

    /// Whether I can see the code: nothing covers it, and the window is in front.
    fn code_is_in_sight(&self) -> bool {
        self.is_in_sight() && self.code_is_in_front()
    }

    /// Whether I can see it: its tab is in front, and so is the window.
    fn is_in_sight(&self) -> bool {
        self.attention == Attention::InFront && self.is_in_front()
    }

    fn tab_is(&mut self, row: RowId, tab: Attention, by: SelectedBy) {
        if self.tab.as_ref() != Some(&(row.clone(), tab)) {
            let keeps_the_listing = std::mem::take(&mut self.chose_a_file);
            match tab {
                Attention::InFront if keeps_the_listing => {}
                Attention::InFront => self.beside.choose(Listing::Changed),
                Attention::Behind => self.beside.choose(Listing::Files),
            }
        }
        let was_behind = self.tab.replace((row.clone(), tab)) == Some((row, Attention::Behind));
        if was_behind && tab == Attention::InFront && by == SelectedBy::Itself {
            // What was in front of it is gone or moved aside, and I did not go there.
            self.selected_by = by;
            self.went_by = by;
            self.opening.clear();
        }
        // I went to the tab, so what it shows is what I chose, also when the selection had come there by itself.
        if by == SelectedBy::Me && self.is_in_front() {
            self.selected_by = by;
            self.went_by = by;
            if let Some(on) = self.on.clone() {
                self.open(on);
            }
        }
        self.come_in_sight();
    }

    /// What came in sight, or what I came to, while the window was behind another one, the tab behind another or the
    /// code under the overview is opened when I see it again, as far as that is still so.
    fn come_in_sight(&mut self) {
        if !self.code_is_in_sight() {
            return;
        }
        let came_to = self.came_to_behind.take();
        if let Some(change) = came_to.filter(|change| self.on.as_ref() == Some(change)) {
            self.see(change);
        }
        self.see_what_is_in_sight();
    }

    /// The changes whose whole is in sight are opened, each once.
    fn see_what_is_in_sight(&mut self) {
        for change in self.in_sight.clone() {
            if self.subject.changes().contains(&change) && !self.opened.contains(&change) {
                self.see(change);
            }
        }
    }

    /// I see `change` among the others of its workspace, which opens it when I selected that workspace.
    fn see(&mut self, change: ChangeRef) {
        if self.selected_by == SelectedBy::Me {
            self.open(change);
        }
    }

    /// I open `change`, which reads it.
    fn open(&mut self, change: ChangeRef) {
        self.opened.insert(change.clone());
        self.opening.insert(change);
    }

    /// The changes I opened, each read up to its head, once its stream says how I stand with it: what is held from before
    /// may name an older head, or say that I read a change that has new commits.
    /// A change that is read already, or has no head to read, is read by opening it too: nothing is said then.
    /// While I cannot see it, none is read. One that I left before its stream spoke is opened anew when I come back to it.
    fn read_on_opening(&mut self) -> Vec<ChangeEvent> {
        let mut events = Vec::new();
        if !self.is_in_sight() {
            return events;
        }
        let (on, in_sight) = (&self.on, &self.in_sight);
        let is_left =
            |change: &ChangeRef| on.as_ref() != Some(change) && !in_sight.contains(change);
        for left in self.opening.extract_if(.., is_left) {
            self.opened.remove(&left);
        }
        let (held, counting) = (&self.held, self.counting);
        self.opening.retain(|change| {
            let Some(held) = held.get(change) else {
                return true;
            };
            match held.is {
                HeldIs::FromBefore => return true,
                HeldIs::Current => {}
            }
            if matches!(held.heads.state, Some(ReadState::Unread { .. }))
                && let Some(head) = counted(&held.heads.heads, counting)
            {
                let change = change.clone();
                events.push(ChangeEvent::Read { change, head });
            }
            false
        });
        events
    }

    /// The change I am at now, when I came to it among the files. In a workspace that I selected that opens it.
    fn came_to_another(&mut self) -> Option<ChangeEvent> {
        let on = self.on.clone()?;
        let Subject::Changes { at, .. } = &mut self.subject else {
            return None;
        };
        if at.as_ref() == Some(&on) {
            return None;
        }
        *at = Some(on.clone());
        match self.code_is_in_sight() {
            true => self.see(on.clone()),
            false => self.came_to_behind = Some(on.clone()),
        }
        Some(ChangeEvent::CameTo { change: on })
    }

    /// The change I am at.
    pub fn on(&self) -> Option<&ChangeRef> {
        self.on.as_ref()
    }

    /// Whether the change that is in front has an overview: I am at one.
    pub fn has_an_overview(&self) -> bool {
        self.is_in_front() && self.on.is_some()
    }

    /// Whether the change that is in front is in a stack.
    pub fn has_a_stack(&self) -> bool {
        let held = self.on.as_ref().and_then(|on| self.held.get(on));
        self.is_in_front() && held.is_some_and(|it| it.summary.stack.is_some())
    }

    /// The overview of the change I am at, while it is open and in front.
    pub fn overview(&self) -> Option<OverviewView> {
        match self.shows {
            InChanges::TheOverview { .. } if self.is_in_front() => {}
            InChanges::TheOverview { .. } | InChanges::TheCode => return None,
        }
        let on = self.on.as_ref()?;
        Some(self.held.get(on).map_or_else(
            || Overview::default().view(&on.branch, &ChangeSummary::default()),
            |held| {
                let view = held.overview.view(&on.branch, &held.summary);
                match held.is {
                    HeldIs::Current => view,
                    HeldIs::FromBefore => view.while_nobody_asks(),
                }
            },
        ))
    }

    /// Does something in the overview of the change I am at.
    fn run_in_the_overview(&mut self, command: OverviewCommand) -> Option<ChangeEvent> {
        // Before the daemon said anything of the change, it can be asked all the same.
        if command == OverviewCommand::AskAgain {
            return Some(ChangeEvent::ForgeAsked);
        }
        let on = self.on.as_ref()?;
        let held = self.held.get_mut(on)?;
        let event = held.overview.run(command, &on.branch, &held.summary)?;
        Some(match event {
            OverviewEvent::PageOpened { page } => ChangeEvent::PageOpened { page },
            OverviewEvent::AskedAgain => ChangeEvent::ForgeAsked,
            OverviewEvent::WentTo { branch } => {
                let from = on.clone();
                let to = ChangeRef {
                    repository: from.repository.clone(),
                    branch,
                };
                self.going_to(to, Some(from))
            }
        })
    }

    /// I want to see the overview of `to`, and to come back to that of `from`.
    fn going_to(&mut self, to: ChangeRef, from: Option<ChangeRef>) -> ChangeEvent {
        let change = to.clone();
        self.going = Some(Going { to, from });
        ChangeEvent::GoesToChange { change }
    }

    /// What a toast shows me is on the code. While its change is not in front, what I am at stays as it is.
    fn turn_to_what_i_want_to_see(&mut self) {
        if self.stamping.wants_to_see_one_of(self.subject.changes()) {
            self.shows = InChanges::TheCode;
        }
    }

    /// What `subject`, another row, opens on. While it is not known whether there is a pull request the overview opens,
    /// and stays when there is none.
    fn opens_on(&self, subject: &Subject) -> InChanges {
        let change = subject.at().or(subject.changes().first());
        let has_none = change.is_some_and(|it| self.without_pull_request.contains(it));
        match self.options.opens_on {
            OpensOn::Overview if !has_none => InChanges::the_overview(),
            OpensOn::Overview | OpensOn::SinceMyLastLook | OpensOn::AllFiles => InChanges::TheCode,
        }
    }

    /// Opens the overview. What was open over the code closes, and words that I write there are kept.
    fn open_the_overview(&mut self) {
        self.stamping.keep_the_words();
        self.stamping.close_the_list();
        self.stamping.close_the_ring();
        match self.shows {
            InChanges::TheCode => self.shows = InChanges::the_overview(),
            InChanges::TheOverview { .. } => {}
        }
    }

    /// What heads the change I am at, when I am at one.
    pub fn head(&self) -> Option<ChangeHead> {
        let on = self.on.as_ref()?;
        let changes = self.subject.changes();
        let at = changes.iter().position(|change| change == on)?;
        Some(self.head_of(on, names(changes).remove(at)))
    }

    /// What heads `change`, whose repository is called `name` in a workspace of several.
    fn head_of(&self, change: &ChangeRef, name: String) -> ChangeHead {
        let held = self.held.get(change).filter(|held| held.said.is_some());
        ChangeHead {
            change: change.clone(),
            repository: (self.subject.changes().len() > 1).then_some(name),
            code: self.codes.get(&change.repository).cloned(),
            about: held.map_or(About::NotSaid, |held| About::from(&held.summary)),
            fetched_at: held.and_then(Held::fetched_at),
        }
    }

    /// Puts what review says of each change of a workspace of several repositories where the window shows it.
    fn head_the_parts(&mut self) {
        let changes = self.subject.changes();
        if changes.len() < 2 {
            return;
        }
        let shows = self.shows();
        let part = |(change, name): (&ChangeRef, String)| {
            let count = |shows| self.read(change, shows).map(|read| read.count());
            ChangePart {
                head: self.head_of(change, name),
                no_files: match (count(Shows::All), count(shows)) {
                    (Err(why), _) | (_, Err(why)) => Some(NoFiles::Missing(why)),
                    (Ok(0), _) => Some(NoFiles::HasNone),
                    (Ok(_), Ok(0)) => Some(NoFiles::NothingNew),
                    (Ok(_), Ok(_)) => None,
                },
            }
        };
        let parts: Vec<ChangePart> = changes.iter().zip(names(changes)).map(part).collect();
        if let ChangeView::Files(files) = &mut self.view
            && *files.parts != *parts
        {
            files.parts = parts.into();
        }
    }

    /// What the window shows of the change now.
    pub fn view(&self) -> &ChangeView {
        &self.view
    }

    /// What the window says of what I wrote on the code, next to the code: how much was not sent, and the list.
    pub fn stamps(&self) -> &StampsView {
        &self.stamps
    }

    /// The commands of the change that can be done now, as the palette offers them.
    pub fn commands(&self) -> Vec<Offer<ChangeCommand>> {
        let mut commands = offered(COMMANDS, self);
        commands.extend(offered(STAMPS, self));
        commands
    }

    /// Whether the letters are those of the stamps: a line is marked or code is selected, in front of me.
    pub fn has_the_letters(&self) -> bool {
        self.letters_are_on().is_some()
    }

    /// What the letters of the stamps are on, while they have them: the marked line, or the code that I selected.
    fn letters_are_on(&self) -> Option<Selection> {
        let ChangeView::Files(files) = &self.view else {
            return None;
        };
        let has_them = self.code_is_in_front() && !self.stamping.is_listed();
        files.selection.filter(|_| has_them)
    }

    /// The command that `key` runs before any other feature is asked, while the keys are at `focus`: that of a stamp while
    /// the letters are theirs, or one in the field for my words.
    pub fn first_command_for(&self, key: &str, focus: Focus) -> Option<ChangeCommand> {
        match focus {
            Focus::Tab if self.stamping.has_a_ring() => Some(commands::on_the_ring(key)),
            Focus::Tab if self.shows.covers_the_code() => {
                commands::in_the_overview(key, &self.overview()?)
            }
            Focus::Tab if self.is_in_front() && self.stamping.is_listed() => {
                match self.stamping.keys() {
                    KeysAre::Commands => commands::in_the_list(key),
                    KeysAre::MyWords => commands::in_the_list_while_i_type(key),
                }
            }
            Focus::Tab if self.is_in_front() && self.stamping.keys() == KeysAre::MyWords => {
                commands::on_the_code_while_i_type(key)
            }
            Focus::Tab => {
                let review = self.finishing();
                review
                    .and_then(|review| commands::in_the_review(key, &review.stage))
                    .or_else(|| self.on_an_answer(key))
                    .or_else(|| commands::of_the_stamps(key, self.letters_are_on()?))
            }
            Focus::TextInPlace if self.stamping.finishing().field().is_some() => {
                commands::in_the_words_of_a_review(key)
            }
            Focus::TextInPlace if self.stamping.field().is_some() => commands::in_the_field(key),
            _ => None,
        }
    }

    /// The command that `key` runs while the keys are at `focus`. What is about the code runs while that is in front.
    pub fn command_for(&self, key: &str, focus: Focus) -> Option<ChangeCommand> {
        let command = command_for(COMMANDS, key, focus)?;
        let runs = match command {
            ChangeCommand::ToggleFileTree | ChangeCommand::ToggleFolderOfFile => true,
            ChangeCommand::ToggleOverview | ChangeCommand::LeaveTheOverview => {
                self.has_an_overview()
            }
            ChangeCommand::GoToTheStack => self.has_a_stack(),
            // The rest is about the code.
            _ => self.code_is_in_front(),
        };
        runs.then_some(command)
    }

    /// What the palette has of the change on `page` next to its commands.
    pub fn offers(&self, page: &Page) -> Vec<Offer<ChangeCommand>> {
        commands::offers(self, page)
    }

    /// What was read of the files of `change`, or why there are none to show.
    fn read(&self, change: &ChangeRef, shows: Shows) -> Result<&Arc<ReadFiles>, Missing> {
        let held = self.held.get(change).ok_or(Missing::NotSaid)?;
        held.listings().map(|files| files.as_shown(shows))
    }

    /// What was read of what the shown row changes.
    fn shown(&self) -> Option<&Arc<ReadFiles>> {
        self.shown.as_ref()
    }

    /// Reads what the shown row changes as one, or says why there is nothing to show. The repositories of a workspace of
    /// several are shown also while there is nothing of one of them.
    fn read_the_shown(&self, shows: Shows) -> Result<Arc<ReadFiles>, Missing> {
        let changes = self.subject.changes();
        if let [change] = changes {
            let read = self.read(change, shows)?;
            if self.layout_of_the_row() == WorkspaceLayout::IsWorktree {
                return Ok(Arc::clone(read));
            }
        }
        let read = changes
            .iter()
            .map(|change| self.read(change, shows).ok().cloned());
        let named: Vec<_> = names(changes).into_iter().zip(read).collect();
        Ok(Arc::new(ReadFiles::in_folders(&named)))
    }

    /// The files of `read`, of which the ones I opened whole show every line.
    fn with_whole_files(&self, read: Arc<ReadFiles>) -> Arc<ReadFiles> {
        let changes = self.subject.changes();
        let open = self.whole_files.iter().filter_map(|((of, path), file)| {
            let WholeFile::Open { patch, .. } = file else {
                return None;
            };
            let change = changes.iter().position(|it| it == of)?;
            Some((read.position_in(change, path)?, Arc::clone(patch)))
        });
        let open: BTreeMap<usize, Arc<FilePatch>> = open.collect();
        match open.is_empty() {
            true => read,
            false => Arc::new(read.with_whole(open)),
        }
    }

    /// How the worktrees of the shown row are in its directory.
    fn layout_of_the_row(&self) -> WorkspaceLayout {
        self.beside.layout_of(self.subject.row())
    }

    /// Where the file I went to is among the listed files of `read`.
    fn went_to_in(&self, read: &ReadFiles) -> Option<usize> {
        read.position_in(self.change_here(), self.file.as_ref()?)
    }

    /// Where the change I am at is among those of the shown row.
    fn change_here(&self) -> usize {
        let mut changes = self.subject.changes().iter();
        changes
            .position(|change| Some(change) == self.on.as_ref())
            .unwrap_or_default()
    }

    /// Where the file I am at is among the listed files of `read`: the one I went to, or the first one of the change I
    /// am at.
    fn position_in(&self, read: &ReadFiles) -> Option<usize> {
        let first = || read.of_change(self.change_here()).next();
        self.went_to_in(read).or_else(first)
    }

    /// How a diff is laid out now.
    fn layout(&self) -> Layout {
        self.diff_style.layout(self.code_columns)
    }

    /// The change of the shown row that the file at `position` among the listed files of `read` is of.
    fn change_of(&self, read: &ReadFiles, position: usize) -> Option<&ChangeRef> {
        self.subject.changes().get(read.change_of(position))
    }

    /// What names the file at `position` among the listed files of `read` whatever row shows it: its change, and its path
    /// in the repository of that one.
    fn in_its_repository(
        &self,
        read: &ReadFiles,
        position: usize,
    ) -> Option<(ChangeRef, FilePath)> {
        let change = self.change_of(read, position)?.clone();
        let path = read.file(position)?.view.path_in_repository.clone();
        Some((change, path))
    }

    /// Whether the lines of the file at `position` among the listed files of `read` are shown: as I chose, or as its path
    /// says.
    fn fold_of(&self, read: &ReadFiles, position: usize) -> Fold {
        let chosen = self
            .in_its_repository(read, position)
            .and_then(|file| self.folds.get(&file).copied());
        let of_its_path = || read.file(position).map(|file| Fold::of(file.view));
        chosen.or_else(of_its_path).unwrap_or(Fold::Expanded)
    }

    /// Whether the lines of each listed file of `read` are shown.
    fn folds_in(&self, read: &ReadFiles) -> Arc<[Fold]> {
        let mut folds: Vec<Fold> = (0..read.count())
            .filter_map(|position| read.file(position))
            .map(|file| Fold::of(file.view))
            .collect();
        for ((of, path), fold) in &self.folds {
            let change = self.subject.changes().iter().position(|it| it == of);
            if let Some(position) = change.and_then(|change| read.position_in(change, path)) {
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
    /// When I stay, the code is at the lines it was at, or at the nearest ones when the file they were in is another one
    /// now. What I selected of it stays when its lines are the same ones, and ends otherwise.
    fn renew(&mut self, jumping: Jumping) {
        self.in_sight.clear();
        self.beside.changed();
        let was = self.shown.take();
        self.all = None;
        let before = match std::mem::replace(&mut self.view, ChangeView::NoSelection) {
            ChangeView::Files(files) if jumping == Jumping::Stays => Some(files),
            _ => None,
        };
        let row = match &self.subject {
            Subject::Nothing => return,
            Subject::Row { .. } => {
                self.view = ChangeView::NoBranch;
                return;
            }
            Subject::Changes { row, .. } => row.clone(),
        };
        let shows = self.shows();
        let (read, all) = match (self.read_the_shown(shows), self.read_the_shown(Shows::All)) {
            (Ok(read), Ok(all)) => (self.with_whole_files(read), all),
            (Err(missing), _) | (_, Err(missing)) => {
                self.view = missing.into();
                return;
            }
        };
        if let (Some(was), Some(before)) = (&was, &before) {
            self.stay_at_the_file(was, before, &read);
        }
        self.shown = Some(Arc::clone(&read));
        self.all = Some(Arc::clone(&all));
        let (at, mut code) = self.lay_out();
        let clicked = before.as_ref().and_then(|before| before.clicked);
        let selection = before.and_then(|before| {
            if let (Code::AllFiles(all), Code::AllFiles(before)) = (&mut code, &before.code) {
                all.keep_the_jump_of(before);
            }
            // The diff of a file that was whole may not have the lines that I selected of it.
            let selection = before.selection;
            let selection = selection.filter(|it| !code.opens_or_closes(&before.code, it.rows()));
            code.selection_from(&before.code, selection?)
        });
        self.view = ChangeView::Files(Box::new(FilesView {
            change: self.on.clone(),
            parts: Arc::default(),
            count: all.count(),
            added: all.added(),
            removed: all.removed(),
            tree: self.tree_of(&read),
            options: self.options,
            at,
            code,
            sideways: self.sideways,
            selection,
            clicked,
            stamps: Arc::default(),
            answer: None,
            words: None,
            acted: None,
            row,
            i_did_nothing: self.narrowing.did_nothing(),
        }));
    }

    /// Stays at the file that the window showed me at `before`, whose files were `was`, now that they are `read`, or goes
    /// to the nearest one that is still there.
    fn stay_at_the_file(&mut self, was: &ReadFiles, before: &FilesView, read: &ReadFiles) {
        let at = before.at.and_then(|at| before.tree.rows.get(at));
        let Some(TreeRow::File(file)) = at else {
            return;
        };
        let nearest = was
            .position_of(&file.path)
            .and_then(|file| read.nearest_in(self.change_here(), was, file))
            .and_then(|position| read.file(position));
        self.file = nearest.map(|file| file.view.path_in_repository.clone());
    }

    /// Works out what the code shows, and leaves the rest of what the window shows as it is: the diff of the file
    /// I am at is laid out another way, or every file is shown another way.
    fn renew_the_code(&mut self, jumping: Jumping) {
        let (at, mut code) = self.lay_out();
        let ChangeView::Files(files) = &mut self.view else {
            return;
        };
        if let (Jumping::Stays, Code::AllFiles(all), Code::AllFiles(before)) =
            (jumping, &mut code, &files.code)
        {
            all.keep_the_jump_of(before);
        }
        files.at = at;
        files.code = code;
        files.options = self.options;
        files.selection = None;
    }

    /// Shows the whole of the file at `position` among the listed files, or its diff when the whole of it is shown. `row`
    /// of the code stays where it is on the screen, or what I see first of the lines.
    fn toggle_whole(&mut self, position: usize, row: Option<usize>) -> Option<ChangeEvent> {
        let read = Arc::clone(self.shown()?);
        let file = self.in_its_repository(&read, position)?;
        let listed = read.file(position)?;
        if let Some(side) = listed.patch.status().only_side() {
            let why = words::is_all_there(side).to_owned();
            return Some(self.does_not_open(&file, ToastTone::Warning, why));
        }
        let fold = self.fold_of(&read, position);
        let key = match &self.view {
            ChangeView::Files(files) => files.code.key(),
            _ => None,
        };
        let clicked = key.zip(row).map(|(of, row)| ClickedLine { of, row });
        match self.whole_files.get(&file) {
            // I changed my mind before its text came.
            Some(WholeFile::Asked(_) | WholeFile::LetGo) => {
                self.whole_files.remove(&file);
                None
            }
            Some(WholeFile::Open { .. }) => {
                match fold {
                    Fold::Expanded => {
                        self.whole_files.remove(&file);
                        self.renew_the_extent(position, clicked, Extent::Changes);
                    }
                    Fold::Collapsed => {
                        self.folds.insert(file, Fold::Expanded);
                        self.renew_the_extent(position, clicked, Extent::Whole);
                    }
                }
                None
            }
            Some(WholeFile::NotAnswered) | None => {
                let asks = self.asks_for(&file)?;
                let asked = WholeFile::Asked(Asking::ToOpen { clicked });
                self.whole_files.insert(file, asked);
                Some(asks)
            }
        }
    }

    /// Asks for the text of `file` at the head that is held of its change.
    fn asks_for(&self, (change, path): &(ChangeRef, FilePath)) -> Option<ChangeEvent> {
        let HeldFiles::At { head, .. } = &self.held.get(change)?.files else {
            return None;
        };
        Some(ChangeEvent::WholeFileAsked {
            change: change.clone(),
            head: head.clone(),
            path: path.clone(),
        })
    }

    /// Asks again for the text of each file of the shown changes that was let go of.
    fn read_again(&mut self) -> Vec<ChangeEvent> {
        let changes = self.subject.changes();
        let is_let_go = |((change, _), file): &(&(ChangeRef, FilePath), &WholeFile)| {
            **file == WholeFile::LetGo && changes.contains(change)
        };
        let files = self.whole_files.iter().filter(is_let_go);
        let files: Vec<_> = files.map(|(file, _)| file.clone()).collect();
        let mut events = Vec::new();
        for file in files {
            if let Some(asks) = self.asks_for(&file) {
                self.whole_files
                    .insert(file, WholeFile::Asked(Asking::Again));
                events.push(asks);
            }
        }
        events
    }

    /// The daemon of `change` answers again, so the files that nobody read are asked for once more.
    fn may_read_again(&mut self, change: &ChangeRef) {
        for ((of, _), file) in &mut self.whole_files {
            if of == change && *file == WholeFile::NotAnswered {
                *file = WholeFile::LetGo;
            }
        }
    }

    /// Lets go of the changes that left the inbox. What the shown row names is drawn, and stays.
    fn let_go_of_what_is_gone(&mut self) {
        let shown = self.subject.changes();
        let stays = |it: &ChangeRef| shown.contains(it) || !self.gone.contains(it);
        self.held.retain(|change, _| stays(change));
        self.whole_files.retain(|(change, _), _| stays(change));
    }

    /// Lets go of the lines of the files that were opened first, beyond [`WHOLE_FILES_KEPT`]. The ones of the shown changes
    /// are drawn, and stay.
    fn let_go_of_whole_files(&mut self) {
        let changes = self.subject.changes();
        let files = self.whole_files.iter_mut();
        let mut out_of_sight: Vec<_> = files
            .filter_map(|((change, _), file)| match file {
                WholeFile::Open { opened, .. } if !changes.contains(change) => {
                    Some((*opened, file))
                }
                _ => None,
            })
            .collect();
        out_of_sight.sort_unstable_by_key(|(opened, _)| std::cmp::Reverse(*opened));
        for (_, file) in out_of_sight.into_iter().skip(WHOLE_FILES_KEPT) {
            *file = WholeFile::LetGo;
        }
    }

    /// Takes in what `head` of `change` has at `path`, when I still wait for it.
    fn file_was_read(
        &mut self,
        change: ChangeRef,
        head: &str,
        path: FilePath,
        read: Result<FileAtHead, NotRead>,
    ) -> Option<ChangeEvent> {
        let file = (change, path);
        let Some(WholeFile::Asked(asking)) = self.whole_files.get(&file) else {
            return None;
        };
        let asking = *asking;
        let held = self.held.get(&file.0)?;
        if !matches!(&held.files, HeldFiles::At { head: here, .. } if here == head) {
            return None;
        }
        let text = match read {
            Ok(FileAtHead::Text { text }) => text,
            Ok(other) => {
                self.whole_files.remove(&file);
                let why = words::no_text(&other);
                return Some(self.does_not_open(&file, ToastTone::Warning, why));
            }
            Err(NotRead::NotAnswered { .. }) if asking == Asking::Again => {
                self.whole_files.insert(file, WholeFile::NotAnswered);
                return None;
            }
            Err(why) => {
                self.whole_files.remove(&file);
                let why = words::not_read(&why);
                return Some(self.does_not_open(&file, ToastTone::Failed, why));
            }
        };
        let patch = held.listings().ok().and_then(|files| {
            let read = files.as_shown(Shows::All);
            let position = read.position_in(0, &file.1)?;
            Some(read.file(position)?.patch)
        });
        if patch.is_some_and(FilePatch::is_binary) {
            self.whole_files.remove(&file);
            let why = words::WAS_BINARY.to_owned();
            return Some(self.does_not_open(&file, ToastTone::Warning, why));
        }
        let Some(patch) = patch.and_then(|patch| patch.whole(text.as_str()).ok()) else {
            self.whole_files.remove(&file);
            let why = words::NOT_THE_FILE.to_owned();
            return Some(self.does_not_open(&file, ToastTone::Failed, why));
        };
        let about = about_the_whole_of(&file);
        let clicked = match asking {
            Asking::ToOpen { clicked } => {
                self.folds.insert(file.clone(), Fold::Expanded);
                clicked
            }
            Asking::Again => None,
        };
        self.opened_whole += 1;
        let open = WholeFile::Open {
            patch: Arc::new(patch),
            opened: self.opened_whole,
        };
        let shown = self.shown().and_then(|read| {
            let change = self.subject.changes().iter().position(|it| *it == file.0)?;
            read.position_in(change, &file.1)
        });
        self.whole_files.insert(file, open);
        if let Some(position) = shown {
            self.renew_the_extent(position, clicked, Extent::Whole);
        }
        Some(ChangeEvent::Unsay(about))
    }

    /// What the window says when the file `file` does not open whole, and `why`.
    fn does_not_open(
        &self,
        file: &(ChangeRef, FilePath),
        tone: ToastTone,
        why: String,
    ) -> ChangeEvent {
        ChangeEvent::Say(Toast {
            about: about_the_whole_of(file),
            tone,
            title: words::does_not_open(&file.1),
            reason: why,
            button: None,
        })
    }

    /// Works out the code after the file at `position` was opened whole, or its diff is shown again: by a click on the
    /// header above the line `clicked`, or by the key. What I selected stays selected while it is the same text.
    fn renew_the_extent(&mut self, position: usize, clicked: Option<ClickedLine>, extent: Extent) {
        let Ok(read) = self.read_the_shown(self.shows()) else {
            return;
        };
        let read = self.with_whole_files(read);
        let Some(path) = read.file(position).map(|file| file.view.path.clone()) else {
            return;
        };
        self.shown = Some(read);
        let (at, mut code) = self.lay_out();
        let ChangeView::Files(files) = &mut self.view else {
            return;
        };
        if let (Code::AllFiles(all), Code::AllFiles(before)) = (&mut code, &files.code) {
            all.keep_the_jump_of(before);
        }
        let before = std::mem::replace(&mut files.code, code);
        files.selection = match extent {
            Extent::Whole => files
                .selection
                .filter(|it| outlasts_the_opening(&before, it.rows(), position, &path))
                .and_then(|it| it.moved(|point| files.code.row_from(&before, point))),
            Extent::Changes => None,
        };
        files.at = at;
        files.clicked = clicked;
    }

    /// Where the file I am at is in the tree, and what the code shows: the diff of that file alone, laid out under a
    /// key of its own, or every file, from where each starts.
    fn lay_out(&mut self) -> (Option<usize>, Code) {
        self.in_sight.clear();
        let Some(read) = self.shown().cloned() else {
            return (None, Code::NoFile);
        };
        let position = self.position_in(&read);
        let file = position.and_then(|position| read.file(position));
        let at = file.map(|file| file.row);
        self.laid_out += 1;
        let key = DiffKey(self.laid_out);
        let code = match self.options.scope {
            _ if read.count() == 0 && read.changes() < 2 => Code::NoFile,
            DiffScope::OneFile => {
                let (Some(position), Some(file)) = (position, file) else {
                    return (None, Code::NoFile);
                };
                let fold = self.fold_of(&read, position);
                Code::File(Arc::new(view::diff_view(
                    file,
                    read.news_of(position),
                    self.layout(),
                    fold,
                    key,
                )))
            }
            DiffScope::AllFiles => {
                self.jumps += 1;
                let starts_at = self
                    .went_to_in(&read)
                    .map_or(At::Change(self.change_here()), At::File);
                let folds = self.folds_in(&read);
                Code::AllFiles(AllFiles::new(
                    Arc::clone(&read),
                    self.subject.changes().into(),
                    self.layout(),
                    folds,
                    starts_at,
                    self.jumps,
                    key,
                ))
            }
        };
        (at, code)
    }

    /// The file tree of `read`, with the folders I collapsed collapsed.
    fn tree_of(&self, read: &ReadFiles) -> TreeView {
        read.tree(|folder: &FolderView| {
            self.folder_in_its_repository(read, &folder.path)
                .and_then(|folder| self.folders.get(&folder).copied())
                .unwrap_or(Fold::Expanded)
        })
    }

    /// What names the folder at `path` of the tree of `read` whatever row shows it: its change, and its path in the
    /// repository of that one.
    fn folder_in_its_repository(
        &self,
        read: &ReadFiles,
        path: &FolderPath,
    ) -> Option<(FolderOwner, FolderPath)> {
        let (change, path) = read.folder_in_repository(path)?;
        let change = self.subject.changes().get(change)?.clone();
        Some((FolderOwner::Change(change), path))
    }

    /// Works out which rows of the file tree are in sight, and leaves the rest of what the window shows as it is.
    fn renew_the_tree(&mut self) {
        let Some(read) = self.shown().cloned() else {
            return;
        };
        let tree = self.tree_of(&read);
        if let ChangeView::Files(files) = &mut self.view {
            files.tree = tree;
        }
    }

    /// Expands every folder at the side that holds the file at `position` among the listed files of `read`, so that its
    /// row is in sight.
    fn reveal(&mut self, read: &ReadFiles, position: usize) {
        let Some((change, path)) = self.in_its_repository(read, position) else {
            return;
        };
        let owner = FolderOwner::Change(change);
        let path = path.as_str();
        let around = path.match_indices('/').map(|(end, _)| &path[..end]);
        let mut expanded = false;
        for folder in around.chain([""]) {
            let folder = (owner.clone(), FolderPath::new(folder));
            if self
                .folders
                .get(&folder)
                .is_some_and(|it| it.is_collapsed())
            {
                self.folders.remove(&folder);
                expanded = true;
            }
        }
        if expanded {
            self.renew_the_tree();
        }
    }

    /// Collapses the folder at `path` of the tree at the side, or expands it when it is collapsed.
    fn toggle_folder(&mut self, path: &FolderPath) {
        let tree = &self.side.tree;
        let is_it = |row: &TreeRow| matches!(row, TreeRow::Folder(folder) if folder.path == *path);
        let Some(row) = tree.rows.iter().position(is_it) else {
            return;
        };
        let owner = match self.side.listing {
            Listing::Files => self.beside.owner_of(path),
            Listing::Changed => self
                .shown()
                .and_then(|read| self.folder_in_its_repository(read, path)),
        };
        let Some(folder) = owner else {
            return;
        };
        // One that a collapsed folder holds is not drawn, and is as I left it.
        let fold = match tree.shown.binary_search(&row) {
            Ok(sight) => tree.in_sight(sight).map(|(_, fold)| fold),
            Err(_) => self.folders.get(&folder).copied(),
        };
        self.folders
            .insert(folder, fold.unwrap_or(Fold::Expanded).toggled());
        self.renew_the_tree();
    }

    /// Collapses the folder of the file I am at, or expands the collapsed folder that holds it out of sight.
    fn toggle_folder_of_file(&mut self) {
        let tree = &self.side.tree;
        let Some(at) = self.side.at else {
            return;
        };
        let in_sight = tree.sight_of(at).and_then(|sight| tree.in_sight(sight));
        let folder = match in_sight {
            Some((TreeRow::Folder(holder), _)) => Some(holder.path.clone()),
            Some((TreeRow::File(_) | TreeRow::Unchanged(_), _)) | None => {
                tree.holder_of(at).cloned()
            }
        };
        if let Some(folder) = folder {
            self.toggle_folder(&folder);
        }
    }

    /// Selects the file at `path`, which did not change, and brings its row in sight.
    fn select_unchanged(&mut self, path: FilePath) -> Option<ChangeEvent> {
        for folder in self.beside.collapsed_around(&path, &self.folders) {
            self.folders.insert(folder, Fold::Expanded);
        }
        self.beside.choose(Listing::Files);
        self.beside.mark(path);
        self.show_the_tree(FileTree::Shown)
    }

    /// Lists only the files that changed, or every file when only those are listed.
    fn toggle_the_listing(&mut self) -> Option<ChangeEvent> {
        let only_changed =
            self.side.listing == Listing::Changed && self.options.file_tree == FileTree::Shown;
        self.beside.choose(match only_changed {
            true => Listing::Files,
            false => Listing::Changed,
        });
        self.show_the_tree(FileTree::Shown)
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
            ChangeCommand::SelectFile { path } => {
                self.beside.unmark();
                self.shows = InChanges::TheCode;
                self.chose_a_file = !self.is_in_front();
                self.list_the_file(&path);
                self.go_to(path, Jumping::ToTheFile);
                return Some(ChangeEvent::FileChosen);
            }
            ChangeCommand::InView { path } => {
                if self.options.scope == DiffScope::AllFiles {
                    self.go_to(path, Jumping::Stays);
                }
            }
            ChangeCommand::ChangeInView { change } => self.come_to_no_files(change),
            ChangeCommand::WholeInSight { changes } => {
                self.in_sight = changes;
                if self.code_is_in_sight() {
                    self.see_what_is_in_sight();
                }
            }
            ChangeCommand::LayOut { style } => {
                self.keeping_the_layout(|change| change.diff_style = style);
            }
            ChangeCommand::ToggleLayout => {
                let style = match self.layout() {
                    Layout::Unified => DiffStyle::Split,
                    Layout::Split => DiffStyle::Unified,
                };
                self.keeping_the_layout(|change| change.diff_style = style);
            }
            ChangeCommand::ToggleFold => {
                if let Some((_, path)) = self.at() {
                    self.toggle_fold(path);
                }
            }
            ChangeCommand::ToggleFoldOf { path } => self.toggle_fold(path),
            ChangeCommand::ToggleWhole => {
                let read = self.shown()?;
                let position = self.position_in(read)?;
                return self.toggle_whole(position, None);
            }
            ChangeCommand::ToggleWholeAt { row } => {
                let ChangeView::Files(files) = &self.view else {
                    return None;
                };
                let position = match &files.code {
                    Code::NoFile => return None,
                    Code::File(_) => self.position_in(self.shown()?)?,
                    Code::AllFiles(all) => all.row(row)?.file()?,
                };
                return self.toggle_whole(position, Some(row + 1));
            }
            ChangeCommand::ToggleFolder { path } => self.toggle_folder(&path),
            ChangeCommand::ToggleFolderOfFile => self.toggle_folder_of_file(),
            ChangeCommand::SelectUnchanged { path } => return self.select_unchanged(path),
            ChangeCommand::List { listing } => self.beside.choose(listing),
            ChangeCommand::ToggleListing => return self.toggle_the_listing(),
            ChangeCommand::ToggleFileTree => {
                return self.show_the_tree(self.options.file_tree.toggled());
            }
            ChangeCommand::Sideways { by } => {
                self.sideways = self.sideways.saturating_add_signed(by);
            }
            ChangeCommand::ZoomIn => return self.zoom(self.options.zoom.larger()),
            ChangeCommand::ZoomOut => return self.zoom(self.options.zoom.smaller()),
            ChangeCommand::ZoomRound => return self.zoom(self.options.zoom.next_round()),
            ChangeCommand::ZoomReset => return self.zoom(Zoom::ACTUAL),
            ChangeCommand::ToggleScope => return self.show_files(self.options.scope.toggled()),
            // That I did something is all there is to it.
            ChangeCommand::Scrolled => {}
            ChangeCommand::Show { shows } => self.list(shows),
            ChangeCommand::ToggleNew => self.list(self.shows().toggled()),
            ChangeCommand::MarkSeen => self.mark_seen()?,
            ChangeCommand::ToggleViewed => self.toggle_viewed()?,
            ChangeCommand::ToggleViewedOf { path } => self.toggle_viewed_at(&path)?,
            ChangeCommand::Press { at, press } => self.press(at, press),
            ChangeCommand::Drag { to } => self.select(|selection| match selection.gesture() {
                Gesture::Dragging => Some(selection.to(to)),
                Gesture::Done => Some(selection),
            }),
            ChangeCommand::Release => self.release(),
            ChangeCommand::SelectAll => self.select_all(),
            ChangeCommand::Copy => return self.copy(),
            ChangeCommand::EndSelection => self.select(|_| None),
            // Doing anything says it.
            ChangeCommand::SeeTheFieldClosed => {}
            ChangeCommand::Stamp { kind } => {
                return self.stamping.draft(self.there(), Does::Stamp(kind));
            }
            ChangeCommand::TakeOff => return self.stamping.draft(self.there(), Does::TakeOff),
            ChangeCommand::WriteWords => return self.stamping.write_words(self.there()),
            ChangeCommand::WordsTyped { words } => self.stamping.words_typed(words),
            ChangeCommand::KeepWords => self.stamping.keep_the_words(),
            ChangeCommand::LeaveWords => self.stamping.leave_the_words(),
            ChangeCommand::ToggleOverview => match self.shows {
                InChanges::TheOverview { .. } => self.shows = InChanges::TheCode,
                InChanges::TheCode if self.has_an_overview() => self.open_the_overview(),
                InChanges::TheCode => {}
            },
            ChangeCommand::LeaveTheOverview => {
                let before = match &mut self.shows {
                    InChanges::TheOverview { came_from } => came_from.pop(),
                    InChanges::TheCode => None,
                };
                match before {
                    Some(change) => return Some(self.going_to(change, None)),
                    None => self.shows = InChanges::TheCode,
                }
            }
            ChangeCommand::GoToTheStack => {
                if self.has_a_stack() {
                    self.open_the_overview();
                    return self.run_in_the_overview(OverviewCommand::GoToStack);
                }
            }
            ChangeCommand::InTheOverview(command) => return self.run_in_the_overview(command),
            ChangeCommand::LayOutTheOverview { layout } => {
                if self.options.overview != layout {
                    self.options.overview = layout;
                    return Some(ChangeEvent::OptionsChanged(self.options));
                }
            }
            ChangeCommand::OpenChangesOn { opens_on } => {
                if self.options.opens_on != opens_on {
                    self.options.opens_on = opens_on;
                    return Some(ChangeEvent::OptionsChanged(self.options));
                }
            }
            ChangeCommand::ChooseStamp { change, number } => {
                self.choose(&change, number);
            }
            ChangeCommand::Send => {
                let row = self.subject.row();
                self.stamping.send(row, self.subject.changes());
            }
            ChangeCommand::InTheList(command) => return self.run_in_the_list(command),
            ChangeCommand::Finishing(command) => return self.run_in_the_review(command),
            ChangeCommand::Speak => return Some(self.stamping.speak()),
            ChangeCommand::OpenRing { on, opens } => match self.ring_about(on) {
                Ok(about) => self.stamping.open_ring(opens, about),
                Err(NoRing::NotAllThere) => return Some(ChangeEvent::Say(words::no_ring())),
                Err(NoRing::NothingToChange) => {}
            },
            ChangeCommand::Answer(command) => return self.run_on_an_answer(command),
            ChangeCommand::Ring(input) => {
                let command = self.stamping.in_the_ring(input)?;
                return self.run(command);
            }
        }
        None
    }

    /// I let go of the mouse. A click on the part of a line that a stamp is on chooses that stamp.
    fn release(&mut self) {
        let is_dragged = |it: &Selection| it.gesture() == Gesture::Dragging;
        let Some(files) = self.showing_code() else {
            return;
        };
        let Some(selection) = files.selection.filter(is_dragged) else {
            return;
        };
        let selection = selection.with(Gesture::Done);
        files.selection = Some(selection);
        if !selection.is_empty() {
            return;
        }
        let there = stamps::stamp_at(files, selection.head());
        let there = there.map(|stamp| (stamp.change.clone(), stamp.number));
        if let Some((change, number)) = there {
            self.choose(&change, number);
        }
    }

    /// Selects what the stamp `number` of `change` is on.
    fn choose(&mut self, change: &ChangeRef, number: u32) -> Option<()> {
        let place = stamps::choose(self.showing_code()?, change, number)?;
        let there = self.there();
        self.stamping.choose(there.ok(), place);
        Some(())
    }

    fn run_in_the_list(&mut self, command: ListCommand) -> Option<ChangeEvent> {
        match command {
            ListCommand::Choose | ListCommand::TakeOff | ListCommand::WriteWords
                if self.stamping.has_another_under_me() => {}
            ListCommand::Toggle if self.stamping.is_listed() => self.stamping.close_the_list(),
            ListCommand::Toggle => {
                let row = self.subject.row().cloned();
                if let Some(row) = row.filter(|_| self.is_in_front()) {
                    self.stamping.open_the_list(row);
                }
            }
            ListCommand::Close => self.stamping.close_the_list(),
            ListCommand::Next => self.step_in_the_list(Toward::Next),
            ListCommand::Previous => self.step_in_the_list(Toward::Previous),
            ListCommand::Choose => return self.choose_in_the_list(),
            ListCommand::ChooseAt(at) => {
                self.stamping.be_at(at);
                return self.choose_in_the_list();
            }
            ListCommand::TakeOff => self.stamping.take_off_in_the_list(),
            ListCommand::AskAgain(at) => {
                self.stamping.be_at(at);
                self.stamping.take_off_in_the_list();
            }
            ListCommand::WriteWords => return self.stamping.write_in_the_list(),
            ListCommand::SendTo(session) => {
                if let Some(row) = self.subject.row() {
                    self.stamping.send_to(row, session);
                }
            }
            ListCommand::Nothing => {}
        }
        None
    }

    fn step_in_the_list(&mut self, toward: Toward) {
        if let Some(list) = &self.stamps.list {
            self.stamping.step(&list.rows, toward);
        }
    }

    /// Goes to the code of the row that I am at in the list, and closes that. The file is opened whole when its diff does
    /// not have that code.
    fn choose_in_the_list(&mut self) -> Option<ChangeEvent> {
        let (change, thread) = match self.stamping.at_in_the_list()?.clone() {
            ListAt::Resolved => {
                self.stamping.toggle_the_resolved();
                return None;
            }
            ListAt::Thread { change, thread } => (change, thread),
        };
        let it = self.stamping.thread(&change, thread)?;
        let number = it.thread.comment.number;
        let is_on_the_code = StampView::of(&change, it).is_some();
        let path = path_of(it);
        let at = self.subject.changes().iter().position(|it| *it == change)?;
        let all = self.all.clone()?;
        let in_the_tree = all
            .position_in(at, &path)
            .and_then(|position| all.file(position));
        if let Some(file) = in_the_tree {
            self.list_the_file(&file.view.path);
        }
        let read = self.shown().cloned()?;
        let Some(position) = read.position_in(at, &path) else {
            return Some(ChangeEvent::Say(words::no_code_of_it(&path)));
        };
        self.stamping.close_the_list();
        if self.fold_of(&read, position).is_collapsed() {
            self.folds.insert((change.clone(), path), Fold::Expanded);
            self.renew_the_code(Jumping::Stays);
        }
        if let Some(listed) = read.file(position).map(|file| file.view.path.clone()) {
            self.go_to(listed, Jumping::ToTheFile);
        }
        let came = self.came_to_another();
        if !is_on_the_code {
            return came;
        }
        self.goes_to = Some((change.clone(), number));
        if self.go_on_to_the_stamp().is_some() {
            return came;
        }
        let is_whole = read.file(position).is_some_and(|it| it.extent.is_whole());
        match is_whole {
            true => came,
            false => self.toggle_whole(position, None).or(came),
        }
    }

    /// Selects the stamp that I want to see, once the code has it.
    fn go_on_to_the_stamp(&mut self) -> Option<()> {
        let (change, number) = self.goes_to.clone()?;
        if let ChangeView::Files(files) = &mut self.view {
            self.stamping.show(self.subject.changes(), files);
        }
        self.choose(&change, number)?;
        self.goes_to = None;
        let row = self.there().ok()?.rows.start;
        self.stamping.acts_on(row);
        self.open_the_answer(&change, number);
        Some(())
    }

    fn view_of_the_stamps(&mut self) -> StampsView {
        let changes = self.subject.changes();
        let named = changes.iter().zip(names(changes)).enumerate();
        let on_changes = named.map(|(at, (change, name))| {
            // The order of the files is asked for by the rows of the list alone. It has the stamps of every file, and not of
            // the listed ones alone.
            let read = self.all.as_ref().filter(|_| self.stamping.is_listed());
            let files = read.map_or_else(Vec::new, |read| {
                let files = read.of_change(at).filter_map(|file| read.file(file));
                files
                    .map(|file| file.view.path_in_repository.clone())
                    .collect()
            });
            let held = self.held.get(change);
            let missing = held.and_then(|held| held.listings().err());
            ShownChange {
                change: change.clone(),
                name,
                files,
                missing,
            }
        });
        let on_changes: Vec<_> = on_changes.collect();
        self.stamping.view(self.subject.row(), &on_changes)
    }

    /// What I selected, or the marked line.
    fn selected(&self) -> Option<Selection> {
        match &self.view {
            ChangeView::Files(files) => files.selection,
            _ => None,
        }
    }

    /// What the ring is about that I open on `on`: what I selected when I press on that, and else what a click there selects.
    fn ring_about(&mut self, on: RingOn) -> Result<RingAbout, NoRing> {
        match on {
            RingOn::Row { change, thread } => {
                let row = self.stamping.row_for_a_ring(change, thread);
                return row.ok_or(NoRing::NothingToChange);
            }
            RingOn::Code(at) if self.is_selected(at) => self.stamping.keep_the_words(),
            RingOn::Code(at) => {
                self.stamping.keep_the_words();
                self.press(at, Press::Place);
                self.release();
            }
            RingOn::Stamp { change, number } => {
                self.stamping.keep_the_words();
                // What was selected before is not what I pressed on.
                self.choose(&change, number).ok_or(NoRing::NotAllThere)?;
            }
        }
        let selected = self.selected().map(RingAbout::Code);
        selected.ok_or(NoRing::NothingToChange)
    }

    /// Whether `at` is in code that I selected.
    fn is_selected(&self, at: CodePoint) -> bool {
        let side = at.side.in_layout(self.layout());
        // The end of a line is of no concern: past it is on it, when the next line is selected too.
        let columns = self
            .selected()
            .and_then(|it| it.columns_on(at.row, side, usize::MAX));
        columns.is_some_and(|it| it.contains(&at.column))
    }

    /// Where a stamp would be now.
    fn there(&self) -> Result<There, NoPlace> {
        let ChangeView::Files(files) = &self.view else {
            return Err(NoPlace::NoCode);
        };
        let selection = files.selection.ok_or(NoPlace::NoCode)?;
        let there = stamps::place_of(&files.code, selection)?;
        let change = there.change.or_else(|| self.on.clone());
        let change = change.ok_or(NoPlace::NoCode)?;
        let head = self.held.get(&change).and_then(Held::head);
        let spot = Spot {
            head: head.ok_or(NoPlace::NoCode)?.to_owned(),
            path: there.path,
            place: there.place,
            change,
        };
        Ok(There {
            at: self.stamping.on_what_i_chose(spot, &files.code, selection),
            rows: there.rows,
            selection,
        })
    }

    /// The files that the window shows, when it shows the code of a change.
    fn showing_code(&mut self) -> Option<&mut FilesView> {
        match &mut self.view {
            ChangeView::Files(files) if !matches!(files.code, Code::NoFile) => Some(files),
            _ => None,
        }
    }

    /// Selects what the field for my words is on, when that is still the same place in the code as it is laid out now.
    fn select_what_i_write_on(&mut self) {
        let Some(at) = self.stamping.writes_on().cloned() else {
            return;
        };
        let Some(files) = self.showing_code() else {
            return;
        };
        if files.selection.is_some() {
            return;
        }
        let selection = stamps::selects(&files.code, &at.change, &at.path, &at.place);
        // In two columns a selection is on one side alone.
        files.selection = selection.filter(|selection| {
            stamps::place_of(&files.code, *selection).is_ok_and(|it| it.place == at.place)
        });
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
            Code::AllFiles(all) => all.rows(),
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
    fn zoom(&mut self, zoom: Zoom) -> Option<ChangeEvent> {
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
            Code::AllFiles(_) => (read.widest(), read.widest_gutter()),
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
        let Some((change, path)) =
            listed.and_then(|position| self.in_its_repository(&read, position))
        else {
            return;
        };
        self.on = Some(change);
        self.file = Some(path);
        let Some((position, file)) =
            listed.and_then(|position| Some((position, read.file(position)?)))
        else {
            return;
        };
        self.reveal(&read, position);
        let jumps = self.jumps + 1;
        let ChangeView::Files(files) = &mut self.view else {
            return;
        };
        let Code::AllFiles(all) = &mut files.code else {
            // Another file alone shows from the start of its lines.
            self.sideways = 0;
            self.renew_the_code(jumping);
            return;
        };
        all.set_at(Place::File(position));
        files.at = Some(file.row);
        if jumping == Jumping::ToTheFile {
            all.jump_to_at(jumps);
            self.jumps = jumps;
            // The view says what is in sight there.
            self.in_sight.clear();
        }
    }

    /// I am at `change` of the shown row among every file, which has no files to show. The code stays where I scrolled.
    fn come_to_no_files(&mut self, change: ChangeRef) {
        let here = self.subject.changes().iter().position(|it| *it == change);
        let ChangeView::Files(files) = &mut self.view else {
            return;
        };
        let (Some(here), Code::AllFiles(all)) = (here, &mut files.code) else {
            return;
        };
        if self
            .shown
            .as_ref()
            .is_some_and(|read| !read.of_change(here).is_empty())
        {
            return;
        }
        all.set_at(Place::NoFiles(here));
        files.at = None;
        self.on = Some(change);
        self.file = None;
    }

    /// Goes to the start of the change I am at, one of several of the shown row.
    fn go_to_the_change(&mut self) {
        self.file = None;
        if self.options.scope == DiffScope::OneFile {
            self.sideways = 0;
        }
        if let Some(read) = self.shown().cloned()
            && let Some(position) = self.position_in(&read)
        {
            self.reveal(&read, position);
        }
        self.renew_the_code(Jumping::ToTheFile);
    }

    /// Shows the lines of the file at `path` of the shown row, or hides them when they are shown.
    /// Among every file, the code scrolls to the head of the file I am at, whose lines may be the ones above what I
    /// see; a file further down moves nothing that I see.
    fn toggle_fold(&mut self, path: FilePath) {
        let Some(read) = self.shown().cloned() else {
            return;
        };
        let Some(position) = read.position_of(&path) else {
            return;
        };
        let Some(file) = self.in_its_repository(&read, position) else {
            return;
        };
        let fold = self.fold_of(&read, position).toggled();
        self.folds.insert(file, fold);
        let at = self.position_in(&read) == Some(position);
        match (at, self.options.scope) {
            (true, _) => self.renew_the_code(Jumping::ToTheFile),
            (false, DiffScope::AllFiles) => self.renew_the_code(Jumping::Stays),
            // The code shows another file alone: this one shows as I left it when I go to it.
            (false, DiffScope::OneFile) => {}
        }
    }
}

/// What names what the window says of the whole of `file`.
fn about_the_whole_of((change, path): &(ChangeRef, FilePath)) -> ToastSubject {
    ToastSubject::new(format!("whole-file:{change}:{path}"))
}

/// What the repository of each of `changes` is called among the others: by its name, with its owner when another has the
/// same name, and with the branch too when that is of the same owner.
fn names(changes: &[ChangeRef]) -> Vec<String> {
    let short = |change: &ChangeRef| change.repository.name().to_owned();
    let with_owner =
        |change: &ChangeRef| format!("{}/{}", change.repository.owner(), change.repository.name());
    let is_alone = |mine: &str, called: &dyn Fn(&ChangeRef) -> String| {
        changes.iter().filter(|other| called(other) == mine).count() == 1
    };
    let name = |change: &ChangeRef| {
        let ways: [&dyn Fn(&ChangeRef) -> String; 2] = [&short, &with_owner];
        ways.into_iter()
            .map(|called| (called(change), called))
            .find(|(name, called)| is_alone(name, called))
            .map_or_else(
                || format!("{} {}", with_owner(change), change.branch),
                |(name, _)| name,
            )
    };
    changes.iter().map(name).collect()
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
