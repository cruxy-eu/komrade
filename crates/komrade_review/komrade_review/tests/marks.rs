//! Scenarios about the read mark: setting it and taking it away, how I stand with a change for its head,
//! the count of new commits, and how long the marks of a change that went are kept.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use chrono::TimeDelta;
use common::{HEAD, NEXT_HEAD, Scene};
use komrade_review::{
    Answer, ChangeDiff, ChangeHead, ChangeId, ChangeMarks, ChangeUpdate, CommitId, CommitRange,
    CommitsSince, Input, MarkError, Output, PullRequestSummary, ReadState, Request, RequestId,
    Review, ReviewEvent, SinceMark,
};

/// The commit that every head is compared with.
const MERGE_BASE: &str = "0000000000000000000000000000000000000000";

/// How many commits the push to [`NEXT_HEAD`] adds past [`HEAD`].
const PUSHED_COMMITS: u32 = 2;

/// The commit that the checkout has `feature/one` at, which is not pushed yet.
const LOCAL_HEAD: &str = "3333333333333333333333333333333333333333";

/// How many commits [`LOCAL_HEAD`] has past [`HEAD`].
const LOCAL_COMMITS: u32 = 1;

fn commit(id: &str) -> CommitId {
    CommitId::new(id).unwrap()
}

/// The answer of the only request among what review returned.
fn answer(outputs: &[Output]) -> Answer {
    let mut answers = outputs.iter().filter_map(|output| match output {
        Output::Answer { answer, .. } => Some(answer.clone()),
        _ => None,
    });
    let answer = answers.next().expect("an answer");
    assert_eq!(answers.next(), None, "one answer");
    answer
}

/// What review returned that is about the marks: what it keeps and removes, and the events of marks.
fn about_marks(outputs: &[Output]) -> Vec<Output> {
    outputs
        .iter()
        .filter(|output| {
            matches!(
                output,
                Output::SaveChangeMarks(_)
                    | Output::RemoveChangeMarks(_)
                    | Output::Emit(
                        ReviewEvent::ChangeRead { .. }
                            | ReviewEvent::ChangeMarkedUnread { .. }
                            | ReviewEvent::HeadFetched { .. }
                    )
            )
        })
        .cloned()
        .collect()
}

/// A checkout on `feature/one` of widgets, whose pull request, number 1, is at [`HEAD`].
struct Stage {
    scene: Scene,
    review: Review,
    one: ChangeId,
    next_request: u64,
}

impl Stage {
    fn new() -> Self {
        let scene = Scene::new();
        let widgets = scene.widgets();
        let mut review = Review::new(Scene::config());
        review.handle(
            scene.stated(0, vec![scene.checkout(&widgets, "feature/one")]),
            scene.at(0),
        );
        let mut stage = Self {
            one: scene.change(&widgets, "feature/one"),
            scene,
            review,
            next_request: 0,
        };
        stage.deliver(0, HEAD);
        stage
    }

    fn pull_request(&self, head: &str) -> PullRequestSummary {
        PullRequestSummary {
            head_commit: commit(head),
            ..self
                .scene
                .pull_request(&self.scene.widgets(), 1, "feature/one", "main")
        }
    }

    /// The forge delivers the pull request of `feature/one` at `head`.
    fn deliver(&mut self, minutes: i64, head: &str) -> Vec<Output> {
        let delivery = self.scene.delivery(vec![self.pull_request(head)]);
        self.handle(minutes, Input::Delivered(delivery))
    }

    fn handle(&mut self, minutes: i64, input: Input) -> Vec<Output> {
        self.review.handle(input, self.scene.at(minutes))
    }

    fn ask(&mut self, minutes: i64, request: Request) -> Vec<Output> {
        let id = RequestId::new(self.next_request);
        self.next_request += 1;
        self.handle(minutes, Input::Requested { id, request })
    }

    fn mark_read(&mut self, minutes: i64, head: &str) -> Vec<Output> {
        let change = self.one.clone();
        self.ask(
            minutes,
            Request::MarkRead {
                change,
                head: commit(head),
            },
        )
    }

    fn mark_unread(&mut self, minutes: i64) -> Vec<Output> {
        let change = self.one.clone();
        self.ask(minutes, Request::MarkUnread { change })
    }

    fn follow(&mut self, minutes: i64) -> Vec<Output> {
        let change = self.one.clone();
        self.handle(
            minutes,
            Input::ChangeFollowersChanged {
                change,
                unread: ChangeHead::Pushed,
                followers: 1,
            },
        )
    }

