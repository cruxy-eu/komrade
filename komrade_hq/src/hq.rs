//! The app as one state: its features side by side, and the one place that says what each tells the others.
//!
//! A feature of the app is a crate of its own, and names no other. This module is their composition root:
//! [`Hq`] holds the shell and every feature, hands each input to whom it concerns, and routes what a feature
//! says happened to the inputs of the others, in [`route`].
//! It decides nothing else: what a feature does with an input is the feature's.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use std::time::Duration;

use chrono::TimeDelta;
use komrade_control_api::StreamMessage;
use komrade_hq_change::overview::{self, OverviewView};
use komrade_hq_change::{
    Agents, ChangeCommand, ChangeEvent, ChangeHead, ChangeInput, ChangeMark, ChangeMessage,
    ChangeState, ChangeView, FileTree, FilesMessage, FinishingView, MarkWas, NotMarked, NotRead,
    NotWritten, Operation, OverviewLayout, SideView, StampsView, StepNews, Subject, Write, Wrote,
};
use komrade_hq_inbox::{
    AdditionOutcome, AdoptionOutcome, Asked, EndOutcome, InboxCommand, InboxEvent, InboxInput,
    InboxMessage, InboxState, InboxView, QuestionView, SessionOfThen, SessionsMessage, Toward,
    WorkspaceEnd,
};
use komrade_hq_journal::{
    JournalCommand, JournalEvent, JournalInput, JournalMessage, JournalState, JournalView, Sight,
};
use komrade_hq_mail::replies::{Came, Replies, RepliesEvent, RepliesInput, RequestNumber};
use komrade_hq_mail::{
    MailCommand, MailEvent, MailInput, MailMessage, MailState, MailView, QuestionId,
    Shown as MailShown,
};
use komrade_hq_prose::WebPage;
use komrade_hq_questions::{
    Distance, QuestionsCommand, QuestionsEvent, QuestionsInput, QuestionsMessage, QuestionsState,
    QuestionsView, Shown, Stands,
};
use komrade_hq_shell::{
    Area, Attention, ChangeRef, Connection, EndsWithIt, Failure, FilePath, Focus, History, KeyLine,
    LayoutAnswer, LayoutMessage, LayoutRequest, Offer, Over, PALETTE_KEYS, PANES_BY_ARROW, Page,
    PaletteCommand, PaletteView, Panel, Refreshing, Refusal, Room, RowId, Screen, SelectedBy,
    SentBy, SessionMenuView, SessionName, SessionStart, Shell, ShellCommand, ShellEffect,
    ShellInput, ShownToast, StartAnswer, Step, Stream, TABS_BY_PLACE, Tab, TabCommand, TabsEvent,
    TabsView, Timestamp, Toast, ToastSubject, ToastTone, TypedIn, UnreadCounts, bound_to,
    command_for, is_a_first_key, key_lines, offered, repeats,
};
use komrade_hq_start::{
    NoAnswer, Outcome, Places, Question, StartCommand, StartEvent, StartInput, StartState,
    StartView,
};
use komrade_hq_terminal::{
    AttachId, KeysAt, Palette, Size, SizeWeight, TerminalCommand, TerminalConfig, TerminalEvent,
    TerminalInput, TerminalState, TerminalsView, WhenDown,
};
use komrade_kernel::{Repository, SafehouseId, SessionId, WorkspaceAddress};
use komrade_questions_client::ReadLog;
use komrade_review_client::{FileAtHead, ItemText, ReadItemText};
use komrade_start_api::Runs;
use komrade_walkie_talkie_client::{
    ListMessages, ListSafehouses, MailText, Mark, MessageId, Scope,
};
use komrade_workspaces_client::{
    BranchesToStartFrom, Consent, ListBranches, Proposals, ProposeWorkspace, StartWorkspace,
};

use crate::factories::{
    Factories, FactoriesCommand, FactoriesEvent, FactoriesInput, FleetMessage, SwitchView,
};
use crate::fronts::{Fronts, LeftInFront};
use crate::recent::{Opening, RecentlyOpened};
use crate::settings::Settings;
use crate::undoing::{self, HistoryCommand};
use crate::unread;

/// What reaches the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// The window is on the screen.
    WindowOpened,
    /// The window came to the front.
    WindowActivated,
    /// Another window, or another app, came to the front.
    WindowLeft,
    /// Something I did, by a key or a click.
    Command(Command),
    /// The stream of review brought a message.
    Review(InboxMessage),
    /// The stream of review did not open. The tasks try again, and say so each time.
    StreamRefused(Refusal),
    /// The stream of review ended after it was open.
    StreamEnded,
    /// The stream of the sessions brought a message.
    Sessions(SessionsMessage),
    /// The stream of the sessions did not open. The tasks try again, and say so each time.
    SessionsRefused(Refusal),
    /// The stream of the sessions ended after it was open.
    SessionsEnded,
    /// The stream of the fleet brought a message.
    Fleet(FleetMessage),
    /// The stream of the fleet did not open. The tasks try again, and say so each time.
    FleetRefused(Refusal),
    /// The stream of the fleet ended after it was open.
    FleetEnded,
    /// The stream of my mailbox brought a message.
    Mail(MailMessage),
    /// The stream of my mailbox did not open. The tasks try again, and say so each time.
    MailRefused(Refusal),
    /// The stream of my mailbox ended after it was open.
    MailEnded,
    /// What the streams of the messages say, and the answers to what the mail asked and told.
    Messages(MailInput),
    /// What agents ask me, and what I decided.
    Questions(QuestionsInput),
    /// The stream of what agents ask me brought a message.
    QuestionsSaid(QuestionsMessage),
    /// The stream of what agents ask me did not open. The tasks try again, and say so each time.
    QuestionsRefused(Refusal),
    /// The stream of what agents ask me ended after it was open.
    QuestionsEnded,
    /// The stream of the journal brought a message.
    Journal(JournalMessage),
    /// The stream of the journal did not open. The tasks try again, and say so each time.
    JournalRefused(Refusal),
    /// The stream of the journal ended after it was open.
    JournalEnded,
    /// What came of a reply that I sent.
    Replies(RepliesInput),
    /// The stream of how the tabs of the workspaces are laid out brought a message.
    Layouts(LayoutMessage),
    /// That stream did not open. The tasks try again, and say so each time.
    LayoutsRefused(Refusal),
    /// That stream ended after it was open.
    LayoutsEnded,
    /// What came of [`Effect::ChangeLayout`] in `workspace`.
    LayoutAnswered {
        workspace: WorkspaceAddress,
        answer: LayoutAnswer,
    },
    /// The stream of `change` brought a message. A message is far larger than any other input, so it is kept
    /// apart.
    Change {
        change: ChangeRef,
        message: Box<ChangeMessage>,
    },
    /// The stream of `change` did not open. The tasks try again, and say so each time, unless the daemon does not
    /// know the change or serves no such stream.
    ChangeRefused { change: ChangeRef, refusal: Refusal },
    /// The stream of `change` ended after it was open.
    ChangeEnded { change: ChangeRef },
    /// What the stream of the inbox or of a change brought, or how it stands, while it was followed with `unread` as the head
    /// that counts. It may wait here while I have another one count: then it is about nothing that is followed now.
    With {
        unread: UnreadCounts,
        said: Box<Input>,
    },
    /// The stream of the files of the worktree at `worktree` brought a message.
    Files {
        worktree: String,
        message: Box<FilesMessage>,
    },
    /// The stream of the files of the worktree at `worktree` is not open. The tasks try again, and say so each time.
    FilesRefused { worktree: String, refusal: Refusal },
    /// What came of [`Effect::ReadFile`]: what `head` has at `path`, or why nobody says it.
    FileRead {
        change: ChangeRef,
        head: String,
        path: FilePath,
        read: Result<FileAtHead, NotRead>,
    },
    /// What came of [`Effect::Draft`]: what review did, or why it did nothing.
    Drafted(Result<Wrote, NotWritten>),
    /// What came of [`Effect::MarkChange`]: what was there before, or why there is no mark. The mark comes on the stream of the
    /// change.
    Marked(Result<MarkWas, NotMarked>),
    /// What came of adding `repository` to `workspace`, which [`Effect::AddRepository`] asked for.
    Addition {
        workspace: WorkspaceAddress,
        repository: Repository,
        outcome: AdditionOutcome,
    },
    /// What came of ending `workspace`, which [`Effect::EndWorkspace`] asked for.
    WorkspaceEnded {
        workspace: WorkspaceAddress,
        outcome: EndOutcome,
    },
    /// What came of adopting the worktree of `row`, which [`Effect::AdoptWorktree`] asked for.
    Adoption {
        row: RowId,
        outcome: AdoptionOutcome,
    },
    /// The answer to [`Effect::AskPlaces`], or why there is none.
    Places {
        question: Question,
        answer: Result<Places, String>,
    },
    /// The answer to [`Effect::AskBranches`], or why there is none.
    Branches {
        question: Question,
        answer: Result<BranchesToStartFrom, NoAnswer>,
    },
    /// The answer to [`Effect::AskProposals`], or why there is none.
    Proposals {
        question: Question,
        answer: Result<Proposals, NoAnswer>,
    },
    /// The answer to [`Effect::ReadItemText`], or why there is none.
    ItemText {
        question: Question,
        answer: Result<ItemText, String>,
    },
    /// What came of [`Effect::StartWorkspace`] or [`Effect::StartSession`].
    WorkStarted {
        question: Question,
        outcome: Outcome,
    },
    /// What came of [`Effect::StartInTabs`].
    StartAnswered {
        start: SessionStart,
        answer: StartAnswer,
    },
    /// What came of [`Effect::AskWhatEnds`].
    Closes {
        session: SessionName,
        ends: EndsWithIt,
    },
    /// What came of [`Effect::EndSession`]: it ended, or why it did not.
    EndAnswered {
        session: SessionName,
        answer: Result<(), Failure>,
    },
    /// What came of [`Effect::OpenSession`]: my terminal shows it, or why it does not.
    TerminalAnswered {
        session: SessionName,
        answer: Result<(), Failure>,
    },
    /// The moment came that [`Hq::wakes_at`] named.
    TimePassed,
    /// The code has room for `columns` columns of its font.
    CodeResized { columns: u32 },
    /// The main area, between the list and the files, is this large.
    Resized(Room),
    /// What reaches the terminals of the sessions: what their streams say, and what I type and do in
    /// the ones in sight.
    Terminal(TerminalInput),
}

/// Something I did, as a command of the feature that runs it, or of the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Shell(ShellCommand),
    Inbox(InboxCommand),
    Change(ChangeCommand),
    /// Something I did in the terminal that I am at.
    Terminal(TerminalCommand),
    /// Something I did in the mail.
    Mail(MailCommand),
    /// Something I did with what agents ask me.
    Questions(QuestionsCommand),
    /// Something I did in the journal.
    Journal(JournalCommand),
    /// Something I did in the dialog that starts work.
    Start(StartCommand),
    /// Something I did with the switch of factories.
    Factories(FactoriesCommand),
    /// I take back what I set, or set it again.
    History(HistoryCommand),
    /// Something I did in the command palette.
    Palette(PaletteCommand),
}

impl Command {
    /// Whether I type with it, in a field of any feature.
    fn is_typing(&self) -> bool {
        match self {
            Self::Inbox(command) => command.is_typing(),
            Self::Change(command) => command.is_typing(),
            Self::Mail(command) => command.is_typing(),
            Self::Questions(command) => command.is_typing(),
            Self::Start(command) => command.is_typing(),
            Self::Palette(command) => command.is_typing(),
            Self::Shell(_)
            | Self::Journal(_)
            | Self::Terminal(_)
            | Self::Factories(_)
            | Self::History(_) => false,
        }
    }

    /// Who sends it. The views without an arm of their own send nothing by themselves.
    fn sent_by(&self) -> SentBy {
        match self {
            Self::Shell(command) => command.sent_by(),
            Self::Change(command) => command.sent_by(),
            Self::Mail(command) => command.sent_by(),
            Self::Journal(command) => command.sent_by(),
            Self::Inbox(_)
            | Self::Terminal(_)
            | Self::Questions(_)
            | Self::Start(_)
            | Self::Factories(_)
            | Self::History(_)
            | Self::Palette(_) => SentBy::Me,
        }
    }
}

/// How long `⏎` does nothing after it went back from the questions, where nothing was open any more.
const ENTER_RESTS_FOR: TimeDelta = TimeDelta::seconds(1);

/// What a key that I pressed does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pressed {
    Runs(Command),
    /// It is the first of two, and does something with the next one.
    Waits,
    /// I hold it down, and it did what it does when I pressed it.
    Done,
    Nothing,
}

/// Who took the key that I pressed last. While I hold it down, it is theirs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum LastKey {
    /// The app: it ran a command, or waits for the next key.
    Taken,
    /// Nobody here: it is text, or a key of whoever is around the window.
    #[default]
    Left,
}

/// The caption of the workspaces that I opened last, in the palette.
const OPENED_LAST: &str = "Opened last";

/// How many of those the palette lists.
const OPENED_LAST_LISTED: usize = 3;

