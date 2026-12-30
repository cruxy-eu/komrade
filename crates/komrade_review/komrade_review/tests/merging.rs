//! Merging the pull request of a change: what is refused here, what the forge is asked, and what its answer means.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use common::{DEFAULT_BRANCH, HEAD, NEXT_HEAD, Scene};
use komrade_review::{
    Answer, BranchName, CanMergeError, ChangeId, ChecksAtMerge, CommitId, FailedChecks, FeedError,
    ForgeSwitch, Input, MergeEnded, MergeError, MergeMethod, MergeStands, MergeWhat, Mergeable,
    MergeableError, NotMerged, Output, PullRequestId, Request, Review, ReviewsAtMerge, StopsMerge,
    Ticket,
};

const ID: Ticket = Ticket::new(7);
const OTHER: Ticket = Ticket::new(8);
const READY: MergeStands = MergeStands::Ready {
    checks: ChecksAtMerge::Passed,
    reviews: ReviewsAtMerge::NoneAgainst,
};

/// Review whose forge delivered open pull request 1 of the widgets, and which knows a branch without one.
fn review(scene: &Scene) -> Review {
    let mut review = Review::new(Scene::config());
    let open = scene.pull_request(&scene.widgets(), 1, "feature/one", DEFAULT_BRANCH);
    review.handle(Input::Delivered(scene.delivery(vec![open])), scene.at(1));
    let checkout = scene.checkout(&scene.widgets(), "feature/two");
    review.handle(scene.stated(1, vec![checkout]), scene.at(1));
    review
}

fn change(scene: &Scene) -> ChangeId {
    scene.change(&scene.widgets(), "feature/one")
}

fn commit(commit: &str) -> CommitId {
    CommitId::new(commit).unwrap()
}

fn pull_request(scene: &Scene) -> PullRequestId {
    let open = scene.pull_request(&scene.widgets(), 1, "feature/one", DEFAULT_BRANCH);
    open.id()
}

fn seen(head: &str, base: &str) -> MergeWhat {
    MergeWhat {
        head: commit(head),
        base: BranchName::new(base).unwrap(),
        method: MergeMethod::Squash,
        checks: ChecksAtMerge::Passed,
        reviews: ReviewsAtMerge::NoneAgainst,
    }
}

fn merge(id: Ticket, change: ChangeId, head: &str) -> Input {
    let what = seen(head, DEFAULT_BRANCH);
    let request = Request::Merge { change, what };
    Input::Requested { id, request }
}

fn merged(id: Ticket, merged: Result<(), MergeError>) -> Output {
    let answer = Answer::Merged(merged);
    Output::Answer { id, answer }
}

fn asks(id: Ticket, scene: &Scene) -> Output {
    Output::AskMergeable {
        id,
        host: Scene::host(),
        pull_request: pull_request(scene),
    }
}

fn sends(id: Ticket, scene: &Scene) -> Output {
    Output::Merge {
        id,
        host: Scene::host(),
        pull_request: pull_request(scene),
        what: seen(HEAD, DEFAULT_BRANCH),
    }
}

fn asks_now() -> Output {
    let host = Scene::host();
    Output::AskNow { host }
}

#[test]
fn a_merge_is_sent_as_i_saw_it_and_that_it_is_merged_is_told_by_the_feed() {
    let scene = Scene::new();
    let mut review = review(&scene);

    let sent = review.handle(merge(ID, change(&scene), HEAD), scene.at(2));
    assert_eq!(sent, [sends(ID, &scene)]);
    let answer = Input::MergeAnswered {
        id: ID,
        answer: Ok(()).into(),
    };
    let answered = review.handle(answer, scene.at(2));
    assert_eq!(answered, [merged(ID, Ok(())), asks_now()]);
}

