//! Scenarios about the head that a change is shown at: the one that it is followed with, or the only one it has.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use common::{HEAD, NEXT_HEAD, Scene};
use komrade_review::{
    Answer, BaseRead, BranchName, ChangeDiff, ChangeFiles, ChangeHead, ChangeId, ChangeUpdate,
    CommitId, CommitRange, FetchError, FetchFrom, HeadToFetch, Input, MarkViewedError, Output,
    Request, Review, StatedBranch, Ticket, Timestamp, ViewState,
};

const BASE: &str = "0000000000000000000000000000000000000000";
/// The commit that the branch of the pull request leaves on its forge, where it moved on.
const FORGE_BASE: &str = "9999999999999999999999999999999999999999";
/// Where the checkout has its branch.
const LOCAL_HEAD: &str = "3333333333333333333333333333333333333333";
const NEXT_LOCAL_HEAD: &str = "4444444444444444444444444444444444444444";

const PATCH: &str = "\
diff --git a/a.rs b/a.rs
--- a/a.rs
+++ b/a.rs
@@ -1 +1 @@
-old();
+new();
";

fn commit(id: &str) -> CommitId {
    CommitId::new(id).unwrap()
}

fn range(which: ChangeHead, head: &str) -> CommitRange {
    CommitRange {
        base: commit(match which {
            ChangeHead::Local => BASE,
            ChangeHead::Pushed => FORGE_BASE,
        }),
        head: commit(head),
    }
}

fn fetching(head: &str) -> ChangeFiles {
    ChangeFiles::Fetching { head: commit(head) }
}

/// The heads that review asked its clones for, each with where it is.
fn fetches(outputs: &[Output]) -> Vec<(ChangeHead, String, CommitId)> {
    let fetches = outputs.iter().filter_map(|output| match output {
        Output::Fetch { head, .. } => Some(head.clone()),
        _ => None,
    });
    fetches
        .map(
            |HeadToFetch {
                 which,
                 source,
                 head,
                 ..
             }| (which, source.address, head),
        )
        .collect()
}

/// From where review asked for each of them.
fn from(outputs: &[Output]) -> Vec<FetchFrom> {
    let asked = outputs.iter().filter_map(|output| match output {
        Output::Fetch { from, .. } => Some(*from),
        _ => None,
    });
    asked.collect()
}

/// The files that the followers with each head were told.
fn told(outputs: &[Output]) -> Vec<(ChangeHead, ChangeFiles)> {
    let told = outputs.iter().filter_map(|output| match output {
        Output::PublishChange {
            unread,
            update: ChangeUpdate::Files { files, .. },
            ..
        } => Some((*unread, files.clone())),
        _ => None,
    });
    told.collect()
}

fn local(head: &str) -> (ChangeHead, String, CommitId) {
    let clone = "/work/widgets/.git".to_owned();
    (ChangeHead::Local, clone, commit(head))
}

fn pushed(head: &str) -> (ChangeHead, String, CommitId) {
    let forge = "https://example.com/acme/widgets.git".to_owned();
    (ChangeHead::Pushed, forge, commit(head))
}

/// `feature/one` of widgets, which nobody follows yet.
struct Stage {
    scene: Scene,
    review: Review,
    one: ChangeId,
    minute: i64,
}

impl Stage {
    /// A checkout has it at [`LOCAL_HEAD`], compared with `main`, and no forge knows a pull request of it.
    fn on_this_machine() -> Self {
        let mut stage = Self::with_nothing();
        stage.checkout_at(LOCAL_HEAD);
        stage
    }

    /// The same, with a pull request at [`HEAD`].
    fn with_both_heads() -> Self {
        let mut stage = Self::on_this_machine();
        stage.delivered(Some(HEAD));
        stage
    }

    fn with_nothing() -> Self {
        let scene = Scene::new();
        Self {
            one: scene.change(&scene.widgets(), "feature/one"),
            review: Review::new(Scene::config()),
            scene,
            minute: 0,
        }
    }

    fn handle(&mut self, input: Input) -> Vec<Output> {
        self.minute += 1;
        self.review.handle(input, self.scene.at(self.minute))
    }

    fn checkout(&self, head: &str) -> StatedBranch {
        let widgets = self.scene.widgets();
        self.scene
            .checkout_at(&widgets, "feature/one", "main", head, 0)
    }

