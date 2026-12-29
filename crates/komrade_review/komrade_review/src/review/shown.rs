//! The files that a change is shown with: at which of its heads they are, when the clones are asked for that head, and
//! which files are held.
//!
//! A change can have two heads, and two clients can follow it with one each, so the files are held for each head by itself.

use std::collections::{BTreeMap, BTreeSet};

use super::{FetchFrom, Output, Review, local_head_to_fetch, pushed_head_to_fetch};
use crate::change::ChangeId;
use crate::commits::{CommitRange, HeadToFetch};
use crate::content::ChangeContent;
use crate::event::ChangeHead;
use crate::files::{ChangeFiles, FilesAtHead};
use crate::vocabulary::{CommitId, ForgeHost, Timestamp};

/// The files that review holds or waits for, of each head of a change that somebody followed it with.
pub(super) type HeldFiles = BTreeMap<(ChangeId, ChangeHead), ChangeFiles>;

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
        held.cloned().unwrap_or_default()
    }

    /// When the files that who follows the change of `content` with `unread` is shown were fetched, when they are the ones of
    /// its local head.
    pub(super) fn local_fetched_at(
        &self,
        change: &ChangeId,
        content: &ChangeContent,
        unread: ChangeHead,
    ) -> Option<Timestamp> {
        let is_local = content.heads.shown(unread) == Some(ChangeHead::Local);
        let files = self.files_shown(change, content, unread);
        files.ready().filter(|_| is_local)?;
        self.fetched_at.get(change).copied()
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
            let is_held = held.and_then(ChangeFiles::ready).is_some();
            // The feed of a forge brings a pushed head up to date. Nobody else does it for a local one.
            let is_refreshed =
                is_held && head.which == ChangeHead::Local && self.refreshed.contains(change);
            if held.and_then(ChangeFiles::head) != Some(&head.head) {
                let head = head.head.clone();
                self.files.insert(key, ChangeFiles::Fetching { head });
            } else if count_from.is_none() && !is_refreshed {
                continue;
            }
            outputs.push(self.fetch(change, head, count_from));
        }
        for head in others {
            if let Some(count_from) = self.count_from(change, &head.head) {
                outputs.push(self.fetch(change, head, Some(count_from)));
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

    fn fetch(&self, change: &ChangeId, head: HeadToFetch, count_from: Option<CommitId>) -> Output {
        let is_off = self.is_off(&ForgeHost::of(&change.repository));
        Output::Fetch {
            change: change.clone(),
            from: match head.which {
                ChangeHead::Pushed if is_off => FetchFrom::TheCloneAlone,
                // A local head comes from the checkout on this machine, whatever its forge is.
                ChangeHead::Pushed | ChangeHead::Local => FetchFrom::Anywhere,
            },
            head,
            count_from,
        }
    }

    /// The clones answered about the commit `head`, as the head `which` of `change`.
    /// An answer about another commit than the one review waits for came too late, and is left out.
    /// A local head that is held and was asked for again can have another base by now. When that fails, what is held stays.
    pub(super) fn fetched(
        &mut self,
        change: ChangeId,
        which: ChangeHead,
        head: &CommitId,
        files: ChangeFiles,
        now: Timestamp,
    ) {
        let key = (change, which);
        let is_waited_for = match (self.files.get(&key), which) {
            (Some(ChangeFiles::Fetching { head: asked }), _) => asked == head,
            (Some(ChangeFiles::Ready(held)), ChangeHead::Local) => {
                held.range.head == *head && files.ready().is_some()
            }
            _ => false,
        };
        if !is_waited_for {
            return;
        }
        if which == ChangeHead::Local && files.ready().is_some() {
            self.fetched_at.insert(key.0.clone(), now);
        }
        self.files.insert(key, files);
    }

    /// Someone starts to follow `change` with `unread`: the files that were not there are asked for again.
    pub(super) fn look_again(&mut self, change: &ChangeId, unread: ChangeHead) {
        let content = self.contents.get(change);
        let Some(shown) = content.and_then(|content| content.heads.shown(unread)) else {
            return;
        };
        let key = (change.clone(), shown);
        if matches!(self.files.get(&key), Some(ChangeFiles::Unavailable { .. })) {
            self.files.remove(&key);
        }
    }

    /// Whether files of `change` are held, or on their way.
    pub(super) fn has_files(&self, change: &ChangeId) -> bool {
        self.files.keys().any(|(held, _)| held == change)
    }

    pub(super) fn let_go_of_files(&mut self, change: &ChangeId) {
        self.files.retain(|(held, _), _| held != change);
        self.fetched_at.remove(change);
        self.followed_last.remove(change);
    }

    /// The files of `change` at `range`, when they are held.
    pub(super) fn files_at(&self, change: &ChangeId, range: &CommitRange) -> Option<&FilesAtHead> {
        let held = HEADS.map(|head| self.files.get(&(change.clone(), head)));
        let ready = held.into_iter().flatten().filter_map(ChangeFiles::ready);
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
