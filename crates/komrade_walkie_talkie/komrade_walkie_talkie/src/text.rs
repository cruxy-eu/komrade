//! What a sender wrote, and the request that it came with.
//!
//! A text is cleaned where it is made, by `komrade_text`, so nothing that is kept can move a cursor, colour a terminal or
//! turn the direction of writing around.
//! No `Debug` here says the text, so no log has it.

use std::fmt;
use std::str::FromStr;

use komrade_text::{is_blank, one_line, several_lines};

use crate::asks::Why;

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

/// A question as it was typed, as the subject and the body of its message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub(crate) subject: Subject,
    pub(crate) body: Body,
}

/// Why a text is no [`Question`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QuestionError {
    #[error("a question has words")]
    Empty,
    #[error("{error}")]
    TooLong { error: BodyError },
    /// It has a body, and is no subject.
    #[error("{error}")]
    NotASubject { error: SubjectError },
    #[error("{error}")]
    BodyTooLong { error: BodyError },
}

impl Question {
    /// `text` as the subject of `body`, or `text` [alone](Self::new) when that says nothing.
    pub fn with_body(text: &str, body: &str) -> Result<Self, QuestionError> {
        let body = Body::new(body).map_err(|error| QuestionError::BodyTooLong { error })?;
        if one_line(body.as_str()).is_empty() {
            return Self::new(text);
        }
        let subject = Subject::new(text).map_err(|error| QuestionError::NotASubject { error })?;
        Ok(Self { subject, body })
    }

    /// The first line of `text` is the subject, and all of it is the body when it says more.
    pub fn new(text: &str) -> Result<Self, QuestionError> {
        let body = Body::new(text.trim()).map_err(|error| QuestionError::TooLong { error })?;
        let mut lines = body.as_str().lines().map(one_line);
        let first = lines
            .find(|line| !line.is_empty())
            .ok_or(QuestionError::Empty)?;
        let subject: String = first.chars().take(Subject::LONGEST).collect();
        let subject = Subject::new(&subject).map_err(|_| QuestionError::Empty)?;
        let says_more = one_line(body.as_str()) != subject.as_str();
        Ok(Self {
            subject,
            body: if says_more { body } else { Body::default() },
        })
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
        let text = several_lines(text);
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

    /// The beginning of it that takes `most` characters where it is read, and all of it when it takes no more.
    pub fn beginning(&self, most: usize) -> Self {
        Self(komrade_text::beginning(&self.0, most).to_owned())
    }
}

impl fmt::Debug for Body {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Body({} characters)", self.characters())
    }
}

/// What a reply says, which is never nothing: a reply has no subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyBody(Body);

/// Why a text is no [`ReplyBody`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReplyBodyError {
    #[error("a reply has words")]
    Empty,
    #[error("{error}")]
    TooLong { error: BodyError },
}

impl ReplyBody {
    pub fn new(text: &str) -> Result<Self, ReplyBodyError> {
        let body = Body::new(text).map_err(|error| ReplyBodyError::TooLong { error })?;
        if is_blank(body.as_str()) {
            return Err(ReplyBodyError::Empty);
        }
        Ok(Self(body))
    }

    pub fn as_body(&self) -> &Body {
        &self.0
    }
}

/// A reason is shorter than a body may be.
impl From<Why> for Body {
    fn from(why: Why) -> Self {
        Self(why.as_str().to_owned())
    }
}

impl From<ReplyBody> for Body {
    fn from(reply: ReplyBody) -> Self {
        reply.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_has_words() {
        for empty in ["", " \n\t", "\u{1b}\u{202e}", "\u{ffa0}", "\u{2800}"] {
            assert_eq!(ReplyBody::new(empty), Err(ReplyBodyError::Empty));
        }
        let words = ReplyBody::new("\u{1b}[1mYes\n").unwrap();
        assert_eq!(Body::from(words).as_str(), "[1mYes\n");
        assert!(matches!(
            ReplyBody::new(&"a".repeat(65_537)),
            Err(ReplyBodyError::TooLong { .. })
        ));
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
    fn the_first_line_of_a_question_is_its_subject() {
        let asked = |text: &str| {
            let asked = Question::new(text).unwrap();
            (asked.subject.0, asked.body.0)
        };
        let split = |subject: &str, body: &str| (subject.to_owned(), body.to_owned());

        assert_eq!(asked(" Which base?\n"), split("Which base?", ""));
        assert_eq!(
            asked("\nWhich base?\n\nRelease or main?\n"),
            split("Which base?", "Which base?\n\nRelease or main?")
        );
        let long = "é".repeat(201);
        assert_eq!(asked(&long), split(&"é".repeat(200), &long));
        for empty in ["", " \n\t\n", "\u{1b}\u{202e}"] {
            assert_eq!(Question::new(empty), Err(QuestionError::Empty));
        }
        assert!(matches!(
            Question::new(&"a".repeat(65_537)),
            Err(QuestionError::TooLong { .. })
        ));
    }

    #[test]
    fn a_question_with_a_body_is_its_subject_and_a_body_that_says_nothing_is_none() {
        let long = "é".repeat(201);
        let asked = Question::with_body("Which\nbase?", "Release\nor main?").unwrap();

        assert_eq!(asked.subject.0, "Which base?");
        assert_eq!(asked.body.0, "Release\nor main?");
        for nothing in ["", " \n", "\u{202e}"] {
            assert_eq!(
                Question::with_body(&long, nothing),
                Question::new(&long),
                "{nothing:?}"
            );
        }
        assert!(matches!(
            Question::with_body(&long, "more"),
            Err(QuestionError::NotASubject {
                error: SubjectError::TooLong { .. }
            })
        ));
        assert!(matches!(
            Question::with_body("Which base?", &"a".repeat(65_537)),
            Err(QuestionError::BodyTooLong { .. })
        ));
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
            "{:?} {:?}",
            Subject::new("secret").unwrap(),
            Body::new("secret").unwrap()
        );

        assert_eq!(texts, "Subject(6 characters) Body(6 characters)");
    }
}
