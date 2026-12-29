//! Scenarios about pull requests that were merged: which branches review looks for merges of, what it says when it
//! learns of one, and for how long it knows.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use common::{DEFAULT_BRANCH, HEAD, NEXT_HEAD, Scene};
use komrade_review::{
    Answer, BranchName, ChangeId, CheckedBranch, CheckedPullRequest, CommitId, FeedError, Input,
    KnownPullRequests, KnownSince, MergedAt, MergedBranch, MergedDetails, MergedPullRequest,
    MergesFound, Output, PullRequestNumber, Request, RequestId, Review, ReviewConfig, ReviewEvent,
    StatedBranch, Unmerged, UnmergedState,
};

const BRANCH: &str = "feature/one";
const NUMBER: u64 = 1;

/// When the pull request was merged, in minutes after the scenario started.
const MERGED: i64 = 3;

const DAY: i64 = 24 * 60;

fn one(scene: &Scene) -> ChangeId {
    scene.change(&scene.widgets(), BRANCH)
}

/// A checkout that has [`BRANCH`] at `commit`.
fn at_commit(scene: &Scene, commit: &str) -> StatedBranch {
    scene.checkout_at(&scene.widgets(), BRANCH, DEFAULT_BRANCH, commit, 0)
}

/// Pull request `number`, merged with its head at `head`.
fn merged(scene: &Scene, number: u64, head: &str) -> MergedPullRequest {
    MergedPullRequest {
        number: PullRequestNumber::new(number).unwrap(),
        head: CommitId::new(head).unwrap(),
        at: scene.at(MERGED),
        details: Some(MergedDetails {
            title: "add login".into(),
            base: BranchName::new("main").unwrap(),
            url: "https://github.com/acme/widgets/pull/5".into(),
        }),
    }
}

/// Pull request `number`, which was not merged.
fn unmerged(number: u64, state: UnmergedState) -> Unmerged {
    Unmerged {
        number: PullRequestNumber::new(number).unwrap(),
        state,
        title: "try another login".into(),
        base: BranchName::new("main").unwrap(),
        url: format!("https://github.com/acme/widgets/pull/{number}"),
    }
}

/// The forge says that these pull requests were merged from [`BRANCH`].
fn found(scene: &Scene, pull_requests: Vec<MergedPullRequest>) -> Input {
    Input::MergesFound(MergesFound {
        host: Scene::host(),
        branches: vec![MergedBranch {
            change: one(scene),
            pull_requests,
            unmerged: None,
        }],
    })
}

/// The sets of branches that review handed the feed, in their order.
fn looked_for(outputs: &[Output]) -> Vec<Vec<ChangeId>> {
    outputs
        .iter()
        .filter_map(|output| match output {
            Output::LookForMerges { host, branches } => {
                assert_eq!(*host, Scene::host());
                Some(branches.clone())
            }
            _ => None,
        })
        .collect()
}

/// The pull requests that review said were merged, by number.
fn said(outputs: &[Output]) -> Vec<u64> {
    outputs
        .iter()
        .filter_map(|output| match output {
            Output::Emit(ReviewEvent::PullRequestMerged { pull_request, .. }) => {
                Some(pull_request.get())
            }
            _ => None,
        })
        .collect()
}

/// The same, each with since when it is known.
fn said_with_since(outputs: &[Output]) -> Vec<(u64, KnownSince)> {
    outputs
        .iter()
        .filter_map(|output| match output {
            Output::Emit(ReviewEvent::PullRequestMerged {
                pull_request,
                known,
                ..
            }) => Some((pull_request.get(), *known)),
            _ => None,
        })
        .collect()
}

/// Pull request `number`, merged `minutes` after the scenario started.
fn merged_at_minute(scene: &Scene, number: u64, minutes: i64) -> MergedPullRequest {
    MergedPullRequest {
        at: scene.at(minutes),
        ..merged(scene, number, HEAD)
    }
}

/// The root that review said to save last.
fn kept(outputs: &[Output]) -> Option<KnownPullRequests> {
    outputs.iter().rev().find_map(|output| match output {
        Output::SaveKnownPullRequests(known) => Some(known.clone()),
        _ => None,
    })
}

/// A run with a checkout of [`BRANCH`] at [`HEAD`].
fn run(scene: &Scene) -> Review {
    let mut review = Review::new(Scene::config());
    review.handle(scene.stated(0, vec![at_commit(scene, HEAD)]), scene.at(0));
    review
}

