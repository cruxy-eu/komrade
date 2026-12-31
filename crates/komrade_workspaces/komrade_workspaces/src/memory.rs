//! The contracts of workspaces in memory: for tests, and for `komrade-dev`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};

use komrade_kernel::{BranchName, ProjectName, RemoteUrl, WorkspaceAddress};

use crate::contracts::{
    BranchOfMade, BranchStart, BuildDirectoriesError, BuildDirectory, Checkouts, Cleaned,
    FetchBranchError, FindOutsideError, ForgottenClone, HeadAt, KeptWorkspaces, LayoutStore,
    LayoutStoreError, LeftBehind, MadeWorktree, MakeCloneError, MakeWorktreeError, OutsideProjects,
    ReadTakenError, ReadWorktreeError, RemoveWorktreeError, Standing, TakeBackError, Taken,
    UnreadableWorkspace, WorkAt, WorkToLose, WorkspaceStore, WorkspaceStoreError, WorkspaceStores,
    WorktreeToMake,
};
use crate::discovered::{FoundCheckouts, FoundWorktree, OutsideWorktree, WorktreeKind};
use crate::files::{TrackedFiles, TrackedFilesError, WorktreeIndex};
use crate::panes::PaneLayout;
use crate::workspace::Workspace;
use crate::workspaces::{CloneToRemove, WorktreeToRemove};

/// A [`WorkspaceStore`] that keeps workspaces in memory, for as long as it lives, and the [`LayoutStore`] next to it.
#[derive(Debug, Default)]
pub struct MemoryWorkspaceStore {
    /// Each workspace by its address, and none where one was removed.
    kept: Mutex<BTreeMap<WorkspaceAddress, Option<Workspace>>>,
    /// Those whose records cannot be read.
    unreadable: Mutex<Vec<UnreadableWorkspace>>,
    forgotten: Mutex<BTreeMap<WorkspaceAddress, ForgottenClone>>,
    layouts: Mutex<BTreeMap<WorkspaceAddress, PaneLayout>>,
    /// Why no layout can be read or written, when none can.
    layouts_unavailable: Mutex<Option<String>>,
}

impl MemoryWorkspaceStore {
    /// A store that has kept nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// A store that has kept `workspaces`.
    pub fn holding(workspaces: impl IntoIterator<Item = Workspace>) -> Self {
        let kept = workspaces
            .into_iter()
            .map(|workspace| (workspace.parts().address.clone(), Some(workspace)));
        Self {
            kept: Mutex::new(kept.collect()),
            ..Self::default()
        }
    }

    /// The record of a workspace broke, as `unreadable` says.
    pub fn break_one(&self, unreadable: UnreadableWorkspace) {
        self.unreadable().push(unreadable);
    }

    /// No layout can be read or written any more, because of `reason`.
    pub fn break_layouts(&self, reason: &str) {
        *self.layouts_unavailable() = Some(reason.to_owned());
    }

    /// The layouts can be read and written again.
    pub fn mend_layouts(&self) {
        *self.layouts_unavailable() = None;
    }

    fn layouts_unavailable(&self) -> MutexGuard<'_, Option<String>> {
        self.layouts_unavailable
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn layouts(
        &self,
    ) -> Result<MutexGuard<'_, BTreeMap<WorkspaceAddress, PaneLayout>>, LayoutStoreError> {
        match &*self.layouts_unavailable() {
            Some(reason) => Err(LayoutStoreError {
                reason: reason.clone(),
            }),
            None => Ok(self.layouts.lock().unwrap_or_else(PoisonError::into_inner)),
        }
    }

    fn remove_layout(&self, address: &WorkspaceAddress) {
        let mut layouts = self.layouts.lock().unwrap_or_else(PoisonError::into_inner);
        layouts.remove(address);
    }

    fn unreadable(&self) -> MutexGuard<'_, Vec<UnreadableWorkspace>> {
        self.unreadable
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn forgotten(&self) -> MutexGuard<'_, BTreeMap<WorkspaceAddress, ForgottenClone>> {
        self.forgotten
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn keep(&self, address: WorkspaceAddress, workspace: Option<Workspace>) {
        self.kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(address, workspace);
    }
}

