//! What I answered to the questions of agents: each answer is held for a while, leaves once, and is remembered.
//!
//! A question says itself whether it waits, in a list that is always whole, so one that is not on it is over.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use chrono::TimeDelta;
use komrade_hq_shell::{AnswerStands, AnswerStep, Connection, Timestamp};
use komrade_kernel::QuestionId;
use komrade_questions_api::{AnswerError, Answered, How, PartGiven};

/// How long an answer is held before it leaves.
pub const LEAVES_AFTER: TimeDelta = TimeDelta::seconds(8);

/// How much later than its moment an answer may leave without another word of the daemon. When it is later still, the
/// machine slept, and the stream of the questions may be dead without anybody knowing.
const LATE: TimeDelta = TimeDelta::seconds(2);

/// When an answer that may have been sent goes out again.
const ASKS_AGAIN_AFTER: TimeDelta = TimeDelta::seconds(10);

/// For how long it is said that an answer left, to whoever wants to take it back.
pub const TOO_LATE_FOR: TimeDelta = TimeDelta::seconds(5);

/// How long a question stays away that I left for later.
pub const LATER_IS: TimeDelta = TimeDelta::hours(1);

/// What I do with an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswerCommand {
    /// This is my answer, for each part in their order. It leaves after [`LEAVES_AFTER`].
    Give {
        question: QuestionId,
        given: Vec<PartGiven>,
        /// The moment of the answer that its agent was told, and that this one takes the place of.
        instead_of: Option<Timestamp>,
    },
    /// Ask me again after [`LATER_IS`]. Its agent is told nothing.
    Later { question: QuestionId },
    /// Have all of those back that I left for later.
    BringBackTheLater,
    /// Send what is held for `question` now.
    SendAllTheSame { question: QuestionId },
    /// Take back what is held for `question`, or have it back that was for later.
    TakeBack { question: QuestionId },
}

/// What reaches the answers. All but the commands are the app's to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswersInput {
    Command(AnswerCommand),
    /// The daemon said something of the questions, and this is all that it says now.
    Heard(Known),
    /// The stream of the questions stands so now. While it is not live, nobody says which questions wait.
    Stands(Stands),
    /// What came of an [`AnswersEvent::LooksUp`].
    LookedUp {
        question: QuestionId,
        said: LookedUp,
    },
    /// What came of an [`AnswersEvent::Answer`].
    Came {
        question: QuestionId,
        outcome: AnswerOutcome,
    },
    /// This question was deleted, so what I answered to it goes as well.
    Deleted {
        question: QuestionId,
    },
    /// The moment came that [`Answers::wakes_at`] named.
    TimePassed,
}

/// What the daemon says of the questions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known {
    /// Those that nobody answered yet.
    pub waits: BTreeSet<QuestionId>,
    /// Those that are answered and not over, with what.
    pub answered: BTreeMap<QuestionId, Vec<PartGiven>>,
    /// Those that are over, with what they were answered when that is known.
    pub over: BTreeMap<QuestionId, Option<Vec<PartGiven>>>,
    /// When I gave the last answer to each of those.
    pub last_at: BTreeMap<QuestionId, Timestamp>,
}

/// Whether a question is over, as the daemon says when it is asked for that one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookedUp {
    IsOver {
        /// What it was answered, when that is known.
        counts: Option<Vec<PartGiven>>,
    },
    /// It is open, or the daemon has none like it.
    IsNotOver,
    /// Nobody could say it.
    NotSaid,
}

/// What came of sending an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswerOutcome {
    Sent,
    /// The question was over already, with an answer from here. An earlier try may have been that one.
    Over,
    /// It ended without this one, or has another answer, which counts.
    EndedOtherwise {
        counts: Option<Vec<PartGiven>>,
    },
    /// The daemon does not know the question, as one that started again a moment ago. Its agent asks it again.
    NotThere,
    /// The daemon says why it does not take it.
    Refused {
        reason: String,
    },
    /// Nobody was asked this time.
    NotAsked {
        reason: String,
    },
    /// It may have been sent.
    NotKnown {
        reason: String,
    },
}

impl AnswerOutcome {
    /// What it means that the daemon `said` this when it was sent `given`.
    pub fn of(given: &[PartGiven], said: &Result<Answered, AnswerError>) -> Self {
        let Err(error) = said else {
            return Self::Sent;
        };
        match error {
            // An earlier try was this one.
            AnswerError::Answered { given: other, .. } if is_the_same(given, other) => Self::Sent,
            AnswerError::Over {
                how: How::Answered | How::InItsMailbox,
                ..
            } => Self::Over,
            AnswerError::Answered { given, .. } => Self::EndedOtherwise {
                counts: Some(given.clone()),
            },
            AnswerError::Over {
                how: How::InItsTerminal { given },
                ..
            } => Self::EndedOtherwise {
                counts: given.clone(),
            },
            AnswerError::Over { .. } => Self::EndedOtherwise { counts: None },
            AnswerError::NoSuchQuestion { .. } => Self::NotThere,
            AnswerError::InItsTerminal { .. } => Self::Refused {
                reason: "It can be answered in its terminal alone now.".to_owned(),
            },
            AnswerError::NotGiven { reason, .. } => Self::Refused {
                reason: format!("The daemon did not take it: {reason}."),
            },
            AnswerError::NotTheLast { last, .. } => match last {
                Some(last) if is_the_same(given, &last.given) => Self::Sent,
                last => Self::EndedOtherwise {
                    counts: last.as_ref().map(|it| it.given.clone()),
                },
            },
            AnswerError::NotYours
            | AnswerError::Final { .. }
            | AnswerError::SessionEnded { .. }
            | AnswerError::NoMailbox { .. }
            | AnswerError::NotRead { .. }
            | AnswerError::Unknown => Self::Refused {
                reason: error.to_string(),
            },
        }
    }
}

/// Whether both say the same. The daemon cleans the words that it is sent.
pub(crate) fn is_the_same(one: &[PartGiven], other: &[PartGiven]) -> bool {
    let words = |it: &PartGiven| {
        let words = it.words.as_ref()?.as_str().split_whitespace();
        Some(words.map(str::to_owned).collect::<Vec<_>>())
    };
    let is_one = |(one, other): (&PartGiven, &PartGiven)| {
        one.answers == other.answers && words(one) == words(other)
    };
    one.len() == other.len() && one.iter().zip(other).all(is_one)
}

fn says_nothing(it: &PartGiven) -> bool {
    it.answers.is_empty() && it.words.is_none()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswersEvent {
    /// This is all that I answered now.
    Changed(MyAnswers),
    /// Ask the daemon to take this. What comes of it is taken in as [`AnswersInput::Came`], always. The same answer may
    /// come again, and has to count once.
    Answer {
        question: QuestionId,
        given: Vec<PartGiven>,
        instead_of: Option<Timestamp>,
    },
    /// Ask whether this question is over. What comes of it is taken in as [`AnswersInput::LookedUp`].
    LooksUp {
        question: QuestionId,
    },
    /// An answer is held until somebody says anew what waits: the machine slept. Ask for it, as a daemon that slept as well
    /// says nothing by itself.
    AsksWhatWaits,
    /// It left, and was not taken. I can answer again.
    NotSent {
        question: QuestionId,
        reason: String,
        /// What I said, when it was to take the place of an answer that counts still.
        another: Option<Vec<PartGiven>>,
    },
    /// It was not sent, because its question does not wait any more. This is what counts, when that is known.
    Dropped {
        question: QuestionId,
        given: Vec<PartGiven>,
        counts: Option<Vec<PartGiven>>,
    },
    /// It had not left when its question was deleted.
    WentWithItsQuestion {
        question: QuestionId,
    },
    TookBack {
        question: QuestionId,
        was: Was,
    },
    /// It is not held any more. Nothing was taken back.
    TooLate {
        question: QuestionId,
    },
}

/// What it was that I took back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Was {
    /// Its agent waits for an answer still.
    TheAnswer,
    /// Its agent has the one before, which counts.
    AnotherAnswer,
}

