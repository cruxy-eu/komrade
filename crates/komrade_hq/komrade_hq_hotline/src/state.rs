//! The state of what waits for my answer.

use chrono::TimeDelta;
use komrade_control_api::{Revision, StreamMessage};
use komrade_hq_shell::{Names, SESSIONS_HOLD_FOR, SessionName, Timestamp};
use komrade_kernel::{MessageId, SafehouseId, SessionId, WorkspaceAddress};
use komrade_sessions_api::{Place, Session, SessionList, SessionListChange};
use komrade_walkie_talkie_api::{
    Cut, ListMessages, ListedMessages, MailText, MessagesOf, MyMail, MyMailChange, Scope, Since,
    Waiting,
};

use crate::item::{self, Decided, Item, ItemId, Standing};
use crate::order::Group;
use crate::place::{self, Toward, Waits};
use crate::texts::Texts;

/// A message of the live stream of my mailbox.
pub type MailMessage = StreamMessage<MyMail, MyMailChange>;

/// A message of the live stream of the sessions.
pub type SessionsMessage = StreamMessage<SessionList, SessionListChange>;

/// What reaches the questions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotlineInput {
    /// The stream of my mailbox brought a message. While it is away, what waited for me does so still, as far as anybody
    /// knows.
    Mine(MailMessage),
    /// The daemon that answers does not serve my mailbox.
    MailNotServed,
    /// The stream of the sessions brought a message.
    Sessions(SessionsMessage),
    /// The stream of the sessions ended: nobody says what an agent does until it brings its next snapshot.
    SessionsEnded,
    /// The daemon that answers does not serve the sessions.
    SessionsNotServed,
    /// Where the place is now.
    Place(Shown),
    /// Something I did, by a key or a click.
    Command(HotlineCommand),
    /// What came of [`HotlineEvent::TextAsked`].
    Text {
        message: MessageId,
        answer: Result<ListedMessages, NoText>,
    },
    /// The moment of [`HotlineState::wakes_at`] is there.
    TimePassed,
}

/// Where the place is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shown {
    InFront,
    /// I went from it to another place, such as the safehouse of a question, and come back from there.
    BehindAnotherPlace,
    /// I am at a workspace.
    #[default]
    Away,
}

/// Something I did on the Hotline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotlineCommand {
    Next,
    Previous,
    /// Open the safehouse of the question that I am at. When nothing waits, go back, or list what came since.
    OpenSelected,
    /// Go to this row, and open its safehouse. That of a permission has none, so it is only gone to.
    Open(ItemId),
    /// Go to the session that asks.
    GoToSession,
}

/// The text of a message, as far as the daemon hands it over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Text {
    pub(crate) body: MailText,
    pub(crate) cut: Option<Cut>,
}

/// Why there is no text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoText {
    /// Nobody answered. It is asked again.
    NotNow,
    /// There is none to have.
    Never,
}

/// What the app has to do, or the rest of it may care about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotlineEvent {
    /// This many wait for my answer now, which is another number than before.
    Waits(usize),
    /// Open `safehouse` at `message`.
    SafehouseAsked {
        safehouse: SafehouseId,
        message: MessageId,
    },
    /// I want to go to the session that asks, in its workspace.
    SessionAsked {
        workspace: WorkspaceAddress,
        session: SessionId,
    },
    /// I want to go to the session that asks, which is in no workspace and so has no tab.
    TerminalAsked(SessionName),
    /// I want to go to the session that asks, which is gone.
    SessionIsGone,
    /// I am done here, and want to go back to where I came from.
    Done,
    /// Ask the daemon for the text of `message`, which my mailbox left out. What it says is taken in as
    /// [`HotlineInput::Text`], and no other is asked until then.
    TextAsked {
        message: MessageId,
        list: ListMessages,
    },
}

/// What waits for me, as the window shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HotlineView {
    /// How many wait for my answer. A question whose agent went on is none of them.
    pub waits: usize,
    /// The rows of the place, from top to bottom. Those of one group are together.
    pub rows: Vec<RowView>,
    pub selected: Option<ItemId>,
    /// How many came since nothing waited any more, or none while something does.
    pub came_since_the_silence: Option<usize>,
    /// Why nobody can say that nothing waits, when nothing is known to.
    pub not_known: Option<NotKnown>,
    /// Why nobody says what waits, once a daemon said so.
    pub not_served: Option<&'static str>,
    pub names: Names,
}

/// What nobody said yet, or says any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotKnown {
    /// What is in my mailbox.
    Mail,
    /// What the sessions do, so one may wait for a permission.
    Sessions,
}

/// Why a row has nothing of the text of its question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoTextYet {
    OnItsWay,
    /// The daemon was asked, and has none.
    NobodyHasIt,
}

