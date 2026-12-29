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

/// What `lacks` says, in one line. How to say it is for a client, which knows its own words.
pub(crate) fn missing(lacks: &[Lacking]) -> String {
    let missing = lacks.iter().map(|lacking| match lacking {
        Lacking::WhatAnswersLeadTo { answers } => {
            let numbers: Vec<_> = answers.iter().map(ToString::to_string).collect();
            match numbers.as_slice() {
                [one] => format!("what answer {one} leads to"),
                several => format!("what the answers {} lead to", several.join(" and ")),
            }
        }
        Lacking::Advice => "what the asker would do".to_owned(),
        Lacking::Unknown => "something that this komrade does not know of".to_owned(),
    });
    missing.collect::<Vec<_>>().join(", and ")
}

/// Reads the parts of a question that is asked. A field in one that this build does not know is refused there: without it
/// the daemon would send another question. In a message that a client reads it is left out, so that a client that is older
/// than its daemon reads the rest.
pub(crate) mod as_asked {
    use serde::{Deserialize, Deserializer};

    use super::{Advice, Choice};
    use crate::MailText;

    #[derive(Deserialize)]
    #[serde(remote = "Choice", deny_unknown_fields)]
    struct WholeChoice {
        answer: MailText,
        #[serde(default)]
        leads_to: Option<MailText>,
    }

    /// A new kind of [`Advice`] has to be added here too, which the compiler does not say: without it, that kind is read
    /// as unknown and the question is refused.
    #[derive(Deserialize)]
    #[serde(
        remote = "Advice",
        tag = "advises",
        rename_all = "kebab-case",
        deny_unknown_fields
    )]
    enum WholeAdvice {
        Recommends {
            answer: usize,
            why: MailText,
        },
        NoPreference {
            why: MailText,
        },
        #[serde(other)]
        Unknown,
    }

    pub(crate) fn options<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<Choice>, D::Error> {
        #[derive(Deserialize)]
        struct Asked(#[serde(deserialize_with = "WholeChoice::deserialize")] Choice);

        let options = Vec::<Asked>::deserialize(from)?;
        Ok(options.into_iter().map(|Asked(choice)| choice).collect())
    }

    pub(crate) fn advice<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Advice>, D::Error> {
        #[derive(Deserialize)]
        struct Asked(#[serde(deserialize_with = "WholeAdvice::deserialize")] Advice);

        Ok(Option::<Asked>::deserialize(from)?.map(|Asked(advice)| advice))
    }
}
