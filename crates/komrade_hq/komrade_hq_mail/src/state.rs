//! The state of the mail: my mailbox as the daemon says it, and the list of each place where mail is shown.

use std::collections::{BTreeMap, BTreeSet};

use crate::replies::{Drafts, ReplyCommand};
use chrono::TimeDelta;
use komrade_control_api::{Revision, StreamMessage};
use komrade_hq_shell::{Attention, Names, RESTS_AFTER, SentBy, Timestamp, Toast, Within};
use komrade_kernel::{Address, MessageId, SafehouseId, WorkspaceAddress};
use komrade_walkie_talkie_api::{
    ListMessages, ListSafehouses, ListedMessages, ListedSafehouse, ListedSafehouses, MailText,
    Mark, MessagesOf, MyMail, MyMailChange, Newest, NewestChange, Scope,
};

use crate::answering::{Answering, Brings, ReplyTo};
use crate::list::{Filter, List, Listed, Toward};
use crate::reading::{Knows, QuestionId, Reading};
use crate::view::{Contact, MailView, Older, OpenView, ReplyAt, Shown, Writing};
use crate::words;

/// How many safehouses of a workspace are listed.
const MOST_OF_A_WORKSPACE: usize = 50;

/// How long after a question to the daemon that failed it is asked again.
pub(crate) const ASKS_AGAIN_AFTER: TimeDelta = TimeDelta::seconds(10);

/// What a list says over a daemon of before the mail.
const NOT_SERVED: &str = "the daemon does not serve mail";

/// A message of the live stream of my mailbox.
pub type MailMessage = StreamMessage<MyMail, MyMailChange>;

/// What reaches the mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MailInput {
    Command(MailCommand),
    Mine(MailMessage),
    /// The daemon that answers does not serve mail: what I held of it is not known any more.
    NotServed,
    /// Mail is in sight there, or nowhere.
    InSight(Option<Shown>),
    Window(Attention),
    /// The keys went out of the mail that is in sight, to another part of the window.
    KeysLeft,
    /// Show this safehouse in the place, also one that I have no part in.
    GoTo {
        safehouse: SafehouseId,
    },
    /// The answer to a [`MailEvent::SafehouseAsked`].
    Found {
        safehouse: SafehouseId,
        answer: Result<ListedSafehouses, NoAnswer>,
    },
    /// The place lists what is within this alone.
    ListWithin(Within),
    /// The stream of the messages of `scope`, which [`MailEvent::Follow`] named, said this.
    Scope {
        scope: Scope,
        said: ScopeSaid,
    },
    /// The answer to a [`MailEvent::ListAsked`].
    Listed {
        workspace: WorkspaceAddress,
        answer: Result<ListedSafehouses, NoAnswer>,
    },
    /// The answer to a [`MailEvent::MessagesAsked`].
    Messages {
        question: QuestionId,
        safehouse: SafehouseId,
        answer: Result<ListedMessages, NoAnswer>,
    },
    /// The answer to a [`MailEvent::MarkAsked`].
    Marked {
        question: QuestionId,
        safehouse: SafehouseId,
        answer: Result<(), NoAnswer>,
    },
    /// This is all that I have to send, whichever feature I began it in.
    Drafts(Drafts),
    /// The moment came that [`MailState::wakes_at`] named.
    TimePassed,
}

/// What the stream of the messages of a scope said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScopeSaid {
    Message(StreamMessage<Newest, NewestChange>),
    /// It ended, or did not open. The app opens it again for as long as it is to be followed.
    Ended {
        reason: String,
    },
}

/// Why a question to the daemon has no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoAnswer {
    /// It may have one the next time.
    NotNow { reason: String },
    /// The same question has none the next time either.
    Refused { reason: String },
}

