//! The clones on disk, behind the contract of review.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::Duration;

use exn::{OptionExt, ResultExt};
use komrade_git::{Access, CloneCondition, CommitInfo, FetchRef, GitBackend, GitClone, GitFile};
use komrade_kernel::Repository;
use komrade_review::{
    BaseRead, ChangeDiff, ChangeHead, Clones, Commit, CommitId, CommitRange, CommitsSince,
    FetchError, FetchedHead, FileAtHead, ForgeHost, HeadToFetch, PatchUpTo, ReadError,
};

use crate::layout::{self, Base};

/// What is done about a head that the clone holds with its base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WhenHeld {
    LeaveIt,
    FetchItsBase,
}

/// What review's clones are set up with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitClonesConfiguration {
    /// The directory that holds the clones, one for each repository. It is made when a head is first fetched.
    pub directory: PathBuf,
    /// How a fetch gets in to each forge, by its host.
    /// A forge that is not named is reached as [`Access::User`]: as the user's own git reaches it.
    pub access: BTreeMap<ForgeHost, Access>,
    /// How long one fetch may take, after which it failed and the next one into that clone begins. The first fetch of a
    /// large repository brings its whole history.
    pub fetch_limit: Duration,
}

impl GitClonesConfiguration {
    /// How long one fetch may take until someone says otherwise.
    pub const FETCH_LIMIT: Duration = Duration::from_secs(15 * 60);

    /// Clones below `directory`, which reach every forge as the user's own git does.
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
            access: BTreeMap::new(),
            fetch_limit: Self::FETCH_LIMIT,
        }
    }

    /// How a fetch gets in to the forge of `repository`.
    fn access_to(&self, repository: &Repository) -> Access {
        self.access
            .get(&ForgeHost::of(repository))
            .cloned()
            .unwrap_or_default()
    }
}

/// Review's own clones: a bare clone for each repository, below one directory, each opened by the git backend
/// `G` that it is handed.
///
/// It fills the contract [`Clones`]. It speaks to git through [`GitBackend`] and [`GitClone`] alone, so a
/// backend in memory stands in for git in a test.
/// Every call runs on Tokio's blocking pool, so it holds up no task, and one repository is fetched into by one
/// call at a time.
/// A clone is the same clones.
#[derive(Debug)]
pub struct GitClones<G> {
    shared: Arc<Shared<G>>,
}

impl<G> Clone for GitClones<G> {
    fn clone(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
        }
    }
}

#[derive(Debug)]
struct Shared<G> {
    git: G,
    configuration: GitClonesConfiguration,
    /// What a fetch into the clone of a repository holds while it runs, and what lets go of its heads.
    fetching: Mutex<BTreeMap<Repository, Arc<Mutex<()>>>>,
    /// The repositories whose clone was looked over in this run. A power cut spoils a clone, and ends the run too, so
    /// once is enough, also when that did not tell: reading some GB again at each failure costs more. It also keeps a disk that spoils whatever is written from having one clone after the other fetched.
    looked_over: Mutex<BTreeSet<Repository>>,
}

impl<G: GitBackend> GitClones<G> {
    /// Clones that `git` opens, set up as `configuration` says.
    /// The backend needs no repository of its own: the clones are no part of one.
    pub fn new(git: G, configuration: GitClonesConfiguration) -> Self {
        Self {
            shared: Arc::new(Shared {
                git,
                configuration,
                fetching: Mutex::new(BTreeMap::new()),
                looked_over: Mutex::new(BTreeSet::new()),
            }),
        }
    }
}

