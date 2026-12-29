//! The questions on a control server of their own, asked and answered through their client, as a hook and the CLI do.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use komrade_control_api::{Actor, RunId, StreamMessage, Token};
use komrade_control_client::{ControlClient, ControlClientConfiguration};
use komrade_control_server::{
    ControlPlane, ControlServer, ControlServerConfiguration, FeatureServer, NotProven, Proofs,
};
use komrade_kernel::QuestionId;
use komrade_questions::{
    Asker, Askers, AskersError, InTerminal, QuestionsConfig, QuestionsEvent, SeenInTerminals,
    StandsStillOn, StillAsks,
};
use komrade_questions_client::{
    Answer, AnswerError, AnsweredWhere, Ask, Asked, Choice, DialogEnded, DialogOpened, EndedWith,
    How, Part, PartGiven, Pick, QuestionText, QuestionsChange, QuestionsClient, Speaker, Terminals,
    Waited,
};
use komrade_questions_server::{QuestionsEvents, QuestionsServer};
use tempfile::TempDir;
use tokio::net::UnixListener;

const RUN: RunId = RunId::from_random_bits(7);
const API: &str = "a1b2c3d4.5f0c";
const FREE: &str = "b2c3d4e5.6a1d";

struct TwoSessions;

impl Proofs for TwoSessions {
    async fn prove(&self, token: Token) -> Result<Actor, NotProven> {
        let (id, address) = match token.reveal() {
            API => (
                "a1b2c3d4",
                Some("claude@kp/api".parse().expect("an address")),
            ),
            FREE => ("b2c3d4e5", None),
            _ => {
                return Err(NotProven {
                    reason: "no such session".to_owned(),
                });
            }
        };
        Ok(Actor::Session {
            id: id.into(),
            address,
        })
    }

    async fn who_runs(&self, _: u32) -> Result<Option<Actor>, NotProven> {
        Ok(None)
    }
}

/// The agent of a session runs the test. It has a token, and does not show it.
struct RunByAnAgent;

impl Proofs for RunByAnAgent {
    async fn prove(&self, token: Token) -> Result<Actor, NotProven> {
        TwoSessions.prove(token).await
    }

    async fn who_runs(&self, process: u32) -> Result<Option<Actor>, NotProven> {
        assert_eq!(process, std::process::id());
        self.prove(Token::new(API).expect("a token"))
            .await
            .map(Some)
    }
}

/// It cannot be told whose child anybody is.
struct RunByNobodyKnown;

impl Proofs for RunByNobodyKnown {
    async fn prove(&self, token: Token) -> Result<Actor, NotProven> {
        TwoSessions.prove(token).await
    }

    async fn who_runs(&self, _: u32) -> Result<Option<Actor>, NotProven> {
        Err(NotProven {
            reason: "the processes cannot be listed".to_owned(),
        })
    }
}

/// What the agents do, as a test says.
#[derive(Clone)]
struct Said(Arc<Mutex<(StillAsks, Vec<InTerminal>)>>);

impl Askers for Said {
    async fn still_asks(&self, _: &Asker) -> StillAsks {
        self.0.lock().expect("not poisoned").0
    }

    async fn in_terminals(&self) -> Result<SeenInTerminals, AskersError> {
        Ok(SeenInTerminals {
            all: self.0.lock().expect("not poisoned").1.clone(),
            ..SeenInTerminals::default()
        })
    }
}

struct Served {
    said: Said,
    questions: QuestionsServer,
    events: QuestionsEvents,
    socket: PathBuf,
    _server: ControlServer,
    _dir: TempDir,
}

impl Served {
    fn start() -> Self {
        Self::proven_by(TwoSessions)
    }

    fn proven_by(proofs: impl Proofs) -> Self {
        let config = QuestionsConfig {
            look_while_open: Duration::from_millis(20),
            look_every: Duration::from_millis(20),
            ..QuestionsConfig::default()
        };
        Self::with(proofs, config)
    }

    fn with(proofs: impl Proofs, config: QuestionsConfig) -> Self {
        let said = Said(Arc::new(Mutex::new((StillAsks::NotKnown, Vec::new()))));
        let (questions, events) = QuestionsServer::start(said.clone(), config, RUN);
        let dir = TempDir::new().expect("a temporary directory");
        let socket = dir.path().join("daemon.sock");
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.prove_with(proofs);
        plane.mount(questions.clone()).expect("mounted");
        let listener = UnixListener::bind(&socket).expect("bound");
        Self {
            said,
            questions,
            events,
            socket,
            _server: ControlServer::start(plane, listener),
            _dir: dir,
        }
    }

    fn me(&self) -> QuestionsClient {
        self.client(None)
    }