/// What an answer is held for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holds {
    /// It leaves then.
    Until(Timestamp),
    /// Its moment is there, and the daemon is not heard.
    NotHeard,
    /// Nobody said yet whether its question still waits. It stays until somebody does, or until I take it back or send it
    /// all the same.
    NotKnown,
}

/// What I answered to one question, which takes no other answer meanwhile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MyAnswer {
    pub given: Vec<PartGiven>,
    /// The moment of the answer that this one takes the place of, when its agent was told that already.
    pub instead_of: Option<Timestamp>,
    pub is: AnswerIs,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswerIs {
    /// It did not leave yet, and I can take it back.
    Held(Holds),
    OnItsWay,
    /// No answer came. The same one goes out again by itself.
    MayBeSent {
        reason: String,
    },
    Sent,
    /// It was not sent: the question was over.
    Dropped,
    /// It is no answer. The question comes back then.
    Later {
        until: Timestamp,
    },
}

/// What I answered in this window. It is cheap to clone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MyAnswers {
    all: Arc<BTreeMap<QuestionId, MyAnswer>>,
    last: Option<QuestionId>,
    /// Those that did not leave yet, the last one at the end.
    held: Vec<QuestionId>,
}

impl MyAnswers {
    pub fn to(&self, question: &QuestionId) -> Option<&MyAnswer> {
        self.all.get(question)
    }

    /// The question of the one that is taken back first, if one can be.
    pub fn last(&self) -> Option<&QuestionId> {
        self.last.as_ref()
    }

    /// The questions of those that did not leave yet, the one that I answered last at the end.
    pub fn held(&self) -> &[QuestionId] {
        &self.held
    }
}

/// The state of what I answered in one window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answers {
    all: Arc<BTreeMap<QuestionId, MyAnswer>>,
    /// When each that is held leaves.
    leaves_at: BTreeMap<QuestionId, Timestamp>,
    /// When each that may be sent goes out again.
    again_at: BTreeMap<QuestionId, Timestamp>,
    known: Known,
    stands: Stands,
    /// When the daemon had said something last as it was asked anew what waits.
    asked_after: Option<Timestamp>,
    /// Until when one that left has just left.
    just_left_until: Option<Timestamp>,
    /// Those of which the decision log was asked since the daemon is heard, and what it said of the ones that nobody could
    /// say.
    looked_up: BTreeMap<QuestionId, Option<LookedUp>>,
    /// Those that I answered, the last one at the end. Older than one that left are only those that are held still.
    order: Vec<QuestionId>,
    /// Which one of all that I answered each is, from 1.
    nth: BTreeMap<QuestionId, u64>,
    answered: u64,
    /// When what is said of one that is held changes, or it leaves.
    counts_at: Option<Timestamp>,
}

impl Answers {
    pub fn all(&self) -> MyAnswers {
        let last = self.last();
        let is_there = |it: &&QuestionId| self.all.get(*it).is_some_and(can_be_taken_back);
        MyAnswers {
            all: Arc::clone(&self.all),
            last: last.filter(is_there).cloned(),
            held: self.held().cloned().collect(),
        }
    }

    /// Those that did not leave yet, in the order in which I gave them.
    fn held(&self) -> impl DoubleEndedIterator<Item = &QuestionId> {
        let held = |it: &&QuestionId| self.leaves_at.contains_key(*it);
        self.order.iter().filter(held)
    }

    /// Those that a key takes back, or says of that it is too late, in the order in which I gave them.
    pub fn to_take_back(&self) -> Vec<AnswerStep> {
        let last = self.order.last();
        let steps = self.order.iter().filter_map(|question| {
            let stands = match self.all.get(question)?.is {
                AnswerIs::Held(_) => AnswerStands::Held,
                AnswerIs::Later { .. } => AnswerStands::ForLater,
                AnswerIs::OnItsWay | AnswerIs::MayBeSent { .. } | AnswerIs::Sent
                    if self.just_left_until.is_some() && last == Some(question) =>
                {
                    AnswerStands::JustLeft
                }
                AnswerIs::OnItsWay
                | AnswerIs::MayBeSent { .. }
                | AnswerIs::Sent
                | AnswerIs::Dropped => return None,
            };
            Some(AnswerStep {
                question: question.clone(),
                stands,
            })
        });
        steps.collect()
    }

    /// What is taken back when nobody says which: what is about to leave comes before what is for later.
    fn last(&self) -> Option<&QuestionId> {
        self.held().next_back().or(self.order.last())
    }

    pub fn wakes_at(&self) -> Option<Timestamp> {
        let later = self.all.values().filter_map(|it| match it.is {
            AnswerIs::Later { until } => Some(until),
            AnswerIs::Held(_)
            | AnswerIs::OnItsWay
            | AnswerIs::MayBeSent { .. }
            | AnswerIs::Sent
            | AnswerIs::Dropped => None,
        });
        let again = self.again_at.iter().filter(|(id, _)| self.can_go_again(id));
        let again = again.map(|(_, at)| *at);
        let sooner = self.counts_at.into_iter().chain(self.just_left_until);
        later.chain(again).chain(sooner).min()
    }

    /// How the stream of the questions stands.
    pub fn stands(&self) -> Stands {
        self.stands
    }

    pub fn handle(&mut self, input: AnswersInput, now: Timestamp) -> Vec<AnswersEvent> {
        let before = self.all();
        // Whoever says what waits is heard now, before anybody says how the stream stands.
        let word_at = matches!(input, AnswersInput::Heard(_)).then_some(now);
        // The clock may have been set back.
        self.just_left_until
            .take_if(|it| *it <= now || *it > now + TOO_LATE_FOR);
        let mut events: Vec<_> = match input {
            AnswersInput::Command(command) => self.command(command, now).into_iter().collect(),
            AnswersInput::Heard(known) => {
                self.asks_again(&known.waits);
                self.known = known;
                self.looked_up
                    .retain(|_, said| *said != Some(LookedUp::NotSaid));
                self.again_at.values_mut().for_each(|it| *it = now);
                self.hears_of_mine()
            }
            AnswersInput::Stands(stands) => {
                self.stands = stands;
                if stands.connection != Connection::Live {
                    self.looked_up.clear();
                }
                Vec::new()
            }
            AnswersInput::LookedUp { question, said } => {
                self.was_looked_up(question, said).into_iter().collect()
            }
            AnswersInput::Came { question, outcome } => {
                self.came(question, outcome, now).into_iter().collect()
            }
            AnswersInput::Deleted { question } => {
                let had_not_left = self.leaves_at.contains_key(&question);
                self.forgets(&question);
                self.looked_up.remove(&question);
                self.known.over.remove(&question);
                self.known.last_at.remove(&question);
                let went = had_not_left.then_some(AnswersEvent::WentWithItsQuestion { question });
                went.into_iter().collect()
            }
            AnswersInput::TimePassed => Vec::new(),
        };
        events.extend(self.sends_again(now));
        events.extend(self.looks_up_what_may_be_sent());
        self.brings_back_what_was_for_later(now);
        events.extend(self.settles(word_at, now));
        let after = self.all();
        let changed = (after != before).then_some(AnswersEvent::Changed(after));
        changed.into_iter().chain(events).collect()
    }

