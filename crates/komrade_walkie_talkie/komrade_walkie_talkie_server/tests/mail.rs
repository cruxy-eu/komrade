//! The mail on a control server of its own, spoken to through its client, as the CLI does.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use komrade_control_api::{Actor, RunId, StreamMessage, Token};
use komrade_control_client::{ControlClient, ControlClientConfiguration, StreamError};
use komrade_control_server::{
    ControlPlane, ControlServer, ControlServerConfiguration, NotProven, Proofs,
};
use komrade_kernel::MailMark;
use komrade_walkie_talkie::{
    AddressBook, Addresses, AddressesError, Ended, KnownProject, KnownWorkspace, KnownWorkspaces,
    MailStores, MemoryMailStore, Stands, WalkieTalkieEvent,
};
use komrade_walkie_talkie_client::{
    self as wire, Check, Field, ListError, ListSafehouses, MailText, MyMailChange, Reaches, Read,
    ReadError, Send, SendError, SendKind, Then, WalkieTalkieClient, Writer,
};
use komrade_walkie_talkie_server::{WalkieTalkieContext, WalkieTalkieEvents, WalkieTalkieServer};
use tempfile::TempDir;
use tokio::net::UnixListener;

const API: &str = "claude@kp/api";
const MAIN: &str = "claude@kp/main";

struct InMemory(MemoryMailStore);

impl MailStores for InMemory {
    type MailStore = MemoryMailStore;

    fn mail(&self) -> &MemoryMailStore {
        &self.0
    }
}

impl WalkieTalkieContext for InMemory {
    type Stores = Self;

    fn stores(&self) -> &Self {
        self
    }
}

/// Addresses that a test changes while the mail has them.
#[derive(Clone)]
struct Told(Arc<Mutex<Result<AddressBook, AddressesError>>>);

impl Addresses for Told {
    async fn now(&self) -> Result<AddressBook, AddressesError> {
        self.0.lock().unwrap().clone()
    }
}

fn workspace(address: &str) -> KnownWorkspace {
    KnownWorkspace {
        address: address.parse().unwrap(),
        stands: Stands::Living,
        // The token of a session is its address, and so is its ID.
        sessions: [(
            "claude".parse().unwrap(),
            format!("claude@{address}").into(),
        )]
        .into(),
    }
}

fn book() -> AddressBook {
    AddressBook {
        me: "tom".parse().unwrap(),
        projects: vec![KnownProject {
            name: "kp".parse().unwrap(),
            aliases: BTreeSet::new(),
            workspaces: KnownWorkspaces::Read(vec![workspace("kp/api"), workspace("kp/main")]),
        }],
    }
}

/// The token of a session is its address.
struct ByAddress;

impl Proofs for ByAddress {
    async fn prove(&self, token: Token) -> Result<Actor, NotProven> {
        let address = token.reveal().parse().map_err(|_| NotProven {
            reason: "it is no address".to_owned(),
        })?;
        Ok(Actor::Session {
            id: token.reveal().into(),
            address: Some(address),
        })
    }
}

struct Served {
    store: MemoryMailStore,
    addresses: Told,
    mail: WalkieTalkieServer<Told>,
    events: WalkieTalkieEvents,
    _server: ControlServer,
    directory: TempDir,
}

impl Served {
    fn start() -> Self {
        let store = MemoryMailStore::new();
        let addresses = Told(Arc::new(Mutex::new(Ok(book()))));
        let (mail, events) = WalkieTalkieServer::start(
            InMemory(store.clone()),
            addresses.clone(),
            MailMark::new("7f3a9c").unwrap(),
            RunId::from_random_bits(1),
        );
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.mount(mail.clone()).unwrap();
        plane.prove_with(ByAddress);
        let directory = tempfile::tempdir().unwrap();
        let listener = UnixListener::bind(directory.path().join("daemon.sock")).unwrap();
        Self {
            store,
            addresses,
            mail,
            events,
            _server: ControlServer::start(plane, listener),
            directory,
        }
    }

    fn asked_by(&self, token: Option<Token>) -> WalkieTalkieClient {
        let socket = self.directory.path().join("daemon.sock");
        let configuration = ControlClientConfiguration {
            token,
            ..ControlClientConfiguration::new(socket)
        };
        WalkieTalkieClient::new(ControlClient::new(configuration).unwrap())
    }

