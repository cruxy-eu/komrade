//! What I mark on a change, on its way to review: that I have seen it, and that I viewed a file of it.
//!
//! The marks themselves come back on the stream of the change. An answer says what was there before, or why there is none.

use std::collections::{BTreeSet, VecDeque};

use komrade_hq_shell::{ChangeRef, FilePath, Goes, Step, StepId, StepOutcome};
use komrade_review_api::{
    MarkError, MarkRead, MarkSeen, MarkSeenError, MarkUnread, MarkViewed, MarkViewedError,
    UnmarkSeen, UnmarkViewed,
};

use crate::undoing::{
    ForHistory, MarkWas, Marks, Operation, Refusals, StepNews, came_of_marking, puts_back_again,
    step_of_mark, step_of_marks,
};

/// What review is asked to do with a mark of mine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeMark {
    /// I have seen the change as it is on the screen.
    Seen(MarkSeen),
    /// I have seen nothing of it.
    NotSeen(UnmarkSeen),
    /// So I have read it up to the head that I saw. It follows once review has the seen mark, with no other mark between
    /// them: I set both with one press.
    Read(MarkRead),
    /// I have read nothing of it.
    NotRead(MarkUnread),
    /// I viewed the file as it is on the screen.
    Viewed(MarkViewed),
    NotViewed(UnmarkViewed),
}

/// Why nothing was marked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotMarked {
    /// Review says why the change does not count as seen.
    NotSeen(MarkSeenError),
    /// Review says why the change still counts as seen.
    NotUnseen(MarkError),
    /// Review says why the change does not count as read. It has the seen mark all the same.
    NotRead(MarkError),
    /// Review says why the change still counts as read.
    NotUnread(MarkError),
    /// Review says why nothing changed for the file.
    NotViewed(MarkViewedError),
    /// Review gave no answer.
    NotAnswered { reason: String },
}

