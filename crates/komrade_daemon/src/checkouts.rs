//! The sessions and worktrees of this machine as a source of rows for review.
//!
//! [`CheckoutReporter`] states a row for every worktree that the overview knows, as the session picker lists them:
//! under its project, with its sessions and the branch it has checked out attached.
//! The checkouts of a workspace are the row of that workspace instead, in its factory: see [`rows`](crate::rows).
//! It searches nothing itself: it reads the workspace cache and the session registry, as the overview does,
//! when it is first followed and again each time the overview says that what it knows changed.
//! With each branch it states the commit that the branch is at and the date of that commit, read with gitoxide in
//! the git directory of its clone, once for each clone: it reads no worktree.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use komrade_api_spec::Event;
use komrade_git::{GitBackend, GitoxideBackend};
use komrade_kernel::{RemoteUrlError, Repository, SessionId, WorkspaceAddress};
use komrade_machine::workspace::{ProjectDir, Workspace, WorkspaceCache, WorkspaceWorktree};
use komrade_machine::{Client, DefaultContext, ListSessionsOpts, SessionEntry};
use komrade_review::{BranchName, ChangeId, CommitId, FetchSource, LocalHead, Timestamp};
use komrade_review_inbox::{
    Attachment, GroupId, RowId, RowSource, RowsStated, StatedGroup, StatedRow,
};
use komrade_session::Place;
use komrade_tmux::TmuxSession;
use komrade_workspaces::{Contents, FoundWorktree, Tree};
use tokio::sync::Mutex;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, watch};

use crate::events::EventBus;
use crate::rows::{Known, with_workspaces};

/// The worktrees and sessions of this machine, as rows that review follows.
///
/// It works when the overview's data changed, or the workspaces are others, and at no other moment: it has no timer.
/// While nobody reads the overview nothing refreshes that data, so what it stated last stays as it was.
/// Whatever else comes to tell that a session started or went has only to wake [`next`](RowSource::next):
/// review and the inbox take the next set as they take this one.
pub struct CheckoutReporter {
    client: Arc<Client<DefaultContext>>,
    cache: Arc<WorkspaceCache>,
    workspaces: WorkspaceRows,
    watch: Mutex<Watch>,
}

/// Where the rows learn which workspaces there are: whoever hears the tree states it here.
#[derive(Clone)]
pub struct WorkspaceRows(watch::Sender<Arc<Tree>>);

impl WorkspaceRows {
    pub(crate) fn state(&self, tree: Tree) {
        self.0.send_replace(Arc::new(tree));
    }

    /// One that no source of rows reads, with what it was last told.
    #[cfg(test)]
    pub(crate) fn told() -> (Self, watch::Receiver<Arc<Tree>>) {
        let (rows, told) = watch::channel(Arc::default());
        (Self(rows), told)
    }
}

/// What the reporter keeps between two sets.
struct Watch {
    changed: broadcast::Receiver<Event>,
    workspaces: watch::Receiver<Arc<Tree>>,
    /// Whether a set was stated: the first one waits for nothing.
    stated: bool,
    origins: Origins,
}

/// What the `origin` of each clone says, by the clone's git directory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Origins {
    /// The repository that it names.
    /// It is read once: the overview knows a clone by its directory, and not what it is a clone of.
    repositories: HashMap<PathBuf, Repository>,
    /// Why it names none. It is read each time, since the user may set another.
    refused: HashMap<PathBuf, RemoteUrlError>,
}

impl Origins {
    /// The clones that are refused, and were not for the same reason `before`.
    fn refused_since(&self, before: &Self) -> Vec<(&PathBuf, &RemoteUrlError)> {
        self.refused
            .iter()
            .filter(|(clone, error)| before.refused.get(*clone) != Some(*error))
            .collect()
    }
}

/// A session, as far as a row says something of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LivingSession {
    pub(crate) id: SessionId,
    /// The name of its tmux session, as tmux and the session picker show it.
    pub(crate) name: String,
    /// The workspace that is its place, when its record says one.
    pub(crate) workspace: Option<WorkspaceAddress>,
    /// The worktree it lives in, as the workspace cache names it.
    pub(crate) worktree: PathBuf,
    /// The branch it was started on.
    pub(crate) branch: String,
    /// The branch its worktree was made from.
    pub(crate) started_from: Option<String>,
    /// The directory it was started in.
    pub(crate) started_in: Option<PathBuf>,
    /// When it was started, as the registry says.
    pub(crate) started_at: Timestamp,
}

