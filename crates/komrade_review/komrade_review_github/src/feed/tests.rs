//! Scenarios that hand the feed what it is told and what GitHub answers, and compare what it asks and delivers.

use chrono::{TimeDelta, TimeZone};
use komrade_github::{
    CommitChecks, Cursor, ListPage, MergedPullRequest, RepositoryName, UnmergedPullRequest,
};
use komrade_review::{
    BranchName, CheckCounts, Checks, CommitId, FetchSource, PullRequestNumber, PullRequestSummary,
    Unmerged, UnmergedState,
};

use super::*;

/// The commit every pull request is at.
const HEAD: &str = "1111111111111111111111111111111111111111";

/// The cursors GitHub names the second page of each list by.
const MORE_OPENED: &str = "b3BlbmVkOjI=";
const MORE_ASKING: &str = "YXNraW5nOjI=";

/// GitHub as the scenarios have it: two repositories, and the answers it gives about their pull requests.
struct GitHub {
    start: Timestamp,
}

impl GitHub {
    fn new() -> Self {
        Self {
            start: chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap(),
        }
    }

    /// The moment `minutes` after the scenario started, at 09:00 UTC.
    fn at(&self, minutes: i64) -> Timestamp {
        self.start + TimeDelta::minutes(minutes)
    }

    fn host(&self) -> ForgeHost {
        ForgeHost::new("github.com").unwrap()
    }

    fn widgets(&self) -> RepositoryName {
        RepositoryName {
            owner: "acme".into(),
            name: "widgets".into(),
        }
    }

    fn gadgets(&self) -> RepositoryName {
        RepositoryName {
            owner: "acme".into(),
            name: "gadgets".into(),
        }
    }

    /// An open pull request of `repository`, from `feature/<number>` into `main`, at [`HEAD`], with no check.
    fn pull_request(&self, repository: &RepositoryName, number: u64) -> OpenPullRequest {
        OpenPullRequest {
            repository: repository.clone(),
            number,
            title: format!("change {number}"),
            author: "someone".into(),
            draft: false,
            head: format!("feature/{number}"),
            head_commit: HEAD.into(),
            base: "main".into(),
            from_fork: false,
            updated_at: self.start,
            url: format!("https://github.com/{repository}/pull/{number}"),
            clone_url: format!("https://github.com/{repository}.git"),
            checks: Some(CommitChecks::default()),
            stack: None,
        }
    }

    /// What review is handed of [`pull_request`](Self::pull_request).
    fn summary(
        &self,
        repository: &RepositoryName,
        number: u64,
        concern: Concern,
    ) -> PullRequestSummary {
        PullRequestSummary {
            repository: format!("github.com/{repository}").parse().unwrap(),
            number: PullRequestNumber::new(number).unwrap(),
            title: format!("change {number}"),
            author: "someone".into(),
            draft: false,
            head: BranchName::new(&format!("feature/{number}")).unwrap(),
            head_commit: CommitId::new(HEAD).unwrap(),
            base: BranchName::new("main").unwrap(),
            from_fork: false,
            checks: Checks::default(),
            updated_at: self.start,
            url: format!("https://github.com/{repository}/pull/{number}"),
            concern: Some(concern),
            fetch: FetchSource {
                address: format!("https://github.com/{repository}.git"),
                head_ref: format!("refs/pull/{number}/head"),
            },
            stack: None,
        }
    }

    /// The numbers and concerns of what a delivery holds, in its order.
    fn delivered(&self, effects: &[Effect]) -> Vec<(u64, Option<Concern>)> {
        match effects {
            [Effect::Deliver(delivery)] => delivery
                .pull_requests
                .iter()
                .map(|pull_request| (pull_request.number.get(), pull_request.concern))
                .collect(),
            other => panic!("the round ends with one delivery: {other:?}"),
        }
    }
}

/// A list that ends with this page.
fn the_whole_list(pull_requests: Vec<OpenPullRequest>) -> Option<ListPage> {
    Some(ListPage {
        pull_requests,
        next: None,
    })
}

