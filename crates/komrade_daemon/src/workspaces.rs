//! What the workspaces are told of the fleet, the factories that this daemon is the hub of, and what they and the
//! sessions tell each other.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use komrade_fleet::{FactoryWorkspaces, FactoryWorkspacesError, FleetDirectory};
use komrade_kernel::{FactoryName, WorkspaceAddress};
use komrade_review::{ChangeId, CommitId, MergedAt as ReviewSays};
use komrade_review_server::ReviewServer;
use komrade_sessions_api::{Place, SessionList, StartSession, TerminalState};
use komrade_workspaces::{
    BranchAt, Contents, EnrollError, FirstSession, HubFactory, MergedAt, Merges, Occupants,
    Premises, ReadOccupantsError, Tree, VacateError, Workspace,
};

use crate::control::Mounted;

/// Every factory of `directory` whose hub is this machine, with its directory here.
pub(crate) fn hub_factories(directory: &FleetDirectory) -> Vec<HubFactory> {
    directory
        .factories()
        .filter(|factory| factory.hub() == directory.this_machine())
        .map(|factory| HubFactory {
            name: factory.name().clone(),
            aliases: factory.aliases().clone(),
            directory: directory
                .directory_of(factory.name())
                .map(|directory| directory.as_path().into()),
            repositories: factory.repositories().iter().cloned().collect(),
            default_repositories: factory.default_repositories().iter().cloned().collect(),
        })
        .collect()
}

/// The workspaces, as what is left in the factories of the fleet.
pub(crate) struct WorkspacesInFactories(pub(crate) Arc<Mounted>);

impl FactoryWorkspaces for WorkspacesInFactories {
    async fn left_in(
        &self,
        factory: &FactoryName,
    ) -> Result<BTreeSet<WorkspaceAddress>, FactoryWorkspacesError> {
        let left = match self.0.workspaces.get() {
            Some(workspaces) => workspaces.left_in(factory).await,
            None => None,
        };
        let Some(left) = left else {
            let reason = "the workspaces do not run in this daemon".to_owned();
            return Err(FactoryWorkspacesError { reason });
        };
        left.map_err(|error| FactoryWorkspacesError {
            reason: error.to_string(),
        })
    }
}

/// Why nothing is known of the sessions in a workspace while none are served.
const NO_SESSIONS: &str = "the sessions do not run in this daemon, so nothing can say whether one runs in the workspace, or end it";

/// The sessions, as what runs in the workspaces.
pub(crate) struct SessionsInWorkspaces(pub(crate) Arc<Mounted>);

impl Occupants for SessionsInWorkspaces {
    async fn enroll(
        &self,
        workspace: &WorkspaceAddress,
        directory: &Path,
    ) -> Result<(), EnrollError> {
        let Some(sessions) = self.0.sessions.get() else {
            let reason = NO_SESSIONS.to_owned();
            return Err(EnrollError { reason });
        };
        let enrolled = sessions.enroll(workspace, directory).await;
        enrolled.map_err(|error| EnrollError {
            reason: error.reason,
        })
    }

    async fn vacate(
        &self,
        workspace: &WorkspaceAddress,
        premises: &Premises,
    ) -> Result<(), VacateError> {
        let Some(sessions) = self.0.sessions.get() else {
            let reason = NO_SESSIONS.to_owned();
            return Err(VacateError { reason });
        };
        let places = places_of(workspace, premises.directory.as_ref(), &premises.of_others);
        let going = premises.worktrees.clone();
        let vacated = sessions.vacate(workspace, places, going).await;
        vacated.map_err(|error| VacateError {
            reason: error.reason,
        })
    }

    async fn within(&self, directory: &Path) -> Result<BTreeSet<String>, ReadOccupantsError> {
        let not_known = |reason: &str| ReadOccupantsError {
            reason: reason.to_owned(),
        };
        let Some(list_sessions) = self.0.list_sessions.get() else {
            return Err(not_known(NO_SESSIONS));
        };
        let Some(list) = list_sessions().await else {
            return Err(not_known("the sessions could not be listed"));
        };
        let directory = directory.to_path_buf();
        tokio::task::spawn_blocking(move || sessions_within(&list, &directory))
            .await
            .map_err(|error| not_known(&error.to_string()))
    }
}

/// The sessions of `list` in `directory`, or in one in it, by their tmux sessions: also one whose tmux session is down,
/// which starts there again.
fn sessions_within(list: &SessionList, directory: &Path) -> BTreeSet<String> {
    let resolved = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.into());
    let within = resolved(directory);
    list.sessions
        .iter()
        .filter(|session| session.state != TerminalState::Gone)
        .filter(|session| resolved(&session.directory).starts_with(&within))
        .map(|session| session.terminal.clone())
        .collect()
}

