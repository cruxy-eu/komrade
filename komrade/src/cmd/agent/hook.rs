//! `komrade hook <cli>`: what every hook of an agent that komrade started runs, and `komrade hook <cli> --waits`, which
//! waits next to a dialog for my answer from elsewhere. `komrade hook <cli> --wakes` waits next to an agent whose turn is over,
//! until there is mail that is worth another one.

use std::fs::{File, Metadata};
use std::io::{Read as _, Write as _};
use std::os::fd::AsFd as _;
use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use komrade_agent_status::{AgentReport, AgentRun, Moment};
use komrade_agents::environment::{RUN, SESSION};
use komrade_agents::{
    AgentCli, AgentEvent, DialogHook, HookUse, Patience, SessionOfAgent, introduction_text,
};
use komrade_dirs::KomradeDirs;
use komrade_machine::agent_files::now;
use komrade_machine::dialog_files::DialogFiles;
use komrade_sessions_client::{Actor, SessionId};
use komrade_walkie_talkie_client::{AgentProcess, WalkieTalkieClient};
use rustix::io::Errno;
use rustix::process::{Pid, getppid, test_kill_process};
use tokio::time::Instant;

use crate::cmd::agent::AgentCliArg;
use crate::cmd::agent::dialog::{self, AgentOfHook, WaitsForMe};
use crate::cmd::agent::mail::{Handed, Hook};
use crate::cmd::agent::report::Reports;
use crate::cmd::agent::wake::WaitsToWake;
use crate::local_daemon::asking::{Asks, as_who_asks};
use crate::local_daemon::daemon_socket;

/// How long a hook may take, with what it is told read. Claude Code waits for the one at an interrupt and for the one as
/// a conversation begins, for two seconds. It holds one that runs in the background to no limit, not even to a `timeout`
/// of its own, so for those this is the only one there is.
const DONE_WITHIN: Duration = Duration::from_secs(1);

/// When a hook gives up on a daemon that does not answer while the agent waits for it: from its start, once more for
/// saying that the mail was printed, and once more for the report where that [waits for the mail](mail_then_report).
const ANSWERED_WITHIN: Duration = Duration::from_millis(200);

/// Says what the agent does now, tells it of its session, hands it its mail, and always succeeds: a hook never keeps an
/// agent from going on. It prints nothing but what it says to the agent.
pub async fn hook(cli: AgentCliArg) -> ExitCode {
    let moment = now();
    let since = Instant::now();
    let _ = tokio::time::timeout(DONE_WITHIN, say(cli.into(), moment, since)).await;
    // The end of `main` would wait for a read of the input that nobody closes.
    std::process::exit(0)
}

/// How often the hook that waits looks whether its agent still runs. One that is killed ends none of its hooks.
const LOOKS_AT_ITS_AGENT_EVERY: Duration = Duration::from_secs(5);

/// Waits for my answer to the dialog that it was called for, and prints it. It prints nothing for anything else, so that
/// nothing is ever allowed but a question that I answered. Claude Code ends it at an `Esc` and as it exits, and not when I
/// answer in the terminal: it ends then by what [the hook after the dialog](dialog::leave) left, or says.
pub async fn hook_that_waits(cli: AgentCliArg) -> ExitCode {
    let moment = now();
    tokio::select! {
        _ = wait_for_me(cli.into(), moment) => {}
        () = its_agent_is_gone() => {}
    }
    std::process::exit(0)
}

/// `None` when nothing was answered from here.
async fn wait_for_me(cli: AgentCli, moment: Moment) -> Option<()> {
    let of = OfSession::from_env(cli)?;
    let hook = cli.read_dialog(&told().await?)?;
    let socket = daemon_socket(std::env::var_os("KOMRADE_SOCKET").map(Into::into)).ok()?;
    let files = DialogFiles::new(KomradeDirs::from_env().ok()?.dialogs());
    let agent = AgentOfHook {
        session: of.session,
        run: of.run,
        process: of.process,
        moment,
    };
    let waits = WaitsForMe::at(hook, &agent, files, socket, Asks::from_env().ok()?)?;
    let given = waits.answer().await?;
    print_out(&cli.dialog_answer(waits.dialog(), &given)?).ok()
}

/// Waits until the agent whose turn ended is to begin another one, and prints what wakes it. It prints nothing when it is
/// not to wait any more, which the hook in the plugin takes for no reason to wake.
pub async fn hook_that_wakes(cli: AgentCliArg) -> ExitCode {
    let since = now().order;
    let _ = wake(cli.into(), since).await;
    std::process::exit(0)
}

