//! Stamps: comments whose words are ready.

use std::fmt;

use komrade_text::{is_blank, several_lines};

/// What a stamp asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StampKind {
    Delete,
    /// What [`Delete`](Self::Delete) is on lines that the change took out.
    PutBack,
    Move,
    Bad,
    Overdone,
    Rename,
    Test,
    Why,
    ProveIt,
    Keep,
}

impl StampKind {
    /// What it is called where an agent reads it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Delete => "DELETE",
            Self::PutBack => "PUT BACK",
            Self::Move => "MOVE",
            Self::Bad => "BAD",
            Self::Overdone => "OVERDONE",
            Self::Rename => "RENAME",
            Self::Test => "TEST",
            Self::Why => "WHY?",
            Self::ProveIt => "PROVE IT",
            Self::Keep => "KEEP",
        }
    }

    fn sentence(self) -> &'static str {
        match self {
            Self::Delete => "Delete this, and what only it needed. Put nothing in its place.",
            Self::PutBack => "Put this back as it was. The change should not have taken it out.",
            Self::Move => {
                "This does not belong here. Move it to where it fits. If it has to stay, leave it and say why in one \
                 sentence."
            }
            Self::Bad => {
                "This is not good enough. Find out what is wrong with it, write it again, and say in one sentence what \
                 was wrong."
            }
            Self::Overdone => {
                "This is more than the task needs. Do the same with less: fewer lines, no extra layer, no case that \
                 cannot happen."
            }
            Self::Rename => {
                "The name here is wrong or unclear. Choose one that says what it is, and use it everywhere."
            }
            Self::Test => {
                "Is this tested? If it is, name the test. If not, write one that fails without it."
            }
            Self::Why => {
                "Why is this here, and why in this way? The reason may stand in the whole message of the commit that \
                 brought it (`git blame`, then `git show`), or in what calls it. Answer in a few sentences. Do not \
                 change it."
            }
            Self::ProveIt => {
                "Show that this works. Run it, and say what you ran and what came out. Change nothing."
            }
            Self::Keep => "This is right. Leave it as it is while you change the rest.",
        }
    }

    /// Where I see that it was done.
    pub(crate) fn asks_for(self) -> AsksFor {
        match self {
            Self::Why | Self::ProveIt => AsksFor::AnAnswer,
            Self::Delete
            | Self::PutBack
            | Self::Move
            | Self::Bad
            | Self::Overdone
            | Self::Rename
            | Self::Test
            | Self::Keep => AsksFor::TheCode,
        }
    }
}

/// What a stamp asks for: where I see that it was done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AsksFor {
    /// In the reply alone, so I resolve it when I read that.
    AnAnswer,
    TheCode,
}

/// A stamp on a place, with the sentence that it had when I set it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    pub kind: StampKind,
    pub sentence: String,
}

/// Why a stamp cannot have a sentence.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StampError {
    #[error("the sentence of a stamp has at most {most} characters, and this one has {given}")]
    TooLong { most: usize, given: usize },
}

impl Stamp {
    /// As many characters as its sentence has at most.
    pub const LONGEST: usize = 500;

    /// A stamp that was set before, with the sentence that it had then.
    pub fn with_sentence(kind: StampKind, sentence: String) -> Result<Self, StampError> {
        let given = sentence.chars().count();
        if given > Self::LONGEST {
            let most = Self::LONGEST;
            return Err(StampError::TooLong { most, given });
        }
        Ok(Self { kind, sentence })
    }
}

impl From<StampKind> for Stamp {
    fn from(kind: StampKind) -> Self {
        Self {
            kind,
            sentence: kind.sentence().to_owned(),
        }
    }
}

/// How I gave my words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Given {
    Typed,
    /// A name in them may be spelled wrong.
    Spoken,
}

/// Words of my own on a place. Its `Debug` does not say them.
#[derive(Clone, PartialEq, Eq)]
pub struct Words {
    text: String,
    given: Given,
}

/// Why a text is no [`Words`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WordsError {
    #[error("there are no words in it")]
    Empty,
    #[error("a comment has at most {most} characters, and this one has {given}")]
    TooLong { most: usize, given: usize },
}

impl Words {
    /// As many characters as they have at most.
    pub const LONGEST: usize = 4_000;

