//! What I mark on a change, on its way to review: that I have seen it, and that I viewed a file of it.
//!
//! The marks themselves come back on the stream of the change, so an answer only says why there is none.

use std::collections::VecDeque;

use komrade_hq_shell::{ChangeRef, FilePath};
use komrade_review_api::{
    MarkError, MarkRead, MarkSeen, MarkSeenError, MarkViewed, MarkViewedError, UnmarkViewed,
};

/// What review is asked to do with a mark of mine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeMark {
    /// I have seen the change as it is on the screen.
    Seen(MarkSeen),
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
    waiting: VecDeque<ChangeMark>,
    asked: Option<ChangeMark>,
    done: Vec<ChangeMark>,
}

impl Marking {
    /// I set `mark`, or take it back. The same one again, while it is on its way, asks for nothing more.
    pub(crate) fn push(&mut self, mark: ChangeMark) {
        if self.waiting.back().or(self.asked.as_ref()) != Some(&mark) {
            self.waiting.push_back(mark);
        }
    }

    /// What review is to be asked now, unless it still has to answer.
    pub(crate) fn go_on(&mut self) -> Option<ChangeMark> {
        if self.asked.is_some() {
            return None;
        }
        self.asked = self.waiting.pop_front();
        self.asked.clone()
    }

    /// Review answered what it was asked last, which this returns.
    pub(crate) fn answered(&mut self, answer: &Result<(), NotMarked>) -> Option<ChangeMark> {
        let asked = self.asked.take();
        if answer.is_ok() {
            self.done.extend(asked.clone());
        }
        asked
    }

    /// `mark` goes to review before the ones that wait.
    pub(crate) fn push_next(&mut self, mark: ChangeMark) {
        self.waiting.push_front(mark);
    }

    /// The stream of `change` said how I stand with its files, with what review did until then.
    pub(crate) fn heard(&mut self, change: &ChangeRef) {
        self.done.retain(|mark| !mark.is_on(change));
    }

    /// Whether the file at `path` of `change` counts as viewed once all of these are done. None when none is about it.
    pub(crate) fn will_be_viewed(&self, change: &ChangeRef, path: &FilePath) -> Option<bool> {
        let marks = self.done.iter().chain(&self.asked).chain(&self.waiting);
        let mut latest_first = marks.rev().filter(|mark| mark.is_on(change));
        latest_first.find_map(|mark| match mark {
            ChangeMark::Seen(_) | ChangeMark::Read(_) => None,
            ChangeMark::Viewed(it) => (it.path == path.as_str()).then_some(true),
            ChangeMark::NotViewed(it) => (it.path == path.as_str()).then_some(false),
        })
    }
}

impl ChangeMark {
    fn is_on(&self, change: &ChangeRef) -> bool {
        let (repository, branch) = match self {
            Self::Seen(it) => (&it.repository, &it.branch),
            Self::Read(it) => (&it.repository, &it.branch),
            Self::Viewed(it) => (&it.repository, &it.branch),
            Self::NotViewed(it) => (&it.repository, &it.branch),
        };
        (repository, branch) == (&change.repository, &change.branch)
    }
}

#[cfg(test)]
mod tests {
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
        marking.push(viewed("a.rs"));
        assert_eq!(marking.go_on(), Some(viewed("a.rs")));
        marking.push(not_viewed("a.rs"));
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
        marking.push(viewed("a.rs"));
        marking.go_on();
        marking.push(viewed("a.rs"));
        marking.answered(&Ok(()));
        assert_eq!(marking.go_on(), None);
        marking.push(viewed("a.rs"));
        assert_eq!(marking.go_on(), Some(viewed("a.rs")));
    }

    #[test]
    fn what_i_marked_last_counts_until_the_stream_says_it() {
        let (path, other) = (FilePath::new("a.rs"), FilePath::new("b.rs"));
        let mut marking = Marking::default();
        marking.push(viewed("a.rs"));
        marking.go_on();
        marking.push(viewed("b.rs"));
        assert_eq!(marking.will_be_viewed(&change(), &path), Some(true));
        marking.push(not_viewed("a.rs"));
        assert_eq!(marking.will_be_viewed(&change(), &path), Some(false));
        assert_eq!(marking.will_be_viewed(&change(), &other), Some(true));

        for _ in 0..3 {
            marking.answered(&Ok(()));
            marking.go_on();
        }
        assert_eq!(marking.will_be_viewed(&change(), &path), Some(false));
        marking.heard(&change());
        assert_eq!(marking.will_be_viewed(&change(), &path), None);
    }
}
