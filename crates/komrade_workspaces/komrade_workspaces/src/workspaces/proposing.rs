//! What a workspace would be, before I ask for it: what I typed is read as a name or as a branch, and compared with
//! what is there.
//!
//! Every client asks here, so that all of them read my words in one way.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use komrade_kernel::{
    BranchName, BranchNameError, FolderName, ItemReference, ItemReferenceError, ProjectName,
    Repository, WorkspaceAddress, WorkspaceName,
};

use super::starting::{Wanted, WantedBranch, WantedName, name_of_branch};
use super::{Answer, Output, RequestId, StartWorkspace, StartWorkspaceError, Workspaces};
use crate::contracts::{ReadTakenError, Standing, Taken};
use crate::item::{AskForge, ForgeItem, ItemKind, has_every, words_of};
use crate::naming::slugify;
use crate::workspace::{Placement, Workspace};

/// More than I read at a glance would be a list to search.
pub(super) const MOST_PROPOSALS: usize = 3;

/// A workspace that I think of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposeWorkspace {
    pub project: ProjectName,
    /// The folder of the project that it would go in, from the top.
    pub folders: Vec<FolderName>,
    /// What I typed: a name, a branch, words of a title, or the number of a pull request or an issue or a link to it.
    pub input: String,
    /// The name that I set myself.
    pub name: Option<WorkspaceName>,
    /// The branch that I set myself. It is checked out when it is there, and new otherwise.
    pub branch: Option<BranchName>,
    /// The repositories it touches, as [`StartWorkspace::repositories`] says it.
    pub repositories: Vec<Repository>,
    pub base: Option<BranchName>,
    /// Which forges are asked for a number, a link or words of a title.
    pub ask: AskForge,
}

/// What a workspace that I think of is.
///
/// [`New`](Self::New) and [`Checkout`](Self::Checkout) are what [`StartWorkspace`] makes when it is asked for just this
/// name, branch and repositories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Proposal {
    /// A new workspace on a new branch.
    New {
        workspace: WorkspaceAddress,
        branch: BranchName,
        repositories: Vec<Repository>,
        /// Those of them that this machine has to clone first.
        to_clone: Vec<Repository>,
        /// What the branch starts from in each of them that has the base. In the others, that is the default branch.
        starts_from: Vec<BranchIn>,
    },
    /// A new workspace on a branch that is there.
    Checkout {
        workspace: WorkspaceAddress,
        branch: BranchName,
        repositories: Vec<Repository>,
        /// Those of them that this machine has to clone first.
        to_clone: Vec<Repository>,
        /// How that branch stands in each of them.
        stands: Vec<BranchIn>,
    },
    /// A workspace that is there.
    Open {
        workspace: WorkspaceAddress,
        /// The branch that it has checked out, when that is what I typed.
        branch: Option<BranchName>,
    },
    /// A worktree that is no workspace has the branch checked out: it may be adopted.
    CheckedOutAt { branch: BranchName, path: PathBuf },
    /// What a pull request or an issue comes to, which I typed the number or words of the title of. There is one of
    /// these for each repository that has the number.
    OfItem {
        item: ForgeItem,
        makes: Box<Proposal>,
    },
    /// A pull request or an issue that komrade starts no workspace from.
    Refused {
        item: ForgeItem,
        error: Box<StartWorkspaceError>,
    },
    /// Why the number that I typed is no pull request and no issue, as far as is known. What follows it takes the number
    /// as a name.
    NoneFound { error: Box<StartWorkspaceError> },
}

/// What my words may mean.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Proposals {
    /// The best first. None when nothing was asked for.
    pub proposals: Vec<Proposal>,
    /// Why what I typed itself comes to nothing, when it does not: `proposals` are then only like it, and none of them
    /// is to be started unless I choose it.
    pub refused: Option<Box<StartWorkspaceError>>,
}

/// A branch in one repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchIn {
    pub repository: Repository,
    pub branch: BranchName,
    pub standing: Standing,
}

/// Which branches a workspace in a folder of a project can start from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListBranches {
    pub project: ProjectName,
    pub folders: Vec<FolderName>,
}