/// The question a round starts with: the first page of both lists, a whole page of each.
fn first_question(number: u64, because: AskedBecause) -> Effect {
    let first_page = Page {
        first: PAGE_SIZE,
        after: None,
    };
    Effect::Ask(Question {
        number,
        pages: Pages {
            opened: Some(first_page.clone()),
            asking_review: Some(first_page),
        },
        because,
    })
}

#[test]
fn a_feed_that_starts_to_work_asks_for_both_lists_and_delivers_the_whole_set() {
    let github = GitHub::new();
    let widgets = github.widgets();
    let gadgets = github.gadgets();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));

    assert_eq!(
        feed.handle(Event::Work, github.at(0)),
        [first_question(1, AskedBecause::BeganToWork)]
    );

    let with_checks = OpenPullRequest {
        checks: Some(CommitChecks {
            passed: 3,
            failed: 1,
            running: 2,
        }),
        ..github.pull_request(&widgets, 4)
    };
    let without_checks = OpenPullRequest {
        checks: None,
        ..github.pull_request(&gadgets, 9)
    };
    let answered = feed.handle(
        Event::Answered {
            question: 1,
            answer: Ok(FoundPullRequests {
                opened: the_whole_list(vec![with_checks]),
                asking_review: the_whole_list(vec![without_checks]),
            }),
        },
        github.at(0),
    );

    assert_eq!(
        answered,
        [Effect::Deliver(Delivery {
            host: github.host(),
            pull_requests: vec![
                PullRequestSummary {
                    checks: Checks::Counted(CheckCounts {
                        passed: 3,
                        failed: 1,
                        running: 2,
                    }),
                    ..github.summary(&widgets, 4, Concern::OpenedByMe)
                },
                PullRequestSummary {
                    checks: Checks::NotSaid,
                    ..github.summary(&gadgets, 9, Concern::AsksMyReview)
                },
            ],
        })]
    );
}

#[test]
fn a_pull_request_that_i_opened_and_that_asks_for_my_review_is_mine() {
    let github = GitHub::new();
    let widgets = github.widgets();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));
    feed.handle(Event::Work, github.at(0));

    let answered = feed.handle(
        Event::Answered {
            question: 1,
            answer: Ok(FoundPullRequests {
                opened: the_whole_list(vec![github.pull_request(&widgets, 4)]),
                asking_review: the_whole_list(vec![
                    github.pull_request(&widgets, 4),
                    github.pull_request(&widgets, 5),
                ]),
            }),
        },
        github.at(0),
    );

    assert_eq!(
        github.delivered(&answered),
        [
            (4, Some(Concern::OpenedByMe)),
            (5, Some(Concern::AsksMyReview))
        ]
    );
}

#[test]
fn a_list_that_goes_on_is_asked_for_page_after_page_and_the_other_one_is_not_asked_for_again() {
    let github = GitHub::new();
    let widgets = github.widgets();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));
    feed.handle(Event::Work, github.at(0));

    let goes_on = feed.handle(
        Event::Answered {
            question: 1,
            answer: Ok(FoundPullRequests {
                opened: Some(ListPage {
                    pull_requests: vec![github.pull_request(&widgets, 1)],
                    next: Some(Cursor::new(MORE_OPENED)),
                }),
                asking_review: the_whole_list(vec![github.pull_request(&widgets, 9)]),
            }),
        },
        github.at(0),
    );
    assert_eq!(
        goes_on,
        [Effect::Ask(Question {
            number: 2,
            pages: Pages {
                opened: Some(Page {
                    first: PAGE_SIZE,
                    after: Some(Cursor::new(MORE_OPENED)),
                }),
                asking_review: None,
            },
            because: AskedBecause::BeganToWork,
        })]
    );

    let ended = feed.handle(
        Event::Answered {
            question: 2,
            answer: Ok(FoundPullRequests {
                opened: the_whole_list(vec![github.pull_request(&widgets, 2)]),
                asking_review: None,
            }),
        },
        github.at(0),
    );
    assert_eq!(
        github.delivered(&ended),
        [
            (1, Some(Concern::OpenedByMe)),
            (2, Some(Concern::OpenedByMe)),
            (9, Some(Concern::AsksMyReview)),
        ]
    );
}