#[test]
fn what_is_known_here_is_refused_without_a_question() {
    let scene = Scene::new();
    let mut review = review(&scene);
    let nowhere = scene.change(&scene.widgets(), "feature/none");
    let without = scene.change(&scene.widgets(), "feature/two");
    let another = MergeError::AnotherHead {
        head: commit(NEXT_HEAD),
        now: Some(commit(HEAD)),
    };
    for (change, head, error) in [
        (
            nowhere.clone(),
            HEAD,
            MergeError::UnknownChange { change: nowhere },
        ),
        (
            without.clone(),
            HEAD,
            MergeError::NoPullRequest { change: without },
        ),
        (change(&scene), NEXT_HEAD, another),
    ] {
        let refused = review.handle(merge(ID, change, head), scene.at(2));
        assert_eq!(refused, [merged(ID, Err(error))]);
    }

    let request = Request::Merge {
        change: change(&scene),
        what: seen(HEAD, "release"),
    };
    let refused = review.handle(Input::Requested { id: ID, request }, scene.at(2));
    let base = MergeError::AnotherBase {
        base: BranchName::new("release").unwrap(),
        now: BranchName::new(DEFAULT_BRANCH).unwrap(),
    };
    assert_eq!(refused, [merged(ID, Err(base))]);

    let off = Input::ForgeSwitched {
        host: Scene::host(),
        switch: ForgeSwitch::Off,
    };
    review.handle(off, scene.at(3));
    let refused = review.handle(merge(ID, change(&scene), HEAD), scene.at(3));
    let error = FeedError::SwitchedOff;
    assert_eq!(
        refused,
        [merged(ID, Err(MergeError::NotAnswered { error }))]
    );
}

#[test]
fn what_came_of_a_merge_is_a_case_each_and_the_forge_is_asked_again_when_it_may_have_happened() {
    let scene = Scene::new();
    let error = FeedError::NotSignedIn;
    let reason = || "it did not answer".to_owned();
    let another = MergeError::AnotherHead {
        head: commit(HEAD),
        now: None,
    };
    let by = StopsMerge::ReviewMissing;
    let release = || BranchName::new("release").unwrap();
    let another_base = MergeError::AnotherBase {
        base: BranchName::new(DEFAULT_BRANCH).unwrap(),
        now: release(),
    };
    let head = || commit(NEXT_HEAD);
    for (answer, expected, asks_again) in [
        (
            NotMerged::AnotherHead { now: None },
            another,
            vec![asks_now()],
        ),
        (
            NotMerged::AnotherBase { now: release() },
            another_base,
            vec![asks_now()],
        ),
        (
            NotMerged::Stopped { by },
            MergeError::Stopped { by },
            vec![asks_now()],
        ),
        (
            NotMerged::OtherChecks {
                now: failed(&["CI / test"], 0),
            },
            MergeError::OtherChecks {
                now: failed(&["CI / test"], 0),
            },
            vec![asks_now()],
        ),
        (
            NotMerged::OtherReviews {
                now: ReviewsAtMerge::ChangesRequested,
            },
            MergeError::OtherReviews {
                now: ReviewsAtMerge::ChangesRequested,
            },
            vec![asks_now()],
        ),
        (
            NotMerged::MergedAlready { head: head() },
            MergeError::MergedAlready { head: head() },
            vec![asks_now()],
        ),
        (NotMerged::CannotMerge, MergeError::ForgeCannotMerge, vec![]),
        (
            NotMerged::NoPullRequest,
            MergeError::NoPullRequest {
                change: change(&scene),
            },
            vec![asks_now()],
        ),
        (
            NotMerged::Refused { reason: reason() },
            MergeError::Refused { reason: reason() },
            vec![asks_now()],
        ),
        (
            NotMerged::NotAnswered {
                error: error.clone(),
            },
            MergeError::NotAnswered { error },
            vec![],
        ),
        (
            NotMerged::NotKnown { reason: reason() },
            MergeError::NotKnown { reason: reason() },
            vec![asks_now()],
        ),
    ] {
        let mut review = review(&scene);
        review.handle(merge(ID, change(&scene), HEAD), scene.at(2));
        let answer = Input::MergeAnswered {
            id: ID,
            answer: Err(answer).into(),
        };
        let mut outputs = vec![merged(ID, Err(expected))];
        outputs.extend(asks_again);
        assert_eq!(review.handle(answer, scene.at(2)), outputs);
    }
}

