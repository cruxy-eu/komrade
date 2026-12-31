//! What I am saying to a question and did not answer yet: the numbers that I took in each part, and my words.

use std::collections::BTreeSet;

use komrade_questions_api::{PartGiven, QuestionText};

use crate::question::{Kind, Part, Pick, Question};

/// What I began to say to one question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Writing {
    /// The part that I am at, from 0.
    pub part: usize,
    /// For each part, in their order.
    pub parts: Vec<Began>,
}

/// What I have for one part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Began {
    pub answers: BTreeSet<usize>,
    /// What is in the field, as I typed it.
    pub words: QuestionText,
    /// What those words say, once I sent them. Before that they are a draft, which no other key sends.
    submitted: Option<Submitted>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Submitted {
    /// The answer that they take, as in "1, but …".
    answer: Option<usize>,
    /// The rest of them.
    words: QuestionText,
}

/// What I say with one key, and without a word of my own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saying {
    YouDecide,
    /// Explain it and ask me again, or recommend something when its agent did not.
    Explain,
    NoneOfThese,
}

impl Default for Began {
    fn default() -> Self {
        Self {
            answers: BTreeSet::new(),
            words: QuestionText::new(""),
            submitted: None,
        }
    }
}

impl Began {
    /// Whether I have no answer for it. A draft is none.
    pub fn is_empty(&self) -> bool {
        let said = self.submitted.as_ref();
        let says_nothing =
            said.is_none_or(|it| it.answer.is_none() && it.words.as_str().is_empty());
        self.answers.is_empty() && says_nothing
    }

    /// Whether I typed something that I did not send.
    pub fn has_a_draft(&self) -> bool {
        self.submitted.is_none() && !self.words.as_str().trim().is_empty()
    }

    /// Whether there are words of mine, sent for this part or not.
    pub(crate) fn has_words(&self) -> bool {
        !self.words.as_str().trim().is_empty()
    }

    /// The answers that I took, by a key or in my words.
    pub fn taken(&self) -> BTreeSet<usize> {
        let in_words = self.submitted.as_ref().and_then(|it| it.answer);
        self.answers.iter().copied().chain(in_words).collect()
    }

    fn given(&self) -> PartGiven {
        let words = self.submitted.as_ref().map(|it| it.words.as_str().trim());
        PartGiven {
            answers: self.taken(),
            words: words.filter(|it| !it.is_empty()).map(QuestionText::new),
        }
    }
}

impl Writing {
    pub(crate) fn to(question: &Question) -> Self {
        Self {
            part: 0,
            parts: vec![Began::default(); question.parts().len()],
        }
    }

    /// What I have for the part that I am at.
    pub fn here(&self) -> Option<&Began> {
        self.parts.get(self.part)
    }

    /// Whether I typed something for any part.
    pub(crate) fn has_words(&self) -> bool {
        self.parts.iter().any(Began::has_words)
    }

    /// Goes to the first part that I typed something for, unless I am at one.
    pub(crate) fn goes_to_my_words(&mut self) {
        if !self.here().is_some_and(Began::has_words)
            && let Some(part) = self.parts.iter().position(Began::has_words)
        {
            self.part = part;
        }
    }

    fn here_mut(&mut self) -> Option<&mut Began> {
        self.parts.get_mut(self.part)
    }

    pub(crate) fn go_to(&mut self, part: usize) {
        if part < self.parts.len() {
            self.part = part;
        }
    }

    /// The same for the parts that `question` has now, which can be others than they were.
    pub(crate) fn fits(&self, question: &Question) -> Self {
        let mut parts = self.parts.clone();
        parts.resize(question.parts().len(), Began::default());
        Self {
            part: self.part.min(parts.len().saturating_sub(1)),
            parts,
        }
    }

    pub(crate) fn write(&mut self, words: QuestionText) {
        if let Some(here) = self.here_mut() {
            here.words = words;
            here.submitted = None;
        }
    }

    /// Goes back to `part`, whose words are a draft again.
    pub(crate) fn takes_back(&mut self, part: usize) {
        self.go_to(part);
        if let Some(here) = self.here_mut() {
            here.submitted = None;
        }
    }

