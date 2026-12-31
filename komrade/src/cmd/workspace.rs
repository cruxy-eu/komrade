//! `komrade workspace`: the workspaces of the projects.
//!
//! It asks the local daemon, through the feature `workspaces` of its control plane.

pub(super) mod end;
pub(super) mod list;
pub mod named;
pub(super) mod open;
mod show;
mod start;

use std::path::{Path, PathBuf};

use clap::Args;
use komrade_fleet_client::Directory;
use komrade_machine::prelude::*;
use komrade_session::Seat;
use komrade_workspaces_client::{
    AddRepository, AddRepositoryError, AdoptWorktree, AdoptWorktreeError, ForgetWorkspace,
    RenameWorkspace, Tree, Workspace, WorkspaceAddress, WorkspaceName,
};

use crate::caller::Caller;
use crate::cmd::workspace::end::{
    How, HowIAmAsked, Outcome, directory_stays, end_workspace, files_stay,
};
use crate::cmd::workspace::list::line;
use crate::cmd::workspace::named::{Named, named, repository_named, workspaces_of};
use crate::error::CmdError;
use crate::global::here;
use crate::local_daemon::SocketArgs;
use crate::local_daemon::asking::as_proven;
use crate::prompt::{self, Agree};

pub use list::{WorkspaceListArgs, workspace_list};
pub use open::{WorkspaceOpenArgs, workspace_open};
pub use show::{WorkspaceShowArgs, workspace_show};
pub use start::{WorkspaceStartArgs, workspace_start};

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
pub fn named_in(tree: &Tree, fleet: &Directory, of: &WorkspaceArg) -> Result<Workspace, CmdError> {
    workspace_meant(tree, fleet, &of.workspace.join(" "), &here()?)
}

/// The workspace of `tree` that `words` name in `here`, for a command that takes nothing away.
pub fn workspace_meant(
    tree: &Tree,
    fleet: &Directory,
    words: &str,
    here: &Path,
) -> Result<Workspace, CmdError> {
    let (Named::Exactly(address) | Named::Loosely(address)) = named(tree, fleet, words, here)?;
    workspace_at(tree, &address)
}

/// What `of` means in `tree`, and whether it says so exactly.
fn meant_in(tree: &Tree, fleet: &Directory, of: &WorkspaceArg) -> Result<Named, CmdError> {
    named(tree, fleet, &of.workspace.join(" "), &here()?)
}

/// The workspace of `tree` at `address`.
pub fn workspace_at(tree: &Tree, address: &WorkspaceAddress) -> Result<Workspace, CmdError> {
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
    let daemon = as_proven(args.daemon).await?;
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
    let daemon = as_proven(args.daemon).await?;
    let here = here()?;
    let tree = daemon.tree().await?;
    let fleet = daemon.fleet_directory().await?;
    let (Named::Exactly(workspace) | Named::Loosely(workspace)) =
        named(&tree, &fleet, &args.workspace, &here)?;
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

/// Archive a workspace.
pub async fn workspace_archive(
    args: WorkspaceArchiveArgs,
    seat: &impl Seat,
) -> Result<(), CmdError> {
    let caller = Caller::at(seat).await;
    archive_from(
        args,
        caller.as_ref(),
        asked_from(prompt::in_terminal(), caller.as_ref(), seat),
    )
    .await
}

/// Remove a workspace.
pub async fn workspace_rm(args: WorkspaceRmArgs, seat: &impl Seat) -> Result<(), CmdError> {
    let caller = Caller::at(seat).await;
    remove_from(
        args,
        caller.as_ref(),
        asked_from(prompt::in_terminal(), caller.as_ref(), seat),
    )
    .await
}

/// How whoever runs this is asked: in their terminal when they can `agree` there, and otherwise over the terminal that they
/// are in, that of `caller`, at `seat`.
fn asked_from<'a, S: Seat>(
    agree: Option<Agree<'a>>,
    caller: Option<&Caller>,
    seat: &'a S,
) -> HowIAmAsked<'a, S> {
    match (agree, caller) {
        (Some(agree), _) => HowIAmAsked::InTerminal { agree },
        (None, Some(caller)) => HowIAmAsked::InPopup {
            seat,
            over: caller.terminal.clone(),
        },
        (None, None) => HowIAmAsked::NobodyIsThere,
    }
}

