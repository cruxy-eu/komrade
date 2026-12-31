//! What a daemon would answer the dialog, made up, for a window that follows none.

use std::collections::BTreeSet;

use komrade_kernel::{
    BranchName, FactoryName, ItemNumber, ItemReference, ProjectName, Repository, SessionId,
    WorkspaceAddress, WorkspaceName,
};
use komrade_review_api::{ItemText, ReadItemText};
use komrade_start_api::Runs;
use komrade_workspaces_api::{
    AskForge, BranchIn, BranchesToStartFrom, ForgeItem, IssueState, ItemKind, ListBranches,
    Proposal, Proposals, ProposeWorkspace, PullRequestState, RepositoryBranches, Standing,
    StartWorkspace, StartWorkspaceError,
};

use crate::places::{FoldersAre, Places, ProjectPlace};
use crate::state::{NoAnswer, Outcome};

/// What comes of creating a workspace without a daemon.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Creating {
    /// Nothing is made, and it says so.
    #[default]
    OnlyShown,
    /// Nothing yet, as while a repository is cloned.
    Unanswered,
    /// Nothing yet, as while the text of a pull request or an issue is read.
    TextUnanswered,
    /// The workspace is there, and its session did not start.
    SessionNotStarted,
    /// The workspace is there with its session, and Claude did not start in it.
    AgentNotStarted,
}

impl Creating {
    /// What a pull request or an issue says, or none while that is not answered.
    pub fn item_text(self, read: &ReadItemText) -> Option<Result<ItemText, String>> {
        let text = format!("What #{} of the fixtures says.", read.number);
        (self != Self::TextUnanswered).then(|| Ok(ItemText::new(text)))
    }

    /// What is answered, or none while nothing is.
    pub fn outcome(self, start: &StartWorkspace, session: Option<&Runs>) -> Option<Outcome> {
        let nothing = Outcome::NotMade {
            reason: "these are fixtures: no daemon is followed, and nothing is made".to_owned(),
        };
        let workspace = start.name.clone().map(|name| WorkspaceAddress {
            project: start.project.clone(),
            folders: start.folders.clone(),
            name,
        });
        match (self, session, workspace) {
            (Self::Unanswered | Self::TextUnanswered, _, _) => None,
            (Self::SessionNotStarted, Some(_), Some(workspace)) => {
                Some(Outcome::SessionNotStarted {
                    directory: Some(format!("/work/{workspace}").into()),
                    workspace,
                    reason: "the session did not start: tmux is not installed".to_owned(),
                })
            }
            (Self::AgentNotStarted, Some(Runs::Agent { .. }), Some(workspace)) => {
                Some(Outcome::AgentNotStarted {
                    workspace,
                    session: SessionId::from("a1b2c3d4"),
                    reason: "`claude` is not on the PATH of this shell. Install it, or add its directory \
                             to your PATH."
                        .to_owned(),
                })
            }
            _ => Some(nothing),
        }
    }
}

fn repository(name: &str) -> Option<Repository> {
    format!("example.com/acme/{name}").parse().ok()
}

/// The projects of the fixtures of the inbox, each in a factory of its own, `platform` with two repositories and folders.
pub fn places() -> Places {
    let factory = |name: &str| FactoryName::new(name).ok();
    let project = |name: &str, of: &str, repositories: &[&str]| {
        Some(ProjectPlace {
            name: ProjectName::new(name).ok()?,
            factory: factory(of)?,
            repositories: repositories
                .iter()
                .filter_map(|it| repository(it))
                .collect(),
            default_repositories: Vec::new(),
        })
    };
    let folders = ["0.19", "0.20", "0.20/fixes"]
        .into_iter()
        .filter_map(|it| crate::places::folders(it).ok());
    Places {
        factories: ["acme", "workshop"]
            .into_iter()
            .filter_map(factory)
            .collect(),
        projects: [
            project("gadgets", "acme", &["gadgets"]),
            project("platform", "workshop", &["gizmos", "widgets"]),
        ]
        .into_iter()
        .flatten()
        .collect(),
        folders: FoldersAre::Said {
            folders: ProjectName::new("platform")
                .map(|it| (it, folders.collect()))
                .into_iter()
                .collect(),
            searched: BTreeSet::new(),
        },
    }
}

