//! Scenarios about the commits and the files of a change: when review asks its clones for a head,
//! and what it says of the files while they are on their way, there, or not to be had.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use common::{HEAD, NEXT_HEAD, Scene};
use komrade_review::{
    Answer, BaseRead, BranchName, ChangeDiff, ChangeFiles, ChangeHead, ChangeId, ChangeUpdate,
    Commit, CommitId, CommitRange, FetchError, FileStatus, HeadToFetch, Input, Output,
    PullRequestSummary, Request, Review, ReviewConfig, Ticket,
};

/// The commit that every head is compared with.
const MERGE_BASE: &str = "0000000000000000000000000000000000000000";

/// A diff of two files: one that changed, and one that moved.
const PATCH: &str = "\
diff --git a/src/greeting.rs b/src/greeting.rs
index 1a2b3c4..5d6e7f8 100644
--- a/src/greeting.rs
+++ b/src/greeting.rs
@@ -1,3 +1,4 @@
 fn greeting() -> &'static str {
-    \"hello\"
+    // Said before noon.
+    \"good morning\"
 }
diff --git a/docs/old.md b/docs/new.md
similarity index 100%
rename from docs/old.md
rename to docs/new.md
";

fn commit(id: &str) -> CommitId {
    CommitId::new(id).unwrap()
}

/// The heads that review asked its clones for, among what it returned.
fn fetches(outputs: &[Output]) -> Vec<(ChangeId, HeadToFetch)> {
    outputs
        .iter()
        .filter_map(|output| match output {
            Output::Fetch { change, head, .. } => Some((change.clone(), head.clone())),
            _ => None,
        })
        .collect()
}

/// How review said the files of followed changes stand, among what it returned.
fn files_said(outputs: &[Output]) -> Vec<(ChangeId, ChangeFiles)> {
    outputs
        .iter()
        .filter_map(|output| match output {
            Output::PublishChange {
                change,
                update: ChangeUpdate::Files { files, .. },
                ..
            } => Some((change.clone(), files.clone())),
            _ => None,
        })
        .collect()
}

fn follow(change: &ChangeId, followers: u32) -> Input {
    Input::ChangeFollowersChanged {
        change: change.clone(),
        unread: ChangeHead::Pushed,
        followers,
    }
}

/// What the clones read of `head`: one commit, and [`PATCH`].
fn fetched(scene: &Scene, change: &ChangeId, head: &str) -> Input {
    Input::Fetched {
        change: change.clone(),
        which: ChangeHead::Pushed,
        against: BranchName::new("main").unwrap(),
        range: CommitRange {
            base: commit(MERGE_BASE),
            head: commit(head),
        },
        base: BaseRead::Done,
        diff: ChangeDiff {
            commits: vec![Commit {
                id: commit(head),
                title: "say good morning".to_owned(),
                author: "Ada".to_owned(),
                authored_at: scene.at(0),
            }],
            patch: PATCH.to_owned(),
        },
        counted: Vec::new(),
    }
}

/// The scene of every scenario: a checkout on `feature/one` and one on `feature/two` of widgets,
/// and what review holds once their branches were stated.
struct Stage {
    scene: Scene,
    review: Review,
    one: ChangeId,
    two: ChangeId,
}

impl Stage {
    fn new(config: ReviewConfig) -> Self {
        let scene = Scene::new();
        let widgets = scene.widgets();
        let mut review = Review::new(config);
        review.handle(
            scene.stated(
                0,
                vec![
                    scene.checkout(&widgets, "feature/one"),
                    scene.checkout(&widgets, "feature/two"),
                ],
            ),
            scene.at(0),
        );
        Self {
            one: scene.change(&widgets, "feature/one"),
            two: scene.change(&widgets, "feature/two"),
            scene,
            review,
        }
    }

    /// The pull request of `feature/one`, number 1, and of `feature/two`, number 2, both into `main`.
    fn pull_requests(&self) -> [PullRequestSummary; 2] {
        let widgets = self.scene.widgets();
        [
            self.scene.pull_request(&widgets, 1, "feature/one", "main"),
            self.scene.pull_request(&widgets, 2, "feature/two", "main"),
        ]
    }

    /// The forge delivers `pull_requests` at `minutes`.
    fn deliver(&mut self, minutes: i64, pull_requests: Vec<PullRequestSummary>) -> Vec<Output> {
        self.review.handle(
            Input::Delivered(self.scene.delivery(pull_requests)),
            self.scene.at(minutes),
        )
    }