impl<G: GitBackend + Send + Sync + 'static> Clones for GitClones<G> {
    async fn fetch(&self, head: &HeadToFetch) -> exn::Result<FetchedHead, FetchError> {
        let (shared, head) = (Arc::clone(&self.shared), head.clone());
        tokio::task::spawn_blocking(move || shared.fetch(&head))
            .await
            .or_raise(|| FetchError::Failed)?
    }

    async fn fetch_again(&self, head: &HeadToFetch) -> exn::Result<CommitRange, FetchError> {
        let (shared, head) = (Arc::clone(&self.shared), head.clone());
        tokio::task::spawn_blocking(move || shared.fetch_again(&head))
            .await
            .or_raise(|| FetchError::Failed)?
    }

    async fn held(&self, head: &HeadToFetch) -> exn::Result<CommitRange, FetchError> {
        let (shared, head) = (Arc::clone(&self.shared), head.clone());
        tokio::task::spawn_blocking(move || shared.held(&head))
            .await
            .or_raise(|| FetchError::Failed)?
    }

    async fn read(
        &self,
        repository: &Repository,
        range: &CommitRange,
    ) -> exn::Result<ChangeDiff, ReadError> {
        let (shared, repository, range) =
            (Arc::clone(&self.shared), repository.clone(), range.clone());
        tokio::task::spawn_blocking(move || {
            shared.unless_spoiled(&repository, shared.read(&repository, &range))
        })
        .await
        .or_raise(|| ReadError::Failed)?
    }

    async fn read_patch(
        &self,
        repository: &Repository,
        range: &CommitRange,
        most_bytes: usize,
    ) -> exn::Result<PatchUpTo, ReadError> {
        let (shared, repository, range) =
            (Arc::clone(&self.shared), repository.clone(), range.clone());
        tokio::task::spawn_blocking(move || {
            let patch = shared.read_patch(&repository, &range, most_bytes);
            shared.unless_spoiled(&repository, patch)
        })
        .await
        .or_raise(|| ReadError::Failed)?
    }

    async fn count(
        &self,
        repository: &Repository,
        from: &CommitId,
        to: &CommitId,
    ) -> exn::Result<CommitsSince, ReadError> {
        let (shared, repository, from, to) = (
            Arc::clone(&self.shared),
            repository.clone(),
            from.clone(),
            to.clone(),
        );
        tokio::task::spawn_blocking(move || {
            shared.unless_spoiled(&repository, shared.count(&repository, &from, &to))
        })
        .await
        .or_raise(|| ReadError::Failed)?
    }

    async fn file(
        &self,
        repository: &Repository,
        head: &CommitId,
        path: &str,
    ) -> exn::Result<Option<FileAtHead>, ReadError> {
        let shared = Arc::clone(&self.shared);
        let (repository, head, path) = (repository.clone(), head.clone(), path.to_owned());
        tokio::task::spawn_blocking(move || {
            let file = shared.file(&repository, &head, &head, &path);
            shared.unless_spoiled(&repository, file)
        })
        .await
        .or_raise(|| ReadError::Failed)?
    }

    async fn file_at_base(
        &self,
        repository: &Repository,
        range: &CommitRange,
        path: &str,
    ) -> exn::Result<Option<FileAtHead>, ReadError> {
        let shared = Arc::clone(&self.shared);
        let (repository, range, path) = (repository.clone(), range.clone(), path.to_owned());
        let read = move || {
            let file = shared.file(&repository, &range.head, &range.base, &path);
            shared.unless_spoiled(&repository, file)
        };
        tokio::task::spawn_blocking(read)
            .await
            .or_raise(|| ReadError::Failed)?
    }

    async fn heads(&self, repository: &Repository) -> exn::Result<Vec<CommitId>, ReadError> {
        let (shared, repository) = (Arc::clone(&self.shared), repository.clone());
        tokio::task::spawn_blocking(move || shared.heads(&repository))
            .await
            .or_raise(|| ReadError::Failed)?
    }

    async fn let_go(
        &self,
        repository: &Repository,
        heads: &[CommitId],
    ) -> exn::Result<(), ReadError> {
        let (shared, repository) = (Arc::clone(&self.shared), repository.clone());
        let heads = heads.to_vec();
        tokio::task::spawn_blocking(move || shared.let_go(&repository, &heads))
            .await
            .or_raise(|| ReadError::Failed)?
    }
}

impl<G: GitBackend> Shared<G> {
    fn fetch(&self, wanted: &HeadToFetch) -> exn::Result<FetchedHead, FetchError> {
        let one_at_a_time = self.fetching_into(&wanted.repository);
        let (fetching, when_held, base) = match wanted.which {
            ChangeHead::Pushed => (None, WhenHeld::LeaveIt, BaseRead::Done),
            // Its base may have moved in the clone of the user, and asking for it costs no network.
            ChangeHead::Local => (
                locked_if_free(&one_at_a_time),
                WhenHeld::FetchItsBase,
                BaseRead::Waits,
            ),
        };
        // What is held waits for no fetch of another head. A clone that is just being made cannot be read, and is looked
        // at again once it is there.
        if fetching.is_none()
            && let Ok(range) = self.held(wanted)
        {
            return Ok(FetchedHead { range, base });
        }
        let fetching = fetching.unwrap_or_else(|| locked(&one_at_a_time));
        let range = self.fetch_now(wanted, when_held, &fetching)?;
        Ok(FetchedHead {
            range,
            base: BaseRead::Done,
        })
    }