/// What the tasks of the app do for its state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Open the stream of the inbox for the head `unread`, in the place of the one that is followed, and try until
    /// it opens. Each try that fails comes back as [`Input::StreamRefused`], and each message as [`Input::Review`].
    Follow { unread: UnreadCounts },
    /// Open the stream of the sessions, in the place of the one that is followed, and try until it opens. Each try
    /// that fails comes back as [`Input::SessionsRefused`], and each message as [`Input::Sessions`].
    FollowSessions,
    /// Open the stream of the fleet, in the place of the one that is followed, and try until it opens. Each try that
    /// fails comes back as [`Input::FleetRefused`], and each message as [`Input::Fleet`].
    FollowFleet,
    /// Open the stream of my mailbox, in the place of the one that is followed, and try until it opens. Each try that
    /// fails comes back as [`Input::MailRefused`], and each message as [`Input::Mail`].
    FollowMail,
    /// Follow the messages of each of these scopes, and of no other. The stream of one that is followed already stays open,
    /// and one that ends is opened again. What each says comes back as [`MailInput::Scope`].
    FollowMessages { scopes: BTreeSet<Scope> },
    /// Ask for `safehouse`, which I want to read. The answer comes back as [`MailInput::Found`], always.
    AskSafehouse {
        safehouse: SafehouseId,
        list: ListSafehouses,
    },
    /// Ask for messages of `safehouse`. The answer comes back as [`MailInput::Messages`], always: one that did not come is
    /// answered as not now.
    AskMessages {
        question: QuestionId,
        safehouse: SafehouseId,
        list: ListMessages,
    },
    /// Mark what I read. The answer comes back as [`MailInput::Marked`], always, as that of
    /// [`AskMessages`](Self::AskMessages) does.
    MarkMail {
        question: QuestionId,
        safehouse: SafehouseId,
        mark: Mark,
    },
    /// Send this reply to `message`. What comes of it comes back as [`Input::Replies`], always. The same request has the
    /// same ID each time, which no other window has.
    Reply {
        request: RequestNumber,
        message: MessageId,
        body: MailText,
    },
    /// Open the stream of what agents ask me, in the place of the one that is followed, and try until it opens. Each try that
    /// fails comes back as [`Input::QuestionsRefused`], and each message as [`Input::QuestionsSaid`].
    FollowQuestions,
    /// Open the stream of the journal, in the place of the one that is followed, and try until it opens. Each try that
    /// fails comes back as [`Input::JournalRefused`], and each message as [`Input::Journal`].
    FollowJournal,
    /// Let go of that stream.
    LetGoOfTheJournal,
    /// Read this of the decision log. What comes of it comes back as [`QuestionsInput::LogRead`], always.
    ReadLog(ReadLog),
    /// Read the code of this question of an agent. What comes of it comes back as [`QuestionsInput::CodeRead`], always.
    ReadCode(komrade_kernel::QuestionId),
    /// Delete this question for good. What comes of it comes back as [`QuestionsInput::CameOfDeleting`], always.
    DeleteQuestion(komrade_kernel::QuestionId),
    /// Ask whether this question of an agent is over. What comes of it comes back as [`QuestionsInput::LookedUp`], always.
    LookUp(komrade_kernel::QuestionId),
    /// Send this answer to a question of an agent. What comes of it comes back as [`QuestionsInput::Came`], always. The same
    /// answer may come again, and has to count once.
    Answer {
        question: komrade_kernel::QuestionId,
        given: Vec<komrade_questions_client::PartGiven>,
        /// The moment of the answer that this one takes the place of, when its agent was told that.
        instead_of: Option<Timestamp>,
    },
    /// Open the stream of how the tabs of the workspaces are laid out, in the place of the one that is followed, and try
    /// until it opens. Each try that fails comes back as [`Input::LayoutsRefused`], and each message as
    /// [`Input::Layouts`].
    FollowLayouts,
    /// Change how the tabs of a workspace are laid out. What comes of it comes back as [`Input::LayoutAnswered`].
    ChangeLayout(LayoutRequest),
    /// Ask review to ask its forges now.
    Refresh,
    /// Follow the stream of each of these changes, with the head `unread`, and of no other. One that is open with that
    /// head already stays open. It is how review learns which changes I look at. Each message comes back as
    /// [`Input::Change`], a try that fails as [`Input::ChangeRefused`], and the end of an open stream as
    /// [`Input::ChangeEnded`].
    LookAt {
        changes: Vec<ChangeRef>,
        unread: UnreadCounts,
    },
    /// Follow the files of each of these worktrees, and of no other, for as long as the daemon has them. The stream of one
    /// that is followed already stays open, and one that ends is opened again. Each message comes back as
    /// [`Input::Files`], and a try that fails as [`Input::FilesRefused`].
    FollowFiles { worktrees: Vec<String> },
    /// Set the read mark of `change` to `head`.
    MarkRead { change: ChangeRef, head: String },
    /// Ask review for the whole of the file at `path` of `change`, as its `head` has it. It comes back as
    /// [`Input::FileRead`].
    ReadFile {
        change: ChangeRef,
        head: String,
        path: FilePath,
    },
    /// Ask review to do this with what I write on the code. It comes back as [`Input::Drafted`].
    Draft(Write),
    /// Ask review to set or take back this mark on a change. It comes back as [`Input::Marked`].
    MarkChange(ChangeMark),
    /// Keep these settings in `hq.toml`, in the place of the ones that are kept.
    Keep(Settings),
    /// Keep the workspaces that I opened last, in the place of the ones that are kept.
    KeepRecentlyOpened(RecentlyOpened),
    /// Keep this of what is in front, [with](LeftInFront::with) what is kept of the other workspaces.
    KeepInFront(LeftInFront),
    /// Put `text` on the clipboard, in the place of what is there.
    Copy { text: String },
    /// Open `page` in the browser.
    OpenPage { page: WebPage },
    /// Hand the state the text that is on the clipboard, as [`TerminalInput::Paste`].
    Paste,
    /// Show `session` in my terminal, and bring the terminal to the front. What comes of it comes back as
    /// [`Input::TerminalAnswered`].
    OpenSession { session: SessionName },
    /// Start a session in a workspace that is there. What comes of it comes back as [`Input::StartAnswered`].
    StartInTabs(SessionStart),
    /// Ask what would end with `session`, whose tab I closed. It comes back as [`Input::Closes`].
    AskWhatEnds { session: SessionName },
    /// End `session`, and what runs in it. What comes of it comes back as [`Input::EndAnswered`].
    EndSession { session: SessionName },
    /// Follow the terminal of `session` until [`Effect::Detach`], and open its stream again when it breaks off. What it
    /// says comes back as [`TerminalInput::Stream`] of `attach`.
    Attach {
        attach: AttachId,
        session: SessionId,
        size: Size,
        weight: SizeWeight,
        when_down: WhenDown,
    },
    /// The window has another size for the terminal of `attach`, or counts for more or less.
    Resize {
        attach: AttachId,
        size: Size,
        weight: SizeWeight,
    },
    /// Write `bytes` to the terminal of `attach`.
    Write { attach: AttachId, bytes: Vec<u8> },
    /// Let go of `attach`. Its session runs on.
    Detach { attach: AttachId },
    /// Ask the workspaces to add `repository` to `workspace`. What comes of it comes back as [`Input::Addition`].
    AddRepository {
        workspace: WorkspaceAddress,
        repository: Repository,
    },
    /// Ask the workspaces to end `workspace`, and to lose what `consent` names alone. What comes of it comes back as
    /// [`Input::WorkspaceEnded`].
    EndWorkspace {
        workspace: WorkspaceAddress,
        end: WorkspaceEnd,
        consent: Consent,
    },
    /// Ask the workspaces to adopt the worktree at `directory`, under the name that they give it. What comes of it
    /// comes back as [`Input::Adoption`] of `row`.
    AdoptWorktree { row: RowId, directory: String },
    /// Ask which projects there are, with their folders. It comes back as [`Input::Places`].
    /// Each question about starting work is asked once `after` is over.
    AskPlaces { question: Question, after: Duration },
    /// Ask which branches a workspace can start from. It comes back as [`Input::Branches`].
    AskBranches {
        question: Question,
        list: ListBranches,
        after: Duration,
    },
    /// Ask what would be made of my words. It comes back as [`Input::Proposals`].
    AskProposals {
        question: Question,
        propose: ProposeWorkspace,
        after: Duration,
    },
    /// Do not ask the last [`Effect::AskProposals`] any more when it still waits, and do not wait for its answer.
    DropProposals,
    /// Ask review what a pull request or an issue says. It comes back as [`Input::ItemText`].
    ReadItemText {
        question: Question,
        read: ReadItemText,
    },
    /// Make this workspace, and start a session in it that runs `session`, or none. What comes of it all comes back as
    /// one [`Input::WorkStarted`].
    StartWorkspace {
        question: Question,
        start: Box<StartWorkspace>,
        session: Option<Runs>,
    },
    /// Start a session in `workspace`, which is at `directory`. What comes of it comes back as
    /// [`Input::WorkStarted`].
    StartSession {
        question: Question,
        workspace: WorkspaceAddress,
        directory: PathBuf,
        runs: Runs,
    },
    /// Scroll the inbox to the line that the keys are at.
    ShowSelected,
    /// Scroll the question in the Briefing by so much.
    ScrollBriefing(Distance),
    /// Scroll the code of the question that I am at by a step.
    ScrollCode(komrade_hq_questions::Sideways),
    /// Scroll what the question whether a workspace ends says above its answers.
    ScrollQuestion(Toward),
}

/// What a feature said happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Inbox(InboxEvent),
    Change(ChangeEvent),
    Terminal(TerminalEvent),
    Tabs(TabsEvent),
    Start(StartEvent),
    Factories(FactoriesEvent),
    Mail(MailEvent),
    Replies(RepliesEvent),
    Questions(QuestionsEvent),
    Journal(JournalEvent),
    /// This screen came to the front, and the place of the questions is there now.
    Screen {
        front: Screen,
        questions: Shown,
    },
    /// I pressed the button of a toast about this, which goes to what it says.
    ShowWhatIsSaid(ToastSubject),
    /// I took the toast about this away.
    Dismissed(ToastSubject),
}

/// An input of the shell or of one feature, or what the tasks of the app do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Routed {
    Shell(ShellInput),
    Inbox(InboxInput),
    Change(ChangeInput),
    Terminal(TerminalInput),
    Start(StartInput),
    Factories(FactoriesInput),
    Mail(MailInput),
    Replies(RepliesInput),
    Questions(QuestionsInput),
    Journal(JournalInput),
    /// What became of what I did, for the history.
    History(StepNews),
    /// The steps about these changes go out of the history.
    ForgetSteps(Vec<ChangeRef>),
    Task(Effect),
    /// Hand the terminals [`TerminalInput::Woke`] at this moment.
    WakeTheTerminals(Timestamp),
    /// Keep the settings as the shell and the features hold them now.
    Keep,
}

/// The keys go to a field, and nothing that I asked for before takes them from there.
fn goes_to_a_field(focus: Focus) -> Vec<Routed> {
    vec![
        Routed::Shell(ShellInput::Focused(focus)),
        Routed::Inbox(InboxInput::Typed),
    ]
}

