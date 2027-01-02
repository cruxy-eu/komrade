//! `komrade ask`: an agent asks me something, works on, and is told my answer.
//!
//! It runs in the background of the agent, for as long as I take. A daemon that stops meanwhile is waited for.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use backon::{BackoffBuilder as _, ExponentialBuilder};
use clap::Args;
use komrade_agents::AgentCli;
use komrade_agents::environment::RUN;
use komrade_control_client::SendError;
use komrade_control_server::RequestSizeLimit;
use komrade_kernel::TicketKey;
use komrade_machine::agent_files::now;
use komrade_machine::prelude::*;
use komrade_questions_client::{
    Advice, AnsweredWhere, Ask, Asked, Choice, Facts, Part, PartGiven, Pick, Question, QuestionId,
    QuestionText, Speaker, Standing, Waited,
};

use crate::cmd::agent::exit_of;
use crate::cmd::radio::body;
use crate::cmd::typed_code::{self, CodeArgs};
use crate::cmd::typed_question::{self, AsksArgs, Lacking};
use crate::error::CmdError;
use crate::local_daemon::asking::{Asks, as_who_asks};
use crate::local_daemon::{ControlPlane, SocketArgs};

/// How long one question to the daemon may take, which itself waits for 20 seconds at most.
const ROUND_WITHIN: Duration = Duration::from_secs(25);

/// Room for what a request has around the question, such as the name of the operation.
const AROUND_IT: usize = 1024;

/// How often the daemon is told that the answer arrived. One that never hears it sends the answer as mail too.
const TOLD_AT_MOST: usize = 5;

/// Arguments for `komrade ask`.
#[derive(Args)]
pub struct AskArgs {
    /// The question, in one line
    #[arg(required_unless_present = "wait_for")]
    pub question: Vec<String>,

    /// What else there is to say
    #[arg(long, conflicts_with = "body_file")]
    pub body: Option<String>,

    /// The file that holds the body, or `-` for the standard input
    #[arg(long)]
    pub body_file: Option<PathBuf>,

    #[command(flatten)]
    pub asks: AsksArgs,

    #[command(flatten)]
    pub code: CodeArgs,

    /// What you do when the user says nothing, as `I take main and go on`
    #[arg(long, value_name = "WHAT", allow_hyphen_values = true, value_parser = typed_question::text)]
    pub without_an_answer: Option<String>,

    /// The ticket that it is about, by the key that its tracker uses, as `SHOP-41` or `#12`
    #[arg(long, value_name = "KEY")]
    pub ticket: Option<TicketKey>,

    /// Wait again for the answer to a question that you asked, by its ID or the beginning of it. It asks nothing
    #[arg(
        long,
        value_name = "QUESTION",
        conflicts_with_all = [
            "question", "body", "body_file", "options", "recommend", "no_recommendation", "can_undo", "is_final",
            "holds_up", "without_an_answer", "ticket", "code", "at",
        ]
    )]
    pub wait_for: Option<String>,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Ask me something, and wait for my answer.
pub async fn ask(args: AskArgs) -> Result<(), CmdError> {
    let asks = Asks::from_env()?;
    if asks == Asks::Me {
        bail!(CmdError::failed(
            "Nothing was asked: an agent asks with `komrade ask`, and you are the one who answers."
        ));
    }
    let agent = agent_process();
    let daemon = args.daemon.clone();
    let waits = match args.wait_for.clone() {
        Some(typed) => Waits::again(daemon, asks, &typed).await?,
        None => {
            let directory = std::env::current_dir().or_raise(|| {
                CmdError::failed("Nothing was asked: the current directory cannot be read")
            })?;
            Waits::asking(daemon, asks, question(args, agent, &directory)?).await?
        }
    };
    let id = &waits.id;
    say(&format!(
        "{} {id}\n`komrade ask --wait-for {id}` waits again when this command is stopped.",
        waits.begins()
    ))?;
    tokio::select! {
        answered = waits.answer() => {
            say(&answered?)?;
            waits.took().await;
            Ok(())
        }
        // Nobody reads what it would print, so the answer is left to the mail.
        () = is_gone(agent) => bail!(CmdError::failed("The agent that asked is gone.")),
    }
}

