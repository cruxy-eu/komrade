//! Scenarios about the seen mark and the viewed marks: setting each and taking it back, a head that review does not hold
//! any more, and a file that changed since I viewed it.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use common::{HEAD, NEXT_HEAD, Scene};
use komrade_review::{
    Answer, BaseRead, BranchName, ChangeDiff, ChangeHead, ChangeId, ChangeMarks, CommitId,
    CommitRange, CommitsSince, Input, LoadedChangeMarks, MarkError, MarkMoves, MarkSeenError,
    MarkViewedError, MarkedRead, Output, PatchHash, PullRequestSummary, ReadError, Request, Review,
    ReviewEvent, Ticket, ViewState,
};

/// The commit that every head is compared with.
const MERGE_BASE: &str = "0000000000000000000000000000000000000000";

/// The one file of the change at [`HEAD`], and another one that the push does not touch.
const GREETING: &str = "src/greeting.rs";
const STAYS: &str = "src/stays.rs";

fn commit(id: &str) -> CommitId {
    CommitId::new(id).unwrap()
}

fn range(head: &str) -> CommitRange {
    CommitRange {
        base: commit(MERGE_BASE),
        head: commit(head),
    }
}

/// The patch of `path`, a file that the change makes with the line `text`.
fn patch(path: &str, text: &str) -> String {
    format!(
        "diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1 @@\n+{text}\n"
    )
}

/// What the change holds at `head`: the greeting says which head it is, and the other file says the same at each.
fn diff(head: &str) -> ChangeDiff {
    ChangeDiff {
        commits: Vec::new(),
        patch: patch(GREETING, head) + &patch(STAYS, "the same"),
    }
}

/// Who asks, by the order of asking.
fn request(number: u64) -> Ticket {
    Ticket::new(number)
}

/// What review answered to each request, in order.
fn answers(outputs: &[Output]) -> Vec<(Ticket, Answer)> {
    let answers = outputs.iter().filter_map(|output| match output {
        Output::Answer { id, answer } => Some((*id, answer.clone())),
        _ => None,
    });
    answers.collect()
}

/// The answer to the only request among what review returned.
fn answer(outputs: &[Output]) -> Answer {
    let [(_, answer)] = answers(outputs).try_into().expect("one answer");
    answer
}

/// What review keeps, removes and says of marks, and what it asks its clones for them.
fn about_marks(outputs: &[Output]) -> Vec<Output> {
    let about_marks = outputs.iter().filter(|output| {
        matches!(
            output,
            Output::SaveChangeMarks(_)
                | Output::RemoveChangeMarks(_)
                | Output::LookForCommits { .. }
                | Output::Emit(
                    ReviewEvent::ChangeSeen { .. }
                        | ReviewEvent::ChangeMarkedUnseen { .. }
                        | ReviewEvent::FileViewed { .. }
                        | ReviewEvent::FileMarkedUnviewed { .. }
                )
        )
    });
    about_marks.cloned().collect()
}

/// `feature/one` of widgets on the screen, whose pull request is at [`HEAD`], with its files.
struct Stage {
    scene: Scene,
    review: Review,
    one: ChangeId,
    asked: u64,
}

impl Stage {
    fn new() -> Self {
        let scene = Scene::new();
        let mut stage = Self {
            one: scene.change(&scene.widgets(), "feature/one"),
            scene,
            review: Review::new(Scene::config()),
            asked: 0,
        };
        let checkout = stage.scene.checkout(&stage.scene.widgets(), "feature/one");
        let stated = stage.scene.stated(0, vec![checkout]);
        stage.handle(stated);
        stage.handle(Input::ChangeFollowersChanged {
            change: stage.one.clone(),
            unread: ChangeHead::Pushed,
            followers: 1,
        });
        stage.push(HEAD);
        stage
    }

    fn handle(&mut self, input: Input) -> Vec<Output> {
        self.review.handle(input, self.scene.at(1))
    }

