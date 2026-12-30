//! Merging the pull request of a change: what is refused here, what the forge is asked, and what its answer means.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use common::{DEFAULT_BRANCH, HEAD, NEXT_HEAD, Scene};
use komrade_review::{
    Answer, BranchName, ChangeId, ChecksAtMerge, CommitId, FeedError, ForgeSwitch, Input,
    MergeError, MergeMethod, MergeStands, MergeWhat, Mergeable, MergeableError, NotMerged, Output,
    PullRequestId, Request, Review, ReviewsAtMerge, StopsMerge, Ticket,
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
        answer: Ok(()),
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
        (NotMerged::AnotherHead, another, vec![asks_now()]),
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
                now: ChecksAtMerge::Failed {
                    checks: ["CI / test".to_owned()].into(),
                },
            },
            MergeError::OtherChecks {
                now: ChecksAtMerge::Failed {
                    checks: ["CI / test".to_owned()].into(),
                },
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
            answer: Err(answer),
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

    let answer = Err(NotMerged::CannotMerge);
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
        answer: Ok(()),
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
    let mergeable = Mergeable {
        head: commit(NEXT_HEAD),
        base: BranchName::new(DEFAULT_BRANCH).unwrap(),
        method: MergeMethod::Squash,
        stands: READY,
    };
    for (answer, expected) in [
        (Ok(mergeable.clone()), Ok(mergeable)),
        (
            Err(MergeableError::CannotMerge),
            Err(MergeError::ForgeCannotMerge),
        ),
        (
            Err(MergeableError::NoPullRequest),
            Err(MergeError::NoPullRequest {
                change: change(&scene),
            }),
        ),
    ] {
        review.handle(ask(change(&scene)), scene.at(2));
        let answered = review.handle(Input::MergeableAnswered { id: ID, answer }, scene.at(2));
        assert_eq!(answered, [said(expected)]);
    }

    let nowhere = scene.change(&scene.widgets(), "feature/none");
    let refused = review.handle(ask(nowhere.clone()), scene.at(2));
    let error = MergeError::UnknownChange { change: nowhere };
    assert_eq!(refused, [said(Err(error))]);
}
