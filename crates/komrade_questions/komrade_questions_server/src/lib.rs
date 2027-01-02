//! What agents ask of me, inside a daemon.
//!
//! The questions are behind a lock, because nothing that they do waits. What they publish goes out under that lock, so the
//! revisions of the live stream have the order of the changes. A task asks the sessions whether those who asked still do.
//! One that hangs holds up that task alone, and closes no question. Another task saves, one question at a time, so nothing
//! waits for the store under the lock: that an answer is kept before its agent is given it, the questions see to.
//!
//! # IO
//!
//! This crate is part of the IO edge: it asks the system what time it is, and runs tasks on Tokio.
//! The mapping to the wire is sans-IO code.

mod store;
mod wire;

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use chrono::Utc;
use komrade_control_api::{Actor, Revision, RunId, Snapshot};
use komrade_control_server::{
    FeatureServer, MayFollow, MeIs, Publisher, Reply, SnapshotResult, WhenStopped,
};
use komrade_kernel::{QuestionId, SessionAddress, SessionId};
use komrade_questions::{
    Asker, Askers, Couriers, InTheLog, Input, InsteadOf, Keeping, Letter, LetterId, LogRow, Mailed,
    Now, Output, QuestionRef, QuestionStores, Questions, QuestionsConfig, QuestionsEvent, Reaches,
    Replied, StillAsks, Waited, Watched,
};
use komrade_questions_api as api;
use komrade_questions_api::{OpenQuestions, QuestionsChange, QuestionsOperation};
use tokio::sync::{Notify, mpsc, watch};
use tokio::time::Instant;

pub use crate::store::LoadQuestionsError;
use crate::store::{Keep, Log};

/// How long one request waits for an answer at most. A client asks again, and gives up a request after 30 seconds.
const WAITS_WITHIN: Duration = Duration::from_secs(20);

/// How long it is asked what those who ask do. What is not known by then is not known.
const LOOKS_WITHIN: Duration = Duration::from_secs(5);

/// How long a courier has. What is not known to be sent by then is sent again later.
const MAILS_WITHIN: Duration = Duration::from_secs(10);

/// The questions of a daemon. A clone has the same ones.
#[derive(Clone)]
pub struct QuestionsServer {
    shared: Arc<Shared>,
    log: Log,
    run: RunId,
}

/// What the questions tell without being asked, in the order in which it happened.
///
/// The daemon takes every event and puts it on its bus; events that nobody takes wait here.
pub struct QuestionsEvents {
    events: mpsc::UnboundedReceiver<QuestionsEvent>,
}

impl QuestionsEvents {
    /// The next event. Waits until there is one, and is `None` once the questions are gone.
    pub async fn next(&mut self) -> Option<QuestionsEvent> {
        self.events.recv().await
    }
}

struct Shared {
    held: Mutex<Held>,
    publisher: Publisher<QuestionsChange>,
    emitted: mpsc::UnboundedSender<QuestionsEvent>,
    to_keep: mpsc::UnboundedSender<Keep>,
    refs: Refs,
    post: Post,
    /// Changes when somebody who waits for an answer or for a save has to look again.
    news: watch::Sender<()>,
    looks: Notify,
    /// How many looks were through.
    looked: watch::Sender<u64>,
    started: Instant,
    /// To be told that time passed.
    myself: Weak<Shared>,
}

