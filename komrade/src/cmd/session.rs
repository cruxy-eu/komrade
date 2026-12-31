//! `komrade session end`, `rename`, `main` and `read`: one operation each, on a session that I name.

pub(super) mod end_with_worktree;
mod list;
pub mod named;
pub(super) mod open;
mod prune;
mod rm;
mod start;

use std::path::Path;

use clap::Args;
use komrade_machine::prelude::*;
use komrade_session::Seat;
use komrade_sessions_client::{
    EndSession, ReadTerminal, ReadTerminalError, RenameSession, RenameSessionError, SessionName,
    SetMainSession, TerminalName,
};

use crate::caller::Caller;
use crate::cmd::session::named::{Named, address, named};
use crate::error::CmdError;
use crate::global::here;
use crate::local_daemon::asking::as_proven;
use crate::local_daemon::{ControlPlane, SocketArgs};
use crate::prompt::{self, Agree};

pub use list::{ListArgs, list};
pub use open::{OpenArgs, open};
pub use prune::{PruneArgs, prune};
pub use rm::{RmArgs, rm};
pub use start::{SessionStartArgs, session_start};

/// Which session a command is about.
#[derive(Args)]
pub struct SessionArg {
    /// The session: its address, as `claude@kp/authz`, `claude@authz` or `claude@.`, its ID, the name of one in no
    /// workspace, or its directory, its branch or a word of its prompt
    pub session: String,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Arguments for `komrade session end`.
#[derive(Args)]
pub struct SessionEndArgs {
    #[command(flatten)]
    pub session: SessionArg,
}

/// Arguments for `komrade session rename`.
#[derive(Args)]
pub struct SessionRenameArgs {
    #[command(flatten)]
    pub session: SessionArg,

    /// What to call it in its workspace, or on this machine
    pub name: SessionName,
}

/// Arguments for `komrade session main`.
#[derive(Args)]
pub struct SessionMainArgs {
    #[command(flatten)]
    pub session: SessionArg,
}

/// Arguments for `komrade session read`.
#[derive(Args)]
pub struct SessionReadArgs {
    #[command(flatten)]
    pub session: SessionArg,