    fn fetch_again(&self, wanted: &HeadToFetch) -> exn::Result<CommitRange, FetchError> {
        let one_at_a_time = self.fetching_into(&wanted.repository);
        let fetching = locked(&one_at_a_time);
        self.fetch_now(wanted, WhenHeld::FetchItsBase, &fetching)
    }

    /// Fetches while it holds what only one fetch into that clone does at a time: into a new clone when the one that is
    /// there turns out to be spoiled.
    fn fetch_now(
        &self,
        wanted: &HeadToFetch,
        when_held: WhenHeld,
        fetching: &MutexGuard<'_, ()>,
    ) -> exn::Result<CommitRange, FetchError> {
        let fetched = self.fetch_into_its_clone(wanted, when_held);
        match &fetched {
            Err(error)
                if **error == FetchError::Failed
                    && self.puts_aside_what_is_spoiled(&wanted.repository, fetching) =>
            {
                self.fetch_into_its_clone(wanted, when_held)
            }
            _ => fetched,
        }
    }

    /// What was `read` in the clone of `repository`. When that failed because the clone is spoiled, nothing is fetched any
    /// more from then on, and the next fetch makes a new one.
    fn unless_spoiled<T>(
        &self,
        repository: &Repository,
        read: exn::Result<T, ReadError>,
    ) -> exn::Result<T, ReadError> {
        if !matches!(&read, Err(error) if **error == ReadError::Failed) {
            return read;
        }
        let one_at_a_time = self.fetching_into(repository);
        // A read waits for no fetch. The next one that fails looks again.
        let Some(writing) = locked_if_free(&one_at_a_time) else {
            return read;
        };
        match self.puts_aside_what_is_spoiled(repository, &writing) {
            true => read.or_raise(|| ReadError::NotFetched),
            false => read,
        }
    }

    /// Whether the clone of `repository` is spoiled, as a power cut leaves it, and out of the way now. It is renamed, and
    /// nothing of it is deleted.
    ///
    /// Something failed in it before. That alone says nothing: the disk may be full or away, or a right may be missing.
    fn puts_aside_what_is_spoiled(
        &self,
        repository: &Repository,
        _writing: &MutexGuard<'_, ()>,
    ) -> bool {
        let directory = &self.configuration.directory;
        let Some(path) = layout::clone_path(directory, repository) else {
            return false;
        };
        if locked(&self.looked_over).contains(repository) {
            return false;
        }
        let condition = self.git.clone_condition(&path);
        match condition {
            // Nothing of it was read.
            CloneCondition::NotThere | CloneCondition::StillFetched => return false,
            CloneCondition::Whole
            | CloneCondition::Spoiled { .. }
            | CloneCondition::NotKnown { .. } => {
                locked(&self.looked_over).insert(repository.clone());
            }
        }
        let reason = match condition {
            CloneCondition::Spoiled { reason } => reason,
            CloneCondition::NotThere | CloneCondition::StillFetched | CloneCondition::Whole => {
                return false;
            }
            CloneCondition::NotKnown { reason } => {
                tracing::warn!(clone = %path.display(), reason, "whether a clone of review is spoiled could not be read");
                return false;
            }
        };
        match self.git.put_clone_aside(&path) {
            Ok(aside) => {
                tracing::warn!(
                    clone = %path.display(), aside = %aside.display(), reason,
                    "a clone of review is spoiled, so it is put aside and fetched anew"
                );
                true
            }
            Err(error) => {
                tracing::warn!(clone = %path.display(), reason, ?error, "a clone of review is spoiled, and could not be put aside");
                false
            }
        }
    }

    fn fetch_into_its_clone(
        &self,
        wanted: &HeadToFetch,
        when_held: WhenHeld,
    ) -> exn::Result<CommitRange, FetchError> {
        let failed = || FetchError::Failed;
        let path = layout::clone_path(&self.configuration.directory, &wanted.repository)
            .ok_or_raise(failed)?;
        let access = self.configuration.access_to(&wanted.repository);
        let clone = self.git.open_clone(&path, access).or_raise(failed)?;
        let is_there = match when_held {
            // The fetch that this one waited for may have brought it.
            WhenHeld::LeaveIt => holds(&clone, wanted)?,
            WhenHeld::FetchItsBase => false,
        };
        if !is_there {
            self.bring(&clone, wanted)?;
        }
        range(&clone, wanted)
    }

