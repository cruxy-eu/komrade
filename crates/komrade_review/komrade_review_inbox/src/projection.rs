//! The inbox as it follows review: what the sources of rows stated, and what review's events said since.

use std::collections::BTreeMap;

use komrade_review::{Changes, ReviewEvent, Source, SourceId, SourceStatus};

use crate::inbox::Inbox;
use crate::row::{RowsStated, StatedRows};

/// The inbox, kept current: it maps the changes of review and the rows of its sources to items.
///
/// It takes two things: what a source of rows [stated](Self::stated), and an event of review that it
/// [heard](Self::heard). Either may make the inbox another one, and [`settle`](Self::settle) works that out,
/// reading what review knows of its changes through a view that only reads.
/// It holds no change, no pull request and no stack: it reads them from review each time, so the two never differ.
///
/// Nothing goes back: review never hears what the inbox shows.
/// The inbox is worked out again only after a statement or an event, so whatever an item shows of a change
/// has an event of review behind it.
#[derive(Debug, Clone)]
pub struct InboxProjection {
    /// What each source of rows is called. A source is one of the inbox's when it has a key here.
    titles: BTreeMap<SourceId, String>,
    /// What each source of rows last stated.
    stated: BTreeMap<SourceId, StatedRows>,
    /// Whether something was stated or heard since the inbox was last worked out.
    stale: bool,
    inbox: Inbox,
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
            stale: false,
            inbox: Inbox::default(),
        };
        projection.inbox = projection.work_out(changes);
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
        }
    }

    /// Works the inbox out again when something was stated or heard since the last time,
    /// and returns it when it is another one than it was.
    pub fn settle(&mut self, changes: Changes<'_>) -> Option<&Inbox> {
        if !std::mem::take(&mut self.stale) {
            return None;
        }
        let inbox = self.work_out(changes);
        if inbox == self.inbox {
            return None;
        }
        self.inbox = inbox;
        Some(&self.inbox)
    }

    /// The inbox as it was last worked out.
    pub fn inbox(&self) -> &Inbox {
        &self.inbox
    }

    fn work_out(&self, changes: Changes<'_>) -> Inbox {
        let of_rows = self.stated.iter().map(|(id, stated)| Source {
            id: id.clone(),
            title: self.titles.get(id).cloned().unwrap_or_default(),
            status: match stated.as_of() {
                Some(at) => SourceStatus::Current { at },
                None => SourceStatus::Waiting,
            },
        });
        let sources = of_rows.chain(changes.forges()).collect();
        let stated = self.stated.values().flat_map(StatedRows::iter);
        Inbox::build(sources, stated, changes)
    }
}