    fn handle(&mut self, minutes: i64, input: Input) -> Vec<Output> {
        self.review.handle(input, self.scene.at(minutes))
    }

    fn files(&self, change: &ChangeId) -> ChangeFiles {
        self.review
            .content(change, ChangeHead::Pushed)
            .expect("a checkout has its branch")
            .files
            .clone()
    }
}

#[test]
fn nothing_is_fetched_for_a_change_that_nobody_follows() {
    let mut stage = Stage::new(Scene::config());

    let delivered = stage.deliver(1, stage.pull_requests().to_vec());

    assert_eq!(fetches(&delivered), []);
    assert_eq!(stage.files(&stage.one), ChangeFiles::NoPullRequest);
}

#[test]
fn a_followed_change_has_the_head_of_its_pull_request_fetched_and_says_that_it_is_on_its_way() {
    let mut stage = Stage::new(Scene::config());
    stage.deliver(1, stage.pull_requests().to_vec());
    let one = stage.one.clone();

    let followed = stage.handle(2, follow(&one, 1));

    let [first, _] = stage.pull_requests();
    assert_eq!(
        fetches(&followed),
        [(
            one.clone(),
            HeadToFetch {
                repository: stage.scene.widgets(),
                source: first.fetch.clone(),
                which: ChangeHead::Pushed,
                head: commit(HEAD),
                base: first.base.clone(),
            }
        )]
    );
    let on_its_way = ChangeFiles::Fetching { head: commit(HEAD) };
    assert_eq!(files_said(&followed), [(one.clone(), on_its_way.clone())]);
    assert_eq!(stage.files(&one), on_its_way);
    // A second follower, and a delivery that says the same, ask for nothing more.
    assert_eq!(fetches(&stage.handle(2, follow(&one, 2))), []);
    assert_eq!(
        fetches(&stage.deliver(3, stage.pull_requests().to_vec())),
        []
    );
}

#[test]
fn the_files_that_arrive_are_said_each_with_its_own_patch() {
    let mut stage = Stage::new(Scene::config());
    stage.deliver(1, stage.pull_requests().to_vec());
    let one = stage.one.clone();
    stage.handle(2, follow(&one, 1));

    let arrived = stage.handle(3, fetched(&stage.scene, &one, HEAD));

    let said = files_said(&arrived);
    let [(change, ChangeFiles::Ready(files))] = said.as_slice() else {
        panic!("the files of one change: {said:?}");
    };
    assert_eq!(*change, one);
    assert_eq!(
        files.range,
        CommitRange {
            base: commit(MERGE_BASE),
            head: commit(HEAD)
        }
    );
    assert_eq!(files.commits.len(), 1);
    let listed: Vec<_> = files
        .files
        .iter()
        .map(|file| (file.path.as_str(), &file.status, file.added, file.removed))
        .collect();
    assert_eq!(
        listed,
        [
            ("src/greeting.rs", &FileStatus::Modified, 2, 1),
            (
                "docs/new.md",
                &FileStatus::Renamed {
                    from: "docs/old.md".to_owned()
                },
                0,
                0
            ),
        ]
    );
    let patches: String = files.files.iter().map(|file| file.patch.as_str()).collect();
    assert_eq!(patches, PATCH);
    assert!(
        files.files[1]
            .patch
            .starts_with("diff --git a/docs/old.md b/docs/new.md\n")
    );
    assert_eq!(stage.files(&one), ChangeFiles::Ready(files.clone()));
}

#[test]
fn a_head_that_moves_while_it_is_followed_is_fetched_and_an_answer_about_the_old_one_is_left_out() {
    let mut stage = Stage::new(Scene::config());
    stage.deliver(1, stage.pull_requests().to_vec());
    let one = stage.one.clone();
    stage.handle(2, follow(&one, 1));

    let [mut pushed, second] = stage.pull_requests();
    pushed.head_commit = commit(NEXT_HEAD);
    let moved = stage.deliver(3, vec![pushed, second]);

    assert_eq!(
        fetches(&moved)
            .iter()
            .map(|(_, head)| head.head.clone())
            .collect::<Vec<_>>(),
        [commit(NEXT_HEAD)]
    );
    let on_its_way = ChangeFiles::Fetching {
        head: commit(NEXT_HEAD),
    };
    assert_eq!(files_said(&moved), [(one.clone(), on_its_way.clone())]);

    let too_late = stage.handle(4, fetched(&stage.scene, &one, HEAD));
    assert_eq!(files_said(&too_late), []);
    assert_eq!(stage.files(&one), on_its_way);

    let arrived = stage.handle(5, fetched(&stage.scene, &one, NEXT_HEAD));
    assert!(matches!(
        files_said(&arrived).as_slice(),
        [(_, ChangeFiles::Ready(files))] if files.range.head == commit(NEXT_HEAD)
    ));
}

