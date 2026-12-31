//! The checkouts and sessions of this machine as a source of rows for review.
//!
//! [`CheckoutReporter`] states a row for every workspace of the projects, and for every checkout in one that is none:
//! see [`rows`](crate::rows). It is told the tree of the workspaces, and reads the sessions as the sessions feature does.
//! The checkouts in no project are listed after them: see [`configured_projects`](crate::configured_projects), which
//! leaves with `[projects]`.
//!
//! It searches nothing itself. What a checkout has checked out, and the commit and the date of each branch, it reads with
//! gitoxide in the git directory of its clone: it reads no working tree. When a branch moved, it reads the clone of that
//! one alone, and every clone each other time.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use backon::{ExponentialBuilder, Retryable};
use komrade_git::{GitBackend, GitoxideBackend, HeadWatch, HeadsChange};
use komrade_kernel::{Repository, SessionId, WorkspaceAddress};
use komrade_machine::{Client, Context};
use komrade_review::{BranchName, ChangeId, CommitId, FetchSource, LocalHead, Looked, Timestamp};
use komrade_review_inbox::{Attachment, RowId, RowSource, RowsStated, StatedRow};
use komrade_session::{LiveTerminal, Place, Session, TerminalName};
use komrade_workspaces::{Contents, FoundWorktree, Tree, TreeKnown, TreeSearch};
use thiserror::Error;
use tokio::sync::{Mutex, watch};
use tokio::time::Instant;

use crate::configured_projects::outside_rows;
use crate::rows::{Known, group_of, has_one_that_is_gone, known_directories, with_workspaces};

/// The checkouts and sessions of this machine, as rows that review follows.
///
/// It states them when the workspaces are others.
/// While someone looks, it also states them when a branch moves or another one is checked out, which the system tells
/// by the files that git writes, and when a session changed through this daemon. While nobody does it watches
/// nothing, and the first who looks gets what changed meanwhile. It has no timer.
///
/// A watch can miss something, so whoever asks has everything [read again](RowSource::read_again), and watched anew.
/// What was read again and is the same is not stated: also what this daemon wrote in a clone and had stated already.
///
/// A read that fails is tried again until it does not, and what was stated last stays meanwhile.
pub struct CheckoutReporter {
    sessions: ReadSessions,
    rows: WorkspaceRows,
    attention: watch::Sender<Attention>,
    asked: watch::Sender<()>,
    /// Told each time the tree may miss a worktree.
    searches: watch::Sender<()>,
    watch: Mutex<Watch>,
}

/// The terminals that are alive, by name.
pub(crate) type AliveTerminals = BTreeMap<TerminalName, LiveTerminal>;

/// Reads the sessions of this machine and the terminals that are alive, or says why it cannot. It blocks.
pub(crate) type ReadSessions =
    Arc<dyn Fn() -> Result<(Vec<Session>, AliveTerminals), String> + Send + Sync>;

/// The sessions that `client` reads. When the terminals could not be listed, no session did anything.
///
/// What it returns runs on a thread that may block, of the runtime that this is called on.
pub(crate) fn sessions_of<C>(client: Arc<Client<C>>) -> ReadSessions
where
    C: Context + Send + Sync + 'static,
{
    Arc::new(move || {
        let read = tokio::runtime::Handle::current().block_on(client.sessions_now());
        let sessions = read.map_err(|error| error.to_string())?;
        let alive = sessions.alive().cloned().unwrap_or_default();
        Ok((sessions.records().to_vec(), alive))
    })
}

/// How long after everything was read again it is not, whoever asks. HQ asks each time its window comes to the front, and
/// with many worktrees that is a second of work for the disk. What is asked meanwhile is done when this is over.
const READ_AGAIN_AFTER: Duration = Duration::from_secs(10);

/// How long after a read that failed it is tried again: until it does not fail, ever longer apart, up to as long as
/// whoever asks may have to wait.
const TRY_AGAIN: ExponentialBuilder = ExponentialBuilder::new()
    .with_min_delay(Duration::from_millis(250))
    .with_max_delay(READ_AGAIN_AFTER)
    .without_max_times();

/// Whether anybody looks at the rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Attention {
    Nobody,
    Someone,
}

/// Where the rows are told what other features know: which workspaces there are, and that a session is another one.
#[derive(Clone)]
pub struct WorkspaceRows {
    tree: watch::Sender<Arc<Tree>>,
    /// How many trees were told while a first search went on.
    unsearched: Arc<AtomicU64>,
    sessions: watch::Sender<()>,
    searches: watch::Receiver<()>,
    attention: watch::Receiver<Attention>,
}

impl WorkspaceRows {
    pub(crate) fn state(&self, tree: Tree) {
        // Counted before it is told: whoever reads the count and then the tree never misses one that it was told of.
        match tree.known {
            TreeKnown::NotAll => {
                self.unsearched.fetch_add(1, Ordering::SeqCst);
            }
            TreeKnown::WhatCouldBeRead | TreeKnown::All => {}
        }
        self.tree.send_replace(Arc::new(tree));
    }

    /// A session started, ended or has another name.
    pub(crate) fn sessions_changed(&self) {
        self.sessions.send_replace(());
    }

    /// Hears each time the projects are to be searched, because the tree may miss a worktree.
    pub(crate) fn searches(&self) -> watch::Receiver<()> {
        self.searches.clone()
    }

    /// Hears whether anybody looks at the rows.
    pub(crate) fn attention(&self) -> watch::Receiver<Attention> {
        self.attention.clone()
    }

