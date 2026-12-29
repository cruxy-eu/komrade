//! `komrade questions` and `komrade answer`: what agents ask me, and my answer.
//!
//! The daemon makes the list. This prints it, with what an agent wrote behind `>`, so that none of it looks like a line of
//! komrade.

use std::collections::BTreeSet;
use std::time::Duration;

use chrono::Utc;
use clap::Args;
use komrade_control_api::StreamMessage;
use komrade_control_client::{LiveStream, SendError, StreamError};
use komrade_machine::prelude::*;
use komrade_questions_client::{
    Answer, AnswerError, AnsweredWhere, Asked, Asker, How, InTerminal, OpenQuestion, OpenQuestions,
    Over, Part, PartGiven, Pick, Question, QuestionId, QuestionKey, QuestionText, Questions,
    QuestionsChange, StandsStillOn, Terminals, Timestamp,
};
use tokio::time::Instant;

use crate::cmd::Heard;
use crate::cmd::radio::ago;
use crate::error::CmdError;
use crate::live::TextOrJson;
use crate::local_daemon::asking::{Asks, as_who_asks};
use crate::local_daemon::{ControlPlane, SocketArgs};

/// How long the agent has to take an answer. Its hook waits for it, so it does at once when it is there.
const TAKEN_WITHIN: Duration = Duration::from_secs(5);

/// What the list does not have yet.
const NOT_IN_IT: &str = "What agents ask with `komrade radio ask` is not in this list yet: `komrade radio list \
                         --waits-for-me` has it.";

/// Arguments for `komrade questions`.
#[derive(Args)]
pub struct QuestionsArgs {
    /// Output format
    #[arg(short, long, value_enum, default_value = "text")]
    pub output: TextOrJson,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Arguments for `komrade answer`.
#[derive(Args)]
pub struct AnswerArgs {
    /// The question, as `q-4k2m9x7a`
    pub question: QuestionId,