/// Something I did in the list that is in sight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MailCommand {
    Next,
    Previous,
    /// Choose the safehouse that the selection is on, before it rested there.
    OpenSelected,
    /// Choose a safehouse, whatever the filter and the search leave out.
    Choose {
        safehouse: SafehouseId,
    },
    Show {
        filter: Filter,
    },
    /// Put the keys in the search field.
    OpenSearch,
    Search {
        query: String,
    },
    /// Put the keys back in the list, and keep what the search lists.
    KeepSearch,
    CloseSearch,
    /// The messages of `safehouse` are on the screen, or were scrolled past, up to the one at `up_to`, whose end is or was
    /// there too, and none while the first one goes on below. It counts only while I look at the window, so the view says
    /// it again once I do. Those at `whole` are there now from their beginning to their end. Of one that is taller than the
    /// screen, that is its end with as much of it as there is room for.
    InView {
        safehouse: SafehouseId,
        up_to: Option<u64>,
        whole: BTreeSet<u64>,
    },
    /// Go to the workspace that the open safehouse is about.
    GoToWorkspace,
    /// Put the keys in the field of a reply.
    Reply(ReplyTo),
    /// This is what the field of the reply holds.
    Write {
        words: MailText,
    },
    /// Send the reply that I am at. When its message is not on the screen, that comes there, and nothing is sent.
    Send,
    /// Send what I have for `message`, by a click. When that is not on the screen, it comes there, and nothing is sent.
    SendTo {
        message: MessageId,
    },
    /// Copy what I have for `message`, as it is sent.
    CopyReply {
        message: MessageId,
    },
    /// Drop what I have for `message`, which was sent or may be.
    LetGoOfReply {
        message: MessageId,
    },
    /// Leave the reply that I am at, and keep what I have for it.
    LeaveReply,
}

impl MailCommand {
    /// Whether I go on with it in the place, so a safehouse that I wait for does not take me away from there.
    fn goes_on(&self) -> bool {
        match self {
            Self::Next
            | Self::Previous
            | Self::OpenSelected
            | Self::Choose { .. }
            | Self::Show { .. }
            | Self::OpenSearch
            | Self::Search { .. }
            | Self::Reply(_)
            | Self::Write { .. }
            | Self::Send
            | Self::SendTo { .. }
            | Self::KeepSearch
            | Self::CloseSearch => true,
            Self::InView { .. }
            | Self::GoToWorkspace
            | Self::CopyReply { .. }
            | Self::LetGoOfReply { .. }
            | Self::LeaveReply => false,
        }
    }

    /// Whether I type with it, in a field.
    pub fn is_typing(&self) -> bool {
        match self {
            Self::Search { .. } | Self::Write { .. } => true,
            Self::Next
            | Self::Previous
            | Self::OpenSelected
            | Self::Choose { .. }
            | Self::Show { .. }
            | Self::OpenSearch
            | Self::KeepSearch
            | Self::CloseSearch
            | Self::InView { .. }
            | Self::GoToWorkspace
            | Self::Reply(_)
            | Self::Send
            | Self::SendTo { .. }
            | Self::CopyReply { .. }
            | Self::LetGoOfReply { .. }
            | Self::LeaveReply => false,
        }
    }

    /// Who sends it.
    pub fn sent_by(&self) -> SentBy {
        match self {
            Self::InView { .. } => SentBy::TheView,
            Self::Next
            | Self::Previous
            | Self::OpenSelected
            | Self::Choose { .. }
            | Self::Show { .. }
            | Self::OpenSearch
            | Self::Search { .. }
            | Self::KeepSearch
            | Self::CloseSearch
            | Self::GoToWorkspace
            | Self::Reply(_)
            | Self::Write { .. }
            | Self::Send
            | Self::SendTo { .. }
            | Self::CopyReply { .. }
            | Self::LetGoOfReply { .. }
            | Self::LeaveReply => SentBy::Me,
        }
    }
}

/// What the app has to do, or the rest of it may care about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MailEvent {
    /// Follow the messages of these scopes and of no other.
    Follow(BTreeSet<Scope>),
    /// Ask the daemon for the safehouses of `workspace`. What it says is taken in as [`MailInput::Listed`].
    ListAsked {
        workspace: WorkspaceAddress,
        list: ListSafehouses,
    },
    /// Ask the daemon for `safehouse`, which is not among my mail. What it says is taken in as [`MailInput::Found`].
    SafehouseAsked {
        safehouse: SafehouseId,
        list: ListSafehouses,
    },
    /// Ask the daemon for messages of `safehouse`. What it says is taken in as [`MailInput::Messages`], and nothing more is
    /// asked until then: a question that the app gives up is answered too, with [`NoAnswer::NotNow`].
    MessagesAsked {
        question: QuestionId,
        safehouse: SafehouseId,
        list: ListMessages,
    },
    /// Tell the daemon what I read. What it says is taken in as [`MailInput::Marked`], and nothing more of that safehouse is
    /// marked until then: one that the app gives up is answered too, with [`NoAnswer::NotNow`].
    MarkAsked {
        question: QuestionId,
        safehouse: SafehouseId,
        mark: Mark,
    },
    /// I want to go to this workspace.
    WorkspaceAsked(WorkspaceAddress),
    Say(Toast),
    /// I did this with a reply. The app holds what I have for each message, and hands it back as [`MailInput::Drafts`].
    Reply(ReplyCommand),
    /// Put this on the clipboard.
    Copied {
        text: MailText,
    },
    /// The keys went into a field.
    FieldEntered,
    /// The keys left the field.
    FieldLeft,
}

