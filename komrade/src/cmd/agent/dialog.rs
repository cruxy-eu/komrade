//! What the hooks of an agent say of the dialogs in which it asks me something, and how one of them waits for my answer.
//!
//! The hook that waits holds nothing up: the dialog stands in its terminal meanwhile, and is answered by whoever is first.

use std::path::PathBuf;
use std::time::Duration;

use backon::{BackoffBuilder as _, ExponentialBuilder};
use komrade_agents::{
    Dialog, DialogAnswer, DialogDoes, DialogEnd, DialogHook, DialogPicks, DialogShows, DialogTakes,
    DialogText,
};
use komrade_control_client::SendError;
use komrade_machine::agent_files::AgentFiles;
use komrade_questions_client::{
    AnsweredWhere, Ask, Asked, Choice, DialogEnded, DialogOpened, EndedWith, Part, PartGiven, Pick,
    QuestionId, QuestionText, QuestionsClient, Speaker, Timestamp, Waited, question_of_dialog,
};
use komrade_session::{AgentRun, Moment};
use komrade_sessions_client::SessionId;

use crate::local_daemon::asking::{Asks, as_who_asks};

/// How long one question to the daemon may take, which itself waits for 20 seconds at most.
const ROUND_WITHIN: Duration = Duration::from_secs(25);

/// Which agent a hook runs for, and since when.
#[derive(Debug, Clone)]
pub struct AgentOfHook {
    pub session: SessionId,
    pub run: AgentRun,
    pub process: Option<u32>,
    pub moment: Moment,
}

impl AgentOfHook {
    fn speaker(&self, hook: &DialogHook) -> Speaker {
        Speaker {
            run: self.run.as_str().to_owned(),
            process: self.process,
            helper: hook.helper.clone(),
            prompt: hook.prompt.clone(),
            order: self.moment.order,
        }
    }
}

/// Leaves on disk that a dialog ended, before the daemon is told: it may be away, and is told once. The hook that waits for
/// my answer from elsewhere ends with that.
pub async fn leave(files: &AgentFiles, agent: &AgentOfHook, hook: &DialogHook) {
    let DialogDoes::Ended { id, .. } = &hook.does else {
        return;
    };
    let question = question_of_dialog(agent.run.as_str(), id);
    let (files, session) = (files.clone(), agent.session.clone());
    let left = tokio::task::spawn_blocking(move || files.end_dialog(&session, &question));
    let _ = left.await;
}

/// Says that a dialog is about to open, or what one ended with. What fails is left out: the agent goes on as if komrade
/// were not there, and the list has it as one that asks in its terminal.
pub async fn say(questions: &QuestionsClient, agent: &AgentOfHook, hook: &DialogHook) {
    let speaker = agent.speaker(hook);
    match &hook.does {
        DialogDoes::Begins { id, dialog } => {
            let id = question_of_dialog(&speaker.run, id);
            let _ = questions
                .ask(ask(id, speaker, agent.moment.at, dialog))
                .await;
        }
        DialogDoes::Ended { id, with } => {
            let id = question_of_dialog(&speaker.run, id);
            let ended = ended_with(with);
            let _ = questions
                .dialog_ended(DialogEnded { id, speaker, ended })
                .await;
        }
        // Another hook waits with it.
        DialogDoes::Waits { .. } => {}
    }
}

/// A hook that waits for my answer to the dialog that it was called for.
pub struct WaitsForMe {
    dialog: Dialog,
    session: SessionId,
    files: AgentFiles,
    speaker: Speaker,
    asked_at: Timestamp,
    socket: PathBuf,
    asks: Asks,
    /// After how long it asks a daemon again that does not answer.
    pauses: ExponentialBuilder,
}

/// What one question to the daemon came to.
enum Round {
    Open,
    Answered(Vec<PartGiven>),
    /// No answer comes from here any more.
    Ends,
}

/// The daemon is away, or does not answer now.
struct NotNow;

