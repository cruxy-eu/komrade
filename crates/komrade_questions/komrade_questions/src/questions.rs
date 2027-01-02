use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{QuestionId, SessionAddress, SessionId, TicketKey};

use crate::asked::{AnsweredWhere, Asked, Facts, Parts, QuestionRef};
use crate::asker::{Asker, InTerminal, SeenInTerminals, Standing, StandsStillOn, StillAsks};
use crate::changing::{Becomes, Came, Change, InsteadOf, Telling, Tells};
use crate::code::Code;
use crate::given::{Given, NotGivenError, PartGiven};
use crate::keeping::{Changed, Keeper, Keeping};
use crate::kept::{KeptQuestion, LoadedQuestions, QuestionStoreError};
use crate::letter::{Letter, LetterId, Mailed, WhichAnswer};

/// The moment at which something happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    /// By the clock on the wall, to be shown.
    pub at: DateTime<Utc>,
    /// How long the daemon has been awake, by a clock that stands still while the machine sleeps: nobody was silent then.
    pub awake: Duration,
}

/// Something that an agent wants of me.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub id: QuestionId,
    pub asker: Asker,
    /// What its session was called then. A free one has no address.
    pub address: Option<SessionAddress>,
    /// What it is about, as that was then. There may be nothing.
    pub refs: Vec<QuestionRef>,
    pub asked: Asked,
    pub facts: Facts,
    /// What I may have to look at for it. A dialog has none.
    pub code: Option<Code>,
    pub asked_at: DateTime<Utc>,
}

/// A question that is not over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenQuestion {
    pub question: Question,
    /// What I answered from here. Its agent does not have it yet.
    pub sent: Option<Sent>,
    /// Where an answer would reach its agent now.
    pub answered: AnsweredWhere,
}

/// A question that ended, with all that there is to write down of it. Nothing opens it again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Over {
    pub question: Question,
    /// What I answered from here, whatever its agent went on with.
    pub sent: Option<Sent>,
    pub how: How,
    pub at: DateTime<Utc>,
    /// What I answered after its asker was told `sent`, each in the place of the one before. The last one counts.
    pub changes: Vec<Change>,
}

/// An answer from here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub given: Given,
    pub at: DateTime<Utc>,
}

/// How a question ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum How {
    /// Its agent has the answer from here.
    Answered,
    /// Its session has the answer from here as mail, and no agent ran there then that would read it.
    InItsMailbox,
    /// Its agent says that its dialog ended with this, or with an answer that is not known. That is what an agent says,
    /// and proves no decision of mine.
    InItsTerminal { given: Option<Given> },
    /// Its agent went on without an answer: its dialog ended with none, as when the time for it was over, or I interrupted
    /// the agent while it stood.
    WentOn,
    /// Its agent went on, and nobody said what its dialog ended with, so I may have answered in its terminal.
    NotKnown,
    /// Its agent runs no more.
    AskerGone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestionsConfig {
    /// How long whoever asked may say nothing, until an answer from here would reach nobody. They ask for it several times
    /// in it.
    pub silent_for: Duration,
    /// How long an answer to one that works on waits for a command of theirs to take it, until it is sent as mail.
    pub mailed_after: Duration,
    /// How often it is looked what those who ask do, while one of them stands still. After a look that did not say of
    /// every agent whether it does, the next one comes as soon, and each one after that takes twice as long, up to
    /// [`look_every`](Self::look_every).
    pub look_while_open: Duration,
    /// How often it is looked who stands still, while somebody follows the list or a question is open, and nobody who asks
    /// stands still. What an agent
    /// reports has it looked at [once](Input::AgentsChanged), so this is for what none does, as one that crashed.
    pub look_every: Duration,
    /// How long an agent stands still before it is said that it does: its question may be about to come.
    pub stands_still_for: Duration,
    /// For how long somebody who was away is told how a question ended.
    pub told_for: TimeDelta,
    /// How many of those that ended are known, so that one that is asked again late does not come back.
    pub over_known: usize,
    /// How long an answer waits at most until it is kept. Its agent gets it all the same then.
    pub kept_within: Duration,
    /// How many questions one session may have open. One more stays in its terminal.
    pub open_in_a_session: usize,
    /// How many bytes the text of a letter has at most, as whoever brings it says. There is no limit without one.
    pub letter_longest: usize,
}

impl Default for QuestionsConfig {
    fn default() -> Self {
        Self {
            silent_for: Duration::from_secs(45),
            mailed_after: Duration::from_secs(45),
            look_while_open: Duration::from_secs(2),
            look_every: Duration::from_secs(30),
            stands_still_for: Duration::from_secs(3),
            told_for: TimeDelta::minutes(10),
            over_known: 1_000,
            kept_within: Duration::from_secs(2),
            open_in_a_session: 20,
            letter_longest: usize::MAX,
        }
    }
}

/// What an agent asks. The same ID with the same question is the same one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub id: QuestionId,
    pub asker: Asker,
    pub address: Option<SessionAddress>,
    pub asked: Asked,
    pub facts: Facts,
    pub code: Option<Code>,
    /// When it asked first, which is before now when the daemon started since then.
    pub asked_at: DateTime<Utc>,
    pub answered: AnsweredWhere,
    /// The one that it is about, when its asker says one.
    pub ticket: Option<TicketKey>,
}

/// That a dialog of an agent opened and waits for me. An agent CLI does not say there which question it asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogOpened {
    /// With the moment at which it opened, which is after that of its question.
    pub asker: Asker,
    pub asked: Parts,
}

/// What the dialog of a question ended with, as its agent says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogEnded {
    pub id: QuestionId,
    pub asker: Asker,
    /// When it ended, which may be long before that is heard.
    pub at: DateTime<Utc>,
    pub ended: EndedWith,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndedWith {
    /// For each part, every way in which what was answered can be read, the likeliest first. An agent CLI may say it as text
    /// alone, so that own words cannot be told from one of the answers. What does not fit the question was given all the
    /// same, and is not known.
    Given(Vec<Vec<PartGiven>>),
    /// Nothing was answered, as when the time for it was over.
    Nothing,
    /// It was answered, and what with cannot be read.
    NotKnown,
}

/// Who stands still in a terminal, and has no question on the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandStill {
    pub all: Vec<InTerminal>,
    pub terminals: Terminals,
}

/// Whether it is known of every agent if it stands still.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Terminals {
    Known,
    /// There may be more that do.
    NotKnown,
}

/// Whether somebody looks at the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Watched {
    BySomebody,
    ByNobody,
}

/// What happens. What somebody asks for has one [`Output::Reply`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// What the daemon before this one kept, before anything else happens.
    Loaded(LoadedQuestions),
    Ask(Box<Ask>),
    /// `asker` asked something that is no question here, so it asks in its terminal alone.
    NotTaken {
        id: QuestionId,
        asker: Asker,
    },
    /// What [`Output::FindRefs`] asked for.
    RefersTo {
        id: QuestionId,
        refs: Vec<QuestionRef>,
    },
    /// `session` waits for the answer to a question of its own.
    Wait {
        session: SessionId,
        id: QuestionId,
    },
    /// `session` has what I answered to its question, and printed it.
    Took {
        session: SessionId,
        id: QuestionId,
    },
    /// What came of [`Output::Mail`].
    Mailed {
        id: LetterId,
        mailed: Mailed,
    },
    DialogOpened(Box<DialogOpened>),
    DialogEnded(Box<DialogEnded>),
    /// I answer the question with this ID. One that is over takes only an answer that says which one it takes the place of.
    Answer {
        id: QuestionId,
        given: Vec<PartGiven>,
        instead_of: Option<InsteadOf>,
    },
    /// I delete the question with this ID, with all that is kept of it and for good. One that is open can only be when nobody can
    /// read it.
    Delete {
        id: QuestionId,
        in_the_log: InTheLog,
    },
    /// What came of [`Output::Look`].
    Looked {
        askers: Vec<(QuestionId, StillAsks)>,
        /// `None` when that is not known: those that were known stay.
        in_terminals: Option<SeenInTerminals>,
    },
    Watched(Watched),
    /// An agent began to wait for me, or waits no more.
    AgentsChanged,
    /// What [`Output::WakeIn`] asked for.
    TimePassed,
    /// This one is in the store, and the daemon does not know it any more. It takes another answer again.
    Recalled(Box<Over>),
    /// The question of the last [`Output::Save`] is kept, or that of the last [`Output::Delete`] is not any more.
    Saved,
    /// It is not known to be kept.
    SaveFailed(QuestionStoreError),
    /// What [`Output::WakeKeepingIn`] asked for.
    KeepingWoke,
    /// The daemon stops: what waits is saved now, also when that failed a moment ago.
    Stop,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// This question is another one now, or a new one.
    Changed(Box<OpenQuestion>),
    /// This one ended, or how it did is known better now.
    Left(Box<Over>),
    /// This one was over, and there is nothing of it any more.
    Deleted(QuestionId),
    /// This is who stands still now.
    StandStill(StandStill),
    Happened(QuestionsEvent),
    /// Ask the [`Askers`](crate::Askers) what this new question refers to, which was asked at `address`. It is on the list
    /// without that already: a hook looks for it there a moment later.
    FindRefs {
        id: QuestionId,
        address: Option<SessionAddress>,
    },
    /// Ask whether each of these still asks, and who stands still.
    Look(Vec<(QuestionId, Asker)>),
    /// Say that time passed after so long.
    WakeIn(Duration),
    /// Have a [courier](crate::Couriers) bring this to `session`, and say what came of it.
    Mail {
        session: SessionId,
        id: LetterId,
        letter: Letter,
    },
    /// Keep this, in place of what was kept with its ID, and say what came of it. At most one is not answered at a time.
    Save(Box<KeptQuestion>),
    /// Take out all that is kept of this question but its ID, and say what came of it. It is one of those of which at most one
    /// is not answered.
    Delete(QuestionId),
    /// Say [`Input::KeepingWoke`] after so long.
    WakeKeepingIn(Duration),
    /// What is decided is kept from now on, or it is not.
    Keeping(Keeping),
    /// Something came of a save, so whoever waits for an answer or for a save looks again.
    LookAgain,
    Reply(Replied),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Replied {
    Asked(Result<(), AskError>),
    Waited(Waited),
    Took,
    /// The question that the dialog asks, whose answer is waited for from then on. `None` when no question is known to be
    /// its own: the dialog can only be answered where it is.
    DialogOpened(Option<QuestionId>),
    DialogEnded,
    Answered(Result<Answered, AnswerError>),
    /// It is gone from what is known here. The store may still have it, as [`Questions::is_kept`] says.
    Deleted(Result<(), DeleteError>),
}

/// Whether the decision log has a question that is not known here any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InTheLog {
    Has,
    HasNot,
    /// The question is known here, so nobody asked the log.
    NotLookedUp,
}

/// Why a question was not deleted.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeleteError {
    #[error("there is no question `{id}`")]
    NoSuchQuestion { id: QuestionId },
    /// Its agent waits for my answer.
    #[error("`{id}` is open")]
    Open { id: QuestionId },
}

/// The question that I answered, as it is then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answered {
    Open(Box<OpenQuestion>),
    /// It was over, and has another answer now.
    Changed(Box<Over>),
}

/// What somebody who waits for an answer is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Waited {
    Answered(Given),
    /// It ended without an answer from here.
    Over,
    Open,
    /// There is no such question of theirs, so they ask it again.
    UnknownQuestion,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AskError {
    /// It has the ID of another one. Whose that is and what it says is not told.
    #[error("`{id}` is another question")]
    Another { id: QuestionId },
    #[error("a session has at most {most} open questions")]
    TooMany { most: usize },
}

/// Why an answer was not taken.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AnswerError {
    #[error("there is no question `{id}`")]
    NoSuchQuestion { id: QuestionId },
    #[error("`{id}` can only be answered in its terminal")]
    InItsTerminal { id: QuestionId },
    /// Whoever asked was given an answer already, and may be at work with it.
    #[error("`{id}` was answered already")]
    Answered { id: QuestionId, given: Given },
    #[error("`{id}` is over")]
    Over { id: QuestionId, how: How },
    /// The answer that this one was to take the place of is not the last one.
    #[error("`{id}` has another answer than the one that this takes the place of")]
    NotTheLast { id: QuestionId, last: Option<Sent> },
    /// Its agent said that nothing takes back what was agreed to.
    #[error("what `{id}` was about cannot be undone")]
    Final { id: QuestionId },
    /// So nobody would be told.
    #[error("the session that asked `{id}` has ended")]
    SessionEnded { id: QuestionId },
    #[error("the session that asked `{id}` takes no mail")]
    NoMailbox { id: QuestionId },
    #[error("that does not answer `{id}`: {error}")]
    NotGiven {
        id: QuestionId,
        error: NotGivenError,
    },
}

/// What the other features are told. It never says a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionsEvent {
    QuestionAsked {
        id: QuestionId,
        session: SessionId,
    },
    /// I answered it from here.
    QuestionAnswered {
        id: QuestionId,
        session: SessionId,
    },
    QuestionOver {
        id: QuestionId,
        session: SessionId,
    },
}

/// Every question that is not over, how the last ones ended, and who stands still without one.
#[derive(Debug, Clone)]
pub struct Questions {
    config: QuestionsConfig,
    /// The first that was asked comes first.
    held: Vec<Held>,
    /// Those who asked what was not taken, for as long as they may still ask it in their terminals.
    not_taken: Vec<(QuestionId, Asker)>,
    over: OverOnes,
    /// Those that are kept as open and cannot be read, until they are asked again.
    unreadable: BTreeSet<QuestionId>,
    /// Those that I deleted. Whoever asks one of them again is told that it is over, and nothing of it comes back.
    deleted: BTreeSet<QuestionId>,
    /// All that stand still, whether a question of theirs is on the list or not.
    in_terminals: Vec<Seen>,
    /// What was said last.
    shown: StandStill,
    terminals: Terminals,
    watched: Watched,
    /// When it was looked at all last, by [`Now::awake`].
    looked: Duration,
    /// How many looks came due after each other while it was not known of every agent whether it stands still. One for
    /// another reason, such as an agent that reports, says nothing of how long that is so already.
    not_known_when_due: u32,
    /// When the next [`Input::TimePassed`] comes, by [`Now::awake`].
    wakes_at: Option<Duration>,
    keeper: Keeper,
    telling: Telling,
}

/// Somebody who stands still.
#[derive(Debug, Clone)]
struct Seen {
    who: InTerminal,
    /// When that was seen first, by [`Now::awake`]. The clock on the wall may be set back since they began to.
    since: Duration,
}

#[derive(Debug, Clone)]
struct Held {
    open: OpenQuestion,
    /// Where it can be answered while whoever asked is heard.
    answered: AnsweredWhere,
    dialog: Dialog,
    hand_over: HandOver,
    mail: Mail,
    /// When whoever asked was heard last, by [`Now::awake`].
    heard: Duration,
}

/// Whether whoever asked was given what I answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HandOver {
    NotYet,
    Done,
}

/// Whether what I answered goes to its agent as mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mail {
    /// There is no answer, or its dialog waits for it.
    No,
    /// It does once nobody took it for long enough since then, by [`Now::awake`].
    Since(Duration),
    /// It does once it is kept: its agent is gone, and with it the command that would take the answer.
    AtOnce,
    /// Whoever waits meanwhile is told nothing, so the answer comes once.
    OnItsWay(Earlier),
    /// Nobody has it. It is tried again once nobody took the answer for long enough since then.
    NotSent(Duration),
    /// The same, and nobody knows whether it arrived.
    MayHaveArrived(Duration),
    /// Its session has no mail, so the answer waits for a command that asks for it.
    NoMailbox(Earlier),
}

/// What is known of the tries before this one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Earlier {
    NoneArrived,
    OneMayHaveArrived,
}

/// Whether the dialog of a question waits for its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dialog {
    NotYet,
    Waits {
        /// The [`order`](Asker::order) of the hook that was given the question. `None` when a hook had its ID already, as one
        /// that waited for a daemon before this one.
        given_to: Option<u64>,
    },
}

#[derive(Debug, Clone, Default)]
struct OverOnes {
    by_id: BTreeMap<QuestionId, Over>,
    /// The first to be let go comes first.
    order: VecDeque<QuestionId>,
}

impl Questions {
    pub fn new(config: QuestionsConfig) -> Self {
        Self {
            config,
            held: Vec::new(),
            over: OverOnes::default(),
            unreadable: BTreeSet::new(),
            deleted: BTreeSet::new(),
            not_taken: Vec::new(),
            in_terminals: Vec::new(),
            shown: StandStill {
                all: Vec::new(),
                terminals: Terminals::NotKnown,
            },
            terminals: Terminals::NotKnown,
            watched: Watched::ByNobody,
            looked: Duration::ZERO,
            not_known_when_due: 0,
            wakes_at: None,
            keeper: Keeper::new(config.kept_within),
            telling: Telling::default(),
        }
    }

    /// Every question that is not over.
    pub fn open(&self) -> impl Iterator<Item = &OpenQuestion> {
        self.held.iter().map(|it| &it.open)
    }

    /// Those that are kept as open, and that nobody can read.
    pub fn unreadable(&self) -> impl Iterator<Item = &QuestionId> {
        self.unreadable.iter()
    }