/// What came of what a hook [left](QuestionsServer::take_left).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeftIs {
    /// All of it is in the store.
    Done,
    /// It is not saved yet, or there is no room for it now, so it is nowhere else.
    NotKept,
    /// It will never be taken.
    Refused(api::AskError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Looked {
    Yes,
    NotInTime,
}

struct Held {
    questions: Questions,
    /// That of the last change that was published.
    revision: Revision,
    /// Of whom it has to be asked whether they still ask.
    to_look_at: BTreeMap<QuestionId, Asker>,
    /// How many looks began.
    looks_begun: u64,
}

impl QuestionsServer {
    /// Starts with what is kept in `stores`, on the runtime that the caller runs on. The snapshots of the live state name
    /// `run`, the run of the daemon.
    ///
    /// # Errors
    ///
    /// [`LoadQuestionsError`] when what is kept is not there after two seconds: a run without it would ask again what I
    /// answered, and write over it.
    pub async fn start<S: QuestionStores + 'static>(
        askers: impl Askers,
        couriers: impl Couriers,
        stores: S,
        config: QuestionsConfig,
        run: RunId,
    ) -> Result<(Self, QuestionsEvents), LoadQuestionsError> {
        let (askers, stores) = (Arc::new(askers), Arc::new(stores));
        let kept = store::load(&*stores, config.over_known).await?;
        let (emitted, events) = mpsc::unbounded_channel();
        let (to_keep, waiting) = mpsc::unbounded_channel();
        let shared = Arc::new_cyclic(|myself| Shared {
            held: Mutex::new(Held {
                questions: Questions::new(config),
                revision: Revision::INITIAL,
                to_look_at: BTreeMap::new(),
                looks_begun: 0,
            }),
            publisher: Publisher::new(),
            emitted,
            to_keep,
            refs: Refs::of(Arc::clone(&askers)),
            post: Post::by(couriers),
            news: watch::Sender::new(()),
            looks: Notify::new(),
            looked: watch::Sender::new(0),
            started: Instant::now(),
            myself: myself.clone(),
        });
        shared.tell(Input::Loaded(kept));
        tokio::spawn(store::keep(
            Arc::clone(&stores),
            waiting,
            Arc::downgrade(&shared),
        ));
        // Without the task a question that is over would stay, and a follower would not know.
        let closing = shared.publisher.close_on_panic();
        let looking = Arc::clone(&shared);
        tokio::spawn(async move {
            let _closing = closing;
            looking.look(&*askers).await;
        });
        let questions = Self {
            shared,
            log: Log::of(stores),
            run,
        };
        Ok((questions, QuestionsEvents { events }))
    }

    /// Has what waits saved, for `within` at most.
    pub async fn stop(&self, within: Duration) {
        self.shared.tell(Input::Stop);
        let saved = self.shared.until(|it| !it.is_saving());
        // What is not saved by then is counted.
        let _ = tokio::time::timeout(within, saved).await;
        let lost = self.shared.held().questions.unsaved();
        if lost > 0 {
            tracing::warn!(lost, "the last questions are not in the decision log");
        }
    }

    /// Puts a question on the list for the host itself, as one that is made up. It can be answered at once, as if its dialog
    /// waited.
    ///
    /// # Errors
    ///
    /// As [`ask`](api::Ask) is refused.
    pub fn take(&self, ask: komrade_questions::Ask) -> Result<(), api::AskError> {
        let (session, id) = (ask.asker.session.clone(), ask.id.clone());
        self.take_as_asked(ask)?;
        self.shared.tell(Input::Wait { session, id });
        Ok(())
    }

    fn take_as_asked(&self, ask: komrade_questions::Ask) -> Result<(), api::AskError> {
        match self.shared.tell(Input::Ask(Box::new(ask))) {
            Some(Replied::Asked(asked)) => asked.map_err(wire::ask_error),
            _ => Err(api::AskError::Unknown),
        }
    }

    /// Takes what the hooks of an agent of `session` left on disk of a dialog, which this daemon may not have heard.
    pub async fn take_left(
        &self,
        session: &SessionId,
        address: Option<&SessionAddress>,
        left: api::LeftDialog,
    ) -> LeftIs {
        let id = left.id().clone();
        let (ask, ended) = match left {
            api::LeftDialog::Open { ask } => (Some(ask), None),
            api::LeftDialog::Ended { ask, ended } => (ask, Some(ended)),
            api::LeftDialog::Kept { .. } => return LeftIs::Done,
        };
        if !self.knows(&id) {
            // One that was over long ago is in the log alone, which says more of it than this does.
            match self.log.one(id.clone()).await {
                Ok(Some(_)) => return LeftIs::Done,
                Ok(None) => {}
                Err(_) => return LeftIs::NotKept,
            }
            // Without what was asked, what it ended with is no decision that anybody could read.
            let Some(ask) = ask else {
                return LeftIs::Done;
            };
            match self.ask(session.clone(), address.cloned(), ask) {
                Ok(()) => {}
                Err(error @ (api::AskError::NotValid { .. } | api::AskError::Another { .. })) => {
                    return LeftIs::Refused(error);
                }
                Err(
                    api::AskError::TooMany { .. }
                    | api::AskError::NoSession
                    | api::AskError::Unknown,
                ) => return LeftIs::NotKept,
            }
        }
        if let Some(ended) = ended {
            self.dialog_ended(session.clone(), ended);
        }
        match self.shared.held().questions.is_kept(&id) {
            true => LeftIs::Done,
            false => LeftIs::NotKept,
        }
    }

    /// Whether the question `id` is open, or was over not long ago.
    pub fn knows(&self, id: &QuestionId) -> bool {
        self.shared.held().questions.knows(id)
    }

    /// An agent began to wait for me, or waits no more, as the host knows. It is looked at now, and not with the next look.
    pub fn agents_changed(&self) {
        self.shared.tell(Input::AgentsChanged);
    }

    async fn wait_for(&self, session: SessionId, id: QuestionId) -> api::Waited {
        let over = Instant::now() + WAITS_WITHIN;
        let mut news = self.shared.news.subscribe();
        loop {
            // What comes while it looks has it look again.
            news.mark_unchanged();
            let (session, id) = (session.clone(), id.clone());
            let waited = match self.shared.tell(Input::Wait { session, id }) {
                Some(Replied::Waited(waited)) => waited,
                _ => Waited::UnknownQuestion,
            };
            if waited != Waited::Open {
                return wire::waited(waited);
            }
            if tokio::time::timeout_at(over, news.changed()).await.is_err() {
                return api::Waited::Open;
            }
        }
    }

    fn ask(
        &self,
        session: SessionId,
        address: Option<SessionAddress>,
        ask: api::Ask,
    ) -> Result<(), api::AskError> {
        let id = ask.id.clone();
        let (standing, speaker) = (ask.standing, ask.speaker.clone());
        let asker = wire::asker(session.clone(), speaker);
        let ask = wire::ask(session, address, ask).map_err(|reason| {
            match standing {
                api::Standing::StandsStill | api::Standing::Unknown => {
                    self.shared.tell(Input::NotTaken { id, asker });
                }
                // It is told, and stands in no terminal.
                api::Standing::WorksOn => {}
            }
            api::AskError::NotValid { reason }
        })?;
        self.take_as_asked(ask)
    }

    fn dialog_opened(
        &self,
        session: SessionId,
        opened: api::DialogOpened,
    ) -> Result<api::Opened, api::DialogError> {
        let opened = wire::dialog_opened(session, opened);
        let opened = opened.map_err(|reason| api::DialogError::NotValid { reason })?;
        match self.shared.tell(Input::DialogOpened(Box::new(opened))) {
            Some(Replied::DialogOpened(question)) => Ok(api::Opened { question }),
            _ => Err(api::DialogError::Unknown),
        }
    }

    fn dialog_ended(&self, session: SessionId, ended: api::DialogEnded) {
        let ended = wire::dialog_ended(session, ended);
        self.shared.tell(Input::DialogEnded(Box::new(ended)));
    }

    /// Returns once the answer is kept, or its agent gets it all the same.
    async fn answer(&self, answer: api::Answer) -> Result<api::Answered, api::AnswerError> {
        let api::Answer {
            id,
            given,
            instead_of,
        } = answer;
        let given = match wire::core_given(&given) {
            Ok(given) => given,
            Err(reason) => return Err(api::AnswerError::NotGiven { id, reason }),
        };
        let instead_of = match instead_of {
            Some(at) => {
                self.recalls(&id).await?;
                Some(InsteadOf {
                    at,
                    reaches: self.reaches_the_asker_of(&id).await,
                })
            }
            None => None,
        };
        let answered = Input::Answer {
            id: id.clone(),
            given,
            instead_of,
        };
        let answered = match self.shared.tell(answered) {
            Some(Replied::Answered(Ok(answered))) => answered,
            Some(Replied::Answered(Err(error))) => return Err(wire::answer_error(error)),
            _ => return Err(api::AnswerError::Unknown),
        };
        self.shared.until(|it| !it.holds_back(&id)).await;
        Ok(wire::answered(&answered))
    }

    /// Has the questions know `id` again when it ended so long ago that the store alone has it.
    async fn recalls(&self, id: &QuestionId) -> Result<(), api::AnswerError> {
        if self.knows(id) {
            return Ok(());
        }
        let not_read = |reason| api::AnswerError::NotRead {
            id: id.clone(),
            reason,
        };
        match self.log.one(id.clone()).await {
            Ok(Some(LogRow::Over(over))) => {
                self.shared.tell(Input::Recalled(over));
                Ok(())
            }
            Ok(Some(LogRow::Unreadable { reason, .. })) => Err(not_read(reason)),
            // Whoever takes the answer says that there is none.
            Ok(None) => Ok(()),
            Err(error) => Err(not_read(error.into_reason())),
        }
    }

    async fn read_question(
        &self,
        id: QuestionId,
    ) -> Result<api::OneQuestion, api::ReadQuestionError> {
        // What is known here may not be kept yet.
        if let Some(known) = wire::one_question(&self.shared.held().questions, &id) {
            return Ok(known);
        }
        if self
            .shared
            .held()
            .questions
            .unreadable()
            .any(|it| *it == id)
        {
            return Ok(api::OneQuestion::Unreadable {
                reason: "it was open, and is nothing that this daemon reads".to_owned(),
            });
        }
        let read = self.log.one(id.clone()).await;
        // The store may still have one that I deleted.
        if self.shared.held().questions.is_deleted(&id) {
            return Err(api::ReadQuestionError::NoSuchQuestion { id });
        }
        let read = read.map_err(|error| api::ReadQuestionError::NotRead {
            reason: error.into_reason(),
        })?;
        match read {
            Some(row) => Ok(wire::one_of_the_log(row)),
            None => Err(api::ReadQuestionError::NoSuchQuestion { id }),
        }
    }

    /// Returns once nothing keeps it any more, or says that the archive still has it.
    async fn delete_question(&self, id: QuestionId) -> Result<(), api::DeleteQuestionError> {
        let in_the_log = match self.knows(&id) {
            true => InTheLog::NotLookedUp,
            false => match self.log.one(id.clone()).await {
                Ok(Some(_)) => InTheLog::Has,
                Ok(None) => InTheLog::HasNot,
                Err(error) => {
                    let reason = error.into_reason();
                    return Err(api::DeleteQuestionError::NotRead { reason });
                }
            },
        };
        let delete = Input::Delete {
            id: id.clone(),
            in_the_log,
        };
        match self.shared.tell(delete) {
            Some(Replied::Deleted(deleted)) => deleted.map_err(wire::delete_error)?,
            _ => return Err(api::DeleteQuestionError::Unknown),
        }
        let came = |it: &Questions| it.is_kept(&id) || is_not_kept(it).is_some();
        loop {
            self.shared.until(came).await;
            let held = self.shared.held();
            match (held.questions.is_kept(&id), is_not_kept(&held.questions)) {
                (true, _) => return Ok(()),
                (false, Some(reason)) => {
                    return Err(api::DeleteQuestionError::NotYetForGood { id, reason });
                }
                // The archive works again since, and has not come to it yet.
                (false, None) => {}
            }
        }
    }

    /// Whether another answer to `id`, which is over, reaches whoever asked. It is not known of one that is not.
    async fn reaches_the_asker_of(&self, id: &QuestionId) -> Reaches {
        let session = {
            let held = self.shared.held();
            held.questions.asker_of_one_that_is_over(id).cloned()
        };
        let Some(session) = session else {
            return Reaches::NotKnown;
        };
        let reaches = (self.shared.post.reaches)(session);
        let reaches = tokio::time::timeout(LOOKS_WITHIN, reaches).await;
        reaches.unwrap_or(Reaches::NotKnown)
    }

    async fn read_log(&self, read: api::ReadLog) -> Result<api::LogPage, api::ReadLogError> {
        let api::ReadLog { before } = read;
        let page = self.log.read(before.clone()).await;
        let page = page.map_err(|error| api::ReadLogError::NotRead {
            reason: error.into_reason(),
        })?;
        let keeping = wire::keeping(self.shared.held().questions.keeping());
        match (page, before) {
            (Some(mut page), _) => {
                // As of one question.
                let held = self.shared.held();
                page.rows.retain(|it| !held.questions.is_deleted(it.id()));
                Ok(wire::log_page(page, keeping))
            }
            (None, Some(id)) => Err(api::ReadLogError::NotInIt { id }),
            (None, None) => Err(api::ReadLogError::Unknown),
        }
    }
}