    /// Fetches the base of the head `wanted` into `clone`, and the head too when nothing keeps it there.
    fn bring(&self, clone: &G::Clone, wanted: &HeadToFetch) -> exn::Result<(), FetchError> {
        let failed = || FetchError::Failed;
        let head_ref = layout::head_ref(&wanted.head);
        let is_kept = clone.commit(&head_ref).or_raise(failed)?.is_some();
        let mut bases = layout::bases(wanted.which, &wanted.base);
        loop {
            let mut refs: Vec<FetchRef> = bases
                .iter()
                .map(|base| FetchRef {
                    remote: base.remote.clone(),
                    local: Some(base.local.clone()),
                })
                .collect();
            if !is_kept {
                refs.push(FetchRef {
                    remote: wanted.source.head_ref.clone(),
                    local: None,
                });
            }
            let limit = self.configuration.fetch_limit;
            let Err(error) = clone.fetch(&wanted.source.address, &refs, limit) else {
                break;
            };
            let missing = bases.iter().position(|base| is_missing(&error, base));
            match missing {
                // The other one is compared with alone, and not with what this one was before.
                Some(missing) if bases.len() > 1 => {
                    let gone = bases.remove(missing);
                    clone.let_go(&gone.local).or_raise(failed)?;
                }
                _ => {
                    let reason = why(&error);
                    return Err(error.raise(reason));
                }
            }
        }
        if !is_kept {
            clone
                .commit(wanted.head.as_str())
                .or_raise(failed)?
                .ok_or_raise(|| FetchError::HeadNotFound)?;
            clone
                .keep(wanted.head.as_str(), &head_ref)
                .or_raise(failed)?;
        }
        if wanted.which == ChangeHead::Pushed {
            let kept = layout::forge_base(&wanted.head, &wanted.base);
            for base in &bases {
                clone.keep(&base.local, &kept).or_raise(failed)?;
            }
        }
        Ok(())
    }

    /// The range of a head that the clone holds with its base branch. Opening a clone writes nothing.
    fn held(&self, wanted: &HeadToFetch) -> exn::Result<CommitRange, FetchError> {
        let failed = || FetchError::Failed;
        let path = layout::clone_path(&self.configuration.directory, &wanted.repository)
            .ok_or_raise(failed)?;
        let clone = self
            .git
            .open_clone(&path, Access::default())
            .or_raise(failed)?;
        if !holds(&clone, wanted)? {
            exn::bail!(FetchError::SwitchedOff);
        }
        range(&clone, wanted)
    }

    fn read(
        &self,
        repository: &Repository,
        range: &CommitRange,
    ) -> exn::Result<ChangeDiff, ReadError> {
        let failed = || ReadError::Failed;
        let (base, head) = (range.base.as_str(), range.head.as_str());
        let clone = self.holding(repository, [base, head])?;
        let commits = clone
            .commits_between(base, head)
            .or_raise(failed)?
            .into_iter()
            .map(commit)
            .collect::<exn::Result<_, _>>()?;
        let patch = clone.diff(base, head).or_raise(failed)?;
        Ok(ChangeDiff { commits, patch })
    }

    fn read_patch(
        &self,
        repository: &Repository,
        range: &CommitRange,
        most_bytes: usize,
    ) -> exn::Result<PatchUpTo, ReadError> {
        let (base, head) = (range.base.as_str(), range.head.as_str());
        let clone = self.holding(repository, [base, head])?;
        let patch = clone.diff_up_to(base, head, most_bytes);
        let patch = patch.or_raise(|| ReadError::Failed)?;
        Ok(patch.map_or(PatchUpTo::TooLarge, PatchUpTo::Whole))
    }

    /// How many commits `to` has past `from` in the clone of `repository`, none when `to` is `from` or comes before
    /// it, or that `from` is no ancestor of it.
    fn count(
        &self,
        repository: &Repository,
        from: &CommitId,
        to: &CommitId,
    ) -> exn::Result<CommitsSince, ReadError> {
        let failed = || ReadError::Failed;
        let (from, to) = (from.as_str(), to.as_str());
        let clone = self.holding(repository, [from, to])?;
        let merge_base = clone.merge_base(from, to).or_raise(failed)?;
        if merge_base.as_deref() == Some(to) {
            // The head is the mark, or a commit before it: it holds nothing past it.
            return Ok(CommitsSince::Counted(0));
        }
        if merge_base.as_deref() != Some(from) {
            return Ok(CommitsSince::NotAnAncestor);
        }
        let past = clone.commits_between(from, to).or_raise(failed)?.len();
        Ok(CommitsSince::Counted(
            u32::try_from(past).unwrap_or(u32::MAX),
        ))
    }

