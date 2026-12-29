use komrade_kernel::{Address, MessageId, SafehouseId, SessionId};
use serde::{Deserialize, Serialize};

use crate::{Asks, Cut, Kind, ListedSafehouse, MailText, Timestamp};

/// The live state: my own mailbox.
///
/// `{ "me": "tom", "unread": 1, "waits": [ … ], "safehouses": [ … ] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MyMail {
    /// My address.
    pub me: Address,
    /// How many messages to me I did not read.
    pub unread: usize,
    /// What wants an answer or an action of me, by ID, which is the oldest first.
    pub waits: Vec<Waiting>,
    /// The questions to me whose asker went on without my answer, until I read that or answer all the same, by the ID of what says so. They are not
    /// in `waits`, and nobody waits for me with them. Missing when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub went_on: Vec<WentOnWithoutMe>,
    /// Those with something unread or a question to me, and the 50 newest of the others, by ID.
    pub safehouses: Vec<ListedSafehouse>,
    /// Those that belong above and that the daemon cannot read, by ID. Missing when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unreadable: Vec<SafehouseId>,
}

/// A message that somebody waits for me to answer, or to act on, with all that it says.
///
/// It never changes, but for its body, which is left out while the older ones take all the room, and is there again
/// once there is some.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    pub message: MessageId,
    pub safehouse: SafehouseId,
    #[serde(rename = "type")]
    pub kind: Kind,
    /// What whoever wrote it was called then, which may be another session now.
    pub from: Address,
    /// The session that wrote it, whatever it is called now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionId>,
    /// In the words of whoever it is from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<MailText>,
    /// As in a [`Message`](crate::Message), and what follows too.
    pub body: MailText,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asks: Option<Box<Asks>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead_of: Option<MessageId>,
    pub sent_at: Timestamp,
    /// Missing when the body is whole. `read` has all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<Cut>,
}

/// A question to me whose asker went on without my answer. It changes as a [`Waiting`] does, and what waits for me
/// takes the room first, so a new question can take the body of this one away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WentOnWithoutMe {
    /// The message that says so.
    pub message: MessageId,
    /// What they did, in their words.
    pub with: MailText,
    /// The number of the answer that it is, of those that the question gives to choose from. Missing when they do not say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub took: Option<usize>,
    pub sent_at: Timestamp,
    pub question: Waiting,
}

/// What one part of my mailbox is now.
///
/// `{ "change": "waiting-left", "message": "msg-7f3a9c-815" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum MyMailChange {
    UnreadChanged {
        unread: usize,
    },
    WaitingChanged {
        waiting: Box<Waiting>,
    },
    /// Nobody waits for me to do something about it any more.
    WaitingLeft {
        message: MessageId,
    },
    WentOnChanged {
        went_on: Box<WentOnWithoutMe>,
    },
    /// I read that they went on, or answered all the same.
    WentOnLeft {
        message: MessageId,
    },
    SafehouseChanged {
        safehouse: Box<ListedSafehouse>,
    },
    /// It is not among those that are listed any more. It is still there.
    SafehouseLeft {
        id: SafehouseId,
    },
    UnreadableChanged {
        unreadable: Vec<SafehouseId>,
    },
    /// A change of a later version. What it says is not known, so what a client has may not be current until it follows
    /// again.
    #[serde(other)]
    Unknown,
}

impl MyMail {
    /// What to apply to this one to have `later`, which is the same person's.
    pub fn changes_to(&self, later: &Self) -> Vec<MyMailChange> {
        let mut changes = Vec::new();
        if self.unread != later.unread {
            changes.push(MyMailChange::UnreadChanged {
                unread: later.unread,
            });
        }
        let changed = later.waits.iter().filter(|it| !self.waits.contains(it));
        changes.extend(changed.map(|it| MyMailChange::WaitingChanged {
            waiting: Box::new(it.clone()),
        }));
        let waits = |id: &MessageId| later.waits.iter().any(|it| it.message == *id);
        let left = self.waits.iter().filter(|it| !waits(&it.message));
        changes.extend(left.map(|it| MyMailChange::WaitingLeft {
            message: it.message.clone(),
        }));
        let changed = later.went_on.iter().filter(|it| !self.went_on.contains(it));
        changes.extend(changed.map(|it| MyMailChange::WentOnChanged {
            went_on: Box::new(it.clone()),
        }));
        let is_there = |id: &MessageId| later.went_on.iter().any(|it| it.message == *id);
        let left = self.went_on.iter().filter(|it| !is_there(&it.message));
        changes.extend(left.map(|it| MyMailChange::WentOnLeft {
            message: it.message.clone(),
        }));
        let changed = later.safehouses.iter();
        let changed = changed.filter(|it| !self.safehouses.contains(it));
        changes.extend(changed.map(|it| MyMailChange::SafehouseChanged {
            safehouse: Box::new(it.clone()),
        }));
        let is_listed = |id: &SafehouseId| later.safehouses.iter().any(|it| it.id == *id);
        let left = self.safehouses.iter().filter(|it| !is_listed(&it.id));
        changes.extend(left.map(|it| MyMailChange::SafehouseLeft { id: it.id.clone() }));
        if self.unreadable != later.unreadable {
            changes.push(MyMailChange::UnreadableChanged {
                unreadable: later.unreadable.clone(),
            });
        }
        changes
    }

    /// Takes in `change`, and nothing of one that is [`Unknown`](MyMailChange::Unknown).
    pub fn apply(&mut self, change: MyMailChange) {
        match change {
            MyMailChange::UnreadChanged { unread } => self.unread = unread,
            MyMailChange::WaitingChanged { waiting } => {
                let at = self
                    .waits
                    .binary_search_by(|it| it.message.cmp(&waiting.message));
                match at {
                    Ok(at) => self.waits[at] = *waiting,
                    Err(at) => self.waits.insert(at, *waiting),
                }
            }
            MyMailChange::WaitingLeft { message } => self.waits.retain(|it| it.message != message),
            MyMailChange::WentOnChanged { went_on } => {
                let at = self
                    .went_on
                    .binary_search_by(|it| it.message.cmp(&went_on.message));
                match at {
                    Ok(at) => self.went_on[at] = *went_on,
                    Err(at) => self.went_on.insert(at, *went_on),
                }
            }
            MyMailChange::WentOnLeft { message } => self.went_on.retain(|it| it.message != message),
            MyMailChange::SafehouseChanged { safehouse } => {
                match self
                    .safehouses
                    .binary_search_by(|it| it.id.cmp(&safehouse.id))
                {
                    Ok(at) => self.safehouses[at] = *safehouse,
                    Err(at) => self.safehouses.insert(at, *safehouse),
                }
            }
            MyMailChange::SafehouseLeft { id } => self.safehouses.retain(|it| it.id != id),
            MyMailChange::UnreadableChanged { unreadable } => self.unreadable = unreadable,
            MyMailChange::Unknown => {}
        }
    }
}
