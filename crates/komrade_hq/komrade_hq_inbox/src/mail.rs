//! The messages that wait for me, as far as the list is about them: which session each is from, and what stands over the
//! list for those that no card holds.

use std::collections::{BTreeSet, HashSet};

use komrade_hq_shell::{Timestamp, Within};
use komrade_kernel::{Address, SessionId};
use komrade_review_api::Inbox;

use crate::arrange::{self, Attached};

/// A message that waits for me.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingMail {
    /// The session that wrote it, or none when that was no session.
    pub session: Option<SessionId>,
    /// What whoever wrote it was called then.
    pub from: Address,
    /// When it was sent.
    pub since: Timestamp,
}

/// The card at the top of `Inbox`, for the messages whose session is on no other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailCard {
    pub messages: usize,
    /// Who wrote them, each once, whose message is the oldest first.
    pub from: Vec<Address>,
}

impl MailCard {
    pub(crate) fn of(mail: &[&WaitingMail]) -> Option<Self> {
        let mut named = BTreeSet::new();
        let from = mail.iter().map(|it| &it.from);
        let from = from.filter(|it| named.insert(it.to_string()));
        let from = from.cloned().collect();
        (!mail.is_empty()).then_some(Self {
            messages: mail.len(),
            from,
        })
    }
}

/// Those of `mail` that nothing of `inbox` shows while the list is about `within`. The cards of another project count:
/// the switch of factories says that something waits there, and says nothing of what is in no project.
pub(crate) fn on_no_card<'a>(
    mail: &'a [WaitingMail],
    inbox: &Inbox,
    within: &Within,
) -> Vec<&'a WaitingMail> {
    if mail.is_empty() {
        return Vec::new();
    }
    let mut on_a_card: HashSet<&SessionId> = HashSet::new();
    for group in &inbox.groups {
        if arrange::is_within(group, within) || arrange::project_of(&group.id).is_some() {
            let rows = group.rows.iter().flat_map(arrange::with_rows_under);
            on_a_card.extend(rows.flat_map(|row| row.sessions().map(|(id, _)| id)));
        }
    }
    let is_on_a_card =
        |it: &WaitingMail| it.session.as_ref().is_some_and(|id| on_a_card.contains(id));
    mail.iter().filter(|it| !is_on_a_card(it)).collect()
}