#[test]
fn no_more_pull_requests_are_read_than_the_limit_and_mine_come_first() {
    const LIMIT: u32 = 3;
    let github = GitHub::new();
    let widgets = github.widgets();
    let mut feed = Feed::new(GitHubFeedConfig {
        pull_request_limit: LIMIT,
        ..GitHubFeedConfig::new(github.host())
    });

    let asked = feed.handle(Event::Work, github.at(0));
    let up_to_the_limit = Page {
        first: LIMIT,
        after: None,
    };
    assert_eq!(
        asked,
        [Effect::Ask(Question {
            number: 1,
            pages: Pages {
                opened: Some(up_to_the_limit.clone()),
                asking_review: Some(up_to_the_limit),
            },
            because: AskedBecause::BeganToWork,
        })]
    );

    let both_go_on = feed.handle(
        Event::Answered {
            question: 1,
            answer: Ok(FoundPullRequests {
                opened: Some(ListPage {
                    pull_requests: vec![
                        github.pull_request(&widgets, 1),
                        github.pull_request(&widgets, 2),
                    ],
                    next: Some(Cursor::new(MORE_OPENED)),
                }),
                asking_review: Some(ListPage {
                    pull_requests: vec![github.pull_request(&widgets, 8)],
                    next: Some(Cursor::new(MORE_ASKING)),
                }),
            }),
        },
        github.at(0),
    );
    assert_eq!(
        both_go_on,
        [Effect::Ask(Question {
            number: 2,
            pages: Pages {
                opened: Some(Page {
                    first: 1,
                    after: Some(Cursor::new(MORE_OPENED)),
                }),
                asking_review: None,
            },
            because: AskedBecause::BeganToWork,
        })],
        "one more of mine fits, and three are read already"
    );

    let ended = feed.handle(
        Event::Answered {
            question: 2,
            answer: Ok(FoundPullRequests {
                opened: Some(ListPage {
                    pull_requests: vec![github.pull_request(&widgets, 3)],
                    next: Some(Cursor::new(MORE_OPENED)),
                }),
                asking_review: None,
            }),
        },
        github.at(0),
    );
    assert_eq!(
        github.delivered(&ended),
        [
            (1, Some(Concern::OpenedByMe)),
            (2, Some(Concern::OpenedByMe)),
            (3, Some(Concern::OpenedByMe)),
        ]
    );
}

#[test]
fn a_feed_asks_when_it_starts_to_work_and_when_it_is_asked_now_and_never_twice_at_once() {
    let github = GitHub::new();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));
    let nothing = || FoundPullRequests {
        opened: the_whole_list(Vec::new()),
        asking_review: the_whole_list(Vec::new()),
    };

    assert_eq!(
        feed.handle(Event::Work, github.at(0)),
        [first_question(1, AskedBecause::BeganToWork)]
    );
    assert_eq!(
        feed.handle(Event::AskNow, github.at(0)),
        [],
        "the round that is asking is as current as GitHub allows"
    );
    feed.handle(
        Event::Answered {
            question: 1,
            answer: Ok(nothing()),
        },
        github.at(0),
    );

    assert_eq!(feed.handle(Event::Work, github.at(1)), []);
    assert_eq!(
        feed.handle(Event::AskNow, github.at(2)),
        [first_question(2, AskedBecause::ToldToAsk)]
    );
    feed.handle(
        Event::Answered {
            question: 2,
            answer: Ok(nothing()),
        },
        github.at(2),
    );

    feed.handle(Event::Rest, github.at(3));
    assert_eq!(
        feed.handle(Event::Work, github.at(4)),
        [first_question(3, AskedBecause::BeganToWork)]
    );
}

#[test]
fn a_feed_that_is_told_to_rest_gives_up_its_round_and_takes_no_answer_of_it() {
    let github = GitHub::new();
    let widgets = github.widgets();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));
    let one_of_mine = || FoundPullRequests {
        opened: the_whole_list(vec![github.pull_request(&widgets, 4)]),
        asking_review: the_whole_list(Vec::new()),
    };
    feed.handle(Event::Work, github.at(0));

    feed.handle(Event::Rest, github.at(1));
    let answered_too_late = feed.handle(
        Event::Answered {
            question: 1,
            answer: Ok(one_of_mine()),
        },
        github.at(1),
    );
    assert_eq!(answered_too_late, []);

    assert_eq!(
        feed.handle(Event::Work, github.at(2)),
        [first_question(2, AskedBecause::BeganToWork)]
    );
    let of_the_round_before = feed.handle(
        Event::Answered {
            question: 1,
            answer: Ok(one_of_mine()),
        },
        github.at(2),
    );
    assert_eq!(of_the_round_before, []);
    let of_this_round = feed.handle(
        Event::Answered {
            question: 2,
            answer: Ok(one_of_mine()),
        },
        github.at(2),
    );
    assert_eq!(
        github.delivered(&of_this_round),
        [(4, Some(Concern::OpenedByMe))]
    );
}