    /// The forge delivers the pull request at `head`, whose files are not there yet.
    fn deliver(&mut self, head: &str) {
        let widgets = self.scene.widgets();
        let pull_request = PullRequestSummary {
            head_commit: commit(head),
            ..self.scene.pull_request(&widgets, 1, "feature/one", "main")
        };
        let delivery = self.scene.delivery(vec![pull_request]);
        self.handle(Input::Delivered(delivery));
    }

    /// The branch is pushed to `head`, and the clones have its files.
    fn push(&mut self, head: &str) {
        self.deliver(head);
        self.handle(Input::Fetched {
            change: self.one.clone(),
            which: ChangeHead::Pushed,
            against: BranchName::new("main").unwrap(),
            range: range(head),
            base: BaseRead::Done,
            diff: diff(head),
            counted: Vec::new(),
        });
    }

    fn ask(&mut self, request: Request) -> Vec<Output> {
        self.asked += 1;
        self.handle(Input::Requested {
            id: Ticket::new(self.asked),
            request,
        })
    }

    fn mark_seen(&mut self, head: &str) -> Vec<Output> {
        let change = self.one.clone();
        let seen = range(head);
        self.ask(Request::MarkSeen { change, seen })
    }

    fn unmark_seen(&mut self) -> Vec<Output> {
        let change = self.one.clone();
        self.ask(Request::UnmarkSeen { change })
    }

    /// The clone says whether it holds what a seen mark at `head` names.
    fn looked(&mut self, head: &str, held: Result<(), ReadError>) -> Vec<Output> {
        self.handle(Input::CommitsLookedFor {
            repository: self.scene.widgets(),
            range: range(head),
            held: held.map(|()| CommitsSince::Counted(1)),
        })
    }

    fn mark_viewed(&mut self, head: &str, path: &str) -> Vec<Output> {
        let change = self.one.clone();
        self.ask(Request::MarkViewed {
            change,
            at: range(head),
            path: path.to_owned(),
        })
    }

    fn unmark_viewed(&mut self, path: &str) -> Vec<Output> {
        let change = self.one.clone();
        let path = path.to_owned();
        self.ask(Request::UnmarkViewed { change, path })
    }

    fn no_marks(&self) -> ChangeMarks {
        ChangeMarks::new(self.one.clone(), None, None)
    }

    fn seen_at(&self, head: &str) -> ChangeMarks {
        self.no_marks().with_seen(Some(range(head)))
    }

    fn seen(&self, head: &str) -> Output {
        Output::Emit(ReviewEvent::ChangeSeen {
            change: self.one.clone(),
            seen: range(head),
        })
    }

    fn viewed(&self, files: &[(&str, &str)]) -> ChangeMarks {
        let files = files.iter().map(|(path, text)| {
            let hash = PatchHash::of(&patch(path, text));
            ((*path).to_owned(), hash)
        });
        self.no_marks().with_viewed(files.collect())
    }
}

#[test]
fn what_is_on_the_screen_becomes_the_seen_mark_at_once_and_once() {
    let mut stage = Stage::new();

    let seen = stage.mark_seen(HEAD);
    let again = stage.mark_seen(HEAD);
    stage.push(NEXT_HEAD);
    let moved_on = stage.mark_seen(NEXT_HEAD);

    assert_eq!(answer(&seen), Answer::MarkedSeen(Ok(None)));
    assert_eq!(
        about_marks(&seen),
        [
            Output::SaveChangeMarks(stage.seen_at(HEAD)),
            stage.seen(HEAD)
        ]
    );
    assert_eq!(answer(&again), Answer::MarkedSeen(Ok(Some(range(HEAD)))));
    assert_eq!(about_marks(&again), []);
    assert_eq!(answer(&moved_on), Answer::MarkedSeen(Ok(Some(range(HEAD)))));
    assert_eq!(
        about_marks(&moved_on),
        [
            Output::SaveChangeMarks(stage.seen_at(NEXT_HEAD)),
            stage.seen(NEXT_HEAD)
        ]
    );
}