    fn stated(&mut self, branch: StatedBranch) -> Vec<Output> {
        let stated = self.scene.stated(self.minute, vec![branch]);
        self.handle(stated)
    }

    fn checkout_at(&mut self, head: &str) -> Vec<Output> {
        self.stated(self.checkout(head))
    }

    /// The forge has a pull request of it at `head`, or none.
    fn delivered(&mut self, head: Option<&str>) -> Vec<Output> {
        let widgets = self.scene.widgets();
        let pull_request = head.map(|head| {
            let mut it = self.scene.pull_request(&widgets, 1, "feature/one", "main");
            it.head_commit = commit(head);
            it
        });
        let delivery = self.scene.delivery(pull_request.into_iter().collect());
        self.handle(Input::Delivered(delivery))
    }

    fn followed(&mut self, unread: ChangeHead, followers: u32) -> Vec<Output> {
        self.handle(Input::ChangeFollowersChanged {
            change: self.one.clone(),
            unread,
            followers,
        })
    }

    fn fetched(&mut self, which: ChangeHead, head: &str) -> Vec<Output> {
        self.fetched_at(which, range(which, head))
    }

    fn fetched_at(&mut self, which: ChangeHead, range: CommitRange) -> Vec<Output> {
        self.answered(which, range, BaseRead::Done, PATCH)
    }

    /// The clones have the local head at `range`, and its base waits for another fetch into them.
    fn held_at(&mut self, range: CommitRange) -> Vec<Output> {
        self.answered(ChangeHead::Local, range, BaseRead::Waits, PATCH)
    }

    fn answered(
        &mut self,
        which: ChangeHead,
        range: CommitRange,
        base: BaseRead,
        patch: &str,
    ) -> Vec<Output> {
        self.handle(Input::Fetched {
            change: self.one.clone(),
            which,
            against: BranchName::new("main").unwrap(),
            range,
            base,
            diff: ChangeDiff {
                commits: Vec::new(),
                patch: patch.to_owned(),
            },
            counted: Vec::new(),
        })
    }

    /// The clones do not have the head that `which` is at.
    fn missed(&mut self, which: ChangeHead, head: &str, error: FetchError) -> Vec<Output> {
        self.handle(Input::FetchFailed {
            change: self.one.clone(),
            which,
            against: BranchName::new("main").unwrap(),
            head: commit(head),
            error,
        })
    }

    fn refresh(&mut self) -> Vec<Output> {
        self.handle(Input::Requested {
            id: Ticket::new(1),
            request: Request::Refresh { repository: None },
        })
    }

    /// The moment that the files are as of, for a follower with `unread`.
    fn as_of(&self, unread: ChangeHead) -> Option<Timestamp> {
        self.review.content(&self.one, unread)?.fetched_at
    }

    fn files(&self, unread: ChangeHead) -> ChangeFiles {
        let content = self.review.content(&self.one, unread);
        content.expect("the change is known").files
    }

    /// The commits whose files a follower with `unread` is shown.
    fn shown(&self, unread: ChangeHead) -> Option<CommitRange> {
        match self.files(unread) {
            ChangeFiles::Ready(files) => Some(files.range.clone()),
            _ => None,
        }
    }

    fn view(&mut self, at: CommitRange) -> Result<ViewState, MarkViewedError> {
        let request = Request::MarkViewed {
            change: self.one.clone(),
            at,
            path: "a.rs".to_owned(),
        };
        let outputs = self.handle(Input::Requested {
            id: Ticket::new(1),
            request,
        });
        let answer = outputs.into_iter().find_map(|output| match output {
            Output::Answer {
                answer: Answer::MarkedViewed(answer),
                ..
            } => Some(answer),
            _ => None,
        });
        answer.expect("an answer")
    }
}

#[test]
fn a_branch_with_no_pull_request_shows_the_commits_of_its_clone_whichever_head_it_is_followed_with()
{
    for unread in [ChangeHead::Pushed, ChangeHead::Local] {
        let mut stage = Stage::on_this_machine();

        let followed = stage.followed(unread, 1);
        let arrived = stage.fetched(ChangeHead::Local, LOCAL_HEAD);

        assert_eq!(fetches(&followed), [local(LOCAL_HEAD)]);
        assert_eq!(told(&followed), [(unread, fetching(LOCAL_HEAD))]);
        assert!(matches!(
            told(&arrived).as_slice(),
            [(_, ChangeFiles::Ready(_))]
        ));
        assert_eq!(
            stage.shown(unread),
            Some(range(ChangeHead::Local, LOCAL_HEAD))
        );
    }
}