    fn session(&self, token: &str) -> QuestionsClient {
        self.client(Some(Token::new(token).expect("a token")))
    }

    fn client(&self, token: Option<Token>) -> QuestionsClient {
        let configuration = ControlClientConfiguration {
            token,
            ..ControlClientConfiguration::new(&self.socket)
        };
        QuestionsClient::new(ControlClient::new(configuration).expect("a client"))
    }
}

fn id() -> QuestionId {
    "q-4k2m9x7ab8c1d5e0f3g6h2j9k4m7n1p8".parse().expect("an ID")
}

fn parts() -> Vec<Part> {
    let choice = |answer| Choice {
        answer: QuestionText::new(answer),
        leads_to: None,
    };
    vec![Part {
        text: QuestionText::new("Which colour?"),
        title: None,
        choices: vec![choice("Red"), choice("Blue")],
        recommends: None,
        pick: Pick::One,
        is_cut: false,
    }]
}

fn speaker(order: u64) -> Speaker {
    Speaker {
        run: "one".to_owned(),
        process: Some(100),
        helper: None,
        prompt: None,
        order,
    }
}

fn ask() -> Ask {
    Ask {
        id: id(),
        speaker: speaker(10),
        asked: Asked::Choice { parts: parts() },
        asked_at: "2026-06-25T13:58:02Z".parse().expect("a moment"),
        answered: AnsweredWhere::Here,
    }
}

/// The dialog of [`ask`], which waits.
fn opened() -> DialogOpened {
    DialogOpened {
        speaker: speaker(11),
        parts: parts(),
    }
}

fn number(answer: usize) -> Vec<PartGiven> {
    vec![PartGiven {
        answers: [answer].into(),
        words: None,
    }]
}

fn answer(number_of_it: usize) -> Answer {
    Answer {
        id: id(),
        given: number(number_of_it),
    }
}

#[tokio::test]
async fn my_answer_reaches_who_waits_for_it_and_is_over_once_its_dialog_ended() {
    let mut served = Served::start();
    let agent = served.session(API);
    agent.ask(ask()).await.unwrap().unwrap();
    let opened = agent.dialog_opened(opened()).await.unwrap().unwrap();
    assert_eq!(opened.question, Some(id()));

    let list = served.me().list().await.unwrap();
    let asker = &list.questions[0].question.asker;
    let address = asker.address.as_ref().map(ToString::to_string);
    assert_eq!(address.as_deref(), Some("claude@kp/api"));

    let waits = tokio::spawn(async move { agent.wait_for_answer(id()).await });
    let answered = served.me().answer(answer(2)).await.unwrap().unwrap();
    assert_eq!(answered.sent.map(|it| it.given), Some(number(2)));
    let waited = waits.await.unwrap().unwrap().unwrap();
    assert_eq!(waited, Waited::Answered { given: number(2) });

    let ended = DialogEnded {
        id: id(),
        speaker: speaker(20),
        ended: EndedWith::Answer {
            reads: vec![number(2)],
        },
    };
    let agent = served.session(API);
    agent.dialog_ended(ended).await.unwrap().unwrap();
    let list = served.me().list().await.unwrap();
    assert_eq!(list.questions, []);
    assert_eq!(list.over(&id()).map(|it| &it.how), Some(&How::Answered));

    let session = "a1b2c3d4".into();
    let expected = [
        QuestionsEvent::QuestionAsked {
            id: id(),
            session: Clone::clone(&session),
        },
        QuestionsEvent::QuestionAnswered {
            id: id(),
            session: Clone::clone(&session),
        },
        QuestionsEvent::QuestionOver { id: id(), session },
    ];
    for expected in expected {
        assert_eq!(served.events.next().await, Some(expected));
    }
}

#[tokio::test]
async fn words_in_its_terminal_that_are_too_long_are_an_answer_that_is_not_known() {
    let served = Served::start();
    let agent = served.session(API);
    agent.ask(ask()).await.unwrap().unwrap();
    let long = PartGiven {
        answers: [].into(),
        words: Some(QuestionText::new("a".repeat(8_001))),
    };
    let ended = DialogEnded {
        id: id(),
        speaker: speaker(20),
        ended: EndedWith::Answer {
            reads: vec![vec![long]],
        },
    };
    agent.dialog_ended(ended).await.unwrap().unwrap();
    let list = served.me().list().await.unwrap();
    let expected = How::InItsTerminal { given: None };
    assert_eq!(list.over(&id()).map(|it| &it.how), Some(&expected));
}

