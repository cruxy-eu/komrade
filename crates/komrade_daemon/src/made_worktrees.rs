//! The worktrees that are made for sessions, and go with them. It leaves with the old factory, in step D6 of the plan.
//!
//! They are made as `komrade_machine` makes them, and removed over the [`Checkouts`] of the workspaces, which look at
//! everything that would be lost.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use komrade_machine::{Client, Context, MadeWorktree, StartSessionError, StartSessionOpts};
use komrade_session::{AskedBy, Place, Session, SessionId, Sessions};
use komrade_sessions_api::{self as api, EndSessionError};
use komrade_workspaces::{
    BranchAt, Checkouts, Claimed, HeadAt, HeldBack, IfWorkIsLost, MergedAt, Merges, Nested,
    NestedNotKnown, ReadWorktreeError, RemoveWorktreeError, WorkAt, WorktreeToRemove,
};

use crate::control::Mounted;
use crate::workspaces::ForgesInReview;

/// How long a forge may take unless a test says otherwise. An end of a workspace waits as long.
pub(crate) const MERGED_WITHIN: Duration = Duration::from_secs(5);

/// Makes the client for the repository at a path, with the configuration of that, or says why it cannot.
pub type ClientIn<C> = Arc<dyn Fn(&Path) -> Result<Client<C>, String> + Send + Sync>;

/// What making and removing the worktree of a session takes.
pub(crate) struct MadeWorktrees<C: Context, K> {
    pub(crate) client_in: ClientIn<C>,
    pub(crate) checkouts: K,
    /// How long a forge may take to say whether a branch was merged, before its commits count as work.
    pub(crate) merged_within: Duration,
}

/// A worktree that was made for a session, which did not start yet.
pub(crate) struct WorktreeForSession<C: Context> {
    client: Client<C>,
    made: MadeWorktree,
}

impl<C: Context> WorktreeForSession<C> {
    pub(crate) fn directory(&self) -> &Path {
        self.made.directory()
    }

    /// Starts the session in it, or says why it did not start.
    pub(crate) async fn start(self, asked_by: AskedBy) -> Result<SessionId, StartSessionError> {
        let started = self.client.start_in_worktree(self.made, asked_by).await;
        started.map(|started| started.session.id)
    }
}

impl<C: Context, K: Checkouts> MadeWorktrees<C, K> {
    /// Makes a worktree in the repository around the directory that `start` names. No session starts yet.
    pub(crate) fn make(
        &self,
        start: api::StartSessionInWorktree,
    ) -> Result<WorktreeForSession<C>, api::StartSessionError> {
        let api::StartSessionInWorktree {
            directory,
            prompt,
            branch,
        } = start;
        let not_made = |reason: String| api::StartSessionError::WorktreeNotMade { reason };
        let prompt = prompt.unwrap_or_default();
        if prompt.trim().is_empty() && branch.is_none() {
            return Err(not_made(
                "its branch is named after the prompt, and there is none".to_owned(),
            ));
        }
        let unusable = |reason: String| api::StartSessionError::DirectoryUnusable {
            directory: directory.clone(),
            reason,
        };
        if !directory.is_absolute() {
            return Err(unusable("it is no absolute path".to_owned()));
        }
        let resolved = directory
            .canonicalize()
            .map_err(|error| unusable(error.to_string()))?;
        let repository = komrade_git::repository_around(&resolved)
            .ok_or_else(|| not_made(format!("`{}` is in no repository", resolved.display())))?;
        let client = (self.client_in)(repository).map_err(&not_made)?;

        let mut opts = StartSessionOpts::default().cwd(repository);
        if let Some(branch) = branch {
            opts = opts.branch(branch);
        }
        let made = client.make_worktree(&prompt, opts);
        let made = made.map_err(|error| match error {
            StartSessionError::WorktreeFailed { reason } => not_made(reason),
            StartSessionError::GitRequired => not_made(format!(
                "git cannot read the repository `{}`",
                repository.display()
            )),
            other => not_made(other.to_string()),
        })?;
        Ok(WorktreeForSession { client, made })
    }

