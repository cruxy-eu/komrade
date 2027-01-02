//! What I say in the place of an answer that whoever asked was told already.
//!
//! They went on with the one before, so the next one reaches them as mail alone, and says that it takes its place.

use std::collections::BTreeMap;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{QuestionId, SessionId};

use crate::asked::{Asked, Undoing};
use crate::given::{Given, NotGivenError, PartGiven};
use crate::letter::{Before, Letter, LetterId, Mailed, WhichAnswer};
use crate::questions::{AnswerError, How, Over, Sent};

/// An answer that takes the place of the one before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub sent: Sent,
    pub reached: Reached,
}

/// Whether whoever asked has a [`Change`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reached {
    /// It is sent as soon as it can be.
    NotYet,
    /// Their session has the mail.
    ItsSession,
    /// Their session has the mail, and no agent ran there then that would read it.
    ItsMailbox,
    /// The session ended before it had the mail, or takes none.
    Nobody,
}

/// Which answer another one takes the place of, and whether that can reach anybody.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InsteadOf {
    /// When the one before was given.
    pub at: DateTime<Utc>,
    pub reaches: Reaches,
}

/// Whether mail reaches a session now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reaches {
    ItsMailbox,
    NoMailbox,
    SessionEnded,
    /// It is tried then.
    NotKnown,
}

/// What a question is after something happened to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Becomes {
    Another,
    TheSame,
}

/// What came of a letter, and when it is tried again when it did not go out.
pub(crate) struct Came {
    pub(crate) mailed: Mailed,
    pub(crate) again_at: Duration,
}

impl Over {
    /// What I answered from here last, which counts. `None` when I did not, or when it was answered in its terminal: that is
    /// what an agent says, and nothing here takes its place.
    pub fn last_answer(&self) -> Option<&Sent> {
        if let Some(change) = self.changes.last() {
            return Some(&change.sent);
        }
        match self.how {
            How::InItsTerminal { .. } => None,
            How::Answered | How::InItsMailbox | How::WentOn | How::NotKnown | How::AskerGone => {
                self.sent.as_ref()
            }
        }
    }

    /// Takes `given` in the place of the last answer.
    pub(crate) fn change(
        &mut self,
        given: Vec<PartGiven>,
        instead_of: Option<InsteadOf>,
        letter_longest: usize,
        now: DateTime<Utc>,
    ) -> Result<Becomes, AnswerError> {
        let id = self.question.id.clone();
        let (Some(last), Some(instead_of)) = (self.last_answer(), instead_of) else {
            let how = self.how.clone();
            return Err(AnswerError::Over { id, how });
        };
        if self.question.facts.undoing() == Some(Undoing::Final) {
            return Err(AnswerError::Final { id });
        }
        let Asked::Choice(parts) = &self.question.asked;
        let given = match Given::to(parts, given) {
            Ok(given) => given,
            Err(error) => return Err(AnswerError::NotGiven { id, error }),
        };
        if last.at != instead_of.at {
            let last = Some(last.clone());
            return Err(AnswerError::NotTheLast { id, last });
        }
        // One that did not reach whoever asked can be sent once more.
        if last.given == given && self.is_told_the_last() {
            return Ok(Becomes::TheSame);
        }
        match instead_of.reaches {
            Reaches::ItsMailbox | Reaches::NotKnown => {}
            Reaches::NoMailbox => return Err(AnswerError::NoMailbox { id }),
            Reaches::SessionEnded => return Err(AnswerError::SessionEnded { id }),
        }
        let length = self.longest_letter(&given);
        if length > letter_longest {
            let error = NotGivenError::TooLong {
                most: letter_longest,
                given: length,
            };
            return Err(AnswerError::NotGiven { id, error });
        }
        // Its moment names it, so it is never that of the one before, also when a clock was set back.
        let at = now.max(last.at + TimeDelta::nanoseconds(1));
        self.changes.push(Change {
            sent: Sent { given, at },
            reached: Reached::NotYet,
        });
        Ok(Becomes::Another)
    }

    /// How long the letter with `given` can be. Which answer it names is known only when it goes out.
    fn longest_letter(&self, given: &Given) -> usize {
        let before = self
            .sent
            .iter()
            .chain(self.changes.iter().map(|it| &it.sent));
        let letters =
            before.map(|it| Letter::instead(&self.question, Before::Told(&it.given), given));
        letters.map(|it| it.body().len()).max().unwrap_or_default()
    }

    /// The first change that nobody was told, by its moment, with the letter that tells it.
    fn next_letter(&self) -> Option<(DateTime<Utc>, Letter)> {
        let is_next = |it: &Change| it.reached == Reached::NotYet;
        let place = self.changes.iter().position(is_next)?;
        let sent = &self.changes.get(place)?.sent;
        let letter = Letter::instead(&self.question, self.told_before(place), &sent.given);
        Some((sent.at, letter))
    }

