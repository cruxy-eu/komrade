//! What I set in one window and can take back: the steps of it, in the order in which I did them.
//!
//! It knows no feature. A step holds the operations that set something and put back what was there, of whatever type `O` the
//! app sends, and an answer of mine is a step only for as long as it did not leave.

use std::collections::VecDeque;

use komrade_kernel::QuestionId;

use crate::names::ChangeRef;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryConfig {
    /// How many steps it holds. The oldest one goes when there would be one too many.
    pub undo_depth: usize,
}

impl Default for HistoryConfig {
    fn default() -> Self {
        Self { undo_depth: 100 }
    }
}

/// Something that I set about a change, by one gesture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step<O> {
    pub change: ChangeRef,
    /// Sets it, again too.
    pub sets: O,
    /// Puts back what was there before, as the answer to the first one said.
    pub puts_back: O,
}

/// Names a step that was sent, until it is known what came of that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StepId(u64);

/// An answer of mine that `⌘Z` is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerStep {
    pub question: QuestionId,
    pub stands: AnswerStands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerStands {
    /// It did not leave yet.
    Held,
    /// It is no answer: I left the question for later.
    ForLater,
    /// It left a moment ago, which taking it back says.
    JustLeft,
}

/// What `⌘Z` takes back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Undo<O> {
    /// My answer to this question. Nothing was sent, so nothing is sent for it.
    Answer(QuestionId),
    Send(Sends<O>),
}

/// An operation that an undo or a redo sends. [`History::came`] has to hear what comes of it, always.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sends<O> {
    pub step: StepId,
    pub operation: O,
}

/// What came of an operation that an undo or a redo sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepOutcome {
    Done,
    /// It is not possible any more, so the step goes.
    Refused,
    /// No answer came. The step is where it was, and can be tried again.
    NotKnown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Did<O> {
    Set(StepId, Step<O>),
    Answered(QuestionId),
}

/// Which way the step that was sent went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Back,
    Again,
}

/// The history of one window. One undo or redo goes out at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History<O> {
    config: HistoryConfig,
    /// What can be taken back, the last one at the end.
    did: VecDeque<Did<O>>,
    /// What can be set again, the one that I took back last at the end.
    took_back: Vec<(StepId, Step<O>)>,
    /// As the questions said them last, the last one that I gave at the end.
    answers: Vec<AnswerStep>,
    /// The step that was sent. It is where it goes when that is done already, so a step that I do meanwhile comes after it.
    sent: Option<(StepId, Direction)>,
    next: u64,
}

impl<O> Default for History<O> {
    fn default() -> Self {
        Self::with_config(HistoryConfig::default())
    }
}

impl<O> History<O> {
    pub fn with_config(config: HistoryConfig) -> Self {
        Self {
            config,
            did: VecDeque::new(),
            took_back: Vec::new(),
            answers: Vec::new(),
            sent: None,
            next: 0,
        }
    }

    /// I set something. A gesture that changed nothing is no step.
    pub fn did(&mut self, step: Step<O>) {
        self.next += 1;
        self.adds(Did::Set(StepId(self.next), step));
    }

    /// These are all the answers of mine that `⌘Z` is about now, the last one that I gave at the end.
    pub fn answers_are(&mut self, answers: Vec<AnswerStep>) {
        let before = std::mem::replace(&mut self.answers, answers);
        // One that I left for later and answer now is something new that I do.
        let is_as_before = |now: &AnswerStep| {
            before.iter().any(|it| {
                it.question == now.question
                    && (it.stands, now.stands) != (AnswerStands::ForLater, AnswerStands::Held)
            })
        };
        let (stay, new): (Vec<_>, Vec<_>) = self.answers.iter().cloned().partition(is_as_before);
        self.did.retain(|it| match it {
            Did::Set(..) => true,
            Did::Answered(question) => stay.iter().any(|it| it.question == *question),
        });
        new.into_iter()
            .for_each(|it| self.adds(Did::Answered(it.question)));
    }

