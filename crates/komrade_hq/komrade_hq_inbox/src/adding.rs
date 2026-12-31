//! The repositories that I asked to add to a workspace, until each is answered and the inbox says so.

use std::collections::{BTreeMap, BTreeSet};

use komrade_hq_shell::{Failure, Group, Kind, Offer, Symbol, Then, Timestamp, Toast, ToastSubject};
use komrade_kernel::{Repository, WorkspaceAddress};
use komrade_review_api::{Inbox, Row};

use crate::arrange::{self, Attached};
use crate::homes::{NotKnown, Settling};
use crate::state::{InboxCommand, InboxState};
use crate::tiles;
use crate::words;

/// What came of adding a repository to a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdditionOutcome {
    /// Its worktree is there.
    Added,
    /// It is not. `reason` is why, in the words of the daemon, or why the daemon was not asked.
    Refused { reason: String },
    /// No answer came, so it may be there, or come still.
    NotKnown { reason: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Progress {
    /// The daemon did not answer yet.
    Running,
    /// The daemon added it, and the inbox does not say so yet.
    Added,
}

type Asked = (WorkspaceAddress, Repository);

/// The additions of one window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Additions {
    asked: BTreeMap<Asked, Progress>,
    /// Those of which a toast says that they were not added, or that nobody knows.
    refused: BTreeSet<Asked>,
    /// Those of `refused` that nobody knows of.
    not_known: NotKnown<Asked>,
}

fn subject((workspace, repository): &Asked) -> ToastSubject {
    ToastSubject::new(format!("addition:{workspace}:{repository}"))
}

impl Additions {
    /// I chose to add `repository` to `workspace`. Returns the refusal of before that is over now.
    pub(crate) fn ask(
        &mut self,
        workspace: WorkspaceAddress,
        repository: Repository,
    ) -> Option<ToastSubject> {
        let asked = (workspace, repository);
        self.not_known.forget(&asked);
        let over = self.refused.remove(&asked).then(|| subject(&asked));
        self.asked.insert(asked, Progress::Running);
        over
    }

    /// Takes in what came of adding `repository` to `workspace`, and returns what there is to say.
    pub(crate) fn answer(
        &mut self,
        workspace: WorkspaceAddress,
        repository: Repository,
        outcome: AdditionOutcome,
    ) -> Option<Toast> {
        let asked = (workspace, repository);
        let progress = self.asked.get_mut(&asked)?;
        let failure = match outcome {
            AdditionOutcome::Added => {
                *progress = Progress::Added;
                return None;
            }
            AdditionOutcome::Refused { reason } => Failure::NotDone { reason },
            AdditionOutcome::NotKnown { reason } => {
                self.not_known.insert(asked.clone());
                Failure::NotKnown { reason }
            }
        };
        self.asked.remove(&asked);
        let (workspace, repository) = &asked;
        let toast = words::was_not_added(subject(&asked), repository.name(), workspace, failure);
        self.refused.insert(asked);
        Some(toast)
    }

    /// Lets go of what `inbox` settles, and returns the refusals that are over: the daemon may have made after all what
    /// it could not, and I may have added it on the command line. That nobody knows is over with the workspace too.
    pub(crate) fn settle(
        &mut self,
        inbox: &Inbox,
        settling: &Settling,
        now: Timestamp,
    ) -> Vec<ToastSubject> {
        if self.asked.is_empty() && self.refused.is_empty() {
            return Vec::new();
        }
        self.asked.retain(|(workspace, repository), progress| {
            let is_offered =
                || row_of(inbox, workspace).is_some_and(|row| row.can_join.contains(repository));
            *progress == Progress::Running || is_offered()
        });
        let is_there = |(workspace, repository): &Asked| {
            row_of(inbox, workspace).is_some_and(|row| {
                let own = repository_in(row, repository);
                own.is_some_and(|own| own.badges.is_empty()) && !row.can_join.contains(repository)
            })
        };
        let has_a_row = |(workspace, _): &Asked| row_of(inbox, workspace).is_some();
        let gone = self.not_known.follow(has_a_row, settling, now);
        let is_over = |asked: &Asked| is_there(asked) || gone.contains(asked);
        let over: Vec<_> = self.refused.extract_if(.., |it| is_over(it)).collect();
        for asked in &over {
            self.not_known.forget(asked);
        }
        over.iter().map(subject).collect()
    }