/// One thing that waits for me, or did when I came in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    pub item: Item,
    pub group: Group,
    pub decided: Decided,
    pub standing: Standing,
    pub version: Version,
    /// Why its text is missing, when it is.
    pub lacks: Option<NoTextYet>,
    /// Why it is over, once it is.
    pub left: Option<Left>,
}

/// Whether the question of a row is the one that I found there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    AsItWas,
    /// Its agent asked it in the place of the one that stood there.
    InPlaceOfAnother,
}

/// Why a row takes no answer any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    /// I read it from here, and that was all it wanted.
    Read,
    WaitsNoMore,
    /// Nobody says any more what the session does that asked for a permission.
    NotKnown,
}

/// How long the text of a message is not asked for again when nobody answered.
const ASKS_AGAIN_AFTER: TimeDelta = TimeDelta::seconds(10);

const NOT_SERVED: &str = "This daemon does not serve mail yet.";

/// What a stream said, up to `revision`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Followed<S> {
    state: S,
    revision: Revision,
}

/// Whether a text is asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Asking {
    #[default]
    Nothing,
    Waits,
}

/// The state of what waits for my answer in one window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HotlineState {
    mine: Option<Followed<MyMail>>,
    not_served: Option<&'static str>,
    texts: Texts,
    asking: Asking,
    /// The messages whose text nobody has.
    without_text: Vec<MessageId>,
    /// Those that nobody answered for just now, which hold up no other one.
    not_answered: Vec<MessageId>,
    /// When these are asked for again.
    asks_again_at: Option<Timestamp>,
    sessions: Option<Followed<SessionList>>,
    /// When what the sessions do counts no more, unless their stream is back before.
    sessions_hold_until: Option<Timestamp>,
    shown: Shown,
    /// The question whose safehouse I asked for just now, until I am there.
    opening: Option<ItemId>,
    place: place::Place,
    /// How many were last said to wait.
    said: usize,
    view: HotlineView,
}

impl HotlineState {
    pub fn view(&self) -> &HotlineView {
        &self.view
    }

    /// Where the place is now.
    pub(crate) fn shown(&self) -> Shown {
        self.shown
    }

    /// The row that I am at, unless it is over.
    pub(crate) fn selected(&self) -> Option<&RowView> {
        self.place.selected()
    }

    /// When it has to be told that [time passed](HotlineInput::TimePassed), if it has to.
    pub fn wakes_at(&self) -> Option<Timestamp> {
        let asks_at = self.asks_again_at.filter(|_| {
            let is_free = self.asking == Asking::Nothing && self.shown != Shown::Away;
            is_free && self.lack_a_text().next().is_some()
        });
        self.sessions_hold_until.into_iter().chain(asks_at).min()
    }

    pub fn handle(&mut self, input: HotlineInput, now: Timestamp) -> Vec<HotlineEvent> {
        let mut events = Vec::new();
        let opening = self.opening.take();
        // Nothing is over because nobody says any more what waits.
        let mut list = match (self.shown, &self.mine) {
            (Shown::Away, _) | (_, None) => Listing::Anew,
            (Shown::InFront | Shown::BehindAnotherPlace, Some(_)) => Listing::GoesOn,
        };
        match input {
            HotlineInput::Mine(message) => self.take_mine(message),
            HotlineInput::MailNotServed => {
                self.mine = None;
                self.not_served = Some(NOT_SERVED);
                list = Listing::Anew;
            }
            HotlineInput::Sessions(message) => {
                if matches!(
                    message,
                    StreamMessage::Snapshot(_) | StreamMessage::Resync(_)
                ) {
                    self.sessions_hold_until = None;
                }
                take(&mut self.sessions, message, SessionList::apply);
            }
            HotlineInput::SessionsEnded => {
                if self.sessions.is_some() {
                    self.sessions_hold_until = Some(now + SESSIONS_HOLD_FOR);
                }
            }
            HotlineInput::SessionsNotServed => {
                self.sessions = None;
                self.sessions_hold_until = None;
            }
            HotlineInput::Place(shown) => {
                match shown {
                    Shown::Away => {
                        list = Listing::Anew;
                        self.place.leaves();
                    }
                    Shown::BehindAnotherPlace => {
                        if let Some(id) = opening {
                            self.place.opens(id);
                        }
                    }
                    Shown::InFront => {}
                }
                self.shown = shown;
            }
            HotlineInput::Command(command) => {
                if let Some(done) = self.command(command) {
                    list = done.list.unwrap_or(list);
                    events.extend(done.event);
                }
            }
            HotlineInput::Text { message, answer } => self.take_text(message, answer, now),
            HotlineInput::TimePassed => {
                if self.sessions_hold_until.is_some_and(|at| now >= at) {
                    self.sessions = None;
                    self.sessions_hold_until = None;
                }
            }
        }
        self.renew(list);
        events.extend(self.says_how_many_wait());
        events.extend(self.asks_for_a_text(now));
        events
    }