/// What a new workspace can start from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BranchesToStartFrom {
    /// Every repository of the project.
    pub repositories: Vec<RepositoryBranches>,
    /// The branch that one in this folder starts from when I name none. None for the default branch.
    pub base: Option<BranchName>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryBranches {
    pub repository: Repository,
    /// Those of its clone, and those of its `origin` as last fetched. None when this machine has no clone of it.
    pub branches: BTreeSet<BranchName>,
}

/// What waits until it is known which names are taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Proposing {
    /// With what it is about, and the branches that are compared with the ones of `origin`.
    Workspace(Box<ProposeWorkspace>, About, Clones, BTreeSet<BranchName>),
    Branches(ListBranches, Clones),
}

/// What a workspace is proposed for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum About {
    /// What I typed is a name or a branch, and these have every word of it in their titles.
    Words(Vec<ForgeItem>),
    /// I typed the number of these.
    Items(Vec<ForgeItem>),
    /// I typed a number that is nothing because of this, and that is taken as a name.
    NoItem(StartWorkspaceError),
}

/// The clone of each repository of a project. None when this machine has none.
pub(super) type Clones = BTreeMap<Repository, Option<PathBuf>>;

/// What I typed, as names.
pub(super) struct Read {
    pub(super) branch: BranchName,
    pub(super) name: Option<WorkspaceName>,
}

impl Workspaces {
    pub(super) fn propose(
        &mut self,
        id: RequestId,
        asked: ProposeWorkspace,
        now: DateTime<Utc>,
    ) -> Output {
        let says_nothing =
            asked.input.trim().is_empty() && asked.name.is_none() && asked.branch.is_none();
        if says_nothing {
            return proposed(id, Ok(Proposals::default()));
        }
        match asked.input.parse::<ItemReference>() {
            Ok(reference) => return self.propose_item(id, asked, reference, now),
            Err(ItemReferenceError::NeitherNumberNorLink) => {}
            Err(error) => {
                return proposed(id, Err(StartWorkspaceError::NoReference { error }));
            }
        }
        self.propose_words(id, asked, now)
    }

    /// Asks for what is taken, to say what the words are that I typed, which `items` have in their titles.
    pub(super) fn read_for_words(
        &mut self,
        id: RequestId,
        asked: ProposeWorkspace,
        items: Vec<ForgeItem>,
    ) -> Output {
        let typed = read(&asked).ok().map(|read| read.branch);
        let compare: BTreeSet<_> = typed.into_iter().chain(asked.base.clone()).collect();
        self.read_for(id, asked, About::Words(items), compare)
            .unwrap_or_else(|error| proposed(id, Err(error)))
    }

    /// Asks for what is taken, and for how each branch of `compare` stands, to say what can be made of what `asked`
    /// is `about`.
    pub(super) fn read_for(
        &mut self,
        id: RequestId,
        asked: ProposeWorkspace,
        about: About,
        compare: BTreeSet<BranchName>,
    ) -> Result<Output, StartWorkspaceError> {
        let (clones, output) =
            self.read_branches(id, &asked.project, &asked.folders, compare.clone())?;
        self.proposing.insert(
            id,
            Proposing::Workspace(Box::new(asked), about, clones, compare),
        );
        Ok(output)
    }

    pub(super) fn list_branches(&mut self, id: RequestId, asked: ListBranches) -> Output {
        match self.read_branches(id, &asked.project, &asked.folders, BTreeSet::new()) {
            Ok((clones, output)) => {
                self.proposing
                    .insert(id, Proposing::Branches(asked, clones));
                output
            }
            Err(error) => Output::Answer {
                id,
                answer: Answer::Branches(Err(error)),
            },
        }
    }

