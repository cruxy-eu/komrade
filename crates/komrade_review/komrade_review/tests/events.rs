//! Scenarios that hand review the branches of checkouts and the deliveries of forges,
//! and compare the events that come out, and what review asks of its forges.

mod common;

use common::{DEFAULT_BRANCH, HEAD, NEXT_HEAD, Scene};
use komrade_kernel::Repository;
use komrade_review::{
    Answer, AskOutcome, AskedBecause, BranchName, BranchesStated, ChangeHead, ChangeMarks,
    CheckCounts, Checks, CommitId, FeedError, ForgeAsked, ForgeHost, ForgeQuestion, Input,
    KnownPullRequests, KnownSince, LoadedChangeMarks, Looked, Output, Points, PullRequestNews,
    PullRequestNumber, PullRequestSummary, RefreshError, Request, Review, ReviewConfig,
    ReviewEvent, SourceStatus, StatedBranch, Ticket,
};

/// The events among what review returned, in their order.
fn emitted(outputs: Vec<Output>) -> Vec<ReviewEvent> {
    outputs
        .into_iter()
        .filter_map(|output| match output {
            Output::Emit(event) => Some(event),
            _ => None,
        })
        .collect()
}

fn number(number: u64) -> PullRequestNumber {
    PullRequestNumber::new(number).unwrap()
}

fn came(of: u64, known: KnownSince) -> PullRequestNews {
    PullRequestNews::Came {
        number: number(of),
        known,
    }
}

/// What review said of changes that came and that left, and of their pull requests, each with its branch.
fn news(outputs: Vec<Output>) -> Vec<(String, News)> {
    emitted(outputs)
        .into_iter()
        .filter_map(|event| match event {
            ReviewEvent::ChangeAppeared { change, known } => {
                Some((change.branch.to_string(), News::Appeared(known)))
            }
            ReviewEvent::PullRequestChanged { change, news, .. } => {
                Some((change.branch.to_string(), News::PullRequest(news)))
            }
            ReviewEvent::ChangeLeft { change } => Some((change.branch.to_string(), News::Left)),
            _ => None,
        })
        .collect()
}

#[derive(Debug, PartialEq)]
enum News {
    Appeared(KnownSince),
    PullRequest(PullRequestNews),
    Left,
}

/// The event that says the forge of the scene is current as of `minutes`.
fn current_as_of(scene: &Scene, minutes: i64) -> ReviewEvent {
    ReviewEvent::ForgeStatusChanged {
        host: Scene::host(),
        status: SourceStatus::Current {
            at: scene.at(minutes),
        },
    }
}

#[test]
fn a_change_appears_when_a_checkout_has_its_branch_and_when_a_forge_delivers_its_pull_request() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(Scene::config());

    let stated = review.handle(
        scene.stated(0, vec![scene.checkout(&widgets, "feature/one")]),
        scene.at(0),
    );
    let delivered = review.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
            scene.pull_request(&widgets, 2, "feature/theirs", DEFAULT_BRANCH),
        ])),
        scene.at(1),
    );

    assert_eq!(
        emitted(stated),
        [ReviewEvent::ChangeAppeared {
            change: scene.change(&widgets, "feature/one"),
            known: KnownSince::BeforeTheStart,
        }]
    );
    assert_eq!(
        emitted(delivered),
        [
            ReviewEvent::PullRequestChanged {
                change: scene.change(&widgets, "feature/one"),
                news: came(1, KnownSince::BeforeTheStart),
                at: Some(scene.at(0)),
            },
            ReviewEvent::BaseChanged {
                change: scene.change(&widgets, "feature/one"),
                base: BranchName::new(DEFAULT_BRANCH).ok(),
            },
            ReviewEvent::ChangeAppeared {
                change: scene.change(&widgets, "feature/theirs"),
                known: KnownSince::BeforeTheStart,
            },
            current_as_of(&scene, 1),
        ],
        "a pull request with no checkout makes its change known by itself"
    );
}

#[test]
fn the_same_branches_twice_say_nothing_and_an_older_set_is_left_out() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let one = scene.change(&widgets, "feature/one");
    let mut review = Review::new(Scene::config());
    let stated = scene.stated(5, vec![scene.checkout(&widgets, "feature/one")]);

    review.handle(stated.clone(), scene.at(5));
    assert_eq!(review.handle(stated, scene.at(6)), []);
    assert_eq!(
        review.handle(scene.stated(4, Vec::new()), scene.at(7)),
        [],
        "it was stated for an earlier moment than what review holds"
    );

    let newer = review.handle(scene.stated(8, Vec::new()), scene.at(9));
    assert_eq!(emitted(newer), [ReviewEvent::ChangeLeft { change: one }]);
}

