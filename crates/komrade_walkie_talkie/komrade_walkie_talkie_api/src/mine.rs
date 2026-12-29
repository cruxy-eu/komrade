use komrade_kernel::{Address, SafehouseId};
use serde::{Deserialize, Serialize};

use crate::ListedSafehouse;

/// The live state: my own mailbox.
///
/// `{ "me": "tom", "unread": 1, "safehouses": [ … ] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MyMail {
    /// My address.
    pub me: Address,
    /// How many messages to me I did not read.
    pub unread: usize,
    /// Those with something unread, and the 50 newest of the others, by ID.
    pub safehouses: Vec<ListedSafehouse>,
    /// Those that belong above and that the daemon cannot read, by ID. Missing when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unreadable: Vec<SafehouseId>,
}

/// What one part of my mailbox is now.
///
/// `{ "change": "unread-changed", "unread": 2 }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum MyMailChange {
    UnreadChanged {
        unread: usize,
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
