//! What a workspace comes to that starts from a pull request or an issue, driven by plain function calls.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{
    Address, AskedBy, BranchName, ItemNumber, MachineName, NamedRepository, ProjectName, RemoteUrl,
    Repository, RepositoryCode, WorkspaceAddress,
};
use komrade_workspaces::{
    Answer, AskForge, BranchIn, BranchNaming, Extent, FetchBranchError, ForgeItem, FoundCheckouts,
    FoundTitles, FoundWorktree, HubProject, Input, IssueState, ItemKind, KeptWorkspaces, Layout,
    LookedUp, Output, Placement, Proposal, ProposeWorkspace, PullRequestState, Request, RequestId,
    Standing, StartOn, StartWorkspace, StartWorkspaceError, Taken, Workspace, WorkspaceDir,
    WorkspaceRepository, Workspaces, WorkspacesEvent, WorktreeKind,
};

const WIDGETS: &str = "github.com/acme/widgets";
const GIZMOS: &str = "github.com/acme/gizmos";
/// One of the project `docs`.
const HANDBOOK: &str = "github.com/acme/handbook";
const ID: RequestId = RequestId::new(1);

fn moment() -> DateTime<Utc> {
    DateTime::from_timestamp(1_900_000_000, 0).expect("a moment")
}

fn hears_at(hub: &mut Workspaces, input: Input, now: DateTime<Utc>) -> Vec<Output> {
    let mut outputs = hub.handle(input, now);
    outputs.retain(|output| !matches!(output, Output::Emit(WorkspacesEvent::TreeStated { .. })));
    outputs
}

fn hears(hub: &mut Workspaces, input: Input) -> Vec<Output> {
    hears_at(hub, input, moment())
}

fn project(name: &str) -> ProjectName {
    ProjectName::new(name).expect("a project name")
}

fn at(text: &str) -> WorkspaceAddress {
    match text.parse().expect("an address") {
        Address::Workspace { workspace } => workspace,
        other => panic!("no workspace: {other}"),
    }
}

fn branch(text: &str) -> BranchName {
    text.parse().expect("a branch")
}

fn repository(text: &str) -> Repository {
    text.parse().expect("a repository")
}

fn number(number: u64) -> ItemNumber {
    ItemNumber::new(number).expect("a number")
}

fn clone(path: &str, of: &str) -> FoundWorktree {
    FoundWorktree {
        path: path.into(),
        origin: Some(RemoteUrl::ssh(&repository(of))),
        branch: Some(branch("main")),
        kind: WorktreeKind::Clone,
    }
}

/// The hub of `kp`, which has a clone of the widgets and none of the gizmos, whose code is `gz`, and of `docs`.
fn hub() -> Workspaces {
    hub_with(vec![])
}

fn hub_with(workspaces: Vec<Workspace>) -> Workspaces {
    let laptop = MachineName::new("laptop").expect("a machine name");
    let mut hub = Workspaces::new(laptop, BranchNaming::default());
    let of = |name: &str, repositories: &[&str]| HubProject {
        name: project(name),
        aliases: BTreeSet::new(),
        directory: Some(format!("/git/{name}").into()),
        repositories: repositories
            .iter()
            .map(|it| it.parse::<NamedRepository>().expect("a repository"))
            .collect(),
        default_repositories: BTreeSet::new(),
        codes: BTreeMap::from([(
            repository(GIZMOS),
            RepositoryCode::new("gz").expect("a code"),
        )]),
    };
    let projects = vec![of("kp", &[WIDGETS, GIZMOS]), of("docs", &[HANDBOOK])];
    hears(&mut hub, Input::ProjectsStated { projects });
    let mut workspaces = Some(workspaces);
    for name in ["kp", "docs"] {
        let loaded = Ok(KeptWorkspaces {
            workspaces: workspaces.take().unwrap_or_default(),
            ..KeptWorkspaces::default()
        });
        let project = project(name);
        hears(&mut hub, Input::Loaded { project, loaded });
        let worktrees = match name {
            "kp" => vec![clone("/git/kp/widgets", WIDGETS)],
            _ => vec![],
        };
        let checkouts = FoundCheckouts {
            worktrees,
            ..FoundCheckouts::default()
        };
        let directory = format!("/git/{name}").into();
        hears(
            &mut hub,
            Input::Found {
                directory,
                checkouts,
            },
        );
    }
    hub
}

fn thinking_of(input: &str) -> ProposeWorkspace {
    ProposeWorkspace {
        project: project("kp"),
        folders: vec![],
        input: input.into(),
        name: None,
        branch: None,
        repositories: vec![],
        base: None,
        ask: AskForge::IfOn,
    }
}

fn pull_request(of: &str, on: &str) -> ForgeItem {
    ForgeItem {
        repository: repository(of),
        number: number(88),
        title: "fix(upload): retry the failed uploads".into(),
        author: "ada".into(),
        kind: ItemKind::PullRequest {
            state: PullRequestState::Open,
            branch: branch(on),
            base: branch("main"),
            from_fork: false,
        },
        as_of: None,
    }
}

