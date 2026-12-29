use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{QuestionId, SessionAddress, SessionId};

use crate::asked::{AnsweredWhere, Asked, Parts};
use crate::asker::{Asker, DialogId, InTerminal, SeenInTerminals, StandsStillOn, StillAsks};
use crate::given::{Given, NotGivenError, PartGiven};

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
    pub asked: Asked,
    /// The dialog that asks it. While it is not known, the end of no dialog ends the question.
    pub dialog: Option<DialogId>,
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
    /// Its agent says that its dialog ended with this, or with an answer that is not known. That is what an agent says,
    /// and proves no decision of mine.
    InItsTerminal { given: Option<Given> },
    /// Its agent went on, as after `Esc`, and no answer of mine to it is known.
    WentOn,
    /// Its agent runs no more.
    AskerGone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestionsConfig {
    /// How long whoever asked may say nothing, until an answer from here would reach nobody. They ask for it several times
    /// in it.
    pub silent_for: Duration,
    /// How often it is looked what those who ask do.
    pub look_every: Duration,
    /// How long an agent stands still before it is said that it does: its question may be about to come.
    pub stands_still_for: Duration,
    /// For how long somebody who was away is told how a question ended.
    pub told_for: TimeDelta,
    /// How many of those that ended are known, so that one that is asked again late does not come back.
    pub over_known: usize,
    /// How many questions one session may have open. One more stays in its terminal.
    pub open_in_a_session: usize,
    /// How many dialogs that began are known, each until its question comes.
    pub dialogs_known: usize,
}

impl Default for QuestionsConfig {
    fn default() -> Self {
        Self {
            silent_for: Duration::from_secs(45),
            look_every: Duration::from_secs(2),
            stands_still_for: Duration::from_secs(3),
            told_for: TimeDelta::minutes(10),
            over_known: 1_000,
            open_in_a_session: 20,
            dialogs_known: 1_000,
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
    /// The dialog that asks it, when whoever asks was told it before.
    pub dialog: Option<DialogId>,
    /// When it asked first, which is before now when the daemon started since then.
    pub asked_at: DateTime<Utc>,
    pub answered: AnsweredWhere,
}

/// That an agent is about to ask me something in a dialog. An agent CLI names its ID here and at its end, and not where
/// the question itself comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogBegan {
    /// With the moment of the beginning, which is before that of the question.
    pub asker: Asker,
    pub dialog: DialogId,
    pub asked: Parts,
}

/// What the dialog of an agent ended with, as that agent says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogEnded {
    pub asker: Asker,
    pub dialog: DialogId,
    pub ended: EndedWith,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndedWith {
    /// One that does not fit the question was given all the same, and is not known.
    Given(Vec<PartGiven>),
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
    Ask(Box<Ask>),
    /// `asker` asked something that is no question here, so it asks in its terminal alone.
    NotTaken {
        id: QuestionId,
        asker: Asker,
    },
    /// `session` waits for the answer to a question of its own.
    Wait {
        session: SessionId,
        id: QuestionId,
    },
    DialogBegan(Box<DialogBegan>),
    DialogEnded(Box<DialogEnded>),
    /// I answer.
    Answer {
        id: QuestionId,
        given: Vec<PartGiven>,
    },
    /// What came of [`Output::Look`].
    Looked {
        askers: Vec<(QuestionId, StillAsks)>,
        /// `None` when that is not known: those that were known stay.
        in_terminals: Option<SeenInTerminals>,
    },
    Watched(Watched),
    /// What [`Output::WakeIn`] asked for.
    TimePassed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// This question is another one now, or a new one.
    Changed(Box<OpenQuestion>),
    /// This one ended, or how it did is known better now.
    Left(Box<Over>),
    /// This is who stands still now.
    StandStill(StandStill),
    Happened(QuestionsEvent),
    /// Ask whether each of these still asks, and who stands still.
    Look(Vec<(QuestionId, Asker)>),
    /// Say that time passed after so long.
    WakeIn(Duration),
    Reply(Replied),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Replied {
    /// With the dialog that asks it, as far as that is known.
    Asked(Result<Option<DialogId>, AskError>),
    Waited(Waited),
    DialogBegan,
    DialogEnded,
    Answered(Result<Box<OpenQuestion>, AnswerError>),
}

/// What somebody who waits for an answer is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Waited {
    Answered(Given),
    /// It ended without an answer from here.
    Over,
    Open,
    /// There is no such question of theirs, so they ask it again.
    NotKnown,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AskError {
    /// Whose it is and what it says is not told.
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
    /// The first that was heard of comes first.
    dialogs: VecDeque<Dialog>,
    over: OverOnes,
    /// All that stand still, whether a question of theirs is on the list or not.
    in_terminals: Vec<Seen>,
    /// What was said last.
    shown: StandStill,
    terminals: Terminals,
    watched: Watched,
    wakes: Wakes,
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
    hand_over: HandOver,
    /// When whoever asked was heard last, by [`Now::awake`].
    heard: Duration,
}

/// Whether whoever asked was given what I answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HandOver {
    NotYet,
    Done,
}

/// A dialog that began.
#[derive(Debug, Clone)]
struct Dialog {
    began: DialogBegan,
    waits: WaitsFor,
}

/// It is kept once it waits for nothing, so that the next question is not taken for that of an earlier dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WaitsFor {
    ItsQuestion,
    Nothing,
}

