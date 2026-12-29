//! What a question says next to its words, so that whoever is asked can decide on it.
//!
//! All of it is what the asker says, and proves nothing: only its form is looked at here. No `Debug` says a text, as in
//! the module `text`.

use std::fmt;

use komrade_text::{one_line, printed_length};

/// What a question says next to its words. Each part of it may be missing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Asks {
    choices: Option<Choices>,
    advice: Option<Advice>,
    undoing: Option<Undoing>,
    holds_up: Option<HoldsUp>,
    as_it_is: Option<Why>,
}

/// Why the parts of a question do not go together.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AsksError {
    #[error(
        "a question without answers to choose from recommends none: what you would do goes in the body"
    )]
    NothingToRecommend,
    #[error("answer {answer} is recommended, and there are {given}")]
    NoSuchAnswer { answer: usize, given: usize },
    #[error(
        "a question goes as it is when an answer does not say what it leads to, and here none is left without"
    )]
    NothingIsMissing,
}

/// What somebody who was not there cannot tell from a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lacking {
    /// What these answers lead to, by their numbers.
    WhatAnswersLeadTo { answers: Vec<usize> },
    /// Which answer the asker would take, or why they recommend none.
    Advice,
}

impl Asks {
    pub fn new(
        choices: Option<Choices>,
        advice: Option<Advice>,
        undoing: Option<Undoing>,
        holds_up: Option<HoldsUp>,
        as_it_is: Option<Why>,
    ) -> Result<Self, AsksError> {
        if let Some(Advice::Recommends { answer, .. }) = &advice {
            let given = choices.as_ref().map(|it| it.iter().count());
            let given = given.ok_or(AsksError::NothingToRecommend)?;
            if !(1..=given).contains(answer) {
                return Err(AsksError::NoSuchAnswer {
                    answer: *answer,
                    given,
                });
            }
        }
        let is_unsaid = choices.as_ref().is_some_and(|it| !it.unsaid().is_empty());
        if as_it_is.is_some() && !is_unsaid {
            return Err(AsksError::NothingIsMissing);
        }
        Ok(Self {
            choices,
            advice,
            undoing,
            holds_up,
            as_it_is,
        })
    }

    /// A question that gives these answers to choose from, and says nothing else.
    pub fn choosing(choices: Choices) -> Self {
        Self {
            choices: Some(choices),
            ..Self::default()
        }
    }

    pub fn choices(&self) -> Option<&Choices> {
        self.choices.as_ref()
    }

    pub fn advice(&self) -> Option<&Advice> {
        self.advice.as_ref()
    }

    pub fn undoing(&self) -> Option<Undoing> {
        self.undoing
    }

    pub fn holds_up(&self) -> Option<&HoldsUp> {
        self.holds_up.as_ref()
    }

    /// Why the asker cannot say what each answer leads to.
    pub fn as_it_is(&self) -> Option<&Why> {
        self.as_it_is.as_ref()
    }

    /// What is missing for somebody who has not seen the work. A question that gives no answers to choose from lacks
    /// nothing.
    pub fn lacks(&self) -> Vec<Lacking> {
        let Some(choices) = &self.choices else {
            return Vec::new();
        };
        let mut lacks = Vec::new();
        let answers = choices.unsaid();
        if !answers.is_empty() && self.as_it_is.is_none() {
            lacks.push(Lacking::WhatAnswersLeadTo { answers });
        }
        if self.advice.is_none() {
            lacks.push(Lacking::Advice);
        }
        lacks
    }