#[test]
fn a_head_that_the_change_moved_on_from_is_marked_once_the_clone_has_it() {
    let mut stage = Stage::new();
    stage.push(NEXT_HEAD);
    stage.mark_seen(NEXT_HEAD);

    let asked = stage.mark_seen(HEAD);
    let looked = stage.looked(HEAD, Ok(()));

    assert_eq!(answers(&asked), []);
    assert_eq!(
        about_marks(&asked),
        [Output::LookForCommits {
            repository: stage.scene.widgets(),
            range: range(HEAD),
        }]
    );
    assert_eq!(
        answers(&looked),
        [(request(2), Answer::MarkedSeen(Ok(Some(range(NEXT_HEAD)))))]
    );
    assert_eq!(
        about_marks(&looked),
        [
            Output::SaveChangeMarks(stage.seen_at(HEAD)),
            stage.seen(HEAD)
        ]
    );
    assert_eq!(answers(&stage.looked(HEAD, Ok(()))), []);
}

#[test]
fn what_i_did_last_with_the_seen_mark_stays_though_the_clone_answers_later() {
    let mut stage = Stage::new();
    stage.push(NEXT_HEAD);

    // Undo sets it back to a head from before, and then I have seen what is on the screen.
    let undone = stage.mark_seen(HEAD);
    let seen = stage.mark_seen(NEXT_HEAD);
    let looked = stage.looked(HEAD, Ok(()));

    assert_eq!(answers(&undone), []);
    assert_eq!(answers(&seen), []);
    assert_eq!(about_marks(&seen), []);
    assert_eq!(
        answers(&looked),
        [
            (request(1), Answer::MarkedSeen(Ok(None))),
            (request(2), Answer::MarkedSeen(Ok(Some(range(HEAD))))),
        ]
    );
    let kept = about_marks(&looked).into_iter();
    let mut kept = kept.filter(|output| matches!(output, Output::SaveChangeMarks(_)));
    assert_eq!(
        kept.next_back(),
        Some(Output::SaveChangeMarks(stage.seen_at(NEXT_HEAD)))
    );

    // The same when the mark is taken back meanwhile, and when two of them need the clone.
    stage.mark_seen(HEAD);
    stage.unmark_seen();
    stage.mark_seen(HEAD);
    let looked = stage.looked(HEAD, Ok(()));

    assert_eq!(
        answers(&looked),
        [
            (request(3), Answer::MarkedSeen(Ok(Some(range(NEXT_HEAD))))),
            (request(4), Answer::UnmarkedSeen(Ok(Some(range(HEAD))))),
            (request(5), Answer::MarkedSeen(Ok(None))),
        ]
    );
}

#[test]
fn one_that_the_clone_lacks_holds_up_nobody_and_each_that_needs_the_clone_has_it_asked() {
    let mut stage = Stage::new();
    let (lacks, holds) = ("4".repeat(40), "5".repeat(40));

    let asked = stage.mark_seen(&lacks);
    let waits = stage.mark_seen(&holds);
    let refused = stage.looked(&lacks, Err(ReadError::NotFetched));
    let marked = stage.looked(&holds, Ok(()));

    let look_for = |head: &str| Output::LookForCommits {
        repository: stage.scene.widgets(),
        range: range(head),
    };
    assert_eq!(about_marks(&asked), [look_for(&lacks)]);
    assert_eq!(about_marks(&waits), []);
    let not_read = MarkSeenError::NotRead {
        head: commit(&lacks),
        error: ReadError::NotFetched,
    };
    assert_eq!(answer(&refused), Answer::MarkedSeen(Err(not_read)));
    assert_eq!(about_marks(&refused), [look_for(&holds)]);
    assert_eq!(answer(&marked), Answer::MarkedSeen(Ok(None)));
}

