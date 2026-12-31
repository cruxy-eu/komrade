//! Where a workspace can be made: the projects of the fleet, with their repositories and the folders they have.

use std::collections::BTreeSet;

use komrade_fleet_api::Directory;
use komrade_kernel::{FactoryName, FolderName, ProjectName, Repository};
use komrade_workspaces_api::{Contents, ProjectStatus, ProjectTree, Tree};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectPlace {
    pub name: ProjectName,
    /// The factory it belongs to.
    pub factory: FactoryName,
    pub repositories: Vec<Repository>,
    /// Those of them that a new workspace takes when I choose none. All of them when there are none here.
    pub default_repositories: Vec<Repository>,
    /// The folders that hold something, each as its names from the top.
    pub folders: BTreeSet<Vec<FolderName>>,
}

impl ProjectPlace {
    /// The repositories that a new workspace takes.
    pub(crate) fn default_set(&self) -> &[Repository] {
        match self.default_repositories.as_slice() {
            [] => &self.repositories,
            default_set => default_set,
        }
    }
}

/// A folder of a project, or the project itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorkPlace {
    pub(crate) project: ProjectName,
    /// Its names from the top, none for the project itself.
    pub(crate) folders: Vec<FolderName>,
}

impl WorkPlace {
    /// `platform/0.19`, or `platform` for the project itself.
    pub(crate) fn path(&self) -> String {
        let folders = self.folders.iter().map(FolderName::as_str);
        let names: Vec<&str> = [self.project.as_str()].into_iter().chain(folders).collect();
        names.join("/")
    }
}

/// Every project, by name, and every factory that one can be made in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Places {
    pub factories: Vec<FactoryName>,
    pub projects: Vec<ProjectPlace>,
    /// Those of them whose directory is still searched: folders of them and repositories may be missing.
    pub searched: BTreeSet<ProjectName>,
}

impl Places {
    /// What the fleet and the workspaces say of the projects.
    pub fn of(fleet: Directory, tree: &Tree) -> Self {
        let folders_of = |name: &ProjectName| {
            let mut folders = BTreeSet::new();
            if let Some(project) = tree.projects.iter().find(|it| it.name == *name) {
                collect(&project.contents, &mut Vec::new(), &mut folders);
            }
            folders
        };
        let projects = fleet.projects.into_iter().map(|project| ProjectPlace {
            folders: folders_of(&project.name),
            name: project.name,
            factory: project.factory,
            repositories: project.repositories,
            default_repositories: project.default_repositories,
        });
        let is_searched = |it: &&ProjectTree| it.status == ProjectStatus::Reading;
        let searched = tree.projects.iter().filter(is_searched);
        Self {
            factories: fleet.factories.into_iter().map(|it| it.name).collect(),
            projects: projects.collect(),
            searched: searched.map(|it| it.name.clone()).collect(),
        }
    }

    pub(crate) fn project(&self, name: &ProjectName) -> Option<&ProjectPlace> {
        self.projects.iter().find(|it| it.name == *name)
    }
}

fn collect(contents: &Contents, at: &mut Vec<FolderName>, folders: &mut BTreeSet<Vec<FolderName>>) {
    for folder in &contents.folders {
        at.push(folder.name.clone());
        folders.insert(at.clone());
        collect(&folder.contents, at, folders);
        at.pop();
    }
}

/// The folders that `path` names, or why it names none.
pub(crate) fn folders(path: &str) -> Result<Vec<FolderName>, String> {
    let names = path.split('/');
    names
        .map(|name| FolderName::new(name).map_err(|error| error.to_string()))
        .collect()
}