#[test]
fn a_checkout_that_goes_while_its_pull_request_stays_says_nothing_and_the_change_leaves_with_both()
{
    let scene = Scene::new();
    let widgets = scene.widgets();
    let one = scene.change(&widgets, "feature/one");
    let mut review = Review::new(Scene::config());
    review.handle(
        scene.stated(0, vec![scene.checkout(&widgets, "feature/one")]),
        scene.at(0),
    );
    review.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/one",
            DEFAULT_BRANCH,
        )])),
        scene.at(1),
    );

    let without_the_checkout = review.handle(scene.stated(2, Vec::new()), scene.at(2));
    assert_eq!(emitted(without_the_checkout), []);
    assert!(
        review.content(&one, ChangeHead::Pushed).is_some(),
        "its forge still has it"
    );

    let merged = review.handle(Input::Delivered(scene.delivery(Vec::new())), scene.at(3));
    assert_eq!(
        emitted(merged),
        [
            ReviewEvent::PullRequestChanged {
                change: one.clone(),
                news: PullRequestNews::Went { number: number(1) },
                at: None,
            },
            ReviewEvent::ChangeLeft {
                change: one.clone()
            },
            current_as_of(&scene, 3),
        ]
    );
    assert_eq!(review.content(&one, ChangeHead::Pushed), None);
}

#[test]
fn a_pull_request_that_is_opened_and_then_merged_comes_and_goes_and_its_change_stays() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let one = scene.change(&widgets, "feature/one");
    let mut review = Review::new(Scene::config());
    review.handle(
        scene.stated(0, vec![scene.checkout(&widgets, "feature/one")]),
        scene.at(0),
    );

    let opened = review.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/one",
            DEFAULT_BRANCH,
        )])),
        scene.at(1),
    );
    assert_eq!(
        emitted(opened),
        [
            ReviewEvent::PullRequestChanged {
                change: one.clone(),
                news: came(1, KnownSince::BeforeTheStart),
                at: Some(scene.at(0)),
            },
            ReviewEvent::BaseChanged {
                change: one.clone(),
                base: BranchName::new(DEFAULT_BRANCH).ok(),
            },
            current_as_of(&scene, 1),
        ]
    );

    let merged = review.handle(Input::Delivered(scene.delivery(Vec::new())), scene.at(2));
    assert_eq!(
        emitted(merged),
        [
            ReviewEvent::PullRequestChanged {
                change: one.clone(),
                news: PullRequestNews::Went { number: number(1) },
                at: None,
            },
            ReviewEvent::BaseChanged {
                change: one.clone(),
                base: None,
            },
            current_as_of(&scene, 2),
        ]
    );
    assert!(
        review.content(&one, ChangeHead::Pushed).is_some(),
        "a checkout still has its branch"
    );
}

#[test]
fn a_push_moves_the_pushed_head_at_the_moment_its_forge_says() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let one = scene.change(&widgets, "feature/one");
    let mut review = Review::new(Scene::config());
    let pushed = PullRequestSummary {
        head_commit: CommitId::new(NEXT_HEAD).unwrap(),
        updated_at: scene.at(7),
        ..scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH)
    };
    review.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/one",
            DEFAULT_BRANCH,
        )])),
        scene.at(0),
    );

    let moved = review.handle(
        Input::Delivered(scene.delivery(vec![pushed.clone()])),
        scene.at(9),
    );
    assert_eq!(
        emitted(moved),
        [
            ReviewEvent::ChangeMoved {
                change: one.clone(),
                head: ChangeHead::Pushed,
                from: CommitId::new(HEAD).ok(),
                commit: CommitId::new(NEXT_HEAD).unwrap(),
                at: scene.at(7),
            },
            ReviewEvent::PullRequestChanged {
                change: one,
                news: PullRequestNews::Edited { number: number(1) },
                at: Some(scene.at(7)),
            },
            current_as_of(&scene, 9),
        ],
        "when is what the forge says, and not when review heard of it"
    );

    let again = review.handle(Input::Delivered(scene.delivery(vec![pushed])), scene.at(10));
    assert_eq!(
        emitted(again),
        [current_as_of(&scene, 10)],
        "the forge is current as of a later moment, and no change moved"
    );
}