impl CheckoutReporter {
    /// A reporter that hears every change of the overview that `events` carries from now on.
    pub(crate) fn new(
        client: Arc<Client<DefaultContext>>,
        cache: Arc<WorkspaceCache>,
        events: &EventBus,
    ) -> Self {
        let (workspaces, stated) = watch::channel(Arc::default());
        Self {
            client,
            cache,
            workspaces: WorkspaceRows(workspaces),
            watch: Mutex::new(Watch {
                changed: events.subscribe(),
                workspaces: stated,
                stated: false,
                origins: Origins::default(),
            }),
        }
    }

    /// Where it is told of the workspaces. Until it is, every checkout has a row of its own.
    pub fn workspaces(&self) -> WorkspaceRows {
        self.workspaces.clone()
    }

    /// Reads what the overview knows, and the rows it makes as of the moment before the read.
    /// `None` when the registry cannot be read: what was stated last stays.
    async fn read(&self, watch: &mut Watch) -> Option<RowsStated> {
        let as_of = chrono::Utc::now();
        let opts = ListSessionsOpts {
            skip_checks: true,
            ..ListSessionsOpts::default()
        };
        let entries = match self.client.list_sessions(opts).await {
            Ok(entries) => entries,
            Err(error) => {
                tracing::warn!("listing the sessions for review failed: {error}");
                return None;
            }
        };
        let cache = Arc::clone(&self.cache);
        let client = Arc::clone(&self.client);
        let known = std::mem::take(&mut watch.origins);
        let tree = Arc::clone(&watch.workspaces.borrow_and_update());
        let read = tokio::task::spawn_blocking(move || {
            let workspace = cache.workspace(Vec::new());
            let sessions: Vec<LivingSession> = entries.iter().filter_map(living).collect();
            let origins = origins(&workspace, &known);
            for (clone, error) in origins.refused_since(&known) {
                tracing::warn!(clone = %clone.display(), %error, "a clone counts as having no repository");
            }
            let tree = with_real_paths(Tree::clone(&tree));
            let mut worktrees = still_there(&workspace);
            let not_in_the_overview: Vec<&FoundWorktree> = of_workspaces(&tree)
                .filter(|found| !worktrees.contains_key(found.path.as_path()))
                .filter(|found| found.path.exists())
                .collect();
            let mut repositories = origins.repositories.clone();
            let found: Vec<WorkspaceWorktree> = not_in_the_overview
                .into_iter()
                .map(|found| as_the_overview_has_it(found, &mut repositories))
                .collect();
            worktrees.extend(found.iter().map(|it| (it.path.as_path(), it)));
            let heads = heads(&repositories);
            // Without a tmux server no session did anything.
            let tmux = client
                .pty()
                .and_then(|backend| backend.sessions().ok())
                .unwrap_or_default();
            let rows = rows(&workspace, &sessions, &repositories, &heads, &tmux);
            let known = Known {
                worktrees,
                sessions: &sessions,
                repositories: &repositories,
                heads: &heads,
                tmux: &tmux,
            };
            let rows = with_workspaces(rows, &known, &tree);
            (origins, rows)
        })
        .await;
        match read {
            Ok((origins, rows)) => {
                watch.origins = origins;
                Some(RowsStated { as_of, rows })
            }
            Err(error) => {
                tracing::warn!("reading the worktrees for review failed: {error}");
                None
            }
        }
    }
}

impl RowSource for CheckoutReporter {
    async fn next(&self) -> RowsStated {
        let mut watch = self.watch.lock().await;
        loop {
            if watch.stated {
                let Watch {
                    changed,
                    workspaces,
                    ..
                } = &mut *watch;
                tokio::select! {
                    () = self::changed(changed) => {}
                    // The reporter holds a sender, so they are never the last ones stated.
                    _ = workspaces.changed() => {}
                }
            }
            watch.stated = true;
            if let Some(stated) = self.read(&mut watch).await {
                return stated;
            }
        }
    }
}

/// Every checkout that the last search found of a workspace of `tree`.
fn of_workspaces(tree: &Tree) -> impl Iterator<Item = &FoundWorktree> {
    let mut pending: Vec<&Contents> = tree.factories.iter().map(|it| &it.contents).collect();
    let mut found = Vec::new();
    while let Some(contents) = pending.pop() {
        found.extend(contents.workspaces.iter().flat_map(|it| &it.worktrees));
        pending.extend(contents.folders.iter().map(|folder| &folder.contents));
    }
    found.into_iter()
}