#[test]
fn a_second_merge_while_one_is_on_its_way_is_refused_and_one_after_it_is_not() {
    let scene = Scene::new();
    let mut review = review(&scene);
    let refused = [merged(OTHER, Err(MergeError::OnItsWay))];

    review.handle(merge(ID, change(&scene), HEAD), scene.at(2));
    let second = review.handle(merge(OTHER, change(&scene), HEAD), scene.at(2));
    assert_eq!(second, refused);

    let answer = Err(NotMerged::CannotMerge).into();
    review.handle(Input::MergeAnswered { id: ID, answer }, scene.at(2));
    let later = review.handle(merge(OTHER, change(&scene), HEAD), scene.at(2));
    assert_eq!(later, [sends(OTHER, &scene)]);
}

#[test]
fn a_merge_that_is_late_is_not_known_and_stays_on_its_way_until_it_ends() {
    let scene = Scene::new();
    let mut review = review(&scene);
    let reason = || "it takes long".to_owned();
    review.handle(merge(ID, change(&scene), HEAD), scene.at(2));

    let is_late = || Input::MergeIsLate {
        id: ID,
        reason: reason(),
    };
    let late = review.handle(is_late(), scene.at(3));
    let not_known = MergeError::NotKnown { reason: reason() };
    assert_eq!(late, [merged(ID, Err(not_known)), asks_now()]);
    assert_eq!(review.handle(is_late(), scene.at(3)), []);
    let second = review.handle(merge(OTHER, change(&scene), HEAD), scene.at(3));
    assert_eq!(second, [merged(OTHER, Err(MergeError::OnItsWay))]);

    // I have my answer, so its end is for the feed alone.
    let ends = Input::MergeAnswered {
        id: ID,
        answer: Ok(()).into(),
    };
    assert_eq!(review.handle(ends, scene.at(4)), [asks_now()]);
    let later = review.handle(merge(OTHER, change(&scene), HEAD), scene.at(4));
    assert_eq!(later, [sends(OTHER, &scene)]);
}

#[test]
fn whether_it_can_be_merged_is_what_the_forge_says_and_merges_nothing() {
    let scene = Scene::new();
    let mut review = review(&scene);
    let ask = |change| {
        let request = Request::CanMerge { change };
        Input::Requested { id: ID, request }
    };
    let said = |answer| {
        let answer = Answer::CanMerge(answer);
        Output::Answer { id: ID, answer }
    };

    let asked = review.handle(ask(change(&scene)), scene.at(2));
    assert_eq!(asked, [asks(ID, &scene)]);
    // Somebody who only wants to know holds up no merge.
    let merges = review.handle(merge(OTHER, change(&scene), HEAD), scene.at(2));
    assert_eq!(merges, [sends(OTHER, &scene)]);
    let forge_says = |head: &str, base: &str| Mergeable {
        head: commit(head),
        base: BranchName::new(base).unwrap(),
        method: MergeMethod::Squash,
        stands: READY,
    };
    let (known, pushed, moved) = (
        forge_says(HEAD, DEFAULT_BRANCH),
        forge_says(NEXT_HEAD, DEFAULT_BRANCH),
        forge_says(HEAD, "release"),
    );
    let is_merged = Mergeable {
        stands: MergeStands::Merged,
        ..known.clone()
    };
    let by = StopsMerge::Closed;
    let is_closed = Mergeable {
        stands: MergeStands::Stopped { by },
        ..known.clone()
    };
    // A merge of what review does not know is refused here, so its feed asks when the forge says something else.
    for (answer, expected, asks_again) in [
        (Ok(known.clone()), Ok(known), vec![]),
        (Ok(pushed.clone()), Ok(pushed), vec![asks_now()]),
        (Ok(moved.clone()), Ok(moved), vec![asks_now()]),
        (Ok(is_merged.clone()), Ok(is_merged), vec![asks_now()]),
        (Ok(is_closed.clone()), Ok(is_closed), vec![asks_now()]),
        (
            Err(MergeableError::CannotMerge),
            Err(CanMergeError::ForgeCannotMerge),
            vec![],
        ),
        (
            Err(MergeableError::NoPullRequest),
            Err(CanMergeError::NoPullRequest {
                change: change(&scene),
            }),
            vec![asks_now()],
        ),
    ] {
        review.handle(ask(change(&scene)), scene.at(2));
        let answered = review.handle(Input::MergeableAnswered { id: ID, answer }, scene.at(2));
        let mut outputs = vec![said(expected)];
        outputs.extend(asks_again);
        assert_eq!(answered, outputs);
    }

    let nowhere = scene.change(&scene.widgets(), "feature/none");
    let refused = review.handle(ask(nowhere.clone()), scene.at(2));
    let error = CanMergeError::UnknownChange { change: nowhere };
    assert_eq!(refused, [said(Err(error))]);
}