    /// One that no source of rows reads, with what it was last told of the workspaces and of the sessions.
    #[cfg(test)]
    pub(crate) fn told() -> (Self, watch::Receiver<Arc<Tree>>, watch::Receiver<()>) {
        let (tree, told) = watch::channel(Arc::default());
        let (sessions, changed) = watch::channel(());
        let (_, searches) = watch::channel(());
        let (_, attention) = watch::channel(Attention::Nobody);
        let rows = Self {
            tree,
            unsearched: Arc::default(),
            sessions,
            searches,
            attention,
        };
        (rows, told, changed)
    }
}

/// What the reporter keeps between two sets.
struct Watch {
    tree: watch::Receiver<Arc<Tree>>,
    sessions: watch::Receiver<()>,
    attention: watch::Receiver<Attention>,
    asked: watch::Receiver<()>,
    /// Before then nobody who asks is heard.
    asked_from: Instant,
    /// The branches of the clones, while someone looks.
    heads: Option<HeadWatch>,
    /// Why a set is to be read, while one is: the first one, and one whose read was broken off.
    due: Option<Woken>,
    /// What the last read found. None before the first one, and after one that was broken off.
    on_disk: Option<OnDisk>,
    /// What was stated last, or is as soon as `whole` is.
    stated: Option<RowsStated>,
    /// How many trees were told, by the last read, while a first search went on.
    unsearched: u64,
    /// The same, by the last read that was stated.
    unsearched_stated: u64,
    /// What is stated next, whatever happens: the set before it said the same rows, and that not everything was searched.
    whole: Option<RowsStated>,
}

/// Why nothing was read.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
enum ReadError {
    #[error("the sessions cannot be listed: {reason}")]
    Sessions { reason: String },
    #[error("the read broke off: {reason}")]
    BrokeOff { reason: String },
}

/// Why the rows are read.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Woken {
    /// What another feature said, or someone who looks now: the set is stated whatever it is.
    Told,
    /// What git wrote in a clone.
    Git(HeadsChange),
    /// Someone asked for all of it.
    Asked,
}

/// A session, as far as a row says something of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LivingSession {
    pub(crate) id: SessionId,
    /// The name of its tmux session, as tmux and the session picker show it.
    pub(crate) name: String,
    /// The workspace that is its place, when its record says one.
    pub(crate) workspace: Option<WorkspaceAddress>,
    /// The worktree it lives in, with no link in its path.
    pub(crate) worktree: PathBuf,
    /// The branch it was started on.
    pub(crate) branch: String,
    /// The branch its worktree was made from.
    pub(crate) started_from: Option<String>,
    /// The directory it was started in.
    pub(crate) started_in: Option<PathBuf>,
    /// When it was started, as its record says.
    pub(crate) started_at: Timestamp,
}

/// A clone or a worktree on this machine, as far as a row says something of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Checkout {
    pub(crate) path: PathBuf,
    /// What it has checked out, or the branch that is rebased in it. None when HEAD is detached for anything else.
    pub(crate) branch: Option<String>,
    /// The git directory of its clone, when git can read it.
    pub(crate) clone: Option<PathBuf>,
}

impl Checkout {
    /// The checkout at `path` as git reads it now, on the branch it was on `last` when git cannot.
    pub(crate) fn at(path: &Path, last: Option<String>) -> Self {
        let git = GitoxideBackend::open(Some(&path.to_path_buf()), HashMap::new()).ok();
        Self {
            path: path.to_path_buf(),
            branch: match git.as_ref().map(GitoxideBackend::worked_on) {
                Some(Ok(branch)) => branch,
                _ => last,
            },
            clone: git.and_then(|git| git.common_dir().ok()),
        }
    }
}

impl CheckoutReporter {
    pub(crate) fn new(read_sessions: ReadSessions) -> Self {
        // Nothing was searched until it is told of a tree.
        let (tree, tree_stated) = watch::channel(Arc::new(Tree {
            search: TreeSearch::First,
            ..Tree::default()
        }));
        let (sessions, sessions_changed) = watch::channel(());
        let (searches, searches_due) = watch::channel(());
        let (asked, asks) = watch::channel(());
        let (attention, looks) = watch::channel(Attention::Nobody);
        Self {
            sessions: read_sessions,
            rows: WorkspaceRows {
                tree,
                unsearched: Arc::default(),
                sessions,
                searches: searches_due,
                attention: looks.clone(),
            },
            attention,
            asked,
            searches,
            watch: Mutex::new(Watch {
                tree: tree_stated,
                sessions: sessions_changed,
                attention: looks,
                asked: asks,
                asked_from: Instant::now(),
                heads: None,
                due: Some(Woken::Told),
                on_disk: None,
                stated: None,
                unsearched: 0,
                unsearched_stated: 0,
                whole: None,
            }),
        }
    }

    /// Where it is told what other features know. Until it is told of the workspaces, no checkout is one.
    pub fn workspaces(&self) -> WorkspaceRows {
        self.rows.clone()
    }