    /// The answer to what was `proposing`, now that it is known what is `taken`, or what has to be read for it still.
    pub(super) fn proposed(
        &mut self,
        id: RequestId,
        proposing: Proposing,
        taken: Result<Taken, ReadTakenError>,
    ) -> Output {
        let taken = taken.map_err(|error| StartWorkspaceError::NotRead { error });
        match proposing {
            Proposing::Workspace(asked, about, clones, mut compared) => {
                let proposals = taken.and_then(|taken| match &about {
                    About::Words(items) => self.proposals(&asked, items, &clones, &taken),
                    About::Items(items) => Ok(Proposals {
                        proposals: self.of_items(&asked, items, &clones, &taken),
                        refused: None,
                    }),
                    About::NoItem(error) => {
                        let error = Box::new(error.clone());
                        let of_the_name = self.proposals(&asked, &[], &clones, &taken);
                        let of_the_name = of_the_name.unwrap_or_default().proposals;
                        let why = [Proposal::NoneFound { error }];
                        Ok(Proposals {
                            proposals: why.into_iter().chain(of_the_name).collect(),
                            refused: None,
                        })
                    }
                });
                let before = compared.len();
                let all = proposals.iter().flat_map(|it| &it.proposals);
                compared.extend(all.filter_map(Proposal::checks_out));
                if compared.len() == before {
                    return proposed(id, proposals);
                }
                // Which branches have my words in their names is known only now.
                self.read_for(id, *asked, about, compared)
                    .unwrap_or_else(|error| proposed(id, Err(error)))
            }
            Proposing::Branches(asked, clones) => Output::Answer {
                id,
                answer: Answer::Branches(taken.map(|taken| to_start_from(&asked, &clones, &taken))),
            },
        }
    }

    /// Asks for the branches of every repository of `project`, and for what is in the directory of `folders`.
    fn read_branches(
        &self,
        id: RequestId,
        name: &ProjectName,
        folders: &[FolderName],
        compare: BTreeSet<BranchName>,
    ) -> Result<(Clones, Output), StartWorkspaceError> {
        let (project, workspaces, _) = self.loaded_project(name)?;
        let directory = project.stated.directory.as_deref().ok_or_else(|| {
            StartWorkspaceError::NoDirectory {
                project: name.clone(),
            }
        })?;
        let within = directory.join(self.directory_of(name, workspaces, folders));
        let clones: Clones = self
            .repositories_of(name, project)
            .into_iter()
            .map(|repository| {
                let clone = self.clone_of(name, &repository, &within);
                let path = clone.map(|(path, _)| path.to_path_buf());
                (repository, path)
            })
            .collect();
        let output = Output::ReadTaken {
            id,
            clones: clones.values().flatten().cloned().collect(),
            folder: within,
            compare,
        };
        Ok((clones, output))
    }