/// The agent CLI that runs this command, when it says so.
fn agent_process() -> Option<u32> {
    let process = std::env::var(AgentCli::Claude.process_variable()).ok()?;
    process.parse().ok()
}

async fn is_gone(agent: Option<u32>) {
    match agent {
        Some(agent) => exit_of(agent).await,
        None => std::future::pending().await,
    }
}

/// An answer that cannot be printed has not arrived.
fn say(text: &str) -> Result<(), CmdError> {
    let mut out = std::io::stdout().lock();
    let said = writeln!(out, "{text}").and_then(|()| out.flush());
    said.or_raise(|| CmdError::failed("It could not be printed"))
}

/// The question that was typed, with an ID of its own.
fn question(args: AskArgs, agent: Option<u32>, directory: &Path) -> Result<Ask, CmdError> {
    let run = std::env::var(RUN).ok().ok_or_raise(|| {
        CmdError::failed(
            "Nothing was asked: komrade did not start this agent, so it cannot tell which one asks",
        )
    })?;
    let moment = now();
    let speaker = Speaker {
        run,
        process: agent,
        helper: None,
        prompt: None,
        order: moment.order,
    };
    let AskArgs {
        question,
        body: typed_body,
        body_file,
        asks,
        code,
        without_an_answer,
        ticket,
        ..
    } = args;
    let part = part(question, body(typed_body, body_file)?, &asks)?;
    let code = typed_code::read(&code, directory)
        .map_err(|error| CmdError::failed(format!("Nothing was asked: {error}.")))?;
    Ok(Ask {
        id: random_id(),
        speaker,
        standing: Standing::WorksOn,
        asked: Asked::Choice { parts: vec![part] },
        facts: Facts {
            holds_up: asks.holds_up.as_deref().map(QuestionText::new),
            without_an_answer: without_an_answer.as_deref().map(QuestionText::new),
            undoing: typed_question::undoing(&asks),
        },
        code,
        asked_at: moment.at,
        answered: AnsweredWhere::Here,
        ticket,
    })
}

fn random_id() -> QuestionId {
    let characters = QuestionId::CHARACTERS.as_bytes();
    let drawn = (0..QuestionId::LENGTH)
        .map(|_| char::from(characters[rand::random_range(0..characters.len())]));
    let id = format!("q-{}", drawn.collect::<String>());
    QuestionId::new(&id).expect("as many of its characters as it has")
}

fn part(question: Vec<String>, body: String, asks: &AsksArgs) -> Result<Part, CmdError> {
    let unclear = |error| CmdError::failed(format!("Nothing was asked: {error}."));
    let question = typed_question::question(question).map_err(unclear)?;
    let options: Vec<_> = (asks.options.iter())
        .map(|it| typed_question::choice(it))
        .collect();
    let advice = typed_question::advice(asks, &options).map_err(unclear)?;
    let lacks = lacks(&options, advice.as_ref());
    if !lacks.is_empty() {
        bail!(CmdError::failed(format!(
            "Nothing was asked: {}.",
            typed_question::goes_back(&lacks)
        )));
    }
    Ok(Part {
        text: QuestionText::new(question),
        title: None,
        background: (!body.trim().is_empty()).then(|| QuestionText::new(body)),
        choices: options,
        advice,
        pick: Pick::One,
        is_cut: false,
    })
}

