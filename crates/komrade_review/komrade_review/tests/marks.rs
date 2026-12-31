//! Scenarios about the read mark: setting it and taking it away, how I stand with a change for its head,
//! the count of new commits, and how long the marks of a change that went are kept.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use std::collections::BTreeSet;

use chrono::TimeDelta;
use common::{HEAD, NEXT_HEAD, Scene};
use komrade_review::{
    Answer, BaseRead, BranchName, ChangeDiff, ChangeHead, ChangeId, ChangeMarks, ChangeUpdate,
    CommitId, CommitRange, CommitsSince, Input, KeptReviewLog, LastVerdict, ListedReviewLog,
    ListedReviewLogs, LoadedChangeMarks, Looked, MarkError, MarkMoves, MarkedRead, Output,
    PullRequestSummary, ReadError, ReadState, Request, Review, ReviewEvent, ReviewLogSummary,
    SinceMark, SinceVerdict, StatedBranch, Ticket, Verdict, VerdictNow,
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

fn from_to(from: &str, to: &str) -> CommitRange {
    CommitRange {
        base: commit(from),
        head: commit(to),
    }
}

/// What review asks its clone to count, as one range for each.
fn asks_the_clone(outputs: &[Output]) -> Vec<CommitRange> {
    let asks = outputs.iter().filter_map(|output| match output {
        Output::LookForCommits { range, .. } => Some(range.clone()),
        _ => None,
    });
    asks.collect()
}

/// The answer when the read mark went from `was` to `is`.
fn went(was: Option<&str>, is: &str) -> Answer {
    let (was, is) = (was.map(commit), Some(commit(is)));
    Answer::MarkedRead(Ok(MarkedRead { was, is }))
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
                            | ReviewEvent::HeadCounted { .. }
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
    /// Where review said last that my read mark is.
    read: Option<CommitId>,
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
            read: None,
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
        let outputs = self.review.handle(input, self.scene.at(minutes));
        for output in &outputs {
            match output {
                Output::Answer {
                    answer: Answer::MarkedRead(Ok(MarkedRead { is, .. })),
                    ..
                } => self.read.clone_from(is),
                Output::Answer {
                    answer: Answer::MarkedUnread(Ok(Some(_))),
                    ..
                } => self.read = None,
                _ => {}
            }
        }
        outputs
    }

    fn ask(&mut self, minutes: i64, request: Request) -> Vec<Output> {
        let id = Ticket::new(self.next_request);
        self.next_request += 1;
        self.handle(minutes, Input::Requested { id, request })
    }

    /// The read mark goes to `head` at once, wherever it is, and no clone is asked.
    fn mark_read(&mut self, minutes: i64, head: &str) -> Vec<Output> {
        let is = self.read.clone();
        self.mark_read_moving(
            minutes,
            head,
            is.map_or(MarkMoves::Forward, MarkMoves::From),
        )
    }

    /// I saw all of `head`, so the read mark goes there, and never back.
    fn mark_read_forward(&mut self, minutes: i64, head: &str) -> Vec<Output> {
        self.mark_read_moving(minutes, head, MarkMoves::Forward)
    }

    fn mark_read_moving(&mut self, minutes: i64, head: &str, moves: MarkMoves) -> Vec<Output> {
        let change = self.one.clone();
        self.ask(
            minutes,
            Request::MarkRead {
                change,
                head: commit(head),
                moves,
            },
        )
    }

    /// The clone was asked how many commits `to` has past `from`, and says so.
    fn looked(
        &mut self,
        from: &str,
        to: &str,
        held: Result<CommitsSince, ReadError>,
    ) -> Vec<Output> {
        let looked = Input::CommitsLookedFor {
            repository: self.scene.widgets(),
            range: from_to(from, to),
            held,
        };
        self.handle(9, looked)
    }

    fn mark_unread(&mut self, minutes: i64) -> Vec<Output> {
        let change = self.one.clone();
        self.ask(minutes, Request::MarkUnread { change, from: None })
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
    fn fetched(&mut self, minutes: i64, head: &str, counted: Vec<SinceMark>) -> Vec<Output> {
        let change = self.one.clone();
        self.handle(
            minutes,
            Input::Fetched {
                change,
                which: match head {
                    LOCAL_HEAD => ChangeHead::Local,
                    _ => ChangeHead::Pushed,
                },
                against: BranchName::new("main").unwrap(),
                range: CommitRange {
                    base: commit(MERGE_BASE),
                    head: commit(head),
                },
                base: BaseRead::Done,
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
    assert_eq!(answer(&read), went(None, HEAD));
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
    assert_eq!(answer(&again), went(Some(HEAD), HEAD));
    assert_eq!(about_marks(&again), []);
}

#[test]
fn a_mark_that_only_moves_forward_stays_when_the_head_has_nothing_past_it() {
    let mut stage = Stage::new();
    stage.mark_read(1, NEXT_HEAD);

    // The change moved on, and the screen has the files of an earlier head still.
    stage.deliver(2, LOCAL_HEAD);
    let asked = stage.mark_read_forward(3, HEAD);
    assert_eq!(asks_the_clone(&asked), [from_to(NEXT_HEAD, HEAD)]);
    let stays = stage.looked(NEXT_HEAD, HEAD, Ok(CommitsSince::Counted(0)));
    assert_eq!(answer(&stays), went(Some(NEXT_HEAD), NEXT_HEAD));
    assert_eq!(about_marks(&stays), []);

    // At one that has something past it, it goes there.
    stage.mark_read_forward(4, LOCAL_HEAD);
    let goes = stage.looked(NEXT_HEAD, LOCAL_HEAD, Ok(CommitsSince::Counted(1)));
    assert_eq!(answer(&goes), went(Some(NEXT_HEAD), LOCAL_HEAD));
    assert_eq!(stage.state(), Some(ReadState::Read));
}

#[test]
fn a_mark_that_moves_from_one_head_alone_stays_when_it_is_at_another_one() {
    let mut stage = Stage::new();
    let from = |head: &str| MarkMoves::From(commit(head));

    // I read more since.
    stage.mark_read(1, LOCAL_HEAD);
    let stays = stage.mark_read_moving(2, HEAD, from(NEXT_HEAD));
    assert_eq!(answer(&stays), went(Some(LOCAL_HEAD), LOCAL_HEAD));
    assert_eq!(about_marks(&stays), []);
    let change = stage.one.clone();
    let not_removed = Request::MarkUnread {
        change: change.clone(),
        from: Some(commit(NEXT_HEAD)),
    };
    let stays = stage.ask(3, not_removed);
    assert_eq!(answer(&stays), Answer::MarkedUnread(Ok(None)));
    assert_eq!(about_marks(&stays), []);

    // It is there still, so it goes back, and no clone is asked.
    let goes = stage.mark_read_moving(4, HEAD, from(LOCAL_HEAD));
    assert_eq!(asks_the_clone(&goes), []);
    assert_eq!(answer(&goes), went(Some(LOCAL_HEAD), HEAD));
    let removed = Request::MarkUnread {
        change,
        from: Some(commit(HEAD)),
    };
    let removed = stage.ask(5, removed);
    assert_eq!(
        answer(&removed),
        Answer::MarkedUnread(Ok(Some(commit(HEAD))))
    );

    // There is none any more, and none is set.
    let none = stage.mark_read_moving(6, NEXT_HEAD, from(HEAD));
    assert_eq!(
        answer(&none),
        Answer::MarkedRead(Ok(MarkedRead {
            was: None,
            is: None
        }))
    );
    assert_eq!(about_marks(&none), []);
}

#[test]
fn a_mark_that_only_moves_forward_goes_at_once_when_there_is_none_or_it_is_there_already() {
    let mut stage = Stage::new();

    let first = stage.mark_read_forward(1, HEAD);
    let again = stage.mark_read_forward(2, HEAD);

    assert_eq!(answer(&first), went(None, HEAD));
    assert_eq!(answer(&again), went(Some(HEAD), HEAD));
    assert_eq!(asks_the_clone(&[first, again].concat()), []);
}

#[test]
fn when_git_cannot_say_which_is_later_a_mark_that_moves_forward_goes_to_a_head_of_now_alone() {
    let cannot_say = [Ok(CommitsSince::NotAnAncestor), Err(ReadError::NotFetched)];
    for said in cannot_say {
        // The branch was pushed again, and this is where it is now.
        let mut stage = Stage::new();
        stage.mark_read(1, HEAD);
        stage.deliver(2, NEXT_HEAD);
        stage.mark_read_forward(3, NEXT_HEAD);
        stage.looked(HEAD, NEXT_HEAD, said.clone());
        assert_eq!(stage.state(), Some(ReadState::Read), "{said:?}");

        // It was pushed again since, and the one that I saw is from before.
        let mut stage = Stage::new();
        stage.mark_read(1, NEXT_HEAD);
        stage.deliver(2, LOCAL_HEAD);
        stage.mark_read_forward(3, HEAD);
        let stays = stage.looked(NEXT_HEAD, HEAD, said.clone());
        assert_eq!(about_marks(&stays), [], "{said:?}");
    }
}

#[test]
fn a_mark_that_moves_forward_stays_when_the_clone_cannot_be_read_and_is_asked_about_the_next_time()
{
    let mut stage = Stage::new();
    stage.mark_read(1, NEXT_HEAD);
    // The branch was set back: the head of now is one from before my mark.
    let asked = stage.mark_read_forward(2, HEAD);
    assert_eq!(asks_the_clone(&asked), [from_to(NEXT_HEAD, HEAD)]);
    let stays = stage.looked(NEXT_HEAD, HEAD, Err(ReadError::Failed));
    assert_eq!(answer(&stays), went(Some(NEXT_HEAD), NEXT_HEAD));
    assert_eq!(about_marks(&stays), []);

    let again = stage.mark_read_forward(3, HEAD);
    assert_eq!(asks_the_clone(&again), [from_to(NEXT_HEAD, HEAD)]);
}

#[test]
fn a_mark_at_one_head_of_now_does_not_go_to_the_other_one_while_the_clone_lacks_a_commit() {
    let mut stage = Stage::new();
    stage.checkout_at(1, LOCAL_HEAD);
    stage.mark_read(2, LOCAL_HEAD);

    stage.mark_read_forward(3, HEAD);
    let stays = stage.looked(LOCAL_HEAD, HEAD, Err(ReadError::NotFetched));
    assert_eq!(answer(&stays), went(Some(LOCAL_HEAD), LOCAL_HEAD));
}

/// A checkout on `main` of widgets at `head`, compared with no branch, so its head is never fetched.
fn on_main_at(stage: &mut Stage, minutes: i64, head: &str) {
    let widgets = stage.scene.widgets();
    let checkout = StatedBranch {
        base: None,
        ..stage
            .scene
            .checkout_at(&widgets, "main", "main", head, minutes)
    };
    stage.one = checkout.change.clone();
    let stated = stage.scene.stated(minutes, vec![checkout]);
    stage.handle(minutes, stated);
}

fn local_state(stage: &Stage) -> Option<ReadState> {
    let changes = stage.review.changes();
    changes.read_state(&stage.one, ChangeHead::Local)
}

#[test]
fn a_head_without_a_base_that_was_set_back_is_read_once_i_opened_it() {
    let mut stage = Stage::new();
    on_main_at(&mut stage, 1, NEXT_HEAD);
    stage.mark_read(2, NEXT_HEAD);
    on_main_at(&mut stage, 3, HEAD);
    assert_eq!(local_state(&stage), Some(ReadState::Unread { new: None }));

    stage.mark_read_forward(4, HEAD);
    let looked = stage.looked(NEXT_HEAD, HEAD, Ok(CommitsSince::Counted(0)));
    assert_eq!(answer(&looked), went(Some(NEXT_HEAD), NEXT_HEAD));
    assert_eq!(local_state(&stage), Some(ReadState::Read));
    // The inbox writes its row again.
    let is_counted = Output::Emit(ReviewEvent::HeadCounted {
        change: stage.one.clone(),
        head: commit(HEAD),
    });
    assert_eq!(about_marks(&looked), [is_counted]);

    // It is told once, and stays read.
    stage.mark_read_forward(5, HEAD);
    let again = stage.looked(NEXT_HEAD, HEAD, Ok(CommitsSince::Counted(0)));
    assert_eq!(about_marks(&again), []);
    assert_eq!(local_state(&stage), Some(ReadState::Read));
}

#[test]
fn a_new_commit_without_a_base_is_read_once_i_opened_it_though_no_clone_has_it() {
    let mut stage = Stage::new();
    on_main_at(&mut stage, 1, HEAD);
    stage.mark_read(2, HEAD);
    on_main_at(&mut stage, 3, NEXT_HEAD);

    stage.mark_read_forward(4, NEXT_HEAD);
    stage.looked(HEAD, NEXT_HEAD, Err(ReadError::NotFetched));
    assert_eq!(local_state(&stage), Some(ReadState::Read));
}

#[test]
fn what_i_ask_of_the_read_mark_after_one_that_waits_for_its_clone_is_done_after_it() {
    let mut stage = Stage::new();
    stage.mark_read(1, HEAD);
    stage.deliver(2, NEXT_HEAD);

    let waits = stage.mark_read_forward(3, NEXT_HEAD);
    let after_it = stage.mark_unread(4);
    let answers = |outputs: &[Output]| {
        let answers = outputs.iter().filter_map(|output| match output {
            Output::Answer { answer, .. } => Some(answer.clone()),
            _ => None,
        });
        answers.collect::<Vec<_>>()
    };
    assert_eq!(answers(&[waits, after_it].concat()), []);

    let looked = stage.looked(HEAD, NEXT_HEAD, Ok(CommitsSince::Counted(PUSHED_COMMITS)));
    assert_eq!(
        answers(&looked),
        [
            went(Some(HEAD), NEXT_HEAD),
            Answer::MarkedUnread(Ok(Some(commit(NEXT_HEAD)))),
        ]
    );
    assert_eq!(stage.state(), Some(ReadState::Unread { new: None }));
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
            moves: MarkMoves::Forward,
        },
    );
    let unread = stage.ask(
        1,
        Request::MarkUnread {
            change: unknown,
            from: None,
        },
    );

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
        vec![SinceMark {
            mark: commit(HEAD),
            commits: CommitsSince::Counted(PUSHED_COMMITS),
        }],
    );

    let asked: Vec<BTreeSet<CommitId>> = pushed
        .iter()
        .filter_map(|output| match output {
            Output::Fetch { count_from, .. } => Some(count_from.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(asked, [BTreeSet::from([commit(HEAD)])]);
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

/// The logs that are kept, when I approved `change` at `head`.
fn decided_on(change: &ChangeId, head: &str) -> ListedReviewLogs {
    let listed = ListedReviewLog {
        log: KeptReviewLog {
            change: change.clone(),
            gone_since: None,
        },
        says: Some(ReviewLogSummary {
            last_verdict: Some(approved(head)),
            ..ReviewLogSummary::default()
        }),
    };
    ListedReviewLogs {
        logs: vec![listed],
        nameless: 0,
    }
}

fn approved(head: &str) -> LastVerdict {
    LastVerdict {
        verdict: Verdict::Approve,
        head: commit(head),
        at: Scene::new().at(1),
    }
}

#[test]
fn what_came_after_my_last_verdict_is_counted_with_the_same_fetch() {
    let mut stage = Stage::new();
    let last = approved(HEAD);
    let logs = decided_on(&stage.one, HEAD);
    let verdict = |stage: &Stage| {
        let now = stage.review.changes();
        now.verdict(&stage.one, ChangeHead::Pushed)
    };
    let with = |since| {
        Some(VerdictNow {
            last: last.clone(),
            since,
        })
    };
    let said = stage.handle(1, Input::ReviewLogsListed(logs));
    let changed = ReviewEvent::LastVerdictChanged {
        change: stage.one.clone(),
    };
    assert!(said.contains(&Output::Emit(changed)));
    assert_eq!(verdict(&stage), with(SinceVerdict::Nothing));

    stage.mark_read(1, LOCAL_HEAD);
    stage.follow(2);
    let pushed = stage.deliver(3, NEXT_HEAD);
    let asked = pushed.iter().find_map(|output| match output {
        Output::Fetch { count_from, .. } => Some(count_from.clone()),
        _ => None,
    });
    let both = BTreeSet::from([commit(HEAD), commit(LOCAL_HEAD)]);
    assert_eq!(asked, Some(both));
    assert_eq!(verdict(&stage), with(SinceVerdict::Commits { new: None }));

    let counted = |mark, commits| SinceMark {
        mark: commit(mark),
        commits: CommitsSince::Counted(commits),
    };
    let fetched = stage.fetched(
        4,
        NEXT_HEAD,
        vec![counted(HEAD, 1), counted(LOCAL_HEAD, PUSHED_COMMITS)],
    );
    let now = with(SinceVerdict::Commits { new: Some(1) });
    assert_eq!(verdict(&stage), now);
    let read = ReadState::Unread {
        new: Some(PUSHED_COMMITS),
    };
    assert_eq!(stage.state(), Some(read));
    let told = fetched.iter().find_map(|output| match output {
        Output::PublishChange {
            update: ChangeUpdate::Heads { last_verdict, .. },
            ..
        } => Some(last_verdict.clone()),
        _ => None,
    });
    assert_eq!(told, Some(now));
}

#[test]
fn a_count_that_is_missing_is_asked_for_again_and_the_one_beside_it_stays() {
    let mut stage = Stage::new();
    let logs = decided_on(&stage.one, HEAD);
    stage.handle(1, Input::ReviewLogsListed(logs));
    stage.mark_read(1, LOCAL_HEAD);
    stage.follow(2);
    stage.deliver(3, NEXT_HEAD);
    let counted = SinceMark {
        mark: commit(LOCAL_HEAD),
        commits: CommitsSince::Counted(PUSHED_COMMITS),
    };
    stage.fetched(4, NEXT_HEAD, vec![counted]);
    let read = ReadState::Unread {
        new: Some(PUSHED_COMMITS),
    };
    assert_eq!(stage.state(), Some(read));

    let nobody = Input::ChangeFollowersChanged {
        change: stage.one.clone(),
        unread: ChangeHead::Pushed,
        followers: 0,
    };
    stage.handle(5, nobody);
    let asked = stage.follow(6);
    let asked = asked.iter().find_map(|output| match output {
        Output::Fetch { count_from, .. } => Some(count_from.clone()),
        _ => None,
    });
    assert_eq!(asked, Some([commit(HEAD)].into()));
    assert_eq!(stage.state(), Some(read));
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
        vec![SinceMark {
            mark: commit(HEAD),
            commits: CommitsSince::NotAnAncestor,
        }],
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
        vec![SinceMark {
            mark: commit(HEAD),
            commits: CommitsSince::Counted(PUSHED_COMMITS),
        }],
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
    let nothing_open = stage.scene.delivery(Vec::new());
    let let_go = stage.handle(gone_at + minutes_kept, Input::Delivered(nothing_open));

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
fn marks_whose_time_is_over_stay_until_the_forge_answered_after_it() {
    let mut stage = Stage::new();
    stage.mark_read(1, HEAD);
    stage.handle(2, Input::Delivered(stage.scene.delivery(Vec::new())));
    stage.handle(2, stage.scene.stated(2, Vec::new()));
    let late = TimeDelta::days(komrade_review::ReviewConfig::KEEP_MARKS_DAYS).num_minutes() + 10;

    // Its pull request is open again, and nobody asked the forge since.
    let stated = stage.handle(late, stage.scene.stated(late, Vec::new()));
    let refreshed = stage.ask(late, Request::Refresh { repository: None });
    let answered = stage.deliver(late, HEAD);

    assert_eq!(about_marks(&stated), []);
    assert_eq!(about_marks(&refreshed), []);
    assert_eq!(
        about_marks(&answered),
        [Output::SaveChangeMarks(ChangeMarks::new(
            stage.one.clone(),
            Some(commit(HEAD)),
            None,
        ))]
    );
}

#[test]
fn marks_whose_time_is_over_stay_at_the_start_until_every_source_looked_everywhere() {
    let late = TimeDelta::days(komrade_review::ReviewConfig::KEEP_MARKS_DAYS).num_minutes() + 10;
    let scene = Scene::new();
    let one = scene.change(&scene.widgets(), "feature/one");
    let marks = |gone_since: Option<i64>| {
        let gone_since = gone_since.map(|minute| scene.at(minute));
        ChangeMarks::new(one.clone(), Some(commit(HEAD)), gone_since)
    };
    let started = |gone_since: Option<i64>| {
        let mut review = Review::new(Scene::config());
        let loaded = LoadedChangeMarks {
            marks: vec![marks(gone_since)],
            not_read: Vec::new(),
        };
        let outputs = review.handle(Input::ChangeMarksLoaded(loaded), scene.at(late));
        assert_eq!(about_marks(&outputs), []);
        review
    };
    let looked = |looked| {
        let mut input = scene.stated(late, Vec::new());
        if let Input::BranchesStated { stated, .. } = &mut input {
            stated.looked = looked;
        }
        input
    };
    let nothing_open = || Input::Delivered(scene.delivery(Vec::new()));

    // The branch is found with the rest, though the forge answered long before.
    let mut review = started(Some(1));
    let answered = review.handle(nothing_open(), scene.at(late));
    let a_part = review.handle(looked(Looked::NotEverywhere), scene.at(late));
    let not_one_place = review.handle(looked(Looked::WhereItCould), scene.at(late));
    let branch = scene.checkout(&scene.widgets(), "feature/one");
    let found = review.handle(scene.stated(late, vec![branch]), scene.at(late));
    assert_eq!(about_marks(&answered), []);
    assert_eq!(about_marks(&a_part), []);
    assert_eq!(about_marks(&not_one_place), []);
    assert_eq!(about_marks(&found), [Output::SaveChangeMarks(marks(None))]);

    // No checkout has the branch, and the forge has not said whether its pull request is open.
    let mut review = started(Some(1));
    let searched = review.handle(scene.stated(late, Vec::new()), scene.at(late));
    let answered = review.handle(nothing_open(), scene.at(late));
    assert_eq!(about_marks(&searched), []);
    assert_eq!(
        about_marks(&answered),
        [Output::RemoveChangeMarks(one.clone())]
    );

    // One that went while no daemon ran is gone from the moment that somebody can tell.
    let mut review = started(None);
    let searched = review.handle(scene.stated(late, Vec::new()), scene.at(late));
    let answered = review.handle(nothing_open(), scene.at(late + 1));
    assert_eq!(about_marks(&searched), []);
    assert_eq!(
        about_marks(&answered),
        [Output::SaveChangeMarks(marks(Some(late + 1)))]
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
        Input::ChangeMarksLoaded(LoadedChangeMarks {
            marks: vec![stage.marks(HEAD)],
            not_read: Vec::new(),
        }),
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
        Input::ChangeMarksLoaded(LoadedChangeMarks {
            marks: vec![ChangeMarks::new(one.clone(), Some(commit(HEAD)), None)],
            not_read: Vec::new(),
        }),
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
        vec![SinceMark {
            mark: commit(HEAD),
            commits: CommitsSince::Counted(LOCAL_COMMITS),
        }],
    );

    let local_fetches: Vec<(String, BTreeSet<CommitId>)> = followed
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
        [(
            "/work/widgets/.git".to_owned(),
            BTreeSet::from([commit(HEAD)])
        )]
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