    /// What `asked` may mean, the best first. `items` have every word of it in their titles.
    fn proposals(
        &self,
        asked: &ProposeWorkspace,
        items: &[ForgeItem],
        clones: &Clones,
        taken: &Taken,
    ) -> Result<Proposals, StartWorkspaceError> {
        let (_, workspaces, _) = self.loaded_project(&asked.project)?;
        let is_there = |workspace: &&Workspace| workspace.parts().archived_at.is_none();
        let branches = branches_of(asked, clones, taken);
        let mut proposals = Vec::new();
        let alike = alike(asked, workspaces.values()).map(|it| Proposal::Open {
            workspace: it.parts().address.clone(),
            branch: None,
        });
        // With a name or a branch that I set, what else my words may mean is nothing I ask for, but for an item: the name
        // may be for the one that I chose.
        let is_open = asked.name.is_none() && asked.branch.is_none();
        let alike = is_open.then_some(alike).into_iter().flatten();
        let read = match read(asked) {
            Ok(read) => read,
            Err(error) => {
                // What gives no name may still be words of a title.
                let (of_items, not_to_start) = self.of_titles(asked, items, clones, taken);
                add(&mut proposals, alike.chain(of_items).chain(not_to_start));
                return match proposals.is_empty() {
                    true => Err(error),
                    false => Ok(Proposals {
                        proposals,
                        refused: Some(Box::new(error)),
                    }),
                };
            }
        };

        let name = asked.name.as_ref().or(read.name.as_ref());
        let of_name = name.map(|name| WorkspaceAddress {
            project: asked.project.clone(),
            folders: asked.folders.clone(),
            name: name.clone(),
        });
        let on_branch = branches
            .get(&read.branch)
            .map(|having| {
                let name = name_on(asked, &read.branch)?;
                self.on_branch(asked, &read.branch, name, having, clones, taken)
            })
            .transpose();
        let of_name = of_name
            .and_then(|address| workspaces.get(&address))
            .filter(is_there);
        // A name that I set and that is taken is no name of another workspace.
        let is_refused = asked.name.is_some() && of_name.is_some();
        let mut refused = None;
        if !is_refused {
            match on_branch {
                Ok(on_branch) => proposals.extend(on_branch),
                Err(error) => refused = Some(error),
            }
        }
        if let Some(workspace) = of_name {
            let there = Proposal::Open {
                workspace: workspace.parts().address.clone(),
                branch: None,
            };
            if !proposals.iter().any(|other| other.is_same_as(&there)) {
                proposals.push(there);
            }
        }
        if !is_refused {
            // I may still want a new one, unless I said which branch it is on.
            if asked.branch.is_none() || !branches.contains_key(&read.branch) {
                match self.new_on(asked, &read, taken) {
                    Ok(new) => proposals.push(new),
                    // What is there already is what I typed too.
                    Err(error) if proposals.is_empty() => refused = refused.or(Some(error)),
                    Err(_) => {}
                }
            }
        }

        let words = words_of(&asked.input);
        let branches_alike = branches
            .iter()
            .filter(|(branch, _)| **branch != read.branch && has_every(branch.as_str(), &words))
            .filter_map(|(branch, having)| {
                let name = name_on(asked, branch).ok()?;
                let proposal = self.on_branch(asked, branch, name, having, clones, taken);
                Some((branch, having, proposal.ok()?))
            });
        let branches_alike = is_open.then_some(branches_alike).into_iter().flatten();
        let (with_a_workspace, to_check_out): (Vec<_>, Vec<_>) =
            branches_alike.partition(|(.., proposal)| proposal.is_there());
        let with_a_workspace = with_a_workspace.into_iter().map(|(.., proposal)| proposal);
        let (of_items, not_to_start) = self.of_titles(asked, items, clones, taken);
        add(
            &mut proposals,
            alike.chain(with_a_workspace).chain(of_items),
        );
        // One of a pull request that is listed is that pull request, but for the repositories where it is not.
        let is_listed = |branch: &BranchName, of: &Repository| {
            let mut listed = proposals.iter();
            listed.any(|it| it.is_of_pull_request_on(branch, of))
        };
        let to_check_out: Vec<_> = to_check_out
            .into_iter()
            .filter(|(branch, having, _)| !having.iter().all(|of| is_listed(branch, of)))
            .map(|(.., proposal)| proposal)
            .collect();
        add(&mut proposals, to_check_out.into_iter().chain(not_to_start));
        match refused {
            Some(error) if proposals.is_empty() => Err(error),
            refused => Ok(Proposals {
                proposals,
                refused: refused.map(Box::new),
            }),
        }
    }

    /// What can be made of each of `items`, whose titles have my words, and apart from that the ones of which nothing
    /// can. One that has a workspace is in neither.
    fn of_titles(
        &self,
        asked: &ProposeWorkspace,
        items: &[ForgeItem],
        clones: &Clones,
        taken: &Taken,
    ) -> (Vec<Proposal>, Vec<Proposal>) {
        let mut all = self.of_items(asked, items, clones, taken);
        all.retain(|it| !it.is_there());
        all.into_iter()
            .partition(|it| !matches!(it, Proposal::Refused { .. }))
    }

