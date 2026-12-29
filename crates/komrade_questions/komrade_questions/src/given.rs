//! What was answered.

use std::collections::BTreeSet;
use std::fmt;

use komrade_text::{is_blank, several_lines};

use crate::asked::{Part, Parts, Pick};

/// What I say to a question in my own words. It is refused when it is too long, and never cut.
#[derive(Clone, PartialEq, Eq)]
pub struct OwnWords(String);

/// Why a text is no [`OwnWords`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OwnWordsError {
    #[error("an answer in your own words has words")]
    Empty,
    #[error("an answer is at most {most} characters, and this one has {given}")]
    TooLong { most: usize, given: usize },
}

impl OwnWords {
    pub const LONGEST: usize = 8_000;

    pub fn new(text: &str) -> Result<Self, OwnWordsError> {
        let words = several_lines(text);
        if is_blank(&words) {
            return Err(OwnWordsError::Empty);
        }
        let words = words.trim().to_owned();
        match words.chars().count() {
            given if given > Self::LONGEST => Err(OwnWordsError::TooLong {
                most: Self::LONGEST,
                given,
            }),
            _ => Ok(Self(words)),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for OwnWords {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "OwnWords({} bytes)", self.0.len())
    }
}

/// What was answered to one part: some of its answers by their numbers, own words, or both.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PartGiven {
    pub answers: BTreeSet<usize>,
    pub words: Option<OwnWords>,
}

impl PartGiven {
    /// The answers in their order, and then the own words.
    fn text(&self, asked: &Part) -> String {
        let chosen = self.answers.iter();
        let chosen = chosen.filter_map(|number| asked.choices().get(number.checked_sub(1)?));
        let chosen = chosen.map(|it| it.answer().as_str());
        let words = self.words.as_ref().map(OwnWords::as_str);
        chosen.chain(words).collect::<Vec<_>>().join(", ")
    }
}

/// What was answered, for each part of a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Given(Vec<PartGiven>);

/// Why something is no answer to a question. Parts and answers are named by their numbers.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotGivenError {
    #[error("the question has {asked} parts, and {given} are answered")]
    Parts { asked: usize, given: usize },
    #[error("part {part} is not answered")]
    Nothing { part: usize },
    #[error("part {part} has no answer {answer}: it has {of}")]
    NoSuchAnswer {
        part: usize,
        answer: usize,
        of: usize,
    },
    #[error("part {part} takes one answer, and {given} are given")]
    OneAnswer { part: usize, given: usize },
}

impl Given {
    /// What is `given` to `asked`, for each part of it in turn.
    pub fn to(asked: &Parts, given: Vec<PartGiven>) -> Result<Self, NotGivenError> {
        if asked.iter().len() != given.len() {
            return Err(NotGivenError::Parts {
                asked: asked.iter().len(),
                given: given.len(),
            });
        }
        for (part, (asked, given)) in (1..).zip(asked.iter().zip(&given)) {
            if given.answers.is_empty() && given.words.is_none() {
                return Err(NotGivenError::Nothing { part });
            }
            let of = asked.choices().len();
            let unknown = given.answers.iter().find(|it| !(1..=of).contains(*it));
            if let Some(answer) = unknown.copied() {
                return Err(NotGivenError::NoSuchAnswer { part, answer, of });
            }
            if asked.pick() == Pick::One && given.answers.len() > 1 {
                return Err(NotGivenError::OneAnswer {
                    part,
                    given: given.answers.len(),
                });
            }
        }
        Ok(Self(given))
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &PartGiven> {
        self.0.iter()
    }

    /// Whether a dialog that asks `asked` says the same with both. It says an answer as text alone, so own words that are one
    /// of its answers come back as that answer.
    pub fn reads_as(&self, other: &Self, asked: &Parts) -> bool {
        let reads = |given: &Self| -> Vec<String> {
            let parts = asked.iter().zip(given.iter());
            parts.map(|(part, given)| given.text(part)).collect()
        };
        reads(self) == reads(other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asked::Choice;

    fn asked() -> Parts {
        let choices = |answers: &[&str]| answers.iter().map(|it| Choice::new(it, None)).collect();
        let size = Part::new("Which size?", None, choices(&["S", "L"]), None, Pick::One);
        let more = choices(&["cheese", "olives", "ham"]);
        let more = Part::new("What on it?", None, more, None, Pick::Several);
        Parts::new(vec![size, more]).unwrap()
    }

    fn given(answers: &[usize], words: Option<&str>) -> PartGiven {
        PartGiven {
            answers: answers.iter().copied().collect(),
            words: words.map(|it| OwnWords::new(it).unwrap()),
        }
    }

    #[test]
    fn each_part_is_answered_by_numbers_or_words_or_both() {
        for (size, more) in [
            (given(&[1], None), given(&[1, 3], None)),
            (given(&[], Some("M")), given(&[2], Some("and basil"))),
        ] {
            assert!(Given::to(&asked(), vec![size, more]).is_ok());
        }
    }

    #[test]
    fn an_answer_that_no_part_gives_is_refused() {
        let size = || given(&[1], None);
        for (all, expected) in [
            (vec![size()], NotGivenError::Parts { asked: 2, given: 1 }),
            (
                vec![size(), PartGiven::default()],
                NotGivenError::Nothing { part: 2 },
            ),
            (
                vec![given(&[3], None), size()],
                NotGivenError::NoSuchAnswer {
                    part: 1,
                    answer: 3,
                    of: 2,
                },
            ),
            (
                vec![given(&[1, 2], None), size()],
                NotGivenError::OneAnswer { part: 1, given: 2 },
            ),
        ] {
            assert_eq!(Given::to(&asked(), all), Err(expected));
        }
    }

    #[test]
    fn own_words_are_refused_when_they_are_blank_or_too_long() {
        assert_eq!(OwnWords::new(" \n"), Err(OwnWordsError::Empty));
        let long = "a".repeat(OwnWords::LONGEST + 1);
        assert!(matches!(
            OwnWords::new(&long),
            Err(OwnWordsError::TooLong { given: 8_001, .. })
        ));
    }

    #[test]
    fn own_words_that_are_an_answer_read_as_that_answer() {
        let answers = |size, more| Given::to(&asked(), vec![size, more]).unwrap();
        let sent = answers(given(&[], Some("L")), given(&[1], Some("olives")));
        let ended = answers(given(&[2], None), given(&[1, 2], None));
        assert!(sent.reads_as(&ended, &asked()));
        let another = answers(given(&[1], None), given(&[1, 2], None));
        assert!(!sent.reads_as(&another, &asked()));
    }
}
