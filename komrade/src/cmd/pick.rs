//! `komrade session pick`: choose a session or worktree to open, or start a
//! session, from a terminal UI.

use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use clap::Args;
use komrade_machine::client::{
    DefaultContext, ListSessionsOpts, OpenMode, OpenSessionOpts, StartSessionOpts,
};
use komrade_machine::prelude::*;
use komrade_pty::PtyName;
use komrade_session_picker::{Choice, Picker, PickerSession, PickerWorktree, WorktreeSource};

#[derive(Args)]
pub struct PickArgs {
    #[command(flatten)]
    pub global: GlobalArgs,
}

impl HasGlobalArgs for PickArgs {
    fn global(&self) -> &GlobalArgs {
        &self.global
    }
}

pub async fn pick(args: PickArgs) -> Result<(), CmdError> {
    let client = args
        .client()
        .or_raise(|| CmdError::failed("Failed to create client"))?;

    let opts = ListSessionsOpts {
        skip_checks: true,
        ..ListSessionsOpts::default()
    };
    let entries = client
        .list_sessions(opts)
        .await
        .or_raise(|| CmdError::failed("Failed to list sessions"))?;
    let sessions = entries
        .into_iter()
        .map(|entry| {
            let live = !entry.session.is_stale() && client.pty_alive(&entry.session.pty_name());
            PickerSession {
                session: entry.session,
                live,
            }
        })
        .collect();
    let current_worktree = client.git().ok().and_then(|git| git.repo_root().ok());

    let choice = Picker::new(sessions, current_worktree)
        .with_worktrees(&GitWorktrees { client: &client })
        .run()
        .or_raise(|| CmdError::failed("Failed to run the picker"))?;

    let mode = if std::env::var_os("TMUX").is_some() {
        OpenMode::Switch
    } else {
        OpenMode::Attach
    };
    match choice {
        Choice::Quit => Ok(()),
        Choice::Open(session) => {
            let opts = OpenSessionOpts {
                mode,
                ..OpenSessionOpts::default()
            };
            client
                .open_session(session.id.as_str(), opts)
                .or_raise(|| CmdError::failed("Failed to open the session"))?;
            Ok(())
        }
        Choice::OpenWorktree(worktree) => {
            let backend = client
                .pty()
                .ok_or_raise(|| CmdError::failed("No PTY backend available"))?;
            let name = worktree.pty_name();
            let pty = match backend.connect(&name) {
                Ok(pty) => pty,
                Err(_) => {
                    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
                    backend
                        .spawn(&shell, &name, &worktree.path)
                        .or_raise(|| CmdError::failed("Failed to start a tmux session"))?
                }
            };
            match mode {
                OpenMode::Switch => pty.switch_to(),
                OpenMode::Attach => pty.attach(),
            }
            .or_raise(|| CmdError::failed("Failed to open the worktree"))?;
            Ok(())
        }
        Choice::Create { cwd, prompt } => {
            let target = args
                .global
                .client_in(&cwd)
                .or_raise(|| CmdError::failed("Failed to create client"))?;
            let opts = StartSessionOpts::default()
                .cwd(cwd)
                .switch(mode == OpenMode::Switch);
            let output = target
                .start_session(&prompt, opts)
                .or_raise(|| CmdError::failed("Failed to start session"))?;
            if mode == OpenMode::Attach {
                let opts = OpenSessionOpts {
                    mode,
                    ..OpenSessionOpts::default()
                };
                target
                    .open_session(output.session.id.as_str(), opts)
                    .or_raise(|| CmdError::failed("Failed to attach to the session"))?;
            }
            Ok(())
        }
    }
}

/// The worktrees of the repository the picker runs in.
struct GitWorktrees<'a> {
    client: &'a Client<DefaultContext>,
}

impl WorktreeSource for GitWorktrees<'_> {
    fn worktrees(&self) -> Vec<PickerWorktree> {
        let Ok(git) = self.client.git() else {
            return Vec::new();
        };
        git.list_worktrees()
            .unwrap_or_default()
            .into_iter()
            .map(|worktree| {
                let mut entry = PickerWorktree {
                    path: worktree.path,
                    branch: worktree.branch,
                    live: false,
                };
                entry.live = self.client.pty_alive(&entry.pty_name());
                entry
            })
            .collect()
    }
}

trait PtyAlive {
    fn pty_alive(&self, name: &PtyName) -> bool;
}

impl PtyAlive for Client<DefaultContext> {
    fn pty_alive(&self, name: &PtyName) -> bool {
        self.pty()
            .and_then(|backend| backend.connect(name).ok())
            .is_some_and(|pty| pty.is_alive().unwrap_or(false))
    }
}

/// The tmux session a plain worktree gets: named like a komrade session's
/// default, after the directory.
trait WorktreePtyName {
    fn pty_name(&self) -> PtyName;
}

impl WorktreePtyName for PickerWorktree {
    fn pty_name(&self) -> PtyName {
        PtyName::new(self.dir_name().replace(['.', ':'], "_"))
    }
}
