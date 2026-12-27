//! Where a workspace can be made: the factories of the fleet, with their repositories and the folders they have.

use std::collections::BTreeSet;

use komrade_fleet_api::Directory;
use komrade_kernel::{FactoryName, FolderName, Repository};
use komrade_workspaces_api::{Contents, Tree};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactoryPlace {
    pub name: FactoryName,
    pub repositories: Vec<Repository>,
    /// Those of them that a new workspace takes when I choose none. All of them when there are none here.
    pub default_repositories: Vec<Repository>,
    /// The folders that hold something, each as its names from the top.
    pub folders: BTreeSet<Vec<FolderName>>,
}

/// Every factory, by name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Places {
    pub factories: Vec<FactoryPlace>,
}

impl Places {
    /// What the fleet and the workspaces say of the factories.
    pub fn of(fleet: Directory, tree: &Tree) -> Self {
        let folders_of = |name: &FactoryName| {
            let mut folders = BTreeSet::new();
            if let Some(factory) = tree.factories.iter().find(|it| it.name == *name) {
                collect(&factory.contents, &mut Vec::new(), &mut folders);
            }
            folders
        };
        let factories = fleet.factories.into_iter().map(|factory| FactoryPlace {
            folders: folders_of(&factory.name),
            name: factory.name,
            repositories: factory.repositories,
            default_repositories: factory.default_repositories,
        });
        Self {
            factories: factories.collect(),
        }
    }

    pub(crate) fn factory(&self, name: &FactoryName) -> Option<&FactoryPlace> {
        self.factories.iter().find(|it| it.name == *name)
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

/// The path of `folders`: `0.19` or `releases/0.19`.
pub(crate) fn path(folders: &[FolderName]) -> String {
    let names: Vec<&str> = folders.iter().map(FolderName::as_str).collect();
    names.join("/")
}

/// The folders that `path` names, or why it names none.
pub(crate) fn folders(path: &str) -> Result<Vec<FolderName>, String> {
    let names = path.trim().trim_matches('/').split('/');
    names
        .map(|name| FolderName::new(name).map_err(|error| error.to_string()))
        .collect()
}
