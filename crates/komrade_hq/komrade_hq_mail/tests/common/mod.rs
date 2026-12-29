//! A mail state that is driven as the app drives it, with small safehouses.

#![allow(dead_code)]

use std::collections::BTreeSet;

use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_mail::{
    ListView, MailCommand, MailEvent, MailInput, MailState, OpenView, OpensAt, QuestionId,
    ScopeSaid, Shown,
};
use komrade_hq_shell::Timestamp;
use komrade_walkie_talkie_api::{
    Kind, LastMessage, ListedSafehouse, ListedSafehouses, MailText, MyMail, MyMailChange, Newest,
    NewestChange, Opener, SafehouseId, Scope, Waiting, WorkspaceAddress, Writer,
};

pub const API: &str = "claude@kp/0.19/api";
pub const DOCS: &str = "claude@gmq/docs";

pub fn at(seconds: i64) -> Timestamp {
    Timestamp::UNIX_EPOCH + chrono::TimeDelta::seconds(seconds)
}

pub fn id(number: u64) -> SafehouseId {
    format!("sh-7f3a9c-{number}").parse().unwrap()
}

pub fn workspace() -> WorkspaceAddress {
    "kp/0.19/api".parse().unwrap()
}

pub fn in_safehouse(number: u64) -> Scope {
    Scope::Safehouse { id: id(number) }
}

pub fn of_workspace() -> Scope {
    Scope::Workspace {
        address: workspace(),
    }
}

/// The safehouse `number` between me and `with`, whose newest message was sent at the second `number`.
pub fn safehouse(number: u64, with: &str, unread: usize) -> ListedSafehouse {
    ListedSafehouse {
        id: id(number),
        subject: MailText::new(format!("Subject {number}")),
        opened_by: Opener {
            from: with.parse().unwrap(),
            written_by: Writer::Agent,
        },
        with: vec![with.parse().unwrap(), "tom".parse().unwrap()],
        messages: 1,
        unread,
        open_question: None,
        last_at: at(number.try_into().unwrap()),
        last: Some(LastMessage::Read {
            kind: Kind::Note,
            from: with.parse().unwrap(),
            written_by: Writer::Agent,
            text: MailText::new("Go on"),
        }),
    }
}

pub fn waiting(number: u64) -> Waiting {
    Waiting {
        message: format!("msg-7f3a9c-{number}").parse().unwrap(),
        safehouse: id(number),
        kind: Kind::Question,
        from: API.parse().unwrap(),
        session: Some("a1b2c3d4".into()),
        subject: None,
        body: MailText::default(),
        asks: None,
        instead_of: None,
        sent_at: at(0),
        cut: None,
    }
}

pub fn mine(safehouses: &[ListedSafehouse], waits: &[Waiting]) -> MyMail {
    MyMail {
        me: "tom".parse().unwrap(),
        unread: safehouses.iter().map(|it| it.unread).sum(),
        waits: waits.to_vec(),
        went_on: Vec::new(),
        safehouses: safehouses.to_vec(),
        unreadable: Vec::new(),
    }
}

pub fn listed(safehouses: &[ListedSafehouse]) -> ListedSafehouses {
    ListedSafehouses {
        of: "tom".parse().unwrap(),
        safehouses: safehouses.to_vec(),
        unreadable: Vec::new(),
        more: false,
        workspace_not_known: None,
    }
}

fn snapshot<S>(state: S) -> Snapshot<S> {
    Snapshot {
        run: RunId::from_random_bits(1),
        revision: Revision::new(1),
        state,
    }
}

pub fn opened(position: Option<u64>) -> ScopeSaid {
    ScopeSaid::Message(StreamMessage::Snapshot(snapshot(Newest { position })))
}

pub fn newest(position: u64) -> ScopeSaid {
    ScopeSaid::Message(StreamMessage::Change(Change {
        revision: Revision::new(position),
        change: NewestChange::Newest { position },
    }))
}

pub fn ended() -> ScopeSaid {
    ScopeSaid::Ended {
        reason: "it stopped".to_owned(),
    }
}

pub struct Mail {
    pub state: MailState,
    pub now: Timestamp,
    pub mine: MyMail,
    /// What it follows.
    pub follows: BTreeSet<Scope>,
    asked: Option<QuestionId>,
    marked: Option<QuestionId>,
    revision: u64,
    screen: Screen,
}

/// The screen as the view has it: it shows the messages where the state says, and stays there until I scroll.
struct Screen {
    /// How many messages of the usual height it has room for.
    room: usize,
    /// The messages that are taller than all of it.
    tall: BTreeSet<u64>,
    /// Which opening it shows.
    opened: Option<u64>,
    top: At,
    goes_on_at: Option<usize>,
}

/// Where the messages are on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// The message at this place is at the top, or the end at the bottom when less than the screen is under it.
    Top(usize),
    End,
}