    /// Removes the worktree that was made for `session`, when nothing is lost with it but what was `agreed` to.
    /// A session that has none, or whose directory is gone or out of reach, has nothing to remove.
    ///
    /// The workspaces that are `mounted` say what is theirs: while none are, no worktree goes.
    pub(crate) async fn remove(
        &self,
        mounted: &Mounted,
        sessions: &Sessions,
        session: &Session,
        agreed: Option<&api::WorkToLose>,
    ) -> Result<(), EndSessionError> {
        if let Place::Workspace { workspace } = sessions.place_of(session) {
            return Err(EndSessionError::InWorkspace { workspace });
        }
        if !sessions.takes_worktree_along(session) || !sessions.reaches_directory_of(session) {
            return Ok(());
        }
        let guests = sessions.guests_of(session);
        if !guests.is_empty() {
            let terminals = guests.iter().map(|guest| guest.terminal().to_string());
            return Err(EndSessionError::HoldsSessions {
                terminals: terminals.collect(),
            });
        }

        let stays = |reason: String| EndSessionError::WorktreeStays {
            directory: session.path.clone(),
            reason,
        };
        // Its terminal could not be ended after this, and would run on in a directory that is gone.
        if let Some(reason) = sessions.not_listed() {
            return Err(stays(format!(
                "the terminals could not be listed: {reason}"
            )));
        }
        let (path, within) = placed(&session.path).map_err(&stays)?;
        let agreed = agreed.cloned().unwrap_or_default();
        let mut merged_at = None;
        let nested;
        let looked = claimed_in(mounted).await.map_err(&stays)?;
        let work = self
            .checkouts
            .work_in(&path, &within, &looked.places())
            .await;
        let holds = match work {
            Ok(mut work) => {
                nested = work.nested.clone();
                if !covers(&agreed, &held_by(work.clone())) {
                    let merges = ForgesInReview(mounted.review.get().cloned());
                    if let Some(head) = merged_head(&merges, &work, self.merged_within).await {
                        work.work = work.work.without_commits_of(&head);
                        merged_at = Some(head.commit);
                    }
                }
                held_by(work)
            }
            Err(ReadWorktreeError::NotRead {
                reason,
                nested: found,
                worktrees,
                ..
            }) => {
                nested = found.clone();
                api::WorkToLose {
                    nested: found.into_iter().map(nested_as).collect(),
                    worktrees,
                    not_read: Some(reason),
                    ..api::WorkToLose::default()
                }
            }
            Err(ReadWorktreeError::Stays { reason, .. }) => return Err(stays(reason)),
            Err(
                error @ (ReadWorktreeError::NothingFound { .. }
                | ReadWorktreeError::WithoutGit { .. }),
            ) => {
                return Err(stays(error.to_string()));
            }
        };
        let now = claimed_in(mounted).await.map_err(&stays)?;
        self.is_nobodys([&looked, &now], &path, &nested, &holds.worktrees)
            .await
            .map_err(|held_back| match held_back {
                HeldBack::IsWorkspace { workspace } => EndSessionError::InWorkspace { workspace },
                other => stays(other.to_string()),
            })?;

        let would_be_lost = |lose: api::WorkToLose| EndSessionError::WorkWouldBeLost {
            directory: session.path.clone(),
            lose: Box::new(lose),
        };
        if !covers(&agreed, &holds) {
            return Err(would_be_lost(holds));
        }
        let worktree = WorktreeToRemove {
            path,
            if_work_is_lost: if_work_is_lost(&holds),
            named: others_of(&holds),
            merged_at,
        };
        match self.checkouts.remove(&worktree, &within).await {
            Ok(()) => Ok(()),
            // It came since it was read.
            Err(RemoveWorktreeError::WorkWouldBeLost { work, .. }) => {
                Err(would_be_lost(api::WorkToLose {
                    uncommitted: work.uncommitted,
                    unpushed: work.unpushed,
                    only_tagged: work.only_tagged,
                    ..holds
                }))
            }
            Err(error) => Err(stays(error.to_string())),
        }
    }

    /// Whether `path` is no workspace's and no project's, nor what is `nested` in it or one of the `worktrees` that lose
    /// their clone, by what was claimed when somebody `looked` at what `path` holds, and by what is `now`.
    /// Nobody looked for the folders of a workspace that was known, or got its place, only after that.
    async fn is_nobodys(
        &self,
        [looked, now]: [&Claimed; 2],
        path: &Path,
        nested: &[Nested],
        worktrees: &BTreeSet<PathBuf>,
    ) -> Result<(), HeldBack> {
        let others = nested.iter().map(|it| &it.path).chain(worktrees);
        let claimed_at = looked.paths().chain(now.paths());
        let mut paths: BTreeSet<_> = claimed_at.chain(others).cloned().collect();
        paths.insert(path.into());
        let resolved = self.checkouts.resolve(&paths).await;
        now.nothing_came(path, looked, &resolved)?;
        looked.may_go(path, nested, worktrees, &resolved)?;
        now.may_go(path, nested, worktrees, &resolved)
    }
}

/// What is a workspace's or a project's now, or why that is not known.
async fn claimed_in(mounted: &Mounted) -> Result<Claimed, String> {
    let claimed = match mounted.workspaces.get() {
        Some(workspaces) => workspaces.claimed().await,
        None => None,
    };
    claimed.ok_or_else(|| {
        "whether it is a workspace is not known, because the workspaces do not run".to_owned()
    })
}

/// The path of the worktree at `directory` with every symbolic link above it followed, and the directory it is in. One
/// at the path itself is not followed: what that leads to is another worktree.
fn placed(directory: &Path) -> Result<(PathBuf, PathBuf), String> {
    let (Some(parent), Some(name)) = (directory.parent(), directory.file_name()) else {
        return Err("it is no directory in another".to_owned());
    };
    let within = parent.canonicalize().map_err(|error| error.to_string())?;
    Ok((within.join(name), within))
}

