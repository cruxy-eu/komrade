//! The files that a change is shown with: at which of its heads they are, when the clones are asked for that head, and
//! which files are held.
//!
//! A change can have two heads, and two clients can follow it with one each, so the files are held for each head by itself.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::{FetchFrom, Output, Review, local_head_to_fetch, pushed_head_to_fetch};
use crate::change::ChangeId;
use crate::commits::{BaseRead, CommitRange, HeadToFetch};
use crate::content::ChangeContent;
use crate::event::ChangeHead;
use crate::files::{ChangeFiles, FilesAtHead};
use crate::vocabulary::{BranchName, CommitId, ForgeHost, Timestamp};

/// The files that review holds or waits for, of each head of a change that somebody followed it with.
pub(super) type HeldFiles = BTreeMap<(ChangeId, ChangeHead), Held>;

/// The files at one head of a change.
#[derive(Debug, Clone)]
pub(super) struct Held {
    /// The branch that the head is compared with. The same head has other files once that is another branch.
    against: BranchName,
    pub(super) files: ChangeFiles,
    /// When the clones last fetched them, while they are the ones of a local head whose base they read.
    fetched_at: Option<Timestamp>,
    asked: Asked,
}

/// Whether the clones still have to answer about the files that they were asked for, or for once more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    /// No refresh asks a second time: each would wait for the one before it, and a change that is opened for them all.
    OnItsWay,
    /// They answered with what they hold, compared with an old base. They are asked once more, which waits for the fetch that
    /// was in the way.
    BaseWaits,
    Answered,
}

/// What the clones answered about a head: its files, or why they are not there.
pub(super) struct FilesAnswer {
    pub(super) files: ChangeFiles,
    pub(super) base: BaseRead,
}

impl Held {
    pub(super) fn ready(&self) -> Option<&Arc<FilesAtHead>> {
        self.files.ready()
    }

    /// Whether a refresh asks for them again. A local head that was amended before it was fetched is waited for, though the
    /// clones answered: it may be there again.
    fn can_be_fetched_again(&self) -> bool {
        match &self.files {
            ChangeFiles::Ready(_) | ChangeFiles::Fetching { .. } => self.asked == Asked::Answered,
            ChangeFiles::NoPullRequest
            | ChangeFiles::NoBase { .. }
            | ChangeFiles::TooLarge { .. }
            | ChangeFiles::Unavailable { .. } => false,
        }
    }

    fn is_of(&self, head: &CommitId, against: &BranchName) -> bool {
        self.files.head() == Some(head) && self.against == *against
    }
}

/// Both heads that a change can have.
const HEADS: [ChangeHead; 2] = [ChangeHead::Pushed, ChangeHead::Local];

impl Review {
    /// How the files of the change of `content` stand for who follows it with `unread`.
    pub(super) fn files_shown(
        &self,
        change: &ChangeId,
        content: &ChangeContent,
        unread: ChangeHead,
    ) -> ChangeFiles {
        let Some(shown) = content.heads.shown(unread) else {
            return ChangeFiles::NoPullRequest;
        };
        if content.summary.base.is_none()
            && let Some(head) = content.heads.get(shown)
        {
            let head = head.commit.clone();
            return ChangeFiles::NoBase { head };
        }
        let held = self.files.get(&(change.clone(), shown));
        held.map(|held| held.files.clone()).unwrap_or_default()
    }

    /// When the files that who follows the change of `content` with `unread` is shown were fetched, when they are the ones of
    /// its local head.
    pub(super) fn local_fetched_at(
        &self,
        change: &ChangeId,
        content: &ChangeContent,
        unread: ChangeHead,
    ) -> Option<Timestamp> {
        let shown = content.heads.shown(unread)?;
        self.files.get(&(change.clone(), shown))?.fetched_at
    }

