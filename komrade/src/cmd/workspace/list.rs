//! `komrade workspace list`, and which workspace a command means.

use std::path::Path;

use clap::Args;
use komrade_fleet_client::Directory;
use komrade_machine::prelude::*;
use komrade_sessions_client::{Place, Session, TerminalState};
use komrade_workspaces_client::{
    AddRepositoryError, Contents, ProjectStatus, ProjectTree, Repository, Tree, UnfinishedWork,
    Workspace, WorkspaceAddress, Worktree, WorktreeKind,
};

use crate::cmd::CmdError;
use crate::cmd::factory::factory_name;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::fmt::session::agent_word;

/// Arguments for `komrade workspace list`.
#[derive(Args)]
pub struct WorkspaceListArgs {
    /// Only those of the projects of this factory, by its name or an alias
    #[arg(long)]
    pub factory: Option<String>,

    /// Only those of this project
    #[arg(long)]
    pub project: Option<String>,

    /// The archived ones too
    #[arg(long)]
    pub archived: bool,

    /// Only those with a session whose agent waits for me, is blocked, or failed and I did not look since
    #[arg(long)]
    pub needs_me: bool,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Print the workspaces of each project, with their sessions, and the worktrees that nobody adopted.
pub async fn workspace_list(args: WorkspaceListArgs) -> Result<(), CmdError> {
    let daemon = ControlPlane::at(args.daemon)?;
    let mut tree = daemon.tree().await?;
    if let Some(factory) = &args.factory {
        tree = of_factory(tree, &daemon.fleet_directory().await?, factory)?;
    }
    if let Some(project) = &args.project {
        tree.projects.retain(|it| it.name.as_str() == project);
        tree.outside.clear();
        if tree.projects.is_empty() {
            let within = args.factory.as_ref();
            let within = within.map_or(String::new(), |it| format!(" in the factory `{it}`"));
            bail!(CmdError::failed(format!(
                "There is no project `{project}`{within}"
            )));
        }
    }
    let sessions = daemon.session_list().await?.sessions;
    let nothing_listed = match &args.factory {
        _ if args.needs_me => "No workspace needs you.".to_owned(),
        Some(factory) => format!("No workspaces of the factory `{factory}` are here."),
        None => "No workspaces. Declare a project with `komrade project add <name> --dir <path>`."
            .to_owned(),
    };
    let archived = match (args.archived, args.needs_me) {
        (true, _) => Archived::Shown,
        (false, true) => Archived::Unfinished,
        (false, false) => Archived::LeftOut,
    };
    if args.needs_me {
        tree = needing_me(tree, &sessions, archived);
    }
    let lines = lines(&tree, &sessions, archived);
    if lines.is_empty() {
        println!("{nothing_listed}");
    }
    for line in lines {
        println!("{line}");
    }
    Ok(())
}

/// What `tree` has of the projects that belong to `factory` in `fleet`, named by its name or an alias. A worktree in no
/// project is in no factory.
fn of_factory(mut tree: Tree, fleet: &Directory, factory: &str) -> Result<Tree, CmdError> {
    let name = factory_name(factory)?;
    let factory = fleet
        .factory(&name)
        .ok_or_raise(|| CmdError::failed(format!("no factory is called `{name}`")))?;
    tree.projects.retain(|it| {
        fleet
            .projects_of(&factory.name)
            .any(|of| of.name == it.name)
    });
    tree.outside.clear();
    Ok(tree)
}

/// The workspaces of `tree` with one of `sessions` that needs me, in the projects that have any, and what may hide
/// another one: each project of which not everything is known, and each record that cannot be read.
fn needing_me(mut tree: Tree, sessions: &[Session], archived: Archived) -> Tree {
    tree.projects.retain_mut(|project| {
        let has_any = keep_needing_me(&mut project.contents, sessions, archived);
        has_any || project.status != ProjectStatus::Ready
    });
    tree.outside.clear();
    tree
}

/// Keeps what [`needing_me`] does in `contents`, and says whether that is anything.
fn keep_needing_me(contents: &mut Contents, sessions: &[Session], archived: Archived) -> bool {
    contents.workspaces.retain(|workspace| {
        let mut agents = sessions_of(workspace, sessions).filter_map(|session| session.agent);
        archived.lists(workspace) && agents.any(|agent| agent.status.needs_me())
    });
    contents.discovered.clear();
    contents
        .folders
        .retain_mut(|folder| keep_needing_me(&mut folder.contents, sessions, archived));
    !(contents.workspaces.is_empty()
        && contents.unreadable.is_empty()
        && contents.folders.is_empty())
}

/// Those of `sessions` that run in `workspace`.
fn sessions_of<'a>(
    workspace: &'a Workspace,
    sessions: &'a [Session],
) -> impl Iterator<Item = &'a Session> {
    sessions.iter().filter(|session| {
        matches!(&session.place, Place::Workspace { workspace: of } if *of == workspace.address)
    })
}