    /// The clones fetched `head`, and counted `commits` from `mark` when they were asked to.
    fn fetched(&mut self, minutes: i64, head: &str, counted: Option<SinceMark>) -> Vec<Output> {
        let change = self.one.clone();
        self.handle(
            minutes,
            Input::Fetched {
                change,
                range: CommitRange {
                    base: commit(MERGE_BASE),
                    head: commit(head),
                },
                diff: ChangeDiff {
                    commits: Vec::new(),
                    patch: String::new(),
                },
                counted,
            },
        )
    }

    fn state(&self) -> Option<ReadState> {
        self.review
            .changes()
            .read_state(&self.one, ChangeHead::Pushed)
    }

    fn marks(&self, read: &str) -> ChangeMarks {
        ChangeMarks::new(self.one.clone(), Some(commit(read)), None)
    }
}

#[test]
fn a_change_i_never_read_is_unread_and_reading_it_at_its_head_makes_it_read_once() {
    let mut stage = Stage::new();
    let unread_before = stage.state();

    let read = stage.mark_read(1, HEAD);
    let again = stage.mark_read(2, HEAD);

    assert_eq!(unread_before, Some(ReadState::Unread { new: None }));
    assert_eq!(answer(&read), Answer::MarkedRead(Ok(None)));
    assert_eq!(
        about_marks(&read),
        [
            Output::SaveChangeMarks(stage.marks(HEAD)),
            Output::Emit(ReviewEvent::ChangeRead {
                change: stage.one.clone(),
                head: commit(HEAD),
            }),
        ]
    );
    assert_eq!(stage.state(), Some(ReadState::Read));
    assert_eq!(answer(&again), Answer::MarkedRead(Ok(Some(commit(HEAD)))));
    assert_eq!(about_marks(&again), []);
}

#[test]
fn a_change_that_review_does_not_know_is_not_marked() {
    let mut stage = Stage::new();
    let unknown = stage.scene.change(&stage.scene.gadgets(), "feature/one");
    let refused = MarkError::UnknownChange {
        change: unknown.clone(),
    };

    let read = stage.ask(
        1,
        Request::MarkRead {
            change: unknown.clone(),
            head: commit(HEAD),
        },
    );
    let unread = stage.ask(1, Request::MarkUnread { change: unknown });

    assert_eq!(answer(&read), Answer::MarkedRead(Err(refused.clone())));
    assert_eq!(answer(&unread), Answer::MarkedUnread(Err(refused)));
    assert_eq!(about_marks(&read), []);
    assert_eq!(about_marks(&unread), []);
}

#[test]
fn marking_a_change_unread_takes_the_mark_away_and_removes_what_was_kept() {
    let mut stage = Stage::new();
    stage.mark_read(1, HEAD);

    let unread = stage.mark_unread(2);
    let again = stage.mark_unread(3);

    assert_eq!(
        answer(&unread),
        Answer::MarkedUnread(Ok(Some(commit(HEAD))))
    );
    assert_eq!(
        about_marks(&unread),
        [
            Output::RemoveChangeMarks(stage.one.clone()),
            Output::Emit(ReviewEvent::ChangeMarkedUnread {
                change: stage.one.clone(),
            }),
        ]
    );
    assert_eq!(stage.state(), Some(ReadState::Unread { new: None }));
    assert_eq!(answer(&again), Answer::MarkedUnread(Ok(None)));
    assert_eq!(about_marks(&again), []);
}