    fn me(&self) -> WalkieTalkieClient {
        self.asked_by(None)
    }

    fn agent(&self, address: &str) -> WalkieTalkieClient {
        self.asked_by(Some(Token::new(address).unwrap()))
    }
}

fn message(request: &str, to: &str, kind: SendKind) -> Send {
    Send {
        request: format!("request-{request}"),
        to: to.to_owned(),
        kind,
        subject: MailText::new("Which base?"),
        body: MailText::new("Release or main?"),
        options: Vec::new(),
        near: None,
        r#in: None,
    }
}

fn check(request: &str) -> Check {
    Check {
        request: format!("request-{request}"),
        then: Then::MarkRead,
        characters: 24_000,
    }
}

async fn soon<T>(work: impl Future<Output = T>) -> T {
    let done = tokio::time::timeout(Duration::from_secs(20), work).await;
    done.expect("the mail answers in time")
}

#[tokio::test]
async fn the_sender_is_whoever_shows_a_token_and_the_mail_is_read_once() {
    let mut served = Served::start();
    let (api, main) = (served.agent(API), served.agent(MAIN));

    let question = Send {
        options: vec![MailText::new("release"), MailText::new("main")],
        ..message("1", "claude@main", SendKind::Question)
    };
    let sent = soon(api.send(&question)).await.unwrap().unwrap();
    let again = soon(api.send(&question)).await.unwrap().unwrap();
    let checked = soon(main.check(&check("a"))).await.unwrap().unwrap();
    let nothing = soon(main.check(&check("b"))).await.unwrap().unwrap();

    assert_eq!(sent.id.to_string(), "msg-7f3a9c-1");
    assert_eq!(again, sent, "the same request sends once");
    let session = MAIN.parse().unwrap();
    assert_eq!(sent.reaches, Reaches::Session { session });
    let [handed] = checked.messages.as_slice() else {
        panic!("one message is handed over")
    };
    assert_eq!(handed.from.to_string(), API);
    assert_eq!(handed.written_by, Writer::Agent);
    assert_eq!(handed.body.as_str(), "Release or main?");
    assert_eq!(handed.options, question.options);
    assert_eq!(nothing.messages, []);
    let mut happened = Vec::new();
    for _ in 0..3 {
        happened.push(soon(served.events.next()).await.expect("an event"));
    }
    assert!(matches!(
        happened.as_slice(),
        [
            WalkieTalkieEvent::MessageSent(_),
            WalkieTalkieEvent::MessageArrived(_),
            WalkieTalkieEvent::MessageHandedOver { .. },
        ]
    ));
}

#[tokio::test]
async fn what_cannot_be_sent_is_refused_and_nothing_of_it_is_said() {
    let served = Served::start();
    let me = served.me();
    let secret = "secret";
    let refused = async |send: Send| soon(me.send(&send)).await.unwrap().unwrap_err();
    let note = || message("1", API, SendKind::Note);

    let unknown = refused(message("1", "claude@apj", SendKind::Note)).await;
    let to_me = refused(message("1", "tom", SendKind::Note)).await;
    let mut fields = Vec::new();
    for send in [
        Send {
            request: String::new(),
            ..note()
        },
        Send {
            subject: MailText::new(secret.repeat(100)),
            ..note()
        },
        Send {
            body: MailText::new(secret.repeat(20_000)),
            ..note()
        },
        Send {
            options: vec![MailText::new(secret), MailText::new("no")],
            ..note()
        },
    ] {
        let error = refused(send).await;
        assert!(!error.to_string().contains(secret), "{error}");
        match error {
            SendError::NotValid { field, .. } => fields.push(field),
            other => panic!("another refusal: {other}"),
        }
    }

    assert!(matches!(unknown, SendError::UnknownAddress { nearest, .. } if !nearest.is_empty()));
    assert_eq!(to_me, SendError::ToYourself);
    let every = [Field::Request, Field::Subject, Field::Body, Field::Options];
    assert_eq!(fields, every);
    served.store.fail_saves();
    let not_kept = refused(note()).await;
    assert!(matches!(not_kept, SendError::NotKept { .. }));
    let unread = soon(served.agent(API).check(&check("a"))).await;
    assert_eq!(unread.unwrap().unwrap().messages, []);
}