/// Why what is decided is not kept now, when it is not.
fn is_not_kept(questions: &Questions) -> Option<String> {
    match questions.keeping() {
        Keeping::Kept => None,
        Keeping::NotKept { reason } => Some(reason.clone()),
    }
}

type Referred = Pin<Box<dyn Future<Output = Vec<QuestionRef>> + Send>>;

/// What the questions of a session refer to, of [`Askers`].
struct Refs {
    of_a_session: Box<dyn Fn(Option<SessionAddress>) -> Referred + Send + Sync>,
}

impl Refs {
    fn of(askers: Arc<impl Askers>) -> Self {
        Self {
            of_a_session: Box::new(move |address| {
                let askers = Arc::clone(&askers);
                Box::pin(async move { askers.refs(address.as_ref()).await })
            }),
        }
    }
}

/// A host without mail.
#[derive(Debug, Clone, Copy)]
pub struct NoMail;

impl Couriers for NoMail {
    async fn mail(&self, _: &SessionId, _: &LetterId, _: &Letter) -> Mailed {
        Mailed::NoMailbox
    }

    async fn reaches(&self, _: &SessionId) -> Reaches {
        Reaches::NoMailbox
    }
}

type Carried = Pin<Box<dyn Future<Output = Mailed> + Send>>;
type Reached = Pin<Box<dyn Future<Output = Reaches> + Send>>;

