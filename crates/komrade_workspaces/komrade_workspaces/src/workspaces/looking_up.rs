//! A workspace that is to start from a pull request or an issue: which one a number or a link names, and what would be
//! made of it.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{BranchName, ItemNumber, ItemReference, Repository, WorkspaceName};

use super::proposing::{About, Clones, Proposal, ProposeWorkspace, Read, proposed};
use super::starting::WantedName;
use super::{Output, RequestId, StartWorkspaceError, Workspaces};
use crate::contracts::Taken;
use crate::discovered::proposed_name;
use crate::item::{ForgeItem, ItemKind, LookedUp};
use crate::naming::words_of_title;

/// For how long an answer of the forges counts. Each other field that I fill in for one number asks for a proposal
/// again, and asks no forge.
pub(super) const REMEMBERED_FOR: TimeDelta = TimeDelta::seconds(60);

/// What the forges said last of a number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Remembered {
    number: ItemNumber,
    found: BTreeMap<Repository, LookedUp>,
    at: DateTime<Utc>,
}

/// What is asked of the forges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Question {
    number: ItemNumber,
    repositories: BTreeSet<Repository>,
}

impl Workspaces {
    /// What is known of `reference`, or the question to the forges what it is.
    pub(super) fn propose_item(
        &mut self,
        id: RequestId,
        asked: ProposeWorkspace,
        reference: ItemReference,
        now: DateTime<Utc>,
    ) -> Output {
        let question = match self.question(&asked, reference) {
            Ok(question) => question,
            Err(error) => return proposed(id, Err(error)),
        };
        if let Some(found) = self.remembered(&question, now) {
            return self.found_items(id, asked, &question, &found);
        }
        let Question {
            number,
            repositories,
        } = question.clone();
        let ask = asked.ask;
        self.looking_up.insert(id, (asked, question));
        Output::LookUp {
            id,
            number,
            repositories,
            ask,
        }
    }

    /// The forges said what they `found` for the request `id`.
    pub(super) fn looked_up(
        &mut self,
        id: RequestId,
        mut found: BTreeMap<Repository, LookedUp>,
        now: DateTime<Utc>,
    ) -> Vec<Output> {
        let Some((asked, question)) = self.looking_up.remove(&id) else {
            return Vec::new();
        };
        let is_known = |it: &LookedUp| {
            matches!(
                it,
                LookedUp::Found(_) | LookedUp::Nothing | LookedUp::NoForge
            )
        };
        // What a forge did not say is asked again.
        if found.values().all(is_known) {
            self.remembered = Some(Remembered {
                number: question.number,
                found: found.clone(),
                at: now,
            });
        } else {
            self.remember_while_off(question.number, &mut found);
        }
        vec![self.found_items(id, asked, &question, &found)]
    }

    /// A forge that is off is asked once when I say so, and never again by itself: until I look another number up,
    /// what it said stays, as of then.
    fn remember_while_off(&self, number: ItemNumber, found: &mut BTreeMap<Repository, LookedUp>) {
        let Some(remembered) = self.remembered.as_ref().filter(|it| it.number == number) else {
            return;
        };
        let off = found
            .iter_mut()
            .filter(|(_, it)| **it == LookedUp::SwitchedOff);
        for (repository, looked_up) in off {
            if let Some(LookedUp::Found(item)) = remembered.found.get(repository) {
                *looked_up = LookedUp::Found(ForgeItem {
                    as_of: item.as_of.or(Some(remembered.at)),
                    ..item.clone()
                });
            }
        }
    }

    fn remembered(
        &self,
        question: &Question,
        now: DateTime<Utc>,
    ) -> Option<BTreeMap<Repository, LookedUp>> {
        let remembered = self.remembered.as_ref()?;
        let is_the_one = remembered.number == question.number
            && now - remembered.at < REMEMBERED_FOR
            && question
                .repositories
                .iter()
                .all(|it| remembered.found.contains_key(it));
        is_the_one.then(|| {
            let mut found = remembered.found.clone();
            found.retain(|repository, _| question.repositories.contains(repository));
            found
        })
    }

