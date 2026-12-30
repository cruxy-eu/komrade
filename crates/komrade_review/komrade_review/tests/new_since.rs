//! Scenarios about what is new since my last look: when it is worked out, what the followers of a change are told of it,
//! and which files they are told I viewed.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use std::sync::Arc;

use common::{HEAD, NEXT_HEAD, Scene};
use komrade_review::{
    BaseRead, BranchName, ChangeDiff, ChangeFiles, ChangeHead, ChangeId, ChangeUpdate, CommitId,
    CommitRange, FileMarks, FileSince, FilesAtHead, Input, LineRange, NewLines, NewSince, Output,
    PullRequestSummary, Request, Review, SinceSeen, Ticket,
};

/// The commit that every head is compared with.
const MERGE_BASE: &str = "0000000000000000000000000000000000000000";

const THIRD_HEAD: &str = "3333333333333333333333333333333333333333";

/// A file that says which head it is at, and one that says the same at each.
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

fn diff(head: &str) -> ChangeDiff {
    let patch = |path: &str, blob: &str, text: &str| {
        format!(
            "diff --git a/{path} b/{path}\nnew file mode 100644\nindex 0000000..{blob}\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,2 @@\n+fn it() {{}}\n+// {text}\n"
        )
    };
    ChangeDiff {
        commits: Vec::new(),
        patch: patch(GREETING, &head[..7], head) + &patch(STAYS, "5d6e7f8", "the same"),
    }
}

/// What the followers of the change are told of its files and of how I stand with them, in order.
fn told(outputs: &[Output]) -> Vec<ChangeUpdate> {
    let told = outputs.iter().filter_map(|output| match output {
        Output::PublishChange {
            update: update @ (ChangeUpdate::Files { .. } | ChangeUpdate::FilesMarked { .. }),
            ..
        } => Some(update.clone()),
        _ => None,
    });
    told.collect()
}

/// How I stand with the files, of a change whose followers are told that alone.
fn marked(outputs: &[Output], at: &str) -> FileMarks {
    match <[ChangeUpdate; 1]>::try_from(told(outputs)).expect("one update") {
        [
            ChangeUpdate::FilesMarked {
                at: files_of,
                marks,
                fetched_at: None,
            },
        ] => {
            assert_eq!(files_of, range(at));
            marks
        }
        [update] => panic!("the files are said again: {update:?}"),
    }
}

/// The files that the followers are told, and how I stand with them, when they are told nothing else of them.
fn files_said(outputs: &[Output]) -> (ChangeFiles, FileMarks) {
    match <[ChangeUpdate; 1]>::try_from(told(outputs)).expect("one update") {
        [ChangeUpdate::Files { files, marks, .. }] => (files, marks),
        [update] => panic!("the files are new: {update:?}"),
    }
}

/// What review asks to have compared: the seen mark, and the files of now.
fn compares(outputs: &[Output]) -> Vec<(CommitRange, Arc<FilesAtHead>)> {
    let compares = outputs.iter().filter_map(|output| match output {
        Output::Compare { seen, files, .. } => Some((seen.clone(), Arc::clone(files))),
        _ => None,
    });
    compares.collect()
}

fn new_line(number: u32) -> FileSince {
    FileSince::New(NewLines {
        added: vec![LineRange {
            start: number,
            count: 1,
        }],
        removed: Vec::new(),
    })
}

fn compared(files: Vec<FileSince>) -> SinceSeen {
    SinceSeen::Compared(Arc::new(NewSince {
        files,
        left: Vec::new(),
    }))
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
        stage.handle(stage.scene.stated(0, vec![checkout]));
        stage.followed_by(1);
        stage.push(HEAD);
        stage
    }

    fn handle(&mut self, input: Input) -> Vec<Output> {
        self.review.handle(input, self.scene.at(0))
    }

    fn followed_by(&mut self, followers: u32) -> Vec<Output> {
        self.handle(Input::ChangeFollowersChanged {
            change: self.one.clone(),
            unread: ChangeHead::Pushed,
            followers,
        })
    }

    /// The branch is pushed to `head`, and the clones have its files. What follows from these.
    fn push(&mut self, head: &str) -> Vec<Output> {
        let pull_request = PullRequestSummary {
            head_commit: commit(head),
            ..self
                .scene
                .pull_request(&self.scene.widgets(), 1, "feature/one", "main")
        };
        let delivery = self.scene.delivery(vec![pull_request]);
        self.handle(Input::Delivered(delivery));
        self.handle(Input::Fetched {
            change: self.one.clone(),
            which: ChangeHead::Pushed,
            against: BranchName::new("main").unwrap(),
            range: range(head),
            base: BaseRead::Done,
            diff: diff(head),
            counted: Vec::new(),
        })
    }

    fn ask(&mut self, request: Request) -> Vec<Output> {
        self.asked += 1;
        let id = Ticket::new(self.asked);
        self.handle(Input::Requested { id, request })
    }

    fn mark_seen(&mut self, head: &str) -> Vec<Output> {
        let change = self.one.clone();
        let seen = range(head);
        self.ask(Request::MarkSeen { change, seen })
    }

    fn mark_viewed(&mut self, head: &str, path: &str) -> Vec<Output> {
        self.ask(Request::MarkViewed {
            change: self.one.clone(),
            at: range(head),
            path: path.to_owned(),
        })
    }

    /// The edge answers that this is new at `now` since `seen`.
    fn answered(&mut self, seen: &str, now: &str, since: Option<NewSince>) -> Vec<Output> {
        self.handle(Input::Compared {
            change: self.one.clone(),
            seen: range(seen),
            now: range(now),
            since,
        })
    }
}