#[test]
fn github_asking_to_wait_ends_the_round_and_nothing_is_asked_until_that_moment() {
    let github = GitHub::new();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));
    let until = github.at(30);
    feed.handle(Event::Work, github.at(5));

    let refused = feed.handle(
        Event::Answered {
            question: 1,
            answer: Err(AskError::AskedToWait { until }),
        },
        github.at(5),
    );
    assert_eq!(refused, [Effect::Fail(FeedError::AskedToWait { until })]);

    assert_eq!(
        feed.handle(Event::AskNow, github.at(29)),
        [Effect::Fail(FeedError::AskedToWait { until })]
    );
    assert_eq!(
        feed.handle(Event::AskNow, github.at(30)),
        [first_question(2, AskedBecause::ToldToAsk)]
    );
}

#[test]
fn a_failure_ends_the_round_in_review_s_words_and_the_next_event_asks_again() {
    let github = GitHub::new();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));
    feed.handle(Event::Work, github.at(0));

    let not_signed_in = feed.handle(
        Event::Answered {
            question: 1,
            answer: Err(AskError::NotSignedIn),
        },
        github.at(0),
    );
    assert_eq!(not_signed_in, [Effect::Fail(FeedError::NotSignedIn)]);

    assert_eq!(
        feed.handle(Event::AskNow, github.at(1)),
        [first_question(2, AskedBecause::ToldToAsk)]
    );
    let unreachable = feed.handle(
        Event::Answered {
            question: 2,
            answer: Err(AskError::Unreachable {
                reason: "no connection to GitHub".into(),
            }),
        },
        github.at(1),
    );
    assert_eq!(
        unreachable,
        [Effect::Fail(FeedError::Unreachable {
            reason: "no connection to GitHub".into(),
        })]
    );
}

#[test]
fn a_feed_whose_limit_is_none_asks_nothing_and_delivers_nothing() {
    let github = GitHub::new();
    let mut feed = Feed::new(GitHubFeedConfig {
        pull_request_limit: 0,
        ..GitHubFeedConfig::new(github.host())
    });

    assert_eq!(
        feed.handle(Event::Work, github.at(0)),
        [Effect::Deliver(Delivery {
            host: github.host(),
            pull_requests: Vec::new(),
        })]
    );
}

/// The pull requests of widgets with these numbers, as the set that someone looks at.
fn looking_at(github: &GitHub, numbers: &[u64]) -> Event {
    Event::LookAt(
        numbers
            .iter()
            .map(|number| {
                github
                    .summary(&github.widgets(), *number, Concern::OpenedByMe)
                    .id()
            })
            .collect(),
    )
}

#[test]
fn a_pull_request_that_someone_starts_to_look_at_starts_a_round_unless_one_is_asking() {
    let github = GitHub::new();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));
    let nothing = || FoundPullRequests {
        opened: the_whole_list(Vec::new()),
        asking_review: the_whole_list(Vec::new()),
    };
    assert_eq!(
        feed.handle(Event::Work, github.at(0)),
        [first_question(1, AskedBecause::BeganToWork)]
    );

    assert_eq!(
        feed.handle(looking_at(&github, &[4]), github.at(0)),
        [],
        "the round that is asking brings that pull request with every other one"
    );
    feed.handle(
        Event::Answered {
            question: 1,
            answer: Ok(nothing()),
        },
        github.at(0),
    );

    assert_eq!(
        feed.handle(looking_at(&github, &[4, 5]), github.at(1)),
        [first_question(2, AskedBecause::PullRequestLookedAt)]
    );
    feed.handle(
        Event::Answered {
            question: 2,
            answer: Ok(nothing()),
        },
        github.at(1),
    );
    assert_eq!(
        feed.handle(looking_at(&github, &[4, 5]), github.at(2)),
        [],
        "the same set twice changes nothing"
    );
    assert_eq!(
        feed.handle(looking_at(&github, &[5]), github.at(2)),
        [],
        "nobody starts to look at anything when a pull request leaves the set"
    );
    assert_eq!(feed.handle(looking_at(&github, &[]), github.at(2)), []);
    assert_eq!(
        feed.handle(looking_at(&github, &[5]), github.at(3)),
        [first_question(3, AskedBecause::PullRequestLookedAt)],
        "a pull request that someone looks at again joins again"
    );
}