    /// The questions of `session` that whoever typed this may mean, also those that are over. One of a dialog is none of
    /// them: only its hook waits for that.
    pub fn asked_by<'a>(
        &'a self,
        session: &'a SessionId,
        typed: &'a str,
    ) -> impl Iterator<Item = &'a Question> {
        let open = self.held.iter().map(|it| &it.open.question);
        let over = self.over.by_id.values().map(|it| &it.question);
        open.chain(over)
            .filter(|it| it.asker.standing == Standing::WorksOn)
            .filter(move |it| it.asker.session == *session && it.id.begins_with(typed))
    }

    /// Who stands still in a terminal, and has no question on the list.
    pub fn stand_still(&self) -> &StandStill {
        &self.shown
    }

    /// How the last ones ended, the first of them first, for whoever was away.
    pub fn just_over(&self, now: Now) -> impl Iterator<Item = &Over> {
        let told_for = self.config.told_for;
        let all = self.over.order.iter();
        let all = all.filter_map(|id| self.over.by_id.get(id));
        all.filter(move |it| now.at.signed_duration_since(it.at) < told_for)
    }

    /// Whether what agents ask and what I decide now is kept.
    pub fn keeping(&self) -> &Keeping {
        self.keeper.keeping()
    }

    /// Whether what I answered to `id` is given to nobody yet, because it is about to be kept.
    pub fn holds_back(&self, id: &QuestionId) -> bool {
        self.keeper.holds_back(id)
    }

    /// Whether the last [`Output::Save`] is not answered.
    pub fn is_saving(&self) -> bool {
        self.keeper.is_saving()
    }

    /// Whether the question `id` is kept as it is now. One that is not known is.
    pub fn is_kept(&self, id: &QuestionId) -> bool {
        !self.keeper.is_unsaved(id)
    }

    /// The question `id` while it is open.
    pub fn open_one(&self, id: &QuestionId) -> Option<&OpenQuestion> {
        self.open().find(|it| it.question.id == *id)
    }

    /// The question `id` when it is one of the last that are over.
    pub fn over_one(&self, id: &QuestionId) -> Option<&Over> {
        self.over.by_id.get(id)
    }

    /// Whether `id` is open, one of the last that are over, or deleted.
    pub fn knows(&self, id: &QuestionId) -> bool {
        self.over.by_id.contains_key(id)
            || self.is_deleted(id)
            || self.open().any(|it| it.question.id == *id)
    }

    /// Whether I deleted the question `id`. The store may have it for a moment longer.
    pub fn is_deleted(&self, id: &QuestionId) -> bool {
        self.deleted.contains(id)
    }

    /// Who would be told another answer to the question `id`, which is over.
    pub fn asker_of_one_that_is_over(&self, id: &QuestionId) -> Option<&SessionId> {
        let over = self.over.by_id.get(id);
        over.map(|it| &it.question.asker.session)
    }

    /// How many questions are not kept as they are now: what is lost of them if the daemon ends now.
    pub fn unsaved(&self) -> usize {
        self.keeper.unsaved()
    }

    /// What to ask of the [`Askers`](crate::Askers) now, for a list that is as they are.
    pub fn to_look_at(&self) -> Vec<(QuestionId, Asker)> {
        let all = self.open().map(|it| &it.question);
        let all = all.map(|it| (it.id.clone(), it.asker.clone()));
        all.chain(self.not_taken.iter().cloned()).collect()
    }

    pub fn handle(&mut self, input: Input, now: Now) -> Vec<Output> {
        let mut out = Vec::new();
        match input {
            Input::Loaded(kept) => self.load(kept, now, &mut out),
            Input::Recalled(over) => self.recall(*over),
            Input::Ask(ask) => {
                let asked = self.ask(*ask, now, &mut out);
                out.push(Output::Reply(Replied::Asked(asked)));
            }
            Input::RefersTo { id, refs } => self.refers_to(&id, refs, &mut out),
            Input::NotTaken { id, asker } => self.not_taken(id, asker, now, &mut out),
            Input::Wait { session, id } => {
                let waited = self.wait(&session, &id, now, &mut out);
                out.push(Output::Reply(Replied::Waited(waited)));
            }
            Input::Took { session, id } => {
                self.took(&session, &id, now, &mut out);
                out.push(Output::Reply(Replied::Took));
            }
            Input::Mailed { id, mailed } => match id.answer {
                WhichAnswer::First => self.mailed(&id.question, mailed, now, &mut out),
                WhichAnswer::Change(at) => {
                    self.told_a_change(&id.question, at, mailed, now, &mut out);
                }
            },
            Input::DialogOpened(opened) => {
                let question = self.dialog_opened(&opened, now, &mut out);
                out.push(Output::Reply(Replied::DialogOpened(question)));
            }
            Input::DialogEnded(ended) => {
                self.dialog_ended(*ended, now, &mut out);
                out.push(Output::Reply(Replied::DialogEnded));
            }
            Input::Answer {
                id,
                given,
                instead_of,
            } => {
                let answered = self.answer(id, given, instead_of, now, &mut out);
                out.push(Output::Reply(Replied::Answered(answered)));
            }
            Input::Delete { id, in_the_log } => {
                let deleted = self.delete(id, in_the_log, &mut out);
                out.push(Output::Reply(Replied::Deleted(deleted)));
            }
            Input::Looked {
                askers,
                in_terminals,
            } => {
                for (id, asker) in askers {
                    self.looked(&id, asker, now, &mut out);
                }
                self.seen(in_terminals, now);
                if self.terminals == Terminals::Known {
                    self.not_known_when_due = 0;
                }
            }
            Input::Watched(watched) => {
                self.watched = watched;
                if watched == Watched::BySomebody {
                    self.not_known_when_due = 0;
                    self.look(now, &mut out);
                }
            }
            Input::AgentsChanged => {
                if self.is_at_work() {
                    self.look(now, &mut out);
                }
            }
            Input::TimePassed => {
                self.wakes_at = self.wakes_at.filter(|it| *it > now.awake);
                self.pass(now, &mut out);
            }
            Input::Saved => {
                let changed = self.keeper.saved();
                self.came_of_a_save(changed, &mut out);
            }
            Input::SaveFailed(error) => {
                let (changed, pause) = self.keeper.failed(&error, now.awake);
                out.extend(pause.map(Output::WakeKeepingIn));
                self.came_of_a_save(changed, &mut out);
            }
            Input::KeepingWoke => {
                let changed = self.keeper.woke(now.awake);
                self.came_of_a_save(changed, &mut out);
            }
            Input::Stop => self.keeper.stops(),
        }
        self.save_next(now, &mut out);
        self.show_in_terminals(now, &mut out);
        // One that comes later all the same finds nothing to do.
        if let Some(next) = self.next_moment(now)
            && self.wakes_at.is_none_or(|it| next < it)
        {
            self.wakes_at = Some(next);
            out.push(Output::WakeIn(next.saturating_sub(now.awake)));
        }
        out
    }

    /// When something is to be done though nothing happens: a look, a hook that was silent for too long, or an agent that
    /// stood still for long enough to be named.
    fn next_moment(&self, now: Now) -> Option<Duration> {
        let told = self.telling.next(|id| self.keeper.holds_back(id));
        if !self.is_at_work() {
            return told;
        }
        let here = self.held.iter();
        let here = here.filter(|it| it.is_silenced() && it.open.answered == AnsweredWhere::Here);
        let silent = here.filter_map(|it| it.heard.checked_add(self.config.silent_for));
        let named = self.in_terminals.iter().filter_map(|it| {
            let left = self
                .config
                .stands_still_for
                .checked_sub(it.stands_for(now))?;
            (!left.is_zero()).then(|| now.awake.saturating_add(left))
        });
        let kept = self.held.iter();
        let kept = kept.filter(|it| !self.keeper.holds_back(&it.open.question.id));
        let mailed = kept.filter_map(|it| it.is_mailed_at(self.config.mailed_after));
        let all = silent.chain(named).chain(mailed).chain(told);
        all.chain([self.next_look()]).min()
    }

    fn next_look(&self) -> Duration {
        let stands_still = self.held.iter().any(Held::is_silenced) || !self.not_taken.is_empty();
        let (soon, seldom) = (self.config.look_while_open, self.config.look_every);
        let pause = match self.terminals {
            _ if stands_still => soon,
            Terminals::Known => seldom,
            // What stays damaged is not known for good.
            Terminals::NotKnown => {
                let longer = soon.saturating_mul(2_u32.saturating_pow(self.not_known_when_due));
                longer.min(seldom)
            }
        };
        self.looked.saturating_add(pause)
    }

    /// Looks what each of those who ask does, and who stands still.
    fn look(&mut self, now: Now, out: &mut Vec<Output>) {
        self.looked = now.awake;
        out.push(Output::Look(self.to_look_at()));
    }

    fn is_at_work(&self) -> bool {
        !self.held.is_empty() || !self.not_taken.is_empty() || self.watched == Watched::BySomebody
    }

    fn not_taken(&mut self, id: QuestionId, asker: Asker, now: Now, out: &mut Vec<Output>) {
        self.not_taken.retain(|(it, _)| *it != id);
        let is_of_it = |it: &(QuestionId, Asker)| it.1.session == asker.session;
        if self.not_taken.iter().filter(|it| is_of_it(it)).count() >= self.config.open_in_a_session
            && let Some(first) = self.not_taken.iter().position(is_of_it)
        {
            self.not_taken.remove(first);
        }
        self.not_taken.push((id, asker));
        self.look(now, out);
    }

    /// Takes who stands still, and keeps those of whom that is not known.
    fn seen(&mut self, seen: Option<SeenInTerminals>, now: Now) {
        let Some(SeenInTerminals {
            all,
            not_read,
            mail_not_known,
        }) = seen
        else {
            self.terminals = Terminals::NotKnown;
            return;
        };
        self.terminals = match not_read.is_empty() && mail_not_known.is_empty() {
            true => Terminals::Known,
            false => Terminals::NotKnown,
        };
        let before = std::mem::take(&mut self.in_terminals);
        let since = |who: &InTerminal| {
            let is_it = |it: &&Seen| {
                (&it.who.session, &it.who.helper, it.who.on, it.who.since)
                    == (&who.session, &who.helper, who.on, who.since)
            };
            before.iter().find(is_it).map_or(now.awake, |it| it.since)
        };
        let read = all.into_iter().filter(|it| !not_read.contains(&it.session));
        let read = read.map(|who| Seen {
            since: since(&who),
            who,
        });
        let is_not_known = |it: &&Seen| {
            not_read.contains(&it.who.session)
                || (it.who.on == StandsStillOn::Mail && mail_not_known.contains(&it.who.session))
        };
        let kept = before.iter().filter(is_not_known);
        self.in_terminals = kept.cloned().chain(read).collect();
    }

    /// Those who asked what is not over wait for it still, or are gone.
    fn load(&mut self, loaded: LoadedQuestions, now: Now, out: &mut Vec<Output>) {
        let LoadedQuestions {
            questions,
            unreadable,
            deleted,
        } = loaded;
        self.unreadable.extend(unreadable);
        self.deleted.extend(deleted);
        let mut over = Vec::new();
        for kept in questions {
            match kept {
                KeptQuestion::Over(it) => over.push(it),
                KeptQuestion::Open { question, sent } => {
                    let (dialog, hand_over) = match &sent {
                        None => (Dialog::NotYet, HandOver::NotYet),
                        // Its agent may be at work with that, so no other answer takes its place, and no other dialog
                        // gets it.
                        Some(_) => (Dialog::Waits { given_to: None }, HandOver::Done),
                    };
                    let mail = match (&sent, question.asker.standing) {
                        (Some(_), Standing::WorksOn) => Mail::Since(now.awake),
                        (None, _) | (_, Standing::StandsStill) => Mail::No,
                    };
                    self.held.push(Held {
                        open: OpenQuestion {
                            answered: before_it_is_heard(&question.asker),
                            question,
                            sent,
                        },
                        answered: AnsweredWhere::Here,
                        dialog,
                        hand_over,
                        mail,
                        heard: now.awake,
                    });
                }
            }
        }
        self.held.sort_by_key(|it| it.open.question.asked_at);
        over.sort_by_key(|it| it.at);
        for over in over {
            self.telling.begin(&over, now.awake);
            self.knows_from_now_on(over);
        }
        self.look(now, out);
    }

    fn recall(&mut self, over: Over) {
        // What is known here may be newer than what was read.
        if self.knows(&over.question.id) {
            return;
        }
        self.knows_from_now_on(over);
    }

    fn came_of_a_save(&self, changed: Changed, out: &mut Vec<Output>) {
        if changed == Changed::Keeping {
            out.push(Output::Keeping(self.keeper.keeping().clone()));
        }
        out.push(Output::LookAgain);
    }

    fn save_next(&mut self, now: Now, out: &mut Vec<Output>) {
        while let Some(id) = self.keeper.next(now.awake) {
            if self.deleted.contains(&id) {
                out.push(Output::Delete(id));
                out.push(Output::WakeKeepingIn(self.config.kept_within));
                return;
            }
            if let Some(kept) = self.as_kept(&id) {
                out.push(Output::Save(Box::new(kept)));
                out.push(Output::WakeKeepingIn(self.config.kept_within));
                return;
            }
            // There is nothing to keep of it.
            self.keeper.saved();
        }
    }

    /// The question `id` as it is to be kept now.
    fn as_kept(&self, id: &QuestionId) -> Option<KeptQuestion> {
        if let Some(over) = self.over.by_id.get(id) {
            return Some(KeptQuestion::Over(over.clone()));
        }
        let open = self.open().find(|it| it.question.id == *id)?;
        Some(KeptQuestion::Open {
            question: open.question.clone(),
            sent: open.sent.clone(),
        })
    }

    /// The first refs count: those of the moment at which it was asked.
    fn refers_to(&mut self, id: &QuestionId, refs: Vec<QuestionRef>, out: &mut Vec<Output>) {
        if refs.is_empty() {
            return;
        }
        // What its asker named is there from the start.
        let is_filled_in = |refs: &[QuestionRef]| {
            let mut refs = refs.iter();
            refs.any(|it| matches!(it, QuestionRef::PullRequest { .. }))
        };
        let held = self.held.iter_mut().find(|it| it.open.question.id == *id);
        if let Some(Held { open, .. }) = held {
            if is_filled_in(&open.question.refs) {
                return;
            }
            open.question.refs.extend(refs);
            out.push(Output::Changed(Box::new(open.clone())));
        } else if let Some(over) = self.over.by_id.get_mut(id) {
            if is_filled_in(&over.question.refs) {
                return;
            }
            over.question.refs.extend(refs);
            out.push(Output::Left(Box::new(over.clone())));
        } else {
            return;
        }
        self.keeper.save(id);
    }

    fn ask(&mut self, ask: Ask, now: Now, out: &mut Vec<Output>) -> Result<(), AskError> {
        let Ask {
            id,
            asker,
            address,
            asked,
            facts,
            code,
            asked_at,
            answered,
            ticket,
        } = ask;
        // They are told that it is over once they wait for its answer.
        if self.deleted.contains(&id) {
            return Ok(());
        }
        // Whoever asks again may do so from another hook, at another moment. A file on the disk may be another one by then,
        // so its code says nothing: the first lines stay.
        let is_the_same = |known: &Question| {
            known.asker.speaks_as(&asker) && known.asked == asked && known.facts == facts
        };
        let mut held = self.held.iter_mut();
        let held = held.find(|it| it.open.question.id == id);
        let known = match (&held, self.over.by_id.get(&id)) {
            (Some(held), _) => Some(is_the_same(&held.open.question)),
            // They are told that it is over once they wait for its answer.
            (None, Some(over)) => Some(is_the_same(&over.question)),
            (None, None) => None,
        };
        match known {
            Some(true) => {
                if let Some(held) = held {
                    held.hear(now, out);
                }
                return Ok(());
            }
            Some(false) => return Err(AskError::Another { id }),
            None => {}
        }
        let most = self.config.open_in_a_session;
        let of_it = self
            .open()
            .filter(|it| it.question.asker.session == asker.session);
        if of_it.count() >= most {
            match asker.standing {
                Standing::StandsStill => self.not_taken(id, asker, now, out),
                // It is told, and stands in no terminal.
                Standing::WorksOn => {}
            }
            return Err(AskError::TooMany { most });
        }
        let question = Question {
            id: id.clone(),
            asker: asker.clone(),
            address: address.clone(),
            refs: ticket
                .map(|key| QuestionRef::Ticket { key })
                .into_iter()
                .collect(),
            asked,
            facts,
            code,
            // A clock that was set back since then makes none that is still to come.
            asked_at: asked_at.min(now.at),
        };
        let open = OpenQuestion {
            question,
            sent: None,
            answered: before_it_is_heard(&asker),
        };
        self.unreadable.remove(&id);
        self.keeper.save(&id);
        out.push(Output::Changed(Box::new(open.clone())));
        out.push(Output::Happened(QuestionsEvent::QuestionAsked {
            id: id.clone(),
            session: asker.session.clone(),
        }));
        out.push(Output::FindRefs {
            id: id.clone(),
            address,
        });
        // One that a hook asks again after the daemon was away may be over by now.
        out.push(Output::Look(vec![(id, asker)]));
        let asked_at = open.question.asked_at;
        let later = |it: &Held| it.open.question.asked_at > asked_at;
        let position = self.held.iter().position(later).unwrap_or(self.held.len());
        self.held.insert(
            position,
            Held {
                open,
                answered,
                dialog: Dialog::NotYet,
                hand_over: HandOver::NotYet,
                mail: Mail::No,
                heard: now.awake,
            },
        );
        Ok(())
    }

    fn wait(
        &mut self,
        session: &SessionId,
        id: &QuestionId,
        now: Now,
        out: &mut Vec<Output>,
    ) -> Waited {
        let mut held = self.held.iter_mut();
        let is_it = |it: &Question| it.id == *id && it.asker.session == *session;
        let held = held.find(|it| is_it(&it.open.question));
        if let Some(held) = held {
            if held.dialog == Dialog::NotYet {
                held.dialog = Dialog::Waits { given_to: None };
            }
            held.hear(now, out);
            let Some(sent) = &held.open.sent else {
                return Waited::Open;
            };
            if self.keeper.holds_back(id) || matches!(held.mail, Mail::OnItsWay(_)) {
                return Waited::Open;
            }
            if let Mail::Since(since) | Mail::NotSent(since) | Mail::MayHaveArrived(since) =
                &mut held.mail
            {
                *since = now.awake;
            }
            held.hand_over = HandOver::Done;
            return Waited::Answered(sent.given.clone());
        }
        // It was over, and nobody knows any more whose it was.
        if self.deleted.contains(id) {
            return Waited::Over;
        }
        match self.over.by_id.get(id) {
            // A change that waits to be kept is told once it is.
            Some(_) if self.telling.is_of(id) && self.keeper.holds_back(id) => Waited::Open,
            Some(over) if is_it(&over.question) => match over.last_answer() {
                // Nothing else says it to them again, also when their agent before this one is gone. A dialog has it already.
                Some(sent) if over.question.asker.standing == Standing::WorksOn => {
                    Waited::Answered(sent.given.clone())
                }
                _ => Waited::Over,
            },
            _ => Waited::UnknownQuestion,
        }
    }

    /// Only an answer that was given to somebody can have been taken.
    fn took(&mut self, session: &SessionId, id: &QuestionId, now: Now, out: &mut Vec<Output>) {
        let mut held = self.held.iter();
        let is_it = |it: &&Held| {
            let question = &it.open.question;
            question.id == *id
                && question.asker.session == *session
                && question.asker.standing == Standing::WorksOn
        };
        if held
            .find(is_it)
            .is_some_and(|it| it.hand_over == HandOver::Done)
        {
            self.end(id, How::Answered, now.at, out);
        }
    }

    fn mailed(&mut self, id: &QuestionId, mailed: Mailed, now: Now, out: &mut Vec<Output>) {
        let mut held = self.held.iter_mut();
        let Some(held) = held.find(|it| it.open.question.id == *id) else {
            return;
        };
        match mailed {
            Mailed::Sent => self.end(id, How::Answered, now.at, out),
            Mailed::NobodyReads => self.end(id, How::InItsMailbox, now.at, out),
            Mailed::SessionEnded => self.end(id, How::AskerGone, now.at, out),
            Mailed::NoMailbox => {
                // As below.
                held.mail = Mail::NoMailbox(match held.mail {
                    Mail::OnItsWay(earlier) => earlier,
                    _ => Earlier::NoneArrived,
                });
                out.push(Output::LookAgain);
            }
            Mailed::NotSent => {
                // This try says nothing of an earlier one.
                held.mail = match held.mail {
                    Mail::OnItsWay(Earlier::OneMayHaveArrived) => Mail::MayHaveArrived(now.awake),
                    _ => Mail::NotSent(now.awake),
                };
                out.push(Output::LookAgain);
            }
            Mailed::NotKnown => {
                held.mail = Mail::MayHaveArrived(now.awake);
                out.push(Output::LookAgain);
            }
        }
    }

    /// The question that this dialog asks is the last one that the same speaker asked before it. When that is not sure,
    /// none is: another one has no dialog either, another dialog waits for it already, or it asks something else.
    fn dialog_opened(
        &mut self,
        opened: &DialogOpened,
        now: Now,
        out: &mut Vec<Output>,
    ) -> Option<QuestionId> {
        let DialogOpened { asker, asked } = opened;
        // The hook that has it asks again when it did not hear that.
        let given_to = Some(asker.order);
        let mut again = self.held.iter_mut();
        let again = again.find(|it| {
            let Asked::Choice(parts) = &it.open.question.asked;
            it.dialog == Dialog::Waits { given_to }
                && it.open.question.asker.speaks_as(asker)
                && parts == asked
        });
        if let Some(held) = again {
            held.hear(now, out);
            return Some(held.open.question.id.clone());
        }
        let before = |it: &Asker| it.speaks_as(asker) && it.order < asker.order;
        let held = self.held.iter_mut();
        let held = held.filter(|it| before(&it.open.question.asker));
        let mut held: Vec<_> = held.collect();
        let without_a_dialog = held.iter().filter(|it| it.dialog == Dialog::NotYet);
        if without_a_dialog.count() != 1 {
            return None;
        }
        held.sort_by_key(|it| it.open.question.asker.order);
        let last = held.pop()?;
        // One that is over by now was asked after it, and may be that of this dialog.
        let mut over = self.over.by_id.values().map(|it| &it.question.asker);
        let last_order = last.open.question.asker.order;
        if over.any(|it| before(it) && it.order > last_order) {
            return None;
        }
        let Asked::Choice(parts) = &last.open.question.asked;
        if last.dialog != Dialog::NotYet || parts != asked {
            return None;
        }
        last.dialog = Dialog::Waits { given_to };
        last.hear(now, out);
        Some(last.open.question.id.clone())
    }

    /// It ends the question with that ID, and never another one, whatever that asks.
    fn dialog_ended(&mut self, ended: DialogEnded, now: Now, out: &mut Vec<Output>) {
        let DialogEnded {
            id,
            asker,
            at,
            ended,
        } = ended;
        let is_it = |it: &Question| it.id == id && it.asker.is_of_the_agent_of(&asker);
        let mut open = self.held.iter().map(|it| &it.open);
        if let Some(open) = open.find(|it| is_it(&it.question)) {
            let how = how_it_ended(&open.question, open.sent.as_ref(), ended);
            // A clock may have been set since then.
            let at = at.max(open.question.asked_at).min(now.at);
            self.end(&id, how, at, out);
            return;
        }
        let over = self.over.by_id.get_mut(&id);
        if let Some(over) = over.filter(|it| is_it(&it.question)) {
            let how = how_it_ended(&over.question, over.sent.as_ref(), ended);
            if how.says() > over.how.says() {
                over.how = how;
                // It was over by the time that this was seen.
                over.at = over.at.min(at.max(over.question.asked_at));
                self.keeper.save(&over.question.id);
                out.push(Output::Left(Box::new(over.clone())));
            }
        }
    }

    fn answer(
        &mut self,
        id: QuestionId,
        given: Vec<PartGiven>,
        instead_of: Option<InsteadOf>,
        now: Now,
        out: &mut Vec<Output>,
    ) -> Result<Answered, AnswerError> {
        let Some(held) = self.held.iter_mut().find(|it| it.open.question.id == id) else {
            return self.change(id, given, instead_of, now, out);
        };
        let hand_over = match held.mail {
            Mail::OnItsWay(_)
            | Mail::MayHaveArrived(_)
            | Mail::NoMailbox(Earlier::OneMayHaveArrived) => HandOver::Done,
            Mail::No
            | Mail::Since(_)
            | Mail::AtOnce
            | Mail::NotSent(_)
            | Mail::NoMailbox(Earlier::NoneArrived) => held.hand_over,
        };
        let open = &mut held.open;
        match (&open.sent, hand_over, open.answered) {
            (Some(sent), HandOver::Done, _) => {
                let given = sent.given.clone();
                return Err(AnswerError::Answered { id, given });
            }
            (None, _, AnsweredWhere::InItsTerminal) => {
                return Err(AnswerError::InItsTerminal { id });
            }
            // Nobody has the one before, so this one takes its place, also while whoever asked is silent.
            (Some(_), HandOver::NotYet, _) | (None, _, AnsweredWhere::Here) => {}
        }
        let last = open.sent.as_ref();
        if instead_of.is_some_and(|it| last.map(|last| last.at) != Some(it.at)) {
            let last = last.cloned();
            return Err(AnswerError::NotTheLast { id, last });
        }
        let Asked::Choice(parts) = &open.question.asked;
        let given = match Given::to(parts, given) {
            Ok(given) => given,
            Err(error) => return Err(AnswerError::NotGiven { id, error }),
        };
        open.sent = Some(Sent { given, at: now.at });
        held.mail = match open.question.asker.standing {
            Standing::StandsStill => Mail::No,
            Standing::WorksOn => Mail::Since(now.awake),
        };
        self.keeper.hold_back(&open.question.id, now.awake);
        // Another save may run, so the one that follows this answer comes too late to say it.
        out.push(Output::WakeKeepingIn(self.config.kept_within));
        out.push(Output::Changed(Box::new(open.clone())));
        out.push(Output::Happened(QuestionsEvent::QuestionAnswered {
            id,
            session: open.question.asker.session.clone(),
        }));
        Ok(Answered::Open(Box::new(open.clone())))
    }

    /// Takes another answer to a question that is over, whose asker was told the one before.
    fn change(
        &mut self,
        id: QuestionId,
        given: Vec<PartGiven>,
        instead_of: Option<InsteadOf>,
        now: Now,
        out: &mut Vec<Output>,
    ) -> Result<Answered, AnswerError> {
        let Some(over) = self.over.by_id.get_mut(&id) else {
            return Err(AnswerError::NoSuchQuestion { id });
        };
        let longest = self.config.letter_longest;
        if over.change(given, instead_of, longest, now.at)? == Becomes::Another {
            self.telling.begin(over, now.awake);
            self.keeper.hold_back(&id, now.awake);
            out.push(Output::WakeKeepingIn(self.config.kept_within));
            out.push(Output::Left(Box::new(over.clone())));
            out.push(Output::Happened(QuestionsEvent::QuestionAnswered {
                id,
                session: over.question.asker.session.clone(),
            }));
        }
        Ok(Answered::Changed(Box::new(over.clone())))
    }

    /// An answer that its agent was still to be told goes with it. One that is on its way arrives.
    fn delete(
        &mut self,
        id: QuestionId,
        in_the_log: InTheLog,
        out: &mut Vec<Output>,
    ) -> Result<(), DeleteError> {
        if self.deleted.contains(&id) {
            // A store that is damaged is not asked again by itself.
            if !self.is_kept(&id) {
                self.keeper.save(&id);
            }
            return Ok(());
        }
        if self.open_one(&id).is_some() {
            return Err(DeleteError::Open { id });
        }
        // Nobody can answer one that cannot be read.
        let is_known = self.unreadable.remove(&id) | self.over.take(&id).is_some();
        match (is_known, in_the_log) {
            (true, _) | (false, InTheLog::Has) => {}
            (false, InTheLog::HasNot | InTheLog::NotLookedUp) => {
                return Err(DeleteError::NoSuchQuestion { id });
            }
        }
        self.telling.forget(&id);
        self.deleted.insert(id.clone());
        self.keeper.save(&id);
        out.push(Output::Deleted(id));
        Ok(())
    }

    fn told_a_change(
        &mut self,
        id: &QuestionId,
        at: DateTime<Utc>,
        mailed: Mailed,
        now: Now,
        out: &mut Vec<Output>,
    ) {
        let Some(over) = self.over.by_id.get_mut(id) else {
            return;
        };
        let again_at = now.awake.saturating_add(self.config.mailed_after);
        let came = Came { mailed, again_at };
        if self.telling.came(over, at, came, now.awake) == Becomes::Another {
            self.keeper.save(id);
            out.push(Output::Left(Box::new(over.clone())));
        }
    }

    fn looked(&mut self, id: &QuestionId, asker: StillAsks, now: Now, out: &mut Vec<Output>) {
        let of_it = self.held.iter_mut().find(|it| it.open.question.id == *id);
        if let Some(held) = of_it {
            match (held.mail, asker) {
                // What came of the mail says how it ended.
                (Mail::OnItsWay(_), _) => return,
                // I answered, so its session is told, whoever runs in it next.
                (Mail::Since(_), StillAsks::Gone) => {
                    held.mail = Mail::AtOnce;
                    return;
                }
                (Mail::AtOnce | Mail::NotSent(_) | Mail::MayHaveArrived(_), StillAsks::Gone) => {
                    return;
                }
                (
                    Mail::No
                    | Mail::NoMailbox(_)
                    | Mail::Since(_)
                    | Mail::AtOnce
                    | Mail::NotSent(_)
                    | Mail::MayHaveArrived(_),
                    _,
                ) => {}
            }
        }
        let of_it = self.held.iter().find(|it| it.open.question.id == *id);
        let standing = of_it.map(|it| it.open.question.asker.standing);
        let how = match asker {
            StillAsks::Asks | StillAsks::NotKnown => return,
            StillAsks::WentOn | StillAsks::Interrupted if standing == Some(Standing::WorksOn) => {
                return;
            }
            // What an answer from here came to is not known either: the agent may have taken another one.
            StillAsks::WentOn => How::NotKnown,
            // It may have been in the dialog before I interrupted its agent.
            StillAsks::Interrupted if self.is_handed_over(id) => How::NotKnown,
            StillAsks::Interrupted => How::WentOn,
            StillAsks::Gone => How::AskerGone,
        };
        self.not_taken.retain(|(it, _)| it != id);
        self.end(id, how, now.at, out);
    }

    /// Whether whoever asked was given an answer from here.
    fn is_handed_over(&self, id: &QuestionId) -> bool {
        let mut held = self.held.iter();
        held.any(|it| it.open.question.id == *id && it.hand_over == HandOver::Done)
    }

    /// A hook that says nothing any more ends no question. It may be asleep or cut off, and its dialog still stands.
    fn pass(&mut self, now: Now, out: &mut Vec<Output>) {
        for held in self.held.iter_mut().filter(|it| it.is_silenced()) {
            if now.awake.saturating_sub(held.heard) >= self.config.silent_for {
                held.open_in_its_terminal(out);
            }
        }
        for held in &mut self.held {
            let is_due = held.is_mailed_at(self.config.mailed_after);
            if let Some(sent) = &held.open.sent
                && is_due.is_some_and(|it| it <= now.awake)
                && !self.keeper.holds_back(&held.open.question.id)
            {
                let question = &held.open.question;
                out.push(Output::Mail {
                    session: question.asker.session.clone(),
                    id: LetterId {
                        question: question.id.clone(),
                        answer: WhichAnswer::First,
                    },
                    letter: Letter::of(question, &sent.given),
                });
                held.mail = Mail::OnItsWay(match held.mail {
                    Mail::MayHaveArrived(_) => Earlier::OneMayHaveArrived,
                    _ => Earlier::NoneArrived,
                });
            }
        }
        for id in self.telling.all() {
            if !self.keeper.holds_back(&id)
                && let Some(over) = self.over.by_id.get(&id)
                && let Some(tells) = self.telling.tells(over, now.awake)
            {
                let Tells {
                    session,
                    id,
                    letter,
                } = tells;
                out.push(Output::Mail {
                    session,
                    id,
                    letter,
                });
            }
        }
        if self.is_at_work() && self.next_look() <= now.awake {
            if self.terminals == Terminals::NotKnown {
                self.not_known_when_due = self.not_known_when_due.saturating_add(1);
            }
            self.look(now, out);
        }
    }

    fn end(&mut self, id: &QuestionId, how: How, at: DateTime<Utc>, out: &mut Vec<Output>) {
        let position = self.held.iter().position(|it| it.open.question.id == *id);
        let Some(position) = position else {
            return;
        };
        let OpenQuestion { question, sent, .. } = self.held.remove(position).open;
        out.push(Output::Happened(QuestionsEvent::QuestionOver {
            id: id.clone(),
            session: question.asker.session.clone(),
        }));
        let over = Over {
            question,
            sent,
            how,
            at,
            changes: Vec::new(),
        };
        out.push(Output::Left(Box::new(over.clone())));
        self.keeper.save(id);
        self.knows_from_now_on(over);
    }

    fn knows_from_now_on(&mut self, over: Over) {
        let (keeper, telling) = (&self.keeper, &self.telling);
        let is_needed = |id: &QuestionId| keeper.is_unsaved(id) || telling.is_of(id);
        self.over.keep(over, self.config.over_known, is_needed);
    }

    /// Says who stands still when that is not what was said last. One of which a question is on the list is there with
    /// that, unless it asked another one that is not, and a helper of an agent hides nothing of the agent itself. Mail that
    /// waits for an agent is no second thing to do for it: my answer to its question begins a turn too.
    fn show_in_terminals(&mut self, now: Now, out: &mut Vec<Output>) {
        let is_of =
            |it: &InTerminal, of: &Asker| of.session == it.session && of.helper == it.helper;
        let has_its_question = |it: &InTerminal| {
            let open = self.held.iter().map(|it| &it.open.question.asker);
            let mut open = open.filter(|it| it.standing == Standing::StandsStill);
            let mut not_taken = self.not_taken.iter().map(|(_, asker)| asker);
            it.on == StandsStillOn::Question
                && open.any(|of| is_of(it, of))
                && !not_taken.any(|of| is_of(it, of))
        };
        let is_asked_something = |it: &InTerminal| {
            let mut open = self.held.iter().filter(|it| it.open.sent.is_none());
            it.on == StandsStillOn::Mail
                && open.any(|of| of.open.question.asker.session == it.session)
        };
        let seen = self.in_terminals.iter();
        let shown = seen.filter(|it| it.stands_for(now) >= self.config.stands_still_for);
        let shown = shown
            .map(|it| &it.who)
            .filter(|it| !has_its_question(it) && !is_asked_something(it));
        let shown = StandStill {
            all: shown.cloned().collect(),
            terminals: self.terminals,
        };
        if shown != self.shown {
            self.shown.clone_from(&shown);
            out.push(Output::StandStill(shown));
        }
    }
}

