use komrade_kernel::{Address, MessageId, SafehouseId, SessionId};
use serde::{Deserialize, Serialize};

use crate::{Kind, ListedSafehouse, MailText, Timestamp};

/// The live state: my own mailbox.
///
/// `{ "me": "tom", "unread": 1, "waits": [ … ], "safehouses": [ … ] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MyMail {
    /// My address.
    pub me: Address,
    /// How many messages to me I did not read.
    pub unread: usize,
    /// What wants an answer or an action of me, the oldest first.
    pub waits: Vec<Waiting>,
    /// Those with something unread or a question to me, and the 50 newest of the others, by ID.
    pub safehouses: Vec<ListedSafehouse>,
    /// Those that belong above and that the daemon cannot read, by ID. Missing when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unreadable: Vec<SafehouseId>,
}

/// A message that somebody waits for me to answer, or to act on.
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
    pub sent_at: Timestamp,
}

/// What one part of my mailbox is now.
///
/// `{ "change": "waits-changed", "unread": 0, "waits": [] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum MyMailChange {
    WaitsChanged {
        unread: usize,
        waits: Vec<Waiting>,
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
        if (self.unread, &self.waits) != (later.unread, &later.waits) {
            changes.push(MyMailChange::WaitsChanged {
                unread: later.unread,
                waits: later.waits.clone(),
            });
        }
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
            MyMailChange::WaitsChanged { unread, waits } => {
                self.unread = unread;
                self.waits = waits;
            }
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
