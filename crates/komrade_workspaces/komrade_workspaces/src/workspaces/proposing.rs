//! What a workspace would be, before I ask for it: what I typed is read as a name or as a branch, and compared with
//! what is there.
//!
//! Every client asks here, so that all of them read my words in one way.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use komrade_kernel::{
    BranchName, BranchNameError, FactoryName, FolderName, Repository, WorkspaceAddress,
    WorkspaceName,
};

use super::starting::{Wanted, WantedBranch, WantedName, name_of_branch};
use super::{Answer, Output, RequestId, StartWorkspace, StartWorkspaceError, Workspaces};
use crate::contracts::{ReadTakenError, Standing, Taken};
use crate::naming::slugify;
use crate::workspace::{Placement, Workspace};

/// More than I read at a glance would be a list to search.
const MOST_PROPOSALS: usize = 3;

/// A workspace that I think of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposeWorkspace {
    pub factory: FactoryName,
    /// The folder of the factory that it would go in, from the top.
    pub folders: Vec<FolderName>,
    /// What I typed: a name or a branch.
    pub input: String,
    /// The name that I set myself.
    pub name: Option<WorkspaceName>,
    /// The branch that I set myself. It is checked out when it is there, and new otherwise.
    pub branch: Option<BranchName>,
    /// The repositories it touches, as [`StartWorkspace::repositories`] says it.
    pub repositories: Vec<Repository>,
    pub base: Option<BranchName>,
}

/// What a workspace that I think of is.
///
/// The first two are what [`StartWorkspace`] makes when it is asked for just this name, branch and repositories.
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
}

/// A branch in one repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchIn {
    pub repository: Repository,
    pub branch: BranchName,
    pub standing: Standing,
}

/// Which branches a workspace in a folder of a factory can start from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListBranches {
    pub factory: FactoryName,
    pub folders: Vec<FolderName>,
}

/// What a new workspace can start from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BranchesToStartFrom {
    /// Every repository of the factory.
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
    /// With the branches that are compared with the ones of `origin`.
    Workspace(ProposeWorkspace, Clones, BTreeSet<BranchName>),
    Branches(ListBranches, Clones),
}

/// The clone of each repository of a factory. None when this machine has none.
type Clones = BTreeMap<Repository, Option<PathBuf>>;

/// What I typed, as names.
struct Read {
    branch: BranchName,
    name: Option<WorkspaceName>,
}

impl Workspaces {
    pub(super) fn propose(&mut self, id: RequestId, asked: ProposeWorkspace) -> Output {
        let says_nothing =
            asked.input.trim().is_empty() && asked.name.is_none() && asked.branch.is_none();
        if says_nothing {
            return proposed(id, Ok(Vec::new()));
        }
        if is_number_or_link(&asked.input) {
            return proposed(id, Err(StartWorkspaceError::NumberOrLink));
        }
        let typed = read(&asked).ok().map(|read| read.branch);
        let compare: BTreeSet<_> = typed.into_iter().chain(asked.base.clone()).collect();
        self.read_for(id, asked, compare)
            .unwrap_or_else(|error| proposed(id, Err(error)))
    }

    /// Asks for what is taken, and for how each branch of `compare` stands, to say what `asked` may mean.
    fn read_for(
        &mut self,
        id: RequestId,
        asked: ProposeWorkspace,
        compare: BTreeSet<BranchName>,
    ) -> Result<Output, StartWorkspaceError> {
        let (clones, output) =
            self.read_branches(id, &asked.factory, &asked.folders, compare.clone())?;
        self.proposing
            .insert(id, Proposing::Workspace(asked, clones, compare));
        Ok(output)
    }

    pub(super) fn list_branches(&mut self, id: RequestId, asked: ListBranches) -> Output {
        match self.read_branches(id, &asked.factory, &asked.folders, BTreeSet::new()) {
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
            Proposing::Workspace(asked, clones, mut compared) => {
                let proposals = taken.and_then(|taken| self.proposals(&asked, &clones, &taken));
                let before = compared.len();
                compared.extend(proposals.iter().flatten().filter_map(Proposal::checks_out));
                if compared.len() == before {
                    return proposed(id, proposals);
                }
                // Which branches have my words in their names is known only now.
                self.read_for(id, asked, compared)
                    .unwrap_or_else(|error| proposed(id, Err(error)))
            }
            Proposing::Branches(asked, clones) => Output::Answer {
                id,
                answer: Answer::Branches(taken.map(|taken| to_start_from(&asked, &clones, &taken))),
            },
        }
    }

