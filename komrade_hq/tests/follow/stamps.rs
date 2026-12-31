//! What I write on the code on its way to an agent and back: the app over review and the mail, both as the daemon serves
//! them, with stores in memory.

use std::collections::BTreeSet;
use std::sync::PoisonError;

use komrade_control_client::{ControlClient, ControlClientConfiguration};
use komrade_hq::hq::Pressed;
use komrade_hq_change::{
    CodePoint, DiffStyle, FinishingCommand, ListCommand, ListRow, Press, RowStands, Side,
};
use komrade_kernel::MailMark;
use komrade_review_client::{NamedThread, ResolveThread, ReviewAsText, ReviewClient, WrittenText};
use komrade_walkie_talkie::{
    AddressBook, Addresses, AddressesError, AgentProcess, AgentRuns, Agents, KnownProject,
    KnownWorkspace, KnownWorkspaces, MailStores, MemoryMailStore, Placed, Rests, Speaks, Stands,
};
use komrade_walkie_talkie_client::{Check, Message, Send, Then, WalkieTalkieClient};
use komrade_walkie_talkie_server::{WalkieTalkieContext, WalkieTalkieServer};

use super::*;

/// The workspace of the change, and the agent in it.
const WORKSPACE: &str = "widgets/one";
const AGENT: &str = "claude@widgets/one";

/// The token of a session is its address, and so is its ID.
struct ByAddress;

impl Proofs for ByAddress {
    async fn prove(&self, token: Token) -> Result<Actor, NotProven> {
        Ok(Actor::Session {
            id: token.reveal().into(),
            address: token.reveal().parse().ok(),
        })
    }

    async fn who_runs(&self, _: u32) -> Result<Option<Actor>, NotProven> {
        Ok(None)
    }
}

#[derive(Clone, Default)]
struct Mail(MemoryMailStore);

impl MailStores for Mail {
    type MailStore = MemoryMailStore;

    fn mail(&self) -> &MemoryMailStore {
        &self.0
    }
}

impl WalkieTalkieContext for Mail {
    type Stores = Self;

    fn stores(&self) -> &Self {
        self
    }
}

/// One workspace, with one session of an agent, and whether that agent runs.
#[derive(Clone)]
struct OneAgent(AgentRuns);

impl Addresses for OneAgent {
    async fn now(&self) -> Result<AddressBook, AddressesError> {
        let workspace = KnownWorkspace {
            address: WORKSPACE.parse().unwrap(),
            placed: Placed::NotSaid,
            stands: Stands::Living,
            sessions: [("claude".parse().unwrap(), AGENT.into())].into(),
        };
        Ok(AddressBook {
            me: "tom".parse().unwrap(),
            projects: vec![KnownProject {
                name: "widgets".parse().unwrap(),
                aliases: BTreeSet::new(),
                workspaces: KnownWorkspaces::Read(vec![workspace]),
            }],
            without_address: BTreeSet::new(),
            not_read: BTreeSet::new(),
            mains: [(WORKSPACE.parse().unwrap(), AGENT.into())].into(),
        })
    }
}

impl Agents for OneAgent {
    async fn speaks(&self, _: &SessionId, _: &AgentProcess) -> Speaks {
        Speaks::ForTheAgent
    }

    async fn rests(&self, _: &SessionId, _: &AgentProcess, _: &str) -> Rests {
        Rests::ForAnother
    }

    async fn runs(&self, _: &SessionId) -> AgentRuns {
        self.0.clone()
    }
}

/// How the mail is there for whoever asks something of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Is {
    There,
    /// It does what it is asked, and is gone before it says so.
    GoneBeforeItAnswers,
    Gone,
}

/// The mail as the daemon serves it, for as long as it is there.
#[derive(Clone)]
struct MailThatGoes {
    mail: WalkieTalkieServer<OneAgent>,
    is: Arc<Mutex<Is>>,
    /// What it was asked to send, each time.
    asked: Arc<Mutex<Vec<Send>>>,
}

impl FeatureServer for MailThatGoes {
    type Feature = WalkieTalkie;

    async fn carry_out(&self, actor: Actor, operation: WalkieTalkieOperation) -> Reply {
        let is = *self.is.lock().unwrap_or_else(PoisonError::into_inner);
        if let WalkieTalkieOperation::Send(send) = &operation {
            let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
            asked.push(send.clone());
        }
        match is {
            Is::There => self.mail.carry_out(actor, operation).await,
            Is::GoneBeforeItAnswers => {
                self.mail.carry_out(actor, operation).await;
                Reply::unavailable()
            }
            Is::Gone => Reply::unavailable(),
        }
    }