#[test]
fn a_merge_is_said_once_with_the_head_it_was_merged_at_and_the_next_run_knows_it() {
    let scene = Scene::new();
    let mut review = Review::new(Scene::config());

    let stated = review.handle(scene.stated(0, vec![at_commit(&scene, HEAD)]), scene.at(0));
    let open = scene.pull_request(&scene.widgets(), NUMBER, BRANCH, DEFAULT_BRANCH);
    review.handle(Input::Delivered(scene.delivery(vec![open])), scene.at(1));
    review.handle(Input::Delivered(scene.delivery(Vec::new())), scene.at(4));
    assert_eq!(review.changes().merged(&one(&scene)), None);
    let answer = found(&scene, vec![merged(&scene, NUMBER, HEAD)]);
    let learned = review.handle(answer.clone(), scene.at(4));
    let again = review.handle(answer, scene.at(5));

    assert_eq!(looked_for(&stated), [vec![one(&scene)]]);
    let event = Output::Emit(ReviewEvent::PullRequestMerged {
        change: one(&scene),
        pull_request: PullRequestNumber::new(NUMBER).unwrap(),
        head: CommitId::new(HEAD).unwrap(),
        at: scene.at(MERGED),
        known: KnownSince::ThisRun,
    });
    assert!(learned.contains(&event), "{learned:?}");
    assert_eq!(looked_for(&learned), [Vec::new()], "it is known now");
    assert_eq!(again, []);

    let mut next_run = run(&scene);
    let known = vec![kept(&learned).expect("a merge is saved")];
    let loaded = next_run.handle(Input::KnownPullRequestsLoaded { known }, scene.at(DAY));

    assert_eq!(said(&loaded), [0; 0]);
    let of_the_branch = next_run.changes().merged(&one(&scene)).cloned();
    assert_eq!(
        of_the_branch
            .as_ref()
            .and_then(|of| of.at(&CommitId::new(HEAD).unwrap())),
        Some(&merged(&scene, NUMBER, HEAD))
    );
    assert!(next_run.changes().merges().eq(of_the_branch.as_ref()));
}

#[test]
fn on_a_first_start_a_merge_of_before_is_no_news_and_one_that_comes_after_is() {
    let scene = Scene::new();
    let mut review = run(&scene);

    let of_before = merged_at_minute(&scene, 1, -DAY);
    let first = review.handle(found(&scene, vec![of_before.clone()]), scene.at(1));
    // Nobody ever saw it open: it came and was merged between two questions.
    let later = merged_at_minute(&scene, 2, 5);
    let second = review.handle(found(&scene, vec![later, of_before]), scene.at(6));

    assert_eq!(said_with_since(&first), [(1, KnownSince::BeforeTheStart)]);
    assert_eq!(said_with_since(&second), [(2, KnownSince::ThisRun)]);
}

#[test]
fn a_merge_that_this_run_saw_open_is_news_also_when_the_clock_here_is_ahead() {
    let scene = Scene::new();
    let mut review = run(&scene);
    let open = scene.pull_request(&scene.widgets(), NUMBER, BRANCH, DEFAULT_BRANCH);
    review.handle(Input::Delivered(scene.delivery(vec![open])), scene.at(1));
    let nothing_open = Input::Delivered(scene.delivery(Vec::new()));
    review.handle(nothing_open, scene.at(3));

    // By the clock of the forge that is before the start, for both.
    let merges = vec![
        merged_at_minute(&scene, NUMBER, -3),
        merged_at_minute(&scene, 2, -3),
    ];
    let mut said = said_with_since(&review.handle(found(&scene, merges), scene.at(4)));

    said.sort_by_key(|(number, _)| *number != NUMBER);
    let expected = [
        (NUMBER, KnownSince::ThisRun),
        (2, KnownSince::BeforeTheStart),
    ];
    assert_eq!(said, expected);
}

#[test]
fn a_branch_that_is_known_late_brings_the_merges_since_the_start_and_none_of_before() {
    let scene = Scene::new();
    let mut review = Review::new(Scene::config());
    review.handle(scene.stated(0, Vec::new()), scene.at(0));
    // Nobody looked at the night's work until then, or its project was added.
    let added = 100;
    let stated = scene.stated(added, vec![at_commit(&scene, HEAD)]);
    review.handle(stated, scene.at(added));

    let merges = vec![
        merged_at_minute(&scene, 1, -DAY),
        merged_at_minute(&scene, 2, added - 1),
        merged_at_minute(&scene, 3, added + 1),
    ];
    let mut said = said_with_since(&review.handle(found(&scene, merges), scene.at(added + 2)));

    said.sort_by_key(|(number, _)| *number);
    let expected = [
        (1, KnownSince::BeforeTheStart),
        (2, KnownSince::ThisRun),
        (3, KnownSince::ThisRun),
    ];
    assert_eq!(said, expected);
}