impl WaitsForMe {
    /// `None` when it was called for anything but a dialog that waits, or for one that can only be answered where it is.
    pub fn at(
        hook: DialogHook,
        agent: &AgentOfHook,
        files: AgentFiles,
        socket: PathBuf,
        asks: Asks,
    ) -> Option<Self> {
        let speaker = agent.speaker(&hook);
        let DialogDoes::Waits { dialog } = hook.does else {
            return None;
        };
        // Whoever shows no token is the user, who asks themselves nothing.
        if dialog.takes() != DialogTakes::Answers || asks == Asks::Me {
            return None;
        }
        let pauses = ExponentialBuilder::default()
            .with_min_delay(Duration::from_millis(100))
            .with_max_delay(Duration::from_secs(5))
            .with_jitter()
            .without_max_times();
        Some(Self {
            dialog,
            session: agent.session.clone(),
            files,
            speaker,
            asked_at: agent.moment.at,
            socket,
            asks,
            pauses,
        })
    }

    pub fn dialog(&self) -> &Dialog {
        &self.dialog
    }

    /// My answer, however long I take. `None` when none can come from here any more. A daemon that stops meanwhile is
    /// waited for, and is asked the question again when it does not know it, but never once its dialog is over.
    pub async fn answer(&self) -> Option<Vec<DialogAnswer>> {
        let mut question = None;
        let mut pauses = self.pauses.build();
        loop {
            if let Some(question) = &question
                && self.is_over(question).await
            {
                return None;
            }
            let round = tokio::time::timeout(ROUND_WITHIN, self.round(&mut question)).await;
            match round.unwrap_or(Err(NotNow)) {
                Ok(Round::Answered(given)) => {
                    return Some(given.into_iter().map(dialog_answer).collect());
                }
                Ok(Round::Ends) => return None,
                Ok(Round::Open) => pauses = self.pauses.build(),
                Err(NotNow) => tokio::time::sleep(pauses.next()?).await,
            }
        }
    }

    /// Also when it is not known whether its dialog still stands: a question that nobody asks must not come back.
    async fn is_over(&self, question: &QuestionId) -> bool {
        let (files, session, question) =
            (self.files.clone(), self.session.clone(), question.clone());
        let ended =
            tokio::task::spawn_blocking(move || files.has_dialog_ended(&session, &question));
        !matches!(ended.await, Ok(Ok(false)))
    }

    async fn round(&self, question: &mut Option<QuestionId>) -> Result<Round, NotNow> {
        // The daemon may be another one since the last time, so nothing of the connection is kept.
        let daemon = as_who_asks(Some(self.socket.clone()).into(), self.asks.clone()).await;
        let questions = daemon.map_err(|_| NotNow)?.questions();
        let id = match question {
            Some(id) => id.clone(),
            None => {
                let opened = DialogOpened {
                    speaker: self.speaker.clone(),
                    parts: parts(&self.dialog),
                };
                let id = match questions.dialog_opened(opened).await {
                    Ok(Ok(opened)) => opened.question,
                    Ok(Err(_)) => None,
                    Err(error) => return may_be_back(&error),
                };
                let Some(id) = id else {
                    return Ok(Round::Ends);
                };
                question.insert(id).clone()
            }
        };
        match questions.wait_for_answer(id.clone()).await {
            Ok(Ok(Waited::Answered { given })) => Ok(Round::Answered(given)),
            Ok(Ok(Waited::Open)) => Ok(Round::Open),
            Ok(Ok(Waited::NotKnown)) if self.is_over(&id).await => Ok(Round::Ends),
            Ok(Ok(Waited::NotKnown)) => {
                let ask = ask(id, self.speaker.clone(), self.asked_at, &self.dialog);
                match questions.ask(ask).await {
                    Ok(Ok(())) => Ok(Round::Open),
                    Ok(Err(_)) => Ok(Round::Ends),
                    Err(error) => may_be_back(&error),
                }
            }
            Ok(Ok(Waited::Over | Waited::Unknown) | Err(_)) => Ok(Round::Ends),
            Err(error) => may_be_back(&error),
        }
    }
}