#[derive(Debug, Clone, Default)]
struct OverOnes {
    by_id: BTreeMap<QuestionId, Over>,
    /// The first to be let go comes first.
    order: VecDeque<QuestionId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wakes {
    Later,
    Not,
}

impl Questions {
    pub fn new(config: QuestionsConfig) -> Self {
        Self {
            config,
            held: Vec::new(),
            dialogs: VecDeque::new(),
            over: OverOnes::default(),
            not_taken: Vec::new(),
            in_terminals: Vec::new(),
            shown: StandStill {
                all: Vec::new(),
                terminals: Terminals::NotKnown,
            },
            terminals: Terminals::NotKnown,
            watched: Watched::ByNobody,
            wakes: Wakes::Not,
        }
    }

    /// Every question that is not over.
    pub fn open(&self) -> impl Iterator<Item = &OpenQuestion> {
        self.held.iter().map(|it| &it.open)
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

    /// What to ask of the [`Askers`](crate::Askers) now, for a list that is as they are.
    pub fn to_look_at(&self) -> Vec<(QuestionId, Asker)> {
        let all = self.open().map(|it| &it.question);
        let all = all.map(|it| (it.id.clone(), it.asker.clone()));
        all.chain(self.not_taken.iter().cloned()).collect()
    }

    pub fn handle(&mut self, input: Input, now: Now) -> Vec<Output> {
        let mut out = Vec::new();
        match input {
            Input::Ask(ask) => {
                let asked = self.ask(*ask, now, &mut out);
                out.push(Output::Reply(Replied::Asked(asked)));
            }
            Input::NotTaken { id, asker } => self.not_taken(id, asker, &mut out),
            Input::Wait { session, id } => {
                let waited = self.wait(&session, &id, now, &mut out);
                out.push(Output::Reply(Replied::Waited(waited)));
            }
            Input::DialogBegan(began) => {
                self.dialog_began(*began);
                out.push(Output::Reply(Replied::DialogBegan));
            }
            Input::DialogEnded(ended) => {
                self.dialog_ended(*ended, now, &mut out);
                out.push(Output::Reply(Replied::DialogEnded));
            }
            Input::Answer { id, given } => {
                let answered = self.answer(id, given, now, &mut out);
                out.push(Output::Reply(Replied::Answered(answered)));
            }
            Input::Looked {
                askers,
                in_terminals,
            } => {
                for (id, asker) in askers {
                    self.looked(&id, asker, now, &mut out);
                }
                self.seen(in_terminals, now);
            }
            Input::Watched(watched) => {
                self.watched = watched;
                if watched == Watched::BySomebody {
                    out.push(Output::Look(self.to_look_at()));
                }
            }
            Input::TimePassed => {
                self.wakes = Wakes::Not;
                self.pass(now, &mut out);
            }
        }
        self.show_in_terminals(now, &mut out);
        if self.is_at_work() && self.wakes == Wakes::Not {
            self.wakes = Wakes::Later;
            out.push(Output::WakeIn(self.config.look_every));
        }
        out
    }

    fn is_at_work(&self) -> bool {
        !self.held.is_empty() || !self.not_taken.is_empty() || self.watched == Watched::BySomebody
    }

    fn not_taken(&mut self, id: QuestionId, asker: Asker, out: &mut Vec<Output>) {
        self.not_taken.retain(|(it, _)| *it != id);
        let is_of_it = |it: &(QuestionId, Asker)| it.1.session == asker.session;
        if self.not_taken.iter().filter(|it| is_of_it(it)).count() >= self.config.open_in_a_session
            && let Some(first) = self.not_taken.iter().position(is_of_it)
        {
            self.not_taken.remove(first);
        }
        self.not_taken.push((id, asker));
        out.push(Output::Look(self.to_look_at()));
    }

    /// Takes who stands still, and keeps those of whom that is not known.
    fn seen(&mut self, seen: Option<SeenInTerminals>, now: Now) {
        let Some(SeenInTerminals { all, not_read }) = seen else {
            self.terminals = Terminals::NotKnown;
            return;
        };
        self.terminals = match not_read.is_empty() {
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
        let kept = before
            .iter()
            .filter(|it| not_read.contains(&it.who.session));
        self.in_terminals = kept.cloned().chain(read).collect();
    }

    fn ask(
        &mut self,
        ask: Ask,
        now: Now,
        out: &mut Vec<Output>,
    ) -> Result<Option<DialogId>, AskError> {
        let Ask {
            id,
            asker,
            address,
            asked,
            dialog,
            asked_at,
            answered,
        } = ask;
        let is_the_same = |known: &Question| known.asker == asker && known.asked == asked;
        if let Some(held) = self.held.iter_mut().find(|it| it.open.question.id == id) {
            if !is_the_same(&held.open.question) {
                return Err(AskError::Another { id });
            }
            held.hear(now, out);
            return Ok(held.open.question.dialog.clone());
        }
        if let Some(over) = self.over.by_id.get(&id) {
            // Whoever asks again is told that it is over once they wait for its answer.
            return match is_the_same(&over.question) {
                true => Ok(over.question.dialog.clone()),
                false => Err(AskError::Another { id }),
            };
        }
        let dialog = dialog.or_else(|| self.take_dialog(&asker, &asked));
        let most = self.config.open_in_a_session;
        let of_it = self
            .open()
            .filter(|it| it.question.asker.session == asker.session);
        if of_it.count() >= most {
            self.not_taken(id, asker, out);
            return Err(AskError::TooMany { most });
        }
        let question = Question {
            id: id.clone(),
            asker: asker.clone(),
            address,
            asked,
            dialog: dialog.clone(),
            // A clock that was set back since then makes none that is still to come.
            asked_at: asked_at.min(now.at),
        };
        let open = OpenQuestion {
            question,
            sent: None,
            answered,
        };
        out.push(Output::Changed(Box::new(open.clone())));
        out.push(Output::Happened(QuestionsEvent::QuestionAsked {
            id: id.clone(),
            session: asker.session.clone(),
        }));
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
                hand_over: HandOver::NotYet,
                heard: now.awake,
            },
        );
        Ok(dialog)
    }