fn issue(of: &str) -> ForgeItem {
    ForgeItem {
        kind: ItemKind::Issue {
            state: IssueState::Open,
        },
        ..pull_request(of, "any")
    }
}

fn read(branches: &[&str]) -> Input {
    let clone = std::path::PathBuf::from("/git/kp/widgets");
    let branches: BTreeSet<_> = branches.iter().copied().map(branch).collect();
    let standings = branches
        .iter()
        .map(|branch| (branch.clone(), Standing::OnOriginAlone))
        .collect();
    let taken = Ok(Taken {
        branches: BTreeMap::from([(clone.clone(), branches)]),
        standings: BTreeMap::from([(clone, standings)]),
        ..Taken::default()
    });
    Input::TakenRead { id: ID, taken }
}

/// The titles that were found, `items`, and how much of all that the forge has they are.
fn titles(items: &[ForgeItem], extent: Option<Extent>) -> Input {
    let items = items.to_vec();
    Input::TitlesFound {
        id: ID,
        found: FoundTitles { items, extent },
    }
}

/// What the forge has of the number in each repository that it is asked about: `items`, and nothing in the others.
fn found(items: &[ForgeItem], repositories: &BTreeSet<Repository>) -> Input {
    let in_one = |repository: &Repository| {
        let item = items.iter().find(|item| item.repository == *repository);
        let found = item.cloned().map_or(LookedUp::Nothing, LookedUp::Found);
        (repository.clone(), found)
    };
    Input::LookedUp {
        id: ID,
        found: repositories.iter().map(in_one).collect(),
    }
}

/// What `asked` is answered with, and which repositories the forge was asked about, when it has `items`, and the clone
/// of the widgets has `branches`.
fn proposed(
    hub: &mut Workspaces,
    asked: ProposeWorkspace,
    items: &[ForgeItem],
    branches: &[&str],
) -> (
    BTreeSet<Repository>,
    Result<Vec<Proposal>, StartWorkspaceError>,
) {
    let request = Request::Propose(asked);
    let mut outputs = hears(
        hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request,
        },
    );
    let mut asked_about = BTreeSet::new();
    // It ends: a number is looked up once, and what is taken is read again only for another branch.
    for _ in 0..5 {
        let input = match outputs.as_slice() {
            [Output::LookUp { repositories, .. }] => {
                asked_about.extend(repositories.iter().cloned());
                found(items, repositories)
            }
            [Output::ReadTaken { .. }] => read(branches),
            [Output::FindTitles { .. }] => titles(&[], None),
            [
                Output::Answer {
                    answer: Answer::Proposed(proposed),
                    ..
                },
            ] => return (asked_about, proposed.clone().map(|it| it.proposals)),
            other => panic!("nothing proposed: {other:?}"),
        };
        outputs = hears(hub, input);
    }
    panic!("it is not answered: {outputs:?}")
}

fn one(proposed: Result<Vec<Proposal>, StartWorkspaceError>) -> Proposal {
    match proposed.expect("proposed").as_slice() {
        [Proposal::OfItem { makes, .. }] => (**makes).clone(),
        other => panic!("not one: {other:?}"),
    }
}

#[test]
fn a_pull_request_has_its_own_branch_checked_out_in_its_repository_alone() {
    let item = pull_request(WIDGETS, "fix/uploads");
    let checkout = |standing| Proposal::Checkout {
        workspace: at("kp/retry-failed-uploads"),
        branch: branch("fix/uploads"),
        repositories: vec![repository(WIDGETS)],
        to_clone: vec![],
        stands: vec![BranchIn {
            repository: repository(WIDGETS),
            branch: branch("fix/uploads"),
            standing,
        }],
    };

    let (asked_about, there) = proposed(
        &mut hub(),
        thinking_of("#88"),
        std::slice::from_ref(&item),
        &["main", "fix/uploads"],
    );
    let (_, not_fetched) = proposed(&mut hub(), thinking_of("88"), &[item], &["main"]);

    assert_eq!(asked_about, [WIDGETS, GIZMOS].map(repository).into());
    assert_eq!(one(there), checkout(Standing::OnOriginAlone));
    assert_eq!(one(not_fetched), checkout(Standing::NotFetched));
}

#[test]
fn a_pull_request_of_a_repository_with_no_clone_says_that_it_is_cloned() {
    let item = pull_request(GIZMOS, "fix/uploads");

    let (asked_about, proposed) = proposed(&mut hub(), thinking_of("gz#88"), &[item], &["main"]);

    assert_eq!(asked_about, [repository(GIZMOS)].into());
    assert_eq!(
        one(proposed),
        Proposal::Checkout {
            workspace: at("kp/retry-failed-uploads"),
            branch: branch("fix/uploads"),
            repositories: vec![repository(GIZMOS)],
            to_clone: vec![repository(GIZMOS)],
            stands: vec![],
        }
    );
}