    fn may_follow(&self, actor: &Actor) -> MayFollow {
        FeatureServer::may_follow(&self.mail, actor)
    }

    async fn snapshot(&self) -> SnapshotResult<MyMail> {
        FeatureServer::snapshot(&self.mail).await
    }

    fn publisher(&self) -> &Publisher<MyMailChange> {
        FeatureServer::publisher(&self.mail)
    }

    fn followers_changed(&self, followers: usize) {
        FeatureServer::followers_changed(&self.mail, followers);
    }
}

/// A daemon with one change in a workspace, whose file has two lines.
struct Daemon {
    dir: TempDir,
    mail: Arc<Mutex<Is>>,
    asked: Arc<Mutex<Vec<Send>>>,
    _server: ControlServer,
}

impl Daemon {
    fn start() -> Self {
        Self::start_where_the_agent(AgentRuns::Yes)
    }

    fn start_where_the_agent(runs: AgentRuns) -> Self {
        let dir = TempDir::new().unwrap();
        let mut row = row_on_the_branch("one");
        row.full_title = Some(WORKSPACE.to_owned());
        row.attachments.push(Attachment::Session {
            id: AGENT.into(),
            name: "widgets/one/claude".to_owned(),
        });
        let rows = MemoryRows::new(stated(vec![row]));
        let feed = MemoryFeed::new(forge(), [pull_request()]);
        let clones = MemoryClones::new([held_head()]);
        let text = FileAtHead::Text("notes\nand more\n".to_owned());
        clones.hold_file(&widgets(), &pull_request().head_commit, "NOTES.md", text);
        let memory = Memory {
            row_sources: BTreeMap::from([(SourceId::new("rows"), Titled::new("Rows", rows))]),
            forges: BTreeMap::from([(forge(), Titled::new("Example", feed))]),
            clones,
            stores: MemoryStores::new(),
        };
        let run = RunId::from_random_bits(FIRST_RUN);
        let (review, _events) = ReviewServer::start(memory, run, LONGEST_MESSAGE);
        let mark = MailMark::new("7f3a9c").unwrap();
        let (mail, _events) = WalkieTalkieServer::start(Mail::default(), OneAgent(runs), mark, run);
        let is = Arc::new(Mutex::new(Is::There));
        let asked = Arc::default();
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.prove_with(ByAddress);
        plane.mount(review.clone()).unwrap();
        plane.mount_subject(review.inboxes()).unwrap();
        plane.mount_subject(review).unwrap();
        plane.mount_subject(mail.clone()).unwrap();
        let that_goes = MailThatGoes {
            mail,
            is: Arc::clone(&is),
            asked: Arc::clone(&asked),
        };
        plane.mount(that_goes).unwrap();
        let listener = UnixListener::bind(dir.path().join("daemon.sock")).unwrap();
        Self {
            _server: ControlServer::start(plane, listener),
            mail: is,
            asked,
            dir,
        }
    }

    fn mail_is(&self, is: Is) {
        *self.mail.lock().unwrap() = is;
    }

    /// What the agent in the workspace asks over.
    fn as_the_agent(&self) -> ControlClient {
        let configuration = ControlClientConfiguration {
            token: Some(Token::new(AGENT).unwrap()),
            ..ControlClientConfiguration::new(self.dir.path().join("daemon.sock"))
        };
        ControlClient::new(configuration).unwrap()
    }

    /// The mail that the agent has not read, and reads now.
    async fn the_agent_reads(&self, request: &str) -> Vec<Message> {
        let check = Check {
            request: request.to_owned(),
            replies_to: None,
            then: Then::MarkRead,
            characters: LONGEST_MESSAGE,
        };
        let mail = WalkieTalkieClient::new(self.as_the_agent());
        mail.check(&check).await.unwrap().unwrap().messages
    }

    /// An app that shows the files of the change.
    async fn app(&self) -> App {
        let mut app = App::open(&self.dir.path().join("daemon.sock"));
        app.until(|view| matches!(view.change, ChangeView::Files(_)))
            .await;
        let style = DiffStyle::Unified;
        app.does(ChangeCommand::LayOut { style });
        app.presses("cmd-shift-d");
        app
    }
}