#[test]
fn a_branch_that_comes_back_after_its_merges_were_let_go_says_them_as_of_before() {
    let scene = Scene::new();
    let mut review = run(&scene);
    // One was seen open in this run, and nobody saw the other one.
    let open = scene.pull_request(&scene.widgets(), NUMBER, BRANCH, DEFAULT_BRANCH);
    review.handle(Input::Delivered(scene.delivery(vec![open])), scene.at(1));
    let nothing_open = Input::Delivered(scene.delivery(Vec::new()));
    review.handle(nothing_open, scene.at(MERGED));
    let merges = vec![
        merged(&scene, NUMBER, HEAD),
        merged_at_minute(&scene, 2, MERGED),
    ];
    let answer = found(&scene, merges);
    let first = review.handle(answer.clone(), scene.at(4));
    review.handle(scene.stated(5, Vec::new()), scene.at(5));
    let let_go = 5 + ReviewConfig::KEEP_MERGES_DAYS * DAY;
    review.handle(scene.stated(let_go, Vec::new()), scene.at(let_go));

    let back = let_go + 1;
    let stated = scene.stated(back, vec![at_commit(&scene, HEAD)]);
    review.handle(stated, scene.at(back));
    let again = review.handle(answer, scene.at(back + 1));

    let since = |outputs: &[Output], known| {
        let mut said = said_with_since(outputs);
        said.sort_by_key(|(number, _)| *number);
        assert_eq!(said, [(NUMBER, known), (2, known)]);
    };
    since(&first, KnownSince::ThisRun);
    since(&again, KnownSince::BeforeTheStart);
}

#[test]
fn a_merge_whose_pull_request_was_kept_open_is_news_once_also_when_its_branch_comes_back() {
    let scene = Scene::new();
    let mut before = run(&scene);
    let open = scene.pull_request(&scene.widgets(), NUMBER, BRANCH, DEFAULT_BRANCH);
    let delivered = before.handle(Input::Delivered(scene.delivery(vec![open])), scene.at(1));
    let known = vec![kept(&delivered).expect("a delivery is saved")];
    let mut review = Review::new(Scene::config());
    review.handle(Input::KnownPullRequestsLoaded { known }, scene.at(DAY));
    let stated = scene.stated(DAY, vec![at_commit(&scene, HEAD)]);
    review.handle(stated, scene.at(DAY));
    let nothing_open = Input::Delivered(scene.delivery(Vec::new()));
    review.handle(nothing_open, scene.at(DAY + 1));
    let answer = found(&scene, vec![merged(&scene, NUMBER, HEAD)]);
    let first = review.handle(answer.clone(), scene.at(DAY + 2));

    let gone = DAY + 3;
    review.handle(scene.stated(gone, Vec::new()), scene.at(gone));
    let let_go = gone + ReviewConfig::KEEP_MERGES_DAYS * DAY;
    review.handle(scene.stated(let_go, Vec::new()), scene.at(let_go));
    let back = let_go + 1;
    let stated = scene.stated(back, vec![at_commit(&scene, HEAD)]);
    review.handle(stated, scene.at(back));
    let again = review.handle(answer, scene.at(back + 1));

    assert_eq!(said_with_since(&first), [(NUMBER, KnownSince::ThisRun)]);
    let of_before = (NUMBER, KnownSince::BeforeTheStart);
    assert_eq!(said_with_since(&again), [of_before]);
}

#[test]
fn a_merge_while_no_daemon_ran_is_news_when_its_pull_request_was_kept() {
    let scene = Scene::new();
    let mut before = run(&scene);
    let open = scene.pull_request(&scene.widgets(), NUMBER, BRANCH, DEFAULT_BRANCH);
    let delivered = before.handle(Input::Delivered(scene.delivery(vec![open])), scene.at(1));
    let known = vec![kept(&delivered).expect("a delivery is saved")];

    let mut review = Review::new(Scene::config());
    review.handle(Input::KnownPullRequestsLoaded { known }, scene.at(DAY));
    let stated = scene.stated(DAY, vec![at_commit(&scene, HEAD)]);
    review.handle(stated, scene.at(DAY));
    let nothing_open = Input::Delivered(scene.delivery(Vec::new()));
    review.handle(nothing_open, scene.at(DAY + 1));
    let merges = vec![
        merged_at_minute(&scene, NUMBER, MERGED),
        merged_at_minute(&scene, 2, MERGED),
    ];
    let mut said = said_with_since(&review.handle(found(&scene, merges), scene.at(DAY + 2)));

    said.sort_by_key(|(number, _)| *number);
    let expected = [
        (NUMBER, KnownSince::ThisRun),
        (2, KnownSince::BeforeTheStart),
    ];
    assert_eq!(said, expected, "nobody knew of the second one");
}

/// A run with a checkout of [`BRANCH`] at [`HEAD`], over what an earlier one kept of `merged`, and what it says first.
fn next_run(scene: &Scene, merged: MergedPullRequest) -> (Review, Vec<Output>) {
    let mut before = run(scene);
    let kept = kept(&before.handle(found(scene, vec![merged]), scene.at(4)));
    let mut review = Review::new(Scene::config());
    let known = vec![kept.expect("a merge is saved")];
    review.handle(Input::KnownPullRequestsLoaded { known }, scene.at(DAY));
    let stated = scene.stated(DAY, vec![at_commit(scene, HEAD)]);
    let first = review.handle(stated, scene.at(DAY));
    (review, first)
}

