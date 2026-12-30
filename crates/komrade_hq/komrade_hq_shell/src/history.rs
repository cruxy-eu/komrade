//! What I set in one window and can take back: the steps of it, in the order in which I did them.
//!
//! It knows no feature. A step holds the operations that set something and put back what was there, of whatever type `O` the
//! app sends. What is there to put back only the answer to a gesture says, so a step begins with the gesture and is filled in
//! by its answer. What I answered is a step only for as long as it did not leave.

use std::collections::VecDeque;

use komrade_kernel::QuestionId;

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

/// Something that I set by one gesture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step<O> {
    /// Sets it, again too.
    pub sets: O,
    /// Puts back what was there before, as the answer to the first one said.
    pub puts_back: O,
}

/// Names a step from its gesture on. Whoever sends the gestures counts them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StepId {
    of: &'static str,
    nth: u64,
}

impl StepId {
    /// The `nth` gesture of the ones that `of` names, which no other part of the app does.
    pub const fn new(of: &'static str, nth: u64) -> Self {
        Self { of, nth }
    }
}

/// Something that I answered and that `⌘Z` is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerStep {
    pub question: QuestionId,
    pub stands: AnswerStands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerStands {
    /// It did not leave yet, and its question says so where I am.
    Held,
    /// It did not leave yet, and the line at the top names it.
    HeldInTheLine,
    /// It is no answer: I left the question for later.
    ForLater,
    /// It left a moment ago, which taking it back says.
    JustLeft,
    /// It is the `nth` part of its question that I answered, and there is more to answer.
    Part { nth: usize, sight: Sight },
}

/// Whether I see the question of a part that I answered. It is taken back only there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sight {
    Here,
    /// I am at the questions, and not at this one.
    AtTheOthers,
    /// I am somewhere else, or it takes no answer now.
    Away,
}

/// What `⌘Z` takes back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Undo<O> {
    /// My answer to this question. Nothing was sent, so nothing is sent for it.
    Answer(QuestionId),
    /// The part of this question that I answered last.
    Part(QuestionId),
    Send(Sends<O>),
    /// The gesture of this step is not answered yet. It is taken back as soon as it is, before whatever I do next, and what
    /// comes of that is told as for one that is sent.
    WhenAnswered(StepId),
}

/// An operation that an undo or a redo sends. [`History::came`] has to hear what comes of it, always.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sends<O> {
    pub step: StepId,
    pub goes: Goes,
    pub operation: O,
    /// The other one of the step, which takes back what this does.
    pub other: O,
}

/// Which way a step goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goes {
    Back,
    Again,
}

/// What came of an operation that an undo or a redo sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepOutcome<O> {
    /// `before` puts back what the answer says was there. Without it that is what the step had.
    Done { before: Option<O> },
    /// It is not possible any more, so the step goes.
    Refused,
    /// No answer came, or what stands in its way passes. The step is where it was, and can be tried again.
    NotNow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Did<O> {
    /// Its gesture is not answered yet.
    Began(StepId),
    Set(StepId, Step<O>),
    Answered(Answered),
}

/// What tells what I answered from the rest: the question, and which of its parts, or all of it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Answered {
    question: QuestionId,
    part: Option<usize>,
}

/// The step that was sent. It stays where it was until it is known what came of that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sent {
    step: StepId,
    goes: Goes,
    /// Its place among what I did, once it is set again.
    at: u64,
    redo: Redo,
}

/// Whether what I took back can still be set again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Redo {
    Stays,
    /// I did something new since.
    Ended,
}

/// The history of one window. One undo or redo goes out at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History<O> {
    config: HistoryConfig,
    /// What can be taken back, each with its place, the last one at the end.
    did: VecDeque<(u64, Did<O>)>,
    /// What can be set again, the one that I took back last at the end.
    took_back: Vec<(StepId, Step<O>)>,
    /// As the questions said them last, the last one that I gave at the end.
    answers: Vec<AnswerStep>,
    sent: Option<Sent>,
    next: u64,
}