#[test]
fn a_local_head_is_fetched_again_once_a_checkout_states_another_commit_and_only_while_it_is_followed()
 {
    let mut stage = Stage::on_this_machine();
    stage.followed(ChangeHead::Local, 1);
    stage.fetched(ChangeHead::Local, LOCAL_HEAD);

    let same = stage.checkout_at(LOCAL_HEAD);
    let moved = stage.checkout_at(NEXT_LOCAL_HEAD);
    let too_late = stage.fetched(ChangeHead::Local, LOCAL_HEAD);

    assert_eq!(fetches(&same), []);
    assert_eq!(fetches(&moved), [local(NEXT_LOCAL_HEAD)]);
    assert_eq!(told(&too_late), []);

    stage.fetched(ChangeHead::Local, NEXT_LOCAL_HEAD);
    stage.followed(ChangeHead::Local, 0);
    assert_eq!(fetches(&stage.checkout_at(LOCAL_HEAD)), []);
    let back = stage.followed(ChangeHead::Local, 1);
    assert_eq!(fetches(&back), [local(LOCAL_HEAD)]);
}

#[test]
fn a_branch_that_nobody_says_the_base_of_has_nothing_to_compare_with_until_somebody_does() {
    let mut stage = Stage::with_nothing();
    let mut without_a_base = stage.checkout(LOCAL_HEAD);
    without_a_base.base = None;
    stage.stated(without_a_base.clone());

    let followed = stage.followed(ChangeHead::Pushed, 1);

    let head = commit(LOCAL_HEAD);
    let nothing_to_compare = ChangeFiles::NoBase { head };
    assert_eq!(fetches(&followed), []);
    assert_eq!(stage.files(ChangeHead::Pushed), nothing_to_compare);

    let with_one = stage.checkout_at(LOCAL_HEAD);
    assert_eq!(fetches(&with_one), [local(LOCAL_HEAD)]);
    stage.fetched(ChangeHead::Local, LOCAL_HEAD);

    let without_again = stage.stated(without_a_base);
    assert_eq!(
        told(&without_again),
        [(ChangeHead::Pushed, nothing_to_compare)]
    );
}

#[test]
fn a_checkout_whose_commit_nobody_read_has_no_head_to_show() {
    let mut stage = Stage::with_nothing();
    let mut without_a_head = stage.checkout(LOCAL_HEAD);
    without_a_head.head = None;
    stage.stated(without_a_head);

    let followed = stage.followed(ChangeHead::Local, 1);

    assert_eq!(fetches(&followed), []);
    assert_eq!(stage.files(ChangeHead::Local), ChangeFiles::NoPullRequest);
}

#[test]
fn a_change_with_both_heads_shows_each_follower_the_one_it_follows_with() {
    let mut stage = Stage::with_both_heads();

    let one = stage.followed(ChangeHead::Pushed, 1);
    let other = stage.followed(ChangeHead::Local, 1);
    let at_the_forge = stage.fetched(ChangeHead::Pushed, HEAD);
    let here = stage.fetched(ChangeHead::Local, LOCAL_HEAD);

    assert_eq!(fetches(&one), [pushed(HEAD)]);
    assert_eq!(fetches(&other), [local(LOCAL_HEAD)]);
    let who = |outputs: &[Output]| -> Vec<ChangeHead> {
        told(outputs)
            .into_iter()
            .map(|(unread, _)| unread)
            .collect()
    };
    assert_eq!(who(&at_the_forge), [ChangeHead::Pushed]);
    assert_eq!(who(&here), [ChangeHead::Local]);
    assert_eq!(
        stage.shown(ChangeHead::Pushed),
        Some(range(ChangeHead::Pushed, HEAD))
    );
    assert_eq!(
        stage.shown(ChangeHead::Local),
        Some(range(ChangeHead::Local, LOCAL_HEAD))
    );
}