#[test]
fn a_review_screen_asks_github_also_while_the_feed_rests_and_not_while_github_asked_to_wait() {
    let github = GitHub::new();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));

    assert_eq!(
        feed.handle(looking_at(&github, &[4]), github.at(0)),
        [first_question(1, AskedBecause::PullRequestLookedAt)]
    );
    let until = github.at(10);
    feed.handle(
        Event::Answered {
            question: 1,
            answer: Err(AskError::AskedToWait { until }),
        },
        github.at(0),
    );

    assert_eq!(
        feed.handle(looking_at(&github, &[4, 5]), github.at(5)),
        [Effect::Fail(FeedError::AskedToWait { until })]
    );
    assert_eq!(
        feed.handle(looking_at(&github, &[4, 5, 6]), github.at(10)),
        [first_question(2, AskedBecause::PullRequestLookedAt)]
    );
}

/// The change of `branch` of `acme/widgets`.
fn change(branch: &str) -> ChangeId {
    ChangeId {
        repository: "github.com/acme/widgets".parse().unwrap(),
        branch: BranchName::new(branch).unwrap(),
    }
}

/// Both lists, whole, with `opened` on the first one, as the answer to `question`.
fn lists(question: u64, opened: Vec<OpenPullRequest>) -> Event {
    Event::Answered {
        question,
        answer: Ok(FoundPullRequests {
            opened: the_whole_list(opened),
            asking_review: the_whole_list(Vec::new()),
        }),
    }
}

/// The branches that the effects ask after, and the number of that question.
fn asks_after(effects: &[Effect]) -> Option<(u64, Vec<String>)> {
    effects.iter().find_map(|effect| match effect {
        Effect::AskForMerges {
            question, branches, ..
        } => Some((
            *question,
            branches.iter().map(|it| it.branch.clone()).collect(),
        )),
        _ => None,
    })
}

#[test]
fn a_round_ends_with_one_question_about_the_branches_that_have_no_open_pull_request() {
    let github = GitHub::new();
    let widgets = github.widgets();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));
    let branches = BTreeSet::from([change("feature/4"), change("feature/5")]);

    assert_eq!(
        feed.handle(Event::LookForMerges(branches), github.at(0)),
        [],
        "a feed that rests asks nothing"
    );
    feed.handle(Event::Work, github.at(0));
    let delivered = feed.handle(
        lists(1, vec![github.pull_request(&widgets, 4)]),
        github.at(0),
    );

    assert!(matches!(delivered[0], Effect::Deliver(_)));
    assert_eq!(asks_after(&delivered), Some((2, vec!["feature/5".into()])));
    let closed = |number: u64| UnmergedPullRequest {
        number,
        draft: false,
        title: "try another login".into(),
        base: "main".into(),
        url: format!("https://github.com/acme/widgets/pull/{number}"),
    };

    let answered = feed.handle(
        Event::MergesAnswered {
            question: 2,
            answer: Ok(vec![MergedBranch {
                branch: HeadBranch {
                    repository: widgets,
                    branch: "feature/5".into(),
                },
                pull_requests: vec![MergedPullRequest {
                    number: 5,
                    head_commit: HEAD.into(),
                    merged_at: github.at(-1),
                    title: "add login".into(),
                    base: "main".into(),
                    url: "https://github.com/acme/widgets/pull/5".into(),
                }],
                open: Vec::new(),
                closed: vec![closed(2), closed(3)],
            }]),
        },
        github.at(0),
    );

    assert_eq!(
        answered,
        [Effect::DeliverMerges(MergesFound {
            host: github.host(),
            branches: vec![komrade_review::MergedBranch {
                change: change("feature/5"),
                pull_requests: vec![komrade_review::MergedPullRequest {
                    number: PullRequestNumber::new(5).unwrap(),
                    head: CommitId::new(HEAD).unwrap(),
                    at: github.at(-1),
                    details: Some(komrade_review::MergedDetails {
                        title: "add login".into(),
                        base: BranchName::new("main").unwrap(),
                        url: "https://github.com/acme/widgets/pull/5".into(),
                    }),
                }],
                unmerged: Some(Unmerged {
                    number: PullRequestNumber::new(3).unwrap(),
                    state: UnmergedState::Closed,
                    title: "try another login".into(),
                    base: BranchName::new("main").unwrap(),
                    url: "https://github.com/acme/widgets/pull/3".into(),
                }),
            }],
        })]
    );
}