    /// What there is to do with `branch`, which the repositories `having` have, in a workspace called `name`.
    pub(super) fn on_branch(
        &self,
        asked: &ProposeWorkspace,
        branch: &BranchName,
        name: WantedName,
        having: &[Repository],
        clones: &Clones,
        taken: &Taken,
    ) -> Result<Proposal, StartWorkspaceError> {
        let in_clones = having
            .iter()
            .filter_map(|repository| Some((repository, clones.get(repository)?.as_deref()?)));
        if let Some(path) = self.checked_out(&asked.project, branch, in_clones, taken) {
            return Ok(match self.owner_at(path) {
                Some(workspace) => Proposal::Open {
                    workspace: workspace.clone(),
                    branch: Some(branch.clone()),
                },
                None => Proposal::CheckedOutAt {
                    branch: branch.clone(),
                    path: path.to_path_buf(),
                },
            });
        }
        let wanted = Wanted {
            name,
            branch: WantedBranch::Existing(branch.clone()),
        };
        let start = StartWorkspace {
            repositories: having.to_vec(),
            ..to_start(asked)
        };
        let (starting, missing) = self.prepared(&start, wanted)?;
        let is_fetched = having.iter().all(|repository| {
            let clone = clones.get(repository).and_then(Option::as_ref);
            let branches = clone.and_then(|clone| taken.branches.get(clone));
            branches.is_some_and(|branches| branches.contains(branch))
        });
        let made = if is_fetched {
            self.placed_among(starting, taken)?
        } else {
            self.named(starting, taken)?
        };
        let to_clone: Vec<Repository> = missing
            .values()
            .map(|url| url.repository().clone())
            .collect();
        let stands = made
            .worktrees
            .iter()
            .zip(&made.workspace.parts().repositories);
        let stands = stands
            .filter(|(_, of)| !to_clone.contains(&of.repository))
            .filter_map(|(it, of)| match is_fetched {
                true => branch_in(&of.repository, branch, &it.clone, taken),
                false => Some(BranchIn {
                    repository: of.repository.clone(),
                    branch: branch.clone(),
                    standing: Standing::NotFetched,
                }),
            })
            .collect();
        let made = made.workspace;
        Ok(Proposal::Checkout {
            stands,
            to_clone,
            repositories: repositories_of(&made),
            workspace: made.into_parts().address,
            branch: branch.clone(),
        })
    }

    /// The new workspace on a new branch that `asked` is.
    pub(super) fn new_on(
        &self,
        asked: &ProposeWorkspace,
        read: &Read,
        taken: &Taken,
    ) -> Result<Proposal, StartWorkspaceError> {
        let name = match (&asked.name, &read.name) {
            (Some(name), _) => WantedName::Chosen(name.clone()),
            (None, Some(name)) => WantedName::Proposed(name.clone()),
            (None, None) => return Err(StartWorkspaceError::NoName),
        };
        let branch = match &asked.branch {
            Some(branch) => WantedBranch::Chosen(branch.clone()),
            None => WantedBranch::Proposed(read.branch.clone()),
        };
        let (starting, missing) = self.prepared(&to_start(asked), Wanted { name, branch })?;
        // Whether a clone that is not there has the base is not known yet.
        let made = if missing.is_empty() {
            self.placed_among(starting, taken)?
        } else {
            self.named(starting, taken)?
        };
        let starts_from = made
            .worktrees
            .iter()
            .zip(&made.workspace.parts().repositories);
        let starts_from = starts_from
            .filter_map(|(it, of)| branch_in(&of.repository, of.base.as_ref()?, &it.clone, taken))
            .collect();
        let made = made.workspace;
        let branches = made.parts().repositories.first().map(|it| &it.branches);
        let branch = branches.and_then(|branches| branches.first()).cloned();
        Ok(Proposal::New {
            starts_from,
            repositories: repositories_of(&made),
            to_clone: missing
                .values()
                .map(|url| url.repository().clone())
                .collect(),
            workspace: made.into_parts().address,
            branch: branch.unwrap_or_else(|| read.branch.clone()),
        })
    }
}

impl Proposal {
    /// The branch that is there and that it checks out.
    fn checks_out(&self) -> Option<BranchName> {
        match self {
            Self::Checkout { branch, .. } => Some(branch.clone()),
            Self::OfItem { makes, .. } => makes.checks_out(),
            Self::New { .. }
            | Self::Open { .. }
            | Self::CheckedOutAt { .. }
            | Self::Refused { .. }
            | Self::NoneFound { .. } => None,
        }
    }