    /// The dialog that asks what `asker` asks: the last one that began before it, for the same speaker, and only when
    /// that one still waits for its question and asks the same. Any other is left, since a question without a dialog stays
    /// open, and one with a wrong dialog would end with that.
    fn take_dialog(&mut self, asker: &Asker, asked: &Asked) -> Option<DialogId> {
        let before = self
            .dialogs
            .iter_mut()
            .filter(|it| it.began.asker.speaks_as(asker) && it.began.asker.order < asker.order);
        let last = before.max_by_key(|it| it.began.asker.order)?;
        let Asked::Choice(asked) = asked;
        if last.waits == WaitsFor::Nothing || last.began.asked != *asked {
            return None;
        }
        last.waits = WaitsFor::Nothing;
        Some(last.began.dialog.clone())
    }

    /// Its question comes after it, and may have been heard first.
    fn dialog_began(&mut self, began: DialogBegan) {
        let mut known = self.dialogs.iter();
        if known.any(|it| it.began.dialog == began.dialog) {
            return;
        }
        let DialogBegan {
            asker,
            dialog,
            asked,
        } = &began;
        let comes_after = |it: &Asker| it.speaks_as(asker) && it.order > asker.order;
        let after = self.held.iter_mut().map(|it| &mut it.open.question);
        let after = after.filter(|it| comes_after(&it.asker));
        let next = after.min_by_key(|it| it.asker.order).filter(|question| {
            let mut dialogs = self.dialogs.iter().map(|it| &it.began.asker);
            let is_of_another =
                dialogs.any(|it| comes_after(it) && it.order < question.asker.order);
            question.dialog.is_none()
                && question.asked == Asked::Choice(asked.clone())
                && !is_of_another
        });
        let waits = match next {
            Some(question) => {
                question.dialog = Some(dialog.clone());
                WaitsFor::Nothing
            }
            None => WaitsFor::ItsQuestion,
        };
        self.dialogs.push_back(Dialog { began, waits });
        if self.dialogs.len() > self.config.dialogs_known {
            self.dialogs.pop_front();
        }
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
            held.hear(now, out);
            let Some(sent) = &held.open.sent else {
                return Waited::Open;
            };
            held.hand_over = HandOver::Done;
            return Waited::Answered(sent.given.clone());
        }
        match self.over.by_id.get(id) {
            Some(over) if is_it(&over.question) => Waited::Over,
            _ => Waited::NotKnown,
        }
    }

