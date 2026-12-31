//! The question whether something may end though work is lost with it, or an agent cut off. `komrade stop` and
//! `komrade workspace archive` and `rm` ask it in a popup when they have no terminal of their own: `! komrade stop` in an
//! agent has none.

use std::io::{BufRead, Write};
use std::process::ExitCode;

use clap::{Args, ValueEnum};
use komrade_session::{Question, QuestionAnswer, Seat, SeatError, TerminalName};
use komrade_workspaces_client::UnfinishedEnd;

use crate::shell::{quoted, quoted_text};

/// What becomes of the work, once it is ended. The branch of a worktree stays in its clone.
const WORK_GOES: &str = "What is not committed is lost, and so is every repository inside.\n\
     The commits of its branch stay on it: on no remote, in this clone alone.";

/// What becomes of files without their `.git`.
const FILES_STAY: &str =
    "The files without a `.git` stay where they are, and Komrade forgets them.";

/// What becomes of the agents.
const AGENTS_GO: &str = "An agent that works is cut off, and its session ends.";

/// An end that was begun before, and is not finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Begun {
    Archiving,
    Removing,
}

impl From<UnfinishedEnd> for Begun {
    fn from(end: UnfinishedEnd) -> Self {
        match end {
            UnfinishedEnd::Archiving => Self::Archiving,
            UnfinishedEnd::Removing => Self::Removing,
        }
    }
}

impl Begun {
    /// What comes of it when I say no now.
    pub fn goes_on(self) -> &'static str {
        match self {
            Self::Archiving => {
                "The workspace began to be archived before, and that is not finished.\n\
                 The daemon goes on with it by itself, at the latest at its next start,\n\
                 also when you say no now, unless work would be lost or an agent works."
            }
            Self::Removing => {
                "The workspace began to be removed before, and that is not finished.\n\
                 The daemon goes on with it by itself, at the latest at its next start,\n\
                 also when you say no now, unless work would be lost or an agent works."
            }
        }
    }
}

/// What speaks against the end of something, each in words.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Held {
    /// The sessions with an agent that works, or that may.
    pub agents: Vec<String>,
    /// The work that would be lost.
    pub work: Vec<String>,
    /// The files that stay, and that komrade forgets.
    pub stay: Vec<String>,
    /// What a no does not call off.
    pub begun: Option<Begun>,
}

impl Held {
    /// All of it, as a list.
    pub fn listed(&self) -> String {
        let lines: Vec<_> = self.all().cloned().collect();
        bullets(&lines)
    }

    fn all(&self) -> impl Iterator<Item = &String> {
        self.agents.iter().chain(&self.work).chain(&self.stay)
    }

    /// What becomes of it once it is ended, and what goes on when it is not.
    pub fn what_goes(&self) -> String {
        let agents = (!self.agents.is_empty()).then_some(AGENTS_GO);
        let work = (!self.work.is_empty()).then_some(WORK_GOES);
        let stay = (!self.stay.is_empty()).then_some(FILES_STAY);
        let goes_on = self.begun.map(Begun::goes_on);
        let goes: Vec<_> = agents
            .into_iter()
            .chain(work)
            .chain(stay)
            .chain(goes_on)
            .collect();
        goes.join("\n")
    }
}

/// `lines` as a list.
pub fn bullets(lines: &[String]) -> String {
    let lines: Vec<_> = lines.iter().map(|line| format!("  · {line}")).collect();
    lines.join("\n")
}

/// Why there is no answer to a question that somebody could have seen.
pub const NOT_ANSWERED: &str =
    "the question in the tmux popup got no answer: another popup may be open";

/// Arguments for the question in the popup.
#[derive(Args)]
pub struct StopAskArgs {
    /// What would end, as "the workspace `kp/authz`"
    pub what: String,

    /// One session with an agent that works, or that may
    #[arg(long = "agents")]
    pub agents: Vec<String>,

    /// One thing that would be lost
    #[arg(long = "holds")]
    pub holds: Vec<String>,

    /// Files that would stay, and be forgotten
    #[arg(long = "stays")]
    pub stays: Vec<String>,

    /// How it began to end before
    #[arg(long, value_enum)]
    pub begun: Option<Begun>,
}

/// Why a question was not asked in a popup.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AskInPopupError {
    /// The program that asks is komrade itself, and the system does not say where that is.
    #[error("{reason}")]
    NoProgram { reason: String },
    #[error("{error}")]
    NotAsked { error: SeatError },
}

/// Asks in a popup over the terminal `over` whether `what` may end, though what is `held` goes with it.
pub async fn ask_in_popup(
    seat: &impl Seat,
    over: &TerminalName,
    what: &str,
    held: &Held,
) -> Result<QuestionAnswer, AskInPopupError> {
    let komrade = std::env::current_exe().map_err(|error| AskInPopupError::NoProgram {
        reason: error.to_string(),
    })?;
    let question = Question {
        title: " ☭ KOMRADE ".to_owned(),
        program: format!("{} {}", quoted(&komrade), arguments(what, held)),
        rows: rows(held),
    };
    let answer = seat.ask(over, &question).await;
    answer.map_err(|error| AskInPopupError::NotAsked { error })
}

/// The arguments that have komrade ask it, as a shell reads them.
fn arguments(what: &str, held: &Held) -> String {
    let mut arguments = "stop-ask".to_owned();
    let lists = [
        ("agents", &held.agents),
        ("holds", &held.work),
        ("stays", &held.stay),
    ];
    for (name, lines) in lists {
        for line in lines {
            arguments.push_str(&format!(" --{name}={}", quoted_text(line)));
        }
    }
    if let Some(begun) = held.begun.and_then(|it| it.to_possible_value()) {
        arguments.push_str(&format!(" --begun={}", begun.get_name()));
    }
    arguments.push_str(&format!(" -- {}", quoted_text(what)));
    arguments
}

