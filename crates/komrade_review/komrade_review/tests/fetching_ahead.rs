//! Scenarios about the heads that review has fetched before anyone opens their change: which, when, and in what order.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use common::Scene;
use komrade_kernel::Repository;
use komrade_review::{
    Answer, BranchName, ChangeHead, ChangeId, CommitId, CommitsSince, Delivery, FetchError,
    FetchFrom, ForgeHost, ForgeSwitch, HeadToFetch, Input, KeptReviewLog, LastVerdict,
    ListedReviewLog, ListedReviewLogs, MarkMoves, Output, PullRequestSummary, ReadState, Request,
    Review, ReviewConfig, ReviewEvent, ReviewLogSummary, SinceMark, SinceVerdict, StatedBranch,
    Ticket, Verdict,
};

/// The commit whose every digit is `digit`.
fn commit(digit: char) -> CommitId {
    CommitId::new(&digit.to_string().repeat(40)).unwrap()
}

/// A head that review asked for ahead: of which change, which head it is and its first digit, and the first digits of the
/// commits that its own are counted from.
type Ahead = (String, ChangeHead, char, String);

fn digit(commit: &CommitId) -> char {
    commit.as_str().chars().next().unwrap()
}

/// What review asked for ahead, among what it returned.
fn ahead(outputs: &[Output]) -> Vec<Ahead> {
    let asked = outputs.iter().filter_map(|output| match output {
        Output::FetchAhead {
            change,
            head,
            count_from,
        } => Some((
            change.branch.to_string(),
            head.which,
            digit(&head.head),
            count_from.iter().map(digit).collect(),
        )),
        _ => None,
    });
    asked.collect()
}

fn pushed(branch: &str, head: char) -> Ahead {
    (branch.to_owned(), ChangeHead::Pushed, head, String::new())
}

fn local(branch: &str, head: char) -> Ahead {
    (branch.to_owned(), ChangeHead::Local, head, String::new())
}

/// The pushed head of `branch`, counted from the commits with the digits `from`.
fn counted_from(from: &str, branch: &str, head: char) -> Ahead {
    let (branch, which, head, _) = pushed(branch, head);
    (branch, which, head, from.to_owned())
}

/// What the clones counted: `commits` past the commit of `mark`.
fn past(mark: char, commits: u32) -> SinceMark {
    SinceMark {
        mark: commit(mark),
        commits: CommitsSince::Counted(commits),
    }
}

/// Review of widgets, and what it returns at each input, a minute after the last.
struct Stage {
    scene: Scene,
    review: Review,
    widgets: Repository,
    minute: i64,
}

impl Stage {
    /// Someone follows review, which fetches `heads` ahead.
    fn followed(heads: usize) -> Self {
        let mut stage = Self::of(Scene::config().fetching_ahead(heads));
        stage.followers(1);
        stage
    }

    fn of(config: ReviewConfig) -> Self {
        let scene = Scene::new();
        Self {
            widgets: scene.widgets(),
            review: Review::new(config),
            scene,
            minute: 0,
        }
    }

    fn handle(&mut self, input: Input) -> Vec<Output> {
        self.minute += 1;
        self.review.handle(input, self.scene.at(self.minute))
    }

    fn followers(&mut self, followers: u32) -> Vec<Output> {
        self.handle(Input::FollowersChanged { followers })
    }

    fn change(&self, branch: &str) -> ChangeId {
        self.scene.change(&self.widgets, branch)
    }

    /// The pull request of `branch`, at the commit of `head`, which moved there at `minutes`.
    fn open(&self, branch: &str, head: char, minutes: i64) -> PullRequestSummary {
        let number = u64::from(u32::from(head));
        PullRequestSummary {
            head_commit: commit(head),
            updated_at: self.scene.at(minutes),
            ..self
                .scene
                .pull_request(&self.widgets, number, branch, "main")
        }
    }

    fn deliver(&mut self, open: Vec<PullRequestSummary>) -> Vec<Output> {
        self.handle(Input::Delivered(self.scene.delivery(open)))
    }

    /// A checkout that has `branch` at the commit of `head`, which was made at `minutes`.
    fn checkout(&self, branch: &str, head: char, minutes: i64) -> StatedBranch {
        let commit = commit(head);
        self.scene
            .checkout_at(&self.widgets, branch, "main", commit.as_str(), minutes)
    }