    /// What `commit` has at `path`: `head`, which was fetched, or the base of it.
    fn file(
        &self,
        repository: &Repository,
        head: &CommitId,
        commit: &CommitId,
        path: &str,
    ) -> exn::Result<Option<FileAtHead>, ReadError> {
        let kept = layout::head_ref(head);
        let clone = self.holding(repository, [kept.as_str()])?;
        let file = clone
            .file(commit.as_str(), path, FileAtHead::MOST_BYTES)
            .or_raise(|| ReadError::Failed)?;
        Ok(file.map(|file| match file {
            GitFile::Content(content) => FileAtHead::of(content),
            GitFile::TooLarge { bytes } => FileAtHead::TooLarge { bytes },
            GitFile::SymbolicLink(target) => FileAtHead::SymbolicLink {
                target: String::from_utf8_lossy(&target).into_owned(),
            },
            GitFile::Submodule { commit } => FileAtHead::Submodule { commit },
        }))
    }

    fn heads(&self, repository: &Repository) -> exn::Result<Vec<CommitId>, ReadError> {
        let clone = self.holding(repository, [])?;
        let refs = clone.refs_below(layout::HEADS);
        let refs = refs.or_raise(|| ReadError::Failed)?;
        Ok(refs.iter().filter_map(|it| layout::head_of(it)).collect())
    }

    fn let_go(&self, repository: &Repository, heads: &[CommitId]) -> exn::Result<(), ReadError> {
        let one_at_a_time = self.fetching_into(repository);
        let _writing = locked(&one_at_a_time);
        let clone = self.holding(repository, [])?;
        let failed = || ReadError::Failed;
        for head in heads {
            // The head goes last: without it nobody would know of the others.
            let mut refs = clone
                .refs_below(&layout::forge_bases(head))
                .or_raise(failed)?;
            refs.push(layout::head_ref(head));
            for reference in refs {
                clone.let_go(&reference).or_raise(failed)?;
            }
        }
        Ok(())
    }

    /// The clone of `repository`, once it is known to hold each of `commits`.
    ///
    /// Reading reaches no forge, so how the clone gets in to one does not matter here.
    /// Opening a clone writes nothing, so reading leaves no trace of a repository that was never fetched.
    fn holding<const N: usize>(
        &self,
        repository: &Repository,
        commits: [&str; N],
    ) -> exn::Result<G::Clone, ReadError> {
        let failed = || ReadError::Failed;
        let not_fetched = || ReadError::NotFetched;
        let path = layout::clone_path(&self.configuration.directory, repository)
            .ok_or_raise(not_fetched)?;
        let clone = self
            .git
            .open_clone(&path, Access::default())
            .or_raise(failed)?;
        for commit in commits {
            clone
                .commit(commit)
                .or_raise(failed)?
                .ok_or_raise(not_fetched)?;
        }
        Ok(clone)
    }

    /// What whoever writes into the clone of `repository` holds meanwhile, so two never write one clone at once.
    fn fetching_into(&self, repository: &Repository) -> Arc<Mutex<()>> {
        Arc::clone(
            locked(&self.fetching)
                .entry(repository.clone())
                .or_default(),
        )
    }
}

