//! What the workspaces are told of the fleet, the projects that this daemon is the hub of, and what they and the
//! sessions tell each other.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use komrade_control_server::FeatureServer;
use komrade_fleet::{FleetDirectory, FoundClone, ProjectWorkspaces, ProjectWorkspacesError};
use komrade_kernel::{
    AskedBy, ItemNumber, MachineName, ProjectName, Repository, SessionId, WorkspaceAddress,
};
use komrade_review::{self as review, ChangeId, CommitId, FeedError, MergedAt as ReviewSays};
use komrade_review_server::ReviewServer;
use komrade_sessions_api::{
    self as sessions_api, Place, Session, SessionList, StartSession, StartSessionError,
    StartSessionWithAgent, TerminalState,
};
use komrade_sessions_server::{
    AgentRuns, AskedAt, EndAllError, ListSessionsError, Rests, SessionAddresses,
    SessionOfWorkspace, SessionsContext, SessionsServer, Speaks, Waiting, WaitsSince,
};
use komrade_workspaces::{
    AgentIs, AskForge, BranchAt, Caller, Contents, EndOccupantsError, EnrollError, Extent,
    FirstSession, ForgeItem, ForgeItems, FoundTitles, HubProject, IssueState, ItemKind, LookedUp,
    MergedAt, Merges, Occupant, Occupants, Premises, PullRequestState, ReadOccupantsError,
    TitleWords, Tree, VacateError, Workspace,
};
use komrade_workspaces_server::StatedProjects;

use crate::control::Mounted;

/// Every project of `directory` whose factory has its hub on this machine, with its directory here.
pub(crate) fn hub_projects(directory: &FleetDirectory) -> Vec<HubProject> {
    let codes = directory.codes();
    directory
        .projects()
        .filter(|project| directory.hub_of(project) == Some(directory.this_machine()))
        .map(|project| HubProject {
            codes: codes.clone(),
            name: project.name().clone(),
            aliases: project.aliases().clone(),
            directory: directory
                .directory_of(project.name())
                .map(|directory| directory.as_path().into()),
            repositories: project.repositories().iter().cloned().collect(),
            default_repositories: project.default_repositories().iter().cloned().collect(),
        })
        .collect()
}

/// Every project of `directory`, for the workspaces.
pub(crate) fn stated_projects(directory: &FleetDirectory) -> StatedProjects {
    StatedProjects {
        projects: hub_projects(directory),
        elsewhere: other_hubs(directory),
    }
}

/// The hub of every other project of `directory`.
fn other_hubs(directory: &FleetDirectory) -> BTreeMap<ProjectName, MachineName> {
    let hub_of = |project: &komrade_fleet::Project| {
        let hub = directory.hub_of(project)?;
        (hub != directory.this_machine()).then(|| (project.name().clone(), hub.clone()))
    };
    directory.projects().filter_map(hub_of).collect()
}

/// The workspaces, as what is left in the projects of the fleet.
pub(crate) struct WorkspacesInProjects(pub(crate) Arc<Mounted>);