    /// Which number `reference` names, and in which repositories of the project that is `asked` about.
    fn question(
        &self,
        asked: &ProposeWorkspace,
        reference: ItemReference,
    ) -> Result<Question, StartWorkspaceError> {
        let (project, _, _) = self.loaded_project(&asked.project)?;
        let mut repositories = self.repositories_of(&asked.project, project);
        let number = match reference {
            ItemReference::Number { number } => number,
            ItemReference::InRepository { called, number } => {
                let codes = &project.stated.codes;
                let has_code =
                    |it: &Repository| codes.get(it).is_some_and(|code| code.as_str() == called);
                let coded = repositories.iter().find(|it| has_code(it)).cloned();
                match coded {
                    Some(coded) => repositories = BTreeSet::from([coded]),
                    None => repositories.retain(|it| it.name().eq_ignore_ascii_case(&called)),
                }
                if repositories.is_empty() {
                    return Err(StartWorkspaceError::NoRepositoryCalled {
                        called,
                        project: asked.project.clone(),
                    });
                }
                number
            }
            ItemReference::Link { repository, number } => {
                if !repositories.contains(&repository) {
                    return Err(self.not_in_the_project(repository));
                }
                repositories = BTreeSet::from([repository]);
                number
            }
        };
        if repositories.is_empty() {
            return Err(self.no_repository(&asked.project));
        }
        Ok(Question {
            number,
            repositories,
        })
    }

    /// Where `repository` is, which the project that I look at does not have.
    fn not_in_the_project(&self, repository: Repository) -> StartWorkspaceError {
        let mut projects = self.projects.iter();
        let other = projects
            .find(|(name, project)| self.repositories_of(name, project).contains(&repository));
        match other {
            Some((project, _)) => StartWorkspaceError::OfOtherProject {
                project: project.clone(),
                repository,
            },
            None => StartWorkspaceError::OfNoProject { repository },
        }
    }

    /// Asks for what is taken, to say what can be made of what was `found`.
    fn found_items(
        &mut self,
        id: RequestId,
        asked: ProposeWorkspace,
        question: &Question,
        found: &BTreeMap<Repository, LookedUp>,
    ) -> Output {
        let items: Vec<ForgeItem> = found
            .values()
            .filter_map(|it| match it {
                LookedUp::Found(item) => Some(item.clone()),
                _ => None,
            })
            .collect();
        if items.is_empty() {
            return self.as_a_name(id, asked, question.number, not_found(question, found));
        }
        let of_pull_requests = items.iter().filter_map(|item| match &item.kind {
            ItemKind::PullRequest { branch, .. } => Some(branch.clone()),
            ItemKind::Issue { .. } => None,
        });
        let compare = of_pull_requests
            .chain(asked.base.clone())
            .chain(asked.branch.clone())
            .collect();
        self.read_for(id, asked, About::Items(items), compare)
            .unwrap_or_else(|error| proposed(id, Err(error)))
    }

    /// Asks for what is taken, to say what a workspace would be that is called after `number`, which is nothing because
    /// of `error`.
    fn as_a_name(
        &mut self,
        id: RequestId,
        asked: ProposeWorkspace,
        number: ItemNumber,
        error: StartWorkspaceError,
    ) -> Output {
        let asked = ProposeWorkspace {
            input: number.to_string(),
            name: asked
                .name
                .or_else(|| WorkspaceName::new(&number.to_string()).ok()),
            ..asked
        };
        let compare = asked.base.iter().chain(&asked.branch).cloned().collect();
        self.read_for(id, asked, About::NoItem(error), compare)
            .unwrap_or_else(|error| proposed(id, Err(error)))
    }

    /// What can be made of each of `items`, in their order.
    pub(super) fn of_items(
        &self,
        asked: &ProposeWorkspace,
        items: &[ForgeItem],
        clones: &Clones,
        taken: &Taken,
    ) -> Vec<Proposal> {
        let of_item = |item| self.of_item(asked, item, clones, taken);
        items.iter().map(of_item).collect()
    }

    /// What can be made of `item`, or why nothing can.
    pub(super) fn of_item(
        &self,
        asked: &ProposeWorkspace,
        item: &ForgeItem,
        clones: &Clones,
        taken: &Taken,
    ) -> Proposal {
        let makes = match &item.kind {
            ItemKind::PullRequest {
                branch, from_fork, ..
            } => match from_fork {
                true => Err(StartWorkspaceError::FromFork {
                    number: item.number,
                }),
                false => self.of_pull_request(asked, item, branch, clones, taken),
            },
            ItemKind::Issue { .. } => self.of_issue(asked, item, clones, taken),
        };
        match makes {
            Ok(makes) => Proposal::OfItem {
                item: item.clone(),
                makes: Box::new(makes),
            },
            Err(error) => Proposal::Refused {
                item: item.clone(),
                error: Box::new(error),
            },
        }
    }

    /// A workspace that has the `branch` of the pull request `item` checked out.
    fn of_pull_request(
        &self,
        asked: &ProposeWorkspace,
        item: &ForgeItem,
        branch: &BranchName,
        clones: &Clones,
        taken: &Taken,
    ) -> Result<Proposal, StartWorkspaceError> {
        if asked.branch.as_ref().is_some_and(|set| set != branch) {
            return Err(StartWorkspaceError::HasItsBranch {
                number: item.number,
                branch: branch.clone(),
            });
        }
        let name = match &asked.name {
            Some(name) => WantedName::Chosen(name.clone()),
            None => WantedName::Proposed(name_of(item)?),
        };
        let having = [item.repository.clone()];
        self.on_branch(asked, branch, name, &having, clones, taken)
    }