    /// As many characters as it takes at most where it is read.
    pub(crate) fn printed(&self) -> usize {
        /// The line of komrade that stands before a part, and what is around a text in JSON.
        const AROUND_A_PART: usize = 120;
        if *self == Self::default() {
            return 0;
        }
        let choices = self.choices.iter().flat_map(Choices::iter);
        let choices = choices.map(|it| {
            AROUND_A_PART + printed_length(it.answer()) + it.leads_to().map_or(0, printed_length)
        });
        let whys = [
            self.advice.as_ref().map(|it| it.why().as_str()),
            self.holds_up.as_ref().map(HoldsUp::as_str),
            self.as_it_is.as_ref().map(Why::as_str),
        ];
        let whys = whys.into_iter().flatten();
        let undoing = self.undoing.map_or(0, |_| AROUND_A_PART);
        let whys = whys.map(|it| AROUND_A_PART + printed_length(it));
        AROUND_A_PART + choices.sum::<usize>() + whys.sum::<usize>() + undoing
    }
}

/// One answer to choose from.
#[derive(Clone, PartialEq, Eq)]
pub struct Choice {
    answer: String,
    leads_to: Option<String>,
}

impl Choice {
    /// As many characters as an answer has at most.
    pub const LONGEST: usize = 80;

    /// As many characters as what it leads to has at most.
    pub const LEADS_TO_LONGEST: usize = 200;

    pub fn answer(&self) -> &str {
        &self.answer
    }

    /// What happens when it is taken, for whoever is asked.
    pub fn leads_to(&self) -> Option<&str> {
        self.leads_to.as_deref()
    }
}

/// The answers that a question gives to choose from, each once. Their numbers count from 1.
#[derive(Clone, PartialEq, Eq)]
pub struct Choices(Vec<Choice>);

/// Why some texts are no [`Choices`]. An answer is named by its number, because the text may be a secret.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChoicesError {
    #[error(
        "a question has 2 to {most} answers to choose from, and this one has {given}: ask one thing at a time, or give none for an answer in other words"
    )]
    Count { most: usize, given: usize },
    #[error("answer {number} is empty")]
    Empty { number: usize },
    #[error(
        "answer {number} is at most {most} characters, and has {given}: what it leads to is said next to it"
    )]
    TooLong {
        number: usize,
        most: usize,
        given: usize,
    },
    #[error("what answer {number} leads to is at most {most} characters, and has {given}")]
    LeadsToTooLong {
        number: usize,
        most: usize,
        given: usize,
    },
    #[error("answers {first} and {second} are the same")]
    Same { first: usize, second: usize },
}

impl Choices {
    /// As many answers as there are to choose from at most.
    pub const MOST: usize = 8;

    /// Each answer with what it leads to. One of which that is blank does not say it.
    pub fn new<T: AsRef<str>>(choices: &[(T, Option<T>)]) -> Result<Self, ChoicesError> {
        if !(2..=Self::MOST).contains(&choices.len()) {
            return Err(ChoicesError::Count {
                most: Self::MOST,
                given: choices.len(),
            });
        }
        let mut made: Vec<Choice> = Vec::new();
        for (number, (answer, leads_to)) in (1..).zip(choices) {
            let answer = one_line(answer.as_ref());
            let leads_to = leads_to.as_ref().map(|it| one_line(it.as_ref()));
            let leads_to = leads_to.filter(|it| !it.is_empty());
            match answer.chars().count() {
                0 => return Err(ChoicesError::Empty { number }),
                given if given > Choice::LONGEST => {
                    return Err(ChoicesError::TooLong {
                        number,
                        most: Choice::LONGEST,
                        given,
                    });
                }
                _ => {}
            }
            let given = leads_to.as_ref().map_or(0, |it| it.chars().count());
            if given > Choice::LEADS_TO_LONGEST {
                return Err(ChoicesError::LeadsToTooLong {
                    number,
                    most: Choice::LEADS_TO_LONGEST,
                    given,
                });
            }
            if let Some(first) = made.iter().position(|it| it.answer == answer) {
                return Err(ChoicesError::Same {
                    first: first + 1,
                    second: number,
                });
            }
            made.push(Choice { answer, leads_to });
        }
        Ok(Self(made))
    }

    pub fn iter(&self) -> impl Iterator<Item = &Choice> {
        self.0.iter()
    }