    fn command(&mut self, command: AnswerCommand, now: Timestamp) -> Option<AnswersEvent> {
        match command {
            AnswerCommand::Give {
                question,
                given,
                instead_of,
            } => {
                let is_closed = match instead_of {
                    Some(_) => self.all.get(&question).is_some_and(is_under_way),
                    None => self.is_closed(&question),
                };
                if given.is_empty() || given.iter().any(says_nothing) || is_closed {
                    return None;
                }
                let at = now + LEAVES_AFTER;
                self.leaves_at.insert(question.clone(), at);
                self.takes(
                    question,
                    given,
                    instead_of,
                    AnswerIs::Held(Holds::Until(at)),
                );
            }
            AnswerCommand::Later { question } => {
                if self.is_closed(&question) {
                    return None;
                }
                let until = now + LATER_IS;
                self.takes(question, Vec::new(), None, AnswerIs::Later { until });
            }
            AnswerCommand::SendAllTheSame { question } => {
                self.leaves_at.get(&question)?;
                return self.leaves(question, now);
            }
            AnswerCommand::BringBackTheLater => {
                let all = self.all.iter();
                let later = all.filter(|(_, it)| matches!(it.is, AnswerIs::Later { .. }));
                let later: Vec<_> = later.map(|(id, _)| id.clone()).collect();
                later.iter().for_each(|it| self.forgets(it));
            }
            AnswerCommand::TakeBack { question } => {
                let is_gone = self.all.get(&question).is_some_and(has_left);
                let too_late = AnswersEvent::TooLate {
                    question: question.clone(),
                };
                return self.takes_back(question).or(is_gone.then_some(too_late));
            }
        }
        None
    }

    /// The daemon does not have what I answered to one that waits again, as after a restart. So I can answer it anew.
    fn asks_again(&mut self, waits: &BTreeSet<QuestionId>) {
        let is_done = |it: &QuestionId| {
            let answer = self.all.get(it);
            answer.is_some_and(|it| matches!(it.is, AnswerIs::Sent | AnswerIs::Dropped))
        };
        let again: Vec<_> = waits.iter().filter(|it| is_done(it)).cloned().collect();
        again.iter().for_each(|it| self.forgets(it));
    }

    /// Takes in what the daemon has of those that I answered. What is missing in it says nothing: a daemon that started a
    /// moment ago does not have each question yet.
    fn hears_of_mine(&mut self) -> Vec<AnswersEvent> {
        let mut events = Vec::new();
        for (question, answer) in Arc::clone(&self.all).iter() {
            let is_on_its_way = match answer.is {
                AnswerIs::Held(_) | AnswerIs::MayBeSent { .. } => false,
                AnswerIs::OnItsWay => true,
                AnswerIs::Sent | AnswerIs::Dropped | AnswerIs::Later { .. } => continue,
            };
            if let Some(before) = answer.instead_of {
                // The daemon says the one before until it has this one, and refuses it when yet another one counts.
                let counts = self.known.over.get(question).cloned().flatten();
                let is_the_one_before = self.known.last_at.get(question) == Some(&before);
                if !is_the_one_before && counts.is_some_and(|it| is_the_same(&answer.given, &it)) {
                    self.is_not_held_any_more(question);
                    self.again_at.remove(question);
                    self.becomes(question, AnswerIs::Sent);
                }
                continue;
            }
            let answered = self.known.answered.get(question).cloned().map(Some);
            let Some(counts) = answered.or_else(|| self.known.over.get(question).cloned()) else {
                continue;
            };
            if counts
                .as_ref()
                .is_some_and(|it| is_the_same(&answer.given, it))
            {
                self.is_not_held_any_more(question);
                self.again_at.remove(question);
                self.becomes(question, AnswerIs::Sent);
            } else if !is_on_its_way {
                events.extend(self.drops(question.clone(), counts));
            }
        }
        events
    }

    /// The daemon tells for a while what is over. When it was away for longer, its decision log alone says it.
    fn was_looked_up(&mut self, question: QuestionId, said: LookedUp) -> Option<AnswersEvent> {
        let answer = self.all.get(&question)?;
        let may_be_sent = match answer.is {
            AnswerIs::Held(_) => false,
            AnswerIs::MayBeSent { .. } => true,
            AnswerIs::OnItsWay | AnswerIs::Sent | AnswerIs::Dropped | AnswerIs::Later { .. } => {
                return None;
            }
        };
        match said {
            // It was asked for the answer before, and this one is for a question that is over.
            LookedUp::IsOver { .. } if self.takes_it(&question) => None,
            LookedUp::IsOver {
                counts: Some(counts),
            } if is_the_same(&answer.given, &counts) => {
                self.is_not_held_any_more(&question);
                self.again_at.remove(&question);
                self.becomes(&question, AnswerIs::Sent);
                None
            }
            // It may be what ended the question.
            LookedUp::IsOver { counts: None } if may_be_sent => None,
            LookedUp::IsOver { counts } => self.drops(question, counts),
            LookedUp::IsNotOver => None,
            LookedUp::NotSaid => {
                self.looked_up.insert(question, Some(said));
                None
            }
        }
    }

    /// Whether one that may be sent can go out again. It would take the place of a newer answer otherwise.
    fn can_go_again(&self, question: &QuestionId) -> bool {
        self.stands.heard_at().is_some() && self.takes_it(question)
    }

    /// Whether the question takes what I answered, as far as anybody knows. One that names the answer before is for a
    /// question that is over, and the daemon says what became of it.
    fn takes_it(&self, question: &QuestionId) -> bool {
        self.known.waits.contains(question) || self.is_another(question)
    }

    /// Whether what I answered takes the place of an answer that its agent has.
    fn is_another(&self, question: &QuestionId) -> bool {
        let answer = self.all.get(question);
        answer.is_some_and(|it| it.instead_of.is_some())
    }

    fn is_closed(&self, question: &QuestionId) -> bool {
        self.all.contains_key(question)
    }

    fn takes(
        &mut self,
        question: QuestionId,
        given: Vec<PartGiven>,
        instead_of: Option<Timestamp>,
        is: AnswerIs,
    ) {
        self.order.retain(|it| *it != question);
        self.order.push(question.clone());
        self.answered += 1;
        self.nth.insert(question.clone(), self.answered);
        let answer = MyAnswer {
            given,
            instead_of,
            is,
        };
        Arc::make_mut(&mut self.all).insert(question, answer);
    }

    fn becomes(&mut self, question: &QuestionId, is: AnswerIs) {
        // What stays as it is copies nothing.
        if self.all.get(question).is_some_and(|it| it.is != is)
            && let Some(answer) = Arc::make_mut(&mut self.all).get_mut(question)
        {
            answer.is = is;
        }
    }

    fn takes_back(&mut self, question: QuestionId) -> Option<AnswersEvent> {
        self.all.get(&question).filter(|it| can_be_taken_back(it))?;
        let was = match self.is_another(&question) {
            true => Was::AnotherAnswer,
            false => Was::TheAnswer,
        };
        self.forgets(&question);
        Some(AnswersEvent::TookBack { question, was })
    }

    fn forgets(&mut self, question: &QuestionId) {
        self.leaves_at.remove(question);
        self.again_at.remove(question);
        self.nth.remove(question);
        self.order.retain(|it| it != question);
        Arc::make_mut(&mut self.all).remove(question);
    }