#[test]
fn an_issue_gets_a_branch_with_its_number_in_its_repository_and_in_those_i_add() {
    let new = |repositories: &[&str], to_clone: &[&str]| Proposal::New {
        workspace: at("kp/retry-failed-uploads"),
        branch: branch("88-retry-failed-uploads"),
        repositories: repositories.iter().copied().map(repository).collect(),
        to_clone: to_clone.iter().copied().map(repository).collect(),
        starts_from: vec![],
    };
    let link = "https://github.com/acme/widgets/issues/88";
    let with_the_gizmos = ProposeWorkspace {
        repositories: vec![repository(GIZMOS)],
        ..thinking_of(link)
    };

    let (asked_about, alone) =
        proposed(&mut hub(), thinking_of(link), &[issue(WIDGETS)], &["main"]);
    let (_, both) = proposed(&mut hub(), with_the_gizmos, &[issue(WIDGETS)], &["main"]);

    assert_eq!(asked_about, [repository(WIDGETS)].into());
    assert_eq!(one(alone), new(&[WIDGETS], &[]));
    assert_eq!(one(both), new(&[WIDGETS, GIZMOS], &[GIZMOS]));
}

/// The hub with a workspace called `name`, of that `title`, which has the branch `on` of the widgets checked out.
fn hub_with_one_on(name: &str, title: &str, on: &str) -> Workspaces {
    let laptop = MachineName::new("laptop").expect("a machine name");
    let there = Workspace {
        metadata: Workspace::with_worktrees(),
        address: at(&format!("kp/{name}")),
        machine: laptop,
        directory: WorkspaceDir::new(name.as_ref()).expect("a directory"),
        layout: Layout::IsWorktree,
        title: title.into(),
        prompt: None,
        placement: Placement::Anywhere,
        parent: None,
        first_session: None,
        repositories: vec![WorkspaceRepository {
            repository: repository(WIDGETS),
            branches: vec![branch(on)],
            base: None,
        }],
        placed_at: Some(moment()),
        archived_at: None,
        unfinished: None,
    };
    let mut hub = hub_with(vec![there]);
    let worktrees = vec![
        clone("/git/kp/widgets", WIDGETS),
        FoundWorktree {
            branch: Some(branch(on)),
            kind: WorktreeKind::Linked,
            ..clone(&format!("/git/kp/{name}"), WIDGETS)
        },
    ];
    hears(
        &mut hub,
        Input::Found {
            directory: "/git/kp".into(),
            checkouts: FoundCheckouts {
                worktrees,
                ..FoundCheckouts::default()
            },
        },
    );
    hub
}

#[test]
fn an_issue_that_has_a_workspace_is_opened_there_by_its_number_and_not_listed_for_its_title() {
    let mut hub = hub_with_one_on("uploads", "uploads", "fix/88-uploads");

    let (_, proposed) = proposed(
        &mut hub,
        thinking_of("#88"),
        &[issue(WIDGETS)],
        &["main", "88-other", "fix/88-uploads"],
    );

    assert_eq!(
        one(proposed),
        Proposal::Open {
            workspace: at("kp/uploads"),
            branch: Some(branch("fix/88-uploads")),
        }
    );

    let there = ForgeItem {
        title: "Lost retries".into(),
        ..issue(WIDGETS)
    };
    let found = [there, issue_called("Retries are lost at night", 7)];
    let (_, of_words) = proposed_for_words(
        &mut hub,
        thinking_of("lost retries"),
        titles(&found, Some(Extent::Everything)),
        &["main", "fix/88-uploads"],
        moment(),
    );
    assert_eq!(in_short(&of_words), ["new lost-retries", "issue 7"]);
}

#[test]
fn a_number_in_two_repositories_gives_both() {
    let items = [issue(GIZMOS), pull_request(WIDGETS, "fix/uploads")];

    let (_, proposed) = proposed(&mut hub(), thinking_of("#88"), &items, &["main"]);

    let proposed = proposed.expect("proposed");
    let of: Vec<&ForgeItem> = proposed
        .iter()
        .map(|it| match it {
            Proposal::OfItem { item, .. } => item,
            other => panic!("of no item: {other:?}"),
        })
        .collect();
    assert_eq!(of, [&items[0], &items[1]]);
}

#[test]
fn a_pull_request_from_a_fork_is_shown_and_refused() {
    let mut item = pull_request(WIDGETS, "main");
    if let ItemKind::PullRequest { from_fork, .. } = &mut item.kind {
        *from_fork = true;
    }

    let (_, proposed) = proposed(
        &mut hub(),
        thinking_of("#88"),
        std::slice::from_ref(&item),
        &["main"],
    );

    let error = Box::new(StartWorkspaceError::FromFork { number: number(88) });
    assert_eq!(proposed, Ok(vec![Proposal::Refused { item, error }]));
}

#[test]
fn a_pull_request_takes_the_name_that_i_set_and_no_other_branch() {
    let item = pull_request(WIDGETS, "fix/uploads");
    let called = ProposeWorkspace {
        name: Some("uploads".parse().expect("a name")),
        ..thinking_of("#88")
    };
    let elsewhere = ProposeWorkspace {
        branch: Some(branch("mine")),
        ..thinking_of("#88")
    };
    let mut hub = hub();
    let mut propose = |asked| proposed(&mut hub, asked, std::slice::from_ref(&item), &["main"]).1;

    let makes = one(propose(called));
    let refused = propose(elsewhere).expect("proposed");

    assert!(
        matches!(&makes, Proposal::Checkout { workspace, .. } if *workspace == at("kp/uploads")),
        "{makes:?}"
    );
    let error = StartWorkspaceError::HasItsBranch {
        number: number(88),
        branch: branch("fix/uploads"),
    };
    let error = Box::new(error);
    assert_eq!(refused, [Proposal::Refused { item, error }]);
}

