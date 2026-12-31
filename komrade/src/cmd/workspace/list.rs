//! `komrade workspace list`, and how a workspace is written out.

use clap::Args;
use komrade_fleet_client::{Directory, ProjectName};
use komrade_machine::prelude::*;
use komrade_sessions_client::{Place, Session, TerminalState};
use komrade_workspaces_client::{
    Contents, ProjectStatus, ProjectTree, Tree, UnfinishedWork, Workspace, Worktree, WorktreeKind,
};

use crate::cmd::factory::factory_name;
use crate::cmd::project::none_yet;
use crate::cmd::workspace::named::project_called;
use crate::error::CmdError;
use crate::fmt::session::agent_word;
use crate::local_daemon::SocketArgs;
use crate::local_daemon::asking::as_proven;

/// Arguments for `komrade workspace list`.
#[derive(Args)]
pub struct WorkspaceListArgs {
    /// Only those of the projects of this factory, by its name or an alias
    #[arg(long)]
    pub factory: Option<String>,

    /// Only those of this project, by its name or an alias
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
    let daemon = as_proven(args.daemon).await?;
    let mut tree = daemon.tree().await?;
    if let Some(factory) = &args.factory {
        tree = of_factory(tree, &daemon.fleet_directory().await?, factory)?;
    }
    if let Some(project) = &args.project {
        tree = of_project(tree, &daemon.fleet_directory().await?, project);
        if tree.projects.is_empty() {
            let within = args.factory.as_ref();
            let within = within.map_or(String::new(), |it| format!(" in the factory `{it}`"));
            bail!(CmdError::failed(format!(
                "There is no project `{project}`{within}"
            )));
        }
    }
    let sessions = daemon.session_list().await?.sessions;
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
        let nothing_listed = match &args.factory {
            _ if args.needs_me => "No workspace needs you.".to_owned(),
            Some(factory) => format!("No workspaces of the factory `{factory}` are here."),
            None => no_workspaces(&daemon.fleet_directory().await?).to_owned(),
        };
        println!("{nothing_listed}");
    }
    for line in lines {
        println!("{line}");
    }
    Ok(())
}

/// What is said when there is no workspace, and no project in `fleet` to list.
fn no_workspaces(fleet: &Directory) -> &'static str {
    match fleet.projects.as_slice() {
        [] => none_yet(fleet),
        _ => "No workspaces.",
    }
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

/// What `tree` has of the project that `fleet` knows as `project`, by its name or an alias, which may be nothing.
fn of_project(mut tree: Tree, fleet: &Directory, project: &str) -> Tree {
    let called = ProjectName::new(project).ok();
    let name = called.and_then(|called| project_called(&tree, fleet, &called));
    tree.projects.retain(|it| Some(&it.name) == name.as_ref());
    tree.outside.clear();
    tree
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

#[cfg(test)]
pub mod tests {
    use komrade_fleet_client::{Factory, Mesh, Project};
    use komrade_sessions_client::{Agent, AgentCli, AgentState, BlockedOn};
    use komrade_workspaces_client::{
        Discovered, Folder, OutsideWorktree, Placement, Unfinished, UnreadableWorkspace,
        WorkspaceAddress,
    };

    use super::*;
    use crate::local_daemon::fake::{Answers, FakeDaemon, empty_fleet};

    #[test]
    fn a_fleet_with_nothing_in_it_says_to_declare_a_factory_first() {
        assert!(no_workspaces(&empty_fleet()).contains("`komrade factory add <name>`"));
    }

    #[tokio::test]
    async fn workspaces_are_listed_also_when_the_fleet_does_not_answer() {
        let daemon = FakeDaemon::with(Answers {
            fleet: None,
            tree: tree_of(vec![workspace("kp/main")]),
            ..Answers::default()
        });
        let list = |needs_me| {
            workspace_list(WorkspaceListArgs {
                factory: None,
                project: None,
                archived: false,
                needs_me,
                daemon: daemon.socket(),
            })
        };

        list(false).await.expect("there is one to list");
        list(true).await.expect("nothing is asked of the fleet");
    }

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
            role: komrade_sessions_client::SessionRole::Other,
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
            role: komrade_sessions_client::SessionRole::Other,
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
}