#[test]
fn a_push_past_the_mark_of_a_followed_change_is_counted_with_its_fetch() {
    let mut stage = Stage::new();
    stage.mark_read(1, HEAD);
    stage.follow(2);

    let pushed = stage.deliver(3, NEXT_HEAD);
    let unread_before_the_count = stage.state();
    let fetched = stage.fetched(
        4,
        NEXT_HEAD,
        Some(SinceMark {
            mark: commit(HEAD),
            commits: CommitsSince::Counted(PUSHED_COMMITS),
        }),
    );

    let asked: Vec<Option<CommitId>> = pushed
        .iter()
        .filter_map(|output| match output {
            Output::Fetch { count_from, .. } => Some(count_from.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(asked, [Some(commit(HEAD))]);
    assert_eq!(
        unread_before_the_count,
        Some(ReadState::Unread { new: None })
    );
    assert_eq!(
        about_marks(&fetched),
        [Output::Emit(ReviewEvent::HeadFetched {
            change: stage.one.clone(),
            head: commit(NEXT_HEAD),
        })]
    );
    let unread = ReadState::Unread {
        new: Some(PUSHED_COMMITS),
    };
    assert_eq!(stage.state(), Some(unread));
    let told: Vec<Option<ReadState>> = fetched
        .iter()
        .filter_map(|output| match output {
            Output::PublishChange {
                update: ChangeUpdate::Heads { state, .. },
                ..
            } => Some(*state),
            _ => None,
        })
        .collect();
    assert_eq!(told, [Some(unread)]);
}

#[test]
fn a_head_that_was_pushed_again_over_the_mark_is_unread_with_no_count() {
    let mut stage = Stage::new();
    stage.mark_read(1, HEAD);
    stage.follow(2);
    stage.deliver(3, NEXT_HEAD);

    stage.fetched(
        4,
        NEXT_HEAD,
        Some(SinceMark {
            mark: commit(HEAD),
            commits: CommitsSince::NotAnAncestor,
        }),
    );

    assert_eq!(stage.state(), Some(ReadState::Unread { new: None }));
}

#[test]
fn a_count_from_a_mark_that_was_moved_since_is_left_out() {
    let mut stage = Stage::new();
    stage.mark_read(1, HEAD);
    stage.follow(2);
    stage.deliver(3, NEXT_HEAD);
    stage.mark_read(4, NEXT_HEAD);

    stage.fetched(
        5,
        NEXT_HEAD,
        Some(SinceMark {
            mark: commit(HEAD),
            commits: CommitsSince::Counted(PUSHED_COMMITS),
        }),
    );

    assert_eq!(stage.state(), Some(ReadState::Read));
}

#[test]
fn the_marks_of_a_change_that_went_are_kept_for_as_long_as_review_keeps_them() {
    let mut stage = Stage::new();
    stage.mark_read(1, HEAD);
    let gone_at = 2;
    let kept_for = TimeDelta::days(komrade_review::ReviewConfig::KEEP_MARKS_DAYS);
    let minutes_kept = kept_for.num_minutes();

    let went = stage.scene.delivery(Vec::new());
    stage.handle(gone_at, Input::Delivered(went));
    let gone = stage.handle(gone_at, stage.scene.stated(gone_at, Vec::new()));
    let still_kept = stage.handle(
        gone_at + minutes_kept - 1,
        stage.scene.stated(gone_at + 1, Vec::new()),
    );
    let let_go = stage.handle(
        gone_at + minutes_kept,
        stage.scene.stated(gone_at + 2, Vec::new()),
    );

    assert_eq!(
        about_marks(&gone),
        [Output::SaveChangeMarks(ChangeMarks::new(
            stage.one.clone(),
            Some(commit(HEAD)),
            Some(stage.scene.at(gone_at)),
        ))]
    );
    assert_eq!(about_marks(&still_kept), []);
    assert_eq!(
        about_marks(&let_go),
        [Output::RemoveChangeMarks(stage.one.clone())]
    );
}

#[test]
fn a_change_that_comes_back_keeps_its_marks_and_they_count_again() {
    let mut stage = Stage::new();
    stage.mark_read(1, HEAD);
    stage.handle(2, Input::Delivered(stage.scene.delivery(Vec::new())));
    stage.handle(2, stage.scene.stated(2, Vec::new()));

    let back = stage.handle(
        3,
        stage.scene.stated(
            3,
            vec![stage.scene.checkout(&stage.scene.widgets(), "feature/one")],
        ),
    );
    stage.deliver(4, HEAD);

    assert_eq!(
        about_marks(&back),
        [Output::SaveChangeMarks(stage.marks(HEAD))]
    );
    assert_eq!(stage.state(), Some(ReadState::Read));
}

#[test]
fn marks_that_were_kept_are_taken_unless_a_mark_was_set_in_this_run() {
    let mut stage = Stage::new();
    stage.mark_read(1, NEXT_HEAD);

    stage.handle(
        2,
        Input::ChangeMarksLoaded {
            marks: vec![stage.marks(HEAD)],
        },
    );

    assert_eq!(stage.state(), Some(ReadState::Unread { new: None }));
}

#[test]
fn marks_that_were_kept_of_a_change_that_is_known_read_it() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let one = scene.change(&widgets, "feature/one");
    let mut review = Review::new(Scene::config());

    review.handle(
        Input::ChangeMarksLoaded {
            marks: vec![ChangeMarks::new(one.clone(), Some(commit(HEAD)), None)],
        },
        scene.at(0),
    );
    review.handle(
        scene.stated(0, vec![scene.checkout(&widgets, "feature/one")]),
        scene.at(0),
    );
    review.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/one",
            "main",
        )])),
        scene.at(0),
    );

    assert_eq!(
        review.changes().read_state(&one, ChangeHead::Pushed),
        Some(ReadState::Read)
    );
}