/// How many lines the question takes. A popup that is higher than the terminal it is over is made smaller.
fn rows(held: &Held) -> u16 {
    let width = usize::from(Question::COLUMNS);
    let lines = held
        .all()
        .map(|line| (line.chars().count() + 4).div_ceil(width));
    let around = held.what_goes().lines().count() + 7;
    u16::try_from(lines.sum::<usize>() + around).unwrap_or(u16::MAX)
}

/// The question in the popup, which is answered with the exit code: yes only on a `y`.
pub fn stop_ask(args: StopAskArgs) -> ExitCode {
    let held = Held {
        agents: args.agents,
        work: args.holds,
        stay: args.stays,
        begun: args.begun,
    };
    println!();
    println!(" Komrade, {} still holds", args.what);
    println!("{}", held.listed());
    for line in held.what_goes().lines() {
        println!(" {line}");
    }
    println!();
    print!(" Press y and Enter to end it anyway. Anything else spares it: ");
    let _ = std::io::stdout().flush();

    let mut answer = String::new();
    let _ = std::io::stdin().lock().read_line(&mut answer);
    if answer.trim().eq_ignore_ascii_case("y") {
        ExitCode::from(QuestionAnswer::YES)
    } else {
        ExitCode::from(QuestionAnswer::NO)
    }
}

#[cfg(test)]
mod tests {
    use komrade_session::{MemorySeat, SeatCall};

    use super::*;

    fn work(lines: &[&str]) -> Held {
        Held {
            work: lines.iter().map(ToString::to_string).collect(),
            ..Held::default()
        }
    }

    #[test]
    fn the_popup_is_as_high_as_what_it_lists() {
        let of_both = Held {
            agents: vec!["an agent".into()],
            ..work(&["uncommitted changes"])
        };

        assert_eq!(rows(&work(&["uncommitted changes"])), 10);
        assert_eq!(rows(&work(&[&"x".repeat(71), "y"])), 12);
        assert_eq!(rows(&of_both), 12);
    }

    #[tokio::test]
    async fn the_question_is_asked_over_the_terminal_with_the_program_that_answers_it() {
        let seat = MemorySeat::in_terminal("kp/authz/claude").answering(QuestionAnswer::Yes);
        let held = work(&["uncommitted changes"]);
        let over = TerminalName::new("kp/authz/claude");

        let answer = ask_in_popup(&seat, &over, "the workspace `kp/authz`", &held).await;

        assert_eq!(answer, Ok(QuestionAnswer::Yes));
        let calls = seat.calls();
        let [SeatCall::Ask(at, question)] = &calls[..] else {
            panic!("one question: {calls:?}");
        };
        assert_eq!(*at, over);
        assert_eq!(question.title, " ☭ KOMRADE ");
        assert_eq!(question.rows, 10);
        let asks = arguments("the workspace `kp/authz`", &held);
        assert!(
            question.program.ends_with(&format!(" {asks}")),
            "{question:?}"
        );
    }

    #[test]
    fn the_popup_is_told_of_the_agents_and_of_the_work_and_reads_the_same() {
        #[derive(clap::Parser)]
        struct Asked {
            #[command(flatten)]
            args: StopAskArgs,
        }
        let held = Held {
            agents: vec!["an agent that works, in `kp/authz/claude`".into()],
            work: vec![
                "`/git/kp/it's` has 2 files not committed".into(),
                "-x".into(),
            ],
            stay: vec!["files at `/git/kp/docs`".into()],
            begun: Some(Begun::Archiving),
        };
        let line = arguments("the workspace `kp/authz`", &held);

        // A shell splits it, as the one in the popup does.
        let print = format!("printf '%s\\n' {line}");
        let printed = std::process::Command::new("sh")
            .args(["-c", &print])
            .output();
        let printed = String::from_utf8(printed.unwrap().stdout).unwrap();
        let Asked { args } = <Asked as clap::Parser>::parse_from(printed.lines());

        assert_eq!(args.what, "the workspace `kp/authz`");
        assert_eq!((args.agents, args.holds), (held.agents, held.work));
        assert_eq!(args.stays, held.stay);
        assert_eq!(args.begun, held.begun);
    }

    #[test]
    fn only_what_is_there_is_said_to_go() {
        let agents = Held {
            agents: vec!["an agent".into()],
            ..Held::default()
        };

        assert_eq!(agents.what_goes(), AGENTS_GO);
        assert_eq!(work(&["a file"]).what_goes(), WORK_GOES);
        let stays = Held {
            stay: vec!["files at `/git/kp`".into()],
            ..Held::default()
        };
        assert_eq!(stays.what_goes(), FILES_STAY);
        assert_eq!(stays.listed(), "  · files at `/git/kp`");
    }

    #[test]
    fn an_end_that_goes_on_after_a_no_is_said_and_fits_in_the_popup() {
        let width = usize::from(Question::COLUMNS);
        for (begun, done) in [(Begun::Archiving, "archived"), (Begun::Removing, "removed")] {
            let held = Held {
                begun: Some(begun),
                ..work(&["a file"])
            };

            let said = held.what_goes();

            assert!(said.starts_with(WORK_GOES), "{said}");
            assert!(
                said.contains(&format!("began to be {done} before")),
                "{said}"
            );
            assert!(said.contains("also when you say no now"), "{said}");
            assert!(said.lines().all(|line| line.len() < width), "{said}");
            assert_eq!(rows(&held), rows(&work(&["a file"])) + 3);
        }
    }
}
