//! What every [`DirectoryStore`] does, as one check: the store in memory and the archive on SQLite both pass it,
//! so a test over memory says something about a daemon.
//!
//! ```ignore
//! komrade_fleet_conformance::check::<MyStoreUnderTest>().await;
//! ```

use std::collections::BTreeSet;

use komrade_fleet::{
    DirectoryStore, Factory, FleetDirectory, LoadedDirectory, Project, ProjectDir, ReadBack,
};
use komrade_kernel::{FactoryName, MachineName, NamedRepository, ProjectName, RepositoryCode};

/// A store to check, made empty for each part of the check.
pub trait StoreUnderTest {
    type Store: DirectoryStore;

    /// A new store that has kept nothing, with whatever it needs to live.
    fn new() -> impl Future<Output = Self>;

    fn store(&self) -> &Self::Store;
}

/// Runs every part of the check, each on a store of its own, and panics at the first that fails.
pub async fn check<T: StoreUnderTest>() {
    an_empty_store_holds_no_directory::<T>().await;
    a_saved_directory_is_loaded_whole::<T>().await;
    saving_again_replaces_the_directory::<T>().await;
}

fn machine(name: &str) -> MachineName {
    MachineName::new(name).expect("a machine name")
}

fn name(text: &str) -> ProjectName {
    ProjectName::new(text).expect("a project name")
}

fn factory_name(text: &str) -> FactoryName {
    FactoryName::new(text).expect("a factory name")
}

fn repository(text: &str) -> NamedRepository {
    text.parse().expect("a repository")
}

/// The directory of `laptop`, with the factories `acme`, known as `ac` too, which has every project, and `home`, which
/// has none. Its projects are `komrade`, known as `kp` too, on two repositories and with a
/// directory, `gmq`, and `empty`, with neither. The default set of `komrade` is one of its two.
/// The first repository of each has the name of its project as its code.
fn directory() -> FleetDirectory {
    let mut directory = FleetDirectory::new(machine("laptop"));
    for (called, aliases) in [("acme", vec!["ac"]), ("home", vec![])] {
        let factory = Factory::new(
            factory_name(called),
            aliases.into_iter().map(factory_name).collect(),
            machine("laptop"),
        )
        .expect("a factory");
        directory.declare_factory(factory).expect("declared");
    }
    for (called, aliases, repositories, default_repositories, held) in [
        (
            "komrade",
            vec!["kp"],
            vec![
                "github.com/cruxy-eu/komrade",
                "git@github.com:cruxy-eu/komrade-docs.git",
            ],
            vec!["github.com/cruxy-eu/komrade"],
            Some("/home/tom/git/komrade"),
        ),
        (
            "gmq",
            vec![],
            vec!["gitlab.com/acme/tools/gmq"],
            vec![],
            Some("/home/tom/git/gmq"),
        ),
        ("empty", vec![], vec![], vec![], None),
    ] {
        let project = Project::new(
            name(called),
            aliases.into_iter().map(name).collect::<BTreeSet<_>>(),
            repositories.into_iter().map(repository).collect(),
            factory_name("acme"),
        )
        .expect("a project")
        .with_default_repositories(default_repositories.into_iter().map(repository).collect());
        let coded = project.repositories().iter().next();
        let codes = coded
            .map(|named| {
                (
                    named.repository().clone(),
                    RepositoryCode::new(called).expect("a code"),
                )
            })
            .into_iter()
            .collect();
        let project = project.with_codes(codes);
        let held = held.map(|text| ProjectDir::new(text).expect("a directory"));
        directory.declare(project, held).expect("declared");
    }
    directory
}

async fn an_empty_store_holds_no_directory<T: StoreUnderTest>() {
    let under_test = T::new().await;

    let loaded = under_test
        .store()
        .load()
        .await
        .expect("an empty store loads");

    assert_eq!(loaded, None, "an empty store holds no directory");
}

fn whole(directory: FleetDirectory) -> LoadedDirectory {
    LoadedDirectory {
        directory,
        read: ReadBack::Whole,
    }
}

async fn a_saved_directory_is_loaded_whole<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();

    store.save(&directory()).await.expect("saved");
    let loaded = store.load().await.expect("loaded");

    assert_eq!(
        loaded,
        Some(whole(directory())),
        "the directory is loaded whole"
    );
}

async fn saving_again_replaces_the_directory<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let mut later = directory();
    later.remove(&name("gmq")).expect("removed");

    store.save(&directory()).await.expect("saved");
    store.save(&later).await.expect("saved again");
    let loaded = store.load().await.expect("loaded");

    assert_eq!(
        loaded,
        Some(whole(later)),
        "the later directory replaces the one before"
    );
}

#[cfg(test)]
mod tests {
    use komrade_fleet::MemoryDirectoryStore;

    use super::*;

    struct InMemory(MemoryDirectoryStore);

    impl StoreUnderTest for InMemory {
        type Store = MemoryDirectoryStore;

        async fn new() -> Self {
            Self(MemoryDirectoryStore::new())
        }

        fn store(&self) -> &MemoryDirectoryStore {
            &self.0
        }
    }

    #[tokio::test]
    async fn the_store_in_memory_passes() {
        check::<InMemory>().await;
    }
}
