//! Scenarios about what review keeps of its forges from one run to the next:
//! when it says to save a root, and what a run that starts from the kept roots knows.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use common::{DEFAULT_BRANCH, NEXT_HEAD, Scene};
use komrade_review::{
    ChangeHead, ChangeSummary, CommitId, FeedError, ForgeHost, Input, KnownPullRequests, Output,
    PullRequestNumber, PullRequestSummary, Review, ReviewConfig, ReviewEvent, SourceStatus,
};

/// When the first run is told what its forge has, in minutes after the scenario started.
const DELIVERED: i64 = 2;

/// When the forge stops answering.
const FAILED: i64 = 3;

/// When the forge answers again, after two questions that failed.
const ANSWERED_AGAIN: i64 = 5;

/// When the next run starts: a day later.
const NEXT_RUN: i64 = 24 * 60;

/// The roots that review said to save, in their order.
fn saved(outputs: Vec<Output>) -> Vec<KnownPullRequests> {
    outputs
        .into_iter()
        .filter_map(|output| match output {
            Output::SaveKnownPullRequests(known) => Some(known),
            _ => None,
        })
        .collect()
}

fn unreachable() -> FeedError {
    FeedError::Unreachable {
        reason: "connection refused".into(),
    }
}

/// What review knows of the change of `feature/one`: its pull request, by its number, and how current its forge is.
fn known_of_feature_one(
    review: &Review,
    scene: &Scene,
) -> (Option<PullRequestNumber>, SourceStatus) {
    let ChangeSummary {
        pull_request,
        forge,
        ..
    } = &review
        .content(
            &scene.change(&scene.widgets(), "feature/one"),
            ChangeHead::Pushed,
        )
        .expect("a checkout has its branch")
        .summary;
    (
        pull_request
            .as_ref()
            .map(|pull_request| pull_request.number),
        forge.as_ref().expect("its host has a forge").status.clone(),
    )
}

/// A run in which a checkout of `feature/one` is stated, at `minutes`.
fn run_with_a_checkout(scene: &Scene, minutes: i64) -> Review {
    let mut review = Review::new(Scene::config());
    review.handle(
        scene.stated(
            minutes,
            vec![scene.checkout(&scene.widgets(), "feature/one")],
        ),
        scene.at(minutes),
    );
    review
}

/// What a run keeps of the forge after it delivered the pull request of `feature/one`.
fn kept_after_a_delivery(scene: &Scene) -> KnownPullRequests {
    let mut review = run_with_a_checkout(scene, 0);
    let pull_request = scene.pull_request(&scene.widgets(), 1, "feature/one", DEFAULT_BRANCH);
    let delivered = Input::Delivered(scene.delivery(vec![pull_request]));
    saved(review.handle(delivered, scene.at(DELIVERED)))
        .pop()
        .expect("a delivery is saved")
}

#[test]
fn a_delivery_is_kept_whole_with_its_moment_and_a_failure_once_with_what_was_delivered() {
    let scene = Scene::new();
    let of_widgets = scene.pull_request(&scene.widgets(), 1, "feature/one", DEFAULT_BRANCH);
    let of_gadgets = scene.pull_request(&scene.gadgets(), 3, "feature/three", DEFAULT_BRANCH);
    let pushed = PullRequestSummary {
        head_commit: CommitId::new(NEXT_HEAD).unwrap(),
        ..of_widgets.clone()
    };
    let mut review = run_with_a_checkout(&scene, 0);

    let delivered = review.handle(
        Input::Delivered(scene.delivery(vec![of_widgets.clone(), of_gadgets.clone()])),
        scene.at(DELIVERED),
    );
    let failed = Input::FeedFailed {
        host: Scene::host(),
        error: unreachable(),
    };
    let first_failure = review.handle(failed.clone(), scene.at(FAILED));
    let same_failure = review.handle(failed, scene.at(FAILED + 1));
    let delivered_again = review.handle(
        Input::Delivered(scene.delivery(vec![pushed.clone()])),
        scene.at(ANSWERED_AGAIN),
    );

    assert_eq!(
        saved(delivered),
        [KnownPullRequests::new(
            Scene::host(),
            [of_widgets.clone(), of_gadgets.clone()],
            SourceStatus::Current {
                at: scene.at(DELIVERED)
            },
        )]
    );
    assert_eq!(
        saved(first_failure),
        [KnownPullRequests::new(
            Scene::host(),
            [of_widgets, of_gadgets],
            SourceStatus::Old {
                since: scene.at(FAILED),
                error: unreachable(),
            },
        )]
    );
    assert_eq!(saved(same_failure), []);
    assert_eq!(
        saved(delivered_again),
        [KnownPullRequests::new(
            Scene::host(),
            [pushed],
            SourceStatus::Current {
                at: scene.at(ANSWERED_AGAIN)
            },
        )]
    );
}