    /// Reads the rows, as of the moment before the read.
    async fn read(&self, watch: &mut Watch, woken: &Woken) -> Result<RowsStated, ReadError> {
        if *woken == Woken::Asked {
            // One that failed, or whose disk went and came back, is not to be told from one where nothing happens.
            watch.heads = None;
            watch.asked_from = Instant::now() + READ_AGAIN_AFTER;
        }
        let as_of = chrono::Utc::now();
        let sessions = Arc::clone(&self.sessions);
        // Without the watch that told of them, others may have changed since.
        let moved = match woken {
            Woken::Git(HeadsChange::Heads(clones)) if watch.heads.is_some() => watch
                .on_disk
                .take()
                .map(|on_disk| (on_disk, clones.clone())),
            _ => None,
        };
        // What else changed meanwhile wakes the rows by itself, so nothing is taken from it here.
        if let Some((mut on_disk, clones)) = moved {
            let read = tokio::task::spawn_blocking(move || {
                let rows = sessions().map(|(sessions, alive)| {
                    on_disk.renew(&clones);
                    on_disk.stated(as_of, &sessions, &alive)
                });
                (on_disk, rows)
            });
            let (on_disk, rows) = read.await.map_err(broke_off)?;
            watch.on_disk = Some(on_disk);
            let rows = rows.map_err(|reason| ReadError::Sessions { reason })?;
            return Ok(rows);
        }

        let unsearched = self.rows.unsearched.load(Ordering::SeqCst);
        let tree = Arc::clone(&watch.tree.borrow_and_update());
        watch.sessions.borrow_and_update();
        let attention = *watch.attention.borrow_and_update();
        let mut heads = match attention {
            Attention::Nobody => None,
            Attention::Someone => watch.heads.take().or_else(watch_over_heads),
        };
        let may_miss = match woken {
            Woken::Told | Woken::Git(HeadsChange::Heads(_)) => |_: &Tree| false,
            Woken::Git(HeadsChange::Worktrees) => misses_a_worktree,
            Woken::Asked => |_: &Tree| true,
        };
        let read = tokio::task::spawn_blocking(move || {
            let rows = sessions().map(|(sessions, alive)| {
                let tree = with_real_paths(Tree::clone(&tree));
                let may_miss = may_miss(&tree);
                let on_disk = OnDisk::read(tree, heads.as_mut());
                let rows = on_disk.stated(as_of, &sessions, &alive);
                (rows, on_disk, may_miss)
            });
            (heads, rows)
        });
        let (heads, rows) = read.await.map_err(broke_off)?;
        watch.heads = heads;
        let (rows, on_disk, may_miss) = rows.map_err(|reason| ReadError::Sessions { reason })?;
        watch.on_disk = Some(on_disk);
        watch.unsearched = unsearched;
        if may_miss {
            self.searches.send_replace(());
        }
        Ok(rows)
    }
}

fn broke_off(error: tokio::task::JoinError) -> ReadError {
    ReadError::BrokeOff {
        reason: error.to_string(),
    }
}

impl RowSource for CheckoutReporter {
    async fn work(&self) {
        self.attention.send_replace(Attention::Someone);
    }

    async fn rest(&self) {
        self.attention.send_replace(Attention::Nobody);
    }

    async fn read_again(&self) {
        self.asked.send_replace(());
    }

    async fn next(&self) -> RowsStated {
        loop {
            if let Some(whole) = self.watch.lock().await.whole.take() {
                return whole;
            }
            let woken = self.watch.lock().await.due().await;
            let read = || async { self.read(&mut *self.watch.lock().await, &woken).await };
            let read = read.retry(TRY_AGAIN).notify(|error, after| {
                tracing::warn!(%error, ?after, "the rows for review are read again");
            });
            // It gives up on no failure. If it did, what was due still is.
            let Ok(mut stated) = read.await else {
                continue;
            };
            let mut watch = self.watch.lock().await;
            watch.due = None;
            // A new place was searched before anybody read that it was to be. What was found there is no news, and only a
            // set that says that not everything was searched tells.
            let is_over = match stated.looked {
                Looked::NotEverywhere => false,
                Looked::WhereItCould | Looked::Everywhere => true,
            };
            let was_passed_over = is_over && watch.unsearched > watch.unsearched_stated;
            watch.unsearched_stated = watch.unsearched;
            if woken == Woken::Told || was_passed_over || watch.is_news(&stated) {
                watch.stated = Some(stated.clone());
                if was_passed_over {
                    watch.whole = Some(stated.clone());
                    stated.looked = Looked::NotEverywhere;
                }
                return stated;
            }
        }
    }
}

impl Watch {
    /// Whether `now` says something else than what was stated last, whatever their moments.
    fn is_news(&self, now: &RowsStated) -> bool {
        self.stated.as_ref().is_none_or(|last| {
            (&last.looked, &last.groups, &last.rows) != (&now.looked, &now.groups, &now.rows)
        })
    }

    /// Why a set is to be read, once one is. It stays due until it was read, also when whoever waits for it goes away.
    async fn due(&mut self) -> Woken {
        let woken = match self.due.take() {
            Some(woken) => woken,
            None => self.woken().await,
        };
        self.due = Some(woken.clone());
        woken
    }

    /// Waits until the rows may be others, and says why.
    async fn woken(&mut self) -> Woken {
        loop {
            let attention = *self.attention.borrow();
            tokio::select! {
                // The reporter holds the senders, so none of them is ever gone.
                _ = self.tree.changed() => return Woken::Told,
                () = asked(&mut self.asked, self.asked_from) => return Woken::Asked,
                _ = self.sessions.changed(), if attention == Attention::Someone => {
                    return Woken::Told;
                }
                change = moved(self.heads.as_mut()) => return Woken::Git(change),
                _ = self.attention.changed() => match *self.attention.borrow_and_update() {
                    Attention::Someone => return Woken::Told,
                    Attention::Nobody => self.heads = None,
                },
            }
        }
    }
}

/// Waits until someone asks, or asked before `from` and that is past.
async fn asked(asked: &mut watch::Receiver<()>, from: Instant) {
    tokio::time::sleep_until(from).await;
    // The reporter holds the sender.
    let _ = asked.changed().await;
}

/// What moved in the clones that are watched, when any are.
async fn moved(heads: Option<&mut HeadWatch>) -> HeadsChange {
    match heads {
        Some(heads) => heads.changed().await,
        None => std::future::pending().await,
    }
}

/// A watch over the branches of the clones. Without one the rows are as current as what else wakes them.
fn watch_over_heads() -> Option<HeadWatch> {
    HeadWatch::new()
        .inspect_err(|error| tracing::warn!(%error, "a commit shows once something else changes"))
        .ok()
}