/// Review, as what the forges say of the branches of the workspaces. Without it, no forge is known.
pub(crate) struct MergesInReview(pub(crate) Option<ReviewServer>);

impl Merges for MergesInReview {
    async fn merged_at(&self, branch: &BranchAt) -> MergedAt {
        let Some(review) = &self.0 else {
            return MergedAt::NoForge;
        };
        let commit = match CommitId::new(&branch.commit) {
            Ok(commit) => commit,
            Err(error) => {
                let reason = error.to_string();
                return MergedAt::NotAnswered { reason };
            }
        };
        let change = ChangeId {
            repository: branch.repository.clone(),
            branch: branch.branch.clone(),
        };
        match review.merged_at(change, commit).await {
            Some(ReviewSays::Merged(merged)) => MergedAt::Merged {
                pull_request: merged.number.get(),
            },
            Some(ReviewSays::NotMerged) => MergedAt::NotMerged {
                repository: branch.repository.clone(),
                branch: branch.branch.clone(),
            },
            Some(ReviewSays::NotAnswered { error }) => MergedAt::NotAnswered {
                reason: error.to_string(),
            },
            Some(ReviewSays::NoForge) => MergedAt::NoForge,
            None => MergedAt::NotAnswered {
                reason: "review does not run any more".into(),
            },
        }
    }
}

/// Whose the directories of `workspace` are: its own `directory`, and nobody's where the checkouts `of_others` are.
fn places_of(
    workspace: &WorkspaceAddress,
    directory: Option<&PathBuf>,
    of_others: &[PathBuf],
) -> BTreeMap<PathBuf, Place> {
    let workspace = workspace.clone();
    let own = directory.map(|it| (it.clone(), Place::Workspace { workspace }));
    let of_others = of_others.iter().map(|path| (path.clone(), Place::Free));
    own.into_iter().chain(of_others).collect()
}

/// Whose each directory in `tree` is on this machine: a workspace's, or nobody's where a worktree is no workspace yet,
/// or is somebody else's in the way of one. Either may be in the directory of a workspace.
///
/// An archived workspace has no directory: what is there since is somebody else's.
pub(crate) fn places(tree: &Tree) -> BTreeMap<PathBuf, Place> {
    let mut places = BTreeMap::new();
    let mut rest: Vec<&Contents> = tree.factories.iter().map(|it| &it.contents).collect();
    while let Some(contents) = rest.pop() {
        for listed in &contents.workspaces {
            let Some(directory) = &listed.directory else {
                continue;
            };
            if listed.workspace.may_have_worktrees() {
                places.extend(places_of(
                    &listed.workspace.address,
                    Some(directory),
                    &listed.of_others,
                ));
            }
        }
        // What is there is not known, so nobody may take it for a free worktree.
        for unreadable in &contents.unreadable {
            places.extend(places_of(
                &unreadable.address,
                unreadable.directory.as_ref(),
                &[],
            ));
        }
        for discovered in &contents.discovered {
            let path = discovered.worktree.path.clone();
            places.entry(path).or_insert(Place::Free);
        }
        rest.extend(contents.folders.iter().map(|folder| &folder.contents));
    }
    places
}

/// The first session of `workspace`, which was made at `directory`, when it was asked for with one.
pub(crate) fn first_session(workspace: &Workspace, directory: PathBuf) -> Option<StartSession> {
    match workspace.first_session.as_ref()? {
        FirstSession::Shell => Some(StartSession {
            directory,
            place: Some(Place::Workspace {
                workspace: workspace.address.clone(),
            }),
            name: None,
            prompt: None,
        }),
    }
}

#[cfg(test)]
mod tests {
    use komrade_fleet::{Factory, FactoryDir, Machine, NamedRepositories};
    use komrade_kernel::{MachineName, NamedRepository};

    use super::*;

    #[test]
    fn the_factories_of_another_hub_are_left_out() {
        let laptop = MachineName::new("laptop").unwrap();
        let studio = MachineName::new("studio").unwrap();
        let platform: NamedRepository = "github.com/acme/platform".parse().unwrap();
        let docs: NamedRepository = "github.com/acme/docs".parse().unwrap();
        let named = |name: &str, hub: &MachineName| {
            Factory::new(
                FactoryName::new(name).unwrap(),
                BTreeSet::from([FactoryName::new(&format!("{name}-too")).unwrap()]),
                NamedRepositories::from_iter([platform.clone()]),
                hub.clone(),
            )
            .unwrap()
            .with_default_repositories(NamedRepositories::from_iter([docs.clone()]))
        };
        let mut directory = FleetDirectory::restore(
            laptop.clone(),
            [Machine::new(laptop.clone()), Machine::new(studio.clone())],
            [named("gmq", &studio)],
        )
        .unwrap();
        directory
            .declare(
                named("kp", &laptop),
                Some(FactoryDir::new("/git/kp").unwrap()),
            )
            .unwrap();

        let stated = hub_factories(&directory);

        assert_eq!(
            stated,
            [HubFactory {
                name: FactoryName::new("kp").unwrap(),
                aliases: BTreeSet::from([FactoryName::new("kp-too").unwrap()]),
                directory: Some("/git/kp".into()),
                repositories: BTreeSet::from([platform]),
                default_repositories: BTreeSet::from([docs]),
            }]
        );
    }

