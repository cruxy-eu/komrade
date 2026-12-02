//! What the sessions state for the other features: the checkouts of this machine.
//!
//! A checkout is a worktree that the overview knows, with a branch of a repository checked out,
//! and the sessions that live in it.
//! [`CheckoutReporter`] states the whole set on the daemon's bus when it starts,
//! and again each time the overview says that what it knows changed.
//! It searches nothing itself: it reads the workspace cache and the session registry, as the overview does.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use komrade_api_spec::Event;
use komrade_events::Bus;
use komrade_kernel::{Repository, SessionId};
use komrade_machine::workspace::{ProjectDir, Workspace, WorkspaceCache, WorkspaceWorktree};
use komrade_machine::{Client, DefaultContext, ListSessionsOpts, SessionEntry};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

use crate::control::{FeatureEvent, SessionCheckout, SessionsEvent};
use crate::events::EventBus;

/// States the checkouts of this machine on the daemon's bus, for as long as the daemon runs.
///
/// It works when the overview's data changed, and at no other moment: it has no timer.
/// While nobody reads the overview nothing refreshes that data, so what it stated last stays as it was.
pub struct CheckoutReporter {
    client: Arc<Client<DefaultContext>>,
    cache: Arc<WorkspaceCache>,
    changed: broadcast::Receiver<Event>,
    /// The repository that the remote of each clone names, by the clone's git directory.
    /// A remote is read once: the overview knows a clone by its directory, and not what it is a clone of.
    repositories: HashMap<PathBuf, Repository>,
}

/// A session, as far as a checkout says something of it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct LivingSession {
    id: SessionId,
    /// The worktree it lives in, as the workspace cache names it.
    worktree: PathBuf,
    /// The branch it was started on.
    branch: String,
    /// The branch its worktree was made from.
    started_from: Option<String>,
}

impl CheckoutReporter {
    /// A reporter that hears every change of the overview that `events` carries from now on.
    pub(crate) fn new(
        client: Arc<Client<DefaultContext>>,
        cache: Arc<WorkspaceCache>,
        events: &EventBus,
    ) -> Self {
        Self {
            client,
            cache,
            changed: events.subscribe(),
            repositories: HashMap::new(),
        }
    }

    /// States the checkouts on `bus` now, and again after each change of the overview, until the daemon ends.
    pub async fn run<B: Bus<Event = FeatureEvent>>(mut self, bus: B) {
        loop {
            self.state(&bus).await;
            loop {
                match self.changed.recv().await {
                    Ok(event) if may_change_checkouts(&event) => break,
                    Ok(_) => {}
                    // What was missed may have been a change, and stating the same set again changes nothing.
                    Err(RecvError::Lagged(_)) => break,
                    Err(RecvError::Closed) => return,
                }
            }
        }
    }

    /// Reads what the overview knows, and states the checkouts it makes as of the moment before the read.
    /// A registry that cannot be read states nothing, so what was stated last stays.
    async fn state<B: Bus<Event = FeatureEvent>>(&mut self, bus: &B) {
        let as_of = chrono::Utc::now();
        let opts = ListSessionsOpts {
            skip_checks: true,
            ..ListSessionsOpts::default()
        };
        let entries = match self.client.list_sessions(opts).await {
            Ok(entries) => entries,
            Err(error) => {
                tracing::warn!("listing the sessions for their checkouts failed: {error}");
                return;
            }
        };
        let cache = Arc::clone(&self.cache);
        let known = std::mem::take(&mut self.repositories);
        let read = tokio::task::spawn_blocking(move || {
            let workspace = cache.workspace(Vec::new());
            let sessions: Vec<LivingSession> = entries.iter().filter_map(living).collect();
            let repositories = repositories(&workspace, known);
            let checkouts = checkouts(&workspace, &sessions, &repositories);
            (repositories, checkouts)
        })
        .await;
        let checkouts = match read {
            Ok((repositories, checkouts)) => {
                self.repositories = repositories;
                checkouts
            }
            Err(error) => {
                tracing::warn!("reading the checkouts failed: {error}");
                return;
            }
        };
        let stated = FeatureEvent::Sessions(SessionsEvent::CheckoutsChanged { as_of, checkouts });
        if let Err(error) = bus.publish(stated).await {
            tracing::warn!(error = ?error, "the checkouts did not reach the bus");
        }
    }
}