impl Screen {
    /// The position up to which the ends of the messages of `open` are on the screen, or above it.
    fn shows(&mut self, open: &OpenView) -> Option<Option<u64>> {
        let opens_at = open.opens_at?;
        if self.opened != open.opened {
            self.opened = open.opened;
            self.goes_on_at = None;
            self.top = match opens_at {
                OpensAt::Unread(at) => At::Top(at),
                OpensAt::End => At::End,
            };
        }
        if let Some(at) = open.goes_on_at
            && self.goes_on_at != open.goes_on_at
        {
            self.goes_on_at = Some(at);
            self.top = At::Top(at);
        }
        let positions: Vec<_> = open.messages.iter().map(|it| it.position).collect();
        let At::Top(top) = self.top else {
            // Of a screen that is at the end, that is a place too.
            self.top = At::Top(positions.len().saturating_sub(self.room));
            return Some(positions.last().copied());
        };
        let below = positions.iter().skip(top).take(self.room);
        let ends = below.take_while(|it| !self.tall.contains(it)).count();
        let ends = match ends {
            0 => top,
            // The end is at the bottom when less than the screen is under the one at the top.
            _ => (top + ends).min(positions.len()),
        };
        Some(ends.checked_sub(1).map(|at| positions[at]))
    }
}

impl Mail {
    /// With this mail of mine, and none in sight.
    pub fn with(mine: MyMail) -> Self {
        let mut mail = Self {
            state: MailState::new(),
            now: at(1_000),
            mine: mine.clone(),
            follows: BTreeSet::new(),
            asked: None,
            marked: None,
            revision: 1,
            screen: Screen {
                room: usize::MAX,
                tall: BTreeSet::new(),
                opened: None,
                top: At::End,
                goes_on_at: None,
            },
        };
        mail.takes(MailInput::Mine(StreamMessage::Snapshot(snapshot(mine))));
        mail
    }

    /// What comes of `input`, and of the screen that shows the messages then, but for what it follows now.
    pub fn takes(&mut self, input: MailInput) -> Vec<MailEvent> {
        let mut others = self.takes_alone(input);
        others.extend(self.draws());
        others
    }

    /// Gives the screen room for this many messages, of which those at `tall` are taller than all of it.
    pub fn has_room_for(&mut self, room: usize, tall: &[u64]) {
        self.screen.room = room;
        self.screen.tall = tall.iter().copied().collect();
    }

    pub fn scrolls_to(&mut self, at: At) -> Vec<MailEvent> {
        self.screen.top = at;
        self.draws()
    }

    fn draws(&mut self) -> Vec<MailEvent> {
        let Some(open) = &self.state.view().open else {
            return Vec::new();
        };
        let Some(up_to) = self.screen.shows(open) else {
            return Vec::new();
        };
        let safehouse = open.id.clone();
        let in_view = MailCommand::InView { safehouse, up_to };
        self.takes_alone(MailInput::Command(in_view))
    }

    /// The same while nothing is drawn, as when the window is on another Space.
    pub fn takes_alone(&mut self, input: MailInput) -> Vec<MailEvent> {
        let mut others = Vec::new();
        for event in self.state.handle(input, self.now) {
            match &event {
                MailEvent::MessagesAsked { question, .. } => self.asked = Some(*question),
                MailEvent::MarkAsked { question, .. } => self.marked = Some(*question),
                _ => {}
            }
            match event {
                MailEvent::Follow(scopes) => self.follows = scopes,
                other => others.push(other),
            }
        }
        others
    }

    /// The question for messages that was asked last.
    pub fn last_asked(&self) -> QuestionId {
        self.asked.expect("messages were asked for")
    }

    pub fn last_marked(&self) -> QuestionId {
        self.marked.expect("something was marked")
    }

    /// What the daemon says once my mail is `later`.
    pub fn mine_is(&mut self, later: MyMail) -> Vec<MailEvent> {
        let mut events = Vec::new();
        for change in self.mine.changes_to(&later) {
            events.extend(self.changes(change));
        }
        self.mine = later;
        events
    }

    pub fn changes(&mut self, change: MyMailChange) -> Vec<MailEvent> {
        self.revision += 1;
        let revision = Revision::new(self.revision);
        self.takes(MailInput::Mine(StreamMessage::Change(Change {
            revision,
            change,
        })))
    }

    pub fn shows(&mut self, shown: Shown) -> Vec<MailEvent> {
        self.takes(MailInput::InSight(Some(shown)))
    }

    pub fn does(&mut self, command: MailCommand) -> Vec<MailEvent> {
        self.takes(MailInput::Command(command))
    }

    pub fn said(&mut self, scope: Scope, said: ScopeSaid) -> Vec<MailEvent> {
        self.takes(MailInput::Scope { scope, said })
    }

    /// Lets the time come that the state asked to be woken at.
    pub fn wakes(&mut self) -> Vec<MailEvent> {
        self.now = self.state.wakes_at().expect("it waits for a moment");
        self.takes(MailInput::TimePassed)
    }

    pub fn open(&self) -> &OpenView {
        self.state.view().open.as_ref().expect("one is selected")
    }

    pub fn list(&self) -> &ListView {
        self.state.view().list.as_ref().expect("mail is in sight")
    }

    pub fn rows(&self) -> Vec<SafehouseId> {
        self.list().rows.iter().map(|it| it.id.clone()).collect()
    }

    pub fn selected(&self) -> Option<SafehouseId> {
        let mut rows = self.list().rows.iter();
        rows.find(|it| it.is_selected).map(|it| it.id.clone())
    }
}