    /// The logs are read, and I approved `branch` at the commit of `head`.
    fn approved(&mut self, branch: &str, head: char) -> Vec<Output> {
        let last_verdict = LastVerdict {
            verdict: Verdict::Approve,
            head: commit(head),
            at: self.scene.at(self.minute),
        };
        let log = ListedReviewLog {
            log: KeptReviewLog {
                change: self.change(branch),
                gone_since: None,
            },
            says: Some(ReviewLogSummary {
                last_verdict: Some(last_verdict),
                ..ReviewLogSummary::default()
            }),
        };
        self.handle(Input::ReviewLogsListed(ListedReviewLogs {
            logs: vec![log],
            nameless: 0,
        }))
    }

    fn state(&mut self, checkouts: Vec<StatedBranch>) -> Vec<Output> {
        self.handle(self.scene.stated(self.minute, checkouts))
    }

    /// The clones have the head that they were asked for, and counted nothing.
    fn there(&mut self, branch: &str, head: char) -> Vec<Output> {
        self.handle(Input::FetchedAhead {
            change: self.change(branch),
            head: commit(head),
            counted: Vec::new(),
        })
    }

    fn not_there(&mut self, branch: &str, head: char) -> Vec<Output> {
        self.handle(Input::FetchAheadFailed {
            change: self.change(branch),
            head: commit(head),
        })
    }

    /// The wait for the head of `branch` that was not there is over.
    fn waited(&mut self, branch: &str, head: char) -> Vec<Output> {
        self.handle(Input::WaitedToFetchAhead {
            change: self.change(branch),
            head: commit(head),
        })
    }

    fn follow(&mut self, branch: &str, followers: u32) -> Vec<Output> {
        self.handle(Input::ChangeFollowersChanged {
            change: self.change(branch),
            unread: ChangeHead::Pushed,
            followers,
        })
    }

    /// I read `branch` up to the commit of `head`.
    fn read(&mut self, branch: &str, head: char) -> Vec<Output> {
        let request = Request::MarkRead {
            change: self.change(branch),
            head: commit(head),
            moves: MarkMoves::Anywhere,
        };
        let id = Ticket::new(self.minute.unsigned_abs());
        let outputs = self.handle(Input::Requested { id, request });
        assert!(
            outputs.iter().any(|output| matches!(
                output,
                Output::Answer {
                    answer: Answer::MarkedRead(Ok(_)),
                    ..
                }
            )),
            "{outputs:?}"
        );
        outputs
    }
}

#[test]
fn a_delivery_has_the_unread_heads_fetched_one_after_the_other_the_last_changed_first() {
    let mut stage = Stage::followed(2);
    let (old, new, newest) = (
        stage.open("old", '1', 1),
        stage.open("new", '2', 2),
        stage.open("newest", '3', 3),
    );

    let delivered = stage.deliver(vec![old, new, newest.clone()]);

    assert_eq!(ahead(&delivered), [pushed("newest", '3')]);
    let asked = delivered.iter().find_map(|output| match output {
        Output::FetchAhead { head, .. } => Some(head.clone()),
        _ => None,
    });
    assert_eq!(
        asked,
        Some(HeadToFetch {
            repository: stage.widgets.clone(),
            source: newest.fetch,
            which: ChangeHead::Pushed,
            head: commit('3'),
            base: newest.base,
        })
    );
    assert_eq!(ahead(&stage.there("newest", '3')), [pushed("new", '2')]);
    // Two is what the configuration says.
    assert_eq!(ahead(&stage.there("new", '2')), []);
}

#[test]
fn the_same_delivery_again_fetches_nothing_and_a_head_that_moved_is_fetched() {
    let mut stage = Stage::followed(2);
    let (one, two) = (stage.open("one", '1', 1), stage.open("two", '2', 2));
    stage.deliver(vec![one.clone(), two.clone()]);
    stage.there("two", '2');
    stage.there("one", '1');

    assert_eq!(ahead(&stage.deliver(vec![one, two.clone()])), []);
    let moved = stage.open("one", '3', 3);
    assert_eq!(
        ahead(&stage.deliver(vec![moved, two])),
        [pushed("one", '3')]
    );
}

#[test]
fn a_change_that_i_read_is_not_fetched_and_leaves_its_place_to_an_unread_one_at_the_next_delivery()
{
    let mut stage = Stage::followed(1);
    let open = vec![stage.open("one", '1', 1), stage.open("two", '2', 2)];
    stage.deliver(open.clone());
    stage.there("two", '2');

    assert_eq!(ahead(&stage.read("two", '2')), []);
    assert_eq!(ahead(&stage.deliver(open)), [pushed("one", '1')]);
}