#[test]
fn a_number_that_nothing_has_is_a_name_and_says_why() {
    let of = |asked: ProposeWorkspace| proposed(&mut hub(), asked, &[], &["main"]).1;
    let nothing = StartWorkspaceError::NoItem {
        number: number(88),
        repositories: vec![repository(GIZMOS), repository(WIDGETS)],
    };
    assert_eq!(nothing.to_string(), "there is no #88 in gizmos or widgets");

    assert_eq!(
        why_and_name(of(thinking_of("#88"))),
        (nothing.clone(), Some("kp/88".into()))
    );
    let called = ProposeWorkspace {
        name: Some("uploads".parse().expect("a name")),
        ..thinking_of("#88")
    };
    assert_eq!(
        why_and_name(of(called)),
        (nothing, Some("kp/uploads".into()))
    );
}

#[test]
fn a_repository_that_is_not_here_says_so() {
    let refusal = |input: &str| {
        let (_, refused) = proposed(&mut hub(), thinking_of(input), &[], &["main"]);
        refused.expect_err("refused")
    };

    assert_eq!(
        refusal("nope#88"),
        StartWorkspaceError::NoRepositoryCalled {
            called: "nope".into(),
            project: project("kp"),
        }
    );
    assert_eq!(
        refusal("https://github.com/acme/handbook/issues/88"),
        StartWorkspaceError::OfOtherProject {
            repository: repository(HANDBOOK),
            project: project("docs"),
        }
    );
    assert_eq!(
        refusal("https://github.com/acme/gadgets/issues/88"),
        StartWorkspaceError::OfNoProject {
            repository: repository("github.com/acme/gadgets"),
        }
    );
    assert!(matches!(
        refusal("https://github.com/acme/widgets"),
        StartWorkspaceError::NoReference { .. }
    ));
}

/// Why a number is nothing, and the workspace that is called after it.
fn why_and_name(
    proposed: Result<Vec<Proposal>, StartWorkspaceError>,
) -> (StartWorkspaceError, Option<String>) {
    match proposed.expect("proposed").as_slice() {
        [Proposal::NoneFound { error }] => ((**error).clone(), None),
        [
            Proposal::NoneFound { error },
            Proposal::New {
                workspace, branch, ..
            },
        ] => {
            assert_eq!(
                branch.as_str(),
                "88",
                "the branch is the number that I typed"
            );
            ((**error).clone(), Some(workspace.to_string()))
        }
        other => panic!("not why and a name: {other:?}"),
    }
}

/// Why `#88` is nothing when each repository has `looked_up`.
fn refused_when(looked_up: &LookedUp) -> StartWorkspaceError {
    let mut hub = hub();
    let request = Request::Propose(thinking_of("#88"));
    hears(
        &mut hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request,
        },
    );
    let found = [WIDGETS, GIZMOS]
        .map(|it| (repository(it), looked_up.clone()))
        .into();
    let reads = hears(&mut hub, Input::LookedUp { id: ID, found });
    assert!(matches!(reads.as_slice(), [Output::ReadTaken { .. }]));
    match hears(&mut hub, read(&["main"])).as_slice() {
        [
            Output::Answer {
                answer: Answer::Proposed(proposed),
                ..
            },
        ] => {
            let (why, name) = why_and_name(proposed.clone().map(|it| it.proposals));
            assert_eq!(name.as_deref(), Some("kp/88"));
            why
        }
        other => panic!("not answered: {other:?}"),
    }
}

#[test]
fn a_forge_that_is_silent_or_switched_off_is_said_and_names_still_work() {
    let silent = LookedUp::NotAnswered {
        reason: "offline".into(),
    };

    assert_eq!(
        refused_when(&silent),
        StartWorkspaceError::NotLookedUp {
            number: number(88),
            reason: "offline".into(),
        }
    );
    assert_eq!(
        refused_when(&LookedUp::SwitchedOff),
        StartWorkspaceError::ForgeSwitchedOff {
            number: number(88),
            host: "github.com".into(),
        }
    );
    let (asked_about, named) = proposed(&mut hub(), thinking_of("uploads"), &[], &["main"]);
    assert_eq!(asked_about, BTreeSet::new());
    assert!(matches!(
        named.expect("proposed").as_slice(),
        [Proposal::New { .. }]
    ));
}