/// Which of the archived workspaces are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Archived {
    Shown,
    /// Those whose archive did not finish: their sessions may still run.
    Unfinished,
    LeftOut,
}

impl Archived {
    fn lists(self, workspace: &Workspace) -> bool {
        workspace.archived_at.is_none()
            || match self {
                Self::Shown => true,
                Self::Unfinished => workspace.unfinished.is_some(),
                Self::LeftOut => false,
            }
    }
}

fn lines(tree: &Tree, sessions: &[Session], archived: Archived) -> Vec<String> {
    let mut lines = Vec::new();
    for project in &tree.projects {
        lines.push(heading(project));
        push_contents(&project.contents, sessions, archived, &mut lines);
    }
    if !tree.outside.is_empty() {
        lines.push("in no project".to_owned());
        let outside = tree.outside.iter().map(|it| worktree_line(&it.worktree));
        lines.extend(outside.map(|line| format!("  {line}")));
    }
    lines
}

fn heading(project: &ProjectTree) -> String {
    match &project.status {
        ProjectStatus::Ready => project.name.to_string(),
        ProjectStatus::Reading => format!("{}  (still being read)", project.name),
        ProjectStatus::Unavailable { reason } => {
            format!("{}  (not everything is known: {reason})", project.name)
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
        if !archived.lists(workspace) {
            continue;
        }
        let title = title(workspace).map_or(String::new(), |title| format!("  \"{title}\""));
        lines.push(format!("  {}{title}", line(workspace)));
        if let Some(says) = unfinished(workspace) {
            lines.push(format!("    {says}"));
        }
        for session in sessions_of(workspace, sessions) {
            let agent = session
                .agent
                .map(|agent| format!("  {}", agent_word(agent)));
            let agent = agent.unwrap_or_default();
            lines.push(format!(
                "    {}  {}{agent}",
                session.name,
                state(session.state)
            ));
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

/// How the terminal of a session stands, in a word.
pub fn state(state: TerminalState) -> &'static str {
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

/// The title of `workspace`, when that is not its name.
fn title(workspace: &Workspace) -> Option<&str> {
    let title = workspace.title.as_str();
    (title != workspace.address.name.as_str()).then_some(title)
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

/// What is in each project of `tree`, and in each of its folders.
fn contents_of(tree: &Tree) -> Vec<&Contents> {
    let mut contents: Vec<&Contents> = tree.projects.iter().map(|it| &it.contents).collect();
    let mut at = 0;
    while let Some(here) = contents.get(at).copied() {
        contents.extend(here.folders.iter().map(|folder| &folder.contents));
        at += 1;
    }
    contents
}

/// Every workspace of `tree`.
pub fn workspaces_of(tree: &Tree) -> impl Iterator<Item = &Workspace> {
    contents_of(tree).into_iter().flat_map(|it| &it.workspaces)
}

/// The directory of every workspace of `tree` that is not archived, and of every worktree that nobody adopted.
pub fn directories_of(tree: &Tree) -> impl Iterator<Item = &Path> {
    let workspaces = workspaces_of(tree)
        .filter(|it| it.archived_at.is_none())
        .filter_map(|it| it.directory.as_deref());
    let discovered = contents_of(tree)
        .into_iter()
        .flat_map(|it| &it.discovered)
        .map(|it| it.worktree.path.as_path());
    workspaces.chain(discovered)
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
        // One whose end is unfinished may still have its worktrees, and asking again there goes on with it.
        let around = workspaces_of(tree)
            .filter(|it| it.archived_at.is_none() || it.unfinished.is_some())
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

/// The repository that `wanted` names, to add to the workspace at `address`: by the code that a project of
/// `fleet` gives it, one that can join by its name, both in any case, or any other in full, for the daemon to say what
/// is wrong with it.
pub fn repository_named(
    tree: &Tree,
    fleet: &Directory,
    address: &WorkspaceAddress,
    wanted: &str,
) -> Result<Repository, CmdError> {
    let workspace = workspaces_of(tree).find(|it| it.address == *address);
    let own = workspace.map(|it| it.repositories.iter().map(|it| &it.repository));
    let can_join = workspace.map_or(&[][..], |it| &it.can_join);
    let is_wanted = |it: &&Repository| {
        let with_owner = format!("{}/{}", it.owner(), it.name());
        let ways = [it.name().to_owned(), with_owner, it.to_string()];
        ways.iter().any(|way| way.eq_ignore_ascii_case(wanted))
    };
    let known = can_join.iter().chain(own.into_iter().flatten());
    let codes = fleet.projects.iter().flat_map(|project| &project.codes);
    let coded = codes.filter(|(_, code)| code.as_str().eq_ignore_ascii_case(wanted));
    let coded = coded.map(|(repository, _)| repository);
    let mut found: Vec<&Repository> = known.filter(is_wanted).chain(coded).collect();
    found.sort();
    found.dedup();
    match found[..] {
        [] => {}
        [repository] => return Ok(repository.clone()),
        _ => bail!(CmdError::failed(format!(
            "Several repositories are called `{wanted}`, by their name or their code. Name one of:{}",
            on_lines(&found)
        ))),
    }
    if let Ok(repository) = Repository::from_remote_url(wanted) {
        return Ok(repository);
    }
    if let Ok(repository) = wanted.parse() {
        return Ok(repository);
    }
    let Some(workspace) = workspace else {
        bail!(CmdError::failed(format!(
            "No workspace `{address}` is known{}",
            still_reading(tree)
        )));
    };
    let is_worktree = |it: &Worktree| Some(&it.path) == workspace.directory.as_ref();
    if workspace.worktrees.iter().any(is_worktree) {
        let workspace = address.clone();
        let refused = AddRepositoryError::IsWorktree { workspace };
        bail!(CmdError::failed(refused.to_string()));
    }
    if can_join.is_empty() {
        bail!(CmdError::failed(format!(
            "No repository can be added to `{address}` now"
        )));
    }
    let can_join: Vec<&Repository> = can_join.iter().collect();
    bail!(CmdError::failed(format!(
        "`{wanted}` is no repository that `{address}` can take. It can take:{}",
        on_lines(&can_join)
    )))
}

fn on_lines(repositories: &[&Repository]) -> String {
    let lines = repositories.iter().map(|it| format!("\n  {it}"));
    lines.collect()
}

/// What a refusal adds while the daemon does not know every workspace yet.
fn still_reading(tree: &Tree) -> &'static str {
    let mut projects = tree.projects.iter();
    if projects.any(|project| project.status == ProjectStatus::Reading) {
        ". The daemon is still reading the projects: try again in a moment."
    } else {
        ""
    }
}

#[cfg(test)]
pub mod tests {
    use komrade_fleet_client::{Factory, Mesh, Project};
    use komrade_sessions_client::{Agent, AgentCli, AgentState, BlockedOn};
    use komrade_workspaces_client::{
        Discovered, Folder, OutsideWorktree, Placement, Unfinished, UnreadableWorkspace,
        WorkspaceRepository,
    };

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
            can_join: vec![],
            worktrees: vec![Worktree {
                path: directory.into(),
                kind: WorktreeKind::Linked,
                repository: None,
                branch: Some(format!("feat/{}", address.name).parse().unwrap()),
            }],
            placed_at: None,
            archived_at: None,
            unfinished: None,
            address,
        }
    }

    /// The project `kp` with `workspaces`.
    pub fn tree_of(workspaces: Vec<Workspace>) -> Tree {
        Tree {
            projects: vec![ProjectTree {
                name: "kp".parse().unwrap(),
                status: ProjectStatus::Ready,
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
        let contents = &mut tree.projects[0].contents;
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
            agent: Some(Agent {
                cli: AgentCli::Claude,
                status: AgentState::Blocked {
                    on: Some(BlockedOn::Question),
                },
                since: "2026-12-23T09:20:00Z".parse().unwrap(),
            }),
            conversation: None,
        };
        let shell = Session {
            id: "e5f6a7b8".into(),
            name: "shell".into(),
            terminal: "kp/main/shell".into(),
            agent: None,
            conversation: None,
            ..session.clone()
        };

        assert_eq!(
            lines(&tree, &[session, shell], Archived::LeftOut),
            [
                "kp",
                "  kp/main  /git/kp/main  feat/main",
                "    claude  live  waits for you",
                "    shell  live",
                "  /git/kp/0.19/api  feat/api  (not adopted)",
            ]
        );
        assert!(
            lines(&tree, &[], Archived::Shown)
                .contains(&"  kp/old  /git/kp/old  feat/old  (archived)".to_owned())
        );
    }

    /// The session `name` in `workspace`, whose agent is in `status`.
    fn at_work(workspace: &str, name: &str, status: AgentState) -> Session {
        Session {
            id: format!("{workspace}/{name}").as_str().into(),
            place: Place::Workspace {
                workspace: workspace.parse().unwrap(),
            },
            name: name.into(),
            terminal: format!("{workspace}/{name}"),
            state: TerminalState::Live,
            directory: format!("/git/{workspace}").into(),
            branch: None,
            prompt: None,
            started_at: "2026-12-23T09:15:00Z".parse().unwrap(),
            agent: Some(Agent {
                cli: AgentCli::Claude,
                status,
                since: "2026-12-23T09:20:00Z".parse().unwrap(),
            }),
            conversation: None,
        }
    }

    #[test]
    fn the_workspaces_that_need_me_have_an_agent_that_waits_is_blocked_or_failed() {
        let blocked = |on| AgentState::Blocked { on: Some(on) };
        let names = ["asked", "failed", "done", "works", "idle", "quiet"];
        let mut tree = tree_of(names.map(|name| workspace(&format!("kp/{name}"))).to_vec());
        let contents = &mut tree.projects[0].contents;
        let not_adopted = Discovered {
            worktree: workspace("kp/api").worktrees.remove(0),
            proposed: None,
        };
        contents.discovered.push(not_adopted);
        contents.folders.push(Folder {
            name: "0.19".parse().unwrap(),
            contents: Contents {
                workspaces: vec![workspace("kp/0.19/blocked")],
                ..Contents::default()
            },
        });
        let mut quiet = tree_of(vec![workspace("web/main")]).projects.remove(0);
        quiet.name = "web".parse().unwrap();
        tree.projects.push(quiet);
        let sessions = [
            at_work("kp/asked", "claude", blocked(BlockedOn::Question)),
            at_work("kp/asked", "claude-2", AgentState::Working),
            at_work("kp/failed", "claude", AgentState::Error),
            at_work("kp/done", "claude", AgentState::Done),
            at_work("kp/works", "claude", AgentState::Working),
            at_work("kp/idle", "claude", AgentState::Idle),
            at_work("kp/0.19/blocked", "claude", blocked(BlockedOn::Permission)),
        ];

        let need_me = needing_me(tree.clone(), &sessions, Archived::Unfinished);
        assert_eq!(
            lines(&need_me, &sessions, Archived::Unfinished),
            [
                "kp",
                "  kp/asked  /git/kp/asked  feat/asked",
                "    claude  live  waits for you",
                "    claude-2  live  works",
                "  kp/failed  /git/kp/failed  feat/failed",
                "    claude  live  failed",
                "  kp/0.19/blocked  /git/kp/0.19/blocked  feat/blocked",
                "    claude  live  blocked",
            ]
        );

        let none = needing_me(tree, &[], Archived::Shown);
        assert_eq!(lines(&none, &[], Archived::Shown), Vec::<String>::new());
    }

    #[test]
    fn an_archived_workspace_that_needs_me_is_listed_until_its_archive_is_finished() {
        let archived = |address: &str| Workspace {
            archived_at: Some("2026-12-23T09:15:00Z".parse().unwrap()),
            ..workspace(address)
        };
        let not_ended = Workspace {
            unfinished: Some(Unfinished {
                work: UnfinishedWork::Archiving,
                reason: Some("claude does not end".to_owned()),
            }),
            ..archived("kp/stuck")
        };
        let sessions = [
            at_work("kp/stuck", "claude", AgentState::Error),
            at_work("kp/old", "claude", AgentState::Error),
        ];
        let listed = |workspaces: Vec<Workspace>, archived| {
            let need_me = needing_me(tree_of(workspaces), &sessions, archived);
            lines(&need_me, &sessions, archived)
        };

        assert_eq!(
            listed(vec![archived("kp/old"), not_ended], Archived::Unfinished),
            [
                "kp",
                "  kp/stuck  /git/kp/stuck  feat/stuck  (archived)",
                "    was not archived: claude does not end",
                "    claude  live  failed",
            ]
        );
        assert_eq!(
            listed(vec![archived("kp/old")], Archived::Unfinished),
            Vec::<String>::new()
        );
        assert_eq!(
            listed(vec![archived("kp/old")], Archived::Shown),
            [
                "kp",
                "  kp/old  /git/kp/old  feat/old  (archived)",
                "    claude  live  failed",
            ]
        );
    }

    #[test]
    fn what_is_not_known_is_said_next_to_what_needs_me() {
        let project = |name: &str, status| ProjectTree {
            name: name.parse().unwrap(),
            status,
            ..tree_of(vec![workspace(&format!("{name}/main"))])
                .projects
                .remove(0)
        };
        let unavailable = ProjectStatus::Unavailable {
            reason: "the disk is full".to_owned(),
        };
        let mut unreadable = project("old", ProjectStatus::Ready);
        unreadable.contents.folders.push(Folder {
            name: "0.19".parse().unwrap(),
            contents: Contents {
                unreadable: vec![UnreadableWorkspace {
                    address: "old/0.19/api".parse().unwrap(),
                    directory: None,
                    reason: "no title".to_owned(),
                }],
                ..Contents::default()
            },
        });
        let tree = Tree {
            projects: vec![
                project("kp", ProjectStatus::Ready),
                project("web", ProjectStatus::Reading),
                project("api", unavailable),
                unreadable,
                project("quiet", ProjectStatus::Ready),
            ],
            ..Tree::default()
        };
        let sessions = [at_work("kp/main", "claude", AgentState::Error)];
        let not_known = [
            "web  (still being read)",
            "api  (not everything is known: the disk is full)",
            "old",
            "  old/0.19/api  its record cannot be read: no title",
        ];

        let listed = |sessions: &[Session]| {
            let need_me = needing_me(tree.clone(), sessions, Archived::Unfinished);
            lines(&need_me, sessions, Archived::Unfinished)
        };
        assert_eq!(listed(&[]), not_known);
        let needs_me = [
            "kp",
            "  kp/main  /git/kp/main  feat/main",
            "    claude  live  failed",
        ];
        assert_eq!(listed(&sessions), [&needs_me[..], &not_known].concat());
    }

    #[test]
    fn the_workspaces_of_a_factory_are_those_of_its_projects() {
        let mut tree = tree_of(vec![workspace("kp/main")]);
        let mut web = tree_of(vec![workspace("web/main")]).projects.remove(0);
        web.name = "web".parse().unwrap();
        tree.projects.push(web);
        tree.outside.push(OutsideWorktree {
            worktree: workspace("elsewhere/main").worktrees.remove(0),
            configured_project: None,
        });
        let factory = |name: &str, aliases: &[&str]| Factory {
            name: name.parse().unwrap(),
            aliases: aliases.iter().map(|it| it.parse().unwrap()).collect(),
            hub: "laptop".parse().unwrap(),
        };
        let project = |name: &str, factory: &str| Project {
            name: name.parse().unwrap(),
            factory: factory.parse().unwrap(),
            aliases: vec![],
            repositories: vec![],
            default_repositories: vec![],
            codes: Default::default(),
            directory: None,
        };
        let fleet = Directory {
            this_machine: "laptop".parse().unwrap(),
            me: "tom".parse().unwrap(),
            machines: vec![],
            factories: vec![
                factory("acme", &["ac"]),
                factory("home", &[]),
                factory("idle", &[]),
            ],
            projects: vec![project("kp", "acme"), project("web", "home")],
            mesh: Mesh::Local,
        };
        let listed = |factory: &str| {
            of_factory(tree.clone(), &fleet, factory)
                .map(|tree| lines(&tree, &[], Archived::LeftOut))
                .map_err(|error| error.to_string())
        };
        let of_acme = ["kp", "  kp/main  /git/kp/main  feat/main"].map(str::to_owned);

        assert_eq!(listed("acme"), Ok(of_acme.to_vec()));
        assert_eq!(listed("ac"), Ok(of_acme.to_vec()));
        assert_eq!(listed("idle"), Ok(vec![]));
        assert_eq!(listed("kp"), Err("no factory is called `kp`".to_owned()));
        assert_eq!(
            listed("No Name"),
            Err("`No Name` is no factory name".to_owned())
        );
    }

    #[test]
    fn a_title_is_listed_when_it_is_not_the_name() {
        let mut login = workspace("kp/login");
        login.title = "Log in again".to_owned();

        assert_eq!(
            lines(
                &tree_of(vec![login, workspace("kp/main")]),
                &[],
                Archived::LeftOut
            ),
            [
                "kp",
                "  kp/login  /git/kp/login  feat/login  \"Log in again\"",
                "  kp/main  /git/kp/main  feat/main",
            ]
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

    #[test]
    fn an_archived_workspace_is_found_from_inside_only_while_its_end_is_unfinished() {
        let archived = |unfinished| {
            let old = Workspace {
                archived_at: Some("2026-12-23T09:15:00Z".parse().unwrap()),
                unfinished,
                ..workspace("kp/old")
            };
            named(&tree_of(vec![old]), ".", Path::new("/git/kp/old/src")).ok()
        };
        let not_ended = Unfinished {
            work: UnfinishedWork::Archiving,
            reason: None,
        };

        assert_eq!(archived(None), None);
        assert_eq!(
            archived(Some(not_ended)),
            Some(Named::Exactly("kp/old".parse().unwrap()))
        );
    }

    #[test]
    fn a_repository_that_joins_is_named_by_its_name_its_code_or_in_full() {
        let mut authz = workspace("kp/authz");
        authz.worktrees[0].path = "/git/kp/authz/gadgets".into();
        authz.repositories = vec![WorkspaceRepository {
            repository: "github.com/acme/gadgets".parse().unwrap(),
            branches: vec![],
            base: None,
        }];
        authz.can_join = ["github.com/acme/widgets", "github.com/acme/tools"]
            .map(|it| it.parse().unwrap())
            .to_vec();
        let tree = tree_of(vec![authz, workspace("kp/main")]);
        let coded =
            [("widgets", "w"), ("gadgets", "tools"), ("elsewhere", "e")].map(|(name, code)| {
                let repository = format!("github.com/acme/{name}").parse().unwrap();
                (repository, code.parse().unwrap())
            });
        let fleet = Directory {
            this_machine: "laptop".parse().unwrap(),
            me: "tom".parse().unwrap(),
            machines: vec![],
            factories: vec![],
            projects: vec![Project {
                name: "kp".parse().unwrap(),
                factory: "acme".parse().unwrap(),
                aliases: vec![],
                repositories: vec![],
                default_repositories: vec![],
                codes: coded.into(),
                directory: None,
            }],
            mesh: Mesh::Local,
        };
        let named = |address: &str, wanted: &str| {
            repository_named(&tree, &fleet, &address.parse().unwrap(), wanted)
                .map(|it| it.to_string())
                .map_err(|error| error.to_string())
        };

        for wanted in [
            "widgets",
            "Widgets",
            "acme/widgets",
            "github.com/acme/widgets",
            "w",
            "W",
        ] {
            let widgets = Ok("github.com/acme/widgets".to_owned());
            assert_eq!(named("kp/authz", wanted), widgets, "{wanted}");
        }
        assert_eq!(
            named("kp/authz", "tools"),
            Err(
                "Several repositories are called `tools`, by their name or their code. Name one of:\n  \
                 github.com/acme/gadgets\n  github.com/acme/tools"
                    .to_owned()
            )
        );
        assert_eq!(
            named("kp/authz", "e"),
            Ok("github.com/acme/elsewhere".to_owned())
        );
        // The daemon says that it has that one, or that the other is not of its project.
        assert_eq!(
            named("kp/authz", "gadgets"),
            Ok("github.com/acme/gadgets".to_owned())
        );
        assert_eq!(
            named("kp/authz", "https://github.com/acme/other.git"),
            Ok("github.com/acme/other".to_owned())
        );
        assert_eq!(
            named("kp/authz", "gizmos"),
            Err(
                "`gizmos` is no repository that `kp/authz` can take. It can take:\n  \
                 github.com/acme/widgets\n  github.com/acme/tools"
                    .to_owned()
            )
        );
        assert_eq!(
            named("kp/gone", "widgets"),
            Err("No workspace `kp/gone` is known".to_owned())
        );
        let refused = named("kp/main", "widgets").unwrap_err();
        assert!(refused.contains("is a worktree itself"), "{refused}");
    }
}