#[test]
fn a_branch_that_joins_is_asked_after_alone_and_many_are_asked_after_in_turns() {
    let github = GitHub::new();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));
    feed.handle(Event::Work, github.at(0));
    let nothing_to_look_for = feed.handle(lists(1, Vec::new()), github.at(0));
    assert_eq!(asks_after(&nothing_to_look_for), None);

    let first = BTreeSet::from([change("a")]);
    let joined = feed.handle(Event::LookForMerges(first.clone()), github.at(1));
    assert_eq!(asks_after(&joined), Some((2, vec!["a".into()])));

    let many: BTreeSet<ChangeId> = (0..=BRANCHES_PER_QUESTION)
        .map(|number| change(&format!("b{number:02}")))
        .chain(first)
        .collect();
    let while_asking = feed.handle(Event::LookForMerges(many), github.at(1));
    assert_eq!(while_asking, [], "one question at a time");
    let answered = |question| Event::MergesAnswered {
        question,
        answer: Ok(Vec::new()),
    };
    let (question, branches) = asks_after(&feed.handle(answered(2), github.at(1))).unwrap();
    assert_eq!(branches.len(), BRANCHES_PER_QUESTION);
    let (question, branches) = asks_after(&feed.handle(answered(question), github.at(1))).unwrap();
    assert_eq!(branches, [format!("b{BRANCHES_PER_QUESTION}")]);
    assert_eq!(
        asks_after(&feed.handle(answered(question), github.at(1))),
        None
    );
}

#[test]
fn without_an_answer_about_merges_the_delivery_stands_and_the_next_round_asks_again() {
    let github = GitHub::new();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));
    feed.handle(
        Event::LookForMerges(BTreeSet::from([change("a")])),
        github.at(0),
    );
    feed.handle(Event::Work, github.at(0));
    feed.handle(lists(1, Vec::new()), github.at(0));

    let failed = feed.handle(
        Event::MergesAnswered {
            question: 2,
            answer: Err(AskError::Unreachable {
                reason: "the network is down".into(),
            }),
        },
        github.at(0),
    );
    feed.handle(Event::AskNow, github.at(1));
    let next_round = feed.handle(lists(3, Vec::new()), github.at(1));

    assert_eq!(failed, []);
    assert_eq!(asks_after(&next_round), Some((4, vec!["a".into()])));

    feed.handle(Event::Rest, github.at(2));
    let after_resting = feed.handle(
        Event::MergesAnswered {
            question: 4,
            answer: Ok(Vec::new()),
        },
        github.at(2),
    );
    assert_eq!(after_resting, []);
}

#[test]
fn looking_at_a_pull_request_asks_nothing_about_merges_unless_a_refresh_joins_its_round() {
    let github = GitHub::new();
    let widgets = github.widgets();
    let look_at = |number| {
        Event::LookAt(BTreeSet::from([github
            .summary(&widgets, number, Concern::OpenedByMe)
            .id()]))
    };
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));
    feed.handle(
        Event::LookForMerges(BTreeSet::from([change("a")])),
        github.at(0),
    );

    feed.handle(look_at(4), github.at(0));
    let looked = feed.handle(lists(1, Vec::new()), github.at(0));
    feed.handle(look_at(5), github.at(1));
    feed.handle(Event::AskNow, github.at(1));
    let refreshed = feed.handle(lists(2, Vec::new()), github.at(1));

    assert!(matches!(looked[..], [Effect::Deliver(_)]), "{looked:?}");
    assert_eq!(asks_after(&refreshed), Some((3, vec!["a".into()])));
}