    /// Whether choosing either comes to the same.
    fn is_same_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Open { workspace, .. }, Self::Open { workspace: one, .. }) => workspace == one,
            _ => self == other,
        }
    }

    /// Whether it is an item that is a pull request of the branch `on` of the repository `of`.
    fn is_of_pull_request_on(&self, on: &BranchName, of: &Repository) -> bool {
        match self {
            Self::OfItem { item, .. } if item.repository == *of => matches!(
                &item.kind,
                ItemKind::PullRequest { branch, from_fork: false, .. } if branch == on
            ),
            _ => false,
        }
    }

    /// Whether it is a workspace that is there, or an item that has one.
    fn is_there(&self) -> bool {
        match self {
            Self::Open { .. } => true,
            Self::OfItem { makes, .. } => makes.is_there(),
            _ => false,
        }
    }
}

/// Adds what `proposals` do not have yet of `more`, while they are fewer than fit.
fn add(proposals: &mut Vec<Proposal>, more: impl IntoIterator<Item = Proposal>) {
    for proposal in more {
        if proposals.len() >= MOST_PROPOSALS {
            break;
        }
        if !proposals.iter().any(|other| other.is_same_as(&proposal)) {
            proposals.push(proposal);
        }
    }
}

/// Those of `workspaces` that are there and have every word that I typed in their name or in their title.
pub(super) fn alike<'a>(
    asked: &ProposeWorkspace,
    workspaces: impl Iterator<Item = &'a Workspace>,
) -> impl Iterator<Item = &'a Workspace> {
    let words = words_of(&asked.input);
    workspaces
        .filter(|it| it.parts().archived_at.is_none())
        .filter(move |it| {
            has_every(it.parts().address.name.as_str(), &words)
                || has_every(it.parts().title.as_str(), &words)
        })
}

pub(super) fn proposed(id: RequestId, proposals: Result<Proposals, StartWorkspaceError>) -> Output {
    Output::Answer {
        id,
        answer: Answer::Proposed(proposals),
    }
}

fn to_start(asked: &ProposeWorkspace) -> StartWorkspace {
    StartWorkspace {
        project: asked.project.clone(),
        folders: asked.folders.clone(),
        prompt: asked.input.clone(),
        name: None,
        branch: None,
        repositories: asked.repositories.clone(),
        base: asked.base.clone(),
        parent: None,
        placement: Placement::Anywhere,
        first_session: None,
    }
}

/// How `branch` stands in the clone of `repository`, when that was compared.
fn branch_in(
    repository: &Repository,
    branch: &BranchName,
    clone: &Path,
    taken: &Taken,
) -> Option<BranchIn> {
    Some(BranchIn {
        repository: repository.clone(),
        branch: branch.clone(),
        standing: *taken.standings.get(clone)?.get(branch)?,
    })
}

fn repositories_of(workspace: &Workspace) -> Vec<Repository> {
    let touched = workspace.parts().repositories.iter();
    touched.map(|it| it.repository.clone()).collect()
}

/// Every branch that `taken` holds of the repositories that `asked` may touch, with those that have it.
fn branches_of(
    asked: &ProposeWorkspace,
    clones: &Clones,
    taken: &Taken,
) -> BTreeMap<BranchName, Vec<Repository>> {
    let mut branches = BTreeMap::<BranchName, Vec<Repository>>::new();
    for (repository, clone) in clones {
        if !asked.repositories.is_empty() && !asked.repositories.contains(repository) {
            continue;
        }
        let of_clone = clone.as_ref().and_then(|clone| taken.branches.get(clone));
        for branch in of_clone.into_iter().flatten() {
            branches
                .entry(branch.clone())
                .or_default()
                .push(repository.clone());
        }
    }
    branches
}