#[test]
fn nothing_is_fetched_while_nobody_follows_review() {
    let mut stage = Stage::of(Scene::config());
    let open = vec![stage.open("one", '1', 1), stage.open("two", '2', 2)];
    let checkouts = vec![stage.checkout("three", '3', 1)];
    assert_eq!(ahead(&stage.deliver(open.clone())), []);
    assert_eq!(ahead(&stage.state(checkouts)), []);

    // A local head is here to fetch, and a pushed one waits for what its forge says now.
    assert_eq!(ahead(&stage.followers(1)), [local("three", '3')]);
    assert_eq!(ahead(&stage.there("three", '3')), []);
    assert_eq!(ahead(&stage.deliver(open)), [pushed("two", '2')]);

    stage.followers(0);
    assert_eq!(ahead(&stage.there("two", '2')), []);
    assert_eq!(ahead(&stage.followers(1)), []);
}

#[test]
fn a_local_head_is_fetched_when_it_is_stated_and_does_not_count_against_the_setting() {
    let mut stage = Stage::followed(1);
    let checkouts = vec![stage.checkout("one", '1', 1), stage.checkout("two", '2', 2)];

    let stated = stage.state(checkouts);

    assert_eq!(ahead(&stated), [local("two", '2')]);
    assert_eq!(ahead(&stage.there("two", '2')), [local("one", '1')]);
    assert_eq!(ahead(&stage.there("one", '1')), []);
    let open = vec![stage.open("three", '3', 1), stage.open("four", '4', 0)];
    assert_eq!(ahead(&stage.deliver(open)), [pushed("three", '3')]);
    assert_eq!(ahead(&stage.there("three", '3')), []);
    let committed = vec![stage.checkout("one", '5', 3), stage.checkout("two", '2', 2)];
    assert_eq!(ahead(&stage.state(committed)), [local("one", '5')]);
}

#[test]
fn a_branch_that_is_compared_with_nothing_is_not_fetched() {
    let mut stage = Stage::followed(1);
    let without_base = StatedBranch {
        base: None,
        ..stage.checkout("one", '1', 1)
    };

    assert_eq!(ahead(&stage.state(vec![without_base])), []);
}

#[test]
fn with_none_to_fetch_ahead_the_local_heads_are_and_the_pushed_ones_are_not() {
    let mut stage = Stage::followed(0);
    let checkouts = vec![stage.checkout("one", '1', 1)];

    assert_eq!(ahead(&stage.state(checkouts)), [local("one", '1')]);
    stage.there("one", '1');
    let open = vec![stage.open("two", '2', 2)];
    assert_eq!(ahead(&stage.deliver(open)), []);
}

#[test]
fn a_head_that_is_here_and_pushed_is_fetched_from_both_so_each_has_the_branch_it_is_compared_with()
{
    let mut stage = Stage::followed(1);
    stage.state(vec![stage.checkout("one", '1', 1)]);
    stage.there("one", '1');

    let open = vec![stage.open("one", '1', 1)];

    assert_eq!(ahead(&stage.deliver(open)), [pushed("one", '1')]);
    assert_eq!(ahead(&stage.there("one", '1')), []);
}

#[test]
fn a_head_past_my_read_mark_is_counted_from_it_and_the_inbox_hears_that_it_is_there() {
    let mut stage = Stage::followed(1);
    stage.deliver(vec![stage.open("one", '1', 1)]);
    stage.there("one", '1');
    stage.read("one", '1');
    let one = stage.change("one");

    let moved = stage.deliver(vec![stage.open("one", '2', 2)]);
    assert_eq!(ahead(&moved), [counted_from("1", "one", '2')]);
    let there = stage.handle(Input::FetchedAhead {
        change: one.clone(),
        head: commit('2'),
        counted: vec![past('1', 3)],
    });

    assert_eq!(
        there,
        [Output::Emit(ReviewEvent::HeadFetched {
            change: one.clone(),
            head: commit('2'),
        })]
    );
    let changes = stage.review.changes();
    assert_eq!(
        changes.read_state(&one, ChangeHead::Pushed),
        Some(ReadState::Unread { new: Some(3) })
    );
}

#[test]
fn a_head_is_counted_from_my_last_verdict_too_before_anyone_opens_its_change() {
    let mut stage = Stage::followed(1);
    stage.deliver(vec![stage.open("one", '2', 1)]);
    stage.there("one", '2');
    stage.read("one", '2');
    stage.approved("one", '1');
    let one = stage.change("one");

    let moved = stage.deliver(vec![stage.open("one", '3', 2)]);
    assert_eq!(ahead(&moved), [counted_from("12", "one", '3')]);
    stage.handle(Input::FetchedAhead {
        change: one.clone(),
        head: commit('3'),
        counted: vec![past('1', 4), past('2', 3)],
    });

    let changes = stage.review.changes();
    assert_eq!(
        changes.read_state(&one, ChangeHead::Pushed),
        Some(ReadState::Unread { new: Some(3) })
    );
    let verdict = changes.verdict(&one, ChangeHead::Pushed).unwrap();
    assert_eq!(verdict.since, SinceVerdict::Commits { new: Some(4) });
}

