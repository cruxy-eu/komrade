//! The state of what waits for my answer.

use komrade_control_api::{Revision, StreamMessage};
use komrade_hq_shell::Timestamp;
use komrade_kernel::SessionId;
use komrade_sessions_api::{Session, SessionList, SessionListChange};
use komrade_walkie_talkie_api::{MyMail, MyMailChange};

use crate::item::{self, Decided, Item, Standing};
use crate::order::{self, Group};
use crate::texts::Texts;

/// A message of the live stream of my mailbox.
pub type MailMessage = StreamMessage<MyMail, MyMailChange>;

/// A message of the live stream of the sessions.
pub type SessionsMessage = StreamMessage<SessionList, SessionListChange>;

/// What reaches the questions.
///
/// A stream that ended is none of it: what waited for me does so still, as far as anybody knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotlineInput {
    /// The stream of my mailbox brought a message.
    Mine(MailMessage),
    /// The daemon that answers does not serve my mailbox.
    MailNotServed,
    /// The stream of the sessions brought a message.
    Sessions(SessionsMessage),
    /// The daemon that answers does not serve the sessions.
    SessionsNotServed,
}

/// What the rest of the app may care about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotlineEvent {
    /// This many wait for my answer now, which is another number than before.
    Waits(usize),
}

/// What waits for me, as the window shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HotlineView {
    /// How many wait for my answer. A question whose agent went on is none of them.
    pub waits: usize,
    /// In the order in which I answer, those of one group together.
    pub rows: Vec<RowView>,
}

/// One thing that waits for me.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    pub item: Item,
    pub group: Group,
    pub decided: Decided,
    pub standing: Standing,
}

/// What a stream said, up to `revision`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Followed<S> {
    state: S,
    revision: Revision,
}

/// The state of what waits for my answer in one window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HotlineState {
    mine: Option<Followed<MyMail>>,
    texts: Texts,
    sessions: Option<Followed<SessionList>>,
    view: HotlineView,
}

impl HotlineState {
    pub fn view(&self) -> &HotlineView {
        &self.view
    }

    pub fn handle(&mut self, input: HotlineInput) -> Vec<HotlineEvent> {
        match input {
            HotlineInput::Mine(message) => self.take_mine(message),
            HotlineInput::MailNotServed => self.mine = None,
            HotlineInput::Sessions(message) => {
                take(&mut self.sessions, message, SessionList::apply);
            }
            HotlineInput::SessionsNotServed => self.sessions = None,
        }
        let waited = self.view.waits;
        let rows = self.rows();
        let waits = rows.iter().filter(|it| it.waits()).count();
        self.view = HotlineView { waits, rows };
        let event = (waits != waited).then_some(HotlineEvent::Waits(waits));
        event.into_iter().collect()
    }

    fn take_mine(&mut self, message: MailMessage) {
        let is_whole = match &message {
            StreamMessage::Snapshot(_) | StreamMessage::Resync(_) => true,
            StreamMessage::Change(_) => false,
        };
        take(&mut self.mine, message, MyMail::apply);
        if let Some(mine) = &mut self.mine {
            if is_whole {
                self.texts.keep_those_of(&mut mine.state);
            }
            self.texts.complete(&mut mine.state);
        }
    }

    fn rows(&self) -> Vec<RowView> {
        let mine = self.mine.iter().map(|it| &it.state);
        let messages = mine.clone().flat_map(|it| &it.waits);
        let messages = messages.map(|it| Item::Message(Box::new(it.clone())));
        let went_on = mine.flat_map(|it| &it.went_on);
        let went_on = went_on.map(|it| Item::WentOn(Box::new(it.clone())));
        let blocked = self.all_sessions().iter().filter_map(item::blocked);
        let blocked = blocked.map(|it| Item::Permission(Box::new(it)));
        let items = messages.chain(went_on).chain(blocked);
        let mut rows: Vec<_> = items.map(|item| self.row(item)).collect();
        rows.sort_by(order::compare);
        rows
    }

    fn row(&self, item: Item) -> RowView {
        let decided = item.decided();
        let session = item.session().and_then(|id| self.session(id));
        RowView {
            group: Group::of(&item, decided),
            standing: Standing::of(session),
            decided,
            item,
        }
    }

    fn session(&self, id: &SessionId) -> Option<&Session> {
        self.all_sessions().iter().find(|it| it.id == *id)
    }

    fn all_sessions(&self) -> &[Session] {
        let sessions = self.sessions.as_ref();
        sessions.map_or(&[], |it| &it.state.sessions)
    }
}

impl RowView {
    /// Whether it waits for my answer.
    pub fn waits(&self) -> bool {
        match self.item {
            Item::Message(_) | Item::Permission(_) => true,
            Item::WentOn(_) => false,
        }
    }

    /// Since when it waits, or waited, for me.
    pub fn since(&self) -> Timestamp {
        self.item.since()
    }
}

fn take<S, C>(
    held: &mut Option<Followed<S>>,
    message: StreamMessage<S, C>,
    apply: impl FnOnce(&mut S, C),
) {
    match message {
        StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
            *held = Some(Followed {
                state: snapshot.state,
                revision: snapshot.revision,
            });
        }
        StreamMessage::Change(change) => {
            if let Some(held) = held
                && change.revision > held.revision
            {
                apply(&mut held.state, change.change);
                held.revision = change.revision;
            }
        }
    }
}