#[test]
fn both_heads_at_one_commit_are_each_compared_with_the_base_that_is_there() {
    let mut stage = Stage::on_this_machine();
    stage.delivered(Some(LOCAL_HEAD));
    stage.followed(ChangeHead::Pushed, 1);
    stage.followed(ChangeHead::Local, 1);

    stage.fetched(ChangeHead::Pushed, LOCAL_HEAD);

    assert_eq!(stage.files(ChangeHead::Local), fetching(LOCAL_HEAD));
    stage.fetched(ChangeHead::Local, LOCAL_HEAD);
    for which in [ChangeHead::Pushed, ChangeHead::Local] {
        assert_eq!(stage.shown(which), Some(range(which, LOCAL_HEAD)));
    }
}

#[test]
fn a_pull_request_that_comes_or_goes_changes_what_is_shown_to_who_counts_what_is_pushed_alone() {
    let mut stage = Stage::on_this_machine();
    stage.followed(ChangeHead::Pushed, 1);
    stage.followed(ChangeHead::Local, 1);
    stage.fetched(ChangeHead::Local, LOCAL_HEAD);

    let opened = stage.delivered(Some(HEAD));
    assert_eq!(fetches(&opened), [pushed(HEAD)]);
    assert_eq!(told(&opened), [(ChangeHead::Pushed, fetching(HEAD))]);
    stage.fetched(ChangeHead::Pushed, HEAD);

    let closed = stage.delivered(None);
    assert_eq!(fetches(&closed), []);
    assert!(matches!(
        told(&closed).as_slice(),
        [(ChangeHead::Pushed, ChangeFiles::Ready(files))]
            if files.range == range(ChangeHead::Local, LOCAL_HEAD)
    ));
}

#[test]
fn a_head_that_could_not_be_fetched_is_asked_for_again_when_someone_starts_to_follow_with_it() {
    let mut stage = Stage::with_both_heads();
    stage.followed(ChangeHead::Pushed, 1);
    stage.followed(ChangeHead::Local, 1);
    stage.handle(Input::FetchFailed {
        change: stage.one.clone(),
        which: ChangeHead::Local,
        against: BranchName::new("main").unwrap(),
        head: commit(LOCAL_HEAD),
        error: FetchError::RefNotFound,
    });
    assert!(matches!(
        stage.files(ChangeHead::Local),
        ChangeFiles::Unavailable { .. }
    ));
    stage.followed(ChangeHead::Local, 0);

    let again = stage.followed(ChangeHead::Local, 1);

    assert_eq!(fetches(&again), [local(LOCAL_HEAD)]);
}

#[test]
fn a_commit_that_was_amended_before_it_was_fetched_is_waited_for_until_the_checkout_states_the_next()
 {
    let missed = |stage: &mut Stage| {
        stage.handle(Input::FetchFailed {
            change: stage.one.clone(),
            which: ChangeHead::Local,
            against: BranchName::new("main").unwrap(),
            head: commit(LOCAL_HEAD),
            error: FetchError::HeadNotFound,
        })
    };
    let mut stage = Stage::on_this_machine();
    stage.followed(ChangeHead::Local, 1);

    assert_eq!(told(&missed(&mut stage)), []);
    assert_eq!(stage.files(ChangeHead::Local), fetching(LOCAL_HEAD));
    let next = stage.checkout_at(NEXT_LOCAL_HEAD);
    assert_eq!(fetches(&next), [local(NEXT_LOCAL_HEAD)]);

    // It is there again, and nobody saw it leave.
    let mut stage = Stage::on_this_machine();
    stage.followed(ChangeHead::Local, 1);
    missed(&mut stage);
    assert_eq!(fetches(&stage.refresh()), [local(LOCAL_HEAD)]);
    missed(&mut stage);
    stage.followed(ChangeHead::Local, 0);
    let again = stage.followed(ChangeHead::Local, 1);
    assert_eq!(fetches(&again), [local(LOCAL_HEAD)]);

    // Its files are there, and it is amended while a refresh fetches it once more.
    stage.fetched(ChangeHead::Local, LOCAL_HEAD);
    stage.refresh();
    missed(&mut stage);
    assert!(stage.shown(ChangeHead::Local).is_some());
    assert_eq!(fetches(&stage.refresh()), [local(LOCAL_HEAD)]);
}