#[test]
fn a_head_that_is_there_is_counted_again_only_from_the_verdict_that_came_after() {
    let mut stage = Stage::followed(1);
    stage.deliver(vec![stage.open("one", '2', 1)]);
    stage.there("one", '2');
    stage.read("one", '2');
    stage.deliver(vec![stage.open("one", '3', 2)]);
    stage.handle(Input::FetchedAhead {
        change: stage.change("one"),
        head: commit('3'),
        counted: vec![past('2', 3)],
    });

    let decided = stage.approved("one", '1');

    assert_eq!(ahead(&decided), [counted_from("1", "one", '3')]);
}

#[test]
fn what_could_not_be_fetched_is_left_until_its_wait_is_over_also_at_a_delivery() {
    let mut stage = Stage::followed(2);
    stage.deliver(vec![stage.open("one", '1', 1)]);
    stage.there("one", '1');
    stage.read("one", '1');
    let open = vec![stage.open("one", '2', 3), stage.open("two", '3', 2)];
    let from_the_mark = counted_from("1", "one", '2');
    let asked = ahead(&stage.deliver(open.clone()));
    assert_eq!(asked, std::slice::from_ref(&from_the_mark));

    let not_there = stage.not_there("one", '2');
    let wait = |head| Output::WaitToFetchAhead {
        change: stage.change("one"),
        head: commit(head),
    };
    assert!(not_there.contains(&wait('2')), "{not_there:?}");
    assert_eq!(ahead(&not_there), [pushed("two", '3')]);
    assert_eq!(ahead(&stage.there("two", '3')), []);
    assert_eq!(ahead(&stage.followers(2)), []);
    assert_eq!(ahead(&stage.deliver(open)), []);

    assert_eq!(ahead(&stage.waited("one", '2')), [from_the_mark]);
}

#[test]
fn a_wait_for_a_head_that_nobody_needs_any_more_fetches_nothing() {
    let mut stage = Stage::followed(2);
    stage.deliver(vec![stage.open("one", '1', 1)]);
    stage.not_there("one", '1');

    // It moved meanwhile, and the new head is on its way.
    let moved = stage.deliver(vec![stage.open("one", '2', 2)]);
    assert_eq!(ahead(&moved), [pushed("one", '2')]);
    assert_eq!(ahead(&stage.waited("one", '1')), []);

    stage.not_there("one", '2');
    stage.read("one", '2');
    assert_eq!(ahead(&stage.waited("one", '2')), []);
}

#[test]
fn a_head_that_waits_to_be_fetched_ahead_is_fetched_at_once_when_i_open_its_change() {
    let mut stage = Stage::followed(2);
    stage.deliver(vec![stage.open("one", '1', 1)]);
    stage.not_there("one", '1');

    let opened = stage.follow("one", 1);

    let is_fetched = |output: &Output| matches!(output, Output::Fetch { .. });
    assert!(opened.iter().any(is_fetched), "{opened:?}");
}

#[test]
fn the_setting_counts_the_changes_of_every_forge_together() {
    let gitlab: ForgeHost = "gitlab.com".parse().expect("a host");
    let forges = [
        (Scene::host(), "GitHub".to_owned()),
        (gitlab.clone(), "GitLab".to_owned()),
    ];
    let mut stage = Stage::of(ReviewConfig::new(forges).fetching_ahead(2));
    stage.followers(1);
    let there: Repository = "gitlab.com/acme/tools".parse().expect("a repository");
    let of_gitlab = |branch: &str, head, minutes| PullRequestSummary {
        head_commit: commit(head),
        updated_at: stage.scene.at(minutes),
        ..stage
            .scene
            .pull_request(&there, u64::from(u32::from(head)), branch, "main")
    };
    let from_gitlab = vec![of_gitlab("three", '3', 3), of_gitlab("four", '4', 1)];
    let open = vec![stage.open("one", '1', 4), stage.open("two", '2', 2)];
    let mut fetched = ahead(&stage.deliver(open));

    fetched.extend(ahead(&stage.handle(Input::Delivered(Delivery {
        host: gitlab,
        pull_requests: from_gitlab,
    }))));
    fetched.extend(ahead(&stage.there("one", '1')));
    fetched.extend(ahead(&stage.there("two", '2')));

    // `two` was among the last two of its own forge, and is not among those of both.
    assert_eq!(fetched, [pushed("one", '1'), pushed("three", '3')]);
}

