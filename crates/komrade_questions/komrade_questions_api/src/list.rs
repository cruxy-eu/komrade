use komrade_kernel::QuestionId;
use serde::{Deserialize, Serialize};

use crate::{Asker, Keeping, OpenQuestion, Over, QuestionText, Timestamp};

/// The live state: the whole list, as the daemon made it. Whoever shows it adds nothing.
///
/// `{ "questions": [ … ], "in_terminals": [ … ], "terminals": "known", "over": [ … ], "keeping": { "is": "kept" } }`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenQuestions {
    /// Those that are not over, the first that was asked first.
    pub questions: Vec<OpenQuestion>,
    /// Those that are kept as open and that the daemon cannot read, as when a later komrade kept them. Missing when there is
    /// none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unreadable: Vec<QuestionId>,
    /// Who stands still in a terminal, and has no question among them.
    pub in_terminals: Vec<InTerminal>,
    #[serde(default)]
    pub terminals: Terminals,
    /// How the last ones ended, for whoever was away, the first that did first.
    pub over: Vec<Over>,
    /// Whether what is asked and answered now, and how a question ends, is kept.
    pub keeping: Keeping,
}

/// Whether it is known of every agent if it stands still.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Terminals {
    Known,
    /// There may be more than those that are named.
    #[default]
    #[serde(other)]
    NotKnown,
}

/// An agent that waits for me in its terminal:
/// `{ "asker": { "session": "a1b2c3d4" }, "on": "permission", "wants": "cargo test", "since": "2026-12-29T13:58:02Z" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InTerminal {
    pub asker: Asker,
    pub on: StandsStillOn,
    /// The command that it asks me to allow, or the tool and on what. Missing when its agent CLI does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wants: Option<QuestionText>,
    pub since: Timestamp,
}

/// What an agent cannot go on without me for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StandsStillOn {
    Question,
    Permission,
    /// It has to be logged in again.
    Login,
    /// It has mail that is worth a turn, and began none for it: it goes on once I write to it.
    Mail,
    /// Its agent CLI does not say.
    NotSaid,
    #[serde(other)]
    Unknown,
}

/// What one part of the live state is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum QuestionsChange {
    /// It is new, or another one now: `{ "change": "question-changed", "question": { … } }`.
    QuestionChanged { question: Box<OpenQuestion> },
    /// It ended, or how it did is known better now: `{ "change": "question-left", "over": { … } }`.
    QuestionLeft { over: Box<Over> },
    /// I deleted it, and nobody has it any more: `{ "change": "question-deleted", "id": "q-4k2m9x7a…" }`.
    QuestionDeleted { id: QuestionId },
    /// These are all of them now: `{ "change": "in-terminals-changed", "in_terminals": [ … ], "terminals": "known" }`.
    InTerminalsChanged {
        in_terminals: Vec<InTerminal>,
        #[serde(default)]
        terminals: Terminals,
    },
    /// `{ "change": "keeping-changed", "keeping": { "is": "not-kept", "reason": "the disk is full" } }`
    KeepingChanged { keeping: Keeping },
    #[serde(other)]
    Unknown,
}

impl OpenQuestions {
    /// How many that ended a follower holds at most.
    const MOST_OVER: usize = 100;

    pub fn apply(&mut self, change: QuestionsChange) {
        match change {
            QuestionsChange::QuestionChanged { question } => {
                let id = &question.question.id;
                // It is asked again, so it can be read now.
                self.unreadable.retain(|it| it != id);
                match self.questions.iter_mut().find(|it| it.question.id == *id) {
                    Some(known) => *known = *question,
                    None => {
                        let asked_at = question.question.asked_at;
                        let mut all = self.questions.iter();
                        let later = all.position(|it| it.question.asked_at > asked_at);
                        let position = later.unwrap_or(self.questions.len());
                        self.questions.insert(position, *question);
                    }
                }
            }
            QuestionsChange::QuestionLeft { over } => {
                let id = &over.question.id;
                self.questions.retain(|it| it.question.id != *id);
                match self.over.iter_mut().find(|it| it.question.id == *id) {
                    Some(known) => *known = *over,
                    None => self.over.push(*over),
                }
                let too_many = self.over.len().saturating_sub(Self::MOST_OVER);
                self.over.drain(..too_many);
            }
            QuestionsChange::QuestionDeleted { id } => {
                self.over.retain(|it| it.question.id != id);
                self.unreadable.retain(|it| *it != id);
            }
            QuestionsChange::InTerminalsChanged {
                in_terminals,
                terminals,
            } => {
                self.in_terminals = in_terminals;
                self.terminals = terminals;
            }
            QuestionsChange::KeepingChanged { keeping } => self.keeping = keeping,
            QuestionsChange::Unknown => {}
        }
    }

    /// How the question `id` ended, when that is known.
    pub fn over(&self, id: &QuestionId) -> Option<&Over> {
        self.over.iter().find(|it| it.question.id == *id)
    }
}