impl Seen {
    /// By whichever clock says more: they may have stood still before this daemon started, and the one on the wall may
    /// have been set back.
    fn stands_for(&self, now: Now) -> Duration {
        let said = now.at.signed_duration_since(self.who.since);
        let said = said.to_std().unwrap_or_default();
        said.max(now.awake.saturating_sub(self.since))
    }
}

impl Held {
    /// Whether it can be answered only while whoever asked is heard.
    fn is_silenced(&self) -> bool {
        match self.open.question.asker.standing {
            Standing::StandsStill => true,
            Standing::WorksOn => false,
        }
    }

    /// When what I answered goes out as mail, unless somebody takes it before.
    fn is_mailed_at(&self, after: Duration) -> Option<Duration> {
        match self.mail {
            Mail::Since(since) | Mail::NotSent(since) | Mail::MayHaveArrived(since) => {
                since.checked_add(after)
            }
            Mail::AtOnce => Some(Duration::ZERO),
            Mail::No | Mail::OnItsWay(_) | Mail::NoMailbox(_) => None,
        }
    }

    /// Whoever asked is there, and would take an answer once their dialog waits for one.
    fn hear(&mut self, now: Now, out: &mut Vec<Output>) {
        self.heard = now.awake;
        match self.dialog {
            Dialog::Waits { .. } => self.is_answered(self.answered, out),
            Dialog::NotYet => {}
        }
    }

    /// Nobody would take an answer from here, nor took the one that was given.
    fn open_in_its_terminal(&mut self, out: &mut Vec<Output>) {
        self.is_answered(AnsweredWhere::InItsTerminal, out);
    }

    fn is_answered(&mut self, answered: AnsweredWhere, out: &mut Vec<Output>) {
        if self.open.answered != answered {
            self.open.answered = answered;
            out.push(Output::Changed(Box::new(self.open.clone())));
        }
    }
}

/// How much is said of an end. A question ends once, so what says more of it is right, whichever is heard first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Says {
    ThatItIsOver,
    /// An interrupt may hide that its dialog had ended just before.
    ThatNothingWasAnswered,
    ThatItWasAnswered,
    WithWhatItWasAnswered,
}

impl How {
    fn says(&self) -> Says {
        match self {
            Self::NotKnown | Self::AskerGone => Says::ThatItIsOver,
            Self::WentOn => Says::ThatNothingWasAnswered,
            Self::InItsTerminal { given: None } => Says::ThatItWasAnswered,
            Self::Answered | Self::InItsMailbox | Self::InItsTerminal { given: Some(_) } => {
                Says::WithWhatItWasAnswered
            }
        }
    }
}

/// Where the question of `asker` can be answered while nobody is heard to wait for the answer.
fn before_it_is_heard(asker: &Asker) -> AnsweredWhere {
    match asker.standing {
        Standing::StandsStill => AnsweredWhere::InItsTerminal,
        Standing::WorksOn => AnsweredWhere::Here,
    }
}

fn how_it_ended(question: &Question, sent: Option<&Sent>, ended: EndedWith) -> How {
    let Asked::Choice(parts) = &question.asked;
    let given = match ended {
        EndedWith::Nothing => return How::WentOn,
        EndedWith::NotKnown => return How::InItsTerminal { given: None },
        EndedWith::Given(given) => given,
    };
    let is_the_sent = |sent: &Sent| {
        let mut each = sent.given.iter().zip(&given);
        sent.given.iter().len() == given.len() && each.all(|(it, read)| read.contains(it))
    };
    if sent.is_some_and(is_the_sent) {
        return How::Answered;
    }
    let likeliest = given.into_iter().map(|read| read.into_iter().next());
    let likeliest: Option<Vec<_>> = likeliest.collect();
    How::InItsTerminal {
        given: likeliest.and_then(|given| Given::to(parts, given).ok()),
    }
}