/// The marks that the stream of their change did not say yet. They go to review one after the other: a second press of a
/// key takes back what the first one marked, so review has to hear them in that order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Marking {
    waiting: VecDeque<Waits>,
    asked: Option<Asks>,
    done: Vec<ChangeMark>,
    /// How many marks I set or took back.
    gestures: u64,
    news: Vec<StepNews>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Waits {
    Mark(Box<Asks>),
    /// The mark of this step goes back, whatever that is once review answered it.
    Back(StepId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Asks {
    mark: ChangeMark,
    /// Asked for right after it, once review has that one.
    then: Option<ChangeMark>,
    by: By,
}

/// Who asks for a mark.
#[derive(Debug, Clone, PartialEq, Eq)]
enum By {
    Me {
        step: StepId,
        /// Marks the file as viewed again, as it was on the screen, when this takes that back.
        viewed: Option<MarkViewed>,
    },
    /// It is the second mark of my press, and `first` is what the first one was.
    MeToo {
        step: StepId,
        first: Option<Step<ChangeMark>>,
    },
    History {
        history: ForHistory,
        /// The other marks of its step.
        other: Marks,
    },
    /// It is the second mark of an undo or a redo, and `first` takes back what the first one did.
    HistoryToo {
        history: ForHistory,
        first: Option<ChangeMark>,
        other: Option<ChangeMark>,
    },
}

/// What review answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Answered {
    pub(crate) mark: ChangeMark,
    /// The undo or the redo that asked for it, if one did.
    pub(crate) history: Option<ForHistory>,
}

impl Marking {
    /// I set `mark`, or take it back. The same one again, while it is on its way, asks for nothing more. `viewed` marks the
    /// file again whose viewed mark goes, and `then` is a mark that the same press sets after it.
    pub(crate) fn push(
        &mut self,
        mark: ChangeMark,
        then: Option<ChangeMark>,
        viewed: Option<MarkViewed>,
    ) {
        let last = match self.waiting.back() {
            Some(Waits::Mark(asks)) => Some(&asks.mark),
            Some(Waits::Back(_)) => None,
            None => self.asked.as_ref().map(|asks| &asks.mark),
        };
        if last == Some(&mark) {
            return;
        }
        self.gestures += 1;
        let step = StepId::new("marks", self.gestures);
        self.news.push(StepNews::Began(step));
        let by = By::Me { step, viewed };
        let asks = Asks { mark, then, by };
        self.waiting.push_back(Waits::Mark(Box::new(asks)));
    }

    /// An undo or a redo asks for `marks`. `other` are the other ones of its step.
    pub(crate) fn push_for(&mut self, history: ForHistory, marks: Marks, other: Marks) {
        let asks = Asks::of_history(history, marks, other);
        self.waiting.push_back(asks);
    }

    /// Takes back what `step` marks, once review answered that. What I mark after this comes after it. Nothing, when `step`
    /// is none of the marks that wait for an answer.
    pub(crate) fn push_back_of(&mut self, step: StepId) {
        if self.mark_of(step).is_some() {
            self.waiting.push_back(Waits::Back(step));
        }
    }

    /// The marks that review did not answer yet, in the order in which it hears them.
    fn asks(&self) -> impl DoubleEndedIterator<Item = &Asks> {
        let waiting = self.waiting.iter().filter_map(|it| match it {
            Waits::Mark(asks) => Some(&**asks),
            Waits::Back(_) => None,
        });
        self.asked.iter().chain(waiting)
    }

    fn mark_of(&self, step: StepId) -> Option<&ChangeMark> {
        let mut asks = self.asks();
        let is_it = |it: &&Asks| match &it.by {
            By::Me { step: of, .. } | By::MeToo { step: of, .. } => *of == step,
            By::History { .. } | By::HistoryToo { .. } => false,
        };
        asks.find(is_it).map(|it| &it.mark)
    }

    /// What review is to be asked now, unless it still has to answer.
    pub(crate) fn go_on(&mut self) -> Option<ChangeMark> {
        if self.asked.is_some() {
            return None;
        }
        while let Some(waits) = self.waiting.pop_front() {
            if let Waits::Mark(asks) = waits {
                let mark = asks.mark.clone();
                self.asked = Some(*asks);
                return Some(mark);
            }
        }
        None
    }

    /// Review answered what it was asked last, which this returns.
    pub(crate) fn answered(
        &mut self,
        answer: &Result<MarkWas, NotMarked>,
        refusals: &Refusals,
        gone: &BTreeSet<ChangeRef>,
    ) -> Option<Answered> {
        let Asks { mark, then, by } = self.asked.take()?;
        let half = |viewed| step_of_mark(&mark, answer.as_ref().ok()?, viewed);
        // The second one is asked for only when the first one was done.
        let then = then.filter(|_| answer.is_ok());
        let history = match by {
            By::Me { step, viewed } => {
                let first = half(viewed);
                match then {
                    Some(then) => self.goes_on_with(then, By::MeToo { step, first }),
                    None => self.became(step, step_of_marks(first, None)),
                }
                None
            }
            By::MeToo { step, first } => {
                self.became(step, step_of_marks(first, half(None)));
                None
            }
            By::History { history, other } => {
                match answer {
                    Err(why) => {
                        self.came(history, refusals.of_marking(history, why, gone).outcome())
                    }
                    Ok(was) => {
                        let first = puts_back_again(&mark, was, Some(other.mark));
                        let other = other.then;
                        match then {
                            Some(then) => self.goes_on_with(
                                then,
                                By::HistoryToo {
                                    history,
                                    first,
                                    other,
                                },
                            ),
                            None => self.came(history, came_of_marking([first, None])),
                        }
                    }
                }
                Some(history)
            }
            By::HistoryToo {
                history,
                first,
                other,
            } => {
                let outcome = match answer {
                    Err(why) => refusals.of_marking(history, why, gone).outcome(),
                    Ok(was) => came_of_marking([first, puts_back_again(&mark, was, other)]),
                };
                self.came(history, outcome);
                Some(history)
            }
        };
        if answer.is_ok() {
            self.done.push(mark.clone());
        }
        Some(Answered { mark, history })
    }

    /// Asks for `mark` before whatever waits: it belongs to the one before it.
    fn goes_on_with(&mut self, mark: ChangeMark, by: By) {
        let then = None;
        let asks = Asks { mark, then, by };
        self.waiting.push_front(Waits::Mark(Box::new(asks)));
    }

    fn came(&mut self, history: ForHistory, outcome: StepOutcome<Operation>) {
        self.news.push(StepNews::Came {
            step: history.step,
            outcome: Box::new(outcome),
        });
    }

    /// What `step` was is known now, or that it changed nothing. An undo that waits for it knows what to ask then.
    fn became(&mut self, step: StepId, what: Option<Step<Marks>>) {
        let is_it = |it: &Waits| *it == Waits::Back(step);
        if let Some(at) = self.waiting.iter().position(is_it) {
            match what.clone() {
                Some(Step { sets, puts_back }) => {
                    let goes = Goes::Back;
                    let history = ForHistory { step, goes };
                    self.waiting[at] = Asks::of_history(history, puts_back, sets);
                }
                None => {
                    self.waiting.remove(at);
                }
            }
        }
        let what = what.map(|Step { sets, puts_back }| {
            Box::new(Step {
                sets: Operation::Mark(Box::new(sets)),
                puts_back: Operation::Mark(Box::new(puts_back)),
            })
        });
        self.news.push(StepNews::Became { step, what });
    }

    /// What became of the steps since this was asked last.
    pub(crate) fn news(&mut self) -> Vec<StepNews> {
        std::mem::take(&mut self.news)
    }

    /// The stream of `change` said how I stand with its files, with what review did until then.
    pub(crate) fn heard(&mut self, change: &ChangeRef) {
        self.done.retain(|mark| mark.change() != *change);
    }

    /// Whether the file at `path` of `change` counts as viewed once all of these are done. None when none is about it.
    pub(crate) fn will_be_viewed(&self, change: &ChangeRef, path: &FilePath) -> Option<bool> {
        let says = |mark: &ChangeMark| {
            let is_viewed = mark.views(path)?;
            (mark.change() == *change).then_some(is_viewed)
        };
        let waiting = self.waiting.iter().rev().find_map(|it| match it {
            Waits::Mark(asks) => says(&asks.mark),
            // The key turned it round, so before that it was the other.
            Waits::Back(step) => self.mark_of(*step).and_then(says).map(|it| !it),
        });
        let asked = || self.asked.as_ref().and_then(|asks| says(&asks.mark));
        let done = || self.done.iter().rev().find_map(says);
        waiting.or_else(asked).or_else(done)
    }
}

impl Asks {
    fn of_history(history: ForHistory, marks: Marks, other: Marks) -> Waits {
        let Marks { mark, then } = marks;
        let by = By::History { history, other };
        Waits::Mark(Box::new(Self { mark, then, by }))
    }
}

impl ChangeMark {
    pub fn change(&self) -> ChangeRef {
        let (repository, branch) = match self {
            Self::Seen(it) => (&it.repository, &it.branch),
            Self::NotSeen(it) => (&it.repository, &it.branch),
            Self::Read(it) => (&it.repository, &it.branch),
            Self::NotRead(it) => (&it.repository, &it.branch),
            Self::Viewed(it) => (&it.repository, &it.branch),
            Self::NotViewed(it) => (&it.repository, &it.branch),
        };
        ChangeRef {
            repository: repository.clone(),
            branch: branch.clone(),
        }
    }

    /// Whether the file at `path` is viewed after it. None when it is about something else.
    fn views(&self, path: &FilePath) -> Option<bool> {
        match self {
            Self::Seen(_) | Self::NotSeen(_) | Self::Read(_) | Self::NotRead(_) => None,
            Self::Viewed(it) => (it.path == path.as_str()).then_some(true),
            Self::NotViewed(it) => (it.path == path.as_str()).then_some(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use komrade_hq_shell::{History, Sends, Undo};
    use komrade_review_api::{MarkMoves, SeenMark, ViewState};

    use super::*;

    fn change() -> ChangeRef {
        ChangeRef {
            repository: "example.com/acme/widgets".parse().expect("a repository"),
            branch: "feature/new".to_owned(),
        }
    }

    fn viewed(path: &str) -> ChangeMark {
        let ChangeRef { repository, branch } = change();
        ChangeMark::Viewed(MarkViewed {
            repository,
            branch,
            head: "1".repeat(40),
            base: "0".repeat(40),
            path: path.to_owned(),
        })
    }

    fn alone(mark: ChangeMark) -> Operation {
        Operation::Mark(Box::new(Marks { mark, then: None }))
    }

    fn not_viewed(path: &str) -> ChangeMark {
        let ChangeRef { repository, branch } = change();
        ChangeMark::NotViewed(UnmarkViewed {
            repository,
            branch,
            path: path.to_owned(),
        })
    }

    #[test]
    fn a_mark_waits_until_the_one_before_it_is_answered() {
        let mut marking = Marking::default();
        marking.push(viewed("a.rs"), None, None);
        assert_eq!(marking.go_on(), Some(viewed("a.rs")));
        marking.push(not_viewed("a.rs"), None, None);
        assert_eq!(marking.go_on(), None);

        let refused = NotMarked::NotAnswered {
            reason: "no daemon".to_owned(),
        };
        marking.answered(&Err(refused), &Refusals::default(), &BTreeSet::new());
        assert_eq!(
            marking.go_on(),
            Some(not_viewed("a.rs")),
            "a refusal stops none of the others"
        );
    }

    #[test]
    fn the_same_mark_again_waits_once() {
        let mut marking = Marking::default();
        marking.push(viewed("a.rs"), None, None);
        marking.go_on();
        marking.push(viewed("a.rs"), None, None);
        marking.answered(
            &Ok(MarkWas::Viewed(ViewState::NotViewed)),
            &Refusals::default(),
            &BTreeSet::new(),
        );
        assert_eq!(marking.go_on(), None);
        marking.push(viewed("a.rs"), None, None);
        assert_eq!(marking.go_on(), Some(viewed("a.rs")));
    }

    #[test]
    fn what_i_marked_last_counts_until_the_stream_says_it() {
        let (path, other) = (FilePath::new("a.rs"), FilePath::new("b.rs"));
        let mut marking = Marking::default();
        marking.push(viewed("a.rs"), None, None);
        marking.go_on();
        marking.push(viewed("b.rs"), None, None);
        assert_eq!(marking.will_be_viewed(&change(), &path), Some(true));
        marking.push(not_viewed("a.rs"), None, None);
        assert_eq!(marking.will_be_viewed(&change(), &path), Some(false));
        assert_eq!(marking.will_be_viewed(&change(), &other), Some(true));

        for _ in 0..3 {
            marking.answered(
                &Ok(MarkWas::Viewed(ViewState::NotViewed)),
                &Refusals::default(),
                &BTreeSet::new(),
            );
            marking.go_on();
        }
        assert_eq!(marking.will_be_viewed(&change(), &path), Some(false));
        marking.heard(&change());
        assert_eq!(marking.will_be_viewed(&change(), &path), None);
    }

    const WAS_NOT_VIEWED: MarkWas = MarkWas::Viewed(ViewState::NotViewed);
    const WAS_VIEWED: MarkWas = MarkWas::Viewed(ViewState::Viewed);

    #[test]
    fn a_mark_that_is_taken_back_at_once_goes_and_what_i_mark_after_that_stays() {
        let path = FilePath::new("a.rs");
        let step = StepId::new("marks", 1);
        let mut marking = Marking::default();
        marking.push(viewed("a.rs"), None, None);
        marking.go_on();
        assert_eq!(marking.news(), [StepNews::Began(step)]);

        marking.push_back_of(step);
        assert_eq!(marking.will_be_viewed(&change(), &path), Some(false));
        marking.push(viewed("a.rs"), None, None);
        assert_eq!(marking.will_be_viewed(&change(), &path), Some(true));

        let mut asked = Vec::new();
        for was in [WAS_NOT_VIEWED, WAS_VIEWED, WAS_NOT_VIEWED] {
            marking.answered(&Ok(was), &Refusals::default(), &BTreeSet::new());
            asked.extend(marking.go_on());
        }
        assert_eq!(asked, [not_viewed("a.rs"), viewed("a.rs")]);
        let what = Step {
            sets: alone(viewed("a.rs")),
            puts_back: alone(not_viewed("a.rs")),
        };
        let news = marking.news();
        let became = |step| StepNews::Became {
            step,
            what: Some(Box::new(what.clone())),
        };
        let next = StepId::new("marks", 2);
        let [began, first, came, second] = &news[..] else {
            panic!("four of them, and not {news:?}");
        };
        assert_eq!(*began, StepNews::Began(next));
        assert_eq!((first, second), (&became(step), &became(next)));
        assert!(matches!(
            came,
            StepNews::Came { step: of, outcome }
                if *of == step && matches!(**outcome, StepOutcome::Done { .. })
        ));
    }

    #[test]
    fn a_mark_that_changed_nothing_or_was_refused_is_no_step_and_has_nothing_to_take_back() {
        let refused = Err(NotMarked::NotViewed(MarkViewedError::NoFiles));
        for answer in [Ok(WAS_VIEWED), refused] {
            let step = StepId::new("marks", 1);
            let mut marking = Marking::default();
            marking.push(viewed("a.rs"), None, None);
            marking.go_on();
            marking.push_back_of(step);
            marking.answered(&answer, &Refusals::default(), &BTreeSet::new());

            let nothing = StepNews::Became { step, what: None };
            assert_eq!(marking.news(), [StepNews::Began(step), nothing]);
            assert_eq!(marking.go_on(), None);
        }
    }

    #[test]
    fn a_seen_mark_goes_back_to_the_one_that_it_replaced_or_to_none() {
        let seen = |head: &str| {
            let ChangeRef { repository, branch } = change();
            ChangeMark::Seen(MarkSeen {
                repository,
                branch,
                head: head.to_owned(),
                base: "0".repeat(40),
            })
        };
        let was = |head: &str| komrade_review_api::SeenMark {
            head: head.to_owned(),
            base: "0".repeat(40),
        };
        let ChangeRef { repository, branch } = change();
        let not_seen = ChangeMark::NotSeen(UnmarkSeen { repository, branch });
        for (mark, before, puts_back) in [
            (seen("2"), Some(was("1")), Some(seen("1"))),
            (seen("2"), None, Some(not_seen.clone())),
            (seen("2"), Some(was("2")), None),
            (not_seen.clone(), Some(was("2")), Some(seen("2"))),
            (not_seen, None, None),
        ] {
            let step = step_of_mark(&mark, &MarkWas::Seen(before), None);
            let back = step.map(|it| it.puts_back);
            assert_eq!(back, puts_back);
        }
    }

    const SEEN: &str = "2";
    const BEFORE: &str = "1";

    fn seen(head: &str) -> ChangeMark {
        let ChangeRef { repository, branch } = change();
        ChangeMark::Seen(MarkSeen {
            repository,
            branch,
            head: head.to_owned(),
            base: "0".to_owned(),
        })
    }

    fn read(head: &str, moves: MarkMoves) -> ChangeMark {
        let ChangeRef { repository, branch } = change();
        ChangeMark::Read(MarkRead {
            repository,
            branch,
            head: head.to_owned(),
            moves,
        })
    }

    fn not_read() -> ChangeMark {
        let ChangeRef { repository, branch } = change();
        ChangeMark::NotRead(MarkUnread {
            repository,
            branch,
            from: Some(SEEN.to_owned()),
        })
    }

    fn was_seen(head: &str) -> MarkWas {
        MarkWas::Seen(Some(SeenMark {
            head: head.to_owned(),
            base: "0".to_owned(),
        }))
    }

    fn read_went(was: Option<&str>, is: Option<&str>) -> MarkWas {
        let [was, is] = [was, is].map(|it| it.map(str::to_owned));
        MarkWas::Read { was, is }
    }

    /// `R`, `⌘Z` and `⇧⌘Z` one after the other, with a history that hears of it.
    #[derive(Default)]
    struct Window {
        marking: Marking,
        refusals: Refusals,
        gone: BTreeSet<ChangeRef>,
        history: History<Operation>,
    }

    impl Window {
        fn hears(&mut self) {
            for news in self.marking.news() {
                news.tell(&mut self.history);
            }
        }

        fn presses_r(&mut self) {
            let read = read(SEEN, MarkMoves::Forward);
            self.marking.push(seen(SEEN), Some(read), None);
            self.hears();
        }

        fn sends(&mut self, sends: Sends<Operation>) {
            let Sends {
                step,
                goes,
                operation: Operation::Mark(marks),
                other: Operation::Mark(other),
            } = sends
            else {
                panic!("only marks were set");
            };
            let history = ForHistory { step, goes };
            self.marking.push_for(history, *marks, *other);
        }

        fn undoes(&mut self) {
            match self.history.undo().expect("a step") {
                Undo::Send(sends) => self.sends(sends),
                Undo::WhenAnswered(step) => self.marking.push_back_of(step),
                other => panic!("nobody asked me anything: {other:?}"),
            }
        }

        fn redoes(&mut self) {
            let sends = self.history.redo().expect("it was taken back");
            self.sends(sends);
        }

        /// Answers each mark that is asked for with the next of `answers`, and says which those were.
        fn answers(&mut self, answers: Vec<Result<MarkWas, NotMarked>>) -> Vec<ChangeMark> {
            let mut asked = Vec::new();
            for answer in answers {
                asked.extend(self.marking.go_on());
                let asked = self.marking.answered(&answer, &self.refusals, &self.gone);
                if let Some(history) = asked.and_then(|it| it.history) {
                    self.refusals.marked(history, answer.as_ref().map(|_| ()));
                }
                self.hears();
            }
            assert_eq!(self.marking.go_on(), None, "nothing more is asked");
            asked
        }
    }

    #[test]
    fn r_is_one_step_that_takes_both_marks_back_and_sets_them_again() {
        for (before, put_back) in [
            (Some(BEFORE), read(BEFORE, MarkMoves::From(SEEN.to_owned()))),
            (None, not_read()),
        ] {
            let mut window = Window::default();
            window.presses_r();
            window.answers(vec![
                Ok(was_seen(BEFORE)),
                Ok(read_went(before, Some(SEEN))),
            ]);

            for _ in 0..2 {
                window.undoes();
                let asked =
                    window.answers(vec![Ok(was_seen(SEEN)), Ok(read_went(Some(SEEN), before))]);
                assert_eq!(asked, [seen(BEFORE), put_back.clone()]);
                assert!(!window.history.can_undo(), "it was one step");

                window.redoes();
                let asked = window.answers(vec![
                    Ok(was_seen(BEFORE)),
                    Ok(read_went(before, Some(SEEN))),
                ]);
                assert_eq!(asked, [seen(SEEN), read(SEEN, MarkMoves::Forward)]);
            }
        }
    }

    #[test]
    fn r_that_i_take_back_at_once_goes_back_once_both_marks_are_there() {
        let mut window = Window::default();
        window.presses_r();
        window.undoes();
        let asked = window.answers(vec![
            Ok(was_seen(BEFORE)),
            Ok(read_went(None, Some(SEEN))),
            Ok(was_seen(SEEN)),
            Ok(read_went(Some(SEEN), None)),
        ]);
        let forward = read(SEEN, MarkMoves::Forward);
        assert_eq!(asked, [seen(SEEN), forward, seen(BEFORE), not_read()]);
        assert!(!window.history.can_undo() && window.history.can_redo());
    }

    #[test]
    fn a_read_mark_that_r_did_not_move_stays_when_i_take_r_back() {
        let refused = || {
            let ChangeRef { repository, branch } = change();
            NotMarked::NotRead(MarkError::UnknownChange { repository, branch })
        };
        // It is past what I saw, or it is there already, or it was not set.
        for answer in [
            Ok(read_went(Some("3"), Some("3"))),
            Ok(read_went(Some(SEEN), Some(SEEN))),
            Err(refused()),
        ] {
            let mut window = Window::default();
            window.presses_r();
            window.answers(vec![Ok(was_seen(BEFORE)), answer]);
            window.undoes();
            assert_eq!(window.answers(vec![Ok(was_seen(SEEN))]), [seen(BEFORE)]);
        }
    }

    #[test]
    fn r_that_only_read_the_change_is_a_step_and_one_that_did_nothing_is_none() {
        let mut window = Window::default();
        window.presses_r();
        window.answers(vec![Ok(was_seen(SEEN)), Ok(read_went(None, Some(SEEN)))]);
        window.undoes();
        assert_eq!(
            window.answers(vec![Ok(read_went(Some(SEEN), None))]),
            [not_read()]
        );

        let mut window = Window::default();
        window.presses_r();
        window.answers(vec![
            Ok(was_seen(SEEN)),
            Ok(read_went(Some(SEEN), Some(SEEN))),
        ]);
        assert!(!window.history.can_undo());
    }

    #[test]
    fn an_undo_of_r_that_stops_between_its_marks_is_tried_again_with_both() {
        let mut window = Window::default();
        window.presses_r();
        window.answers(vec![Ok(was_seen(BEFORE)), Ok(read_went(None, Some(SEEN)))]);
        let not_answered = NotMarked::NotAnswered {
            reason: "no daemon".to_owned(),
        };
        window.undoes();
        window.answers(vec![Ok(was_seen(SEEN)), Err(not_answered)]);

        window.undoes();
        let asked = window.answers(vec![Ok(was_seen(BEFORE)), Ok(read_went(Some(SEEN), None))]);
        assert_eq!(asked, [seen(BEFORE), not_read()]);
        window.redoes();
        let asked = window.answers(vec![Ok(was_seen(BEFORE)), Ok(read_went(None, Some(SEEN)))]);
        assert_eq!(asked, [seen(SEEN), read(SEEN, MarkMoves::Forward)]);
    }

    #[test]
    fn a_redo_that_finds_the_read_mark_further_on_leaves_it_there_for_the_next_undo_too() {
        let mut window = Window::default();
        window.presses_r();
        window.answers(vec![Ok(was_seen(SEEN)), Ok(read_went(None, Some(SEEN)))]);
        window.undoes();
        window.answers(vec![Ok(read_went(Some(SEEN), None))]);

        window.redoes();
        window.answers(vec![Ok(read_went(Some("3"), Some("3")))]);
        assert!(!window.history.can_undo(), "it set nothing");
    }

    #[test]
    fn a_read_mark_that_moved_on_since_r_stays_when_i_take_r_back() {
        let mut window = Window::default();
        window.presses_r();
        window.answers(vec![
            Ok(was_seen(BEFORE)),
            Ok(read_went(Some(BEFORE), Some(SEEN))),
        ]);
        window.undoes();
        let from = MarkMoves::From(SEEN.to_owned());
        let stays = || Ok(read_went(Some("3"), Some("3")));
        let asked = window.answers(vec![Ok(was_seen(SEEN)), stays()]);
        assert_eq!(asked, [seen(BEFORE), read(BEFORE, from)]);

        // Set again it leaves the read mark, and so does the undo after that.
        window.redoes();
        window.answers(vec![Ok(was_seen(BEFORE)), stays()]);
        window.undoes();
        assert_eq!(window.answers(vec![Ok(was_seen(SEEN))]), [seen(BEFORE)]);
    }

    /// I viewed `a.rs` and then `b.rs`.
    fn viewed_two() -> Window {
        let mut window = Window::default();
        for path in ["a.rs", "b.rs"] {
            window.marking.push(viewed(path), None, None);
            window.hears();
            window.answers(vec![Ok(WAS_NOT_VIEWED)]);
        }
        window
    }

    #[test]
    fn an_undo_of_a_mark_stays_when_what_stands_in_its_way_passes() {
        let ChangeRef { repository, branch } = change();
        let not_known = MarkViewedError::UnknownChange { repository, branch };
        let reason = "a file could not be read".to_owned();
        let path = "b.rs".to_owned();
        for (why, asked_next) in [
            (NotMarked::NotViewed(MarkViewedError::NoFiles), "b.rs"),
            (
                NotMarked::NotSeen(MarkSeenError::NotRead { reason }),
                "b.rs",
            ),
            (NotMarked::NotViewed(not_known.clone()), "b.rs"),
            (
                NotMarked::NotViewed(MarkViewedError::NoSuchFile { path }),
                "a.rs",
            ),
        ] {
            let mut window = viewed_two();
            window.undoes();
            window.answers(vec![Err(why.clone())]);
            window.undoes();
            let asked = window.answers(vec![Ok(WAS_VIEWED)]);
            assert_eq!(asked, [not_viewed(asked_next)], "{why:?}");
        }

        let mut window = viewed_two();
        window.gone.insert(change());
        window.undoes();
        window.answers(vec![Err(NotMarked::NotViewed(not_known))]);
        window.undoes();
        let asked = window.answers(vec![Ok(WAS_VIEWED)]);
        assert_eq!(asked, [not_viewed("a.rs")], "its change left the inbox");
    }

    #[test]
    fn a_step_that_is_refused_twice_in_a_row_for_the_same_reason_lets_the_ones_before_it_go() {
        let no_files = || Err(NotMarked::NotViewed(MarkViewedError::NoFiles));
        let not_answered = || {
            let reason = "no daemon".to_owned();
            Err(NotMarked::NotAnswered { reason })
        };
        for (answers, asked_next) in [
            (vec![no_files()], "b.rs"),
            (vec![no_files(), no_files()], "a.rs"),
            (vec![no_files(), not_answered(), no_files()], "b.rs"),
            (vec![not_answered(), not_answered()], "b.rs"),
        ] {
            let mut window = viewed_two();
            for answer in answers.clone() {
                window.undoes();
                window.answers(vec![answer]);
            }
            window.undoes();
            let asked = window.answers(vec![Ok(WAS_VIEWED)]);
            assert_eq!(asked, [not_viewed(asked_next)], "{answers:?}");
        }
    }

    #[test]
    fn a_refusal_from_before_a_step_was_taken_back_does_not_count_once_it_is_set_again() {
        let no_files = || Err(NotMarked::NotViewed(MarkViewedError::NoFiles));
        let mut window = viewed_two();
        window.undoes();
        window.answers(vec![no_files()]);
        window.undoes();
        window.answers(vec![Ok(WAS_VIEWED)]);
        window.redoes();
        window.answers(vec![Ok(WAS_NOT_VIEWED)]);
        window.undoes();
        window.answers(vec![no_files()]);
        window.undoes();
        assert_eq!(window.answers(vec![Ok(WAS_VIEWED)]), [not_viewed("b.rs")]);
    }
}