#[test]
fn every_round_asks_after_a_branch_that_others_merge_into_too() {
    let github = GitHub::new();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));
    let branches = BTreeSet::from([change("a"), change("main")]);
    feed.handle(Event::LookForMerges(branches), github.at(0));
    feed.handle(Event::Work, github.at(0));
    let first = feed.handle(lists(1, Vec::new()), github.at(0));
    let answered = Event::MergesAnswered {
        question: 2,
        answer: Ok(Vec::new()),
    };
    feed.handle(answered, github.at(0));

    feed.handle(Event::AskNow, github.at(1));
    let second = feed.handle(lists(3, Vec::new()), github.at(1));

    let both = vec!["a".into(), "main".into()];
    assert_eq!(asks_after(&first), Some((2, both.clone())));
    assert_eq!(asks_after(&second), Some((4, both)));
}

/// GitHub asked to wait until `until` after another question than the one that is being answered.
fn asked_to_wait_meanwhile(feed: &mut Feed, until: Timestamp) {
    feed.failed(AskError::AskedToWait { until });
}

#[test]
fn a_round_that_has_pages_to_read_when_github_asked_to_wait_asks_for_none_of_them() {
    let github = GitHub::new();
    let widgets = github.widgets();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));
    let until = github.at(10);

    feed.handle(Event::Work, github.at(0));
    asked_to_wait_meanwhile(&mut feed, until);
    asked_to_wait_meanwhile(&mut feed, github.at(5));
    let first_page = FoundPullRequests {
        opened: Some(ListPage {
            pull_requests: vec![github.pull_request(&widgets, 4)],
            next: Some(Cursor::new(MORE_OPENED)),
        }),
        asking_review: the_whole_list(Vec::new()),
    };
    let answered = feed.handle(
        Event::Answered {
            question: 1,
            answer: Ok(first_page),
        },
        github.at(0),
    );

    let waits = [Effect::Fail(FeedError::AskedToWait { until })];
    assert_eq!(answered, waits);
    assert_eq!(
        feed.handle(Event::AskNow, github.at(9)),
        waits,
        "the longest wait counts"
    );
    assert_eq!(
        feed.handle(Event::AskNow, github.at(10)),
        [first_question(2, AskedBecause::ToldToAsk)]
    );
}

#[test]
fn no_branch_is_asked_after_while_github_asked_to_wait_and_the_next_round_asks_after_them() {
    let github = GitHub::new();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));
    let many = (0..=BRANCHES_PER_QUESTION)
        .map(|number| change(&format!("b{number:02}")))
        .collect();
    feed.handle(Event::LookForMerges(many), github.at(0));
    feed.handle(Event::Work, github.at(0));
    let first = feed.handle(lists(1, Vec::new()), github.at(0));
    assert_eq!(asks_after(&first).map(|(question, _)| question), Some(2));

    asked_to_wait_meanwhile(&mut feed, github.at(10));
    let answered = feed.handle(
        Event::MergesAnswered {
            question: 2,
            answer: Ok(Vec::new()),
        },
        github.at(0),
    );
    assert!(
        matches!(answered[..], [Effect::DeliverMerges(_)]),
        "{answered:?}"
    );

    feed.handle(Event::AskNow, github.at(10));
    asked_to_wait_meanwhile(&mut feed, github.at(20));
    let delivered = feed.handle(lists(3, Vec::new()), github.at(11));
    assert!(
        matches!(delivered[..], [Effect::Deliver(_)]),
        "{delivered:?}"
    );

    feed.handle(Event::AskNow, github.at(20));
    let next_round = feed.handle(lists(4, Vec::new()), github.at(20));
    let (_, branches) = asks_after(&next_round).unwrap();
    assert_eq!(branches.len(), BRANCHES_PER_QUESTION);
}