#[test]
fn a_head_that_the_clone_lacks_is_not_marked_and_the_mark_of_before_stays() {
    let mut stage = Stage::new();
    stage.mark_seen(HEAD);

    stage.mark_seen(NEXT_HEAD);
    let looked = stage.looked(NEXT_HEAD, Err(ReadError::NotFetched));

    let refused = MarkSeenError::NotRead {
        head: commit(NEXT_HEAD),
        error: ReadError::NotFetched,
    };
    assert_eq!(answer(&looked), Answer::MarkedSeen(Err(refused)));
    assert_eq!(about_marks(&looked), []);
    assert_eq!(
        answer(&stage.unmark_seen()),
        Answer::UnmarkedSeen(Ok(Some(range(HEAD))))
    );
}

#[test]
fn a_change_that_went_while_the_clone_was_asked_is_not_marked() {
    let mut stage = Stage::new();
    stage.mark_seen(NEXT_HEAD);
    let nothing = stage.scene.delivery(Vec::new());
    stage.handle(Input::Delivered(nothing));
    let no_checkout = stage.scene.stated(2, Vec::new());
    stage.handle(no_checkout);

    let looked = stage.looked(NEXT_HEAD, Ok(()));

    let refused = MarkSeenError::UnknownChange {
        change: stage.one.clone(),
    };
    assert_eq!(answer(&looked), Answer::MarkedSeen(Err(refused)));
    assert_eq!(about_marks(&looked), []);
}

#[test]
fn taking_the_seen_mark_back_leaves_the_other_marks_and_keeps_nothing_when_there_is_none() {
    let mut stage = Stage::new();
    stage.mark_seen(HEAD);
    let change = stage.one.clone();
    let taken_back = Output::Emit(ReviewEvent::ChangeMarkedUnseen {
        change: change.clone(),
        seen: range(HEAD),
    });

    let removed = stage.unmark_seen();
    let again = stage.unmark_seen();
    stage.ask(Request::MarkRead {
        change: change.clone(),
        head: commit(HEAD),
        moves: MarkMoves::Anywhere,
    });
    stage.mark_seen(HEAD);
    let read_stays = stage.unmark_seen();

    assert_eq!(
        answer(&removed),
        Answer::UnmarkedSeen(Ok(Some(range(HEAD))))
    );
    assert_eq!(
        about_marks(&removed),
        [
            Output::RemoveChangeMarks(change.clone()),
            taken_back.clone()
        ]
    );
    assert_eq!(answer(&again), Answer::UnmarkedSeen(Ok(None)));
    assert_eq!(about_marks(&again), []);
    let only_read = ChangeMarks::new(change, Some(commit(HEAD)), None);
    assert_eq!(
        about_marks(&read_stays),
        [Output::SaveChangeMarks(only_read), taken_back]
    );
}

#[test]
fn a_file_is_viewed_until_its_patch_changes_whatever_head_the_change_is_at() {
    let mut stage = Stage::new();

    let viewed = stage.mark_viewed(HEAD, GREETING);
    let again = stage.mark_viewed(HEAD, GREETING);
    stage.mark_viewed(HEAD, STAYS);
    stage.push(NEXT_HEAD);
    let changed_since = stage.mark_viewed(NEXT_HEAD, GREETING);
    let as_before = stage.mark_viewed(NEXT_HEAD, STAYS);

    let file_viewed = |path: &str| {
        Output::Emit(ReviewEvent::FileViewed {
            change: stage.one.clone(),
            path: path.to_owned(),
        })
    };
    let not_viewed = Answer::MarkedViewed(Ok(ViewState::NotViewed));
    let was_viewed = Answer::MarkedViewed(Ok(ViewState::Viewed));
    assert_eq!(answer(&viewed), not_viewed);
    assert_eq!(
        about_marks(&viewed),
        [
            Output::SaveChangeMarks(stage.viewed(&[(GREETING, HEAD)])),
            file_viewed(GREETING)
        ]
    );
    assert_eq!(answer(&again), was_viewed);
    assert_eq!(about_marks(&again), []);
    assert_eq!(answer(&changed_since), not_viewed);
    assert_eq!(
        about_marks(&changed_since),
        [
            Output::SaveChangeMarks(stage.viewed(&[(GREETING, NEXT_HEAD), (STAYS, "the same")])),
            file_viewed(GREETING)
        ]
    );
    assert_eq!(answer(&as_before), was_viewed);
    assert_eq!(about_marks(&as_before), []);
}