#[test]
fn everything_is_new_until_i_have_seen_the_change_and_then_nothing_is_with_no_clone_asked() {
    let mut stage = Stage::new();

    let seen = stage.mark_seen(HEAD);
    let content = stage.review.content(&stage.one, ChangeHead::Pushed);
    let taken_back = stage.ask(Request::UnmarkSeen {
        change: stage.one.clone(),
    });

    let nothing_new = compared(vec![FileSince::Same, FileSince::Same]);
    assert_eq!(marked(&seen, HEAD).since, nothing_new);
    assert_eq!(content.expect("it is known").marks.since, nothing_new);
    assert_eq!(marked(&taken_back, HEAD).since, SinceSeen::NeverSeen);
    assert_eq!(compares(&seen), []);
}

#[test]
fn a_push_is_said_at_once_and_what_is_new_in_it_follows_without_its_patches() {
    let mut stage = Stage::new();
    stage.mark_seen(HEAD);

    let pushed = stage.push(NEXT_HEAD);
    let [(seen, files)] = compares(&pushed).try_into().expect("one to compare");
    let since = files.new_since(&diff(HEAD));
    let answered = stage.answered(HEAD, NEXT_HEAD, since);

    let (said, marks) = files_said(&pushed);
    assert_eq!(said, ChangeFiles::Ready(files));
    assert_eq!(marks.since, SinceSeen::Comparing);
    assert_eq!(seen, range(HEAD));
    assert_eq!(
        marked(&answered, NEXT_HEAD).since,
        compared(vec![new_line(2), FileSince::Same])
    );
    assert_eq!(compares(&answered), []);
}

#[test]
fn what_was_compared_with_another_mark_or_for_another_head_is_left_out() {
    let mut stage = Stage::new();
    let nothing_new = || {
        Some(NewSince {
            files: vec![FileSince::Same, FileSince::Same],
            left: Vec::new(),
        })
    };
    stage.mark_seen(HEAD);
    stage.push(NEXT_HEAD);

    let pushed_again = stage.push(THIRD_HEAD);
    let too_old = stage.answered(HEAD, NEXT_HEAD, nothing_new());
    assert_eq!(compares(&pushed_again).len(), 1);
    assert_eq!(told(&too_old), []);

    // I have seen all of it before the answer came.
    let seen = stage.mark_seen(THIRD_HEAD);
    assert_eq!(
        marked(&seen, THIRD_HEAD).since,
        compared(vec![FileSince::Same; 2])
    );
    let since_the_old_mark = stage.answered(HEAD, THIRD_HEAD, None);
    assert_eq!(told(&since_the_old_mark), []);
}

#[test]
fn everything_is_new_when_the_clone_lost_what_i_saw_until_somebody_looks_again() {
    let mut stage = Stage::new();
    stage.mark_seen(HEAD);
    stage.push(NEXT_HEAD);

    let lost = stage.answered(HEAD, NEXT_HEAD, None);
    let nothing_happens = stage.handle(Input::FollowersChanged { followers: 0 });
    stage.followed_by(0);
    let looked_again = stage.followed_by(1);

    assert_eq!(marked(&lost, NEXT_HEAD).since, SinceSeen::Lost);
    assert_eq!(compares(&nothing_happens), []);
    assert_eq!(compares(&looked_again).len(), 1);
    stage.answered(HEAD, NEXT_HEAD, None);
    let refreshed = stage.ask(Request::Refresh { repository: None });
    assert_eq!(compares(&refreshed).len(), 1);
}

#[test]
fn nothing_is_compared_for_a_change_that_nobody_looks_at() {
    let mut stage = Stage::new();
    stage.mark_seen(HEAD);
    stage.followed_by(0);

    let pushed = stage.push(NEXT_HEAD);
    assert_eq!(compares(&pushed), []);
}

#[test]
fn a_file_is_said_to_be_viewed_while_the_change_does_the_same_to_it() {
    let mut stage = Stage::new();

    let greeting = stage.mark_viewed(HEAD, GREETING);
    let both = stage.mark_viewed(HEAD, STAYS);
    let again = stage.mark_viewed(HEAD, STAYS);
    let pushed = stage.push(NEXT_HEAD);
    let taken_back = stage.ask(Request::UnmarkViewed {
        change: stage.one.clone(),
        path: STAYS.to_owned(),
    });

    let viewed = |marks: &FileMarks| marks.viewed.iter().cloned().collect::<Vec<_>>();
    assert_eq!(viewed(&marked(&greeting, HEAD)), [GREETING]);
    assert_eq!(viewed(&marked(&both, HEAD)), [GREETING, STAYS]);
    assert_eq!(told(&again), []);
    let (_, marks) = files_said(&pushed);
    assert_eq!(viewed(&marks), [STAYS]);
    assert_eq!(viewed(&marked(&taken_back, NEXT_HEAD)), [] as [&str; 0]);
}