#[test]
fn a_change_with_no_pull_request_says_so_until_one_comes_and_again_when_it_goes() {
    let mut stage = Stage::new(Scene::config());
    let one = stage.one.clone();

    let followed = stage.handle(1, follow(&one, 1));
    assert_eq!(fetches(&followed), []);
    assert_eq!(files_said(&followed), []);
    assert_eq!(stage.files(&one), ChangeFiles::NoPullRequest);

    let opened = stage.deliver(2, stage.pull_requests().to_vec());
    assert_eq!(fetches(&opened).len(), 1);
    stage.handle(3, fetched(&stage.scene, &one, HEAD));

    let merged = stage.deliver(4, Vec::new());
    assert_eq!(fetches(&merged), []);
    assert_eq!(
        files_said(&merged),
        [(one.clone(), ChangeFiles::NoPullRequest)]
    );
}

#[test]
fn a_head_that_cannot_be_fetched_says_why_and_is_asked_for_again_when_i_look_again_or_refresh() {
    let mut stage = Stage::new(Scene::config());
    stage.deliver(1, stage.pull_requests().to_vec());
    let one = stage.one.clone();
    stage.handle(2, follow(&one, 1));
    let failure = Input::FetchFailed {
        change: one.clone(),
        which: ChangeHead::Pushed,
        against: BranchName::new("main").unwrap(),
        head: commit(HEAD),
        error: FetchError::Unreachable,
    };

    let failed = stage.handle(3, failure.clone());

    let unreachable = ChangeFiles::Unavailable {
        head: commit(HEAD),
        error: FetchError::Unreachable,
    };
    assert_eq!(files_said(&failed), [(one.clone(), unreachable.clone())]);
    // A delivery that says the same head asks for nothing: nothing says that the forge can be reached now.
    assert_eq!(
        fetches(&stage.deliver(4, stage.pull_requests().to_vec())),
        []
    );

    let refresh = Input::Requested {
        id: Ticket::new(1),
        request: Request::Refresh { repository: None },
    };
    let refreshed = stage.handle(5, refresh);
    assert_eq!(fetches(&refreshed).len(), 1);
    assert!(refreshed.contains(&Output::Answer {
        id: Ticket::new(1),
        answer: Answer::Refreshed(Ok(())),
    }));
    assert_eq!(
        files_said(&refreshed),
        [(one.clone(), ChangeFiles::Fetching { head: commit(HEAD) })]
    );

    stage.handle(6, failure);
    stage.handle(7, follow(&one, 0));
    assert_eq!(stage.files(&one), unreachable);
    let looked_again = stage.handle(8, follow(&one, 1));
    assert_eq!(fetches(&looked_again).len(), 1);
}

#[test]
fn a_diff_that_is_no_patch_is_not_there() {
    let mut stage = Stage::new(Scene::config());
    stage.deliver(1, stage.pull_requests().to_vec());
    let one = stage.one.clone();
    stage.handle(2, follow(&one, 1));
    let Input::Fetched { change, range, .. } = fetched(&stage.scene, &one, HEAD) else {
        unreachable!();
    };

    let arrived = stage.handle(
        3,
        Input::Fetched {
            change,
            which: ChangeHead::Pushed,
            against: BranchName::new("main").unwrap(),
            range,
            base: BaseRead::Done,
            diff: ChangeDiff {
                commits: Vec::new(),
                patch: "@@ -1 +1 @@\n-a hunk of no file\n+at all\n".to_owned(),
            },
            counted: Vec::new(),
        },
    );

    assert_eq!(
        files_said(&arrived),
        [(
            one,
            ChangeFiles::Unavailable {
                head: commit(HEAD),
                error: FetchError::Failed
            }
        )]
    );
}