#[test]
fn taking_a_viewed_mark_back_says_whether_the_file_was_still_viewed() {
    let mut stage = Stage::new();
    stage.mark_viewed(HEAD, GREETING);
    stage.mark_viewed(HEAD, STAYS);
    stage.push(NEXT_HEAD);

    let changed_since = stage.unmark_viewed(GREETING);
    let as_before = stage.unmark_viewed(STAYS);
    let again = stage.unmark_viewed(STAYS);

    let taken_back = |path: &str| {
        Output::Emit(ReviewEvent::FileMarkedUnviewed {
            change: stage.one.clone(),
            path: path.to_owned(),
        })
    };
    let not_viewed = Answer::UnmarkedViewed(Ok(ViewState::NotViewed));
    assert_eq!(answer(&changed_since), not_viewed);
    assert_eq!(
        about_marks(&changed_since),
        [
            Output::SaveChangeMarks(stage.viewed(&[(STAYS, "the same")])),
            taken_back(GREETING)
        ]
    );
    assert_eq!(
        answer(&as_before),
        Answer::UnmarkedViewed(Ok(ViewState::Viewed))
    );
    assert_eq!(
        about_marks(&as_before),
        [
            Output::RemoveChangeMarks(stage.one.clone()),
            taken_back(STAYS)
        ]
    );
    assert_eq!(answer(&again), not_viewed);
    assert_eq!(about_marks(&again), []);
}

#[test]
fn a_file_is_viewed_only_as_the_change_has_it_now_and_the_answer_says_what_is_another() {
    let mut stage = Stage::new();
    let another_base = CommitRange {
        base: commit(NEXT_HEAD),
        head: commit(HEAD),
    };

    let not_in_it = stage.mark_viewed(HEAD, "README.md");
    let never_viewed = stage.unmark_viewed("README.md");
    let compared_with_another = stage.ask(Request::MarkViewed {
        change: stage.one.clone(),
        at: another_base,
        path: GREETING.to_owned(),
    });
    stage.push(NEXT_HEAD);
    let moved_on = stage.mark_viewed(HEAD, GREETING);
    stage.deliver(HEAD);
    let on_their_way = stage.mark_viewed(HEAD, GREETING);

    let no_such_file = || MarkViewedError::NoSuchFile {
        path: "README.md".to_owned(),
    };
    let refused = [
        (not_in_it, Answer::MarkedViewed(Err(no_such_file()))),
        (never_viewed, Answer::UnmarkedViewed(Err(no_such_file()))),
        (
            compared_with_another,
            Answer::MarkedViewed(Err(MarkViewedError::AnotherBase {
                base: commit(NEXT_HEAD),
                now: commit(MERGE_BASE),
            })),
        ),
        (
            moved_on,
            Answer::MarkedViewed(Err(MarkViewedError::AnotherHead {
                head: commit(HEAD),
                now: commit(NEXT_HEAD),
            })),
        ),
        (
            on_their_way,
            Answer::MarkedViewed(Err(MarkViewedError::NoFiles {
                change: stage.one.clone(),
            })),
        ),
    ];
    for (outputs, refused) in refused {
        assert_eq!(answer(&outputs), refused);
        assert_eq!(about_marks(&outputs), []);
    }
}