    /// The workspace that is on the issue `item` already, or a new one.
    fn of_issue(
        &self,
        asked: &ProposeWorkspace,
        item: &ForgeItem,
        clones: &Clones,
        taken: &Taken,
    ) -> Result<Proposal, StartWorkspaceError> {
        let name = name_of(item)?;
        let wanted = match &asked.name {
            Some(name) => WantedName::Chosen(name.clone()),
            None => WantedName::Proposed(name.clone()),
        };
        let clone = clones.get(&item.repository).and_then(Option::as_ref);
        let branches = clone.and_then(|clone| taken.branches.get(clone));
        let is_its = |branch: &&BranchName| match &asked.branch {
            Some(set) => *branch == set,
            None => is_of_issue(branch, item.number),
        };
        let having = [item.repository.clone()];
        let there: Vec<Proposal> = branches
            .into_iter()
            .flatten()
            .filter(is_its)
            .map(|branch| self.on_branch(asked, branch, wanted.clone(), &having, clones, taken))
            .collect::<Result<_, _>>()?;
        let is_open = |proposal: &&Proposal| matches!(proposal, Proposal::Open { .. });
        if let Some(there) = there.iter().find(is_open).or(there.first()) {
            return Ok(there.clone());
        }
        let branch = BranchName::new(&format!("{}-{name}", item.number))
            .map_err(|_| StartWorkspaceError::NoName)?;
        let read = Read {
            branch: asked.branch.clone().unwrap_or(branch),
            name: Some(name),
        };
        let mut repositories = having.to_vec();
        let others = asked.repositories.iter();
        repositories.extend(others.filter(|it| **it != item.repository).cloned());
        let asked = ProposeWorkspace {
            repositories,
            ..asked.clone()
        };
        self.new_on(&asked, &read, taken)
    }
}

/// Why none of what was `found` is an item: what is not known comes before what is not there.
fn not_found(question: &Question, found: &BTreeMap<Repository, LookedUp>) -> StartWorkspaceError {
    let number = question.number;
    let mut nothing_in = Vec::new();
    let mut switched_off = None;
    let mut no_forge = None;
    for (repository, looked_up) in found {
        match looked_up {
            LookedUp::NotAnswered { reason } => {
                return StartWorkspaceError::NotLookedUp {
                    number,
                    reason: reason.clone(),
                };
            }
            LookedUp::NotShown => {
                return StartWorkspaceError::NotLookedUp {
                    number,
                    reason: format!("its forge has no `{repository}` that your account may read"),
                };
            }
            LookedUp::SwitchedOff => switched_off = Some(repository.host().to_owned()),
            LookedUp::NoForge => no_forge = Some(repository.clone()),
            LookedUp::Found(_) | LookedUp::Nothing => nothing_in.push(repository.clone()),
        }
    }
    match (switched_off, no_forge) {
        (Some(host), _) => StartWorkspaceError::ForgeSwitchedOff { number, host },
        (None, Some(repository)) if nothing_in.is_empty() => {
            StartWorkspaceError::NoForge { repository }
        }
        (None, _) => StartWorkspaceError::NoItem {
            number,
            repositories: nothing_in,
        },
    }
}

/// The name of a workspace on `item`: the first words of its title that say something, or else its number.
fn name_of(item: &ForgeItem) -> Result<WorkspaceName, StartWorkspaceError> {
    let kind = match item.kind {
        ItemKind::Issue { .. } => "issue",
        ItemKind::PullRequest { .. } => "pull",
    };
    proposed_name(&words_of_title(&item.title))
        .or_else(|| proposed_name(&format!("{kind}-{}", item.number)))
        .ok_or(StartWorkspaceError::NoName)
}

/// Whether `branch` was made for the issue `number`: `1234-retry-failed-uploads`, or `fix/1234-retry`.
fn is_of_issue(branch: &BranchName, number: ItemNumber) -> bool {
    let last = branch.as_str().rsplit('/').next().unwrap_or_default();
    let rest = last.strip_prefix(&number.to_string());
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_is_of_an_issue_when_its_last_part_begins_with_the_number() {
        let number = ItemNumber::new(12).expect("a number");
        let is_its =
            |branch: &str| is_of_issue(&BranchName::new(branch).expect("a branch"), number);

        for branch in ["12-retry", "fix/12-retry", "12"] {
            assert!(is_its(branch), "{branch}");
        }
        for branch in ["123-retry", "retry-12", "12/retry", "v12-retry"] {
            assert!(!is_its(branch), "{branch}");
        }
    }
}