    /// It ends the question of that dialog, and never another one, whatever that asks. When there is none, a question may
    /// be open whose dialog is not known: it stays until its agent went on.
    fn dialog_ended(&mut self, ended: DialogEnded, now: Now, out: &mut Vec<Output>) {
        let DialogEnded {
            asker,
            dialog,
            ended,
        } = ended;
        let mut began = self.dialogs.iter_mut();
        if let Some(began) = began.find(|it| it.began.dialog == dialog) {
            began.waits = WaitsFor::Nothing;
        }
        let is_it = |it: &Question| {
            it.dialog.as_ref() == Some(&dialog) && it.asker.is_of_the_agent_of(&asker)
        };
        let mut open = self.held.iter().map(|it| &it.open);
        if let Some(open) = open.find(|it| is_it(&it.question)) {
            let how = how_it_ended(&open.question, open.sent.as_ref(), ended);
            let id = open.question.id.clone();
            self.end(&id, how, now, out);
            return;
        }
        // That its agent went on was heard first, and this says with what.
        let mut over = self.over.by_id.values_mut();
        let went_on = over.find(|it| it.how == How::WentOn && is_it(&it.question));
        if let Some(over) = went_on.filter(|_| ended != EndedWith::Nothing) {
            over.how = how_it_ended(&over.question, over.sent.as_ref(), ended);
            out.push(Output::Left(Box::new(over.clone())));
        }
    }