/// What was read of the checkouts in the projects, and of those in none.
struct OnDisk {
    /// With no link in any path.
    tree: Tree,
    /// By their directory.
    checkouts: HashMap<PathBuf, Checkout>,
    /// The repository that each clone is of, by its git directory.
    repositories: HashMap<PathBuf, Repository>,
    /// The head of each branch of each clone, by its git directory.
    heads: HashMap<PathBuf, HashMap<String, BranchHead>>,
}

impl OnDisk {
    /// Reads all of it. The clones are watched by `heads` before their branches are read, so whatever moves after that
    /// is told.
    fn read(tree: Tree, heads: Option<&mut HeadWatch>) -> Self {
        let there: Vec<&FoundWorktree> = every_checkout(&tree)
            .filter(|found| found.path.exists())
            .collect();
        let repositories: HashMap<_, _> =
            there.iter().filter_map(|found| clone_of(found)).collect();
        if let Some(heads) = heads {
            heads.follow(&repositories.keys().cloned().collect());
        }
        let checkouts = there.iter().map(|found| {
            let last = found.branch.as_ref().map(ToString::to_string);
            (found.path.clone(), Checkout::at(&found.path, last))
        });
        let checkouts = checkouts.collect();
        let heads = repositories
            .keys()
            .filter_map(|clone| Some((clone.clone(), heads_of(clone)?)))
            .collect();
        Self {
            tree,
            checkouts,
            repositories,
            heads,
        }
    }

    /// Reads the clones with these git directories again, with what their checkouts have checked out, and no other.
    fn renew(&mut self, clones: &BTreeSet<PathBuf>) {
        let is_of_them = |checkout: &Checkout| {
            checkout
                .clone
                .as_ref()
                .is_some_and(|it| clones.contains(it))
        };
        self.checkouts
            .retain(|path, checkout| !is_of_them(checkout) || path.exists());
        for (path, checkout) in &mut self.checkouts {
            if is_of_them(checkout) {
                *checkout = Checkout {
                    clone: checkout.clone.take(),
                    ..Checkout::at(path, checkout.branch.take())
                };
            }
        }
        for clone in clones {
            match heads_of(clone) {
                Some(heads) => self.heads.insert(clone.clone(), heads),
                None => self.heads.remove(clone),
            };
        }
    }

    /// What the inbox is told of all of it, with `sessions`: every project has its group, also one with nothing in it.
    fn stated(
        &self,
        as_of: chrono::DateTime<chrono::Utc>,
        sessions: &[Session],
        alive: &AliveTerminals,
    ) -> RowsStated {
        let projects = self.tree.projects.iter();
        RowsStated {
            as_of,
            looked: match self.tree.known {
                TreeKnown::NotAll => Looked::NotEverywhere,
                TreeKnown::WhatCouldBeRead => Looked::WhereItCould,
                TreeKnown::All => Looked::Everywhere,
            },
            groups: projects.map(|it| group_of(&it.name)).collect(),
            rows: self.rows(sessions, alive),
        }
    }

    /// The rows of all of it, with `sessions`.
    fn rows(&self, sessions: &[Session], alive: &AliveTerminals) -> Vec<StatedRow> {
        let sessions: Vec<LivingSession> = sessions.iter().filter_map(living).collect();
        let known = Known {
            checkouts: &self.checkouts,
            sessions: &sessions,
            heads: &self.heads,
            repositories: &self.repositories,
            alive,
        };
        with_workspaces(outside_rows(&self.tree, &known), &known, &self.tree)
    }
}

/// Whether git has a worktree in a clone of `tree` that `tree` does not know, or `tree` has one that is
/// gone. One that komrade makes or removes itself is known from the workspace that it is for.
fn misses_a_worktree(tree: &Tree) -> bool {
    let known = known_directories(tree);
    let clones: BTreeSet<PathBuf> = every_checkout(tree)
        .filter_map(|found| Some(clone_of(found)?.0))
        .collect();
    let linked = clones.iter().flat_map(|clone| {
        let git = GitoxideBackend::open(Some(clone), HashMap::new()).ok();
        let worktrees = git.and_then(|git| git.list_worktrees().ok());
        worktrees.unwrap_or_default()
    });
    let mut linked = linked.map(|worktree| worktree.path);
    linked.any(|path| path.exists() && !known.contains(&path)) || has_one_that_is_gone(tree)
}

/// Every checkout that the last search found: those of the workspaces, those in a project that are none, and those in no
/// project.
fn every_checkout(tree: &Tree) -> impl Iterator<Item = &FoundWorktree> {
    let mut pending: Vec<&Contents> = tree.projects.iter().map(|it| &it.contents).collect();
    let mut found: Vec<_> = tree.outside.iter().map(|it| &it.worktree).collect();
    while let Some(contents) = pending.pop() {
        found.extend(contents.workspaces.iter().flat_map(|it| &it.worktrees));
        found.extend(contents.discovered.iter().map(|it| &it.worktree));
        pending.extend(contents.folders.iter().map(|folder| &folder.contents));
    }
    found.into_iter()
}

/// The git directory of the clone of `found` with the repository that it is of. It is what git says now, each time:
/// another checkout may have come at its path, of another clone. One that git cannot read has none.
fn clone_of(found: &FoundWorktree) -> Option<(PathBuf, Repository)> {
    let clone = Checkout::at(&found.path, None).clone?;
    Some((clone, found.repository()?.clone()))
}

/// `tree` with no link in any path, as the sessions name their directories. A path that
/// is not there stays as it is.
fn with_real_paths(mut tree: Tree) -> Tree {
    let real = |path: &mut PathBuf| {
        if let Ok(resolved) = path.canonicalize() {
            *path = resolved;
        }
    };
    let mut pending: Vec<&mut Contents> = tree
        .projects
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
    for outside in &mut tree.outside {
        real(&mut outside.worktree.path);
        if let Some(project) = &mut outside.configured_project {
            real(&mut project.directory);
        }
    }
    tree
}

