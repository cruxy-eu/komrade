//! `komrade workspace`: the workspaces of the projects.
//!
//! It asks the local daemon, through the feature `workspaces` of its control plane.

use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use clap::Args;
use komrade_machine::prelude::*;
use komrade_workspaces_client::{
    AddRepository, AddRepositoryError, AdoptWorktree, AdoptWorktreeError, ForgetWorkspace,
    RenameWorkspace, Tree, Workspace, WorkspaceAddress, WorkspaceName,
};

use crate::cmd::CmdError;
use crate::cmd::end_workspace::{
    How, Outcome, WhenSomethingIsLost, directory_stays, end_workspace,
};
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::cmd::tmux::Here;
use crate::cmd::workspace_list::{Named, line, named, repository_named, workspaces_of};
use crate::prompt::{self, Agree};

/// Arguments for `komrade workspace adopt`.
#[derive(Args)]
pub struct WorkspaceAdoptArgs {
    /// The worktree, or a directory in it
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// What to call the workspace in its folder [default: the name of its directory]
    #[arg(long)]
    pub name: Option<String>,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Arguments for `komrade workspace add-repo`.
#[derive(Args)]
pub struct WorkspaceAddRepoArgs {
    /// The workspace: its address, as `kp/0.19/authz`, `.` for the one I am in, or words that only it has
    pub workspace: String,

    /// The repository: its name, as `widgets`, its code, as `w`, or `github.com/acme/widgets`
    pub repo: String,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Arguments for `komrade workspace archive`.
#[derive(Args)]
pub struct WorkspaceArchiveArgs {
    #[command(flatten)]
    pub workspace: WorkspaceArg,
}

/// Arguments for `komrade workspace rm`.
#[derive(Args)]
pub struct WorkspaceRmArgs {
    #[command(flatten)]
    pub workspace: WorkspaceArg,

    /// Do not ask, also when work would be lost or a worktree is forgotten
    #[arg(short, long)]
    pub force: bool,
}

/// Arguments for `komrade workspace rename`.
#[derive(Args)]
pub struct WorkspaceRenameArgs {
    #[command(flatten)]
    pub workspace: WorkspaceArg,