impl Stage {
    /// The checkout has `feature/one` at `commit`, committed at `minutes`, stated at `minutes`.
    fn checkout_at(&mut self, minutes: i64, commit: &str) -> Vec<Output> {
        let widgets = self.scene.widgets();
        let branch = self
            .scene
            .checkout_at(&widgets, "feature/one", "main", commit, minutes);
        let stated = self.scene.stated(minutes, vec![branch]);
        self.handle(minutes, stated)
    }

    fn follow_with(&mut self, minutes: i64, unread: ChangeHead) -> Vec<Output> {
        let change = self.one.clone();
        self.handle(
            minutes,
            Input::ChangeFollowersChanged {
                change,
                unread,
                followers: 1,
            },
        )
    }
}

#[test]
fn a_checkout_that_moves_its_branch_says_that_the_local_head_moved_when_it_was_committed() {
    let mut stage = Stage::new();
    stage.checkout_at(1, HEAD);

    let moved = stage.checkout_at(5, LOCAL_HEAD);
    let again = stage.checkout_at(6, LOCAL_HEAD);

    let local_moves = |outputs: &[Output]| -> Vec<ReviewEvent> {
        outputs
            .iter()
            .filter_map(|output| match output {
                Output::Emit(
                    event @ ReviewEvent::ChangeMoved {
                        head: ChangeHead::Local,
                        ..
                    },
                ) => Some(event.clone()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        local_moves(&moved),
        [ReviewEvent::ChangeMoved {
            change: stage.one.clone(),
            head: ChangeHead::Local,
            from: Some(commit(HEAD)),
            commit: commit(LOCAL_HEAD),
            at: stage.scene.at(5),
        }]
    );
    assert_eq!(local_moves(&again), []);
    let content = stage
        .review
        .content(&stage.one, ChangeHead::Local)
        .expect("known");
    assert_eq!(
        content.heads.local.map(|local| local.commit),
        Some(commit(LOCAL_HEAD))
    );
}

#[test]
fn the_head_that_counts_is_the_local_one_or_the_pushed_one_as_the_follower_says() {
    let mut stage = Stage::new();
    stage.checkout_at(1, LOCAL_HEAD);
    stage.mark_read(2, HEAD);

    let pushed = stage
        .review
        .changes()
        .read_state(&stage.one, ChangeHead::Pushed);
    let local = stage
        .review
        .changes()
        .read_state(&stage.one, ChangeHead::Local);

    assert_eq!(pushed, Some(ReadState::Read));
    assert_eq!(local, Some(ReadState::Unread { new: None }));
}

#[test]
fn the_local_head_of_a_followed_change_is_fetched_from_its_checkout_and_counted() {
    let mut stage = Stage::new();
    stage.checkout_at(1, LOCAL_HEAD);
    stage.mark_read(2, HEAD);

    let followed = stage.follow_with(3, ChangeHead::Local);
    let fetched = stage.fetched(
        4,
        LOCAL_HEAD,
        Some(SinceMark {
            mark: commit(HEAD),
            commits: CommitsSince::Counted(LOCAL_COMMITS),
        }),
    );

    let local_fetches: Vec<(String, Option<CommitId>)> = followed
        .iter()
        .filter_map(|output| match output {
            Output::Fetch {
                head, count_from, ..
            } if head.head == commit(LOCAL_HEAD) => {
                Some((head.source.address.clone(), count_from.clone()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        local_fetches,
        [("/work/widgets/.git".to_owned(), Some(commit(HEAD)))]
    );
    assert!(
        about_marks(&fetched).contains(&Output::Emit(ReviewEvent::HeadFetched {
            change: stage.one.clone(),
            head: commit(LOCAL_HEAD),
        }))
    );
    assert_eq!(
        stage
            .review
            .changes()
            .read_state(&stage.one, ChangeHead::Local),
        Some(ReadState::Unread {
            new: Some(LOCAL_COMMITS)
        })
    );
    assert_eq!(
        stage
            .review
            .changes()
            .read_state(&stage.one, ChangeHead::Pushed),
        Some(ReadState::Read),
        "the pushed head is the mark"
    );
}