/// Whether `event` tells of something that a checkout is made of.
///
/// It names every event: a new one does not compile until it is said here whether it counts.
fn may_change_checkouts(event: &Event) -> bool {
    match event {
        Event::OverviewChanged | Event::SessionRemoved { .. } => true,
        Event::IssueCreated { .. }
        | Event::IssueMoved { .. }
        | Event::IssueEnabledChanged { .. }
        | Event::IssueDeleted { .. } => false,
    }
}

/// The session of `entry`, unless its worktree is gone.
fn living(entry: &SessionEntry) -> Option<LivingSession> {
    let session = &entry.session;
    let worktree = session.path.canonicalize().ok()?;
    Some(LivingSession {
        id: session.id.clone(),
        worktree,
        branch: session.branch.clone(),
        started_from: session.source_branch.clone(),
    })
}

/// The repository of each clone of `workspace`: the ones in `known`, and for a clone that is new, what its
/// `origin` names. A clone that is gone is forgotten, and one whose `origin` names no repository is left out.
fn repositories(
    workspace: &Workspace,
    mut known: HashMap<PathBuf, Repository>,
) -> HashMap<PathBuf, Repository> {
    let clones: BTreeSet<&PathBuf> = worktrees(workspace)
        .filter_map(|(_, worktree)| worktree.repository.as_ref())
        .collect();
    clones
        .into_iter()
        .filter_map(|clone| {
            let repository = known.remove(clone).or_else(|| repository_of(clone))?;
            Some((clone.clone(), repository))
        })
        .collect()
}

/// The repository that the `origin` of the clone with the git directory `clone` names.
fn repository_of(clone: &Path) -> Option<Repository> {
    let url =
        komrade_git::command::run_git_at(clone, &["config", "--get", "remote.origin.url"]).ok()?;
    Repository::from_remote_url(&url).ok()
}

/// Every worktree of `workspace`, with the project it is in, when it is in one.
fn worktrees(
    workspace: &Workspace,
) -> impl Iterator<Item = (Option<&ProjectDir>, &WorkspaceWorktree)> {
    let in_projects = workspace.projects.iter().flat_map(|project| {
        project
            .worktrees
            .iter()
            .map(|worktree| (Some(&project.dir), worktree))
    });
    let ungrouped = workspace.ungrouped.iter().map(|worktree| (None, worktree));
    in_projects.chain(ungrouped)
}

