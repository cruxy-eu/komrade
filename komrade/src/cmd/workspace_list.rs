//! `komrade workspace list`, and which workspace a command means.

use std::path::Path;

use clap::Args;
use komrade_machine::prelude::*;
use komrade_sessions_client::{Place, Session, TerminalState};
use komrade_workspaces_client::{
    Contents, FactoryStatus, FactoryTree, Tree, UnfinishedWork, Workspace, WorkspaceAddress,
    Worktree, WorktreeKind,
};

use crate::cmd::CmdError;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};

/// Arguments for `komrade workspace list`.
#[derive(Args)]
pub struct WorkspaceListArgs {
    /// Only those of this factory
    #[arg(long)]
    pub factory: Option<String>,

    /// The archived ones too
    #[arg(long)]
    pub archived: bool,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Print the workspaces of each factory, with their sessions, and the worktrees that nobody adopted.
pub async fn workspace_list(args: WorkspaceListArgs) -> Result<(), CmdError> {
    let daemon = ControlPlane::at(args.daemon)?;
    let mut tree = daemon.tree().await?;
    if let Some(factory) = &args.factory {
        tree.factories.retain(|it| it.name.as_str() == factory);
        tree.outside.clear();
        if tree.factories.is_empty() {
            bail!(CmdError::failed(format!("There is no factory `{factory}`")));
        }
    }
    let sessions = daemon.session_list().await?.sessions;
    let archived = if args.archived {
        Archived::Shown
    } else {
        Archived::LeftOut
    };
    let lines = lines(&tree, &sessions, archived);
    if lines.is_empty() {
        println!(
            "No workspaces. Declare a factory with `komrade factory add <name> --dir <path>`."
        );
    }
    for line in lines {
        println!("{line}");
    }
    Ok(())
}

/// Whether the archived workspaces are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Archived {
    Shown,
    LeftOut,
}

fn lines(tree: &Tree, sessions: &[Session], archived: Archived) -> Vec<String> {
    let mut lines = Vec::new();
    for factory in &tree.factories {
        lines.push(heading(factory));
        push_contents(&factory.contents, sessions, archived, &mut lines);
    }
    if !tree.outside.is_empty() {
        lines.push("in no factory".to_owned());
        let outside = tree.outside.iter().map(|it| worktree_line(&it.worktree));
        lines.extend(outside.map(|line| format!("  {line}")));
    }
    lines
}

fn heading(factory: &FactoryTree) -> String {
    match &factory.status {
        FactoryStatus::Ready => factory.name.to_string(),
        FactoryStatus::Reading => format!("{}  (still being read)", factory.name),
        FactoryStatus::Unavailable { reason } => {
            format!("{}  (not everything is known: {reason})", factory.name)
        }
    }
}

fn push_contents(
    contents: &Contents,
    sessions: &[Session],
    archived: Archived,
    lines: &mut Vec<String>,
) {
    for workspace in &contents.workspaces {
        if workspace.archived_at.is_some() && archived == Archived::LeftOut {
            continue;
        }
        lines.push(format!("  {}", line(workspace)));
        if let Some(says) = unfinished(workspace) {
            lines.push(format!("    {says}"));
        }
        let own = sessions.iter().filter(|session| {
            matches!(&session.place, Place::Workspace { workspace: of } if *of == workspace.address)
        });
        for session in own {
            lines.push(format!("    {}  {}", session.name, state(session.state)));
        }
    }
    for unreadable in &contents.unreadable {
        lines.push(format!(
            "  {}  its record cannot be read: {}",
            unreadable.address, unreadable.reason
        ));
    }
    for discovered in &contents.discovered {
        let worktree = worktree_line(&discovered.worktree);
        lines.push(format!("  {worktree}  (not adopted)"));
    }
    for folder in &contents.folders {
        push_contents(&folder.contents, sessions, archived, lines);
    }
}

fn state(state: TerminalState) -> &'static str {
    match state {
        TerminalState::Live => "live",
        TerminalState::Down => "down",
        TerminalState::Gone => "stale",
        TerminalState::Unreachable => "unreachable",
        TerminalState::Unknown => "unknown",
    }
}