/// The commit that `work` has checked out, when the commits up to it are on no remote and its forge says that its branch
/// was merged there, `within` that time.
async fn merged_head(merges: &impl Merges, work: &WorkAt, within: Duration) -> Option<HeadAt> {
    let head = work.head.as_ref().filter(|head| head.unpushed > 0)?;
    let branch = BranchAt {
        repository: work.repository.clone()?,
        branch: work.branch.clone()?,
        commit: head.commit.clone(),
    };
    let merged = tokio::time::timeout(within, merges.merged_at(&branch)).await;
    matches!(merged, Ok(MergedAt::Merged { .. })).then(|| head.clone())
}

fn held_by(work: WorkAt) -> api::WorkToLose {
    api::WorkToLose {
        uncommitted: work.work.uncommitted,
        unpushed: work.work.unpushed,
        only_tagged: work.work.only_tagged,
        head: work.head.map(|head| head.commit),
        nested: work.nested.into_iter().map(nested_as).collect(),
        worktrees: work.worktrees,
        not_read: None,
    }
}

fn nested_as(nested: Nested) -> api::NestedRepository {
    let path = nested.path;
    match nested.work {
        Ok(work) => api::NestedRepository {
            path,
            uncommitted: work.uncommitted,
            unpushed: work.unpushed,
            only_tagged: work.only_tagged,
            not_read: None,
            folder_of: None,
        },
        Err(NestedNotKnown::NotRead { reason }) => api::NestedRepository {
            path,
            not_read: Some(reason),
            ..api::NestedRepository::default()
        },
        Err(NestedNotKnown::IsFolder { workspace }) => api::NestedRepository {
            path,
            folder_of: Some(workspace),
            ..api::NestedRepository::default()
        },
    }
}

/// What goes with the worktree, or loses its clone.
fn others_of(holds: &api::WorkToLose) -> BTreeSet<PathBuf> {
    let nested = holds.nested.iter().map(|it| &it.path);
    nested.chain(&holds.worktrees).cloned().collect()
}

/// Work of its own that comes after it was read is refused, unless some of it may be lost anyway.
fn if_work_is_lost(holds: &api::WorkToLose) -> IfWorkIsLost {
    let holds_work = holds.uncommitted + holds.unpushed + holds.only_tagged > 0;
    if holds_work || holds.not_read.is_some() {
        IfWorkIsLost::LoseIt
    } else {
        IfWorkIsLost::Refuse
    }
}