/// Whether the daemon is asked for the safehouses of a workspace.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Asking {
    #[default]
    Nothing,
    Waits,
    /// There was another message since it was asked, which the answer may not have.
    WaitsAndAsksAgain,
    Tries {
        again_at: Timestamp,
    },
}

/// The mail of a workspace.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct OfWorkspace {
    listed: Option<ListedSafehouses>,
    asking: Asking,
    trouble: Option<String>,
}

impl OfWorkspace {
    fn ask(&mut self, workspace: &WorkspaceAddress) -> Option<MailEvent> {
        if matches!(self.asking, Asking::Waits | Asking::WaitsAndAsksAgain) {
            self.asking = Asking::WaitsAndAsksAgain;
            return None;
        }
        self.asking = Asking::Waits;
        let address = workspace.clone();
        Some(MailEvent::ListAsked {
            workspace: workspace.clone(),
            list: ListSafehouses {
                of: Some(MessagesOf::Scope(Scope::Workspace { address })),
                only: BTreeSet::new(),
                most: MOST_OF_A_WORKSPACE,
            },
        })
    }

    fn answered(
        &mut self,
        workspace: &WorkspaceAddress,
        answer: Result<ListedSafehouses, NoAnswer>,
        now: Timestamp,
    ) -> Option<MailEvent> {
        let asking = std::mem::take(&mut self.asking);
        match answer {
            Ok(listed) => {
                self.listed = Some(listed);
                self.trouble = None;
                let asks_again = asking == Asking::WaitsAndAsksAgain;
                asks_again.then(|| self.ask(workspace)).flatten()
            }
            Err(NoAnswer::NotNow { reason }) => {
                self.trouble = Some(reason);
                self.asking = Asking::Tries {
                    again_at: now + ASKS_AGAIN_AFTER,
                };
                None
            }
            Err(NoAnswer::Refused { reason }) => {
                self.trouble = Some(reason);
                None
            }
        }
    }

    fn ended(&mut self, reason: String) {
        self.trouble = Some(reason);
        // It is asked as the stream opens again.
        if matches!(self.asking, Asking::Tries { .. }) {
            self.asking = Asking::Nothing;
        }
    }

    fn asks_at(&self) -> Option<Timestamp> {
        match self.asking {
            Asking::Tries { again_at } => Some(again_at),
            Asking::Nothing | Asking::Waits | Asking::WaitsAndAsksAgain => None,
        }
    }
}

/// The state of the mail of one window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailState {
    mine: Option<MyMail>,
    /// Why nobody says what is in my mailbox, once a daemon said so.
    not_served: Option<&'static str>,
    revision: Revision,
    within: Within,
    in_sight: Option<Shown>,
    /// The safehouse that I wait for, until I go on in the place or leave it.
    awaited: Option<SafehouseId>,
    window: Attention,
    /// The list of each place where mail was in sight, which is as I left it when it is again.
    lists: BTreeMap<Shown, List>,
    workspaces: BTreeMap<WorkspaceAddress, OfWorkspace>,
    /// The safehouse that is selected in each list, once it was open.
    readings: BTreeMap<SafehouseId, Reading>,
    /// How many safehouses were opened in this window.
    opened: u64,
    follows: BTreeSet<Scope>,
    pub(crate) drafts: Drafts,
    /// The reply that I am at.
    pub(crate) answering: Option<Answering>,
    /// The message that I asked for last by a key that did nothing else.
    pub(crate) brings: Option<Brings>,
    view: MailView,
}

impl Default for MailState {
    fn default() -> Self {
        Self::new()
    }
}