/// `tree` with no link in any path, as the overview names its checkouts and the sessions their directories. A path that
/// is not there stays as it is.
fn with_real_paths(mut tree: Tree) -> Tree {
    let real = |path: &mut PathBuf| {
        if let Ok(resolved) = path.canonicalize() {
            *path = resolved;
        }
    };
    let mut pending: Vec<&mut Contents> = tree
        .factories
        .iter_mut()
        .map(|it| &mut it.contents)
        .collect();
    while let Some(contents) = pending.pop() {
        for listed in &mut contents.workspaces {
            listed.directory.iter_mut().for_each(real);
            listed.of_others.iter_mut().for_each(real);
            for worktree in &mut listed.worktrees {
                real(&mut worktree.path);
            }
        }
        for discovered in &mut contents.discovered {
            real(&mut discovered.worktree.path);
        }
        pending.extend(contents.folders.iter_mut().map(|it| &mut it.contents));
    }
    tree
}

/// The checkouts that `workspace` knows and whose directory is there, by that directory. The overview reads them again
/// only while someone reads it, so it may know one that is gone.
fn still_there(workspace: &Workspace) -> HashMap<&Path, &WorkspaceWorktree> {
    worktrees(workspace)
        .map(|(_, worktree)| (worktree.path.as_path(), worktree))
        .filter(|(path, _)| path.exists())
        .collect()
}

/// `found` in the form of the overview, with the repository of its clone put into `repositories`. Its clone is what git
/// says now, each time: another checkout may have come at its path, of another clone. One that git cannot read has none.
fn as_the_overview_has_it(
    found: &FoundWorktree,
    repositories: &mut HashMap<PathBuf, Repository>,
) -> WorkspaceWorktree {
    let clone = GitoxideBackend::open(Some(&found.path), HashMap::new())
        .ok()
        .and_then(|git| git.common_dir().ok());
    if let (Some(clone), Some(repository)) = (&clone, found.repository()) {
        repositories.insert(clone.clone(), repository.clone());
    }
    WorkspaceWorktree {
        path: found.path.clone(),
        branch: found.branch.as_ref().map(ToString::to_string),
        shell_live: false,
        build_dirs: None,
        repository: clone,
    }
}

/// Waits until the overview says something that a row is made of.
async fn changed(events: &mut broadcast::Receiver<Event>) {
    loop {
        match events.recv().await {
            Ok(event) if may_change_rows(&event) => return,
            Ok(_) => {}
            // What was missed may have been a change, and stating the same set again changes nothing.
            Err(RecvError::Lagged(_)) => return,
            // The daemon ends, and nothing more is said.
            Err(RecvError::Closed) => std::future::pending().await,
        }
    }
}

/// Whether `event` tells of something that a row is made of.
///
/// It names every event: a new one does not compile until it is said here whether it counts.
fn may_change_rows(event: &Event) -> bool {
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
        name: session.terminal().to_string(),
        workspace: match &session.place {
            Place::Workspace { workspace } => Some(workspace.clone()),
            Place::Home { .. } | Place::Free => None,
        },
        worktree,
        branch: session.branch.clone(),
        started_from: session.source_branch.clone(),
        started_in: session
            .source_path
            .as_ref()
            .and_then(|path| path.canonicalize().ok()),
        started_at: session.created_at,
    })
}

/// What the `origin` of each clone of `workspace` says: the repositories in `known`, and for any other clone what is
/// read now. A clone that is gone is forgotten, and one with no `origin`, or with a path as its `origin`, is left out.
fn origins(workspace: &Workspace, known: &Origins) -> Origins {
    let clones: BTreeSet<&PathBuf> = worktrees(workspace)
        .filter_map(|(_, worktree)| worktree.repository.as_ref())
        .collect();
    let mut origins = Origins::default();
    for clone in clones {
        let named = match known.repositories.get(clone) {
            Some(repository) => Some(Ok(repository.clone())),
            None => origin_of(clone),
        };
        match named {
            Some(Ok(repository)) => {
                origins.repositories.insert(clone.clone(), repository);
            }
            None | Some(Err(RemoteUrlError::Local)) => {}
            Some(Err(error)) => {
                origins.refused.insert(clone.clone(), error);
            }
        }
    }
    origins
}

/// The commit that a branch of a clone is at, and when that commit was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BranchHead {
    pub(crate) commit: CommitId,
    pub(crate) at: Timestamp,
}

/// The head of each branch of each clone in `repositories`, by the clone's git directory and the branch's name,
/// read with gitoxide. A clone whose branches cannot be read has none.
fn heads(
    repositories: &HashMap<PathBuf, Repository>,
) -> HashMap<PathBuf, HashMap<String, BranchHead>> {
    repositories
        .keys()
        .filter_map(|clone| {
            let git = GitoxideBackend::open(Some(clone), HashMap::new()).ok()?;
            Some((clone.clone(), branch_heads(&git)))
        })
        .collect()
}