impl ProjectWorkspaces for WorkspacesInProjects {
    async fn left_in(
        &self,
        project: &ProjectName,
    ) -> Result<BTreeSet<WorkspaceAddress>, ProjectWorkspacesError> {
        let left = match self.0.workspaces.get() {
            Some(workspaces) => workspaces.left_in(project).await,
            None => None,
        };
        let Some(left) = left else {
            let reason = "the workspaces do not run in this daemon".to_owned();
            return Err(ProjectWorkspacesError { reason });
        };
        left.map_err(|error| ProjectWorkspacesError {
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
        asked_by: &AskedBy,
        workspace: &WorkspaceAddress,
        premises: &Premises,
        agreed: &BTreeSet<SessionId>,
        caller: Option<&Caller>,
    ) -> Result<(), VacateError> {
        let Some(sessions) = self.0.sessions.get() else {
            let reason = NO_SESSIONS.to_owned();
            return Err(VacateError::NothingEnded { reason });
        };
        let places = places_of(workspace, premises.directory.as_ref(), &premises.of_others);
        let going = premises.worktrees.clone();
        let vacated = sessions
            .vacate(
                asked_by.clone(),
                workspace,
                places,
                going,
                agreed.clone(),
                caller.and_then(caller_in),
            )
            .await;
        vacated.map_err(|error| match error {
            EndAllError::HeldBack { sessions } => VacateError::HeldBack {
                working: sessions.into_iter().map(|it| occupant_of(it).0).collect(),
            },
            EndAllError::NothingEnded { reason } => VacateError::NothingEnded { reason },
            EndAllError::NotAllEnded { reason } => VacateError::NotAllEnded { reason },
        })
    }

    async fn of_workspace(
        &self,
        workspace: &WorkspaceAddress,
        premises: &Premises,
    ) -> Result<BTreeMap<Occupant, AgentIs>, ReadOccupantsError> {
        let Some(sessions) = self.0.served_sessions.get() else {
            let reason = NO_SESSIONS.to_owned();
            return Err(ReadOccupantsError { reason });
        };
        let places = places_of(workspace, premises.directory.as_ref(), &premises.of_others);
        let of_it = sessions.of_workspace(workspace, places).await;
        let of_it = of_it.map_err(|error| ReadOccupantsError {
            reason: error.reason,
        })?;
        Ok(of_it.into_iter().map(occupant_of).collect())
    }

    async fn within(&self, directory: &Path) -> Result<BTreeSet<Occupant>, ReadOccupantsError> {
        let there = self.sessions_in(directory).await;
        there.map_err(|reason| ReadOccupantsError { reason })
    }

    async fn end(
        &self,
        asked_by: &AskedBy,
        directory: &Path,
        named: &BTreeSet<SessionId>,
    ) -> Result<(), EndOccupantsError> {
        let not_ended = |reason| EndOccupantsError { reason };
        let there = self.sessions_in(directory).await.map_err(not_ended)?;
        if let Some(other) = there.iter().find(|it| !named.contains(&it.id)) {
            let reason = format!("the session `{}` is there too", other.name);
            return Err(not_ended(reason));
        }
        let Some(sessions) = self.0.served_sessions.get() else {
            return Err(not_ended(NO_SESSIONS.to_owned()));
        };
        for session in there {
            sessions.end(asked_by.clone(), session.id).await;
        }
        let left = self.sessions_in(directory).await.map_err(not_ended)?;
        match left.first() {
            None => Ok(()),
            Some(left) => Err(not_ended(format!(
                "the session `{}` did not end",
                left.name
            ))),
        }
    }
}

/// Who asks, as the sessions name them. Nobody is in a tmux session whose name no such session has.
fn caller_in(caller: &Caller) -> Option<sessions_api::Caller> {
    let terminal = sessions_api::TerminalName::new(&caller.terminal);
    let terminal = terminal
        .inspect_err(
            |error| tracing::warn!(%error, "whoever ends a workspace is in no tmux session"),
        )
        .ok()?;
    Some(sessions_api::Caller {
        terminal,
        lobby: sessions_api::Lobby {
            command: caller.lobby.command.clone(),
            directory: caller.lobby.directory.clone(),
        },
    })
}

impl SessionsInWorkspaces {
    /// Every session, or why they are not known.
    async fn listed(&self) -> Result<SessionList, String> {
        let sessions = self.0.served_sessions.get().ok_or(NO_SESSIONS)?;
        let list = sessions.list().await;
        list.ok_or_else(|| "the sessions could not be listed".to_owned())
    }

    /// The sessions in `directory`, or in one in it, or why they are not known.
    async fn sessions_in(&self, directory: &Path) -> Result<BTreeSet<Occupant>, String> {
        let list = self.listed().await?;
        let directory = directory.to_path_buf();
        tokio::task::spawn_blocking(move || sessions_within(&list, &directory))
            .await
            .map_err(|error| error.to_string())
    }
}

/// The sessions of `list` in `directory`, or in one in it: also one whose tmux session is down, which starts there
/// again.
fn sessions_within(list: &SessionList, directory: &Path) -> BTreeSet<Occupant> {
    let resolved = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.into());
    let within = resolved(directory);
    list.sessions
        .iter()
        .filter(|session| session.state != TerminalState::Gone)
        .filter(|session| resolved(&session.directory).starts_with(&within))
        .map(occupant)
        .collect()
}

fn occupant(session: &sessions_api::Session) -> Occupant {
    Occupant {
        id: session.id.clone(),
        name: session.terminal.clone(),
    }
}

fn occupant_of(session: SessionOfWorkspace) -> (Occupant, AgentIs) {
    let agent = match session.agent {
        komrade_sessions_server::AgentIs::Working => AgentIs::Working,
        komrade_sessions_server::AgentIs::NotWorking => AgentIs::NotWorking,
        komrade_sessions_server::AgentIs::NotKnown => AgentIs::NotKnown,
    };
    let occupant = Occupant {
        id: session.id,
        name: session.terminal,
    };
    (occupant, agent)
}

type Answered<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The feature `sessions` as this daemon serves it, over whichever context.
pub(crate) trait ServedSessions: Send + Sync {
    /// The sessions as they are now, or none when they cannot be listed.
    fn list(&self) -> Answered<'_, Option<SessionList>>;

