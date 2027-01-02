//! The `komrade` binary: the CLI, and `komrade daemon`, which builds the real parts and hands them to `komrade_daemon`.
//!
//! A command calls the client of a feature, and decides nothing of it.
//! It asks as the session that it runs in, or else as the user of the machine: see `local_daemon/asking.rs`.
//!
//! No script, no test and no agent runs `komrade agent` or `komrade hook`: the first becomes a real agent, and the
//! second reports for the session that its environment names.

// Its `println!` is the one of every module below it.
#[macro_use]
mod out;

mod caller;
mod cmd;
mod error;
mod fmt;
mod global;
mod live;
mod local_daemon;
mod log;
mod prompt;
mod runtime;
mod service;
mod shell;
mod stop_end;

use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::stop_end::StopEnd;

use clap::{Parser, Subcommand};
use error::CmdError;

#[derive(Parser)]
#[command(name = "komrade")]
#[command(about = "Git worktree manager with smart branch naming and tmux integration")]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Initialize a new .komrade.toml configuration file
    Init {
        #[command(flatten)]
        args: cmd::InitArgs,
    },
    /// Start a workspace: short for `komrade workspace start`
    Start {
        #[command(flatten)]
        args: cmd::WorkspaceStartArgs,
    },
    /// Open a session, on this machine: the same as `komrade session open`
    Attach {
        #[command(flatten)]
        args: cmd::OpenArgs,
    },
    /// Pick a session to open, or start a new one, from a terminal UI: the same as `komrade session pick`
    Pick {
        #[command(flatten)]
        args: cmd::PickArgs,
    },
    /// Stop the session you are in: remove it and go to the lobby
    Stop {
        #[command(flatten)]
        args: cmd::StopArgs,
    },
    /// The question in a tmux popup before work is lost or an agent cut off
    #[command(name = "stop-ask", hide = true)]
    StopAsk {
        #[command(flatten)]
        args: cmd::StopAskArgs,
    },
    /// The session picker, as the lobby runs it
    #[command(hide = true)]
    Lobby {
        #[command(flatten)]
        args: cmd::PickArgs,
    },
    /// Work with sessions directly, without the factory
    Session {
        #[command(subcommand)]
        command: SessionCommands,
    },
    /// Run an agent in the session you are in, so that komrade knows what it does
    Agent {
        #[command(subcommand)]
        command: AgentCommands,
    },
    /// Print who the daemon takes you for: the address of the session you are in, with its workspace and its project
    Whoami {
        #[command(flatten)]
        args: cmd::WhoamiArgs,
    },
    /// Mail between the sessions and you
    Radio {
        #[command(subcommand)]
        command: RadioCommands,
    },
    /// Ask the user something, and wait for the answer. For an agent, which runs it in the background and works on
    ///
    /// It prints the ID of the question, and then the answer once it is there. When the command is stopped, the answer
    /// comes as mail.
    Ask {
        #[command(flatten)]
        args: cmd::AskArgs,
    },
    /// Comments of the user on the code of a change
    Stamp {
        #[command(subcommand)]
        command: StampCommands,
    },
    /// Print what agents ask you, and which ones stand still in their terminals. For the user alone
    Questions {
        #[command(flatten)]
        args: cmd::QuestionsArgs,
    },
    /// Answer a question of an agent, as `komrade questions` lists them. For the user alone
    ///
    /// The exit code is 3 when the answer was given, and the agent did not take it within a few seconds.
    Answer {
        #[command(flatten)]
        args: cmd::AnswerArgs,
    },
    /// Delete a question that is over from the decision log, with its code and its answers. For the user alone
    ///
    /// It asks first, as nothing brings the question back.
    DeleteQuestion {
        #[command(flatten)]
        args: cmd::DeleteQuestionArgs,
    },
    /// Print what happened on this machine, with who did it, the newest last. For the user alone
    ///
    /// The daemon holds the last 2000 entries, or as many as `journal.tail` in the config says, and all of them are
    /// printed: `| tail -50` has the last fifty. They are kept on disk for up to 90 days, or as
    /// many as `journal.keep_days` says, so they are still there after the daemon stopped.
    Journal {
        #[command(flatten)]
        args: cmd::JournalArgs,
    },
    /// What stays next to an agent, to say when it exits
    #[command(name = "agent-watch", hide = true)]
    AgentWatch {
        #[command(flatten)]
        args: cmd::AgentWatchArgs,
    },
    /// What the hooks of an agent run
    #[command(hide = true)]
    Hook {
        /// The agent CLI whose hook it is
        #[arg(value_enum)]
        cli: cmd::AgentCliArg,
        /// Wait for the user to answer the question of the agent, and print the answer for its hook
        #[arg(long)]
        waits: bool,
        /// Wait next to an agent whose turn is over, and print what begins another one
        #[arg(long, conflicts_with = "waits")]
        wakes: bool,
    },
    /// Run the komrade daemon: the API server
    #[command(args_conflicts_with_subcommands = true)]
    Daemon {
        #[command(flatten)]
        args: cmd::DaemonArgs,
        #[command(subcommand)]
        command: Option<DaemonCommands>,
    },
    /// The factories of the fleet: what projects belong to, with the hub of all of them
    Factory {
        #[command(subcommand)]
        command: FactoryCommands,
    },
    /// The projects of the fleet: a name, its factory, and the repositories it works on
    Project {
        #[command(subcommand)]
        command: ProjectCommands,
    },
    /// The workspaces of the projects: one directory for one piece of work
    Workspace {
        #[command(subcommand)]
        command: WorkspaceCommands,
    },
    /// The other machines this one trusts and reaches
    Machine {
        #[command(subcommand)]
        command: MachineCommands,
    },
    /// Open komrade HQ, the desktop app, on macOS
    Hq {
        #[command(flatten)]
        args: local_daemon::SocketArgs,
    },
    /// The macOS menu bar item showing whether the daemon is active, and how many agents wait for me
    Menubar {
        #[command(subcommand)]
        command: MenubarCommands,
    },
    /// Manage configuration
    Config {
        #[command(subcommand)]
        command: ConfigCommands,
    },
}