    pub fn new(text: &str, given: Given) -> Result<Self, WordsError> {
        let text = several_lines(text);
        if is_blank(&text) {
            return Err(WordsError::Empty);
        }
        let characters = text.chars().count();
        if characters > Self::LONGEST {
            return Err(WordsError::TooLong {
                most: Self::LONGEST,
                given: characters,
            });
        }
        Ok(Self {
            text: text.trim().to_owned(),
            given,
        })
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn given(&self) -> Given {
        self.given
    }

    /// Itself, when it is one word that code can use as a name.
    pub(crate) fn as_a_name(&self) -> Option<&str> {
        let may_start = |c: char| c.is_alphabetic() || c == '_';
        let is_name = self.text.starts_with(may_start)
            && self
                .text
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'));
        is_name.then_some(self.text.as_str())
    }
}

impl fmt::Debug for Words {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let characters = self.text.chars().count();
        write!(f, "Words({characters} characters, {:?})", self.given)
    }
}

/// What a comment says: a stamp, words of mine, or both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Says {
    Stamp(Stamp),
    Words(Words),
    Both { stamp: Stamp, words: Words },
}

impl Says {
    pub fn stamp(&self) -> Option<&Stamp> {
        match self {
            Self::Stamp(stamp) | Self::Both { stamp, .. } => Some(stamp),
            Self::Words(_) => None,
        }
    }

    pub fn words(&self) -> Option<&Words> {
        match self {
            Self::Words(words) | Self::Both { words, .. } => Some(words),
            Self::Stamp(_) => None,
        }
    }

    pub(crate) fn kind(&self) -> Option<StampKind> {
        self.stamp().map(|stamp| stamp.kind)
    }

    /// What this says, and of what it does not say, what `other` does.
    pub(crate) fn or_else(self, other: &Self) -> Self {
        match (self, other) {
            (Self::Stamp(stamp), Self::Words(words) | Self::Both { words, .. }) => Self::Both {
                stamp,
                words: words.clone(),
            },
            (Self::Words(words), Self::Stamp(stamp) | Self::Both { stamp, .. }) => Self::Both {
                stamp: stamp.clone(),
                words,
            },
            (it, _) => it,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Words {
        Words::new(text, Given::Typed).unwrap()
    }

    #[test]
    fn words_are_not_blank_and_not_too_long() {
        assert_eq!(words(" a\nb ").as_str(), "a\nb");
        assert_eq!(Words::new(" \n", Given::Typed), Err(WordsError::Empty));
        let given = Words::LONGEST + 1;
        let too_long = Words::new(&"x".repeat(given), Given::Spoken);
        let most = Words::LONGEST;
        assert_eq!(too_long, Err(WordsError::TooLong { most, given }));
    }

    #[test]
    fn a_stamp_that_comes_back_has_no_sentence_without_an_end() {
        let with = |length| Stamp::with_sentence(StampKind::Bad, "x".repeat(length));
        let most = Stamp::LONGEST;
        assert!(with(most).is_ok());
        let given = most + 1;
        assert_eq!(with(given), Err(StampError::TooLong { most, given }));
    }

    #[test]
    fn no_debug_says_my_words() {
        assert_eq!(
            format!("{:?}", words("secret")),
            "Words(6 characters, Typed)"
        );
    }

    #[test]
    fn one_word_can_be_a_name_and_a_sentence_cannot() {
        assert_eq!(words("resync_all").as_a_name(), Some("resync_all"));
        for text in ["shorter please", "2nd", "why?"] {
            assert_eq!(words(text).as_a_name(), None, "{text}");
        }
    }

    #[test]
    fn what_a_comment_does_not_say_stays_as_it_was() {
        let stamp = |kind| Says::Stamp(Stamp::from(kind));
        let old = Says::Both {
            stamp: StampKind::Bad.into(),
            words: words("old"),
        };

        let stamped = stamp(StampKind::Why).or_else(&old);
        assert_eq!(stamped.kind(), Some(StampKind::Why));
        assert_eq!(stamped.words(), Some(&words("old")));
        let said = Says::Words(words("new")).or_else(&old);
        assert_eq!(said.kind(), Some(StampKind::Bad));
        assert_eq!(said.words(), Some(&words("new")));
        assert_eq!(
            stamp(StampKind::Why).or_else(&stamp(StampKind::Bad)),
            stamp(StampKind::Why)
        );
    }
}