    /// The numbers of those that do not say what they lead to.
    fn unsaid(&self) -> Vec<usize> {
        let numbered = (1..).zip(&self.0);
        let unsaid = numbered.filter(|(_, it)| it.leads_to.is_none());
        unsaid.map(|(number, _)| number).collect()
    }
}

/// What the asker would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Advice {
    Recommends {
        /// The number of the answer.
        answer: usize,
        why: Why,
    },
    /// They have a reason to recommend none.
    NoPreference { why: Why },
}

impl Advice {
    pub fn why(&self) -> &Why {
        match self {
            Self::Recommends { why, .. } | Self::NoPreference { why } => why,
        }
    }
}

/// Whether what is decided can be turned round, as the asker sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Undoing {
    CanBeUndone,
    Final,
}

/// A reason, in one line.
#[derive(Clone, PartialEq, Eq)]
pub struct Why(String);

/// Why a text is no [`Why`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WhyError {
    #[error("a reason has words")]
    Empty,
    #[error("a reason is at most {most} characters, and this one has {given}")]
    TooLong { most: usize, given: usize },
}

impl Why {
    pub const LONGEST: usize = 300;

    pub fn new(text: &str) -> Result<Self, WhyError> {
        let line = one_line(text);
        match line.chars().count() {
            0 => Err(WhyError::Empty),
            given if given > Self::LONGEST => Err(WhyError::TooLong {
                most: Self::LONGEST,
                given,
            }),
            _ => Ok(Self(line)),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What else waits for the answer, in one line.
#[derive(Clone, PartialEq, Eq)]
pub struct HoldsUp(String);

/// Why a text is no [`HoldsUp`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HoldsUpError {
    #[error("what waits for the answer has words")]
    Empty,
    #[error("what waits for the answer is at most {most} characters, and has {given}")]
    TooLong { most: usize, given: usize },
}

impl HoldsUp {
    pub const LONGEST: usize = 200;

    pub fn new(text: &str) -> Result<Self, HoldsUpError> {
        let line = one_line(text);
        match line.chars().count() {
            0 => Err(HoldsUpError::Empty),
            given if given > Self::LONGEST => Err(HoldsUpError::TooLong {
                most: Self::LONGEST,
                given,
            }),
            _ => Ok(Self(line)),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Choice({} characters)", self.answer.chars().count())
    }
}

impl fmt::Debug for Choices {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Choices({})", self.0.len())
    }
}

impl fmt::Debug for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Why({} characters)", self.0.chars().count())
    }
}

