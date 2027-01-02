//! What was written in the safehouse of a message, with each message under the one that it replies to.

use std::collections::BTreeMap;

use komrade_journal_api::{Entry, Kind, RepliesTo, Subject};
use komrade_kernel::{MessageId, SafehouseId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    /// Each one after the one that it is under.
    pub lines: Vec<Said>,
    pub begins: Begins,
}

/// One entry of a conversation: a message, or that it was handed over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub entry: Entry,
    /// How many it is under.
    pub depth: usize,
}

/// Where a conversation begins, as far as its entries say it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Begins {
    Here,
    /// The message that opened its safehouse has no entry here any more.
    Before,
}

impl Conversation {
    /// The one that `open` is of, in `entries`, the oldest first. None for an entry of no message, and for a message that
    /// is alone.
    pub(crate) fn of<'a>(
        open: &Entry,
        entries: impl Iterator<Item = &'a Entry> + Clone,
    ) -> Option<Self> {
        let (message, _) = message_of(open)?;
        let sent = || {
            entries.clone().filter_map(|entry| match &entry.kind {
                Kind::MessageSent { replies_to, .. } => {
                    let (id, safehouse) = message_of(entry)?;
                    Some((id, safehouse?, replies_to))
                }
                Kind::SessionStarted
                | Kind::SessionEnded
                | Kind::SessionStatusChanged { .. }
                | Kind::MainSessionNamed
                | Kind::WorkspacePlaced
                | Kind::WorkspaceAdopted
                | Kind::WorkspaceArchived
                | Kind::WorkspaceRemoved
                | Kind::WorkspaceWithdrawn
                | Kind::ChangeAppeared
                | Kind::ChangeMoved { .. }
                | Kind::ChangeLeft
                | Kind::PullRequestChanged { .. }
                | Kind::VerdictGiven { .. }
                | Kind::MessageHandedOver { .. }
                | Kind::ForgeAsked { .. }
                | Kind::DaemonStarted { .. }
                | Kind::EventsMissed { .. }
                | Kind::Unknown => None,
            })
        };
        let (_, safehouse, _) = sent().find(|(id, ..)| *id == message)?;
        let here = sent().filter(|(_, it, _)| *it == safehouse);
        let replies: BTreeMap<&MessageId, &RepliesTo> =
            here.map(|(id, _, replies_to)| (id, replies_to)).collect();

        let opens_it = |id: &&MessageId| SafehouseId::opened_by(id) == *safehouse;
        let begins = match replies.keys().any(opens_it) {
            true => Begins::Here,
            false => Begins::Before,
        };
        let mut first = Vec::new();
        let mut under: BTreeMap<&MessageId, Vec<&Entry>> = BTreeMap::new();
        for entry in entries {
            let Some((id, _)) = message_of(entry) else {
                continue;
            };
            let Some(replies_to) = replies.get(id) else {
                continue;
            };
            let above = match (&entry.kind, replies_to) {
                (Kind::MessageHandedOver { .. }, _) => Some(id),
                (_, RepliesTo::Message { id }) => replies.contains_key(id).then_some(id),
                (_, RepliesTo::Nothing | RepliesTo::Unknown) => None,
            };
            match above {
                Some(above) => under.entry(above).or_default().push(entry),
                None => first.push(entry),
            }
        }
        let lines = in_order(first, under);
        let is_alone = match begins {
            Begins::Here => lines.len() < 2,
            Begins::Before => false,
        };
        (!is_alone).then_some(Self { lines, begins })
    }
}

/// Every entry after the one that it is under, and those that are under the same one as they happened.
fn in_order(first: Vec<&Entry>, mut under: BTreeMap<&MessageId, Vec<&Entry>>) -> Vec<Said> {
    let mut lines = Vec::new();
    let mut waits: Vec<(usize, &Entry)> = first.into_iter().rev().map(|it| (0, it)).collect();
    while let Some((depth, entry)) = waits.pop() {
        lines.push(Said {
            entry: entry.clone(),
            depth,
        });
        if let Kind::MessageSent { .. } = &entry.kind
            && let Some((id, _)) = message_of(entry)
        {
            let replies = under.remove(id).unwrap_or_default();
            waits.extend(replies.into_iter().rev().map(|it| (depth + 1, it)));
        }
    }
    lines
}

/// The message that an entry is about, and its safehouse where the entry says it.
fn message_of(entry: &Entry) -> Option<(&MessageId, Option<&SafehouseId>)> {
    match entry.subject.as_ref()? {
        Subject::Message { id, safehouse } => Some((id, safehouse.as_ref())),
        Subject::Forge { .. }
        | Subject::Change { .. }
        | Subject::Workspace { .. }
        | Subject::Session { .. }
        | Subject::Unknown => None,
    }
}