#[test]
fn a_change_that_i_opened_in_vain_and_closed_is_fetched_ahead_with_its_count() {
    let mut stage = Stage::followed(1);
    stage.deliver(vec![stage.open("one", '1', 1)]);
    stage.there("one", '1');
    stage.read("one", '1');
    stage.follow("one", 1);
    let open = vec![stage.open("one", '2', 2)];
    assert_eq!(ahead(&stage.deliver(open)), []);
    stage.handle(Input::FetchFailed {
        change: stage.change("one"),
        which: ChangeHead::Pushed,
        against: BranchName::new("main").unwrap(),
        head: commit('2'),
        error: FetchError::Unreachable,
    });

    // It is due since that delivery.
    let closed = stage.follow("one", 0);

    let from_the_mark = counted_from("1", "one", '2');
    assert_eq!(ahead(&closed), [from_the_mark]);
}

#[test]
fn a_change_that_i_open_is_fetched_for_me_and_not_ahead() {
    let mut stage = Stage::followed(2);
    let open = vec![stage.open("one", '1', 1), stage.open("two", '2', 2)];
    stage.deliver(open);

    // The head of `two` is on its way ahead, and I open `one`.
    let opened = stage.follow("one", 1);

    let fetched = opened.iter().find_map(|output| match output {
        Output::Fetch {
            change, head, from, ..
        } => Some((change.branch.to_string(), digit(&head.head), *from)),
        _ => None,
    });
    assert_eq!(fetched, Some(("one".to_owned(), '1', FetchFrom::Anywhere)));
    assert_eq!(ahead(&stage.there("two", '2')), []);
}

#[test]
fn a_forge_that_is_switched_off_is_not_fetched_from_and_my_own_clone_is() {
    let mut stage = Stage::followed(2);
    let open = vec![stage.open("one", '1', 1), stage.open("two", '2', 2)];
    stage.deliver(open.clone());
    let switched = |switch| Input::ForgeSwitched {
        host: Scene::host(),
        switch,
    };

    stage.handle(switched(ForgeSwitch::Off));

    assert_eq!(ahead(&stage.there("two", '2')), []);
    // A round that was asked for before can still end.
    assert_eq!(ahead(&stage.deliver(open.clone())), []);
    let checkouts = vec![stage.checkout("three", '3', 1)];
    assert_eq!(ahead(&stage.state(checkouts)), [local("three", '3')]);
    stage.there("three", '3');
    // It is asked at once when it is on again, and its answer says what is due.
    assert_eq!(ahead(&stage.handle(switched(ForgeSwitch::On))), []);
    assert_eq!(ahead(&stage.deliver(open)), [pushed("one", '1')]);
}

#[test]
fn the_changes_of_a_forge_that_is_switched_off_take_the_place_of_no_other() {
    let gitlab: ForgeHost = "gitlab.com".parse().expect("a host");
    let forges = [
        (Scene::host(), "GitHub".to_owned()),
        (gitlab.clone(), "GitLab".to_owned()),
    ];
    let mut stage = Stage::of(ReviewConfig::new(forges).fetching_ahead(1));
    let there: Repository = "gitlab.com/acme/tools".parse().expect("a repository");
    let changed_last = PullRequestSummary {
        updated_at: stage.scene.at(9),
        ..stage.scene.pull_request(&there, 3, "three", "main")
    };
    stage.handle(Input::Delivered(Delivery {
        host: gitlab.clone(),
        pull_requests: vec![changed_last],
    }));
    stage.handle(Input::ForgeSwitched {
        host: gitlab,
        switch: ForgeSwitch::Off,
    });
    stage.followers(1);

    let open = vec![stage.open("one", '1', 1)];

    assert_eq!(ahead(&stage.deliver(open)), [pushed("one", '1')]);
}

#[test]
fn the_clones_of_two_repositories_fetch_at_the_same_time() {
    let mut stage = Stage::followed(10);
    let gadgets = stage.scene.gadgets();
    let of_gadgets = PullRequestSummary {
        head_commit: commit('4'),
        ..stage.scene.pull_request(&gadgets, 4, "four", "main")
    };
    let open = vec![
        stage.open("one", '1', 1),
        stage.open("two", '2', 2),
        of_gadgets,
    ];

    let delivered = stage.deliver(open);

    assert_eq!(ahead(&delivered), [pushed("two", '2'), pushed("four", '4')]);
}