    /// Takes the answer with this number. Where I can choose several, the same one again leaves it out, and nothing goes on
    /// by itself.
    pub(crate) fn choose(&mut self, question: &Question, number: usize) -> Option<Vec<PartGiven>> {
        let part = question.parts().get(self.part)?;
        part.offers(number).then_some(())?;
        let here = self.here_mut()?;
        match part.pick {
            Pick::One => {
                here.answers = BTreeSet::from([number]);
                here.submitted = None;
                self.goes_on()
            }
            Pick::Several => {
                let in_words = here.submitted.as_mut();
                let in_words = in_words.and_then(|it| it.answer.take_if(|it| *it == number));
                if !here.answers.remove(&number) && in_words.is_none() {
                    here.answers.insert(number);
                }
                None
            }
        }
    }

    /// The number that `⏎` takes for the part that I am at, by itself. What nothing takes back is never taken so.
    pub fn enter_takes(&self, question: &Question) -> Option<usize> {
        let part = question.parts().get(self.part)?;
        let here = self.here()?;
        let is_open = here.is_empty() && !here.has_a_draft() && question.kind() != Kind::Final;
        let (number, _) = part.recommends()?;
        is_open.then_some(number)
    }

    /// Goes on with what I have for this part, or else with what is recommended. While there is a draft it does nothing:
    /// only I know whether that belongs to the answer.
    pub(crate) fn go_on(&mut self, question: &Question) -> Option<Vec<PartGiven>> {
        let recommended = self.enter_takes(question);
        let here = self.here_mut()?;
        if here.has_a_draft() {
            return None;
        }
        if here.is_empty() {
            here.answers = BTreeSet::from([recommended?]);
        }
        self.goes_on()
    }

    /// Goes on with what is in the field. A number at its beginning takes that answer: "1, but …".
    pub(crate) fn submit(&mut self, question: &Question) -> Option<Vec<PartGiven>> {
        let part = question.parts().get(self.part)?;
        let here = self.here_mut()?;
        if here.words.as_str().trim().is_empty() {
            return None;
        }
        let submitted = match number_in(here.words.as_str(), part) {
            Some((number, words)) => Submitted {
                answer: Some(number),
                words: QuestionText::new(words),
            },
            None => Submitted {
                answer: None,
                words: here.words.clone(),
            },
        };
        if submitted.answer.is_some() && part.pick == Pick::One {
            here.answers.clear();
        }
        here.submitted = Some(submitted);
        self.goes_on()
    }

    /// Says one of the things that need no words of mine. It is for a question of one part.
    pub(crate) fn say(&self, question: &Question, saying: Saying) -> Option<Vec<PartGiven>> {
        let [part] = question.parts() else {
            return None;
        };
        if saying == Saying::YouDecide && question.kind() == Kind::Final {
            return None;
        }
        Some(vec![PartGiven {
            answers: BTreeSet::new(),
            words: Some(QuestionText::new(says(saying, part))),
        }])
    }

    /// The next part that has nothing yet, or the whole answer when each has something.
    fn goes_on(&mut self) -> Option<Vec<PartGiven>> {
        let after = (self.part + 1)..self.parts.len();
        let mut left = after.chain(0..self.part);
        match left.find(|it| self.parts[*it].is_empty()) {
            Some(part) => {
                self.part = part;
                None
            }
            None => Some(self.parts.iter().map(Began::given).collect()),
        }
    }

    /// I took back what I answered. My words are a draft again, whole, and what I chose in the only part would be sent by
    /// the next `⏎`.
    pub(crate) fn is_back(&mut self) {
        self.takes_back(self.part);
        if let [only] = self.parts.as_mut_slice() {
            only.answers.clear();
        }
    }
}

pub fn says(saying: Saying, part: &Part) -> &'static str {
    match saying {
        Saying::YouDecide => "You decide.",
        Saying::Explain if part.recommends().is_none() => "What do you recommend?",
        Saying::Explain => "Explain it, and ask me again.",
        Saying::NoneOfThese => "None of these.",
    }
}

/// The number that `words` begin with, and what is left of them: all of `2`, or up to the comma of `2, but …`. Any other
/// number is a part of what I say, as in `2:30`.
fn number_in<'a>(words: &'a str, part: &Part) -> Option<(usize, &'a str)> {
    let words = words.trim();
    let (number, rest) = words.split_once(',').unwrap_or((words, ""));
    let number = number.trim_end();
    if number.is_empty() || !number.bytes().all(|it| it.is_ascii_digit()) {
        return None;
    }
    let number = number.parse().ok()?;
    // A comma within a number, as in `1,000`.
    let is_grouped = rest.starts_with(|it: char| it.is_ascii_digit());
    (part.offers(number) && !is_grouped).then_some((number, rest.trim_start()))
}