#[tokio::test]
async fn an_agent_sees_its_own_mail_alone() {
    let served = Served::start();
    let (me, api, main) = (served.me(), served.agent(API), served.agent(MAIN));
    let sent = soon(me.send(&message("1", API, SendKind::Note))).await;
    let sent = sent.unwrap().unwrap();
    let list = |of: Option<&str>| ListSafehouses {
        of: of.map(str::to_owned),
        near: None,
        only: BTreeSet::new(),
        most: 10,
    };
    let read = Read {
        of: wire::MailReference::Message(sent.id.clone()),
    };

    let own = soon(api.safehouses(&list(None))).await.unwrap().unwrap();
    let of_another = soon(main.safehouses(&list(Some(API)))).await.unwrap();
    let mine = soon(me.safehouses(&list(Some("claude@api"))))
        .await
        .unwrap();
    let read_by_reader = soon(api.read(&read)).await.unwrap().unwrap();
    let read_by_another = soon(main.read(&read)).await.unwrap();

    assert_eq!(own.safehouses.len(), 1);
    assert_eq!(own.safehouses[0].unread, 1, "listing marks nothing");
    let address = API.parse().unwrap();
    assert_eq!(of_another, Err(ListError::NotYours { address }));
    assert_eq!(mine.unwrap().safehouses, own.safehouses);
    assert_eq!(read_by_reader.messages[0].written_by, Writer::User);
    assert!(matches!(read_by_another, Err(ReadError::NotFound { .. })));
}

#[tokio::test]
async fn i_follow_my_mailbox_and_no_session_does() {
    let served = Served::start();
    let (me, api) = (served.me(), served.agent(API));
    let refused = soon(api.follow()).await.err();
    assert!(
        matches!(refused, Some(StreamError::NotAllowed)),
        "{refused:?}"
    );

    let mut stream = soon(me.follow()).await.unwrap();
    let Ok(StreamMessage::Snapshot(snapshot)) = soon(stream.next()).await else {
        panic!("a stream starts with a snapshot")
    };
    let mut mine = snapshot.state;
    assert_eq!((mine.unread, mine.waits.len()), (0, 0));

    soon(api.send(&message("1", "tom", SendKind::Question)))
        .await
        .unwrap()
        .unwrap();
    let mut until = async |is_there: fn(&wire::MyMail) -> bool| {
        while !is_there(&mine) {
            match soon(stream.next()).await {
                Ok(StreamMessage::Change(change)) => mine.apply(change.change),
                other => panic!("no change came: {other:?}"),
            }
        }
        mine.clone()
    };
    let asked = until(|mine| mine.unread == 1 && mine.safehouses.len() == 1).await;
    assert_eq!(asked.waits[0].subject.as_str(), "Which base?");

    // The one who asks is gone with its workspace, so nobody waits any more.
    if let Ok(AddressBook { projects, .. }) = &mut *served.addresses.0.lock().unwrap()
        && let KnownWorkspaces::Read(workspaces) = &mut projects[0].workspaces
    {
        workspaces[0].stands = Stands::Ended(Ended::Archived);
    }
    served.mail.addresses_changed();
    let after = until(|mine| mine.waits.is_empty()).await;
    assert_eq!(after.unread, 1);
}

#[tokio::test]
async fn no_address_is_known_when_the_projects_are_not() {
    let served = Served::start();
    *served.addresses.0.lock().unwrap() = Err(AddressesError {
        reason: "the fleet does not run".to_owned(),
    });

    let sent = soon(served.agent(API).send(&message("1", MAIN, SendKind::Note))).await;
    let checked = soon(served.agent(API).check(&check("a"))).await;
    let mine = soon(served.me().my_mail()).await;

    assert!(matches!(
        sent.unwrap(),
        Err(SendError::AddressesNotKnown { .. })
    ));
    assert!(checked.unwrap().is_ok(), "a session knows its own address");
    assert!(mine.is_err());
}

#[test]
fn a_change_of_my_mail_is_no_state() {
    let change = r#"{ "change": "waits-changed", "unread": 0, "waits": [] }"#;
    let read: MyMailChange = serde_json::from_str(change).unwrap();
    assert!(matches!(read, MyMailChange::WaitsChanged { unread: 0, .. }));
}