#[test]
fn a_file_is_viewed_as_it_was_on_the_screen_at_either_head() {
    let mut stage = Stage::with_both_heads();
    stage.followed(ChangeHead::Pushed, 1);
    stage.followed(ChangeHead::Local, 1);
    stage.fetched(ChangeHead::Pushed, HEAD);
    stage.fetched(ChangeHead::Local, LOCAL_HEAD);

    let at_the_forge = stage.view(range(ChangeHead::Pushed, HEAD));
    let here = stage.view(range(ChangeHead::Local, LOCAL_HEAD));
    let at_neither = stage.view(range(ChangeHead::Pushed, NEXT_HEAD));

    assert_eq!(at_the_forge, Ok(ViewState::NotViewed));
    // Both have the same patch of it, so a file that I viewed at one head is viewed at the other.
    assert_eq!(here, Ok(ViewState::Viewed));
    assert_eq!(
        at_neither,
        Err(MarkViewedError::AnotherHead {
            head: commit(NEXT_HEAD),
            now: commit(LOCAL_HEAD),
        })
    );
}

#[test]
fn what_is_new_since_my_last_look_is_worked_out_for_each_head_that_is_shown() {
    let mut stage = Stage::with_both_heads();
    stage.followed(ChangeHead::Pushed, 1);
    stage.followed(ChangeHead::Local, 1);
    stage.fetched(ChangeHead::Pushed, HEAD);
    stage.fetched(ChangeHead::Local, LOCAL_HEAD);

    let seen = stage.handle(Input::Requested {
        id: Ticket::new(1),
        request: Request::MarkSeen {
            change: stage.one.clone(),
            seen: range(ChangeHead::Local, LOCAL_HEAD),
        },
    });

    let compared: Vec<CommitRange> = seen
        .iter()
        .filter_map(|output| match output {
            Output::Compare { files, .. } => Some(files.range.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(compared, [range(ChangeHead::Pushed, HEAD)]);
}

#[test]
fn a_branch_that_is_its_own_base_has_nothing_to_compare_with() {
    let mut stage = Stage::with_nothing();
    let mut on_itself = stage.checkout(LOCAL_HEAD);
    on_itself.base = Some(BranchName::new("feature/one").unwrap());
    stage.stated(on_itself);

    stage.followed(ChangeHead::Local, 1);

    assert!(matches!(
        stage.files(ChangeHead::Local),
        ChangeFiles::NoBase { .. }
    ));
}

#[test]
fn a_refresh_fetches_the_local_head_of_a_followed_change_again_and_says_the_new_moment_alone() {
    let mut stage = Stage::on_this_machine();
    assert_eq!(fetches(&stage.refresh()), []);
    stage.followed(ChangeHead::Local, 1);
    stage.fetched(ChangeHead::Local, LOCAL_HEAD);
    let first = stage.scene.at(stage.minute);
    assert_eq!(stage.as_of(ChangeHead::Local), Some(first));

    let refreshed = stage.refresh();
    let again = stage.fetched(ChangeHead::Local, LOCAL_HEAD);

    assert_eq!(fetches(&refreshed), [local(LOCAL_HEAD)]);
    // What is there stays on the screen meanwhile, and the files are not sent twice.
    assert_eq!(told(&refreshed), []);
    assert_eq!(told(&again), []);
    let second = stage.scene.at(stage.minute);
    let moments: Vec<Option<Timestamp>> = again
        .iter()
        .filter_map(|output| match output {
            Output::PublishChange {
                update: ChangeUpdate::FilesMarked { fetched_at, .. },
                ..
            } => Some(*fetched_at),
            _ => None,
        })
        .collect();
    assert_eq!(moments, [Some(second)]);
    assert_eq!(fetches(&stage.checkout_at(LOCAL_HEAD)), []);
}

#[test]
fn a_refresh_that_finds_another_base_shows_the_files_against_it_and_one_that_fails_leaves_them() {
    let mut stage = Stage::on_this_machine();
    stage.followed(ChangeHead::Local, 1);
    stage.fetched(ChangeHead::Local, LOCAL_HEAD);
    let on_another = range(ChangeHead::Pushed, LOCAL_HEAD);

    stage.refresh();
    let moved = stage.fetched_at(ChangeHead::Local, on_another.clone());
    assert_eq!(told(&moved).len(), 1);
    assert_eq!(stage.shown(ChangeHead::Local), Some(on_another.clone()));
    let fetched = stage.as_of(ChangeHead::Local);

    stage.refresh();
    let failed = stage.missed(ChangeHead::Local, LOCAL_HEAD, FetchError::Failed);
    assert_eq!(told(&failed), []);
    assert_eq!(stage.shown(ChangeHead::Local), Some(on_another));
    assert_eq!(stage.as_of(ChangeHead::Local), fetched);
}

#[test]
fn a_pushed_head_has_no_moment_and_a_refresh_fetches_it_again_too() {
    let mut stage = Stage::with_both_heads();
    stage.followed(ChangeHead::Pushed, 1);
    stage.fetched(ChangeHead::Pushed, HEAD);

    let refreshed = stage.refresh();
    let moved = stage.fetched_at(ChangeHead::Pushed, range(ChangeHead::Local, HEAD));

    assert_eq!(fetches(&refreshed), [pushed(HEAD)]);
    assert_eq!(told(&refreshed), []);
    assert_eq!(told(&moved).len(), 1);
    assert_eq!(stage.as_of(ChangeHead::Pushed), None);
}

#[test]
fn a_refresh_goes_to_where_the_head_is_and_does_not_ask_twice() {
    for which in [ChangeHead::Local, ChangeHead::Pushed] {
        let head = match which {
            ChangeHead::Local => LOCAL_HEAD,
            ChangeHead::Pushed => HEAD,
        };
        let mut stage = Stage::with_both_heads();
        assert_eq!(from(&stage.followed(which, 1)), [FetchFrom::Anywhere]);
        stage.fetched(which, head);

        assert_eq!(from(&stage.refresh()), [FetchFrom::WhereItIs]);
        assert_eq!(from(&stage.refresh()), []);
        stage.missed(which, head, FetchError::Unreachable);
        assert_eq!(from(&stage.refresh()), [FetchFrom::WhereItIs]);
        stage.fetched(which, head);
        assert_eq!(from(&stage.refresh()), [FetchFrom::WhereItIs]);
    }
}

#[test]
fn a_refresh_does_not_ask_again_for_a_head_that_is_still_on_its_way() {
    for which in [ChangeHead::Local, ChangeHead::Pushed] {
        let head = match which {
            ChangeHead::Local => local(LOCAL_HEAD),
            ChangeHead::Pushed => pushed(HEAD),
        };
        let mut stage = Stage::with_both_heads();
        assert_eq!(fetches(&stage.followed(which, 1)), [head]);

        assert_eq!(fetches(&stage.refresh()), []);
    }
}

#[test]
fn a_local_head_that_is_there_is_shown_while_its_base_waits_and_is_then_compared_with_that() {
    let mut stage = Stage::on_this_machine();
    stage.followed(ChangeHead::Local, 1);
    let old = range(ChangeHead::Local, LOCAL_HEAD);
    let new = range(ChangeHead::Pushed, LOCAL_HEAD);

    let there = stage.held_at(old.clone());
    assert_eq!(stage.shown(ChangeHead::Local), Some(old));
    assert_eq!(stage.as_of(ChangeHead::Local), None, "nobody read its base");
    assert_eq!(fetches(&there), [local(LOCAL_HEAD)]);
    assert_eq!(from(&there), [FetchFrom::WhereItIs]);
    // That one waits for the fetch that is in the way, and no refresh asks for another.
    assert_eq!(fetches(&stage.refresh()), []);
    assert_eq!(fetches(&stage.checkout_at(LOCAL_HEAD)), []);

    let read = stage.fetched_at(ChangeHead::Local, new.clone());
    assert_eq!(fetches(&read), []);
    assert_eq!(stage.shown(ChangeHead::Local), Some(new));
    let now = stage.scene.at(stage.minute);
    assert_eq!(stage.as_of(ChangeHead::Local), Some(now));
}

#[test]
fn a_base_that_cannot_be_read_in_the_end_leaves_the_files_there_until_a_refresh() {
    let mut stage = Stage::on_this_machine();
    stage.followed(ChangeHead::Local, 1);
    let old = range(ChangeHead::Local, LOCAL_HEAD);
    stage.held_at(old.clone());

    let failed = stage.missed(ChangeHead::Local, LOCAL_HEAD, FetchError::RefNotFound);

    assert_eq!((told(&failed), fetches(&failed)), (vec![], vec![]));
    assert_eq!(stage.shown(ChangeHead::Local), Some(old));
    assert_eq!(from(&stage.refresh()), [FetchFrom::WhereItIs]);
}

#[test]
fn what_the_clones_hold_with_an_old_base_takes_the_place_of_no_files_that_are_newer() {
    let mut stage = Stage::on_this_machine();
    stage.followed(ChangeHead::Local, 1);
    let new = range(ChangeHead::Pushed, LOCAL_HEAD);
    stage.fetched_at(ChangeHead::Local, new.clone());
    let fetched = stage.as_of(ChangeHead::Local);

    // As when the commits past the read mark are counted once more.
    let old = stage.held_at(range(ChangeHead::Local, LOCAL_HEAD));

    assert_eq!((told(&old), fetches(&old)), (vec![], vec![]));
    assert_eq!(stage.shown(ChangeHead::Local), Some(new));
    assert_eq!(stage.as_of(ChangeHead::Local), fetched);
}

#[test]
fn a_diff_against_an_old_base_that_does_not_read_is_waited_for_with_the_new_one() {
    let mut stage = Stage::on_this_machine();
    stage.followed(ChangeHead::Local, 1);
    let local = range(ChangeHead::Local, LOCAL_HEAD);

    let unreadable = stage.answered(ChangeHead::Local, local.clone(), BaseRead::Waits, "@@");

    assert_eq!(stage.files(ChangeHead::Local), fetching(LOCAL_HEAD));
    assert_eq!(from(&unreadable), [FetchFrom::WhereItIs]);
    stage.fetched(ChangeHead::Local, LOCAL_HEAD);
    assert_eq!(stage.shown(ChangeHead::Local), Some(local));
}

#[test]
fn a_diff_that_is_too_large_against_an_old_base_is_waited_for_with_the_new_one() {
    let mut stage = Stage::on_this_machine();
    stage.review = Review::new(Scene::config().showing_diffs_up_to(PATCH.len()));
    stage.checkout_at(LOCAL_HEAD);
    stage.followed(ChangeHead::Local, 1);
    let old = range(ChangeHead::Local, LOCAL_HEAD);
    let too_large = PATCH.repeat(2);

    // As after a rebase onto a newer main: the old base brings the commits of others along.
    let waits = stage.answered(ChangeHead::Local, old, BaseRead::Waits, &too_large);

    assert_eq!(stage.files(ChangeHead::Local), fetching(LOCAL_HEAD));
    assert_eq!(from(&waits), [FetchFrom::WhereItIs]);
    let new = range(ChangeHead::Pushed, LOCAL_HEAD);
    stage.fetched_at(ChangeHead::Local, new.clone());
    assert_eq!(stage.shown(ChangeHead::Local), Some(new));
}

#[test]
fn a_head_that_stays_is_fetched_again_once_it_is_compared_with_another_branch() {
    for which in [ChangeHead::Local, ChangeHead::Pushed] {
        let mut stage = match which {
            ChangeHead::Local => Stage::on_this_machine(),
            ChangeHead::Pushed => {
                let mut stage = Stage::with_nothing();
                stage.delivered(Some(HEAD));
                stage
            }
        };
        let head = match which {
            ChangeHead::Local => LOCAL_HEAD,
            ChangeHead::Pushed => HEAD,
        };
        stage.followed(which, 1);
        stage.fetched(which, head);

        let next = BranchName::new("next").unwrap();
        let compared = match which {
            ChangeHead::Local => {
                let mut checkout = stage.checkout(head);
                checkout.base = Some(next.clone());
                stage.stated(checkout)
            }
            ChangeHead::Pushed => {
                let widgets = stage.scene.widgets();
                let onto_next = stage.scene.pull_request(&widgets, 1, "feature/one", "next");
                let delivery = stage.scene.delivery(vec![onto_next]);
                stage.handle(Input::Delivered(delivery))
            }
        };
        let too_late = stage.fetched(which, head);

        assert_eq!(fetches(&compared).len(), 1);
        assert_eq!(told(&compared), [(which, fetching(head))]);
        // It was compared with the branch from before.
        assert_eq!(told(&too_late), []);
        stage.handle(Input::Fetched {
            change: stage.one.clone(),
            which,
            against: next,
            range: range(which, head),
            base: BaseRead::Done,
            diff: ChangeDiff {
                commits: Vec::new(),
                patch: PATCH.to_owned(),
            },
            counted: Vec::new(),
        });
        assert_eq!(stage.shown(which), Some(range(which, head)));
    }
}