#[test]
fn a_merge_that_was_kept_without_its_details_gets_them_when_its_forge_names_it() {
    let scene = Scene::new();
    let complete = merged(&scene, NUMBER, HEAD);
    let of_before = MergedPullRequest {
        details: None,
        ..complete.clone()
    };

    let (mut review, first) = next_run(&scene, of_before);
    assert_eq!(looked_for(&first), [vec![one(&scene)]]);
    let answer = found(&scene, vec![complete.clone()]);
    let described = review.handle(answer.clone(), scene.at(DAY + 1));

    assert_eq!(said(&described), [0; 0], "it was merged once");
    let event = Output::Emit(ReviewEvent::MergeDescribed {
        change: one(&scene),
        pull_request: complete.number,
    });
    assert!(described.contains(&event), "{described:?}");
    assert_eq!(looked_for(&described), [Vec::new()]);
    assert!(kept(&described).is_some());
    let head = CommitId::new(HEAD).unwrap();
    assert_eq!(
        review.changes().merged_at(&one(&scene), &head),
        Some(&complete)
    );
    assert_eq!(review.handle(answer, scene.at(DAY + 2)), []);
}

#[test]
fn a_merge_that_its_forge_names_no_more_is_asked_after_once_in_a_run() {
    let scene = Scene::new();
    let of_before = MergedPullRequest {
        details: None,
        ..merged(&scene, NUMBER, HEAD)
    };

    let (mut review, first) = next_run(&scene, of_before.clone());
    let answered = review.handle(found(&scene, Vec::new()), scene.at(DAY + 1));

    assert_eq!(looked_for(&first), [vec![one(&scene)]]);
    assert_eq!(looked_for(&answered), [Vec::new()], "once is enough");
    let head = CommitId::new(HEAD).unwrap();
    assert_eq!(
        review.changes().merged_at(&one(&scene), &head),
        Some(&of_before)
    );
}

#[test]
fn an_open_or_a_newer_closed_pull_request_says_more_of_a_branch_than_a_merged_one() {
    let scene = Scene::new();
    let mut review = run(&scene);
    let next_to = |unmerged| {
        Input::MergesFound(MergesFound {
            host: Scene::host(),
            branches: vec![MergedBranch {
                change: one(&scene),
                pull_requests: vec![merged(&scene, 5, HEAD)],
                unmerged,
            }],
        })
    };
    let current = |review: &Review| {
        let merged = review.changes().merged(&one(&scene))?.current()?;
        Some(merged.number.get())
    };
    let closed = |number| Some(unmerged(number, UnmergedState::Closed));
    let changed = Output::Emit(ReviewEvent::UnmergedChanged {
        change: one(&scene),
    });

    let open = review.handle(next_to(Some(unmerged(6, UnmergedState::Open))), scene.at(4));
    assert_eq!(current(&review), None);
    assert_eq!(
        looked_for(&open),
        [] as [Vec<ChangeId>; 0],
        "it is not over"
    );
    let head = CommitId::new(HEAD).unwrap();
    assert!(
        review.changes().merged_at(&one(&scene), &head).is_some(),
        "what is at that commit is merged all the same"
    );

    let older = review.handle(next_to(closed(4)), scene.at(5));
    assert!(older.contains(&changed), "{older:?}");
    assert!(kept(&older).is_some());
    assert_eq!(looked_for(&older), [Vec::new()]);
    assert_eq!(current(&review), Some(5));

    let newer = review.handle(next_to(closed(6)), scene.at(6));
    assert!(newer.contains(&changed), "{newer:?}");
    assert_eq!(current(&review), None);
}

#[test]
fn the_pull_request_of_a_branch_is_the_one_that_its_row_shows() {
    let scene = Scene::new();
    let mut review = run(&scene);
    let number = |review: &Review| {
        let number = review.changes().pull_request(&one(&scene));
        number.map(PullRequestNumber::get)
    };
    assert_eq!(number(&review), None);
    for (merges, not_merged, expected) in [
        (vec![5], None, 5),
        (vec![5], Some((4, UnmergedState::Closed)), 5),
        (vec![5], Some((6, UnmergedState::Closed)), 6),
        (vec![], Some((3, UnmergedState::Open)), 3),
    ] {
        let merges = merges.into_iter().map(|it| merged(&scene, it, HEAD));
        let known = Input::MergesFound(MergesFound {
            host: Scene::host(),
            branches: vec![MergedBranch {
                change: one(&scene),
                pull_requests: merges.collect(),
                unmerged: not_merged.map(|(number, state)| unmerged(number, state)),
            }],
        });
        review.handle(known, scene.at(4));
        assert_eq!(number(&review), Some(expected));
    }

    let concerns_me = scene.pull_request(&scene.widgets(), 2, BRANCH, DEFAULT_BRANCH);
    review.handle(
        Input::Delivered(scene.delivery(vec![concerns_me])),
        scene.at(5),
    );
    assert_eq!(number(&review), Some(2));
}