#[test]
fn the_forge_is_asked_once_for_a_number_while_i_fill_in_the_rest_and_again_after_a_minute() {
    let mut hub = hub();
    let mut propose = |asked: ProposeWorkspace, now| {
        let request = Request::Propose(asked);
        let outputs = hears_at(
            &mut hub,
            Input::Asked {
                id: ID,
                asked_by: AskedBy::Me,
                request,
            },
            now,
        );
        if let [Output::LookUp { repositories, .. }] = outputs.as_slice() {
            hears_at(&mut hub, found(&[issue(WIDGETS)], repositories), now);
        }
        matches!(outputs.as_slice(), [Output::LookUp { .. }])
    };
    let on_a_base = ProposeWorkspace {
        base: Some(branch("release/0.19")),
        ..thinking_of("#88")
    };

    assert!(propose(thinking_of("#88"), moment()));
    assert!(!propose(on_a_base, moment() + TimeDelta::seconds(5)));
    assert!(propose(
        thinking_of("#89"),
        moment() + TimeDelta::seconds(6)
    ));
    let later = moment() + TimeDelta::seconds(66);
    assert!(propose(thinking_of("#89"), later));
}

#[test]
fn a_forge_that_is_off_is_asked_once_when_i_say_so_and_what_it_said_stays() {
    let mut hub = hub();
    let off = |repositories: &BTreeSet<Repository>| Input::LookedUp {
        id: ID,
        found: repositories
            .iter()
            .map(|it| (it.clone(), LookedUp::SwitchedOff))
            .collect(),
    };
    let mut ask = |asked: ProposeWorkspace, now| {
        let request = Request::Propose(asked);
        let mut outputs = hears_at(
            &mut hub,
            Input::Asked {
                id: ID,
                asked_by: AskedBy::Me,
                request,
            },
            now,
        );
        let mut how = None;
        if let [
            Output::LookUp {
                repositories, ask, ..
            },
        ] = outputs.as_slice()
        {
            how = Some(*ask);
            let answer = match ask {
                AskForge::Known | AskForge::IfOn => off(repositories),
                AskForge::Once => found(&[issue(WIDGETS)], repositories),
            };
            outputs = hears_at(&mut hub, answer, now);
        }
        if let [Output::ReadTaken { .. }] = outputs.as_slice() {
            outputs = hears_at(&mut hub, read(&["main"]), now);
        }
        match outputs.as_slice() {
            [
                Output::Answer {
                    answer: Answer::Proposed(proposed),
                    ..
                },
            ] => (how, proposed.clone().map(|it| it.proposals)),
            other => panic!("not answered: {other:?}"),
        }
    };
    let is_off = |proposed: &Result<Vec<Proposal>, StartWorkspaceError>| {
        let first = proposed.as_ref().ok().and_then(|it| it.first());
        matches!(first, Some(Proposal::NoneFound { error })
            if matches!(**error, StartWorkspaceError::ForgeSwitchedOff { .. }))
    };
    let as_of = |proposed: Result<Vec<Proposal>, StartWorkspaceError>| match proposed
        .expect("proposed")
        .as_slice()
    {
        [Proposal::OfItem { item, .. }] => item.as_of,
        other => panic!("not one: {other:?}"),
    };
    let once = ProposeWorkspace {
        ask: AskForge::Once,
        ..thinking_of("#88")
    };

    let (how, typed) = ask(thinking_of("#88"), moment());
    assert_eq!(how, Some(AskForge::IfOn));
    assert!(is_off(&typed), "{typed:?}");
    let (how, clicked) = ask(once, moment());
    assert_eq!((how, as_of(clicked)), (Some(AskForge::Once), None));

    let later = moment() + TimeDelta::seconds(90);
    let (how, still) = ask(thinking_of("#88"), later);
    assert_eq!((how, as_of(still)), (Some(AskForge::IfOn), Some(moment())));
    let (_, other) = ask(thinking_of("#89"), later);
    assert!(is_off(&other), "{other:?}");
}

/// A workspace on the branch `fix/uploads`, which the clone of the widgets has no more than `main` of.
fn on_the_pull_request(hub: &mut Workspaces) -> Vec<Output> {
    let asked = StartWorkspace {
        project: project("kp"),
        folders: vec![],
        prompt: "retry the failed uploads".into(),
        name: Some("uploads".parse().expect("a name")),
        branch: Some(StartOn::Existing {
            branch: branch("fix/uploads"),
        }),
        repositories: vec![repository(WIDGETS)],
        base: None,
        parent: None,
        placement: Placement::Anywhere,
        first_session: None,
    };
    let request = Request::Start(asked);
    hears(
        hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request,
        },
    );
    hears(hub, read(&["main"]))
}

#[test]
fn a_branch_that_was_never_fetched_is_fetched_before_it_is_checked_out() {
    let mut hub = hub();

    let fetches = on_the_pull_request(&mut hub);
    // Another request goes on meanwhile.
    let id = RequestId::new(2);
    let request = Request::Propose(thinking_of("metrics"));
    let other = hears(
        &mut hub,
        Input::Asked {
            id,
            asked_by: AskedBy::Me,
            request,
        },
    );
    let fetched = Ok(());
    let looks_again = hears(&mut hub, Input::BranchFetched { id: ID, fetched });
    let kept = hears(&mut hub, read(&["main", "fix/uploads"]));

    assert_eq!(
        fetches,
        [Output::FetchBranch {
            id: ID,
            clones: vec!["/git/kp/widgets".into()],
            branch: branch("fix/uploads"),
        }]
    );
    assert!(matches!(other.as_slice(), [Output::FindTitles { .. }]));
    assert!(matches!(looks_again.as_slice(), [Output::ReadTaken { .. }]));
    assert!(
        matches!(kept.as_slice(), [Output::Save { workspace, .. }] if workspace.address == at("kp/uploads")),
        "{kept:?}"
    );
}

