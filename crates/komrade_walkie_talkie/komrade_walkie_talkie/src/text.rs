//! What a sender wrote, and the request that it came with.
//!
//! A text is cleaned where it is made, so nothing that is kept can move a cursor, colour a terminal or turn the
//! direction of writing around. It is not refused for that: the output of a test run is full of colour codes.
//! No `Debug` here says the text, so no log has it.

use std::fmt;
use std::str::FromStr;

/// `text` with every line break as `\n`, and without the control characters but that and the tab, and without those
/// that change the direction of writing.
fn cleaned(text: &str) -> String {
    text.replace("\r\n", "\n")
        .chars()
        .map(|c| match c {
            '\r' | '\u{2028}' | '\u{2029}' => '\n',
            c => c,
        })
        .filter(|c| matches!(c, '\n' | '\t') || !c.is_control())
        .filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .collect()
}

/// `text` cleaned, in one line, with nothing around it.
fn one_line(text: &str) -> String {
    let line = cleaned(text).replace(['\n', '\t'], " ");
    line.trim().to_owned()
}

/// What a sender calls one request, so that sending it again sends nothing twice.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(String);

/// Why a text is no [`RequestId`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the ID of a request is 8 to 64 characters of `a-z`, `0-9` and `-`")]
pub struct RequestIdError;

impl RequestId {
    pub fn new(id: &str) -> Result<Self, RequestIdError> {
        let is_known = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        if (8..=64).contains(&id.len()) && id.bytes().all(is_known) {
            Ok(Self(id.to_owned()))
        } else {
            Err(RequestIdError)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for RequestId {
    type Err = RequestIdError;

    fn from_str(id: &str) -> Result<Self, Self::Err> {
        Self::new(id)
    }
}

/// What a message is about, in one line.
#[derive(Clone, PartialEq, Eq)]
pub struct Subject(String);

/// Why a text is no [`Subject`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SubjectError {
    #[error("a message has a subject")]
    Empty,
    #[error(
        "a subject is at most {most} characters, and this one has {given}: the rest goes in the body"
    )]
    TooLong { most: usize, given: usize },
}

impl Subject {
    /// As many characters as a subject has at most.
    pub const LONGEST: usize = 200;

    pub fn new(text: &str) -> Result<Self, SubjectError> {
        let line = one_line(text);
        match line.chars().count() {
            0 => Err(SubjectError::Empty),
            given if given > Self::LONGEST => Err(SubjectError::TooLong {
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

impl fmt::Debug for Subject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Subject({} characters)", self.0.chars().count())
    }
}

/// What a message says below its subject, which may be nothing.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Body(String);

/// Why a text is no [`Body`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "a message is at most {most} bytes, and this one has {given}: write a longer text to a file, and send its path"
)]
pub struct BodyError {
    pub most: usize,
    pub given: usize,
}

impl Body {
    /// As many bytes as a body has at most.
    pub const LARGEST: usize = 64 * 1024;

    pub fn new(text: &str) -> Result<Self, BodyError> {
        let text = cleaned(text);
        if text.len() > Self::LARGEST {
            return Err(BodyError {
                most: Self::LARGEST,
                given: text.len(),
            });
        }
        Ok(Self(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn characters(&self) -> usize {
        self.0.chars().count()
    }

    /// The first `characters` of it.
    pub fn beginning(&self, characters: usize) -> Self {
        Self(self.0.chars().take(characters).collect())
    }
}

impl fmt::Debug for Body {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Body({} characters)", self.characters())
    }
}

/// The answers that a question gives to choose from.
#[derive(Clone, PartialEq, Eq)]
pub struct Options(Vec<String>);

/// Why some texts are no [`Options`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OptionsError {
    #[error("a question has 2 to {most} answers to choose from, and this one has {given}")]
    Count { most: usize, given: usize },
    #[error("an answer to choose from is not empty")]
    Empty,
    #[error("an answer to choose from is at most {most} characters, and one has {given}")]
    TooLong { most: usize, given: usize },
}

impl Options {
    /// As many answers as there are to choose from at most.
    pub const MOST: usize = 8;