impl MailState {
    pub fn new() -> Self {
        Self {
            mine: None,
            not_served: None,
            revision: Revision::INITIAL,
            within: Within::Everything,
            in_sight: None,
            awaited: None,
            window: Attention::InFront,
            readings: BTreeMap::new(),
            opened: 0,
            lists: BTreeMap::new(),
            workspaces: BTreeMap::new(),
            follows: BTreeSet::new(),
            drafts: Drafts::default(),
            answering: None,
            brings: None,
            view: MailView::default(),
        }
    }

    pub fn view(&self) -> &MailView {
        &self.view
    }

    /// When the mail has to be told that [time passed](MailInput::TimePassed), if it has to.
    pub fn wakes_at(&self) -> Option<Timestamp> {
        let shown = self.in_sight.as_ref()?;
        let rests_at = self.lists.get(shown).and_then(List::rests_at);
        let asks_at = self.workspace_in_sight();
        let asks_at = asks_at.and_then(|it| self.workspaces.get(it)?.asks_at());
        let reading = self.open_in_sight().and_then(|it| self.readings.get(it));
        let reading = reading.and_then(Reading::wakes_at);
        rests_at.into_iter().chain(asks_at).chain(reading).min()
    }

    pub fn handle(&mut self, input: MailInput, now: Timestamp) -> Vec<MailEvent> {
        let mut events = Vec::new();
        match input {
            MailInput::Command(command) => {
                if command.goes_on() {
                    self.awaited = None;
                }
                match self.answers(&command) {
                    Some(done) => events.extend(done),
                    None => events.extend(self.command(command, now)),
                }
            }
            MailInput::Drafts(drafts) => self.drafts = drafts,
            MailInput::Mine(message) => self.take_mine(message),
            MailInput::NotServed => {
                self.mine = None;
                self.not_served = Some(NOT_SERVED);
            }
            MailInput::InSight(shown) => {
                if let Some(shown) = &shown {
                    let list = self.lists.entry(shown.clone());
                    list.or_insert_with(|| List::new(shown));
                }
                match &shown {
                    Some(Shown::Place) => {}
                    Some(Shown::Workspace(_)) | None => self.awaited = None,
                }
                self.in_sight = shown;
            }
            MailInput::GoTo { safehouse } => events.extend(self.seeks(safehouse)),
            MailInput::Found { safehouse, answer } => events.extend(self.found(&safehouse, answer)),
            MailInput::Window(attention) => self.window = attention,
            MailInput::KeysLeft => self.keys_left(),
            MailInput::ListWithin(within) => {
                self.within = within;
                if let Some(place) = self.lists.get_mut(&Shown::Place) {
                    place.lists_within(&self.within);
                }
            }
            MailInput::Scope { scope, said } => match scope {
                Scope::Workspace { address } => {
                    let workspace = self.workspaces.entry(address.clone()).or_default();
                    match said {
                        ScopeSaid::Message(_) => events.extend(workspace.ask(&address)),
                        ScopeSaid::Ended { reason } => workspace.ended(reason),
                    }
                }
                Scope::Safehouse { id } => {
                    if let Some(reading) = self.readings.get_mut(&id) {
                        events.extend(reading.said(said));
                    }
                }
                // Nobody follows these.
                Scope::Everything | Scope::Mine | Scope::Session { .. } | Scope::Address { .. } => {
                }
            },
            MailInput::Listed { workspace, answer } => {
                let of_workspace = self.workspaces.entry(workspace.clone()).or_default();
                events.extend(of_workspace.answered(&workspace, answer, now));
            }
            MailInput::Messages {
                question,
                safehouse,
                answer,
            } => {
                if let Some(reading) = self.readings.get_mut(&safehouse) {
                    events.extend(reading.answered(question, answer, now));
                }
            }
            MailInput::Marked {
                question,
                safehouse,
                answer,
            } => {
                if let Some(reading) = self.readings.get_mut(&safehouse) {
                    reading.marked(question, answer, now);
                }
            }
            MailInput::TimePassed => events.extend(self.time_passed(now)),
        }
        self.renew_the_list();
        self.keep_what_is_open();
        self.open_at_what_is_unread();
        events.extend(self.leaves_a_reply_that_is_over());
        self.go_on_to_what_came();
        events.extend(self.marks_what_i_look_at());
        self.view.open = self.open_view();
        events.extend(self.follows_what_is_in_sight());
        events
    }