    #[test]
    fn the_place_of_a_directory_is_the_workspace_that_is_there_and_an_archived_one_is_nowhere() {
        use komrade_workspaces::{
            Discovered, FactoryStatus, FactoryTree, Folder, FoundWorktree, ListedUnreadable,
            ListedWorkspace, Placement, WorkspaceDir, WorktreeKind,
        };
        let kept = |address: &str| Workspace {
            metadata: Workspace::with_worktrees(),
            address: address.parse().unwrap(),
            machine: MachineName::new("laptop").unwrap(),
            directory: WorkspaceDir::new(Path::new("any")).unwrap(),
            title: String::new(),
            prompt: None,
            placement: Placement::Anywhere,
            parent: None,
            first_session: Some(FirstSession::Shell),
            repositories: vec![],
            archived_at: None,
            unfinished: None,
        };
        let listed = |workspace: Workspace, directory: Option<&str>| ListedWorkspace {
            workspace,
            directory: directory.map(Into::into),
            worktrees: vec![],
            of_others: vec![],
            not_finished: None,
        };
        let archived = Workspace {
            archived_at: Some(chrono::DateTime::UNIX_EPOCH),
            ..kept("kp/old")
        };
        let nested = Discovered {
            worktree: FoundWorktree {
                path: "/git/kp/0.19/main/nested".into(),
                origin: None,
                branch: None,
                kind: WorktreeKind::Linked,
            },
            factory: FactoryName::new("kp").unwrap(),
            proposed: None,
        };
        let in_folder = Contents {
            workspaces: vec![listed(kept("kp/0.19/main"), Some("/git/kp/0.19/main"))],
            discovered: vec![nested],
            unreadable: vec![ListedUnreadable {
                address: "kp/0.19/broken".parse().unwrap(),
                directory: Some("/git/kp/0.19/broken".into()),
                reason: "it is no document".into(),
            }],
            folders: vec![],
        };
        // It was cut off while it was made, and somebody else's checkout is where it was to be.
        let in_the_way = ListedWorkspace {
            of_others: vec!["/git/kp/fix-links".into()],
            ..listed(kept("kp/fix-links"), Some("/git/kp/fix-links"))
        };
        let tree = Tree {
            factories: vec![FactoryTree {
                name: FactoryName::new("kp").unwrap(),
                status: FactoryStatus::Ready,
                contents: Contents {
                    workspaces: vec![
                        listed(archived, Some("/git/kp/old")),
                        listed(kept("kp/elsewhere"), None),
                        in_the_way,
                    ],
                    discovered: vec![],
                    unreadable: vec![],
                    folders: vec![Folder {
                        name: "0.19".parse().unwrap(),
                        contents: in_folder,
                    }],
                },
            }],
            outside: vec![],
        };

        let workspace = "kp/0.19/main".parse().unwrap();
        let unreadable = Place::Workspace {
            workspace: "kp/0.19/broken".parse().unwrap(),
        };
        assert_eq!(
            places(&tree),
            BTreeMap::from([
                ("/git/kp/0.19/main".into(), Place::Workspace { workspace }),
                ("/git/kp/0.19/main/nested".into(), Place::Free),
                ("/git/kp/0.19/broken".into(), unreadable),
                ("/git/kp/fix-links".into(), Place::Free),
            ])
        );
    }

    #[test]
    fn a_workspace_that_was_asked_for_with_no_session_starts_none() {
        use komrade_workspaces::{Placement, WorkspaceDir};
        let workspace = |first_session| Workspace {
            metadata: Workspace::with_worktrees(),
            address: "kp/login".parse().unwrap(),
            machine: MachineName::new("laptop").unwrap(),
            directory: WorkspaceDir::new(Path::new("login")).unwrap(),
            title: String::new(),
            prompt: None,
            placement: Placement::Anywhere,
            parent: None,
            first_session,
            repositories: vec![],
            archived_at: None,
            unfinished: None,
        };

        assert_eq!(
            first_session(&workspace(None), "/git/kp/login".into()),
            None
        );
        let start = first_session(
            &workspace(Some(FirstSession::Shell)),
            "/git/kp/login".into(),
        );
        assert_eq!(start.unwrap().directory, Path::new("/git/kp/login"));
    }
}