impl App {
    fn does(&mut self, command: ChangeCommand) {
        self.take(Input::Command(Command::Change(command)), nine());
    }

    fn presses(&mut self, key: &str) {
        let pressed = self.hq.key(key, nine());
        let Pressed::Runs(command) = pressed else {
            panic!("{key} does something, and not {pressed:?}");
        };
        self.take(Input::Command(command), nine());
    }

    /// Clicks on the row `row` of the code and presses `letter`, and waits until `not_sent` stamps are there to be sent.
    async fn stamps(&mut self, row: usize, letter: &str, not_sent: usize) {
        let at = CodePoint {
            row,
            side: Side::Unified,
            column: 0,
        };
        let press = Press::Place;
        self.does(ChangeCommand::Press { at, press });
        self.does(ChangeCommand::Release);
        self.presses(letter);
        self.until(|view| view.stamps.not_sent == not_sent).await;
    }

    /// Waits until the stamps of the open list stand like that.
    async fn until_they_stand(&mut self, stand: &[(u32, RowStands)]) {
        self.until(|view| in_the_list(view) == stand).await;
    }
}

/// The number of each stamp in the open list, with how it stands.
fn in_the_list(view: &View<'_>) -> Vec<(u32, RowStands)> {
    let list = view.stamps.list.as_ref().expect("the list is open");
    let rows = list.rows.iter().filter_map(|row| match row {
        ListRow::Stamp(row) => Some((row.number, row.stands.clone())),
        ListRow::Change(_) | ListRow::Resolved { .. } => None,
    });
    rows.collect()
}

/// The change that `message` has the agent name when it resolves a stamp: its repository and its branch.
fn change_in(message: &Message) -> (Repository, String) {
    const COMMAND: &str = "`komrade stamp resolve --change ";
    let (_, after) = message.body.as_str().split_once(COMMAND).unwrap();
    let (change, _) = after.split_once(" <number>`").unwrap();
    let (repository, branch) = change.split_once(':').unwrap();
    (repository.parse().unwrap(), branch.to_owned())
}

#[tokio::test]
async fn a_stamp_reaches_the_agent_of_the_workspace_and_the_list_says_who_resolved_it() {
    let daemon = Daemon::start();
    let mut app = daemon.app().await;
    app.stamps(1, "w", 1).await;
    app.stamps(2, "b", 2).await;
    assert_eq!(daemon.the_agent_reads("check-000001").await, []);

    app.presses("shift-t");
    app.does(ChangeCommand::InTheList(ListCommand::Toggle));
    app.until_they_stand(&[(1, RowStands::Sent), (2, RowStands::Sent)])
        .await;
    let read = daemon.the_agent_reads("check-000002").await;
    let [message] = &read[..] else {
        panic!("one message for the change, and not {}", read.len());
    };
    assert_eq!(message.to.to_string(), WORKSPACE);
    assert_eq!(message.from.to_string(), "tom");
    let subject = message.subject.as_ref().expect("a subject").as_str();
    assert!(subject.starts_with("2 stamps on widgets#1"), "{subject}");
    let body = message.body.as_str();
    let first = body.find("1. WHY?  NOTES.md, line 1").expect("the first");
    let second = body.find("2. BAD  NOTES.md, line 2").expect("the second");
    assert!(body[first..second].contains("| notes\n"));
    assert!(body[second..].contains("| and more\n"));

    let (repository, branch) = change_in(message);
    let resolve = ResolveThread {
        repository,
        branch,
        named: NamedThread::Comment(2),
    };
    let review = ReviewClient::new(daemon.as_the_agent());
    review.resolve_thread(resolve).await.unwrap().unwrap();
    app.until_they_stand(&[(1, RowStands::Sent)]).await;
    // The line that has what is resolved is after it.
    app.does(ChangeCommand::InTheList(ListCommand::Next));
    app.does(ChangeCommand::InTheList(ListCommand::Choose));
    let by_the_agent = RowStands::ResolvedBy(Some("claude".to_owned()));
    app.until_they_stand(&[(1, RowStands::Sent), (2, by_the_agent)])
        .await;
}

#[tokio::test]
async fn a_stamp_to_a_session_whose_agent_exited_is_sent_and_i_am_told() {
    let daemon = Daemon::start_where_the_agent(AgentRuns::No);
    let mut app = daemon.app().await;
    app.stamps(1, "w", 1).await;

    app.presses("shift-t");

    let no_agent = |view: &View<'_>| {
        let mut toasts = view.toasts.iter().map(|it| &it.toast);
        toasts.any(|it| it.title == "No agent reads them now" && it.reason.contains(AGENT))
    };
    app.until(no_agent).await;
    app.until(|view| view.stamps.not_sent == 0).await;
    assert_eq!(daemon.the_agent_reads("check-000001").await.len(), 1);
}

