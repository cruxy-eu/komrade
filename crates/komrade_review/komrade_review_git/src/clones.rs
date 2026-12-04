//! The clones on disk, behind the contract of review.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use exn::{OptionExt, ResultExt};
use komrade_git::{Access, BareClone, CommitInfo, FetchRef};
use komrade_kernel::Repository;
use komrade_review::{
    ChangeDiff, Clones, Commit, CommitId, CommitRange, FetchError, ForgeHost, HeadToFetch,
    ReadError,
};

use crate::layout;

/// What review's clones are set up with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitClonesConfiguration {
    /// The directory that holds the clones, one for each repository. It is made when a head is first fetched.
    pub directory: PathBuf,
    /// How a fetch gets in to each forge, by its host.
    /// A forge that is not named is reached as [`Access::User`]: as the user's own git reaches it.
    pub access: BTreeMap<ForgeHost, Access>,
}

impl GitClonesConfiguration {
    /// Clones below `directory`, which reach every forge as the user's own git does.
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
            access: BTreeMap::new(),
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

/// Review's own clones on disk: a bare clone for each repository, below one directory.
///
/// It fills the contract [`Clones`]. Every call runs on Tokio's blocking pool, so it holds up no task,
/// and one repository is fetched into by one call at a time.
/// A clone is the same clones.
#[derive(Debug, Clone)]
pub struct GitClones {
    shared: Arc<Shared>,
}

#[derive(Debug)]
struct Shared {
    configuration: GitClonesConfiguration,
    /// What a fetch into the clone of a repository holds while it runs.
    fetching: Mutex<BTreeMap<Repository, Arc<Mutex<()>>>>,
}

impl GitClones {
    pub fn new(configuration: GitClonesConfiguration) -> Self {
        Self {
            shared: Arc::new(Shared {
                configuration,
                fetching: Mutex::new(BTreeMap::new()),
            }),
        }
    }
}

impl Clones for GitClones {
    async fn fetch(&self, head: &HeadToFetch) -> exn::Result<CommitRange, FetchError> {
        let (shared, head) = (Arc::clone(&self.shared), head.clone());
        tokio::task::spawn_blocking(move || shared.fetch(&head))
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
        tokio::task::spawn_blocking(move || shared.read(&repository, &range))
            .await
            .or_raise(|| ReadError::Failed)?
    }
}

impl Shared {
    fn fetch(&self, wanted: &HeadToFetch) -> exn::Result<CommitRange, FetchError> {
        let failed = || FetchError::Failed;
        let path = layout::clone_path(&self.configuration.directory, &wanted.repository)
            .ok_or_raise(failed)?;
        let one_at_a_time = self.fetching_into(&wanted.repository);
        let _fetching = locked(&one_at_a_time);
        let access = self.configuration.access_to(&wanted.repository);
        let clone = BareClone::open(path, access).or_raise(failed)?;

        let head_ref = layout::head_ref(&wanted.head);
        let base_ref = layout::base_ref(&wanted.base);
        let held = clone.commit(&head_ref).or_raise(failed)?.is_some();
        let base = match clone.commit(&base_ref).or_raise(failed)? {
            Some(base) if held => base,
            _ => {
                let mut refs = vec![FetchRef {
                    remote: layout::branch_ref(&wanted.base),
                    local: Some(base_ref.clone()),
                }];
                if !held {
                    refs.push(FetchRef {
                        remote: wanted.source.head_ref.clone(),
                        local: None,
                    });
                }
                clone
                    .fetch(&wanted.source.address, &refs)
                    .map_err(|error| {
                        let reason = match &*error {
                            komrade_git::FetchError::Unreachable { .. } => FetchError::Unreachable,
                            komrade_git::FetchError::RefNotFound { .. } => FetchError::RefNotFound,
                            komrade_git::FetchError::NotConfigured { .. } => {
                                FetchError::NotConfigured
                            }
                            komrade_git::FetchError::Failed { .. } => FetchError::Failed,
                        };
                        error.raise(reason)
                    })?;
                if !held {
                    clone
                        .commit(wanted.head.as_str())
                        .or_raise(failed)?
                        .ok_or_raise(|| FetchError::HeadNotFound)?;
                    clone
                        .keep(wanted.head.as_str(), &head_ref)
                        .or_raise(failed)?;
                }
                clone
                    .commit(&base_ref)
                    .or_raise(failed)?
                    .ok_or_raise(failed)?
            }
        };

        let merge_base = clone
            .merge_base(wanted.head.as_str(), &base)
            .or_raise(failed)?
            .ok_or_raise(|| FetchError::NoMergeBase)?;
        Ok(CommitRange {
            base: CommitId::new(&merge_base).or_raise(failed)?,
            head: wanted.head.clone(),
        })
    }

    fn read(
        &self,
        repository: &Repository,
        range: &CommitRange,
    ) -> exn::Result<ChangeDiff, ReadError> {
        let failed = || ReadError::Failed;
        let not_fetched = || ReadError::NotFetched;
        let path = layout::clone_path(&self.configuration.directory, repository)
            .ok_or_raise(not_fetched)?;
        // Opening a clone makes one, and reading must leave no trace of a repository that was never fetched.
        if !path.is_dir() {
            exn::bail!(not_fetched());
        }
        // Reading reaches no forge, so how the clone gets in to one does not matter here.
        let clone = BareClone::open(path, Access::default()).or_raise(failed)?;
        let (base, head) = (range.base.as_str(), range.head.as_str());
        for end in [base, head] {
            clone
                .commit(end)
                .or_raise(failed)?
                .ok_or_raise(not_fetched)?;
        }
        let commits = clone
            .commits_between(base, head)
            .or_raise(failed)?
            .into_iter()
            .map(commit)
            .collect::<exn::Result<_, _>>()?;
        let patch = clone.diff(base, head).or_raise(failed)?;
        Ok(ChangeDiff { commits, patch })
    }

    /// What a fetch into the clone of `repository` holds while it runs, so two never write one clone at once.
    fn fetching_into(&self, repository: &Repository) -> Arc<Mutex<()>> {
        Arc::clone(
            locked(&self.fetching)
                .entry(repository.clone())
                .or_default(),
        )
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
