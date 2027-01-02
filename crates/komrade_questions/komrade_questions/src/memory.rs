//! The questions of a daemon in memory, for tests and for `komrade-dev`.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use komrade_kernel::QuestionId;

use crate::kept::{
    KeptQuestion, LoadedQuestions, LogPage, LogRow, QuestionStore, QuestionStoreError,
    QuestionStores,
};
use crate::questions::Over;

/// A [`QuestionStore`] that forgets everything when its last clone is dropped. A clone is the same store.
#[derive(Debug, Clone, Default)]
pub struct MemoryQuestionStore {
    held: Arc<Mutex<Held>>,
}

#[derive(Debug, Default)]
struct Held {
    kept: BTreeMap<QuestionId, KeptQuestion>,
    unreadable: BTreeSet<QuestionId>,
    deleted: BTreeSet<QuestionId>,
    fails: Option<QuestionStoreError>,
}

impl MemoryQuestionStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Has the question `id` be nothing that this build reads from now on, but for when it ended.
    pub fn make_unreadable(&self, id: QuestionId) {
        self.held().unreadable.insert(id);
    }

    /// Has everything that is asked of it fail for `reason`, until it [works again](Self::works_again).
    pub fn fails(&self, reason: &str) {
        self.held().fails = Some(QuestionStoreError::Unavailable {
            reason: reason.to_owned(),
        });
    }

    pub fn works_again(&self) {
        self.held().fails = None;
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn working(&self) -> Result<MutexGuard<'_, Held>, QuestionStoreError> {
        let held = self.held();
        match &held.fails {
            Some(error) => Err(error.clone()),
            None => Ok(held),
        }
    }
}

impl Held {
    /// Those that are over, the one that ended last first.
    fn log(&self) -> Vec<&Over> {
        let over = self.kept.values().filter_map(|it| match it {
            KeptQuestion::Over(over) => Some(over),
            KeptQuestion::Open { .. } => None,
        });
        let mut over: Vec<_> = over.collect();
        over.sort_by_key(|it| Reverse((it.at, &it.question.id)));
        over
    }

    fn row(&self, over: &Over) -> LogRow {
        match &over.question.id {
            id if self.is_readable(id) => LogRow::Over(Box::new(over.clone())),
            id => LogRow::Unreadable {
                id: id.clone(),
                reason: "a test made it so".to_owned(),
            },
        }
    }

    fn is_readable(&self, id: &QuestionId) -> bool {
        !self.unreadable.contains(id)
    }
}

/// It is every store of the questions by itself.
impl QuestionStores for MemoryQuestionStore {
    type QuestionStore = Self;

    fn questions(&self) -> &Self {
        self
    }
}

impl QuestionStore for MemoryQuestionStore {
    async fn load(&self, over: usize) -> Result<LoadedQuestions, QuestionStoreError> {
        let held = self.working()?;
        let open = held.kept.values();
        let open = open.filter(|it| matches!(it, KeptQuestion::Open { .. }));
        let (open, unreadable): (Vec<_>, Vec<_>) =
            open.partition(|it| held.is_readable(&it.question().id));
        let log = held.log().into_iter().enumerate();
        let log = log.filter(|(at, it)| *at < over || it.has_a_change_to_tell());
        let log = log
            .map(|(_, it)| it)
            .filter(|it| held.is_readable(&it.question.id));
        let log = log.map(|it| KeptQuestion::Over(it.clone()));
        Ok(LoadedQuestions {
            questions: open.into_iter().cloned().chain(log).collect(),
            unreadable: unreadable
                .iter()
                .map(|it| it.question().id.clone())
                .collect(),
            deleted: held.deleted.iter().cloned().collect(),
        })
    }

    async fn save(&self, question: &KeptQuestion) -> Result<(), QuestionStoreError> {
        let id = question.question().id.clone();
        self.working()?.kept.insert(id, question.clone());
        Ok(())
    }

    async fn delete(&self, id: &QuestionId) -> Result<(), QuestionStoreError> {
        let mut held = self.working()?;
        held.kept.remove(id);
        held.deleted.insert(id.clone());
        Ok(())
    }

    async fn one(&self, id: &QuestionId) -> Result<Option<LogRow>, QuestionStoreError> {
        let held = self.working()?;
        Ok(match held.kept.get(id) {
            Some(KeptQuestion::Over(over)) => Some(held.row(over)),
            Some(KeptQuestion::Open { .. }) | None => None,
        })
    }

    async fn page(
        &self,
        before: Option<&QuestionId>,
        most: usize,
    ) -> Result<Option<LogPage>, QuestionStoreError> {
        let held = self.working()?;
        let log = held.log();
        let from = match before {
            None => 0,
            Some(before) => match log.iter().position(|it| it.question.id == *before) {
                None => return Ok(None),
                Some(position) => position + 1,
            },
        };
        let rows = log[from..].iter().take(most.saturating_add(1));
        let rows = rows.map(|it| held.row(it));
        Ok(Some(LogPage::first(most, rows.collect())))
    }
}