/// Who brings an answer to a session, of [`Couriers`].
struct Post {
    carry: Box<dyn Fn(SessionId, LetterId, Letter) -> Carried + Send + Sync>,
    reaches: Box<dyn Fn(SessionId) -> Reached + Send + Sync>,
}

impl Post {
    fn by(couriers: impl Couriers) -> Self {
        let couriers = Arc::new(couriers);
        let looks = Arc::clone(&couriers);
        Self {
            reaches: Box::new(move |session| {
                let couriers = Arc::clone(&looks);
                Box::pin(async move { couriers.reaches(&session).await })
            }),
            carry: Box::new(move |session, id, letter| {
                let couriers = Arc::clone(&couriers);
                Box::pin(async move {
                    let mailed = couriers.mail(&session, &id, &letter);
                    let mailed = tokio::time::timeout(MAILS_WITHIN, mailed).await;
                    mailed.unwrap_or(Mailed::NotKnown)
                })
            }),
        }
    }
}

impl Shared {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> Now {
        Now {
            at: Utc::now(),
            awake: self.started.elapsed(),
        }
    }

    /// Tells the questions `input`, and does what they say. Returns what whoever asked for it is answered.
    fn tell(&self, input: Input) -> Option<Replied> {
        let mut held = self.held();
        // The moment is taken under the lock, so no input has an earlier one than that before it.
        let now = self.now();
        let mut replied = None;
        for output in held.questions.handle(input, now) {
            match output {
                Output::Changed(question) => {
                    let question = Box::new(wire::open_question(&question));
                    self.publish(&mut held, QuestionsChange::QuestionChanged { question });
                    self.news.send_replace(());
                }
                Output::Left(over) => {
                    let over = Box::new(wire::over(&over));
                    self.publish(&mut held, QuestionsChange::QuestionLeft { over });
                    self.news.send_replace(());
                }
                Output::Deleted(id) => {
                    self.publish(&mut held, QuestionsChange::QuestionDeleted { id });
                    self.news.send_replace(());
                }
                Output::StandStill(stand_still) => {
                    let change = QuestionsChange::InTerminalsChanged {
                        in_terminals: wire::in_terminals(&stand_still.all),
                        terminals: wire::terminals(stand_still.terminals),
                    };
                    self.publish(&mut held, change);
                }
                Output::Happened(event) => {
                    // A host that takes none hears of none.
                    let _ = self.emitted.send(event);
                }
                Output::FindRefs { id, address } => {
                    let refs = (self.refs.of_a_session)(address);
                    let shared = Weak::clone(&self.myself);
                    tokio::spawn(async move {
                        let refs = refs.await;
                        if let Some(shared) = shared.upgrade() {
                            shared.tell(Input::RefersTo { id, refs });
                        }
                    });
                }
                Output::Mail {
                    session,
                    id,
                    letter,
                } => {
                    let carried = (self.post.carry)(session, id.clone(), letter);
                    let shared = Weak::clone(&self.myself);
                    tokio::spawn(async move {
                        let mailed = carried.await;
                        if let Some(shared) = shared.upgrade() {
                            shared.tell(Input::Mailed { id, mailed });
                        }
                    });
                }
                Output::Look(askers) => {
                    held.to_look_at.extend(askers);
                    self.looks.notify_one();
                }
                Output::WakeIn(pause) => self.tell_in(pause, Input::TimePassed),
                Output::Save(question) => {
                    // Without the task the save is late, which is said, and holds back no answer.
                    let _ = self.to_keep.send(Keep::Saved(question));
                }
                Output::Delete(id) => {
                    // As above.
                    let _ = self.to_keep.send(Keep::Deleted(id));
                }
                Output::WakeKeepingIn(pause) => self.tell_in(pause, Input::KeepingWoke),
                Output::Keeping(keeping) => {
                    match &keeping {
                        Keeping::Kept => tracing::info!("the decision log is kept again"),
                        Keeping::NotKept { reason } => {
                            tracing::warn!(%reason, "what agents ask and what I decide now is not kept");
                        }
                    }
                    let keeping = wire::keeping(&keeping);
                    self.publish(&mut held, QuestionsChange::KeepingChanged { keeping });
                }
                Output::LookAgain => {
                    self.news.send_replace(());
                }
                Output::Reply(reply) => replied = Some(reply),
            }
        }
        replied
    }

