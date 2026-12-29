use komrade_kernel::QuestionKey;
use serde::{Deserialize, Serialize};

use crate::{Asker, OpenQuestion, Over, Timestamp};

/// The live state: the whole list, as the daemon made it. Whoever shows it adds nothing.
///
/// `{ "questions": [ … ], "in_terminals": [ … ], "terminals": "known", "over": [ … ] }`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenQuestions {
    /// Those that are not over, the first that was asked first.
    pub questions: Vec<OpenQuestion>,
    /// Who stands still in a terminal, and has no question among them.
    pub in_terminals: Vec<InTerminal>,
    #[serde(default)]
    pub terminals: Terminals,
    /// How the last ones ended, for whoever was away, the first that did first.
    pub over: Vec<Over>,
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
/// `{ "asker": { "session": "a1b2c3d4" }, "on": "permission", "since": "2026-12-29T13:58:02Z" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InTerminal {
    pub asker: Asker,
    pub on: StandsStillOn,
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
    /// These are all of them now: `{ "change": "in-terminals-changed", "in_terminals": [ … ], "terminals": "known" }`.
    InTerminalsChanged {
        in_terminals: Vec<InTerminal>,
        #[serde(default)]
        terminals: Terminals,
    },
    #[serde(other)]
    Unknown,
}

impl OpenQuestions {
    /// How many that ended a follower holds at most.
    const MOST_OVER: usize = 100;

    pub fn apply(&mut self, change: QuestionsChange) {
        match change {
            QuestionsChange::QuestionChanged { question } => {
                let key = &question.question.key;
                match self.questions.iter_mut().find(|it| it.question.key == *key) {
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
                let key = &over.question.key;
                self.questions.retain(|it| it.question.key != *key);
                match self.over.iter_mut().find(|it| it.question.key == *key) {
                    Some(known) => *known = *over,
                    None => self.over.push(*over),
                }
                let too_many = self.over.len().saturating_sub(Self::MOST_OVER);
                self.over.drain(..too_many);
            }
            QuestionsChange::InTerminalsChanged {
                in_terminals,
                terminals,
            } => {
                self.in_terminals = in_terminals;
                self.terminals = terminals;
            }
            QuestionsChange::Unknown => {}
        }
    }

    /// How the question `key` ended, when that is known.
    pub fn over(&self, key: &QuestionKey) -> Option<&Over> {
        self.over.iter().find(|it| it.question.key == *key)
    }
}