impl WorkspaceStore for MemoryWorkspaceStore {
    async fn load(&self, project: &ProjectName) -> Result<KeptWorkspaces, WorkspaceStoreError> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let mut loaded = KeptWorkspaces::default();
        let unreadable = self.unreadable();
        let of_project = unreadable
            .iter()
            .filter(|it| &it.address.project == project);
        loaded.unreadable.extend(of_project.cloned());
        for (address, workspace) in kept
            .iter()
            .filter(|(address, _)| &address.project == project)
        {
            match workspace {
                Some(workspace) => loaded.workspaces.push(workspace.clone()),
                None => {
                    loaded.retired.insert(address.clone());
                    if let Some(clone) = self.forgotten().get(address) {
                        loaded.forgotten.insert(address.clone(), clone.clone());
                    }
                }
            }
        }
        Ok(loaded)
    }

    async fn save(&self, workspace: &Workspace) -> Result<(), WorkspaceStoreError> {
        self.keep(workspace.parts().address.clone(), Some(workspace.clone()));
        Ok(())
    }

    async fn remove(&self, address: &WorkspaceAddress) -> Result<(), WorkspaceStoreError> {
        self.unreadable().retain(|it| &it.address != address);
        self.forgotten().remove(address);
        self.remove_layout(address);
        self.keep(address.clone(), None);
        Ok(())
    }

    async fn withdraw(&self, address: &WorkspaceAddress) -> Result<(), WorkspaceStoreError> {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.remove(address);
        self.remove_layout(address);
        Ok(())
    }

    async fn forget(
        &self,
        address: &WorkspaceAddress,
        clone: &ForgottenClone,
    ) -> Result<(), WorkspaceStoreError> {
        self.remove(address).await?;
        self.forgotten().insert(address.clone(), clone.clone());
        Ok(())
    }
}

impl LayoutStore for MemoryWorkspaceStore {
    async fn load(&self) -> Result<Vec<PaneLayout>, LayoutStoreError> {
        Ok(self.layouts()?.values().cloned().collect())
    }

    async fn save(&self, layout: &PaneLayout) -> Result<(), LayoutStoreError> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(Some(_)) = kept.get(layout.workspace()) {
            self.layouts()?
                .insert(layout.workspace().clone(), layout.clone());
        }
        Ok(())
    }
}

/// [`WorkspaceStores`] in memory.
#[derive(Debug, Default)]
pub struct MemoryWorkspaceStores {
    workspaces: MemoryWorkspaceStore,
}

impl MemoryWorkspaceStores {
    /// Stores that have kept nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores over `workspaces`.
    pub fn over(workspaces: MemoryWorkspaceStore) -> Self {
        Self { workspaces }
    }
}

impl WorkspaceStores for MemoryWorkspaceStores {
    type WorkspaceStore = MemoryWorkspaceStore;
    type LayoutStore = MemoryWorkspaceStore;

    fn workspaces(&self) -> &MemoryWorkspaceStore {
        &self.workspaces
    }

    fn layouts(&self) -> &MemoryWorkspaceStore {
        &self.workspaces
    }
}

/// [`Checkouts`] in memory: the worktrees that it is told are there, and those it makes. Nothing of them is on disk.
#[derive(Debug, Default)]
pub struct MemoryCheckouts {
    worktrees: Mutex<Vec<FoundWorktree>>,
    /// The work that is nowhere else, by the worktree it is in.
    work: Mutex<BTreeMap<PathBuf, WorkToLose>>,
    /// What was committed and not pushed, by the worktree it is in.
    heads: Mutex<BTreeMap<PathBuf, HeadAt>>,
    /// How much the build directories of a worktree take.
    built: Mutex<BTreeMap<PathBuf, u64>>,
    tracked: Arc<Mutex<Tracked>>,
}