    fn publish(&self, held: &mut Held, change: QuestionsChange) {
        held.revision = held.revision.next();
        self.publisher.publish(held.revision, change);
    }

    /// Waits until `is_so` of the questions. It is looked at each time that something came of an answer or of a save.
    async fn until(&self, is_so: impl Fn(&Questions) -> bool) {
        let mut news = self.news.subscribe();
        loop {
            // What comes while it looks has it look again.
            news.mark_unchanged();
            if is_so(&self.held().questions) || news.changed().await.is_err() {
                return;
            }
        }
    }

    fn tell_in(&self, pause: Duration, input: Input) {
        let myself = self.myself.clone();
        tokio::spawn(async move {
            tokio::time::sleep(pause).await;
            if let Some(shared) = myself.upgrade() {
                shared.tell(input);
            }
        });
    }

    /// Asks what is wanted of those who ask, for as long as the daemon runs. What is wanted meanwhile is asked next, once.
    async fn look(&self, askers: &impl Askers) {
        loop {
            self.looks.notified().await;
            let to_look_at = {
                let mut held = self.held();
                held.looks_begun += 1;
                std::mem::take(&mut held.to_look_at)
            };
            let until = Instant::now() + LOOKS_WITHIN;
            // It is asked first: who stands still has a question on the list by the time that the others are known.
            let in_terminals = tokio::time::timeout_at(until, askers.in_terminals()).await;
            let mut known = Vec::new();
            for (id, asker) in to_look_at {
                let still_asks = tokio::time::timeout_at(until, askers.still_asks(&asker)).await;
                known.push((id, still_asks.unwrap_or(StillAsks::NotKnown)));
            }
            self.tell(Input::Looked {
                askers: known,
                in_terminals: in_terminals.ok().and_then(Result::ok),
            });
            self.looked.send_modify(|looks| *looks += 1);
        }
    }