#[test]
fn a_run_starts_from_what_was_kept_as_of_the_moment_the_forge_said_it() {
    let scene = Scene::new();
    let kept = kept_after_a_delivery(&scene);
    let mut review = run_with_a_checkout(&scene, NEXT_RUN);

    let outputs = review.handle(
        Input::KnownPullRequestsLoaded { known: vec![kept] },
        scene.at(NEXT_RUN),
    );

    let as_of_the_delivery = SourceStatus::Current {
        at: scene.at(DELIVERED),
    };
    assert_eq!(
        known_of_feature_one(&review, &scene),
        (PullRequestNumber::new(1).ok(), as_of_the_delivery.clone())
    );
    assert!(
        outputs.contains(&Output::Emit(ReviewEvent::ForgeStatusChanged {
            host: Scene::host(),
            status: as_of_the_delivery,
        })),
        "whoever lists the forge hears how current it is: {outputs:?}"
    );
    assert_eq!(saved(outputs), [], "what was loaded is kept already");
}

#[test]
fn with_its_forge_down_a_run_shows_what_the_forge_last_said() {
    let scene = Scene::new();
    let kept = kept_after_a_delivery(&scene);
    let mut review = run_with_a_checkout(&scene, NEXT_RUN);
    review.handle(
        Input::KnownPullRequestsLoaded { known: vec![kept] },
        scene.at(NEXT_RUN),
    );

    review.handle(
        Input::FeedFailed {
            host: Scene::host(),
            error: unreachable(),
        },
        scene.at(NEXT_RUN + 1),
    );

    assert_eq!(
        known_of_feature_one(&review, &scene),
        (
            PullRequestNumber::new(1).ok(),
            SourceStatus::Old {
                since: scene.at(NEXT_RUN + 1),
                error: unreachable(),
            }
        )
    );
}

#[test]
fn a_forge_that_was_down_when_the_last_run_ended_is_old_since_then() {
    let scene = Scene::new();
    let mut first_run = run_with_a_checkout(&scene, 0);
    let pull_request = scene.pull_request(&scene.widgets(), 1, "feature/one", DEFAULT_BRANCH);
    first_run.handle(
        Input::Delivered(scene.delivery(vec![pull_request])),
        scene.at(DELIVERED),
    );
    let failed = Input::FeedFailed {
        host: Scene::host(),
        error: unreachable(),
    };
    let kept = saved(first_run.handle(failed.clone(), scene.at(FAILED)));
    let mut review = run_with_a_checkout(&scene, NEXT_RUN);

    review.handle(
        Input::KnownPullRequestsLoaded { known: kept },
        scene.at(NEXT_RUN),
    );
    review.handle(failed, scene.at(NEXT_RUN + 1));

    assert_eq!(
        known_of_feature_one(&review, &scene),
        (
            PullRequestNumber::new(1).ok(),
            SourceStatus::Old {
                since: scene.at(FAILED),
                error: unreachable(),
            }
        )
    );
}

#[test]
fn what_was_kept_replaces_nothing_that_a_forge_said_in_this_run() {
    let scene = Scene::new();
    let kept = kept_after_a_delivery(&scene);
    let mut review = run_with_a_checkout(&scene, NEXT_RUN);
    review.handle(
        Input::Delivered(scene.delivery(Vec::new())),
        scene.at(NEXT_RUN + 1),
    );
    let said_in_this_run = known_of_feature_one(&review, &scene);

    review.handle(
        Input::KnownPullRequestsLoaded { known: vec![kept] },
        scene.at(NEXT_RUN + 2),
    );

    assert_eq!(known_of_feature_one(&review, &scene), said_in_this_run);
}

#[test]
fn what_was_kept_of_a_host_that_has_no_forge_here_is_left_out() {
    let scene = Scene::new();
    let kept = kept_after_a_delivery(&scene);
    let another_forge = ForgeHost::new("elsewhere.example").unwrap();
    let mut review = Review::new(ReviewConfig::new([(another_forge, "Elsewhere".to_owned())]));

    let outputs = review.handle(
        Input::KnownPullRequestsLoaded { known: vec![kept] },
        scene.at(NEXT_RUN),
    );

    assert_eq!(outputs, []);
    assert_eq!(review.changes().ids().count(), 0);
}
