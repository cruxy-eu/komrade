//! Scenarios about a forge that I switched off: review asks it nothing and shows what it last said.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use common::{DEFAULT_BRANCH, HEAD, Scene};
use komrade_review::{
    Answer, BranchName, ChangeHead, ChangeId, CheckedPullRequest, CommitId, FeedError, FetchFrom,
    ForgeSwitch, Input, MergedAt, Output, Request, Review, SourceStatus, Ticket,
};

fn switched(switch: ForgeSwitch) -> Input {
    Input::ForgeSwitched {
        host: Scene::host(),
        switch,
    }
}

fn requested(id: u64, request: Request) -> Input {
    Input::Requested {
        id: Ticket::new(id),
        request,
    }
}

fn is_a_question(output: &Output) -> bool {
    match output {
        Output::AskNow { .. }
        | Output::FeedWorks { .. }
        | Output::AskMergedFrom { .. }
        | Output::ReadContent { .. } => true,
        Output::LookAt { pull_requests, .. } => !pull_requests.is_empty(),
        Output::Fetch { from, .. } => *from == FetchFrom::Anywhere,
        _ => false,
    }
}

/// Review that is followed, whose forge delivered an open pull request of the change it returns.
fn followed(scene: &Scene) -> (Review, ChangeId) {
    let widgets = scene.widgets();
    let mut review = Review::new(Scene::config());
    review.handle(Input::FollowersChanged { followers: 1 }, scene.at(0));
    let open = scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH);
    review.handle(Input::Delivered(scene.delivery(vec![open])), scene.at(1));
    (review, scene.change(&widgets, "feature/one"))
}

fn status(review: &Review) -> SourceStatus {
    review.changes().forges().next().expect("a forge").status
}

#[test]
fn a_forge_that_is_off_is_asked_nothing_whoever_looks_and_what_it_said_stays() {
    let scene = Scene::new();
    let (mut review, change) = followed(&scene);

    let mut said = review.handle(switched(ForgeSwitch::Off), scene.at(2));

    let host = Scene::host();
    assert!(said.contains(&Output::FeedRests { host }));
    let off = SourceStatus::Old {
        since: scene.at(1),
        error: FeedError::SwitchedOff,
    };
    assert_eq!(status(&review), off);
    let kept = said
        .iter()
        .any(|it| matches!(it, Output::SaveKnownPullRequests(_)));
    assert!(!kept, "it is no answer of the forge");
    for input in [
        Input::FollowersChanged { followers: 0 },
        Input::FollowersChanged { followers: 1 },
        Input::BringUpToDate,
        requested(1, Request::Refresh { repository: None }),
        Input::ChangeFollowersChanged {
            change: change.clone(),
            unread: ChangeHead::Pushed,
            followers: 1,
        },
        scene.stated(3, vec![scene.checkout(&scene.widgets(), "feature/two")]),
    ] {
        said.extend(review.handle(input, scene.at(3)));
    }

    let asked: Vec<&Output> = said.iter().filter(|it| is_a_question(it)).collect();
    assert_eq!(asked, Vec::<&Output>::new());
    let content = review.content(&change, ChangeHead::Pushed);
    assert!(content.expect("known").summary.pull_request.is_some());
}

#[test]
fn whoever_needs_to_know_hears_at_once_that_the_forge_is_off() {
    let scene = Scene::new();
    let (mut review, change) = followed(&scene);
    review.handle(switched(ForgeSwitch::Off), scene.at(2));

    let checked = review.handle(
        requested(
            1,
            Request::CheckPullRequests {
                branches: vec![change.clone()],
            },
        ),
        scene.at(3),
    );
    let asked = Input::MergedAtAsked {
        id: Ticket::new(2),
        change,
        commit: CommitId::new(HEAD).unwrap(),
    };
    let whether_merged = review.handle(asked, scene.at(3));

    let error = FeedError::SwitchedOff;
    let answer = checked.iter().find_map(|output| match output {
        Output::Answer {
            answer: Answer::PullRequestsChecked(checked),
            ..
        } => Some(checked[0].pull_request.clone()),
        _ => None,
    });
    let not_answered = CheckedPullRequest::NotAnswered {
        error: error.clone(),
    };
    assert_eq!(answer, Some(not_answered));
    assert_eq!(
        whether_merged,
        [Output::AnswerMergedAt {
            id: Ticket::new(2),
            answer: MergedAt::NotAnswered { error },
        }]
    );
}

#[test]
fn a_forge_that_is_on_again_is_asked_at_once_and_goes_on_resting_when_nobody_follows() {
    let scene = Scene::new();
    let (mut review, change) = followed(&scene);
    review.handle(switched(ForgeSwitch::Off), scene.at(2));
    review.handle(
        Input::ChangeFollowersChanged {
            change: change.clone(),
            unread: ChangeHead::Pushed,
            followers: 1,
        },
        scene.at(3),
    );
    review.handle(
        Input::FetchFailed {
            change,
            which: ChangeHead::Pushed,
            against: BranchName::new("main").unwrap(),
            head: CommitId::new(HEAD).unwrap(),
            error: komrade_review::FetchError::SwitchedOff,
        },
        scene.at(3),
    );

    let on = review.handle(switched(ForgeSwitch::On), scene.at(4));

    let host = Scene::host();
    assert!(on.contains(&Output::FeedWorks { host }));
    assert!(on.iter().any(|it| matches!(
        it,
        Output::Fetch {
            from: FetchFrom::Anywhere,
            ..
        }
    )));
    assert_eq!(status(&review), SourceStatus::Current { at: scene.at(1) });
    assert_eq!(review.handle(switched(ForgeSwitch::On), scene.at(5)), []);

    review.handle(Input::FollowersChanged { followers: 0 }, scene.at(6));
    review.handle(switched(ForgeSwitch::Off), scene.at(6));
    let at_rest = review.handle(switched(ForgeSwitch::On), scene.at(7));
    let host = Scene::host();
    assert!(!at_rest.contains(&Output::FeedWorks { host: host.clone() }));
    let asks = Output::AskNow { host: host.clone() };
    assert_eq!(at_rest.iter().filter(|it| **it == asks).count(), 1);

    let off = review.handle(switched(ForgeSwitch::Off), scene.at(8));
    assert!(
        off.contains(&Output::FeedRests { host }),
        "what it was asked once goes no further: {off:?}"
    );
}