async fn archive_from(
    args: WorkspaceArchiveArgs,
    caller: Option<&Caller>,
    asked: HowIAmAsked<'_, impl Seat>,
) -> Result<(), CmdError> {
    let caller = caller.map(Caller::of_workspaces);
    end(args.workspace, How::Archive { caller }, asked).await
}

async fn remove_from(
    args: WorkspaceRmArgs,
    caller: Option<&Caller>,
    asked: HowIAmAsked<'_, impl Seat>,
) -> Result<(), CmdError> {
    let caller = caller.map(Caller::of_workspaces);
    let asked = if args.force {
        HowIAmAsked::NotAtAll
    } else {
        asked
    };
    end(args.workspace, How::Remove { caller }, asked).await
}

/// Ends the workspace that `of` names.
async fn end(
    of: WorkspaceArg,
    how: How,
    asked: HowIAmAsked<'_, impl Seat>,
) -> Result<(), CmdError> {
    let daemon = as_proven(of.daemon).await?;
    let words = of.workspace.join(" ");
    let (tree, fleet) = (daemon.tree().await?, daemon.fleet_directory().await?);
    let named = named(&tree, &fleet, &words, &here()?)?;
    let workspace = match (named, &asked) {
        // It may be an address that I mistyped, or a branch that is elsewhere by now, and nobody asks me.
        (Named::Loosely(workspace), HowIAmAsked::NotAtAll) if words.contains('/') => {
            bail!(CmdError::failed(format!(
                "`{words}` means `{workspace}`: with `--force`, name it so."
            )))
        }
        (Named::Exactly(workspace), _) | (Named::Loosely(workspace), HowIAmAsked::NotAtAll) => {
            workspace
        }
        (Named::Loosely(workspace), asked) => {
            let agree = match asked {
                HowIAmAsked::InTerminal { agree } => Some(*agree),
                _ => None,
            };
            let question = format!(". Is it to be {}?", how.done());
            if !prompt::agrees_to_guess(agree, &words, &workspace.to_string(), &question)? {
                return Ok(());
            }
            workspace
        }
    };
    match end_workspace(&daemon, &workspace, &how, asked).await? {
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
            for path in &ended.files_at {
                println!("{}", files_stay(path));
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
    let daemon = as_proven(args.workspace.daemon.clone()).await?;
    let (tree, fleet) = (daemon.tree().await?, daemon.fleet_directory().await?);
    let workspace = match meant_in(&tree, &fleet, &args.workspace)? {
        Named::Exactly(address) => workspace_at(&tree, &address)?,
        // Its title is replaced, and may be all that I knew it by, so a guess is asked about first.
        Named::Loosely(address) => {
            let words = args.workspace.workspace.join(" ");
            let workspace = workspace_at(&tree, &address)?;
            let question = format!(
                ", with the title \"{}\". Is it to get another?",
                workspace.title
            );
            if !prompt::agrees_to_guess(agree, &words, &address.to_string(), &question)? {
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
    let daemon = as_proven(args.daemon).await?;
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

    use komrade_session::MemorySeat;
    use komrade_workspaces_client::{EndWorkspaceError, Ended, SessionThere, ToGiveUp, WorkToLose};

    use super::*;
    use crate::cmd::workspace::list::tests::{tree_of, workspace};
    use crate::local_daemon::fake::{Answers, FakeDaemon, fleet_with};
    use crate::local_daemon::tests::soon;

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
        let daemon = FakeDaemon::with(Answers {
            tree: tree_of(vec![workspace("kp/login"), workspace("kp/main")]),
            ..Answers::default()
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

    #[test]
    fn whoever_ends_a_workspace_is_asked_in_a_popup_when_only_tmux_can_reach_them() {
        let yes = |_: &str| true;
        let me = Caller::in_terminal("kp/login/claude");
        let seat = MemorySeat::in_terminal("kp/login/claude");

        for caller in [None, Some(&me)] {
            let asked = asked_from(Some(&yes), caller, &seat);
            assert!(
                matches!(asked, HowIAmAsked::InTerminal { .. }),
                "{caller:?}"
            );
        }
        assert!(matches!(
            asked_from(None, Some(&me), &seat),
            HowIAmAsked::InPopup { over, .. } if over == me.terminal
        ));
        assert!(matches!(
            asked_from(None, None, &seat),
            HowIAmAsked::NobodyIsThere
        ));
    }

    /// `komrade workspace archive` and `rm`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Command {
        Archive,
        Remove,
        ForceRemove,
    }

    const LOST: &str = "/git/kp/login";

    /// What comes of a command about `kp/login`, whose daemon holds it back for `holds`, if for anything, until that is
    /// agreed to: the answer, what the daemon was asked, and what I was.
    async fn ending(
        does: Command,
        holds: Option<ToGiveUp>,
        agrees: Option<bool>,
    ) -> (Result<(), CmdError>, Vec<String>, Vec<String>) {
        let login: WorkspaceAddress = "kp/login".parse().unwrap();
        let held_back = || {
            let to_give_up = Box::new(holds.clone()?);
            let workspace = login.clone();
            Some(Err(EndWorkspaceError::ConsentNeeded {
                workspace,
                to_give_up,
                unfinished: None,
            }))
        };
        let ended = Ok(Ended {
            workspace: workspace("kp/login"),
            nothing_at: Vec::new(),
            files_at: Vec::new(),
            merged: Vec::new(),
            left: None,
        });
        // Whoever asked me looks again before it sends my consent.
        let looks_again = (does != Command::ForceRemove).then(held_back).flatten();
        let answers = held_back().into_iter().chain(looks_again).chain([ended]);
        let has = Answers {
            tree: tree_of(vec![workspace("kp/login"), workspace("kp/main")]),
            ..Answers::default()
        };
        let daemon = FakeDaemon::serving(has, [], answers);
        let of = WorkspaceArg {
            workspace: vec!["kp/login".to_owned()],
            daemon: daemon.socket(),
        };
        let questions = RefCell::new(Vec::new());
        let agree = |question: &str| {
            questions.borrow_mut().push(question.to_owned());
            agrees == Some(true)
        };
        let asked: HowIAmAsked<'_, MemorySeat> = match agrees {
            Some(_) => HowIAmAsked::InTerminal { agree: &agree },
            None => HowIAmAsked::NobodyIsThere,
        };
        let came = match does {
            Command::Archive => {
                let args = WorkspaceArchiveArgs { workspace: of };
                soon(archive_from(args, None, asked)).await
            }
            Command::Remove | Command::ForceRemove => {
                let force = does == Command::ForceRemove;
                let args = WorkspaceRmArgs {
                    workspace: of,
                    force,
                };
                soon(remove_from(args, None, asked)).await
            }
        };
        (came, daemon.asked(), questions.into_inner())
    }

    fn lost_work() -> ToGiveUp {
        ToGiveUp {
            work: vec![WorkToLose {
                path: LOST.into(),
                uncommitted: 2,
                unpushed: 0,
                only_tagged: 0,
                merged: None,
            }],
            ..ToGiveUp::default()
        }
    }

    fn working_agent() -> ToGiveUp {
        ToGiveUp {
            working: vec![SessionThere {
                id: "claude".into(),
                terminal: "kp/login/claude".to_owned(),
            }],
            ..ToGiveUp::default()
        }
    }

    fn both() -> ToGiveUp {
        ToGiveUp {
            working: working_agent().working,
            ..lost_work()
        }
    }

    #[tokio::test]
    async fn a_workspace_that_holds_nothing_ends_and_i_am_asked_nothing() {
        for (does, asked) in [
            (Command::Archive, "archive `kp/login`"),
            (Command::Remove, "remove `kp/login`"),
        ] {
            let (came, of_daemon, of_me) = ending(does, None, Some(false)).await;

            assert!(came.is_ok(), "{does:?}: {came:?}");
            assert_eq!(of_daemon, [asked]);
            assert!(of_me.is_empty(), "{of_me:?}");
        }
    }

    #[tokio::test]
    async fn lost_work_and_an_agent_that_works_each_keep_a_workspace_where_nobody_is_there() {
        let work = "2 files not committed";
        let agent = "an agent that works, in `kp/login/claude`";
        for does in [Command::Archive, Command::Remove] {
            for (holds, says, not) in [(lost_work(), work, agent), (working_agent(), agent, work)] {
                let (came, of_daemon, _) = ending(does, Some(holds), None).await;

                let refused = came.unwrap_err().to_string();
                assert!(refused.contains(says), "{refused}");
                assert!(!refused.contains(not), "{refused}");
                assert_eq!(of_daemon.len(), 1, "nothing was agreed to: {of_daemon:?}");
            }
        }
    }

    #[tokio::test]
    async fn one_yes_covers_the_work_and_the_agent_and_a_no_keeps_both() {
        for (does, plain) in [
            (Command::Archive, "archive `kp/login`"),
            (Command::Remove, "remove `kp/login`"),
        ] {
            let (yes, agreed, questions) = ending(does, Some(both()), Some(true)).await;
            let (no, not_agreed, _) = ending(does, Some(both()), Some(false)).await;

            assert!(yes.is_ok() && no.is_ok(), "{yes:?} {no:?}");
            let consent = format!("{plain}, ending `claude`, losing `{LOST}`");
            assert_eq!(agreed, [plain, plain, consent.as_str()]);
            assert_eq!(not_agreed, [plain]);
            let [question] = questions.as_slice() else {
                panic!("one question, and not {questions:?}");
            };
            assert!(question.contains("2 files not committed"), "{question}");
            assert!(question.contains("`kp/login/claude`"), "{question}");
        }
    }

    #[tokio::test]
    async fn a_forced_removal_asks_nobody_and_agrees_to_what_it_was_told() {
        let (came, of_daemon, of_me) =
            ending(Command::ForceRemove, Some(both()), Some(false)).await;

        assert!(came.is_ok(), "{came:?}");
        assert!(of_me.is_empty(), "{of_me:?}");
        assert_eq!(
            of_daemon,
            [
                "remove `kp/login`".to_owned(),
                format!("remove `kp/login`, ending `claude`, losing `{LOST}`"),
            ]
        );
    }

    /// A daemon with `kp/login` and `kp/main`, whose project is also called `platform`.
    fn daemon_with_an_alias() -> FakeDaemon {
        FakeDaemon::with(Answers {
            tree: tree_of(vec![workspace("kp/login"), workspace("kp/main")]),
            fleet: Some(fleet_with("kp", "platform")),
            ..Answers::default()
        })
    }

    /// What `komrade workspace show` says of `words`, and `komrade workspace rename` where nobody can be asked.
    async fn shown_and_renamed(
        daemon: &FakeDaemon,
        words: &str,
    ) -> [std::result::Result<(), String>; 2] {
        let of = || WorkspaceArg {
            workspace: vec![words.to_owned()],
            daemon: daemon.socket(),
        };
        let shown = soon(show::workspace_show(WorkspaceShowArgs { workspace: of() })).await;
        let args = WorkspaceRenameArgs {
            workspace: of(),
            title: "Log in again".to_owned(),
        };
        let renamed = soon(rename(args, None)).await;
        [shown, renamed].map(|it| it.map_err(|error| error.to_string()))
    }

    #[tokio::test]
    async fn an_alias_of_a_project_works_in_the_address_of_a_workspace() {
        let daemon = daemon_with_an_alias();

        let came = shown_and_renamed(&daemon, "platform/login").await;

        assert_eq!(came, [Ok(()), Ok(())]);
    }

    #[tokio::test]
    async fn an_alias_of_a_project_lists_its_workspaces() {
        let daemon = daemon_with_an_alias();
        let listed = async |project: &str| {
            let args = WorkspaceListArgs {
                factory: None,
                project: Some(project.to_owned()),
                archived: false,
                needs_me: false,
                daemon: daemon.socket(),
            };
            let listed = soon(workspace_list(args)).await;
            listed.map_err(|error| error.to_string())
        };

        assert_eq!(listed("kp").await, Ok(()));
        assert_eq!(listed("platform").await, Ok(()));
        for none in ["web", "No Name"] {
            let refused = Err(format!("There is no project `{none}`"));
            assert_eq!(listed(none).await, refused);
        }
    }

    #[tokio::test]
    async fn a_forced_removal_takes_no_guess_with_a_slash() {
        for (there, words) in [
            ("kp/login", "feat/login"),
            // The branch of it is `feat/login-2`.
            ("kp/login-2", "feat/login"),
            // The project is mistyped.
            ("kp/login", "p/login"),
        ] {
            let ended = Ok(Ended {
                workspace: workspace(there),
                nothing_at: Vec::new(),
                files_at: Vec::new(),
                merged: Vec::new(),
                left: None,
            });
            let has = Answers {
                tree: tree_of(vec![workspace(there)]),
                ..Answers::default()
            };
            let daemon = FakeDaemon::serving(has, [], [ended]);
            let args = WorkspaceRmArgs {
                workspace: WorkspaceArg {
                    workspace: vec![words.to_owned()],
                    daemon: daemon.socket(),
                },
                force: true,
            };

            let nobody: HowIAmAsked<'_, MemorySeat> = HowIAmAsked::NobodyIsThere;
            let refused = soon(remove_from(args, None, nobody)).await;

            assert_eq!(
                refused.map_err(|error| error.to_string()),
                Err(format!(
                    "`{words}` means `{there}`: with `--force`, name it so."
                ))
            );
            assert_eq!(daemon.asked(), Vec::<String>::new(), "{words}");
        }
    }

    #[tokio::test]
    async fn a_forced_removal_takes_an_alias_and_words_that_one_workspace_has() {
        for words in [&["platform/login"][..], &["login", "feat"]] {
            let ended = Ok(Ended {
                workspace: workspace("kp/login"),
                nothing_at: Vec::new(),
                files_at: Vec::new(),
                merged: Vec::new(),
                left: None,
            });
            let has = Answers {
                tree: tree_of(vec![workspace("kp/login"), workspace("kp/main")]),
                fleet: Some(fleet_with("kp", "platform")),
                ..Answers::default()
            };
            let daemon = FakeDaemon::serving(has, [], [ended]);
            let args = WorkspaceRmArgs {
                workspace: WorkspaceArg {
                    workspace: words.iter().map(ToString::to_string).collect(),
                    daemon: daemon.socket(),
                },
                force: true,
            };

            let nobody: HowIAmAsked<'_, MemorySeat> = HowIAmAsked::NobodyIsThere;
            let removed = soon(remove_from(args, None, nobody)).await;

            assert!(removed.is_ok(), "{words:?}: {removed:?}");
            assert_eq!(daemon.asked(), ["remove `kp/login`"], "{words:?}");
        }
    }

    #[tokio::test]
    async fn a_branch_with_a_slash_names_its_workspace_and_is_a_guess() {
        let daemon = daemon_with_an_alias();

        let [shown, renamed] = shown_and_renamed(&daemon, "feat/login").await;

        assert_eq!(shown, Ok(()));
        // The title is replaced, so I am asked first, and here nobody can be.
        let asks = "`feat/login` means `kp/login`: name it so, as there is no terminal to ask in.";
        assert_eq!(renamed, Err(asks.to_owned()));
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