    /// The answer to each part, in their order: a number, `1,3` for several, your own words in quotes, or both, as
    /// `2: but not today`
    #[arg(required = true, value_name = "ANSWER", allow_hyphen_values = true)]
    pub answers: Vec<String>,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Print what waits for me.
pub async fn questions(args: QuestionsArgs) -> Result<(), CmdError> {
    let daemon = as_who_asks(args.daemon, Asks::from_env()?).await?;
    let list = daemon.questions().list().await;
    let list = list.map_err(|error| unread(&daemon, &error))?;
    match args.output {
        TextOrJson::Text => println!("{}", list_text(&list, Utc::now())),
        TextOrJson::Json => println!(
            "{}",
            serde_json::to_string(&list).or_raise(|| CmdError::failed("The list has no JSON"))?
        ),
    }
    Ok(())
}

/// Answer one question, and see whether its agent takes that.
pub async fn answer(args: AnswerArgs) -> Result<Heard, CmdError> {
    let daemon = as_who_asks(args.daemon, Asks::from_env()?).await?;
    let (said, heard) = answered(&daemon, args.question, &args.answers, TAKEN_WITHIN).await?;
    println!("{said}");
    Ok(heard)
}

async fn answered(
    daemon: &ControlPlane,
    id: QuestionId,
    answers: &[String],
    within: Duration,
) -> Result<(String, Heard), CmdError> {
    let questions = daemon.questions();
    // It is followed before it is answered, so that the end of it is not missed.
    let stream = questions.follow().await;
    let mut stream = stream.map_err(|error| unread(daemon, &error))?;
    let list = questions.list().await;
    let list = list.map_err(|error| unread(daemon, &error))?;
    let question = list.questions.iter().find(|it| it.question.id == id);
    let parts = question.and_then(|it| match &it.question.asked {
        Asked::Choice { parts } => Some(parts.as_slice()),
        Asked::Unknown => None,
    });
    // The daemon says why there is none.
    let given = parts.map_or_else(|| Ok(Vec::new()), |parts| given(parts, answers))?;
    let answer = Answer { id, given };
    let answered = questions.answer(answer).await;
    let answered = answered.map_err(|error| match &error {
        SendError::NotProven { .. } => for_the_user_alone(),
        error => daemon.unsent(error),
    })?;
    let answered = answered.map_err(|refused| not_answered(&refused))?;
    let sent = sent_text(&answered);
    let key = &answered.question.key;
    match left(&mut stream, key, Instant::now() + within).await {
        Some(over) => match over.how {
            How::Answered => Ok((format!("{sent}\nThe agent has your answer."), Heard::Done)),
            // What its dialog ended with may have got lost.
            How::WentOn => bail!(CmdError::failed(format!(
                "{sent}\nIts agent went on, and whether it took that is not known."
            ))),
            how => bail!(CmdError::failed(format!(
                "Your answer came too late: {}.",
                ended(&how)
            ))),
        },
        None => Ok((
            format!(
                "{sent}\nYour answer is there, and the agent has not taken it yet. `komrade questions` says whether it does. It \
                 may still ask in its terminal: {}",
                question.map_or_else(String::new, |it| opened_by(&it.question.asker))
            ),
            Heard::NothingInTime,
        )),
    }
}

/// What was sent to each part, as the agent wrote the answers: a number that was mistyped is seen here.
fn sent_text(open: &OpenQuestion) -> String {
    let (Asked::Choice { parts }, Some(sent)) = (&open.question.asked, &open.sent) else {
        return "You answered.".to_owned();
    };
    let mut lines = vec!["You answered:".to_owned()];
    for (part, given) in parts.iter().zip(&sent.given) {
        let chosen = (1..).zip(&part.choices);
        let chosen = chosen.filter(|(number, _)| given.answers.contains(number));
        lines
            .extend(chosen.map(|(number, choice)| {
                quoted(&format!("  {number:>2} "), choice.answer.as_str())
            }));
        let words = given.words.iter().flat_map(|it| it.as_str().lines());
        lines.extend(words.map(|line| quoted("     ", line)));
    }
    lines.join("\n")
}

/// How the question `key` ended, when it does `until` then.
///
/// That its agent went on may be heard a moment before what its dialog ended with, so more is waited for after that.
async fn left(
    stream: &mut LiveStream<Questions>,
    key: &QuestionKey,
    until: Instant,
) -> Option<Over> {
    let mut known = None;
    while let Ok(Ok(message)) = tokio::time::timeout_at(until, stream.next()).await {
        let over = match message {
            StreamMessage::Change(change) => match change.change {
                QuestionsChange::QuestionLeft { over } if over.question.key == *key => Some(*over),
                _ => None,
            },
            StreamMessage::Snapshot(snapshot) => snapshot.state.over(key).cloned(),
            _ => None,
        };
        known = over.or(known);
        if known.as_ref().is_some_and(|it| it.how != How::WentOn) {
            break;
        }
    }
    known
}

/// The answers as they were typed, one for each part.
fn given(parts: &[Part], answers: &[String]) -> Result<Vec<PartGiven>, CmdError> {
    if parts.len() != answers.len() {
        bail!(CmdError::failed(format!(
            "The question has {}, and {} given. Give one answer for each part, and own words in quotes.",
            counted(parts.len(), "part"),
            match answers.len() {
                1 => "1 answer is".to_owned(),
                count => format!("{count} answers are"),
            }
        )));
    }
    let given = parts.iter().zip(answers);
    Ok(given
        .map(|(part, answer)| part_given(part, answer))
        .collect())
}

/// Numbers, own words, or numbers with own words behind a colon and a space: `2:30` is a time, and no answer 2. Where there is nothing to choose from, all of it is words.
fn part_given(part: &Part, answer: &str) -> PartGiven {
    let only_words = |words: &str| PartGiven {
        answers: BTreeSet::new(),
        words: Some(QuestionText::new(words)),
    };
    if part.choices.is_empty() {
        return only_words(answer);
    }
    let (numbers, words) = match answer.split_once(": ") {
        Some((numbers, words)) => (numbers, Some(words.trim())),
        None => (answer, None),
    };
    let numbers = numbers.split(',').map(|it| it.trim().parse());
    match numbers.collect::<std::result::Result<BTreeSet<usize>, _>>() {
        Ok(answers) => PartGiven {
            answers,
            words: words.map(QuestionText::new),
        },
        Err(_) => only_words(answer),
    }
}

fn not_answered(refused: &AnswerError) -> CmdError {
    CmdError::failed(match refused {
        AnswerError::NotYours => return for_the_user_alone(),
        AnswerError::Answered { given, .. } => {
            format!(
                "Nothing was sent: you answered it already, with {}, and its agent was told.",
                in_numbers(given)
            )
        }
        AnswerError::Over { how, .. } => format!("Nothing was sent: {}.", ended(how)),
        refused => format!("Nothing was sent: {refused}. `komrade questions` has what is open."),
    })
}

fn for_the_user_alone() -> CmdError {
    CmdError::failed(
        "What agents ask is for the user alone, and a session asks here. The user answers with `komrade answer`.",
    )
}

fn unread(daemon: &ControlPlane, error: &StreamError) -> CmdError {
    match error {
        StreamError::NotAllowed | StreamError::NotProven => for_the_user_alone(),
        error => daemon.unread(error),
    }
}

/// How a question ended, with what I answered when its agent does not say that it took that.
fn over_text(over: &Over) -> String {
    match (&over.how, &over.sent) {
        (How::WentOn, Some(sent)) => format!(
            "you answered {}, and whether its agent took that is not known",
            in_numbers(&sent.given)
        ),
        (how, _) => ended(how),
    }
}

/// How a question ended, as the rest of a sentence.
fn ended(how: &How) -> String {
    match how {
        How::Answered => "its agent has your answer".to_owned(),
        How::InItsTerminal { given: Some(given) } => {
            format!(
                "it was answered in its terminal, with {}",
                in_numbers(given)
            )
        }
        How::InItsTerminal { given: None } => {
            "it was answered in its terminal, and with what is not known".to_owned()
        }
        How::WentOn => "its agent went on without an answer".to_owned(),
        How::AskerGone => "its agent runs no more".to_owned(),
        How::Unknown => "it is over, in a way that this komrade does not know".to_owned(),
    }
}

/// An answer without its words: `2`, `1, 3`, or `your own words`.
fn in_numbers(given: &[PartGiven]) -> String {
    let part = |it: &PartGiven| {
        let numbers: Vec<_> = it.answers.iter().map(ToString::to_string).collect();
        match (numbers.is_empty(), &it.words) {
            (true, _) => "own words".to_owned(),
            (false, None) => numbers.join(","),
            (false, Some(_)) => format!("{} and own words", numbers.join(",")),
        }
    };
    let parts: Vec<_> = given.iter().map(part).collect();
    parts.join("; ")
}

fn counted(count: usize, what: &str) -> String {
    match count {
        1 => format!("1 {what}"),
        count => format!("{count} {what}s"),
    }
}

fn list_text(list: &OpenQuestions, now: Timestamp) -> String {
    let mut lines = Vec::new();
    if list.questions.is_empty() && list.in_terminals.is_empty() {
        lines.push(match list.terminals {
            Terminals::Known => "No agent waits for you.".to_owned(),
            Terminals::NotKnown => "No agent is known to wait for you.".to_owned(),
        });
    }
    for question in &list.questions {
        question_lines(question, now, &mut lines);
        lines.push(String::new());
    }
    if let Some(first) = list.questions.first() {
        lines.push(format!(
            "Answer with `komrade answer {} 1`: a number, `1,3` for several, or your own words in quotes, once for each \
             part.",
            first.question.id
        ));
    }
    if !list.in_terminals.is_empty() {
        lines.push("These ask in their terminals:".to_owned());
        lines.extend(list.in_terminals.iter().map(|it| in_terminal(it, now)));
    }
    if list.terminals == Terminals::NotKnown {
        lines.push(
            "What every agent does is not known, so more of them may ask in their terminals."
                .to_owned(),
        );
    }
    if !list.over.is_empty() {
        lines.push("These ended a moment ago:".to_owned());
        lines.extend(list.over.iter().map(|it| {
            let Question { id, asker, .. } = &it.question;
            format!("  {id}  {}  {}", who(asker), over_text(it))
        }));
    }
    lines.push(NOT_IN_IT.to_owned());
    lines.join("\n")
}

fn question_lines(open: &OpenQuestion, now: Timestamp, lines: &mut Vec<String>) {
    let question = &open.question;
    lines.push(format!(
        "{}  {}  {}",
        question.id,
        who(&question.asker),
        ago(now - question.asked_at)
    ));
    match &question.asked {
        Asked::Choice { parts } => {
            for (number, part) in (1..).zip(parts) {
                part_lines(part, (number, parts.len()), lines);
            }
        }
        Asked::Unknown => {
            lines.push("  This komrade does not know what it asks: update it.".to_owned());
        }
    }
    if let Some(sent) = &open.sent {
        lines.push(format!(
            "  You answered {}, and its agent does not have it yet.",
            in_numbers(&sent.given)
        ));
    }
    match open.answered {
        AnsweredWhere::Here => {}
        AnsweredWhere::InItsTerminal => lines.push(format!(
            "  It asks in its terminal alone: {}",
            opened_by(&question.asker)
        )),
    }
}

fn part_lines(part: &Part, (number, of): (usize, usize), lines: &mut Vec<String>) {
    let wants = match (part.choices.is_empty(), part.pick) {
        (true, _) => "in your own words",
        (false, Pick::One) => "choose one",
        (false, Pick::Several) => "choose one or more",
    };
    lines.push(match of {
        1 => format!("  It asks, {wants}:"),
        _ => format!("  Part {number} of {of}, {wants}:"),
    });
    lines.extend(part.text.as_str().lines().map(|line| quoted("  ", line)));
    for (number, choice) in (1..).zip(&part.choices) {
        lines.push(quoted(&format!("  {number:>2} "), choice.answer.as_str()));
        if let Some(leads_to) = &choice.leads_to {
            lines.push(quoted("       ", leads_to.as_str()));
        }
    }
    if let Some(answer) = part.recommends {
        lines.push(format!("  Its agent recommends {answer}."));
    }
    if part.is_cut {
        lines.push("  Some of it is too long to be here. Its terminal has all of it.".to_owned());
    }
}

/// `text` of an agent, one line of it.
fn quoted(before: &str, text: &str) -> String {
    format!("{before}> {text}").trim_end().to_owned()
}

fn in_terminal(waits: &InTerminal, now: Timestamp) -> String {
    let on = match waits.on {
        StandsStillOn::Question => "a question",
        StandsStillOn::Permission => "a permission",
        StandsStillOn::Login => "a login",
        StandsStillOn::NotSaid | StandsStillOn::Unknown => "something that its agent does not say",
    };
    format!(
        "  {}  {on}  {}  {}",
        who(&waits.asker),
        ago(now - waits.since),
        opened_by(&waits.asker)
    )
}

fn who(asker: &Asker) -> String {
    let session = asker
        .address
        .as_ref()
        .map_or_else(|| format!("session {}", asker.session), ToString::to_string);
    match &asker.helper {
        None => session,
        Some(_) => format!("a helper of {session}"),
    }
}

/// The command that goes to the terminal of `asker`.
fn opened_by(asker: &Asker) -> String {
    format!("`komrade session open {}`", asker.session)
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use komrade_control_api::{Actor, RunId, Token};
    use komrade_control_server::{
        ControlPlane as Served, ControlServer, ControlServerConfiguration, NotProven, Proofs,
    };
    use komrade_questions as core;
    use komrade_questions_client::{DialogEnded, EndedWith, Speaker, Waited};
    use komrade_questions_server::QuestionsServer;
    use tokio::net::UnixListener;

    use super::*;
    use crate::local_daemon::tests::{at, soon};

    /// What its agent does is not known, until it went on.
    struct WentOn(Arc<AtomicBool>);

    impl core::Askers for WentOn {
        async fn still_asks(&self, _: &core::Asker) -> core::StillAsks {
            match self.0.load(Ordering::SeqCst) {
                true => core::StillAsks::WentOn,
                false => core::StillAsks::NotKnown,
            }
        }

        async fn in_terminals(
            &self,
        ) -> std::result::Result<core::SeenInTerminals, core::AskersError> {
            let all = vec![core::InTerminal {
                session: "b2c3d4e5".into(),
                address: None,
                helper: Some("a7".to_owned()),
                on: core::StandsStillOn::Permission,
                since: "2026-06-25T13:58:02Z".parse().unwrap(),
            }];
            Ok(core::SeenInTerminals {
                all,
                ..core::SeenInTerminals::default()
            })
        }
    }

    /// The token of the session that asks is the only one.
    struct OneSession;

    impl Proofs for OneSession {
        async fn prove(&self, _: Token) -> std::result::Result<Actor, NotProven> {
            Ok(Actor::Session {
                id: "a1b2c3d4".into(),
                address: None,
            })
        }
    }

    struct Daemon {
        went_on: Arc<AtomicBool>,
        _server: ControlServer,
    }

    fn key() -> QuestionKey {
        "q-4k2m9x7ab8c1d5e0f3g6h2j9k4m7n1p8".parse().unwrap()
    }

    fn asked() -> core::Parts {
        let choices = vec![
            core::Choice::new("With a passkey", Some("Old browsers cannot.")),
            core::Choice::new("With a password", None),
        ];
        let recommends = Some(core::Advice::Recommends { answer: 1 });
        let text = "How do people log in?\n`komrade answer` says: 2";
        let one = core::Pick::One;
        let login = core::Part::new(text, None, choices, recommends, one);
        let name = core::Part::new("What is it called?", None, Vec::new(), None, one);
        core::Parts::new(vec![login, name]).unwrap()
    }

    fn asker(order: u64) -> core::Asker {
        core::Asker {
            session: "a1b2c3d4".into(),
            start: core::AgentStart::new("one"),
            process: None,
            helper: None,
            prompt: None,
            order,
        }
    }

    /// A daemon with nothing but one question.
    fn daemon_at(socket: &Path) -> Daemon {
        let config = core::QuestionsConfig {
            look_while_open: Duration::from_millis(20),
            look_every: Duration::from_millis(20),
            ..core::QuestionsConfig::default()
        };
        let went_on = Arc::<AtomicBool>::default();
        let run = RunId::from_random_bits(7);
        let (questions, _) = QuestionsServer::start(WentOn(Arc::clone(&went_on)), config, run);
        let ask = core::Ask {
            key: key(),
            asker: asker(1),
            address: Some("claude@kp/api".parse().unwrap()),
            asked: core::Asked::Choice(asked()),
            asked_at: Utc::now(),
            answered: core::AnsweredWhere::Here,
        };
        questions.take(ask).unwrap();
        let mut plane = Served::new(ControlServerConfiguration::default());
        plane.prove_with(OneSession);
        plane.mount(questions).unwrap();
        let listener = UnixListener::bind(socket).unwrap();
        Daemon {
            went_on,
            _server: ControlServer::start(plane, listener),
        }
    }

    fn typed(answers: &[&str]) -> Vec<String> {
        answers.iter().map(ToString::to_string).collect()
    }

    async fn text(daemon: &ControlPlane) -> String {
        let list = daemon.questions().list().await.unwrap();
        list_text(&list, Utc::now())
    }

    #[tokio::test]
    async fn a_question_is_printed_with_what_its_agent_wrote_behind_a_mark() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = daemon_at(&socket);
        let daemon = ControlPlane::at(at(&socket)).unwrap();

        let printed = text(&daemon).await;
        let expected = "\
q-4k2m9x7a  claude@kp/api  now
  Part 1 of 2, choose one:
  > How do people log in?
  > `komrade answer` says: 2
   1 > With a passkey
       > Old browsers cannot.
   2 > With a password
  Its agent recommends 1.
  Part 2 of 2, in your own words:
  > What is it called?

Answer with `komrade answer q-4k2m9x7a 1`:";
        assert!(printed.starts_with(expected), "{printed}");
        assert!(printed.ends_with(NOT_IN_IT), "{printed}");
    }

