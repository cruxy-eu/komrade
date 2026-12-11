//! The fleet on a control server of its own, spoken to through its client, as the CLI does.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use komrade_control_api::RunId;
use komrade_control_client::{ControlClient, ControlClientConfiguration, SendError};
use komrade_control_server::{ControlPlane, ControlServer, ControlServerConfiguration};
use komrade_fleet::{
    FleetDirectory, FleetEvent, FleetStores, FoundClone, MemoryDirectoryStore, MemoryFleetStores,
    ProjectFound,
};
use komrade_fleet_client::{
    ChangeFactory, DeclareFactory, DeclareFactoryError, Factory, FactoryName, FleetClient,
    MachineName, RemoveFactory, Repository,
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

fn factory(called: &str, aliases: &[&str], repositories: &[&str]) -> Factory {
    Factory {
        name: name(called),
        aliases: aliases.iter().copied().map(name).collect(),
        repositories: repositories.iter().copied().map(repository).collect(),
        hub: laptop(),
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

/// The parts of a fleet in memory: its stores, and the projects of a configuration, which it counts the asks for.
struct Parts {
    stores: Shared,
    projects: Vec<ProjectFound>,
    asked: Arc<AtomicUsize>,
}

impl FleetContext for Parts {
    type Stores = Shared;

    fn stores(&self) -> &Shared {
        &self.stores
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
        let dir = TempDir::new().expect("a temporary directory");
        let socket = dir.path().join("daemon.sock");
        let asked = Arc::new(AtomicUsize::new(0));
        let parts = Parts {
            stores: Shared(stores),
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
            _dir: dir,
        }
    }
}

fn komrade_project() -> ProjectFound {
    ProjectFound {
        name: "komrade".into(),
        aliases: vec!["kp".into()],
        repository: None,
        clones: vec![FoundClone {
            path: PathBuf::from("/git/cruxy/komrade/main"),
            repository: repository("github.com/cruxy-eu/komrade"),
        }],
    }
}

#[tokio::test]
async fn the_first_start_turns_the_projects_into_factories_and_keeps_the_directory() {
    let stores = Arc::new(MemoryFleetStores::new());
    let served = Served::start(Arc::clone(&stores), vec![komrade_project()]);

    let directory = served.client.directory().await.expect("the directory");

    assert_eq!(directory.this_machine, laptop());
    assert_eq!(
        directory.factories,
        [factory(
            "komrade",
            &["kp"],
            &["github.com/cruxy-eu/komrade"]
        )]
    );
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

    let declared = served
        .client
        .declare_factory(DeclareFactory {
            name: name("gmq"),
            aliases: vec![],
            repositories: vec![repository("github.com/cruxy/gaslightmq")],
            hub: None,
        })
        .await;
    let taken = served
        .client
        .declare_factory(DeclareFactory {
            name: name("gaslightmq"),
            aliases: vec![name("gmq")],
            repositories: vec![repository("github.com/cruxy/gaslightmq")],
            hub: None,
        })
        .await;
    let elsewhere = served
        .client
        .declare_factory(DeclareFactory {
            name: name("notes"),
            aliases: vec![],
            repositories: vec![repository("github.com/acme/notes")],
            hub: Some(MachineName::new("minipc").expect("a machine name")),
        })
        .await;
    let changed = served
        .client
        .change_factory(ChangeFactory {
            factory: name("gmq"),
            aliases: Some(vec![name("gaslightmq")]),
            repositories: None,
        })
        .await;
    let removed = served
        .client
        .remove_factory(RemoveFactory {
            factory: name("gaslightmq"),
        })
        .await;

    let gmq = factory("gmq", &[], &["github.com/cruxy/gaslightmq"]);
    let renamed = factory("gmq", &["gaslightmq"], &["github.com/cruxy/gaslightmq"]);
    assert_eq!(declared, Ok(Ok(gmq)));
    assert_eq!(
        taken,
        Ok(Err(DeclareFactoryError::NameTaken {
            name: name("gmq"),
            factory: name("gmq"),
        }))
    );
    assert_eq!(
        elsewhere,
        Ok(Err(DeclareFactoryError::UnknownHub {
            hub: MachineName::new("minipc").expect("a machine name"),
        }))
    );
    assert_eq!(changed, Ok(Ok(renamed.clone())));
    assert_eq!(removed, Ok(Ok(renamed)));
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