#[test]
fn a_checkout_that_states_another_base_changes_the_base_of_a_change_with_no_pull_request() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let two = scene.change(&widgets, "feature/two");
    let mut review = Review::new(Scene::config());
    let started_from = |base: &str| StatedBranch {
        base: BranchName::new(base).ok(),
        ..scene.checkout(&widgets, "feature/two")
    };
    review.handle(
        scene.stated(0, vec![started_from(DEFAULT_BRANCH)]),
        scene.at(0),
    );

    let another_base = review.handle(
        scene.stated(1, vec![started_from("feature/one")]),
        scene.at(1),
    );
    assert_eq!(
        emitted(another_base),
        [ReviewEvent::BaseChanged {
            change: two.clone(),
            base: BranchName::new("feature/one").ok(),
        }]
    );

    // The base of a pull request counts before the one a checkout states.
    let opened = review.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            2,
            "feature/two",
            DEFAULT_BRANCH,
        )])),
        scene.at(2),
    );
    assert!(emitted(opened).contains(&ReviewEvent::BaseChanged {
        change: two,
        base: BranchName::new(DEFAULT_BRANCH).ok(),
    }));
}

#[test]
fn a_forge_that_stops_answering_says_so_once_and_says_when_it_answers_again() {
    let scene = Scene::new();
    let mut review = Review::new(Scene::config());
    let unreachable = FeedError::Unreachable {
        reason: "connection refused".into(),
    };
    let failed = Input::FeedFailed {
        host: Scene::host(),
        error: unreachable.clone(),
    };

    let first = review.handle(failed.clone(), scene.at(3));
    let same = review.handle(failed, scene.at(4));
    let answered = review.handle(Input::Delivered(scene.delivery(Vec::new())), scene.at(5));

    assert_eq!(
        emitted(first),
        [ReviewEvent::ForgeStatusChanged {
            host: Scene::host(),
            status: SourceStatus::Old {
                since: scene.at(3),
                error: unreachable,
            },
        }]
    );
    assert_eq!(emitted(same), [], "it is old since the same moment");
    assert_eq!(emitted(answered), [current_as_of(&scene, 5)]);
}

#[test]
fn a_host_without_a_forge_delivers_nothing() {
    let scene = Scene::new();
    let tools: Repository = "elsewhere.org/acme/tools".parse().unwrap();
    let mut review = Review::new(Scene::config());

    let from_no_forge = review.handle(
        Input::Delivered(komrade_review::Delivery {
            host: ForgeHost::of(&tools),
            pull_requests: vec![scene.pull_request(&tools, 1, "feature/tool", DEFAULT_BRANCH)],
        }),
        scene.at(0),
    );

    assert_eq!(from_no_forge, []);
    assert_eq!(
        review.content(&scene.change(&tools, "feature/tool"), ChangeHead::Pushed),
        None
    );
}

#[test]
fn feeds_work_while_someone_follows() {
    let scene = Scene::new();
    let mut review = Review::new(Scene::config());

    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 1 }, scene.at(0)),
        [Output::FeedWorks {
            host: Scene::host()
        }]
    );
    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 2 }, scene.at(1)),
        []
    );
    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 0 }, scene.at(2)),
        [Output::FeedRests {
            host: Scene::host()
        }]
    );
}

#[test]
fn a_refresh_of_a_repository_asks_its_forge_now_when_its_host_has_one() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let tools: Repository = "elsewhere.org/acme/tools".parse().unwrap();
    let mut review = Review::new(Scene::config());
    review.handle(
        scene.stated(
            0,
            vec![
                scene.checkout(&widgets, "feature/one"),
                scene.checkout(&tools, "feature/tool"),
            ],
        ),
        scene.at(0),
    );
    let of_widgets = Ticket::new(7);
    let of_tools = Ticket::new(8);

    let asked = review.handle(
        Input::Requested {
            id: of_widgets,
            request: Request::Refresh {
                repository: Some(widgets),
            },
        },
        scene.at(1),
    );
    let without_a_forge = review.handle(
        Input::Requested {
            id: of_tools,
            request: Request::Refresh {
                repository: Some(tools),
            },
        },
        scene.at(1),
    );

    assert_eq!(
        asked,
        [
            Output::AskNow {
                host: Scene::host()
            },
            Output::Answer {
                id: of_widgets,
                answer: Answer::Refreshed(Ok(())),
            },
        ]
    );
    assert_eq!(
        without_a_forge,
        [Output::Answer {
            id: of_tools,
            answer: Answer::Refreshed(Ok(())),
        }]
    );
}