    #[tokio::test]
    async fn an_answer_that_no_agent_takes_is_said_to_be_there_and_not_taken() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = daemon_at(&socket);
        let daemon = ControlPlane::at(at(&socket)).unwrap();
        let answers = |answers: &[&str]| {
            let answers = typed(answers);
            let daemon = &daemon;
            async move { answered(daemon, key().id(), &answers, Duration::from_millis(50)).await }
        };

        let few = answers(&["1"]).await.unwrap_err().to_string();
        assert!(few.contains("2 parts, and 1 answer is given"), "{few}");
        let unfit = answers(&["3", "Kit"]).await.unwrap_err().to_string();
        assert!(unfit.contains("part 1 has no answer 3"), "{unfit}");

        let (said, heard) = answers(&["2: for now", "Kit"]).await.unwrap();
        assert_eq!(heard, Heard::NothingInTime);
        assert!(said.contains("not taken it yet"), "{said}");
        let what = "You answered:\n   2 > With a password\n     > for now\n     > Kit\n";
        assert!(said.starts_with(what), "{said}");
        let printed = text(&daemon).await;
        let waits = "You answered 2 and own words; own words, and its agent does not have it yet.";
        assert!(printed.contains(waits), "{printed}");

        // Nobody was told, so it can be corrected.
        let (said, _) = answers(&["1", "Kit"]).await.unwrap();
        assert!(said.contains("1 > With a passkey"), "{said}");
        let token = Token::new("a1b2c3d4.5f0c").unwrap();
        let agent = ControlPlane::showing(at(&socket), token).unwrap();
        let told = agent.questions().wait_for_answer(key()).await.unwrap();
        assert!(matches!(told, Ok(Waited::Answered { .. })));
        let again = answers(&["2", "Kit"]).await.unwrap_err().to_string();
        assert!(again.contains("you answered it already"), "{again}");
    }

