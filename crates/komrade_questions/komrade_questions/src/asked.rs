//! What is asked. All of it is what an agent says, and is only shown.

use std::fmt;

use komrade_kernel::{ItemNumber, Repository, TicketKey};
use komrade_text::{is_blank, one_line, several_lines};

/// What somebody wants of me.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// An answer, chosen or in my own words.
    Choice(Parts),
}

/// Something that a question refers to. It is kept with the question as a value, so it is still there when its workspace is
/// gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionRef {
    PullRequest {
        repository: Repository,
        number: ItemNumber,
    },
    /// As its asker names it.
    Ticket { key: TicketKey },
}

/// Where a question can be answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnsweredWhere {
    /// In komrade, and in the terminal of its agent as well.
    Here,
    /// Alone: its answers cannot be told apart, or nobody would take an answer from here.
    InItsTerminal,
}

/// A text to be shown, cleaned, and cut when it is longer than there is room for. A question is never refused for the
/// length of a text: it would be lost.
#[derive(Clone, PartialEq, Eq)]
pub struct Line {
    text: String,
    is_whole: bool,
}

impl Line {
    fn cut(text: String, most: usize) -> Self {
        match text.char_indices().nth(most) {
            None => Self {
                text,
                is_whole: true,
            },
            Some((end, _)) => Self {
                text: format!("{}…", &text[..end]),
                is_whole: false,
            },
        }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Whether nothing of it was cut off.
    pub fn is_whole(&self) -> bool {
        self.is_whole
    }
}

impl fmt::Debug for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Line({} bytes)", self.text.len())
    }
}

/// One answer to choose from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub(crate) answer: Line,
    pub(crate) leads_to: Option<Line>,
}

impl Choice {
    pub const LONGEST: usize = 200;
    /// Long enough for a sketch of some 60 lines of code, which is set next to that of another answer.
    pub const LEADS_TO_LONGEST: usize = 4_000;

    pub fn new(answer: &str, leads_to: Option<&str>) -> Self {
        Self {
            answer: Line::cut(one_line(answer), Self::LONGEST),
            leads_to: leads_to.and_then(|it| said_in_lines(it, Self::LEADS_TO_LONGEST)),
        }
    }

    pub fn answer(&self) -> &Line {
        &self.answer
    }

    /// What happens when it is taken, in one line or more.
    pub fn leads_to(&self) -> Option<&Line> {
        self.leads_to.as_ref()
    }
}

/// What the asker would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Advice {
    Recommends {
        /// The number of the answer.
        answer: usize,
        /// A dialog does not say it.
        why: Option<Line>,
    },
    /// It recommends none, which an honest asker says.
    Nothing { why: Line },
}

impl Advice {
    pub const WHY_LONGEST: usize = 4_000;

    pub fn recommends(answer: usize, why: Option<&str>) -> Self {
        Self::Recommends {
            answer,
            why: why.and_then(|it| said_in_lines(it, Self::WHY_LONGEST)),
        }
    }

    /// `None` without a reason: then nothing was said.
    pub fn nothing(why: &str) -> Option<Self> {
        said_in_lines(why, Self::WHY_LONGEST).map(|why| Self::Nothing { why })
    }
}

/// `text` with its lines, when it says something. Its first line keeps its indent, which may be that of code.
fn said_in_lines(text: &str, most: usize) -> Option<Line> {
    let text = several_lines(text);
    let says = text.find(|it: char| !it.is_whitespace())?;
    let start = text[..says].rfind('\n').map_or(0, |at| at + 1);
    Some(Line::cut(text[start..].trim_end().to_owned(), most))
}

/// `text` in one line, when it says something.
fn said(text: &str, most: usize) -> Option<Line> {
    let text = one_line(text);
    (!text.is_empty()).then(|| Line::cut(text, most))
}

/// Whether what I decide can be turned round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Undoing {
    CanBeUndone,
    Final,
}

/// What an agent says around its question, as far as it does. A dialog has none of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    holds_up: Option<Line>,
    without_an_answer: Option<Line>,
    undoing: Option<Undoing>,
}

impl Facts {
    pub const LONGEST: usize = 600;

    pub fn new(
        holds_up: Option<&str>,
        without_an_answer: Option<&str>,
        undoing: Option<Undoing>,
    ) -> Self {
        let said = |it: Option<&str>| it.and_then(|it| said(it, Self::LONGEST));
        Self {
            holds_up: said(holds_up),
            without_an_answer: said(without_an_answer),
            undoing,
        }
    }