#[tokio::test]
async fn an_agent_neither_answers_nor_sees_what_another_asks() {
    let served = Served::start();
    let agent = served.session(API);
    agent.ask(ask()).await.unwrap().unwrap();

    let refused = agent.answer(answer(1)).await.unwrap();
    assert_eq!(refused, Err(AnswerError::NotYours));
    assert!(agent.list().await.is_err());
    let waited = served.session(FREE).wait_for_answer(id()).await;
    assert_eq!(waited.unwrap(), Ok(Waited::NotKnown));
    // It is still there, for me.
    assert_eq!(served.me().list().await.unwrap().questions.len(), 1);
}

#[tokio::test]
async fn an_agent_that_leaves_its_token_out_is_not_me() {
    let served = Served::proven_by(RunByAnAgent);
    let agent = served.session(API);
    agent.ask(ask()).await.unwrap().unwrap();
    agent.dialog_opened(opened()).await.unwrap().unwrap();
    let refused = served.me().answer(answer(1)).await.unwrap();
    assert_eq!(refused, Err(AnswerError::NotYours));
    assert!(served.me().list().await.is_err());

    let served = Served::proven_by(RunByNobodyKnown);
    let agent = served.session(API);
    agent.ask(ask()).await.unwrap().unwrap();
    assert!(served.me().answer(answer(1)).await.is_err());
}

#[tokio::test]
async fn a_question_leaves_once_its_agent_went_on_and_stays_while_that_is_not_known() {
    let served = Served::start();
    let agent = served.session(API);
    agent.ask(ask()).await.unwrap().unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(served.me().list().await.unwrap().questions.len(), 1);

    let mut stream = served.me().follow().await.unwrap();
    served.said.0.lock().unwrap().0 = StillAsks::WentOn;
    let over = loop {
        if let StreamMessage::Change(change) = stream.next().await.unwrap()
            && let QuestionsChange::QuestionLeft { over } = change.change
        {
            break over;
        }
    };
    assert_eq!(over.how, How::NotKnown);
    let waited = agent.wait_for_answer(id()).await.unwrap();
    assert_eq!(waited, Ok(Waited::Over));
}

fn waits_for_a_permission() -> InTerminal {
    InTerminal {
        session: "b2c3d4e5".into(),
        address: None,
        helper: None,
        on: StandsStillOn::Permission,
        since: "2026-06-25T13:58:02Z".parse().unwrap(),
    }
}

#[tokio::test]
async fn whoever_asks_once_is_told_who_stands_still_now() {
    let served = Served::start();
    served.said.0.lock().unwrap().1 = vec![waits_for_a_permission()];
    // The first request there is, and it waits for no change.
    let list = served.me().list().await.unwrap();
    assert_eq!(list.in_terminals[0].asker.session, "b2c3d4e5".into());
    assert_eq!(list.terminals, Terminals::Known);
    assert_eq!(list.questions, []);

    served.said.0.lock().unwrap().1.clear();
    assert_eq!(served.me().list().await.unwrap().in_terminals, []);
}

#[tokio::test]
async fn a_follower_is_told_who_stands_still_once_the_host_says_that_the_agents_changed() {
    let served = Served::with(
        TwoSessions,
        QuestionsConfig {
            look_every: Duration::from_secs(3_600),
            ..QuestionsConfig::default()
        },
    );
    let mut stream = served.me().follow().await.unwrap();
    let limit = Duration::from_secs(10);
    let first = tokio::time::timeout(limit, stream.next()).await;
    let StreamMessage::Snapshot(first) = first.unwrap().unwrap() else {
        panic!("a stream begins with the whole list");
    };
    assert_eq!(first.state.in_terminals, []);

    served.said.0.lock().unwrap().1 = vec![waits_for_a_permission()];
    served.questions.agents_changed();

    let told = async {
        loop {
            if let StreamMessage::Change(change) = stream.next().await.unwrap()
                && let QuestionsChange::InTerminalsChanged { in_terminals, .. } = change.change
                && !in_terminals.is_empty()
            {
                return in_terminals;
            }
        }
    };
    let told = tokio::time::timeout(limit, told).await.unwrap();
    assert_eq!(told[0].asker.session, "b2c3d4e5".into());
}

/// Nobody can say what the agents do.
struct NotKnown;

impl Askers for NotKnown {
    async fn still_asks(&self, _: &Asker) -> StillAsks {
        StillAsks::NotKnown
    }

    async fn in_terminals(&self) -> Result<SeenInTerminals, AskersError> {
        Err(AskersError {
            reason: "the disk is away".to_owned(),
        })
    }
}

#[tokio::test]
async fn that_nobody_stands_still_is_not_said_when_it_is_not_known() {
    let (questions, _events) = QuestionsServer::start(NotKnown, QuestionsConfig::default(), RUN);
    let list = questions.snapshot().await.unwrap().state;
    assert_eq!(
        (list.in_terminals, list.terminals),
        (vec![], Terminals::NotKnown)
    );
}
