//! The fleet on a control server of its own, spoken to through its client, as the CLI does.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use komrade_control_api::RunId;
use komrade_control_client::{ControlClient, ControlClientConfiguration, SendError};
use komrade_control_server::{ControlPlane, ControlServer, ControlServerConfiguration};
use komrade_fleet::{
    FactoryDir, FleetDirectory, FleetEvent, FleetStores, FoundClone, MemoryDirectoryStore,
    MemoryFactoryDirs, MemoryFleetStores, ProjectFound,
};
use komrade_fleet_client::{
    ChangeFactory, ChangeFactoryError, DeclareFactory, DeclareFactoryError, Directory, Factory,
    FactoryName, FleetClient, MachineName, RemoveFactory, RemoveFactoryError, Repository,
};
use komrade_fleet_server::{FleetContext, FleetEvents, FleetServer};
use tempfile::TempDir;
use tokio::net::UnixListener;

fn name(text: &str) -> FactoryName {
    FactoryName::new(text).expect("a factory name")
}

fn laptop() -> MachineName {
    MachineName::new("laptop").expect("a machine name")
}

fn repository(text: &str) -> Repository {
    text.parse().expect("a repository")
}

fn dir(text: &str) -> FactoryDir {
    FactoryDir::new(text).expect("a directory")
}

/// The factory `called` as the wire has it, in the directory of its name below `/git`.
fn factory(called: &str, aliases: &[&str], repositories: &[&str]) -> Factory {
    Factory {
        name: name(called),
        aliases: aliases.iter().copied().map(name).collect(),
        repositories: repositories.iter().copied().map(repository).collect(),
        hub: laptop(),
        directory: Some(format!("/git/{called}").into()),
    }
}

/// The operation that declares `called` in the directory of its name below `/git`, on no named repository.
fn declare(called: &str) -> DeclareFactory {
    DeclareFactory {
        name: name(called),
        aliases: vec![],
        repositories: vec![],
        hub: None,
        directory: Some(format!("/git/{called}").into()),
    }
}

/// Stores in memory that the test looks into while the fleet has them.
struct Shared(Arc<MemoryFleetStores>);

impl FleetStores for Shared {
    type DirectoryStore = MemoryDirectoryStore;

    fn directory(&self) -> &MemoryDirectoryStore {
        self.0.directory()
    }
}

/// The parts of a fleet in memory: its stores, the clones on its disk, and the projects of a configuration, which
/// it counts the asks for. `/git/refused` cannot be made.
struct Parts {
    stores: Shared,
    dirs: MemoryFactoryDirs,
    projects: Vec<ProjectFound>,
    asked: Arc<AtomicUsize>,
}

impl FleetContext for Parts {
    type Stores = Shared;
    type Dirs = MemoryFactoryDirs;

    fn stores(&self) -> &Shared {
        &self.stores
    }

    fn dirs(&self) -> &MemoryFactoryDirs {
        &self.dirs
    }

    fn workspaces_root(&self) -> FactoryDir {
        dir("/git")
    }

    fn this_machine(&self) -> MachineName {
        laptop()
    }

    async fn projects(&self) -> Vec<ProjectFound> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.projects.clone()
    }
}

/// The fleet over `stores`, on a control server of its own, on a Unix socket in a directory of the test's own.
struct Served {
    server: ControlServer,
    client: FleetClient,
    events: FleetEvents,
    asked: Arc<AtomicUsize>,
    _dir: TempDir,
}

impl Served {
    fn start(stores: Arc<MemoryFleetStores>, projects: Vec<ProjectFound>) -> Self {
        let held = TempDir::new().expect("a temporary directory");
        let socket = held.path().join("daemon.sock");
        let asked = Arc::new(AtomicUsize::new(0));
        let parts = Parts {
            stores: Shared(stores),
            dirs: MemoryFactoryDirs::holding([
                clone("/git/komrade/main", "github.com/cruxy-eu/komrade"),
                clone("/git/gmq/main", "github.com/cruxy/gaslightmq"),
            ])
            .refusing(dir("/git/refused")),
            projects,
            asked: Arc::clone(&asked),
        };
        let (fleet, events) = FleetServer::start(parts, RunId::from_random_bits(7));
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.mount(fleet).expect("mounted");
        let server = ControlServer::start(plane, UnixListener::bind(&socket).expect("bound"));
        let control =
            ControlClient::new(ControlClientConfiguration::new(socket)).expect("a client");
        Self {
            server,
            client: FleetClient::new(control),
            events,
            asked,
            _dir: held,
        }
    }
}