/// The branches of the repositories of a project.
pub fn branches(list: &ListBranches) -> BranchesToStartFrom {
    let named = |names: &[&str]| {
        names
            .iter()
            .filter_map(|it| BranchName::new(it).ok())
            .collect()
    };
    let base = list.folders.last().and_then(|folder| {
        let release = BranchName::new(&format!("release/{folder}")).ok()?;
        (folder.as_str() == "0.19").then_some(release)
    });
    let places = places();
    let project = places.project(&list.project);
    let repositories = project.into_iter().flat_map(|it| &it.repositories);
    BranchesToStartFrom {
        repositories: repositories
            .map(|repository| RepositoryBranches {
                branches: match repository.name() {
                    "gizmos" => named(&["feat/live-tail", "main", "release/0.19"]),
                    "widgets" => {
                        named(&["fix/retry-timeout", "main", "release/0.18", "release/0.19"])
                    }
                    _ => named(&["main", "spike/arrow"]),
                },
                repository: repository.clone(),
            })
            .collect(),
        base,
    }
}

/// What is proposed for `asked`: a branch of [`branches`] is checked out, `scratch` is a workspace that is there, and
/// anything else is new, with what has the words in its title below it.
///
/// # Errors
///
/// Why nothing is proposed, as a daemon says it.
pub fn proposals(asked: &ProposeWorkspace) -> Result<Proposals, NoAnswer> {
    match asked.input.parse::<ItemReference>() {
        Ok(reference) => of_items(asked, reference).map(|proposals| Proposals {
            proposals,
            refused: None,
        }),
        Err(_) => of_words(asked).map_err(|reason| NoAnswer::Refused { reason }),
    }
}

/// What `asked` is, and under it the pull requests and the issues that have every word of it in their titles: the open
/// pull requests are known, and the issues only to the forge.
fn of_words(asked: &ProposeWorkspace) -> Result<Proposals, String> {
    let (mut proposals, refused) = match proposed(asked) {
        Ok(proposals) => (proposals, None),
        Err(refused) => (Vec::new(), Some(refused)),
    };
    let input = asked.input.trim().to_lowercase();
    let places = places();
    let project = places.project(&asked.project);
    let is_found = |item: &ForgeItem| {
        let is_known =
            asked.ask != AskForge::Known || matches!(item.kind, ItemKind::PullRequest { .. });
        let title = item.title.to_lowercase();
        is_known
            && input.chars().count() >= 3
            && project.is_some_and(|it| it.repositories.contains(&item.repository))
            && input.split_whitespace().all(|word| title.contains(word))
    };
    let mut found: Vec<ForgeItem> = items().into_iter().filter(is_found).collect();
    found.sort_by_key(|item| matches!(item.kind, ItemKind::Issue { .. }));
    let mut of_items = Vec::new();
    for item in found {
        let proposal = of_item(asked, item)?;
        if !matches!(proposal.makes(), Some(Proposal::Open { .. })) {
            of_items.push(proposal);
        }
    }
    of_items.sort_by_key(|it| matches!(it, Proposal::Refused { .. }));
    let room = 3_usize.saturating_sub(proposals.len());
    proposals.extend(of_items.into_iter().take(room));
    match refused {
        Some(refused) if proposals.is_empty() => Err(refused),
        refused => Ok(Proposals {
            proposals,
            refused: refused.map(|reason| Box::new(StartWorkspaceError::NoBranchName { reason })),
        }),
    }
}