/// What is missing for somebody who has not seen the work. One without answers to choose from lacks nothing.
fn lacks(options: &[Choice], advice: Option<&Advice>) -> Vec<Lacking> {
    if options.is_empty() {
        return Vec::new();
    }
    let is_said = |it: &Choice| {
        let leads_to = it.leads_to.as_ref();
        leads_to.is_some_and(|it| !it.as_str().trim().is_empty())
    };
    let unsaid = (1..).zip(options).filter(|(_, it)| !is_said(it));
    let answers: Vec<_> = unsaid.map(|(number, _)| number).collect();
    let mut lacks = Vec::new();
    if !answers.is_empty() {
        lacks.push(Lacking::WhatAnswersLeadTo { answers });
    }
    if advice.is_none() {
        lacks.push(Lacking::Advice);
    }
    lacks
}

/// Who waits for my answer to one question.
struct Waits {
    id: QuestionId,
    asked: Asked,
    /// What is asked again of a daemon that does not know it. None of one that an earlier command asked.
    ask: Option<Ask>,
    daemon: SocketArgs,
    asks: Asks,
    /// After how long it asks a daemon again that does not answer.
    pauses: ExponentialBuilder,
}

/// What one question to the daemon came to.
enum Round {
    Open,
    Answered(Vec<PartGiven>),
}

/// Why there is no answer in this round.
enum NoRound {
    /// The daemon is away, or does not answer now.
    NotNow,
    /// None comes any more.
    Never(CmdError),
}

impl Waits {
    /// Asks it once. From then on it is waited for, also when the daemon goes away.
    async fn asking(daemon: SocketArgs, asks: Asks, ask: Ask) -> Result<Self, CmdError> {
        fits(&ask)?;
        let not_asked = || CmdError::failed("Nothing was asked");
        let plane = as_who_asks(daemon.clone(), asks.clone()).await;
        let plane = plane.or_raise(not_asked)?;
        match plane.questions().ask(ask.clone()).await {
            Ok(Ok(())) => {}
            Ok(Err(refused)) => {
                bail!(CmdError::failed(format!("Nothing was asked: {refused}.")));
            }
            // It may have it. Whoever waits finds out, and asks it again with the same ID when not.
            Err(SendError::Unanswered { .. }) => {}
            Err(error) => return Err(plane.unsent(&error)).or_raise(not_asked),
        }
        Ok(Self {
            id: ask.id.clone(),
            asked: ask.asked.clone(),
            ask: Some(ask),
            daemon,
            asks,
            pauses: pauses(),
        })
    }

    /// Finds the question that `typed` begins.
    async fn again(daemon: SocketArgs, asks: Asks, typed: &str) -> Result<Self, CmdError> {
        let plane = as_who_asks(daemon.clone(), asks.clone()).await?;
        let found = plane.questions().find_question(typed.to_owned()).await;
        let found = found.map_err(|error| plane.unread_answer(&error))?;
        let found = found.map_err(|refused| CmdError::failed(format!("{refused}.")))?;
        let Question { id, asked, .. } = the_one(found.questions, typed)?;
        Ok(Self {
            id,
            asked,
            ask: None,
            daemon,
            asks,
            pauses: pauses(),
        })
    }

