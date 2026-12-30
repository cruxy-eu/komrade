//! What the questions want of their store: what was kept before they start, each save, and a part of the log.

use std::pin::Pin;
use std::sync::{Arc, Weak};
use std::time::Duration;

use komrade_kernel::QuestionId;
use komrade_questions::{
    Input, KeptQuestion, LoadedQuestions, LogPage, LogRow, QuestionStore, QuestionStoreError,
    QuestionStores,
};
use tokio::sync::mpsc;

use crate::Shared;

const LOADS_WITHIN: Duration = Duration::from_secs(2);

/// How many questions of the log one answer has at most.
const LOG_AT_ONCE: usize = 50;

/// The questions do not start.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("what is kept of the questions is not there to go on from: {reason}")]
pub struct LoadQuestionsError {
    pub reason: String,
}

/// What is kept in `stores`: every question that is not over, and the last `over` that are.
///
/// It is loaded in a task of its own, because a disk that hangs may hold up the thread it is read on.
pub(crate) async fn load<S: QuestionStores + 'static>(
    stores: Arc<S>,
    over: usize,
) -> Result<LoadedQuestions, LoadQuestionsError> {
    let mut loading = tokio::spawn(async move { stores.questions().load(over).await });
    let Ok(ended) = tokio::time::timeout(LOADS_WITHIN, &mut loading).await else {
        loading.abort();
        let seconds = LOADS_WITHIN.as_secs();
        return Err(LoadQuestionsError {
            reason: format!("the archive did not answer within {seconds} seconds"),
        });
    };
    let loaded = ended.map_err(|error| LoadQuestionsError {
        reason: format!("loading them broke off: {error}"),
    })?;
    loaded.map_err(|error| LoadQuestionsError {
        reason: error.reason,
    })
}

/// Saves each question that comes, and tells what came of it, until nobody has the questions any more.
pub(crate) async fn keep<S: QuestionStores>(
    stores: Arc<S>,
    mut waiting: mpsc::UnboundedReceiver<Box<KeptQuestion>>,
    shared: Weak<Shared>,
) {
    while let Some(question) = waiting.recv().await {
        let saved = stores.questions().save(&question).await;
        let Some(shared) = shared.upgrade() else {
            return;
        };
        shared.tell(match saved {
            Ok(()) => Input::Saved,
            Err(error) => Input::SaveFailed(error),
        });
    }
}

type Read = Pin<Box<dyn Future<Output = Result<Option<LogPage>, QuestionStoreError>> + Send>>;

type ReadOne = Pin<Box<dyn Future<Output = Result<Option<LogRow>, QuestionStoreError>> + Send>>;

/// The decision log of a store. A clone reads the same one.
#[derive(Clone)]
pub(crate) struct Log {
    read: Arc<dyn Fn(Option<QuestionId>) -> Read + Send + Sync>,
    one: Arc<dyn Fn(QuestionId) -> ReadOne + Send + Sync>,
}

impl Log {
    pub(crate) fn of<S: QuestionStores + 'static>(stores: Arc<S>) -> Self {
        let of_one = Arc::clone(&stores);
        Self {
            one: Arc::new(move |id| {
                let stores = Arc::clone(&of_one);
                Box::pin(async move { stores.questions().over(&id).await })
            }),
            read: Arc::new(move |before| {
                let stores = Arc::clone(&stores);
                Box::pin(async move {
                    let store = stores.questions();
                    store.page(before.as_ref(), LOG_AT_ONCE).await
                })
            }),
        }
    }

    /// The last ones, or those before the question `before`. `None` when that is not in the log.
    pub(crate) async fn read(
        &self,
        before: Option<QuestionId>,
    ) -> Result<Option<LogPage>, QuestionStoreError> {
        (self.read)(before).await
    }

    /// The question `id`. `None` when it is not in the log.
    pub(crate) async fn one(&self, id: QuestionId) -> Result<Option<LogRow>, QuestionStoreError> {
        (self.one)(id).await
    }
}