    /// What reached whoever asked before the change at `place`. One that reached nobody is no answer to them.
    fn told_before(&self, place: usize) -> Before<'_> {
        let mut earlier = self.changes.iter().take(place).rev();
        // An agent that starts there reads the mails in their order.
        let has_it = |it: &&Change| match it.reached {
            Reached::ItsSession | Reached::ItsMailbox => true,
            Reached::NotYet | Reached::Nobody => false,
        };
        if let Some(told) = earlier.find(has_it) {
            return Before::Told(&told.sent.given);
        }
        match (&self.sent, &self.how) {
            (Some(sent), How::Answered | How::InItsMailbox) => Before::Told(&sent.given),
            (Some(sent), How::NotKnown | How::AskerGone) => Before::MayBeTold(&sent.given),
            (Some(_), How::WentOn | How::InItsTerminal { .. }) | (None, _) => Before::NotTold,
        }
    }

    /// Whether whoever asked has the last answer, or is about to.
    fn is_told_the_last(&self) -> bool {
        match self.changes.last() {
            Some(change) => change.reached != Reached::Nobody,
            None => matches!(self.how, How::Answered | How::InItsMailbox),
        }
    }

    /// Whether its asker is still to be told what I answered after it was over.
    pub fn has_a_change_to_tell(&self) -> bool {
        self.changes.iter().any(|it| it.reached == Reached::NotYet)
    }
}

/// Of which questions a change is to be told, one after the other: the second one names the first.
#[derive(Debug, Clone, Default)]
pub(crate) struct Telling {
    by_id: BTreeMap<QuestionId, Told>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Told {
    /// By [`Now::awake`](crate::Now::awake).
    At(Duration),
    OnItsWay,
}

/// A change that goes out now.
pub(crate) struct Tells {
    pub(crate) session: SessionId,
    pub(crate) id: LetterId,
    pub(crate) letter: Letter,
}

impl Telling {
    /// `over` may have a change that is to be told. One that is on its way comes first.
    pub(crate) fn begin(&mut self, over: &Over, awake: Duration) {
        if over.has_a_change_to_tell() {
            let id = over.question.id.clone();
            self.by_id.entry(id).or_insert(Told::At(awake));
        }
    }

    pub(crate) fn is_of(&self, id: &QuestionId) -> bool {
        self.by_id.contains_key(id)
    }

    /// When the next one is due of which `holds_back` does not say that it waits to be kept.
    pub(crate) fn next(&self, holds_back: impl Fn(&QuestionId) -> bool) -> Option<Duration> {
        let due = self.by_id.iter().filter_map(|(id, told)| match told {
            Told::At(at) if !holds_back(id) => Some(*at),
            Told::At(_) | Told::OnItsWay => None,
        });
        due.min()
    }

    /// The change of `over` that goes out now, when it is due.
    pub(crate) fn tells(&mut self, over: &Over, awake: Duration) -> Option<Tells> {
        let told = self.by_id.get_mut(&over.question.id)?;
        if !matches!(told, Told::At(at) if *at <= awake) {
            return None;
        }
        let (at, letter) = over.next_letter()?;
        *told = Told::OnItsWay;
        Some(Tells {
            session: over.question.asker.session.clone(),
            id: LetterId {
                question: over.question.id.clone(),
                answer: WhichAnswer::Change(at),
            },
            letter,
        })
    }

    pub(crate) fn forget(&mut self, id: &QuestionId) {
        self.by_id.remove(id);
    }

    /// The questions of which one may be due.
    pub(crate) fn all(&self) -> Vec<QuestionId> {
        self.by_id.keys().cloned().collect()
    }

    /// Takes in what came of the letter with the change of `over` that I made `at` that moment.
    pub(crate) fn came(
        &mut self,
        over: &mut Over,
        at: DateTime<Utc>,
        Came { mailed, again_at }: Came,
        awake: Duration,
    ) -> Becomes {
        let mut changes = over.changes.iter_mut();
        let is_it = |it: &&mut Change| it.sent.at == at && it.reached == Reached::NotYet;
        let Some(change) = changes.find(is_it) else {
            return Becomes::TheSame;
        };
        let id = over.question.id.clone();
        change.reached = match mailed {
            Mailed::Sent => Reached::ItsSession,
            Mailed::NobodyReads => Reached::ItsMailbox,
            Mailed::NoMailbox | Mailed::SessionEnded => Reached::Nobody,
            Mailed::NotSent | Mailed::NotKnown => {
                self.by_id.insert(id, Told::At(again_at));
                return Becomes::TheSame;
            }
        };
        self.by_id.remove(&id);
        self.begin(over, awake);
        Becomes::Another
    }
}