/// `None` when nothing woke it.
async fn wake(cli: AgentCli, since: u64) -> Option<()> {
    let of = OfSession::from_env(cli)?;
    let conversation = cli.read_end_of_turn(&told().await?)?;
    let process = of.process?;
    let agent = AgentProcess {
        run: of.run.as_str().to_owned(),
        process,
    };
    let socket = daemon_socket(std::env::var_os("KOMRADE_SOCKET").map(Into::into)).ok()?;
    let waits = WaitsToWake::new(agent, &conversation, since, socket, Asks::from_env().ok()?);
    let text = tokio::select! {
        text = waits.text(cli) => text?,
        () = is_gone(process) => return None,
    };
    print_out(&text).ok()
}

/// The parent of this hook is a shell, which would outlive the agent as this does.
async fn is_gone(process: u32) {
    let agent = i32::try_from(process).ok().and_then(Pid::from_raw);
    while agent.is_some_and(|agent| test_kill_process(agent) != Err(Errno::SRCH)) {
        tokio::time::sleep(LOOKS_AT_ITS_AGENT_EVERY).await;
    }
}

/// The hook becomes this process, so its parent is the agent CLI.
async fn its_agent_is_gone() {
    let agent = getppid();
    while getppid() == agent {
        tokio::time::sleep(LOOKS_AT_ITS_AGENT_EVERY).await;
    }
}

/// Which agent of which session a hook runs for.
struct OfSession {
    session: SessionId,
    run: AgentRun,
    process: Option<u32>,
}

impl OfSession {
    /// `None` when it is no agent that komrade started in the terminal of a session.
    fn from_env(cli: AgentCli) -> Option<Self> {
        // It is a copy of the agent, or was moved out of the terminal of the session.
        if std::env::var_os(cli.background_variable()).is_some() {
            return None;
        }
        let process = std::env::var(cli.process_variable()).ok();
        Some(Self {
            session: SessionId::from(std::env::var(SESSION).ok()?),
            run: AgentRun::new(std::env::var(RUN).ok()?),
            process: process.and_then(|process| process.parse().ok()),
        })
    }
}

/// What the agent CLI says on the input.
async fn told() -> Option<String> {
    let told = tokio::task::spawn_blocking(|| {
        let mut told = String::new();
        std::io::stdin().read_to_string(&mut told).map(|_| told)
    });
    told.await.ok()?.ok()
}

fn print_out(answer: &str) -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    out.write_all(answer.as_bytes())?;
    out.flush()
}

/// `None` when there is nothing to say.
async fn say(cli: AgentCli, moment: Moment, since: Instant) -> Option<()> {
    let OfSession {
        session,
        run,
        process,
    } = OfSession::from_env(cli)?;
    let told = told().await?;
    let socket = daemon_socket(std::env::var_os("KOMRADE_SOCKET").map(Into::into)).ok()?;
    let asks = Asks::from_env().ok();
    let reporter = asks.clone().unwrap_or(Asks::Me);
    let reports = Reports::to(&KomradeDirs::from_env().ok()?, socket, reporter);
    let output = std::io::stdout().as_fd().try_clone_to_owned();
    let prints = output.map_or(Prints::ForNobody, |it| Prints::into(&it.into()));
    let called = Called {
        cli,
        session,
        run,
        process,
        told,
        prints,
        moment,
        since,
        answered_within: ANSWERED_WITHIN,
    };
    called.answer(&reports, asks, print_out).await;
    Some(())
}

/// What becomes of what a hook prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Prints {
    ForTheAgent,
    /// Its output is `/dev/null`, as the hooks of an older komrade have it, which an agent keeps until it exits.
    ForNobody,
}

impl Prints {
    fn into(output: &File) -> Self {
        let device = |file: std::io::Result<Metadata>| {
            let file = file.ok()?;
            file.file_type().is_char_device().then(|| file.rdev())
        };
        let null = device(std::fs::metadata("/dev/null"));
        if null.is_some() && device(output.metadata()) == null {
            Self::ForNobody
        } else {
            Self::ForTheAgent
        }
    }
}

/// A hook that an agent CLI called.
struct Called {
    cli: AgentCli,
    session: SessionId,
    run: AgentRun,
    process: Option<u32>,
    /// What the agent CLI wrote on its input.
    told: String,
    prints: Prints,
    moment: Moment,
    since: Instant,
    /// [`ANSWERED_WITHIN`], but for a test, which may run on a machine that is busy.
    answered_within: Duration,
}

