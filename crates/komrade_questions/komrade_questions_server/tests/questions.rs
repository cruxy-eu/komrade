//! The questions on a control server of their own, asked and answered through their client, as a hook and the CLI do.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use komrade_control_api::{Actor, RunId, StreamMessage, Token};
use komrade_control_client::{ControlClient, ControlClientConfiguration};
use komrade_control_server::{
    ControlPlane, ControlServer, ControlServerConfiguration, FeatureServer, NotProven, Proofs,
};
use komrade_kernel::{ItemNumber, QuestionId, SessionAddress, SessionId};
use komrade_questions::{
    AgentStart, Asker, Askers, AskersError, Couriers, InTerminal, KeptQuestion, Letter, LetterId,
    Mailed, MemoryQuestionStore, Parts, QuestionRef, QuestionStore, QuestionsConfig,
    QuestionsEvent, Reaches, SeenInTerminals, StandsStillOn, StillAsks, WantsToRun,
};
use komrade_questions_client::{
    Answer, AnswerError, Answered, AnsweredWhere, Ask, Asked, AskedCode, Choice, CodeFrom,
    CodeLines, CodePiece, CodePlace, CodeShown, DeleteQuestionError, DialogEnded, DialogOpened,
    EndedWith, Facts, How, Keeping, LeftDialog, OneQuestion, OpenQuestions, Part, PartGiven, Pick,
    QuestionText, QuestionsChange, QuestionsClient, Reached, ReadLog, ReadLogError,
    ReadQuestionError, Speaker, Standing, Terminals, TookAnswerError, Waited,
};
use komrade_questions_server::{LeftIs, NoMail, QuestionsEvents, QuestionsServer};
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
                return Err(NotProven::DoesNotHold {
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
        Err(NotProven::NotKnown {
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

    async fn refs(&self, address: Option<&SessionAddress>) -> Vec<QuestionRef> {
        let pull_request = QuestionRef::PullRequest {
            repository: "github.com/acme/widgets".parse().unwrap(),
            number: ItemNumber::new(13).unwrap(),
        };
        address.map(|_| pull_request).into_iter().collect()
    }

    async fn in_terminals(&self) -> Result<SeenInTerminals, AskersError> {
        Ok(SeenInTerminals {
            all: self.0.lock().expect("not poisoned").1.clone(),
            ..SeenInTerminals::default()
        })
    }
}

/// Brings every letter to the test.
struct Letterbox(tokio::sync::mpsc::UnboundedSender<(String, Letter)>);

impl Couriers for Letterbox {
    async fn mail(&self, session: &SessionId, _: &LetterId, letter: &Letter) -> Mailed {
        let sent = self.0.send((session.to_string(), letter.clone()));
        sent.map_or(Mailed::NotSent, |()| Mailed::Sent)
    }

    async fn reaches(&self, session: &SessionId) -> Reaches {
        match session.as_str() {
            "a1b2c3d4" => Reaches::ItsMailbox,
            _ => Reaches::NoMailbox,
        }
    }
}

struct Served {
    brought: tokio::sync::mpsc::UnboundedReceiver<(String, Letter)>,
    said: Said,
    questions: QuestionsServer,
    events: QuestionsEvents,
    socket: PathBuf,
    _server: ControlServer,
    _dir: TempDir,
}

impl Served {
    async fn start() -> Self {
        Self::over(MemoryQuestionStore::new()).await
    }

    /// With what `store` keeps.
    async fn over(store: MemoryQuestionStore) -> Self {
        Self::with(TwoSessions, Self::config(), store).await
    }

    async fn proven_by(proofs: impl Proofs) -> Self {
        Self::with(proofs, Self::config(), MemoryQuestionStore::new()).await
    }

    fn config() -> QuestionsConfig {
        QuestionsConfig {
            look_while_open: Duration::from_millis(20),
            look_every: Duration::from_millis(20),
            ..QuestionsConfig::default()
        }
    }

    async fn with(
        proofs: impl Proofs,
        config: QuestionsConfig,
        store: MemoryQuestionStore,
    ) -> Self {
        let said = Said(Arc::new(Mutex::new((StillAsks::NotKnown, Vec::new()))));
        let (letters, brought) = tokio::sync::mpsc::unbounded_channel();
        let started =
            QuestionsServer::start(said.clone(), Letterbox(letters), store, config, RUN).await;
        let (questions, events) = started.expect("the questions start");
        let dir = TempDir::new().expect("a temporary directory");
        let socket = dir.path().join("daemon.sock");
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.prove_with(proofs);
        plane.mount(questions.clone()).expect("mounted");
        let listener = UnixListener::bind(&socket).expect("bound");
        Self {
            said,
            brought,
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

    /// My list, once `is_so` of it.
    async fn list_once(&self, is_so: impl Fn(&OpenQuestions) -> bool) -> OpenQuestions {
        let wait = async {
            loop {
                let list = self.me().list().await.expect("a list");
                if is_so(&list) {
                    return list;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let list = tokio::time::timeout(Duration::from_secs(20), wait).await;
        list.expect("it never was so")
    }

    /// An agent that asked, and whose dialog waits.
    async fn asked(&self) -> QuestionsClient {
        let agent = self.session(API);
        agent.ask(ask()).await.unwrap().unwrap();
        let has = agent.dialog_opened(opened()).await.unwrap().unwrap();
        assert_eq!(has.question, Some(id()));
        agent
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
        background: None,
        choices: vec![choice("Red"), choice("Blue")],
        advice: None,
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
        standing: Standing::StandsStill,
        asked: Asked::Choice { parts: parts() },
        facts: Facts::default(),
        code: vec![],
        asked_at: "2026-06-25T13:58:02Z".parse().expect("a moment"),
        answered: AnsweredWhere::Here,
        ticket: None,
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
        instead_of: None,
    }
}

#[tokio::test]
async fn my_answer_reaches_who_waits_for_it_and_is_over_once_its_dialog_ended() {
    let mut served = Served::start().await;
    let agent = served.session(API);
    agent.ask(ask()).await.unwrap().unwrap();
    let opened = agent.dialog_opened(opened()).await.unwrap().unwrap();
    assert_eq!(opened.question, Some(id()));

    let list = served.me().list().await.unwrap();
    let asker = &list.questions[0].question.asker;
    let address = asker.address.as_ref().map(ToString::to_string);
    assert_eq!(address.as_deref(), Some("claude@kp/api"));
    let pull_request = komrade_questions_client::QuestionRef::PullRequest {
        repository: "github.com/acme/widgets".parse().unwrap(),
        number: ItemNumber::new(13).unwrap(),
    };
    let refers = |it: &OpenQuestions| it.questions[0].question.refs == [pull_request.clone()];
    served.list_once(refers).await;

    let waits = tokio::spawn(async move { agent.wait_for_answer(id()).await });
    let answered = served.me().answer(answer(2)).await.unwrap().unwrap();
    let Answered::Open { question } = answered else {
        panic!("it is not over")
    };
    assert_eq!(question.sent.map(|it| it.given), Some(number(2)));
    let waited = waits.await.unwrap().unwrap().unwrap();
    assert_eq!(waited, Waited::Answered { given: number(2) });

    let ended = DialogEnded {
        id: id(),
        speaker: speaker(20),
        at: Utc::now(),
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
async fn another_answer_reaches_the_session_of_a_dialog_that_ended_as_mail() {
    let mut served = Served::start().await;
    let agent = served.session(API);
    agent.ask(ask()).await.unwrap().unwrap();
    agent.dialog_opened(opened()).await.unwrap().unwrap();
    let answered = served.me().answer(answer(2)).await.unwrap().unwrap();
    let Answered::Open { question } = answered else {
        panic!("it is not over")
    };
    let first = question.sent.expect("I answered").at;
    agent.wait_for_answer(id()).await.unwrap().unwrap();
    let ended = DialogEnded {
        id: id(),
        speaker: speaker(20),
        at: Utc::now(),
        ended: EndedWith::Answer {
            reads: vec![number(2)],
        },
    };
    agent.dialog_ended(ended).await.unwrap().unwrap();

    let instead_of = |at| Answer {
        instead_of: Some(at),
        ..answer(1)
    };
    let changed = served.me().answer(instead_of(first)).await.unwrap();
    let Ok(Answered::Changed { over }) = changed else {
        panic!("{changed:?}")
    };
    assert_eq!(over.last_answer().map(|it| &it.given), Some(&number(1)));
    let (session, letter) = served.brought.recv().await.expect("a letter");
    assert_eq!(session, "a1b2c3d4");
    assert!(letter.body().contains("does not count any more"));
    let has_it = |list: &OpenQuestions| {
        let over = list.over(&id());
        over.is_some_and(|it| it.changes[0].reached == Reached::ItsSession)
    };
    served.list_once(has_it).await;

    let late = served.me().answer(instead_of(first)).await.unwrap();
    assert!(matches!(late, Err(AnswerError::NotTheLast { .. })));
}

/// As `komrade ask` asks it.
fn ask_and_work_on() -> Ask {
    Ask {
        standing: Standing::WorksOn,
        ..ask()
    }
}

#[tokio::test]
async fn an_answer_that_a_command_took_ends_the_question_of_an_agent_that_works_on() {
    let served = Served::start().await;
    let agent = served.session(API);
    agent.ask(ask_and_work_on()).await.unwrap().unwrap();
    served.me().answer(answer(2)).await.unwrap().unwrap();
    let waited = agent.wait_for_answer(id()).await.unwrap().unwrap();
    assert_eq!(waited, Waited::Answered { given: number(2) });
    assert_eq!(served.me().list().await.unwrap().questions.len(), 1);

    let found = agent.find_question("q-4k2m".to_owned()).await.unwrap();
    let found: Vec<_> = found
        .unwrap()
        .questions
        .into_iter()
        .map(|it| it.id)
        .collect();
    assert_eq!(found, [id()]);
    let another = served.session(FREE);
    let found = another.find_question("q-4k2m".to_owned()).await.unwrap();
    assert_eq!(found.unwrap().questions, []);
    agent.took_answer(id()).await.unwrap().unwrap();
    let list = served.me().list().await.unwrap();
    assert_eq!(list.questions, []);
    assert_eq!(list.over(&id()).map(|it| &it.how), Some(&How::Answered));
    let refused = served.me().took_answer(id()).await.unwrap();
    assert_eq!(refused, Err(TookAnswerError::NoSession));
}

#[tokio::test]
async fn a_text_that_is_too_long_is_cut_in_a_dialog_and_refused_from_a_command() {
    let served = Served::start().await;
    let agent = served.session(API);
    let mut parts = parts();
    parts[0].background = Some(QuestionText::new("a".repeat(8_001)));
    let asked = Asked::Choice { parts };
    let too_long = Ask {
        asked: asked.clone(),
        ..ask_and_work_on()
    };
    let refused = agent.ask(too_long).await.unwrap().unwrap_err().to_string();
    let says = "the body is at most 8000 characters, and this one has 8001";
    assert!(refused.contains(says), "{refused}");
    assert_eq!(served.me().list().await.unwrap().questions, []);

    agent.ask(Ask { asked, ..ask() }).await.unwrap().unwrap();
}

fn code(lines: &[&str]) -> AskedCode {
    AskedCode {
        place: CodePlace {
            repository: None,
            path: "src/sync.rs".to_owned(),
            from: CodeFrom::NotCommitted,
            first: 88.try_into().unwrap(),
        },
        lines: lines.iter().copied().map(QuestionText::new).collect(),
    }
}

#[tokio::test]
async fn the_lines_of_a_question_that_ended_are_told_only_when_it_is_read_by_itself() {
    let store = MemoryQuestionStore::new();
    let served = Served::over(store.clone()).await;
    let (me, agent) = (served.me(), served.session(API));
    let asked = code(&["fn a() {", "\u{202e}}"]);
    let place = asked.place.clone();
    let ask = Ask {
        code: vec![asked],
        ..ask_and_work_on()
    };
    agent.ask(ask).await.unwrap().unwrap();

    let whole = [CodePiece {
        place: place.clone(),
        lines: CodeLines::Here {
            text: vec![QuestionText::new("fn a() {"), QuestionText::new("}")],
            shown: CodeShown::Cleaned,
        },
    }];
    let its_place = [CodePiece {
        place,
        lines: CodeLines::LeftOut { count: 2 },
    }];
    let list = me.list().await.unwrap();
    assert_eq!(list.questions[0].question.code, whole);
    let found = agent.find_question("q-4k2m".to_owned()).await.unwrap();
    assert_eq!(found.unwrap().questions[0].code, its_place);

    me.answer(answer(2)).await.unwrap().unwrap();
    agent.wait_for_answer(id()).await.unwrap().unwrap();
    agent.took_answer(id()).await.unwrap().unwrap();
    let list = me.list().await.unwrap();
    let over = list.over(&id()).unwrap();
    assert_eq!(over.question.code, its_place);
    let Ok(OneQuestion::Over { over }) = me.read_question(id()).await.unwrap() else {
        panic!("it is over")
    };
    assert_eq!(over.question.code, whole);

    served.questions.stop(Duration::from_secs(20)).await;
    let config = QuestionsConfig {
        over_known: 0,
        ..Served::config()
    };
    let next = Served::with(TwoSessions, config, store).await;
    let me = next.me();
    assert!(!next.questions.knows(&id()));
    let page = me.read_log(ReadLog::default()).await.unwrap().unwrap();
    assert_eq!(page.questions[0].question.code, its_place);
    let Ok(OneQuestion::Over { over }) = me.read_question(id()).await.unwrap() else {
        panic!("it is in the log")
    };
    assert_eq!(over.question.code, whole);
}

#[tokio::test]
async fn code_that_is_too_much_or_cannot_be_named_is_refused_with_why() {
    let served = Served::start().await;
    let agent = served.session(API);
    let outside = AskedCode {
        place: CodePlace {
            path: "../secret.rs".to_owned(),
            ..code(&[]).place
        },
        lines: vec![QuestionText::new("a")],
    };
    let later = AskedCode {
        place: CodePlace {
            from: CodeFrom::Unknown,
            ..code(&[]).place
        },
        lines: vec![QuestionText::new("a")],
    };
    let refused = [
        (code(&["a"; 201]), "at most 200 lines, and this is 201"),
        (code(&[]), "at least one line"),
        (outside, "from the root of the repository"),
        (later, "does not know where its code was read"),
    ];
    for (code, why) in refused {
        let ask = Ask {
            code: vec![code],
            ..ask_and_work_on()
        };
        let error = agent.ask(ask).await.unwrap().unwrap_err().to_string();
        assert!(error.contains(why), "{error}");
        assert!(!error.contains("secret"), "{error}");
    }
    assert_eq!(served.me().list().await.unwrap().questions, []);
}

#[tokio::test]
async fn an_answer_that_no_command_waits_for_goes_out_as_mail_and_ends_the_question() {
    let config = QuestionsConfig {
        mailed_after: Duration::from_millis(20),
        ..Served::config()
    };
    let mut served = Served::with(TwoSessions, config, MemoryQuestionStore::new()).await;
    let agent = served.session(API);
    agent.ask(ask_and_work_on()).await.unwrap().unwrap();
    served.me().answer(answer(2)).await.unwrap().unwrap();

    let (session, letter) = served.brought.recv().await.unwrap();
    assert_eq!(session, "a1b2c3d4");
    assert!(letter.body().ends_with("2. Blue"), "{}", letter.body());
    served.list_once(|it| it.questions.is_empty()).await;
    // A command that comes too late is told the same.
    let waited = agent.wait_for_answer(id()).await.unwrap().unwrap();
    assert_eq!(waited, Waited::Answered { given: number(2) });
}

#[tokio::test]
async fn words_in_its_terminal_that_are_too_long_are_an_answer_that_is_not_known() {
    let served = Served::start().await;
    let agent = served.session(API);
    agent.ask(ask()).await.unwrap().unwrap();
    let long = PartGiven {
        answers: [].into(),
        words: Some(QuestionText::new("a".repeat(8_001))),
    };
    let ended = DialogEnded {
        id: id(),
        speaker: speaker(20),
        at: Utc::now(),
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
    let served = Served::start().await;
    let agent = served.session(API);
    agent.ask(ask()).await.unwrap().unwrap();

    let refused = agent.answer(answer(1)).await.unwrap();
    assert_eq!(refused, Err(AnswerError::NotYours));
    assert!(agent.list().await.is_err());
    let waited = served.session(FREE).wait_for_answer(id()).await;
    assert_eq!(waited.unwrap(), Ok(Waited::UnknownQuestion));
    // It is still there, for me.
    assert_eq!(served.me().list().await.unwrap().questions.len(), 1);
}

#[tokio::test]
async fn an_agent_that_leaves_its_token_out_is_not_me() {
    let served = Served::proven_by(RunByAnAgent).await;
    let agent = served.session(API);
    agent.ask(ask()).await.unwrap().unwrap();
    agent.dialog_opened(opened()).await.unwrap().unwrap();
    let refused = served.me().answer(answer(1)).await.unwrap();
    assert_eq!(refused, Err(AnswerError::NotYours));
    assert!(served.me().list().await.is_err());

    let served = Served::proven_by(RunByNobodyKnown).await;
    let agent = served.session(API);
    agent.ask(ask()).await.unwrap().unwrap();
    assert!(served.me().answer(answer(1)).await.is_err());
}

#[tokio::test]
async fn a_question_leaves_once_its_agent_went_on_and_stays_while_that_is_not_known() {
    let served = Served::start().await;
    let agent = served.session(API);
    agent.ask(ask()).await.unwrap().unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(served.me().list().await.unwrap().questions.len(), 1);

    let mut stream = served.me().follow().await.unwrap();
    // A question that is over before the stream says its first state leaves with no change.
    let StreamMessage::Snapshot(first) = stream.next().await.unwrap() else {
        panic!("a stream begins with a snapshot");
    };
    assert_eq!(first.state.questions.len(), 1);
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
        wants: WantsToRun::new("cargo test"),
        since: "2026-06-25T13:58:02Z".parse().unwrap(),
    }
}

#[tokio::test]
async fn whoever_asks_once_is_told_who_stands_still_now() {
    let served = Served::start().await;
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
        MemoryQuestionStore::new(),
    )
    .await;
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

    async fn refs(&self, _: Option<&SessionAddress>) -> Vec<QuestionRef> {
        Vec::new()
    }

    async fn in_terminals(&self) -> Result<SeenInTerminals, AskersError> {
        Err(AskersError {
            reason: "the disk is away".to_owned(),
        })
    }
}

#[tokio::test]
async fn that_nobody_stands_still_is_not_said_when_it_is_not_known() {
    let store = MemoryQuestionStore::new();
    let started =
        QuestionsServer::start(NotKnown, NoMail, store, QuestionsConfig::default(), RUN).await;
    let (questions, _events) = started.expect("the questions start");
    let list = questions.snapshot().await.unwrap().state;
    assert_eq!(
        (list.in_terminals, list.terminals),
        (vec![], Terminals::NotKnown)
    );
}

#[tokio::test]
async fn a_question_that_nobody_answered_is_there_after_a_restart_and_its_hook_waits_on() {
    let store = MemoryQuestionStore::new();
    let before = Served::over(store.clone()).await;
    before.session(API).ask(ask()).await.unwrap().unwrap();
    // What it refers to is found a moment after it was asked.
    let refers = |it: &OpenQuestions| !it.questions[0].question.refs.is_empty();
    let list = before.list_once(refers).await;
    before.questions.stop(Duration::from_secs(10)).await;
    drop(before);

    let served = Served::over(store).await;

    let again = served.me().list().await.unwrap();
    assert_eq!(again.questions[0].question, list.questions[0].question);
    let agent = served.session(API);
    let waits = tokio::spawn(async move { agent.wait_for_answer(id()).await });
    let waited_for = |it: &OpenQuestions| it.questions[0].answered == AnsweredWhere::Here;
    served.list_once(waited_for).await;
    served.me().answer(answer(2)).await.unwrap().unwrap();
    let waited = waits.await.unwrap().unwrap();
    assert_eq!(waited, Ok(Waited::Answered { given: number(2) }));
}

#[tokio::test]
async fn what_i_answered_is_there_for_the_hook_that_waits_on_after_a_restart() {
    let store = MemoryQuestionStore::new();
    let before = Served::over(store.clone()).await;
    before.asked().await;
    before.me().answer(answer(2)).await.unwrap().unwrap();
    drop(before);

    let served = Served::over(store).await;

    let list = served.me().list().await.unwrap();
    let sent = list.questions[0].sent.as_ref();
    assert_eq!(sent.map(|it| &it.given), Some(&number(2)));
    let agent = served.session(API);
    agent.ask(ask()).await.unwrap().unwrap();
    let waited = agent.wait_for_answer(id()).await.unwrap();
    assert_eq!(waited, Ok(Waited::Answered { given: number(2) }));
}

/// Whether nothing is in `kept` but one question with my answer.
fn is_answered(kept: &[KeptQuestion]) -> bool {
    matches!(kept, [KeptQuestion::Open { sent: Some(_), .. }])
}

#[tokio::test]
async fn a_store_that_fails_keeps_no_answer_from_its_agent_and_that_is_seen_until_it_works_again() {
    let store = MemoryQuestionStore::new();
    let served = Served::over(store.clone()).await;
    let agent = served.asked().await;
    store.fails("the disk is full");

    served.me().answer(answer(2)).await.unwrap().unwrap();

    let waited = agent.wait_for_answer(id()).await.unwrap();
    assert_eq!(waited, Ok(Waited::Answered { given: number(2) }));
    let list = served.me().list().await.unwrap();
    let reason = "the disk is full".to_owned();
    assert_eq!(list.keeping, Keeping::NotKept { reason });
    let unread = served.me().read_log(ReadLog::default()).await.unwrap();
    assert!(matches!(unread, Err(ReadLogError::NotRead { .. })));

    store.works_again();
    served.list_once(|it| it.keeping == Keeping::Kept).await;
    assert!(is_answered(&store.load(10).await.unwrap().questions));
}

#[tokio::test]
async fn what_waits_is_saved_as_the_daemon_stops() {
    let store = MemoryQuestionStore::new();
    let served = Served::over(store.clone()).await;
    served.asked().await;
    store.fails("the disk is full");
    served.me().answer(answer(2)).await.unwrap().unwrap();
    store.works_again();

    served.questions.stop(Duration::from_secs(10)).await;

    assert!(is_answered(&store.load(10).await.unwrap().questions));
}

#[tokio::test]
async fn an_open_question_that_cannot_be_read_is_on_the_list_as_that() {
    let store = MemoryQuestionStore::new();
    let before = Served::over(store.clone()).await;
    before.asked().await;
    before.questions.stop(Duration::from_secs(10)).await;
    drop(before);
    store.make_unreadable(id());

    let served = Served::over(store).await;

    let list = served.me().list().await.unwrap();
    assert_eq!((list.questions, list.unreadable), (vec![], vec![id()]));
}

#[tokio::test]
async fn questions_that_cannot_be_loaded_do_not_start() {
    let store = MemoryQuestionStore::new();
    store.fails("the disk is gone");
    let said = Said(Arc::new(Mutex::new((StillAsks::NotKnown, Vec::new()))));
    let started =
        QuestionsServer::start(said, NoMail, store, QuestionsConfig::default(), RUN).await;
    let error = started.err().expect("it does not start");
    assert_eq!(error.reason, "the disk is gone");
}

fn id_of(second: u8) -> QuestionId {
    format!("q-{second:032}").parse().expect("an ID")
}

/// A question that ended without an answer, `second` seconds after the first. I am shown all of them as the same.
fn over(second: u8) -> KeptQuestion {
    let part = komrade_questions::Part::new(
        "Shall I?",
        None,
        Vec::new(),
        None,
        komrade_questions::Pick::One,
    );
    let at = std::time::UNIX_EPOCH + Duration::from_secs(second.into());
    let question = komrade_questions::Question {
        id: id_of(second),
        asker: Asker {
            session: "a1b2c3d4".into(),
            start: AgentStart::new("one"),
            standing: komrade_questions::Standing::StandsStill,
            process: None,
            helper: None,
            prompt: None,
            order: 1,
        },
        address: None,
        refs: Vec::new(),
        asked: komrade_questions::Asked::Choice(Parts::new(vec![part]).expect("a question")),
        facts: komrade_questions::Facts::default(),
        code: None,
        asked_at: at.into(),
    };
    let ended = Some((komrade_questions::How::WentOn, at.into()));
    KeptQuestion::new(question, None, ended).expect("a question to keep")
}

#[tokio::test]
async fn the_log_is_read_in_parts_the_last_first_and_by_me_alone() {
    let store = MemoryQuestionStore::new();
    for second in 0..60 {
        store.save(&over(second)).await.unwrap();
    }
    let served = Served::over(store).await;
    let me = served.me();

    let first = me.read_log(ReadLog::default()).await.unwrap().unwrap();
    let ids = |page: &[komrade_questions_client::Over]| {
        let ids = page.iter().map(|it| it.question.id.clone());
        ids.collect::<Vec<_>>()
    };
    assert_eq!(first.questions.len(), 50);
    assert_eq!(ids(&first.questions[..2]), [id_of(59), id_of(58)]);
    let before = first.older;
    let last = me.read_log(ReadLog { before }).await.unwrap().unwrap();
    assert_eq!((last.questions.len(), last.older), (10, None));
    assert_eq!(ids(&last.questions[9..]), [id_of(0)]);

    let before = Some(id());
    let refused = me.read_log(ReadLog { before }).await.unwrap();
    assert_eq!(refused, Err(ReadLogError::NotInIt { id: id() }));
    let refused = served.session(API).read_log(ReadLog::default()).await;
    assert_eq!(refused.unwrap(), Err(ReadLogError::NotYours));
}

#[tokio::test]
async fn a_change_whose_letter_waits_goes_out_after_a_restart_also_when_others_ended_since() {
    let store = MemoryQuestionStore::new();
    let mut served = Served::over(store.clone()).await;
    // No letter is sent from here on.
    served.brought.close();
    let agent = served.asked().await;
    served.me().answer(answer(2)).await.unwrap().unwrap();
    let ended = DialogEnded {
        id: id(),
        speaker: speaker(20),
        at: Utc::now(),
        ended: EndedWith::Answer {
            reads: vec![number(2)],
        },
    };
    agent.dialog_ended(ended).await.unwrap().unwrap();
    let list = served.me().list().await.unwrap();
    let instead_of = list
        .over(&id())
        .and_then(|it| it.last_answer())
        .map(|it| it.at);
    let another = Answer {
        instead_of,
        ..answer(1)
    };
    served.me().answer(another).await.unwrap().unwrap();
    served.questions.stop(Duration::from_secs(20)).await;
    let KeptQuestion::Over(mut last) = over(5) else {
        panic!("it is over")
    };
    last.at = Utc::now();
    store.save(&KeptQuestion::Over(last)).await.unwrap();

    let config = QuestionsConfig {
        over_known: 1,
        ..Served::config()
    };
    let mut next = Served::with(TwoSessions, config, store).await;
    let brought = tokio::time::timeout(Duration::from_secs(20), next.brought.recv()).await;
    let (session, letter) = brought.expect("in time").expect("a letter");
    assert_eq!(session, "a1b2c3d4");
    assert!(letter.body().contains("does not count any more"));
}

#[tokio::test]
async fn a_question_that_ended_long_ago_is_read_by_its_id_and_takes_another_answer() {
    let store = MemoryQuestionStore::new();
    let served = Served::over(store.clone()).await;
    let agent = served.asked().await;
    let read = || async { served.me().read_question(id()).await.unwrap() };
    assert!(matches!(read().await, Ok(OneQuestion::Open { .. })));
    served.me().answer(answer(2)).await.unwrap().unwrap();
    let ended = DialogEnded {
        id: id(),
        speaker: speaker(20),
        at: Utc::now() - chrono::TimeDelta::days(9),
        ended: EndedWith::Answer {
            reads: vec![number(2)],
        },
    };
    agent.dialog_ended(ended).await.unwrap().unwrap();
    assert!(matches!(read().await, Ok(OneQuestion::Over { .. })));
    let refused = agent.read_question(id()).await.unwrap();
    assert_eq!(refused, Err(ReadQuestionError::NotYours));
    served.questions.stop(Duration::from_secs(20)).await;
    // The next daemon knows the one that ended last alone.
    let KeptQuestion::Over(mut last) = over(5) else {
        panic!("it is over")
    };
    last.at = Utc::now();
    store.save(&KeptQuestion::Over(last)).await.unwrap();

    let config = QuestionsConfig {
        over_known: 1,
        ..Served::config()
    };
    let mut next = Served::with(TwoSessions, config, store.clone()).await;
    assert!(!next.questions.knows(&id()));
    let read = next.me().read_question(id()).await.unwrap();
    let Ok(OneQuestion::Over { over }) = read else {
        panic!("{read:?}")
    };
    let instead_of = over.last_answer().map(|it| it.at);
    let another = Answer {
        instead_of,
        ..answer(1)
    };
    let changed = next.me().answer(another.clone()).await.unwrap();
    assert!(
        matches!(changed, Ok(Answered::Changed { .. })),
        "{changed:?}"
    );
    assert!(next.brought.recv().await.is_some(), "its session is told");

    let nobody = id_of(77);
    let read = next.me().read_question(nobody.clone()).await.unwrap();
    assert_eq!(
        read,
        Err(ReadQuestionError::NoSuchQuestion { id: nobody.clone() })
    );
    store.fails("the disk is full");
    let another = Answer {
        id: nobody,
        ..another
    };
    let not_read = next.me().answer(another).await.unwrap();
    assert!(matches!(not_read, Err(AnswerError::NotRead { .. })));
}

#[tokio::test]
async fn i_alone_delete_a_question_that_is_over_and_no_daemon_has_it_again() {
    let store = MemoryQuestionStore::new();
    let served = Served::over(store.clone()).await;
    let agent = served.asked().await;
    let refused = agent.delete_question(id()).await.unwrap();
    assert_eq!(refused, Err(DeleteQuestionError::NotYours));
    let open = served.me().delete_question(id()).await.unwrap();
    assert_eq!(open, Err(DeleteQuestionError::Open { id: id() }));
    let ended = DialogEnded {
        id: id(),
        speaker: speaker(20),
        at: Utc::now(),
        ended: EndedWith::Nothing,
    };
    agent.dialog_ended(ended).await.unwrap().unwrap();
    served.list_once(|it| it.over.len() == 1).await;

    store.fails("the disk is full");
    let failed = served.me().delete_question(id()).await.unwrap();
    let Err(DeleteQuestionError::NotYetForGood { reason, .. }) = failed else {
        panic!("{failed:?}")
    };
    assert_eq!(reason, "the disk is full");
    assert_eq!(served.me().list().await.unwrap().over, []);
    let read = served.me().read_question(id()).await.unwrap();
    let gone = Err(ReadQuestionError::NoSuchQuestion { id: id() });
    assert_eq!(read, gone);

    store.works_again();
    served.list_once(|it| it.keeping == Keeping::Kept).await;
    assert_eq!(served.me().delete_question(id()).await.unwrap(), Ok(()));
    served.questions.stop(Duration::from_secs(20)).await;

    let next = Served::over(store).await;
    let page = next.me().read_log(ReadLog::default()).await.unwrap();
    assert_eq!(page.unwrap().questions, []);
    let agent = next.session(API);
    agent.ask(ask()).await.unwrap().unwrap();
    let waited = agent.wait_for_answer(id()).await.unwrap().unwrap();
    assert_eq!(waited, Waited::Over);
    assert_eq!(next.me().list().await.unwrap().questions, []);
}

#[tokio::test]
async fn an_open_question_that_cannot_be_read_says_so_and_is_deleted() {
    let store = MemoryQuestionStore::new();
    let first = Served::over(store.clone()).await;
    first.asked().await;
    first.questions.stop(Duration::from_secs(20)).await;
    store.make_unreadable(id());

    let served = Served::over(store).await;
    assert_eq!(served.me().list().await.unwrap().unreadable, [id()]);
    let read = served.me().read_question(id()).await.unwrap();
    assert!(
        matches!(read, Ok(OneQuestion::Unreadable { .. })),
        "{read:?}"
    );
    assert_eq!(served.me().delete_question(id()).await.unwrap(), Ok(()));
    assert_eq!(served.me().list().await.unwrap().unreadable, []);
}

#[tokio::test]
async fn a_question_that_ended_long_ago_is_deleted_from_the_log() {
    let store = MemoryQuestionStore::new();
    for second in [1, 2] {
        store.save(&over(second)).await.unwrap();
    }
    let config = QuestionsConfig {
        over_known: 1,
        ..Served::config()
    };
    let served = Served::with(TwoSessions, config, store.clone()).await;
    assert!(!served.questions.knows(&id_of(1)));

    let deleted = served.me().delete_question(id_of(1)).await.unwrap();
    assert_eq!(deleted, Ok(()));
    assert_eq!(store.one(&id_of(1)).await, Ok(None));
    let page = served.me().read_log(ReadLog::default()).await.unwrap();
    let left: Vec<_> = page.unwrap().questions;
    assert!(left.iter().all(|it| it.question.id == id_of(2)) && left.len() == 1);
    let nobody = served.me().delete_question(id_of(77)).await.unwrap();
    let none = Err(DeleteQuestionError::NoSuchQuestion { id: id_of(77) });
    assert_eq!(nobody, none);
}

#[tokio::test]
async fn what_was_left_of_a_question_that_was_over_long_ago_does_not_write_over_its_row() {
    let store = MemoryQuestionStore::new();
    let served = Served::over(store.clone()).await;
    let agent = served.asked().await;
    served.me().answer(answer(2)).await.unwrap().unwrap();
    let ended = |number_of_it| DialogEnded {
        id: id(),
        speaker: speaker(20),
        at: Utc::now(),
        ended: EndedWith::Answer {
            reads: vec![number(number_of_it)],
        },
    };
    agent.dialog_ended(ended(2)).await.unwrap().unwrap();
    served.questions.stop(Duration::from_secs(20)).await;
    let row = store.load(10).await.unwrap().questions;
    assert!(matches!(row[..], [KeptQuestion::Over(_)]), "{row:?}");

    let config = QuestionsConfig {
        over_known: 0,
        ..Served::config()
    };
    let next = Served::with(TwoSessions, config, store.clone()).await;
    let session = "a1b2c3d4".into();
    let ask = ask();
    let ended = ended(1);
    for left in [
        LeftDialog::Open { ask: ask.clone() },
        LeftDialog::Ended {
            ask: Some(ask),
            ended,
        },
    ] {
        let taken = next.questions.take_left(&session, None, left).await;
        assert_eq!(taken, LeftIs::Done);
    }
    next.questions.stop(Duration::from_secs(20)).await;
    assert_eq!(store.load(10).await.unwrap().questions, row);
}