    /// The sessions of `workspace`, where `places` says whose each directory of it is now.
    fn of_workspace<'a>(
        &'a self,
        workspace: &'a WorkspaceAddress,
        places: BTreeMap<PathBuf, Place>,
    ) -> Answered<'a, Result<Vec<SessionOfWorkspace>, ListSessionsError>>;

    /// What the sessions are called now.
    fn addresses(&self) -> Answered<'_, Result<SessionAddresses, ListSessionsError>>;

    /// Whether a process is the agent of the session `id`.
    fn speaks(&self, id: SessionId, run: String, process: u32) -> Answered<'_, Speaks>;

    /// Whether a process is the agent of the session `id`, and does nothing now.
    fn rests(
        &self,
        id: SessionId,
        run: String,
        process: u32,
        conversation: String,
    ) -> Answered<'_, Rests>;

    /// Whether an agent that komrade started runs in the session `id`.
    fn agent_runs(&self, id: SessionId) -> Answered<'_, AgentRuns>;

    /// Whether whoever asked something then still waits for me.
    fn waits_since(&self, asked: AskedAt) -> Answered<'_, WaitsSince>;

    /// Every agent, and every helper of one, that waits for me now.
    fn waiting(&self) -> Answered<'_, Result<Waiting, ListSessionsError>>;

    /// Starts a session, for as long as somebody waits for the answer.
    fn start(
        &self,
        asked_by: AskedBy,
        start: StartSession,
    ) -> Answered<'_, Result<Session, StartSessionError>>;

    /// The same, with an agent in it.
    fn start_with_agent(
        &self,
        asked_by: AskedBy,
        start: StartSessionWithAgent,
    ) -> Answered<'_, Result<Session, StartSessionError>>;

    /// Ends the session `id`, with something else that was `asked_by` somebody. Its directory stays.
    fn end(&self, asked_by: AskedBy, id: SessionId) -> Answered<'_, ()>;
}

impl<C: SessionsContext> ServedSessions for SessionsServer<C> {
    fn list(&self) -> Answered<'_, Option<SessionList>> {
        Box::pin(async { Some(self.snapshot().await.ok()?.state) })
    }

    fn of_workspace<'a>(
        &'a self,
        workspace: &'a WorkspaceAddress,
        places: BTreeMap<PathBuf, Place>,
    ) -> Answered<'a, Result<Vec<SessionOfWorkspace>, ListSessionsError>> {
        Box::pin(self.sessions_of(workspace, places))
    }

    fn addresses(&self) -> Answered<'_, Result<SessionAddresses, ListSessionsError>> {
        Box::pin(self.addresses())
    }

    fn speaks(&self, id: SessionId, run: String, process: u32) -> Answered<'_, Speaks> {
        Box::pin(self.speaks(id, run, process))
    }

    fn rests(
        &self,
        id: SessionId,
        run: String,
        process: u32,
        conversation: String,
    ) -> Answered<'_, Rests> {
        Box::pin(self.rests(id, run, process, conversation))
    }

    fn agent_runs(&self, id: SessionId) -> Answered<'_, AgentRuns> {
        Box::pin(self.agent_runs(id))
    }

    fn waits_since(&self, asked: AskedAt) -> Answered<'_, WaitsSince> {
        Box::pin(self.waits_since(asked))
    }

    fn waiting(&self) -> Answered<'_, Result<Waiting, ListSessionsError>> {
        Box::pin(self.waiting())
    }

    fn start(
        &self,
        asked_by: AskedBy,
        start: StartSession,
    ) -> Answered<'_, Result<Session, StartSessionError>> {
        Box::pin(self.start_session(asked_by, start))
    }

    fn start_with_agent(
        &self,
        asked_by: AskedBy,
        start: StartSessionWithAgent,
    ) -> Answered<'_, Result<Session, StartSessionError>> {
        Box::pin(self.start_session_with_agent(asked_by, start))
    }

    fn end(&self, asked_by: AskedBy, id: SessionId) -> Answered<'_, ()> {
        Box::pin(async {
            if let Err(error) = self.end_session(asked_by, id).await {
                tracing::debug!(%error, "a session did not end with its worktree");
            }
        })
    }
}

/// Review, as what the forges say of the branches of the workspaces, and of the pull requests and issues that one may
/// start from. Without it, no forge is known.
pub(crate) struct ForgesInReview(pub(crate) Option<ReviewServer>);