impl Called {
    async fn answer(
        self,
        reports: &Reports,
        asks: Option<Asks>,
        print: impl FnOnce(&str) -> std::io::Result<()>,
    ) {
        let Self {
            cli,
            session,
            run,
            process,
            told,
            prints,
            moment,
            since,
            answered_within,
        } = self;
        let hook_use = match prints {
            Prints::ForTheAgent => cli.read_hook_use(&told),
            Prints::ForNobody => cli.read_hook_use(&told).for_nobody(),
        };
        let answered_by = since
            + match hook_use.patience() {
                Patience::Short => answered_within,
                Patience::Long => answered_within.max(DONE_WITHIN),
            };
        let begins = hook_use == HookUse::Beginning;
        let hook = process.and_then(|process| {
            let HookUse::Mail(at) = hook_use else {
                return None;
            };
            Some(Hook {
                cli,
                agent: AgentProcess {
                    run: run.as_str().to_owned(),
                    process,
                },
                at,
                order: moment.order,
            })
        });
        let event = cli.read_hook(&told);
        let dialog = cli.read_dialog(&told).map(|hook| {
            let (session, run) = (session.clone(), run.clone());
            (
                AgentOfHook {
                    session,
                    run,
                    process,
                    moment,
                },
                hook,
            )
        });
        let may_hold_the_turn = hook.as_ref().is_some_and(|it| it.at.may_hold_the_turn());
        let report = async |event: Option<AgentEvent>, told_by| {
            if let Some(event) = event {
                let report = AgentReport {
                    cli,
                    run,
                    process,
                    moment,
                    conversation: cli.read_conversation(&told),
                    wants: cli.read_wants(&told),
                    event,
                };
                let sent = reports.send_and_tell_until(session, report, told_by);
                sent.await;
            }
        };
        let of_dialog = {
            let asks = asks.clone().filter(|_| hook.is_none());
            async move {
                let Some((agent, hook)) = dialog else {
                    return;
                };
                // The daemon is told once it is on disk: the hook that waits for my answer reads there that its dialog is
                // over, and would ask the daemon again. What the agent does waits for neither.
                dialog::leave(&reports.dialogs, &agent, &hook).await;
                let told_by = answered_by.max(Instant::now() + answered_within);
                if let Some(asks) = asks {
                    let said = say_of_dialog(&agent, &hook, reports.socket.clone(), asks);
                    let _ = tokio::time::timeout_at(told_by, said).await;
                }
            }
        };
        let mail = async {
            match (hook, asks) {
                (Some(hook), Some(asks)) => {
                    hand_over(hook, reports.socket.clone(), asks, print).await
                }
                (None, Some(asks)) if begins => {
                    introduce(cli, reports.socket.clone(), asks, print).await;
                    None
                }
                _ => None,
            }
        };
        let of_agent = async {
            let handed = match may_hold_the_turn {
                true => {
                    let report = async |turn| {
                        let event = match turn {
                            Turn::Held => event.map(AgentEvent::held),
                            Turn::Ends => event,
                        };
                        report(event, Instant::now() + answered_within).await;
                    };
                    mail_then_report(report, mail, answered_by).await
                }
                false => side_by_side(report(event, answered_by), mail, answered_by).await,
            };
            if let Some((radio, Handed::Mail(printed))) = handed {
                let said = printed.say(&radio, now().order);
                let _ = tokio::time::timeout(answered_within, said).await;
            }
        };
        tokio::join!(of_dialog, of_agent);
    }
}

/// Neither waits for the other, or the agent would wait for both. The mail is given up at `mail_by` and comes with a later
/// hook, and the report goes on: nothing says it again. What the mail brought is there once both are done.
async fn side_by_side<T>(
    report: impl Future<Output = ()>,
    mail: impl Future<Output = Option<T>>,
    mail_by: Instant,
) -> Option<T> {
    let ((), mail) = tokio::join!(report, tokio::time::timeout_at(mail_by, mail));
    mail.ok().flatten()
}

/// What became of a turn that was about to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    /// The agent goes on with what its hook printed.
    Held,
    Ends,
}

/// The report waits for the mail, which decides what there is to report: an agent that was handed some goes on, and must
/// not count as done meanwhile. The mail is given up at `mail_by`.
async fn mail_then_report<T>(
    report: impl AsyncFnOnce(Turn),
    mail: impl Future<Output = Option<T>>,
    mail_by: Instant,
) -> Option<T> {
    let mail = tokio::time::timeout_at(mail_by, mail).await.ok().flatten();
    report(match mail {
        Some(_) => Turn::Held,
        None => Turn::Ends,
    })
    .await;
    mail
}