fn worktree_line(worktree: &Worktree) -> String {
    let path = worktree.path.display();
    match &worktree.branch {
        Some(branch) => format!("{path}  {branch}"),
        None => path.to_string(),
    }
}

/// One line of a workspace: its address, its directory, and what it has checked out.
pub fn line(workspace: &Workspace) -> String {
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
    if workspace.archived_at.is_some() {
        line.push_str("  (archived)");
    }
    line
}

/// What still has to be done to the worktrees of `workspace`, or why it could not be, on one line.
pub fn unfinished(workspace: &Workspace) -> Option<String> {
    let unfinished = workspace.unfinished.as_ref()?;
    let done = match unfinished.work {
        UnfinishedWork::Making => "made",
        UnfinishedWork::Archiving => "archived",
        UnfinishedWork::Removing => "removed",
    };
    Some(match &unfinished.reason {
        None => format!("is being {done}"),
        Some(reason) => {
            let reason: Vec<_> = reason.split_whitespace().collect();
            format!("was not {done}: {}", reason.join(" "))
        }
    })
}

/// Every workspace of `tree`.
pub fn workspaces_of(tree: &Tree) -> impl Iterator<Item = &Workspace> {
    let mut contents: Vec<&Contents> = tree.factories.iter().map(|it| &it.contents).collect();
    let mut at = 0;
    while let Some(here) = contents.get(at).copied() {
        contents.extend(here.folders.iter().map(|folder| &folder.contents));
        at += 1;
    }
    contents.into_iter().flat_map(|it| &it.workspaces)
}

/// A workspace that a command names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Named {
    /// By its address, or `.` for the one around the directory I am in.
    Exactly(WorkspaceAddress),
    /// By words of its name, its title, its branches or its prompt, which only it has.
    Loosely(WorkspaceAddress),
}

/// The workspace that `words` name, for a command that runs in `here`.
pub fn named(tree: &Tree, words: &str, here: &Path) -> Result<Named, CmdError> {
    if words == "." {
        let around = workspaces_of(tree)
            .filter(|it| it.archived_at.is_none())
            .filter_map(|it| Some((it.directory.as_deref()?, it)))
            .filter(|(directory, _)| here.starts_with(directory))
            .max_by_key(|(directory, _)| directory.components().count());
        let (_, workspace) = around.ok_or_raise(|| {
            let here = here.display();
            CmdError::failed(format!(
                "`{here}` is in no workspace{}",
                still_reading(tree)
            ))
        })?;
        return Ok(Named::Exactly(workspace.address.clone()));
    }
    if let Ok(address) = words.parse() {
        return Ok(Named::Exactly(address));
    }
    let wanted: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    let found: Vec<&Workspace> = workspaces_of(tree)
        .filter(|it| it.archived_at.is_none())
        .filter(|it| {
            let branches = it.worktrees.iter().filter_map(|it| it.branch.as_ref());
            let branches: Vec<_> = branches.map(ToString::to_string).collect();
            let prompt = it.prompt.as_deref().unwrap_or_default();
            let text = format!(
                "{} {} {prompt} {}",
                it.address,
                it.title,
                branches.join(" ")
            );
            let text = text.to_lowercase();
            !wanted.is_empty() && wanted.iter().all(|word| text.contains(word))
        })
        .collect();
    match found[..] {
        [] => bail!(CmdError::failed(format!(
            "No workspace matches `{words}`{}",
            still_reading(tree)
        ))),
        [workspace] => Ok(Named::Loosely(workspace.address.clone())),
        _ => {
            let addresses = found.iter().map(|it| format!("\n  {}", it.address));
            bail!(CmdError::failed(format!(
                "Several workspaces match `{words}`. Name one of:{}",
                addresses.collect::<String>()
            )))
        }
    }
}

/// What a refusal adds while the daemon does not know every workspace yet.
fn still_reading(tree: &Tree) -> &'static str {
    let mut factories = tree.factories.iter();
    if factories.any(|factory| factory.status == FactoryStatus::Reading) {
        ". The daemon is still reading the factories: try again in a moment."
    } else {
        ""
    }
}

#[cfg(test)]
pub mod tests {
    use komrade_workspaces_client::{Discovered, Folder, Placement};

    use super::*;