/// A daemon that knows no questions, or not what is said to it, does not learn it while this hook waits.
fn may_be_back(error: &SendError) -> Result<Round, NotNow> {
    match error {
        SendError::NotServed { .. } | SendError::NotRead { .. } | SendError::Unreadable => {
            Ok(Round::Ends)
        }
        SendError::Unreachable
        | SendError::Unanswered { .. }
        | SendError::NotProven { .. }
        | SendError::Unavailable { .. } => Err(NotNow),
    }
}

fn ask(id: QuestionId, speaker: Speaker, asked_at: Timestamp, dialog: &Dialog) -> Ask {
    Ask {
        id,
        speaker,
        asked: Asked::Choice {
            parts: parts(dialog),
        },
        asked_at,
        answered: match dialog.takes() {
            DialogTakes::Answers => AnsweredWhere::Here,
            DialogTakes::NoneFromElsewhere => AnsweredWhere::InItsTerminal,
        },
    }
}

fn parts(dialog: &Dialog) -> Vec<Part> {
    let text = |it: &DialogText| QuestionText::new(it.as_str());
    let parts = dialog.questions().iter().map(|question| Part {
        text: text(&question.text),
        title: question.title.as_ref().map(text),
        choices: question
            .choices
            .iter()
            .map(|choice| Choice {
                answer: text(&choice.label),
                leads_to: choice.leads_to.as_ref().map(text),
            })
            .collect(),
        recommends: None,
        pick: match question.picks {
            DialogPicks::One => Pick::One,
            DialogPicks::Several => Pick::Several,
        },
        is_cut: question.shows == DialogShows::More,
    });
    parts.collect()
}

fn dialog_answer(given: PartGiven) -> DialogAnswer {
    DialogAnswer {
        numbers: given.answers,
        words: given.words.map(|it| DialogText::new(it.as_str())),
    }
}

