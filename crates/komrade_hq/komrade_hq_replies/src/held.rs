//! An answer that I gave and that did not leave yet: until when it is held, and what becomes of it.

use std::collections::{BTreeMap, BTreeSet};
use std::mem::discriminant;

use chrono::TimeDelta;
use komrade_hq_shell::Timestamp;
use komrade_kernel::MessageId;
use komrade_walkie_talkie_api::{Waiting, WentOnWithoutMe};

use crate::draft::Draft;

/// How long an answer is held before it leaves.
pub const LEAVES_AFTER: TimeDelta = TimeDelta::seconds(8);

/// How much later than its moment an answer may leave without another word of the daemon. When it is later still, the
/// machine slept, and the stream of my mailbox may be dead without anybody knowing.
const LATE: TimeDelta = TimeDelta::seconds(2);

/// When what I send leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leaves {
    AtOnce,
    /// After [`LEAVES_AFTER`], and until then I can take it back.
    AfterAWhile,
}

/// What an answer is held for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holds {
    /// It leaves then.
    Until(Timestamp),
    /// Its moment is there, and nobody can say what is in my mailbox.
    MailIsAway,
    /// Nobody said yet whether its question still waits, or why it does not. It stays until somebody does, as
    /// [`RepliesInput::Became`](crate::RepliesInput::Became), or until I take it back or send it all the same.
    NotKnown,
}

/// What became of a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Became {
    StillWaits,
    /// I answered it elsewhere, as in the window of another HQ.
    AnsweredByMe,
    AnsweredByAnother,
    /// Its agent went on without an answer, with the one of this number when that is known.
    WentOn {
        took: Option<usize>,
    },
    /// Its agent asked `by` in its place.
    Replaced {
        by: MessageId,
    },
    TakenBack,
    /// Nobody is left to read an answer.
    SessionEnded,
}

/// What my mailbox says of the questions to me.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Questions {
    waits: BTreeSet<MessageId>,
    /// Those whose agent went on, with the number of the answer that it took.
    went_on: BTreeMap<MessageId, Option<usize>>,
    /// The question that was asked in the place of each of these.
    replaced: BTreeMap<MessageId, MessageId>,
}

impl Questions {
    pub fn new(waits: &[Waiting], went_on: &[WentOnWithoutMe]) -> Self {
        let questions = waits.iter().chain(went_on.iter().map(|it| &it.question));
        let replaced =
            questions.filter_map(|it| Some((it.instead_of.clone()?, it.message.clone())));
        Self {
            waits: waits.iter().map(|it| it.message.clone()).collect(),
            went_on: went_on
                .iter()
                .map(|it| (it.question.message.clone(), it.took))
                .collect(),
            replaced: replaced.collect(),
        }
    }

    pub(crate) fn waits(&self, message: &MessageId) -> bool {
        self.waits.contains(message)
    }

    /// Whether one of its options is still an answer: also one that turns round what its agent went on with.
    pub(crate) fn takes_an_option(&self, message: &MessageId) -> bool {
        self.waits(message) || self.went_on.contains_key(message)
    }

    fn says_of(&self, message: &MessageId) -> Option<Became> {
        // One and the one that stands for it are both there for a moment.
        if let Some(by) = self.replaced.get(message) {
            return Some(Became::Replaced { by: by.clone() });
        }
        if self.waits(message) {
            return Some(Became::StillWaits);
        }
        let took = *self.went_on.get(message)?;
        Some(Became::WentOn { took })
    }
}

/// Whether anybody says what is in my mailbox.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Mailbox {
    #[default]
    Away,
    Live {
        /// When it said something last.
        heard_at: Timestamp,
    },
}

impl Mailbox {
    /// As it is at `now`: once the clock was set back, nothing was heard later than that.
    pub(crate) fn at(self, now: Timestamp) -> Self {
        match self {
            Self::Away => Self::Away,
            Self::Live { heard_at } => Self::Live {
                heard_at: heard_at.min(now),
            },
        }
    }
}

/// What is known of the question of an answer that is held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Held {
    leaves_at: Timestamp,
    /// What the app was told, because my mailbox does not say it.
    found: Option<Became>,
    /// What my mailbox said that its agent took, which it says until I read that.
    took: Option<usize>,
}

/// What becomes of an answer that is held.
pub(crate) enum Fate {
    Stays(Holds),
    Leaves,
    /// It is not sent, because this became of its question.
    Goes(Became),
}

impl Held {
    pub(crate) fn since(now: Timestamp) -> Self {
        Self {
            leaves_at: now + LEAVES_AFTER,
            found: None,
            took: None,
        }
    }

    pub(crate) fn leaves_at(&self) -> Timestamp {
        self.leaves_at
    }

    pub(crate) fn found(&mut self, became: Became) {
        self.found = Some(became);
    }

    /// What becomes of `draft`, the answer to `message` that this holds.
    pub(crate) fn fate(
        &mut self,
        message: &MessageId,
        draft: &Draft,
        questions: &Questions,
        mailbox: Mailbox,
        now: Timestamp,
    ) -> Fate {
        let said = questions.says_of(message);
        if let Some(Became::WentOn { took: Some(took) }) = said {
            self.took = Some(took);
        }
        // That it waits is of a moment. How it ended may be told before my mailbox says that it left, and nobody says it
        // twice.
        let does_wait = said == Some(Became::StillWaits);
        self.found
            .take_if(|it| *it == Became::StillWaits && !does_wait);
        if does_wait
            && self
                .found
                .as_ref()
                .is_some_and(|it| *it != Became::StillWaits)
        {
            // My mailbox is behind, and its next word may be about something else.
            return Fate::Stays(Holds::NotKnown);
        }
        let Some(became) = said.or_else(|| self.found.clone()) else {
            return Fate::Stays(Holds::NotKnown);
        };
        match &became {
            Became::Replaced { .. }
            | Became::AnsweredByMe
            | Became::TakenBack
            | Became::SessionEnded => return Fate::Goes(became),
            Became::WentOn { took } => {
                let took = took.or(self.took);
                if took.is_some() && draft.is_only_the_option() == took {
                    return Fate::Goes(Became::WentOn { took });
                }
            }
            Became::StillWaits | Became::AnsweredByAnother => {}
        }
        // The clock was set back.
        self.leaves_at = self.leaves_at.min(now + LEAVES_AFTER);
        if now < self.leaves_at {
            return Fate::Stays(Holds::Until(self.leaves_at));
        }
        match mailbox {
            Mailbox::Away => Fate::Stays(Holds::MailIsAway),
            Mailbox::Live { heard_at } => {
                let is_in_time = now <= self.leaves_at + LATE || heard_at >= self.leaves_at;
                // What was told may be something else than what my mailbox says.
                let found = self.found.as_ref();
                let is_confirmed =
                    found.is_some_and(|it| discriminant(it) == discriminant(&became));
                match is_in_time || is_confirmed {
                    true => Fate::Leaves,
                    false => Fate::Stays(Holds::NotKnown),
                }
            }
        }
    }
}
