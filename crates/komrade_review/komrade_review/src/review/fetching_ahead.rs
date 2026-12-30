//! The heads that review has its clones fetch before anyone opens their change, so that an unread one opens at once, also
//! without the internet.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::Repository;

use super::{Output, Review, local_head_to_fetch, pushed_head_to_fetch};
use crate::change::ChangeId;
use crate::commits::HeadToFetch;
use crate::content::ChangeContent;
use crate::event::ChangeHead;
use crate::marks::ReadState;
use crate::vocabulary::{CommitId, ForgeHost, Timestamp};

/// What review had fetched ahead, and what is due.
#[derive(Debug, Clone, Default)]
pub(super) struct FetchingAhead {
    /// The changes whose pushed head is due since the last delivery of a forge, the one that changed last first.
    due: Vec<ChangeId>,
    /// The last head of each change that its clone was asked for ahead.
    asked: BTreeMap<(ChangeId, ChangeHead), Asked>,
}

#[derive(Debug, Clone)]
struct Asked {
    head: CommitId,
    became: Became,
}

/// What became of a head that a clone was asked for ahead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Became {
    OnItsWay,
    Fetched,
    /// It is not asked for again before its wait is over: nothing says that it would be another answer now.
    NotFetched,
}

impl Review {
    /// Asks for the heads of unread changes while someone follows review: each local one, and the pushed ones that are due.
    ///
    /// One head of a repository is asked for at a time: one fetch at a time writes into its clone, so a change that I open
    /// waits for one at most.
    pub(super) fn fetch_ahead(&mut self, outputs: &mut Vec<Output>) {
        if self.followers == 0 {
            self.ahead.due.clear();
            return;
        }
        let changes = &self.changes;
        let asked = &mut self.ahead.asked;
        asked.retain(|(change, _), _| changes.get(change).is_some());
        let on_their_way = asked.iter().filter(|(_, it)| it.became == Became::OnItsWay);
        let mut busy: BTreeSet<Repository> = on_their_way
            .map(|((change, _), _)| change.repository.clone())
            .collect();
        for (change, head) in self.wanted_ahead() {
            if !busy.insert(change.repository.clone()) {
                continue;
            }
            let asked = Asked {
                head: head.head.clone(),
                became: Became::OnItsWay,
            };
            self.ahead.asked.insert((change.clone(), head.which), asked);
            let counted = (change.clone(), head.head.clone());
            if let Some(from) = self.counted.get_mut(&counted) {
                // Whoever asked before got no count, as while the forge could not be reached.
                from.retain(|_, since| since.is_some());
            }
            let count_from = self.count_from(&change, &head.head);
            outputs.push(Output::FetchAhead {
                change,
                head,
                count_from,
            });
        }
    }

    /// The clones answered about `head`, a head of `change` that they were asked for ahead.
    pub(super) fn was_fetched_ahead(&mut self, change: &ChangeId, head: &CommitId, became: Became) {
        for which in [ChangeHead::Local, ChangeHead::Pushed] {
            if let Some(asked) = self.ahead.asked.get_mut(&(change.clone(), which))
                && asked.became == Became::OnItsWay
                && asked.head == *head
            {
                asked.became = became;
            }
        }
    }

    /// The wait for `head`, a head of `change` that could not be fetched ahead, is over.
    pub(super) fn may_fetch_ahead_again(&mut self, change: &ChangeId, head: &CommitId) {
        self.ahead.asked.retain(|(asked_of, _), asked| {
            asked_of != change || asked.head != *head || asked.became != Became::NotFetched
        });
    }

    /// A forge delivered: of the unread changes of every forge together, the ones that changed last are due, as many as the
    /// configuration says. Those of a forge that is switched off take the place of no other.
    pub(super) fn say_what_is_due(&mut self) {
        let mut due = self.unread(ChangeHead::Pushed);
        due.retain(|change| !self.is_off(&ForgeHost::of(&change.repository)));
        due.truncate(self.config.fetch_ahead);
        self.ahead.due = due;
    }

    /// The changes whose head `which` is unread, the one that moved last first.
    fn unread(&self, which: ChangeHead) -> Vec<ChangeId> {
        let unread = self.contents.iter().filter_map(|(change, content)| {
            let head = content.heads.get(which)?;
            self.is_unread(change, content, which)
                .then_some((change, head.at))
        });
        let mut unread: Vec<(&ChangeId, Timestamp)> = unread.collect();
        unread.sort_by_key(|(_, at)| Reverse(*at));
        unread
            .into_iter()
            .map(|(change, _)| change.clone())
            .collect()
    }

    fn is_unread(&self, change: &ChangeId, content: &ChangeContent, which: ChangeHead) -> bool {
        let state = self.read_state(change, &content.heads, which);
        matches!(state, Some(ReadState::Unread { .. }))
    }

    /// The heads to ask for ahead now, the first one first: the local ones, which cost no network, and then the pushed ones
    /// that are due and still unread. A change that is followed has its heads fetched for its followers.
    fn wanted_ahead(&self) -> Vec<(ChangeId, HeadToFetch)> {
        let local = self.unread(ChangeHead::Local).into_iter();
        let local = local.filter_map(|change| {
            let summary = &self.contents.get(&change)?.summary;
            let head = local_head_to_fetch(&change, self.changes.get(&change)?, summary)?;
            Some((change, head))
        });
        let due = self.ahead.due.iter();
        let due = due.filter(|change| !self.is_off(&ForgeHost::of(&change.repository)));
        let pushed = due.filter_map(|change| {
            let content = self.contents.get(change)?;
            let head = pushed_head_to_fetch(change, &content.summary)?;
            self.is_unread(change, content, head.which)
                .then(|| (change.clone(), head))
        });
        local
            .chain(pushed)
            .filter(|(change, head)| !self.is_followed(change) && self.is_missing(change, head))
            .collect()
    }

    /// Whether the clone was not asked yet for `head` of `change`, or holds it and was not asked to count from the read
    /// mark and the last verdict that the change has now.
    fn is_missing(&self, change: &ChangeId, head: &HeadToFetch) -> bool {
        let asked = self.ahead.asked.get(&(change.clone(), head.which));
        match asked.filter(|asked| asked.head == head.head) {
            None => true,
            Some(asked) => match asked.became {
                Became::OnItsWay | Became::NotFetched => false,
                Became::Fetched => !self.not_counted_from(change, &head.head).is_empty(),
            },
        }
    }
}