fn ended_with(end: &DialogEnd) -> EndedWith {
    match end {
        DialogEnd::Given(given) => {
            let part = |it: &DialogAnswer| PartGiven {
                answers: it.numbers.clone(),
                words: it.words.as_ref().map(|it| QuestionText::new(it.as_str())),
            };
            EndedWith::Answer {
                reads: given
                    .iter()
                    .map(|reads| reads.iter().map(part).collect())
                    .collect(),
            }
        }
        DialogEnd::Nothing => EndedWith::Nothing,
        DialogEnd::NotKnown => EndedWith::NotKnown,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use komrade_agents::AgentCli;
    use komrade_control_api::{Actor, RunId, Token};
    use komrade_control_server::{
        ControlPlane as Served, ControlServer, ControlServerConfiguration, NotProven, Proofs,
    };
    use komrade_kernel::SessionAddress;
    use komrade_questions::{
        Asker, Askers, AskersError, MemoryQuestionStore, QuestionRef, QuestionsConfig,
        SeenInTerminals, StillAsks,
    };
    use komrade_questions_client::{Answer, How, OpenQuestions};
    use komrade_questions_server::QuestionsServer;
    use tokio::net::UnixListener;

    use super::*;
    use crate::local_daemon::ControlPlane;
    use crate::local_daemon::tests::{at, soon};

    /// What its agent does is never known.
    struct NotKnown;

    impl Askers for NotKnown {
        async fn still_asks(&self, _: &Asker) -> StillAsks {
            StillAsks::NotKnown
        }

        async fn refs(&self, _: Option<&SessionAddress>) -> Vec<QuestionRef> {
            Vec::new()
        }

        async fn in_terminals(&self) -> Result<SeenInTerminals, AskersError> {
            Ok(SeenInTerminals::default())
        }
    }

    struct OneSession;

    impl Proofs for OneSession {
        async fn prove(&self, _: Token) -> Result<Actor, NotProven> {
            Ok(Actor::Session {
                id: "a1b2c3d4".into(),
                address: None,
            })
        }

        async fn who_runs(&self, _: u32) -> Result<Option<Actor>, NotProven> {
            Ok(None)
        }
    }

    fn token() -> Token {
        Token::new("a1b2c3d4.5f0c").unwrap()
    }

    /// A daemon that kept no question, on a socket that a daemon before it may have left.
    async fn daemon_at(socket: &Path) -> ControlServer {
        let run = RunId::from_random_bits(7);
        let (store, config) = (MemoryQuestionStore::new(), QuestionsConfig::default());
        let started = QuestionsServer::start(NotKnown, store, config, run).await;
        let (questions, _) = started.unwrap();
        let mut plane = Served::new(ControlServerConfiguration::default());
        plane.prove_with(OneSession);
        plane.mount(questions).unwrap();
        serve(plane, socket)
    }

    fn serve(plane: Served, socket: &Path) -> ControlServer {
        let _ = std::fs::remove_file(socket);
        ControlServer::start(plane, UnixListener::bind(socket).unwrap())
    }

    fn agent(order: u64) -> AgentOfHook {
        AgentOfHook {
            session: "a1b2c3d4".into(),
            run: AgentRun::new("one"),
            process: Some(31),
            moment: Moment {
                at: "2026-06-25T13:58:02Z".parse().unwrap(),
                order,
            },
        }
    }

    fn hook(event: &str, labels: [&str; 2], rest: &str) -> DialogHook {
        let [one, two] = labels;
        let told = format!(
            r#"{{ "hook_event_name": "{event}", "prompt_id": "p1", "tool_name": "AskUserQuestion",
            "tool_input": {{ "questions": [{{ "question": "Which colour?", "options": [
                {{ "label": "{one}" }}, {{ "label": "{two}" }}] }}] }}{rest} }}"#
        );
        AgentCli::Claude.read_dialog(&told).unwrap()
    }

    const COLOURS: [&str; 2] = ["Red", "Blue"];

    fn begins(labels: [&str; 2]) -> DialogHook {
        hook("PreToolUse", labels, r#", "tool_use_id": "toolu_1""#)
    }

    /// What the hooks leave next to `socket`.
    fn files_at(socket: &Path) -> AgentFiles {
        AgentFiles::new(socket.with_file_name("agent-files"))
    }

    fn waits(labels: [&str; 2], socket: &Path) -> Option<WaitsForMe> {
        let hook = hook("PermissionRequest", labels, "");
        let asks = Asks::WithToken(token());
        let waits = WaitsForMe::at(hook, &agent(11), files_at(socket), socket.into(), asks);
        waits.map(|waits| WaitsForMe {
            pauses: ExponentialBuilder::default()
                .with_min_delay(Duration::from_millis(5))
                .with_max_delay(Duration::from_millis(20))
                .without_max_times(),
            ..waits
        })
    }

    fn of_session(socket: &Path) -> QuestionsClient {
        let daemon = ControlPlane::showing(at(socket), token());
        daemon.unwrap().questions()
    }

    fn mine(socket: &Path) -> QuestionsClient {
        ControlPlane::at(at(socket)).unwrap().questions()
    }

    /// The list once the one question on it can be answered `at_last`.
    async fn list_once(socket: &Path, at_last: AnsweredWhere) -> OpenQuestions {
        loop {
            let list = mine(socket).list().await;
            if let Ok(list) = list
                && list.questions.iter().any(|it| it.answered == at_last)
            {
                return list;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    async fn answer_blue(socket: &Path) {
        let list = list_once(socket, AnsweredWhere::Here).await;
        let answer = Answer {
            id: list.questions[0].question.id.clone(),
            given: vec![PartGiven {
                answers: [2].into(),
                words: None,
            }],
        };
        mine(socket).answer(answer).await.unwrap().unwrap();
    }

    fn blue() -> Option<Vec<DialogAnswer>> {
        Some(vec![DialogAnswer {
            numbers: [2].into(),
            words: None,
        }])
    }

    #[tokio::test]
    async fn my_answer_from_elsewhere_goes_into_the_dialog_and_is_known_when_it_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = daemon_at(&socket).await;
        say(&of_session(&socket), &agent(10), &begins(COLOURS)).await;

        let waits = waits(COLOURS, &socket).unwrap();
        let both = async { tokio::join!(waits.answer(), answer_blue(&socket)) };
        let (given, ()) = soon(both).await;
        assert_eq!(given, blue());
        let printed = AgentCli::Claude.dialog_answer(waits.dialog(), &given.unwrap());
        assert!(
            printed
                .unwrap()
                .contains(r#""answers":{"Which colour?":"Blue"}"#)
        );

        let ended = r#", "tool_use_id": "toolu_1",
            "tool_response": { "answers": { "Which colour?": "Blue" } }"#;
        let ended = hook("PostToolUse", COLOURS, ended);
        say(&of_session(&socket), &agent(20), &ended).await;
        let list = mine(&socket).list().await.unwrap();
        assert_eq!(list.questions, []);
        assert_eq!(list.over[0].how, How::Answered);
    }

    #[tokio::test]
    async fn a_daemon_that_starts_again_is_asked_the_same_question() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let first = daemon_at(&socket).await;
        say(&of_session(&socket), &agent(10), &begins(COLOURS)).await;

        let waits = waits(COLOURS, &socket).unwrap();
        let restarts = async {
            let before = list_once(&socket, AnsweredWhere::Here).await;
            first.stop().await;
            let second = daemon_at(&socket).await;
            let after = list_once(&socket, AnsweredWhere::Here).await;
            assert_eq!(after.questions, before.questions);
            answer_blue(&socket).await;
            second
        };
        let both = async { tokio::join!(waits.answer(), restarts) };
        let (given, _second) = soon(both).await;
        assert_eq!(given, blue());
    }

    #[tokio::test]
    async fn a_dialog_that_ended_while_the_daemon_was_away_is_not_asked_again() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let first = daemon_at(&socket).await;
        say(&of_session(&socket), &agent(10), &begins(COLOURS)).await;

        let waits = waits(COLOURS, &socket).unwrap();
        let restarts = async {
            list_once(&socket, AnsweredWhere::Here).await;
            first.stop().await;
            let ended = r#", "tool_use_id": "toolu_1",
                "tool_response": { "answers": { "Which colour?": "Red" } }"#;
            let ended = hook("PostToolUse", COLOURS, ended);
            leave(&files_at(&socket), &agent(20), &ended).await;
            daemon_at(&socket).await
        };
        let both = async { tokio::join!(waits.answer(), restarts) };
        let (given, _second) = soon(both).await;
        assert_eq!(given, None);
        assert_eq!(mine(&socket).list().await.unwrap().questions, []);
    }

    #[tokio::test]
    async fn a_dialog_whose_question_did_not_arrive_or_whose_daemon_knows_none_is_not_waited_for() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let daemon = daemon_at(&socket).await;
        let waits = waits(COLOURS, &socket).unwrap();
        assert_eq!(soon(waits.answer()).await, None);
        daemon.stop().await;

        let mut older = Served::new(ControlServerConfiguration::default());
        older.prove_with(OneSession);
        let _older = serve(older, &socket);
        assert_eq!(soon(waits.answer()).await, None);
    }

    #[tokio::test]
    async fn a_dialog_whose_answers_read_the_same_is_on_the_list_and_answered_in_its_terminal() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = daemon_at(&socket).await;
        let alike = ["Red", "Red"];
        assert!(waits(alike, &socket).is_none());
        say(&of_session(&socket), &agent(10), &begins(alike)).await;
        let list = soon(list_once(&socket, AnsweredWhere::InItsTerminal)).await;
        assert_eq!(list.questions.len(), 1);
    }
}
