//! Which directories are searched for worktrees, and when: once a project has one, from time to time, and when I adopt
//! a worktree that no search found.
//!
//! Each directory is searched by itself, so one that is slow holds up the projects in it alone.

use std::collections::BTreeSet;
use std::mem;
use std::path::{Path, PathBuf};

use komrade_kernel::MachineName;

use super::{HubProject, Kept, Output, Project, Request, RequestId, Workspaces};
use crate::contracts::FindOutsideError;
use crate::discovered::{FoundCheckouts, OutsideWorktree, WorktreeKind};
use crate::workspace::Workspace;

/// The search of one directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Search {
    Running,
    /// What it finds may be wrong already, because a worktree came or went, or one was asked for that it may have
    /// passed. It is done again.
    Outdated,
}

/// The worktrees in no project, as they were last found. A search of them is not one of a directory: the edge knows
/// where they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Outside {
    /// Nobody knows of any here.
    NotLookedFor,
    LookedFor {
        found: Vec<OutsideWorktree>,
        search: Option<Search>,
        was_searched: bool,
        /// Whether a search of them ended.
        is_known: bool,
        found_all: FoundAll,
        /// Whether they are searched for somebody who began to look.
        is_renewed: bool,
        /// Those that a project got around it, which list as in none until that one says what is in it.
        held: BTreeSet<PathBuf>,
    },
}

impl Outside {
    pub(super) fn before() -> Self {
        Self::LookedFor {
            found: Vec::new(),
            search: None,
            was_searched: false,
            is_known: false,
            found_all: FoundAll::NotYet,
            is_renewed: false,
            held: BTreeSet::new(),
        }
    }

    /// Whether a search of them ended, also when it failed.
    pub(super) fn is_known(&self) -> bool {
        match self {
            Self::NotLookedFor => true,
            Self::LookedFor { is_known, .. } => *is_known,
        }
    }

    /// Whether every one that there is may be expected among the [found](Self::found).
    pub(super) fn found_all(&self) -> FoundAll {
        match self {
            Self::NotLookedFor => FoundAll::Once,
            Self::LookedFor { found_all, .. } => *found_all,
        }
    }

    pub(super) fn is_renewed(&self) -> bool {
        matches!(
            self,
            Self::LookedFor {
                is_renewed: true,
                ..
            }
        )
    }

    pub(super) fn is_held(&self, path: &Path) -> bool {
        matches!(self, Self::LookedFor { held, .. } if held.contains(path))
    }

    pub(super) fn found(&self) -> &[OutsideWorktree] {
        match self {
            Self::NotLookedFor => &[],
            Self::LookedFor { found, .. } => found,
        }
    }

    /// Lets go of what is at `path`, or below it.
    pub(super) fn is_gone(&mut self, path: &Path) {
        if let Self::LookedFor { found, .. } = self {
            found.retain(|it| !it.worktree.path.starts_with(path));
        }
    }

    pub(super) fn outdate(&mut self) {
        if let Self::LookedFor {
            search: Some(search),
            ..
        } = self
        {
            *search = Search::Outdated;
        }
    }
}

/// Whether a search found everything that is in a place. What it found stays known when a later one fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FoundAll {
    /// None did, or each one failed.
    NotYet,
    Once,
}

/// Whether the directory of a project was searched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Searched {
    /// Not since that is its directory.
    NotYet,
    /// It was, or there is none to search.
    Whole,
    /// Nothing at all is in it. Whether something was is known once what was kept is.
    Empty,
    /// Nothing at all is in it, and something was: its disk may be missing.
    Emptied,
    /// The last search could not read it, or a directory around it.
    Unreadable { path: PathBuf, reason: String },
}

impl Searched {
    /// Before the first search of `directory`.
    pub(super) fn before(directory: Option<&Path>) -> Self {
        directory.map_or(Self::Whole, |_| Self::NotYet)
    }
}

/// A request that is carried out once what is at `path` was looked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LookedFor {
    id: RequestId,
    path: PathBuf,
    pub(super) request: Request,
}