/// What an event becomes: the inputs of the shell and of the features that it concerns.
///
/// Every event is named here, also the ones that concern nobody yet, so a new event does not compile until this
/// says what becomes of it.
pub fn route(event: Event) -> Vec<Routed> {
    match event {
        Event::Inbox(InboxEvent::Selected(selected)) => {
            let by = selected.as_ref().map_or(SelectedBy::Itself, |row| row.by);
            let of_the_row = selected.as_ref().map(|it| {
                let row = match it.changes.is_empty() {
                    true => it.row.clone(),
                    false => it.tile.clone(),
                };
                Routed::Change(ChangeInput::Worktrees {
                    row,
                    layout: it.layout,
                    worktrees: it.worktrees.clone(),
                })
            });
            let without = selected.as_ref();
            let without = without.map(|it| it.without_pull_request.clone());
            let (subject, codes) = match selected {
                None => (Subject::Nothing, BTreeMap::new()),
                Some(selected) if selected.changes.is_empty() => {
                    (Subject::Row { row: selected.row }, BTreeMap::new())
                }
                Some(selected) => {
                    let subject = Subject::Changes {
                        row: selected.tile,
                        changes: selected.changes,
                        at: selected.change,
                    };
                    (subject, selected.codes)
                }
            };
            let looked = subject.changes().to_vec();
            // The change shows what it holds of the row, and the window looks at each change of its tile.
            let shown = [
                Routed::Change(ChangeInput::Coded(codes)),
                Routed::Change(ChangeInput::WithoutPullRequest(without.unwrap_or_default())),
                Routed::Change(ChangeInput::Show { subject, by }),
                Routed::Shell(ShellInput::Looked(looked)),
            ];
            of_the_row.into_iter().chain(shown).collect()
        }
        Event::Inbox(InboxEvent::SearchEntered) => goes_to_a_field(Focus::Text),
        Event::Inbox(InboxEvent::SearchLeft) => {
            vec![Routed::Shell(ShellInput::Focused(Focus::Commands))]
        }
        Event::Inbox(InboxEvent::PageAsked { page, query }) => {
            vec![Routed::Shell(ShellInput::Open { page, query })]
        }
        Event::Inbox(InboxEvent::WorktreeChosen { row, directory }) => {
            vec![Routed::Task(Effect::AdoptWorktree { row, directory })]
        }
        Event::Inbox(InboxEvent::RepositoryChosen {
            workspace,
            repository,
        }) => vec![Routed::Task(Effect::AddRepository {
            workspace,
            repository,
        })],
        Event::Inbox(InboxEvent::QuestionOpened) => vec![Routed::Shell(ShellInput::DialogOpened)],
        Event::Inbox(InboxEvent::QuestionClosed) => vec![Routed::Shell(ShellInput::DialogClosed)],
        Event::Inbox(InboxEvent::QuestionClosedByItself) => {
            vec![Routed::Shell(ShellInput::DialogClosedByItself)]
        }
        Event::Inbox(InboxEvent::EndChosen {
            workspace,
            end,
            consent,
        }) => vec![Routed::Task(Effect::EndWorkspace {
            workspace,
            end,
            consent,
        })],
        Event::Inbox(InboxEvent::Say(toast)) => vec![Routed::Shell(ShellInput::Say(toast))],
        Event::Inbox(InboxEvent::Unsay(about)) => vec![Routed::Shell(ShellInput::Unsay(about))],
        Event::Inbox(InboxEvent::QuestionScrolled(toward)) => {
            vec![Routed::Task(Effect::ScrollQuestion(toward))]
        }
        Event::Inbox(InboxEvent::ShowSelected) => vec![Routed::Task(Effect::ShowSelected)],
        Event::Inbox(InboxEvent::ChangesGone(changes)) => vec![
            Routed::ForgetSteps(changes.clone()),
            Routed::Change(ChangeInput::Gone(changes)),
        ],
        Event::Inbox(InboxEvent::ChangeNotListed(change)) => {
            vec![Routed::Change(ChangeInput::NotListed(change))]
        }
        Event::Inbox(InboxEvent::RefreshAnswered) => {
            vec![Routed::Shell(ShellInput::RefreshAnswered)]
        }
        Event::Inbox(InboxEvent::HotlineAsked) => {
            vec![Routed::Shell(ShellInput::Command(ShellCommand::Show(
                Screen::Questions,
            )))]
        }
        Event::Inbox(InboxEvent::WentToTheWorkspace) => {
            vec![Routed::Shell(ShellInput::WentToTheList)]
        }
        Event::Inbox(InboxEvent::SessionChosen(session)) => {
            vec![in_the_tabs(TabCommand::GoTo(Tab::Session(session)))]
        }
        Event::Inbox(InboxEvent::SessionMenuAsked { session, at }) => {
            let opens = ShellCommand::OpenSessionMenu { session, at };
            vec![Routed::Shell(ShellInput::Command(opens))]
        }
        Event::Inbox(InboxEvent::ChangesChosen) | Event::Change(ChangeEvent::FileChosen) => {
            vec![in_the_tabs(TabCommand::GoTo(Tab::Changes))]
        }
        Event::Inbox(InboxEvent::Entered) => vec![in_the_tabs(TabCommand::Enter)],
        Event::Tabs(TabsEvent::InSight {
            row,
            tabs,
            at,
            opened,
        }) => {
            // The code is in front while a pane shows it, also when I am at the terminal beside it.
            let changes = row.map(|row| {
                Routed::Change(ChangeInput::Tab {
                    row,
                    tab: match tabs.contains(&Tab::Changes) {
                        true => Attention::InFront,
                        false => Attention::Behind,
                    },
                    by: match opened.contains(&Tab::Changes) {
                        true => SelectedBy::Me,
                        false => SelectedBy::Itself,
                    },
                })
            });
            let session = |tab| match tab {
                Tab::Session(session) => Some(session),
                Tab::Changes => None,
            };
            let terminal = Routed::Terminal(TerminalInput::Show {
                in_sight: tabs.into_iter().filter_map(session).collect(),
                at: at.and_then(session),
            });
            changes.into_iter().chain([terminal]).collect()
        }
        Event::Tabs(TabsEvent::SessionLeft(session)) => {
            vec![Routed::Terminal(TerminalInput::Forget { session })]
        }
        Event::Tabs(TabsEvent::KeysTaken) => vec![Routed::Inbox(InboxInput::KeysLeft)],
        Event::Tabs(TabsEvent::TerminalAsked(session)) => {
            vec![Routed::Task(Effect::OpenSession { session })]
        }
        Event::Tabs(TabsEvent::StartAsked(start)) => {
            vec![Routed::Task(Effect::StartInTabs(start))]
        }
        Event::Tabs(TabsEvent::LayoutAsked(request)) => {
            vec![Routed::Task(Effect::ChangeLayout(request))]
        }
        Event::Tabs(TabsEvent::CloseAsked(session)) => {
            vec![Routed::Task(Effect::AskWhatEnds { session })]
        }
        Event::Tabs(TabsEvent::EndAsked(session)) => {
            let ends = InboxInput::SessionEnds {
                session: session.id.clone(),
            };
            vec![
                Routed::Inbox(ends),
                Routed::Task(Effect::EndSession { session }),
            ]
        }
        Event::Terminal(event) => vec![match event {
            TerminalEvent::Attach {
                attach,
                session,
                size,
                weight,
                when_down,
            } => Routed::Task(Effect::Attach {
                attach,
                session,
                size,
                weight,
                when_down,
            }),
            TerminalEvent::Resize {
                attach,
                size,
                weight,
            } => Routed::Task(Effect::Resize {
                attach,
                size,
                weight,
            }),
            TerminalEvent::Write { attach, bytes } => Routed::Task(Effect::Write { attach, bytes }),
            TerminalEvent::Detach { attach } => Routed::Task(Effect::Detach { attach }),
            TerminalEvent::Copied { text } => Routed::Task(Effect::Copy { text }),
            TerminalEvent::PasteAsked => Routed::Task(Effect::Paste),
            TerminalEvent::Zoomed(_) => Routed::Keep,
            TerminalEvent::WakeAt(at) => Routed::WakeTheTerminals(at),
        }],
        Event::Inbox(InboxEvent::DisplayOptionsChanged(display)) => {
            // The streams are followed with the head that counts, and the change reads the one it was opened at.
            vec![
                Routed::Shell(ShellInput::Counted(display.unread_counts)),
                Routed::Change(ChangeInput::Counted(display.unread_counts)),
                Routed::Keep,
            ]
        }
        Event::Inbox(InboxEvent::WorkAsked { project, folders }) => {
            vec![Routed::Start(StartInput::Open { project, folders })]
        }
        Event::Inbox(InboxEvent::WentOutside { project }) => {
            vec![Routed::Factories(FactoriesInput::WentOutside { project })]
        }
        Event::Factories(FactoriesEvent::ListWithin(within)) => {
            vec![
                Routed::Inbox(InboxInput::ListWithin(within.clone())),
                Routed::Mail(MailInput::ListWithin(within)),
            ]
        }
        Event::Factories(FactoriesEvent::Gone) => {
            vec![Routed::Shell(ShellInput::FactoriesClosed)]
        }
        Event::Mail(MailEvent::Reply(command)) => {
            vec![Routed::Replies(RepliesInput::Command(command))]
        }
        Event::Mail(MailEvent::Copied { text }) => {
            let text = text.as_str().to_owned();
            vec![Routed::Task(Effect::Copy { text })]
        }
        Event::Journal(JournalEvent::FieldEntered) => goes_to_a_field(Focus::TextInPlace),
        Event::Journal(JournalEvent::FieldLeft) => {
            vec![Routed::Shell(ShellInput::Focused(Focus::Tab))]
        }
        Event::Journal(JournalEvent::WorkspaceAsked(workspace)) => {
            vec![Routed::Inbox(InboxInput::GoToWorkspace { workspace })]
        }
        Event::Journal(JournalEvent::SessionAsked { workspace, session }) => {
            let session = SessionOfThen::Known(session);
            vec![Routed::Inbox(InboxInput::GoToSessionOfThen {
                workspace,
                session,
            })]
        }
        Event::Journal(JournalEvent::SafehouseAsked(safehouse)) => {
            let shows = ShellCommand::Show(Screen::WalkieTalkie);
            vec![
                Routed::Shell(ShellInput::Command(shows)),
                Routed::Mail(MailInput::GoTo { safehouse }),
            ]
        }
        Event::Journal(JournalEvent::SenderAsked(sender)) => {
            vec![Routed::Inbox(InboxInput::GoToSessionOfThen {
                workspace: sender.workspace,
                session: SessionOfThen::Called(sender.session),
            })]
        }
        Event::Journal(JournalEvent::ChangesAsked(change)) => {
            let goes = InboxCommand::GoToChange { change };
            vec![Routed::Inbox(InboxInput::Command(goes))]
        }
        Event::Questions(QuestionsEvent::Waits(waits)) => {
            vec![Routed::Inbox(InboxInput::HotlineWaits(waits))]
        }
        Event::Questions(QuestionsEvent::SessionIsGone) => {
            vec![Routed::Shell(ShellInput::Say(Toast {
                about: ToastSubject::new("session".to_owned()),
                tone: ToastTone::Warning,
                title: "The session that asked is gone".to_owned(),
                reason: "It ended, or the daemon does not say what the sessions do now.".to_owned(),
                button: None,
            }))]
        }
        Event::Questions(QuestionsEvent::SessionAsked { workspace, session }) => {
            vec![Routed::Inbox(InboxInput::GoToSession {
                workspace,
                session,
            })]
        }
        Event::Questions(QuestionsEvent::TerminalAsked(session)) => {
            vec![Routed::Task(Effect::OpenSession { session })]
        }
        Event::Questions(QuestionsEvent::PageAsked(page)) => {
            vec![Routed::Task(Effect::OpenPage { page })]
        }
        Event::Questions(QuestionsEvent::BriefingAsked) => {
            vec![Routed::Shell(ShellInput::Command(ShellCommand::Show(
                Screen::Briefing,
            )))]
        }
        Event::Questions(QuestionsEvent::CodeScrolled(toward)) => {
            vec![Routed::Task(Effect::ScrollCode(toward))]
        }
        Event::Questions(QuestionsEvent::Scrolled(by)) => {
            vec![Routed::Task(Effect::ScrollBriefing(by))]
        }
        Event::Questions(QuestionsEvent::Answer {
            question,
            given,
            instead_of,
        }) => {
            vec![Routed::Task(Effect::Answer {
                question,
                given,
                instead_of,
            })]
        }
        Event::Questions(QuestionsEvent::LogAsked(read)) => {
            vec![Routed::Task(Effect::ReadLog(read))]
        }
        Event::Questions(QuestionsEvent::CodeAsked { question }) => {
            vec![Routed::Task(Effect::ReadCode(question))]
        }
        Event::Questions(QuestionsEvent::Deletes { question }) => {
            vec![Routed::Task(Effect::DeleteQuestion(question))]
        }
        Event::Questions(QuestionsEvent::MayBeInTheArchive { question, reason }) => {
            vec![Routed::Shell(ShellInput::Say(Toast {
                about: ToastSubject::new(format!("question:{}", question.as_str())),
                // Nothing else says it, and I have to do something.
                tone: ToastTone::Failed,
                title: "The question may still be in the archive".to_owned(),
                reason: format!(
                    "{reason}. `komrade delete-question {question}` deletes it again, and says when it is gone."
                ),
                button: None,
            }))]
        }
        Event::Questions(QuestionsEvent::LooksUp { question }) => {
            vec![Routed::Task(Effect::LookUp(question))]
        }
        // The stream begins with all that waits.
        Event::Questions(QuestionsEvent::AsksWhatWaits) => {
            vec![Routed::Task(Effect::FollowQuestions)]
        }
        Event::Questions(QuestionsEvent::FieldEntered) => goes_to_a_field(Focus::TextInPlace),
        Event::Questions(QuestionsEvent::FieldLeft) => {
            vec![Routed::Shell(ShellInput::Focused(Focus::Tab))]
        }
        Event::Questions(QuestionsEvent::NotAnsweredIsOver { question, nth }) => {
            let about = ToastSubject::new(format!("answer:{}:{nth}", question.as_str()));
            vec![Routed::Shell(ShellInput::Unsay(about))]
        }
        Event::Questions(QuestionsEvent::WentWithItsQuestion { question }) => {
            vec![Routed::Shell(ShellInput::Say(Toast {
                about: ToastSubject::new(format!("answer:{}", question.as_str())),
                tone: ToastTone::Failed,
                title: "Your answer was not sent".to_owned(),
                reason: "Its question was deleted.".to_owned(),
                button: None,
            }))]
        }
        Event::Questions(QuestionsEvent::NotAnswered {
            question,
            reason,
            nth,
        }) => {
            vec![Routed::Shell(ShellInput::Say(Toast {
                about: ToastSubject::new(format!("answer:{}:{nth}", question.as_str())),
                // It says what I answered, which may be nowhere else.
                tone: ToastTone::Failed,
                title: "Your answer was not sent".to_owned(),
                reason,
                button: None,
            }))]
        }
        Event::Questions(QuestionsEvent::TooLate { question }) => {
            vec![Routed::Shell(ShellInput::Say(Toast {
                about: ToastSubject::new(format!("question:{}", question.as_str())),
                tone: ToastTone::Warning,
                title: "Too late, it has gone to the agent".to_owned(),
                reason: "Nothing was taken back.".to_owned(),
                button: None,
            }))]
        }
        Event::Questions(QuestionsEvent::NobodyReads { question, address }) => {
            let reason = unread::no_agent_runs_in(address.as_ref());
            vec![Routed::Shell(ShellInput::Say(Toast {
                about: ToastSubject::new(format!("question:{}", question.as_str())),
                tone: ToastTone::Warning,
                title: unread::NOBODY_READS.to_owned(),
                reason,
                button: None,
            }))]
        }
        Event::Questions(QuestionsEvent::Done) => {
            vec![Routed::Shell(ShellInput::Command(ShellCommand::LeavePlace))]
        }
        Event::Replies(RepliesEvent::Changed(drafts)) => {
            vec![Routed::Mail(MailInput::Drafts(drafts))]
        }
        Event::Replies(RepliesEvent::Reply {
            request,
            message,
            body,
        }) => vec![Routed::Task(Effect::Reply {
            request,
            message,
            body,
        })],
        Event::Replies(RepliesEvent::Sent { message, came }) => match came {
            Came::AsSent { reaches } => {
                let nobody = unread::nobody_reads(&reaches);
                let says = nobody.map(|reason| {
                    Routed::Shell(ShellInput::Say(Toast {
                        about: ToastSubject::new(format!("answer:{message}")),
                        tone: ToastTone::Warning,
                        title: unread::NOBODY_READS.to_owned(),
                        reason,
                        button: None,
                    }))
                });
                says.into_iter().collect()
            }
            Came::AfterILetGo => vec![Routed::Shell(ShellInput::Say(Toast {
                about: ToastSubject::new(format!("answer:{message}")),
                tone: ToastTone::Warning,
                title: "It was sent after all".to_owned(),
                reason: "It was on its way when you let go of it.".to_owned(),
                button: None,
            }))],
        },
        Event::Replies(RepliesEvent::LetGo { message, body }) => vec![
            Routed::Task(Effect::Copy {
                text: body.as_str().to_owned(),
            }),
            Routed::Shell(ShellInput::Say(Toast {
                about: ToastSubject::new(format!("answer:{message}")),
                tone: ToastTone::Done,
                title: "Your words are on the clipboard".to_owned(),
                reason: "You let go of what you wrote.".to_owned(),
                button: None,
            })),
        ],
        Event::Replies(RepliesEvent::Damaged { message, reason }) => {
            vec![Routed::Shell(ShellInput::Say(Toast {
                about: ToastSubject::new(format!("answer:{message}")),
                tone: ToastTone::Warning,
                title: "What you sent cannot be read any more".to_owned(),
                reason,
                button: None,
            }))]
        }
        Event::Mail(MailEvent::Follow(scopes)) => {
            vec![Routed::Task(Effect::FollowMessages { scopes })]
        }
        Event::Mail(MailEvent::SafehouseAsked { safehouse, list }) => {
            vec![Routed::Task(Effect::AskSafehouse { safehouse, list })]
        }
        Event::Mail(MailEvent::Say(toast)) => vec![Routed::Shell(ShellInput::Say(toast))],
        Event::Mail(MailEvent::MessagesAsked {
            question,
            safehouse,
            list,
        }) => vec![Routed::Task(Effect::AskMessages {
            question,
            safehouse,
            list,
        })],
        Event::Mail(MailEvent::MarkAsked {
            question,
            safehouse,
            mark,
        }) => vec![Routed::Task(Effect::MarkMail {
            question,
            safehouse,
            mark,
        })],
        Event::Mail(MailEvent::WorkspaceAsked(workspace)) => {
            vec![Routed::Inbox(InboxInput::GoToWorkspace { workspace })]
        }
        Event::Mail(MailEvent::FieldEntered) => goes_to_a_field(Focus::TextInPlace),
        Event::Mail(MailEvent::FieldLeft) => {
            vec![Routed::Shell(ShellInput::Focused(Focus::Tab))]
        }
        // It comes of the tab of a workspace, and no window has that yet.
        Event::Mail(MailEvent::ListAsked { .. }) => Vec::new(),
        Event::Screen { front, questions } => {
            let shown = match front {
                Screen::Workspace | Screen::Questions | Screen::Briefing | Screen::Journal => None,
                Screen::WalkieTalkie => Some(MailShown::Place),
            };
            let journal = match front {
                Screen::Journal => Sight::InFront,
                Screen::Workspace | Screen::WalkieTalkie | Screen::Questions | Screen::Briefing => {
                    Sight::Away
                }
            };
            vec![
                Routed::Journal(JournalInput::InSight(journal)),
                Routed::Mail(MailInput::InSight(shown)),
                Routed::Questions(QuestionsInput::Shown(questions)),
            ]
        }
        Event::Start(StartEvent::Opened) => vec![Routed::Shell(ShellInput::DialogOpened)],
        Event::Start(StartEvent::Closed) => vec![Routed::Shell(ShellInput::DialogClosed)],
        Event::Start(StartEvent::PlacesAsked { question, after }) => {
            vec![Routed::Task(Effect::AskPlaces { question, after })]
        }
        Event::Start(StartEvent::BranchesAsked {
            question,
            list,
            after,
        }) => {
            vec![Routed::Task(Effect::AskBranches {
                question,
                list,
                after,
            })]
        }
        Event::Start(StartEvent::ProposalsAsked {
            question,
            propose,
            after,
        }) => {
            vec![Routed::Task(Effect::AskProposals {
                question,
                propose,
                after,
            })]
        }
        Event::Start(StartEvent::ProposalsDropped) => vec![Routed::Task(Effect::DropProposals)],
        Event::Start(StartEvent::ItemTextAsked { question, read }) => {
            vec![Routed::Task(Effect::ReadItemText { question, read })]
        }
        Event::Start(StartEvent::WorkspaceAsked {
            question,
            start,
            session,
        }) => vec![Routed::Task(Effect::StartWorkspace {
            question,
            start,
            session,
        })],
        Event::Start(StartEvent::SessionAsked {
            question,
            workspace,
            directory,
            runs,
        }) => vec![Routed::Task(Effect::StartSession {
            question,
            workspace,
            directory,
            runs,
        })],
        // The list has its card, and that its session, when review says so, which may be later.
        Event::Start(StartEvent::WorkspaceChosen { workspace, session }) => {
            let shown = Routed::Shell(ShellInput::Command(ShellCommand::Show(Screen::Workspace)));
            let made = Routed::Inbox(InboxInput::WorkspaceMade { workspace });
            let session = session.map(|it| Routed::Shell(ShellInput::SessionComes(it)));
            [shown, made].into_iter().chain(session).collect()
        }
        Event::Start(StartEvent::PreferencesChanged) => vec![Routed::Keep],
        Event::Start(StartEvent::Say(toast)) => vec![Routed::Shell(ShellInput::Say(toast))],
        Event::Start(StartEvent::Copied { text }) => vec![Routed::Task(Effect::Copy { text })],
        Event::Change(ChangeEvent::FileOpened { .. }) => Vec::new(),
        // The list and the session that `T` opens are at the repository that I came to.
        Event::Change(ChangeEvent::CameTo { change }) => {
            vec![Routed::Inbox(InboxInput::CameTo { change })]
        }
        Event::Change(ChangeEvent::Read { change, head }) => {
            vec![Routed::Task(Effect::MarkRead { change, head })]
        }
        Event::Change(ChangeEvent::WholeFileAsked { change, head, path }) => {
            vec![Routed::Task(Effect::ReadFile { change, head, path })]
        }
        Event::Change(ChangeEvent::Say(toast)) => vec![Routed::Shell(ShellInput::Say(toast))],
        Event::Change(ChangeEvent::Unsay(about)) => vec![Routed::Shell(ShellInput::Unsay(about))],
        Event::Change(ChangeEvent::LooksAtFilesOf { worktrees }) => {
            vec![Routed::Task(Effect::FollowFiles { worktrees })]
        }
        Event::Change(ChangeEvent::OptionsChanged(_)) => vec![Routed::Keep],
        Event::Change(ChangeEvent::Copied { text }) => vec![Routed::Task(Effect::Copy { text })],
        Event::Change(ChangeEvent::WriteAsked(write)) => vec![Routed::Task(Effect::Draft(write))],
        Event::Change(ChangeEvent::Step(news)) => vec![Routed::History(news)],
        Event::Change(ChangeEvent::MarkAsked(mark)) => vec![Routed::Task(Effect::MarkChange(mark))],
        Event::Change(ChangeEvent::FieldOpened) => goes_to_a_field(Focus::TextInPlace),
        Event::Change(ChangeEvent::ListOpened) => {
            vec![Routed::Shell(ShellInput::Focused(Focus::Tab))]
        }
        Event::Change(ChangeEvent::ReviewOpened) => {
            vec![Routed::Shell(ShellInput::Focused(Focus::Tab))]
        }
        Event::Change(ChangeEvent::OverviewOpened) => {
            vec![Routed::Shell(ShellInput::Focused(Focus::Tab))]
        }
        Event::Change(ChangeEvent::PageOpened { page }) => {
            vec![Routed::Task(Effect::OpenPage { page })]
        }
        Event::Change(ChangeEvent::ForgeAsked) => {
            vec![
                Routed::Shell(ShellInput::Command(ShellCommand::Refresh)),
                Routed::Inbox(InboxInput::GitHubWanted),
            ]
        }
        Event::Change(ChangeEvent::FieldLeft) => vec![Routed::Shell(ShellInput::FieldLeft)],
        Event::Change(ChangeEvent::GoesToChange { change }) => {
            let goes = InboxCommand::GoToChange { change };
            vec![Routed::Inbox(InboxInput::Command(goes))]
        }
        // No other feature says a toast with such a button.
        Event::ShowWhatIsSaid(about) => {
            vec![Routed::Change(ChangeInput::ShowWhatIsSaid(about))]
        }
        Event::Dismissed(about) => vec![Routed::Change(ChangeInput::Dismissed(about))],
    }
}