/// `session`, unless its worktree is gone.
fn living(session: &Session) -> Option<LivingSession> {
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

/// The commit that a branch of a clone is at, and when that commit was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BranchHead {
    pub(crate) commit: CommitId,
    pub(crate) at: Timestamp,
}

/// The head of each branch of the clone with the git directory `clone`, by the branch's name, read with gitoxide. None
/// when git cannot read it.
fn heads_of(clone: &Path) -> Option<HashMap<String, BranchHead>> {
    let git = GitoxideBackend::open(Some(&clone.to_path_buf()), HashMap::new()).ok()?;
    Some(branch_heads(&git))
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

/// The name of the row of the worktree at `path`.
pub(crate) fn row_id(path: &Path) -> RowId {
    RowId::new(&format!("worktree:{}", path.display()))
}

/// The terminal among `alive` that is of the directory `path`: the one that says so, or else one that says nothing and
/// was started in it. Of several, the one last used.
pub(crate) fn terminal_at<'a>(
    alive: &'a AliveTerminals,
    path: &Path,
) -> Option<(&'a TerminalName, &'a LiveTerminal)> {
    // Without links in it, so one directory is not taken for two.
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    alive
        .iter()
        .filter(|(_, terminal)| terminal.directory == path)
        .max_by_key(|(_, terminal)| (terminal.is_marked, terminal.last_active))
}

/// When something last happened in `terminal`, when its runtime says.
pub(crate) fn active_at(terminal: &LiveTerminal) -> Option<Timestamp> {
    let seconds = i64::try_from(terminal.last_active)
        .ok()
        .filter(|seconds| *seconds > 0)?;
    chrono::DateTime::from_timestamp(seconds, 0)
}