#[test]
fn a_branch_that_cannot_be_fetched_or_is_not_there_after_it_refuses_the_workspace() {
    let answered = |outputs: Vec<Output>| match outputs.as_slice() {
        [
            Output::Answer {
                answer: Answer::Started(Err(error)),
                ..
            },
        ] => error.clone(),
        other => panic!("not refused: {other:?}"),
    };
    let error = FetchBranchError {
        reason: "offline".into(),
    };

    let mut offline = hub();
    on_the_pull_request(&mut offline);
    let fetched = Err(error.clone());
    let not_fetched = hears(&mut offline, Input::BranchFetched { id: ID, fetched });
    let mut gone = hub();
    on_the_pull_request(&mut gone);
    let fetched = Ok(());
    hears(&mut gone, Input::BranchFetched { id: ID, fetched });
    let not_there = hears(&mut gone, read(&["main"]));

    let branch = branch("fix/uploads");
    assert_eq!(
        answered(not_fetched),
        StartWorkspaceError::NotFetched {
            branch: branch.clone(),
            error,
        }
    );
    assert_eq!(
        answered(not_there),
        StartWorkspaceError::NoBranch { branch }
    );
}

/// What `asked` is answered with at `now`, and how the forges were asked, when `answer` is what comes of that and the
/// clone of the widgets has `branches`.
fn proposed_for_words(
    hub: &mut Workspaces,
    asked: ProposeWorkspace,
    answer: Input,
    branches: &[&str],
    now: DateTime<Utc>,
) -> (AskForge, Vec<Proposal>) {
    let request = Request::Propose(asked);
    let outputs = hears_at(
        hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request,
        },
        now,
    );
    let [Output::FindTitles { ask, .. }] = outputs.as_slice() else {
        panic!("titles are looked for: {outputs:?}");
    };
    let mut outputs = hears_at(hub, answer, now);
    while let [Output::ReadTaken { .. }] = outputs.as_slice() {
        outputs = hears_at(hub, read(branches), now);
    }
    match outputs.as_slice() {
        [
            Output::Answer {
                answer: Answer::Proposed(Ok(proposed)),
                ..
            },
        ] => (*ask, proposed.proposals.clone()),
        other => panic!("nothing proposed: {other:?}"),
    }
}

/// What each of `proposals` is, in short.
fn in_short(proposals: &[Proposal]) -> Vec<String> {
    let one = |proposal: &Proposal| match proposal {
        Proposal::New { branch, .. } => format!("new {branch}"),
        Proposal::Open { workspace, .. } => format!("open {workspace}"),
        Proposal::Checkout { branch, .. } => format!("checkout {branch}"),
        Proposal::OfItem { item, .. } => match item.kind {
            ItemKind::PullRequest { .. } => format!("pull request {}", item.number),
            ItemKind::Issue { .. } => format!("issue {}", item.number),
        },
        Proposal::Refused { item, .. } => format!("refused {}", item.number),
        other => format!("{other:?}"),
    };
    proposals.iter().map(one).collect()
}

fn issue_called(title: &str, of: u64) -> ForgeItem {
    ForgeItem {
        number: number(of),
        title: title.into(),
        ..issue(WIDGETS)
    }
}

fn after(seconds: i64) -> DateTime<Utc> {
    moment() + TimeDelta::seconds(seconds)
}

#[test]
fn words_of_a_title_list_the_pull_requests_the_issues_and_then_the_branches_below_the_name() {
    let of_the_issue = issue_called("Uploads that failed are lost", 7);
    let of_the_pull_request = pull_request(WIDGETS, "fix/failed-uploads");
    let found = [of_the_issue.clone(), of_the_pull_request];
    let branches = ["main", "fix/failed-uploads", "spike/uploads-failed"];
    let words = || thinking_of("Uploads failed");

    let everything = Some(Extent::Everything);
    let (_, three) = proposed_for_words(
        &mut hub(),
        words(),
        titles(&found, everything),
        &branches,
        moment(),
    );
    let (_, of_one) = proposed_for_words(
        &mut hub(),
        words(),
        titles(&found[1..], everything),
        &branches,
        moment(),
    );

    assert_eq!(
        in_short(&three),
        ["new uploads-failed", "pull request 88", "issue 7"]
    );
    assert_eq!(
        in_short(&of_one),
        [
            "new uploads-failed",
            "pull request 88",
            "checkout spike/uploads-failed"
        ],
        "the branch of the pull request is no line of its own"
    );
}