impl LookedFor {
    fn asked(self) -> (RequestId, Request) {
        (self.id, self.request)
    }
}

impl Project {
    /// Its directory is `searched` now.
    pub(super) fn take_searched(&mut self, searched: Searched) {
        match &searched {
            Searched::NotYet => self.found_all = FoundAll::NotYet,
            Searched::Whole => self.found_all = FoundAll::Once,
            Searched::Empty | Searched::Emptied | Searched::Unreadable { .. } => {}
        }
        self.searched = searched;
    }

    /// Whether something is, or was, in its directory on `this_machine`, as far as is known: `found` is what the last
    /// search that saw something there found. What komrade removed itself does not count.
    ///
    /// A retired name alone counts. A clone that is no workspace is in no record, so after a restart a project whose
    /// workspaces all ended, and whose disk with such clones is away, looks just like one that I emptied by hand.
    pub(super) fn had_something(&self, this_machine: &MachineName, found: &FoundCheckouts) -> bool {
        let Kept::Loaded {
            workspaces,
            retired,
            unreadable,
            ..
        } = &self.kept
        else {
            return false;
        };
        let is_own = |path: &Path| {
            let own = self.stated.directory.as_deref();
            own.is_some_and(|own| path.starts_with(own))
        };
        let mut here = workspaces
            .values()
            .filter(|workspace| &workspace.parts().machine == this_machine);
        found.worktrees.iter().any(|it| is_own(&it.path))
            || found.bare_clones.iter().any(|it| is_own(&it.path))
            || if self.is_cleared {
                !unreadable.is_empty() || here.any(Workspace::may_have_worktrees)
            } else {
                !retired.is_empty() || here.next().is_some()
            }
    }
}

impl Workspaces {
    /// Takes `projects` in place of those there were.
    pub(super) fn projects_stated(&mut self, projects: Vec<HubProject>) -> Vec<Output> {
        let listed: BTreeSet<_> = self.outside().map(|it| it.worktree.path).collect();
        let names: BTreeSet<_> = projects.iter().map(|it| it.name.clone()).collect();
        let waited_for = self.not_searched_yet();
        self.projects.retain(|name, _| names.contains(name));
        let mut outputs: Vec<_> = projects
            .into_iter()
            .filter_map(|project| self.project_stated(project))
            .collect();

        if let Outside::LookedFor { held, .. } = &mut self.outside {
            *held = listed;
        }
        let searched = self.searched();
        let is_searched = |path: &Path| searched.iter().any(|it| path.starts_with(it));
        self.found.retain(is_searched);
        self.renewed
            .retain(|directory| searched.contains(directory));
        for directory in &searched {
            let waits = self.not_searched_yet();
            let mut waits = waits.iter().filter(|it| it.starts_with(directory));
            // A search that runs does not know a directory that is new, and would not say that its disk is away.
            if waits.clone().any(|it| !waited_for.contains(it)) {
                self.outdate(directory);
            }
            if waits.next().is_some() {
                outputs.extend(self.search(directory.clone()));
            }
        }
        if let Outside::LookedFor {
            was_searched: false,
            ..
        } = &self.outside
        {
            outputs.extend(self.search_outside());
        }
        // The directory that one waited for may be none any more.
        let (waits, asked_anew): (Vec<_>, Vec<_>) =
            mem::take(&mut self.looked_for).into_iter().partition(|it| {
                searched
                    .iter()
                    .any(|directory| it.path.starts_with(directory) && self.is_running(directory))
            });
        self.looked_for = waits;
        self.waiting
            .extend(asked_anew.into_iter().map(LookedFor::asked));
        outputs
    }

    /// The directories of the projects that no search has said anything of yet.
    fn not_searched_yet(&self) -> BTreeSet<PathBuf> {
        let projects = self.projects.values();
        projects
            .filter(|project| project.searched == Searched::NotYet)
            .filter_map(|project| project.stated.directory.clone())
            .collect()
    }