/// The commit that the branch `checkout` has checked out is at, with where git finds it: the git directory of its
/// clone, and the ref of the branch.
pub(crate) fn local_head(
    checkout: &Checkout,
    heads: &HashMap<PathBuf, HashMap<String, BranchHead>>,
) -> Option<LocalHead> {
    let name = checkout.branch.as_deref()?;
    let clone = checkout.clone.as_ref()?;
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

/// The branch that `checkout` has checked out, as something attached to its row.
pub(crate) fn branch(
    checkout: &Checkout,
    living: &[&LivingSession],
    repositories: &HashMap<PathBuf, Repository>,
) -> Option<Attachment> {
    let name = checkout.branch.as_deref()?;
    let repository = repositories.get(checkout.clone.as_ref()?)?.clone();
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
    use komrade_workspaces::{Discovered, ProjectStatus, ProjectTree, WorktreeKind};

    use super::*;

    const WIDGETS: &str = "example.com/acme/widgets";
    const SESSION: &str = "a1b2c3d4";
    const COMMIT: &str = "1111111111111111111111111111111111111111";

    #[test]
    fn the_heads_of_the_branches_of_a_clone_are_what_git_reads_with_their_commit_dates() {
        let committed_at = chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 2, 0).unwrap();
        let git = komrade_git::MockGitBackend::new("/work/widgets/.bare".into())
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

        clone_of(&made(WIDGETS));
        std::fs::remove_dir_all(&path).unwrap();
        let linked = made("example.com/acme/gadgets");
        std::fs::rename(path.join(".git"), &clones).unwrap();
        std::fs::write(path.join(".git"), format!("gitdir: {}\n", clones.display())).unwrap();

        assert_eq!(
            clone_of(&linked),
            Some((clones, "example.com/acme/gadgets".parse().unwrap()))
        );
    }

    /// Whether a terminal says itself which directory it is of.
    enum Says {
        ItIsOf(&'static str),
        Nothing,
    }

    /// A terminal that was started in `path`, and was used at `last_active`.
    fn terminal(path: &str, says: &Says, last_active: u64) -> LiveTerminal {
        let (directory, is_marked) = match says {
            Says::ItIsOf(directory) => (*directory, true),
            Says::Nothing => (path, false),
        };
        LiveTerminal {
            is_marked,
            last_active,
            ..LiveTerminal::started_in(directory)
        }
    }

    fn alive<const N: usize>(terminals: [(&str, LiveTerminal); N]) -> AliveTerminals {
        let named = |(name, terminal)| (TerminalName::new(name), terminal);
        terminals.into_iter().map(named).collect()
    }

    fn name_at<'a>(alive: &'a AliveTerminals, path: &str) -> Option<&'a str> {
        terminal_at(alive, Path::new(path)).map(|(name, _)| name.as_str())
    }

    #[test]
    fn a_terminal_is_of_the_directory_it_says_whatever_it_is_called() {
        let (komrade, herdr) = ("/git/komrade/main", "/git/herdr/main");
        let alive = alive([
            ("main", terminal(komrade, &Says::ItIsOf(komrade), 1)),
            ("main-2", terminal(herdr, &Says::ItIsOf(herdr), 2)),
        ]);

        assert_eq!(name_at(&alive, komrade), Some("main"));
        assert_eq!(name_at(&alive, herdr), Some("main-2"));
        assert_eq!(name_at(&alive, "/git/kp/main"), None);
    }

    #[test]
    fn a_terminal_that_says_nothing_is_of_where_it_was_started() {
        let path = "/git/komrade/main";
        let alive = alive([
            ("newer", terminal(path, &Says::Nothing, 2)),
            ("old", terminal(path, &Says::Nothing, 1)),
        ]);

        assert_eq!(name_at(&alive, path), Some("newer"));
    }

    #[test]
    fn a_terminal_that_says_where_it_is_of_goes_before_one_started_there() {
        let path = "/git/komrade/main";
        let alive = alive([
            ("by-hand", terminal(path, &Says::Nothing, 9)),
            ("komrade", terminal("/elsewhere", &Says::ItIsOf(path), 1)),
        ]);

        assert_eq!(name_at(&alive, path), Some("komrade"));
    }

    #[test]
    fn a_terminal_started_in_a_directory_for_another_is_not_that_directory_s() {
        let (komrade, herdr) = ("/git/komrade/main", "/git/herdr/main");
        let alive = alive([("moved", terminal(komrade, &Says::ItIsOf(herdr), 1))]);

        assert_eq!(name_at(&alive, komrade), None);
        assert_eq!(name_at(&alive, herdr), Some("moved"));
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

        let named = living(&started().terminal("gmq/one").build()).unwrap();
        let unnamed = living(&started().build()).unwrap();

        assert_eq!(named.name, "gmq/one");
        assert_eq!(
            unnamed.name, "one",
            "a session without a tmux name of its own is named by its worktree"
        );
    }

    /// A reporter on a machine with no session, which knows of no worktree.
    fn reporter() -> CheckoutReporter {
        reporter_of(Arc::new(|| Ok((Vec::new(), AliveTerminals::new()))))
    }

    fn reporter_of(no_sessions: ReadSessions) -> CheckoutReporter {
        CheckoutReporter::new(no_sessions)
    }

    /// The next set, which comes long before the limit.
    async fn soon(reporter: &CheckoutReporter) -> RowsStated {
        let next = tokio::time::timeout(Duration::from_secs(20), reporter.next());
        next.await.expect("the rows are stated in time")
    }

    fn git(directory: &Path, args: &[&str]) {
        komrade_git::command::run_git_at(directory, args).expect("git runs");
    }

    /// A clone of `widgets` at `path` on the branch `main`, with one commit. It says who I am itself, as a machine need
    /// not know it.
    fn clone_at(path: &Path) {
        std::fs::create_dir_all(path).unwrap();
        git(path, &["init", "--quiet", "--initial-branch", "main"]);
        git(path, &["config", "user.name", "Me"]);
        git(path, &["config", "user.email", "me@example.com"]);
        let origin = "https://example.com/acme/widgets";
        git(path, &["config", "remote.origin.url", origin]);
        commit(path);
    }

    fn commit(directory: &Path) {
        git(
            directory,
            &["commit", "--quiet", "--allow-empty", "-m", "one"],
        );
    }

    fn head_of(directory: &Path) -> String {
        let args = ["rev-parse", "HEAD"];
        let head = komrade_git::command::run_git_at(directory, &args).expect("git runs");
        head.trim().to_owned()
    }

    /// The tree of a machine without a project and without a worktree, once that is known.
    fn nothing_there() -> Tree {
        Tree {
            known: TreeKnown::All,
            ..Tree::default()
        }
    }

    /// The project `acme`, which has found a worktree on `main` at each of `paths`.
    fn found_at(paths: &[&Path]) -> Tree {
        let project: komrade_kernel::ProjectName = "acme".parse().unwrap();
        let discovered = paths.iter().map(|path| Discovered {
            worktree: FoundWorktree {
                path: path.to_path_buf(),
                origin: Some(komrade_kernel::RemoteUrl::ssh(&WIDGETS.parse().unwrap())),
                branch: Some("main".parse().unwrap()),
                kind: WorktreeKind::Clone,
            },
            project: project.clone(),
            proposed: None,
        });
        Tree {
            projects: vec![ProjectTree {
                name: project.clone(),
                status: ProjectStatus::Ready,
                contents: Contents {
                    discovered: discovered.collect(),
                    ..Contents::default()
                },
            }],
            ..nothing_there()
        }
    }

    fn heads_in(stated: &RowsStated) -> Vec<(String, String)> {
        let heads = stated.rows.iter().filter_map(|row| row.head.as_ref());
        heads
            .map(|head| (head.source.head_ref.clone(), head.commit.to_string()))
            .collect()
    }

    fn on(branch: &str, directory: &Path) -> Vec<(String, String)> {
        vec![(format!("refs/heads/{branch}"), head_of(directory))]
    }

    #[tokio::test]
    async fn a_commit_and_another_branch_wake_the_rows_while_someone_looks_and_not_while_nobody_does()
     {
        let dir = tempfile::tempdir().unwrap();
        let clone = dir.path().canonicalize().unwrap().join("main");
        clone_at(&clone);
        let reporter = reporter();
        reporter.workspaces().state(found_at(&[&clone]));

        assert_eq!(heads_in(&soon(&reporter).await), on("main", &clone));
        commit(&clone);
        let at_rest = tokio::time::timeout(Duration::from_secs(1), reporter.next()).await;
        assert!(at_rest.is_err(), "nobody looks");

        reporter.work().await;
        assert_eq!(
            heads_in(&soon(&reporter).await),
            on("main", &clone),
            "what moved meanwhile"
        );
        commit(&clone);
        until(&reporter, &on("main", &clone)).await;
        git(&clone, &["switch", "--quiet", "--create", "login"]);
        commit(&clone);
        until(&reporter, &on("login", &clone)).await;
    }

    #[tokio::test]
    async fn once_nobody_looks_any_more_a_commit_wakes_nothing_until_someone_does() {
        let dir = tempfile::tempdir().unwrap();
        let clone = dir.path().canonicalize().unwrap().join("main");
        clone_at(&clone);
        let reporter = reporter();
        reporter.workspaces().state(found_at(&[&clone]));
        reporter.work().await;
        soon(&reporter).await;
        commit(&clone);
        until(&reporter, &on("main", &clone)).await;

        reporter.rest().await;
        commit(&clone);
        // Longer than a change takes to settle and to be told.
        let at_rest = tokio::time::timeout(Duration::from_secs(3), reporter.next()).await;
        assert!(at_rest.is_err(), "nobody looks");
        assert!(
            reporter.watch.lock().await.heads.is_none(),
            "nothing is watched"
        );

        reporter.work().await;
        until(&reporter, &on("main", &clone)).await;
    }

    /// Writes `text` to the one file of `directory`, and commits it.
    fn commit_text(directory: &Path, text: &str) {
        std::fs::write(directory.join("notes"), text).unwrap();
        git(directory, &["add", "notes"]);
        git(directory, &["commit", "--quiet", "-m", text]);
    }

    #[test]
    fn a_rebase_that_stops_is_still_on_its_branch() {
        let dir = tempfile::tempdir().unwrap();
        let clone = dir.path().canonicalize().unwrap().join("main");
        clone_at(&clone);
        let worktree = dir.path().canonicalize().unwrap().join("login");
        let path = worktree.to_str().unwrap();
        git(
            &clone,
            &["worktree", "add", "--quiet", "-b", "fix/login", path],
        );
        commit_text(&clone, "theirs");
        commit_text(&worktree, "mine");
        let branch = |path: &Path| Checkout::at(path, None).branch;
        let stops = |args: &[&str]| {
            let stopped = komrade_git::command::run_git_at(&worktree, args);
            assert!(stopped.is_err(), "both wrote the same file");
        };

        for way in ["--merge", "--apply"] {
            stops(&["rebase", way, "main"]);
            assert_eq!(branch(&worktree).as_deref(), Some("fix/login"), "{way}");
            assert_eq!(branch(&clone).as_deref(), Some("main"), "{way}");
            git(&worktree, &["rebase", "--abort"]);
        }

        // One that began on no branch is on none.
        git(&worktree, &["switch", "--quiet", "--detach"]);
        assert_eq!(branch(&worktree), None);
        stops(&["rebase", "main"]);
        assert_eq!(branch(&worktree), None);
    }

    /// Takes sets until one has these heads. The system may tell of what was written just before the watch began.
    async fn until(reporter: &CheckoutReporter, heads: &[(String, String)]) {
        while heads_in(&soon(reporter).await) != heads {}
    }

    #[tokio::test]
    async fn a_project_is_told_as_soon_as_it_is_there_with_nothing_in_it() {
        let reporter = reporter();
        reporter.workspaces().state(nothing_there());
        reporter.work().await;
        assert_eq!(soon(&reporter).await.groups, []);

        reporter.workspaces().state(found_at(&[]));

        let stated = soon(&reporter).await;
        assert_eq!(stated.groups, [group_of(&"acme".parse().unwrap())]);
        assert_eq!(stated.rows, []);
    }

    #[tokio::test]
    async fn the_rows_say_that_not_everything_was_looked_at_until_the_projects_were_searched() {
        let reporter = reporter();
        let searched = |search| Tree {
            search,
            known: match search {
                TreeSearch::First => TreeKnown::NotAll,
                TreeSearch::Again | TreeSearch::Done => TreeKnown::All,
            },
            ..found_at(&[])
        };

        let mut looked = vec![soon(&reporter).await.looked];
        for search in [TreeSearch::First, TreeSearch::Done, TreeSearch::Again] {
            reporter.workspaces().state(searched(search));
            looked.push(soon(&reporter).await.looked);
        }

        assert_eq!(
            looked,
            [
                // Before it was told of any project.
                Looked::NotEverywhere,
                Looked::NotEverywhere,
                Looked::Everywhere,
                Looked::Everywhere,
            ]
        );
    }

    #[tokio::test]
    async fn a_first_search_that_failed_did_not_look_everywhere() {
        let reporter = reporter();
        let over = |known| Tree {
            search: TreeSearch::Done,
            known,
            ..found_at(&[])
        };

        reporter
            .workspaces()
            .state(over(TreeKnown::WhatCouldBeRead));
        let failed = soon(&reporter).await;
        reporter.workspaces().state(over(TreeKnown::All));
        let succeeded = soon(&reporter).await;

        assert_eq!(failed.looked, Looked::WhereItCould);
        assert_eq!(succeeded.looked, Looked::Everywhere);
    }

    #[tokio::test]
    async fn a_search_that_is_over_before_anybody_read_that_it_began_is_said_to_have_been_one() {
        let reporter = reporter();
        reporter.workspaces().state(nothing_there());
        soon(&reporter).await;

        let acme = [group_of(&"acme".parse().unwrap())];
        for (known, looked) in [
            (TreeKnown::All, Looked::Everywhere),
            (TreeKnown::WhatCouldBeRead, Looked::WhereItCould),
        ] {
            // I declare a project, and its search is quick.
            reporter.workspaces().state(Tree {
                search: TreeSearch::First,
                ..Tree::default()
            });
            reporter.workspaces().state(Tree {
                known,
                ..found_at(&[])
            });
            let (during, after) = (soon(&reporter).await, soon(&reporter).await);

            assert_eq!(
                (&during.groups[..], during.looked),
                (&acme[..], Looked::NotEverywhere)
            );
            assert_eq!((&after.groups[..], after.looked), (&acme[..], looked));
        }
        let nothing_else = tokio::time::timeout(Duration::from_millis(200), reporter.next());
        assert!(nothing_else.await.is_err(), "it is said once");
    }

    #[tokio::test]
    async fn a_refresh_that_finds_the_same_rows_says_that_the_search_is_over() {
        let reporter = reporter();
        let before = soon(&reporter).await;

        reporter.workspaces().state(nothing_there());
        // The refresh comes first, and takes in the tree that was told.
        reporter.watch.lock().await.due = Some(Woken::Asked);
        let refreshed = soon(&reporter).await;

        assert_eq!(before.rows, refreshed.rows);
        assert_eq!(
            (before.looked, refreshed.looked),
            (Looked::NotEverywhere, Looked::Everywhere)
        );
    }

    #[test]
    fn a_clone_that_changed_is_read_again_and_no_other() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (one, two) = (root.join("one"), root.join("two"));
        clone_at(&one);
        clone_at(&two);
        let mut on_disk = OnDisk::read(found_at(&[&one, &two]), None);
        let before = on("main", &two);
        git(&one, &["switch", "--quiet", "--create", "login"]);
        commit(&one);
        commit(&two);

        on_disk.renew(&[one.join(".git")].into());

        let stated = on_disk.stated(chrono::Utc::now(), &[], &AliveTerminals::new());
        assert_eq!(
            heads_in(&stated),
            [on("login", &one), before].concat(),
            "the commit in the other one is read once it is told"
        );
    }

    /// How a read of the sessions goes wrong.
    #[derive(Debug, Clone, Copy)]
    enum Failure {
        Refused,
        Panicked,
    }

    /// The sessions of a machine that has none. Each failure that is put in the queue is one read that fails.
    fn failing(failures: &Arc<std::sync::Mutex<Vec<Failure>>>) -> ReadSessions {
        let failures = Arc::clone(failures);
        Arc::new(move || {
            let failure = failures.lock().unwrap().pop();
            match failure {
                None => Ok((Vec::new(), AliveTerminals::new())),
                Some(Failure::Refused) => Err("the records are locked".into()),
                Some(Failure::Panicked) => panic!("a read that panics"),
            }
        })
    }

    #[tokio::test]
    async fn a_read_that_fails_is_tried_again_and_loses_no_commit_and_no_search() {
        let dir = tempfile::tempdir().unwrap();
        let clone = dir.path().canonicalize().unwrap().join("main");
        clone_at(&clone);
        let failures = Arc::default();
        let reporter = reporter_of(failing(&failures));
        let fail = |all: &[Failure]| failures.lock().unwrap().extend(all);
        let rows = reporter.workspaces();
        let searches = rows.searches();
        rows.state(found_at(&[&clone]));

        fail(&[Failure::Refused, Failure::Panicked]);
        reporter.work().await;
        assert_eq!(heads_in(&soon(&reporter).await), on("main", &clone));

        for failure in [Failure::Refused, Failure::Panicked] {
            fail(&[failure]);
            commit(&clone);
            until(&reporter, &on("main", &clone)).await;
            commit(&clone);
            until(&reporter, &on("main", &clone)).await;
        }

        fail(&[Failure::Refused, Failure::Panicked]);
        reporter.read_again().await;
        commit(&clone);
        until(&reporter, &on("main", &clone)).await;
        let searched = async {
            while !searches.has_changed().unwrap() {
                let _ = tokio::time::timeout(Duration::from_secs(1), reporter.next()).await;
            }
        };
        let searched = tokio::time::timeout(Duration::from_secs(20), searched).await;
        searched.expect("the search that was asked for is told");
    }

    #[tokio::test]
    async fn a_worktree_that_the_tree_misses_is_to_be_searched_for() {
        let dir = tempfile::tempdir().unwrap();
        let clone = dir.path().canonicalize().unwrap().join("main");
        clone_at(&clone);
        let reporter = reporter();
        let rows = reporter.workspaces();
        let mut searches = rows.searches();
        rows.state(found_at(&[&clone]));
        reporter.work().await;
        soon(&reporter).await;

        git(
            &clone,
            &["worktree", "add", "--quiet", "-b", "login", "../login"],
        );

        let told = async {
            tokio::select! {
                told = searches.changed() => told.unwrap(),
                () = async { loop { reporter.next().await; } } => {}
            }
        };
        let told = tokio::time::timeout(Duration::from_secs(20), told);
        told.await.expect("it is told in time");
    }

    #[test]
    fn a_tree_misses_what_git_has_and_it_has_not_and_what_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (clone, login) = (root.join("main"), root.join("login"));
        clone_at(&clone);
        assert!(!misses_a_worktree(&found_at(&[&clone])));

        let args = ["worktree", "add", "--quiet", "-b", "login", "../login"];
        git(&clone, &args);

        assert!(misses_a_worktree(&found_at(&[&clone])));
        assert!(!misses_a_worktree(&found_at(&[&clone, &login])));
        std::fs::remove_dir_all(&login).unwrap();
        assert!(misses_a_worktree(&found_at(&[&clone, &login])));
    }

    #[tokio::test(start_paused = true)]
    async fn whoever_asks_has_all_heads_read_again_also_at_rest_and_the_same_rows_are_not_stated() {
        let dir = tempfile::tempdir().unwrap();
        let clone = dir.path().canonicalize().unwrap().join("main");
        clone_at(&clone);
        let reporter = reporter();
        let rows = reporter.workspaces();
        let searches = rows.searches();
        rows.state(found_at(&[&clone]));
        soon(&reporter).await;

        reporter.read_again().await;
        let same = tokio::time::timeout(Duration::from_secs(1), reporter.next()).await;
        assert!(same.is_err(), "nothing is another one");
        assert!(searches.has_changed().unwrap(), "the projects too");

        commit(&clone);
        reporter.read_again().await;
        let at_once = tokio::time::timeout(Duration::from_secs(5), reporter.next()).await;
        assert!(at_once.is_err(), "it was read a moment before");
        assert_eq!(heads_in(&soon(&reporter).await), on("main", &clone));
    }

    #[tokio::test]
    async fn a_session_that_changed_wakes_the_rows_while_someone_looks() {
        let reporter = reporter();
        soon(&reporter).await;
        reporter.work().await;
        soon(&reporter).await;

        reporter.workspaces().sessions_changed();

        soon(&reporter).await;
    }
}