#[test]
fn while_its_forge_asks_to_wait_nothing_is_asked_and_i_am_told_until_when() {
    let scene = Scene::new();
    let until = scene.at(10);
    let error = || FeedError::AskedToWait { until };
    let ask = |scene: &Scene| Input::Requested {
        id: ID,
        request: Request::CanMerge {
            change: change(scene),
        },
    };
    let told_the_feed = Input::FeedFailed {
        host: Scene::host(),
        error: error(),
    };
    let told_a_question = Input::MergeableAnswered {
        id: ID,
        answer: Err(MergeableError::NotAnswered { error: error() }),
    };
    let told_a_merge = Input::MergeAnswered {
        id: OTHER,
        answer: Err(NotMerged::NotAnswered { error: error() }).into(),
    };
    let told_after_a_merge = Input::MergeAnswered {
        id: OTHER,
        answer: MergeEnded {
            came_to: Err(NotMerged::Refused {
                reason: "it said so".into(),
            }),
            wait_until: Some(until),
        },
    };
    for told in [
        told_the_feed,
        told_a_question,
        told_a_merge,
        told_after_a_merge,
    ] {
        let mut review = review(&scene);
        review.handle(ask(&scene), scene.at(2));
        review.handle(merge(OTHER, change(&scene), HEAD), scene.at(2));
        review.handle(told, scene.at(3));
        let ended = Input::MergeAnswered {
            id: OTHER,
            answer: Err(NotMerged::CannotMerge).into(),
        };
        review.handle(ended, scene.at(3));

        let refused = review.handle(merge(OTHER, change(&scene), HEAD), scene.at(9));
        let wait = MergeError::NotAnswered { error: error() };
        assert_eq!(refused, [merged(OTHER, Err(wait))]);
        let answer = Answer::CanMerge(Err(CanMergeError::NotAnswered { error: error() }));
        let refused = review.handle(ask(&scene), scene.at(9));
        assert_eq!(refused, [Output::Answer { id: ID, answer }]);

        let sent = review.handle(merge(OTHER, change(&scene), HEAD), until);
        assert_eq!(sent, [sends(OTHER, &scene)]);
    }
}

fn failed(named: &[&str], unnamed: u32) -> ChecksAtMerge {
    let named = named.iter().map(|&it| it.to_owned()).collect();
    ChecksAtMerge::Failed(FailedChecks { named, unnamed })
}

fn running(named: &[&str]) -> ChecksAtMerge {
    let named = named.iter().map(|&it| it.to_owned()).collect();
    ChecksAtMerge::Running(FailedChecks { named, unnamed: 0 })
}

fn forge(head: &str, base: &str, stands: MergeStands) -> Mergeable {
    Mergeable {
        head: commit(head),
        base: BranchName::new(base).unwrap(),
        method: MergeMethod::Squash,
        stands,
    }
}

#[test]
fn a_merge_goes_on_only_where_i_saw_it_and_when_nothing_stands_in_the_way() {
    let what = seen(HEAD, DEFAULT_BRANCH);
    let stopped = |by| MergeStands::Stopped { by };
    let by = StopsMerge::ChecksFailed;
    let closed = StopsMerge::Closed;
    let another = || NotMerged::AnotherHead {
        now: Some(commit(NEXT_HEAD)),
    };
    let another_base = NotMerged::AnotherBase {
        now: BranchName::new("release").unwrap(),
    };
    for (head, base, stands, expected) in [
        (HEAD, DEFAULT_BRANCH, READY, Ok(())),
        (NEXT_HEAD, DEFAULT_BRANCH, READY, Err(another())),
        (NEXT_HEAD, DEFAULT_BRANCH, stopped(by), Err(another())),
        (HEAD, "release", READY, Err(another_base)),
        (
            HEAD,
            DEFAULT_BRANCH,
            stopped(by),
            Err(NotMerged::Stopped { by }),
        ),
        // What is over says so, wherever it is now.
        (
            NEXT_HEAD,
            "release",
            stopped(closed),
            Err(NotMerged::Stopped { by: closed }),
        ),
        (
            NEXT_HEAD,
            "release",
            MergeStands::Merged,
            Err(NotMerged::MergedAlready {
                head: commit(NEXT_HEAD),
            }),
        ),
    ] {
        let now = forge(head, base, stands);
        assert_eq!(what.may_be_merged(&now), expected, "{now:?}");
    }
}