    /// When the first of those that nobody knows of is gone with its workspace.
    pub(crate) fn wakes_at(&self, settling: &Settling) -> Option<Timestamp> {
        self.not_known.wakes_at(settling)
    }

    pub(crate) fn is_running(&self, workspace: &WorkspaceAddress, repository: &Repository) -> bool {
        let mut asked = self.asked.keys();
        asked.any(|(of, it)| of == workspace && it == repository)
    }

    /// Whether any repository is being added.
    pub(crate) fn is_adding(&self) -> bool {
        !self.asked.is_empty()
    }

    /// The repositories that are being added to the workspace of `row` and that it has no row for yet.
    pub(crate) fn on_their_way_to(&self, row: &Row) -> Vec<&Repository> {
        let Some(address) = address_of(row) else {
            return Vec::new();
        };
        let asked = self.asked.keys().filter(|(of, _)| *of == address);
        asked
            .map(|(_, repository)| repository)
            .filter(|repository| repository_in(row, repository).is_none())
            .collect()
    }
}

/// The address of the workspace that `row` is of. A worktree that nobody adopted has none.
pub(crate) fn address_of(row: &Row) -> Option<WorkspaceAddress> {
    let address = row.full_title.as_ref().filter(|_| row.adoption.is_none())?;
    address.parse().ok()
}

pub(crate) fn row_of<'a>(inbox: &'a Inbox, workspace: &WorkspaceAddress) -> Option<&'a Row> {
    let title = workspace.to_string();
    arrange::every_row(inbox)
        .find(|row| row.adoption.is_none() && row.full_title.as_ref() == Some(&title))
}

/// The row of `repository` in the workspace of `row`.
fn repository_in<'a>(row: &'a Row, repository: &Repository) -> Option<&'a Row> {
    let mut repositories = row
        .children
        .iter()
        .filter(|child| tiles::is_repository_of(child, row));
    repositories.find(|child| {
        child
            .change_ref()
            .is_some_and(|change| change.repository == *repository)
    })
}

/// Whether `inbox` says that `repository` can be added to `workspace`, and nobody does that yet.
pub(crate) fn may_add(
    inbox: &InboxState,
    workspace: &WorkspaceAddress,
    repository: &Repository,
) -> bool {
    !inbox.additions().is_running(workspace, repository)
        && row_of(inbox.inbox(), workspace).is_some_and(|row| row.can_join.contains(repository))
}

/// The commands that add a repository to the open workspace: one for each that its project has and it lacks.
pub(crate) fn commands(inbox: &InboxState) -> Vec<Offer<InboxCommand>> {
    let Some(row) = inbox.open_tile() else {
        return Vec::new();
    };
    let Some(workspace) = address_of(row) else {
        return Vec::new();
    };
    let offer = |repository: &Repository| {
        let name = repository.name();
        let is_alone = row.can_join.iter().filter(|it| it.name() == name).count() == 1;
        let called = match is_alone {
            true => name.to_owned(),
            false => format!("{}/{name}", repository.owner()),
        };
        Offer {
            id: format!("add-repository:{repository}"),
            under: "Commands",
            kind: Some(Kind::Acts),
            symbol: Some(Symbol::New),
            title: format!("Add {called}"),
            beside: format!("to {}", row.title),
            right: String::new(),
            mark: None,
            words: format!("{} repository {repository}", Group::Workspace.title()),
            command: InboxCommand::AddRepository {
                workspace: workspace.clone(),
                repository: repository.clone(),
            },
            then: Then::Closes,
        }
    };
    let can_join = row.can_join.iter();
    can_join
        .filter(|it| !inbox.additions().is_running(&workspace, it))
        .map(offer)
        .collect()
}