    /// As many characters as one of them has at most.
    pub const LONGEST: usize = 80;

    pub fn new<T: AsRef<str>>(options: &[T]) -> Result<Self, OptionsError> {
        if !(2..=Self::MOST).contains(&options.len()) {
            return Err(OptionsError::Count {
                most: Self::MOST,
                given: options.len(),
            });
        }
        let options = options.iter().map(|option| {
            let line = one_line(option.as_ref());
            match line.chars().count() {
                0 => Err(OptionsError::Empty),
                given if given > Self::LONGEST => Err(OptionsError::TooLong {
                    most: Self::LONGEST,
                    given,
                }),
                _ => Ok(line),
            }
        });
        options.collect::<Result<_, _>>().map(Self)
    }

    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }
}

impl fmt::Debug for Options {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Options({})", self.0.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_moves_a_cursor_or_turns_the_text_around_is_dropped() {
        let body =
            Body::new("\u{1b}[31mred\u{7}\r\nnext\u{202e}\u{2066}\ttab\u{85}\rlast").unwrap();

        assert_eq!(body.as_str(), "[31mred\nnext\ttab\nlast");
    }

    #[test]
    fn a_subject_is_one_line_that_is_not_empty() {
        let subject = Subject::new(" The port\r\nis\t7001 \n").unwrap();
        assert_eq!(subject.as_str(), "The port is 7001");

        for empty in ["", " \n\t", "\u{1b}\u{202e}"] {
            assert_eq!(Subject::new(empty), Err(SubjectError::Empty));
        }
        assert!(Subject::new(&"é".repeat(200)).is_ok());
        assert_eq!(
            Subject::new(&"é".repeat(201)),
            Err(SubjectError::TooLong {
                most: 200,
                given: 201
            })
        );
    }

    #[test]
    fn a_body_may_be_empty_and_has_a_largest_size() {
        assert_eq!(Body::new(""), Ok(Body::default()));
        assert!(Body::new(&"a".repeat(65_536)).is_ok());
        assert_eq!(
            Body::new(&"a".repeat(65_537)),
            Err(BodyError {
                most: 65_536,
                given: 65_537
            })
        );
        assert_eq!(Body::new("één").unwrap().beginning(2).as_str(), "éé");
    }

    #[test]
    fn a_question_has_two_to_eight_answers_to_choose_from() {
        let options = Options::new(&["release/0.19", " main\n"]).unwrap();
        assert_eq!(options.iter().collect::<Vec<_>>(), ["release/0.19", "main"]);

        for given in [0, 1, 9] {
            assert_eq!(
                Options::new(&vec!["yes"; given]),
                Err(OptionsError::Count { most: 8, given })
            );
        }
        assert_eq!(Options::new(&["yes", " "]), Err(OptionsError::Empty));
        assert_eq!(
            Options::new(&["yes".to_owned(), "n".repeat(81)]),
            Err(OptionsError::TooLong {
                most: 80,
                given: 81
            })
        );
    }

    #[test]
    fn a_request_id_is_short_and_plain() {
        assert_eq!(RequestId::new("r-8f2k1q9z").unwrap().as_str(), "r-8f2k1q9z");
        for id in [
            "r-8f2k1",
            "R-8F2K1Q9Z",
            "r 8f2k1q9z",
            "r-8f2k1q9é",
            &"r".repeat(65),
        ] {
            assert_eq!(RequestId::new(id), Err(RequestIdError), "`{id}`");
        }
    }

    #[test]
    fn no_debug_says_what_was_written() {
        let texts = format!(
            "{:?} {:?} {:?}",
            Subject::new("secret").unwrap(),
            Body::new("secret").unwrap(),
            Options::new(&["secret", "secret"]).unwrap()
        );

        assert_eq!(texts, "Subject(6 characters) Body(6 characters) Options(2)");
    }
}
