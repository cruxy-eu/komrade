//! `komrade workspace`: the workspaces of the factories.
//!
//! It asks the local daemon, through the feature `workspaces` of its control plane.

use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::Args;
use komrade_control_client::{ControlClient, ControlClientConfiguration, SendError};
use komrade_machine::prelude::*;
use komrade_workspaces_client::{
    AdoptWorktree, AdoptWorktreeError, Workspace, WorkspaceName, WorkspacesClient, WorktreeKind,
};

use crate::cmd::CmdError;
use crate::cmd::local_daemon::{daemon_socket, no_daemon};

/// How long the daemon may take: it searches the directory of a factory for a worktree that it does not know, and
/// that is as slow as the disk.
const REQUEST_TIMEOUT: Duration = Duration::from_hours(1);

/// Arguments for `komrade workspace adopt`.
#[derive(Args)]
pub struct WorkspaceAdoptArgs {
    /// The worktree, or a directory in it
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// What to call the workspace in its folder [default: the name of its directory]
    #[arg(long)]
    pub name: Option<String>,

    /// The daemon's Unix socket [default: $XDG_RUNTIME_DIR/komrade/daemon.sock]
    #[arg(long, env = "KOMRADE_SOCKET")]
    pub socket: Option<PathBuf>,
}

/// Adopt a worktree as a workspace.
pub async fn workspace_adopt(args: WorkspaceAdoptArgs) -> Result<(), CmdError> {
    let name = args
        .name
        .map(|name| {
            WorkspaceName::new(&name)
                .or_raise(|| CmdError::failed(format!("`{name}` is no name of a workspace")))
        })
        .transpose()?;
    let path = worktree_around(&args.path)?;
    let socket = daemon_socket(args.socket)?;
    let configuration = ControlClientConfiguration {
        request_timeout: REQUEST_TIMEOUT,
        ..ControlClientConfiguration::new(socket.clone())
    };
    let control = ControlClient::new(configuration)
        .or_raise(|| CmdError::failed("Failed to create the client of the daemon"))?;
    let adopted = WorkspacesClient::new(control)
        .adopt_worktree(AdoptWorktree { path, name })
        .await
        .map_err(|error| unsent(&socket, &error))?;
    match adopted {
        Ok(workspace) => println!("Adopted {}", line(&workspace)),
        Err(refused) => bail!(CmdError::failed(refusal(&refused))),
    }
    Ok(())
}

/// The worktree that `path` is in: the nearest directory with a `.git`, so that one inside another is itself, but for
/// a submodule, which is part of the one around it. Its path is as it is on disk, because the daemon runs elsewhere.
fn worktree_around(path: &Path) -> Result<PathBuf, CmdError> {
    let there = path
        .canonicalize()
        .or_raise(|| CmdError::failed(format!("`{}` is no directory", path.display())))?;
    there
        .ancestors()
        .find(|directory| directory.join(".git").exists() && !is_submodule(directory))
        .map(Path::to_path_buf)
        .ok_or_raise(|| {
            CmdError::failed(format!(
                "`{}` is in no worktree of git. Name one, or a directory in it.",
                there.display()
            ))
        })
}

/// Whether the checkout at `directory` is a submodule: its `.git` names a git directory below the `modules` of another
/// one. A linked worktree of a submodule stands by itself, and git keeps a `commondir` for it.
fn is_submodule(directory: &Path) -> bool {
    let Ok(link) = std::fs::read_to_string(directory.join(".git")) else {
        return false;
    };
    let named = link.trim().trim_start_matches("gitdir:").trim();
    let Ok(git_directory) = directory.join(named).canonicalize() else {
        return false;
    };
    !git_directory.join("commondir").exists()
        && git_directory.ancestors().skip(1).any(|above| {
            above.ends_with("modules")
                && above
                    .parent()
                    .is_some_and(|around| around.join("HEAD").is_file())
        })
}

/// One line of a workspace: its address, its directory, and what it has checked out.
fn line(workspace: &Workspace) -> String {
    let mut line = workspace.address.to_string();
    if let Some(directory) = &workspace.directory {
        line.push_str(&format!("  {}", directory.display()));
    }
    for worktree in &workspace.worktrees {
        if let Some(branch) = &worktree.branch {
            line.push_str(&format!("  {branch}"));
        }
        if worktree.kind == WorktreeKind::Clone {
            line.push_str("  (the clone itself)");
        }
    }
    line
}

/// Why the worktree was not adopted, with what to do about it.
fn refusal(refused: &AdoptWorktreeError) -> String {
    match refused {
        AdoptWorktreeError::NoFactory { path } => format!(
            "`{}` is below the directory of no factory. Declare one with `komrade factory add <name> --dir <path>`.",
            path.display()
        ),
        AdoptWorktreeError::UnknownWorktree { path } => format!(
            "No worktree was found at `{}`. One in a hidden directory, or in another worktree, is not looked for: move it with `git worktree move`.",
            path.display()
        ),
        AdoptWorktreeError::NameTaken { workspace } => {
            format!("The name `{workspace}` is taken, or was once. Choose another with `--name`.")
        }
        AdoptWorktreeError::NoName { path } => format!(
            "`{}` gives no name of a workspace. Choose one with `--name`.",
            path.display()
        ),
        other => other.to_string(),
    }
}