#[test]
fn what_was_read_stays_when_the_last_follower_leaves_for_as_many_changes_as_review_keeps() {
    let mut stage = Stage::new(Scene::config().keeping(1));
    stage.deliver(1, stage.pull_requests().to_vec());
    let (one, two) = (stage.one.clone(), stage.two.clone());
    stage.handle(2, follow(&one, 1));
    stage.handle(3, fetched(&stage.scene, &one, HEAD));

    stage.handle(4, follow(&one, 0));
    let back = stage.handle(5, follow(&one, 1));

    // It is there at once: nothing is asked, and its follower gets it with its snapshot.
    assert_eq!(fetches(&back), []);
    assert_eq!(files_said(&back), []);
    assert!(matches!(stage.files(&one), ChangeFiles::Ready(_)));

    // Two changes are let go, and review keeps one: the one that was looked at last.
    stage.handle(6, follow(&two, 1));
    stage.handle(7, fetched(&stage.scene, &two, HEAD));
    stage.handle(8, follow(&one, 0));
    stage.handle(9, follow(&two, 0));
    assert_eq!(fetches(&stage.handle(10, follow(&two, 1))), []);
    assert_eq!(fetches(&stage.handle(11, follow(&one, 1))).len(), 1);
}

#[test]
fn a_kept_head_that_moved_while_nobody_looked_is_fetched_when_someone_looks_again() {
    let mut stage = Stage::new(Scene::config());
    stage.deliver(1, stage.pull_requests().to_vec());
    let one = stage.one.clone();
    stage.handle(2, follow(&one, 1));
    stage.handle(3, fetched(&stage.scene, &one, HEAD));
    stage.handle(4, follow(&one, 0));
    let [mut pushed, second] = stage.pull_requests();
    pushed.head_commit = commit(NEXT_HEAD);

    assert_eq!(fetches(&stage.deliver(5, vec![pushed, second])), []);
    let back = stage.handle(6, follow(&one, 1));

    assert_eq!(fetches(&back).len(), 1);
    assert_eq!(
        files_said(&back),
        [(
            one,
            ChangeFiles::Fetching {
                head: commit(NEXT_HEAD)
            }
        )]
    );
}

#[test]
fn a_diff_that_is_too_large_to_show_says_so_and_is_read_again_only_at_another_head() {
    let mut stage = Stage::new(Scene::config().showing_diffs_up_to(PATCH.len() - 1));
    stage.deliver(1, stage.pull_requests().to_vec());
    let one = stage.one.clone();
    stage.handle(2, follow(&one, 1));

    let arrived = stage.handle(3, fetched(&stage.scene, &one, HEAD));

    let too_large = ChangeFiles::TooLarge { head: commit(HEAD) };
    assert_eq!(files_said(&arrived), [(one.clone(), too_large.clone())]);
    stage.handle(4, follow(&one, 0));
    assert_eq!(fetches(&stage.handle(5, follow(&one, 1))), []);
    let refresh = Input::Requested {
        id: Ticket::new(1),
        request: Request::Refresh { repository: None },
    };
    assert_eq!(fetches(&stage.handle(6, refresh)), []);
    assert_eq!(stage.files(&one), too_large);

    let mut moved = stage.pull_requests();
    moved[0].head_commit = commit(NEXT_HEAD);
    assert_eq!(fetches(&stage.deliver(7, moved.to_vec())).len(), 1);
}

#[test]
fn a_diff_that_grows_too_large_as_its_base_moves_is_no_longer_shown() {
    let mut stage = Stage::new(Scene::config().showing_diffs_up_to(PATCH.len()));
    stage.deliver(1, stage.pull_requests().to_vec());
    let one = stage.one.clone();
    stage.handle(2, follow(&one, 1));
    stage.handle(3, fetched(&stage.scene, &one, HEAD));
    let refresh = Input::Requested {
        id: Ticket::new(1),
        request: Request::Refresh { repository: None },
    };
    assert_eq!(fetches(&stage.handle(4, refresh)).len(), 1);

    let mut grew = fetched(&stage.scene, &one, HEAD);
    if let Input::Fetched { diff, .. } = &mut grew {
        diff.patch.push_str(PATCH);
    }
    stage.handle(5, grew);
    let head = commit(HEAD);
    assert_eq!(stage.files(&one), ChangeFiles::TooLarge { head });
}

#[test]
fn a_diff_as_large_as_the_limit_is_shown() {
    let mut stage = Stage::new(Scene::config().showing_diffs_up_to(PATCH.len()));
    stage.deliver(1, stage.pull_requests().to_vec());
    let one = stage.one.clone();
    stage.handle(2, follow(&one, 1));
    stage.handle(3, fetched(&stage.scene, &one, HEAD));
    assert!(matches!(stage.files(&one), ChangeFiles::Ready(_)));
}