    /// `question` is not held any more, so no key takes back what I did before it either, but for what is held still.
    fn is_not_held_any_more(&mut self, question: &QuestionId) {
        self.leaves_at.remove(question);
        if let Some(at) = self.order.iter().position(|it| it == question) {
            let mut before = self.order.drain(..at).collect::<Vec<_>>();
            before.retain(|it| self.leaves_at.contains_key(it));
            self.order.splice(..0, before);
        }
    }

    /// `question` is held again, in the place that it had among those that I answered.
    fn is_held_again(&mut self, question: &QuestionId) {
        if self.order.contains(question) {
            return;
        }
        let nth = |it: &QuestionId| self.nth.get(it).copied();
        let place = self.order.partition_point(|it| nth(it) < nth(question));
        self.order.insert(place, question.clone());
    }

    fn leaves(&mut self, question: QuestionId, now: Timestamp) -> Option<AnswersEvent> {
        self.just_left_until = Some(now + TOO_LATE_FOR);
        self.is_not_held_any_more(&question);
        self.becomes(&question, AnswerIs::OnItsWay);
        self.sends(question)
    }

    fn sends(&self, question: QuestionId) -> Option<AnswersEvent> {
        let answer = self.all.get(&question)?;
        Some(AnswersEvent::Answer {
            question,
            given: answer.given.clone(),
            instead_of: answer.instead_of,
        })
    }

    fn drops(
        &mut self,
        question: QuestionId,
        counts: Option<Vec<PartGiven>>,
    ) -> Option<AnswersEvent> {
        self.leaves_at.remove(&question);
        self.again_at.remove(&question);
        // It did not reach its agent, so what I answered before it can be taken back still.
        self.order.retain(|it| *it != question);
        self.becomes(&question, AnswerIs::Dropped);
        let given = self.all.get(&question)?.given.clone();
        Some(AnswersEvent::Dropped {
            question,
            given,
            counts,
        })
    }

    /// An outcome of one that is known to be done says nothing.
    fn came(
        &mut self,
        question: QuestionId,
        outcome: AnswerOutcome,
        now: Timestamp,
    ) -> Option<AnswersEvent> {
        let may_be_sent = match self.all.get(&question)?.is {
            AnswerIs::OnItsWay => false,
            AnswerIs::MayBeSent { .. } => true,
            AnswerIs::Held(_) | AnswerIs::Sent | AnswerIs::Dropped | AnswerIs::Later { .. } => {
                return None;
            }
        };
        self.again_at.remove(&question);
        match outcome {
            AnswerOutcome::Sent => {
                self.becomes(&question, AnswerIs::Sent);
                None
            }
            // An earlier try may be what ended it.
            AnswerOutcome::Over if may_be_sent => {
                self.becomes(&question, AnswerIs::Sent);
                None
            }
            AnswerOutcome::Over => {
                let counts = self.known.over.get(&question).cloned().flatten();
                self.drops(question, counts)
            }
            AnswerOutcome::EndedOtherwise { counts } => self.drops(question, counts),
            AnswerOutcome::NotThere if self.is_another(&question) => {
                let reason = "The daemon does not have this question any more.".to_owned();
                self.is_not_sent(question, reason)
            }
            // It leaves again once the question is on the list, which it may still be as nobody said otherwise yet.
            AnswerOutcome::NotThere => {
                self.known.waits.remove(&question);
                self.becomes(&question, AnswerIs::Held(Holds::NotKnown));
                self.is_held_again(&question);
                self.leaves_at.insert(question, now);
                None
            }
            // Only the daemon knows what became of an earlier try.
            AnswerOutcome::NotAsked { .. } if may_be_sent => {
                self.again_at.insert(question, now + ASKS_AGAIN_AFTER);
                None
            }
            AnswerOutcome::NotKnown { reason } => {
                self.becomes(&question, AnswerIs::MayBeSent { reason });
                self.again_at.insert(question, now + ASKS_AGAIN_AFTER);
                None
            }
            AnswerOutcome::Refused { reason } | AnswerOutcome::NotAsked { reason } => {
                self.is_not_sent(question, reason)
            }
        }
    }

    fn is_not_sent(&mut self, question: QuestionId, reason: String) -> Option<AnswersEvent> {
        let answer = self.all.get(&question)?;
        let another = answer.instead_of.map(|_| answer.given.clone());
        self.forgets(&question);
        Some(AnswersEvent::NotSent {
            question,
            reason,
            another,
        })
    }

    fn sends_again(&mut self, now: Timestamp) -> Vec<AnswersEvent> {
        let due = self.again_at.iter();
        let due = due.filter(|(id, at)| **at <= now && self.can_go_again(id));
        let due: Vec<_> = due.map(|(question, _)| question.clone()).collect();
        let again = due.into_iter().filter_map(|question| {
            self.again_at.remove(&question);
            self.sends(question)
        });
        again.collect()
    }

    /// One that may be sent goes out again only while its question waits. When that is on no list any more, its ID alone
    /// leads to what became of it.
    fn looks_up_what_may_be_sent(&mut self) -> Vec<AnswersEvent> {
        if self.stands.heard_at().is_none() {
            return Vec::new();
        }
        let may_be_sent = |it: &MyAnswer| matches!(it.is, AnswerIs::MayBeSent { .. });
        let all = self.all.iter().filter(|(_, it)| may_be_sent(it));
        let missing = all.filter(|(id, _)| !self.takes_it(id) && !self.looked_up.contains_key(*id));
        let missing: Vec<_> = missing.map(|(id, _)| id.clone()).collect();
        let asks = missing.into_iter().map(|question| {
            self.looked_up.insert(question.clone(), None);
            AnswersEvent::LooksUp { question }
        });
        asks.collect()
    }

    fn brings_back_what_was_for_later(&mut self, now: Timestamp) {
        let mut back = Vec::new();
        let mut sooner = Vec::new();
        for (question, answer) in self.all.iter() {
            if let AnswerIs::Later { until } = answer.is {
                // The clock may have been set back.
                let at_the_latest = now + LATER_IS;
                if until <= now {
                    back.push(question.clone());
                } else if until > at_the_latest {
                    sooner.push((question.clone(), at_the_latest));
                }
            }
        }
        back.iter().for_each(|it| self.forgets(it));
        for (question, until) in sooner {
            self.becomes(&question, AnswerIs::Later { until });
        }
    }

    /// Sends, keeps or drops each answer that is held, the one that I gave first before the others. `word_at` is the moment
    /// of the word of the daemon that is taken in, if it is one.
    fn settles(&mut self, word_at: Option<Timestamp>, now: Timestamp) -> Vec<AnswersEvent> {
        self.counts_at = None;
        self.stands = self.stands.at(now);
        let heard_at = word_at.or(self.stands.heard_at());
        let held = self.leaves_at.iter().map(|(id, at)| (*at, id.clone()));
        let mut held: Vec<_> = held.collect();
        held.sort();
        let events = held.into_iter();
        let events =
            events.filter_map(|(at, question)| self.settles_one(question, at, heard_at, now));
        events.collect()
    }