/// What a failure to reach the workspaces of the daemon on `socket` is, in words.
fn unsent(socket: &Path, error: &SendError) -> CmdError {
    match error {
        SendError::Unreachable => no_daemon(socket),
        SendError::NotServed { .. } => CmdError::failed(
            "The daemon is older than this command and does not serve workspaces. Start it again with this komrade.",
        ),
        SendError::Unavailable { .. } => {
            CmdError::failed("The daemon runs, but its workspaces do not. Its log says why.")
        }
        error => CmdError::failed(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use komrade_workspaces_client::{Placement, Worktree};

    use super::*;

    #[test]
    fn a_directory_in_a_worktree_is_the_nearest_worktree_around_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let clone = root.join("main");
        let nested = clone.join("worktrees/authz");
        fs::create_dir_all(clone.join(".git")).unwrap();
        fs::create_dir_all(nested.join("src")).unwrap();
        // The `.git` of a linked worktree is a file.
        fs::write(nested.join(".git"), "gitdir: elsewhere").unwrap();

        assert_eq!(worktree_around(&clone).unwrap(), clone);
        assert_eq!(worktree_around(&clone.join("worktrees")).unwrap(), clone);
        assert_eq!(worktree_around(&nested.join("src")).unwrap(), nested);
        assert!(worktree_around(&root.join("nowhere")).is_err());
    }

    #[test]
    fn a_directory_in_a_submodule_is_the_worktree_around_that() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let clone = root.join("main");
        let linked = root.join("authz");
        let of_linked = clone.join(".git/worktrees/authz");
        let of_its_own = clone.join(".git/modules/vendor/lib/worktrees/fix");
        for (worktree, git_directory) in [
            (&clone, clone.join(".git/modules/vendor/lib")),
            (&linked, of_linked.join("modules/vendor/lib")),
        ] {
            let submodule = worktree.join("vendor/lib");
            fs::create_dir_all(submodule.join("src")).unwrap();
            fs::create_dir_all(&git_directory).unwrap();
            let link = format!("gitdir: {}\n", git_directory.display());
            fs::write(submodule.join(".git"), link).unwrap();
        }
        let fix = root.join("fix");
        for (worktree, git_directory) in [(&linked, &of_linked), (&fix, &of_its_own)] {
            fs::create_dir_all(worktree).unwrap();
            fs::create_dir_all(git_directory).unwrap();
            fs::write(git_directory.join("commondir"), "../..\n").unwrap();
            let link = format!("gitdir: {}\n", git_directory.display());
            fs::write(worktree.join(".git"), link).unwrap();
        }
        for git_directory in [clone.join(".git"), of_linked] {
            fs::write(git_directory.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        }

        let around = |path: PathBuf| worktree_around(&path).unwrap();
        assert_eq!(around(clone.join("vendor/lib/src")), clone);
        assert_eq!(around(linked.join("vendor/lib")), linked);
        assert_eq!(around(fix.clone()), fix);
    }

    #[test]
    fn a_line_names_the_worktree_that_was_adopted_and_says_when_it_is_the_clone() {
        let worktree = |kind| Worktree {
            path: "/git/kp/0.19/authz".into(),
            kind,
            repository: None,
            branch: Some("feat/authz".parse().unwrap()),
        };
        let workspace = |kind| Workspace {
            address: "kp/0.19/authz".parse().unwrap(),
            title: "authz".into(),
            prompt: None,
            placement: Placement::Anywhere,
            machine: "laptop".parse().unwrap(),
            directory: Some("/git/kp/0.19/authz".into()),
            parent: None,
            first_session: None,
            repositories: vec![],
            worktrees: vec![worktree(kind)],
            archived_at: None,
            unfinished: None,
        };

        assert_eq!(
            line(&workspace(WorktreeKind::Linked)),
            "kp/0.19/authz  /git/kp/0.19/authz  feat/authz"
        );
        assert_eq!(
            line(&workspace(WorktreeKind::Clone)),
            "kp/0.19/authz  /git/kp/0.19/authz  feat/authz  (the clone itself)"
        );
    }

    #[test]
    fn an_older_daemon_and_one_without_workspaces_are_said_apart() {
        let said = |error| unsent(Path::new("/run/k.sock"), &error).to_string();
        let feature = "workspaces";

        let older = said(SendError::NotServed {
            feature,
            operation: "adopt-worktree",
        });
        let without = said(SendError::Unavailable { feature });

        assert!(older.starts_with("The daemon is older"), "{older}");
        assert!(without.starts_with("The daemon runs, but"), "{without}");
    }

    #[tokio::test]
    async fn fails_clearly_when_no_daemon_is_running() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".git")).unwrap();

        let error = workspace_adopt(WorkspaceAdoptArgs {
            path: dir.path().into(),
            name: None,
            socket: Some(dir.path().join("daemon.sock")),
        })
        .await
        .unwrap_err();

        let CmdError::Failed(message) = &*error;
        assert!(
            message.starts_with("No komrade daemon running"),
            "{message}"
        );
    }
}