#[test]
fn what_came_up_against_it_after_i_looked_stops_a_merge_and_what_i_saw_does_not() {
    let ready = |checks, reviews| {
        let stands = MergeStands::Ready { checks, reviews };
        forge(HEAD, DEFAULT_BRANCH, stands)
    };
    let none = ReviewsAtMerge::NoneAgainst;
    let (lint, test) = ("CI / lint (push)", "CI / test (push)");
    for (saw, now, stops) in [
        (ChecksAtMerge::Passed, failed(&[lint], 0), true),
        (ChecksAtMerge::Passed, failed(&[], 1), true),
        (ChecksAtMerge::Passed, running(&[]), true),
        (ChecksAtMerge::NoChecks, ChecksAtMerge::NotSaid, true),
        (failed(&[lint], 0), failed(&[lint, test], 0), true),
        (failed(&[lint], 0), failed(&[lint, lint], 0), true),
        (failed(&[lint], 0), failed(&[lint], 1), true),
        (running(&[]), failed(&[lint], 0), true),
        (running(&[]), running(&[lint]), true),
        (failed(&[lint], 0), running(&[]), true),
        (failed(&[lint, test], 1), failed(&[lint], 0), false),
        (running(&[lint]), failed(&[lint], 0), false),
        (running(&[lint]), running(&[lint]), false),
        (running(&[]), ChecksAtMerge::Passed, false),
        (failed(&[lint], 0), ChecksAtMerge::Passed, false),
    ] {
        let what = MergeWhat {
            checks: saw,
            ..seen(HEAD, DEFAULT_BRANCH)
        };
        let expected = match stops {
            true => Err(NotMerged::OtherChecks { now: now.clone() }),
            false => Ok(()),
        };
        let merges = what.may_be_merged(&ready(now, none));
        assert_eq!(merges, expected, "{:?}", what.checks);
    }
    let against = ReviewsAtMerge::ChangesRequested;
    for (saw, now, stops) in [
        (none, against, true),
        (none, ReviewsAtMerge::NotSaid, true),
        (against, against, false),
        (against, none, false),
    ] {
        let what = MergeWhat {
            reviews: saw,
            ..seen(HEAD, DEFAULT_BRANCH)
        };
        let expected = match stops {
            true => Err(NotMerged::OtherReviews { now }),
            false => Ok(()),
        };
        let merges = what.may_be_merged(&ready(ChecksAtMerge::Passed, now));
        assert_eq!(merges, expected);
    }
}

#[test]
fn a_merge_that_was_refused_or_not_answered_is_told_as_merged_when_it_is_by_now() {
    let what = seen(HEAD, DEFAULT_BRANCH);
    let refused = || NotMerged::Refused {
        reason: "it said so".into(),
    };
    let not_known = || NotMerged::NotKnown {
        reason: "it said nothing".into(),
    };
    let is_merged = |head, base| forge(head, base, MergeStands::Merged);
    let already = |head| Err(NotMerged::MergedAlready { head: commit(head) });
    let open = || forge(HEAD, DEFAULT_BRANCH, READY);
    for (error, now, expected) in [
        (not_known(), is_merged(HEAD, DEFAULT_BRANCH), Ok(())),
        (
            not_known(),
            is_merged(NEXT_HEAD, DEFAULT_BRANCH),
            already(NEXT_HEAD),
        ),
        (not_known(), is_merged(HEAD, "release"), already(HEAD)),
        (not_known(), open(), Err(not_known())),
        (refused(), is_merged(HEAD, DEFAULT_BRANCH), already(HEAD)),
        (refused(), open(), Err(refused())),
    ] {
        assert_eq!(what.came_to(error, &now), expected);
    }
}
