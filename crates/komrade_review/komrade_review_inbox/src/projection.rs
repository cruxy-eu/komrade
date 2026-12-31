//! The inbox as it follows review: what the sources of rows stated, and what review's events said since.

use std::collections::BTreeMap;

use komrade_kernel::{Repository, RepositoryCode};
use komrade_review::{
    ChangeHead, Changes, ReviewEvent, Source, SourceId, SourceKind, SourceStatus,
};

use crate::inbox::Inbox;
use crate::row::{RowsStated, StatedRows};

/// The inbox, kept current: it maps the changes of review and the rows of its sources to items.
///
/// It takes three things: what a source of rows [stated](Self::stated), an event of review that it
/// [heard](Self::heard), and the [codes](Self::coded) of the repositories. Each may make the inbox another one, and [`settle`](Self::settle) works that out,
/// reading what review knows of its changes through a view that only reads.
/// It holds no change, no pull request, no stack and no mark: it reads them from review each time, so the two never
/// differ.
///
/// It is worked out once with no read state, as the live state of review, and once more for each head that
/// [counts](Self::count) as unread for someone, with how I stand with each row for that head.
/// It works out nothing for a head that counts for nobody.
///
/// Nothing goes back: review never hears what the inbox shows.
/// The inbox is worked out again only after one of those, so whatever an item shows of a change
/// has an event of review behind it.
#[derive(Debug, Clone)]
pub struct InboxProjection {
    /// What each source of rows is called. A source is one of the inbox's when it has a key here.
    titles: BTreeMap<SourceId, String>,
    /// What each source of rows last stated.
    stated: BTreeMap<SourceId, StatedRows>,
    /// The code of each repository that has one, as they were last said.
    codes: BTreeMap<Repository, RepositoryCode>,
    /// Whether something was stated or heard since the inbox was last worked out.
    stale: bool,
    /// The inbox with no read state.
    inbox: Inbox,
    /// The inbox for each head that counts as unread for someone.
    counted: BTreeMap<ChangeHead, Inbox>,
}

/// What [`settle`](InboxProjection::settle) found to be another inbox than it was.
#[derive(Debug, Default)]
pub struct Settled<'a> {
    /// The inbox with no read state, when it is another one.
    pub inbox: Option<&'a Inbox>,
    /// The inbox for each head that counts, which is another one.
    pub counted: Vec<(ChangeHead, &'a Inbox)>,
}

impl InboxProjection {
    /// The inbox of these sources of rows, each under its title, before any of them said anything,
    /// over what review knows now.
    pub fn new(
        row_sources: impl IntoIterator<Item = (SourceId, String)>,
        changes: Changes<'_>,
    ) -> Self {
        let titles: BTreeMap<SourceId, String> = row_sources.into_iter().collect();
        let mut projection = Self {
            stated: titles
                .keys()
                .map(|source| (source.clone(), StatedRows::default()))
                .collect(),
            titles,
            codes: BTreeMap::new(),
            stale: false,
            inbox: Inbox::default(),
            counted: BTreeMap::new(),
        };
        projection.inbox = projection.work_out(changes, None);
        projection
    }

    /// The source `source` stated its rows: every one it has to show, as they were at one moment.
    ///
    /// Review has heard the [branches](RowsStated::branches) of the set by now, so each row that names a branch
    /// names a change that review knows.
    /// A set that is older than the one held of that source is left out, and so is one of a source that is none
    /// of the inbox's.
    pub fn stated(&mut self, source: &SourceId, stated: RowsStated) {
        if let Some(held) = self.stated.get_mut(source) {
            held.stated(stated);
            self.stale = true;
        }
    }

    /// The repositories have these codes now, and no other has one: each pull request of theirs is shown with its own.
    pub fn coded(&mut self, codes: BTreeMap<Repository, RepositoryCode>) {
        if self.codes != codes {
            self.codes = codes;
            self.stale = true;
        }
    }