#[test]
fn a_refresh_of_everything_asks_every_forge_also_before_one_answered() {
    let scene = Scene::new();
    let elsewhere = ForgeHost::new("elsewhere.org").unwrap();
    let mut review = Review::new(ReviewConfig::new([
        (Scene::host(), "Example".to_owned()),
        (elsewhere.clone(), "Elsewhere".to_owned()),
    ]));
    let id = Ticket::new(1);

    let outputs = review.handle(
        Input::Requested {
            id,
            request: Request::Refresh { repository: None },
        },
        scene.at(0),
    );

    assert_eq!(
        outputs,
        [
            Output::AskNow { host: elsewhere },
            Output::AskNow {
                host: Scene::host()
            },
            Output::Answer {
                id,
                answer: Answer::Refreshed(Ok(())),
            },
        ]
    );
}

#[test]
fn a_repository_is_known_by_a_change_with_no_checkout_too_and_another_one_is_refused() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let gadgets = scene.gadgets();
    let mut review = Review::new(Scene::config());
    review.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/theirs",
            DEFAULT_BRANCH,
        )])),
        scene.at(0),
    );
    let of_widgets = Ticket::new(2);
    let of_gadgets = Ticket::new(3);
    let refresh = |id, repository: &Repository| Input::Requested {
        id,
        request: Request::Refresh {
            repository: Some(repository.clone()),
        },
    };

    let known = review.handle(refresh(of_widgets, &widgets), scene.at(1));
    let unknown = review.handle(refresh(of_gadgets, &gadgets), scene.at(1));

    assert_eq!(
        known,
        [
            Output::AskNow {
                host: Scene::host()
            },
            Output::Answer {
                id: of_widgets,
                answer: Answer::Refreshed(Ok(())),
            },
        ]
    );
    assert_eq!(
        unknown,
        [Output::Answer {
            id: of_gadgets,
            answer: Answer::Refreshed(Err(RefreshError::UnknownRepository {
                repository: gadgets
            })),
        }]
    );
}

/// The source of the scene states, at `minutes`, these branches, and how far it looked.
fn stated_having_looked(scene: &Scene, minutes: i64, looked: Looked, branches: &[&str]) -> Input {
    let checkouts = branches
        .iter()
        .map(|branch| scene.checkout(&scene.widgets(), branch));
    Input::BranchesStated {
        source: Scene::sessions(),
        stated: BranchesStated {
            as_of: scene.at(minutes),
            looked,
            branches: checkouts.collect(),
        },
    }
}

/// A delivery of an open pull request of each of these branches, by its number.
fn delivered(scene: &Scene, pull_requests: &[(u64, &str)]) -> Input {
    let widgets = scene.widgets();
    let pull_requests = pull_requests
        .iter()
        .map(|(number, head)| scene.pull_request(&widgets, *number, head, DEFAULT_BRANCH));
    Input::Delivered(scene.delivery(pull_requests.collect()))
}

/// Review that starts from what the forge said before, as of the start of the scene.
fn started_from(
    scene: &Scene,
    kept: &[(u64, &str)],
    status: SourceStatus,
) -> (Review, Vec<Output>) {
    let widgets = scene.widgets();
    let kept = kept
        .iter()
        .map(|(number, head)| scene.pull_request(&widgets, *number, head, DEFAULT_BRANCH));
    let mut review = Review::new(Scene::config());
    let known = vec![KnownPullRequests::new(Scene::host(), kept, status)];
    let said = review.handle(Input::KnownPullRequestsLoaded { known }, scene.at(1));
    (review, said)
}

fn unreachable() -> FeedError {
    FeedError::Unreachable {
        reason: "connection refused".into(),
    }
}