#[test]
fn a_forge_is_asked_once_for_the_same_words_and_not_for_more_of_them_when_it_said_everything() {
    let mut hub = hub();
    let long = issue_called("Uploads that failed are lost", 7);
    let short = issue_called("Uploads are slow", 8);
    let everything = || titles(&[long.clone(), short.clone()], Some(Extent::Everything));
    let nothing = || titles(&[], None);
    let mut ask = |input: &str, answer: Input, now| {
        let asked = thinking_of(input);
        let (ask, proposals) = proposed_for_words(&mut hub, asked, answer, &["main"], now);
        (ask, in_short(&proposals))
    };
    let of = |input: &str, lines: &[&str]| {
        let new = format!("new {input}");
        let lines = lines.iter().map(|it| (*it).to_owned());
        [new].into_iter().chain(lines).collect::<Vec<_>>()
    };

    let both = of("uploads", &["issue 7", "issue 8"]);
    assert_eq!(
        ask("uploads", everything(), after(0)),
        (AskForge::IfOn, both.clone())
    );
    assert_eq!(ask("uploads", nothing(), after(5)), (AskForge::Known, both));
    // The end of a word is not there yet, and what was found has its beginning.
    assert_eq!(
        ask("uploads fai", nothing(), after(6)),
        (AskForge::Known, of("uploads-fai", &["issue 7"]))
    );
    // A forge finds whole words, so it said nothing of this one.
    let (how, _) = ask("upload", nothing(), after(7));
    assert_eq!(how, AskForge::IfOn);
    let (how, _) = ask("uploads", nothing(), after(61));
    assert_eq!(how, AskForge::IfOn);

    let newest = titles(std::slice::from_ref(&short), Some(Extent::Newest));
    ask("uploads", newest, after(62));
    let (how, _) = ask("uploads are", nothing(), after(63));
    assert_eq!(how, AskForge::IfOn, "there is more than it said");
}

#[test]
fn what_a_forge_said_a_while_ago_is_shown_as_of_then_until_it_answers() {
    let mut hub = hub();
    let item = issue_called("Uploads are slow", 8);
    let said = titles(std::slice::from_ref(&item), Some(Extent::Everything));
    let words = || thinking_of("uploads");
    proposed_for_words(&mut hub, words(), said, &["main"], after(0));

    let as_of = |proposals: &[Proposal]| match proposals {
        [_, Proposal::OfItem { item, .. }] => item.as_of,
        other => panic!("one issue: {other:?}"),
    };
    let silent = titles(&[], None);
    let (_, later) = proposed_for_words(&mut hub, words(), silent, &["main"], after(90));
    assert_eq!(as_of(&later), Some(after(0)));

    let gone = titles(&[], Some(Extent::Everything));
    let (_, closed) = proposed_for_words(&mut hub, words(), gone, &["main"], after(91));
    assert_eq!(in_short(&closed), ["new uploads"]);
}

#[test]
fn an_item_that_i_chose_by_its_title_stays_while_i_name_its_workspace() {
    let called = ProposeWorkspace {
        name: Some("lost".parse().expect("a name")),
        ..thinking_of("uploads")
    };
    let found = [issue_called("Uploads are slow", 8)];
    let found = titles(&found, Some(Extent::Everything));

    let (_, proposals) = proposed_for_words(&mut hub(), called, found, &["main"], moment());

    let [_, Proposal::OfItem { makes, .. }] = proposals.as_slice() else {
        panic!("the issue is there: {proposals:?}");
    };
    assert!(
        matches!(&**makes, Proposal::New { workspace, .. } if *workspace == at("kp/lost")),
        "{makes:?}"
    );
}

#[test]
fn two_letters_are_looked_for_in_no_title() {
    let mut hub = hub();
    let request = Request::Propose(thinking_of(" up "));

    let outputs = hears(
        &mut hub,
        Input::Asked {
            id: ID,
            asked_by: AskedBy::Me,
            request,
        },
    );

    assert!(
        matches!(outputs.as_slice(), [Output::ReadTaken { .. }]),
        "{outputs:?}"
    );
}

#[test]
fn a_workspace_on_a_branch_that_has_my_words_stays_when_its_pull_request_is_found() {
    let on = "fix/failed-uploads";
    let branches = ["main", on];
    let its_own = ForgeItem {
        title: "Failed uploads".into(),
        ..pull_request(WIDGETS, on)
    };
    let others = [
        issue_called("Failed uploads are lost", 7),
        issue_called("Failed uploads are slow", 8),
    ];
    let everything = Some(Extent::Everything);
    let lines = |found: &[ForgeItem], extent| {
        let mut hub = hub_with_one_on("lost-files", "lost files", on);
        let words = thinking_of("failed uploads");
        let found = titles(found, extent);
        let (_, proposals) = proposed_for_words(&mut hub, words, found, &branches, moment());
        in_short(&proposals)
    };

    let there = ["new failed-uploads", "open kp/lost-files"];
    assert_eq!(lines(&[], None), there);
    assert_eq!(lines(std::slice::from_ref(&its_own), None), there);
    assert_eq!(lines(std::slice::from_ref(&its_own), everything), there);
    let with_others = [&[its_own], &others[..]].concat();
    assert_eq!(
        lines(&with_others, everything),
        ["new failed-uploads", "open kp/lost-files", "issue 7"]
    );
}