    fn command(&mut self, command: HotlineCommand) -> Option<Done> {
        let just = |event| Done {
            event: Some(event),
            list: None,
        };
        match command {
            HotlineCommand::Next => self.place.go(Toward::Next),
            HotlineCommand::Previous => self.place.go(Toward::Previous),
            HotlineCommand::Open(id) => {
                self.place.select(&id);
                return self.opens_the_selected().map(just);
            }
            HotlineCommand::OpenSelected => {
                return match self.place.came_since_the_silence() {
                    Some(0) => Some(just(HotlineEvent::Done)),
                    Some(_) => Some(Done {
                        event: None,
                        list: Some(Listing::ShowsWhatCame),
                    }),
                    None => self.opens_the_selected().map(just),
                };
            }
            HotlineCommand::GoToSession => {
                let session = self.place.selected()?.item.session()?;
                let Some(session) = self.session(session) else {
                    return Some(just(HotlineEvent::SessionIsGone));
                };
                let id = session.id.clone();
                return Some(just(match &session.place {
                    Place::Workspace { workspace } => HotlineEvent::SessionAsked {
                        workspace: workspace.clone(),
                        session: id,
                    },
                    Place::Home { .. } | Place::Free => HotlineEvent::TerminalAsked(SessionName {
                        id,
                        name: session.name.clone(),
                    }),
                }));
            }
        }
        None
    }

    /// Nothing opens the terminal of a permission but the key for it: there the next key would say yes.
    fn opens_the_selected(&mut self) -> Option<HotlineEvent> {
        let question = self.place.selected()?.item.question()?;
        let event = HotlineEvent::SafehouseAsked {
            safehouse: question.safehouse.clone(),
            message: question.message.clone(),
        };
        self.opening = Some(ItemId::Message(question.message.clone()));
        Some(event)
    }

    fn take_mine(&mut self, message: MailMessage) {
        let is_whole = match &message {
            StreamMessage::Snapshot(_) | StreamMessage::Resync(_) => true,
            StreamMessage::Change(_) => false,
        };
        take(&mut self.mine, message, MyMail::apply);
        if let Some(mine) = &mut self.mine {
            self.not_served = None;
            if is_whole {
                self.texts.keep_those_of(&mut mine.state);
                self.without_text.clear();
                self.not_answered.clear();
            }
            self.texts.complete(&mut mine.state);
        }
    }

    fn take_text(
        &mut self,
        message: MessageId,
        answer: Result<ListedMessages, NoText>,
        now: Timestamp,
    ) {
        self.asking = Asking::Nothing;
        let text = answer.and_then(|listed| {
            let mut messages = listed.messages.into_iter().filter_map(|it| it.message);
            let it = messages.find(|it| it.id == message).ok_or(NoText::Never)?;
            Ok(Text {
                body: it.body,
                cut: it.cut,
            })
        });
        match text {
            Ok(text) => {
                if text.body.as_str().is_empty() {
                    self.without_text.push(message.clone());
                }
                if let Some(mine) = &mut self.mine {
                    self.texts.found(&message, text, &mut mine.state);
                }
            }
            Err(NoText::Never) => self.without_text.push(message),
            Err(NoText::NotNow) => {
                self.not_answered.push(message);
                self.asks_again_at = Some(now + ASKS_AGAIN_AFTER);
            }
        }
    }

    /// The questions on the list whose text my mailbox left out, and that somebody may have.
    fn lack_a_text(&self) -> impl Iterator<Item = &Waiting> {
        let rows = self.place.rows().iter().filter(|it| it.left.is_none());
        rows.filter_map(|row| {
            let question = row.item.question()?;
            (self.lacks(&row.item) == Some(NoTextYet::OnItsWay)).then_some(question)
        })
    }

    fn lacks(&self, item: &Item) -> Option<NoTextYet> {
        let question = item.question().filter(|_| item.lacks_its_text())?;
        Some(match self.without_text.contains(&question.message) {
            true => NoTextYet::NobodyHasIt,
            false => NoTextYet::OnItsWay,
        })
    }