#[derive(Subcommand)]
enum RadioCommands {
    /// Send a message to a session or to the user
    Send {
        #[command(flatten)]
        args: cmd::RadioSendArgs,
    },
    /// Reply to a message
    Reply {
        #[command(flatten)]
        args: cmd::RadioReplyArgs,
    },
    /// Print your unread mail, and mark it read
    Check {
        #[command(flatten)]
        args: cmd::RadioCheckArgs,
    },
    /// List safehouses, which are the threads of your mail, and mark nothing
    List {
        #[command(flatten)]
        args: cmd::RadioListArgs,
    },
    /// Print each message as it is sent, of everybody on this daemon or of one of them, and mark nothing. For the user alone
    Listen {
        #[command(flatten)]
        args: cmd::RadioListenArgs,
    },
    /// Print every message of a safehouse, and mark nothing
    Show {
        #[command(flatten)]
        args: cmd::RadioShowArgs,
    },
}

#[derive(Subcommand)]
enum StampCommands {
    /// Say something to a stamp, where it stands on the code. It stays open. For the agent that it was sent to
    Answer {
        #[command(flatten)]
        args: cmd::StampAnswerArgs,
    },
    /// Mark a stamp as resolved, once you did what it asks and committed it. For the agent that it was sent to
    Resolve {
        #[command(flatten)]
        args: cmd::StampResolveArgs,
    },
}

#[derive(Subcommand)]
enum AgentCommands {
    /// Run Claude Code
    Claude {
        #[command(flatten)]
        args: cmd::AgentClaudeArgs,
    },
}