    /// Only this many lines, the last ones [default: the whole screen]
    #[arg(long)]
    pub lines: Option<usize>,
}

/// End a session, and leave its directory.
pub async fn session_end(args: SessionEndArgs, seat: &impl Seat) -> Result<(), CmdError> {
    let daemon = as_proven(args.session.daemon).await?;
    end(
        &daemon,
        seat,
        &args.session.session,
        &here()?,
        prompt::in_terminal(),
    )
    .await
}

/// Ends the session that `query` means in `here`. There is no `agree` where nobody can be asked.
async fn end(
    daemon: &ControlPlane,
    seat: &impl Seat,
    query: &str,
    here: &Path,
    agree: Option<Agree<'_>>,
) -> Result<(), CmdError> {
    let session = match named(daemon, query, here).await? {
        Named::Exactly(session) => session,
        // What runs in it is lost, so a guess is asked about first.
        Named::Loosely(session) => {
            let meant = address(&session);
            if !prompt::agrees_to_guess(agree, query, &meant, ". Is it to end?")? {
                return Ok(());
            }
            session
        }
    };
    let caller = Caller::at(seat).await;
    let caller = caller.map(|it| it.of_sessions()).transpose()?;
    let ended = daemon
        .sessions()
        .end_session(EndSession {
            id: session.id,
            caller,
        })
        .await
        .map_err(|error| daemon.unsent(&error))?;
    match ended {
        Ok(ended) => println!(
            "Ended `{}`. Its directory stays: {}",
            address(&ended),
            ended.directory.display()
        ),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
    Ok(())
}

/// Give a session another name.
pub async fn session_rename(args: SessionRenameArgs) -> Result<(), CmdError> {
    let daemon = as_proven(args.session.daemon).await?;
    rename(
        &daemon,
        &args.session.session,
        args.name,
        &here()?,
        prompt::in_terminal(),
    )
    .await
}

/// Renames the session that `query` means in `here`. There is no `agree` where nobody can be asked.
async fn rename(
    daemon: &ControlPlane,
    query: &str,
    name: SessionName,
    here: &Path,
    agree: Option<Agree<'_>>,
) -> Result<(), CmdError> {
    let session = match named(daemon, query, here).await? {
        Named::Exactly(session) => session,
        // Its name is replaced, and may be all that I knew it by, so a guess is asked about first.
        Named::Loosely(session) => {
            let question = format!(". Is it to be called `{name}`?");
            if !prompt::agrees_to_guess(agree, query, &address(&session), &question)? {
                return Ok(());
            }
            session
        }
    };
    let renamed = daemon
        .sessions()
        .rename_session(RenameSession {
            id: session.id.clone(),
            name,
        })
        .await
        .map_err(|error| daemon.unsent(&error))?;
    match renamed {
        Ok(renamed) => println!(
            "`{}` was renamed: it is `{}` now, in the tmux session `{}`.",
            address(&session),
            address(&renamed),
            renamed.terminal
        ),
        Err(RenameSessionError::NotKnown { reason }) => bail!(CmdError::failed(format!(
            "Whether the session was renamed is not known: {reason}. You can safely rename it again."
        ))),
        Err(
            refused @ (RenameSessionError::UnknownSession
            | RenameSessionError::NameTaken { .. }
            | RenameSessionError::NotRenamed { .. }),
        ) => bail!(CmdError::failed(refused.to_string())),
    }
    Ok(())
}

/// Name a session the main one of its workspace.
pub async fn session_main(args: SessionMainArgs) -> Result<(), CmdError> {
    let daemon = as_proven(args.session.daemon).await?;
    set_main(
        &daemon,
        &args.session.session,
        &here()?,
        prompt::in_terminal(),
    )
    .await
}

/// Names the session that `query` means in `here`. There is no `agree` where nobody can be asked.
async fn set_main(
    daemon: &ControlPlane,
    query: &str,
    here: &Path,
    agree: Option<Agree<'_>>,
) -> Result<(), CmdError> {
    let session = match named(daemon, query, here).await? {
        Named::Exactly(session) => session,
        // It takes the mail of the workspace from another one, so a guess is asked about first.
        Named::Loosely(session) => {
            let question = ". Is it to get the mail of its workspace?";
            if !prompt::agrees_to_guess(agree, query, &address(&session), question)? {
                return Ok(());
            }
            session
        }
    };
    let set = SetMainSession { id: session.id };
    let set = daemon.sessions().set_main_session(set).await;
    match set.map_err(|error| daemon.unsent(&error))? {
        Ok(main) => println!(
            "`{}` is the main session of its workspace now, and gets the mail to that.",
            address(&main)
        ),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
    Ok(())
}

/// Print what is on the screen of a session.
pub async fn session_read(args: SessionReadArgs) -> Result<(), CmdError> {
    let daemon = as_proven(args.session.daemon).await?;
    let session = named(&daemon, &args.session.session, &here()?)
        .await?
        .session();
    let terminal = TerminalName::new(session.terminal.as_str())
        .or_raise(|| CmdError::failed("The tmux session of the session has no usable name"))?;
    let read = daemon
        .sessions()
        .read_terminal(ReadTerminal { terminal })
        .await
        .map_err(|error| daemon.unread_answer(&error))?;
    match read {
        Ok(screen) => {
            for line in last_lines(&screen.text, args.lines) {
                println!("{line}");
            }
        }
        Err(ReadTerminalError::UnknownTerminal) => bail!(CmdError::failed(format!(
            "`{}` does not run, so there is nothing on its screen. `komrade session open` starts it again.",
            address(&session)
        ))),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
    Ok(())
}

/// The last `count` lines of `screen`, or all of them, without the empty ones below the last that says something.
fn last_lines(screen: &str, count: Option<usize>) -> Vec<&str> {
    let lines: Vec<&str> = screen.trim_end().lines().collect();
    let skipped = count.map_or(0, |count| lines.len().saturating_sub(count));
    lines[skipped..].to_vec()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use komrade_fleet_client::{Directory, Project};
    use komrade_session::MemorySeat;
    use komrade_sessions_client::{Place, Session};

    use super::*;
    use crate::cmd::workspace::list::tests::{tree_of, workspace};
    use crate::local_daemon::fake::{Answers, FakeDaemon, empty_fleet, session_in};
    use crate::local_daemon::tests::soon;

    fn daemon() -> FakeDaemon {
        let workspace = "kp/login".parse().unwrap();
        FakeDaemon::start(session_in(Place::Workspace { workspace }), [], [])
    }

    fn of(daemon: &FakeDaemon, session: &str) -> SessionArg {
        SessionArg {
            session: session.to_owned(),
            daemon: daemon.socket(),
        }
    }

    #[tokio::test]
    async fn a_session_ends_alone_and_its_worktree_stays() {
        let seat = MemorySeat::outside();
        let daemon = daemon();
        let session = of(&daemon, "login@kp/login");

        let ended = soon(session_end(SessionEndArgs { session }, &seat)).await;

        assert!(ended.is_ok(), "{ended:?}");
        assert_eq!(daemon.asked(), ["end `a1b2c3d4`"]);
    }

    /// Two workspaces called `main`, one of them in the project `kp` at `/git/kp`, and the free session `a`. The IDs of
    /// two of the sessions start with an `a`.
    fn daemon_with_several() -> FakeDaemon {
        let of = |id: &str, name: &str, place: Place| Session {
            id: id.into(),
            name: name.to_owned(),
            directory: format!("/git/{id}").into(),
            branch: None,
            ..session_in(place)
        };
        let in_workspace = |id: &str, workspace: &str| {
            let workspace = workspace.parse().unwrap();
            of(id, "claude", Place::Workspace { workspace })
        };
        FakeDaemon::with(Answers {
            session: in_workspace("a1b2c3d4", "kp/main"),
            others: vec![
                in_workspace("b1b2c3d4", "web/main"),
                in_workspace("c1b2c3d4", "kp/authz"),
                of("d1b2c3d4", "a", Place::Free),
            ],
            fleet: Some(Directory {
                projects: vec![Project {
                    name: "kp".parse().unwrap(),
                    factory: "acme".parse().unwrap(),
                    aliases: vec![],
                    repositories: vec![],
                    default_repositories: vec![],
                    codes: Default::default(),
                    directory: Some("/git/kp".into()),
                }],
                ..empty_fleet()
            }),
            tree: tree_of(vec![workspace("kp/main"), workspace("kp/authz")]),
            ..Answers::default()
        })
    }

    #[tokio::test]
    async fn the_session_that_ends_is_the_one_that_was_named_and_nobody_is_asked() {
        let seat = MemorySeat::outside();
        let never = |question: &str| -> bool { panic!("asked: {question}") };
        for (query, here, ended) in [
            ("a", "/", "end `d1b2c3d4`"),
            ("a1b2c3d4", "/", "end `a1b2c3d4`"),
            ("claude@web/main", "/", "end `b1b2c3d4`"),
            ("claude@authz", "/", "end `c1b2c3d4`"),
            ("claude@.", "/git/kp/authz/src", "end `c1b2c3d4`"),
        ] {
            let daemon = daemon_with_several();

            let done = soon(end(
                &daemon.plane,
                &seat,
                query,
                Path::new(here),
                Some(&never),
            ))
            .await;

            assert!(done.is_ok(), "{query}: {done:?}");
            assert_eq!(daemon.asked(), [ended], "{query}");
        }
    }

    #[tokio::test]
    async fn a_session_that_was_named_loosely_ends_only_when_i_agree() {
        let seat = MemorySeat::outside();
        for (query, here, meant, ended) in [
            ("a1b2", "/", "claude@kp/main", "end `a1b2c3d4`"),
            (
                "claude@main",
                "/git/kp/authz",
                "claude@kp/main",
                "end `a1b2c3d4`",
            ),
        ] {
            let daemon = daemon_with_several();
            let here = Path::new(here);
            let question = RefCell::new(String::new());
            let answers = |yes: bool| {
                let question = &question;
                move |asked: &str| {
                    question.replace(asked.to_owned());
                    yes
                }
            };

            let nobody = soon(end(&daemon.plane, &seat, query, here, None)).await;
            let refused = soon(end(
                &daemon.plane,
                &seat,
                query,
                here,
                Some(&answers(false)),
            ))
            .await;
            let before = daemon.asked();
            let agreed = soon(end(&daemon.plane, &seat, query, here, Some(&answers(true)))).await;

            let said = nobody.unwrap_err().to_string();
            assert!(said.contains(&format!("means `{meant}`")), "{said}");
            assert!(refused.is_ok() && agreed.is_ok(), "{refused:?} {agreed:?}");
            assert!(before.is_empty(), "{before:?}");
            assert!(question.borrow().contains(meant), "{question:?}");
            assert_eq!(daemon.asked(), [ended]);
        }
    }

    #[tokio::test]
    async fn a_session_that_was_named_loosely_is_renamed_only_when_i_agree() {
        let daemon = daemon();
        let name = || "claude".parse().unwrap();
        let here = Path::new("/");
        let question = RefCell::new(String::new());
        let no = |asked: &str| {
            question.replace(asked.to_owned());
            false
        };

        let nobody = soon(rename(&daemon.plane, "a1b2", name(), here, None)).await;
        let refused = soon(rename(&daemon.plane, "a1b2", name(), here, Some(&no))).await;
        let before = daemon.asked();
        let agreed = soon(rename(&daemon.plane, "a1b2", name(), here, Some(&|_| true))).await;

        let said = nobody.unwrap_err().to_string();
        assert!(said.contains("means `login@kp/login`"), "{said}");
        assert!(refused.is_ok() && agreed.is_ok(), "{refused:?} {agreed:?}");
        assert!(before.is_empty(), "{before:?}");
        assert!(question.borrow().contains("login@kp/login"), "{question:?}");
        assert_eq!(daemon.asked().len(), 1, "{:?}", daemon.asked());
    }

    #[tokio::test]
    async fn a_rename_that_is_not_known_says_that_it_can_be_tried_again() {
        let reason = || "tmux hangs".to_owned();
        let not_known = RenameSessionError::NotKnown { reason: reason() };
        let not_renamed = RenameSessionError::NotRenamed { reason: reason() };
        for (refused, says) in [
            (
                not_known,
                "Whether the session was renamed is not known: tmux hangs. You can safely rename it again.",
            ),
            (not_renamed, "the session was not renamed: tmux hangs"),
        ] {
            let daemon = FakeDaemon::with(Answers {
                not_renamed: Some(refused),
                ..Answers::default()
            });

            let name = "claude".parse().unwrap();
            let done = soon(rename(
                &daemon.plane,
                "a1b2c3d4",
                name,
                Path::new("/"),
                None,
            ))
            .await;

            assert_eq!(done.unwrap_err().to_string(), says);
        }
    }

    #[tokio::test]
    async fn a_short_address_of_several_is_refused_outside_their_projects() {
        let seat = MemorySeat::outside();
        let daemon = daemon_with_several();
        let agree = |_: &str| true;

        let done = soon(end(
            &daemon.plane,
            &seat,
            "claude@main",
            Path::new("/"),
            Some(&agree),
        ))
        .await;

        let said = done.unwrap_err().to_string();
        assert!(said.starts_with("Several workspaces have"), "{said}");
        assert!(daemon.asked().is_empty());
    }

    #[tokio::test]
    async fn a_session_is_renamed_and_read_by_its_short_address() {
        let daemon = daemon();

        let renamed = soon(session_rename(SessionRenameArgs {
            session: of(&daemon, "login@login"),
            name: "claude".parse().unwrap(),
        }))
        .await;
        let read = soon(session_read(SessionReadArgs {
            session: of(&daemon, "login@login"),
            lines: None,
        }))
        .await;

        assert!(renamed.is_ok() && read.is_ok(), "{renamed:?} {read:?}");
        assert_eq!(
            daemon.asked(),
            ["rename `a1b2c3d4` to `claude`", "read `login`"]
        );
    }

    #[tokio::test]
    async fn a_session_is_named_the_main_one_and_a_guess_is_asked_about_first() {
        let daemon = daemon();
        let session = of(&daemon, "login@login");

        let named = soon(session_main(SessionMainArgs { session })).await;
        let guessed = soon(set_main(&daemon.plane, "a1b2", Path::new("/"), None)).await;

        assert!(named.is_ok(), "{named:?}");
        assert!(guessed.is_err(), "nobody can be asked");
        assert_eq!(daemon.asked(), ["name `a1b2c3d4` the main session"]);
    }

    #[test]
    fn the_last_lines_are_those_that_say_something() {
        let screen = "one\n\ntwo\nthree\n\n\n";

        assert_eq!(last_lines(screen, None), ["one", "", "two", "three"]);
        assert_eq!(last_lines(screen, Some(2)), ["two", "three"]);
        assert_eq!(last_lines(screen, Some(9)), ["one", "", "two", "three"]);
        assert!(last_lines("\n\n", Some(2)).is_empty());
    }
}