    fn asks_for_a_text(&mut self, now: Timestamp) -> Option<HotlineEvent> {
        if self.asks_again_at.is_some_and(|at| now >= at) {
            self.asks_again_at = None;
            self.not_answered.clear();
        }
        if self.asking == Asking::Waits || self.shown == Shown::Away {
            return None;
        }
        let is_free = |it: &&Waiting| !self.not_answered.contains(&it.message);
        let event = self
            .lack_a_text()
            .find(is_free)
            .map(|it| HotlineEvent::TextAsked {
                message: it.message.clone(),
                // The position of a message is the number in its ID.
                list: ListMessages {
                    of: MessagesOf::Scope(Scope::Safehouse {
                        id: it.safehouse.clone(),
                    }),
                    since: Since::After(it.message.number().get() - 1),
                    most: 1,
                },
            });
        self.asking = match event {
            Some(_) => Asking::Waits,
            None => Asking::Nothing,
        };
        event
    }

    fn renew(&mut self, list: Listing) {
        let rows = self.all_that_waits();
        self.view.waits = rows.iter().filter(|it| it.waits()).count();
        let permissions = match self.sessions {
            Some(_) => Waits::Known,
            None => Waits::NotKnown,
        };
        match list {
            Listing::Anew => {
                let waits = match self.mine {
                    Some(_) => permissions,
                    None => Waits::NotKnown,
                };
                self.place.anew(rows, waits);
            }
            Listing::GoesOn => self.place.go_on(rows, permissions),
            Listing::ShowsWhatCame => self.place.show_what_came(rows, permissions),
        }
        let mut rows = self.place.rows().to_vec();
        for row in &mut rows {
            row.lacks = self.lacks(&row.item);
        }
        let me = self.mine.as_ref().map(|it| &it.state.me);
        let who = rows.iter().filter_map(|it| it.item.question());
        self.view.names = Names::new(who.map(|it| &it.from), me);
        self.view.rows = rows;
        self.view.selected = self.place.selected_id().cloned();
        self.view.came_since_the_silence = self.place.came_since_the_silence();
        let is_quiet = self.view.came_since_the_silence.is_none() && !self.place.has_an_open_row();
        self.view.not_known = match (&self.mine, permissions) {
            _ if !is_quiet => None,
            (None, _) => Some(NotKnown::Mail),
            (Some(_), Waits::NotKnown) => Some(NotKnown::Sessions),
            (Some(_), Waits::Known) => None,
        };
        self.view.not_served = self.not_served;
    }

    fn says_how_many_wait(&mut self) -> Option<HotlineEvent> {
        let waits = self.view.waits;
        let said = std::mem::replace(&mut self.said, waits);
        (said != waits).then_some(HotlineEvent::Waits(waits))
    }

    fn all_that_waits(&self) -> Vec<RowView> {
        let mine = self.mine.iter().map(|it| &it.state);
        let waits: Vec<_> = mine.clone().flat_map(|it| &it.waits).collect();
        // The one that a question stands for is told to be over a moment later.
        let is_replaced = |it: &Waiting| {
            let mut others = waits.iter();
            others.any(|other| other.instead_of.as_ref() == Some(&it.message))
        };
        let messages = waits.iter().filter(|it| !is_replaced(it));
        let messages = messages.map(|it| Item::Message(Box::new((*it).clone())));
        let went_on = mine.flat_map(|it| &it.went_on);
        let went_on = went_on.map(|it| Item::WentOn(Box::new(it.clone())));
        let blocked = self.all_sessions().iter().filter_map(item::blocked);
        let blocked = blocked.map(|it| Item::Permission(Box::new(it)));
        let items = messages.chain(went_on).chain(blocked);
        items.map(|item| self.row(item)).collect()
    }

    fn row(&self, item: Item) -> RowView {
        let decided = item.decided();
        let session = item.session().and_then(|id| self.session(id));
        RowView {
            group: Group::of(&item, decided),
            standing: Standing::of(session),
            version: Version::AsItWas,
            lacks: None,
            left: None,
            decided,
            item,
        }
    }

    /// Whether the session is there that asks what I am at.
    pub(crate) fn has_the_session(&self) -> bool {
        let session = self.selected().and_then(|it| it.item.session());
        session.is_some_and(|it| self.session(it).is_some())
    }

    fn session(&self, id: &SessionId) -> Option<&Session> {
        self.all_sessions().iter().find(|it| it.id == *id)
    }

    fn all_sessions(&self) -> &[Session] {
        let sessions = self.sessions.as_ref();
        sessions.map_or(&[], |it| &it.state.sessions)
    }
}

/// How the rows of the place are made of what waits now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Listing {
    Anew,
    GoesOn,
    ShowsWhatCame,
}

/// What a command did beyond the place.
struct Done {
    event: Option<HotlineEvent>,
    list: Option<Listing>,
}

impl RowView {
    /// Whether it waits for my answer.
    pub fn waits(&self) -> bool {
        match self.item {
            Item::Message(_) | Item::Permission(_) => self.left.is_none(),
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