/// The files that git tracks.
#[derive(Debug, Default)]
struct Tracked {
    /// By the worktree they are in.
    files: BTreeMap<PathBuf, Vec<PathBuf>>,
    /// How often any of it changed.
    changes: u64,
    /// Who waits for the next change.
    waiting: Vec<Waker>,
}

/// The index of a worktree in [`MemoryCheckouts`].
#[derive(Debug)]
pub struct MemoryIndex {
    path: PathBuf,
    tracked: Arc<Mutex<Tracked>>,
    /// How many changes it told so far.
    told: u64,
}

impl WorktreeIndex for MemoryIndex {
    async fn files(&mut self) -> Result<TrackedFiles, TrackedFilesError> {
        let tracked = self.tracked.lock().unwrap_or_else(PoisonError::into_inner);
        let files = tracked.files.get(&self.path).cloned();
        Ok(TrackedFiles::at(files.unwrap_or_default()))
    }

    async fn changed(&mut self) {
        std::future::poll_fn(|context| {
            let mut tracked = self.tracked.lock().unwrap_or_else(PoisonError::into_inner);
            if tracked.changes == self.told {
                tracked.waiting.push(context.waker().clone());
                return Poll::Pending;
            }
            self.told = tracked.changes;
            Poll::Ready(())
        })
        .await;
    }
}

impl MemoryCheckouts {
    /// A machine with these `worktrees`.
    pub fn holding(worktrees: impl IntoIterator<Item = FoundWorktree>) -> Self {
        Self {
            worktrees: Mutex::new(worktrees.into_iter().collect()),
            ..Self::default()
        }
    }

    /// Somebody makes `worktree`.
    pub fn put(&self, worktree: FoundWorktree) {
        self.worktrees().push(worktree);
    }

    /// Somebody works in the worktree at `path`, and `work` is what would be lost with it.
    pub fn work_on(&self, path: impl Into<PathBuf>, work: WorkToLose) {
        let mut held = self.work.lock().unwrap_or_else(PoisonError::into_inner);
        held.insert(path.into(), work);
    }

    /// Somebody commits in the worktree at `path`, up to `head`, and pushes nothing.
    pub fn commit_on(&self, path: impl Into<PathBuf>, head: HeadAt) {
        let mut heads = self.heads.lock().unwrap_or_else(PoisonError::into_inner);
        heads.insert(path.into(), head);
    }

    /// Somebody builds in the worktree at `path`, whose `target` takes `bytes` then.
    pub fn build_in(&self, path: impl Into<PathBuf>, bytes: u64) {
        self.built().insert(path.into(), bytes);
    }

    /// git tracks the files at `paths` in the worktree at `path`, and no other.
    pub fn track(&self, path: impl Into<PathBuf>, paths: impl IntoIterator<Item = PathBuf>) {
        let mut tracked = self.tracked.lock().unwrap_or_else(PoisonError::into_inner);
        tracked
            .files
            .insert(path.into(), paths.into_iter().collect());
        tracked.changes += 1;
        for waker in tracked.waiting.drain(..) {
            waker.wake();
        }
    }

    fn built(&self) -> MutexGuard<'_, BTreeMap<PathBuf, u64>> {
        self.built.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn worktrees(&self) -> MutexGuard<'_, Vec<FoundWorktree>> {
        self.worktrees
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn at(&self, path: &Path) -> Option<FoundWorktree> {
        self.worktrees().iter().find(|it| it.path == path).cloned()
    }
}

impl Checkouts for MemoryCheckouts {
    type Index = MemoryIndex;