/// Whether `clone` holds the head `wanted` with a base to compare it with. A pushed head has one once it was fetched from
/// its forge together with that branch: until then the clone may have it from the clone of the user alone.
fn holds(clone: &impl GitClone, wanted: &HeadToFetch) -> exn::Result<bool, FetchError> {
    let mut needed = vec![layout::head_ref(&wanted.head)];
    match wanted.which {
        ChangeHead::Pushed => {
            needed.push(layout::forge_base(&wanted.head, &wanted.base));
        }
        ChangeHead::Local => {}
    }
    for reference in needed {
        let held = clone.commit(&reference);
        if held.or_raise(|| FetchError::Failed)?.is_none() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The head `wanted` with the commit where its history left its base, all of which `clone` holds. Of two bases it is the
/// nearest one: the commit that has the other in its history.
fn range(clone: &impl GitClone, wanted: &HeadToFetch) -> exn::Result<CommitRange, FetchError> {
    let failed = || FetchError::Failed;
    let mut nearest: Option<String> = None;
    for base in layout::compared_with(wanted.which, &wanted.head, &wanted.base) {
        let Some(base) = clone.commit(&base).or_raise(failed)? else {
            continue;
        };
        let left = clone.merge_base(wanted.head.as_str(), &base);
        let Some(left) = left.or_raise(failed)? else {
            continue;
        };
        nearest = Some(match nearest {
            None => left,
            Some(before) => {
                let common = clone.merge_base(&before, &left).or_raise(failed)?;
                if common.as_ref() == Some(&before) {
                    left
                } else {
                    before
                }
            }
        });
    }
    let base = nearest.ok_or_raise(|| FetchError::NoMergeBase)?;
    Ok(CommitRange {
        base: CommitId::new(&base).or_raise(failed)?,
        head: wanted.head.clone(),
    })
}

/// Whether `error` says that the repository that was fetched from has no `base`.
fn is_missing(error: &komrade_git::FetchError, base: &Base) -> bool {
    matches!(error, komrade_git::FetchError::RefNotFound { reference, .. } if *reference == base.remote)
}

/// Why a fetch brought nothing, in review's words.
fn why(error: &komrade_git::FetchError) -> FetchError {
    match error {
        komrade_git::FetchError::Unreachable { .. }
        | komrade_git::FetchError::TookTooLong { .. } => FetchError::Unreachable,
        komrade_git::FetchError::NoLogin { .. } => FetchError::NoLogin,
        komrade_git::FetchError::RefNotFound { .. } => FetchError::RefNotFound,
        komrade_git::FetchError::NotConfigured { .. } => FetchError::NotConfigured,
        komrade_git::FetchError::Failed { .. } => FetchError::Failed,
    }
}

/// A commit as git told of it, in review's words.
fn commit(info: CommitInfo) -> exn::Result<Commit, ReadError> {
    let failed = || ReadError::Failed;
    Ok(Commit {
        id: CommitId::new(&info.id).or_raise(failed)?,
        title: info.title,
        author: info.author,
        authored_at: chrono::DateTime::from_timestamp(info.authored_at, 0).ok_or_raise(failed)?,
    })
}

/// What a mutex holds. A call that panicked while it held it left nothing half done that the next one reads.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The same, or `None` while somebody else holds it.
fn locked_if_free<T>(mutex: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    match mutex.try_lock() {
        Ok(held) => Some(held),
        Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

#[cfg(test)]
mod tests {
    use komrade_git::{MockGitBackend, OwnAccess};
    use komrade_review::{BranchName, ChangeHead, FetchSource};

    use super::*;

    const ADDRESS: &str = "https://example.com/acme/widgets.git";
    const MAIN: &str = "1111111111111111111111111111111111111111";
    const HEAD: &str = "2222222222222222222222222222222222222222";
    const FORK: &str = "3333333333333333333333333333333333333333";
    const PUSHED: &str = "4444444444444444444444444444444444444444";

    fn repository() -> Repository {
        "example.com/acme/widgets".parse().expect("a repository")
    }

    fn commit_id(commit: &str) -> CommitId {
        CommitId::new(commit).expect("a commit")
    }

    /// Git in memory: a forge with `main` and the head of pull request 7, whose history left `main` at `FORK`.
    fn git() -> MockGitBackend {
        MockGitBackend::default()
            .with_remote(
                ADDRESS,
                &[("refs/heads/main", MAIN), ("refs/pull/7/head", HEAD)],
            )
            .with_merge_base(HEAD, MAIN, FORK)
    }

    fn clones(git: MockGitBackend) -> GitClones<MockGitBackend> {
        GitClones::new(git, GitClonesConfiguration::new("/clones"))
    }

    /// The head `commit` of pull request `number`, which merges into `main`, at `address`.
    fn wanted(address: &str, number: u64, commit: &str) -> HeadToFetch {
        HeadToFetch {
            repository: repository(),
            source: FetchSource {
                address: address.to_owned(),
                head_ref: format!("refs/pull/{number}/head"),
            },
            which: ChangeHead::Pushed,
            head: commit_id(commit),
            base: BranchName::new("main").expect("a branch"),
        }
    }

    #[tokio::test]
    async fn a_head_that_the_clone_holds_is_not_fetched_again() {
        let clones = clones(git());
        let head = wanted(ADDRESS, 7, HEAD);

        let first = clones.fetch(&head).await.expect("fetched");
        let again = clones.fetch(&head).await.expect("held");

        let there = FetchedHead {
            range: CommitRange {
                base: commit_id(FORK),
                head: commit_id(HEAD),
            },
            base: BaseRead::Done,
        };
        assert_eq!((&first, &again), (&there, &there));
        let fetches = clones.shared.git.fetches();
        assert_eq!(fetches.len(), 1, "{fetches:?}");
        assert_eq!(
            fetches[0].path,
            PathBuf::from("/clones/example.com/acme/widgets.git")
        );
        assert_eq!(fetches[0].address, ADDRESS);
        assert_eq!(
            fetches[0].refs,
            [
                FetchRef {
                    remote: "refs/heads/main".to_owned(),
                    local: Some("refs/komrade/bases/main".to_owned()),
                },
                FetchRef {
                    remote: "refs/pull/7/head".to_owned(),
                    local: None,
                },
            ]
        );
    }

    #[tokio::test]
    async fn a_fetch_that_fails_says_why_in_review_s_words() {
        let clones = clones(git().with_remote(
            "https://example.com/acme/gadgets.git",
            &[("refs/heads/main", MAIN), ("refs/pull/7/head", PUSHED)],
        ));

        let nowhere = wanted("https://example.com/acme/nothing.git", 7, HEAD);
        let no_ref = wanted(ADDRESS, 9, HEAD);
        let pushed_over = wanted(ADDRESS, 7, PUSHED);
        let no_shared_history = wanted("https://example.com/acme/gadgets.git", 7, PUSHED);

        for (head, reason) in [
            (nowhere, FetchError::Unreachable),
            (no_ref, FetchError::RefNotFound),
            (pushed_over, FetchError::HeadNotFound),
            (no_shared_history, FetchError::NoMergeBase),
        ] {
            let failed = clones.fetch(&head).await.expect_err("not fetched");
            assert_eq!(*failed, reason, "{head:?}");
        }
    }

    #[test]
    fn a_login_that_git_does_not_have_is_no_forge_that_cannot_be_reached() {
        let address = ADDRESS.to_owned();
        let wants_one = komrade_git::FetchError::NoLogin { address };
        assert_eq!(why(&wants_one), FetchError::NoLogin);
    }

    #[tokio::test]
    async fn a_forge_that_komrade_has_no_access_of_its_own_to_is_not_fetched_from() {
        let own = BTreeMap::from([(
            ForgeHost::of(&repository()),
            Access::Own(OwnAccess::NotConfigured),
        )]);
        let clones = GitClones::new(
            git(),
            GitClonesConfiguration {
                access: own,
                ..GitClonesConfiguration::new("/clones")
            },
        );

        let failed = clones
            .fetch(&wanted(ADDRESS, 7, HEAD))
            .await
            .expect_err("no access");

        assert_eq!(*failed, FetchError::NotConfigured);
        assert_eq!(clones.shared.git.fetches(), []);
    }

    #[tokio::test]
    async fn what_was_fetched_is_read_and_what_was_not_is_not() {
        let written = CommitInfo {
            id: HEAD.to_owned(),
            title: "feat: a timeout".to_owned(),
            author: "Ada".to_owned(),
            authored_at: 1_795_857_242,
        };
        let patch = "diff --git a/one.txt b/one.txt\n";
        let clones = clones(git().with_diff(FORK, HEAD, vec![written], patch));
        let range = CommitRange {
            base: commit_id(FORK),
            head: commit_id(HEAD),
        };

        let before = clones
            .read(&repository(), &range)
            .await
            .expect_err("nothing was fetched");
        clones
            .fetch(&wanted(ADDRESS, 7, HEAD))
            .await
            .expect("fetched");
        let diff = clones.read(&repository(), &range).await.expect("read");

        assert_eq!(*before, ReadError::NotFetched);
        assert_eq!(diff.patch, patch);
        let titles: Vec<_> = diff.commits.iter().map(|commit| &commit.title).collect();
        assert_eq!(titles, ["feat: a timeout"]);
        assert_eq!(diff.commits[0].id, commit_id(HEAD));
    }

    #[tokio::test]
    async fn a_file_is_read_whole_at_a_head_that_was_fetched_and_at_no_other_commit() {
        let text = GitFile::Content(b"one\ntwo\n".to_vec());
        let clones = clones(
            git()
                .with_file(HEAD, "one.txt", text.clone())
                .with_file(MAIN, "one.txt", text),
        );
        let file = async |commit: &str, path: &str| {
            let read = clones.file(&repository(), &commit_id(commit), path).await;
            read.map_err(|error| (*error).clone())
        };

        let before = file(HEAD, "one.txt").await;
        clones
            .fetch(&wanted(ADDRESS, 7, HEAD))
            .await
            .expect("fetched");

        assert_eq!(before, Err(ReadError::NotFetched));
        let text = FileAtHead::Text("one\ntwo\n".to_owned());
        assert_eq!(file(HEAD, "one.txt").await, Ok(Some(text)));
        assert_eq!(file(HEAD, "gone.txt").await, Ok(None));
        // The clone holds the commit of the base branch, which is the head of no change.
        assert_eq!(file(MAIN, "one.txt").await, Err(ReadError::NotFetched));
    }

    #[tokio::test]
    async fn a_head_that_was_let_go_is_not_kept_and_is_fetched_again() {
        let clones = clones(git());
        assert_eq!(*clones.heads(&repository()).await.expect("none"), []);
        let head = wanted(ADDRESS, 7, HEAD);
        clones.fetch(&head).await.expect("fetched");
        assert_eq!(
            clones.heads(&repository()).await.expect("read"),
            std::slice::from_ref(&head.head)
        );

        let never_fetched = commit_id(PUSHED);
        let let_go = [head.head.clone(), never_fetched];
        clones.let_go(&repository(), &let_go).await.expect("let go");

        assert_eq!(*clones.heads(&repository()).await.expect("read"), []);
        clones.held(&head).await.expect_err("it is not kept");
        clones.fetch(&head).await.expect("fetched again");
        assert_eq!(clones.shared.git.fetches().len(), 2);
    }

    #[tokio::test]
    async fn a_file_is_read_at_the_base_of_a_head_that_was_fetched() {
        let text = GitFile::Content(b"old\n".to_vec());
        let clones = clones(git().with_file(MAIN, "one.txt", text));
        let range = CommitRange {
            base: commit_id(MAIN),
            head: commit_id(HEAD),
        };
        let file = async |path: &str| {
            let read = clones.file_at_base(&repository(), &range, path).await;
            read.map_err(|error| (*error).clone())
        };
        assert_eq!(file("one.txt").await, Err(ReadError::NotFetched));

        let fetched = clones.fetch(&wanted(ADDRESS, 7, HEAD)).await;
        fetched.expect("fetched");
        let text = FileAtHead::Text("old\n".to_owned());
        assert_eq!(file("one.txt").await, Ok(Some(text)));
        assert_eq!(file("gone.txt").await, Ok(None));
    }

    #[tokio::test]
    async fn a_file_that_is_too_large_or_no_file_of_the_repository_says_what_it_is() {
        let most = usize::try_from(FileAtHead::MOST_BYTES).expect("a size");
        let of_size = |bytes: usize| GitFile::Content(vec![b'a'; bytes]);
        let link = GitFile::SymbolicLink(b"../caf\xe9".to_vec());
        let submodule = GitFile::Submodule {
            commit: PUSHED.to_owned(),
        };
        let clones = clones(
            git()
                .with_file(HEAD, "most.txt", of_size(most))
                .with_file(HEAD, "more.txt", of_size(most + 1))
                .with_file(HEAD, "link", link)
                .with_file(HEAD, "vendor", submodule),
        );
        clones
            .fetch(&wanted(ADDRESS, 7, HEAD))
            .await
            .expect("fetched");

        for (path, file) in [
            ("most.txt", FileAtHead::Text("a".repeat(most))),
            (
                "more.txt",
                FileAtHead::TooLarge {
                    bytes: FileAtHead::MOST_BYTES + 1,
                },
            ),
            (
                "link",
                FileAtHead::SymbolicLink {
                    target: "../caf\u{fffd}".to_owned(),
                },
            ),
            (
                "vendor",
                FileAtHead::Submodule {
                    commit: PUSHED.to_owned(),
                },
            ),
        ] {
            let read = clones.file(&repository(), &commit_id(HEAD), path).await;
            assert_eq!(read.expect("read"), Some(file), "{path}");
        }
    }
}