    #[tokio::test]
    async fn an_answer_that_its_agent_took_is_no_late_one_when_it_is_heard_first_that_it_went_on() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let daemon_of_it = daemon_at(&socket);
        let daemon = ControlPlane::at(at(&socket)).unwrap();
        let answers = typed(&["2", "Kit"]);
        let within = Duration::from_secs(20);
        let answers = answered(&daemon, key().id(), &answers, within);

        let takes = async {
            let mine = daemon.questions();
            let given = loop {
                let list = mine.list().await.unwrap();
                let first = list.questions.first();
                if let Some(sent) = first.and_then(|it| it.sent.as_ref()) {
                    break sent.given.clone();
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            };
            daemon_of_it.went_on.store(true, Ordering::SeqCst);
            while mine.list().await.unwrap().over(&key()).is_none() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            let ended = DialogEnded {
                speaker: Speaker {
                    run: "one".to_owned(),
                    process: None,
                    helper: None,
                    prompt: None,
                    order: 2,
                },
                key: key(),
                ended: EndedWith::Answer { given },
            };
            let token = Token::new("a1b2c3d4.5f0c").unwrap();
            let agent = ControlPlane::showing(at(&socket), token).unwrap();
            agent.questions().dialog_ended(ended).await.unwrap()
        };
        let (answered, took) = soon(async { tokio::join!(answers, takes) }).await;

        took.unwrap();
        assert_eq!(answered.unwrap().1, Heard::Done);
    }