    /// Review said that something happened.
    ///
    /// It names every event: a new one does not compile until the inbox says whether it shows anything of it.
    pub fn heard(&mut self, event: &ReviewEvent) {
        match event {
            // A change that came, went or moved can sit on an item, in the stacks of several, or be an item itself,
            // and the status of a forge is in the list of sources: the whole inbox is worked out again.
            ReviewEvent::ChangeAppeared { .. }
            | ReviewEvent::ChangeMoved { .. }
            | ReviewEvent::PullRequestChanged { .. }
            | ReviewEvent::BaseChanged { .. }
            | ReviewEvent::ChangeLeft { .. }
            | ReviewEvent::ForgeStatusChanged { .. } => self.stale = true,
            // How I stand with a change is on each row that names its branch, wherever that is.
            ReviewEvent::HeadFetched { .. }
            | ReviewEvent::HeadCounted { .. }
            | ReviewEvent::ChangeRead { .. }
            | ReviewEvent::ChangeMarkedUnread { .. }
            | ReviewEvent::ThreadsAnswered { .. }
            | ReviewEvent::LastVerdictChanged { .. } => self.stale = true,
            // `LastVerdictChanged` says so too, also at a start.
            ReviewEvent::ChangeReviewed { .. } => {}
            // A row names the pull request that merged its branch, or the one that was not merged.
            ReviewEvent::PullRequestMerged { .. }
            | ReviewEvent::MergeDescribed { .. }
            | ReviewEvent::UnmergedChanged { .. } => {
                self.stale = true;
            }
            // A row says how far I read a change, and not what in it is new or which files I viewed.
            ReviewEvent::ChangeSeen { .. }
            | ReviewEvent::ChangeMarkedUnseen { .. }
            | ReviewEvent::FileViewed { .. }
            | ReviewEvent::FileMarkedUnviewed { .. } => {}
            // The inbox says how current a forge is, and not what it was asked.
            ReviewEvent::ForgeAsked(_) => {}
        }
    }

    /// Someone counts `unread` as the head that makes a change unread: the inbox is worked out for that head too,
    /// from now on, and is returned as it is now.
    pub fn count(&mut self, unread: ChangeHead, changes: Changes<'_>) -> &Inbox {
        if !self.counted.contains_key(&unread) {
            let inbox = self.work_out(changes, Some(unread));
            self.counted.insert(unread, inbox);
        }
        &self.counted[&unread]
    }

    /// Nobody counts `unread` any more: the inbox for that head is not worked out until someone does again.
    pub fn stop_counting(&mut self, unread: ChangeHead) {
        self.counted.remove(&unread);
    }

    /// Works the inbox out again when something was stated or heard since the last time,
    /// and returns each one that is another one than it was.
    pub fn settle(&mut self, changes: Changes<'_>) -> Settled<'_> {
        if !std::mem::take(&mut self.stale) {
            return Settled::default();
        }
        let inbox = self.work_out(changes, None);
        let changed = inbox != self.inbox;
        self.inbox = inbox;
        let heads: Vec<ChangeHead> = self.counted.keys().copied().collect();
        let mut counted_changed = Vec::new();
        for unread in heads {
            let inbox = self.work_out(changes, Some(unread));
            if self.counted.get(&unread) != Some(&inbox) {
                counted_changed.push(unread);
                self.counted.insert(unread, inbox);
            }
        }
        Settled {
            inbox: changed.then_some(&self.inbox),
            counted: counted_changed
                .into_iter()
                .map(|unread| (unread, &self.counted[&unread]))
                .collect(),
        }
    }

    /// The inbox with no read state, as it was last worked out.
    pub fn inbox(&self) -> &Inbox {
        &self.inbox
    }

    /// The inbox for the head `unread`, as it was last worked out, while someone counts that head.
    pub fn counted(&self, unread: ChangeHead) -> Option<&Inbox> {
        self.counted.get(&unread)
    }

    fn work_out(&self, changes: Changes<'_>, unread: Option<ChangeHead>) -> Inbox {
        let of_rows = self.stated.iter().map(|(id, stated)| Source {
            id: id.clone(),
            title: self.titles.get(id).cloned().unwrap_or_default(),
            kind: SourceKind::Checkouts {
                looked: stated.looked(),
            },
            status: match stated.as_of() {
                Some(at) => SourceStatus::Current { at },
                None => SourceStatus::Waiting,
            },
        });
        let sources = of_rows.chain(changes.forges()).collect();
        let groups = self.stated.values().flat_map(StatedRows::groups);
        let stated = self.stated.values().flat_map(StatedRows::iter);
        Inbox::build(sources, groups, stated, changes, unread, &self.codes)
    }
}