    /// Searches every directory of a project that is not being searched, and reads again what was kept of a project
    /// when that failed.
    pub(super) fn look_again(&mut self) -> Vec<Output> {
        let mut outputs = self.read_again();
        let directories = self.searched().into_iter();
        outputs.extend(directories.filter_map(|directory| self.search(directory)));
        outputs
    }

    /// Searches those, and looks for the worktrees in no project, unless that is being done.
    pub(super) fn search_all(&mut self) -> Vec<Output> {
        let mut outputs = self.look_again();
        outputs.extend(self.search_outside());
        outputs
    }

    /// Somebody began to look: everything is searched for them, and the tree says so until that ended.
    pub(super) fn looked_at(&mut self) -> Vec<Output> {
        let outputs = self.search_all();
        self.renewed = self.searched();
        if let Outside::LookedFor { is_renewed, .. } = &mut self.outside {
            *is_renewed = true;
        }
        outputs
    }

    /// Looks for the worktrees in no project, unless that is being done.
    pub(super) fn search_outside(&mut self) -> Option<Output> {
        match &mut self.outside {
            Outside::LookedFor {
                search: search @ None,
                was_searched,
                ..
            } => {
                *search = Some(Search::Running);
                *was_searched = true;
                Some(Output::SearchOutside)
            }
            _ => None,
        }
    }

    /// Takes the worktrees in no project in place of those that were known.
    pub(super) fn outside_found(
        &mut self,
        now: Result<Vec<OutsideWorktree>, FindOutsideError>,
    ) -> Option<Output> {
        let Outside::LookedFor {
            found,
            search,
            is_known,
            found_all,
            is_renewed,
            ..
        } = &mut self.outside
        else {
            return None;
        };
        if search.take() == Some(Search::Outdated) {
            return self.search_outside();
        }
        *is_known = true;
        *is_renewed = false;
        // What could not be looked for stays as it was known.
        if let Ok(now) = now {
            *found = now;
            *found_all = FoundAll::Once;
        }
        let searched = self.searched();
        let is_searched = |path: &Path| searched.iter().any(|it| path.starts_with(it));
        let (waits, outside): (Vec<_>, Vec<_>) = mem::take(&mut self.looked_for)
            .into_iter()
            .partition(|it| is_searched(&it.path));
        self.looked_for = waits;
        for looked_for in outside {
            self.was_looked_for.insert(looked_for.id);
            self.waiting.push_back(looked_for.asked());
        }
        None
    }

    /// Says of each project whose directory is empty whether something was in it, once what was kept of it is known.
    ///
    /// Only then, and not again before the next search: what komrade makes there meanwhile is no sign of a missing disk.
    pub(super) fn settle_empty(&mut self) {
        for project in self.projects.values_mut() {
            if project.searched != Searched::Empty || project.loaded().is_none() {
                continue;
            }
            let had_something = project.had_something(&self.this_machine, &self.found);
            project.take_searched(if had_something {
                Searched::Emptied
            } else {
                Searched::Whole
            });
        }
    }

    /// Takes what a search of `directory` found, in place of what was known there.
    pub(super) fn found(&mut self, directory: &Path, checkouts: FoundCheckouts) -> Vec<Output> {
        let search = self.searches.remove(directory);
        if !self.searched().contains(directory) {
            return Vec::new();
        }
        if search == Some(Search::Outdated) {
            return self.search(directory.into()).into_iter().collect();
        }
        self.renewed.remove(directory);
        self.found.renew(directory, checkouts);
        for project in self.projects.values_mut() {
            let Some(own) = &project.stated.directory else {
                continue;
            };
            if !own.starts_with(directory) {
                continue;
            }
            let searched = match self.found.unreadable_at(own) {
                Some((path, reason)) => Searched::Unreadable {
                    path: path.into(),
                    reason: reason.into(),
                },
                None if self.found.empty.contains(own) => Searched::Empty,
                None => {
                    project.is_cleared = false;
                    Searched::Whole
                }
            };
            project.take_searched(searched);
        }
        self.settle_empty();
        let (there, waits): (Vec<_>, Vec<_>) = mem::take(&mut self.looked_for)
            .into_iter()
            .partition(|it| it.path.starts_with(directory));
        self.looked_for = waits;
        for looked_for in there {
            self.was_looked_for.insert(looked_for.id);
            self.waiting.push_back(looked_for.asked());
        }
        Vec::new()
    }