#[test]
fn a_start_tells_what_was_there_from_what_came_while_no_daemon_ran_and_since() {
    use KnownSince::{BeforeTheStart, ThisRun};

    let scene = Scene::new();
    let current = SourceStatus::Current { at: scene.at(0) };
    let (mut review, loaded) = started_from(&scene, &[(1, "kept")], current);
    let mut hears = |input, minutes| news(review.handle(input, scene.at(minutes)));

    // The source states what it found so far, as it does before its first search is done.
    let nothing_yet = hears(
        stated_having_looked(&scene, 2, Looked::NotEverywhere, &[]),
        2,
    );
    let some = hears(
        stated_having_looked(&scene, 3, Looked::NotEverywhere, &["one"]),
        3,
    );
    let all = hears(
        stated_having_looked(&scene, 4, Looked::Everywhere, &["one", "two"]),
        4,
    );
    let while_off = hears(
        delivered(&scene, &[(1, "kept"), (2, "two"), (3, "theirs")]),
        5,
    );
    let mut known = vec!["one", "two"];
    let mut then = |looked, branch, minutes| {
        known.push(branch);
        let stated = stated_having_looked(&scene, minutes, looked, &known);
        hears(stated, minutes)
    };
    let since = then(Looked::Everywhere, "since", 6);
    // I declare a project: what is found in it was there.
    let declared = then(Looked::NotEverywhere, "declared", 7);
    let found = then(Looked::Everywhere, "found", 8);
    let later = then(Looked::Everywhere, "later", 9);

    let appeared = |branch: &str, known| (branch.to_owned(), News::Appeared(known));
    let with = |branch: &str, of| (branch.to_owned(), News::PullRequest(came(of, ThisRun)));
    assert_eq!(news(loaded), [appeared("kept", BeforeTheStart)]);
    assert_eq!(nothing_yet, []);
    assert_eq!(some, [appeared("one", BeforeTheStart)]);
    assert_eq!(all, [appeared("two", BeforeTheStart)]);
    assert_eq!(
        while_off,
        [
            appeared("theirs", ThisRun),
            with("theirs", 3),
            with("two", 2)
        ]
    );
    assert_eq!(since, [appeared("since", ThisRun)]);
    assert_eq!(declared, [appeared("declared", BeforeTheStart)]);
    assert_eq!(found, [appeared("found", BeforeTheStart)]);
    assert_eq!(later, [appeared("later", ThisRun)]);
}

#[test]
fn a_forge_that_never_delivered_says_first_what_was_there_also_after_it_failed() {
    use KnownSince::{BeforeTheStart, ThisRun};

    let scene = Scene::new();
    let since = scene.at(0);
    let failed = || SourceStatus::Old {
        since,
        error: unreachable(),
    };
    // What each start has of the forge, and since when what it delivers first is known.
    for (kept, status, known) in [
        (vec![], SourceStatus::Waiting, BeforeTheStart),
        (vec![], failed(), BeforeTheStart),
        (vec![], SourceStatus::Current { at: since }, ThisRun),
        (vec![(1, "kept")], failed(), ThisRun),
    ] {
        let (mut review, _) = started_from(&scene, &kept, status.clone());
        let error = unreachable();
        let host = Scene::host();
        review.handle(Input::FeedFailed { host, error }, scene.at(2));

        let first = review.handle(delivered(&scene, &[(2, "two")]), scene.at(3));
        let second = review.handle(delivered(&scene, &[(3, "three")]), scene.at(4));

        let appeared = |said: Vec<Output>| {
            let first = news(said).into_iter().next();
            first.map(|(_, news)| news)
        };
        assert_eq!(appeared(first), Some(News::Appeared(known)), "{status:?}");
        assert_eq!(
            appeared(second),
            Some(News::Appeared(ThisRun)),
            "{status:?}"
        );
    }
}