/// The head of each local branch that `git` reads, by the branch's name.
/// A branch at what is no commit, or at a moment that is none, is left out.
fn branch_heads(git: &impl GitBackend) -> HashMap<String, BranchHead> {
    let Ok(heads) = git.branch_heads() else {
        return HashMap::new();
    };
    heads
        .into_iter()
        .filter_map(|head| {
            let read = BranchHead {
                commit: CommitId::new(&head.commit).ok()?,
                at: chrono::DateTime::from_timestamp(head.committed_at, 0)?,
            };
            Some((head.branch, read))
        })
        .collect()
}

/// The repository that the `origin` of the clone with the git directory `clone` names.
pub(crate) fn repository_of(clone: &Path) -> Option<Repository> {
    origin_of(clone)?.ok()
}

/// What the `origin` of the clone with the git directory `clone` names, when it has one.
fn origin_of(clone: &Path) -> Option<Result<Repository, RemoteUrlError>> {
    let url =
        komrade_git::command::run_git_at(clone, &["config", "--get", "remote.origin.url"]).ok()?;
    Some(Repository::from_remote_url(&url))
}

/// Every worktree of `workspace`, with the project it is in, when it is in one.
fn worktrees(
    workspace: &Workspace,
) -> impl Iterator<Item = (Option<&ProjectDir>, &WorkspaceWorktree)> {
    let in_projects = workspace.groups.iter().flat_map(|group| {
        group
            .worktrees
            .iter()
            .map(|worktree| (Some(&group.dir), worktree))
    });
    let ungrouped = workspace.ungrouped.iter().map(|worktree| (None, worktree));
    in_projects.chain(ungrouped)
}

/// The name of the row of the worktree at `path`.
pub(crate) fn row_id(path: &Path) -> RowId {
    RowId::new(&format!("worktree:{}", path.display()))
}

/// A row for every worktree of `workspace`, in the overview's order.
///
/// - Its group is its project, and the directory it is in when it is in no project.
/// - Its title is what it is called below its project.
/// - The worktree and the sessions that live in it are attached, and the branch it has checked out,
///   when it has one and its clone is in `repositories`.
///   A session says which branch that one was started from only while its worktree is still on the session's branch.
/// - It is listed under the worktree of the session that started one of its sessions:
///   the registry keeps the directory a session was started in, and a session lives in that directory.
pub(crate) fn rows(
    workspace: &Workspace,
    sessions: &[LivingSession],
    repositories: &HashMap<PathBuf, Repository>,
    heads: &HashMap<PathBuf, HashMap<String, BranchHead>>,
    tmux: &[TmuxSession],
) -> Vec<StatedRow> {
    let lives_in = |path: &Path| sessions.iter().any(|session| session.worktree == path);
    let started_by = |started_in: &Path, own: &Path| {
        worktrees(workspace)
            .map(|(_, other)| other.path.as_path())
            .filter(|other| *other != own && started_in.starts_with(other) && lives_in(other))
            .max_by_key(|other| other.components().count())
            .map(row_id)
    };
    worktrees(workspace)
        .map(|(project, worktree)| {
            let path = &worktree.path;
            let living: Vec<&LivingSession> = sessions
                .iter()
                .filter(|session| session.worktree == *path)
                .collect();
            let mut attachments = vec![Attachment::Worktree { path: path.clone() }];
            attachments.extend(living.iter().map(|session| Attachment::Session {
                id: session.id.clone(),
                name: session.name.clone(),
            }));
            attachments.extend(branch(worktree, &living, repositories));
            let (group, title) = match project {
                Some(dir) => {
                    let name = dir.name();
                    (
                        StatedGroup {
                            id: GroupId::new(&format!("project:{name}")),
                            title: Some(name.clone()),
                        },
                        match path.strip_prefix(&dir.path) {
                            Ok(below) if !below.as_os_str().is_empty() => {
                                below.display().to_string()
                            }
                            _ => name,
                        },
                    )
                }
                None => {
                    let directory = path.parent().unwrap_or(path).display().to_string();
                    (
                        StatedGroup {
                            id: GroupId::new(&format!("directory:{directory}")),
                            title: Some(directory),
                        },
                        path.file_name().map_or_else(
                            || path.display().to_string(),
                            |name| name.to_string_lossy().into_owned(),
                        ),
                    )
                }
            };
            StatedRow {
                group: Some(group),
                parent: living
                    .iter()
                    .filter_map(|session| session.started_in.as_deref())
                    .find_map(|started_in| started_by(started_in, path)),
                attachments,
                head: local_head(worktree, heads),
                started_at: living.iter().map(|session| session.started_at).max(),
                active_at: TmuxSession::of(tmux, path).and_then(active_at),
                ..StatedRow::new(row_id(path), &title)
            }
        })
        .collect()
}