    /// What it is listed as
    #[arg(long)]
    pub title: String,
}

/// Arguments for `komrade workspace forget`.
#[derive(Args)]
pub struct WorkspaceForgetArgs {
    /// The workspace, by its address, as `kp/0.19/authz`
    pub workspace: WorkspaceAddress,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Which workspace a command is about.
#[derive(Args)]
pub struct WorkspaceArg {
    /// The workspace: its address, as `kp/0.19/authz`, `.` for the one I am in, or words of its name, its branch or
    /// its prompt
    #[arg(required = true, num_args = 1..)]
    pub workspace: Vec<String>,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// The workspace of `tree` that `of` names, for a command that takes nothing away.
pub fn named_in(tree: &Tree, of: &WorkspaceArg) -> Result<Workspace, CmdError> {
    let (Named::Exactly(address) | Named::Loosely(address)) = meant_in(tree, of)?;
    workspace_at(tree, &address)
}

/// What `of` means in `tree`, and whether it says so exactly.
fn meant_in(tree: &Tree, of: &WorkspaceArg) -> Result<Named, CmdError> {
    let here = std::env::current_dir()
        .and_then(|here| here.canonicalize())
        .or_raise(|| CmdError::failed("The directory you are in cannot be read"))?;
    named(tree, &of.workspace.join(" "), &here)
}

fn workspace_at(tree: &Tree, address: &WorkspaceAddress) -> Result<Workspace, CmdError> {
    workspaces_of(tree)
        .find(|it| it.address == *address)
        .cloned()
        .ok_or_raise(|| CmdError::failed(format!("There is no workspace `{address}`")))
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
    let daemon = ControlPlane::at(args.daemon)?;
    let adopted = daemon
        .patient_workspaces()
        .adopt_worktree(AdoptWorktree { path, name })
        .await
        .map_err(|error| daemon.unsent(&error))?;
    match adopted {
        Ok(workspace) => println!("Adopted {}", line(&workspace)),
        Err(refused) => bail!(CmdError::failed(refusal(&refused))),
    }
    Ok(())
}

/// Add another repository of its project to a workspace.
pub async fn workspace_add_repo(args: WorkspaceAddRepoArgs) -> Result<(), CmdError> {
    let daemon = ControlPlane::at(args.daemon)?;
    let here = std::env::current_dir()
        .and_then(|here| here.canonicalize())
        .or_raise(|| CmdError::failed("The directory you are in cannot be read"))?;
    let tree = daemon.tree().await?;
    let (Named::Exactly(workspace) | Named::Loosely(workspace)) =
        named(&tree, &args.workspace, &here)?;
    let fleet = daemon.fleet_directory().await?;
    let repository = repository_named(&tree, &fleet, &workspace, &args.repo)?;
    let added = daemon
        .patient_workspaces()
        .add_repository(AddRepository {
            workspace,
            repository: repository.clone(),
        })
        .await
        .map_err(|error| daemon.unsent(&error))?;
    match added {
        Ok(workspace) => println!("Added {repository} to {}", line(&workspace)),
        Err(refused) => bail!(CmdError::failed(not_added(&refused))),
    }
    Ok(())
}

/// Why the repository was not added, with what to do about it.
fn not_added(refused: &AddRepositoryError) -> String {
    match refused {
        AddRepositoryError::NotFinished { .. } => {
            format!("{refused}. The same command goes on with it.")
        }
        other => other.to_string(),
    }
}

/// Archive a workspace: its worktrees go, and its branches and its record stay.
pub async fn workspace_archive(args: WorkspaceArchiveArgs) -> Result<(), CmdError> {
    let caller = Here::find().map(|here| here.of_workspaces());
    end(args.workspace, How::Archive { caller }, None).await
}

/// Remove a workspace.
pub async fn workspace_rm(args: WorkspaceRmArgs) -> Result<(), CmdError> {
    let caller = Here::find().map(|here| here.of_workspaces());
    let force = args.force.then_some(WhenSomethingIsLost::LoseIt);
    end(args.workspace, How::Remove { caller }, force).await
}

/// Ends the workspace that `of` names. Without `when`, whoever is there is asked.
async fn end(
    of: WorkspaceArg,
    how: How,
    when: Option<WhenSomethingIsLost>,
) -> Result<(), CmdError> {
    let daemon = ControlPlane::at(of.daemon)?;
    let here = std::env::current_dir()
        .and_then(|here| here.canonicalize())
        .or_raise(|| CmdError::failed("The directory you are in cannot be read"))?;
    let words = of.workspace.join(" ");
    let named = named(&daemon.tree().await?, &words, &here)?;
    let in_terminal = std::io::stdin().is_terminal();
    let workspace = match named {
        Named::Exactly(workspace) => workspace,
        Named::Loosely(workspace) => {
            if when.is_none() {
                if !in_terminal {
                    bail!(CmdError::failed(format!(
                        "`{words}` means `{workspace}`: name it so, as there is no terminal to ask in."
                    )));
                }
                if !prompt::confirm(&format!(
                    "`{words}` is `{workspace}`. Is it to be {}?",
                    how.done()
                )) {
                    println!("Aborted.");
                    return Ok(());
                }
            }
            workspace
        }
    };
    let when = when.unwrap_or_else(|| match Here::find() {
        _ if in_terminal => WhenSomethingIsLost::AskInTerminal,
        Some(here) => WhenSomethingIsLost::AskInPopup { here },
        None => WhenSomethingIsLost::Refuse,
    });
    match end_workspace(&daemon, &workspace, &how, when).await? {
        Outcome::Ended(ended) => {
            println!("The workspace `{workspace}` is {}.", how.done());
            for merged in &ended.merged {
                println!(
                    "The commits of `{}` were merged with #{}.",
                    merged.path.display(),
                    merged.pull_request
                );
            }
            for path in &ended.nothing_at {
                println!("Nothing was found at `{}`.", path.display());
            }
            if let Some(left) = &ended.left {
                println!("{}", directory_stays(left));
            }
        }
        Outcome::NotKnown { reason } => bail!(CmdError::failed(reason)),
        Outcome::Spared => println!("The workspace `{workspace}` stays."),
        Outcome::IsClone => bail!(CmdError::failed(format!(
            "The workspace `{workspace}` is a clone itself, and every branch would go with it. It stays."
        ))),
    }
    Ok(())
}

/// Give a workspace another title.
pub async fn workspace_rename(args: WorkspaceRenameArgs) -> Result<(), CmdError> {
    rename(args, prompt::in_terminal()).await
}

/// Renames the workspace that `args` mean. There is no `agree` where nobody can be asked.
async fn rename(args: WorkspaceRenameArgs, agree: Option<Agree<'_>>) -> Result<(), CmdError> {
    let daemon = ControlPlane::at(args.workspace.daemon.clone())?;
    let tree = daemon.tree().await?;
    let workspace = match meant_in(&tree, &args.workspace)? {
        Named::Exactly(address) => workspace_at(&tree, &address)?,
        // Its title is replaced, and may be all that I knew it by, so a guess is asked about first.
        Named::Loosely(address) => {
            let words = args.workspace.workspace.join(" ");
            let workspace = workspace_at(&tree, &address)?;
            let Some(agree) = agree else {
                bail!(CmdError::failed(format!(
                    "`{words}` means `{address}`: name it so, as there is no terminal to ask in."
                )));
            };
            if !agree(&format!(
                "`{words}` is `{address}`, with the title \"{}\". Is it to get another?",
                workspace.title
            )) {
                println!("Aborted.");
                return Ok(());
            }
            workspace
        }
    };
    let renamed = daemon
        .patient_workspaces()
        .rename_workspace(RenameWorkspace {
            workspace: workspace.address,
            title: args.title,
        })
        .await
        .map_err(|error| daemon.unsent(&error))?;
    match renamed {
        Ok(renamed) => println!(
            "The title of `{}` was \"{}\", and is \"{}\" now.",
            renamed.address, workspace.title, renamed.title
        ),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
    Ok(())
}

/// Drop the record of a workspace that cannot be read.
pub async fn workspace_forget(args: WorkspaceForgetArgs) -> Result<(), CmdError> {
    let daemon = ControlPlane::at(args.daemon)?;
    let forgotten = daemon
        .patient_workspaces()
        .forget_workspace(ForgetWorkspace {
            workspace: args.workspace,
        })
        .await
        .map_err(|error| daemon.unsent(&error))?;
    match forgotten {
        Ok(forgotten) => println!(
            "Forgot `{}`. Its directory is as it was.",
            forgotten.workspace
        ),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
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

/// Why the worktree was not adopted, with what to do about it.
fn refusal(refused: &AdoptWorktreeError) -> String {
    match refused {
        AdoptWorktreeError::NoProject { path } => format!(
            "`{}` is below the directory of no project. Declare one with `komrade project add <name> --dir <path>`.",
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

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::fs;

    use super::*;
    use crate::cmd::local_daemon::tests::soon;
    use crate::cmd::scripted_daemon::{Scripted, ScriptedDaemon};
    use crate::cmd::workspace_list::tests::{tree_of, workspace};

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

    #[tokio::test]
    async fn a_workspace_that_words_name_gets_the_title_only_when_i_agree_and_a_refusal_is_said() {
        let daemon = ScriptedDaemon::with(Scripted {
            tree: tree_of(vec![workspace("kp/login"), workspace("kp/main")]),
            ..Scripted::default()
        });
        let args = |words: &str, title: &str| WorkspaceRenameArgs {
            workspace: WorkspaceArg {
                workspace: vec![words.to_owned()],
                daemon: daemon.socket(),
            },
            title: title.to_owned(),
        };
        let question = RefCell::new(String::new());
        let no = |asked: &str| {
            question.replace(asked.to_owned());
            false
        };

        let nobody = soon(rename(args("login", "Log in again"), None)).await;
        let not_agreed = soon(rename(args("login", "Log in again"), Some(&no))).await;
        let before = daemon.asked();
        let renamed = soon(rename(args("login", "Log in again"), Some(&|_| true))).await;
        let refused = soon(rename(args("kp/main", ""), None)).await;

        let said = nobody.unwrap_err().to_string();
        assert!(said.contains("`login` means `kp/login`"), "{said}");
        assert!(not_agreed.is_ok(), "{not_agreed:?}");
        assert!(question.borrow().contains("`kp/login`"), "{question:?}");
        assert!(before.is_empty(), "{before:?}");
        assert!(renamed.is_ok(), "{renamed:?}");
        assert!(
            refused
                .unwrap_err()
                .to_string()
                .contains("a title says something")
        );
        assert_eq!(
            daemon.asked(),
            ["call `kp/login` \"Log in again\"", "call `kp/main` \"\""]
        );
    }

    #[tokio::test]
    async fn fails_clearly_when_no_daemon_is_running() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".git")).unwrap();

        let error = workspace_adopt(WorkspaceAdoptArgs {
            path: dir.path().into(),
            name: None,
            daemon: Some(dir.path().join("daemon.sock")).into(),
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