    fn adds(&mut self, did: Did<O>) {
        self.took_back.clear();
        self.did.push_back(did);
        self.keeps_to_its_depth();
    }

    fn keeps_to_its_depth(&mut self) {
        let too_many = self.did.len().saturating_sub(self.config.undo_depth);
        self.did.drain(..too_many);
    }

    /// The change is not there any more, so nothing about it can be put back.
    pub fn change_left(&mut self, change: &ChangeRef) {
        self.did.retain(|it| match it {
            Did::Set(_, step) => step.change != *change,
            Did::Answered(_) => true,
        });
        self.took_back.retain(|(_, step)| step.change != *change);
    }

    /// The answer that is taken back before anything that I did after it: the last one that is about to leave, which the
    /// window names.
    fn held(&self) -> Option<&QuestionId> {
        let mut answers = self.answers.iter().rev();
        let held = answers.find(|it| it.stands == AnswerStands::Held)?;
        Some(&held.question)
    }

    pub fn can_undo(&self) -> bool {
        self.held().is_some() || self.sent.is_none() && !self.did.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        self.sent.is_none() && !self.took_back.is_empty()
    }

    /// Takes back what I did last. An answer leaves the history once [`answers_are`](Self::answers_are) says so.
    pub fn undo(&mut self) -> Option<Undo<O>>
    where
        O: Clone,
    {
        if let Some(question) = self.held() {
            return Some(Undo::Answer(question.clone()));
        }
        if self.sent.is_some() {
            return None;
        }
        match self.did.pop_back()? {
            Did::Answered(question) => {
                self.did.push_back(Did::Answered(question.clone()));
                Some(Undo::Answer(question))
            }
            Did::Set(id, step) => {
                let operation = step.puts_back.clone();
                self.took_back.push((id, step));
                self.sent = Some((id, Direction::Back));
                Some(Undo::Send(Sends {
                    step: id,
                    operation,
                }))
            }
        }
    }

    /// Sets again what I took back last.
    pub fn redo(&mut self) -> Option<Sends<O>>
    where
        O: Clone,
    {
        if self.sent.is_some() {
            return None;
        }
        let (id, step) = self.took_back.pop()?;
        let operation = step.sets.clone();
        self.did.push_back(Did::Set(id, step));
        self.keeps_to_its_depth();
        self.sent = Some((id, Direction::Again));
        Some(Sends {
            step: id,
            operation,
        })
    }

