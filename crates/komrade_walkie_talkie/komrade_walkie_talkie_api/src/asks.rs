//! What a question says next to its words. All of it is what the asker says, and proves nothing.

use serde::{Deserialize, Serialize};

use crate::MailText;

/// Each part is missing when the question does not say it.
///
/// `{ "options": [{ "answer": "main", "leads_to": "…" }, { "answer": "release/0.19" }], "advice": { "advises":
/// "recommends", "answer": 1, "why": "…" }, "undoing": "final", "holds_up": "…", "as_it_is": "…" }`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asks {
    /// The answers to choose from. Their numbers count from 1.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<Choice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advice: Option<Advice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undoing: Option<Undoing>,
    /// What else waits for the answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holds_up: Option<MailText>,
    /// Why the asker cannot say what each answer leads to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_it_is: Option<MailText>,
}

/// One answer to choose from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub answer: MailText,
    /// What happens when it is taken, for whoever is asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leads_to: Option<MailText>,
}

/// What the asker would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "advises", rename_all = "kebab-case")]
pub enum Advice {
    Recommends {
        /// The number of the answer.
        answer: usize,
        why: MailText,
    },
    /// They have a reason to recommend none.
    NoPreference { why: MailText },
    /// Something that a later version tells of.
    #[serde(other)]
    Unknown,
}

/// Whether what is decided can be turned round, as the asker sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Undoing {
    CanBeUndone,
    Final,
    /// Something that a later version tells of.
    #[serde(other)]
    Unknown,
}

/// What a question lacks for somebody who has not seen the work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "lacking", rename_all = "kebab-case")]
pub enum Lacking {
    /// What these answers lead to, by their numbers.
    WhatAnswersLeadTo { answers: Vec<usize> },
    /// Which answer the asker would take, or why they recommend none.
    Advice,
    /// Something that a later version asks for.
    #[serde(other)]
    Unknown,
}

/// What is missing, and how to say it.
pub(crate) fn goes_back(lacks: &[Lacking]) -> String {
    let mut lines = vec![
        "the user reads it in a list, without your context, and cannot tell from it".to_owned(),
    ];
    lines.extend(lacks.iter().map(|lacking| {
        match lacking {
            Lacking::WhatAnswersLeadTo { answers } => {
                let numbers: Vec<_> = answers.iter().map(ToString::to_string).collect();
                let which = match numbers.as_slice() {
                    [one] => format!("answer {one} leads"),
                    several => format!("the answers {} lead", several.join(", ")),
                };
                format!(
                    "- what {which} to: `--option '<answer>: <what happens then>'`, or \
                 `--as-it-is '<why you cannot say>'`"
                )
            }
            Lacking::Advice => "- what you would do: `--recommend '<answer>: <why>'`, or \
                            `--no-recommendation '<why>'`"
                .to_owned(),
            Lacking::Unknown => "- something that this komrade does not know of".to_owned(),
        }
    }));
    lines.push("Say it and ask again".to_owned());
    lines.join("\n")
}