#[test]
fn a_merged_branch_that_i_open_a_pull_request_from_again_is_asked_after_once_that_is_gone() {
    let scene = Scene::new();
    let mut review = run(&scene);
    let answer = found(&scene, vec![merged(&scene, NUMBER, HEAD)]);
    review.handle(answer.clone(), scene.at(4));

    let open = scene.pull_request(&scene.widgets(), 2, BRANCH, DEFAULT_BRANCH);
    let delivered = review.handle(Input::Delivered(scene.delivery(vec![open])), scene.at(5));
    let gone = review.handle(Input::Delivered(scene.delivery(Vec::new())), scene.at(6));
    let answered = review.handle(answer, scene.at(7));

    assert_eq!(looked_for(&delivered), [vec![one(&scene)]]);
    assert_eq!(looked_for(&gone), [] as [Vec<ChangeId>; 0], "it still is");
    assert_eq!(looked_for(&answered), [Vec::new()]);
}

#[test]
fn a_commit_after_the_merge_is_not_in_it_and_the_branch_is_looked_for_again() {
    let scene = Scene::new();
    let mut review = run(&scene);
    review.handle(
        found(&scene, vec![merged(&scene, NUMBER, HEAD)]),
        scene.at(4),
    );

    let moved = review.handle(
        scene.stated(5, vec![at_commit(&scene, NEXT_HEAD)]),
        scene.at(5),
    );

    let next_head = CommitId::new(NEXT_HEAD).unwrap();
    assert_eq!(review.changes().merged_at(&one(&scene), &next_head), None);
    assert_eq!(looked_for(&moved), [vec![one(&scene)]]);

    let both = vec![merged(&scene, 2, NEXT_HEAD), merged(&scene, NUMBER, HEAD)];
    let second = review.handle(found(&scene, both), scene.at(6));

    assert_eq!(said(&second), [2], "the first one was said before");
    let known = review.changes().merged(&one(&scene)).unwrap();
    assert_eq!(known.at(&next_head).map(|it| it.number.get()), Some(2));
    assert!(known.at(&CommitId::new(HEAD).unwrap()).is_some());
}

#[test]
fn a_merge_is_kept_for_a_while_after_the_last_checkout_of_its_branch_is_gone() {
    let scene = Scene::new();
    let mut review = run(&scene);
    review.handle(
        found(&scene, vec![merged(&scene, NUMBER, HEAD)]),
        scene.at(4),
    );
    let gone = 5;
    let keep = ReviewConfig::KEEP_MERGES_DAYS * DAY;

    review.handle(scene.stated(gone, Vec::new()), scene.at(gone));
    let before = gone + keep - 1;
    review.handle(scene.stated(before, Vec::new()), scene.at(before));
    assert!(review.changes().merged(&one(&scene)).is_some());

    let after = gone + keep;
    let outputs = review.handle(scene.stated(after, Vec::new()), scene.at(after));

    assert_eq!(review.changes().merged(&one(&scene)), None);
    assert_eq!(kept(&outputs).unwrap().merges().count(), 0);
}

#[test]
fn an_answer_for_a_branch_that_no_checkout_has_any_more_is_left_out() {
    let scene = Scene::new();
    let mut review = run(&scene);
    review.handle(scene.stated(1, Vec::new()), scene.at(1));

    let outputs = review.handle(
        found(&scene, vec![merged(&scene, NUMBER, HEAD)]),
        scene.at(2),
    );

    assert_eq!(outputs, []);
    assert_eq!(review.changes().merges().count(), 0);
}

#[test]
fn a_checkout_that_comes_back_in_time_finds_the_merge_and_its_days_start_anew() {
    let scene = Scene::new();
    let mut review = run(&scene);
    review.handle(
        found(&scene, vec![merged(&scene, NUMBER, HEAD)]),
        scene.at(4),
    );
    let keep = ReviewConfig::KEEP_MERGES_DAYS * DAY;
    let head = CommitId::new(HEAD).unwrap();

    review.handle(scene.stated(5, Vec::new()), scene.at(5));
    let back = keep - DAY;
    let returned = review.handle(
        scene.stated(back, vec![at_commit(&scene, HEAD)]),
        scene.at(back),
    );
    assert!(review.changes().merged_at(&one(&scene), &head).is_some());
    assert_eq!(said(&returned), [0; 0]);

    let gone_again = back + DAY;
    review.handle(scene.stated(gone_again, Vec::new()), scene.at(gone_again));
    let later = gone_again + keep - 1;
    review.handle(scene.stated(later, Vec::new()), scene.at(later));
    assert!(review.changes().merged_at(&one(&scene), &head).is_some());
}