#[test]
fn a_feed_that_is_told_to_rest_while_it_is_asked_once_at_rest_asks_for_no_further_page() {
    let github = GitHub::new();
    let widgets = github.widgets();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));

    assert_eq!(
        feed.handle(Event::AskNow, github.at(0)),
        [first_question(1, AskedBecause::ToldToAsk)]
    );
    let page = |question| Event::Answered {
        question,
        answer: Ok(FoundPullRequests {
            opened: Some(ListPage {
                pull_requests: vec![github.pull_request(&widgets, question)],
                next: Some(Cursor::new(MORE_OPENED)),
            }),
            asking_review: None,
        }),
    };
    let goes_on = feed.handle(page(1), github.at(0));
    assert!(
        matches!(&goes_on[..], [Effect::Ask(question)] if question.number == 2),
        "{goes_on:?}"
    );

    assert_eq!(feed.handle(Event::Rest, github.at(1)), []);
    assert_eq!(feed.handle(page(2), github.at(1)), []);
}

#[test]
fn a_feed_that_is_told_to_rest_while_it_is_asked_once_at_rest_asks_after_no_further_branch() {
    let github = GitHub::new();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));
    let many = (0..=BRANCHES_PER_QUESTION)
        .map(|number| change(&format!("b{number:02}")))
        .collect();
    feed.handle(Event::LookForMerges(many), github.at(0));
    feed.handle(Event::AskNow, github.at(0));
    let delivered = feed.handle(lists(1, Vec::new()), github.at(0));
    let (question, branches) = asks_after(&delivered).unwrap();
    assert_eq!(branches.len(), BRANCHES_PER_QUESTION);

    assert_eq!(feed.handle(Event::Rest, github.at(1)), []);
    let answered = Event::MergesAnswered {
        question,
        answer: Ok(Vec::new()),
    };
    assert_eq!(feed.handle(answered, github.at(1)), []);
}

/// Why each question among the effects is asked.
fn reasons(effects: &[Effect]) -> Vec<AskedBecause> {
    let reason = |effect: &Effect| match effect {
        Effect::Ask(question) => Some(question.because),
        Effect::AskForMerges { because, .. } => Some(*because),
        Effect::Deliver(_) | Effect::DeliverMerges(_) | Effect::Fail(_) => None,
    };
    effects.iter().filter_map(reason).collect()
}

#[test]
fn every_question_of_a_round_has_the_reason_of_what_began_it() {
    let github = GitHub::new();
    let widgets = github.widgets();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));
    let branches = (0..=BRANCHES_PER_QUESTION)
        .map(|number| change(&format!("b{number:02}")))
        .collect();
    feed.handle(Event::LookForMerges(branches), github.at(0));

    let first_page = feed.handle(looking_at(&github, &[4]), github.at(0));
    let refreshed_meanwhile = feed.handle(Event::AskNow, github.at(0));
    let goes_on = Event::Answered {
        question: 1,
        answer: Ok(FoundPullRequests {
            opened: Some(ListPage {
                pull_requests: vec![github.pull_request(&widgets, 4)],
                next: Some(Cursor::new(MORE_OPENED)),
            }),
            asking_review: None,
        }),
    };
    let second_page = feed.handle(goes_on, github.at(0));
    let first_branches = feed.handle(lists(2, Vec::new()), github.at(0));
    let answered = Event::MergesAnswered {
        question: 3,
        answer: Ok(Vec::new()),
    };
    let other_branches = feed.handle(answered, github.at(0));

    assert_eq!(refreshed_meanwhile, [], "one round is enough for both");
    for asked in [first_page, second_page, first_branches, other_branches] {
        assert_eq!(reasons(&asked), [AskedBecause::PullRequestLookedAt]);
    }
}

#[test]
fn branches_that_join_between_two_rounds_are_the_reason_that_they_are_asked_after() {
    let github = GitHub::new();
    let mut feed = Feed::new(GitHubFeedConfig::new(github.host()));
    feed.handle(Event::Work, github.at(0));
    feed.handle(lists(1, Vec::new()), github.at(0));

    let joined = feed.handle(
        Event::LookForMerges(BTreeSet::from([change("a")])),
        github.at(1),
    );

    assert_eq!(reasons(&joined), [AskedBecause::BranchesJoined]);
}