/// The mail goes when it was asked to send, and the app is quit before it is back.
async fn arrives_once_though_the_mail_is(is: Is) {
    let daemon = Daemon::start();
    let mut app = daemon.app().await;
    app.stamps(1, "w", 1).await;
    daemon.mail_is(is);
    app.presses("shift-t");
    app.until(|view| {
        let mut toasts = view.toasts.iter();
        toasts.any(|it| it.toast.title == "It may have been sent")
    })
    .await;
    app.does(ChangeCommand::InTheList(ListCommand::Toggle));
    app.until_they_stand(&[(1, RowStands::OnItsWay)]).await;
    drop(app);

    let mut app = daemon.app().await;
    app.does(ChangeCommand::InTheList(ListCommand::Toggle));
    app.until_they_stand(&[(1, RowStands::OnItsWay)]).await;
    daemon.mail_is(Is::There);
    app.does(ChangeCommand::InTheList(ListCommand::Toggle));
    app.stamps(2, "b", 1).await;
    app.presses("shift-t");
    app.does(ChangeCommand::InTheList(ListCommand::Toggle));
    app.until_they_stand(&[(1, RowStands::Sent), (2, RowStands::Sent)])
        .await;

    let asked = daemon.asked.lock().unwrap().clone();
    let [first, again, later] = &asked[..] else {
        panic!(
            "the first again, and then the second, and not {} times",
            asked.len()
        );
    };
    assert!(
        again == first,
        "the same request, address, subject and body"
    );
    assert_ne!(later.request, first.request);

    let read = daemon.the_agent_reads("check-000001").await;
    let subjects = read.iter().map(|it| it.subject.as_ref().unwrap().as_str());
    let subjects: Vec<&str> = subjects.collect();
    assert_eq!(read.len(), 2, "each stamp once: {subjects:?}");
    assert!(read[0].body.as_str().contains("1. WHY?"));
    assert!(read[1].body.as_str().contains("2. BAD"));
}

#[tokio::test]
async fn a_stamp_whose_mail_was_sent_without_an_answer_arrives_once() {
    arrives_once_though_the_mail_is(Is::GoneBeforeItAnswers).await;
}

#[tokio::test]
async fn a_stamp_goes_once_the_mail_is_back() {
    arrives_once_though_the_mail_is(Is::Gone).await;
}

#[tokio::test]
async fn a_review_that_i_finish_is_kept_with_my_words_and_the_stamps_go_to_the_agent() {
    let daemon = Daemon::start();
    let mut app = daemon.app().await;
    app.stamps(1, "w", 1).await;
    app.stamps(2, "b", 2).await;
    app.presses("shift-r");
    app.presses("r");
    let words = WrittenText::new("The name first, please.");
    let typed = FinishingCommand::WordsTyped { words };
    app.does(ChangeCommand::Finishing(typed));
    app.presses("enter");
    app.until(|view| view.finishing.is_none() && view.stamps.not_sent == 0)
        .await;
    app.presses("shift-r");
    app.until(|view| {
        view.finishing
            .as_ref()
            .is_some_and(|it| it.before.is_some())
    })
    .await;
    app.presses("escape");
    app.does(ChangeCommand::InTheList(ListCommand::Toggle));
    app.until_they_stand(&[(1, RowStands::Sent), (2, RowStands::Sent)])
        .await;

    let read = daemon.the_agent_reads("check-000001").await;
    let [message] = &read[..] else {
        panic!("one message for the change, and not {}", read.len());
    };
    let (repository, branch) = change_in(message);
    let me = ControlClientConfiguration::new(daemon.dir.path().join("daemon.sock"));
    let review = ReviewClient::new(ControlClient::new(me).unwrap());
    let read = ReviewAsText {
        repository,
        branch,
        review: Some(1),
    };
    let text = review.review_as_text(read).await.unwrap().unwrap();
    let text = text.as_str();
    assert!(text.contains("I request changes."), "{text}");
    assert!(text.contains("The name first, please."), "{text}");
    assert!(text.contains("| notes"), "the stamps are of it: {text}");
}