/// What was printed, with whom to tell. `None` when nothing was.
async fn hand_over(
    hook: Hook,
    socket: PathBuf,
    asks: Asks,
    print: impl FnOnce(&str) -> std::io::Result<()>,
) -> Option<(WalkieTalkieClient, Handed)> {
    // Whoever shows no token is the user, whose mail is not for an agent.
    if asks == Asks::Me {
        return None;
    }
    let daemon = as_who_asks(Some(socket).into(), asks).await.ok()?;
    let radio = daemon.walkie_talkie();
    let handed = hook.hand_over(&radio, print).await?;
    Some((radio, handed))
}

/// Says what its dialog does, next to the report.
async fn say_of_dialog(
    agent: &AgentOfHook,
    hook: &DialogHook,
    socket: PathBuf,
    asks: Asks,
) -> Option<()> {
    let daemon = as_who_asks(Some(socket).into(), asks).await.ok()?;
    dialog::say(&daemon.questions(), agent, hook).await;
    Some(())
}

/// Tells the agent what session it is in. One without an address is told nothing: it gets no mail, and cannot ask.
async fn introduce(
    cli: AgentCli,
    socket: PathBuf,
    asks: Asks,
    print: impl FnOnce(&str) -> std::io::Result<()>,
) -> Option<()> {
    let daemon = as_who_asks(Some(socket).into(), asks).await.ok()?;
    let actor = daemon.sessions().who_am_i().await;
    let Actor::Session {
        address: Some(address),
        ..
    } = actor.ok()?.ok()?
    else {
        return None;
    };
    let text = introduction_text(&SessionOfAgent {
        address: address.to_string(),
    });
    print(&cli.beginning_answer(&text)).ok()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use komrade_agents::{AgentState, Speaker};
    use komrade_sessions_client::{Place, Token};
    use komrade_walkie_talkie_client::{Delivery, DeliveryError};
    use tokio::sync::Barrier;

    use super::*;
    use crate::cmd::agent::mail::tests::{delivery, nothing, one_waits};
    use crate::local_daemon::fake::{Answers, FakeDaemon, Mail, TOKEN_OF_THE_SESSION, session_in};
    use crate::local_daemon::tests::soon;

    /// What a whole hook at the end of a turn prints and asks the daemon, which answers `delivered`.
    async fn ends_its_turn(
        delivered: std::result::Result<Delivery, DeliveryError>,
        active: bool,
    ) -> (Option<String>, Vec<String>) {
        let told = format!(
            r#"{{ "hook_event_name": "Stop", "session_id": "7c41e0b2", "prompt_id": "550e8400",
                "stop_hook_active": {active}, "background_tasks": [] }}"#
        );
        let place = Place::Workspace {
            workspace: "kp/main".parse().unwrap(),
        };
        answers(told, place, delivered, Prints::ForTheAgent).await
    }

    /// What a whole hook that was `told` this prints and asks the daemon, in a session in `place`.
    async fn answers(
        told: String,
        place: Place,
        delivered: std::result::Result<Delivery, DeliveryError>,
        prints: Prints,
    ) -> (Option<String>, Vec<String>) {
        let daemon = FakeDaemon::with(Answers {
            session: session_in(place),
            mail: Some(Mail {
                delivered,
                ..Mail::default()
            }),
            ..Answers::default()
        });
        let dir = tempfile::tempdir().unwrap();
        let socket = daemon.socket().socket.unwrap();
        let asks = Asks::WithToken(Token::new(TOKEN_OF_THE_SESSION).unwrap());
        let reports = Reports {
            within: WITHIN,
            ..Reports::to(&KomradeDirs::at(dir.path()), socket, asks.clone())
        };
        let called = called(told, prints);
        let mut printed = None;
        let print = |text: &str| {
            printed = Some(text.to_owned());
            Ok(())
        };
        soon(called.answer(&reports, Some(asks), print)).await;
        (printed, daemon.asked())
    }

    /// How long a hook waits here, on a machine that may be busy.
    const WITHIN: Duration = Duration::from_secs(20);

    fn called(told: String, prints: Prints) -> Called {
        Called {
            cli: AgentCli::Claude,
            session: "a1b2c3d4".into(),
            run: AgentRun::new("one"),
            process: Some(31),
            told,
            prints,
            moment: now(),
            since: Instant::now(),
            answered_within: WITHIN,
        }
    }

    #[tokio::test]
    async fn what_an_agent_does_is_known_while_the_file_of_its_dialogs_stands_still() {
        let told = r#"{ "hook_event_name": "PreToolUse", "session_id": "7c41e0b2", "prompt_id": "p1",
            "tool_name": "AskUserQuestion", "tool_use_id": "toolu_1", "tool_input": { "questions": [
            { "question": "Which colour?", "options": [{ "label": "Red" }, { "label": "Blue" }] }] } }"#;
        let dir = tempfile::tempdir().unwrap();
        let dirs = KomradeDirs::at(dir.path());
        let reports = Reports {
            within: WITHIN,
            ..Reports::to(&dirs, dir.path().join("no.sock"), Asks::Me)
        };
        std::fs::create_dir_all(dirs.dialogs()).unwrap();
        let lock = std::fs::File::create(dirs.dialogs().join("writing.lock")).unwrap();
        lock.lock().unwrap();
        let id = "a1b2c3d4".into();
        let starts = AgentReport {
            cli: AgentCli::Claude,
            run: AgentRun::new("one"),
            process: Some(31),
            moment: now(),
            conversation: None,
            wants: None,
            event: AgentEvent::Started,
        };
        reports.files.take(&id, starts).unwrap();
        let started = reports.files.read(&id).unwrap();

        let known = async {
            while reports.files.read(&id).unwrap() == started {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            let left = reports.dialogs.sessions().unwrap();
            assert!(left.is_empty(), "it still waits for the file");
            lock.unlock().unwrap();
        };
        let answered =
            called(told.to_owned(), Prints::ForTheAgent)
                .answer(&reports, Some(Asks::Me), |_| Ok(()));
        soon(async { tokio::join!(known, answered) }).await;

        assert_eq!(
            reports.dialogs.sessions().unwrap(),
            [id],
            "it is left all the same"
        );
    }

    #[tokio::test]
    async fn an_agent_is_told_of_its_session_as_its_conversation_begins_and_of_none_without_an_address()
     {
        let begins = async |source, place| {
            let told = format!(
                r#"{{ "hook_event_name": "SessionStart", "session_id": "7c41e0b2", "source": "{source}" }}"#
            );
            let refused = Err(DeliveryError::NotItsAgent);
            let answered = answers(told, place, refused, Prints::ForTheAgent);
            answered.await.0
        };
        for source in ["startup", "resume", "clear", "compact"] {
            let place = Place::Workspace {
                workspace: "kp/main".parse().unwrap(),
            };
            let printed = begins(source, place).await.unwrap();

            assert!(printed.contains(r#""hookEventName":"SessionStart""#));
            assert!(
                printed.contains("The address of this session is login@kp/main."),
                "{printed}"
            );
            assert!(printed.contains("`komrade ask "), "{printed}");
        }
        assert_eq!(begins("startup", Place::Free).await, None);
    }

    #[tokio::test]
    async fn an_agent_with_mail_at_the_end_of_its_turn_is_reported_as_working_and_never_as_done() {
        let (printed, asked) = ends_its_turn(Ok(one_waits()), false).await;

        assert!(
            printed
                .unwrap()
                .contains("not seen yet: msg-7f3a9c-813 from")
        );
        let [take, report] = &asked[..] else {
            panic!("{asked:?}");
        };
        assert!(take.contains(r#""moment":"turn-end","takes":"mail""#));
        assert!(
            report.contains(r#""status":{"state":"working"}"#),
            "{report}"
        );
    }

    #[tokio::test]
    async fn a_hook_whose_output_nobody_reads_takes_no_mail_and_says_what_its_agent_does() {
        for (hook, is_reported) in [
            (r#""Stop", "background_tasks": []"#, r#""state":"done""#),
            (
                r#""UserPromptSubmit", "prompt": "Go on""#,
                r#""state":"working""#,
            ),
            (r#""PostToolBatch""#, r#""state":"working""#),
        ] {
            let told = format!(
                r#"{{ "hook_event_name": {hook}, "session_id": "7c41e0b2", "prompt_id": "550e8400" }}"#
            );
            let place = Place::Workspace {
                workspace: "kp/main".parse().unwrap(),
            };
            let mail = Ok(delivery("Hi"));
            let (printed, asked) = answers(told, place, mail, Prints::ForNobody).await;

            assert_eq!(printed, None, "{hook}");
            let [report] = &asked[..] else {
                panic!("{hook}: {asked:?}");
            };
            assert!(report.contains(is_reported), "{report}");
        }
    }

    #[test]
    fn nobody_reads_what_goes_to_dev_null() {
        let null = File::options().write(true).open("/dev/null").unwrap();
        assert_eq!(Prints::into(&null), Prints::ForNobody);

        assert_eq!(
            Prints::into(&tempfile::tempfile().unwrap()),
            Prints::ForTheAgent
        );
        let (_reads, pipe) = std::io::pipe().unwrap();
        let pipe = File::from(std::os::fd::OwnedFd::from(pipe));
        assert_eq!(Prints::into(&pipe), Prints::ForTheAgent);
    }

    #[tokio::test]
    async fn an_agent_that_is_not_held_is_reported_as_done() {
        for (delivered, active) in [
            (Err(DeliveryError::NotItsAgent), false),
            (Ok(Delivery::Mail(nothing())), false),
            (Ok(one_waits()), true),
        ] {
            let (printed, asked) = ends_its_turn(delivered, active).await;

            assert_eq!(printed, None);
            assert_eq!(asked.len(), 2, "{asked:?}");
            let is_done = |it: &String| it.contains(r#""status":{"state":"done"}"#);
            assert!(asked.iter().any(is_done), "{asked:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_end_of_a_turn_is_reported_once_it_is_known_whether_the_agent_goes_on() {
        let start = Instant::now();
        let reported = Cell::new(None);
        let report = async |turn| reported.set(Some((turn, start.elapsed())));
        let mail = async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            Some("printed")
        };
        let handed = mail_then_report(report, mail, start + ANSWERED_WITHIN).await;
        assert_eq!(handed, Some("printed"));
        let after = Duration::from_millis(20);
        assert_eq!(reported.get(), Some((Turn::Held, after)));

        let start = Instant::now();
        let report = async |turn| reported.set(Some((turn, start.elapsed())));
        let never = std::future::pending::<Option<()>>();
        mail_then_report(report, never, start + ANSWERED_WITHIN).await;
        assert_eq!(reported.get(), Some((Turn::Ends, ANSWERED_WITHIN)));
    }

    #[test]
    fn an_agent_whose_turn_is_held_works_on() {
        let stop = r#"{ "hook_event_name": "Stop", "background_tasks": [] }"#;
        let ends = AgentCli::Claude.read_hook(stop).unwrap();
        let became = |state| AgentEvent::Became {
            state,
            who: Speaker::AgentAlone,
        };
        assert_eq!(ends, became(AgentState::Done));
        assert_eq!(ends.held(), became(AgentState::Working));
    }

    #[tokio::test(start_paused = true)]
    async fn mail_that_does_not_come_is_given_up_and_the_report_is_not() {
        let start = Instant::now();
        let reported = Cell::new(false);
        let report = async {
            tokio::time::sleep(Duration::from_millis(700)).await;
            reported.set(true);
        };
        let never = std::future::pending::<Option<()>>();
        let mail = side_by_side(report, never, start + ANSWERED_WITHIN).await;
        assert_eq!(mail, None);
        assert!(reported.get());
        assert_eq!(start.elapsed(), Duration::from_millis(700));

        let start = Instant::now();
        let never = std::future::pending::<Option<()>>();
        side_by_side(async {}, never, start + ANSWERED_WITHIN).await;
        assert_eq!(start.elapsed(), ANSWERED_WITHIN);
    }

    #[tokio::test(start_paused = true)]
    async fn that_mail_was_printed_is_known_only_once_the_report_is_done() {
        let start = Instant::now();
        let report = tokio::time::sleep(Duration::from_millis(700));
        let mail = async { Some("printed") };
        let mail = side_by_side(report, mail, start + ANSWERED_WITHIN).await;
        assert_eq!(mail, Some("printed"));
        assert_eq!(start.elapsed(), Duration::from_millis(700));
    }

    #[tokio::test(start_paused = true)]
    async fn the_report_and_the_mail_go_side_by_side() {
        let start = Instant::now();
        let both = Barrier::new(2);
        let meets = async || {
            both.wait().await;
        };
        let mail = async {
            meets().await;
            Some(())
        };
        let done = side_by_side(meets(), mail, start + ANSWERED_WITHIN);
        let done = tokio::time::timeout(DONE_WITHIN, done).await;
        assert!(done.is_ok(), "one waits for the other");
        assert_eq!(start.elapsed(), Duration::ZERO);
    }
}