    fn answer(
        &mut self,
        id: QuestionId,
        given: Vec<PartGiven>,
        now: Now,
        out: &mut Vec<Output>,
    ) -> Result<Box<OpenQuestion>, AnswerError> {
        let Some(held) = self.held.iter_mut().find(|it| it.open.question.id == id) else {
            return Err(match self.over.by_id.get(&id) {
                Some(over) => AnswerError::Over {
                    how: over.how.clone(),
                    id,
                },
                None => AnswerError::NoSuchQuestion { id },
            });
        };
        let open = &mut held.open;
        match (&open.sent, held.hand_over, open.answered) {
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
        let Asked::Choice(parts) = &open.question.asked;
        let given = match Given::to(parts, given) {
            Ok(given) => given,
            Err(error) => return Err(AnswerError::NotGiven { id, error }),
        };
        open.sent = Some(Sent { given, at: now.at });
        out.push(Output::Changed(Box::new(open.clone())));
        out.push(Output::Happened(QuestionsEvent::QuestionAnswered {
            id,
            session: open.question.asker.session.clone(),
        }));
        Ok(Box::new(open.clone()))
    }

    fn looked(&mut self, id: &QuestionId, asker: StillAsks, now: Now, out: &mut Vec<Output>) {
        let how = match asker {
            StillAsks::Asks | StillAsks::NotKnown => return,
            // What an answer from here came to is not known either: the agent may have taken another one.
            StillAsks::WentOn => How::WentOn,
            StillAsks::Gone => How::AskerGone,
        };
        self.not_taken.retain(|(it, _)| it != id);
        self.end(id, how, now, out);
    }

    /// A hook that says nothing any more ends no question. It may be asleep or cut off, and its dialog still stands.
    fn pass(&mut self, now: Now, out: &mut Vec<Output>) {
        for held in &mut self.held {
            if now.awake.saturating_sub(held.heard) >= self.config.silent_for {
                held.open_in_its_terminal(out);
            }
        }
        out.push(Output::Look(self.to_look_at()));
    }

    fn end(&mut self, id: &QuestionId, how: How, now: Now, out: &mut Vec<Output>) {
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
            at: now.at,
        };
        out.push(Output::Left(Box::new(over.clone())));
        self.over.keep(over, self.config.over_known);
    }