    fn begins(&self) -> &'static str {
        match self.ask {
            Some(_) => "Asked:",
            None => "Waiting for the answer to",
        }
    }

    /// My answer in words, however long I take.
    async fn answer(&self) -> Result<String, CmdError> {
        let mut pauses = self.pauses.build();
        loop {
            let round = tokio::time::timeout(ROUND_WITHIN, self.round()).await;
            match round.unwrap_or(Err(NoRound::NotNow)) {
                Ok(Round::Answered(given)) => return Ok(answer_text(&self.asked, &given)),
                Ok(Round::Open) => pauses = self.pauses.build(),
                Err(NoRound::Never(why)) => bail!(why),
                Err(NoRound::NotNow) => {
                    let pause = pauses.next().unwrap_or(ROUND_WITHIN);
                    tokio::time::sleep(pause).await;
                }
            }
        }
    }

    async fn round(&self) -> std::result::Result<Round, NoRound> {
        // The daemon may be another one since the last time, so nothing of the connection is kept.
        let plane = as_who_asks(self.daemon.clone(), self.asks.clone()).await;
        let plane = plane.map_err(|_| NoRound::NotNow)?;
        let questions = plane.questions();
        let never = |why: String| Err(NoRound::Never(CmdError::failed(why)));
        let waited = questions.wait_for_answer(self.id.clone()).await;
        match waited.map_err(|error| may_be_back(&plane, &error))? {
            Ok(Waited::Answered { given }) => Ok(Round::Answered(given)),
            Ok(Waited::Open) => Ok(Round::Open),
            Ok(Waited::Over) => never(
                "The question ended without an answer. Ask again when you still need it."
                    .to_owned(),
            ),
            Ok(Waited::UnknownQuestion) => {
                let Some(ask) = &self.ask else {
                    return never(format!("The daemon does not know `{}` any more.", self.id));
                };
                let asked = questions.ask(ask.clone()).await;
                match asked.map_err(|error| may_be_back(&plane, &error))? {
                    Ok(()) => Ok(Round::Open),
                    Err(refused) => never(format!(
                        "The daemon lost the question, and it could not be asked again: {refused}."
                    )),
                }
            }
            Ok(Waited::Unknown) => {
                never("This komrade does not know what the daemon says: update it.".to_owned())
            }
            Err(refused) => never(format!("{refused}.")),
        }
    }

    /// Says that the answer is printed, which ends the question.
    async fn took(&self) {
        for pause in self.pauses.build().take(TOLD_AT_MOST) {
            let told = async {
                let plane = as_who_asks(self.daemon.clone(), self.asks.clone()).await;
                let took = plane.ok()?.questions().took_answer(self.id.clone()).await;
                took.ok()
            };
            if let Ok(Some(_)) = tokio::time::timeout(ROUND_WITHIN, told).await {
                return;
            }
            tokio::time::sleep(pause).await;
        }
    }
}

/// A daemon reads no larger request, and does not say so: it would be asked again for ever.
fn fits(ask: &Ask) -> Result<(), CmdError> {
    let most = RequestSizeLimit::DEFAULT.bytes() - AROUND_IT;
    let json = serde_json::to_vec(ask).or_raise(|| CmdError::failed("It has no JSON"))?;
    if json.len() > most {
        bail!(CmdError::failed(format!(
            "Nothing was asked: a question has at most {most} bytes, and this one has {}. Say it shorter.",
            json.len()
        )));
    }
    Ok(())
}

fn pauses() -> ExponentialBuilder {
    ExponentialBuilder::default()
        .with_min_delay(Duration::from_millis(100))
        .with_max_delay(Duration::from_secs(5))
        .with_jitter()
        .without_max_times()
}

/// A daemon that knows no questions, or not what is said to it, does not learn it while this command waits.
fn may_be_back(plane: &ControlPlane, error: &SendError) -> NoRound {
    match error {
        SendError::NotServed { .. } | SendError::NotRead { .. } | SendError::Unreadable => {
            NoRound::Never(plane.unread_answer(error))
        }
        SendError::Unreachable
        | SendError::Unanswered { .. }
        | SendError::NotProven { .. }
        | SendError::Unavailable { .. } => NoRound::NotNow,
    }
}

fn the_one(mut found: Vec<Question>, typed: &str) -> Result<Question, CmdError> {
    match (found.pop(), found.len()) {
        (Some(one), 0) => Ok(one),
        (None, _) => bail!(CmdError::failed(format!(
            "You asked no question `{typed}`, or the daemon does not know it any more."
        ))),
        (Some(last), _) => {
            found.push(last);
            let ids: Vec<_> = found.iter().map(|it| format!("  {}", it.id)).collect();
            bail!(CmdError::failed(format!(
                "Several of your questions begin with `{typed}`. Type more of the one you mean:\n{}",
                ids.join("\n")
            )))
        }
    }
}