impl OverOnes {
    fn take(&mut self, id: &QuestionId) -> Option<Over> {
        self.order.retain(|it| it != id);
        self.by_id.remove(id)
    }

    /// Holds `most`, and more while one that has to go first is not saved, or its asker has to be told something.
    fn keep(&mut self, over: Over, most: usize, is_needed: impl Fn(&QuestionId) -> bool) {
        self.order.push_back(over.question.id.clone());
        self.by_id.insert(over.question.id.clone(), over);
        while self.order.len() > most && self.order.front().is_some_and(|it| !is_needed(it)) {
            if let Some(first) = self.order.pop_front() {
                self.by_id.remove(&first);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::num::NonZeroU32;

    use komrade_kernel::ItemNumber;

    use super::*;
    use crate::asked::{Choice, Part, Pick};
    use crate::asker::{AgentStart, WantsToRun};
    use crate::changing::{Reached, Reaches};
    use crate::code::{CodeFrom, CodePath, CodePiece};
    use crate::given::OwnWords;

    fn at(second: u32) -> Now {
        Now {
            at: DateTime::from_timestamp(1_700_000_000 + i64::from(second), 0).unwrap(),
            awake: Duration::from_secs(second.into()),
        }
    }

    fn id(character: char) -> QuestionId {
        let characters = character.to_string().repeat(QuestionId::LENGTH);
        QuestionId::new(&format!("q-{characters}")).unwrap()
    }

    fn api() -> SessionId {
        "a1b2c3d4".into()
    }

    fn asker(order: u64) -> Asker {
        Asker {
            session: api(),
            start: AgentStart::new("one"),
            standing: Standing::StandsStill,
            process: Some(100),
            helper: None,
            prompt: Some("p1".to_owned()),
            order,
        }
    }

    fn helper(order: u64) -> Asker {
        Asker {
            helper: Some("a7".to_owned()),
            ..asker(order)
        }
    }

    fn parts(text: &str) -> Parts {
        let choices = vec![Choice::new("red", None), Choice::new("blue", None)];
        Parts::new(vec![Part::new(text, None, choices, None, Pick::One)]).unwrap()
    }

    fn asks(name: char, asker: Asker) -> Input {
        Input::Ask(Box::new(Ask {
            id: id(name),
            asker,
            address: None,
            asked: Asked::Choice(parts("Which secret?")),
            facts: Facts::default(),
            code: None,
            asked_at: at(0).at,
            answered: AnsweredWhere::Here,
            ticket: None,
        }))
    }

    /// The dialog of a question opens, and waits for the answer.
    fn opens(asker: Asker) -> Input {
        Input::DialogOpened(Box::new(DialogOpened {
            asker,
            asked: parts("Which secret?"),
        }))
    }

    /// The question that the dialog has which `opens`.
    fn opened(questions: &mut Questions, opens: Input) -> Option<QuestionId> {
        let out = questions.handle(opens, at(1));
        match replied(&out) {
            Replied::DialogOpened(question) => question.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn ask(name: char) -> Input {
        asks(name, asker(10))
    }

    fn number(answer: usize) -> PartGiven {
        PartGiven {
            answers: [answer].into(),
            words: None,
        }
    }

    fn given(answer: usize) -> Given {
        Given::to(&parts("Which secret?"), vec![number(answer)]).unwrap()
    }

    fn answer(answer: usize) -> Input {
        Input::Answer {
            instead_of: None,
            id: id('a'),
            given: vec![number(answer)],
        }
    }

    fn wait() -> Input {
        Input::Wait {
            session: api(),
            id: id('a'),
        }
    }

    fn looked(asker: StillAsks) -> Input {
        Input::Looked {
            askers: vec![(id('a'), asker)],
            in_terminals: None,
        }
    }

    /// The dialog of the question `name` ends with this, as it is heard: a moment that is still to come is now.
    fn ends_with(name: char, asker: Asker, ended: EndedWith) -> Input {
        Input::DialogEnded(Box::new(DialogEnded {
            id: id(name),
            asker,
            at: at(1_000_000).at,
            ended,
        }))
    }

    fn ends(name: char, answer: Option<usize>) -> Input {
        let given = |it| EndedWith::Given(vec![vec![number(it)]]);
        ends_with(name, asker(90), answer.map_or(EndedWith::Nothing, given))
    }

    /// The questions once `a` was asked and saved, its dialog waits, and all of `inputs` happened, each at its second, with
    /// what the last one led to.
    fn after(inputs: Vec<(u32, Input)>) -> (Questions, Vec<Output>) {
        asked_and([vec![(0, wait())], inputs].concat())
    }

    /// The same, and no dialog waits yet.
    fn asked_and(inputs: Vec<(u32, Input)>) -> (Questions, Vec<Output>) {
        let mut questions = Questions::new(QuestionsConfig::default());
        let mut out = questions.handle(ask('a'), at(0));
        questions.handle(Input::Saved, at(0));
        for (second, input) in inputs {
            out = questions.handle(input, at(second));
        }
        (questions, out)
    }

    fn replied(out: &[Output]) -> &Replied {
        let replied = out.iter().find_map(|it| match it {
            Output::Reply(replied) => Some(replied),
            _ => None,
        });
        replied.expect("somebody asked for something")
    }

    fn how(out: &[Output]) -> Option<&How> {
        out.iter().find_map(|it| match it {
            Output::Left(over) => Some(&over.how),
            _ => None,
        })
    }

    fn works_on(name: char) -> Input {
        asks(
            name,
            Asker {
                standing: Standing::WorksOn,
                ..asker(10)
            },
        )
    }

    /// A store with `kept` alone.
    fn only(kept: KeptQuestion) -> LoadedQuestions {
        LoadedQuestions {
            questions: vec![kept],
            ..LoadedQuestions::default()
        }
    }

    /// The questions once `a` was asked by an agent that works on, and it is known of every agent whether it waits.
    fn with_one_that_works_on() -> Questions {
        let mut questions = Questions::new(QuestionsConfig::default());
        questions.handle(works_on('a'), at(0));
        questions.handle(sees(&[]), at(0));
        questions
    }

    #[test]
    fn a_question_of_one_that_works_on_can_be_answered_at_once_and_stays_so_when_nobody_waits() {
        let mut questions = with_one_that_works_on();
        let open = [(id('a'), (None, AnsweredWhere::Here))];
        assert_eq!(states(&questions), open);
        questions.handle(Input::TimePassed, at(300));
        assert_eq!(states(&questions), open);
        questions.handle(answer(2), at(301));
        questions.handle(Input::TimePassed, at(600));
        let answered = (id('a'), (Some(given(2)), AnsweredWhere::Here));
        assert_eq!(states(&questions), [answered]);
    }

    #[test]
    fn a_question_of_one_that_works_on_can_be_answered_right_after_a_restart() {
        let of_one = with_one_that_works_on();
        let question = of_one.open().next().unwrap().question.clone();
        let mut questions = Questions::new(QuestionsConfig::default());
        let kept = KeptQuestion::Open {
            question,
            sent: None,
        };
        questions.handle(Input::Loaded(only(kept)), at(0));
        assert_eq!(states(&questions), [(id('a'), HERE)]);
    }

    /// The same, once I answered it at second 1 and that is kept.
    fn answered_one_that_works_on() -> Questions {
        let mut questions = with_one_that_works_on();
        questions.handle(Input::Saved, at(0));
        questions.handle(answer(2), at(1));
        questions.handle(Input::Saved, at(1));
        questions
    }

    fn took() -> Input {
        Input::Took {
            session: api(),
            id: id('a'),
        }
    }

    fn mailed(mailed: Mailed) -> Input {
        Input::Mailed {
            id: LetterId {
                question: id('a'),
                answer: WhichAnswer::First,
            },
            mailed,
        }
    }

    /// What came of the letter with the change of second `second`.
    fn change_mailed(second: u32, mailed: Mailed) -> Input {
        change_of_mailed(at(second).at, mailed)
    }

    fn change_of_mailed(at: DateTime<Utc>, mailed: Mailed) -> Input {
        Input::Mailed {
            id: LetterId {
                question: id('a'),
                answer: WhichAnswer::Change(at),
            },
            mailed,
        }
    }

    /// Another answer than the one of second `second`.
    fn instead(second: u32, answer: usize) -> Input {
        instead_when(second, answer, Reaches::ItsMailbox)
    }

    fn instead_when(second: u32, answer: usize, reaches: Reaches) -> Input {
        let at = at(second).at;
        Input::Answer {
            id: id('a'),
            given: vec![number(answer)],
            instead_of: Some(InsteadOf { at, reaches }),
        }
    }

    /// The question `a` of a dialog that ended with the 2 that I answered at second 1, and all of it is kept.
    fn answered_in_a_dialog() -> Questions {
        let (mut questions, _) = after(vec![
            (1, answer(2)),
            (1, Input::Saved),
            (2, wait()),
            (3, ends('a', Some(2))),
            (3, Input::Saved),
        ]);
        questions.handle(Input::Saved, at(3));
        questions
    }

    fn refused(out: &[Output]) -> &AnswerError {
        match replied(out) {
            Replied::Answered(Err(error)) => error,
            other => panic!("{other:?}"),
        }
    }

    fn left(out: &[Output]) -> Option<&Over> {
        out.iter().find_map(|it| match it {
            Output::Left(over) => Some(&**over),
            _ => None,
        })
    }

    #[test]
    fn another_answer_after_a_dialog_ended_goes_out_as_mail_that_has_both() {
        let mut questions = answered_in_a_dialog();
        let out = questions.handle(instead(1, 1), at(100));
        let over = left(&out).expect("it is another one now");
        assert_eq!(over.how, How::Answered, "how it ended stays");
        assert_eq!(over.sent, Some(sent_at(2, 1)));
        let change = |reached| Change {
            sent: sent_at(1, 100),
            reached,
        };
        assert_eq!(over.changes, [change(Reached::NotYet)]);
        assert_eq!(over.last_answer(), Some(&sent_at(1, 100)));
        assert_eq!(letter(&questions.handle(Input::TimePassed, at(100))), None);

        let out = questions.handle(Input::Saved, at(101));
        assert_eq!(wakes_in(&out), Some(0), "once it is kept");
        let out = questions.handle(Input::TimePassed, at(101));
        let body = "I changed my answer. This one takes the place of the one that you were told before.\n\n\
                    You asked:\nWhich secret?\n\n\
                    The answer before, which does not count any more:\n2. blue\n\nThe answer now:\n1. red";
        assert_eq!(letter(&out).map(Letter::body), Some(body));

        assert_eq!(letter(&questions.handle(Input::TimePassed, at(200))), None);
        let out = questions.handle(change_mailed(100, Mailed::Sent), at(201));
        let over = left(&out).expect("its agent has it");
        assert_eq!(over.changes, [change(Reached::ItsSession)]);
        assert_eq!(letter(&questions.handle(Input::TimePassed, at(300))), None);
    }

    #[test]
    fn another_answer_names_the_last_one_or_is_refused() {
        let mut questions = answered_in_a_dialog();
        let out = questions.handle(answer(1), at(10));
        assert!(matches!(refused(&out), AnswerError::Over { .. }));
        let out = questions.handle(instead(0, 1), at(10));
        let last = |last| AnswerError::NotTheLast {
            id: id('a'),
            last: Some(last),
        };
        assert_eq!(refused(&out), &last(sent_at(2, 1)));

        questions.handle(instead(1, 1), at(11));
        let out = questions.handle(instead(1, 2), at(12));
        assert_eq!(refused(&out), &last(sent_at(1, 11)));
        let out = questions.handle(instead(11, 1), at(13));
        assert_eq!(left(&out), None, "it is the same answer");
        assert!(matches!(replied(&out), Replied::Answered(Ok(_))));
    }

    #[test]
    fn two_answers_in_a_row_go_out_one_after_the_other_and_have_two_ids() {
        let mut questions = answered_in_a_dialog();
        questions.handle(instead(1, 1), at(10));
        questions.handle(Input::Saved, at(10));
        // The clock was set back, and still each has a moment of its own.
        let out = questions.handle(instead(10, 2), at(5));
        let moments = left(&out).expect("another one").changes.clone();
        assert!(moments[1].sent.at > moments[0].sent.at);
        questions.handle(Input::Saved, at(10));

        let id_with = |at| {
            let question = id('a');
            let answer = WhichAnswer::Change(at);
            LetterId { question, answer }.to_string()
        };
        let first = questions.handle(Input::TimePassed, at(10));
        assert_eq!(id_of(&first), Some(id_with(moments[0].sent.at)));
        assert_eq!(id_of(&questions.handle(Input::TimePassed, at(11))), None);
        questions.handle(change_mailed(10, Mailed::NotKnown), at(12));
        assert_eq!(id_of(&questions.handle(Input::TimePassed, at(56))), None);
        let again = questions.handle(Input::TimePassed, at(57));
        assert_eq!(id_of(&again), id_of(&first));
        questions.handle(change_mailed(10, Mailed::Sent), at(58));
        questions.handle(Input::Saved, at(58));
        let second = questions.handle(Input::TimePassed, at(58));
        assert_eq!(id_of(&second), Some(id_with(moments[1].sent.at)));
        assert!(letter(&second).unwrap().body().contains("more:\n1. red"));
    }

    /// The question `a`, which ended so after I answered 2 at second 1.
    fn ended(how: How) -> Questions {
        let mut over = answered_in_a_dialog()
            .just_over(at(3))
            .next()
            .expect("it is over")
            .clone();
        over.how = how;
        let mut questions = Questions::new(QuestionsConfig::default());
        questions.handle(Input::Loaded(only(KeptQuestion::Over(over))), at(3));
        questions
    }

    /// What goes out once the last answer is kept.
    fn goes_out(questions: &mut Questions, second: u32) -> String {
        questions.handle(Input::Saved, at(second));
        let out = questions.handle(Input::TimePassed, at(second));
        letter(&out).expect("a letter").body().to_owned()
    }

    /// The name of the letter that goes out.
    fn id_of(out: &[Output]) -> Option<String> {
        out.iter().find_map(|it| match it {
            Output::Mail { id, .. } => Some(id.to_string()),
            _ => None,
        })
    }

    #[test]
    fn a_change_after_one_that_was_mailed_and_not_kept_has_a_letter_of_its_own() {
        let mut questions = answered_in_a_dialog();
        questions.handle(instead(1, 1), at(10));
        // It waited for long enough to be kept, and goes out all the same.
        questions.handle(Input::KeepingWoke, at(13));
        let lost = id_of(&questions.handle(Input::TimePassed, at(13)));

        let mut again = ended(How::Answered);
        let mut other = instead(1, 1);
        if let Input::Answer { given, .. } = &mut other {
            given[0].words = Some(OwnWords::new("but not today").unwrap());
        }
        again.handle(other, at(20));
        again.handle(Input::Saved, at(20));
        let second = id_of(&again.handle(Input::TimePassed, at(20)));
        assert!(lost.is_some() && second.is_some());
        assert_ne!(lost, second);
        // As many characters as the mail takes of the name of a request.
        assert!(second.is_some_and(|it| it.len() <= 64));
    }

    #[test]
    fn a_change_that_no_letter_can_hold_is_refused_with_how_long_it_is() {
        let config = QuestionsConfig {
            letter_longest: 200,
            ..QuestionsConfig::default()
        };
        let over = answered_in_a_dialog().just_over(at(3)).next().cloned();
        let mut questions = Questions::new(config);
        let kept = only(KeptQuestion::Over(over.expect("it is over")));
        questions.handle(Input::Loaded(kept), at(3));
        let mut long = instead(1, 1);
        if let Input::Answer { given, .. } = &mut long {
            given[0].words = Some(OwnWords::new(&"long ".repeat(50)).unwrap());
        }
        let out = questions.handle(long, at(10));
        let AnswerError::NotGiven { error, .. } = refused(&out) else {
            panic!("{out:?}")
        };
        assert!(matches!(error, NotGivenError::TooLong { most: 200, .. }));
        assert_eq!(left(&out), None);
    }

    #[test]
    fn a_command_that_waits_hears_a_change_once_it_is_kept() {
        let mut questions = answered_one_that_works_on();
        questions.handle(wait(), at(2));
        questions.handle(took(), at(3));
        questions.handle(Input::Saved, at(3));
        questions.handle(instead(1, 1), at(4));
        let out = questions.handle(wait(), at(4));
        assert_eq!(replied(&out), &Replied::Waited(Waited::Open));
        questions.handle(Input::Saved, at(4));
        questions.handle(Input::Saved, at(4));
        let out = questions.handle(wait(), at(5));
        let told = Replied::Waited(Waited::Answered(given(1)));
        assert_eq!(replied(&out), &told);
    }

    #[test]
    fn a_letter_names_the_answer_before_only_when_its_agent_was_told_that() {
        let mut questions = ended(How::WentOn);
        questions.handle(instead(1, 1), at(10));
        let body = goes_out(&mut questions, 10);
        assert_eq!(body, "You asked:\nWhich secret?\n\nThe answer:\n1. red");

        for how in [How::NotKnown, How::AskerGone] {
            let mut questions = ended(how);
            questions.handle(instead(1, 1), at(10));
            let body = goes_out(&mut questions, 10);
            assert!(body.contains("which you may have been told"), "{body}");
            assert!(body.contains("any more:\n2. blue"), "{body}");
        }
    }

    #[test]
    fn a_second_change_names_the_last_answer_that_reached_somebody() {
        for (how, expected) in [
            (How::Answered, Some("any more:\n2. blue")),
            (How::WentOn, None),
        ] {
            let mut questions = ended(how);
            questions.handle(instead(1, 1), at(10));
            goes_out(&mut questions, 10);
            questions.handle(change_mailed(10, Mailed::NoMailbox), at(11));
            questions.handle(Input::Saved, at(11));
            questions.handle(instead(10, 2), at(12));
            questions.handle(change_mailed(9, Mailed::Sent), at(12));
            let body = goes_out(&mut questions, 12);
            assert!(!body.contains("1. red"), "nobody was told that: {body}");
            match expected {
                Some(expected) => assert!(body.contains(expected), "{body}"),
                None => assert!(!body.contains("before"), "{body}"),
            }
        }
    }

    #[test]
    fn the_same_answer_goes_out_again_when_it_reached_nobody_and_otherwise_not() {
        for (how, goes_out_again) in [
            (How::Answered, false),
            (How::WentOn, true),
            (How::NotKnown, true),
        ] {
            let mut questions = ended(how);
            let out = questions.handle(instead(1, 2), at(10));
            assert_eq!(left(&out).is_some(), goes_out_again);
            if goes_out_again {
                let body = goes_out(&mut questions, 10);
                assert_eq!(body, "You asked:\nWhich secret?\n\nThe answer:\n2. blue");
                // It is on its way, so once is enough.
                let out = questions.handle(instead(10, 2), at(11));
                assert_eq!(left(&out), None);
                questions.handle(change_mailed(10, Mailed::NoMailbox), at(12));
                let out = questions.handle(instead(10, 2), at(13));
                assert!(left(&out).is_some(), "nobody has it");
            }
        }
    }

    #[test]
    fn nobody_changes_what_cannot_be_undone_or_what_was_answered_in_a_terminal() {
        let Input::Ask(mut asked) = ask('a') else {
            panic!("it asks")
        };
        asked.facts = Facts::new(None, None, Some(crate::asked::Undoing::Final));
        let mut questions = Questions::new(QuestionsConfig::default());
        for input in [Input::Ask(asked), wait(), answer(2), ends('a', Some(2))] {
            questions.handle(input, at(1));
        }
        let out = questions.handle(instead(1, 1), at(10));
        assert_eq!(refused(&out), &AnswerError::Final { id: id('a') });

        let (mut questions, _) = after(vec![(1, answer(2)), (2, ends('a', Some(1)))]);
        let out = questions.handle(instead(1, 1), at(10));
        assert!(matches!(refused(&out), AnswerError::Over { .. }));
    }

    #[test]
    fn an_answer_that_would_reach_nobody_is_refused_and_one_that_did_not_says_so() {
        let mut questions = answered_in_a_dialog();
        for (reaches, expected) in [
            (
                Reaches::SessionEnded,
                AnswerError::SessionEnded { id: id('a') },
            ),
            (Reaches::NoMailbox, AnswerError::NoMailbox { id: id('a') }),
        ] {
            let out = questions.handle(instead_when(1, 1, reaches), at(10));
            assert_eq!(refused(&out), &expected);
        }
        questions.handle(instead_when(1, 1, Reaches::NotKnown), at(10));
        questions.handle(Input::Saved, at(10));
        assert!(letter(&questions.handle(Input::TimePassed, at(10))).is_some());
        let out = questions.handle(change_mailed(10, Mailed::SessionEnded), at(11));
        let over = left(&out).expect("that is known now");
        assert_eq!(over.changes[0].reached, Reached::Nobody);
    }

    #[test]
    fn a_change_that_nobody_was_told_goes_out_after_a_restart_and_a_told_one_does_not() {
        let mut before = answered_in_a_dialog();
        before.handle(instead(1, 1), at(10));
        let not_told = before.just_over(at(10)).next().expect("it is over").clone();
        let mut told = not_told.clone();
        told.changes[0].reached = Reached::ItsSession;
        for (over, goes_out) in [(not_told, true), (told, false)] {
            let mut questions = Questions::new(QuestionsConfig::default());
            let kept = only(KeptQuestion::Over(over));
            questions.handle(Input::Loaded(kept), at(20));
            let out = questions.handle(Input::TimePassed, at(20));
            assert_eq!(letter(&out).is_some(), goes_out);
        }
    }

    #[test]
    fn a_change_that_waited_when_the_daemon_stopped_goes_out_however_many_ended_since() {
        let mut before = answered_in_a_dialog();
        before.handle(instead(1, 1), at(10));
        let waits = before.over_one(&id('a')).unwrap().clone();
        let newer = |character, second| {
            let mut newer = waits.clone();
            newer.question.id = id(character);
            newer.changes.clear();
            newer.at = at(second).at;
            KeptQuestion::Over(newer)
        };
        let kept = vec![
            newer('b', 20),
            newer('c', 21),
            KeptQuestion::Over(waits.clone()),
        ];

        let mut questions = Questions::new(QuestionsConfig {
            over_known: 1,
            ..QuestionsConfig::default()
        });
        questions.handle(loads(kept), at(30));
        let out = questions.handle(Input::TimePassed, at(30));
        assert!(letter(&out).is_some_and(|it| it.body().contains("red")));
        questions.handle(change_mailed(10, Mailed::Sent), at(31));
        let told = questions
            .over_one(&id('a'))
            .expect("it is known until then");
        assert!(!told.has_a_change_to_tell());
    }

    #[test]
    fn a_question_that_is_recalled_takes_another_answer_and_one_that_is_known_stays() {
        let first = answered_in_a_dialog().over_one(&id('a')).unwrap().clone();
        let mut questions = Questions::new(QuestionsConfig::default());
        questions.handle(Input::Recalled(Box::new(first.clone())), at(9));
        let out = questions.handle(instead(1, 1), at(10));
        let Replied::Answered(Ok(Answered::Changed(changed))) = replied(&out) else {
            panic!("{out:?}")
        };
        assert_eq!(changed.changes.len(), 1);
        assert!(goes_out(&mut questions, 11).contains("red"));

        questions.handle(Input::Recalled(Box::new(first)), at(12));
        let known = questions.over_one(&id('a')).unwrap();
        assert_eq!(known.changes.len(), 1, "what was read is older");
    }

    fn delete(name: char, in_the_log: InTheLog) -> Input {
        Input::Delete {
            id: id(name),
            in_the_log,
        }
    }

    #[test]
    fn a_question_that_is_deleted_is_gone_at_once_and_nothing_of_it_comes_back() {
        let mut questions = answered_in_a_dialog();
        let first = questions.over_one(&id('a')).unwrap().clone();
        questions.handle(Input::Saved, at(9));
        questions.handle(instead(1, 1), at(10));
        questions.handle(Input::Saved, at(10));

        let out = questions.handle(delete('a', InTheLog::HasNot), at(10));

        assert_eq!(replied(&out), &Replied::Deleted(Ok(())));
        assert!(out.contains(&Output::Deleted(id('a'))), "{out:?}");
        assert!(out.contains(&Output::Delete(id('a'))), "{out:?}");
        assert!(!questions.is_kept(&id('a')));
        questions.handle(Input::Saved, at(11));
        assert!(questions.is_kept(&id('a')));
        for input in [
            Input::Recalled(Box::new(first)),
            ask('a'),
            opens(asker(11)),
            ends('a', Some(2)),
            looked(StillAsks::WentOn),
            Input::TimePassed,
        ] {
            let out = questions.handle(input, at(600));
            let comes_back = out.iter().any(|it| {
                matches!(
                    it,
                    Output::Changed(_) | Output::Left(_) | Output::Save(_) | Output::Mail { .. }
                )
            });
            assert!(!comes_back, "{out:?}");
        }
        let out = questions.handle(wait(), at(601));
        assert_eq!(replied(&out), &Replied::Waited(Waited::Over));
        let out = questions.handle(answer(1), at(602));
        assert!(matches!(refused(&out), AnswerError::NoSuchQuestion { .. }));
        assert!(questions.over_one(&id('a')).is_none() && questions.open().next().is_none());
    }

    #[test]
    fn only_a_question_that_is_over_is_deleted() {
        let (mut questions, _) = after(vec![]);
        for (name, in_the_log, deleted) in [
            (
                'a',
                InTheLog::HasNot,
                Err(DeleteError::Open { id: id('a') }),
            ),
            (
                'b',
                InTheLog::HasNot,
                Err(DeleteError::NoSuchQuestion { id: id('b') }),
            ),
            ('c', InTheLog::Has, Ok(())),
            // It is gone already.
            ('c', InTheLog::HasNot, Ok(())),
        ] {
            let out = questions.handle(delete(name, in_the_log), at(5));
            assert_eq!(replied(&out), &Replied::Deleted(deleted));
        }
        assert_eq!(states(&questions), [(id('a'), HERE)]);
    }

    #[test]
    fn an_open_question_that_cannot_be_read_is_deleted_and_whoever_asks_it_again_is_told_that_it_is_over()
     {
        let mut questions = Questions::new(QuestionsConfig::default());
        let loaded = LoadedQuestions {
            unreadable: vec![id('a')],
            ..LoadedQuestions::default()
        };
        questions.handle(Input::Loaded(loaded), at(0));

        let out = questions.handle(delete('a', InTheLog::HasNot), at(1));

        assert_eq!(replied(&out), &Replied::Deleted(Ok(())));
        assert!(out.contains(&Output::Delete(id('a'))), "{out:?}");
        assert_eq!(questions.unreadable().next(), None);
        questions.handle(ask('a'), at(2));
        let out = questions.handle(wait(), at(2));
        assert_eq!(replied(&out), &Replied::Waited(Waited::Over));
    }

    #[test]
    fn a_question_that_the_store_did_not_delete_is_deleted_again() {
        let (mut questions, _) = after(vec![]);
        questions.handle(delete('c', InTheLog::Has), at(5));
        let full = QuestionStoreError::Unavailable {
            reason: "the disk is full".to_owned(),
        };
        questions.handle(Input::SaveFailed(full), at(5));
        let out = questions.handle(Input::KeepingWoke, at(60));
        assert!(out.contains(&Output::Delete(id('c'))), "{out:?}");
    }

    #[test]
    fn a_deletion_that_met_damage_is_tried_again_once_i_delete_the_question_again() {
        let (mut questions, _) = after(vec![]);
        questions.handle(delete('c', InTheLog::Has), at(5));
        let damaged = QuestionStoreError::Damaged {
            reason: "a page is broken".to_owned(),
        };
        questions.handle(Input::SaveFailed(damaged), at(5));
        let out = questions.handle(Input::KeepingWoke, at(60));
        assert!(!out.contains(&Output::Delete(id('c'))), "{out:?}");

        let out = questions.handle(delete('c', InTheLog::NotLookedUp), at(61));

        assert!(out.contains(&Output::Delete(id('c'))), "{out:?}");
        questions.handle(Input::Saved, at(62));
        let out = questions.handle(delete('c', InTheLog::NotLookedUp), at(63));
        assert_eq!(out, [Output::Reply(Replied::Deleted(Ok(())))]);
    }

    #[test]
    fn a_question_that_was_deleted_before_a_restart_stays_deleted() {
        let mut questions = Questions::new(QuestionsConfig::default());
        let loaded = LoadedQuestions {
            deleted: vec![id('a')],
            ..LoadedQuestions::default()
        };
        questions.handle(Input::Loaded(loaded), at(0));
        let out = questions.handle(ask('a'), at(1));
        assert_eq!(replied(&out), &Replied::Asked(Ok(())));
        assert!(questions.open().next().is_none());
        let out = questions.handle(wait(), at(2));
        assert_eq!(replied(&out), &Replied::Waited(Waited::Over));
    }

    #[test]
    fn an_open_question_takes_an_answer_in_the_place_of_its_last_one_alone() {
        let mut questions = with_one_that_works_on();
        questions.handle(answer(2), at(1));
        let out = questions.handle(instead(0, 1), at(2));
        assert!(matches!(refused(&out), AnswerError::NotTheLast { .. }));
        let out = questions.handle(instead(1, 1), at(2));
        assert!(matches!(
            replied(&out),
            Replied::Answered(Ok(Answered::Open(_)))
        ));
    }

    fn letter(out: &[Output]) -> Option<&Letter> {
        out.iter().find_map(|it| match it {
            Output::Mail { letter, .. } => Some(letter),
            _ => None,
        })
    }

    #[test]
    fn a_ticket_that_its_asker_names_stays_next_to_the_pull_requests() {
        let mut questions = Questions::new(QuestionsConfig::default());
        let ticket = TicketKey::new("SHOP-41").unwrap();
        let Input::Ask(mut ask) = works_on('a') else {
            panic!("it asks")
        };
        ask.ticket = Some(ticket.clone());
        questions.handle(Input::Ask(ask), at(0));
        let refs = |questions: &Questions| questions.open().next().unwrap().question.refs.clone();
        let ticket = QuestionRef::Ticket { key: ticket };
        assert_eq!(refs(&questions), std::slice::from_ref(&ticket));

        let pull_request = |number| QuestionRef::PullRequest {
            repository: "github.com/acme/widgets".parse().unwrap(),
            number: komrade_kernel::ItemNumber::new(number).unwrap(),
        };
        for number in [13, 14] {
            let refs = vec![pull_request(number)];
            questions.handle(Input::RefersTo { id: id('a'), refs }, at(1));
        }
        assert_eq!(
            refs(&questions),
            [ticket, pull_request(13)],
            "the first ones stay"
        );
    }

    #[test]
    fn an_answer_is_taken_once_the_command_says_so_and_not_when_it_is_told() {
        let mut questions = answered_one_that_works_on();
        questions.handle(took(), at(2));
        assert_eq!(questions.open().count(), 1, "nobody was told it yet");
        let told = Replied::Waited(Waited::Answered(given(2)));
        assert_eq!(replied(&questions.handle(wait(), at(3))), &told);
        assert_eq!(questions.open().count(), 1);

        let out = questions.handle(took(), at(4));
        assert_eq!(how(&out), Some(&How::Answered));
        assert_eq!(how(&questions.handle(took(), at(5))), None);
        let out = questions.handle(wait(), at(6));
        assert_eq!(
            replied(&out),
            &told,
            "one that waits again is told it again"
        );
    }

    #[test]
    fn an_answer_that_nobody_took_goes_out_as_mail_once() {
        let mut questions = answered_one_that_works_on();
        // This command is told it, and is gone before it prints it.
        questions.handle(wait(), at(10));
        let out = questions.handle(Input::TimePassed, at(54));
        assert_eq!((letter(&out), wakes_in(&out)), (None, Some(1)));

        let out = questions.handle(Input::TimePassed, at(55));
        let letter_of_it = letter(&out).unwrap();
        assert_eq!(
            letter_of_it.subject(),
            "Your question q-aaaaaaaa was answered"
        );
        let body = "You asked:\nWhich secret?\n\nThe answer:\n2. blue";
        assert_eq!(letter_of_it.body(), body);
        assert!(!format!("{letter_of_it:?}").contains("blue"));

        assert_eq!(letter(&questions.handle(Input::TimePassed, at(200))), None);
        let out = questions.handle(wait(), at(201));
        assert_eq!(replied(&out), &Replied::Waited(Waited::Open));
        let out = questions.handle(answer(1), at(202));
        let refused = matches!(
            replied(&out),
            Replied::Answered(Err(AnswerError::Answered { .. }))
        );
        assert!(refused, "another answer comes too late");

        let out = questions.handle(mailed(Mailed::Sent), at(203));
        assert_eq!(how(&out), Some(&How::Answered));
    }

    #[test]
    fn an_answer_goes_out_as_mail_only_once_it_is_kept() {
        let mut questions = with_one_that_works_on();
        questions.handle(Input::Saved, at(0));
        questions.handle(answer(2), at(1));
        assert_eq!(letter(&questions.handle(Input::TimePassed, at(60))), None);
        questions.handle(Input::Saved, at(61));
        assert!(letter(&questions.handle(Input::TimePassed, at(61))).is_some());
    }

    #[test]
    fn a_session_finds_its_own_questions_by_the_beginning_of_their_id_also_once_they_are_over() {
        let mut questions = answered_one_that_works_on();
        let found = |questions: &Questions, session: &str, typed: &str| {
            let session = session.into();
            questions.asked_by(&session, typed).count()
        };
        assert_eq!(found(&questions, api().as_str(), "q-aaa"), 1);
        assert_eq!(found(&questions, api().as_str(), "b"), 0);
        assert_eq!(found(&questions, "another", "q-aaa"), 0);
        questions.handle(ask('c'), at(2));
        assert_eq!(
            found(&questions, api().as_str(), "q-ccc"),
            0,
            "a dialog has a hook"
        );
        questions.handle(wait(), at(2));
        questions.handle(took(), at(2));
        assert_eq!(found(&questions, api().as_str(), "q-aaa"), 1);
    }

    #[test]
    fn mail_that_cannot_go_out_now_is_tried_again_and_whoever_waits_is_told_meanwhile() {
        let mut questions = answered_one_that_works_on();
        assert!(letter(&questions.handle(Input::TimePassed, at(46))).is_some());
        questions.handle(mailed(Mailed::NotKnown), at(47));
        assert_eq!(letter(&questions.handle(Input::TimePassed, at(91))), None);
        assert!(letter(&questions.handle(Input::TimePassed, at(92))).is_some());
        questions.handle(mailed(Mailed::NotKnown), at(93));
        let out = questions.handle(answer(1), at(93));
        let refused = matches!(
            replied(&out),
            Replied::Answered(Err(AnswerError::Answered { .. }))
        );
        assert!(refused, "the first one may have arrived");
        let out = questions.handle(wait(), at(94));
        let told = Replied::Waited(Waited::Answered(given(2)));
        assert_eq!(replied(&out), &told);
    }

    #[test]
    fn an_answer_that_was_not_sent_can_be_corrected_unless_an_earlier_try_may_have_arrived() {
        let mut questions = answered_one_that_works_on();
        questions.handle(Input::TimePassed, at(46));
        questions.handle(mailed(Mailed::NotSent), at(47));
        let out = questions.handle(answer(1), at(48));
        assert!(matches!(replied(&out), Replied::Answered(Ok(_))));
        questions.handle(Input::Saved, at(48));
        let out = questions.handle(Input::TimePassed, at(93));
        assert!(letter(&out).is_some_and(|it| it.body().contains("red")));

        questions.handle(mailed(Mailed::NotKnown), at(94));
        assert!(letter(&questions.handle(Input::TimePassed, at(139))).is_some());
        questions.handle(mailed(Mailed::NotSent), at(140));
        let out = questions.handle(answer(2), at(141));
        assert!(matches!(
            replied(&out),
            Replied::Answered(Err(AnswerError::Answered { .. }))
        ));
    }

    #[test]
    fn an_answer_that_may_have_arrived_is_not_replaced_once_its_session_has_no_mailbox() {
        for (first, is_replaced) in [(Mailed::NotKnown, false), (Mailed::NotSent, true)] {
            let mut questions = answered_one_that_works_on();
            questions.handle(Input::TimePassed, at(46));
            questions.handle(mailed(first), at(47));
            assert!(letter(&questions.handle(Input::TimePassed, at(92))).is_some());
            questions.handle(mailed(Mailed::NoMailbox), at(93));
            let out = questions.handle(answer(1), at(94));
            let Replied::Answered(answered) = replied(&out) else {
                panic!("{out:?}")
            };
            assert_eq!(answered.is_ok(), is_replaced, "after {first:?}");
        }
    }

    #[test]
    fn mail_that_was_not_sent_is_tried_again_in_its_time_when_its_agent_is_gone() {
        let mut questions = answered_one_that_works_on();
        questions.handle(Input::TimePassed, at(46));
        questions.handle(mailed(Mailed::NotSent), at(47));
        questions.handle(looked(StillAsks::Gone), at(48));
        assert_eq!(letter(&questions.handle(Input::TimePassed, at(49))), None);
        assert!(letter(&questions.handle(Input::TimePassed, at(92))).is_some());
    }

    #[test]
    fn the_answer_to_a_session_without_mail_stays_until_a_command_takes_it() {
        let mut questions = answered_one_that_works_on();
        questions.handle(Input::TimePassed, at(46));
        questions.handle(mailed(Mailed::NoMailbox), at(47));
        assert_eq!(
            letter(&questions.handle(Input::TimePassed, at(4_000))),
            None
        );
        questions.handle(wait(), at(4_001));
        let out = questions.handle(took(), at(4_002));
        assert_eq!(how(&out), Some(&How::Answered));
    }

    #[test]
    fn an_answer_that_nobody_took_before_a_restart_goes_out_as_mail_after_it() {
        let before = answered_one_that_works_on();
        let open = before.open().next().unwrap().clone();
        let mut questions = Questions::new(QuestionsConfig::default());
        let kept = KeptQuestion::Open {
            question: open.question,
            sent: open.sent,
        };
        questions.handle(Input::Loaded(only(kept)), at(0));
        assert_eq!(letter(&questions.handle(Input::TimePassed, at(44))), None);
        assert!(letter(&questions.handle(Input::TimePassed, at(45))).is_some());
    }

    #[test]
    fn an_answer_to_a_dialog_never_goes_out_as_mail() {
        let (mut questions, _) = after(vec![(1, answer(2)), (1, Input::Saved)]);
        assert_eq!(letter(&questions.handle(Input::TimePassed, at(300))), None);
    }

    #[test]
    fn what_an_agent_does_that_works_on_does_not_end_its_question_and_its_own_end_does() {
        let mut questions = with_one_that_works_on();
        for goes_on in [StillAsks::WentOn, StillAsks::Interrupted] {
            let out = questions.handle(looked(goes_on), at(5));
            assert_eq!((how(&out), questions.open().count()), (None, 1));
        }
        let out = questions.handle(looked(StillAsks::Gone), at(6));
        assert_eq!(how(&out), Some(&How::AskerGone));
    }

    #[test]
    fn an_answer_that_nobody_has_goes_out_as_mail_at_once_when_its_agent_is_gone() {
        let mut questions = answered_one_that_works_on();
        let out = questions.handle(looked(StillAsks::Gone), at(2));
        assert_eq!((how(&out), questions.open().count()), (None, 1));
        assert!(out.contains(&Output::WakeIn(Duration::ZERO)), "{out:?}");
        let out = questions.handle(Input::TimePassed, at(2));
        assert!(letter(&out).is_some());
        let out = questions.handle(mailed(Mailed::NobodyReads), at(3));
        assert_eq!(how(&out), Some(&How::InItsMailbox));
    }

    #[test]
    fn an_answer_that_its_session_cannot_be_mailed_is_given_to_who_asks_for_it_after_its_agent_is_gone()
     {
        let mut questions = answered_one_that_works_on();
        questions.handle(looked(StillAsks::Gone), at(2));
        questions.handle(Input::TimePassed, at(2));
        questions.handle(mailed(Mailed::NoMailbox), at(3));
        let out = questions.handle(looked(StillAsks::Gone), at(4));
        assert_eq!(how(&out), Some(&How::AskerGone));
        let out = questions.handle(wait(), at(5));
        assert_eq!(replied(&out), &Replied::Waited(Waited::Answered(given(2))));
    }

    #[test]
    fn mail_that_may_have_arrived_is_tried_again_in_its_time_when_its_agent_is_gone() {
        let mut questions = answered_one_that_works_on();
        questions.handle(Input::TimePassed, at(46));
        questions.handle(mailed(Mailed::NotKnown), at(47));
        let out = questions.handle(looked(StillAsks::Gone), at(48));
        assert_eq!((how(&out), questions.open().count()), (None, 1));
        assert_eq!(letter(&questions.handle(Input::TimePassed, at(49))), None);
        assert!(letter(&questions.handle(Input::TimePassed, at(92))).is_some());
    }

    #[test]
    fn a_question_whose_session_ended_before_anybody_had_the_answer_is_over_and_keeps_it() {
        let mut questions = answered_one_that_works_on();
        questions.handle(looked(StillAsks::Gone), at(2));
        assert!(letter(&questions.handle(Input::TimePassed, at(2))).is_some());
        // It may have arrived, and the session ends before that is known.
        questions.handle(mailed(Mailed::NotKnown), at(3));
        assert!(letter(&questions.handle(Input::TimePassed, at(48))).is_some());
        let out = questions.handle(mailed(Mailed::SessionEnded), at(49));
        let over = out.iter().find_map(|it| match it {
            Output::Left(over) => Some((&over.how, over.sent.as_ref().map(|it| &it.given))),
            _ => None,
        });
        assert_eq!(over, Some((&How::AskerGone, Some(&given(2)))));
        assert_eq!(questions.open().count(), 0);
        assert_eq!(
            letter(&questions.handle(Input::TimePassed, at(4_000))),
            None
        );
    }

    #[test]
    fn an_answer_that_is_on_its_way_as_mail_when_its_agent_is_gone_ends_as_the_mail_does() {
        let mut questions = answered_one_that_works_on();
        questions.handle(Input::TimePassed, at(46));
        assert_eq!(
            how(&questions.handle(looked(StillAsks::Gone), at(47))),
            None
        );
        let out = questions.handle(mailed(Mailed::Sent), at(48));
        assert_eq!(how(&out), Some(&How::Answered));
    }

    #[test]
    fn a_question_of_one_that_works_on_hides_no_dialog_of_the_same_agent() {
        let mut questions = with_one_that_works_on();
        questions.handle(
            sees(&[stands(None, StandsStillOn::Question, at(0).at)]),
            at(10),
        );
        assert_eq!(questions.stand_still().all.len(), 1);
    }

    #[test]
    fn a_dialog_gets_no_question_of_one_that_works_on() {
        let mut questions = with_one_that_works_on();
        assert_eq!(opened(&mut questions, opens(asker(11))), None);
        questions.handle(asks('b', asker(20)), at(2));
        assert_eq!(opened(&mut questions, opens(asker(21))), Some(id('b')));
    }

    #[test]
    fn who_works_on_is_looked_at_as_seldom_as_when_nothing_is_open() {
        let config = QuestionsConfig::default();
        let mut questions = with_one_that_works_on();
        let seldom = Duration::ZERO + config.look_every;
        assert_eq!(questions.next_look(), seldom);
        questions.handle(asks('b', asker(20)), at(0));
        assert_eq!(
            questions.next_look(),
            Duration::ZERO + config.look_while_open
        );
    }

    #[test]
    fn one_question_too_many_of_one_that_works_on_is_refused_and_stands_in_no_terminal() {
        let config = QuestionsConfig {
            open_in_a_session: 1,
            ..QuestionsConfig::default()
        };
        let mut questions = Questions::new(config);
        questions.handle(works_on('a'), at(0));
        let out = questions.handle(works_on('b'), at(1));
        let refused = Err(AskError::TooMany { most: 1 });
        assert_eq!(replied(&out), &Replied::Asked(refused));
        assert_eq!(questions.to_look_at().len(), 1);
    }

    /// What I answered to each question that is open, and where it can be answered now.
    fn states(questions: &Questions) -> Vec<(QuestionId, (Option<Given>, AnsweredWhere))> {
        let open = questions.open();
        let sent = |it: &OpenQuestion| it.sent.as_ref().map(|it| it.given.clone());
        open.map(|it| (it.question.id.clone(), (sent(it), it.answered)))
            .collect()
    }

    const HERE: (Option<Given>, AnsweredWhere) = (None, AnsweredWhere::Here);
    const IN_ITS_TERMINAL: (Option<Given>, AnsweredWhere) = (None, AnsweredWhere::InItsTerminal);

    #[test]
    fn the_same_question_twice_is_one() {
        // The hook that waits asks it again after a restart, at a moment of its own.
        let (mut questions, out) = after(vec![(1, asks('a', asker(11)))]);
        assert_eq!(out, [Output::Reply(Replied::Asked(Ok(())))]);
        assert_eq!(states(&questions), [(id('a'), HERE)]);

        // Of another session as well, which is not told whose it is.
        let elsewhere = Asker {
            session: "0c7e55aa".into(),
            ..asker(10)
        };
        let out = questions.handle(asks('a', elsewhere), at(2));
        let refused = Err(AskError::Another { id: id('a') });
        assert_eq!(replied(&out), &Replied::Asked(refused));
    }

    #[test]
    fn a_question_that_is_asked_again_keeps_the_code_that_it_had_first() {
        let asks_about = |line: &str| {
            let Input::Ask(mut ask) = asks('a', asker(10)) else {
                panic!("it asks")
            };
            let path = CodePath::new("src/sync.rs").unwrap();
            let first = NonZeroU32::MIN;
            let piece = CodePiece::new(None, path, CodeFrom::NotCommitted, first, [line]);
            ask.code = Some(Code::new(vec![piece.unwrap()]).unwrap());
            Input::Ask(ask)
        };
        let code = |questions: &Questions| questions.open().next().unwrap().question.code.clone();
        let mut questions = Questions::new(QuestionsConfig::default());
        questions.handle(asks_about("before"), at(1));
        let first = code(&questions);
        assert!(first.is_some());

        // Its file changed on the disk since.
        let out = questions.handle(asks_about("after"), at(2));
        assert_eq!(replied(&out), &Replied::Asked(Ok(())));
        assert_eq!(code(&questions), first);
    }

    #[test]
    fn an_answer_that_was_handed_over_counts_and_a_second_is_told_which() {
        let (mut questions, out) = after(vec![
            (1, answer(2)),
            (1, Input::Saved),
            (1, wait()),
            (2, answer(1)),
        ]);
        let refused = AnswerError::Answered {
            id: id('a'),
            given: given(2),
        };
        assert_eq!(replied(&out), &Replied::Answered(Err(refused)));

        let out = questions.handle(ends('a', Some(2)), at(3));
        assert_eq!(how(&out), Some(&How::Answered));
        let out = questions.handle(answer(1), at(4));
        let refused = AnswerError::Over {
            id: id('a'),
            how: How::Answered,
        };
        assert_eq!(replied(&out), &Replied::Answered(Err(refused)));
    }

    #[test]
    fn an_answer_that_nobody_was_given_is_replaced_by_the_next_one() {
        // Whoever asked may be silent meanwhile, as an agent that I stopped.
        for before in [
            vec![(1, answer(2)), (2, answer(1))],
            vec![(1, answer(2)), (60, Input::TimePassed), (61, answer(1))],
        ] {
            let (mut questions, out) = after(before);
            assert!(matches!(replied(&out), Replied::Answered(Ok(_))));
            // The first was being kept by then, so this one is kept after it, and before it is handed over.
            let out = questions.handle(Input::Saved, at(61));
            assert!(
                matches!(saves(&out), Some(KeptQuestion::Open { sent: Some(sent), .. }) if sent.given == given(1))
            );
            let out = questions.handle(wait(), at(61));
            assert_eq!(replied(&out), &Replied::Waited(Waited::Open));
            questions.handle(Input::Saved, at(61));
            let out = questions.handle(wait(), at(62));
            assert_eq!(replied(&out), &Replied::Waited(Waited::Answered(given(1))));
        }
    }

    #[test]
    fn whoever_waits_is_told_the_answer_and_nobody_else() {
        let (mut questions, out) = after(vec![(1, wait())]);
        assert_eq!(replied(&out), &Replied::Waited(Waited::Open));

        questions.handle(answer(2), at(2));
        questions.handle(Input::Saved, at(2));
        let out = questions.handle(wait(), at(3));
        assert_eq!(replied(&out), &Replied::Waited(Waited::Answered(given(2))));
        let another = Input::Wait {
            session: "0c7e55aa".into(),
            id: id('a'),
        };
        let out = questions.handle(another, at(3));
        assert_eq!(replied(&out), &Replied::Waited(Waited::UnknownQuestion));
    }

    #[test]
    fn what_was_chosen_in_its_terminal_wins_over_what_i_sent() {
        for before in [vec![], vec![(1, answer(2))]] {
            let (mut questions, _) = after(before);
            let out = questions.handle(ends('a', Some(1)), at(3));
            assert_eq!(
                how(&out),
                Some(&How::InItsTerminal {
                    given: Some(given(1))
                })
            );
            assert_eq!(states(&questions), []);
            let out = questions.handle(wait(), at(4));
            assert_eq!(replied(&out), &Replied::Waited(Waited::Over));
        }
    }

    #[test]
    fn a_dialog_that_another_agent_says_ended_ends_nothing() {
        let of_another_process = Asker {
            process: Some(200),
            ..asker(90)
        };
        let of_another_session = Asker {
            session: "0c7e55aa".into(),
            ..asker(90)
        };
        for speaker in [of_another_process, of_another_session] {
            let ended = ends_with('a', speaker, EndedWith::Nothing);
            let (questions, out) = after(vec![(1, ended)]);
            assert_eq!(how(&out), None);
            assert_eq!(states(&questions), [(id('a'), HERE)]);
        }
    }

    #[test]
    fn of_two_that_are_alike_each_ends_by_itself_and_told_twice_it_ends_once() {
        for (first, second) in [('a', 'b'), ('b', 'a')] {
            // What I answered to the other one makes no difference.
            for before in [vec![], vec![(2, answer(1))]] {
                let both = [vec![(1, asks('b', asker(12)))], before].concat();
                let (mut questions, _) = after(both);
                let other = states(&questions).into_iter();
                let other: Vec<_> = other.filter(|it| it.0 == id(second)).collect();
                let mut ends_twice = |name| {
                    let out = questions.handle(ends(name, Some(1)), at(3));
                    assert!(how(&out).is_some());
                    let again = questions.handle(ends(name, Some(1)), at(4));
                    assert_eq!(how(&again), None);
                    states(&questions)
                };
                assert_eq!(ends_twice(first), other);
                assert_eq!(ends_twice(second), []);
            }
        }
    }

    #[test]
    fn a_question_that_was_not_heard_of_is_ended_by_its_id_alone_and_so_ends_no_other() {
        // It asks the same as `a`, and that it was asked got lost.
        let (questions, out) = after(vec![(1, ends('b', Some(1)))]);
        assert_eq!(how(&out), None);
        assert_eq!(states(&questions), [(id('a'), HERE)]);
    }

    #[test]
    fn each_dialog_that_opens_waits_for_the_answer_to_its_own_question() {
        // Both are asked at once, and it does not matter which hook the daemon hears first.
        for swapped in [false, true] {
            let mut questions = Questions::new(QuestionsConfig::default());
            questions.handle(asks('a', asker(10)), at(1));
            questions.handle(asks('b', asker(20)), at(1));
            questions.handle(asks('c', helper(12)), at(1));
            let mut all = [('a', asker(11)), ('b', asker(21)), ('c', helper(13))];
            if swapped {
                all.reverse();
            }
            for (name, dialog) in all {
                // That of `a` may be this one as well, for all that is known, until `a` has its own.
                let is_sure = !swapped || name != 'b';
                let expected = is_sure.then(|| id(name));
                assert_eq!(opened(&mut questions, opens(dialog)), expected);
            }
        }
    }

    #[test]
    fn of_two_that_are_alike_and_asked_before_a_dialog_opens_none_is_given_to_a_dialog() {
        let mut questions = Questions::new(QuestionsConfig::default());
        questions.handle(asks('a', asker(10)), at(1));
        questions.handle(asks('b', asker(20)), at(1));
        for dialog in [asker(30), asker(31)] {
            assert_eq!(opened(&mut questions, opens(dialog)), None);
        }
        // So nobody says that they can be answered here.
        let both = [(id('a'), IN_ITS_TERMINAL), (id('b'), IN_ITS_TERMINAL)];
        assert_eq!(states(&questions), both);
    }

    #[test]
    fn a_question_can_be_answered_here_once_its_dialog_waits_and_not_before() {
        let (mut questions, _) = asked_and(vec![(1, ask('a'))]);
        assert_eq!(states(&questions), [(id('a'), IN_ITS_TERMINAL)]);
        let out = questions.handle(answer(1), at(1));
        let refused = AnswerError::InItsTerminal { id: id('a') };
        assert_eq!(replied(&out), &Replied::Answered(Err(refused)));
        assert_eq!(opened(&mut questions, opens(asker(11))), Some(id('a')));
        assert_eq!(states(&questions), [(id('a'), HERE)]);
    }

    #[test]
    fn a_hook_that_did_not_hear_which_question_it_has_is_told_again_and_no_other_hook_is() {
        let (mut questions, _) = asked_and(vec![]);
        for _ in 0..2 {
            assert_eq!(opened(&mut questions, opens(asker(11))), Some(id('a')));
        }
        assert_eq!(opened(&mut questions, opens(asker(12))), None);
        questions.handle(wait(), at(2));
        assert_eq!(opened(&mut questions, opens(asker(11))), Some(id('a')));
        questions.handle(ends('a', Some(1)), at(3));
        assert_eq!(opened(&mut questions, opens(asker(11))), None);
    }

    #[test]
    fn an_answer_of_mine_is_known_in_whichever_way_its_dialog_can_be_read() {
        let words = PartGiven {
            answers: BTreeSet::new(),
            words: Some(OwnWords::new("blue").unwrap()),
        };
        let mine = Input::Answer {
            instead_of: None,
            id: id('a'),
            given: vec![words.clone()],
        };
        let read = EndedWith::Given(vec![vec![number(2), words]]);
        let (_, out) = after(vec![
            (1, mine),
            (2, ends_with('a', asker(90), read.clone())),
        ]);
        assert_eq!(how(&out), Some(&How::Answered));
        // Of what I did not send, the likeliest counts.
        let (_, out) = after(vec![(1, answer(1)), (2, ends_with('a', asker(90), read))]);
        let given = Some(given(2));
        assert_eq!(how(&out), Some(&How::InItsTerminal { given }));
    }

    #[test]
    fn a_dialog_whose_question_was_lost_gets_that_of_no_other() {
        let something_else = Input::DialogOpened(Box::new(DialogOpened {
            asker: asker(11),
            asked: parts("Which size?"),
        }));
        let (mut questions, _) = asked_and(vec![]);
        assert_eq!(opened(&mut questions, something_else), None);
        assert_eq!(opened(&mut questions, opens(helper(11))), None);
        // Nor of one that was asked after it.
        assert_eq!(opened(&mut questions, opens(asker(9))), None);
        assert_eq!(opened(&mut questions, opens(asker(11))), Some(id('a')));
        // It asks the same as `a`, whose dialog waits.
        assert_eq!(opened(&mut questions, opens(asker(21))), None);
    }

    #[test]
    fn a_dialog_whose_question_is_over_by_now_does_not_get_the_one_before() {
        let both = vec![(1, asks('b', asker(20))), (2, ends('b', Some(1)))];
        let (mut questions, _) = asked_and(both);
        assert_eq!(opened(&mut questions, opens(asker(21))), None);
        assert_eq!(states(&questions), [(id('a'), IN_ITS_TERMINAL)]);
    }

    #[test]
    fn a_dialog_that_asks_again_after_a_restart_is_the_one_that_waits() {
        let (mut questions, _) = after(vec![(1, wait())]);
        assert_eq!(opened(&mut questions, opens(asker(21))), None);
    }

    #[test]
    fn a_question_whose_agent_went_on_or_is_gone_is_over_and_does_not_come_back() {
        for (asker, expected) in [
            (StillAsks::WentOn, How::NotKnown),
            (StillAsks::Interrupted, How::WentOn),
            (StillAsks::Gone, How::AskerGone),
        ] {
            for before in [vec![], vec![(1, answer(2))]] {
                let (mut questions, _) = after(before);
                let out = questions.handle(looked(asker), at(2));
                assert_eq!(how(&out), Some(&expected));
                questions.handle(ask('a'), at(3_000));
                assert_eq!(states(&questions), []);
                let out = questions.handle(wait(), at(3_000));
                assert_eq!(replied(&out), &Replied::Waited(Waited::Over));
            }
        }
    }

    #[test]
    fn what_a_dialog_ended_with_is_told_also_after_its_agent_went_on() {
        let (mut questions, _) = after(vec![(1, looked(StillAsks::WentOn))]);
        let out = questions.handle(ends('a', Some(1)), at(2));
        let expected = How::InItsTerminal {
            given: Some(given(1)),
        };
        assert_eq!(how(&out), Some(&expected));
        let told: Vec<_> = questions.just_over(at(3)).map(|it| &it.how).collect();
        assert_eq!(told, [&expected]);
        assert_eq!(questions.just_over(at(602)).count(), 0);
    }

    #[test]
    fn an_end_that_says_more_replaces_one_that_says_less_and_never_the_other_way_round() {
        let ends = |ended| ends_with('a', asker(90), ended);
        let with = |answer| ends(EndedWith::Given(vec![vec![number(answer)]]));
        let in_its_terminal = |given| How::InItsTerminal { given };
        // Each with how much it says.
        let looks = [
            (0, looked(StillAsks::WentOn), How::NotKnown),
            (0, looked(StillAsks::Gone), How::AskerGone),
            (1, looked(StillAsks::Interrupted), How::WentOn),
        ];
        let dialogs = [
            (1, ends(EndedWith::Nothing), How::WentOn),
            (2, ends(EndedWith::NotKnown), in_its_terminal(None)),
            (3, with(1), in_its_terminal(Some(given(1)))),
            (3, with(2), How::Answered),
        ];
        // It is looked at those alone that are open.
        for (says, first, expected) in looks.iter().chain(&dialogs) {
            for (says_later, later, replaces) in &dialogs {
                let (mut questions, out) = after(vec![(1, answer(2)), (2, first.clone())]);
                assert_eq!(how(&out), Some(expected));
                let out = questions.handle(later.clone(), at(3));
                let replaces = (says_later > says).then_some(replaces);
                assert_eq!(how(&out), replaces, "after {expected:?}");
            }
        }
    }

    #[test]
    fn a_question_ended_when_its_dialog_did_and_not_when_that_is_heard() {
        let ended_at = |second| {
            let Input::DialogEnded(mut ended) = ends('a', Some(1)) else {
                panic!("it ends");
            };
            ended.at = second;
            Input::DialogEnded(ended)
        };
        let before = at(0).at - TimeDelta::seconds(5);
        for (dialog, expected) in [(at(7).at, 7), (at(90_000).at, 40_000), (before, 0)] {
            for first in [None, Some(looked(StillAsks::WentOn))] {
                let first = first.map(|it| (40_000, it));
                let last = (40_000, ended_at(dialog));
                let (_, out) = after(first.into_iter().chain([last]).collect());
                let over = out.iter().find_map(|it| match it {
                    Output::Left(over) => Some(over.at),
                    _ => None,
                });
                assert_eq!(over, Some(at(expected).at));
            }
        }
    }

    #[test]
    fn an_answer_that_its_asker_was_told_may_have_been_taken_before_i_interrupted_its_agent() {
        let interrupted = || looked(StillAsks::Interrupted);
        let (_, out) = after(vec![(1, answer(2)), (3, interrupted())]);
        assert_eq!(how(&out), Some(&How::WentOn), "nobody was told");

        let told = vec![(1, answer(2)), (1, Input::Saved), (2, wait())];
        let (mut questions, out) = after(told);
        assert_eq!(replied(&out), &Replied::Waited(Waited::Answered(given(2))));
        let out = questions.handle(interrupted(), at(3));
        assert_eq!(how(&out), Some(&How::NotKnown));
    }

    #[test]
    fn what_i_sent_is_known_of_a_question_that_is_over_whatever_its_agent_went_on_with() {
        for (last, expected) in [
            (ends('a', Some(2)), How::Answered),
            (ends('a', None), How::WentOn),
            (looked(StillAsks::WentOn), How::NotKnown),
        ] {
            let (_, out) = after(vec![(1, answer(2)), (2, last)]);
            let over = out.iter().find_map(|it| match it {
                Output::Left(over) => Some(over),
                _ => None,
            });
            let over = over.unwrap();
            let sent = Sent {
                given: given(2),
                at: at(1).at,
            };
            assert_eq!((&over.sent, &over.how), (&Some(sent), &expected));
            assert_eq!(over.question.asked, Asked::Choice(parts("Which secret?")));
        }
    }

    #[test]
    fn what_is_not_known_of_the_asker_closes_nothing() {
        let (questions, _) = after(vec![
            (2, looked(StillAsks::NotKnown)),
            (3, looked(StillAsks::Asks)),
        ]);
        assert_eq!(states(&questions), [(id('a'), HERE)]);
    }

    #[test]
    fn a_hook_that_is_silent_leaves_its_question_open_in_its_terminal() {
        let (mut questions, _) = after(vec![(30, wait()), (74, Input::TimePassed)]);
        assert_eq!(states(&questions), [(id('a'), HERE)]);
        questions.handle(Input::TimePassed, at(75));
        assert_eq!(states(&questions), [(id('a'), IN_ITS_TERMINAL)]);
        let out = questions.handle(answer(1), at(76));
        let refused = AnswerError::InItsTerminal { id: id('a') };
        assert_eq!(replied(&out), &Replied::Answered(Err(refused)));

        // It comes back, and an answer would reach it.
        let out = questions.handle(wait(), at(90));
        assert_eq!(replied(&out), &Replied::Waited(Waited::Open));
        assert_eq!(states(&questions), [(id('a'), HERE)]);
    }

    #[test]
    fn a_machine_that_slept_silenced_nobody() {
        let (mut questions, _) = after(vec![(1, wait())]);
        let woke = Now {
            at: at(30_000).at,
            awake: at(10).awake,
        };
        questions.handle(Input::TimePassed, woke);
        assert_eq!(states(&questions), [(id('a'), HERE)]);
    }

    #[test]
    fn an_answer_that_nobody_took_is_kept_until_somebody_does() {
        let (mut questions, _) = after(vec![
            (1, answer(2)),
            (1, Input::Saved),
            (60, Input::TimePassed),
        ]);
        let kept = (Some(given(2)), AnsweredWhere::InItsTerminal);
        assert_eq!(states(&questions), [(id('a'), kept)], "and it is said");

        let out = questions.handle(wait(), at(62));
        assert_eq!(replied(&out), &Replied::Waited(Waited::Answered(given(2))));
        let taken = (Some(given(2)), AnsweredWhere::Here);
        assert_eq!(states(&questions), [(id('a'), taken)]);
    }

    #[test]
    fn an_answer_in_its_terminal_that_cannot_be_read_is_no_question_without_one() {
        let expected = How::InItsTerminal { given: None };
        // The question has no answer 3.
        for ended in [EndedWith::NotKnown, EndedWith::Given(vec![vec![number(3)]])] {
            for before in [
                vec![],
                vec![(1, answer(2))],
                vec![(1, looked(StillAsks::WentOn))],
            ] {
                let (mut questions, _) = after(before);
                let ended = ends_with('a', asker(90), ended.clone());
                let out = questions.handle(ended, at(3));
                assert_eq!(how(&out), Some(&expected));
            }
        }
    }

    fn saves(out: &[Output]) -> Option<&KeptQuestion> {
        out.iter().find_map(|it| match it {
            Output::Save(kept) => Some(&**kept),
            _ => None,
        })
    }

    fn question() -> Question {
        Question {
            id: id('a'),
            asker: asker(10),
            address: None,
            refs: Vec::new(),
            asked: Asked::Choice(parts("Which secret?")),
            facts: Facts::default(),
            code: None,
            asked_at: at(0).at,
        }
    }

    fn sent_at(answer: usize, second: u32) -> Sent {
        Sent {
            given: given(answer),
            at: at(second).at,
        }
    }

    fn sent(answer: usize) -> Sent {
        Sent {
            given: given(answer),
            at: at(1).at,
        }
    }

    #[test]
    fn a_question_is_saved_as_soon_as_it_is_asked_and_a_store_that_hangs_holds_up_nothing() {
        let mut questions = Questions::new(QuestionsConfig::default());
        let out = questions.handle(ask('a'), at(0));
        let kept = KeptQuestion::Open {
            question: question(),
            sent: None,
        };
        assert_eq!(saves(&out), Some(&kept));
        assert_eq!(replied(&out), &Replied::Asked(Ok(())));

        // It says nothing from here on.
        assert_eq!(opened(&mut questions, opens(asker(11))), Some(id('a')));
        let out = questions.handle(answer(2), at(1));
        assert!(matches!(replied(&out), Replied::Answered(Ok(_))));
        questions.handle(Input::KeepingWoke, at(2));
        let out = questions.handle(wait(), at(2));
        assert_eq!(replied(&out), &Replied::Waited(Waited::Answered(given(2))));
    }

    fn loads(questions: Vec<KeptQuestion>) -> Input {
        Input::Loaded(LoadedQuestions {
            questions,
            unreadable: Vec::new(),
            deleted: Vec::new(),
        })
    }

    #[test]
    fn one_that_nobody_answered_comes_back_after_a_restart_and_is_in_the_log_once_its_agent_is_gone()
     {
        let mut questions = Questions::new(QuestionsConfig::default());
        let kept = KeptQuestion::Open {
            question: question(),
            sent: None,
        };
        let out = questions.handle(loads(vec![kept]), at(3_600));
        assert!(out.contains(&Output::Look(vec![(id('a'), asker(10))])));
        let back = questions.open().map(|it| &it.question);
        assert_eq!(back.collect::<Vec<_>>(), [&question()], "with its age");
        assert_eq!(states(&questions), [(id('a'), IN_ITS_TERMINAL)]);

        // Its hook may ask it again, which changes nothing, and waits.
        let out = questions.handle(ask('a'), at(3_601));
        assert_eq!(
            (replied(&out), saves(&out)),
            (&Replied::Asked(Ok(())), None)
        );
        let out = questions.handle(wait(), at(3_601));
        assert_eq!(replied(&out), &Replied::Waited(Waited::Open));
        assert_eq!(states(&questions), [(id('a'), HERE)]);

        let out = questions.handle(looked(StillAsks::Gone), at(3_602));
        let over = Over {
            changes: Vec::new(),
            question: question(),
            sent: None,
            how: How::AskerGone,
            at: at(3_602).at,
        };
        assert_eq!(saves(&out), Some(&KeptQuestion::Over(over)));
    }

    #[test]
    fn an_answer_is_kept_before_its_agent_is_given_it() {
        let (mut questions, out) = after(vec![(1, answer(2))]);
        let kept = KeptQuestion::Open {
            question: question(),
            sent: Some(sent(2)),
        };
        assert_eq!(saves(&out), Some(&kept));
        assert!(questions.holds_back(&id('a')) && questions.is_saving());
        let out = questions.handle(wait(), at(1));
        assert_eq!(replied(&out), &Replied::Waited(Waited::Open));
        let known = (Some(given(2)), AnsweredWhere::Here);
        assert_eq!(states(&questions), [(id('a'), known)], "I see it at once");

        let out = questions.handle(Input::Saved, at(1));

        assert_eq!(out, [Output::LookAgain]);
        assert!(!questions.holds_back(&id('a')) && questions.unsaved() == 0);
        let out = questions.handle(wait(), at(2));
        assert_eq!(replied(&out), &Replied::Waited(Waited::Answered(given(2))));
    }

    #[test]
    fn an_answer_that_cannot_be_kept_reaches_its_agent_all_the_same_and_that_is_said() {
        let full = QuestionStoreError::Unavailable {
            reason: "the disk is full".to_owned(),
        };
        for no_save in [Input::SaveFailed(full), Input::KeepingWoke] {
            let (mut questions, out) = after(vec![(1, answer(2)), (3, no_save)]);
            let not_kept = questions.keeping().clone();
            assert!(matches!(not_kept, Keeping::NotKept { .. }));
            assert!(out.contains(&Output::Keeping(not_kept)));
            assert!(out.contains(&Output::LookAgain));
            let out = questions.handle(wait(), at(3));
            assert_eq!(replied(&out), &Replied::Waited(Waited::Answered(given(2))));
            assert_eq!(questions.unsaved(), 1, "and is still to be kept");
        }
    }

    #[test]
    fn every_question_that_is_over_is_kept_with_how_it_ended() {
        let in_its_terminal = How::InItsTerminal {
            given: Some(given(1)),
        };
        for (before, last, how) in [
            (Some(answer(2)), ends('a', Some(2)), How::Answered),
            (None, ends('a', Some(1)), in_its_terminal.clone()),
            (Some(answer(2)), ends('a', Some(1)), in_its_terminal),
            (None, ends('a', None), How::WentOn),
            (None, looked(StillAsks::Gone), How::AskerGone),
        ] {
            let sent = before.is_some().then(|| sent(2));
            let before = before.map(|it| vec![(1, it), (1, Input::Saved)]);
            let mut inputs = before.unwrap_or_default();
            inputs.push((5, last));
            let (_, out) = after(inputs);
            let over = Over {
                changes: Vec::new(),
                question: question(),
                sent,
                how,
                at: at(5).at,
            };
            assert_eq!(saves(&out), Some(&KeptQuestion::Over(over)));
        }
    }

    #[test]
    fn what_a_dialog_ended_with_is_kept_also_when_it_is_heard_late() {
        let (mut questions, out) = after(vec![(1, looked(StillAsks::WentOn))]);
        let how = |out: &[Output]| match saves(out) {
            Some(KeptQuestion::Over(over)) => over.how.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(how(&out), How::NotKnown);

        // It comes while the first save still runs.
        let out = questions.handle(ends('a', Some(1)), at(2));
        assert_eq!(saves(&out), None);
        let out = questions.handle(Input::Saved, at(2));

        let given = Some(given(1));
        assert_eq!(how(&out), How::InItsTerminal { given });
    }

    #[test]
    fn what_i_answered_in_its_terminal_is_kept_also_when_that_is_heard_after_a_restart() {
        let ended = |how| Over {
            changes: Vec::new(),
            question: question(),
            sent: None,
            how,
            at: at(5).at,
        };
        let mut questions = Questions::new(QuestionsConfig::default());
        let kept = vec![KeptQuestion::Over(ended(How::NotKnown))];
        questions.handle(loads(kept), at(10));

        let out = questions.handle(ends('a', Some(1)), at(11));

        let given = Some(given(1));
        let expected = KeptQuestion::Over(ended(How::InItsTerminal { given }));
        assert_eq!(saves(&out), Some(&expected), "at the moment that was known");
        questions.handle(Input::Saved, at(11));
        let out = questions.handle(ends_with('a', asker(90), EndedWith::NotKnown), at(12));
        assert_eq!(out, [Output::Reply(Replied::DialogEnded)]);
    }

    #[test]
    fn an_open_question_that_cannot_be_read_is_named_until_it_is_asked_again() {
        let mut questions = Questions::new(QuestionsConfig::default());
        let loaded = LoadedQuestions {
            questions: Vec::new(),
            unreadable: vec![id('a'), id('b')],
            deleted: Vec::new(),
        };
        questions.handle(Input::Loaded(loaded), at(0));
        assert_eq!(states(&questions), []);
        let named = |questions: &Questions| questions.unreadable().cloned().collect::<Vec<_>>();
        assert_eq!(named(&questions), [id('a'), id('b')]);

        questions.handle(ask('a'), at(1));

        assert_eq!(named(&questions), [id('b')]);
    }

    #[test]
    fn after_a_restart_the_hook_that_asks_again_is_given_what_i_answered() {
        let mut questions = Questions::new(QuestionsConfig::default());
        let kept = KeptQuestion::Open {
            question: question(),
            sent: Some(sent(2)),
        };
        let out = questions.handle(loads(vec![kept]), at(0));
        assert_eq!(saves(&out), None);
        assert!(out.contains(&Output::Look(vec![(id('a'), asker(10))])));
        assert!(out.iter().any(|it| matches!(it, Output::WakeIn(_))));
        let known = (Some(given(2)), AnsweredWhere::InItsTerminal);
        assert_eq!(states(&questions), [(id('a'), known)]);

        questions.handle(ask('a'), at(1));
        let out = questions.handle(wait(), at(1));
        assert_eq!(replied(&out), &Replied::Waited(Waited::Answered(given(2))));
        let known = (Some(given(2)), AnsweredWhere::Here);
        assert_eq!(states(&questions), [(id('a'), known)]);
    }

    fn pull_request(number: u64) -> Vec<QuestionRef> {
        vec![QuestionRef::PullRequest {
            repository: "github.com/acme/widgets".parse().unwrap(),
            number: ItemNumber::new(number).unwrap(),
        }]
    }

    fn refers(name: char, refs: Vec<QuestionRef>) -> Input {
        Input::RefersTo { id: id(name), refs }
    }

    #[test]
    fn a_question_is_there_at_once_and_what_it_refers_to_follows_and_stays() {
        let mut questions = Questions::new(QuestionsConfig::default());
        let find = Output::FindRefs {
            id: id('a'),
            address: None,
        };
        let refs = |questions: &Questions| questions.open().next().unwrap().question.refs.clone();
        assert!(questions.handle(ask('a'), at(0)).contains(&find));
        assert_eq!(refs(&questions), []);
        assert_eq!(questions.handle(refers('a', Vec::new()), at(0)), []);
        questions.handle(Input::Saved, at(0));

        let out = questions.handle(refers('a', pull_request(13)), at(0));

        let open = questions.open().next().unwrap().clone();
        assert_eq!(open.question.refs, pull_request(13));
        assert!(out.contains(&Output::Changed(Box::new(open))));
        let kept = saves(&out).map(|it| it.question().refs.clone());
        assert_eq!(kept, Some(pull_request(13)));
        // It is asked again, and is what it was.
        assert!(!questions.handle(ask('a'), at(1)).contains(&find));
        questions.handle(refers('a', pull_request(14)), at(1));
        assert_eq!(refs(&questions), pull_request(13));
        assert_eq!(questions.handle(refers('b', pull_request(13)), at(1)), []);
    }

    #[test]
    fn what_a_question_refers_to_is_kept_also_when_it_is_known_after_the_answer_or_the_end() {
        let ended = || looked(StillAsks::Gone);
        for (before, is_over) in [(vec![(1, answer(2))], false), (vec![(1, ended())], true)] {
            let (mut questions, _) = after(before);
            questions.handle(Input::Saved, at(1));

            let out = questions.handle(refers('a', pull_request(13)), at(1));

            let kept = saves(&out).expect("it is another one than what is kept");
            assert_eq!(kept.question().refs, pull_request(13));
            assert_eq!(matches!(kept, KeptQuestion::Over(_)), is_over);
            assert!(!questions.holds_back(&id('a')));
        }
    }

    #[test]
    fn an_answer_from_before_a_restart_may_be_at_work_so_no_other_takes_its_place_and_no_other_dialog_gets_it()
     {
        let mut questions = Questions::new(QuestionsConfig::default());
        let kept = KeptQuestion::Open {
            question: question(),
            sent: Some(sent(2)),
        };
        questions.handle(loads(vec![kept]), at(0));

        let out = questions.handle(answer(1), at(1));

        let refused = AnswerError::Answered {
            id: id('a'),
            given: given(2),
        };
        assert_eq!(replied(&out), &Replied::Answered(Err(refused)));
        assert_eq!(opened(&mut questions, opens(asker(21))), None);
    }

    #[test]
    fn a_question_that_ended_before_a_restart_does_not_come_back_nor_is_it_kept_as_another() {
        let mut questions = Questions::new(QuestionsConfig::default());
        let over = Over {
            changes: Vec::new(),
            question: question(),
            sent: Some(sent(2)),
            how: How::Answered,
            at: at(5).at,
        };
        let kept = vec![KeptQuestion::Over(over.clone())];
        questions.handle(loads(kept), at(10));
        assert_eq!(questions.just_over(at(10)).collect::<Vec<_>>(), [&over]);

        let out = questions.handle(ask('a'), at(11));
        assert_eq!(out, [Output::Reply(Replied::Asked(Ok(())))]);
        let out = questions.handle(wait(), at(11));
        assert_eq!(replied(&out), &Replied::Waited(Waited::Over));
        assert_eq!((states(&questions), questions.unsaved()), (vec![], 0));
    }

    #[test]
    fn one_that_is_over_is_not_forgotten_until_it_is_kept() {
        let mut questions = Questions::new(QuestionsConfig {
            over_known: 1,
            ..QuestionsConfig::default()
        });
        let ended = |questions: &mut Questions, name| {
            questions.handle(ask(name), at(0));
            let gone = vec![(id(name), StillAsks::Gone)];
            let gone = Input::Looked {
                askers: gone,
                in_terminals: None,
            };
            questions.handle(gone, at(0))
        };
        ended(&mut questions, 'a');
        ended(&mut questions, 'b');
        // The store still saves that `a` was asked.
        assert_eq!(questions.just_over(at(1)).count(), 2);
        let mut saved = Vec::new();
        for _ in 0..3 {
            let out = questions.handle(Input::Saved, at(1));
            saved.extend(saves(&out).map(|it| it.question().id.clone()));
        }
        assert_eq!(saved, [id('a'), id('b')]);

        ended(&mut questions, 'c');

        let known: Vec<_> = questions.just_over(at(1)).collect();
        assert!(matches!(known[..], [over] if over.question.id == id('c')));
    }

    fn stands(helper: Option<&str>, on: StandsStillOn, since: DateTime<Utc>) -> InTerminal {
        InTerminal {
            session: api(),
            address: None,
            helper: helper.map(str::to_owned),
            on,
            wants: None,
            since,
        }
    }

    fn sees(all: &[InTerminal]) -> Input {
        Input::Looked {
            askers: Vec::new(),
            in_terminals: Some(SeenInTerminals {
                all: all.to_vec(),
                not_read: BTreeSet::new(),
                mail_not_known: BTreeSet::new(),
            }),
        }
    }

    const NOTHING_SEEN: Input = Input::Looked {
        askers: Vec::new(),
        in_terminals: None,
    };

    #[test]
    fn who_stands_still_without_a_question_on_the_list_is_on_it() {
        let since = at(0).at;
        let question = stands(None, StandsStillOn::Question, since);
        let permission = stands(None, StandsStillOn::Permission, since);
        let of_helper = stands(Some("a7"), StandsStillOn::Question, since);
        let all = [question.clone(), permission.clone(), of_helper.clone()];

        let (mut questions, _) = after(vec![(2, sees(&all))]);
        assert_eq!(questions.stand_still().all, [], "its question may come yet");
        // That of the agent itself is on the list as `a`.
        questions.handle(Input::TimePassed, at(3));
        let without = [permission.clone(), of_helper.clone()];
        assert_eq!(questions.stand_still().all, without);
        assert_eq!(questions.stand_still().terminals, Terminals::Known);
        questions.handle(NOTHING_SEEN, at(4));
        assert_eq!(
            questions.stand_still().all,
            without,
            "not known is not gone"
        );
        assert_eq!(questions.stand_still().terminals, Terminals::NotKnown);
        questions.handle(looked(StillAsks::WentOn), at(5));
        assert_eq!(questions.stand_still().all, all);
        questions.handle(sees(&[]), at(6));
        assert_eq!(questions.stand_still().all, []);
    }

    #[test]
    fn an_agent_whose_question_is_open_has_no_second_row_for_its_mail() {
        let mail = [stands(None, StandsStillOn::Mail, at(0).at)];

        let (mut questions, _) = after(vec![(4, sees(&mail))]);
        assert_eq!(questions.stand_still().all, []);

        questions.handle(looked(StillAsks::WentOn), at(5));
        assert_eq!(questions.stand_still().all, mail);
    }

    #[test]
    fn who_wants_to_run_another_command_since_the_same_moment_is_said_again_and_waits_no_longer_for_it()
     {
        let wants = |command| InTerminal {
            wants: WantsToRun::new(command),
            ..stands(None, StandsStillOn::Permission, at(0).at)
        };
        let mut questions = Questions::new(QuestionsConfig::default());
        questions.handle(sees(&[wants("cargo test")]), at(3));
        let told = questions.handle(sees(&[wants("git \u{202e}push\u{1b}[31m")]), at(4));

        let expected = [wants("git push[31m")];
        assert_eq!(questions.stand_still().all, expected);
        let is_said = |it: &Output| matches!(it, Output::StandStill(it) if it.all == expected);
        assert!(told.iter().any(is_said));
        assert_eq!(WantsToRun::new(" \u{200b}\n"), None);
    }

    #[test]
    fn who_stands_still_is_on_the_list_also_after_the_clock_was_set_back() {
        let permission = [stands(None, StandsStillOn::Permission, at(3_600).at)];
        let mut questions = Questions::new(QuestionsConfig::default());
        for second in [0, 3] {
            assert_eq!(questions.stand_still().all, []);
            questions.handle(sees(&permission), at(second));
        }
        assert_eq!(questions.stand_still().all, permission);
    }

    #[test]
    fn who_stood_still_in_a_session_that_cannot_be_read_stays_on_the_list() {
        let permission = [stands(None, StandsStillOn::Permission, at(0).at)];
        let mut questions = Questions::new(QuestionsConfig::default());
        questions.handle(sees(&permission), at(9));
        let not_read = Input::Looked {
            askers: Vec::new(),
            in_terminals: Some(SeenInTerminals {
                all: Vec::new(),
                not_read: [api()].into(),
                mail_not_known: BTreeSet::new(),
            }),
        };
        questions.handle(not_read, at(10));
        assert_eq!(questions.stand_still().all, permission);
        assert_eq!(questions.stand_still().terminals, Terminals::NotKnown);
    }

    #[test]
    fn who_could_not_be_woken_stays_on_the_list_while_the_mail_does_not_say() {
        let mail = stands(None, StandsStillOn::Mail, at(0).at);
        let permission = stands(Some("a7"), StandsStillOn::Permission, at(0).at);
        let went_on = InTerminal {
            session: "0c7e55aa".into(),
            ..mail.clone()
        };
        let mut questions = Questions::new(QuestionsConfig::default());
        questions.handle(sees(&[mail.clone(), permission, went_on]), at(9));
        let not_said = Input::Looked {
            askers: Vec::new(),
            in_terminals: Some(SeenInTerminals {
                mail_not_known: [mail.session.clone()].into(),
                ..SeenInTerminals::default()
            }),
        };

        questions.handle(not_said, at(10));
        assert_eq!(questions.stand_still().all, [mail], "the others are over");
        assert_eq!(questions.stand_still().terminals, Terminals::NotKnown);

        questions.handle(sees(&[]), at(12));
        assert_eq!(questions.stand_still().all, []);
        assert_eq!(questions.stand_still().terminals, Terminals::Known);
    }

    #[test]
    fn what_was_not_taken_is_on_the_list_as_who_stands_still_until_its_agent_went_on() {
        let config = QuestionsConfig {
            open_in_a_session: 1,
            ..QuestionsConfig::default()
        };
        let asks_there = [stands(None, StandsStillOn::Question, at(0).at)];
        let too_many = ask('b');
        // One that is no question at all, as with nine parts.
        let not_valid = Input::NotTaken {
            id: id('b'),
            asker: asker(10),
        };
        for not_taken in [too_many, not_valid] {
            let mut questions = Questions::new(config);
            questions.handle(ask('a'), at(0));
            questions.handle(sees(&asks_there), at(4));
            assert_eq!(questions.stand_still().all, []);
            let out = questions.handle(not_taken, at(5));
            let both = vec![(id('a'), asker(10)), (id('b'), asker(10))];
            assert!(out.contains(&Output::Look(both)));
            assert_eq!(questions.stand_still().all, asks_there);

            let went_on = Input::Looked {
                askers: vec![(id('b'), StillAsks::WentOn)],
                in_terminals: None,
            };
            questions.handle(went_on, at(6));
            assert_eq!(questions.stand_still().all, []);
        }
    }

    #[test]
    fn one_that_is_asked_again_after_a_restart_has_its_age_and_its_place() {
        let mut questions = Questions::new(QuestionsConfig::default());
        let asked = |name, second: u32| {
            let Input::Ask(mut ask) = ask(name) else {
                panic!("it asks")
            };
            ask.asked_at = at(second).at;
            Input::Ask(ask)
        };
        questions.handle(asked('b', 7_000), at(7_200));
        questions.handle(asked('a', 0), at(7_201));
        // The clock was set back.
        questions.handle(asked('c', 9_000), at(7_202));
        let open = questions.open().map(|it| &it.question);
        let open: Vec<_> = open.map(|it| (it.id.clone(), it.asked_at)).collect();
        let expected = [('a', 0), ('b', 7_000), ('c', 7_202)];
        assert_eq!(
            open,
            expected.map(|(name, second)| (id(name), at(second).at))
        );
    }

    #[test]
    fn it_wakes_while_something_is_open_or_somebody_looks_and_once_at_a_time() {
        let wakes = |out: &[Output]| {
            let wakes = out.iter().filter(|it| matches!(it, Output::WakeIn(_)));
            wakes.count()
        };
        let mut questions = Questions::new(QuestionsConfig::default());
        assert_eq!(wakes(&questions.handle(Input::TimePassed, at(0))), 0);
        assert_eq!(wakes(&questions.handle(ask('a'), at(0))), 1);
        assert_eq!(wakes(&questions.handle(wait(), at(1))), 0);
        let out = questions.handle(Input::TimePassed, at(2));
        assert_eq!(wakes(&out), 1);
        assert!(out.contains(&Output::Look(vec![(id('a'), asker(10))])));

        questions.handle(looked(StillAsks::Gone), at(3));
        let watched = |watched| Input::Watched(watched);
        questions.handle(watched(Watched::BySomebody), at(3));
        assert_eq!(wakes(&questions.handle(Input::TimePassed, at(4))), 1);
        questions.handle(watched(Watched::ByNobody), at(5));
        assert_eq!(wakes(&questions.handle(Input::TimePassed, at(6))), 0);
    }

    /// After how many seconds it wants to be told that time passed.
    fn wakes_in(out: &[Output]) -> Option<u64> {
        out.iter().find_map(|it| match it {
            Output::WakeIn(pause) => Some(pause.as_secs()),
            _ => None,
        })
    }

    fn looks(out: &[Output]) -> bool {
        out.iter().any(|it| matches!(it, Output::Look(_)))
    }

    #[test]
    fn an_agent_that_begins_to_wait_is_looked_at_at_once_and_named_after_three_seconds() {
        let mut questions = Questions::new(QuestionsConfig::default());
        questions.handle(sees(&[]), at(0));
        let out = questions.handle(Input::Watched(Watched::BySomebody), at(0));
        assert_eq!((looks(&out), wakes_in(&out)), (true, Some(30)));
        let permission = stands(None, StandsStillOn::Permission, at(10).at);

        assert!(looks(&questions.handle(Input::AgentsChanged, at(10))));
        let out = questions.handle(sees(std::slice::from_ref(&permission)), at(10));
        assert_eq!(wakes_in(&out), Some(3));
        assert_eq!(questions.stand_still().all, []);

        let out = questions.handle(Input::TimePassed, at(13));
        assert_eq!(questions.stand_still().all, [permission]);
        assert_eq!((looks(&out), wakes_in(&out)), (false, Some(27)));
        // The one that was asked for first comes as well.
        let out = questions.handle(Input::TimePassed, at(30));
        assert_eq!((looks(&out), wakes_in(&out)), (false, None));
        let out = questions.handle(Input::TimePassed, at(40));
        assert_eq!((looks(&out), wakes_in(&out)), (true, Some(30)));
    }

    #[test]
    fn a_question_that_opens_is_looked_at_more_often_and_its_hook_is_silent_in_time() {
        let config = QuestionsConfig {
            silent_for: Duration::from_secs(45),
            look_while_open: Duration::from_secs(60),
            look_every: Duration::from_secs(90),
            ..QuestionsConfig::default()
        };
        let mut questions = Questions::new(config);
        questions.handle(sees(&[]), at(0));
        let out = questions.handle(Input::Watched(Watched::BySomebody), at(0));
        assert_eq!(wakes_in(&out), Some(90));

        let out = questions.handle(ask('a'), at(5));
        assert_eq!(wakes_in(&out), Some(55));
        let out = questions.handle(opens(asker(11)), at(5));
        assert_eq!(wakes_in(&out), Some(45));

        let out = questions.handle(Input::TimePassed, at(50));
        assert_eq!(states(&questions), [(id('a'), IN_ITS_TERMINAL)]);
        assert_eq!((looks(&out), wakes_in(&out)), (false, Some(10)));
    }

    #[test]
    fn while_it_is_not_known_of_every_agent_whether_it_waits_the_next_look_comes_soon() {
        let mut questions = Questions::new(QuestionsConfig::default());
        questions.handle(Input::Watched(Watched::BySomebody), at(0));
        questions.handle(NOTHING_SEEN, at(0));

        let out = questions.handle(Input::TimePassed, at(2));
        assert_eq!((looks(&out), wakes_in(&out)), (true, Some(4)));
        questions.handle(sees(&[]), at(2));

        let out = questions.handle(Input::TimePassed, at(6));
        assert_eq!((looks(&out), wakes_in(&out)), (false, Some(26)));
    }

    #[test]
    fn what_stays_not_known_is_looked_at_less_and_less_often_until_it_is_known() {
        let mut questions = Questions::new(QuestionsConfig::default());
        questions.handle(Input::Watched(Watched::BySomebody), at(0));
        let mut now = 0;
        let mut pause_after = |saw| {
            questions.handle(saw, at(now));
            let mut later = 1..=60;
            let pause = later.find(|it| looks(&questions.handle(Input::TimePassed, at(now + it))));
            let pause = pause.unwrap();
            now += pause;
            pause
        };

        let pauses = [(); 6].map(|()| pause_after(NOTHING_SEEN));
        assert_eq!(pauses, [2, 4, 8, 16, 30, 30]);
        assert_eq!(pause_after(sees(&[])), 30);
        assert_eq!(pause_after(NOTHING_SEEN), 2, "it begins anew");
    }

    #[test]
    fn what_agents_report_and_who_opens_the_list_does_not_make_the_next_look_come_later() {
        let mut questions = Questions::new(QuestionsConfig::default());
        let soon = Duration::from_secs(2);
        questions.handle(Input::Watched(Watched::BySomebody), at(0));
        questions.handle(NOTHING_SEEN, at(0));
        for _ in 0..5 {
            assert!(looks(&questions.handle(Input::AgentsChanged, at(1))));
            questions.handle(NOTHING_SEEN, at(1));
        }
        assert_eq!(questions.next_look(), at(1).awake + soon);

        for due in [3, 7, 15] {
            assert!(looks(&questions.handle(Input::TimePassed, at(due))));
            questions.handle(NOTHING_SEEN, at(due));
        }
        questions.handle(Input::Watched(Watched::BySomebody), at(16));
        questions.handle(NOTHING_SEEN, at(16));
        assert_eq!(questions.next_look(), at(16).awake + soon);
    }

    #[test]
    fn what_agents_do_is_not_looked_at_while_nobody_needs_it() {
        let mut questions = Questions::new(QuestionsConfig::default());

        assert_eq!(questions.handle(Input::AgentsChanged, at(10)), []);
    }

    #[test]
    fn a_session_has_no_more_than_so_many_open() {
        let config = QuestionsConfig {
            open_in_a_session: 1,
            ..QuestionsConfig::default()
        };
        let mut questions = Questions::new(config);
        questions.handle(ask('a'), at(0));
        let out = questions.handle(ask('b'), at(0));
        let refused = Err(AskError::TooMany { most: 1 });
        assert_eq!(replied(&out), &Replied::Asked(refused));
    }

    #[test]
    fn no_debug_and_no_event_says_a_text() {
        let words = Input::Answer {
            instead_of: None,
            id: id('a'),
            given: vec![PartGiven {
                answers: [].into(),
                words: Some(OwnWords::new("My secret").unwrap()),
            }],
        };
        let said = format!("{words:?}");
        let (questions, out) = after(vec![(1, words)]);
        for said in [said, format!("{questions:?}"), format!("{out:?}")] {
            for text in ["secret", "blue"] {
                assert!(!said.contains(text), "{said}");
            }
        }
    }
}