/// Whether everything that a worktree `holds` is among what was `agreed` to. The files are only counted: a file that was
/// changed already, and changed once more, is not told apart.
fn covers(agreed: &api::WorkToLose, holds: &api::WorkToLose) -> bool {
    let commits = holds.unpushed + holds.only_tagged == 0
        || (holds.head == agreed.head
            && holds.unpushed <= agreed.unpushed
            && holds.only_tagged <= agreed.only_tagged);
    let nested = holds.nested.iter().all(|it| {
        agreed.nested.iter().any(|named| {
            named.path == it.path
                && named.not_read.is_some() == it.not_read.is_some()
                && named.folder_of == it.folder_of
                && it.uncommitted <= named.uncommitted
                && it.unpushed <= named.unpushed
                && it.only_tagged <= named.only_tagged
        })
    });
    commits
        && nested
        && holds.uncommitted <= agreed.uncommitted
        && holds.worktrees.is_subset(&agreed.worktrees)
        && (holds.not_read.is_none() || agreed.not_read.is_some())
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use chrono::Utc;
    use komrade_control_api::RunId;
    use komrade_git::GitoxideBackend;
    use komrade_machine::Config;
    use komrade_pty::MockPtyBackend;
    use komrade_review::{ChangeId, CommitId, MergedPullRequest, PullRequestNumber};
    use komrade_review_memory::MemoryFeed;
    use komrade_session::SessionsEvent;
    use komrade_session_files::SessionFiles;
    use komrade_sessions_server::SessionsContext;
    use komrade_workspaces::{
        BranchNaming, HubProject, Input, KeptWorkspaces, Layout, MemoryCheckouts, MemoryOutside,
        MemoryWorkspaceStores, WorkToLose as Work, Workspace, WorkspaceRepository, WorkspaceStore,
        WorkspaceStores, Workspaces,
    };
    use komrade_workspaces_conformance::a_workspace;
    use komrade_workspaces_git::GitCheckouts;
    use komrade_workspaces_server::{StatedProjects, WorkspacesContext, WorkspacesServer};
    use tokio::sync::mpsc;

    use super::*;
    use crate::control::tests::{forge, nine, review_with};
    use crate::sessions::MachineSessions;
    use crate::sessions::tests::Sessions as InTest;
    use crate::workspaces::{ForgesInReview, SessionsInWorkspaces};

    fn work(uncommitted: usize, unpushed: usize, head: &str) -> api::WorkToLose {
        api::WorkToLose {
            uncommitted,
            unpushed,
            head: Some(head.to_owned()),
            ..api::WorkToLose::default()
        }
    }

    #[test]
    fn what_was_agreed_to_covers_that_and_less_and_nothing_that_came_since() {
        let agreed = work(2, 1, "a");

        assert!(covers(&agreed, &agreed));
        assert!(covers(&agreed, &work(1, 1, "a")));
        assert!(covers(&agreed, &work(2, 0, "b")));
        assert!(covers(&api::WorkToLose::default(), &work(0, 0, "a")));
        assert!(!covers(&api::WorkToLose::default(), &work(0, 1, "a")));
        assert!(!covers(&agreed, &work(3, 1, "a")));
        assert!(!covers(&agreed, &work(2, 2, "a")));
        assert!(!covers(&agreed, &work(2, 1, "b")));
    }

    #[test]
    fn what_is_nested_or_not_read_or_loses_its_clone_is_agreed_to_by_itself() {
        let vendor = |unpushed, not_read: Option<&str>| api::WorkToLose {
            nested: vec![api::NestedRepository {
                path: "/git/one/vendor".into(),
                unpushed,
                not_read: not_read.map(Into::into),
                ..api::NestedRepository::default()
            }],
            ..api::WorkToLose::default()
        };
        let elsewhere = api::WorkToLose {
            worktrees: ["/git/two".into()].into(),
            ..api::WorkToLose::default()
        };
        let not_read = api::WorkToLose {
            not_read: Some("denied".to_owned()),
            ..api::WorkToLose::default()
        };
        let nothing = api::WorkToLose::default();

        for holds in [
            vendor(0, None),
            vendor(0, Some("denied")),
            elsewhere,
            not_read,
        ] {
            assert!(!covers(&nothing, &holds), "{holds:?}");
            assert!(covers(&holds, &holds), "{holds:?}");
        }
        assert!(!covers(&vendor(1, None), &vendor(2, None)));
        assert!(!covers(&vendor(0, Some("denied")), &vendor(0, None)));
        assert!(!covers(&vendor(0, None), &vendor(0, Some("denied"))));
    }

    /// Workspaces of no project.
    #[derive(Default)]
    struct NoWorkspaces {
        stores: MemoryWorkspaceStores,
        checkouts: MemoryCheckouts,
    }

    impl WorkspacesContext for NoWorkspaces {
        type Stores = MemoryWorkspaceStores;
        type Checkouts = MemoryCheckouts;

        fn stores(&self) -> &MemoryWorkspaceStores {
            &self.stores
        }

        fn checkouts(&self) -> &MemoryCheckouts {
            &self.checkouts
        }

        fn branch_naming(&self) -> BranchNaming {
            BranchNaming::default()
        }
    }

    /// The workspaces of a project, over the disk.
    struct OnDisk(MemoryWorkspaceStores);

    impl WorkspacesContext for OnDisk {
        type Stores = MemoryWorkspaceStores;
        type Checkouts = GitCheckouts;

        fn stores(&self) -> &MemoryWorkspaceStores {
            &self.0
        }

        fn checkouts(&self) -> &GitCheckouts {
            &GitCheckouts
        }

        fn branch_naming(&self) -> BranchNaming {
            BranchNaming::default()
        }
    }

    fn kp_at(directory: &Path) -> HubProject {
        HubProject {
            codes: BTreeMap::new(),
            name: "kp".parse().unwrap(),
            aliases: BTreeSet::new(),
            directory: Some(directory.to_path_buf()),
            repositories: BTreeSet::new(),
            default_repositories: BTreeSet::new(),
        }
    }

    /// The daemon's features with the project `kp` at `directory`, which has the workspace `kept`, once that is known.
    async fn with_workspace(directory: &Path, kept: &Workspace) -> Arc<Mounted> {
        let stores = MemoryWorkspaceStores::default();
        stores.workspaces().save(kept).await.unwrap();
        let mounted = Arc::new(Mounted::default());
        let (workspaces, _) = WorkspacesServer::start(
            OnDisk(stores),
            SessionsInWorkspaces(Arc::clone(&mounted)),
            ForgesInReview(None),
            MemoryOutside::default(),
            "laptop".parse().unwrap(),
            StatedProjects {
                projects: vec![kp_at(directory)],
                ..StatedProjects::default()
            },
            RunId::from_random_bits(1),
        );
        // Its own directory is among them from the start.
        soon(async {
            while workspaces.claimed().await.unwrap().paths().count() < 2 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await;
        mounted.workspaces.get_or_init(|| workspaces);
        mounted
    }

    /// The daemon's features with the workspaces of no project.
    fn with_no_project() -> Arc<Mounted> {
        let mounted = Arc::new(Mounted::default());
        let (workspaces, _) = WorkspacesServer::start(
            NoWorkspaces::default(),
            SessionsInWorkspaces(Arc::clone(&mounted)),
            ForgesInReview(None),
            MemoryOutside::default(),
            "laptop".parse().unwrap(),
            StatedProjects::default(),
            RunId::from_random_bits(1),
        );
        mounted.workspaces.get_or_init(|| workspaces);
        mounted
    }

    fn git(directory: &Path, args: &[&str]) {
        let ran = std::process::Command::new("git")
            .args(args)
            .current_dir(directory)
            .output()
            .unwrap();
        assert!(ran.status.success(), "{ran:?}");
    }

    /// A repository with one commit, at `main` in the directory. It says who I am itself, as making a branch asks for
    /// that and a machine need not know it.
    fn repository(directory: &Path) -> PathBuf {
        let main = directory.canonicalize().unwrap().join("main");
        std::fs::create_dir_all(main.join("src")).unwrap();
        std::fs::write(main.join("src/lib.rs"), "").unwrap();
        git(&main, &["init", "--quiet"]);
        git(&main, &["config", "user.name", "Me"]);
        git(&main, &["config", "user.email", "me@example.com"]);
        git(&main, &["add", "."]);
        git(&main, &["commit", "--quiet", "-m", "one"]);
        main
    }

    fn sessions_in(directory: &Path) -> MachineSessions<InTest, GitCheckouts> {
        sessions_on(MockPtyBackend::new(), directory, None)
    }

    /// The same, where both the client of the machine and the one that makes a worktree tell `told` what happened, as
    /// those of the daemon do.
    fn sessions_telling(
        directory: &Path,
        told: Option<mpsc::UnboundedSender<SessionsEvent>>,
    ) -> MachineSessions<InTest, GitCheckouts> {
        sessions_on(MockPtyBackend::new(), directory, told)
    }

    /// The same, whose terminals are those of `pty`.
    fn sessions_on(
        pty: MockPtyBackend,
        directory: &Path,
        told: Option<mpsc::UnboundedSender<SessionsEvent>>,
    ) -> MachineSessions<InTest, GitCheckouts> {
        let records = directory.join("sessions");
        let client = move |git| {
            Client::new(InTest {
                config: Config::default(),
                registry: SessionFiles::open(records.clone()).unwrap(),
                pty: pty.clone(),
                seat: komrade_session::MemorySeat::outside(),
                git,
                told: told.clone(),
            })
        };
        let machine = Arc::new(client(None));
        let client_in = move |repository: &Path| {
            let opened = GitoxideBackend::open(Some(&repository.into()), HashMap::new());
            Ok(client(Some(opened.map_err(|error| error.to_string())?)))
        };
        MachineSessions::new(machine, Arc::new(client_in), GitCheckouts)
    }

    fn start(
        directory: PathBuf,
        prompt: &str,
        branch: Option<&str>,
    ) -> api::StartSessionInWorktree {
        api::StartSessionInWorktree {
            directory,
            prompt: Some(prompt.to_owned()),
            branch: branch.map(Into::into),
        }
    }

    fn end(id: &SessionId, lose: Option<api::WorkToLose>) -> api::EndSessionWithWorktree {
        api::EndSessionWithWorktree {
            id: id.clone(),
            caller: None,
            lose,
        }
    }

    #[tokio::test]
    async fn a_worktree_is_made_next_to_the_one_i_am_in_and_goes_with_what_i_agreed_to_alone() {
        let dir = tempfile::tempdir().unwrap();
        let main = repository(dir.path());
        let sessions = sessions_in(dir.path()).next_to(with_no_project());

        let started = sessions
            .start_in_worktree(
                AskedBy::Me,
                start(main.join("src"), "the login", Some("feature/login")),
            )
            .await
            .unwrap();
        let worktree = started.directory.clone();
        std::fs::write(worktree.join("notes"), "").unwrap();
        // The commit of a repository with no remote is on none.
        let Err(EndSessionError::WorkWouldBeLost { lose, .. }) = sessions
            .end_with_worktree(AskedBy::Me, end(&started.id, None))
            .await
        else {
            panic!("the work would be lost");
        };
        std::fs::write(worktree.join("more"), "").unwrap();
        let more = sessions
            .end_with_worktree(AskedBy::Me, end(&started.id, Some((*lose).clone())))
            .await;
        std::fs::remove_file(worktree.join("more")).unwrap();
        let was_there = worktree.is_dir();
        let ended = sessions
            .end_with_worktree(AskedBy::Me, end(&started.id, Some((*lose).clone())))
            .await;

        assert_eq!(worktree, main.with_file_name("feature-login"));
        assert_eq!(started.branch.as_deref(), Some("feature/login"));
        assert_eq!((lose.uncommitted, lose.unpushed), (1, 1));
        assert!(matches!(
            more,
            Err(EndSessionError::WorkWouldBeLost { lose, .. }) if lose.uncommitted == 2
        ));
        assert!(was_there);
        assert!(ended.is_ok(), "{ended:?}");
        assert!(!worktree.exists());
        assert!(main.join("src/lib.rs").exists());
        assert!(sessions.list().await.unwrap().sessions.is_empty());
    }

    #[tokio::test]
    async fn a_worktree_stays_while_tmux_does_not_say_what_runs_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let main = repository(dir.path());
        let pty = MockPtyBackend::new();
        let sessions = sessions_on(pty.clone(), dir.path(), None).next_to(with_no_project());
        let start = start(main.join("src"), "the login", Some("feature/login"));
        let started = sessions.start_in_worktree(AskedBy::Me, start).await;
        let started = started.unwrap();
        let Err(EndSessionError::WorkWouldBeLost { lose, .. }) = sessions
            .end_with_worktree(AskedBy::Me, end(&started.id, None))
            .await
        else {
            panic!("the work would be lost");
        };

        pty.fail_to_list("tmux did not answer");
        let ended = sessions
            .end_with_worktree(AskedBy::Me, end(&started.id, Some(*lose)))
            .await;

        assert!(
            matches!(&ended, Err(EndSessionError::WorktreeStays { .. })),
            "{ended:?}"
        );
        assert!(started.directory.join("src/lib.rs").exists());
    }

    #[tokio::test]
    async fn a_session_in_a_made_worktree_says_once_that_it_started_and_once_that_it_ended() {
        let dir = tempfile::tempdir().unwrap();
        let main = repository(dir.path());
        let (told, mut events) = mpsc::unbounded_channel();
        let sessions = sessions_telling(dir.path(), Some(told)).next_to(with_no_project());

        let started = sessions
            .start_in_worktree(AskedBy::Me, start(main, "the login", Some("feature/login")))
            .await
            .unwrap();
        let Err(EndSessionError::WorkWouldBeLost { lose, .. }) = sessions
            .end_with_worktree(AskedBy::Me, end(&started.id, None))
            .await
        else {
            panic!("its commit is on no remote");
        };
        let ended = sessions
            .end_with_worktree(AskedBy::Me, end(&started.id, Some(*lose)))
            .await;

        assert!(ended.is_ok(), "{ended:?}");
        let mut said = Vec::new();
        while let Ok(event) = events.try_recv() {
            said.push(match event {
                SessionsEvent::SessionStarted {
                    session, address, ..
                } => ("started", session.id, address),
                SessionsEvent::SessionEnded {
                    session, address, ..
                } => ("ended", session.id, address),
                other => panic!("nothing else happened: {other:?}"),
            });
        }
        // It is in no workspace, so it has no address.
        let expected = [
            ("started", started.id.clone(), None),
            ("ended", started.id, None),
        ];
        assert_eq!(said, expected);
    }

    fn head_of(directory: &Path) -> String {
        let mut git = std::process::Command::new("git");
        git.args(["rev-parse", "HEAD"]).current_dir(directory);
        let hash = String::from_utf8(git.output().unwrap().stdout).unwrap();
        hash.trim().to_owned()
    }

    #[tokio::test]
    async fn commits_that_the_forge_merged_where_the_worktree_is_are_no_work_and_files_are() {
        let dir = tempfile::tempdir().unwrap();
        let main = repository(dir.path());
        let mounted = with_no_project();
        let feed = MemoryFeed::new(forge(), []);
        mounted.review.get_or_init(|| review_with(feed.clone()));
        let sessions = sessions_in(dir.path()).waiting_for_a_forge(A_WHILE);
        let sessions = sessions.next_to(mounted);
        let started = sessions
            .start_in_worktree(AskedBy::Me, start(main, "the login", Some("login")))
            .await
            .unwrap();
        let worktree = started.directory.clone();
        let origin = "git@example.com:acme/widgets.git";
        git(&worktree, &["remote", "add", "origin", origin]);
        let merge = |number: u64, head: &str| {
            let change = ChangeId {
                repository: "example.com/acme/widgets".parse().unwrap(),
                branch: "login".parse().unwrap(),
            };
            let merged = MergedPullRequest {
                number: PullRequestNumber::new(number).unwrap(),
                head: CommitId::new(head).unwrap(),
                at: nine(),
                details: None,
            };
            feed.merge(change, merged);
        };
        let lost = async || match sessions
            .end_with_worktree(AskedBy::Me, end(&started.id, None))
            .await
        {
            Err(EndSessionError::WorkWouldBeLost { lose, .. }) => (lose.uncommitted, lose.unpushed),
            other => panic!("the work would be lost: {other:?}"),
        };

        let not_merged = lost().await;
        merge(12, &"e".repeat(40));
        let merged_elsewhere = lost().await;
        merge(13, &head_of(&worktree));
        std::fs::write(worktree.join("notes"), "").unwrap();
        let with_a_file = lost().await;
        std::fs::remove_file(worktree.join("notes")).unwrap();
        let ended = sessions
            .end_with_worktree(AskedBy::Me, end(&started.id, None))
            .await;

        assert_eq!(not_merged, (0, 1));
        assert_eq!(merged_elsewhere, (0, 1));
        assert_eq!(with_a_file, (1, 0));
        assert!(ended.is_ok(), "{ended:?}");
        assert!(!worktree.exists());
    }

    /// Longer than [`soon`] waits, all told, and not for ever.
    const A_WHILE: Duration = Duration::from_mins(2);

    async fn soon<T>(work: impl Future<Output = T>) -> T {
        let done = tokio::time::timeout(Duration::from_secs(20), work).await;
        done.expect("it is done in time")
    }

    #[tokio::test]
    async fn other_sessions_open_while_a_worktree_goes_and_none_starts_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let main = repository(dir.path());
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        let mounted = with_no_project();
        let feed = MemoryFeed::new(forge(), []);
        mounted.review.get_or_init(|| review_with(feed.clone()));
        // The forge keeps it waiting, as a slow disk would, until the test lets it answer. When the test fails before
        // that, the worktree lets go of its thread in the end.
        let sessions = sessions_in(dir.path()).waiting_for_a_forge(A_WHILE);
        let sessions = Arc::new(sessions.next_to(mounted));
        let plain = |directory| api::StartSession {
            directory,
            place: None,
            name: None,
            prompt: None,
            command: None,
        };
        let other = sessions.start(AskedBy::Me, plain(elsewhere)).await.unwrap();
        let going = sessions
            .start_in_worktree(AskedBy::Me, start(main, "the login", Some("login")))
            .await
            .unwrap();
        let origin = "git@example.com:acme/widgets.git";
        git(&going.directory, &["remote", "add", "origin", origin]);
        feed.hold_answers();
        let ending = tokio::spawn({
            let (sessions, end) = (Arc::clone(&sessions), end(&going.id, None));
            async move { sessions.end_with_worktree(AskedBy::Me, end).await }
        });
        soon(async {
            while feed.asked_after().is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await;

        let open = sessions.open(api::OpenTerminal {
            of: api::TerminalOf::Session { id: other.id },
            client: None,
        });
        let opened = soon(open).await;
        let in_it = soon(sessions.start(AskedBy::Me, plain(going.directory.clone()))).await;
        feed.answer();
        let refused = soon(ending).await.unwrap();
        let once_it_stays = sessions.start(AskedBy::Me, plain(going.directory)).await;

        assert_eq!(opened, Ok(api::Opened::Shown));
        assert!(matches!(
            in_it,
            Err(api::StartSessionError::DirectoryUnusable { .. })
        ));
        assert!(matches!(
            refused,
            Err(EndSessionError::WorkWouldBeLost { .. })
        ));
        assert!(once_it_stays.is_ok(), "{once_it_stays:?}");
    }

    /// A forge that never answers.
    struct Silent;

    impl Merges for Silent {
        async fn merged_at(&self, _: &BranchAt) -> MergedAt {
            std::future::pending().await
        }
    }

    #[tokio::test(start_paused = true)]
    async fn commits_are_work_when_the_forge_does_not_answer_in_time() {
        let work = WorkAt {
            path: "/git/one".into(),
            is_there: true,
            repository: Some("example.com/acme/widgets".parse().unwrap()),
            branch: Some("login".parse().unwrap()),
            head: Some(HeadAt {
                commit: "a".repeat(40),
                unpushed: 1,
            }),
            work: Work {
                unpushed: 1,
                ..Work::default()
            },
            nested: Vec::new(),
            worktrees: BTreeSet::new(),
        };

        assert_eq!(merged_head(&Silent, &work, MERGED_WITHIN).await, None);
    }

    #[tokio::test]
    async fn another_repository_in_the_worktree_is_named_before_it_goes() {
        let dir = tempfile::tempdir().unwrap();
        let main = repository(dir.path());
        let sessions = sessions_in(dir.path()).next_to(with_no_project());
        let started = sessions
            .start_in_worktree(AskedBy::Me, start(main, "the login", Some("login")))
            .await
            .unwrap();
        let nested = repository(&started.directory);

        let refused = sessions
            .end_with_worktree(AskedBy::Me, end(&started.id, None))
            .await;

        assert!(matches!(
            refused,
            Err(EndSessionError::WorkWouldBeLost { lose, .. })
                if lose.nested.iter().any(|it| it.path == nested)
        ));
        assert!(nested.exists());
    }

    #[tokio::test]
    async fn a_folder_of_a_workspace_goes_with_the_worktree_around_it_only_when_i_agree() {
        let its_worktree = a_workspace("kp/login/inner", |_| {});
        let beside_its_worktrees = a_workspace("kp/login/inner", |it| {
            it.layout = Layout::HoldsWorktrees;
            it.repositories = vec![WorkspaceRepository {
                repository: "github.com/acme/docs".parse().unwrap(),
                branches: vec!["fix/inner".parse().unwrap()],
                base: None,
            }];
        });
        for kept in [its_worktree, beside_its_worktrees] {
            let dir = tempfile::tempdir().unwrap();
            let main = repository(dir.path());
            let root = main.parent().unwrap();
            let sessions = sessions_in(dir.path()).next_to(with_workspace(root, &kept).await);
            let started = sessions
                .start_in_worktree(AskedBy::Me, start(main.clone(), "the login", Some("login")))
                .await
                .unwrap();
            let worktree = started.directory.clone();
            let ends = async |lose| {
                let end = end(&started.id, lose);
                sessions.end_with_worktree(AskedBy::Me, end).await
            };
            std::fs::write(main.join(".git/info/exclude"), "/inner\n").unwrap();
            let named = |ended| match ended {
                Err(EndSessionError::WorkWouldBeLost { lose, .. }) => *lose,
                other => panic!("its commit is on no remote: {other:?}"),
            };

            let long_gone = named(ends(None).await);
            let inner = worktree.join("inner");
            std::fs::create_dir(&inner).unwrap();
            std::fs::write(inner.join("mine"), "nowhere else").unwrap();
            let there = named(ends(Some(long_gone.clone())).await);
            let is_there = inner.join("mine").exists();
            let mut a_repository = there.clone();
            a_repository.nested[0] = api::NestedRepository {
                path: inner.clone(),
                not_read: Some("denied".to_owned()),
                ..api::NestedRepository::default()
            };
            let not_that = named(ends(Some(a_repository)).await);
            let ended = ends(Some(there.clone())).await;

            assert_eq!(long_gone.nested, []);
            assert_eq!(there.nested.len(), 1);
            assert_eq!(not_that, there);
            assert_eq!(there.nested[0].path, inner);
            assert_eq!(
                there.nested[0].folder_of,
                Some(kept.parts().address.clone())
            );
            assert!(is_there);
            assert!(ended.is_ok(), "{ended:?}");
            assert!(!worktree.exists());
        }
    }

    #[tokio::test]
    async fn a_worktree_stays_when_a_project_was_loaded_only_after_it_was_looked_at() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let worktree = root.join("login");
        let mut hub = Workspaces::new("laptop".parse().unwrap(), BranchNaming::default());
        let stated = Input::ProjectsStated {
            projects: vec![kp_at(&root)],
            elsewhere: BTreeMap::new(),
        };
        hub.handle(stated, Utc::now());
        let looked = hub.claimed();
        let loaded = Input::Loaded {
            project: "kp".parse().unwrap(),
            loaded: Ok(KeptWorkspaces::default()),
        };
        hub.handle(loaded, Utc::now());
        let now = hub.claimed();
        let no_client: ClientIn<InTest> = Arc::new(|_| Err("no session starts".to_owned()));
        let worktrees = MadeWorktrees {
            client_in: no_client,
            checkouts: GitCheckouts,
            merged_within: MERGED_WITHIN,
        };
        let is_nobodys = async |claimed| {
            let nobody = BTreeSet::new();
            worktrees.is_nobodys(claimed, &worktree, &[], &nobody).await
        };

        let since = is_nobodys([&looked, &now]).await;
        let before = is_nobodys([&now, &now]).await;

        assert!(matches!(since, Err(HeldBack::NotKnown { .. })), "{since:?}");
        assert_eq!(before, Ok(()));
    }

    #[tokio::test]
    async fn a_worktree_stays_when_a_workspace_got_a_place_in_it_after_it_was_looked_at() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let worktree = root.join("login");
        std::fs::create_dir(&worktree).unwrap();
        std::os::unix::fs::symlink(&worktree, root.join("link")).unwrap();
        let claimed_with = |workspaces: Vec<Workspace>| {
            let mut hub = Workspaces::new("laptop".parse().unwrap(), BranchNaming::default());
            let projects = vec![kp_at(&root)];
            let elsewhere = BTreeMap::new();
            hub.handle(
                Input::ProjectsStated {
                    projects,
                    elsewhere,
                },
                Utc::now(),
            );
            let project = "kp".parse().unwrap();
            let kept = KeptWorkspaces {
                workspaces,
                ..KeptWorkspaces::default()
            };
            let loaded = Ok(kept);
            hub.handle(Input::Loaded { project, loaded }, Utc::now());
            hub.claimed()
        };
        let no_client: ClientIn<InTest> = Arc::new(|_| Err("no session starts".to_owned()));
        let worktrees = MadeWorktrees {
            client_in: no_client,
            checkouts: GitCheckouts,
            merged_within: MERGED_WITHIN,
        };
        let looked = claimed_with(vec![]);
        let goes = async |now: &Claimed| {
            let nobody = BTreeSet::new();
            worktrees
                .is_nobodys([&looked, now], &worktree, &[], &nobody)
                .await
        };

        let elsewhere = goes(&claimed_with(vec![a_workspace("kp/other", |_| {})])).await;
        let in_it = goes(&claimed_with(vec![a_workspace("kp/login/inner", |_| {})])).await;
        let through_a_link = goes(&claimed_with(vec![a_workspace("kp/link/inner", |_| {})])).await;

        assert_eq!(elsewhere, Ok(()));
        for refused in [in_it, through_a_link] {
            let refused = refused.unwrap_err().to_string();
            assert!(refused.contains("only after"), "{refused}");
        }
    }

    #[tokio::test]
    async fn no_worktree_goes_while_the_workspaces_do_not_run() {
        let dir = tempfile::tempdir().unwrap();
        let main = repository(dir.path());
        let sessions = sessions_in(dir.path());
        let started = sessions
            .start_in_worktree(AskedBy::Me, start(main, "the login", Some("login")))
            .await
            .unwrap();

        let refused = sessions
            .end_with_worktree(AskedBy::Me, end(&started.id, None))
            .await;

        assert!(matches!(
            refused,
            Err(EndSessionError::WorktreeStays { .. })
        ));
        assert!(started.directory.is_dir());
    }

    #[tokio::test]
    async fn a_worktree_that_cannot_be_made_is_refused_and_nothing_starts() {
        let dir = tempfile::tempdir().unwrap();
        let main = repository(dir.path());
        let sessions = sessions_in(dir.path());
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();

        for refused in [
            start(elsewhere, "the login", None),
            start(main.clone(), " ", None),
        ] {
            let not_made = sessions.start_in_worktree(AskedBy::Me, refused).await;
            assert!(matches!(
                not_made,
                Err(api::StartSessionError::WorktreeNotMade { .. })
            ));
        }
        assert!(sessions.list().await.unwrap().sessions.is_empty());
    }
}