    /// What else waits for the answer.
    pub fn holds_up(&self) -> Option<&Line> {
        self.holds_up.as_ref()
    }

    /// What happens when I say nothing.
    pub fn without_an_answer(&self) -> Option<&Line> {
        self.without_an_answer.as_ref()
    }

    pub fn undoing(&self) -> Option<Undoing> {
        self.undoing
    }
}

/// How many answers may be taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    One,
    Several,
}

/// One thing that is asked. The numbers of its answers count from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub(crate) text: Line,
    pub(crate) title: Option<Line>,
    pub(crate) background: Option<Line>,
    pub(crate) choices: Vec<Choice>,
    pub(crate) advice: Option<Advice>,
    pub(crate) pick: Pick,
    pub(crate) has_more: bool,
}

impl Part {
    pub const LONGEST: usize = 4_000;
    pub const TITLE_LONGEST: usize = 100;
    pub const BACKGROUND_LONGEST: usize = 8_000;

    /// Advice for an answer that there is not is none.
    pub fn new(
        text: &str,
        title: Option<&str>,
        choices: Vec<Choice>,
        advice: Option<Advice>,
        pick: Pick,
    ) -> Self {
        let title = title.map(one_line).filter(|it| !it.is_empty());
        let is_there = |it: &Advice| match it {
            Advice::Recommends { answer, .. } => (1..=choices.len()).contains(answer),
            Advice::Nothing { .. } => true,
        };
        Self {
            text: Line::cut(several_lines(text).trim().to_owned(), Self::LONGEST),
            title: title.map(|it| Line::cut(it, Self::TITLE_LONGEST)),
            background: None,
            advice: advice.filter(is_there),
            choices,
            pick,
            has_more: false,
        }
    }

    /// The same with what is good to know for it. A dialog has none.
    pub fn with_background(self, background: &str) -> Self {
        Self {
            background: said_in_lines(background, Self::BACKGROUND_LONGEST),
            ..self
        }
    }

    /// The same of one of which its dialog shows more than was said here.
    pub fn with_more_in_its_dialog(self) -> Self {
        Self {
            has_more: true,
            ..self
        }
    }

    pub fn text(&self) -> &Line {
        &self.text
    }

    /// What it is about, in a word or two.
    pub fn title(&self) -> Option<&Line> {
        self.title.as_ref()
    }

    pub fn background(&self) -> Option<&Line> {
        self.background.as_ref()
    }

    pub fn choices(&self) -> &[Choice] {
        &self.choices
    }

    pub fn advice(&self) -> Option<&Advice> {
        self.advice.as_ref()
    }

    pub fn pick(&self) -> Pick {
        self.pick
    }

    /// Whether its dialog shows more than was said here.
    pub fn has_more_in_its_dialog(&self) -> bool {
        self.has_more
    }

    /// Whether nothing of it was cut off, and all that its dialog shows is here.
    pub fn is_whole(&self) -> bool {
        let choices = self.choices.iter();
        let choices = choices.flat_map(|it| [Some(&it.answer), it.leads_to.as_ref()]);
        let why = self.advice.as_ref().and_then(|it| match it {
            Advice::Recommends { why, .. } => why.as_ref(),
            Advice::Nothing { why } => Some(why),
        });
        let lines = [
            Some(&self.text),
            self.title.as_ref(),
            self.background.as_ref(),
            why,
        ];
        let mut lines = lines.into_iter().chain(choices).flatten();
        !self.has_more && lines.all(Line::is_whole)
    }
}

/// The parts of one question, which are answered together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parts(Vec<Part>);

/// Why something is no question.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PartsError {
    #[error("a question has 1 to {most} parts, and this one has {given}")]
    Count { most: usize, given: usize },
    #[error("part {part} gives at most {most} answers to choose from, and has {given}")]
    Answers {
        part: usize,
        most: usize,
        given: usize,
    },
    #[error("part {part} says nothing")]
    Blank { part: usize },
}

impl Parts {
    /// More than the dialog of any agent CLI has, so only something that is none is refused.
    pub const MOST: usize = 8;
    pub const MOST_ANSWERS: usize = 20;

