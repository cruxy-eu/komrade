//! What I chose for the last workspace that I made, which the next dialog starts with, and the repositories that a new
//! workspace touches.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::{FolderName, ProjectName, Repository};
use komrade_sessions_api::CommandLine;

use crate::places::ProjectPlace;

/// Who starts in a new workspace.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FirstSession {
    /// A plain shell.
    #[default]
    Shell,
    /// My shell, which runs a command first and stays when that ends.
    Command,
    /// Nobody: only the workspace is made.
    None,
}

impl FirstSession {
    pub(crate) const ALL: [Self; 3] = [Self::Shell, Self::Command, Self::None];
}

/// What the first session runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionRuns {
    /// My shell.
    Shell,
    /// My shell, with this command typed in it.
    Command { command: CommandLine },
}

/// A folder of a project, or the project itself.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct WorkPlace {
    pub project: ProjectName,
    /// Its names from the top, none for the project itself.
    pub folders: Vec<FolderName>,
}

/// What the next dialog starts with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartPreferences {
    pub session: FirstSession,
    /// The last command that a first session ran.
    pub command: String,
    /// The repositories that I took in a place, where they are others than its project takes by itself.
    pub repositories: BTreeMap<WorkPlace, BTreeSet<Repository>>,
}

/// The repositories of a project, and which of them a new workspace touches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Repositories {
    /// None while it is not known what the project has.
    known: Option<ProjectPlace>,
    /// Those that I took, or none for those that the project takes by itself.
    chosen: Option<BTreeSet<Repository>>,
}

impl Repositories {
    pub(crate) fn chosen_before(chosen: Option<BTreeSet<Repository>>) -> Self {
        Self {
            known: None,
            chosen,
        }
    }

    /// The project is now as `place` says it.
    pub(crate) fn know(&mut self, place: ProjectPlace) {
        self.known = Some(place);
    }

    pub(crate) fn all(&self) -> &[Repository] {
        self.known.as_ref().map_or(&[], |it| &it.repositories)
    }

    /// Those that a new workspace touches. Never none of a project that has some.
    pub(crate) fn taken(&self) -> BTreeSet<Repository> {
        let chosen = self.chosen.iter().flatten();
        let still_there: BTreeSet<Repository> = chosen
            .filter(|it| self.all().contains(it))
            .cloned()
            .collect();
        if still_there.is_empty() {
            self.taken_by_itself()
        } else {
            still_there
        }
    }

    /// Those that I took where the project takes others by itself.
    pub(crate) fn preferred(&self) -> Option<BTreeSet<Repository>> {
        Some(self.taken()).filter(|taken| *taken != self.taken_by_itself())
    }

    /// Takes the one at `at` of all of them, or leaves it out. The last one that is taken stays.
    pub(crate) fn toggle(&mut self, at: usize) {
        let mut taken = self.taken();
        let Some(repository) = self.all().get(at) else {
            return;
        };
        if !taken.remove(repository) {
            taken.insert(repository.clone());
        }
        if !taken.is_empty() {
            self.chosen = Some(taken);
        }
    }

    fn taken_by_itself(&self) -> BTreeSet<Repository> {
        let known = self.known.as_ref();
        let default = known.map_or(&[][..], |it| &it.default_repositories);
        let taken = if default.is_empty() {
            self.all()
        } else {
            default
        };
        taken.iter().cloned().collect()
    }
}