#[test]
fn an_old_merge_is_kept_while_a_checkout_is_at_it_and_no_merge_is_said_twice() {
    let scene = Scene::new();
    let mut review = run(&scene);
    let old = merged(&scene, NUMBER, HEAD);
    let bound = u64::try_from(KnownPullRequests::KEPT_MERGES).unwrap();
    let newer: Vec<_> = (2..=bound + 2)
        .map(|number| MergedPullRequest {
            at: scene.at(MERGED + i64::try_from(number).unwrap()),
            ..merged(&scene, number, NEXT_HEAD)
        })
        .collect();
    let (first, others) = newer.split_first().unwrap();

    let learned = review.handle(found(&scene, vec![old.clone()]), scene.at(60));
    assert_eq!(said(&learned), [NUMBER]);
    review.handle(found(&scene, newer.clone()), scene.at(61));

    let known = review.changes().merged(&one(&scene)).unwrap();
    assert_eq!(known.at(&old.head), Some(&old), "a checkout is at it");
    assert_eq!(
        known.pull_requests.len(),
        KnownPullRequests::KEPT_MERGES + 1
    );
    assert!(others.iter().all(|it| known.pull_requests.contains(it)));

    let after_a_comment = review.handle(
        found(&scene, vec![first.clone(), old, others[0].clone()]),
        scene.at(62),
    );
    assert_eq!(said(&after_a_comment), [0; 0]);
}

/// Someone asks, under the number `id`, whether [`BRANCH`] was merged at `commit`.
fn asked(scene: &Scene, id: u64, commit: &str) -> Input {
    Input::MergedAtAsked {
        id: RequestId::new(id),
        change: one(scene),
        commit: CommitId::new(commit).unwrap(),
    }
}

/// The forge answers the question about [`BRANCH`] that was asked for the request `id`.
fn answered(scene: &Scene, id: u64, answer: Result<Vec<MergedPullRequest>, FeedError>) -> Input {
    Input::MergedFromAnswered {
        id: RequestId::new(id),
        host: Scene::host(),
        branches: vec![one(scene)],
        answer: answer.map(|pull_requests| {
            vec![MergedBranch {
                change: one(scene),
                pull_requests,
                unmerged: None,
            }]
        }),
    }
}

fn question(scene: &Scene, id: u64) -> Output {
    Output::AskMergedFrom {
        id: RequestId::new(id),
        host: Scene::host(),
        branches: vec![one(scene)],
    }
}

fn told(id: u64, answer: MergedAt) -> Output {
    Output::AnswerMergedAt {
        id: RequestId::new(id),
        answer,
    }
}

fn no_answer() -> FeedError {
    FeedError::Unreachable {
        reason: "it did not answer in time".to_owned(),
    }
}

#[test]
fn a_merge_answers_everyone_who_asked_about_it_and_its_absence_only_the_one_whose_question_it_was()
{
    let scene = Scene::new();
    let mut review = Review::new(Scene::config());
    let the_merge = merged(&scene, NUMBER, HEAD);
    let is_merged = MergedAt::Merged(the_merge.clone());

    for (id, commit) in [(1, HEAD), (2, NEXT_HEAD), (3, HEAD)] {
        assert_eq!(
            review.handle(asked(&scene, id, commit), scene.at(4)),
            [question(&scene, id)]
        );
    }
    let answer = |id| answered(&scene, id, Ok(vec![the_merge.clone()]));
    let outputs = review.handle(answer(1), scene.at(4));
    let second = review.handle(answer(2), scene.at(4));
    let third = review.handle(answer(3), scene.at(4));

    assert_eq!(said(&outputs), [NUMBER]);
    let known =
        kept(&outputs).expect("it is saved, though no checkout is known to have the branch");
    assert_eq!(
        outputs.first(),
        Some(&Output::SaveKnownPullRequests(known.clone())),
        "before anyone is answered"
    );
    let answers: Vec<_> = outputs
        .iter()
        .filter(|output| matches!(output, Output::AnswerMergedAt { .. }))
        .cloned()
        .collect();
    assert_eq!(answers, [told(1, is_merged.clone()), told(3, is_merged)]);
    assert_eq!(second, [told(2, MergedAt::NotMerged)]);
    assert_eq!(third, [], "it was answered");

    let mut next_run = Review::new(Scene::config());
    next_run.handle(
        Input::KnownPullRequestsLoaded { known: vec![known] },
        scene.at(DAY),
    );
    assert_eq!(
        next_run.handle(asked(&scene, 1, HEAD), scene.at(DAY)),
        [told(1, MergedAt::Merged(the_merge))],
        "a merge that is known asks nobody"
    );
}

