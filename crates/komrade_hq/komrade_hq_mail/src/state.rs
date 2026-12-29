//! The state of the mail: my mailbox as the daemon says it, and the list of each place where mail is shown.

use std::collections::{BTreeMap, BTreeSet};

use chrono::TimeDelta;
use komrade_control_api::{Revision, StreamMessage};
use komrade_hq_shell::{RESTS_AFTER, Timestamp};
use komrade_kernel::{SafehouseId, WorkspaceAddress};
use komrade_walkie_talkie_api::{
    ListSafehouses, ListedSafehouses, MessagesOf, MyMail, MyMailChange, Newest, NewestChange,
    Scope, Waiting,
};

use crate::list::{Filter, List, Listed, Toward, Within};
use crate::view::{MailView, Shown};

/// How many safehouses of a workspace are listed.
const MOST_OF_A_WORKSPACE: usize = 50;

/// How long after a question to the daemon that failed it is asked again.
const ASKS_AGAIN_AFTER: TimeDelta = TimeDelta::seconds(10);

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
    /// This is all that waits for me now, the oldest first, wherever it is shown.
    WaitsForMe(Vec<Waiting>),
    /// The keys went into the search field.
    SearchEntered,
    /// The keys left the search field.
    SearchLeft,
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
    revision: Revision,
    within: Within,
    in_sight: Option<Shown>,
    /// The list of each place where mail was in sight, which is as I left it when it is again.
    lists: BTreeMap<Shown, List>,
    workspaces: BTreeMap<WorkspaceAddress, OfWorkspace>,
    follows: BTreeSet<Scope>,
    /// What was last said to wait for me.
    waits: Vec<Waiting>,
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
            revision: Revision::INITIAL,
            within: Within::Everything,
            in_sight: None,
            lists: BTreeMap::new(),
            workspaces: BTreeMap::new(),
            follows: BTreeSet::new(),
            waits: Vec::new(),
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
        rests_at.into_iter().chain(asks_at).min()
    }

    pub fn handle(&mut self, input: MailInput, now: Timestamp) -> Vec<MailEvent> {
        let mut events = Vec::new();
        match input {
            MailInput::Command(command) => events.extend(self.command(command, now)),
            MailInput::Mine(message) => self.take_mine(message),
            MailInput::NotServed => self.mine = None,
            MailInput::InSight(shown) => {
                if let Some(shown) = &shown {
                    let list = self.lists.entry(shown.clone());
                    list.or_insert_with(|| List::new(shown));
                }
                self.in_sight = shown;
            }
            MailInput::ListWithin(within) => {
                self.within = within;
                if let Some(place) = self.lists.get_mut(&Shown::Place) {
                    place.lists_within(&self.within);
                }
            }
            MailInput::Scope { scope, said } => {
                if let Scope::Workspace { address } = scope {
                    let workspace = self.workspaces.entry(address.clone()).or_default();
                    match said {
                        ScopeSaid::Message(_) => events.extend(workspace.ask(&address)),
                        ScopeSaid::Ended { reason } => workspace.ended(reason),
                    }
                }
            }
            MailInput::Listed { workspace, answer } => {
                let of_workspace = self.workspaces.entry(workspace.clone()).or_default();
                events.extend(of_workspace.answered(&workspace, answer, now));
            }
            MailInput::TimePassed => events.extend(self.time_passed(now)),
        }
        self.renew();
        events.extend(self.says_what_waits());
        events.extend(self.follows_what_is_in_sight());
        events
    }

    fn take_mine(&mut self, message: MailMessage) {
        match message {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                self.mine = Some(snapshot.state);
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

    fn command(&mut self, command: MailCommand, now: Timestamp) -> Option<MailEvent> {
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
                return Some(MailEvent::SearchEntered);
            }
            MailCommand::Search { query } => list.search(Some(query)),
            MailCommand::KeepSearch => {
                list.keep_search();
                return Some(MailEvent::SearchLeft);
            }
            MailCommand::CloseSearch => {
                if list.is_searching() {
                    list.search(None);
                    return Some(MailEvent::SearchLeft);
                }
            }
        }
        None
    }

    fn time_passed(&mut self, now: Timestamp) -> Option<MailEvent> {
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

    /// Has the list in sight and the view be made of what is known now.
    fn renew(&mut self) {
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
                more: false,
                mine: self.mine.as_ref(),
                within: &self.within,
            },
            Shown::Workspace(_) => {
                let listed = of_workspace.and_then(|it| it.listed.as_ref());
                Listed {
                    safehouses: listed.map(|it| it.safehouses.as_slice()),
                    unreadable: listed.map_or(&[], |it| &it.unreadable),
                    more: listed.is_some_and(|it| it.more),
                    mine: self.mine.as_ref(),
                    within: &Within::Everything,
                }
            }
        };
        let trouble = of_workspace.and_then(|it| it.trouble.clone());
        self.view.list = self.lists.get_mut(&shown).map(|list| {
            list.take(&listed);
            list.view(shown, &listed, trouble)
        });
    }

    fn says_what_waits(&mut self) -> Option<MailEvent> {
        let waits = self.mine.as_ref().map_or(&[][..], |it| &it.waits);
        (waits != self.waits).then(|| {
            self.waits = waits.to_vec();
            MailEvent::WaitsForMe(self.waits.clone())
        })
    }

    fn follows_what_is_in_sight(&mut self) -> Option<MailEvent> {
        let workspace = self.workspace_in_sight().cloned();
        let workspace = workspace.map(|address| Scope::Workspace { address });
        let follows: BTreeSet<_> = workspace.into_iter().collect();
        (follows != self.follows).then(|| {
            self.follows = follows.clone();
            MailEvent::Follow(follows)
        })
    }
}