impl Merges for ForgesInReview {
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

impl ForgeItems for ForgesInReview {
    async fn look_up(
        &self,
        number: ItemNumber,
        repositories: &BTreeSet<Repository>,
        ask: AskForge,
    ) -> BTreeMap<Repository, LookedUp> {
        let in_all = |looked_up: LookedUp| {
            let in_one = |repository: &Repository| (repository.clone(), looked_up.clone());
            repositories.iter().map(in_one).collect()
        };
        let Some(review) = &self.0 else {
            return in_all(LookedUp::NoForge);
        };
        let ask = asked_as(ask);
        match review.look_up(number, repositories.clone(), ask).await {
            Some(found) => found
                .into_iter()
                .map(|(repository, found)| (repository, looked_up(found)))
                .collect(),
            None => in_all(LookedUp::NotAnswered {
                reason: "review does not run any more".into(),
            }),
        }
    }

    async fn titles(
        &self,
        words: &TitleWords,
        repositories: &BTreeSet<Repository>,
        ask: AskForge,
    ) -> FoundTitles {
        let words = review::TitleWords::of(&words.to_string());
        let (Some(review), Some(words)) = (&self.0, words) else {
            return FoundTitles::default();
        };
        let found = review.titles(words, repositories.clone(), asked_as(ask));
        let Some(found) = found.await else {
            return FoundTitles::default();
        };
        let items = found.items.into_iter();
        FoundTitles {
            items: items.map(|(item, as_of)| forge_item(item, as_of)).collect(),
            extent: found.extent.map(|extent| match extent {
                review::Extent::Everything => Extent::Everything,
                review::Extent::Newest => Extent::Newest,
            }),
        }
    }
}

fn asked_as(ask: AskForge) -> review::AskForge {
    match ask {
        AskForge::Known => review::AskForge::Known,
        AskForge::IfOn => review::AskForge::IfOn,
        AskForge::Once => review::AskForge::Once,
    }
}

/// What review says of a number, as the workspaces take it.
fn looked_up(found: review::LookedUp) -> LookedUp {
    match found {
        review::LookedUp::Item(item) => LookedUp::Found(forge_item(item, None)),
        review::LookedUp::KnownItem { item, as_of } => {
            LookedUp::Found(forge_item(item, Some(as_of)))
        }
        review::LookedUp::Nothing => LookedUp::Nothing,
        review::LookedUp::NotAnswered {
            error: FeedError::SwitchedOff,
        } => LookedUp::SwitchedOff,
        review::LookedUp::NotAnswered { error } => LookedUp::NotAnswered {
            reason: error.to_string(),
        },
        review::LookedUp::NotAsked => LookedUp::NotAnswered {
            reason: "no forge was asked".into(),
        },
        review::LookedUp::NoForge => LookedUp::NoForge,
    }
}

fn forge_item(item: review::ForgeItem, as_of: Option<DateTime<Utc>>) -> ForgeItem {
    ForgeItem {
        repository: item.repository,
        number: item.number,
        title: item.title,
        author: item.author,
        kind: match item.kind {
            review::ItemKind::Issue { state } => ItemKind::Issue {
                state: match state {
                    review::IssueState::Open => IssueState::Open,
                    review::IssueState::Closed => IssueState::Closed,
                },
            },
            review::ItemKind::PullRequest {
                state,
                head,
                base,
                from_fork,
            } => ItemKind::PullRequest {
                state: match state {
                    review::PullRequestState::Open => PullRequestState::Open,
                    review::PullRequestState::Draft => PullRequestState::Draft,
                    review::PullRequestState::Merged => PullRequestState::Merged,
                    review::PullRequestState::Closed => PullRequestState::Closed,
                },
                branch: head,
                base,
                from_fork,
            },
        },
        as_of,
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

/// The clones in `tree`, as the fleet is told of them.
pub(crate) fn clones_in(tree: &Tree) -> BTreeMap<ProjectName, BTreeSet<FoundClone>> {
    let of_each = tree.clones.iter().map(|(project, clones)| {
        let clones = clones.iter().map(|clone| FoundClone {
            path: clone.path.clone(),
            repository: clone.repository.clone(),
        });
        (project.clone(), clones.collect())
    });
    of_each.collect()
}

/// Whose each directory in `tree` is on this machine: a workspace's, or nobody's where a worktree is no workspace yet,
/// or is somebody else's in the way of one. Either may be in the directory of a workspace.
///
/// An archived workspace has no directory: what is there since is somebody else's.
pub(crate) fn places(tree: &Tree) -> BTreeMap<PathBuf, Place> {
    let mut places = BTreeMap::new();
    let mut rest: Vec<&Contents> = tree.projects.iter().map(|it| &it.contents).collect();
    while let Some(contents) = rest.pop() {
        for listed in &contents.workspaces {
            let Some(directory) = &listed.directory else {
                continue;
            };
            if listed.workspace.may_have_worktrees() {
                places.extend(places_of(
                    &listed.workspace.parts().address,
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
    match workspace.parts().first_session.as_ref()? {
        FirstSession::Shell => Some(StartSession {
            directory,
            place: Some(Place::Workspace {
                workspace: workspace.parts().address.clone(),
            }),
            name: None,
            prompt: None,
            command: None,
        }),
    }
}

#[cfg(test)]
mod tests {
    use komrade_fleet::{Factory, Machine, NamedRepositories, Project, ProjectDir};
    use komrade_kernel::{FactoryName, NamedRepository};
    use komrade_workspaces_conformance::{a_workspace, changed};

    use super::*;

    #[test]
    fn the_projects_of_another_hub_are_stated_with_that_alone() {
        let laptop = MachineName::new("laptop").unwrap();
        let studio = MachineName::new("studio").unwrap();
        let platform: NamedRepository = "github.com/acme/platform".parse().unwrap();
        let docs: NamedRepository = "github.com/acme/docs".parse().unwrap();
        let factory = |name: &str, hub: &MachineName| {
            Factory::new(
                FactoryName::new(name).unwrap(),
                BTreeSet::new(),
                hub.clone(),
            )
            .unwrap()
        };
        let named = |name: &str, factory: &str| {
            Project::new(
                ProjectName::new(name).unwrap(),
                BTreeSet::from([ProjectName::new(&format!("{name}-too")).unwrap()]),
                NamedRepositories::from_iter([platform.clone()]),
                FactoryName::new(factory).unwrap(),
            )
            .unwrap()
            .with_default_repositories(NamedRepositories::from_iter([docs.clone()]))
        };
        let mut directory = FleetDirectory::from_parts(
            laptop.clone(),
            "tom".parse().unwrap(),
            [Machine::new(laptop.clone()), Machine::new(studio.clone())],
            [factory("acme", &laptop), factory("away", &studio)],
            [named("gmq", "away")],
        )
        .unwrap();
        directory
            .declare(
                named("kp", "acme"),
                Some(ProjectDir::new("/git/kp").unwrap()),
            )
            .unwrap();

        let StatedProjects {
            projects: stated,
            elsewhere,
        } = stated_projects(&directory);

        let gmq = ProjectName::new("gmq").unwrap();
        assert_eq!(elsewhere, BTreeMap::from([(gmq, studio)]));

        assert_eq!(
            stated,
            [HubProject {
                codes: BTreeMap::new(),
                name: ProjectName::new("kp").unwrap(),
                aliases: BTreeSet::from([ProjectName::new("kp-too").unwrap()]),
                directory: Some("/git/kp".into()),
                repositories: BTreeSet::from([platform]),
                default_repositories: BTreeSet::from([docs]),
            }]
        );
    }

    #[test]
    fn the_place_of_a_directory_is_the_workspace_that_is_there_and_an_archived_one_is_nowhere() {
        use komrade_workspaces::{
            Discovered, Folder, FoundWorktree, ListedUnreadable, ListedWorkspace, ProjectStatus,
            ProjectTree, WorktreeKind,
        };
        let kept =
            |address: &str| a_workspace(address, |it| it.first_session = Some(FirstSession::Shell));
        let listed = |workspace: Workspace, directory: Option<&str>| ListedWorkspace {
            workspace,
            directory: directory.map(Into::into),
            worktrees: vec![],
            of_others: vec![],
            can_join: vec![],
            not_finished: None,
        };
        let archived = changed(kept("kp/old"), |it| {
            it.archived_at = Some(chrono::DateTime::UNIX_EPOCH)
        });
        let nested = Discovered {
            worktree: FoundWorktree {
                path: "/git/kp/0.19/main/nested".into(),
                origin: None,
                branch: None,
                kind: WorktreeKind::Linked,
            },
            project: ProjectName::new("kp").unwrap(),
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
            projects: vec![ProjectTree {
                name: ProjectName::new("kp").unwrap(),
                status: ProjectStatus::Ready,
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
            ..Tree::default()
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
        let workspace =
            |first_session| a_workspace("kp/login", |it| it.first_session = first_session);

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