#[derive(Subcommand)]
enum SessionCommands {
    /// Start a session: a worktree plus a tmux session, with no issue. With --name, a session in a workspace
    Start {
        #[command(flatten)]
        args: cmd::SessionStartArgs,
    },
    /// List all sessions, or those of one workspace
    #[command(alias = "ls")]
    List {
        #[command(flatten)]
        args: cmd::ListArgs,
    },
    /// End a session. Its workspace, or its directory, stays
    End {
        #[command(flatten)]
        args: cmd::SessionEndArgs,
    },
    /// Give a session another name
    Rename {
        #[command(flatten)]
        args: cmd::SessionRenameArgs,
    },
    /// Name the main session of a workspace, which gets the mail that is addressed to the workspace
    Main {
        #[command(flatten)]
        args: cmd::SessionMainArgs,
    },
    /// Print what is on the screen of a session
    Read {
        #[command(flatten)]
        args: cmd::SessionReadArgs,
    },
    /// Remove stale session entries whose worktrees no longer exist
    Prune {
        #[command(flatten)]
        args: cmd::PruneArgs,
    },
    /// Remove a session, its tmux session and its worktree
    Rm {
        #[command(flatten)]
        args: cmd::RmArgs,
    },
    /// Switch to a session's tmux session (attach when outside tmux)
    Open {
        #[command(flatten)]
        args: cmd::OpenArgs,
    },
    /// Pick a session to open, or start a new one, from a terminal UI
    Pick {
        #[command(flatten)]
        args: cmd::PickArgs,
    },
}

#[derive(Subcommand)]
enum DaemonCommands {
    /// Install the daemon as a service that starts at login (launchd on
    /// macOS, a systemd user unit on Linux), run with the given options
    Install {
        #[command(flatten)]
        args: cmd::DaemonArgs,
    },
    /// Stop the daemon service and remove it
    Uninstall,
}

#[derive(Subcommand)]
enum FactoryCommands {
    /// Declare a factory, with its hub on this machine unless --hub names another
    Add {
        #[command(flatten)]
        args: cmd::FactoryAddArgs,
    },
    /// Change the aliases of a factory
    Set {
        #[command(flatten)]
        args: cmd::FactorySetArgs,
    },
    /// List the factories of the fleet, each with its projects
    #[command(alias = "ls")]
    List {
        #[command(flatten)]
        args: local_daemon::SocketArgs,
    },
    /// Show a factory, and the projects that belong to it
    Show {
        #[command(flatten)]
        args: cmd::FactoryShowArgs,
    },
    /// Remove a factory that no project belongs to
    #[command(alias = "remove")]
    Rm {
        #[command(flatten)]
        args: cmd::FactoryRmArgs,
    },
}

#[derive(Subcommand)]
enum ProjectCommands {
    /// Declare a project of a factory, with its directory on this machine
    Add {
        #[command(flatten)]
        args: cmd::ProjectAddArgs,
    },
    /// Change the factory, the directory, the repositories or the aliases of a project
    Set {
        #[command(flatten)]
        args: cmd::ProjectSetArgs,
    },
    /// List the projects of the fleet, under their factories
    #[command(alias = "ls")]
    List {
        #[command(flatten)]
        args: cmd::ProjectArgs,
    },
    /// Remove a project
    #[command(alias = "remove")]
    Rm {
        #[command(flatten)]
        args: cmd::ProjectRmArgs,
    },
}

#[derive(Subcommand)]
enum WorkspaceCommands {
    /// Start a workspace for a piece of work: a name, a branch, a worktree for each repository, and a terminal in it
    Start {
        #[command(flatten)]
        args: cmd::WorkspaceStartArgs,
    },
    /// Make a worktree that is there already a workspace. Nothing on disk changes
    Adopt {
        #[command(flatten)]
        args: cmd::WorkspaceAdoptArgs,
    },
    /// Add another repository of its project to a workspace: a worktree next to the others, on the same branch
    AddRepo {
        #[command(flatten)]
        args: cmd::WorkspaceAddRepoArgs,
    },
    /// List the workspaces of each project, with their sessions, and the worktrees that nobody adopted
    #[command(alias = "ls")]
    List {
        #[command(flatten)]
        args: cmd::WorkspaceListArgs,
    },
    /// Show one workspace: its directory, its branches, its pull requests and its sessions
    Show {
        #[command(flatten)]
        args: cmd::WorkspaceShowArgs,
    },
    /// Open the last session of a workspace, or start a terminal in it when it has none
    Open {
        #[command(flatten)]
        args: cmd::WorkspaceOpenArgs,
    },
    /// Change the title that a workspace is listed with. Its name stays
    Rename {
        #[command(flatten)]
        args: cmd::WorkspaceRenameArgs,
    },
    /// Remove the worktrees of a workspace and end its sessions. Its branches and its record stay
    Archive {
        #[command(flatten)]
        args: cmd::WorkspaceArchiveArgs,
    },
    /// Remove a workspace: its worktrees, its sessions and its record. Its branches stay in the clone
    #[command(alias = "remove")]
    Rm {
        #[command(flatten)]
        args: cmd::WorkspaceRmArgs,
    },
    /// Drop the record of a workspace that cannot be read. Nothing on disk changes
    Forget {
        #[command(flatten)]
        args: cmd::WorkspaceForgetArgs,
    },
}