#[test]
fn an_answer_that_comes_too_late_is_kept_and_answers_no_question_asked_after_it() {
    let scene = Scene::new();
    let mut review = Review::new(Scene::config());
    let without = MergedAt::NotAnswered { error: no_answer() };

    review.handle(asked(&scene, 1, HEAD), scene.at(4));
    let in_time = review.handle(answered(&scene, 1, Err(no_answer())), scene.at(4));
    let again = review.handle(asked(&scene, 2, HEAD), scene.at(5));
    let late = review.handle(answered(&scene, 1, Ok(Vec::new())), scene.at(5));
    review.handle(answered(&scene, 2, Err(no_answer())), scene.at(5));
    let the_merge = merged(&scene, NUMBER, HEAD);
    review.handle(
        answered(&scene, 2, Ok(vec![the_merge.clone()])),
        scene.at(6),
    );

    assert_eq!(in_time, [told(1, without)]);
    assert_eq!(again, [question(&scene, 2)]);
    assert_eq!(late, [], "it was asked before the second one asked");
    assert_eq!(
        review.handle(asked(&scene, 3, HEAD), scene.at(7)),
        [told(3, MergedAt::Merged(the_merge))]
    );
}

#[test]
fn a_change_on_a_host_with_no_forge_is_answered_at_once() {
    let scene = Scene::new();
    let mut review = Review::new(ReviewConfig::default());

    assert_eq!(
        review.handle(asked(&scene, 1, HEAD), scene.at(0)),
        [told(1, MergedAt::NoForge)]
    );
}

#[test]
fn a_merge_of_a_branch_that_no_checkout_has_is_let_go_after_the_same_days() {
    let scene = Scene::new();
    let mut review = Review::new(Scene::config());
    let head = CommitId::new(HEAD).unwrap();
    review.handle(asked(&scene, 1, HEAD), scene.at(4));
    let answer = Ok(vec![merged(&scene, NUMBER, HEAD)]);
    review.handle(answered(&scene, 1, answer), scene.at(4));
    let first_statement = 5;
    let keep = ReviewConfig::KEEP_MERGES_DAYS * DAY;

    for minutes in [first_statement, first_statement + keep - 1] {
        review.handle(scene.stated(minutes, Vec::new()), scene.at(minutes));
        assert!(review.changes().merged_at(&one(&scene), &head).is_some());
    }
    let after = first_statement + keep;
    let outputs = review.handle(scene.stated(after, Vec::new()), scene.at(after));

    assert_eq!(review.changes().merged_at(&one(&scene), &head), None);
    assert_eq!(kept(&outputs).unwrap().merges().count(), 0);
}

#[test]
fn a_pull_request_that_was_not_merged_is_known_of_a_branch_that_nothing_was_merged_from() {
    let scene = Scene::new();
    let mut review = run(&scene);
    let named = |unmerged| {
        Input::MergesFound(MergesFound {
            host: Scene::host(),
            branches: vec![MergedBranch {
                change: one(&scene),
                pull_requests: Vec::new(),
                unmerged,
            }],
        })
    };
    let changed = Output::Emit(ReviewEvent::UnmergedChanged {
        change: one(&scene),
    });
    let draft = unmerged(7, UnmergedState::Draft);

    let learned = review.handle(named(Some(draft.clone())), scene.at(4));
    let again = review.handle(named(Some(draft.clone())), scene.at(5));

    assert!(learned.contains(&changed), "{learned:?}");
    assert!(kept(&learned).is_some());
    assert_eq!(again, []);
    let known = review.changes().merged(&one(&scene)).unwrap();
    assert_eq!(known.unmerged.as_ref(), Some(&draft));
    assert_eq!(review.changes().merges().count(), 0, "nothing was merged");

    let gone = review.handle(named(None), scene.at(6));
    assert!(gone.contains(&changed), "{gone:?}");
    assert_eq!(review.changes().merged(&one(&scene)), None);
}

/// The answer that review gave the request of the number `id` about how pull requests stand.
fn checked(outputs: &[Output], id: u64) -> Option<Vec<CheckedPullRequest>> {
    outputs.iter().find_map(|output| match output {
        Output::Answer {
            id: answered,
            answer: Answer::PullRequestsChecked(checked),
        } if *answered == RequestId::new(id) => Some(
            checked
                .iter()
                .map(|CheckedBranch { pull_request, .. }| pull_request.clone())
                .collect(),
        ),
        _ => None,
    })
}