    /// Says who stands still when that is not what was said last. One of which a question is on the list is there with
    /// that, unless it asked another one that is not, and a helper of an agent hides nothing of the agent itself.
    fn show_in_terminals(&mut self, now: Now, out: &mut Vec<Output>) {
        let is_of =
            |it: &InTerminal, of: &Asker| of.session == it.session && of.helper == it.helper;
        let has_its_question = |it: &InTerminal| {
            let mut open = self.held.iter().map(|it| &it.open.question.asker);
            let mut not_taken = self.not_taken.iter().map(|(_, asker)| asker);
            it.on == StandsStillOn::Question
                && open.any(|of| is_of(it, of))
                && !not_taken.any(|of| is_of(it, of))
        };
        let seen = self.in_terminals.iter();
        let shown = seen.filter(|it| it.stands_for(now) >= self.config.stands_still_for);
        let shown = shown.map(|it| &it.who).filter(|it| !has_its_question(it));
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
    /// Whoever asked is there, and would take an answer.
    fn hear(&mut self, now: Now, out: &mut Vec<Output>) {
        self.heard = now.awake;
        self.is_answered(self.answered, out);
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

fn how_it_ended(question: &Question, sent: Option<&Sent>, ended: EndedWith) -> How {
    let Asked::Choice(parts) = &question.asked;
    let given = match ended {
        EndedWith::Nothing => return How::WentOn,
        EndedWith::Given(given) => Given::to(parts, given).ok(),
        EndedWith::NotKnown => None,
    };
    match given {
        Some(given) if sent.is_some_and(|it| it.given == given) => How::Answered,
        given => How::InItsTerminal { given },
    }
}

impl OverOnes {
    fn keep(&mut self, over: Over, most: usize) {
        self.order.push_back(over.question.id.clone());
        self.by_id.insert(over.question.id.clone(), over);
        while self.order.len() > most {
            if let Some(first) = self.order.pop_front() {
                self.by_id.remove(&first);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::asked::{Choice, Part, Pick};
    use crate::asker::AgentStart;
    use crate::given::OwnWords;

    fn at(second: u32) -> Now {
        Now {
            at: DateTime::from_timestamp(1_700_000_000 + i64::from(second), 0).unwrap(),
            awake: Duration::from_secs(second.into()),
        }
    }

    fn id(character: char) -> QuestionId {
        let characters = character.to_string().repeat(QuestionId::LENGTH);
        QuestionId::new(&characters).unwrap()
    }

    fn api() -> SessionId {
        "a1b2c3d4".into()
    }

    fn asker(order: u64) -> Asker {
        Asker {
            session: api(),
            start: AgentStart::new("one"),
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
            dialog: None,
            asked_at: at(0).at,
            answered: AnsweredWhere::Here,
        }))
    }

    fn dialog(name: char) -> DialogId {
        DialogId::new(format!("toolu_{name}"))
    }

    /// The dialog of the question `name` begins.
    fn begins(name: char, asker: Asker) -> Input {
        Input::DialogBegan(Box::new(DialogBegan {
            asker,
            dialog: dialog(name),
            asked: parts("Which secret?"),
        }))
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

    /// The dialog of the question `name` ends with this.
    fn ends_with(name: char, asker: Asker, ended: EndedWith) -> Input {
        Input::DialogEnded(Box::new(DialogEnded {
            asker,
            dialog: dialog(name),
            ended,
        }))
    }

    fn ends(name: char, answer: Option<usize>) -> Input {
        let given = |it| EndedWith::Given(vec![number(it)]);
        ends_with(name, asker(90), answer.map_or(EndedWith::Nothing, given))
    }

    /// The questions once the dialog of `a` began and `a` was asked and all of `inputs` happened, each at its second, with what the last one led to.
    fn after(inputs: Vec<(u32, Input)>) -> (Questions, Vec<Output>) {
        let mut questions = Questions::new(QuestionsConfig::default());
        questions.handle(begins('a', asker(9)), at(0));
        let mut out = questions.handle(ask('a'), at(0));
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
        let (mut questions, out) = after(vec![(1, ask('a'))]);
        assert_eq!(out, [Output::Reply(Replied::Asked(Ok(Some(dialog('a')))))]);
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
    fn an_answer_that_was_handed_over_counts_and_a_second_is_told_which() {
        let (mut questions, out) = after(vec![(1, answer(2)), (1, wait()), (2, answer(1))]);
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
            let out = questions.handle(wait(), at(62));
            assert_eq!(replied(&out), &Replied::Waited(Waited::Answered(given(1))));
        }
    }

    #[test]
    fn whoever_waits_is_told_the_answer_and_nobody_else() {
        let (mut questions, out) = after(vec![(1, wait())]);
        assert_eq!(replied(&out), &Replied::Waited(Waited::Open));

        questions.handle(answer(2), at(2));
        let out = questions.handle(wait(), at(3));
        assert_eq!(replied(&out), &Replied::Waited(Waited::Answered(given(2))));
        let another = Input::Wait {
            session: "0c7e55aa".into(),
            id: id('a'),
        };
        let out = questions.handle(another, at(3));
        assert_eq!(replied(&out), &Replied::Waited(Waited::NotKnown));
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

    /// `a` and `b` ask the same in one turn, both at once, each with its dialog.
    fn two_that_are_alike(then: Vec<(u32, Input)>) -> (Questions, Vec<Output>) {
        let both = vec![(1, begins('b', asker(11))), (1, asks('b', asker(12)))];
        after([both, then].concat())
    }

    #[test]
    fn of_two_that_are_alike_each_ends_with_its_own_dialog_and_told_twice_it_ends_once() {
        for (first, second) in [('a', 'b'), ('b', 'a')] {
            // What I answered to the other one makes no difference.
            for before in [vec![], vec![(2, answer(1))]] {
                let (mut questions, _) = two_that_are_alike(before);
                let other = states(&questions);
                let other: Vec<_> = other.into_iter().filter(|it| it.0 == id(second)).collect();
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
    fn the_same_question_again_is_not_ended_by_the_end_of_the_first() {
        let again = || vec![(3, begins('b', asker(30))), (3, asks('b', asker(31)))];
        let ended = || vec![(2, ends('a', Some(1)))];
        // Its end is heard before the second begins, after that, or both.
        for all in [
            [ended(), again(), ended()].concat(),
            [again(), ended(), ended()].concat(),
        ] {
            let (mut questions, _) = after(all);
            assert_eq!(states(&questions), [(id('b'), HERE)]);
            let out = questions.handle(ends('b', Some(2)), at(9));
            let given = Some(given(2));
            assert_eq!(how(&out), Some(&How::InItsTerminal { given }));
        }
    }

    #[test]
    fn a_question_whose_dialog_is_not_known_is_ended_by_none_and_stays_until_its_agent_went_on() {
        // It asks the same as `a`, and that its dialog began was lost.
        for ended in [vec![], vec![(1, ends('a', Some(1)))]] {
            let lost = vec![
                (2, asks('b', asker(12))),
                (3, ends('a', Some(1))),
                (4, ends('b', Some(1))),
            ];
            let (mut questions, _) = after([ended, lost].concat());
            assert_eq!(states(&questions), [(id('b'), HERE)]);
            let went_on = Input::Looked {
                askers: vec![(id('b'), StillAsks::WentOn)],
                in_terminals: None,
            };
            assert_eq!(how(&questions.handle(went_on, at(5))), Some(&How::WentOn));
        }
    }

    #[test]
    fn a_dialog_that_is_heard_of_after_its_question_is_that_of_the_next_question_alone() {
        let mut questions = Questions::new(QuestionsConfig::default());
        for input in [
            asks('a', asker(10)),
            asks('b', asker(12)),
            // Of a helper, which asks the same.
            begins('c', helper(8)),
            begins('b', asker(11)),
            begins('a', asker(9)),
        ] {
            questions.handle(input, at(1));
        }
        let dialogs = questions.open().map(|it| it.question.dialog.clone());
        let expected = [Some(dialog('a')), Some(dialog('b'))];
        assert_eq!(dialogs.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn a_dialog_that_asks_something_else_is_not_that_of_a_question() {
        let mut questions = Questions::new(QuestionsConfig::default());
        let began = DialogBegan {
            asker: asker(9),
            dialog: dialog('c'),
            asked: parts("Which size?"),
        };
        questions.handle(Input::DialogBegan(Box::new(began)), at(0));
        let out = questions.handle(ask('a'), at(0));
        assert_eq!(replied(&out), &Replied::Asked(Ok(None)));
    }

    #[test]
    fn whoever_asks_again_after_a_restart_names_the_dialog_that_it_was_told() {
        let mut questions = Questions::new(QuestionsConfig::default());
        let Input::Ask(mut again) = ask('a') else {
            panic!("it asks")
        };
        again.dialog = Some(dialog('a'));
        questions.handle(Input::Ask(again), at(0));
        let out = questions.handle(ends('a', Some(1)), at(1));
        assert!(how(&out).is_some());
    }

    #[test]
    fn a_question_whose_agent_went_on_or_is_gone_is_over_and_does_not_come_back() {
        for (asker, expected) in [
            (StillAsks::WentOn, How::WentOn),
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
    fn what_i_sent_is_known_of_a_question_that_is_over_whatever_its_agent_went_on_with() {
        for (last, expected) in [
            (ends('a', Some(2)), How::Answered),
            (ends('a', None), How::WentOn),
            (looked(StillAsks::WentOn), How::WentOn),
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
        let (mut questions, _) = after(vec![(1, answer(2)), (60, Input::TimePassed)]);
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
        for ended in [EndedWith::NotKnown, EndedWith::Given(vec![number(3)])] {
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

    fn stands(helper: Option<&str>, on: StandsStillOn, since: DateTime<Utc>) -> InTerminal {
        InTerminal {
            session: api(),
            address: None,
            helper: helper.map(str::to_owned),
            on,
            since,
        }
    }

    fn sees(all: &[InTerminal]) -> Input {
        Input::Looked {
            askers: Vec::new(),
            in_terminals: Some(SeenInTerminals {
                all: all.to_vec(),
                not_read: BTreeSet::new(),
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
            }),
        };
        questions.handle(not_read, at(10));
        assert_eq!(questions.stand_still().all, permission);
        assert_eq!(questions.stand_still().terminals, Terminals::NotKnown);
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