fn to_start_from(asked: &ListBranches, clones: &Clones, taken: &Taken) -> BranchesToStartFrom {
    let repositories: Vec<RepositoryBranches> = clones
        .iter()
        .map(|(repository, clone)| RepositoryBranches {
            repository: repository.clone(),
            branches: clone
                .as_ref()
                .and_then(|clone| taken.branches.get(clone))
                .cloned()
                .unwrap_or_default(),
        })
        .collect();
    let release = asked.folders.iter().rev().find_map(release_of);
    let is_there = |branch: &BranchName| {
        let mut all = repositories.iter();
        all.any(|it| it.branches.contains(branch))
    };
    BranchesToStartFrom {
        base: release.filter(is_there),
        repositories,
    }
}

/// The branch of the release that `folder` is called after: `release/0.19` for `0.19` and for `0.19-fixes`.
fn release_of(folder: &FolderName) -> Option<BranchName> {
    let text = folder.as_str();
    let end = text
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(text.len());
    let version = text[..end].trim_end_matches('.');
    let is_version = version.starts_with(|c: char| c.is_ascii_digit()) && version.contains('.');
    is_version
        .then(|| BranchName::new(&format!("release/{version}")).ok())
        .flatten()
}

/// Whether what I typed, or set, can be the name of a workspace.
pub(super) fn gives_a_name(asked: &ProposeWorkspace) -> bool {
    read(asked).is_ok_and(|read| read.name.is_some())
}

/// What I typed, or set, as a branch and a name.
fn read(asked: &ProposeWorkspace) -> Result<Read, StartWorkspaceError> {
    let input = asked.input.trim();
    let of_name = || BranchName::new(asked.name.as_ref()?.as_str()).ok();
    // One word is a branch as I typed it. Another one than that would be made of a word that git refuses.
    let typed = match BranchName::new(input) {
        Ok(typed) => Some(typed),
        Err(error @ BranchNameError::NotForGit { .. }) if asked.branch.is_none() => {
            return Err(StartWorkspaceError::NoBranchName { error });
        }
        Err(_) => in_words(input),
    };
    let named_after = typed.as_ref().or(asked.branch.as_ref());
    Ok(Read {
        name: named_after.and_then(name_of_branch),
        branch: asked
            .branch
            .clone()
            .or(typed)
            .or_else(of_name)
            .ok_or(StartWorkspaceError::NoName)?,
    })
}

/// What a workspace on `branch`, which is there, is called: as I set it, or after the branch.
fn name_on(
    asked: &ProposeWorkspace,
    branch: &BranchName,
) -> Result<WantedName, StartWorkspaceError> {
    let set = asked.name.clone().map(WantedName::Chosen);
    set.or_else(|| name_of_branch(branch).map(WantedName::Proposed))
        .ok_or(StartWorkspaceError::NoName)
}

/// The branch that a few words give: `partition-metrics` for `Partition metrics`, `fix/the-offset` for `fix/The offset`.
fn in_words(input: &str) -> Option<BranchName> {
    let parts = input.split('/').map(|part| {
        let mut part: String = slugify(part);
        if let Some((end, _)) = part.char_indices().nth(WorkspaceName::LONGEST) {
            part.truncate(end);
        }
        part.trim_end_matches('-').to_owned()
    });
    let parts: Vec<String> = parts.filter(|part| !part.is_empty()).collect();
    BranchName::new(&parts.join("/")).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_words_give_a_branch() {
        for (input, branch) in [
            ("Partition metrics", "partition-metrics"),
            ("fix/The offset", "fix/the-offset"),
            ("fix / offset!", "fix/offset"),
        ] {
            assert_eq!(in_words(input).expect("a branch").as_str(), branch);
        }
        assert_eq!(in_words("…"), None);
    }

    #[test]
    fn a_folder_that_begins_with_a_version_is_of_a_release() {
        let release = |folder: &str| {
            let folder = FolderName::new(folder).expect("a folder");
            release_of(&folder).map(|branch| branch.to_string())
        };

        assert_eq!(release("0.19"), Some("release/0.19".into()));
        assert_eq!(release("0.19-fixes"), Some("release/0.19".into()));
        assert_eq!(release("ideas"), None);
        assert_eq!(release("2026"), None);
    }
}
