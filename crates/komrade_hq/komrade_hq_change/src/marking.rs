//! What I mark on a change, on its way to review: that I have seen it, and that I viewed a file of it.
//!
//! The marks themselves come back on the stream of the change. An answer says what was there before, or why there is none.

use std::collections::VecDeque;

use komrade_hq_shell::{ChangeRef, FilePath, Goes, StepId};
use komrade_review_api::{
    MarkError, MarkRead, MarkSeen, MarkSeenError, MarkViewed, MarkViewedError, UnmarkSeen,
    UnmarkViewed,
};

use crate::undoing::{ForHistory, MarkWas, Operation, StepNews, came_of_marking, step_of_mark};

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
    History(ForHistory),
    /// The mark before it, of the same press.
    TheOneBefore,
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

    /// An undo or a redo asks for `mark`.
    pub(crate) fn push_for(&mut self, history: ForHistory, mark: ChangeMark) {
        let by = By::History(history);
        self.waiting.push_back(Waits::Mark(Box::new(Asks {
            mark,
            then: None,
            by,
        })));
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
        let is_it = |it: &&Asks| matches!(&it.by, By::Me { step: of, .. } if *of == step);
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
    pub(crate) fn answered(&mut self, answer: &Result<MarkWas, NotMarked>) -> Option<Answered> {
        let Asks { mark, then, by } = self.asked.take()?;
        let history = match by {
            By::Me { step, viewed } => {
                let what = answer.as_ref().ok();
                let what = what.and_then(|was| step_of_mark(&mark, was, viewed));
                self.goes_back(step, what.as_ref().map(|it| &it.puts_back));
                let what = what.map(Box::new);
                self.news.push(StepNews::Became { step, what });
                None
            }
            By::History(history) => {
                self.news.push(StepNews::Came {
                    step: history.step,
                    outcome: Box::new(came_of_marking(&mark, answer)),
                });
                Some(history)
            }
            By::TheOneBefore => None,
        };
        if answer.is_ok() {
            self.done.push(mark.clone());
            let then = then.map(|mark| Asks {
                mark,
                then: None,
                by: By::TheOneBefore,
            });
            let then = then.map(|asks| Waits::Mark(Box::new(asks)));
            then.into_iter().for_each(|it| self.waiting.push_front(it));
        }
        Some(Answered { mark, history })
    }

    /// What takes `step` back is known now, or that nothing does.
    fn goes_back(&mut self, step: StepId, puts_back: Option<&Operation>) {
        let is_it = |it: &Waits| *it == Waits::Back(step);
        let Some(at) = self.waiting.iter().position(is_it) else {
            return;
        };
        match puts_back {
            Some(Operation::Mark(mark)) => {
                let goes = Goes::Back;
                self.waiting[at] = Waits::Mark(Box::new(Asks {
                    mark: mark.clone(),
                    then: None,
                    by: By::History(ForHistory { step, goes }),
                }));
            }
            Some(Operation::Change(_) | Operation::Delete(_) | Operation::Restore(_)) | None => {
                self.waiting.remove(at);
            }
        }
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

impl ChangeMark {
    pub fn change(&self) -> ChangeRef {
        let (repository, branch) = match self {
            Self::Seen(it) => (&it.repository, &it.branch),
            Self::NotSeen(it) => (&it.repository, &it.branch),
            Self::Read(it) => (&it.repository, &it.branch),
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
            Self::Seen(_) | Self::NotSeen(_) | Self::Read(_) => None,
            Self::Viewed(it) => (it.path == path.as_str()).then_some(true),
            Self::NotViewed(it) => (it.path == path.as_str()).then_some(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use komrade_hq_shell::{Step, StepOutcome};
    use komrade_review_api::ViewState;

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
        marking.answered(&Err(refused));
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
        marking.answered(&Ok(MarkWas::Viewed(ViewState::NotViewed)));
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
            marking.answered(&Ok(MarkWas::Viewed(ViewState::NotViewed)));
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
            marking.answered(&Ok(was));
            asked.extend(marking.go_on());
        }
        assert_eq!(asked, [not_viewed("a.rs"), viewed("a.rs")]);
        let what = Step {
            sets: Operation::Mark(viewed("a.rs")),
            puts_back: Operation::Mark(not_viewed("a.rs")),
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
            marking.answered(&answer);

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
            assert_eq!(back, puts_back.map(Operation::Mark));
        }
    }
}
