//! Machines pairing and reaching each other for real, through a relay that
//! runs inside the test.

use komrade_net::{Identity, MachineEntry, Machines, Mesh, MeshOpts, NetError, Testnet};
use komrade_protocol::PairRefused;
use tempfile::TempDir;

struct Fleet {
    testnet: Testnet,
    dir: TempDir,
}

impl Fleet {
    async fn run() -> Self {
        Self {
            testnet: Testnet::run().await,
            dir: tempfile::tempdir().unwrap(),
        }
    }

    async fn machine(&self, name: &str) -> Mesh {
        let dir = self.dir.path().join(name);
        self.testnet
            .bind(MeshOpts {
                identity: Identity::load_or_create(&dir.join("secret.key")).unwrap(),
                machines: Machines::new(dir.join("machines.toml")),
                name: name.to_string(),
                relay_url: Some(self.testnet.relay_url()),
            })
            .await
            .unwrap()
    }
}

fn named(mesh: &Mesh, name: &str) -> MachineEntry {
    mesh.machines()
        .list()
        .unwrap()
        .into_iter()
        .find(|m| m.name == name)
        .unwrap_or_else(|| panic!("no machine named {name}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn adding_a_machine_lets_the_one_that_adds_reach_it() {
    let fleet = Fleet::run().await;
    let laptop = fleet.machine("laptop").await;
    let devbox = fleet.machine("devbox").await;

    let ticket = devbox.invite().await.unwrap();
    let added = laptop.pair("dev1", &ticket).await.unwrap();

    assert_eq!(added.name, "dev1");
    assert_eq!(added.id, devbox.id());
    assert_eq!(added.relay_url, Some(fleet.testnet.relay_url()));
    assert_eq!(named(&devbox, "laptop").id, laptop.id());
    assert!(laptop.reaches(&named(&laptop, "dev1")).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_machine_that_was_added_does_not_reach_the_one_that_added_it() {
    let fleet = Fleet::run().await;
    let laptop = fleet.machine("laptop").await;
    let devbox = fleet.machine("devbox").await;
    let ticket = devbox.invite().await.unwrap();

    laptop.pair("devbox", &ticket).await.unwrap();

    assert!(devbox.machines().allows(laptop.id()));
    assert!(!laptop.machines().allows(devbox.id()));
    assert!(!devbox.reaches(&named(&devbox, "laptop")).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_machines_that_add_each_other_reach_each_other() {
    let fleet = Fleet::run().await;
    let laptop = fleet.machine("laptop").await;
    let devbox = fleet.machine("devbox").await;
    laptop
        .pair("devbox", &devbox.invite().await.unwrap())
        .await
        .unwrap();

    devbox
        .pair("laptop", &laptop.invite().await.unwrap())
        .await
        .unwrap();

    assert!(laptop.reaches(&named(&laptop, "devbox")).await);
    assert!(devbox.reaches(&named(&devbox, "laptop")).await);
    for machine in [named(&laptop, "devbox"), named(&devbox, "laptop")] {
        assert!(machine.outbound && machine.inbound);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ticket_survives_being_printed_and_typed() {
    let fleet = Fleet::run().await;
    let laptop = fleet.machine("laptop").await;
    let devbox = fleet.machine("devbox").await;

    let printed = devbox.invite().await.unwrap().to_string();
    laptop
        .pair("devbox", &printed.parse().unwrap())
        .await
        .unwrap();

    assert!(devbox.machines().allows(laptop.id()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ticket_pairs_one_machine_only() {
    let fleet = Fleet::run().await;
    let laptop = fleet.machine("laptop").await;
    let desktop = fleet.machine("desktop").await;
    let devbox = fleet.machine("devbox").await;
    let ticket = devbox.invite().await.unwrap();
    laptop.pair("devbox", &ticket).await.unwrap();

    let error = desktop.pair("devbox", &ticket).await.unwrap_err();

    assert!(matches!(
        &*error,
        NetError::Refused(PairRefused::NotPairing)
    ));
    assert!(!devbox.machines().allows(desktop.id()));
    assert_eq!(desktop.machines().list().unwrap(), Vec::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_last_ticket_pairs() {
    let fleet = Fleet::run().await;
    let laptop = fleet.machine("laptop").await;
    let devbox = fleet.machine("devbox").await;
    let first = devbox.invite().await.unwrap();
    let _second = devbox.invite().await.unwrap();

    let error = laptop.pair("devbox", &first).await.unwrap_err();

    assert!(matches!(
        &*error,
        NetError::Refused(PairRefused::WrongSecret)
    ));
    assert!(!devbox.machines().allows(laptop.id()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_machine_that_was_never_paired_is_turned_away() {
    let fleet = Fleet::run().await;
    let stranger = fleet.machine("stranger").await;
    let devbox = fleet.machine("devbox").await;
    let devbox_as_seen = MachineEntry {
        name: "devbox".parse().unwrap(),
        id: devbox.id(),
        relay_url: Some(fleet.testnet.relay_url()),
        outbound: true,
        inbound: false,
    };

    assert!(!stranger.reaches(&devbox_as_seen).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_machine_is_turned_away_again() {
    let fleet = Fleet::run().await;
    let laptop = fleet.machine("laptop").await;
    let devbox = fleet.machine("devbox").await;
    let ticket = devbox.invite().await.unwrap();
    let devbox_as_seen = laptop.pair("devbox", &ticket).await.unwrap();
    assert!(laptop.reaches(&devbox_as_seen).await);

    devbox.machines().remove("laptop").unwrap();

    assert!(!laptop.reaches(&devbox_as_seen).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_in_use_is_refused_before_anything_is_asked() {
    let fleet = Fleet::run().await;
    let laptop = fleet.machine("laptop").await;
    let dev1 = fleet.machine("dev1").await;
    let dev2 = fleet.machine("dev2").await;
    laptop
        .pair("devbox", &dev1.invite().await.unwrap())
        .await
        .unwrap();
    let ticket = dev2.invite().await.unwrap();

    let error = laptop.pair("devbox", &ticket).await.unwrap_err();

    assert!(matches!(&*error, NetError::NameTaken(name) if name == "devbox"));
    laptop.pair("dev2", &ticket).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_machine_does_not_pair_with_itself() {
    let fleet = Fleet::run().await;
    let laptop = fleet.machine("laptop").await;
    let ticket = laptop.invite().await.unwrap();

    let error = laptop.pair("me", &ticket).await.unwrap_err();

    assert!(matches!(&*error, NetError::OwnTicket));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_machine_that_is_gone_is_not_reached() {
    let fleet = Fleet::run().await;
    let laptop = fleet.machine("laptop").await;
    let devbox = fleet.machine("devbox").await;
    let devbox_as_seen = laptop
        .pair("devbox", &devbox.invite().await.unwrap())
        .await
        .unwrap();

    devbox.shutdown().await;

    assert!(!laptop.reaches(&devbox_as_seen).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_machine_that_never_got_its_answer_can_ask_again() {
    let fleet = Fleet::run().await;
    let laptop = fleet.machine("laptop").await;
    let devbox = fleet.machine("devbox").await;
    let ticket = devbox.invite().await.unwrap();
    laptop.pair("devbox", &ticket).await.unwrap();
    laptop.machines().remove("devbox").unwrap();

    laptop.pair("devbox", &ticket).await.unwrap();

    assert!(named(&laptop, "devbox").outbound);
    assert_eq!(devbox.machines().list().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn being_paired_again_keeps_the_name_that_was_chosen() {
    let fleet = Fleet::run().await;
    let laptop = fleet.machine("laptop").await;
    let devbox = fleet.machine("devbox").await;
    let from_devbox = devbox.invite().await.unwrap();
    laptop.pair("dev1", &from_devbox).await.unwrap();

    let from_laptop = laptop.invite().await.unwrap();
    devbox.pair("laptop", &from_laptop).await.unwrap();

    assert_eq!(named(&laptop, "dev1").id, devbox.id());
    assert_eq!(laptop.machines().list().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn giving_up_while_pairing_trusts_nobody() {
    let fleet = Fleet::run().await;
    let laptop = fleet.machine("laptop").await;
    let devbox = fleet.machine("devbox").await;
    let ticket = devbox.invite().await.unwrap();
    // The machine that was invited went away, so no answer comes, and the pairing waits until it gives up.
    devbox.shutdown().await;

    let gave_up = tokio::time::timeout(
        std::time::Duration::from_millis(500),
        laptop.pair("devbox", &ticket),
    )
    .await;

    assert!(gave_up.is_err());
    assert_eq!(laptop.machines().list().unwrap(), Vec::new());
    assert_eq!(devbox.machines().list().unwrap(), Vec::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trusted_machine_that_asks_again_says_where_it_is_now() {
    let fleet = Fleet::run().await;
    let laptop = fleet.machine("laptop").await;
    let devbox = fleet.machine("devbox").await;
    let ticket = devbox.invite().await.unwrap();
    laptop.pair("devbox", &ticket).await.unwrap();
    devbox
        .machines()
        .add(MachineEntry {
            relay_url: Some("https://old.example/".to_string()),
            ..named(&devbox, "laptop")
        })
        .unwrap();

    laptop.pair("devbox", &ticket).await.unwrap();

    assert_eq!(
        named(&devbox, "laptop").relay_url,
        Some(fleet.testnet.relay_url())
    );
}

fn alone(dir: &TempDir, relay_url: &str) -> MeshOpts {
    MeshOpts {
        identity: Identity::load_or_create(&dir.path().join("secret.key")).unwrap(),
        machines: Machines::new(dir.path().join("machines.toml")),
        name: "alone".to_string(),
        relay_url: Some(relay_url.to_string()),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_machine_joins_while_its_relay_does_not_answer() {
    let dir = tempfile::tempdir().unwrap();

    let mesh = Mesh::bind(alone(&dir, "https://127.0.0.1:1"))
        .await
        .unwrap();

    assert!(mesh.machines().list().unwrap().is_empty());
    mesh.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_relay_url_that_is_no_url_is_refused() {
    let dir = tempfile::tempdir().unwrap();

    let error = Mesh::bind(alone(&dir, "not a url")).await.err().unwrap();

    assert!(matches!(&*error, NetError::RelayUrl(url) if url == "not a url"));
}
