//! The dialogs in which an agent asks me something. How an answer goes into one and is read there is that of Claude Code:
//! as text, by the text of its question.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde_json::{Map, Value};

/// What an agent wrote in a dialog, or what was answered there. Its `Debug` says only how long it is.
#[derive(Clone, PartialEq, Eq)]
pub struct DialogText(String);

impl DialogText {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for DialogText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DialogText({} bytes)", self.0.len())
    }
}

/// What a hook says of a dialog in which an agent asks me something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogHook {
    /// The helper of the agent that asks.
    pub helper: Option<String>,
    /// The prompt that its turn began with.
    pub prompt: Option<String>,
    pub does: DialogDoes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogDoes {
    /// It is about to open. `id` is what the agent CLI calls it.
    Begins {
        id: String,
        dialog: Dialog,
    },
    /// It waits for me. The agent CLI does not say which one it is.
    Waits {
        dialog: Dialog,
    },
    Ended {
        id: String,
        with: DialogEnd,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogEnd {
    /// For each of its questions, every way in which the answer can be read, the likeliest first: my own words may be one of
    /// the labels, or begin with one.
    Given(Vec<Vec<DialogAnswer>>),
    /// Nobody answered, as when the time for it was over.
    Nothing,
    /// It was answered, and with what cannot be read.
    NotKnown,
}

/// A dialog of an agent CLI, as its hook was told of it. It can only be read from the input of that hook, so nothing else
/// is ever [answered](crate::AgentCli::dialog_answer).
#[derive(Clone, PartialEq, Eq)]
pub struct Dialog {
    questions: Vec<DialogQuestion>,
    /// All that the agent handed the dialog. An answer goes back with it.
    pub(crate) input: Map<String, Value>,
}

impl fmt::Debug for Dialog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Dialog")
            .field("questions", &self.questions)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogQuestion {
    pub text: DialogText,
    pub title: Option<DialogText>,
    pub choices: Vec<DialogChoice>,
    pub picks: DialogPicks,
    pub shows: DialogShows,
}

/// Whether what is known of a question is all that its dialog shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogShows {
    AllOfIt,
    More,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogChoice {
    pub label: DialogText,
    pub leads_to: Option<DialogText>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogPicks {
    One,
    Several,
}

/// The answer to one question of a dialog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DialogAnswer {
    /// The numbers of what was chosen, from 1.
    pub numbers: BTreeSet<usize>,
    pub words: Option<DialogText>,
}

/// Whether the answers to a dialog can come from elsewhere than its terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogTakes {
    Answers,
    /// Two of its questions, or two answers to one, read the same, so it is not known what an answer would be to.
    NoneFromElsewhere,
}

/// What stands between two answers to one question.
const BETWEEN: &str = ", ";

impl Dialog {
    pub(crate) fn new(questions: Vec<DialogQuestion>, input: Map<String, Value>) -> Self {
        Self { questions, input }
    }

    pub fn questions(&self) -> &[DialogQuestion] {
        &self.questions
    }

    /// An agent CLI takes an answer by the text of its question, and as the text of what was chosen.
    pub fn takes(&self) -> DialogTakes {
        let texts: BTreeSet<_> = self.questions.iter().map(|it| it.text.as_str()).collect();
        let all_differ = !self.questions.is_empty() && texts.len() == self.questions.len();
        match all_differ
            && self
                .questions
                .iter()
                .all(DialogQuestion::tells_its_answers_apart)
        {
            true => DialogTakes::Answers,
            false => DialogTakes::NoneFromElsewhere,
        }
    }

    /// The text of each answer by that of its question. `None` unless each question has one that it can have.
    pub(crate) fn answered_with(&self, given: &[DialogAnswer]) -> Option<BTreeMap<&str, String>> {
        if self.takes() != DialogTakes::Answers || self.questions.len() != given.len() {
            return None;
        }
        let answers = self.questions.iter().zip(given);
        let answers = answers.map(|(it, given)| Some((it.text.as_str(), it.answer_text(given)?)));
        answers.collect()
    }

    /// What was given, by the text of each question.
    pub(crate) fn read_answers(&self, answers: &Map<String, Value>) -> DialogEnd {
        if answers.is_empty() {
            return DialogEnd::Nothing;
        }
        if self.takes() != DialogTakes::Answers {
            return DialogEnd::NotKnown;
        }
        let given = self.questions.iter().map(|it| {
            let read = it.read_answer(answers.get(it.text.as_str())?.as_str()?);
            (!read.is_empty()).then_some(read)
        });
        let given: Option<Vec<_>> = given.collect();
        given.map_or(DialogEnd::NotKnown, DialogEnd::Given)
    }
}

impl DialogQuestion {
    fn tells_its_answers_apart(&self) -> bool {
        let labels = || self.choices.iter().map(|it| it.label.as_str());
        let differ = labels().collect::<BTreeSet<_>>().len() == self.choices.len();
        let is_plain = |it: &str| match self.picks {
            DialogPicks::One => !it.trim().is_empty(),
            DialogPicks::Several => !it.trim().is_empty() && !it.contains(BETWEEN),
        };
        differ && labels().all(is_plain)
    }

    /// Its answers in their order and then the words, with [`BETWEEN`] them, as the agent CLI writes several.
    fn answer_text(&self, given: &DialogAnswer) -> Option<String> {
        if self.picks == DialogPicks::One && given.numbers.len() > 1 {
            return None;
        }
        let chosen = given.numbers.iter().map(|number| {
            let choice = self.choices.get(number.checked_sub(1)?)?;
            Some(choice.label.as_str())
        });
        let mut all = chosen.collect::<Option<Vec<_>>>()?;
        let words = given.words.as_ref().map(DialogText::as_str);
        all.extend(words.filter(|it| !it.trim().is_empty()));
        (!all.is_empty()).then(|| all.join(BETWEEN))
    }

    /// What [`answer_text`](Self::answer_text) wrote, in every way in which it can have come to be: with as many labels at its
    /// beginning as there can be, with fewer, and all of it as words.
    fn read_answer(&self, answer: &str) -> Vec<DialogAnswer> {
        let mut read = match self.picks {
            DialogPicks::One => self.with_one_label(answer),
            DialogPicks::Several => self.with_several_labels(answer),
        };
        read.push((BTreeSet::new(), answer));
        let read = read.into_iter().map(|(numbers, rest)| DialogAnswer {
            numbers,
            words: (!rest.trim().is_empty()).then(|| DialogText::new(rest)),
        });
        read.filter(|it| !it.numbers.is_empty() || it.words.is_some())
            .collect()
    }

    /// Each label with which `answer` begins, with what comes after it. A label may begin with another one, so the longest
    /// is the first.
    fn with_one_label<'a>(&self, answer: &'a str) -> Vec<(BTreeSet<usize>, &'a str)> {
        let labels = (1..).zip(&self.choices);
        let mut read: Vec<_> = labels
            .filter_map(|(number, choice)| {
                let rest = answer.strip_prefix(choice.label.as_str())?;
                let rest = match rest {
                    "" => "",
                    rest => rest.strip_prefix(BETWEEN)?,
                };
                Some((BTreeSet::from([number]), rest))
            })
            .collect();
        read.sort_by_key(|(_, rest)| rest.len());
        read
    }

    /// The labels with which `answer` begins, first all of them and then ever fewer, with what comes after them.
    fn with_several_labels<'a>(&self, answer: &'a str) -> Vec<(BTreeSet<usize>, &'a str)> {
        let mut read = Vec::new();
        let mut numbers = BTreeSet::new();
        let mut rest = answer;
        while let (first, after) = rest.split_once(BETWEEN).unwrap_or((rest, ""))
            && let Some(at) = self
                .choices
                .iter()
                .position(|it| it.label.as_str() == first)
            && numbers.insert(at + 1)
        {
            rest = after;
            read.push((numbers.clone(), rest));
        }
        read.reverse();
        read
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(text: &str, labels: &[&str], picks: DialogPicks) -> DialogQuestion {
        let choices = labels.iter().map(|label| DialogChoice {
            label: DialogText::new(*label),
            leads_to: None,
        });
        DialogQuestion {
            text: DialogText::new(text),
            title: None,
            choices: choices.collect(),
            picks,
            shows: DialogShows::AllOfIt,
        }
    }

    fn dialog(questions: &[DialogQuestion]) -> Dialog {
        Dialog::new(questions.to_vec(), Map::new())
    }

    fn given(numbers: &[usize], words: Option<&str>) -> DialogAnswer {
        DialogAnswer {
            numbers: numbers.iter().copied().collect(),
            words: words.map(DialogText::new),
        }
    }

    #[test]
    fn an_answer_that_comes_back_is_the_one_that_was_sent() {
        let one = question("Which size?", &["S", "L"], DialogPicks::One);
        let several = question(
            "What on it?",
            &["ham", "olives", "egg"],
            DialogPicks::Several,
        );
        let open = question("What is it called?", &[], DialogPicks::One);
        for (question, sent, text) in [
            (&one, given(&[2], None), "L"),
            (&one, given(&[2], Some("but not today")), "L, but not today"),
            (&one, given(&[], Some("2:30, or later")), "2:30, or later"),
            (&several, given(&[1, 3], None), "ham, egg"),
            (&several, given(&[1, 3], Some("basil")), "ham, egg, basil"),
            (&open, given(&[], Some("Kit")), "Kit"),
        ] {
            assert_eq!(question.answer_text(&sent).as_deref(), Some(text));
            assert_eq!(question.read_answer(text).first(), Some(&sent), "{text}");
        }
        // In the terminal they may be chosen in any order.
        let read = several.read_answer("egg, ham");
        assert_eq!(read.first(), Some(&given(&[1, 3], None)));
        assert_eq!(open.read_answer(" "), []);
    }

    #[test]
    fn words_that_may_be_labels_are_read_in_every_way() {
        let labels = ["Yes", "Yes, and add a test"];
        let one = question("Is it right?", &labels, DialogPicks::One);
        let both = one.read_answer("Yes, and add a test");
        let expected = [
            given(&[2], None),
            given(&[1], Some("and add a test")),
            given(&[], Some("Yes, and add a test")),
        ];
        assert_eq!(both, expected);
        let several = question("What on it?", &["ham", "egg"], DialogPicks::Several);
        let expected = [
            given(&[1, 2], Some("basil")),
            given(&[1], Some("egg, basil")),
            given(&[], Some("ham, egg, basil")),
        ];
        assert_eq!(several.read_answer("ham, egg, basil"), expected);
        // Whatever is sent is one of them.
        for (question, sent) in [
            (&one, given(&[1], Some("and add a test"))),
            (&one, given(&[], Some("Yes"))),
            (&several, given(&[], Some("egg, and basil"))),
            (&several, given(&[1], Some("egg"))),
        ] {
            let text = question.answer_text(&sent).unwrap();
            assert!(question.read_answer(&text).contains(&sent), "{text}");
        }
    }

    #[test]
    fn an_answer_that_a_question_cannot_have_is_no_answer_to_the_dialog() {
        let size = question("Which size?", &["S", "L"], DialogPicks::One);
        let dialog = dialog(&[size, question("What is it called?", &[], DialogPicks::One)]);
        let name = || given(&[], Some("Kit"));
        assert!(dialog.answered_with(&[given(&[1], None), name()]).is_some());
        for unfit in [
            vec![],
            vec![given(&[1], None)],
            vec![given(&[0], None), name()],
            vec![given(&[3], None), name()],
            vec![given(&[1, 2], None), name()],
            vec![given(&[1], None), given(&[], None)],
            vec![given(&[1], None), given(&[], Some(" "))],
            vec![given(&[1], None), name(), name()],
        ] {
            assert_eq!(dialog.answered_with(&unfit), None, "{unfit:?}");
        }
    }

    #[test]
    fn a_dialog_whose_answers_read_the_same_takes_none_from_elsewhere() {
        let size = || question("Which size?", &["S", "L"], DialogPicks::One);
        assert_eq!(dialog(&[size()]).takes(), DialogTakes::Answers);
        let with_a_comma = question("Which size?", &["S, or M", "L"], DialogPicks::One);
        assert_eq!(dialog(&[with_a_comma]).takes(), DialogTakes::Answers);
        for unfit in [
            vec![],
            vec![size(), size()],
            vec![question("Which size?", &["S", "S"], DialogPicks::One)],
            vec![question(
                "Which size?",
                &["S, or M", "L"],
                DialogPicks::Several,
            )],
            vec![question("Which size?", &["", "L"], DialogPicks::One)],
        ] {
            let dialog = dialog(&unfit);
            assert_eq!(dialog.takes(), DialogTakes::NoneFromElsewhere);
            let all = vec![given(&[1], None); unfit.len()];
            assert_eq!(dialog.answered_with(&all), None);
        }
    }
}