impl<O> Default for History<O> {
    fn default() -> Self {
        Self::with_config(HistoryConfig::default())
    }
}

impl AnswerStep {
    fn names(&self) -> Answered {
        let part = match self.stands {
            AnswerStands::Part { nth, .. } => Some(nth),
            AnswerStands::Held
            | AnswerStands::HeldInTheLine
            | AnswerStands::ForLater
            | AnswerStands::JustLeft => None,
        };
        Answered {
            question: self.question.clone(),
            part,
        }
    }

    fn is_held(&self) -> bool {
        match self.stands {
            AnswerStands::Held | AnswerStands::HeldInTheLine => true,
            AnswerStands::ForLater | AnswerStands::JustLeft | AnswerStands::Part { .. } => false,
        }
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

    /// I did something that may set something. [`became`](Self::became) has to say what that was, always.
    pub fn began(&mut self, step: StepId) {
        let at = self.place();
        self.adds(at, Did::Began(step));
    }

    /// The gesture of `step` is answered. One that changed nothing is no step, and ends nothing that could be set again.
    pub fn became(&mut self, step: StepId, what: Option<Step<O>>) {
        let is_taken_back = self.sent.is_some_and(|sent| sent.step == step);
        if what.is_none() && is_taken_back {
            self.sent = None;
        }
        let began = |(_, it): &(u64, Did<O>)| matches!(it, Did::Began(id) if *id == step);
        let Some(at) = self.did.iter().position(began) else {
            return;
        };
        match what {
            None => {
                self.did.remove(at);
            }
            Some(what) => {
                self.did[at].1 = Did::Set(step, what);
                match &mut self.sent {
                    // It ended what could be set again before I took it back.
                    Some(_) if is_taken_back => self.took_back.clear(),
                    _ => self.ends_redo(),
                }
            }
        }
    }

    /// These are all the answers of mine that `⌘Z` is about now, the last one that I gave at the end.
    pub fn answers_are(&mut self, answers: Vec<AnswerStep>) {
        let before = std::mem::replace(&mut self.answers, answers);
        // One that I left for later and answer now is something new that I do.
        let is_as_before = |now: &AnswerStep| {
            before.iter().any(|it| {
                it.names() == now.names() && !(it.stands == AnswerStands::ForLater && now.is_held())
            })
        };
        let (stay, new): (Vec<_>, Vec<_>) = self.answers.iter().partition(|it| is_as_before(it));
        let stay: Vec<Answered> = stay.into_iter().map(AnswerStep::names).collect();
        let new: Vec<Answered> = new.into_iter().map(AnswerStep::names).collect();
        self.did.retain(|(_, it)| match it {
            Did::Began(_) | Did::Set(..) => true,
            Did::Answered(answered) => stay.contains(answered),
        });
        for answered in new {
            self.ends_redo();
            let at = self.place();
            self.adds(at, Did::Answered(answered));
        }
    }

    fn place(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn adds(&mut self, place: u64, did: Did<O>) {
        let after = self.did.iter().position(|(other, _)| *other > place);
        let at = after.unwrap_or(self.did.len());
        self.did.insert(at, (place, did));
        let too_many = self.did.len().saturating_sub(self.config.undo_depth);
        self.did.drain(..too_many);
    }

    /// Something new was done. A step that is being set again stays until it is known whether it was.
    fn ends_redo(&mut self) {
        let sent = self.sent.as_mut().map(|sent| {
            sent.redo = Redo::Ended;
            sent.step
        });
        self.took_back.retain(|(id, _)| Some(*id) == sent);
    }

    /// Drops every step that `goes` holds for, asked from the last one on.
    pub fn drop_steps(&mut self, mut goes: impl FnMut(&Step<O>) -> bool) {
        for at in (0..self.did.len()).rev() {
            if matches!(&self.did[at].1, Did::Set(_, step) if goes(step)) {
                self.did.remove(at);
            }
        }
        for at in (0..self.took_back.len()).rev() {
            if goes(&self.took_back[at].1) {
                self.took_back.remove(at);
            }
        }
    }

    fn stands(&self, answered: &Answered) -> Option<AnswerStands> {
        let mut answers = self.answers.iter();
        let it = answers.find(|it| it.names() == *answered)?;
        Some(it.stands)
    }

    /// What is taken back next: an index of what I did.
    fn next_back(&self) -> Option<usize> {
        let last_that = |is: &dyn Fn(AnswerStands) -> bool| {
            self.did.iter().rposition(|(_, it)| match it {
                Did::Answered(answered) => self.stands(answered).is_some_and(is),
                Did::Began(_) | Did::Set(..) => false,
            })
        };
        // The line and the key always mean the same one.
        if let Some(named) = last_that(&|it| it == AnswerStands::HeldInTheLine) {
            return Some(named);
        }
        let held = last_that(&|it| it == AnswerStands::Held);
        let sight = |(_, it): &(u64, Did<O>)| match it {
            Did::Answered(answered) => match self.stands(answered)? {
                AnswerStands::Part { sight, .. } => Some(sight),
                AnswerStands::Held
                | AnswerStands::HeldInTheLine
                | AnswerStands::ForLater
                | AnswerStands::JustLeft => None,
            },
            Did::Began(_) | Did::Set(..) => None,
        };
        let last = self
            .did
            .iter()
            .rposition(|it| sight(it) != Some(Sight::Away))?;
        match sight(&self.did[last]) {
            Some(Sight::Here) => Some(last),
            // I would not see what goes, and what I did before it is not what I mean.
            Some(Sight::AtTheOthers | Sight::Away) => held,
            None => held.or(Some(last)),
        }
    }

    pub fn can_undo(&self) -> bool {
        let next = self.next_back().map(|at| &self.did[at].1);
        next.is_some_and(|it| match it {
            Did::Answered(_) => true,
            Did::Began(_) | Did::Set(..) => self.sent.is_none(),
        })
    }

    /// While something that I did is not answered yet, nobody knows whether it ends this.
    pub fn can_redo(&self) -> bool {
        let began = |(_, it): &(u64, Did<O>)| matches!(it, Did::Began(_));
        self.sent.is_none() && !self.took_back.is_empty() && !self.did.iter().any(began)
    }

    /// Takes back what I did last. An answer leaves the history once [`answers_are`](Self::answers_are) says so.
    pub fn undo(&mut self) -> Option<Undo<O>>
    where
        O: Clone,
    {
        let at = self.next_back()?;
        let (place, did) = &self.did[at];
        let (step, undo) = match did {
            Did::Answered(Answered {
                question,
                part: None,
            }) => return Some(Undo::Answer(question.clone())),
            Did::Answered(Answered {
                question,
                part: Some(_),
            }) => return Some(Undo::Part(question.clone())),
            Did::Began(_) | Did::Set(..) if self.sent.is_some() => return None,
            Did::Began(step) => (*step, Undo::WhenAnswered(*step)),
            Did::Set(id, step) => {
                let sends = Sends {
                    step: *id,
                    goes: Goes::Back,
                    operation: step.puts_back.clone(),
                    other: step.sets.clone(),
                };
                (*id, Undo::Send(sends))
            }
        };
        self.sent = Some(Sent {
            step,
            goes: Goes::Back,
            at: *place,
            redo: Redo::Stays,
        });
        Some(undo)
    }

    /// Sets again what I took back last.
    pub fn redo(&mut self) -> Option<Sends<O>>
    where
        O: Clone,
    {
        if !self.can_redo() {
            return None;
        }
        let (id, step) = self.took_back.last()?;
        let sends = Sends {
            step: *id,
            goes: Goes::Again,
            operation: step.sets.clone(),
            other: step.puts_back.clone(),
        };
        self.sent = Some(Sent {
            step: sends.step,
            goes: Goes::Again,
            at: self.place(),
            redo: Redo::Stays,
        });
        Some(sends)
    }

    /// What came of the operation of `step`. The step may be gone meanwhile, with what it is about.
    pub fn came(&mut self, step: StepId, outcome: StepOutcome<O>) {
        let Some(sent) = self.sent.take_if(|sent| sent.step == step) else {
            return;
        };
        match (sent.goes, outcome) {
            (Goes::Back, StepOutcome::NotNow) => {}
            (Goes::Back, StepOutcome::Refused) => {
                self.takes_out(step);
            }
            (Goes::Back, StepOutcome::Done { before }) => {
                let Some(mut went) = self.takes_out(step) else {
                    return;
                };
                if let Some(before) = before {
                    went.sets = before;
                }
                if sent.redo == Redo::Stays {
                    self.took_back.push((step, went));
                }
            }
            (Goes::Again, outcome) => {
                let is_it = |(id, _): &(StepId, Step<O>)| *id == step;
                let Some(at) = self.took_back.iter().position(is_it) else {
                    return;
                };
                match outcome {
                    StepOutcome::NotNow if sent.redo == Redo::Stays => {}
                    StepOutcome::NotNow | StepOutcome::Refused => {
                        self.took_back.remove(at);
                    }
                    StepOutcome::Done { before } => {
                        let (_, mut again) = self.took_back.remove(at);
                        if let Some(before) = before {
                            again.puts_back = before;
                        }
                        self.adds(sent.at, Did::Set(step, again));
                    }
                }
            }
        }
    }

    fn takes_out(&mut self, step: StepId) -> Option<Step<O>> {
        let is_it = |(_, it): &(u64, Did<O>)| matches!(it, Did::Set(id, _) if *id == step);
        let at = self.did.iter().position(is_it)?;
        match self.did.remove(at)? {
            (_, Did::Set(_, step)) => Some(step),
            (_, Did::Began(_) | Did::Answered(_)) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Marks = History<&'static str>;

    const DONE: StepOutcome<&str> = StepOutcome::Done { before: None };

    fn step(sets: &'static str, puts_back: &'static str) -> Step<&'static str> {
        Step { sets, puts_back }
    }

    impl Marks {
        fn begins(&mut self) -> StepId {
            let step = StepId::new("marks", self.next);
            self.began(step);
            step
        }

        /// I set something, and that is answered.
        fn did(&mut self, what: Step<&'static str>) {
            let step = self.begins();
            self.became(step, Some(what));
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
    fn undo(history: &mut Marks, outcome: StepOutcome<&'static str>) -> Option<&'static str> {
        match history.undo()? {
            Undo::Send(sends) => {
                history.came(sends.step, outcome);
                Some(sends.operation)
            }
            other => panic!("a mark is taken back, and not {other:?}"),
        }
    }

    fn redo(history: &mut Marks, outcome: StepOutcome<&'static str>) -> Option<&'static str> {
        let sends = history.redo()?;
        history.came(sends.step, outcome);
        Some(sends.operation)
    }

    #[test]
    fn what_i_did_is_taken_back_from_the_last_one_on_and_set_again_in_its_order() {
        let mut history = Marks::default();
        history.did(step("mark a", "unmark a"));
        history.did(step("mark b", "unmark b"));

        let back = [(); 3].map(|()| undo(&mut history, DONE));
        let again = [(); 3].map(|()| redo(&mut history, DONE));

        assert_eq!(back, [Some("unmark b"), Some("unmark a"), None]);
        assert_eq!(again, [Some("mark a"), Some("mark b"), None]);
        assert_eq!(undo(&mut history, DONE), Some("unmark b"));
    }

    #[test]
    fn something_new_ends_what_could_be_set_again() {
        let mut history = Marks::default();
        history.did(step("mark a", "unmark a"));
        undo(&mut history, DONE);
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

        let back = [(); 3].map(|()| undo(&mut history, DONE));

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
        history.came(sends.step, DONE);
        assert!(history.can_undo() && history.can_redo());
    }

    #[test]
    fn a_step_that_is_refused_goes_and_one_without_an_answer_is_where_it_was() {
        let mut history = Marks::default();
        history.did(step("mark a", "unmark a"));
        history.did(step("mark b", "unmark b"));

        assert_eq!(undo(&mut history, StepOutcome::NotNow), Some("unmark b"));
        assert!(!history.can_redo());
        assert_eq!(undo(&mut history, StepOutcome::Refused), Some("unmark b"));
        assert!(!history.can_redo());
        assert_eq!(undo(&mut history, DONE), Some("unmark a"));

        assert_eq!(redo(&mut history, StepOutcome::NotNow), Some("mark a"));
        assert!(!history.can_undo());
        assert_eq!(redo(&mut history, StepOutcome::Refused), Some("mark a"));
        assert!(!history.can_undo() && !history.can_redo());
    }

    #[test]
    fn what_i_do_while_a_step_is_set_again_comes_after_it() {
        let mut history = Marks::default();
        history.did(step("mark a", "unmark a"));
        undo(&mut history, DONE);
        let sends = history.redo().unwrap();
        history.did(step("mark b", "unmark b"));
        history.came(sends.step, DONE);

        let back = [(); 2].map(|()| undo(&mut history, DONE));
        assert_eq!(back, [Some("unmark b"), Some("unmark a")]);
    }

    #[test]
    fn steps_that_are_dropped_are_not_there_again_when_no_answer_comes() {
        let mut history = Marks::default();
        history.did(step("mark two", "unmark two"));
        history.did(step("mark a", "unmark a"));
        history.did(step("mark b", "unmark b"));
        let Some(Undo::Send(sends)) = history.undo() else {
            panic!("a mark is taken back")
        };

        history.drop_steps(|step| step.sets != "mark two");
        history.came(sends.step, StepOutcome::NotNow);

        assert!(!history.can_redo());
        assert_eq!(undo(&mut history, DONE), Some("unmark two"));
        assert!(!history.can_undo());
    }

    #[test]
    fn what_is_not_answered_yet_is_what_the_key_takes_back() {
        let mut history = Marks::default();
        history.did(step("mark a", "unmark a"));
        let b = history.begins();

        assert_eq!(history.undo(), Some(Undo::WhenAnswered(b)));
        assert_eq!(history.undo(), None, "one goes out at a time");
        history.became(b, Some(step("mark b", "unmark b")));
        assert!(!history.can_undo(), "it is being taken back");
        history.came(b, DONE);

        assert_eq!(redo(&mut history, DONE), Some("mark b"));
        assert_eq!(undo(&mut history, DONE), Some("unmark b"));
        assert_eq!(undo(&mut history, DONE), Some("unmark a"));
    }

    #[test]
    fn a_gesture_that_changed_nothing_is_no_step_and_ends_no_redo() {
        let mut history = Marks::default();
        history.did(step("mark a", "unmark a"));
        history.did(step("mark b", "unmark b"));
        undo(&mut history, DONE);

        let nothing = history.begins();
        assert!(!history.can_redo(), "it may be something new");
        assert_eq!(history.undo(), Some(Undo::WhenAnswered(nothing)));
        history.became(nothing, None);

        assert!(history.can_redo() && history.can_undo());
        assert_eq!(undo(&mut history, DONE), Some("unmark a"));
    }

    #[test]
    fn something_new_leaves_an_undo_without_an_answer_and_ends_a_redo_without_one() {
        let mut history = Marks::default();
        history.did(step("mark a", "unmark a"));
        let Some(Undo::Send(back)) = history.undo() else {
            panic!("a mark is taken back")
        };
        history.did(step("mark b", "unmark b"));
        history.came(back.step, StepOutcome::NotNow);
        assert_eq!(undo(&mut history, DONE), Some("unmark b"));
        assert_eq!(undo(&mut history, DONE), Some("unmark a"));

        let again = history.redo().unwrap();
        history.did(step("mark c", "unmark c"));
        history.came(again.step, StepOutcome::NotNow);
        assert!(!history.can_redo());
        assert_eq!(undo(&mut history, DONE), Some("unmark c"));
        assert!(!history.can_undo());
    }

    #[test]
    fn an_undo_that_is_done_after_something_new_cannot_be_set_again() {
        let mut history = Marks::default();
        history.did(step("mark a", "unmark a"));
        let Some(Undo::Send(back)) = history.undo() else {
            panic!("a mark is taken back")
        };
        history.did(step("mark b", "unmark b"));
        history.came(back.step, DONE);

        assert!(!history.can_redo());
        assert_eq!(undo(&mut history, DONE), Some("unmark b"));
        assert!(!history.can_undo());
    }

    #[test]
    fn each_answer_says_what_the_next_one_puts_back() {
        let done = |before| StepOutcome::Done {
            before: Some(before),
        };
        let mut history = Marks::default();
        history.did(step("see 2", "see 1"));

        undo(&mut history, done("see 3"));
        assert_eq!(redo(&mut history, done("see 0")), Some("see 3"));
        assert_eq!(undo(&mut history, DONE), Some("see 0"));
    }

    fn part(nth: usize, sight: Sight) -> (char, AnswerStands) {
        ('p', AnswerStands::Part { nth, sight })
    }

    #[test]
    fn a_part_of_a_question_has_its_place_among_the_steps() {
        let mut history = Marks::default();
        history.answers_are(answers(&[part(0, Sight::Here)]));
        history.did(step("mark a", "unmark a"));
        let both = [part(0, Sight::Here), part(1, Sight::Here)];
        history.answers_are(answers(&both));

        assert_eq!(history.undo(), Some(Undo::Part(question('p'))));
        history.answers_are(answers(&both[..1]));
        assert_eq!(undo(&mut history, DONE), Some("unmark a"));
        assert_eq!(history.undo(), Some(Undo::Part(question('p'))));
    }

    #[test]
    fn a_part_that_i_do_not_see_stays() {
        let mut history = Marks::default();
        history.did(step("mark a", "unmark a"));
        history.answers_are(answers(&[part(0, Sight::AtTheOthers)]));
        assert_eq!((history.can_undo(), history.undo()), (false, None));

        history.answers_are(answers(&[part(0, Sight::Away)]));
        assert_eq!(undo(&mut history, DONE), Some("unmark a"));
        assert!(!history.can_undo());

        history.answers_are(answers(&[part(0, Sight::Here)]));
        assert_eq!(history.undo(), Some(Undo::Part(question('p'))));
    }

    #[test]
    fn the_answer_that_the_line_names_comes_before_a_part_and_another_one_after_it() {
        for (stands, first) in [
            (AnswerStands::HeldInTheLine, Undo::Answer(question('a'))),
            (AnswerStands::Held, Undo::Part(question('p'))),
        ] {
            let mut history = Marks::default();
            history.answers_are(answers(&[('a', stands), part(0, Sight::Here)]));
            assert_eq!(history.undo(), Some(first));
        }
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
        assert_eq!(undo(&mut history, DONE), Some("unmark b"));
        assert_eq!(undo(&mut history, DONE), Some("unmark a"));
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

            assert_eq!(undo(&mut history, DONE), Some("unmark b"));
            assert_eq!(history.undo(), Some(Undo::Answer(question('a'))));
            history.answers_are(Vec::new());
            assert_eq!(undo(&mut history, DONE), Some("unmark a"));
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