#[derive(Subcommand)]
enum MachineCommands {
    /// Print a ticket another machine can add this one with
    Pair {
        #[command(flatten)]
        args: cmd::MachineArgs,
    },
    /// Pair with the machine that printed a ticket and give it a name
    Add {
        #[command(flatten)]
        args: cmd::MachineAddArgs,
    },
    /// List the machines this one trusts
    #[command(alias = "ls")]
    List {
        #[command(flatten)]
        args: cmd::MachineArgs,
    },
    /// Stop trusting a machine
    #[command(alias = "remove")]
    Rm {
        #[command(flatten)]
        args: cmd::MachineRmArgs,
    },
}

#[derive(Subcommand)]
enum MenubarCommands {
    /// Install the menu bar item as a launchd agent that starts at login
    Install {
        #[command(flatten)]
        args: cmd::MenubarArgs,
    },
    /// Stop the menu bar item and remove its launchd agent
    Uninstall,
}

#[derive(Subcommand)]
enum ConfigCommands {
    /// View the current merged configuration
    View {
        #[command(flatten)]
        args: cmd::ConfigViewArgs,
    },
}

fn run(result: std::result::Result<(), komrade_machine::prelude::Exn<CmdError>>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", said(&e));
            match &*e {
                CmdError::Failed(_) => ExitCode::FAILURE,
                CmdError::ArchiveIsNewer(_) => {
                    ExitCode::from(komrade_daemon::Service::ARCHIVE_IS_NEWER)
                }
            }
        }
    }
}

/// What the user reads of `error`: what failed, and below it each cause.
fn said(error: &komrade_machine::prelude::Exn<CmdError>) -> String {
    let mut said = Vec::new();
    let mut to_say = vec![(0, error.frame())];
    while let Some((depth, frame)) = to_say.pop() {
        said.push(format!("{}{}", "  ".repeat(depth), frame.error()));
        let causes = frame.children().iter().rev();
        to_say.extend(causes.map(|cause| (depth + 1, cause)));
    }
    said.join("\n")
}

/// As [`run`], with a code of its own for a wait that ended with nothing, so that a script can tell it from a failure.
fn run_waiting(
    result: std::result::Result<cmd::Heard, komrade_machine::prelude::Exn<CmdError>>,
) -> ExitCode {
    const NOTHING_IN_TIME: u8 = 3;
    match result {
        Ok(cmd::Heard::NothingInTime) => ExitCode::from(NOTHING_IN_TIME),
        result => run(result.map(|_| ())),
    }
}

/// How long work on a disk may go on once the command or the daemon is done: a read of a disk that does not answer
/// has no end.
const STOP_WAIT: Duration = Duration::from_secs(10);

fn main() -> ExitCode {
    let cli = Cli::parse();
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("Failed to start: {error}");
            return ExitCode::FAILURE;
        }
    };
    let end = StopEnd::default();
    let code = runtime.block_on(carry_out(cli, &end));
    runtime.shutdown_timeout(end.left_of(STOP_WAIT, Instant::now()));
    code
}