#[test]
fn a_pull_request_says_what_became_of_it() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let at_first = scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH);
    let checks = |passed, failed, running| CheckCounts {
        passed,
        failed,
        running,
    };
    let with = |checks| PullRequestSummary {
        checks: Checks::Counted(checks),
        ..at_first.clone()
    };
    let pushed = |checks| PullRequestSummary {
        head_commit: CommitId::new(NEXT_HEAD).unwrap(),
        ..with(checks)
    };
    let not_said = PullRequestSummary {
        checks: Checks::NotSaid,
        ..at_first.clone()
    };
    let ended = |checks| PullRequestNews::ChecksEnded {
        number: number(1),
        checks,
    };
    let edited = PullRequestNews::Edited { number: number(1) };

    let mut review = Review::new(Scene::config());
    review.handle(
        Input::Delivered(scene.delivery(vec![at_first.clone()])),
        scene.at(0),
    );
    // In their order, each from the one before.
    for (now, expected) in [
        (with(checks(0, 0, 2)), edited),
        (with(checks(1, 0, 1)), edited),
        (with(checks(2, 0, 0)), ended(checks(2, 0, 0))),
        (with(checks(3, 0, 0)), edited),
        (pushed(checks(0, 0, 2)), edited),
        // One that fails says how they end, and the others that end after it say nothing new.
        (pushed(checks(0, 1, 1)), ended(checks(0, 1, 1))),
        (pushed(checks(1, 1, 0)), edited),
        // It runs again.
        (pushed(checks(1, 0, 1)), edited),
        (pushed(checks(2, 0, 0)), ended(checks(2, 0, 0))),
        // The head moved and its checks ended between two deliveries.
        (with(checks(2, 0, 0)), ended(checks(2, 0, 0))),
        (with(checks(0, 0, 0)), edited),
        (with(checks(2, 0, 0)), ended(checks(2, 0, 0))),
        // Its forge does not say them for a while, which is no news and makes none of what was said before.
        (not_said.clone(), edited),
        (with(checks(2, 0, 0)), edited),
        (not_said.clone(), edited),
        (with(checks(1, 0, 1)), edited),
        (not_said.clone(), edited),
        (with(checks(2, 0, 0)), ended(checks(2, 0, 0))),
        (not_said, edited),
        (pushed(checks(2, 0, 0)), ended(checks(2, 0, 0))),
    ] {
        let delivery = Input::Delivered(scene.delivery(vec![now.clone()]));
        let said = news(review.handle(delivery, scene.at(1)));
        let expected = ("feature/one".to_owned(), News::PullRequest(expected));
        assert_eq!(said, [expected], "{:?} of {}", now.checks, now.number);
    }
}

#[test]
fn of_two_pull_requests_of_one_branch_each_comes_and_goes_by_itself() {
    let scene = Scene::new();
    let mut review = Review::new(Scene::config());
    let mut open = |numbers: &[u64], minutes| {
        let pull_requests: Vec<_> = numbers.iter().map(|it| (*it, "feature/one")).collect();
        let said = news(review.handle(delivered(&scene, &pull_requests), scene.at(minutes)));
        said.into_iter().map(|(_, news)| news).collect::<Vec<_>>()
    };
    let came = |of| News::PullRequest(came(of, KnownSince::ThisRun));
    let went = |of| News::PullRequest(PullRequestNews::Went { number: number(of) });

    open(&[5], 0);
    // The one with the lowest number is the change's, and the other one is news all the same.
    assert_eq!(open(&[5, 9], 1), [came(9)]);
    assert_eq!(open(&[9], 2), [went(5)], "the other one was there before");
    assert_eq!(open(&[10], 3), [went(9), came(10)]);
}

#[test]
fn a_change_has_not_left_while_its_checkout_may_not_have_been_found_yet() {
    use Looked::{Everywhere, NotEverywhere};

    let scene = Scene::new();
    let went = |branch: &str, of| {
        let went = PullRequestNews::Went { number: number(of) };
        (branch.to_owned(), News::PullRequest(went))
    };
    let left = |branch: &str| (branch.to_owned(), News::Left);
    let current = SourceStatus::Current { at: scene.at(0) };
    let kept = [(1, "gone"), (2, "still-here"), (3, "theirs")];
    let (mut review, _) = started_from(&scene, &kept, current);
    let mut hears = |input, minutes| news(review.handle(input, scene.at(minutes)));

    // Two were merged while no daemon ran, and the forge says so before the first search is done.
    let nothing_yet = hears(stated_having_looked(&scene, 1, NotEverywhere, &[]), 1);
    let delivered_first = hears(delivered(&scene, &[(3, "theirs")]), 2);
    let searched = hears(
        stated_having_looked(&scene, 3, Everywhere, &["still-here"]),
        3,
    );
    // A colleague's, which I never checked out.
    let theirs = hears(delivered(&scene, &[]), 4);
    let removed = hears(stated_having_looked(&scene, 5, Everywhere, &[]), 5);

    assert_eq!(nothing_yet, []);
    assert_eq!(delivered_first, [went("gone", 1), went("still-here", 2)]);
    assert_eq!(searched, [left("gone")], "the other one never left");
    assert_eq!(theirs, [went("theirs", 3), left("theirs")]);
    assert_eq!(removed, [left("still-here")]);
}