#[test]
fn the_forge_is_asked_once_how_the_pull_requests_of_some_branches_stand_and_an_open_one_wins() {
    let scene = Scene::new();
    let mut review = run(&scene);
    review.handle(found(&scene, vec![merged(&scene, 5, HEAD)]), scene.at(4));
    let widgets = scene.widgets();
    let branch = |name: &str| scene.change(&widgets, name);
    let elsewhere = ChangeId {
        repository: "elsewhere.example/acme/widgets".parse().unwrap(),
        ..one(&scene)
    };
    let id = RequestId::new(1);

    let asked = review.handle(
        Input::Requested {
            id,
            request: Request::CheckPullRequests {
                branches: vec![
                    one(&scene),
                    elsewhere,
                    branch("feature/two"),
                    branch("feature/three"),
                    branch("feature/four"),
                    branch("feature/five"),
                ],
            },
        },
        scene.at(5),
    );
    let [
        Output::AskMergedFrom {
            id: question,
            host,
            branches,
        },
    ] = &asked[..]
    else {
        panic!("one forge is asked one question: {asked:?}");
    };
    assert_eq!((*question, host), (id, &Scene::host()));
    assert_eq!(branches.len(), 5);

    let of = |name: &str, pull_requests, unmerged| MergedBranch {
        change: branch(name),
        pull_requests,
        unmerged,
    };
    let answered = review.handle(
        Input::MergedFromAnswered {
            id,
            host: host.clone(),
            branches: branches.clone(),
            answer: Ok(vec![
                of(
                    BRANCH,
                    vec![merged(&scene, 5, HEAD)],
                    Some(unmerged(6, UnmergedState::Open)),
                ),
                of("feature/two", vec![merged(&scene, 8, HEAD)], None),
                of(
                    "feature/three",
                    Vec::new(),
                    Some(unmerged(9, UnmergedState::Closed)),
                ),
                of("feature/four", Vec::new(), None),
            ]),
        },
        scene.at(5),
    );

    let number = |number| PullRequestNumber::new(number).unwrap();
    let checked = checked(&answered, 1).expect("every forge answered");
    assert_eq!(
        checked[..5],
        [
            CheckedPullRequest::Open { number: number(6) },
            CheckedPullRequest::NoForge,
            CheckedPullRequest::Merged { number: number(8) },
            CheckedPullRequest::Closed { number: number(9) },
            CheckedPullRequest::NoPullRequest,
        ]
    );
    assert!(matches!(checked[5], CheckedPullRequest::NotAnswered { .. }));
    let known = review.changes().merged(&one(&scene)).unwrap();
    assert_eq!(known.current(), None, "what the forge said is kept");
}

#[test]
fn a_forge_that_gives_no_answer_says_so_of_each_branch_though_a_merge_is_known() {
    let scene = Scene::new();
    let mut review = run(&scene);
    review.handle(found(&scene, vec![merged(&scene, 5, HEAD)]), scene.at(4));

    review.handle(
        Input::Requested {
            id: RequestId::new(1),
            request: Request::CheckPullRequests {
                branches: vec![one(&scene)],
            },
        },
        scene.at(5),
    );
    let outputs = review.handle(answered(&scene, 1, Err(no_answer())), scene.at(5));
    let late = review.handle(
        answered(&scene, 1, Ok(vec![merged(&scene, 5, HEAD)])),
        scene.at(6),
    );

    let not_answered = CheckedPullRequest::NotAnswered { error: no_answer() };
    assert_eq!(checked(&outputs, 1), Some(vec![not_answered]));
    assert_eq!(checked(&late, 1), None);
}

#[test]
fn many_branches_are_checked_in_parts_and_one_without_an_answer_fails_its_own_alone() {
    let scene = Scene::new();
    let mut review = run(&scene);
    let branches: Vec<ChangeId> = (0..=ReviewConfig::CHECKED_AT_ONCE)
        .map(|number| ChangeId {
            branch: BranchName::new(&format!("feature/{number:03}")).unwrap(),
            ..one(&scene)
        })
        .collect();
    let id = RequestId::new(1);
    let request = Request::CheckPullRequests {
        branches: branches.clone(),
    };

    let asked = review.handle(Input::Requested { id, request }, scene.at(5));
    let parts: Vec<&Vec<ChangeId>> = asked
        .iter()
        .filter_map(|output| match output {
            Output::AskMergedFrom { branches, .. } => Some(branches),
            _ => None,
        })
        .collect();
    let mut answer = |branches: &[ChangeId], answer| {
        review.handle(
            Input::MergedFromAnswered {
                id,
                host: Scene::host(),
                branches: branches.to_vec(),
                answer,
            },
            scene.at(5),
        )
    };
    let merged_from = |change: &ChangeId| MergedBranch {
        change: change.clone(),
        pull_requests: vec![merged(&scene, 5, HEAD)],
        unmerged: None,
    };

    let [first, second] = parts[..] else {
        panic!("not two questions: {asked:?}");
    };
    let too_early = answer(second, Err(no_answer()));
    let late = answer(second, Ok(second.iter().map(merged_from).collect()));
    let done = answer(first, Ok(first.iter().map(merged_from).collect()));

    assert_eq!((first.len(), second.len()), (branches.len() - 1, 1));
    assert_eq!((checked(&too_early, 1), checked(&late, 1)), (None, None));
    let checked = checked(&done, 1).expect("every part has its answer");
    let (last, others) = checked.split_last().unwrap();
    assert_eq!(
        *last,
        CheckedPullRequest::NotAnswered { error: no_answer() }
    );
    assert!(
        others
            .iter()
            .all(|it| matches!(it, CheckedPullRequest::Merged { .. }))
    );
}