/// The pull requests and the issues of the fixtures: `#88` is in two repositories, `#56` comes from a fork, `#61` has a
/// workspace, `#34` is as its forge said it before, and the forge is switched off for `#77`.
fn items() -> Vec<ForgeItem> {
    let item = |name: &str, number: u64, title: &str, author: &str, kind: ItemKind| {
        let as_of = (number == 34).then(|| "2026-06-12T07:40:00Z".parse().ok());
        Some(ForgeItem {
            repository: repository(name)?,
            number: ItemNumber::new(number).ok()?,
            title: title.to_owned(),
            author: author.to_owned(),
            kind,
            as_of: as_of.flatten(),
        })
    };
    let issue = ItemKind::Issue {
        state: IssueState::Open,
    };
    let pull_request = |state, branch: &str, from_fork| {
        Some(ItemKind::PullRequest {
            state,
            branch: BranchName::new(branch).ok()?,
            base: BranchName::new("main").ok()?,
            from_fork,
        })
    };
    let draft = pull_request(PullRequestState::Draft, "fix/retry-timeout", false);
    let open = pull_request(PullRequestState::Open, "feat/batch-spin", false);
    let of_a_fork = pull_request(PullRequestState::Open, "main", true);
    [
        item(
            "gizmos",
            12,
            "Live tail stops after a while",
            "mira",
            issue.clone(),
        ),
        item(
            "gizmos",
            61,
            "Scratch space is never freed",
            "ada",
            issue.clone(),
        ),
        item(
            "gizmos",
            77,
            "Labels fall off in the rain",
            "jonas",
            issue.clone(),
        ),
        item("gizmos", 88, "Gizmos wobble at full speed", "jonas", issue),
        draft.and_then(|it| {
            item(
                "widgets",
                34,
                "fix(client): retry after a timeout",
                "mira",
                it,
            )
        }),
        of_a_fork.and_then(|it| item("widgets", 56, "docs: correct the examples", "ada", it)),
        open.and_then(|it| item("widgets", 88, "feat: spin widgets in batches", "ada", it)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn of_items(asked: &ProposeWorkspace, reference: ItemReference) -> Result<Vec<Proposal>, NoAnswer> {
    let places = places();
    let of_project = places
        .project(&asked.project)
        .map(|it| it.repositories.clone())
        .unwrap_or_default();
    let (number, of) = match reference {
        ItemReference::Number { number } => (number, of_project),
        ItemReference::InRepository { called, number } => {
            let of = of_project.into_iter().filter(|it| it.name() == called);
            (number, of.collect())
        }
        ItemReference::Link { repository, number } if of_project.contains(&repository) => {
            (number, vec![repository])
        }
        ItemReference::Link { repository, .. } => {
            let mut all = places.projects.iter();
            return Err(match all.find(|it| it.repositories.contains(&repository)) {
                Some(other) => NoAnswer::OfOtherProject {
                    project: other.name.clone(),
                    reason: format!("{repository} is in the project {}", other.name),
                },
                None => NoAnswer::OfNoProject {
                    reason: format!("no project has {repository}"),
                    repository,
                },
            });
        }
    };
    if number.get() == 77 && asked.ask == AskForge::IfOn {
        let host = "github.com".to_owned();
        let error = StartWorkspaceError::ForgeSwitchedOff { number, host };
        return as_a_name(asked, number, error);
    }
    let mut found = items();
    found.retain(|it| it.number == number && of.contains(&it.repository));
    if found.is_empty() {
        let repositories = of;
        let error = StartWorkspaceError::NoItem {
            number,
            repositories,
        };
        return as_a_name(asked, number, error);
    }
    let proposed = found.into_iter().map(|item| of_item(asked, item));
    proposed
        .collect::<Result<_, _>>()
        .map_err(|reason| NoAnswer::Refused { reason })
}

/// A workspace that is called after `number`, which is nothing else because of `error`.
fn as_a_name(
    asked: &ProposeWorkspace,
    number: ItemNumber,
    error: StartWorkspaceError,
) -> Result<Vec<Proposal>, NoAnswer> {
    let why = Proposal::NoneFound {
        error: Box::new(error),
    };
    let named = ProposeWorkspace {
        input: number.to_string(),
        ..asked.clone()
    };
    let named = proposed(&named).map_err(|reason| NoAnswer::Refused { reason })?;
    Ok([why].into_iter().chain(named).collect())
}

fn of_item(asked: &ProposeWorkspace, item: ForgeItem) -> Result<Proposal, String> {
    let title = item
        .title
        .split_once(": ")
        .map_or(&*item.title, |(_, it)| it);
    let words: Vec<String> = title.split_whitespace().map(str::to_lowercase).collect();
    let words = words.join("-");
    let named = match &asked.name {
        Some(name) => name.clone(),
        None => WorkspaceName::new(&words).map_err(|error| error.to_string())?,
    };
    let address = |name: WorkspaceName| WorkspaceAddress {
        project: asked.project.clone(),
        folders: asked.folders.clone(),
        name,
    };
    let number = item.number;
    let makes = match &item.kind {
        ItemKind::PullRequest {
            from_fork: true, ..
        } => {
            let error = Box::new(StartWorkspaceError::FromFork { number });
            return Ok(Proposal::Refused { item, error });
        }
        ItemKind::PullRequest { branch, .. } => Proposal::Checkout {
            workspace: address(named),
            branch: branch.clone(),
            repositories: vec![item.repository.clone()],
            to_clone: Vec::new(),
            stands: vec![BranchIn {
                repository: item.repository.clone(),
                branch: branch.clone(),
                standing: match number.get() {
                    34 => Standing::Both {
                        ahead: 0,
                        behind: 3,
                    },
                    _ => Standing::NotFetched,
                },
            }],
        },
        ItemKind::Issue { .. } if number.get() == 61 => Proposal::Open {
            workspace: address(WorkspaceName::new("scratch").map_err(|error| error.to_string())?),
            branch: None,
        },
        ItemKind::Issue { .. } => {
            let branch = BranchName::new(&format!("{number}-{words}"));
            Proposal::New {
                workspace: address(named),
                branch: match &asked.branch {
                    Some(branch) => branch.clone(),
                    None => branch.map_err(|error| error.to_string())?,
                },
                repositories: vec![item.repository.clone()],
                to_clone: Vec::new(),
                starts_from: Vec::new(),
            }
        }
    };
    let makes = Box::new(makes);
    Ok(Proposal::OfItem { item, makes })
}

fn proposed(asked: &ProposeWorkspace) -> Result<Vec<Proposal>, String> {
    let words: Vec<&str> = asked.input.split_whitespace().collect();
    let typed = words.join("-").to_lowercase();
    let last = typed.rsplit('/').next().unwrap_or_default().to_owned();
    let name = match &asked.name {
        Some(name) => name.clone(),
        None => WorkspaceName::new(&last).map_err(|error| error.to_string())?,
    };
    let branch = match &asked.branch {
        Some(branch) => branch.clone(),
        None if typed.is_empty() => {
            BranchName::new(name.as_str()).map_err(|error| error.to_string())?
        }
        None => BranchName::new(&typed).map_err(|error| error.to_string())?,
    };
    let address = |name: WorkspaceName| WorkspaceAddress {
        project: asked.project.clone(),
        folders: asked.folders.clone(),
        name,
    };
    let known = branches(&ListBranches {
        project: asked.project.clone(),
        folders: asked.folders.clone(),
    });
    let is_asked =
        |it: &Repository| asked.repositories.is_empty() || asked.repositories.contains(it);
    let having: Vec<Repository> = known
        .repositories
        .iter()
        .filter(|it| is_asked(&it.repository))
        .filter(|it| it.branches.contains(&branch))
        .map(|it| it.repository.clone())
        .collect();
    if !having.is_empty() {
        let is_behind = |it: &&Repository| it.name() == "widgets";
        let behind = having.iter().filter(is_behind).map(|it| BranchIn {
            repository: it.clone(),
            branch: branch.clone(),
            standing: Standing::Both {
                ahead: 0,
                behind: 3,
            },
        });
        return Ok(vec![Proposal::Checkout {
            to_clone: Vec::new(),
            stands: behind.collect(),
            workspace: address(name),
            branch,
            repositories: having,
        }]);
    }
    let repositories: Vec<Repository> = match asked.repositories.is_empty() {
        true => known
            .repositories
            .iter()
            .map(|it| it.repository.clone())
            .collect(),
        false => asked.repositories.clone(),
    };
    let bases = |repository: &Repository| {
        let known = known.repositories.iter();
        let mut of_it = known.filter(|it| it.repository == *repository);
        let base = asked.base.as_ref()?;
        of_it
            .any(|it| it.branches.contains(base))
            .then(|| BranchIn {
                repository: repository.clone(),
                branch: base.clone(),
                standing: match (repository.name(), base.as_str()) {
                    ("widgets", "main") => Standing::Both {
                        ahead: 2,
                        behind: 0,
                    },
                    _ => Standing::OnOriginAlone,
                },
            })
    };
    let starts_from: Vec<BranchIn> = repositories.iter().filter_map(bases).collect();
    let new = |name: WorkspaceName, branch: BranchName| Proposal::New {
        starts_from: starts_from.clone(),
        workspace: address(name),
        branch,
        repositories: repositories.clone(),
        to_clone: Vec::new(),
    };
    if name.as_str() != "scratch" {
        return Ok(vec![new(name, branch)]);
    }
    let second = WorkspaceName::new("scratch-2").map_err(|error| error.to_string())?;
    let second_branch = BranchName::new("scratch-2").map_err(|error| error.to_string())?;
    Ok(vec![
        Proposal::Open {
            workspace: address(name),
            branch: Some(branch),
        },
        new(second, second_branch),
    ])
}