    /// Waits for a look that begins now or later, for as long as one has.
    async fn looked_since_now(&self) -> Looked {
        let mut looked = self.looked.subscribe();
        let begun = {
            let mut held = self.held();
            let to_look_at = held.questions.to_look_at();
            held.to_look_at.extend(to_look_at);
            held.looks_begun
        };
        self.looks.notify_one();
        let through = looked.wait_for(|looks| *looks > begun);
        match tokio::time::timeout(LOOKS_WITHIN, through).await {
            Ok(Ok(_)) => Looked::Yes,
            Ok(Err(_)) | Err(_) => Looked::NotInTime,
        }
    }
}

impl FeatureServer for QuestionsServer {
    type Feature = api::Questions;

    /// What I answer goes to an agent, so none may answer itself.
    fn me_is(&self) -> MeIs {
        MeIs::NoAgent
    }

    /// Nothing is lost with a request that waits for my answer: the hook asks the next daemon.
    fn when_stopped(&self, operation: &QuestionsOperation) -> WhenStopped {
        match operation {
            QuestionsOperation::WaitForAnswer(_) => WhenStopped::LetsGo,
            QuestionsOperation::Ask(_)
            | QuestionsOperation::DialogOpened(_)
            | QuestionsOperation::DialogEnded(_)
            | QuestionsOperation::Answer(_)
            | QuestionsOperation::ReadLog(_)
            | QuestionsOperation::ReadQuestion(_)
            | QuestionsOperation::DeleteQuestion(_)
            | QuestionsOperation::TookAnswer(_)
            | QuestionsOperation::FindQuestion(_) => WhenStopped::Finishes,
        }
    }