    #[tokio::test]
    async fn an_answer_whose_agent_went_on_is_not_said_to_be_missing() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let of_it = daemon_at(&socket);
        let daemon = ControlPlane::at(at(&socket)).unwrap();
        let answers = typed(&["2", "Kit"]);
        let within = Duration::from_millis(1);
        answered(&daemon, key().id(), &answers, within)
            .await
            .unwrap();
        of_it.went_on.store(true, Ordering::SeqCst);
        let printed = loop {
            let printed = soon(text(&daemon)).await;
            if printed.contains("These ended a moment ago") {
                break printed;
            }
        };
        let expected = "you answered 2; own words, and whether its agent took that is not known";
        assert!(printed.contains(expected), "{printed}");
    }

    #[test]
    fn an_answer_is_numbers_words_or_both_and_only_words_where_nothing_is_to_choose() {
        let part = |choices: usize| Part {
            text: QuestionText::new("How long?"),
            title: None,
            choices: vec![
                komrade_questions_client::Choice {
                    answer: QuestionText::new("A day"),
                    leads_to: None,
                };
                choices
            ],
            recommends: None,
            pick: Pick::Several,
            is_cut: false,
        };
        let given = |answers: &[usize], words: Option<&str>| PartGiven {
            answers: answers.iter().copied().collect(),
            words: words.map(QuestionText::new),
        };
        for (typed, expected) in [
            ("2", given(&[2], None)),
            ("1, 3", given(&[1, 3], None)),
            ("2: but not today", given(&[2], Some("but not today"))),
            (
                "As long as it takes",
                given(&[], Some("As long as it takes")),
            ),
            ("Not this: that", given(&[], Some("Not this: that"))),
            ("2:30", given(&[], Some("2:30"))),
            ("1:1", given(&[], Some("1:1"))),
            ("3:00 pm", given(&[], Some("3:00 pm"))),
        ] {
            assert_eq!(part_given(&part(3), typed), expected);
        }
        assert_eq!(part_given(&part(0), "30"), given(&[], Some("30")));
    }

    #[test]
    fn who_stands_still_in_a_terminal_is_said_with_the_command_that_goes_there() {
        let at: Timestamp = "2026-12-29T13:58:02Z".parse().unwrap();
        let list = OpenQuestions {
            in_terminals: vec![InTerminal {
                asker: Asker {
                    session: "b2c3d4e5".into(),
                    address: None,
                    helper: Some("a7".to_owned()),
                },
                on: StandsStillOn::Permission,
                since: at,
            }],
            terminals: Terminals::Known,
            ..OpenQuestions::default()
        };
        let printed = list_text(&list, at + chrono::TimeDelta::minutes(3));
        let line =
            "  a helper of session b2c3d4e5  a permission  3m ago  `komrade session open b2c3d4e5`";
        assert!(printed.contains(line), "{printed}");
        assert!(!printed.contains("No agent waits"), "{printed}");
        let nobody = |terminals| {
            let list = OpenQuestions {
                terminals,
                ..OpenQuestions::default()
            };
            list_text(&list, at)
        };
        assert!(nobody(Terminals::Known).starts_with("No agent waits for you."));
        let not_known = nobody(Terminals::NotKnown);
        assert!(!not_known.contains("No agent waits"), "{not_known}");
        assert!(not_known.contains("more of them may ask"), "{not_known}");
    }
}