async fn carry_out(cli: Cli, end: &StopEnd) -> ExitCode {
    match cli.command {
        Commands::Daemon { command: None, .. } => komrade_logging::init(),
        // An agent CLI reads what its hook prints.
        Commands::Hook { .. } => {}
        _ => log::init(),
    }

    let shared_seat = Arc::new(runtime::seat());
    let seat = &*shared_seat;
    match cli.command {
        Commands::Init { args } => run(cmd::init(args)),
        Commands::Start { args } => run(cmd::workspace_start(args).await),
        Commands::Attach { args } => run(cmd::open(args, seat).await),
        Commands::Pick { args } => run(cmd::pick(args, seat).await),
        Commands::Stop { args } => run(cmd::stop(args, seat).await),
        Commands::StopAsk { args } => cmd::stop_ask(args),
        Commands::Lobby { args } => run(cmd::lobby(args, shared_seat).await),
        Commands::Session { command } => match command {
            SessionCommands::Start { args } => run(cmd::session_start(args, seat).await),
            SessionCommands::List { args } => run(cmd::list(args).await),
            SessionCommands::End { args } => run(cmd::session_end(args, seat).await),
            SessionCommands::Main { args } => run(cmd::session_main(args).await),
            SessionCommands::Rename { args } => run(cmd::session_rename(args).await),
            SessionCommands::Read { args } => run(cmd::session_read(args).await),
            SessionCommands::Prune { args } => run(cmd::prune(args).await),
            SessionCommands::Rm { args } => run(cmd::rm(args, seat).await),
            SessionCommands::Open { args } => run(cmd::open(args, seat).await),
            SessionCommands::Pick { args } => run(cmd::pick(args, seat).await),
        },
        Commands::Agent { command } => match command {
            AgentCommands::Claude { args } => run(cmd::agent_claude(args, seat).await),
        },
        Commands::Whoami { args } => run(cmd::whoami(args).await),
        Commands::Radio { command } => match command {
            RadioCommands::Send { args } => run_waiting(cmd::radio_send(args).await),
            RadioCommands::Reply { args } => run(cmd::radio_reply(args).await),
            RadioCommands::Check { args } => run_waiting(cmd::radio_check(args).await),
            RadioCommands::List { args } => run(cmd::radio_list(args).await),
            RadioCommands::Listen { args } => run(cmd::radio_listen(args).await),
            RadioCommands::Show { args } => run(cmd::radio_show(args).await),
        },
        Commands::Ask { args } => run(cmd::ask(args).await),
        Commands::Stamp { command } => match command {
            StampCommands::Answer { args } => run(cmd::stamp_answer(args).await),
            StampCommands::Resolve { args } => run(cmd::stamp_resolve(args).await),
        },
        Commands::Questions { args } => run(cmd::questions(args).await),
        Commands::Answer { args } => run_waiting(cmd::answer(args).await),
        Commands::DeleteQuestion { args } => run(cmd::delete_question(args).await),
        Commands::Journal { args } => run(cmd::journal(args).await),
        Commands::AgentWatch { args } => run(cmd::agent_watch(args).await),
        Commands::Hook {
            cli, wakes: true, ..
        } => cmd::hook_that_wakes(cli).await,
        Commands::Hook {
            cli, waits: true, ..
        } => cmd::hook_that_waits(cli).await,
        Commands::Hook { cli, .. } => cmd::hook(cli).await,
        Commands::Daemon { args, command } => match command {
            None => run(cmd::daemon(args, end).await),
            Some(DaemonCommands::Install { args }) => run(cmd::daemon_install(args)),
            Some(DaemonCommands::Uninstall) => run(cmd::daemon_uninstall()),
        },
        Commands::Factory { command } => match command {
            FactoryCommands::Add { args } => run(cmd::factory_add(args).await),
            FactoryCommands::Set { args } => run(cmd::factory_set(args).await),
            FactoryCommands::List { args } => run(cmd::factory_list(args).await),
            FactoryCommands::Show { args } => run(cmd::factory_show(args).await),
            FactoryCommands::Rm { args } => run(cmd::factory_rm(args).await),
        },
        Commands::Project { command } => match command {
            ProjectCommands::Add { args } => run(cmd::project_add(args).await),
            ProjectCommands::Set { args } => run(cmd::project_set(args).await),
            ProjectCommands::List { args } => run(cmd::project_list(args).await),
            ProjectCommands::Rm { args } => run(cmd::project_rm(args).await),
        },
        Commands::Workspace { command } => match command {
            WorkspaceCommands::Start { args } => run(cmd::workspace_start(args).await),
            WorkspaceCommands::Adopt { args } => run(cmd::workspace_adopt(args).await),
            WorkspaceCommands::AddRepo { args } => run(cmd::workspace_add_repo(args).await),
            WorkspaceCommands::List { args } => run(cmd::workspace_list(args).await),
            WorkspaceCommands::Show { args } => run(cmd::workspace_show(args).await),
            WorkspaceCommands::Open { args } => run(cmd::workspace_open(args, seat).await),
            WorkspaceCommands::Rename { args } => run(cmd::workspace_rename(args).await),
            WorkspaceCommands::Archive { args } => run(cmd::workspace_archive(args, seat).await),
            WorkspaceCommands::Rm { args } => run(cmd::workspace_rm(args, seat).await),
            WorkspaceCommands::Forget { args } => run(cmd::workspace_forget(args).await),
        },
        Commands::Machine { command } => match command {
            MachineCommands::Pair { args } => run(cmd::machine_pair(args).await),
            MachineCommands::Add { args } => run(cmd::machine_add(args).await),
            MachineCommands::List { args } => run(cmd::machine_list(args).await),
            MachineCommands::Rm { args } => run(cmd::machine_rm(args).await),
        },
        Commands::Hq { args } => run(cmd::hq(args)),
        Commands::Menubar { command } => match command {
            MenubarCommands::Install { args } => run(cmd::menubar_install(args)),
            MenubarCommands::Uninstall => run(cmd::menubar_uninstall()),
        },
        Commands::Config { command } => match command {
            ConfigCommands::View { args } => run(cmd::view(args)),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;
    use komrade_machine::prelude::Exn;

    #[test]
    fn a_wait_that_ended_with_nothing_has_an_exit_code_of_its_own() {
        // An exit code can be compared as it is printed alone.
        let code = |result| format!("{:?}", run_waiting(result));
        let is = |code: u8| format!("{:?}", ExitCode::from(code));

        assert_eq!(code(Ok(cmd::Heard::Done)), is(0));
        assert_eq!(code(Err(Exn::from(CmdError::failed("no daemon")))), is(1));
        assert_eq!(code(Ok(cmd::Heard::NothingInTime)), is(3));
    }

    #[test]
    fn a_daemon_that_cannot_open_a_newer_archive_has_the_exit_code_that_systemd_leaves_it_ended_for()
     {
        let newer = Exn::from(CmdError::ArchiveIsNewer("a newer one".to_owned()));

        let code = format!("{:?}", run(Err(newer)));

        let left_ended = ExitCode::from(komrade_daemon::Service::ARCHIVE_IS_NEWER);
        assert_eq!(code, format!("{left_ended:?}"));
    }

    #[test]
    fn an_error_is_said_with_its_causes_and_with_no_place_in_the_source() {
        let cause = std::io::Error::other("the disk is full");
        let error = Exn::new(cause).raise(CmdError::failed("Nothing was kept"));

        assert_eq!(said(&error), "Nothing was kept\n  the disk is full");
    }

    /// The lines of the blocks of a Markdown text, and what stands between backticks in its sentences.
    fn code_in(text: &str) -> (Vec<&str>, Vec<&str>) {
        let (mut lines, mut spans) = (Vec::new(), Vec::new());
        for (number, part) in text.split("```").enumerate() {
            if number % 2 == 1 {
                lines.extend(part.lines());
            } else {
                spans.extend(part.split('`').skip(1).step_by(2));
            }
        }
        (lines, spans)
    }

    /// Every long option of `command` and of the commands below it.
    fn options_of(command: &clap::Command) -> Vec<String> {
        let own = command.get_arguments().filter_map(|it| it.get_long());
        let own = own.map(|long| format!("--{long}"));
        own.chain(command.get_subcommands().flat_map(options_of))
            .collect()
    }

    /// The words of a command as a shell hands them over, for one with single quotes alone.
    fn words_of(command: &str) -> Vec<String> {
        let command = command.split(" <<").next().unwrap_or(command);
        let mut words = vec![String::new()];
        for (number, part) in command.split('\'').enumerate() {
            if number % 2 == 1 {
                words.last_mut().unwrap().push_str(part);
                continue;
            }
            let mut pieces = part.split(' ');
            words.last_mut().unwrap().push_str(pieces.next().unwrap());
            words.extend(pieces.map(str::to_owned));
        }
        words
    }

    #[test]
    fn each_command_in_a_skill_is_one_that_komrade_takes() {
        let cli = komrade_agents::AgentCli::Claude;
        let files = cli.plugin().iter();
        let skills = files.filter(|it| it.path.ends_with("/SKILL.md"));
        // A command may go on after the end of a line.
        let skills: Vec<_> = skills.map(|it| it.text.replace("\\\n  ", "")).collect();
        let (mut lines, mut spans) = (Vec::new(), Vec::new());
        for skill in &skills {
            let (more_lines, more_spans) = code_in(skill);
            lines.extend(more_lines);
            spans.extend(more_spans);
        }
        // A permission rule matches the text of a command, so one for `komrade` allows none that starts with a variable.
        assert!(!lines.iter().any(|it| it.contains("KOMRADE_BIN")));
        let commands = lines.into_iter().chain(spans.iter().copied());
        let commands: Vec<_> = commands.filter(|it| it.starts_with("komrade ")).collect();

        let mut known = options_of(Cli::command().find_subcommand("radio").unwrap());
        known.extend(options_of(Cli::command().find_subcommand("ask").unwrap()));
        for option in spans.iter().filter(|it| it.starts_with("--")) {
            let name = option.split(' ').next().unwrap();
            assert!(known.iter().any(|it| it == name), "`{option}`");
        }
        for command in &commands {
            let taken = Cli::try_parse_from(words_of(command));
            assert!(taken.is_ok(), "`{command}`: {}", taken.err().unwrap());
        }
        for taught in [
            "whoami",
            "radio check",
            "radio reply",
            "ask",
            "radio send",
            "radio list",
            "radio show",
            "stamp resolve",
            "workspace add-repo",
        ] {
            let start = format!("komrade {taught}");
            let is_taught = commands.iter().any(|it| it.starts_with(&start));
            assert!(is_taught, "`{start}` is in no skill");
        }
        assert_eq!(
            words_of("komrade radio reply 815 --body 'Two words' <<'EOF'"),
            ["komrade", "radio", "reply", "815", "--body", "Two words"]
        );
    }

    #[test]
    fn each_hook_of_an_agent_runs_a_command_that_komrade_takes() {
        let cli = komrade_agents::AgentCli::Claude;
        let mut files = cli.plugin().iter();
        let hooks = files.find(|it| it.path == "hooks/hooks.json").unwrap();
        let commands: Vec<_> = (hooks.text.lines())
            .filter_map(|line| line.trim().strip_prefix(r#""command": "\"$KOMRADE_BIN\" "#))
            .map(|command| command.split(['>', '|']).next().unwrap())
            .map(|command| command.trim_end_matches(" 2").trim())
            .collect();

        assert!(commands.contains(&"hook claude"), "{commands:?}");
        for command in commands {
            let words = ["komrade"].into_iter().chain(command.split(' '));
            let taken = Cli::try_parse_from(words);
            assert!(taken.is_ok(), "`{command}`: {}", taken.err().unwrap());
        }
    }

    #[test]
    fn stop_is_listed_and_its_popup_question_is_not() {
        let cli = Cli::command();
        assert!(!cli.find_subcommand("stop").unwrap().is_hide_set());
        assert!(cli.find_subcommand("stop-ask").unwrap().is_hide_set());
        assert!(cli.find_subcommand("lobby").unwrap().is_hide_set());
    }

    #[test]
    fn the_commands_that_scripts_use_keep_their_names_and_flags() {
        for line in [
            "session pick",
            "session pick --new",
            "session start --switch fixing api login-bug",
            "session open login-bug",
            "session list -o json --skip-checks",
            "stop",
        ] {
            let words = std::iter::once("komrade").chain(line.split(' '));
            assert!(Cli::try_parse_from(words).is_ok(), "{line}");
        }
    }

    #[test]
    fn the_words_of_a_script_name_no_workspace_and_no_session() {
        let session = |line: &str| {
            let words = std::iter::once("komrade").chain(line.split(' '));
            match Cli::try_parse_from(words).unwrap().command {
                Commands::Session { command } => command,
                _ => panic!("`{line}` is about no session"),
            }
        };

        assert!(matches!(
            session("session start --switch fixing api login-bug"),
            SessionCommands::Start { args }
                if args.name.is_none() && args.switch && args.description.len() == 3
        ));
        assert!(matches!(
            session("session list -o json --skip-checks"),
            SessionCommands::List { args } if args.workspace.is_empty() && args.skip_checks
        ));
    }

    #[test]
    fn a_session_that_i_name_gets_no_branch() {
        let line = "komrade session start kp/login --name claude --branch login";
        assert!(Cli::try_parse_from(line.split(' ')).is_err());
    }

    #[test]
    fn what_follows_two_dashes_is_for_the_agent() {
        let line = "komrade agent claude --model opus brief -- --verbose --model x";
        let cli = Cli::try_parse_from(line.split(' ')).unwrap();
        let Commands::Agent {
            command: AgentCommands::Claude { args },
        } = cli.command
        else {
            panic!("it is another command")
        };
        assert_eq!(args.model.as_deref(), Some("opus"));
        assert_eq!(args.brief.as_deref(), Some("brief"));
        assert_eq!(args.arguments, ["--verbose", "--model", "x"]);
        for hidden in ["hook", "agent-watch"] {
            let cli = Cli::command();
            assert!(cli.find_subcommand(hidden).unwrap().is_hide_set());
        }
    }

    #[test]
    fn a_model_and_a_brief_are_of_an_agent() {
        let parse = |line: &str| Cli::try_parse_from(line.split(' '));
        for line in [
            "komrade start --agent claude --model opus kp fix it",
            "komrade workspace start --agent claude fix it",
            "komrade session start fix-inbox --agent claude --model opus --brief --bg",
            "komrade agent claude --asked 5f0c",
            "komrade agent claude --resume",
        ] {
            assert!(parse(line).is_ok(), "{line}");
        }
        for line in [
            "komrade start --model opus fix it",
            "komrade session start fix-inbox --brief hello",
            "komrade start --agent claude --model --bg fix it",
            "komrade agent claude --asked 5f0c hello",
            "komrade agent claude --asked 5f0c --resume",
            "komrade agent claude --asked",
        ] {
            assert!(parse(line).is_err(), "{line}");
        }
    }

    #[test]
    fn a_brief_may_begin_with_a_dash() {
        for line in [
            &["--model", "opus", "- fix the inbox"][..],
            &["--model", "opus", "--bg is slow: find out why"],
        ] {
            let line = ["komrade", "agent", "claude"].iter().chain(line);
            let cli = Cli::try_parse_from(line).unwrap();
            let Commands::Agent {
                command: AgentCommands::Claude { args },
            } = cli.command
            else {
                panic!("it is another command")
            };
            assert_eq!(args.model.as_deref(), Some("opus"));
            assert!(args.brief.unwrap().starts_with('-'));
        }
    }

    #[test]
    fn the_help_of_the_journal_says_that_its_entries_are_kept() {
        let cli = Cli::command();
        let journal = cli.find_subcommand("journal").unwrap();
        let help = journal.get_long_about().unwrap().to_string();

        assert!(!help.contains("forgets"), "{help}");
        assert!(help.contains("`journal.keep_days`"), "{help}");
    }

    #[test]
    fn stop_forces_with_f() {
        let cli = Cli::try_parse_from(["komrade", "stop", "-f"]).unwrap();
        assert!(matches!(cli.command, Commands::Stop { args } if args.force));
    }
}