    pub fn new(parts: Vec<Part>) -> Result<Self, PartsError> {
        if !(1..=Self::MOST).contains(&parts.len()) {
            return Err(PartsError::Count {
                most: Self::MOST,
                given: parts.len(),
            });
        }
        for (part, asked) in (1..).zip(&parts) {
            if is_blank(asked.text.as_str()) {
                return Err(PartsError::Blank { part });
            }
            if asked.choices.len() > Self::MOST_ANSWERS {
                return Err(PartsError::Answers {
                    part,
                    most: Self::MOST_ANSWERS,
                    given: asked.choices.len(),
                });
            }
        }
        Ok(Self(parts))
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Part> {
        self.0.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(text: &str) -> Part {
        Part::new(text, None, Vec::new(), None, Pick::One)
    }

    #[test]
    fn a_text_that_is_too_long_is_cut_and_never_refused() {
        let long = "é".repeat(Part::LONGEST + 1);
        let cut = part(&long);
        assert_eq!(cut.text().as_str().chars().count(), Part::LONGEST + 1);
        assert!(cut.text().as_str().ends_with("é…"));
        assert!(!cut.is_whole());
        assert!(part("Which base?").is_whole());
        assert!(!part("Which base?").with_more_in_its_dialog().is_whole());

        let choice = Choice::new(&"a".repeat(300), Some(" \u{200b}"));
        assert_eq!(
            choice.answer().as_str().chars().count(),
            Choice::LONGEST + 1
        );
        assert_eq!(choice.leads_to(), None);
    }

    #[test]
    fn a_sketch_keeps_its_lines_and_an_answer_is_one_line() {
        const SKETCH: &str = "It is read once:\n\n```rust\nfn read() {\n    once();\n}\n```";
        let choice = Choice::new("the\nreader", Some(&format!("{SKETCH}\n")));
        assert_eq!(choice.answer().as_str(), "the reader");
        assert_eq!(choice.leads_to().unwrap().as_str(), SKETCH);
        let Some(Advice::Nothing { why }) = Advice::nothing(SKETCH) else {
            panic!("it says why")
        };
        assert_eq!(why.as_str(), SKETCH);
        let Advice::Recommends { why, .. } = Advice::recommends(1, Some(SKETCH)) else {
            panic!("it recommends one")
        };
        assert_eq!(why.unwrap().as_str(), SKETCH);

        let code = "    let a;\n    let b;";
        let typed = format!(" \n{code}\n\n");
        let choice = Choice::new("the reader", Some(&typed));
        assert_eq!(choice.leads_to().unwrap().as_str(), code);
        let with = part("Which one?").with_background(&typed);
        assert_eq!(with.background().unwrap().as_str(), code);

        let long = Choice::new(
            "the reader",
            Some(&"a".repeat(Choice::LEADS_TO_LONGEST + 1)),
        );
        assert!(!long.leads_to().unwrap().is_whole());
    }

    #[test]
    fn a_question_has_parts_that_say_something() {
        assert!(Parts::new(vec![part("Which base?")]).is_ok());
        assert_eq!(
            Parts::new(Vec::new()),
            Err(PartsError::Count { most: 8, given: 0 })
        );
        assert_eq!(
            Parts::new(vec![part("Which base?"), part(" ")]),
            Err(PartsError::Blank { part: 2 })
        );
    }

    #[test]
    fn advice_is_for_an_answer_that_there_is() {
        let advised = |answer| {
            let choices = vec![Choice::new("red", None), Choice::new("blue", None)];
            let advice = Some(Advice::recommends(answer, Some("It stands out.")));
            let part = Part::new("Which?", None, choices, advice, Pick::One);
            part.advice().cloned()
        };
        let second = Advice::recommends(2, Some("It stands out."));
        assert_eq!(advised(2), Some(second));
        assert_eq!(advised(3), None);
        assert_eq!(advised(0), None);
    }

    #[test]
    fn what_says_nothing_is_not_said() {
        assert_eq!(Advice::nothing(" \u{200b}"), None);
        let without = Advice::Recommends {
            answer: 1,
            why: None,
        };
        assert_eq!(Advice::recommends(1, Some(" ")), without);
        assert_eq!(Facts::new(Some(""), Some("\n"), None), Facts::default());
        assert_eq!(part("Which?").with_background("\n").background(), None);
    }

    #[test]
    fn a_background_keeps_its_lines_and_one_that_is_cut_is_said_to_be() {
        let known = part("Which?").with_background("It is read once.\nSince 0.12.\n");
        let background = known.background().unwrap();
        assert_eq!(background.as_str(), "It is read once.\nSince 0.12.");
        assert!(known.is_whole());
        let long = "a".repeat(Part::BACKGROUND_LONGEST + 1);
        assert!(!part("Which?").with_background(&long).is_whole());
    }
}