    /// Asks for the heads of the followed `change`: for the files at each that someone is shown, when they are not held,
    /// and for the commits past the read mark at both, since the inbox counts them for either.
    pub(super) fn ask_for_heads(&mut self, change: &ChangeId, outputs: &mut Vec<Output>) {
        let wanted = self.heads_to_fetch(change);
        for head in HEADS {
            if !wanted.contains_key(&head) {
                // Nobody names that head any more, or a branch to compare it with, so what was read of it is of no use.
                self.files.remove(&(change.clone(), head));
            }
        }
        let shown = self.heads_shown(change);
        // The shown ones first: when both are at one commit, the other has nothing left to count.
        let (shown, others): (Vec<HeadToFetch>, Vec<HeadToFetch>) = wanted
            .into_values()
            .partition(|head| shown.contains(&head.which));
        for head in shown {
            let count_from = self.count_from(change, &head.head);
            let key = (change.clone(), head.which);
            let held = self.files.get(&key);
            let is_refreshed = self.refreshed.contains(change)
                && held.is_some_and(|held| held.can_be_fetched_again());
            let base_waits = held.is_some_and(|held| held.asked == Asked::BaseWaits);
            if !held.is_some_and(|held| held.is_of(&head.head, &head.base)) {
                let fetching = Held {
                    against: head.base.clone(),
                    files: ChangeFiles::Fetching {
                        head: head.head.clone(),
                    },
                    fetched_at: None,
                    asked: Asked::OnItsWay,
                };
                self.files.insert(key, fetching);
            } else if is_refreshed || base_waits {
                if let Some(held) = self.files.get_mut(&key) {
                    held.asked = Asked::OnItsWay;
                }
                outputs.push(self.fetch(change, head, FetchFrom::WhereItIs, count_from));
                continue;
            } else if count_from.is_empty() {
                continue;
            }
            outputs.push(self.fetch(change, head, FetchFrom::Anywhere, count_from));
        }
        for head in others {
            let count_from = self.count_from(change, &head.head);
            if !count_from.is_empty() {
                outputs.push(self.fetch(change, head, FetchFrom::Anywhere, count_from));
            }
        }
    }

    /// Each head of `change` that can be fetched: git fetches a head with the branch that it is compared with.
    fn heads_to_fetch(&self, change: &ChangeId) -> BTreeMap<ChangeHead, HeadToFetch> {
        let known = self.changes.get(change);
        let summary = self.contents.get(change).map(|content| &content.summary);
        let (Some(known), Some(summary)) = (known, summary) else {
            return BTreeMap::new();
        };
        [
            pushed_head_to_fetch(change, summary),
            local_head_to_fetch(change, known, summary),
        ]
        .into_iter()
        .flatten()
        .map(|head| (head.which, head))
        .collect()
    }

    /// The heads that the followers of `change` are shown.
    pub(super) fn heads_shown(&self, change: &ChangeId) -> BTreeSet<ChangeHead> {
        let Some(content) = self.contents.get(change) else {
            return BTreeSet::new();
        };
        let followers = self.change_followers.keys();
        followers
            .filter(|(followed, _)| followed == change)
            .filter_map(|(_, unread)| content.heads.shown(*unread))
            .collect()
    }

    /// Asks for `head` from `from`, or from the clone alone while its forge is switched off.
    fn fetch(
        &self,
        change: &ChangeId,
        head: HeadToFetch,
        from: FetchFrom,
        count_from: BTreeSet<CommitId>,
    ) -> Output {
        let is_off = self.is_off(&ForgeHost::of(&change.repository));
        Output::Fetch {
            change: change.clone(),
            from: match head.which {
                ChangeHead::Pushed if is_off => FetchFrom::TheCloneAlone,
                // A local head comes from the checkout on this machine, whatever its forge is.
                ChangeHead::Pushed | ChangeHead::Local => from,
            },
            head,
            count_from,
        }
    }