#[test]
fn words_that_give_no_name_list_what_has_them_in_its_title() {
    let found = [issue_called("panic: the metrics? are gone, ошибка", 7)];
    for words in ["panic:", "metrics?", "ошибка"] {
        let asked = || Request::Propose(thinking_of(words));
        let answers = |found: Input| {
            let mut hub = hub();
            let request = asked();
            let outputs = hears(
                &mut hub,
                Input::Asked {
                    id: ID,
                    asked_by: AskedBy::Me,
                    request,
                },
            );
            assert!(
                matches!(
                    outputs.as_slice(),
                    [Output::FindTitles {
                        ask: AskForge::IfOn,
                        ..
                    }]
                ),
                "{outputs:?}"
            );
            let mut outputs = hears(&mut hub, found);
            while let [Output::ReadTaken { .. }] = outputs.as_slice() {
                outputs = hears(&mut hub, read(&["main"]));
            }
            match outputs.pop() {
                Some(Output::Answer {
                    answer: Answer::Proposed(proposed),
                    ..
                }) => proposed,
                other => panic!("`{words}` is not answered: {other:?}"),
            }
        };

        let some = answers(titles(&found, Some(Extent::Everything))).expect("the issue");
        assert!(
            matches!(some.proposals.as_slice(), [Proposal::OfItem { .. }]),
            "{some:?}"
        );
        assert!(some.refused.is_some(), "`{words}` is no name");
        assert!(answers(titles(&[], None)).is_err(), "`{words}` is nothing");
    }
}

#[test]
fn what_cannot_be_started_comes_after_what_can() {
    let mut of_a_fork = pull_request(WIDGETS, "main");
    if let ItemKind::PullRequest { from_fork, .. } = &mut of_a_fork.kind {
        *from_fork = true;
    }
    let found = [of_a_fork, issue_called("The failed uploads are lost", 7)];
    let lines = |branches: &[&str]| {
        let found = titles(&found, Some(Extent::Everything));
        let words = thinking_of("failed uploads");
        let (_, proposals) = proposed_for_words(&mut hub(), words, found, branches, moment());
        in_short(&proposals)
    };

    assert_eq!(
        lines(&["main"]),
        ["new failed-uploads", "issue 7", "refused 88"]
    );
    assert_eq!(
        lines(&["main", "spike/failed-uploads"]),
        [
            "new failed-uploads",
            "issue 7",
            "checkout spike/failed-uploads"
        ]
    );
}

#[test]
fn words_that_give_no_name_list_the_workspace_that_has_them_in_its_title() {
    let title = "panic: metrics are gone";
    let mut hub = hub_with_one_on("metrics", title, "7-metrics-are-gone");
    let found = titles(&[issue_called(title, 7)], Some(Extent::Everything));
    let branches = ["main", "7-metrics-are-gone"];

    let words = thinking_of("panic:");
    let (_, proposals) = proposed_for_words(&mut hub, words, found, &branches, moment());

    assert_eq!(in_short(&proposals), ["open kp/metrics"]);
}

#[test]
fn a_branch_that_another_repository_has_too_is_listed_below_its_pull_request() {
    let on = "fix/failed-uploads";
    let in_both = [("widgets", WIDGETS), ("gizmos", GIZMOS)];
    let mut hub = hub();
    let worktrees = in_both.map(|(name, of)| clone(&format!("/git/kp/{name}"), of));
    let checkouts = FoundCheckouts {
        worktrees: worktrees.into(),
        ..FoundCheckouts::default()
    };
    let directory = "/git/kp".into();
    hears(
        &mut hub,
        Input::Found {
            directory,
            checkouts,
        },
    );
    let mut lines = |having: &[&str]| {
        let taken = |name: &str| {
            let branches = match having.contains(&name) {
                true => vec!["main", on],
                false => vec!["main"],
            };
            let branches: BTreeSet<_> = branches.into_iter().map(branch).collect();
            (
                std::path::PathBuf::from(format!("/git/kp/{name}")),
                branches,
            )
        };
        let taken = Taken {
            branches: in_both.map(|(name, _)| taken(name)).into(),
            ..Taken::default()
        };
        let request = Request::Propose(thinking_of("failed uploads"));
        hears(
            &mut hub,
            Input::Asked {
                id: ID,
                asked_by: AskedBy::Me,
                request,
            },
        );
        let its_own = ForgeItem {
            title: "Failed uploads".into(),
            ..pull_request(WIDGETS, on)
        };
        let mut outputs = hears(&mut hub, titles(&[its_own], Some(Extent::Everything)));
        while let [Output::ReadTaken { .. }] = outputs.as_slice() {
            let taken = Ok(taken.clone());
            outputs = hears(&mut hub, Input::TakenRead { id: ID, taken });
        }
        match outputs.as_slice() {
            [
                Output::Answer {
                    answer: Answer::Proposed(Ok(proposed)),
                    ..
                },
            ] => in_short(&proposed.proposals),
            other => panic!("nothing proposed: {other:?}"),
        }
    };

    let of_the_item = ["new failed-uploads", "pull request 88"];
    assert_eq!(lines(&["widgets"]), of_the_item);
    assert_eq!(
        lines(&["widgets", "gizmos"]),
        [&of_the_item[..], &["checkout fix/failed-uploads"]].concat()
    );
}