#[test]
fn a_viewed_mark_goes_while_the_files_of_a_new_head_are_on_their_way() {
    let mut stage = Stage::new();
    stage.mark_viewed(HEAD, GREETING);
    stage.deliver(NEXT_HEAD);

    let taken_back = stage.unmark_viewed(GREETING);

    assert_eq!(
        answer(&taken_back),
        Answer::UnmarkedViewed(Ok(ViewState::Viewed))
    );
}

#[test]
fn the_marks_that_were_kept_are_the_ones_of_the_next_run() {
    let mut stage = Stage::new();
    let kept = stage
        .viewed(&[(GREETING, HEAD)])
        .with_seen(Some(range(HEAD)));
    stage.handle(Input::ChangeMarksLoaded(LoadedChangeMarks {
        marks: vec![kept],
        not_read: Vec::new(),
    }));

    assert_eq!(
        answer(&stage.mark_viewed(HEAD, GREETING)),
        Answer::MarkedViewed(Ok(ViewState::Viewed))
    );
    assert_eq!(
        answer(&stage.unmark_seen()),
        Answer::UnmarkedSeen(Ok(Some(range(HEAD))))
    );
}

#[test]
fn marks_that_could_not_be_read_are_not_written_over() {
    let keeps = |outputs: &[Output]| {
        let mut kept = outputs.iter();
        kept.any(|it| {
            matches!(
                it,
                Output::SaveChangeMarks(_) | Output::RemoveChangeMarks(_)
            )
        })
    };
    let mark_read = |stage: &mut Stage| {
        stage.ask(Request::MarkRead {
            change: stage.one.clone(),
            head: commit(HEAD),
            moves: MarkMoves::Anywhere,
        })
    };

    let mut stage = Stage::new();
    let not_read = |change: ChangeId| {
        Input::ChangeMarksLoaded(LoadedChangeMarks {
            marks: Vec::new(),
            not_read: vec![change],
        })
    };
    stage.handle(not_read(stage.one.clone()));
    let read = mark_read(&mut stage);
    let (was, is) = (None, commit(HEAD));
    assert_eq!(
        answer(&read),
        Answer::MarkedRead(Ok(MarkedRead { was, is: Some(is) }))
    );
    assert!(!keeps(&read));
    assert!(!keeps(&stage.mark_seen(HEAD)));
    assert!(!keeps(&stage.unmark_seen()));

    let mut stage = Stage::new();
    let another = stage.scene.change(&stage.scene.widgets(), "feature/two");
    stage.handle(not_read(another));
    assert!(keeps(&mark_read(&mut stage)));

    // Nobody knows which there are when the store gave none.
    let mut stage = Stage::new();
    stage.handle(Input::ChangeMarksNotLoaded);
    assert!(!keeps(&mark_read(&mut stage)));
}

#[test]
fn a_change_that_review_does_not_know_has_no_marks() {
    let mut stage = Stage::new();
    let change = stage.scene.change(&stage.scene.gadgets(), "feature/one");
    let path = GREETING.to_owned();

    let refused = [
        (
            Request::MarkSeen {
                change: change.clone(),
                seen: range(HEAD),
            },
            Answer::MarkedSeen(Err(MarkSeenError::UnknownChange {
                change: change.clone(),
            })),
        ),
        (
            Request::UnmarkSeen {
                change: change.clone(),
            },
            Answer::UnmarkedSeen(Err(MarkError::UnknownChange {
                change: change.clone(),
            })),
        ),
        (
            Request::MarkViewed {
                change: change.clone(),
                at: range(HEAD),
                path: path.clone(),
            },
            Answer::MarkedViewed(Err(MarkViewedError::UnknownChange {
                change: change.clone(),
            })),
        ),
        (
            Request::UnmarkViewed {
                change: change.clone(),
                path,
            },
            Answer::UnmarkedViewed(Err(MarkViewedError::UnknownChange { change })),
        ),
    ];

    for (request, refused) in refused {
        let outputs = stage.ask(request);
        assert_eq!(answer(&outputs), refused);
        assert_eq!(about_marks(&outputs), []);
    }
}