    /// Asks for the branches of every repository of `factory`, and for what is in the directory of `folders`.
    fn read_branches(
        &self,
        id: RequestId,
        name: &FactoryName,
        folders: &[FolderName],
        compare: BTreeSet<BranchName>,
    ) -> Result<(Clones, Output), StartWorkspaceError> {
        let (factory, workspaces, _) = self.loaded_factory(name)?;
        let directory = factory.stated.directory.as_deref().ok_or_else(|| {
            StartWorkspaceError::NoDirectory {
                factory: name.clone(),
            }
        })?;
        let within = directory.join(self.directory_of(name, workspaces, folders));
        let clones: Clones = self
            .repositories_of(name, factory)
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

    /// What `asked` may mean, the best first.
    fn proposals(
        &self,
        asked: &ProposeWorkspace,
        clones: &Clones,
        taken: &Taken,
    ) -> Result<Vec<Proposal>, StartWorkspaceError> {
        let (_, workspaces, _) = self.loaded_factory(&asked.factory)?;
        let is_there = |workspace: &&Workspace| workspace.archived_at.is_none();
        let branches = branches_of(asked, clones, taken);
        let read = read(asked)?;
        let mut proposals = Vec::new();

        let name = asked.name.as_ref().or(read.name.as_ref());
        let of_name = name.map(|name| WorkspaceAddress {
            factory: asked.factory.clone(),
            folders: asked.folders.clone(),
            name: name.clone(),
        });
        let on_branch = branches
            .get(&read.branch)
            .map(|having| self.on_branch(asked, &read.branch, having, clones, taken))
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
                workspace: workspace.address.clone(),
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
                    Err(error) => refused = refused.or(Some(error)),
                }
            }
        }

        let words: Vec<String> = asked
            .input
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        let is_meant = |text: &str| {
            let text = text.to_lowercase();
            !words.is_empty() && words.iter().all(|word| text.contains(word.as_str()))
        };
        let alike = workspaces
            .values()
            .filter(is_there)
            .filter(|it| is_meant(it.address.name.as_str()) || is_meant(&it.title))
            .map(|it| Proposal::Open {
                workspace: it.address.clone(),
                branch: None,
            });
        let branches_alike = branches
            .iter()
            .filter(|(branch, _)| **branch != read.branch && is_meant(branch.as_str()))
            .filter_map(|(branch, having)| {
                self.on_branch(asked, branch, having, clones, taken).ok()
            });
        // With a name or a branch that I set, what else my words may mean is nothing I ask for.
        if asked.name.is_none() && asked.branch.is_none() {
            for proposal in alike.chain(branches_alike) {
                if proposals.len() >= MOST_PROPOSALS {
                    break;
                }
                if !proposals.iter().any(|other| other.is_same_as(&proposal)) {
                    proposals.push(proposal);
                }
            }
        }
        match refused {
            Some(error) if proposals.is_empty() => Err(error),
            _ => Ok(proposals),
        }
    }

    /// What there is to do with `branch`, which the repositories `having` have.
    fn on_branch(
        &self,
        asked: &ProposeWorkspace,
        branch: &BranchName,
        having: &[Repository],
        clones: &Clones,
        taken: &Taken,
    ) -> Result<Proposal, StartWorkspaceError> {
        let in_clones = having
            .iter()
            .filter_map(|repository| Some((repository, clones.get(repository)?.as_deref()?)));
        if let Some(path) = self.checked_out(&asked.factory, branch, in_clones, taken) {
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
        let name = asked.name.clone().map(WantedName::Chosen);
        let wanted = Wanted {
            name: name
                .or_else(|| name_of_branch(branch).map(WantedName::Proposed))
                .ok_or(StartWorkspaceError::NoName)?,
            branch: WantedBranch::Existing(branch.clone()),
        };
        let start = StartWorkspace {
            repositories: having.to_vec(),
            ..to_start(asked)
        };
        let (starting, _) = self.prepared(&start, wanted)?;
        let made = self.placed_among(starting, taken)?;
        let stands = made.worktrees.iter().zip(&made.workspace.repositories);
        let stands = stands
            .filter_map(|(it, of)| branch_in(&of.repository, branch, &it.clone, taken))
            .collect();
        let made = made.workspace;
        Ok(Proposal::Checkout {
            stands,
            repositories: repositories_of(&made),
            workspace: made.address,
            branch: branch.clone(),
        })
    }

    /// The new workspace on a new branch that `asked` is.
    fn new_on(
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
        let starts_from = made.worktrees.iter().zip(&made.workspace.repositories);
        let starts_from = starts_from
            .filter_map(|(it, of)| branch_in(&of.repository, of.base.as_ref()?, &it.clone, taken))
            .collect();
        let made = made.workspace;
        let branches = made.repositories.first().map(|it| &it.branches);
        let branch = branches.and_then(|branches| branches.first()).cloned();
        Ok(Proposal::New {
            starts_from,
            repositories: repositories_of(&made),
            to_clone: missing
                .values()
                .map(|url| url.repository().clone())
                .collect(),
            workspace: made.address,
            branch: branch.unwrap_or_else(|| read.branch.clone()),
        })
    }
}

impl Proposal {
    /// The branch that is there and that it checks out.
    fn checks_out(&self) -> Option<BranchName> {
        match self {
            Self::Checkout { branch, .. } => Some(branch.clone()),
            Self::New { .. } | Self::Open { .. } | Self::CheckedOutAt { .. } => None,
        }
    }

    /// Whether choosing either comes to the same.
    fn is_same_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Open { workspace, .. }, Self::Open { workspace: one, .. }) => workspace == one,
            _ => self == other,
        }
    }
}

fn proposed(id: RequestId, proposals: Result<Vec<Proposal>, StartWorkspaceError>) -> Output {
    Output::Answer {
        id,
        answer: Answer::Proposed(proposals),
    }
}

fn to_start(asked: &ProposeWorkspace) -> StartWorkspace {
    StartWorkspace {
        factory: asked.factory.clone(),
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
    let touched = workspace.repositories.iter();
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

/// Whether `input` is the number of an issue or a pull request, `#1234`, `w#1234` or `1234`, or has a link in it.
fn is_number_or_link(input: &str) -> bool {
    let is_link = |word: &str| word.starts_with("https://") || word.starts_with("http://");
    let input = input.trim();
    let (code, number) = input.split_once('#').unwrap_or(("", input));
    let is_number = !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit())
        && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    is_number || input.split_whitespace().any(is_link)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_links_are_told_from_names() {
        for input in ["#1234", "w#1234", " 1234 ", "see https://example.com/a"] {
            assert!(is_number_or_link(input), "{input}");
        }
        for input in [
            "",
            "#",
            "fix #12 again",
            "0.19",
            "fix/1234",
            "partition metrics",
        ] {
            assert!(!is_number_or_link(input), "{input}");
        }
    }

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