fn clone(path: &str, of: &str) -> FoundClone {
    FoundClone {
        path: PathBuf::from(path),
        repository: repository(of),
    }
}

fn komrade_project() -> ProjectFound {
    ProjectFound {
        name: "komrade".into(),
        aliases: vec!["kp".into()],
        repository: None,
        directories: vec![dir("/git/komrade")],
    }
}

/// The directory once it is `expected`, which the end of a search makes it.
async fn once(client: &FleetClient, expected: &[Factory]) -> Directory {
    let mut last = None;
    for _ in 0..200 {
        let directory = client.directory().await.expect("the directory");
        if directory.factories == expected {
            return directory;
        }
        last = Some(directory);
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("the factories are not {expected:?}: {last:?}");
}

#[tokio::test]
async fn the_first_start_turns_the_projects_into_factories_and_keeps_the_directory() {
    let stores = Arc::new(MemoryFleetStores::new());
    let served = Served::start(Arc::clone(&stores), vec![komrade_project()]);

    let komrade = factory("komrade", &["kp"], &["github.com/cruxy-eu/komrade"]);
    let directory = once(&served.client, &[komrade]).await;

    assert_eq!(directory.this_machine, laptop());
    assert_eq!(served.asked.load(Ordering::SeqCst), 1);
    let kept = stores.directory().kept().expect("the directory is kept");
    assert_eq!(kept.factories().count(), 1);
    served.server.stop().await;
}

#[tokio::test]
async fn a_kept_directory_is_served_and_the_projects_are_not_asked_again() {
    let stores = Arc::new(MemoryFleetStores::over(MemoryDirectoryStore::with(
        FleetDirectory::new(laptop()),
    )));
    let served = Served::start(stores, vec![komrade_project()]);

    let directory = served.client.directory().await.expect("the directory");

    assert_eq!(directory.factories, []);
    assert_eq!(served.asked.load(Ordering::SeqCst), 0);
    served.server.stop().await;
}

#[tokio::test]
async fn each_operation_is_answered_kept_and_said() {
    let stores = Arc::new(MemoryFleetStores::new());
    let mut served = Served::start(Arc::clone(&stores), vec![]);

    let declared = served.client.declare_factory(declare("notes")).await;
    let taken = served
        .client
        .declare_factory(DeclareFactory {
            aliases: vec![name("notes")],
            ..declare("journal")
        })
        .await;
    let elsewhere = served
        .client
        .declare_factory(DeclareFactory {
            hub: Some(MachineName::new("minipc").expect("a machine name")),
            ..declare("journal")
        })
        .await;
    let changed = served
        .client
        .change_factory(ChangeFactory {
            factory: name("notes"),
            aliases: Some(vec![name("n")]),
            repositories: Some(vec![repository("github.com/acme/notes")]),
            directory: None,
        })
        .await;
    let removed = served
        .client
        .remove_factory(RemoveFactory { factory: name("n") })
        .await;

    assert_eq!(declared, Ok(Ok(factory("notes", &[], &[]))));
    assert_eq!(
        taken,
        Ok(Err(DeclareFactoryError::NameTaken {
            name: name("notes"),
            factory: name("notes"),
        }))
    );
    assert_eq!(
        elsewhere,
        Ok(Err(DeclareFactoryError::UnknownHub {
            hub: MachineName::new("minipc").expect("a machine name"),
        }))
    );
    let renamed = factory("notes", &["n"], &["github.com/acme/notes"]);
    assert_eq!(changed, Ok(Ok(renamed.clone())));
    assert_eq!(
        removed,
        Ok(Ok(Factory {
            directory: None,
            ..renamed
        }))
    );
    let mut said = Vec::new();
    for _ in 0..3 {
        said.push(served.events.next().await.expect("an event"));
    }
    assert!(matches!(
        said.as_slice(),
        [
            FleetEvent::FactoryDeclared { .. },
            FleetEvent::FactoryChanged { .. },
            FleetEvent::FactoryRemoved { .. },
        ]
    ));
    let kept = stores.directory().kept().expect("the directory is kept");
    assert_eq!(kept.factories().count(), 0);
    served.server.stop().await;
}

#[tokio::test]
async fn a_factory_gets_its_directory_and_the_repositories_of_the_clones_in_it() {
    let served = Served::start(Arc::new(MemoryFleetStores::new()), vec![]);

    let declared = served
        .client
        .declare_factory(DeclareFactory {
            directory: None,
            ..declare("gmq")
        })
        .await;
    let taken = served
        .client
        .declare_factory(DeclareFactory {
            directory: Some("/git/gmq/".into()),
            ..declare("other")
        })
        .await;
    let relative = served
        .client
        .change_factory(ChangeFactory {
            factory: name("gmq"),
            aliases: None,
            repositories: None,
            directory: Some("git/gmq".into()),
        })
        .await;
    let refused = served.client.declare_factory(declare("refused")).await;

    let declared = declared.expect("answered").expect("declared");
    assert_eq!(declared.directory, Some("/git/gmq".into()));
    assert_eq!(
        taken,
        Ok(Err(DeclareFactoryError::DirectoryTaken {
            directory: "/git/gmq".into(),
            factory: name("gmq"),
        }))
    );
    assert!(
        matches!(
            relative,
            Ok(Err(ChangeFactoryError::DirectoryUnusable { .. }))
        ),
        "{relative:?}"
    );
    assert!(
        matches!(
            refused,
            Ok(Err(DeclareFactoryError::DirectoryUnusable { .. }))
        ),
        "{refused:?}"
    );
    once(
        &served.client,
        &[factory("gmq", &[], &["github.com/cruxy/gaslightmq"])],
    )
    .await;
    served.server.stop().await;
}

#[tokio::test]
async fn an_operation_that_cannot_be_kept_is_refused_and_changes_nothing() {
    let stores = Arc::new(MemoryFleetStores::new());
    let served = Served::start(Arc::clone(&stores), vec![komrade_project()]);
    let komrade = factory("komrade", &["kp"], &["github.com/cruxy-eu/komrade"]);
    once(&served.client, std::slice::from_ref(&komrade)).await;

    stores.directory().fail();
    let declared = served.client.declare_factory(declare("notes")).await;
    let removed = served
        .client
        .remove_factory(RemoveFactory {
            factory: name("komrade"),
        })
        .await;

    assert!(
        matches!(declared, Ok(Err(DeclareFactoryError::NotKept { .. }))),
        "{declared:?}"
    );
    assert!(
        matches!(removed, Ok(Err(RemoveFactoryError::NotKept { .. }))),
        "{removed:?}"
    );
    let directory = served.client.directory().await.expect("the directory");
    assert_eq!(directory.factories, [komrade]);
    served.server.stop().await;
}

#[tokio::test]
async fn a_store_that_cannot_load_leaves_the_fleet_unavailable_and_makes_no_directory() {
    let stores = Arc::new(MemoryFleetStores::over(MemoryDirectoryStore::unavailable()));
    let served = Served::start(stores, vec![komrade_project()]);

    let removed = served
        .client
        .remove_factory(RemoveFactory {
            factory: name("komrade"),
        })
        .await;
    let directory = served.client.directory().await;

    assert_eq!(removed, Err(SendError::Unavailable { feature: "fleet" }));
    assert!(directory.is_err(), "{directory:?}");
    assert_eq!(served.asked.load(Ordering::SeqCst), 0);
    served.server.stop().await;
}