impl fmt::Debug for HoldsUp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HoldsUp({} characters)", self.0.chars().count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choices(leads_to: [Option<&str>; 2]) -> Option<Choices> {
        let [release, main] = leads_to;
        Some(Choices::new(&[("release/0.19", release), ("main", main)]).unwrap())
    }

    fn why() -> Why {
        Why::new("two customers lost data").unwrap()
    }

    fn recommends(answer: usize) -> Option<Advice> {
        Some(Advice::Recommends { answer, why: why() })
    }

    #[test]
    fn a_question_lacks_what_nobody_can_tell_who_was_not_there() {
        let said = [Some("ships on Friday"), Some("ships with the bug")];
        let unsaid = Lacking::WhatAnswersLeadTo { answers: vec![2] };
        let none = Some(Advice::NoPreference { why: why() });
        for (choices, advice, as_it_is, lacks) in [
            (None, None, None, vec![]),
            (choices(said), recommends(1), None, vec![]),
            (choices(said), none.clone(), None, vec![]),
            (choices(said), None, None, vec![Lacking::Advice]),
            (
                choices([Some("ships on Friday"), Some(" ")]),
                None,
                None,
                vec![unsaid.clone(), Lacking::Advice],
            ),
            (
                choices([Some("ships on Friday"), None]),
                none,
                None,
                vec![unsaid],
            ),
            // The reason is for what the answers lead to alone.
            (choices([None, None]), recommends(2), Some(why()), vec![]),
            (
                choices([None, None]),
                None,
                Some(why()),
                vec![Lacking::Advice],
            ),
        ] {
            let asks = Asks::new(choices, advice, None, None, as_it_is).unwrap();
            assert_eq!(asks.lacks(), lacks, "{asks:?}");
        }
    }

    #[test]
    fn the_parts_of_a_question_go_together() {
        let said = [Some("ships on Friday"), Some("ships with the bug")];
        for (choices, advice, as_it_is, error) in [
            (None, recommends(1), None, AsksError::NothingToRecommend),
            (
                choices(said),
                recommends(3),
                None,
                AsksError::NoSuchAnswer {
                    answer: 3,
                    given: 2,
                },
            ),
            (
                choices(said),
                recommends(0),
                None,
                AsksError::NoSuchAnswer {
                    answer: 0,
                    given: 2,
                },
            ),
            (
                choices(said),
                recommends(1),
                Some(why()),
                AsksError::NothingIsMissing,
            ),
            (None, None, Some(why()), AsksError::NothingIsMissing),
        ] {
            assert_eq!(Asks::new(choices, advice, None, None, as_it_is), Err(error));
        }
    }

    #[test]
    fn the_answers_to_choose_from_are_a_few_short_ones_and_each_is_there_once() {
        let of = |choices: &[(&str, Option<&str>)]| Choices::new(choices);
        let kept = of(&[(" main\n", Some("no\u{200b} port")), ("release/0.19", None)]).unwrap();
        let kept: Vec<_> = kept.iter().map(|it| (it.answer(), it.leads_to())).collect();
        assert_eq!(kept, [("main", Some("no port")), ("release/0.19", None)]);

        for given in [0, 1, 9] {
            let texts: Vec<_> = (0..given).map(|it| (it.to_string(), None)).collect();
            assert_eq!(
                Choices::new(&texts),
                Err(ChoicesError::Count { most: 8, given })
            );
        }
        assert_eq!(
            of(&[("yes", None), ("\u{2800}", None)]),
            Err(ChoicesError::Empty { number: 2 })
        );
        assert_eq!(
            of(&[("yes", None), (&"n".repeat(81), None)]),
            Err(ChoicesError::TooLong {
                number: 2,
                most: 80,
                given: 81
            })
        );
        assert_eq!(
            of(&[("yes", Some(&"n".repeat(201))), ("no", None)]),
            Err(ChoicesError::LeadsToTooLong {
                number: 1,
                most: 200,
                given: 201
            })
        );
        assert_eq!(
            of(&[("yes", None), ("no", None), ("yes ", Some("other"))]),
            Err(ChoicesError::Same {
                first: 1,
                second: 3
            })
        );
    }

    #[test]
    fn a_reason_and_what_waits_are_one_line_and_no_debug_says_a_text() {
        assert_eq!(Why::new(" \n"), Err(WhyError::Empty));
        assert_eq!(HoldsUp::new("\u{200b}"), Err(HoldsUpError::Empty));
        assert_eq!(
            Why::new(&"a".repeat(301)),
            Err(WhyError::TooLong {
                most: 300,
                given: 301
            })
        );
        assert_eq!(
            HoldsUp::new(&"a".repeat(201)),
            Err(HoldsUpError::TooLong {
                most: 200,
                given: 201
            })
        );

        let secret = Why::new("a\nsecret").unwrap();
        assert_eq!(secret.as_str(), "a secret");
        let asks = Asks::new(
            Some(Choices::new(&[("secret", None), ("no", Some("secret"))]).unwrap()),
            Some(Advice::Recommends {
                answer: 1,
                why: secret.clone(),
            }),
            Some(Undoing::Final),
            Some(HoldsUp::new("secret").unwrap()),
            Some(secret),
        );
        let said = format!("{:?}", asks.unwrap());
        assert!(!said.contains("secret"), "{said}");
    }
}