/// What I answered, as the mail says it that comes in place of this.
fn answer_text(asked: &Asked, given: &[PartGiven]) -> String {
    let parts = match asked {
        Asked::Choice { parts } => parts.as_slice(),
        Asked::Unknown => &[],
    };
    let answers = given.iter().enumerate().map(|(at, given)| {
        let part = parts.get(at);
        let chosen = given.answers.iter().map(|number| {
            let choice = part.and_then(|it| it.choices.get(number.checked_sub(1)?));
            choice.map_or_else(
                || number.to_string(),
                |it| format!("{number}. {}", it.answer.as_str()),
            )
        });
        let words = given.words.iter().map(|it| it.as_str().to_owned());
        let answer = chosen.chain(words).collect::<Vec<_>>().join("\n");
        match part {
            Some(part) => format!(
                "You asked:\n{}\n\nThe answer:\n{answer}",
                part.text.as_str()
            ),
            None => format!("The answer:\n{answer}"),
        }
    });
    answers.collect::<Vec<_>>().join("\n\n")
}

#[cfg(test)]
mod tests {
    use komrade_control_api::{Actor, RunId, Token};
    use komrade_control_server::{
        ControlPlane as Served, ControlServer, ControlServerConfiguration, NotProven, Proofs,
    };
    use komrade_kernel::SessionAddress;
    use komrade_questions as core;
    use komrade_questions_client::Answer;
    use komrade_questions_server::{NoMail, QuestionsServer};
    use tokio::net::UnixListener;

    use super::*;
    use crate::local_daemon::tests::{at, soon};

    struct NotKnown;

    impl core::Askers for NotKnown {
        async fn still_asks(&self, _: &core::Asker) -> core::StillAsks {
            core::StillAsks::NotKnown
        }

        async fn refs(&self, _: Option<&SessionAddress>) -> Vec<core::QuestionRef> {
            Vec::new()
        }

        async fn in_terminals(
            &self,
        ) -> std::result::Result<core::SeenInTerminals, core::AskersError> {
            Ok(core::SeenInTerminals::default())
        }
    }

    struct OneSession;

    impl Proofs for OneSession {
        async fn prove(&self, _: Token) -> std::result::Result<Actor, NotProven> {
            Ok(Actor::Session {
                id: "a1b2c3d4".into(),
                address: None,
            })
        }

        async fn who_runs(&self, _: u32) -> std::result::Result<Option<Actor>, NotProven> {
            Ok(None)
        }
    }

    /// A daemon that kept no question.
    async fn daemon_at(socket: &Path) -> ControlServer {
        let (store, config) = (
            core::MemoryQuestionStore::new(),
            core::QuestionsConfig::default(),
        );
        let run = RunId::from_random_bits(7);
        let started = QuestionsServer::start(NotKnown, NoMail, store, config, run).await;
        let (questions, _) = started.unwrap();
        let mut plane = Served::new(ControlServerConfiguration::default());
        plane.prove_with(OneSession);
        plane.mount(questions).unwrap();
        let _ = std::fs::remove_file(socket);
        ControlServer::start(plane, UnixListener::bind(socket).unwrap())
    }

    fn asks() -> Asks {
        Asks::WithToken(Token::new("a1b2c3d4.5f0c").unwrap())
    }

    fn typed(options: &[&str], recommend: Option<&str>) -> AsksArgs {
        AsksArgs {
            options: options.iter().map(ToString::to_string).collect(),
            recommend: recommend.map(str::to_owned),
            ..AsksArgs::default()
        }
    }