    async fn index(&self, path: &Path) -> Result<MemoryIndex, TrackedFilesError> {
        if self.at(path).is_none() {
            let reason = "no worktree is there".to_owned();
            return Err(TrackedFilesError { reason });
        }
        let tracked = self.tracked.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(MemoryIndex {
            path: path.into(),
            tracked: Arc::clone(&self.tracked),
            told: tracked.changes,
        })
    }

    async fn find(&self, directory: &Path, _: &[PathBuf]) -> FoundCheckouts {
        let mut worktrees = self.worktrees().clone();
        worktrees.retain(|worktree| worktree.path.starts_with(directory));
        FoundCheckouts {
            worktrees,
            ..FoundCheckouts::default()
        }
    }

    async fn taken(
        &self,
        clones: &[PathBuf],
        folder: &Path,
        compare: &BTreeSet<BranchName>,
    ) -> Result<Taken, ReadTakenError> {
        let mut taken = Taken::default();
        for clone in clones {
            let origin = self.at(clone).and_then(|it| it.origin);
            let checked_out: BTreeMap<_, _> = self
                .worktrees()
                .iter()
                .filter(|worktree| worktree.origin == origin)
                .filter_map(|worktree| Some((worktree.branch.clone()?, worktree.path.clone())))
                .collect();
            let branches: BTreeSet<_> = checked_out.keys().cloned().collect();
            let compared = branches.intersection(compare);
            let standings = compared.map(|branch| (branch.clone(), Standing::NotOnOrigin));
            taken.standings.insert(clone.clone(), standings.collect());
            taken.branches.insert(clone.clone(), branches);
            taken.checked_out.insert(clone.clone(), checked_out);
        }
        for worktree in self.worktrees().iter() {
            let below = worktree.path.strip_prefix(folder).ok();
            let entry = below.and_then(|below| below.components().next());
            taken
                .entries
                .extend(entry.map(|entry| entry.as_os_str().to_string_lossy().into_owned()));
        }
        Ok(taken)
    }

    async fn make_clone(
        &self,
        url: &RemoteUrl,
        path: &Path,
    ) -> Result<Option<BranchName>, MakeCloneError> {
        if let Some(there) = self.at(path) {
            return if there.repository() == Some(url.repository()) {
                Ok(there.branch)
            } else {
                Err(MakeCloneError::PathTaken { path: path.into() })
            };
        }
        let branch = BranchName::new("main").ok();
        self.put(FoundWorktree {
            path: path.into(),
            origin: Some(url.clone()),
            branch: branch.clone(),
            kind: WorktreeKind::Clone,
        });
        Ok(branch)
    }

    async fn fetch_branch(&self, _: &Path, _: &BranchName) -> Result<(), FetchBranchError> {
        Ok(())
    }

    async fn make(&self, worktree: &WorktreeToMake) -> Result<MadeWorktree, MakeWorktreeError> {
        if self.at(&worktree.path).is_some() {
            return Err(MakeWorktreeError::PathTaken {
                path: worktree.path.clone(),
            });
        }
        let Some(clone) = self.at(&worktree.clone) else {
            return Err(MakeWorktreeError::NotMade {
                path: worktree.path.clone(),
                reason: format!("there is no clone at `{}`", worktree.clone.display()),
            });
        };
        self.put(FoundWorktree {
            path: worktree.path.clone(),
            origin: clone.origin,
            branch: Some(worktree.branch.clone()),
            kind: WorktreeKind::Linked,
        });
        Ok(MadeWorktree {
            commit: "0".repeat(40),
            branch: match worktree.start {
                BranchStart::Existing => BranchOfMade::WasThere,
                BranchStart::DefaultBranch | BranchStart::Branch { .. } => BranchOfMade::New,
            },
        })
    }

    async fn take_back(
        &self,
        worktree: &WorktreeToMake,
        _: &MadeWorktree,
        _: &Path,
    ) -> Result<(), TakeBackError> {
        self.worktrees().retain(|it| it.path != worktree.path);
        Ok(())
    }