    /// A worktree at `path` came or went: a search that runs there may have seen it or not.
    pub(super) fn outdate(&mut self, path: &Path) {
        for (directory, search) in &mut self.searches {
            if path.starts_with(directory) {
                *search = Search::Outdated;
            }
        }
        self.outside.outdate();
    }

    /// A search that runs may have passed what is another one now.
    pub(super) fn outdate_all(&mut self) {
        for search in self.searches.values_mut() {
            *search = Search::Outdated;
        }
        self.outside.outdate();
    }

    /// Has `request`, which is `id`, wait until the worktree at `path`, which no search found, was looked for, and until its
    /// project was searched. None when it is known, was looked for, or is in no directory that is searched.
    pub(super) fn look_for(
        &mut self,
        id: RequestId,
        path: &Path,
        request: &Request,
    ) -> Option<Vec<Output>> {
        let is_known = self
            .project_at(path)
            .is_some_and(|(_, project, _)| project.searched == Searched::Whole)
            && self
                .found
                .worktrees
                .iter()
                .any(|it| it.path == path && it.kind != WorktreeKind::HalfMade);
        if self.was_looked_for.remove(&id) || is_known {
            return None;
        }
        if matches!(request, Request::Remove { .. }) && self.project_at(path).is_none() {
            return self.look_outside(id, path, request);
        }
        self.look_at(id, path, request.clone())
    }

    /// Has `request` wait until the worktrees in no project were looked for, when none is known at `path`.
    fn look_outside(
        &mut self,
        id: RequestId,
        path: &Path,
        request: &Request,
    ) -> Option<Vec<Output>> {
        let is_known = self.outside().any(|it| it.worktree.path == path);
        if is_known || self.outside == Outside::NotLookedFor {
            return None;
        }
        self.looked_for.push(LookedFor {
            id,
            path: path.into(),
            request: request.clone(),
        });
        // One that runs may have passed it already.
        self.outside.outdate();
        Some(self.search_outside().into_iter().collect())
    }

    /// Has `request` wait until a search that begins after this looked at `path`. None when that is in no directory
    /// that is searched.
    pub(super) fn look_at(
        &mut self,
        id: RequestId,
        path: &Path,
        request: Request,
    ) -> Option<Vec<Output>> {
        let directory = self
            .searched()
            .into_iter()
            .find(|directory| path.starts_with(directory))?;
        self.looked_for.push(LookedFor {
            id,
            path: path.into(),
            request,
        });
        // One that runs may have passed it already.
        self.outdate(path);
        Some(self.search(directory).into_iter().collect())
    }

    /// The directories to search: those of the projects, but for one below another, which is searched with that one.
    fn searched(&self) -> BTreeSet<PathBuf> {
        let all: BTreeSet<_> = self
            .projects
            .values()
            .filter_map(|project| project.stated.directory.clone())
            .collect();
        let is_outermost = |directory: &PathBuf| {
            !directory
                .ancestors()
                .skip(1)
                .any(|above| all.contains(above))
        };
        all.iter().filter(|it| is_outermost(it)).cloned().collect()
    }

    fn is_running(&self, directory: &Path) -> bool {
        self.searches.contains_key(directory)
    }

    /// Searches `directory`, unless that is being done.
    fn search(&mut self, directory: PathBuf) -> Option<Output> {
        if self.is_running(&directory) {
            return None;
        }
        self.searches.insert(directory.clone(), Search::Running);
        let projects: BTreeSet<_> = self
            .projects
            .values()
            .filter(|project| project.is_in(&directory))
            .filter_map(|project| project.stated.directory.clone())
            .collect();
        Some(Output::Search {
            directory,
            projects: projects.into_iter().collect(),
        })
    }
}