    /// The clones answered about the commit `head`, as the head `which` of `change`, compared with the branch `against`.
    /// An answer about another commit or another branch than review waits for came too late, and is left out.
    /// The base of a head that is held and was asked for again can have moved. When that fails, what is held stays, and so it
    /// does when the clones have no more to say than what it was before.
    pub(super) fn fetched(
        &mut self,
        change: ChangeId,
        which: ChangeHead,
        head: &CommitId,
        against: &BranchName,
        FilesAnswer { files, base }: FilesAnswer,
        now: Timestamp,
    ) {
        let key = (change, which);
        let held = self.files.get_mut(&key);
        let Some(held) = held.filter(|held| held.is_of(head, against)) else {
            return;
        };
        let is_ready = files.ready().is_some();
        // The base moved, and the diff grew with it.
        let is_too_large = matches!(files, ChangeFiles::TooLarge { .. });
        let is_taken = match (&held.files, base) {
            (ChangeFiles::Fetching { .. }, BaseRead::Done) => true,
            // Against the base that is waited for it may be small enough, and what is too large is not read again.
            (ChangeFiles::Fetching { .. }, BaseRead::Waits) => is_ready,
            (ChangeFiles::Ready(_), BaseRead::Done) => is_ready || is_too_large,
            // Someone asked for a count alone, and these files are as new or newer.
            (ChangeFiles::Ready(_), BaseRead::Waits) => return,
            (
                ChangeFiles::NoPullRequest
                | ChangeFiles::NoBase { .. }
                | ChangeFiles::TooLarge { .. }
                | ChangeFiles::Unavailable { .. },
                BaseRead::Done | BaseRead::Waits,
            ) => false,
        };
        held.asked = match base {
            BaseRead::Done => Asked::Answered,
            BaseRead::Waits => Asked::BaseWaits,
        };
        if is_taken {
            held.files = files;
            let is_as_of_now = which == ChangeHead::Local && is_ready && base == BaseRead::Done;
            held.fetched_at = is_as_of_now.then_some(now);
        }
    }

    /// Someone starts to follow `change` with `unread`: the files that were not there are asked for again.
    pub(super) fn look_again(&mut self, change: &ChangeId, unread: ChangeHead) {
        let content = self.contents.get(change);
        let Some(shown) = content.and_then(|content| content.heads.shown(unread)) else {
            return;
        };
        let key = (change.clone(), shown);
        let is_missing = match self.files.get(&key).map(|held| &held.files) {
            Some(ChangeFiles::Unavailable { .. }) => true,
            // It may have been amended before it was fetched, and is there again.
            Some(ChangeFiles::Fetching { .. }) => shown == ChangeHead::Local,
            Some(
                ChangeFiles::Ready(_)
                | ChangeFiles::NoPullRequest
                | ChangeFiles::NoBase { .. }
                | ChangeFiles::TooLarge { .. },
            )
            | None => false,
        };
        if is_missing {
            self.files.remove(&key);
        }
    }

    /// Whether files of `change` are held, or on their way.
    pub(super) fn has_files(&self, change: &ChangeId) -> bool {
        self.files.keys().any(|(held, _)| held == change)
    }

    pub(super) fn let_go_of_files(&mut self, change: &ChangeId) {
        self.files.retain(|(held, _), _| held != change);
        self.followed_last.remove(change);
    }

    /// The files of `change` at `range`, when they are held.
    pub(super) fn files_at(&self, change: &ChangeId, range: &CommitRange) -> Option<&FilesAtHead> {
        let held = HEADS.map(|head| self.files.get(&(change.clone(), head)));
        let ready = held.into_iter().flatten().filter_map(Held::ready);
        ready.map(AsRef::as_ref).find(|files| files.range == *range)
    }
}

/// Which head of the change of `content` what I write on it is about: the one that is shown to whoever began to follow
/// it last, with `followed_last`.
pub(super) fn written_on(
    content: &ChangeContent,
    followed_last: Option<&ChangeHead>,
) -> ChangeHead {
    let unread = followed_last.copied().unwrap_or(ChangeHead::Pushed);
    content.heads.shown(unread).unwrap_or(unread)
}