    fn a_question() -> Ask {
        let typed = typed(
            &["main: 0.19 waits", "release/0.19: I port it"],
            Some("main: no port"),
        );
        let part = part(vec!["Which branch?".to_owned()], String::new(), &typed).unwrap();
        Ask {
            id: random_id(),
            speaker: Speaker {
                run: "one".to_owned(),
                process: Some(31),
                helper: None,
                prompt: None,
                order: 1,
            },
            standing: Standing::WorksOn,
            asked: Asked::Choice { parts: vec![part] },
            facts: Facts::default(),
            code: vec![],
            asked_at: "2026-06-25T13:58:02Z".parse().unwrap(),
            answered: AnsweredWhere::Here,
            ticket: None,
        }
    }

    async fn answer_it(socket: &Path, id: &QuestionId) {
        let me = ControlPlane::at(at(socket)).unwrap();
        let answer = Answer {
            instead_of: None,
            id: id.clone(),
            given: vec![PartGiven {
                answers: [2].into(),
                words: Some(QuestionText::new("but not today")),
            }],
        };
        me.questions().answer(answer).await.unwrap().unwrap();
    }

    const ANSWERED: &str =
        "You asked:\nWhich branch?\n\nThe answer:\n2. release/0.19\nbut not today";

    #[tokio::test]
    async fn my_answer_is_printed_with_its_text_and_is_over_once_the_command_says_that_it_has_it() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = daemon_at(&socket).await;
        let waits = Waits::asking(at(&socket), asks(), a_question())
            .await
            .unwrap();
        answer_it(&socket, &waits.id).await;
        assert_eq!(soon(waits.answer()).await.unwrap(), ANSWERED);

        // One that was stopped here waits again, by what I am shown of the ID.
        let again = Waits::again(at(&socket), asks(), waits.id.short())
            .await
            .unwrap();
        assert_eq!(soon(again.answer()).await.unwrap(), ANSWERED);
        let me = ControlPlane::at(at(&socket)).unwrap();
        assert_eq!(me.questions().list().await.unwrap().questions.len(), 1);
        again.took().await;
        assert_eq!(me.questions().list().await.unwrap().questions, []);
    }

    #[tokio::test]
    async fn a_daemon_that_does_not_know_the_question_is_asked_it_again() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let first = daemon_at(&socket).await;
        let waits = Waits::asking(at(&socket), asks(), a_question())
            .await
            .unwrap();
        first.stop().await;
        let _second = daemon_at(&socket).await;
        assert!(matches!(soon(waits.round()).await, Ok(Round::Open)));
        answer_it(&socket, &waits.id).await;
        assert_eq!(soon(waits.answer()).await.unwrap(), ANSWERED);
    }

    #[tokio::test]
    async fn without_a_daemon_nothing_is_asked() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let refused = Waits::asking(at(&socket), asks(), a_question()).await;
        let refused = refused.err().expect("nobody is there").to_string();
        assert!(refused.contains("Nothing was asked"), "{refused}");
    }

    #[tokio::test]
    async fn a_question_that_no_daemon_would_read_is_refused_and_not_asked_for_ever() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = daemon_at(&socket).await;
        let body = "a".repeat(2 * 1024 * 1024);
        let typed = AsksArgs::default();
        let long = Ask {
            asked: Asked::Choice {
                parts: vec![part(vec!["Which one?".to_owned()], body, &typed).unwrap()],
            },
            ..a_question()
        };
        let refused = Waits::asking(at(&socket), asks(), long).await;
        let refused = refused.err().expect("it is too large").to_string();
        assert!(refused.contains("Say it shorter"), "{refused}");
    }

    #[test]
    fn a_question_that_says_too_little_is_not_asked() {
        let ask = |typed: &AsksArgs| part(vec!["Which one?".to_owned()], String::new(), typed);
        let refused = ask(&typed(&["main", "fix: it ships"], None)).unwrap_err();
        let refused = refused.to_string();
        assert!(refused.contains("what answer 1 leads to"), "{refused}");
        assert!(refused.contains("what you would do"), "{refused}");
        assert!(ask(&typed(&[], None)).is_ok(), "own words lack nothing");
    }
}