fn in_the_tabs(command: TabCommand) -> Routed {
    Routed::Shell(ShellInput::Command(ShellCommand::Tabs(command)))
}

/// What the window shows now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View<'a> {
    /// How the stream of review stands.
    pub connection: Connection,
    /// When the stream of review was last known to be live, which the inbox is as of.
    pub as_of: Option<Timestamp>,
    /// How the stream of the sessions stands, and when it was last known to be live.
    pub sessions_connection: Connection,
    pub sessions_as_of: Option<Timestamp>,
    /// Where the keys go.
    pub focus: Focus,
    /// The part of the window that they are in, or come back to when what is open over it closes.
    pub keys_in: Area,
    /// What fills the main area.
    pub front: Screen,
    /// Where I go back to from a place in front.
    pub behind: Screen,
    pub inbox: &'a InboxView,
    /// The mail in sight.
    pub mail: &'a MailView,
    /// What agents ask me.
    pub questions: &'a QuestionsView,
    /// How the stream of my mailbox stands, and when it was last known to be live.
    pub mail_connection: Connection,
    pub mail_as_of: Option<Timestamp>,
    /// What happened, while the journal is in front.
    pub journal: &'a JournalView,
    /// How the stream of the journal stands, and when it was last known to be live.
    pub journal_connection: Connection,
    pub journal_as_of: Option<Timestamp>,
    /// The tabs of the main area.
    pub tabs: TabsView<'a>,
    /// The terminal of each session in sight.
    pub terminals: &'a TerminalsView,
    /// What the selected row changes.
    pub change: &'a ChangeView,
    /// What I wrote on the code of the selected row, next to that code.
    pub stamps: &'a StampsView,
    /// What heads the change that I am at.
    pub change_head: Option<ChangeHead>,
    /// The overview of that change, while it is open, and where that is.
    pub overview: Option<OverviewView>,
    /// The strip in which I finish a review, while it is open.
    pub finishing: Option<FinishingView>,
    pub overview_layout: OverviewLayout,
    /// How the stream of each change of the selected row stands.
    pub streams: Vec<(ChangeRef, Connection)>,
    /// The files at the side, and whether they are drawn.
    pub side: &'a SideView,
    pub files: FileTree,
    /// The toasts in sight, the newest last.
    pub toasts: &'a [ShownToast],
    /// Whether the list at the left is drawn.
    pub list: Panel,
    /// The switch of factories, when there are several.
    pub switch: Option<SwitchView>,
    /// Whether the list of the factories is open under it.
    pub factories: Panel,
    /// The command palette, while it is open.
    pub palette: Option<&'a PaletteView<Command>>,
    /// The menu of the session in front, while it is open.
    pub session_menu: Option<SessionMenuView>,
    /// The dialog that starts work, while it is open.
    pub start: Option<&'a StartView>,
    /// The question whether a workspace ends, while it is open.
    pub question: Option<QuestionView>,
    /// Every key of the app, while their list is open: the ones of one group are together.
    pub keys: Option<Vec<KeyLine>>,
}

/// The state of one window of komrade HQ: the shell, and every feature.
#[derive(Debug, Default)]
pub struct Hq {
    shell: Shell,
    inbox: InboxState,
    change: ChangeState,
    start: StartState,
    factories: Factories,
    mail: MailState,
    /// What I have to send, which every feature that shows messages is handed.
    replies: Replies,
    pub(crate) questions: QuestionsState,
    journal: JournalState,
    /// What `⌘Z` takes back.
    pub(crate) history: History<Operation>,
    terminal: TerminalState,
    /// When the terminals have to be told that time passed.
    terminal_wakes_at: Option<Timestamp>,
    /// Who has the keys, as the terminals were last told.
    told_keys: Option<KeysAt>,
    /// The words that Changes was last told I look for a file by.
    told_words: Option<String>,
    /// How the stream of the questions stood, as they were last told.
    told_stands: Stands,
    /// Whether the keys were in the mail when it was last told.
    keys_in_the_mail: bool,
    /// The workspaces that I opened last.
    opening: Opening,
    /// What I left in front in each workspace.
    fronts: Fronts,
    /// What the window shows of the palette, while it is open.
    palette: Option<PaletteView<Command>>,
    last_key: LastKey,
    /// Until when `⏎` does nothing, after the one that left the questions.
    enter_rests_until: Option<Timestamp>,
}

impl Hq {
    /// A window that holds nothing yet, and whose stream is not open.
    pub fn new() -> Self {
        Self::default()
    }

    /// A window as [`new`](Self::new) is, with the settings that the app kept.
    pub fn with_settings(settings: Settings) -> Self {
        let counting = settings.display.unread_counts;
        let mut change = ChangeState::with_options(settings.change);
        change.handle(ChangeInput::Counted(counting));
        Self {
            shell: Shell::counting(counting),
            inbox: InboxState::with_display(settings.display),
            change,
            start: StartState::preferring(settings.start),
            factories: Factories::default(),
            mail: MailState::new(),
            replies: Replies::default(),
            questions: QuestionsState::default(),
            journal: JournalState::new(),
            told_stands: Stands::default(),
            history: History::default(),
            terminal: TerminalState::with_config(TerminalConfig {
                zoom: settings.terminal_zoom,
                ..TerminalConfig::default()
            }),
            terminal_wakes_at: None,
            told_keys: None,
            told_words: None,
            keys_in_the_mail: false,
            opening: Opening::default(),
            fronts: Fronts::default(),
            palette: None,
            last_key: LastKey::default(),
            enter_rests_until: None,
        }
    }

    /// The same window, whose terminals have the colours of `palette`. It says nothing of any session yet.
    pub fn coloured(self, palette: Palette) -> Self {
        Self {
            terminal: TerminalState::with_config(TerminalConfig {
                palette,
                zoom: self.terminal.zoom(),
                ..TerminalConfig::default()
            }),
            ..self
        }
    }

    /// The same window, with the workspaces that I opened last before it.
    pub fn after(self, recently: RecentlyOpened) -> Self {
        Self {
            opening: Opening::after(recently),
            ..self
        }
    }

    /// The same window, with what I left in front in each workspace before it.
    pub fn with_in_front(self, left: LeftInFront) -> Self {
        Self {
            shell: self.shell.remembering(left.all()),
            fronts: Fronts::after(left),
            ..self
        }
    }

    /// What to keep of what is in front when the window closes, when that is not kept yet.
    pub fn closes(&mut self) -> Option<LeftInFront> {
        self.fronts.closes()
    }

    /// Takes in one input at the moment `now`, and returns what the tasks of the app have to do.
    pub fn handle(&mut self, input: Input, now: Timestamp) -> Vec<Effect> {
        if matches!(&input, Input::Terminal(typed) if typed.is_typing())
            && self.shell.keys_rest(now)
        {
            return Vec::new();
        }
        let time_passed = input == Input::TimePassed;
        let enters = input == Input::Command(Command::Questions(QuestionsCommand::GoOn));
        let mut effects = Vec::new();
        // What an input sets off is taken in before the next input: an event becomes inputs, which come first.
        let mut waiting = self.typed(&input);
        waiting.extend(self.routed(input, now));
        waiting.reverse();
        loop {
            // The terminal that I am at is the one it stays before that hears whether it has the keys. What I type in the
            // palette is an input for nobody, so this comes first and not after one.
            if waiting.is_empty() {
                waiting.extend(self.keys_moved());
                waiting.extend(self.looks_for_another_file());
                waiting.extend(self.the_questions_stand_otherwise());
            }
            // A ring stays over what I am at alone, and Changes cannot know that it no longer is.
            let Some(next) = waiting.pop().or_else(|| self.code_left()) else {
                break;
            };
            let events = self.take(next, now, &mut effects);
            let set_off = events.into_iter().flat_map(route);
            waiting.extend(set_off.collect::<Vec<_>>().into_iter().rev());
        }
        self.opening.shows(self.inbox.view().open.as_ref(), now);
        if time_passed && let Some(recently) = self.opening.time_passed(now) {
            effects.push(Effect::KeepRecentlyOpened(recently));
        }
        self.fronts.shows(self.shell.in_front(), now);
        if time_passed && let Some(left) = self.fronts.time_passed(now) {
            effects.push(Effect::KeepInFront(left));
        }
        let answers = self.questions.answers_to_take_back();
        self.history.answers_are(answers);
        self.show_the_palette(now);
        // I may be at a session again, where a second one would be typed.
        if enters && self.shell.front() == Screen::Workspace {
            self.enter_rests_until = Some(now + ENTER_RESTS_FOR);
        }
        effects
    }

    /// Tells the questions how their stream stands, once that is something else. The shell alone finds it out.
    fn the_questions_stand_otherwise(&mut self) -> Option<Routed> {
        let stands = Stands {
            connection: self.shell.connection(&Stream::Questions),
            live_at: self.shell.live_at(&Stream::Questions),
        };
        let told = std::mem::replace(&mut self.told_stands, stands);
        (told != stands).then_some(Routed::Questions(QuestionsInput::Stands(stands)))
    }

    /// What Changes hears when a ring is there, and no longer over what I am at.
    fn code_left(&self) -> Option<Routed> {
        let has_a_ring = self.change.stamps().ring.is_some();
        (has_a_ring && !self.is_at_the_code()).then_some(Routed::Change(ChangeInput::CodeLeft))
    }

    /// Who hears that I type with `input`, before what it does: nothing that I asked for before takes the keys from there.
    /// The shell hears of anything else that I do too, and of nothing that a view says by itself.
    fn typed(&self, input: &Input) -> Vec<Routed> {
        let typed_in = match input {
            Input::Command(command) if command.is_typing() => TypedIn::AField,
            Input::Command(command) => {
                return match command.sent_by() {
                    SentBy::Me => vec![Routed::Shell(ShellInput::DidSomethingElse)],
                    SentBy::TheView => Vec::new(),
                };
            }
            Input::Terminal(input) if input.is_typing() => TypedIn::TheSession,
            _ => return Vec::new(),
        };
        // The inbox works its view out again for each input, so it only hears of a key that matters to it.
        let stays = self.inbox.is_to_select();
        let stays = stays.then_some(Routed::Inbox(InboxInput::Typed));
        let typed = Routed::Shell(ShellInput::Typed(typed_in));
        [typed].into_iter().chain(stays).collect()
    }