/// When something last happened in the tmux session `session`, when tmux says.
pub(crate) fn active_at(session: &TmuxSession) -> Option<Timestamp> {
    let seconds = i64::try_from(session.activity)
        .ok()
        .filter(|seconds| *seconds > 0)?;
    chrono::DateTime::from_timestamp(seconds, 0)
}

/// The commit that the branch `worktree` has checked out is at, with where git finds it: the git directory of its
/// clone, and the ref of the branch.
pub(crate) fn local_head(
    worktree: &WorkspaceWorktree,
    heads: &HashMap<PathBuf, HashMap<String, BranchHead>>,
) -> Option<LocalHead> {
    let name = worktree.branch.as_deref()?;
    let clone = worktree.repository.as_ref()?;
    let BranchHead { commit, at } = heads.get(clone)?.get(name)?.clone();
    Some(LocalHead {
        commit,
        at,
        source: FetchSource {
            address: clone.display().to_string(),
            head_ref: format!("refs/heads/{name}"),
        },
    })
}

/// The branch that `worktree` has checked out, as something attached to its row.
pub(crate) fn branch(
    worktree: &WorkspaceWorktree,
    living: &[&LivingSession],
    repositories: &HashMap<PathBuf, Repository>,
) -> Option<Attachment> {
    let name = worktree.branch.as_deref()?;
    let repository = repositories.get(worktree.repository.as_ref()?)?.clone();
    let started_from = living
        .iter()
        .filter(|session| session.branch == name)
        .find_map(|session| session.started_from.as_deref());
    Some(Attachment::Branch {
        change: ChangeId {
            repository,
            branch: BranchName::new(name).ok()?,
        },
        base: started_from.and_then(|base| BranchName::new(base).ok()),
    })
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use komrade_machine::workspace::{Project, ProjectName, WorktreeGroup};

    use super::*;

    const CLONE: &str = "/work/widgets/.bare";
    const WIDGETS: &str = "example.com/acme/widgets";
    const SESSION: &str = "a1b2c3d4";
    const AGENT: &str = "e5f6a7b8";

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

    /// A workspace whose project `acme` holds `worktrees` in its directory `acme/widgets`, at `/work/widgets`.
    fn in_widgets(worktrees: Vec<WorkspaceWorktree>) -> Workspace {
        Workspace {
            projects: Project::by_name([Project {
                name: ProjectName::new("acme"),
                aliases: Vec::new(),
            }]),
            groups: vec![WorktreeGroup {
                dir: ProjectDir {
                    project: ProjectName::new("acme"),
                    path: PathBuf::from("/work/widgets"),
                    below: PathBuf::from("widgets"),
                },
                worktrees,
            }],
            ungrouped: Vec::new(),
        }
    }

    /// What the remote of the clone at [`CLONE`] names.
    fn known() -> HashMap<PathBuf, Repository> {
        HashMap::from([(PathBuf::from(CLONE), WIDGETS.parse().unwrap())])
    }

    /// The session `id`, which lives in the worktree at `worktree`,
    /// and was started on `feature/one`, from `main`, in `/work/widgets/main`.
    fn session(id: &str, worktree: &str) -> LivingSession {
        LivingSession {
            id: SessionId::from(id),
            name: format!("widgets/{id}"),
            workspace: None,
            worktree: PathBuf::from(worktree),
            branch: "feature/one".to_owned(),
            started_from: Some("main".to_owned()),
            started_in: Some(PathBuf::from("/work/widgets/main")),
            started_at: started(),
        }
    }

    /// When the sessions of these tests were started.
    fn started() -> Timestamp {
        chrono::Utc.with_ymd_and_hms(2026, 11, 30, 8, 0, 0).unwrap()
    }

    /// The group of the project `acme/widgets`.
    fn the_project() -> Option<StatedGroup> {
        Some(StatedGroup {
            id: GroupId::new("project:acme/widgets"),
            title: Some("acme/widgets".to_owned()),
        })
    }

    /// The branch `name` of `widgets`, as something attached, with `base`.
    fn attached_branch(name: &str, base: Option<&str>) -> Attachment {
        Attachment::Branch {
            change: ChangeId {
                repository: WIDGETS.parse().unwrap(),
                branch: BranchName::new(name).unwrap(),
            },
            base: base.map(|base| BranchName::new(base).unwrap()),
        }
    }

    #[test]
    fn a_worktree_is_a_row_of_its_project_with_its_sessions_and_its_branch_attached() {
        let workspace = Workspace {
            ungrouped: vec![worktree("/elsewhere/widgets", Some("feature/two"))],
            ..in_widgets(vec![
                worktree("/work/widgets/main", Some("main")),
                worktree("/work/widgets/one", Some("feature/one")),
            ])
        };

        let rows = rows(
            &workspace,
            &[session(SESSION, "/work/widgets/one")],
            &known(),
            &HashMap::new(),
            &[],
        );

        assert_eq!(
            rows,
            [
                StatedRow {
                    group: the_project(),
                    attachments: vec![
                        Attachment::Worktree {
                            path: PathBuf::from("/work/widgets/main"),
                        },
                        attached_branch("main", None),
                    ],
                    ..StatedRow::new(RowId::new("worktree:/work/widgets/main"), "main")
                },
                StatedRow {
                    group: the_project(),
                    attachments: vec![
                        Attachment::Worktree {
                            path: PathBuf::from("/work/widgets/one"),
                        },
                        Attachment::Session {
                            id: SessionId::from(SESSION),
                            name: format!("widgets/{SESSION}"),
                        },
                        attached_branch("feature/one", Some("main")),
                    ],
                    started_at: Some(started()),
                    ..StatedRow::new(RowId::new("worktree:/work/widgets/one"), "one")
                },
                StatedRow {
                    group: Some(StatedGroup {
                        id: GroupId::new("directory:/elsewhere"),
                        title: Some("/elsewhere".to_owned()),
                    }),
                    attachments: vec![
                        Attachment::Worktree {
                            path: PathBuf::from("/elsewhere/widgets"),
                        },
                        attached_branch("feature/two", None),
                    ],
                    ..StatedRow::new(RowId::new("worktree:/elsewhere/widgets"), "widgets")
                },
            ]
        );
    }

    /// The commit that `feature/one` of the clone at [`CLONE`] is at.
    const COMMIT: &str = "1111111111111111111111111111111111111111";

    #[test]
    fn the_heads_of_the_branches_of_a_clone_are_what_git_reads_with_their_commit_dates() {
        let committed_at = chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 2, 0).unwrap();
        let git = komrade_git::MockGitBackend::new(PathBuf::from(CLONE))
            .with_branch_head("feature/one", COMMIT, committed_at.timestamp())
            .with_branch_head("main", "not-a-commit", committed_at.timestamp());

        let heads = branch_heads(&git);

        assert_eq!(
            heads,
            HashMap::from([(
                "feature/one".to_owned(),
                BranchHead {
                    commit: CommitId::new(COMMIT).unwrap(),
                    at: committed_at,
                },
            )])
        );
    }

    #[test]
    fn a_worktree_states_the_commit_its_branch_is_at_with_where_git_finds_it() {
        let workspace = in_widgets(vec![
            worktree("/work/widgets/one", Some("feature/one")),
            worktree("/work/widgets/main", Some("main")),
        ]);
        let at = chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 2, 0).unwrap();
        let commit = CommitId::new(COMMIT).unwrap();
        let heads = HashMap::from([(
            PathBuf::from(CLONE),
            HashMap::from([(
                "feature/one".to_owned(),
                BranchHead {
                    commit: commit.clone(),
                    at,
                },
            )]),
        )]);

        let rows = rows(&workspace, &[], &known(), &heads, &[]);

        let stated: Vec<Option<&LocalHead>> = rows.iter().map(|row| row.head.as_ref()).collect();
        assert_eq!(
            stated,
            [
                Some(&LocalHead {
                    commit,
                    at,
                    source: FetchSource {
                        address: CLONE.to_owned(),
                        head_ref: "refs/heads/feature/one".to_owned(),
                    },
                }),
                None,
            ],
            "a branch that git did not list has no head"
        );
    }

    #[test]
    fn a_worktree_states_when_something_last_happened_in_its_tmux_session() {
        let workspace = in_widgets(vec![
            worktree("/work/widgets/one", Some("feature/one")),
            worktree("/work/widgets/main", Some("main")),
        ]);
        let active = chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 2, 0).unwrap();
        let tmux = [TmuxSession {
            name: "one".to_owned(),
            path: PathBuf::from("/work/widgets/one"),
            belongs_to: Some(PathBuf::from("/work/widgets/one")),
            activity: u64::try_from(active.timestamp()).unwrap(),
            ..TmuxSession::default()
        }];

        let rows = rows(&workspace, &[], &known(), &HashMap::new(), &tmux);

        let activity: Vec<Option<Timestamp>> = rows.iter().map(|row| row.active_at).collect();
        assert_eq!(activity, [Some(active), None]);
    }

    #[test]
    fn a_tmux_session_that_i_started_somewhere_else_has_no_row() {
        let workspace = in_widgets(vec![worktree("/work/widgets/one", Some("feature/one"))]);
        let notes = TmuxSession {
            name: "notes".to_owned(),
            path: PathBuf::from("/home/me/notes"),
            ..TmuxSession::default()
        };
        let rows_with =
            |tmux: &[TmuxSession]| rows(&workspace, &[], &known(), &HashMap::new(), tmux);

        assert_eq!(rows_with(&[notes]), rows_with(&[]));
    }

    #[test]
    fn a_worktree_without_a_branch_or_of_a_clone_that_names_no_repository_is_a_row_with_no_branch()
    {
        let of_another_clone = WorkspaceWorktree {
            repository: Some(PathBuf::from("/work/local/.git")),
            ..worktree("/work/local", Some("main"))
        };
        let workspace = Workspace {
            ungrouped: vec![worktree("/work/detached", None), of_another_clone],
            ..Workspace::default()
        };

        let rows = rows(&workspace, &[], &known(), &HashMap::new(), &[]);

        let attached: Vec<&[Attachment]> =
            rows.iter().map(|row| row.attachments.as_slice()).collect();
        assert_eq!(
            attached,
            [
                [Attachment::Worktree {
                    path: PathBuf::from("/work/detached"),
                }],
                [Attachment::Worktree {
                    path: PathBuf::from("/work/local"),
                }],
            ]
        );
    }

    #[test]
    fn a_worktree_is_listed_under_the_one_of_the_session_that_started_its_session() {
        let workspace = in_widgets(vec![
            worktree("/work/widgets/agent", Some("feature/two")),
            worktree("/work/widgets/main", Some("main")),
            worktree("/work/widgets/one", Some("feature/one")),
        ]);
        let started_in_a_session = LivingSession {
            branch: "feature/two".to_owned(),
            started_from: Some("feature/one".to_owned()),
            started_in: Some(PathBuf::from("/work/widgets/one/src")),
            ..session(AGENT, "/work/widgets/agent")
        };

        let rows = rows(
            &workspace,
            &[session(SESSION, "/work/widgets/one"), started_in_a_session],
            &known(),
            &HashMap::new(),
            &[],
        );

        let parents: Vec<(&str, Option<&str>)> = rows
            .iter()
            .map(|row| (row.title.as_str(), row.parent.as_ref().map(RowId::as_str)))
            .collect();
        assert_eq!(
            parents,
            [
                ("agent", Some("worktree:/work/widgets/one")),
                ("main", None),
                ("one", None),
            ],
            "nobody lives in the worktree of `main`, so what was started there is under nothing"
        );
    }

    #[test]
    fn a_session_says_where_a_branch_started_only_while_its_worktree_is_on_its_branch() {
        let workspace = Workspace {
            ungrouped: vec![worktree("/work/widgets/one", Some("feature/other"))],
            ..Workspace::default()
        };

        let rows = rows(
            &workspace,
            &[session(SESSION, "/work/widgets/one")],
            &known(),
            &HashMap::new(),
            &[],
        );

        assert_eq!(
            rows[0].attachments,
            [
                Attachment::Worktree {
                    path: PathBuf::from("/work/widgets/one"),
                },
                Attachment::Session {
                    id: SessionId::from(SESSION),
                    name: format!("widgets/{SESSION}"),
                },
                attached_branch("feature/other", None),
            ]
        );
    }

    #[test]
    fn a_clone_that_is_known_keeps_its_repository_and_one_that_is_gone_is_forgotten() {
        let workspace = in_widgets(vec![
            worktree("/work/widgets/main", Some("main")),
            worktree("/work/widgets/one", Some("feature/one")),
        ]);
        let mut with_one_that_is_gone = known();
        with_one_that_is_gone.insert(
            PathBuf::from("/work/gadgets/.git"),
            "example.com/acme/gadgets".parse().unwrap(),
        );
        let before = Origins {
            repositories: with_one_that_is_gone,
            refused: HashMap::new(),
        };

        let after = origins(&workspace, &before);

        assert_eq!(after.repositories, known());
        assert_eq!(after.refused, HashMap::new());
    }

    #[test]
    fn a_checkout_whose_directory_is_gone_is_not_there() {
        let here = tempfile::tempdir().unwrap();
        let path = here.path().to_str().unwrap();
        let gone = here.path().join("gone");
        let workspace = in_widgets(vec![
            worktree(path, Some("main")),
            worktree(gone.to_str().unwrap(), Some("feature/one")),
        ]);

        let there: Vec<&Path> = still_there(&workspace).into_keys().collect();

        assert_eq!(there, [here.path()]);
    }

    #[test]
    fn a_checkout_that_takes_the_place_of_another_is_of_its_own_clone() {
        let here = tempfile::tempdir().unwrap();
        let path = here.path().canonicalize().unwrap().join("login");
        let made = |origin: &str| {
            std::fs::create_dir(&path).unwrap();
            komrade_git::command::run_git_at(&path, &["init", "--quiet"]).expect("git runs");
            FoundWorktree {
                path: path.clone(),
                origin: Some(komrade_kernel::RemoteUrl::ssh(&origin.parse().unwrap())),
                branch: None,
                kind: komrade_workspaces::WorktreeKind::Linked,
            }
        };
        let clones = here.path().canonicalize().unwrap().join("clone");

        as_the_overview_has_it(&made(WIDGETS), &mut HashMap::new());
        std::fs::remove_dir_all(&path).unwrap();
        let linked = made("example.com/acme/gadgets");
        std::fs::rename(path.join(".git"), &clones).unwrap();
        std::fs::write(path.join(".git"), format!("gitdir: {}\n", clones.display())).unwrap();
        let mut repositories = HashMap::new();
        let read = as_the_overview_has_it(&linked, &mut repositories);

        assert_eq!(read.repository.as_deref(), Some(clones.as_path()));
        assert_eq!(
            repositories,
            HashMap::from([(clones, "example.com/acme/gadgets".parse().unwrap())])
        );
    }

    #[test]
    fn an_origin_that_is_refused_is_news_once_and_is_read_again() {
        let clone = tempfile::tempdir().unwrap();
        let git =
            |args: &[&str]| komrade_git::command::run_git_at(clone.path(), args).expect("git runs");
        let workspace = in_widgets(vec![WorkspaceWorktree {
            repository: Some(clone.path().to_owned()),
            ..worktree("/work/widgets/main", Some("main"))
        }]);
        git(&["init", "--quiet"]);

        git(&["config", "remote.origin.url", "/srv/git/widgets"]);
        let a_path = origins(&workspace, &Origins::default());
        git(&[
            "config",
            "remote.origin.url",
            "https://example.com/acme/wid@gets",
        ]);
        let refused = origins(&workspace, &a_path);
        let again = origins(&workspace, &refused);
        git(&[
            "config",
            "remote.origin.url",
            "https://example.com/acme/widgets",
        ]);
        let named = origins(&workspace, &again);

        assert_eq!(a_path, Origins::default(), "a path is no mistake");
        assert_eq!(refused.repositories, HashMap::new());
        assert_eq!(refused.refused_since(&a_path).len(), 1);
        assert_eq!(again.refused_since(&refused), []);
        assert_eq!(
            named,
            Origins {
                repositories: HashMap::from([(clone.path().to_owned(), WIDGETS.parse().unwrap())]),
                refused: HashMap::new(),
            }
        );
    }

    #[test]
    fn a_session_is_named_as_its_tmux_session_is_and_by_its_worktree_without_one() {
        let worktree = tempfile::tempdir().unwrap();
        let path = worktree.path().join("one");
        std::fs::create_dir(&path).unwrap();
        let started = || {
            komrade_machine::Session::builder()
                .id(SESSION)
                .path(&path)
                .branch("feature/one")
                .prompt("one")
                .created_at(chrono::DateTime::UNIX_EPOCH)
        };
        let entry = |session| SessionEntry {
            session,
            checks: Vec::new(),
        };

        let named = living(&entry(started().terminal("gmq/one").build())).unwrap();
        let unnamed = living(&entry(started().build())).unwrap();

        assert_eq!(named.name, "gmq/one");
        assert_eq!(
            unnamed.name, "one",
            "a session without a tmux name of its own is named by its worktree"
        );
    }

    #[test]
    fn the_overview_and_a_removed_session_may_change_rows_and_an_issue_does_not() {
        assert!(may_change_rows(&Event::OverviewChanged));
        assert!(may_change_rows(&Event::SessionRemoved {
            id: SessionId::from(SESSION)
        }));
        assert!(!may_change_rows(&Event::IssueEnabledChanged {
            number: komrade_api_spec::IssueNumber::new(1),
            enabled: true,
        }));
    }
}