/// The checkouts that the worktrees of `workspace` make, each with the sessions that live in it.
///
/// A worktree without a branch is no checkout, and neither is one of a clone that is not in `repositories`.
/// A session says which branch a checkout was started from only while its worktree is still on the session's branch.
fn checkouts(
    workspace: &Workspace,
    sessions: &[LivingSession],
    repositories: &HashMap<PathBuf, Repository>,
) -> Vec<SessionCheckout> {
    worktrees(workspace)
        .filter_map(|(project, worktree)| {
            let branch = worktree.branch.clone()?;
            let repository = repositories.get(worktree.repository.as_ref()?)?.clone();
            let living: Vec<&LivingSession> = sessions
                .iter()
                .filter(|session| session.worktree == worktree.path)
                .collect();
            let started_from = living
                .iter()
                .filter(|session| session.branch == branch)
                .find_map(|session| session.started_from.clone());
            Some(SessionCheckout {
                worktree: worktree.path.clone(),
                repository,
                branch,
                project: project.map(|dir| dir.name_of(&worktree.path)),
                sessions: living.iter().map(|session| session.id.clone()).collect(),
                started_from,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use komrade_machine::workspace::Project;

    use super::*;

    const CLONE: &str = "/work/widgets/.bare";
    const WIDGETS: &str = "example.com/acme/widgets";
    const SESSION: &str = "a1b2c3d4";

    /// A worktree of the clone at [`CLONE`], at `path`, with `branch` checked out.
    fn worktree(path: &str, branch: Option<&str>) -> WorkspaceWorktree {
        WorkspaceWorktree {
            path: PathBuf::from(path),
            branch: branch.map(str::to_owned),
            shell_live: false,
            build_dirs: None,
            repository: Some(PathBuf::from(CLONE)),
        }
    }

    /// The project `acme/widgets` at `/work/widgets`, with `worktrees`.
    fn project(worktrees: Vec<WorkspaceWorktree>) -> Project {
        Project {
            dir: ProjectDir {
                path: PathBuf::from("/work/widgets"),
                name: "acme/widgets".to_owned(),
                aliases: Vec::new(),
            },
            worktrees,
        }
    }

    /// What the remote of the clone at [`CLONE`] names.
    fn known() -> HashMap<PathBuf, Repository> {
        HashMap::from([(PathBuf::from(CLONE), WIDGETS.parse().unwrap())])
    }

    /// The session [`SESSION`], which lives in the worktree at `worktree`,
    /// was started on `feature/one` and from `main`.
    fn session(worktree: &str) -> LivingSession {
        LivingSession {
            id: SessionId::from(SESSION),
            worktree: PathBuf::from(worktree),
            branch: "feature/one".to_owned(),
            started_from: Some("main".to_owned()),
        }
    }

    #[test]
    fn a_worktree_with_a_branch_is_a_checkout_with_the_sessions_that_live_in_it() {
        let workspace = Workspace {
            projects: vec![project(vec![
                worktree("/work/widgets/main", Some("main")),
                worktree("/work/widgets/one", Some("feature/one")),
            ])],
            ungrouped: vec![worktree("/elsewhere/widgets", Some("feature/two"))],
        };

        let checkouts = checkouts(&workspace, &[session("/work/widgets/one")], &known());

        assert_eq!(
            checkouts,
            [
                SessionCheckout {
                    worktree: PathBuf::from("/work/widgets/main"),
                    repository: WIDGETS.parse().unwrap(),
                    branch: "main".to_owned(),
                    project: Some("acme/widgets/main".to_owned()),
                    sessions: Vec::new(),
                    started_from: None,
                },
                SessionCheckout {
                    worktree: PathBuf::from("/work/widgets/one"),
                    repository: WIDGETS.parse().unwrap(),
                    branch: "feature/one".to_owned(),
                    project: Some("acme/widgets/one".to_owned()),
                    sessions: vec![SessionId::from(SESSION)],
                    started_from: Some("main".to_owned()),
                },
                SessionCheckout {
                    worktree: PathBuf::from("/elsewhere/widgets"),
                    repository: WIDGETS.parse().unwrap(),
                    branch: "feature/two".to_owned(),
                    project: None,
                    sessions: Vec::new(),
                    started_from: None,
                },
            ]
        );
    }

    #[test]
    fn a_worktree_without_a_branch_or_of_a_clone_that_names_no_repository_is_no_checkout() {
        let of_another_clone = WorkspaceWorktree {
            repository: Some(PathBuf::from("/work/local/.git")),
            ..worktree("/work/local", Some("main"))
        };
        let never_found = WorkspaceWorktree {
            repository: None,
            ..worktree("/work/widgets/new", Some("feature/new"))
        };
        let workspace = Workspace {
            projects: Vec::new(),
            ungrouped: vec![
                worktree("/work/widgets/detached", None),
                of_another_clone,
                never_found,
            ],
        };

        assert_eq!(checkouts(&workspace, &[], &known()), []);
    }

    #[test]
    fn a_clone_that_is_known_keeps_its_repository_and_one_that_is_gone_is_forgotten() {
        let workspace = Workspace {
            projects: vec![project(vec![
                worktree("/work/widgets/main", Some("main")),
                worktree("/work/widgets/one", Some("feature/one")),
            ])],
            ungrouped: Vec::new(),
        };
        let mut with_one_that_is_gone = known();
        with_one_that_is_gone.insert(
            PathBuf::from("/work/gadgets/.git"),
            "example.com/acme/gadgets".parse().unwrap(),
        );

        assert_eq!(repositories(&workspace, with_one_that_is_gone), known());
    }

    #[test]
    fn a_session_says_where_a_checkout_started_only_while_its_worktree_is_on_its_branch() {
        let workspace = Workspace {
            projects: Vec::new(),
            ungrouped: vec![worktree("/work/widgets/one", Some("feature/other"))],
        };

        let checkouts = checkouts(&workspace, &[session("/work/widgets/one")], &known());

        assert_eq!(checkouts[0].sessions, [SessionId::from(SESSION)]);
        assert_eq!(checkouts[0].started_from, None);
    }

    #[test]
    fn the_overview_and_a_removed_session_may_change_checkouts_and_an_issue_does_not() {
        assert!(may_change_checkouts(&Event::OverviewChanged));
        assert!(may_change_checkouts(&Event::SessionRemoved {
            id: SessionId::from(SESSION)
        }));
        assert!(!may_change_checkouts(&Event::IssueEnabledChanged {
            number: komrade_api_spec::IssueNumber::new(1),
            enabled: true,
        }));
    }
}