    /// Whom `input` concerns.
    fn routed(&mut self, input: Input, now: Timestamp) -> Vec<Routed> {
        match input {
            Input::WindowOpened => vec![Routed::Shell(ShellInput::WindowOpened)],
            Input::WindowActivated => vec![
                Routed::Shell(ShellInput::WindowActivated),
                Routed::Change(ChangeInput::Window(Attention::InFront)),
                Routed::Terminal(TerminalInput::Window(Attention::InFront)),
                Routed::Mail(MailInput::Window(Attention::InFront)),
            ],
            Input::WindowLeft => vec![
                Routed::Change(ChangeInput::Window(Attention::Behind)),
                Routed::Terminal(TerminalInput::Window(Attention::Behind)),
                Routed::Mail(MailInput::Window(Attention::Behind)),
            ],
            Input::Command(Command::Shell(command)) => {
                vec![Routed::Shell(ShellInput::Command(command))]
            }
            Input::Command(Command::Inbox(command)) => {
                let goes_to_the_list = command.goes_to_a_line();
                let to_the_list =
                    goes_to_the_list.then_some(Routed::Shell(ShellInput::WentToTheList));
                let command = Routed::Inbox(InboxInput::Command(command));
                to_the_list.into_iter().chain([command]).collect()
            }
            Input::Command(Command::Mail(command)) => {
                vec![Routed::Mail(MailInput::Command(command))]
            }
            Input::Command(Command::History(command)) => {
                let goes = self.goes_through_the_history(command);
                goes.into_iter().collect()
            }
            Input::Command(Command::Questions(command)) => {
                vec![Routed::Questions(QuestionsInput::Command(command))]
            }
            Input::Command(Command::Journal(command)) => {
                vec![Routed::Journal(JournalInput::Command(command))]
            }
            Input::Journal(message) => vec![
                Routed::Shell(ShellInput::Heard(Stream::Journal)),
                Routed::Journal(JournalInput::Said(message)),
            ],
            Input::JournalRefused(refusal) => vec![Routed::Shell(ShellInput::Refused {
                stream: Stream::Journal,
                refusal,
            })],
            Input::JournalEnded => vec![Routed::Shell(ShellInput::Ended(Stream::Journal))],
            Input::QuestionsSaid(message) => vec![
                Routed::Shell(ShellInput::Heard(Stream::Questions)),
                Routed::Questions(QuestionsInput::Said(message)),
            ],
            Input::QuestionsRefused(refusal) => vec![Routed::Shell(ShellInput::Refused {
                stream: Stream::Questions,
                refusal,
            })],
            Input::QuestionsEnded => vec![Routed::Shell(ShellInput::Ended(Stream::Questions))],
            Input::Questions(input) => vec![Routed::Questions(input)],
            Input::Messages(input) => vec![Routed::Mail(input)],
            Input::Replies(input) => vec![Routed::Replies(input)],
            Input::Command(Command::Terminal(command)) => {
                vec![Routed::Terminal(TerminalInput::Command(command))]
            }
            Input::Terminal(input) => vec![Routed::Terminal(input)],
            Input::Command(Command::Factories(command)) => vec![
                Routed::Shell(ShellInput::FactoriesClosed),
                Routed::Factories(FactoriesInput::Command(command)),
            ],
            Input::Command(Command::Palette(command)) => {
                let shown = self.palette.take();
                let chosen = shown.and_then(|shown| self.shell.in_the_palette(command, &shown));
                chosen.map_or_else(Vec::new, |chosen| self.routed(Input::Command(chosen), now))
            }
            Input::Command(Command::Change(command)) => {
                vec![Routed::Change(ChangeInput::Command(command))]
            }
            Input::With { unread, said } => match unread == self.shell.unread_counts() {
                true => self.routed(*said, now),
                false => Vec::new(),
            },
            Input::Review(message) => vec![
                Routed::Shell(ShellInput::Heard(Stream::Inbox)),
                Routed::Inbox(InboxInput::Review(message)),
                Routed::Start(StartInput::DaemonHeard),
            ],
            Input::StreamRefused(refusal) => vec![Routed::Shell(ShellInput::Refused {
                stream: Stream::Inbox,
                refusal,
            })],
            Input::StreamEnded => vec![Routed::Shell(ShellInput::Ended(Stream::Inbox))],
            Input::Sessions(message) => vec![
                Routed::Shell(ShellInput::Heard(Stream::Sessions)),
                Routed::Questions(QuestionsInput::Sessions(message.clone())),
                Routed::Inbox(InboxInput::Sessions(message)),
                Routed::Start(StartInput::DaemonHeard),
            ],
            Input::SessionsRefused(refusal) => {
                let refused = Routed::Shell(ShellInput::Refused {
                    stream: Stream::Sessions,
                    refusal,
                });
                match refusal {
                    Refusal::NotServed | Refusal::NotKnown | Refusal::TooLarge => {
                        vec![
                            refused,
                            Routed::Inbox(InboxInput::SessionsNotServed),
                            Routed::Questions(QuestionsInput::SessionsNotServed),
                        ]
                    }
                    // It may be back in a moment.
                    Refusal::Unreachable | Refusal::Closed => vec![refused],
                }
            }
            Input::SessionsEnded => vec![
                Routed::Shell(ShellInput::Ended(Stream::Sessions)),
                Routed::Inbox(InboxInput::SessionsEnded),
            ],
            Input::Fleet(message) => vec![
                Routed::Shell(ShellInput::Heard(Stream::Fleet)),
                Routed::Factories(FactoriesInput::Fleet(message)),
            ],
            Input::FleetRefused(refusal) => vec![Routed::Shell(ShellInput::Refused {
                stream: Stream::Fleet,
                refusal,
            })],
            Input::FleetEnded => vec![Routed::Shell(ShellInput::Ended(Stream::Fleet))],
            Input::Mail(message) => {
                // A stream that opened says that the daemon can be asked again.
                let opened = matches!(message, StreamMessage::Snapshot(_));
                let heard = opened.then_some(Routed::Replies(RepliesInput::DaemonHeard));
                let mine = [
                    Routed::Shell(ShellInput::Heard(Stream::Mail)),
                    Routed::Mail(MailInput::Mine(message)),
                ];
                mine.into_iter().chain(heard).collect()
            }
            Input::MailRefused(refusal) => {
                let refused = Routed::Shell(ShellInput::Refused {
                    stream: Stream::Mail,
                    refusal,
                });
                match refusal {
                    Refusal::NotServed | Refusal::NotKnown => {
                        vec![refused, Routed::Mail(MailInput::NotServed)]
                    }
                    // What waited for me does so still, as far as anybody knows.
                    Refusal::Unreachable | Refusal::Closed | Refusal::TooLarge => vec![refused],
                }
            }
            Input::MailEnded => vec![Routed::Shell(ShellInput::Ended(Stream::Mail))],
            Input::Layouts(message) => vec![Routed::Shell(ShellInput::Layouts(message))],
            Input::LayoutsRefused(refusal) => vec![Routed::Shell(ShellInput::Refused {
                stream: Stream::Layouts,
                refusal,
            })],
            Input::LayoutsEnded => vec![Routed::Shell(ShellInput::Ended(Stream::Layouts))],
            Input::LayoutAnswered { workspace, answer } => {
                vec![Routed::Shell(ShellInput::LayoutAnswered {
                    workspace,
                    answer,
                })]
            }
            // The change holds what every change said. The shell knows which streams the window follows: a message of one
            // that it followed before says nothing of those.
            Input::Change { change, message } => vec![
                Routed::Shell(ShellInput::Heard(Stream::Change(change.clone()))),
                Routed::Change(ChangeInput::Content { change, message }),
            ],
            // One that was open ends with a refusal too, when review does not know its change any more.
            Input::ChangeRefused { change, refusal } => vec![
                Routed::Change(ChangeInput::StreamEnded {
                    change: change.clone(),
                }),
                Routed::Shell(ShellInput::Refused {
                    stream: Stream::Change(change),
                    refusal,
                }),
            ],
            Input::ChangeEnded { change } => vec![
                Routed::Change(ChangeInput::StreamEnded {
                    change: change.clone(),
                }),
                Routed::Shell(ShellInput::Ended(Stream::Change(change))),
            ],
            Input::Files { worktree, message } => {
                vec![Routed::Change(ChangeInput::Files { worktree, message })]
            }
            Input::FilesRefused { worktree, refusal } => {
                vec![Routed::Change(ChangeInput::FilesRefused {
                    worktree,
                    refusal,
                })]
            }
            Input::FileRead {
                change,
                head,
                path,
                read,
            } => vec![Routed::Change(ChangeInput::FileRead {
                change,
                head,
                path,
                read,
            })],
            Input::Drafted(answer) => vec![Routed::Change(ChangeInput::Written(answer))],
            Input::Marked(answer) => {
                vec![Routed::Change(ChangeInput::Marked(answer))]
            }
            Input::Addition {
                workspace,
                repository,
                outcome,
            } => vec![Routed::Inbox(InboxInput::Addition {
                workspace,
                repository,
                outcome,
            })],
            Input::WorkspaceEnded { workspace, outcome } => {
                vec![Routed::Inbox(InboxInput::WorkspaceEnded {
                    workspace,
                    outcome,
                })]
            }
            Input::Adoption { row, outcome } => {
                vec![Routed::Inbox(InboxInput::Adoption { row, outcome })]
            }
            Input::Command(Command::Start(command)) => {
                vec![Routed::Start(StartInput::Command(command))]
            }
            Input::Places { question, answer } => {
                vec![Routed::Start(StartInput::Places { question, answer })]
            }
            Input::Branches { question, answer } => {
                vec![Routed::Start(StartInput::Branches { question, answer })]
            }
            Input::Proposals { question, answer } => {
                vec![Routed::Start(StartInput::Proposals { question, answer })]
            }
            Input::ItemText { question, answer } => {
                vec![Routed::Start(StartInput::ItemText { question, answer })]
            }
            Input::WorkStarted { question, outcome } => {
                vec![Routed::Start(StartInput::Ended { question, outcome })]
            }
            Input::StartAnswered { start, answer } => {
                vec![Routed::Shell(ShellInput::StartAnswered { start, answer })]
            }
            Input::Closes { session, ends } => {
                vec![Routed::Shell(ShellInput::Closes { session, ends })]
            }
            Input::EndAnswered { session, answer } => {
                let stays = answer.as_ref().err().map(|_| {
                    Routed::Inbox(InboxInput::SessionStays {
                        session: session.id.clone(),
                    })
                });
                let answered = Routed::Shell(ShellInput::EndAnswered { session, answer });
                stays.into_iter().chain([answered]).collect()
            }
            Input::TerminalAnswered { session, answer } => {
                vec![Routed::Shell(ShellInput::TerminalAnswered {
                    session,
                    answer,
                })]
            }
            Input::TimePassed => {
                let shell = Routed::Shell(ShellInput::TimePassed);
                let terminals = self.terminal_wakes_at.take_if(|at| now >= *at);
                let woke = terminals.map(|_| Routed::Terminal(TerminalInput::Woke));
                let settles = self.inbox.wakes_at().is_some_and(|at| now >= at);
                let settled = settles.then_some(Routed::Inbox(InboxInput::TimePassed));
                let mail = self.mail.wakes_at().is_some_and(|at| now >= at);
                let mail = mail.then_some(Routed::Mail(MailInput::TimePassed));
                // Also before anything is due: only so do the answers learn that the clock was set back.
                let questions = Routed::Questions(QuestionsInput::TimePassed);
                let answers = Routed::Replies(RepliesInput::TimePassed);
                let others = woke.into_iter().chain(settled).chain(mail);
                let others = others.chain([questions, answers]);
                [shell].into_iter().chain(others).collect()
            }
            Input::Resized(room) => vec![Routed::Shell(ShellInput::Resized(room))],
            Input::CodeResized { columns } => {
                vec![Routed::Change(ChangeInput::CodeResized { columns })]
            }
        }
    }

    /// Works out what the window shows of the palette, over everything that its page has now.
    fn show_the_palette(&mut self, now: Timestamp) {
        let offers = match self.shell.over() {
            Over::Palette(palette) => self.offers(palette.page(), palette.query(), now),
            Over::Nothing | Over::SessionMenu(_) | Over::Keys | Over::Factories | Over::Dialog => {
                self.palette = None;
                return;
            }
        };
        self.palette = self.shell.palette_over(offers);
        if let Some(palette) = &mut self.palette {
            palette.note = self.change.note_on(&palette.page);
        }
    }

    /// What the shell and every feature offer on `page`, with the places that I opened last on top while I typed
    /// nothing.
    fn offers(&self, page: &Page, query: &str, now: Timestamp) -> Vec<Offer<Command>> {
        let of_the_inbox = self.inbox.offers(page, now).into_iter();
        let of_the_change = self.change.offers(page).into_iter();
        let mut places: Vec<Offer<Command>> = of_the_inbox
            .map(|offer| offer.map(Command::Inbox))
            .chain(of_the_change.map(|offer| offer.map(Command::Change)))
            .collect();
        if *page == Page::NEW_TAB {
            let of_the_shell = self.of_another_tab().into_iter();
            let of_the_shell = of_the_shell.map(|offer| offer.map(Command::Shell));
            return of_the_shell.chain(places).collect();
        }
        if *page != Page::EVERYTHING {
            return places;
        }
        let of_the_switch = self.factories.offers().into_iter();
        let of_the_inbox = self.inbox.commands().into_iter();
        let of_the_shell = offered(komrade_hq_shell::COMMANDS, &self.shell).into_iter();
        // A place covers the tabs, and these are about what one of them shows.
        let is_covered = self.shell.front().is_a_place();
        let of_the_change = self.change.commands().into_iter();
        let of_the_change = of_the_change.filter(|_| !is_covered);
        let of_the_terminal = offered(komrade_hq_terminal::COMMANDS, &self.terminal).into_iter();
        let of_the_terminal = of_the_terminal.filter(|_| !is_covered);
        let of_the_mail = self.mail.commands().into_iter();
        let of_the_questions = self.questions.commands().into_iter();
        let of_the_journal = self.journal.commands().into_iter();
        let of_the_history = offered(undoing::COMMANDS, self).into_iter();
        let mut commands: Vec<Offer<Command>> = of_the_switch
            .map(|offer| offer.map(Command::Factories))
            .chain(of_the_inbox.map(|offer| offer.map(Command::Inbox)))
            .chain(of_the_shell.map(|offer| offer.map(Command::Shell)))
            .chain(of_the_history.map(|offer| offer.map(Command::History)))
            .chain(of_the_questions.map(|offer| offer.map(Command::Questions)))
            .chain(of_the_mail.map(|offer| offer.map(Command::Mail)))
            .chain(of_the_journal.map(|offer| offer.map(Command::Journal)))
            .chain(of_the_change.map(|offer| offer.map(Command::Change)))
            .chain(of_the_terminal.map(|offer| offer.map(Command::Terminal)))
            .collect();
        commands.sort_by_key(|offer| offer.kind);
        let mut offers = match query.trim().is_empty() {
            true => self.opened_last(&mut places),
            false => Vec::new(),
        };
        offers.extend(commands);
        offers.extend(places);
        offers
    }

    /// What the shell offers of the "+", with how each thing stands, as the feature that knows it says.
    fn of_another_tab(&self) -> Vec<Offer<ShellCommand>> {
        let files = match self.change.view() {
            ChangeView::Files(files) => komrade_hq_change::words::files(files.count),
            _ => String::new(),
        };
        let mut offers = self.shell.new_tab_offers();
        for offer in &mut offers {
            offer.right = match &offer.command {
                ShellCommand::Tabs(TabCommand::GoTo(Tab::Session(session))) => {
                    let (symbol, word) = self.inbox.stands(session);
                    offer.symbol = Some(symbol);
                    word.to_owned()
                }
                ShellCommand::Tabs(TabCommand::GoTo(Tab::Changes)) => files.clone(),
                _ => continue,
            };
        }
        offers
    }

    /// Takes the workspaces that I opened last out of `places`, without the one that is open.
    fn opened_last(&self, places: &mut Vec<Offer<Command>>) -> Vec<Offer<Command>> {
        let open = self.inbox.view().open.as_ref().map(RowId::as_str);
        let recently = self.opening.recently().rows();
        recently
            .filter(|row| Some(*row) != open)
            .filter_map(|row| {
                let at = places.iter().position(|offer| offer.id == row)?;
                Some(Offer {
                    under: OPENED_LAST,
                    ..places.remove(at)
                })
            })
            .take(OPENED_LAST_LISTED)
            .collect()
    }