    fn settles_one(
        &mut self,
        question: QuestionId,
        leaves_at: Timestamp,
        heard_at: Option<Timestamp>,
        now: Timestamp,
    ) -> Option<AnswersEvent> {
        // The clock was set back.
        let leaves_at = leaves_at.min(now + LEAVES_AFTER);
        self.leaves_at.insert(question.clone(), leaves_at);
        let holds = if now < leaves_at {
            let counts_at = leaves_at - whole_seconds_below(leaves_at - now);
            let earlier = self.counts_at.filter(|it| *it < counts_at);
            self.counts_at = Some(earlier.unwrap_or(counts_at));
            Holds::Until(leaves_at)
        } else {
            match heard_at {
                None => Holds::NotHeard,
                // It may be a daemon that started again, and does not have it yet.
                Some(_) if !self.takes_it(&question) => {
                    self.becomes(&question, AnswerIs::Held(Holds::NotKnown));
                    if self.looked_up.contains_key(&question) {
                        return None;
                    }
                    self.looked_up.insert(question.clone(), None);
                    return Some(AnswersEvent::LooksUp { question });
                }
                // When it is later still, the machine slept.
                Some(heard_at) if now <= leaves_at + LATE || heard_at >= leaves_at => {
                    return self.leaves(question, now);
                }
                Some(heard_at) => {
                    self.becomes(&question, AnswerIs::Held(Holds::NotKnown));
                    // One word of the daemon is about every answer that is held.
                    let asked_after = self.asked_after.replace(heard_at);
                    return (asked_after != Some(heard_at)).then_some(AnswersEvent::AsksWhatWaits);
                }
            }
        };
        self.becomes(&question, AnswerIs::Held(holds));
        None
    }
}

/// How the stream of the questions stands, as the shell of the window knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stands {
    pub connection: Connection,
    /// When it said something last while it is live, and until when it was so otherwise. None before it ever was.
    pub live_at: Option<Timestamp>,
}

impl Default for Stands {
    fn default() -> Self {
        Self {
            connection: Connection::Connecting,
            live_at: None,
        }
    }
}

impl Stands {
    /// As it is at `now`: once the clock was set back, nothing was heard later than that.
    fn at(self, now: Timestamp) -> Self {
        Self {
            live_at: self.live_at.map(|it| it.min(now)),
            ..self
        }
    }

    /// When the daemon was heard last, while it is.
    fn heard_at(&self) -> Option<Timestamp> {
        self.live_at.filter(|_| self.connection == Connection::Live)
    }
}

/// The most whole seconds that are less than `left`, which is more than none.
fn whole_seconds_below(left: TimeDelta) -> TimeDelta {
    TimeDelta::seconds((left.num_milliseconds() - 1).max(0) / 1000)
}

/// Whether nobody knows yet what becomes of it.
pub(crate) fn is_under_way(answer: &MyAnswer) -> bool {
    match answer.is {
        AnswerIs::Held(_)
        | AnswerIs::OnItsWay
        | AnswerIs::MayBeSent { .. }
        | AnswerIs::Later { .. } => true,
        AnswerIs::Sent | AnswerIs::Dropped => false,
    }
}

/// Whether its agent has it, or may have it.
fn has_left(answer: &MyAnswer) -> bool {
    match answer.is {
        AnswerIs::OnItsWay | AnswerIs::MayBeSent { .. } | AnswerIs::Sent => true,
        AnswerIs::Held(_) | AnswerIs::Later { .. } | AnswerIs::Dropped => false,
    }
}