    /// What came of the operation of `step`.
    pub fn came(&mut self, step: StepId, outcome: StepOutcome) {
        let Some((_, direction)) = self.sent.take_if(|(sent, _)| *sent == step) else {
            return;
        };
        if outcome == StepOutcome::Done {
            return;
        }
        // It may be gone meanwhile, with its change or because I did something new.
        let taken = match direction {
            Direction::Back => {
                let at = self.took_back.iter().position(|(id, _)| *id == step);
                at.map(|at| self.took_back.remove(at))
            }
            Direction::Again => {
                let is_it = |it: &Did<O>| matches!(it, Did::Set(id, _) if *id == step);
                let at = self.did.iter().position(is_it);
                at.and_then(|at| match self.did.remove(at) {
                    Some(Did::Set(id, step)) => Some((id, step)),
                    Some(Did::Answered(_)) | None => None,
                })
            }
        };
        if let (StepOutcome::NotKnown, Some((id, step))) = (outcome, taken) {
            match direction {
                Direction::Back => self.did.push_back(Did::Set(id, step)),
                Direction::Again => self.took_back.push((id, step)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Marks = History<&'static str>;

    fn change(branch: &str) -> ChangeRef {
        ChangeRef {
            repository: "github.com/acme/widgets".parse().unwrap(),
            branch: branch.parse().unwrap(),
        }
    }

    fn step(sets: &'static str, puts_back: &'static str) -> Step<&'static str> {
        Step {
            change: change("one"),
            sets,
            puts_back,
        }
    }

    fn question(name: char) -> QuestionId {
        format!("q-{}", name.to_string().repeat(32))
            .parse()
            .unwrap()
    }

    fn answers(answers: &[(char, AnswerStands)]) -> Vec<AnswerStep> {
        let steps = answers.iter().map(|(name, stands)| AnswerStep {
            question: question(*name),
            stands: *stands,
        });
        steps.collect()
    }

    /// Takes one back, and says what was sent for it once `outcome` came of that.
    fn undo(history: &mut Marks, outcome: StepOutcome) -> Option<&'static str> {
        match history.undo()? {
            Undo::Answer(question) => panic!("an answer is taken back: {question}"),
            Undo::Send(sends) => {
                history.came(sends.step, outcome);
                Some(sends.operation)
            }
        }
    }

    fn redo(history: &mut Marks, outcome: StepOutcome) -> Option<&'static str> {
        let sends = history.redo()?;
        history.came(sends.step, outcome);
        Some(sends.operation)
    }

    #[test]
    fn what_i_did_is_taken_back_from_the_last_one_on_and_set_again_in_its_order() {
        let mut history = Marks::default();
        history.did(step("mark a", "unmark a"));
        history.did(step("mark b", "unmark b"));

        let back = [(); 3].map(|()| undo(&mut history, StepOutcome::Done));
        let again = [(); 3].map(|()| redo(&mut history, StepOutcome::Done));

        assert_eq!(back, [Some("unmark b"), Some("unmark a"), None]);
        assert_eq!(again, [Some("mark a"), Some("mark b"), None]);
        assert_eq!(undo(&mut history, StepOutcome::Done), Some("unmark b"));
    }

    #[test]
    fn something_new_ends_what_could_be_set_again() {
        let mut history = Marks::default();
        history.did(step("mark a", "unmark a"));
        undo(&mut history, StepOutcome::Done);
        assert!(history.can_redo());

        history.did(step("mark b", "unmark b"));

        assert!(!history.can_redo());
        assert_eq!(history.redo(), None);
    }

    #[test]
    fn the_oldest_step_goes_when_there_is_one_too_many() {
        let mut history = Marks::with_config(HistoryConfig { undo_depth: 2 });
        history.did(step("mark a", "unmark a"));
        history.did(step("mark b", "unmark b"));
        history.did(step("mark c", "unmark c"));

        let back = [(); 3].map(|()| undo(&mut history, StepOutcome::Done));

        assert_eq!(back, [Some("unmark c"), Some("unmark b"), None]);
    }

    #[test]
    fn one_goes_out_at_a_time() {
        let mut history = Marks::default();
        history.did(step("mark a", "unmark a"));
        history.did(step("mark b", "unmark b"));
        let Some(Undo::Send(sends)) = history.undo() else {
            panic!("a mark is taken back")
        };

        assert!(!history.can_undo() && !history.can_redo());
        assert_eq!((history.undo(), history.redo()), (None, None));
        history.came(sends.step, StepOutcome::Done);
        assert!(history.can_undo() && history.can_redo());
    }

    #[test]
    fn a_step_that_is_refused_goes_and_one_without_an_answer_is_where_it_was() {
        let mut history = Marks::default();
        history.did(step("mark a", "unmark a"));
        history.did(step("mark b", "unmark b"));

        assert_eq!(undo(&mut history, StepOutcome::NotKnown), Some("unmark b"));
        assert!(!history.can_redo());
        assert_eq!(undo(&mut history, StepOutcome::Refused), Some("unmark b"));
        assert!(!history.can_redo());
        assert_eq!(undo(&mut history, StepOutcome::Done), Some("unmark a"));

        assert_eq!(redo(&mut history, StepOutcome::NotKnown), Some("mark a"));
        assert!(!history.can_undo());
        assert_eq!(redo(&mut history, StepOutcome::Refused), Some("mark a"));
        assert!(!history.can_undo() && !history.can_redo());
    }

    #[test]
    fn what_i_do_while_a_step_is_set_again_comes_after_it() {
        let mut history = Marks::default();
        history.did(step("mark a", "unmark a"));
        undo(&mut history, StepOutcome::Done);
        let sends = history.redo().unwrap();
        history.did(step("mark b", "unmark b"));
        history.came(sends.step, StepOutcome::Done);

        let back = [(); 2].map(|()| undo(&mut history, StepOutcome::Done));
        assert_eq!(back, [Some("unmark b"), Some("unmark a")]);
    }

    #[test]
    fn the_steps_of_a_change_go_with_it_also_while_one_is_sent() {
        let mut history = Marks::default();
        history.did(Step {
            change: change("two"),
            ..step("mark two", "unmark two")
        });
        history.did(step("mark a", "unmark a"));
        history.did(step("mark b", "unmark b"));
        let Some(Undo::Send(sends)) = history.undo() else {
            panic!("a mark is taken back")
        };

        history.change_left(&change("one"));
        history.came(sends.step, StepOutcome::NotKnown);

        assert!(!history.can_redo());
        assert_eq!(undo(&mut history, StepOutcome::Done), Some("unmark two"));
        assert!(!history.can_undo());
    }

    #[test]
    fn an_answer_that_is_about_to_leave_comes_before_what_i_did_after_it() {
        let mut history = Marks::default();
        history.did(step("mark a", "unmark a"));
        history.answers_are(answers(&[('a', AnswerStands::Held)]));
        history.did(step("mark b", "unmark b"));

        assert_eq!(history.undo(), Some(Undo::Answer(question('a'))));
        history.answers_are(Vec::new());

        assert!(!history.can_redo(), "it is a draft again");
        assert_eq!(undo(&mut history, StepOutcome::Done), Some("unmark b"));
        assert_eq!(undo(&mut history, StepOutcome::Done), Some("unmark a"));
    }

    #[test]
    fn an_answer_can_be_taken_back_while_a_step_is_sent() {
        let mut history = Marks::default();
        history.did(step("mark a", "unmark a"));
        history.undo();
        history.answers_are(answers(&[('a', AnswerStands::Held)]));

        assert!(history.can_undo());
        assert_eq!(history.undo(), Some(Undo::Answer(question('a'))));
    }

    #[test]
    fn a_question_for_later_and_an_answer_that_just_left_have_their_place_among_the_steps() {
        for stands in [AnswerStands::ForLater, AnswerStands::JustLeft] {
            let mut history = Marks::default();
            history.did(step("mark a", "unmark a"));
            history.answers_are(answers(&[('a', stands)]));
            history.did(step("mark b", "unmark b"));

            assert_eq!(undo(&mut history, StepOutcome::Done), Some("unmark b"));
            assert_eq!(history.undo(), Some(Undo::Answer(question('a'))));
            history.answers_are(Vec::new());
            assert_eq!(undo(&mut history, StepOutcome::Done), Some("unmark a"));
        }
    }

    #[test]
    fn a_question_for_later_that_i_answer_is_the_last_thing_that_i_did() {
        let mut history = Marks::default();
        history.answers_are(answers(&[('a', AnswerStands::ForLater)]));
        history.did(step("mark a", "unmark a"));

        history.answers_are(answers(&[('a', AnswerStands::Held)]));
        history.answers_are(answers(&[('a', AnswerStands::JustLeft)]));

        assert_eq!(history.undo(), Some(Undo::Answer(question('a'))));
    }

    #[test]
    fn an_answer_that_left_is_no_step_any_more() {
        let mut history = Marks::default();
        let two = [('a', AnswerStands::Held), ('b', AnswerStands::Held)];
        history.answers_are(answers(&two));
        assert_eq!(history.undo(), Some(Undo::Answer(question('b'))));

        history.answers_are(Vec::new());

        assert!(!history.can_undo());
        assert_eq!(history.undo(), None);
    }
}