    /// Hands one input to whom it is for, and returns what that one said happened.
    fn take(&mut self, routed: Routed, now: Timestamp, effects: &mut Vec<Effect>) -> Vec<Event> {
        match routed {
            Routed::Shell(input) => {
                let is_mine = input == ShellInput::Command(ShellCommand::Refresh);
                let asked = self.shell.handle(input, now);
                if is_mine && self.inbox.asked(now) != Some(Asked::GitHub) {
                    self.shell.handle(ShellInput::RefreshAsksNoForge, now);
                }
                let unread = self.shell.unread_counts();
                let mut events = Vec::new();
                effects.extend(asked.into_iter().filter_map(|effect| {
                    Some(match effect {
                        ShellEffect::Tell(event) => {
                            events.push(Event::Tabs(event));
                            return None;
                        }
                        ShellEffect::CameToTheFront(screen) => {
                            events.push(Event::Screen {
                                front: screen,
                                questions: match screen {
                                    Screen::Questions => Shown::List,
                                    Screen::Briefing => Shown::Briefing,
                                    _ if [Screen::Questions, Screen::Briefing]
                                        .into_iter()
                                        .any(|it| self.shell.is_behind(it)) =>
                                    {
                                        Shown::BehindAnotherPlace
                                    }
                                    Screen::Workspace | Screen::WalkieTalkie | Screen::Journal => {
                                        Shown::Away
                                    }
                                },
                            });
                            return None;
                        }
                        ShellEffect::Follow(Stream::Inbox) => Effect::Follow { unread },
                        ShellEffect::Follow(Stream::Sessions) => Effect::FollowSessions,
                        ShellEffect::Follow(Stream::Fleet) => Effect::FollowFleet,
                        ShellEffect::Follow(Stream::Mail) => Effect::FollowMail,
                        ShellEffect::Follow(Stream::Questions) => Effect::FollowQuestions,
                        ShellEffect::Follow(Stream::Journal) => Effect::FollowJournal,
                        ShellEffect::LetGoOfTheJournal => Effect::LetGoOfTheJournal,
                        ShellEffect::Follow(Stream::Layouts) => Effect::FollowLayouts,
                        ShellEffect::Follow(Stream::Change(_)) => Effect::LookAt {
                            changes: self.shell.looking().cloned().collect(),
                            unread,
                        },
                        // Review asks its forges for the inbox and for every followed change with one operation.
                        ShellEffect::Refresh(_) => Effect::Refresh,
                        ShellEffect::LookAt(changes) => Effect::LookAt { changes, unread },
                        ShellEffect::Copy { text } => Effect::Copy { text },
                        ShellEffect::ShowWhatIsSaid(about) => {
                            events.push(Event::ShowWhatIsSaid(about));
                            return None;
                        }
                        ShellEffect::Dismissed(about) => {
                            events.push(Event::Dismissed(about));
                            return None;
                        }
                    })
                }));
                events
            }
            Routed::Replies(input) => {
                let events = self.replies.handle(input, now);
                events.into_iter().map(Event::Replies).collect()
            }
            Routed::Task(effect) => {
                effects.push(effect);
                Vec::new()
            }
            Routed::WakeTheTerminals(at) => {
                let earlier = self.terminal_wakes_at.filter(|earlier| *earlier < at);
                self.terminal_wakes_at = Some(earlier.unwrap_or(at));
                Vec::new()
            }
            Routed::Terminal(input) => {
                let events = self.terminal.handle(input, now);
                events.into_iter().map(Event::Terminal).collect()
            }
            Routed::History(news) => {
                news.tell(&mut self.history);
                Vec::new()
            }
            Routed::ForgetSteps(changes) => {
                // One with words of mine stays: taking it back says that the change is gone, and has the words.
                let is_gone = |step: &Step<Operation>| {
                    let both = [&step.sets, &step.puts_back];
                    changes.contains(&step.sets.change())
                        && both.iter().all(|it| it.words().is_none())
                };
                self.history.drop_steps(is_gone);
                Vec::new()
            }
            Routed::Keep => {
                effects.push(Effect::Keep(self.settings()));
                Vec::new()
            }
            Routed::Inbox(input) => {
                let is_chosen = matches!(
                    input,
                    InboxInput::Command(
                        InboxCommand::GoTo { .. }
                            | InboxCommand::GoToSession { .. }
                            | InboxCommand::OpenSessionMenu { .. }
                            | InboxCommand::GoToChanges { .. }
                            | InboxCommand::GoToChange { .. }
                    )
                );
                let events = self.inbox.handle(input, now);
                self.opening.shows(self.inbox.view().open.as_ref(), now);
                if is_chosen && let Some(recently) = self.opening.chosen() {
                    effects.push(Effect::KeepRecentlyOpened(recently));
                }
                // The tabs are those of the selected tile before anything goes to one of them.
                let mut told = self.open_the_main_area(now, effects);
                told.extend(events.into_iter().map(Event::Inbox));
                told
            }
            Routed::Change(input) => {
                let events = self.change.handle(input);
                events.into_iter().map(Event::Change).collect()
            }
            Routed::Factories(input) => {
                let events = self.factories.handle(input);
                events.into_iter().map(Event::Factories).collect()
            }
            Routed::Questions(input) => {
                let events = self.questions.handle(input, now);
                events.into_iter().map(Event::Questions).collect()
            }
            Routed::Journal(input) => {
                let events = self.journal.handle(input);
                events.into_iter().map(Event::Journal).collect()
            }
            Routed::Mail(input) => {
                let events = self.mail.handle(input, now);
                events.into_iter().map(Event::Mail).collect()
            }
            Routed::Start(input) => {
                let input = match input {
                    // Work that is started nowhere starts in the factory that the list is about.
                    StartInput::Open {
                        project: None,
                        folders,
                    } => StartInput::Open {
                        project: self.factories.first_project(),
                        folders,
                    },
                    input => input,
                };
                let events = self.start.handle(input);
                events.into_iter().map(Event::Start).collect()
            }
        }
    }

    /// Tells the shell what the main area is about and where each session is, when that is something else now.
    fn open_the_main_area(&mut self, now: Timestamp, effects: &mut Vec<Effect>) -> Vec<Event> {
        let view = self.inbox.view();
        let is_known = view.main.as_ref() == self.shell.tabs().open
            && view.sessions_at == *self.shell.sessions_at();
        if is_known {
            return Vec::new();
        }
        let opened = ShellInput::Opened {
            open: view.main.clone(),
            sessions_at: view.sessions_at.clone(),
        };
        let agents = view.main.as_ref().map(|main| Agents {
            row: main.row.clone(),
            workspace: main.address.clone(),
            sessions: main.sessions.clone(),
        });
        let mut events = self.take(Routed::Shell(opened), now, effects);
        if let Some(agents) = agents {
            let known = Routed::Change(ChangeInput::Agents(agents));
            events.extend(self.take(known, now, effects));
        }
        events
    }

    /// Tells the terminals who has the keys, when that is another than they were last told, and the mail when they left it.
    fn keys_moved(&mut self) -> Vec<Routed> {
        let keys = match self.shell.focus() {
            Focus::Session => KeysAt::Terminal,
            Focus::Commands | Focus::Tab | Focus::Text | Focus::TextInPlace | Focus::Menu => {
                KeysAt::Elsewhere
            }
        };
        let moved = self.told_keys.replace(keys) != Some(keys);
        let moved = moved.then_some(Routed::Terminal(TerminalInput::Keys(keys)));
        let is_in_the_mail = self.shell.front() == Screen::WalkieTalkie && self.is_in_the_place();
        let was_in_the_mail = std::mem::replace(&mut self.keys_in_the_mail, is_in_the_mail);
        let left = was_in_the_mail && !is_in_the_mail;
        let left = left.then_some(Routed::Mail(MailInput::KeysLeft));
        moved.into_iter().chain(left).collect()
    }

    /// Tells Changes what I look for a file by, once that is something else. It looks through the files itself: they are
    /// too many to be offered to the palette whole.
    fn looks_for_another_file(&mut self) -> Option<Routed> {
        let words = match self.shell.over() {
            Over::Palette(palette) if *palette.page() == Page::FILES => {
                Some(palette.query().to_owned())
            }
            Over::Palette(_)
            | Over::Nothing
            | Over::SessionMenu(_)
            | Over::Keys
            | Over::Factories
            | Over::Dialog => None,
        };
        if words == self.told_words {
            return None;
        }
        self.told_words.clone_from(&words);
        Some(Routed::Change(ChangeInput::LooksFor(words)))
    }

    /// What the window shows now.
    pub fn view(&self) -> View<'_> {
        View {
            connection: self.shell.connection(&Stream::Inbox),
            as_of: self.shell.live_at(&Stream::Inbox),
            sessions_connection: self.shell.connection(&Stream::Sessions),
            sessions_as_of: self.shell.live_at(&Stream::Sessions),
            focus: self.shell.focus(),
            keys_in: self.shell.area(),
            front: self.shell.front(),
            behind: self.shell.behind(),
            inbox: self.inbox.view(),
            mail: self.mail.view(),
            questions: self.questions.view(),
            mail_connection: self.shell.connection(&Stream::Mail),
            mail_as_of: self.shell.live_at(&Stream::Mail),
            journal: self.journal.view(),
            journal_connection: self.shell.connection(&Stream::Journal),
            journal_as_of: self.shell.live_at(&Stream::Journal),
            tabs: self.shell.tabs(),
            terminals: self.terminal.view(),
            change: self.change.view(),
            change_head: self.change.head(),
            overview: self.change.overview(),
            finishing: self.change.finishing(),
            overview_layout: self.change.options().overview,
            stamps: self.change.stamps(),
            streams: self
                .shell
                .looking()
                .map(|change| {
                    let stream = Stream::Change(change.clone());
                    (change.clone(), self.shell.connection(&stream))
                })
                .collect(),
            side: self.change.side(),
            files: self.change.options().file_tree,
            toasts: self.shell.toasts(),
            list: self.shell.list(),
            switch: self.factories.view(&self.inbox.view().waiting),
            factories: match self.shell.over() {
                Over::Factories => Panel::Shown,
                _ => Panel::Hidden,
            },
            palette: self.palette.as_ref(),
            session_menu: self.shell.session_menu(),
            start: self.start.view(),
            question: self.inbox.question(),
            keys: matches!(self.shell.over(), Over::Keys).then(every_key),
        }
    }

    /// The command that `key` runs now. A key is written as gpui writes a keystroke: `j`, `/`, `escape`.
    /// The shell and then the features are asked in turn, so a key that two of them bind runs the command of the
    /// first. The questions alone come before the shell while I am there, and so do the stamps while the change says that the
    /// letters are theirs. A toast is dismissed by a key that nobody else wants.
    pub fn command_for(&self, key: &str) -> Option<Command> {
        self.of_a_stamp(key).or_else(|| self.of_the_table(key))
    }

    /// What `key` does to the stamps on the code that is in front of me, while its letters are theirs.
    fn of_a_stamp(&self, key: &str) -> Option<Command> {
        let is_there = self.nothing_is_over_the_workspace();
        let command = is_there.then(|| {
            let focus = self.shell.focus();
            self.change.first_command_for(key, focus)
        });
        command.flatten().map(Command::Change)
    }

    fn nothing_is_over_the_workspace(&self) -> bool {
        self.shell.front() == Screen::Workspace
            && self.palette.is_none()
            && !matches!(self.shell.over(), Over::Dialog)
    }

    /// Whether the code is in front of me and has the keys, so that a ring over it is what I am at.
    fn is_at_the_code(&self) -> bool {
        let nothing_else = matches!(self.shell.over(), Over::Nothing);
        nothing_else && self.nothing_is_over_the_workspace() && self.shell.focus() == Focus::Tab
    }

    /// What `key` does in the table of keys.
    fn of_the_table(&self, key: &str) -> Option<Command> {
        let focus = self.shell.focus();
        if self.palette.is_some() {
            // The shell has keys of its own in the menu of the "+".
            return self
                .shell
                .command_for(key)
                .map(Command::Shell)
                .or_else(|| bound_to(&PALETTE_KEYS, key, focus).map(Command::Palette));
        }
        if matches!(self.shell.over(), Over::Dialog) {
            let of_the_question = || self.inbox.command_for(key, focus).map(Command::Inbox);
            let of_the_start = self.start.command_for(key).map(Command::Start);
            return of_the_start.or_else(of_the_question);
        }
        // `T` goes to the session of the question, and elsewhere to the one in front.
        if self.is_in_the_place()
            && matches!(self.shell.front(), Screen::Questions | Screen::Briefing)
            && let Some(command) = self.questions.command_for(key, focus)
        {
            return Some(Command::Questions(command));
        }
        self.shell
            .command_for(key)
            .map(Command::Shell)
            .or_else(|| match self.is_in_the_place() {
                true => self.in_the_place(key, focus),
                false => self.inbox.command_for(key, focus).map(Command::Inbox),
            })
            .or_else(|| self.in_the_tab(key, focus))
            .or_else(|| self.of_the_history(key, focus))
            .or_else(|| self.shell.dismissed_by(key).map(Command::Shell))
            .or_else(|| match self.is_in_the_place() {
                true => self.questions.goes_back_by(key).map(Command::Questions),
                false => None,
            })
            .or_else(|| self.shell.left_by(key).map(Command::Shell))
    }

    /// Whether the keys are in the place that is in front, and not in the list next to it.
    fn is_in_the_place(&self) -> bool {
        self.shell.front().is_a_place() && self.shell.area() == Area::Main
    }

    /// The command that `key` runs in the place in front. Of the list there are those that it has in a place.
    fn in_the_place(&self, key: &str, focus: Focus) -> Option<Command> {
        let of_the_place = match self.shell.front() {
            Screen::Workspace => None,
            Screen::WalkieTalkie => self.mail.command_for(key, focus).map(Command::Mail),
            Screen::Journal => self.journal.command_for(key, focus).map(Command::Journal),
            // They were asked before the shell, and the list is not next to them.
            Screen::Questions | Screen::Briefing => return None,
        };
        let of_the_list = || self.inbox.command_in_a_place(key, focus);
        of_the_place.or_else(|| of_the_list().map(Command::Inbox))
    }

    /// Whether `key` is the first of two that run a command of the place in front.
    fn is_a_first_key_in_the_place(&self, key: &str, focus: Focus) -> bool {
        self.is_in_the_place()
            && match self.shell.front() {
                Screen::Workspace => false,
                Screen::WalkieTalkie => is_a_first_key(komrade_hq_mail::COMMANDS, key, focus),
                Screen::Journal => is_a_first_key(komrade_hq_journal::COMMANDS, key, focus),
                Screen::Questions | Screen::Briefing => {
                    is_a_first_key(komrade_hq_questions::COMMANDS, key, focus)
                }
            }
    }

    /// The command that `key` runs of what is in sight. The terminal and the code have the same keys for what both can do,
    /// which are the terminal's while I am at one.
    fn in_the_tab(&self, key: &str, focus: Focus) -> Option<Command> {
        if self.shell.front().is_a_place() {
            return None;
        }
        let of_the_terminal = match self.shell.tab() {
            Some(Tab::Session(_)) => command_for(komrade_hq_terminal::COMMANDS, key, focus),
            Some(Tab::Changes) | None => None,
        };
        of_the_terminal
            .map(Command::Terminal)
            .or_else(|| self.change.command_for(key, focus).map(Command::Change))
    }

    /// What `key` does when I press it at `now`: alone, or after the one I pressed just before it.
    pub fn key(&mut self, key: &str, now: Timestamp) -> Pressed {
        let pressed = self.pressed(key, now);
        self.last_key = match pressed {
            Pressed::Nothing => LastKey::Left,
            Pressed::Runs(_) | Pressed::Waits | Pressed::Done => LastKey::Taken,
        };
        pressed
    }

    /// What `key` does each time that it comes again because I hold it down. A command that goes one further goes on.
    /// Any other was done when I pressed the key, which does nothing more: it types nothing, and reaches nothing that
    /// its own command brought up. In the Briefing the next question comes in before a further one does.
    pub fn held(&mut self, key: &str, now: Timestamp) -> Pressed {
        if self.shell.keys_rest(now) || self.shell.types_on(key, now) {
            return Pressed::Done;
        }
        if self.last_key == LastKey::Left {
            return Pressed::Nothing;
        }
        match self.command_for(key) {
            Some(Command::Questions(_)) if self.questions.is_coming(now) => Pressed::Done,
            Some(command) if repeats_when_held(&command) => Pressed::Runs(command),
            Some(_) | None => Pressed::Done,
        }
    }

    fn pressed(&mut self, key: &str, now: Timestamp) -> Pressed {
        if self.shell.keys_rest(now) || self.shell.types_on(key, now) {
            return Pressed::Done;
        }
        if key == "enter" && self.enter_rests_until.is_some_and(|it| now < it) {
            return Pressed::Done;
        }
        // A letter right after `G` belongs to `G`, so it sets no stamp.
        let command = match self.shell.first_key(now) {
            Some(first) => self
                .of_the_table(&format!("{first} {key}"))
                .or_else(|| self.of_the_table(key)),
            None => self.command_for(key),
        };
        if let Some(command) = command {
            return Pressed::Runs(command);
        }
        let focus = self.shell.focus();
        let waits = is_a_first_key(komrade_hq_shell::COMMANDS, key, focus)
            || is_a_first_key(komrade_hq_inbox::COMMANDS, key, focus)
            || self.is_a_first_key_in_the_place(key, focus)
            || self.change.is_in_front() && is_a_first_key(komrade_hq_change::COMMANDS, key, focus);
        if waits {
            self.shell.wait_after(key, now);
            return Pressed::Waits;
        }
        Pressed::Nothing
    }

    /// Whether a menu of macOS may run `command` now.
    pub fn offers_in_a_menu(&self, command: &ShellCommand) -> bool {
        self.shell.offers_in_a_menu(command)
    }

    /// When the app has to be told that [time passed](Input::TimePassed), if it has to.
    pub fn wakes_at(&self) -> Option<Timestamp> {
        let wakes = [
            self.shell.wakes_at(),
            self.opening.wakes_at(),
            self.fronts.wakes_at(),
            self.terminal_wakes_at,
            self.inbox.wakes_at(),
            self.mail.wakes_at(),
            self.questions.wakes_at(),
            self.replies.wakes_at(),
        ];
        wakes.into_iter().flatten().min()
    }

    /// Whether the window may show something else once it took `input` in. What a session writes that no pane shows
    /// changes nothing in sight.
    pub fn is_in_sight(&self, input: &Input) -> bool {
        match input {
            Input::Terminal(TerminalInput::Stream { attach, .. }) => self.terminal.shows(*attach),
            _ => true,
        }
    }

    /// What a refresh that I asked for waits for at `now`, in words, or nothing when none waits or no source is asked.
    pub fn asking(&self, now: Timestamp) -> Option<&'static str> {
        match self.shell.refreshing(now) {
            Refreshing::Idle => None,
            Refreshing::Asking => self.inbox.asked(now).map(komrade_hq_inbox::words::asking),
        }
    }

    /// What the window tells at `now` of something that is done and happened outside it.
    pub fn told(&self, now: Timestamp) -> Option<&str> {
        self.shell.told(now)
    }

    /// The settings as the shell and the features hold them now.
    pub fn settings(&self) -> Settings {
        Settings {
            display: self.inbox.display(),
            change: self.change.options(),
            terminal_zoom: self.terminal.zoom(),
            start: self.start.preferences().clone(),
        }
    }

    /// Where the keys go now.
    pub fn focus(&self) -> Focus {
        self.shell.focus()
    }
}