    async fn carry_out(&self, actor: Actor, operation: QuestionsOperation) -> Reply {
        match (operation, actor) {
            (QuestionsOperation::Ask(ask), Actor::Session { id, address }) => {
                Reply::of::<api::Ask>(self.ask(id, address, ask))
            }
            (QuestionsOperation::Ask(_), Actor::Me) => {
                Reply::of::<api::Ask>(Err(api::AskError::NoSession))
            }
            (QuestionsOperation::WaitForAnswer(wait), Actor::Session { id, .. }) => {
                Reply::of::<api::WaitForAnswer>(Ok(self.wait_for(id, wait.id).await))
            }
            (QuestionsOperation::WaitForAnswer(_), Actor::Me) => {
                Reply::of::<api::WaitForAnswer>(Err(api::WaitForAnswerError::NoSession))
            }
            (QuestionsOperation::TookAnswer(took), Actor::Session { id, .. }) => {
                let api::TookAnswer { id: question } = took;
                self.shared.tell(Input::Took {
                    session: id,
                    id: question,
                });
                Reply::of::<api::TookAnswer>(Ok(()))
            }
            (QuestionsOperation::FindQuestion(find), Actor::Session { id, .. }) => {
                let held = self.shared.held();
                let questions = held.questions.asked_by(&id, &find.typed);
                let questions = questions.map(wire::own_question).collect();
                Reply::of::<api::FindQuestion>(Ok(api::Found { questions }))
            }
            (QuestionsOperation::FindQuestion(_), Actor::Me) => {
                Reply::of::<api::FindQuestion>(Err(api::FindQuestionError::NoSession))
            }
            (QuestionsOperation::TookAnswer(_), Actor::Me) => {
                Reply::of::<api::TookAnswer>(Err(api::TookAnswerError::NoSession))
            }
            (QuestionsOperation::DialogOpened(opened), Actor::Session { id, .. }) => {
                Reply::of::<api::DialogOpened>(self.dialog_opened(id, opened))
            }
            (QuestionsOperation::DialogOpened(_), Actor::Me) => {
                Reply::of::<api::DialogOpened>(Err(api::DialogError::NoSession))
            }
            (QuestionsOperation::DialogEnded(ended), Actor::Session { id, .. }) => {
                self.dialog_ended(id, ended);
                Reply::of::<api::DialogEnded>(Ok(()))
            }
            (QuestionsOperation::DialogEnded(_), Actor::Me) => {
                Reply::of::<api::DialogEnded>(Err(api::DialogError::NoSession))
            }
            (QuestionsOperation::Answer(answer), Actor::Me) => {
                Reply::of::<api::Answer>(self.answer(answer).await)
            }
            (QuestionsOperation::Answer(_), Actor::Session { .. }) => {
                Reply::of::<api::Answer>(Err(api::AnswerError::NotYours))
            }
            (QuestionsOperation::ReadLog(read), Actor::Me) => {
                Reply::of::<api::ReadLog>(self.read_log(read).await)
            }
            // It has what every agent asked, as the list has.
            (QuestionsOperation::ReadLog(_), Actor::Session { .. }) => {
                Reply::of::<api::ReadLog>(Err(api::ReadLogError::NotYours))
            }
            (QuestionsOperation::ReadQuestion(read), Actor::Me) => {
                Reply::of::<api::ReadQuestion>(self.read_question(read.id).await)
            }
            (QuestionsOperation::ReadQuestion(_), Actor::Session { .. }) => {
                Reply::of::<api::ReadQuestion>(Err(api::ReadQuestionError::NotYours))
            }
            (QuestionsOperation::DeleteQuestion(delete), Actor::Me) => {
                Reply::of::<api::DeleteQuestion>(self.delete_question(delete.id).await)
            }
            (QuestionsOperation::DeleteQuestion(_), Actor::Session { .. }) => {
                Reply::of::<api::DeleteQuestion>(Err(api::DeleteQuestionError::NotYours))
            }
        }
    }

    /// It has what every agent asks, which is not for another one.
    fn may_follow(&self, actor: &Actor) -> MayFollow {
        match actor {
            Actor::Me => MayFollow::Yes,
            Actor::Session { .. } => MayFollow::No,
        }
    }

    /// While no question is open and nobody follows, nobody looks who stands still. So one that asks once is answered
    /// after a look of its own.
    async fn snapshot(&self) -> SnapshotResult<OpenQuestions> {
        let looked = self.shared.looked_since_now().await;
        let held = self.shared.held();
        let mut state = wire::list(&held.questions, self.shared.now());
        if looked == Looked::NotInTime {
            state.terminals = api::Terminals::NotKnown;
        }
        Ok(Snapshot {
            run: self.run,
            revision: held.revision,
            state,
        })
    }

    fn publisher(&self) -> &Publisher<QuestionsChange> {
        &self.shared.publisher
    }

    fn followers_changed(&self, followers: usize) {
        self.shared.tell(Input::Watched(match followers {
            0 => Watched::ByNobody,
            _ => Watched::BySomebody,
        }));
    }
}