fn can_be_taken_back(answer: &MyAnswer) -> bool {
    match answer.is {
        AnswerIs::Held(_) | AnswerIs::Later { .. } => true,
        AnswerIs::OnItsWay | AnswerIs::MayBeSent { .. } | AnswerIs::Sent | AnswerIs::Dropped => {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use komrade_questions_api::QuestionText;

    use super::*;

    fn at(seconds: i64) -> Timestamp {
        Timestamp::UNIX_EPOCH + TimeDelta::seconds(100_000 + seconds)
    }

    fn id(name: &str) -> QuestionId {
        let id = format!("q-{name:0<32}");
        QuestionId::new(&id).unwrap()
    }

    fn says(words: &str) -> Vec<PartGiven> {
        vec![PartGiven {
            answers: BTreeSet::from([1]),
            words: Some(QuestionText::new(words)),
        }]
    }

    /// The questions `a` and `b` wait, and the daemon is heard.
    fn answers() -> Answers {
        let mut answers = Answers::default();
        waits(&mut answers, &["a", "b"], 0);
        answers
    }

    /// The stream ended at `now`.
    fn is_cut_off(answers: &mut Answers, now: i64) {
        let stands = Stands {
            connection: Connection::Connecting,
            live_at: Some(at(now)),
        };
        answers.handle(AnswersInput::Stands(stands), at(now));
    }

    fn waits(answers: &mut Answers, names: &[&str], now: i64) -> Vec<AnswersEvent> {
        let waits = names.iter().map(|it| id(it)).collect();
        let known = Known {
            waits,
            ..Known::default()
        };
        hears(answers, known, now)
    }

    /// The daemon says it, and is heard.
    fn hears(answers: &mut Answers, known: Known, now: i64) -> Vec<AnswersEvent> {
        let mut events = answers.handle(AnswersInput::Heard(known), at(now));
        let stands = Stands {
            connection: Connection::Live,
            live_at: Some(at(now)),
        };
        events.extend(answers.handle(AnswersInput::Stands(stands), at(now)));
        without_changes(events)
    }

    /// What the decision log says of the question `a`.
    fn looked_up(answers: &mut Answers, said: LookedUp, now: i64) -> Vec<AnswersEvent> {
        let question = id("a");
        without_changes(answers.handle(AnswersInput::LookedUp { question, said }, at(now)))
    }

    /// The daemon says that `name` is over, and with what it was answered.
    fn ends(
        answers: &mut Answers,
        name: &str,
        counts: Option<Vec<PartGiven>>,
        now: i64,
    ) -> Vec<AnswersEvent> {
        let known = Known {
            over: BTreeMap::from([(id(name), counts)]),
            ..Known::default()
        };
        hears(answers, known, now)
    }

    fn does(answers: &mut Answers, command: AnswerCommand, now: i64) -> Vec<AnswersEvent> {
        without_changes(answers.handle(AnswersInput::Command(command), at(now)))
    }

    fn gives(answers: &mut Answers, name: &str, now: i64) {
        let give = AnswerCommand::Give {
            question: id(name),
            given: says("Go on"),
            instead_of: None,
        };
        assert_eq!(does(answers, give, now), []);
    }

    fn passes(answers: &mut Answers, now: i64) -> Vec<AnswersEvent> {
        without_changes(answers.handle(AnswersInput::TimePassed, at(now)))
    }

    fn comes(
        answers: &mut Answers,
        name: &str,
        outcome: AnswerOutcome,
        now: i64,
    ) -> Vec<AnswersEvent> {
        let question = id(name);
        without_changes(answers.handle(AnswersInput::Came { question, outcome }, at(now)))
    }

    fn without_changes(events: Vec<AnswersEvent>) -> Vec<AnswersEvent> {
        let is_one = |it: &AnswersEvent| !matches!(it, AnswersEvent::Changed(_));
        events.into_iter().filter(is_one).collect()
    }

    fn is(answers: &Answers, name: &str) -> Option<AnswerIs> {
        answers.all().to(&id(name)).map(|it| it.is.clone())
    }

    fn sends(name: &str) -> AnswersEvent {
        AnswersEvent::Answer {
            question: id(name),
            given: says("Go on"),
            instead_of: None,
        }
    }

    #[test]
    fn an_answer_leaves_after_eight_seconds_and_once() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        let leaves_at = at(0) + LEAVES_AFTER;
        assert_eq!(
            is(&answers, "a"),
            Some(AnswerIs::Held(Holds::Until(leaves_at)))
        );
        assert_eq!(answers.wakes_at(), Some(at(1)), "the seconds count down");
        assert_eq!(passes(&mut answers, 7), []);
        assert_eq!(passes(&mut answers, 8), [sends("a")]);
        assert_eq!(passes(&mut answers, 9), []);
        assert_eq!(comes(&mut answers, "a", AnswerOutcome::Sent, 9), []);
        assert_eq!(is(&answers, "a"), Some(AnswerIs::Sent));
        assert_eq!(answers.to_take_back().len(), 1);
        assert_eq!(answers.wakes_at(), Some(at(8) + TOO_LATE_FOR));
        passes(&mut answers, 13);
        assert_eq!(answers.to_take_back(), []);
        assert_eq!(answers.wakes_at(), None);
    }

    #[test]
    fn answers_that_a_sleeping_machine_held_ask_once_what_waits_and_leave_when_it_is_said() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        gives(&mut answers, "b", 1);
        assert_eq!(passes(&mut answers, 900), [AnswersEvent::AsksWhatWaits]);
        assert_eq!(passes(&mut answers, 901), [], "it is asked for once");
        let sent = waits(&mut answers, &["a", "b", "c"], 902);
        assert_eq!(sent, [sends("a"), sends("b")]);

        gives(&mut answers, "c", 903);
        let asks = passes(&mut answers, 1800);
        assert!(asks.contains(&AnswersEvent::AsksWhatWaits), "{asks:?}");
    }

    #[test]
    fn after_a_sleep_a_stream_that_is_being_opened_is_asked_nothing_and_its_first_word_sends_once()
    {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        is_cut_off(&mut answers, 1);
        assert_eq!(passes(&mut answers, 900), []);
        assert_eq!(is(&answers, "a"), Some(AnswerIs::Held(Holds::NotHeard)));
        assert_eq!(waits(&mut answers, &["a", "b"], 901), [sends("a")]);
        assert_eq!(passes(&mut answers, 902), []);
    }

    #[test]
    fn a_question_that_i_answered_takes_no_other_answer() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        let other = AnswerCommand::Give {
            question: id("a"),
            given: says("Stop"),
            instead_of: None,
        };
        does(&mut answers, other, 1);
        let question = id("a");
        does(&mut answers, AnswerCommand::Later { question }, 1);
        assert_eq!(passes(&mut answers, 8), [sends("a")]);
    }

    #[test]
    fn an_answer_that_lacks_a_part_is_none() {
        let mut answers = answers();
        let mut given = says("Go on");
        given.push(PartGiven::default());
        let give = AnswerCommand::Give {
            question: id("a"),
            given,
            instead_of: None,
        };
        does(&mut answers, give, 0);
        assert_eq!(is(&answers, "a"), None);
    }

    fn takes_back_the_last(answers: &mut Answers, now: i64) -> Vec<AnswersEvent> {
        let last = answers.last().cloned();
        let take_back = last.map(|question| AnswerCommand::TakeBack { question });
        take_back.map_or_else(Vec::new, |it| does(answers, it, now))
    }

    #[test]
    fn undo_takes_back_the_last_one_and_then_the_one_before() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        gives(&mut answers, "b", 1);
        for name in ["b", "a"] {
            assert_eq!(answers.all().last(), Some(&id(name)));
            let took_back = AnswersEvent::TookBack {
                question: id(name),
                was: Was::TheAnswer,
            };
            let events = takes_back_the_last(&mut answers, 2);
            assert_eq!(events, [took_back]);
            assert_eq!(is(&answers, name), None);
        }
        assert_eq!(takes_back_the_last(&mut answers, 2), []);
        assert_eq!(passes(&mut answers, 20), []);
    }

    #[test]
    fn undo_says_that_it_is_too_late_and_takes_back_nothing_older() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        let question = id("a");
        let all_the_same = AnswerCommand::SendAllTheSame { question };
        assert_eq!(does(&mut answers, all_the_same, 1), [sends("a")]);
        let too_late = [AnswersEvent::TooLate { question: id("a") }];
        let events = takes_back_the_last(&mut answers, 2);
        assert_eq!(events, too_late);

        gives(&mut answers, "b", 3);
        let question = id("b");
        does(&mut answers, AnswerCommand::TakeBack { question }, 4);
        let events = takes_back_the_last(&mut answers, 5);
        assert_eq!(events, too_late);
    }

    #[test]
    fn undo_takes_back_what_is_about_to_leave_before_what_is_for_later() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        let question = id("b");
        does(&mut answers, AnswerCommand::Later { question }, 1);
        for name in ["a", "b"] {
            assert_eq!(answers.all().last(), Some(&id(name)));
            let took_back = AnswersEvent::TookBack {
                question: id(name),
                was: Was::TheAnswer,
            };
            let events = takes_back_the_last(&mut answers, 2);
            assert_eq!(events, [took_back]);
        }
    }

    #[test]
    fn undo_takes_back_an_older_one_that_is_held_still_and_then_says_that_the_newer_one_left() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        gives(&mut answers, "b", 1);
        let question = id("b");
        does(&mut answers, AnswerCommand::SendAllTheSame { question }, 2);
        assert_eq!(answers.all().held(), [id("a")]);
        let took_back = AnswersEvent::TookBack {
            question: id("a"),
            was: Was::TheAnswer,
        };
        let events = takes_back_the_last(&mut answers, 3);
        assert_eq!(events, [took_back]);
        let too_late = AnswersEvent::TooLate { question: id("b") };
        let events = takes_back_the_last(&mut answers, 3);
        assert_eq!(events, [too_late]);
    }

    #[test]
    fn those_that_the_daemon_did_not_have_are_held_again_in_the_order_in_which_i_gave_them() {
        for back in [["a", "b"], ["b", "a"]] {
            let mut answers = answers();
            waits(&mut answers, &["a", "b", "c"], 0);
            for (name, second) in [("a", 0), ("b", 1), ("c", 2)] {
                gives(&mut answers, name, second);
                let question = id(name);
                does(&mut answers, AnswerCommand::SendAllTheSame { question }, 3);
            }
            for name in back {
                comes(&mut answers, name, AnswerOutcome::NotThere, 4);
            }
            assert_eq!(answers.all().held(), [id("a"), id("b")]);
            assert_eq!(answers.all().last(), Some(&id("b")));
            let took_back = AnswersEvent::TookBack {
                question: id("b"),
                was: Was::TheAnswer,
            };
            let events = takes_back_the_last(&mut answers, 5);
            assert_eq!(events, [took_back]);
        }
    }

    /// The question `a` is over with "Go on", which its agent has, and I say "Stop" at `now`.
    fn changes(answers: &mut Answers, now: i64) {
        ends(answers, "a", Some(says("Go on")), now);
        let give = AnswerCommand::Give {
            question: id("a"),
            given: says("Stop"),
            instead_of: Some(at(0)),
        };
        assert_eq!(does(answers, give, now), []);
    }

    fn sends_the_change() -> AnswersEvent {
        AnswersEvent::Answer {
            question: id("a"),
            given: says("Stop"),
            instead_of: Some(at(0)),
        }
    }

    #[test]
    fn another_answer_leaves_as_the_first_did_though_its_question_is_over() {
        let mut answers = answers();
        changes(&mut answers, 0);
        assert_eq!(
            ends(&mut answers, "a", Some(says("Go on")), 7),
            [],
            "the one before counts until then"
        );
        assert_eq!(passes(&mut answers, 8), [sends_the_change()]);
        let reason = "it broke".to_owned();
        comes(&mut answers, "a", AnswerOutcome::NotKnown { reason }, 9);
        let again = ends(&mut answers, "a", Some(says("Go on")), 12);
        assert_eq!(again, [sends_the_change()], "it counts once");
        assert_eq!(ends(&mut answers, "a", Some(says("Stop")), 13), []);
        assert_eq!(is(&answers, "a"), Some(AnswerIs::Sent));
        // And yet another one after it.
        changes(&mut answers, 20);
        assert!(matches!(is(&answers, "a"), Some(AnswerIs::Held(_))));
    }

    #[test]
    fn another_answer_is_taken_back_and_one_that_the_daemon_does_not_take_is_said() {
        let mut answers = answers();
        changes(&mut answers, 0);
        let took_back = AnswersEvent::TookBack {
            question: id("a"),
            was: Was::AnotherAnswer,
        };
        let events = takes_back_the_last(&mut answers, 1);
        assert_eq!(events, [took_back]);

        for (outcome, is_dropped) in [
            (AnswerOutcome::NotThere, false),
            (
                AnswerOutcome::EndedOtherwise {
                    counts: Some(says("Wait")),
                },
                true,
            ),
        ] {
            changes(&mut answers, 10);
            passes(&mut answers, 18);
            let events = comes(&mut answers, "a", outcome, 19);
            let [event] = events.as_slice() else {
                panic!("{events:?}")
            };
            match is_dropped {
                true => assert!(matches!(event, AnswersEvent::Dropped { .. })),
                false => assert!(
                    matches!(event, AnswersEvent::NotSent { another: Some(said), .. } if *said == says("Stop"))
                ),
            }
            assert_eq!(passes(&mut answers, 60), [], "it does not go out again");
        }
    }

    #[test]
    fn one_that_another_window_put_there_already_is_the_one_that_counts() {
        let sent = |given: &str| {
            let last = komrade_questions_api::Sent {
                given: says(given),
                at: at(1),
            };
            let said = Err(AnswerError::NotTheLast {
                id: id("a"),
                last: Some(last),
            });
            AnswerOutcome::of(&says("Stop"), &said)
        };
        assert_eq!(sent("Stop"), AnswerOutcome::Sent);
        let counts = Some(says("Wait"));
        assert_eq!(sent("Wait"), AnswerOutcome::EndedOtherwise { counts });
    }

    #[test]
    fn an_answer_to_a_question_that_ended_is_dropped_with_what_i_wrote() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        let dropped = AnswersEvent::Dropped {
            question: id("a"),
            given: says("Go on"),
            counts: Some(says("Stop")),
        };
        assert_eq!(ends(&mut answers, "a", Some(says("Stop")), 3), [dropped]);
        assert_eq!(is(&answers, "a"), Some(AnswerIs::Dropped));
        assert_eq!(passes(&mut answers, 20), []);
    }

    #[test]
    fn a_daemon_that_started_again_drops_no_answer_and_gets_it_once_the_question_is_back() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        assert_eq!(waits(&mut answers, &[], 3), [], "it has none yet");
        let looks_up = AnswersEvent::LooksUp { question: id("a") };
        assert_eq!(passes(&mut answers, 8), [looks_up]);
        assert_eq!(looked_up(&mut answers, LookedUp::IsNotOver, 9), []);
        assert_eq!(is(&answers, "a"), Some(AnswerIs::Held(Holds::NotKnown)));
        assert_eq!(waits(&mut answers, &["a"], 12), [sends("a")]);

        // It was on its way as the daemon stopped.
        assert_eq!(comes(&mut answers, "a", AnswerOutcome::NotThere, 13), []);
        assert_eq!(passes(&mut answers, 14), [], "nothing says that it is back");
        assert_eq!(waits(&mut answers, &["a"], 15), [sends("a")]);
    }

    #[test]
    fn an_answer_whose_question_ended_long_ago_is_dropped_once_the_decision_log_has_it() {
        let looks_up = || AnswersEvent::LooksUp { question: id("a") };
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        is_cut_off(&mut answers, 1);
        assert_eq!(passes(&mut answers, 900), []);
        assert_eq!(waits(&mut answers, &["b"], 901), [looks_up()]);
        assert_eq!(waits(&mut answers, &["b"], 902), [], "it is asked once");

        // Nobody could say it, so it is asked again with the next word of the daemon, and not before.
        assert_eq!(looked_up(&mut answers, LookedUp::NotSaid, 903), []);
        assert_eq!(passes(&mut answers, 904), []);
        assert_eq!(waits(&mut answers, &["b"], 905), [looks_up()]);

        let events = looked_up(&mut answers, LookedUp::IsOver { counts: None }, 906);
        assert!(matches!(
            events[..],
            [AnswersEvent::Dropped { counts: None, .. }]
        ));
        assert_eq!(is(&answers, "a"), Some(AnswerIs::Dropped));
        assert_eq!(
            looked_up(&mut answers, LookedUp::IsOver { counts: None }, 907),
            []
        );
    }

    #[test]
    fn what_the_decision_log_says_late_does_not_drop_the_answer_that_takes_the_place_of_another() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        waits(&mut answers, &[], 3);
        let question = id("a");
        let looks_up = AnswersEvent::LooksUp { question };
        assert_eq!(passes(&mut answers, 8), [looks_up]);

        let question = id("a");
        does(&mut answers, AnswerCommand::TakeBack { question }, 9);
        changes(&mut answers, 10);
        let another = is(&answers, "a");
        assert!(matches!(another, Some(AnswerIs::Held(_))));
        assert_eq!(
            looked_up(&mut answers, LookedUp::IsOver { counts: None }, 11),
            []
        );
        assert_eq!(is(&answers, "a"), another);
    }

    #[test]
    fn one_that_may_be_sent_goes_out_again_only_while_its_question_has_no_answer() {
        let may_be_sent = || {
            let mut answers = answers();
            gives(&mut answers, "a", 0);
            passes(&mut answers, 8);
            let reason = "nothing came".to_owned();
            comes(&mut answers, "a", AnswerOutcome::NotKnown { reason }, 9);
            answers
        };
        let answered = |words| {
            let answered = BTreeMap::from([(id("a"), says(words))]);
            Known {
                answered,
                ..Known::default()
            }
        };
        let mut answers = may_be_sent();
        let events = hears(&mut answers, answered("Stop"), 10);
        assert!(matches!(events[..], [AnswersEvent::Dropped { .. }]));
        assert_eq!(passes(&mut answers, 30), []);

        let mut answers = may_be_sent();
        let events = hears(&mut answers, answered("Go on"), 10);
        assert_eq!(events, []);
        assert_eq!(is(&answers, "a"), Some(AnswerIs::Sent));

        let mut answers = may_be_sent();
        let looks_up = AnswersEvent::LooksUp { question: id("a") };
        assert_eq!(waits(&mut answers, &[], 10), [looks_up]);
        assert_eq!(passes(&mut answers, 30), []);
        assert!(answers.wakes_at().is_none(), "it waits for the daemon");
        assert_eq!(waits(&mut answers, &["a"], 40), [sends("a")]);
    }

    #[test]
    fn one_that_may_be_sent_is_looked_up_when_its_question_is_on_no_list_any_more() {
        let is_looked_up = || {
            let mut answers = answers();
            gives(&mut answers, "a", 0);
            passes(&mut answers, 8);
            let reason = "nothing came".to_owned();
            comes(&mut answers, "a", AnswerOutcome::NotKnown { reason }, 9);
            is_cut_off(&mut answers, 10);
            let looks_up = AnswersEvent::LooksUp { question: id("a") };
            assert_eq!(waits(&mut answers, &["b"], 900), [looks_up]);
            assert_eq!(waits(&mut answers, &["b"], 901), [], "it is asked once");
            answers
        };
        let over = |counts: Option<&str>| LookedUp::IsOver {
            counts: counts.map(says),
        };

        let mut answers = is_looked_up();
        assert_eq!(looked_up(&mut answers, over(Some("Go on")), 902), []);
        assert_eq!(is(&answers, "a"), Some(AnswerIs::Sent));

        let mut answers = is_looked_up();
        let dropped = AnswersEvent::Dropped {
            question: id("a"),
            given: says("Go on"),
            counts: Some(says("Stop")),
        };
        assert_eq!(looked_up(&mut answers, over(Some("Stop")), 902), [dropped]);

        let mut answers = is_looked_up();
        assert_eq!(looked_up(&mut answers, over(None), 902), []);
        let still = is(&answers, "a");
        assert!(
            matches!(still, Some(AnswerIs::MayBeSent { .. })),
            "nobody can say whose answer counts"
        );
    }

    #[test]
    fn undo_on_one_that_left_says_so_wherever_i_press_it() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        passes(&mut answers, 8);
        let question = id("a");
        let events = does(&mut answers, AnswerCommand::TakeBack { question }, 9);
        assert_eq!(events, [AnswersEvent::TooLate { question: id("a") }]);
    }

    #[test]
    fn an_answer_stays_while_the_daemon_is_not_heard_and_leaves_once_it_is() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        is_cut_off(&mut answers, 1);
        assert_eq!(passes(&mut answers, 8), []);
        assert_eq!(is(&answers, "a"), Some(AnswerIs::Held(Holds::NotHeard)));
        assert_eq!(waits(&mut answers, &["a", "b"], 60), [sends("a")]);
    }

    #[test]
    fn after_a_sleep_an_answer_waits_for_a_word_of_the_daemon_or_for_mine() {
        let asleep = || {
            let mut answers = answers();
            gives(&mut answers, "a", 0);
            assert_eq!(passes(&mut answers, 3_600), [AnswersEvent::AsksWhatWaits]);
            assert_eq!(is(&answers, "a"), Some(AnswerIs::Held(Holds::NotKnown)));
            answers
        };
        assert_eq!(waits(&mut asleep(), &["a"], 3_601), [sends("a")]);
        let question = id("a");
        let all_the_same = AnswerCommand::SendAllTheSame { question };
        assert_eq!(does(&mut asleep(), all_the_same, 3_601), [sends("a")]);
    }

    #[test]
    fn a_clock_that_is_set_back_holds_an_answer_for_no_longer() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        assert_eq!(passes(&mut answers, -3_600), []);
        assert_eq!(passes(&mut answers, -3_592), [sends("a")]);
    }

    #[test]
    fn an_answer_that_may_be_sent_goes_out_again_and_counts_once() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        passes(&mut answers, 8);
        let not_known = || AnswerOutcome::NotKnown {
            reason: "nothing came".to_owned(),
        };
        comes(&mut answers, "a", not_known(), 9);
        assert_eq!(
            passes(&mut answers, 13),
            [],
            "it has not just left any more"
        );
        let again_at = at(9) + ASKS_AGAIN_AFTER;
        assert_eq!(answers.wakes_at(), Some(again_at));
        assert_eq!(passes(&mut answers, 19), [sends("a")]);
        comes(&mut answers, "a", not_known(), 20);
        assert_eq!(waits(&mut answers, &["a"], 21), [sends("a")], "it is heard");
        // The first try is what ended it.
        assert_eq!(comes(&mut answers, "a", AnswerOutcome::Over, 22), []);
        assert_eq!(is(&answers, "a"), Some(AnswerIs::Sent));
    }

    #[test]
    fn an_answer_that_the_daemon_refuses_gives_the_question_back() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        passes(&mut answers, 8);
        let reason = || "it has two parts".to_owned();
        let refused = AnswerOutcome::Refused { reason: reason() };
        let not_sent = AnswersEvent::NotSent {
            question: id("a"),
            reason: reason(),
            another: None,
        };
        assert_eq!(comes(&mut answers, "a", refused, 9), [not_sent]);
        assert_eq!(is(&answers, "a"), None);
    }

    #[test]
    fn a_question_that_waits_again_after_i_answered_takes_an_answer_again() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        passes(&mut answers, 8);
        comes(&mut answers, "a", AnswerOutcome::Sent, 9);
        waits(&mut answers, &["b"], 10);
        assert_eq!(is(&answers, "a"), Some(AnswerIs::Sent));
        // The daemon started again and does not know of it.
        waits(&mut answers, &["a", "b"], 60);
        assert_eq!(is(&answers, "a"), None);
    }

    #[test]
    fn an_answer_to_a_question_that_ended_with_another_one_is_dropped_also_when_it_may_be_sent() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        passes(&mut answers, 8);
        let reason = "nothing came".to_owned();
        comes(&mut answers, "a", AnswerOutcome::NotKnown { reason }, 9);
        let otherwise = AnswerOutcome::EndedOtherwise { counts: None };
        let events = comes(&mut answers, "a", otherwise, 20);
        assert!(matches!(events[..], [AnswersEvent::Dropped { .. }]));
    }

    #[test]
    fn what_the_daemon_says_of_an_answer_tells_mine_from_another_one() {
        let of = |error| AnswerOutcome::of(&says("Go on"), &Err(error));
        let answered = |words| AnswerError::Answered {
            id: id("a"),
            given: says(words),
        };
        let over = |how| AnswerError::Over { id: id("a"), how };
        assert_eq!(of(answered(" Go  on ")), AnswerOutcome::Sent);
        let otherwise = |counts| AnswerOutcome::EndedOtherwise { counts };
        assert_eq!(of(answered("Stop")), otherwise(Some(says("Stop"))));
        assert_eq!(of(over(How::Answered)), AnswerOutcome::Over);
        assert_eq!(of(over(How::WentOn)), otherwise(None));
        let unknown = AnswerError::NoSuchQuestion { id: id("a") };
        assert_eq!(of(unknown), AnswerOutcome::NotThere);
        let in_its_terminal = AnswerError::InItsTerminal { id: id("a") };
        assert!(matches!(of(in_its_terminal), AnswerOutcome::Refused { .. }));
    }

    #[test]
    fn a_question_for_later_is_back_in_an_hour_or_when_i_undo_it() {
        let later = || {
            let mut answers = answers();
            let question = id("a");
            does(&mut answers, AnswerCommand::Later { question }, 0);
            answers
        };
        let mut answers = later();
        let until = at(0) + LATER_IS;
        assert_eq!(is(&answers, "a"), Some(AnswerIs::Later { until }));
        assert_eq!(answers.wakes_at(), Some(until));
        assert_eq!(passes(&mut answers, 3_599), []);
        assert!(is(&answers, "a").is_some());
        assert_eq!(passes(&mut answers, 3_600), [], "its agent is told nothing");
        assert_eq!(is(&answers, "a"), None);

        let mut answers = later();
        takes_back_the_last(&mut answers, 60);
        assert_eq!(is(&answers, "a"), None);
    }

    #[test]
    fn no_debug_says_what_i_wrote() {
        let mut answers = answers();
        gives(&mut answers, "a", 0);
        assert!(!format!("{answers:?}").contains("Go on"));
    }
}
