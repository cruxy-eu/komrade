//! What a daemon would answer the dialog, made up, for a window that follows none.

use komrade_kernel::{
    BranchName, FactoryName, ProjectName, Repository, WorkspaceAddress, WorkspaceName,
};
use komrade_workspaces_api::{
    BranchIn, BranchesToStartFrom, ListBranches, Proposal, ProposeWorkspace, RepositoryBranches,
    Standing, StartWorkspace,
};

use crate::places::{Places, ProjectPlace};
use crate::preferences::SessionRuns;
use crate::state::{NoAnswer, Outcome};

/// What comes of creating a workspace without a daemon.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Creating {
    /// Nothing is made, and it says so.
    #[default]
    OnlyShown,
    /// Nothing yet, as while a repository is cloned.
    Unanswered,
    /// The workspace is there, and its session did not start.
    SessionNotStarted,
}

impl Creating {
    /// What is answered, or none while nothing is.
    pub fn outcome(self, start: &StartWorkspace, session: Option<&SessionRuns>) -> Option<Outcome> {
        let nothing = Outcome::NotMade {
            reason: "these are fixtures: no daemon is followed, and nothing is made".to_owned(),
        };
        match (self, session, &start.name) {
            (Self::Unanswered, _, _) => None,
            (Self::SessionNotStarted, Some(_), Some(name)) => {
                let workspace = WorkspaceAddress {
                    project: start.project.clone(),
                    folders: start.folders.clone(),
                    name: name.clone(),
                };
                Some(Outcome::SessionNotStarted {
                    directory: Some(format!("/work/{workspace}").into()),
                    workspace,
                    reason: "the session did not start: tmux is not installed".to_owned(),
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
    let project = |name: &str, of: &str, repositories: &[&str], folders: &[&str]| {
        Some(ProjectPlace {
            name: ProjectName::new(name).ok()?,
            factory: factory(of)?,
            repositories: repositories
                .iter()
                .filter_map(|it| repository(it))
                .collect(),
            default_repositories: Vec::new(),
            folders: folders
                .iter()
                .filter_map(|it| crate::places::folders(it).ok())
                .collect(),
        })
    };
    Places {
        factories: ["acme", "workshop"]
            .into_iter()
            .filter_map(factory)
            .collect(),
        projects: [
            project("gadgets", "acme", &["gadgets"], &[]),
            project(
                "platform",
                "workshop",
                &["gizmos", "widgets"],
                &["0.19", "0.20", "0.20/fixes"],
            ),
        ]
        .into_iter()
        .flatten()
        .collect(),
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
/// anything else is new.
///
/// # Errors
///
/// Why nothing is proposed, as a daemon says it.
pub fn proposals(asked: &ProposeWorkspace) -> Result<Vec<Proposal>, NoAnswer> {
    proposed(asked).map_err(|reason| NoAnswer::Refused { reason })
}

fn proposed(asked: &ProposeWorkspace) -> Result<Vec<Proposal>, String> {
    let words: Vec<&str> = asked.input.split_whitespace().collect();
    let is_number = |it: &str| {
        let digits = it.trim_start_matches('#');
        !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
    };
    if matches!(words.as_slice(), [one] if is_number(one) || one.contains("://")) {
        return Err("numbers and links are not read yet: type a name or a branch".to_owned());
    }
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