#[test]
fn a_head_that_a_change_has_for_the_first_time_moved_from_none() {
    let scene = Scene::new();
    let current = SourceStatus::Current { at: scene.at(0) };
    let (mut review, _) = started_from(&scene, &[(1, "kept")], current);
    let mut moved_from = |commit, minutes| {
        let checkout = scene.checkout_at(&scene.widgets(), "kept", DEFAULT_BRANCH, commit, minutes);
        let said = review.handle(scene.stated(minutes, vec![checkout]), scene.at(minutes));
        let from = emitted(said).into_iter().find_map(|event| match event {
            ReviewEvent::ChangeMoved {
                head: ChangeHead::Local,
                from,
                ..
            } => Some(from),
            _ => None,
        });
        from.expect("its local head is another one")
    };

    assert_eq!(moved_from(HEAD, 2), None);
    assert_eq!(moved_from(NEXT_HEAD, 3), CommitId::new(HEAD).ok());
}

#[test]
fn a_question_to_a_forge_is_handed_on_as_it_was_said_and_nothing_follows_from_it() {
    const DAY: i64 = 24 * 60;
    let scene = Scene::new();
    // No forge has pull requests of it, so the days alone count.
    let without_a_forge = "elsewhere.example/acme/widgets".parse().unwrap();
    let gone = scene.change(&without_a_forge, "feature/gone");
    let long_ago = scene.at(-DAY * (ReviewConfig::KEEP_MARKS_DAYS - 1));
    let read_at = CommitId::new(HEAD).unwrap();
    let mut review = Review::new(Scene::config());
    let marks = vec![ChangeMarks::new(
        gone.clone(),
        Some(read_at),
        Some(long_ago),
    )];
    review.handle(
        Input::ChangeMarksLoaded(LoadedChangeMarks {
            marks,
            not_read: Vec::new(),
        }),
        scene.at(0),
    );
    review.handle(scene.stated(0, Vec::new()), scene.at(0));
    let delivery = scene.delivery(Vec::new());
    review.handle(Input::Delivered(delivery), scene.at(0));
    let asked = ForgeAsked {
        host: Scene::host(),
        question: ForgeQuestion::PullRequests,
        because: AskedBecause::ToldToAsk,
        took: chrono::TimeDelta::milliseconds(412),
        outcome: AskOutcome::Answered {
            points: Some(Points {
                cost: 1,
                remaining: 4943,
                limit: 5000,
                resets_at: scene.at(60),
            }),
        },
    };

    let once_the_marks_are_too_old = scene.at(2 * DAY);
    let outputs = review.handle(Input::ForgeAsked(asked.clone()), once_the_marks_are_too_old);
    let next = review.handle(
        Input::FollowersChanged { followers: 0 },
        once_the_marks_are_too_old,
    );

    assert_eq!(outputs, [Output::Emit(ReviewEvent::ForgeAsked(asked))]);
    assert_eq!(
        next,
        [Output::RemoveChangeMarks(gone)],
        "any other input lets go of them"
    );
}

#[test]
fn a_change_that_comes_while_one_place_cannot_be_read_is_news_and_one_that_is_missing_has_not_left()
{
    use KnownSince::{BeforeTheStart, ThisRun};
    use Looked::{Everywhere, NotEverywhere, WhereItCould};

    let scene = Scene::new();
    let current = SourceStatus::Current { at: scene.at(0) };
    let (mut review, _) = started_from(&scene, &[], current);
    let mut hears = |minutes, looked, branches: &[&str]| {
        let stated = stated_having_looked(&scene, minutes, looked, branches);
        news(review.handle(stated, scene.at(minutes)))
    };
    let appeared = |branch: &str, known| (branch.to_owned(), News::Appeared(known));

    hears(1, NotEverywhere, &["old"]);
    let over = hears(2, WhereItCould, &["old", "found"]);
    let came = hears(3, WhereItCould, &["old", "found", "mine"]);
    let missing = hears(4, WhereItCould, &["old", "mine"]);
    // Its disk is back.
    let back = hears(5, Everywhere, &["old", "mine", "on-the-disk"]);
    let since = hears(6, Everywhere, &["old", "mine", "on-the-disk", "later"]);

    assert_eq!(over, [appeared("found", BeforeTheStart)]);
    assert_eq!(came, [appeared("mine", ThisRun)]);
    assert_eq!(missing, []);
    let left = ("found".to_owned(), News::Left);
    assert_eq!(back, [appeared("on-the-disk", BeforeTheStart), left]);
    assert_eq!(since, [appeared("later", ThisRun)]);
}