/// Whether `command` goes on while I hold its key.
pub(crate) fn repeats_when_held(command: &Command) -> bool {
    match command {
        Command::Shell(ShellCommand::Menu(command)) => command.repeats(),
        Command::Shell(command) => repeats(komrade_hq_shell::COMMANDS, command),
        Command::Inbox(InboxCommand::InTheQuestion(command)) => command.repeats(),
        Command::Inbox(command) => repeats(komrade_hq_inbox::COMMANDS, command),
        Command::Mail(command) => repeats(komrade_hq_mail::COMMANDS, command),
        Command::Journal(command) => repeats(komrade_hq_journal::COMMANDS, command),
        Command::Questions(command) => repeats(komrade_hq_questions::COMMANDS, command),
        Command::Change(ChangeCommand::InTheList(command)) => command.repeats(),
        Command::Change(ChangeCommand::InTheOverview(command)) => {
            repeats(overview::COMMANDS, command)
        }
        Command::Change(command) => repeats(komrade_hq_change::COMMANDS, command),
        Command::Terminal(command) => repeats(komrade_hq_terminal::COMMANDS, command),
        Command::Start(command) => komrade_hq_start::repeats(command),
        Command::Factories(_) => false,
        Command::History(command) => repeats(undoing::COMMANDS, command),
        Command::Palette(command) => command.repeats(),
    }
}

/// The keys of the shell and of every feature, by what they are about.
fn every_key() -> Vec<KeyLine> {
    let mut keys: Vec<KeyLine> = key_lines(komrade_hq_shell::COMMANDS)
        .chain(key_lines(komrade_hq_inbox::COMMANDS))
        .chain([TABS_BY_PLACE])
        .chain(PANES_BY_ARROW)
        .chain(key_lines(komrade_hq_change::COMMANDS))
        .chain(key_lines(komrade_hq_change::STAMPS))
        .chain(key_lines(overview::COMMANDS))
        .chain(key_lines(komrade_hq_questions::COMMANDS))
        .chain(key_lines(komrade_hq_mail::COMMANDS))
        .chain(key_lines(komrade_hq_journal::COMMANDS))
        .chain(key_lines(undoing::COMMANDS))
        .collect();
    // What a terminal and the code can both do has one line.
    for line in key_lines(komrade_hq_terminal::COMMANDS) {
        if keys.iter().all(|other| other.caps != line.caps) {
            keys.push(line);
        }
    }
    keys.sort_by_key(|line| line.group);
    keys
}

/// What the app shows without a daemon: the inbox that the inbox holds itself, and what the changes that its
/// rows name hold, as the change holds it.
pub mod fixtures {
    use std::collections::BTreeMap;

    use komrade_control_api::{Revision, RunId, Snapshot, StreamMessage};
    use komrade_fleet_client::{Directory, Factory, MachineName, Mesh, Project};
    use komrade_hq_change::fixtures::Desk;
    use komrade_hq_change::{ChangeMark, MarkWas, NotRead, Write};
    use komrade_hq_inbox::fixtures::InboxOfAStream;
    use komrade_hq_inbox::{AdoptionOutcome, EndOutcome, InboxMessage, SessionsMessage};
    use komrade_hq_mail::replies::{Outcome, RepliesInput};
    use komrade_hq_mail::{MailInput, NoAnswer, ScopeSaid};
    use komrade_hq_questions::AnswerOutcome;
    use komrade_hq_shell::{ChangeRef, EndsWithIt, Timestamp};
    use komrade_hq_start::Places;
    pub use komrade_hq_start::fixtures::Creating;
    use komrade_hq_terminal::fixtures::Fixture;
    use komrade_hq_terminal::{
        AttachId, End, Half, Modifiers, MouseButton, MouseDid, MouseInput, Place, Pointed, Size,
        StreamSaid, TerminalInput, WhenDown,
    };

    use komrade_hq_questions::{LogSaid, QuestionsInput};
    use komrade_kernel::SessionId;
    use komrade_review_client::{Attachment, ReadFileError};
    use komrade_walkie_talkie_client::{Newest, Scope};
    use komrade_workspaces_client::{MergedAt, NestedRepository, NestedWork, ToGiveUp, WorkToLose};

    use super::{Effect, Failure, FleetMessage, Input, MailMessage, ReadLog};