    async fn work_in(
        &self,
        path: &Path,
        _: &Path,
        _: &BTreeMap<PathBuf, WorkspaceAddress>,
    ) -> Result<WorkAt, ReadWorktreeError> {
        let there = self.at(path);
        let work = self.work.lock().unwrap_or_else(PoisonError::into_inner);
        let mut work = work.get(path).copied().unwrap_or_default();
        let heads = self.heads.lock().unwrap_or_else(PoisonError::into_inner);
        let head = heads.get(path).cloned();
        work.unpushed += head.as_ref().map_or(0, |head| head.unpushed);
        Ok(WorkAt {
            path: path.into(),
            is_there: there.is_some(),
            repository: there.as_ref().and_then(|it| it.repository().cloned()),
            branch: there.and_then(|it| it.branch),
            head,
            work,
            nested: Vec::new(),
            worktrees: BTreeSet::new(),
        })
    }

    async fn remove(
        &self,
        worktree: &WorktreeToRemove,
        _: &Path,
    ) -> Result<(), RemoveWorktreeError> {
        self.worktrees().retain(|it| it.path != worktree.path);
        Ok(())
    }

    async fn work_in_clone(
        &self,
        path: &Path,
        within: &Path,
        places: &BTreeMap<PathBuf, WorkspaceAddress>,
    ) -> Result<WorkAt, ReadWorktreeError> {
        let mut at = self.work_in(path, within, places).await?;
        at.head = None;
        let worktrees = self.worktrees();
        let of_clone = worktrees.iter().filter(|it| {
            it.kind == WorktreeKind::Linked
                && it.origin.is_some()
                && it.repository() == at.repository.as_ref()
                && !it.path.starts_with(path)
        });
        at.worktrees = of_clone.map(|it| it.path.clone()).collect();
        Ok(at)
    }

    async fn remove_clone(
        &self,
        clone: &CloneToRemove,
        _: &Path,
    ) -> Result<Option<LeftBehind>, RemoveWorktreeError> {
        self.worktrees()
            .retain(|it| !it.path.starts_with(&clone.path));
        Ok(None)
    }

    async fn resolve(&self, paths: &BTreeSet<PathBuf>) -> BTreeMap<PathBuf, PathBuf> {
        let each = paths.iter().map(|path| (path.clone(), path.clone()));
        each.collect()
    }

    async fn measure_build_directories(
        &self,
        path: &Path,
    ) -> Result<Vec<BuildDirectory>, BuildDirectoriesError> {
        let built = self.built().get(path).copied();
        let target = built.map(|bytes| BuildDirectory {
            path: "target".into(),
            bytes,
        });
        Ok(target.into_iter().collect())
    }

    async fn clean_build_directories(&self, path: &Path) -> Result<Cleaned, BuildDirectoriesError> {
        Ok(Cleaned {
            bytes: self.built().remove(path).unwrap_or_default(),
            kept: BTreeSet::new(),
        })
    }

    async fn remove_if_empty(&self, _: &Path) -> Option<LeftBehind> {
        None
    }

    async fn is_there(&self, path: &Path) -> bool {
        let worktrees = self.worktrees();
        worktrees.iter().any(|it| it.path.starts_with(path))
    }
}

/// The worktrees in no project, in memory: none before some are told.
#[derive(Debug, Default)]
pub struct MemoryOutside {
    found: Mutex<Vec<OutsideWorktree>>,
}

impl MemoryOutside {
    /// `found` is what is in no project now.
    pub fn hold(&self, found: Vec<OutsideWorktree>) {
        *self.found.lock().unwrap_or_else(PoisonError::into_inner) = found;
    }
}

impl OutsideProjects for MemoryOutside {
    async fn find(&self) -> Result<Vec<OutsideWorktree>, FindOutsideError> {
        let found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(found.clone())
    }
}