    /// The workspace at `address`, with a worktree on a branch of its own.
    pub fn workspace(address: &str) -> Workspace {
        let address: WorkspaceAddress = address.parse().unwrap();
        let directory = format!("/git/{address}");
        Workspace {
            title: address.name.to_string(),
            prompt: None,
            placement: Placement::Anywhere,
            machine: "laptop".parse().unwrap(),
            directory: Some(directory.clone().into()),
            parent: None,
            first_session: None,
            repositories: vec![],
            worktrees: vec![Worktree {
                path: directory.into(),
                kind: WorktreeKind::Linked,
                repository: None,
                branch: Some(format!("feat/{}", address.name).parse().unwrap()),
            }],
            archived_at: None,
            unfinished: None,
            address,
        }
    }

    /// The factory `kp` with `workspaces`.
    pub fn tree_of(workspaces: Vec<Workspace>) -> Tree {
        Tree {
            factories: vec![FactoryTree {
                name: "kp".parse().unwrap(),
                status: FactoryStatus::Ready,
                contents: Contents {
                    workspaces,
                    ..Contents::default()
                },
            }],
            ..Tree::default()
        }
    }

    #[test]
    fn a_workspace_is_listed_with_its_sessions_and_a_worktree_that_nobody_adopted_after_it() {
        let mut tree = tree_of(vec![workspace("kp/main")]);
        let mut old = workspace("kp/old");
        old.archived_at = Some("2026-12-23T09:15:00Z".parse().unwrap());
        let contents = &mut tree.factories[0].contents;
        contents.workspaces.push(old);
        contents.folders.push(Folder {
            name: "0.19".parse().unwrap(),
            contents: Contents {
                discovered: vec![Discovered {
                    worktree: workspace("kp/0.19/api").worktrees.remove(0),
                    proposed: None,
                }],
                ..Contents::default()
            },
        });
        let session = Session {
            id: "a1b2c3d4".into(),
            place: Place::Workspace {
                workspace: "kp/main".parse().unwrap(),
            },
            name: "claude".into(),
            terminal: "kp/main/claude".into(),
            state: TerminalState::Live,
            directory: "/git/kp/main".into(),
            branch: None,
            prompt: None,
            started_at: "2026-12-23T09:15:00Z".parse().unwrap(),
        };

        assert_eq!(
            lines(&tree, &[session], Archived::LeftOut),
            [
                "kp",
                "  kp/main  /git/kp/main  feat/main",
                "    claude  live",
                "  /git/kp/0.19/api  feat/api  (not adopted)",
            ]
        );
        assert!(
            lines(&tree, &[], Archived::Shown)
                .contains(&"  kp/old  /git/kp/old  feat/old  (archived)".to_owned())
        );
    }

    #[test]
    fn a_line_says_when_the_worktree_is_the_clone() {
        let mut clone = workspace("kp/0.19/authz");
        clone.worktrees[0].kind = WorktreeKind::Clone;

        assert_eq!(
            line(&clone),
            "kp/0.19/authz  /git/kp/0.19/authz  feat/authz  (the clone itself)"
        );
    }

    #[test]
    fn a_workspace_is_named_by_its_address_by_where_i_am_or_by_words_that_only_it_has() {
        let mut inner = workspace("kp/authz");
        inner.directory = Some("/git/kp/main/authz".into());
        inner.prompt = Some("Add the roles".into());
        let tree = tree_of(vec![workspace("kp/main"), inner]);
        let named = |words: &str, here: &str| {
            named(&tree, words, Path::new(here)).map_err(|error| error.to_string())
        };
        let authz: WorkspaceAddress = "kp/authz".parse().unwrap();

        assert_eq!(
            named(".", "/git/kp/main/authz/src"),
            Ok(Named::Exactly(authz.clone()))
        );
        assert!(named(".", "/git/other").is_err());
        assert_eq!(
            named("alias/gone", "/"),
            Ok(Named::Exactly("alias/gone".parse().unwrap()))
        );
        assert_eq!(named("ROLES add", "/"), Ok(Named::Loosely(authz)));
        assert_eq!(
            named("feat", "/"),
            Err("Several workspaces match `feat`. Name one of:\n  kp/main\n  kp/authz".to_owned())
        );
        assert!(named("nothing", "/").is_err());
    }
}