    /// What comes of adopting a worktree without a daemon.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub enum Adopting {
        /// It is only shown.
        #[default]
        OnlyShown,
        /// Nothing yet, as while a daemon searches for it.
        Unanswered,
        /// It is refused, as a daemon refuses a name that is taken.
        Refused,
    }

    impl Adopting {
        /// What is answered, or none while nothing is.
        pub fn outcome(self) -> Option<AdoptionOutcome> {
            match self {
                Self::OnlyShown => Some(AdoptionOutcome::OnlyShown),
                Self::Unanswered => None,
                Self::Refused => Some(AdoptionOutcome::NameTaken {
                    reason:
                        "the name `platform/0.19/fix-retry` is taken, or was once: choose another"
                            .to_owned(),
                }),
            }
        }
    }

    /// What comes of ending a workspace without a daemon.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub enum Ending {
        /// Nothing ends.
        #[default]
        Nothing,
        /// Nothing yet, as while a daemon ends its sessions.
        Unanswered,
        /// It holds work, for as long as I did not agree to lose that.
        HoldsWork,
        /// It holds work at more paths than a low window shows.
        HoldsMuch,
        /// It holds work, and at all those paths once I agreed to lose the first.
        HoldsMore,
    }

    impl Ending {
        /// What is answered, or none while nothing is.
        pub fn outcome(self) -> Option<EndOutcome> {
            let work = |path: &str, uncommitted, unpushed, merged| WorkToLose {
                path: path.into(),
                uncommitted,
                unpushed,
                only_tagged: 0,
                merged,
            };
            let nested = |name: &str| NestedRepository {
                path: format!("/work/platform/0.19/fix-links/widgets/.claude/worktrees/{name}")
                    .into(),
                work: NestedWork::Read {
                    uncommitted: 0,
                    unpushed: 1,
                    only_tagged: 0,
                },
            };
            let names: &[&str] = match self {
                Self::Nothing => {
                    return Some(EndOutcome::Failed(nothing("no workspace ends")));
                }
                Self::Unanswered => return None,
                Self::HoldsWork | Self::HoldsMore => &["retry"],
                Self::HoldsMuch => &[
                    "retry", "backoff", "limits", "parser", "offsets", "batches", "timeouts",
                    "headers", "schemas", "metrics",
                ],
            };
            Some(EndOutcome::Holds {
                to_give_up: Box::new(ToGiveUp {
                    work: vec![
                        work(
                            "/work/platform/0.19/fix-links/widgets",
                            3,
                            2,
                            Some(MergedAt::NoForge),
                        ),
                        work("/work/platform/0.19/fix-links/gadgets", 1, 0, None),
                    ],
                    nested: names.iter().map(|name| nested(name)).collect(),
                    ..ToGiveUp::default()
                }),
                unfinished: None,
            })
        }

        /// What comes of asking once more.
        fn next(self) -> Self {
            match self {
                Self::HoldsMore => Self::HoldsMuch,
                other => other,
            }
        }
    }

    /// What agents ask me.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub enum QuestionsScene {
        /// One of each kind.
        #[default]
        EachKind,
        /// Nothing.
        Silence,
        /// Those of each kind that are questions, and the daemon does not keep what I decide, nor read all that it kept.
        Faults,
    }

    impl QuestionsScene {
        /// What the daemon says at `now`.
        pub fn at(self, now: Timestamp) -> Vec<Input> {
            use komrade_hq_questions::fixtures::{live_at, not_kept, open_at};
            let said = match self {
                Self::EachKind => QuestionsInput::Open(open_at(now)),
                Self::Silence => QuestionsInput::Open(Vec::new()),
                Self::Faults => QuestionsInput::Said(not_kept(now)),
            };
            // No stream is behind them, from which the shell would know that it is live.
            [said, live_at(now)].map(Input::Questions).into()
        }

        /// What comes of reading the decision log.
        fn reads(self, read: &ReadLog, now: Timestamp) -> LogSaid {
            use komrade_hq_questions::fixtures::{damaged_log_at, log_at};
            match self {
                Self::EachKind | Self::Silence => log_at(now, read),
                Self::Faults => damaged_log_at(now, read),
            }
        }
    }

    /// The answers of a daemon that is not there.
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    pub struct MadeUp {
        pub adopting: Adopting,
        pub ending: Ending,
        pub creating: Creating,
        pub projects: Projects,
        pub terminal: TerminalScene,
        pub questions: QuestionsScene,
        /// The sessions that the window attached to.
        pub attached: BTreeMap<AttachId, SessionId>,
        /// What I write on the code.
        pub desk: Desk,
        /// The inbox that the window was told, in which I read changes.
        pub inbox: Option<InboxOfAStream>,
    }

    /// What the terminal of each session shows. Its program says again what I type, as one that waits for a line does.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum TerminalScene {
        Session(Fixture),
        /// An agent, with some of what it said selected.
        Selected,
        /// A stream that does not open.
        Connecting,
        /// A stream that broke off.
        Lost,
        /// A session that ended, until I ask to see it again.
        Ended,
    }

    impl Default for TerminalScene {
        fn default() -> Self {
            Self::Session(Fixture::Agent)
        }
    }

    impl TerminalScene {
        /// What `session` shows in it.
        fn of(self, session: &SessionId) -> Self {
            match self == Self::default() && *session == plain_shell() {
                true => Self::Session(Fixture::Shell),
                false => self,
            }
        }

        /// What the program draws in a terminal of `size`.
        fn draws(self, size: Size) -> StreamSaid {
            let fixture = match self {
                Self::Session(fixture) => fixture,
                Self::Selected | Self::Connecting | Self::Lost | Self::Ended => Fixture::Agent,
            };
            StreamSaid::Bytes(fixture.bytes(size))
        }

        /// What the stream says when the window attaches to it.
        fn opens(self, size: Size, when_down: WhenDown) -> Vec<StreamSaid> {
            let (opened, drawn) = (StreamSaid::Opened, self.draws(size));
            match self {
                Self::Connecting => Vec::new(),
                Self::Lost => {
                    let reason = "the daemon does not answer".to_owned();
                    vec![opened, drawn, StreamSaid::Lost { reason }]
                }
                Self::Ended if when_down == WhenDown::SaysSo => {
                    vec![opened, drawn, StreamSaid::Ended(End::SessionEnded)]
                }
                Self::Ended | Self::Session(_) | Self::Selected => vec![opened, drawn],
            }
        }

        /// A drag with shift, which selects here whatever the program does with the mouse.
        fn selects(self, session: &SessionId) -> Vec<TerminalInput> {
            if self != Self::Selected {
                return Vec::new();
            }
            let mouse = |did, row, column| {
                let did = MouseInput {
                    did,
                    at: Pointed {
                        place: Place { row, column },
                        half: Half::Left,
                    },
                    modifiers: Modifiers {
                        shift: true,
                        ..Modifiers::default()
                    },
                };
                let session = session.clone();
                TerminalInput::Mouse { session, did }
            };
            let button = MouseButton::Left;
            vec![
                mouse(MouseDid::Pressed { button, clicks: 1 }, 6, 2),
                mouse(MouseDid::Moved, 9, 35),
                mouse(MouseDid::Released { button }, 9, 35),
            ]
        }
    }

    /// Whether the made up machine has a project.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub enum Projects {
        #[default]
        Some,
        None,
    }

    impl MadeUp {
        /// What comes of `effect`, in this order.
        pub fn answers(&mut self, effect: Effect, now: Timestamp) -> Vec<Input> {
            let says = |attach, said| Input::Terminal(TerminalInput::Stream { attach, said });
            match effect {
                Effect::FollowJournal => {
                    vec![Input::Journal(komrade_hq_journal::fixtures::journal_at(
                        now,
                    ))]
                }
                Effect::Attach {
                    attach,
                    session,
                    size,
                    when_down,
                    ..
                } => {
                    let scene = self.terminal.of(&session);
                    let said = scene.opens(size, when_down).into_iter();
                    let selects = scene.selects(&session).into_iter().map(Input::Terminal);
                    self.attached.insert(attach, session);
                    said.map(|said| says(attach, said)).chain(selects).collect()
                }
                Effect::Draft(Write::Restore(restore)) => {
                    let change = ChangeRef {
                        repository: restore.repository.clone(),
                        branch: restore.branch.clone(),
                    };
                    let written = self.desk.write(Write::Restore(restore), now);
                    let message = Box::new(self.desk.threads_on(&change));
                    vec![Input::Change { change, message }, Input::Drafted(written)]
                }
                Effect::Draft(write) => vec![Input::Drafted(self.desk.write(write, now))],
                Effect::MarkChange(ChangeMark::Read(read)) => {
                    let change = ChangeRef {
                        repository: read.repository,
                        branch: read.branch,
                    };
                    let is = Some(read.head.clone());
                    let mut inbox = self.inbox.as_mut();
                    let said = inbox.as_mut().and_then(|it| it.read(&change, &read.head));
                    // One that no row has unread was read already.
                    let was = is.clone().filter(|_| said.is_none());
                    let went = Input::Marked(Ok(MarkWas::Read { was, is }));
                    said.map(Input::Review).into_iter().chain([went]).collect()
                }
                Effect::MarkChange(ChangeMark::NotRead(mark)) => {
                    let change = ChangeRef {
                        repository: mark.repository,
                        branch: mark.branch,
                    };
                    let unread = self.inbox.as_mut().and_then(|it| it.unread(&change));
                    let (was, said) = unread.unzip();
                    let went = Input::Marked(Ok(MarkWas::Read { was, is: None }));
                    said.map(Input::Review).into_iter().chain([went]).collect()
                }
                Effect::MarkChange(mark) => {
                    let (change, message, was) = self.desk.mark(mark);
                    let message = Box::new(message);
                    vec![Input::Change { change, message }, Input::Marked(Ok(was))]
                }
                Effect::MarkRead { change, head } => {
                    let inbox = self.inbox.as_mut();
                    let said = inbox.and_then(|inbox| inbox.read(&change, &head));
                    said.map(Input::Review).into_iter().collect()
                }
                Effect::Resize { attach, size, .. } => {
                    let session = self.attached.get(&attach);
                    let scene = session.map_or(self.terminal, |it| self.terminal.of(it));
                    vec![says(attach, scene.draws(size))]
                }
                Effect::Write { attach, bytes } if !bytes.starts_with(b"\x1b") => {
                    let echo = String::from_utf8_lossy(&bytes).replace('\r', "\r\n");
                    vec![says(attach, StreamSaid::Bytes(echo.into_bytes()))]
                }
                Effect::OpenSession { session } => {
                    let answer = Err(nothing("no terminal shows it"));
                    vec![Input::TerminalAnswered { session, answer }]
                }
                Effect::StartInTabs(start) => {
                    let answer = komrade_hq_shell::StartAnswer::Failed(nothing("nothing starts"));
                    vec![Input::StartAnswered { start, answer }]
                }
                Effect::AskWhatEnds { session } => {
                    let ends = EndsWithIt::AProgram;
                    vec![Input::Closes { session, ends }]
                }
                Effect::EndSession { session } => {
                    let answer = Err(nothing("nothing ends"));
                    vec![Input::EndAnswered { session, answer }]
                }
                Effect::FollowFiles { worktrees } => {
                    let named = komrade_hq_inbox::fixtures::changes();
                    let said = worktrees.into_iter().filter_map(|worktree| {
                        let row = format!("worktree:{worktree}");
                        let row = named.iter().find(|named| named.row.as_str() == row)?;
                        let files = komrade_hq_change::fixtures::files_of(&row.change.repository);
                        let message = Box::new(files);
                        Some(Input::Files { worktree, message })
                    });
                    said.collect()
                }
                Effect::FollowMessages { scopes } => {
                    let said = scopes.into_iter().filter_map(|scope| {
                        let Scope::Safehouse { id } = &scope else {
                            return None;
                        };
                        let position = komrade_hq_mail::fixtures::messages_at(id, now)?.newest;
                        let said = ScopeSaid::Message(StreamMessage::Snapshot(Snapshot {
                            run: RunId::from_random_bits(0),
                            revision: Revision::new(1),
                            state: Newest { position },
                        }));
                        Some(Input::Messages(MailInput::Scope { scope, said }))
                    });
                    said.collect()
                }
                effect => self.answer(effect, now).into_iter().collect(),
            }
        }

        fn answer(&mut self, effect: Effect, now: Timestamp) -> Option<Input> {
            use komrade_hq_start::fixtures;
            match effect {
                Effect::AdoptWorktree { row, .. } => {
                    let outcome = self.adopting.outcome()?;
                    Some(Input::Adoption { row, outcome })
                }
                Effect::EndWorkspace { workspace, .. } => {
                    let outcome = self.ending.outcome()?;
                    self.ending = self.ending.next();
                    Some(Input::WorkspaceEnded { workspace, outcome })
                }
                Effect::ReadLog(read) => {
                    let said = self.questions.reads(&read, now);
                    let read = QuestionsInput::LogRead { read, said };
                    Some(Input::Questions(read))
                }
                Effect::ReadCode(question) => {
                    let said = komrade_hq_questions::fixtures::code_of(&question);
                    Some(Input::Questions(QuestionsInput::CodeRead {
                        question,
                        said,
                    }))
                }
                Effect::DeleteQuestion(question) => {
                    let outcome = komrade_hq_questions::DeletionOutcome::Deleted;
                    Some(Input::Questions(QuestionsInput::CameOfDeleting {
                        question,
                        outcome,
                    }))
                }
                // The daemon that is made up is always heard, so nothing ended while it was not.
                Effect::LookUp(question) => {
                    let said = komrade_hq_questions::LookedUp::IsNotOver;
                    Some(Input::Questions(QuestionsInput::LookedUp {
                        question,
                        said,
                    }))
                }
                Effect::AskPlaces { question, .. } => Some(Input::Places {
                    question,
                    answer: Ok(match self.projects {
                        Projects::Some => fixtures::places(),
                        Projects::None => Places::default(),
                    }),
                }),
                Effect::AskBranches { question, list, .. } => Some(Input::Branches {
                    question,
                    answer: Ok(fixtures::branches(&list)),
                }),
                Effect::AskProposals {
                    question, propose, ..
                } => Some(Input::Proposals {
                    question,
                    answer: fixtures::proposals(&propose),
                }),
                Effect::ReadFile { change, head, path } => {
                    let read = komrade_hq_change::fixtures::file_at_head(&change, &path);
                    let read = read.ok_or_else(|| {
                        let path = path.to_string();
                        NotRead::Refused(ReadFileError::NoSuchFile { path })
                    });
                    Some(Input::FileRead {
                        change,
                        head,
                        path,
                        read,
                    })
                }
                Effect::AskSafehouse { safehouse, .. } => {
                    let answer = Ok(komrade_hq_mail::fixtures::found_at(&safehouse, now));
                    Some(Input::Messages(MailInput::Found { safehouse, answer }))
                }
                Effect::AskMessages {
                    question,
                    safehouse,
                    ..
                } => {
                    let answer = komrade_hq_mail::fixtures::messages_at(&safehouse, now);
                    let answer = answer.ok_or_else(|| NoAnswer::Refused {
                        reason: "these are fixtures: no daemon is followed".to_owned(),
                    });
                    Some(Input::Messages(MailInput::Messages {
                        question,
                        safehouse,
                        answer,
                    }))
                }
                Effect::Reply { request, .. } => {
                    let reason = "these are fixtures: no daemon is followed".to_owned();
                    let outcome = Outcome::NotAsked { reason };
                    let answered = RepliesInput::Answered { request, outcome };
                    Some(Input::Replies(answered))
                }
                Effect::Answer { question, .. } => {
                    let outcome = AnswerOutcome::Sent;
                    Some(Input::Questions(QuestionsInput::Came { question, outcome }))
                }
                Effect::MarkMail {
                    question,
                    safehouse,
                    ..
                } => Some(Input::Messages(MailInput::Marked {
                    question,
                    safehouse,
                    answer: Ok(()),
                })),
                Effect::ReadItemText { question, read } => {
                    let answer = self.creating.item_text(&read)?;
                    Some(Input::ItemText { question, answer })
                }
                Effect::StartWorkspace {
                    question,
                    start,
                    session,
                } => {
                    let outcome = self.creating.outcome(&start, session.as_ref())?;
                    Some(Input::WorkStarted { question, outcome })
                }
                _ => None,
            }
        }
    }

    /// Why there is nothing behind what is shown.
    fn nothing(happens: &str) -> Failure {
        let reason = format!("these are fixtures: no daemon is followed, and {happens}");
        Failure::NotDone { reason }
    }

    /// The fleet as the first message of a stream: the factories and the projects that the dialog has.
    pub fn fleet() -> FleetMessage {
        let places = komrade_hq_start::fixtures::places();
        let here: MachineName = "here".parse().expect("a name");
        let factories = places.factories.into_iter().map(|name| Factory {
            name,
            aliases: Vec::new(),
            hub: here.clone(),
        });
        let projects = places.projects.into_iter().map(|project| Project {
            name: project.name,
            factory: project.factory,
            aliases: Vec::new(),
            repositories: project.repositories,
            default_repositories: project.default_repositories,
            codes: BTreeMap::new(),
            directory: None,
        });
        StreamMessage::Snapshot(Snapshot {
            run: RunId::from_random_bits(0),
            revision: Revision::new(1),
            state: Directory {
                this_machine: here.clone(),
                me: "tom".parse().unwrap(),
                machines: Vec::new(),
                factories: factories.collect(),
                projects: projects.collect(),
                mesh: Mesh::Local,
            },
        })
    }

    /// The session of the workspace that is selected first.
    pub fn first_session() -> SessionId {
        SessionId::from("a1b2c3d4")
    }

    /// The second session of [`snapshot_of_three_sessions_at`], which is called `codex`.
    pub fn codex() -> SessionId {
        SessionId::from("b2c3d4e5")
    }

    /// The third session of [`snapshot_of_three_sessions_at`]: a shell with no agent in it.
    fn plain_shell() -> SessionId {
        SessionId::from("0a1b2c3d")
    }

    /// The inbox as the first message of a stream, with three sessions in the workspace that is selected first.
    pub fn snapshot_of_three_sessions_at(now: komrade_hq_shell::Timestamp) -> InboxMessage {
        let mut message = snapshot_at(now);
        let InboxMessage::Snapshot(snapshot) = &mut message else {
            return message;
        };
        let rows = snapshot.state.groups.iter_mut().flat_map(|it| &mut it.rows);
        let is_the_first = |it: &Attachment| matches!(it, Attachment::Session { id, .. } if *id == first_session());
        for row in rows.filter(|row| row.attachments.iter().any(is_the_first)) {
            let more = [(codex(), "codex"), (plain_shell(), "shell")];
            let more = more.map(|(id, name)| Attachment::Session {
                id,
                name: Some(name.to_owned()),
            });
            row.attachments.extend(more);
        }
        message
    }

    /// My mailbox as the first message of a stream: one message is unread, of a session of the inbox.
    pub fn mail_at(now: komrade_hq_shell::Timestamp) -> MailMessage {
        komrade_hq_mail::fixtures::mine_at(now)
    }

    /// The inbox as the first message of a stream.
    pub fn snapshot() -> InboxMessage {
        komrade_hq_inbox::fixtures::snapshot()
    }

    /// The same, with the last activity of each item counted back from `now`.
    pub fn snapshot_at(now: komrade_hq_shell::Timestamp) -> InboxMessage {
        komrade_hq_inbox::fixtures::snapshot_at(now)
    }

    /// The same, on a machine with no project.
    pub fn snapshot_without_project_at(now: komrade_hq_shell::Timestamp) -> InboxMessage {
        komrade_hq_inbox::fixtures::snapshot_without_project_at(now)
    }

    /// The sessions of the inbox as the first message of a stream, started so long before `now`.
    pub fn sessions_at(now: komrade_hq_shell::Timestamp) -> SessionsMessage {
        komrade_hq_inbox::fixtures::sessions_at(now)
    }

    /// What the changes of the inbox hold, as the streams of those changes would bring it: both features name a
    /// change by the same value, so what the change holds of one is shown under the row that names it.
    /// A row that names a change that the change holds nothing of has a branch alone, and its stream says that nobody knows
    /// what to compare it with.
    pub fn changes() -> Vec<Input> {
        let held = komrade_hq_change::fixtures::changes();
        let named = komrade_hq_inbox::fixtures::changes();
        let said_of = |change: &ChangeRef| {
            let mut named = named.iter();
            let row = named.find(|row| row.change == *change);
            row.map(|row| (row.summary.clone(), row.heads.clone()))
                .unwrap_or_default()
        };
        let without_base = named
            .iter()
            .filter(|row| held.iter().all(|fixture| fixture.change != row.change))
            .map(|row| {
                let said = komrade_hq_change::fixtures::without_base();
                Input::Change {
                    change: row.change.clone(),
                    message: Box::new(komrade_hq_change::fixtures::about(
                        said,
                        row.summary.clone(),
                        row.heads.clone(),
                    )),
                }
            })
            .collect::<Vec<_>>();
        let said = held.into_iter().flat_map(|fixture| {
            let (summary, heads) = said_of(&fixture.change);
            let content = Input::Change {
                change: fixture.change.clone(),
                message: Box::new(komrade_hq_change::fixtures::about(
                    fixture.message,
                    summary,
                    heads,
                )),
            };
            let marked = fixture.marked.map(|marked| Input::Change {
                change: fixture.change,
                message: Box::new(marked),
            });
            std::iter::once(content).chain(marked)
        });
        said.chain(without_base).collect()
    }

    /// The same, with the first change that the change holds as large as a pull request gets:
    /// `komrade_hq_change::fixtures::large`.
    pub fn large_changes() -> Vec<Input> {
        let first = komrade_hq_change::fixtures::changes().remove(0).change;
        let mut changes = changes();
        for input in &mut changes {
            if let Input::Change { change, message } = input
                && *change == first
            {
                let large = komrade_hq_change::fixtures::large(
                    komrade_hq_change::fixtures::LARGE_FILES,
                    komrade_hq_change::fixtures::LARGE_LINES_PER_FILE,
                );
                let mut named = komrade_hq_inbox::fixtures::changes().into_iter();
                let row = named.find(|row| row.change == first);
                let (summary, heads) = row.map(|row| (row.summary, row.heads)).unwrap_or_default();
                **message = komrade_hq_change::fixtures::about(large, summary, heads);
            }
        }
        changes
    }
}