    fn take_mine(&mut self, message: MailMessage) {
        match message {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                self.mine = Some(snapshot.state);
                self.not_served = None;
                self.revision = snapshot.revision;
            }
            StreamMessage::Change(change) => {
                if let Some(mine) = &mut self.mine
                    && change.revision > self.revision
                {
                    mine.apply(change.change);
                    self.revision = change.revision;
                }
            }
        }
    }

    pub(crate) fn mine(&self) -> Option<&MyMail> {
        self.mine.as_ref()
    }

    /// The messages of the selected safehouse, also of one that I only pass.
    pub(crate) fn reading_in_sight(&self) -> Option<&Reading> {
        self.readings.get(self.list_in_sight()?.selected()?.id())
    }

    pub(crate) fn is_searching(&self) -> bool {
        self.list_in_sight().is_some_and(List::is_searching)
    }

    /// The workspace that the open safehouse is about: that of whoever opened it, or else the first one that has somebody
    /// in it.
    pub(crate) fn workspace_of_the_open(&self) -> Option<&WorkspaceAddress> {
        let open = self.view.open.as_ref()?;
        let mut with = [&open.opened_by.from].into_iter().chain(&open.with);
        with.find_map(|address| match address {
            Address::Workspace { workspace } | Address::Session { workspace, .. } => {
                Some(workspace)
            }
            Address::Name { .. } => None,
        })
    }

    fn command(&mut self, command: MailCommand, now: Timestamp) -> Option<MailEvent> {
        if command == MailCommand::GoToWorkspace {
            let workspace = self.workspace_of_the_open();
            return workspace.cloned().map(MailEvent::WorkspaceAsked);
        }
        let list = self.lists.get_mut(self.in_sight.as_ref()?)?;
        match command {
            MailCommand::Next => list.go(Toward::Next, now + RESTS_AFTER),
            MailCommand::Previous => list.go(Toward::Previous, now + RESTS_AFTER),
            MailCommand::OpenSelected => list.choose_selected(),
            MailCommand::Choose { safehouse } => list.choose(&safehouse),
            MailCommand::Show { filter } => list.show(filter),
            MailCommand::OpenSearch => {
                if !list.is_searching() {
                    list.search(Some(String::new()));
                }
                return Some(MailEvent::FieldEntered);
            }
            MailCommand::Search { query } => list.search(Some(query)),
            MailCommand::KeepSearch => {
                list.keep_search();
                return Some(MailEvent::FieldLeft);
            }
            MailCommand::CloseSearch => {
                if list.is_searching() {
                    list.search(None);
                    return Some(MailEvent::FieldLeft);
                }
            }
            MailCommand::InView {
                safehouse,
                up_to,
                whole,
            } => {
                if self.window == Attention::InFront
                    && let Some(reading) = self.readings.get_mut(&safehouse)
                {
                    reading.was_on_the_screen(up_to, whole);
                }
            }
            MailCommand::GoToWorkspace
            | MailCommand::Reply(_)
            | MailCommand::Write { .. }
            | MailCommand::Send
            | MailCommand::SendTo { .. }
            | MailCommand::CopyReply { .. }
            | MailCommand::LetGoOfReply { .. }
            | MailCommand::LeaveReply => {}
        }
        None
    }

    /// Goes to `safehouse` in the place, or asks the daemon for it first.
    fn seeks(&mut self, safehouse: SafehouseId) -> Option<MailEvent> {
        let mut mine = self.mine.iter().flat_map(|it| &it.safehouses);
        if let Some(listed) = mine.find(|it| it.id == safehouse).cloned() {
            self.goes_to_safehouse(&listed);
            return None;
        }
        self.awaited = Some(safehouse.clone());
        let id = safehouse.clone();
        Some(MailEvent::SafehouseAsked {
            safehouse,
            list: ListSafehouses {
                of: Some(MessagesOf::Scope(Scope::Safehouse { id })),
                only: BTreeSet::new(),
                most: 1,
            },
        })
    }

    fn found(
        &mut self,
        safehouse: &SafehouseId,
        answer: Result<ListedSafehouses, NoAnswer>,
    ) -> Option<MailEvent> {
        self.awaited.take_if(|it| it == safehouse)?;
        let reason = match answer {
            Ok(listed) => {
                let mut found = listed.safehouses.iter();
                if let Some(found) = found.find(|it| it.id == *safehouse) {
                    // What I type would run commands in the one that came.
                    if !self.is_writing() {
                        self.goes_to_safehouse(found);
                    }
                    return None;
                }
                match listed.unreadable.contains(safehouse) {
                    true => words::UNREADABLE.to_owned(),
                    false => words::NOT_THERE.to_owned(),
                }
            }
            Err(NoAnswer::NotNow { reason } | NoAnswer::Refused { reason }) => reason,
        };
        Some(MailEvent::Say(words::not_opened(safehouse, reason)))
    }

    fn goes_to_safehouse(&mut self, safehouse: &ListedSafehouse) {
        self.awaited = None;
        let place = self.lists.entry(Shown::Place);
        let place = place.or_insert_with(|| List::new(&Shown::Place));
        place.goes_to(safehouse, self.mine.as_ref());
    }

    fn time_passed(&mut self, now: Timestamp) -> Vec<MailEvent> {
        let open = self.open_in_sight().cloned();
        let reading = open.and_then(|it| self.readings.get_mut(&it)?.time_passed(now));
        reading
            .into_iter()
            .chain(self.list_asked_again(now))
            .collect()
    }

    fn list_asked_again(&mut self, now: Timestamp) -> Option<MailEvent> {
        let shown = self.in_sight.clone()?;
        if let Some(list) = self.lists.get_mut(&shown) {
            list.time_passed(now);
        }
        let Shown::Workspace(address) = shown else {
            return None;
        };
        let workspace = self.workspaces.get_mut(&address)?;
        let is_due = workspace.asks_at().is_some_and(|it| it <= now);
        is_due.then(|| workspace.ask(&address)).flatten()
    }

    fn workspace_in_sight(&self) -> Option<&WorkspaceAddress> {
        match self.in_sight.as_ref()? {
            Shown::Place => None,
            Shown::Workspace(address) => Some(address),
        }
    }

    /// Has the list in sight be made of what is known now.
    fn renew_the_list(&mut self) {
        let Some(shown) = self.in_sight.clone() else {
            self.view = MailView::default();
            return;
        };
        let of_workspace = self.workspace_in_sight();
        let of_workspace = of_workspace.and_then(|it| self.workspaces.get(it));
        let listed = match &shown {
            Shown::Place => Listed {
                safehouses: self.mine.as_ref().map(|it| it.safehouses.as_slice()),
                unreadable: self.mine.as_ref().map_or(&[], |it| &it.unreadable),
                // My mailbox does not say how many it leaves out.
                older: Older::NotKnown,
                mine: self.mine.as_ref(),
                within: &self.within,
            },
            Shown::Workspace(_) => {
                let listed = of_workspace.and_then(|it| it.listed.as_ref());
                Listed {
                    safehouses: listed.map(|it| it.safehouses.as_slice()),
                    unreadable: listed.map_or(&[], |it| &it.unreadable),
                    older: match listed.map(|it| it.more) {
                        Some(true) => Older::NotListed,
                        Some(false) => Older::None,
                        None => Older::NotKnown,
                    },
                    mine: self.mine.as_ref(),
                    within: &Within::Everything,
                }
            }
        };
        let trouble = of_workspace.and_then(|it| it.trouble.clone());
        let trouble = trouble.or_else(|| self.not_served.map(str::to_owned));
        self.view.list = self.lists.get_mut(&shown).map(|list| {
            list.take(&listed);
            list.view(shown, &listed, trouble)
        });
    }

    /// The list that is in sight.
    pub(crate) fn list_in_sight(&self) -> Option<&List> {
        self.lists.get(self.in_sight.as_ref()?)
    }

    fn open_in_sight(&self) -> Option<&SafehouseId> {
        Some(self.list_in_sight()?.open()?.id())
    }

    /// Lets go of the messages of a safehouse that no list is at any more.
    fn keep_what_is_open(&mut self) {
        let selected: Vec<_> = self.lists.values().filter_map(List::selected).collect();
        self.readings
            .retain(|id, _| selected.iter().any(|it| it.id() == id));
        if let Some(open) = self.open_in_sight().cloned() {
            let opened = &mut self.opened;
            self.readings.entry(open.clone()).or_insert_with(|| {
                *opened += 1;
                Reading::new(open, *opened)
            });
        }
    }

    fn open_at_what_is_unread(&mut self) {
        let selected = self.list_in_sight().and_then(List::selected);
        let selected = selected.map(|it| (it.id().clone(), it.unread()));
        if let Some((id, unread)) = selected
            && let Some(reading) = self.readings.get_mut(&id)
            && let Some(mine) = &self.mine
        {
            reading.opens(&Knows {
                me: &mine.me,
                unread,
                up_to: knows_up_to(mine, &id),
            });
        }
    }

    /// What came while I was at the end of the messages and looked elsewhere waits until I look again, and what comes while
    /// I write until I am done.
    fn go_on_to_what_came(&mut self) {
        let selected = self.list_in_sight().and_then(List::selected);
        let selected = selected.map(|it| it.id().clone());
        if self.window == Attention::InFront
            && !self.is_writing()
            && let Some(reading) = selected.and_then(|it| self.readings.get_mut(&it))
        {
            reading.goes_on();
        }
    }

    /// Only what I chose, in a window that I look at, is read.
    fn marks_what_i_look_at(&mut self) -> Option<MailEvent> {
        // I look at where I was while the safehouse that I want is on its way.
        if self.window == Attention::Behind || self.awaited.is_some() {
            return None;
        }
        let selected = self.list_in_sight()?.selected()?;
        let (id, unread) = (selected.id().clone(), selected.unread_that_i_look_at());
        self.readings.get_mut(&id)?.marks(unread)
    }

    /// Whether I can write in the selected safehouse. One that I have no part in came to the place to be read.
    pub(crate) fn writing(&self) -> Option<Writing> {
        let with = &self.list_in_sight()?.selected()?.safehouse().with;
        Some(match (self.in_sight.as_ref()?, &self.mine) {
            (Shown::Workspace(_), _) => Writing::Open,
            (Shown::Place, None) => Writing::NotKnown,
            (Shown::Place, Some(mine)) if with.contains(&mine.me) => Writing::Open,
            (Shown::Place, Some(_)) => Writing::ReadOnly,
        })
    }

    fn open_view(&self) -> Option<OpenView> {
        let safehouse = self.list_in_sight()?.selected()?.safehouse();
        let reading = self.readings.get(&safehouse.id);
        let messages = reading.map(|it| it.messages().clone()).unwrap_or_default();
        let replies = self.replies();
        let field = self.field();
        let marked = field.as_ref().filter(|it| it.is_at == ReplyAt::Field);
        let wrote = messages.iter().filter_map(|it| it.message.as_ref());
        let wrote = wrote.flat_map(|it| [&it.from, &it.to]);
        let take_part = safehouse.with.iter().chain([&safehouse.opened_by.from]);
        let me = self.mine.as_ref().map(|it| &it.me);
        Some(OpenView {
            id: safehouse.id.clone(),
            opened: reading.map(Reading::opened),
            subject: safehouse.subject.clone(),
            opened_by: safehouse.opened_by.clone(),
            with: safehouse.with.clone(),
            names: Names::new(take_part.chain(wrote), me),
            marked: marked.map(|it| it.message.clone()),
            field,
            writing: self.writing()?,
            messages: messages.clone(),
            opens_at: reading.and_then(Reading::opens_at),
            goes_on_at: reading.and_then(Reading::goes_on_at),
            brings: self.brings.clone(),
            replies,
            contact: reading.map_or(Contact::Connecting, |it| it.contact().clone()),
            window: self.window,
        })
    }

    fn follows_what_is_in_sight(&mut self) -> Option<MailEvent> {
        let workspace = self.workspace_in_sight().cloned();
        let workspace = workspace.map(|address| Scope::Workspace { address });
        let open = self.open_in_sight().cloned();
        let open = open.map(|id| Scope::Safehouse { id });
        let follows: BTreeSet<_> = workspace.into_iter().chain(open).collect();
        (follows != self.follows).then(|| {
            self.follows = follows.clone();
            MailEvent::Follow(follows)
        })
    }
}

fn knows_up_to(mine: &MyMail, safehouse: &SafehouseId) -> Option<Timestamp> {
    let its_own = mine.safehouses.iter().find(|it| it.id == *safehouse);
    // My mailbox leaves out some that I read.
    let of_any = || mine.safehouses.iter().map(|it| it.last_at).max();
    its_own.map(|it| it.last_at).or_else(of_any)
}
