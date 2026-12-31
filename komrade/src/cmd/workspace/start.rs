//! `komrade workspace start`, and `komrade start`, which is short for it.
//!
//! The daemon reads my words and says what they would make, and just that is started, as every other client does.

use std::mem;
use std::path::Path;

use backon::Retryable;
use clap::Args;
use komrade_agents::{TextTold, first_message, with_text};
use komrade_control_client::SendError;
use komrade_fleet_client::{Directory, Project};
use komrade_kernel::ItemReference;
use komrade_machine::prelude::*;
use komrade_review_client::{ItemText, ReadItemText};
use komrade_sessions_client::{FirstMessage, StartSessionError};
use komrade_start_api::{
    Runs, StartWithSessionError, StartWorkspaceWithSession, StartedWithSession,
};
use komrade_workspaces_client::{
    AskForge, BranchIn, BranchName, FolderName, ForgeItem, ItemKind, MachineName, Placement,
    ProjectName, ProjectStatus, ProjectTree, Proposal, Proposals, ProposeWorkspace, Repository,
    Standing, StartOn, StartWorkspace, StartWorkspaceError, Tree, Workspace, WorkspaceAddress,
    WorkspaceName, while_it_reads,
};

use crate::cmd::agent::{AgentArgs, not_started};
use crate::cmd::project::{none_yet, project_around};
use crate::cmd::workspace::list::line;
use crate::cmd::workspace::named::{Named, directories_of, named, workspaces_of};
use crate::error::CmdError;
use crate::global::here;
use crate::local_daemon::asking::as_proven;
use crate::local_daemon::{ControlPlane, SocketArgs};
use crate::shell::quoted;

/// Arguments for `komrade workspace start`.
#[derive(Args)]
pub struct WorkspaceStartArgs {
    /// What it is for, in words. Or a branch, the number of a pull request or an issue, as `#88` or `widgets#88`, or
    /// a link to one. The project, or a folder of it, may come first, as `kp` or `kp/0.19`: otherwise it is the one of
    /// the directory I am in
    #[arg(required = true, num_args = 1..)]
    pub prompt: Vec<String>,

    /// What to call it [default: made from the prompt]
    #[arg(long)]
    pub name: Option<WorkspaceName>,

    /// A repository of the project that it touches, by its name, its code or in full. May be given several times
    /// [default: the default set of the project]
    #[arg(long = "repo")]
    pub repositories: Vec<String>,

    /// The branch that its own starts from [default: that of the parent, or the default branch]
    #[arg(long)]
    pub base: Option<BranchName>,

    /// The workspace that it is stacked on: its address, `.` for the one I am in, or words that only it has
    #[arg(long)]
    pub parent: Option<String>,

    /// The machine it runs on [default: anywhere]
    #[arg(long, value_name = "MACHINE")]
    pub on: Option<MachineName>,

    /// Its first session, which is a terminal without it. The agent is told the prompt first, or the issue or pull
    /// request it is for, with its text. One that is made from a name or a branch waits for what you say
    #[command(flatten)]
    pub agent: AgentArgs,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Start a workspace, with a terminal in it.
pub async fn workspace_start(args: WorkspaceStartArgs) -> Result<(), CmdError> {
    let here = here()?;
    let daemon = as_proven(args.daemon.clone()).await?;
    start_from(&daemon, &here, args).await
}

/// What the daemon would make of my words, with the fleet and the tree that they were read by.
struct Asked {
    fleet: Directory,
    tree: Tree,
    input: String,
    proposals: Vec<Proposal>,
}

enum Unasked {
    StillReading(StartWorkspaceError),
    Failed(Exn<CmdError>),
}

/// Asks the daemon what `args` would be as a workspace, for a command that runs in `here`.
async fn ask(
    daemon: &ControlPlane,
    here: &Path,
    args: &WorkspaceStartArgs,
) -> std::result::Result<Asked, Unasked> {
    // It is read each time: which folder I am in is not known before the workspaces are.
    let tree = daemon.tree().await.map_err(Unasked::Failed)?;
    // After the tree: the repositories of a project are also those of the clones that the same search finds.
    let fleet = daemon.fleet_directory().await.map_err(Unasked::Failed)?;
    let (within, input) = read(&args.prompt, &fleet, &tree, here).map_err(Unasked::Failed)?;
    let project = &within.project.name;
    let is_it = |it: &&ProjectTree| it.name == *project;
    match tree.projects.iter().find(is_it).map(|it| &it.status) {
        Some(ProjectStatus::Reading) => {
            return Err(Unasked::StillReading(StartWorkspaceError::NotLoaded {
                project: project.clone(),
            }));
        }
        // Its repositories may be missing here, so one that I named is not looked for.
        Some(ProjectStatus::Unavailable { reason }) => {
            let unavailable = StartWorkspaceError::Unavailable {
                project: project.clone(),
                reason: reason.clone(),
            };
            let failed = CmdError::failed(refusal(&unavailable));
            return Err(Unasked::Failed(failed.into()));
        }
        Some(ProjectStatus::Ready) | None => {}
    }
    let repositories = args
        .repositories
        .iter()
        .map(|wanted| repository_of(within.project, wanted))
        .collect::<Result<Vec<_>, _>>()
        .map_err(Unasked::Failed)?;
    let proposed = daemon
        .workspaces()
        .propose_workspace(ProposeWorkspace {
            project: project.clone(),
            folders: within.folders,
            input: input.clone(),
            name: args.name.clone(),
            branch: None,
            repositories,
            base: args.base.clone(),
            // Words are a name here, and nobody chooses one of the titles that have them.
            ask: match input.parse::<ItemReference>() {
                Ok(_) => AskForge::IfOn,
                Err(_) => AskForge::Known,
            },
        })
        .await
        .map_err(|error| Unasked::Failed(daemon.unread_answer(&error).into()))?;
    let refused = match proposed {
        // The rest is only like my words, and here nobody asks me whether I mean it.
        Ok(Proposals {
            refused: Some(refused),
            ..
        }) => *refused,
        Ok(Proposals { proposals, .. }) => {
            return Ok(Asked {
                fleet,
                tree,
                input,
                proposals,
            });
        }
        Err(refused) => refused,
    };
    Err(match refused {
        StartWorkspaceError::NotLoaded { .. } => Unasked::StillReading(refused),
        _ => Unasked::Failed(CmdError::failed(refusal(&refused)).into()),
    })
}

/// Starts what `args` ask for, for a command that runs in `here`.
async fn start_from(
    daemon: &ControlPlane,
    here: &Path,
    args: WorkspaceStartArgs,
) -> Result<(), CmdError> {
    let mut is_told = false;
    let asked = (|| ask(daemon, here, &args))
        .retry(while_it_reads())
        .when(|error| matches!(error, Unasked::StillReading(_)))
        .notify(|_, _| {
            if !mem::replace(&mut is_told, true) {
                eprintln!("The daemon still reads the workspaces of the project. Waiting for it.");
            }
        })
        .await;
    let Asked {
        fleet,
        tree,
        input,
        proposals,
    } = match asked {
        Ok(asked) => asked,
        Err(Unasked::StillReading(refused)) => bail!(CmdError::failed(refusal(&refused))),
        Err(Unasked::Failed(error)) => return Err(error),
    };
    let parent = match &args.parent {
        Some(words) => {
            let (Named::Exactly(parent) | Named::Loosely(parent)) =
                named(&tree, &fleet, words, here)?;
            let parent = workspaces_of(&tree).find(|it| it.address == parent);
            Some(
                parent
                    .ok_or_raise(|| CmdError::failed(format!("There is no workspace `{words}`")))?,
            )
        }
        None => None,
    };
    let chosen = Chosen::of(&proposals)?;
    if let (StartOn::Existing(branch), Some(_)) = (&chosen.on, &args.base) {
        bail!(CmdError::failed(format!(
            "The branch `{branch}` is there already, so it starts from nothing else: leave out `--base`."
        )));
    }
    // Before anything is made: a message that no agent takes makes no workspace either.
    let item = chosen.item.map(|item| komrade_agents::ForgeItem {
        repository: item.repository.to_string(),
        number: item.number.get(),
        title: item.title.clone(),
    });
    let agent = match first_message(&input, item) {
        Some(message) if args.agent.agent.is_some() => {
            let message = match chosen.item {
                Some(item) => with_text_of(daemon, message, item).await,
                None => message,
            };
            let message = FirstMessage::new(message);
            let message = message.map_err(|error| CmdError::failed(error.to_string()))?;
            args.agent.told(Some(message))?
        }
        _ => args.agent.told(None)?,
    };
    for line in chosen.lines(parent, args.base.as_ref()) {
        println!("{line}");
    }

    let start = StartWorkspaceWithSession {
        workspace: StartWorkspace {
            project: chosen.workspace.project.clone(),
            folders: chosen.workspace.folders.clone(),
            prompt: chosen.item.map_or(input, |item| item.title.clone()),
            name: Some(chosen.workspace.name.clone()),
            branch: Some(chosen.on),
            repositories: chosen.repositories.to_vec(),
            base: args.base,
            parent: parent.map(|parent| parent.address.clone()),
            placement: args.on.map_or(Placement::Anywhere, Placement::Machine),
        },
        runs: agent.map_or(Runs::Shell, |agent| Runs::Agent { agent }),
    };
    let started = daemon.start_workspace_with_session(start).await;
    match started.map_err(|error| no_answer(daemon, &error))? {
        Ok(StartedWithSession { workspace, session }) => {
            println!("Started {}", line(&workspace));
            println!("tmux session: {}", session.terminal);
            Ok(())
        }
        Err(StartWithSessionError::NotMade { error }) => {
            bail!(CmdError::failed(refusal(&error)))
        }
        Err(ref error @ StartWithSessionError::NoDirectory { ref workspace }) => {
            println!("Started {}", line(workspace));
            bail!(CmdError::failed(error.to_string()))
        }
        Err(StartWithSessionError::SessionNotStarted { workspace, error }) => {
            println!("Started {}", line(&workspace));
            bail!(CmdError::failed(without_session(
                &workspace.address,
                &error
            )))
        }
    }
}

/// That the workspace at `address` is there, and why its session did not start as asked.
fn without_session(address: &WorkspaceAddress, error: &StartSessionError) -> String {
    match error {
        StartSessionError::AgentNotStarted { .. } | StartSessionError::CommandNotKnown { .. } => {
            let why = not_started(error);
            format!("The workspace `{address}` is there, with a terminal: {why}")
        }
        StartSessionError::CommandNotStarted { .. } => {
            format!("The workspace `{address}` is there, with a terminal: {error}")
        }
        StartSessionError::NotKnown { reason } => format!(
            "The workspace `{address}` is there, and whether its terminal started is not known: {reason}. Look with \
             `komrade session list {address}` before you start another."
        ),
        StartSessionError::DirectoryUnusable { .. }
        | StartSessionError::WorktreeNotMade { .. }
        | StartSessionError::NotStarted { .. } => {
            format!("The workspace `{address}` is there, without a terminal: {error}")
        }
    }
}

/// Why the daemon did not say how it went, which is never that nothing was made.
fn no_answer(daemon: &ControlPlane, error: &SendError) -> CmdError {
    match error {
        // Also when its workspaces broke off halfway.
        SendError::Unavailable { .. } => CmdError::failed(
            "The daemon does not say whether the workspace was made: its workspaces or its sessions do not run, or \
             they broke off. Its log says why. Look with `komrade workspace list` before you ask again.",
        ),
        SendError::Unreadable => CmdError::failed(
            "The daemon answered what this command cannot read, so it is not known whether the workspace was made. \
             Look with `komrade workspace list` before you ask again.",
        ),
        error => daemon.unsent(error),
    }
}

/// `message`, which names `item`, with the text of that. When it cannot be read, I am told why, and the agent is told
/// `message` alone.
async fn with_text_of(daemon: &ControlPlane, message: String, item: &ForgeItem) -> String {
    let named = format!("{}#{}", item.repository, item.number);
    let text = match text_of(daemon, item).await {
        Ok(text) => text,
        Err(reason) => {
            eprintln!(
                "The text of {named} could not be read, so the agent is told its number and its title alone: {reason}"
            );
            return message;
        }
    };
    let text = komrade_agents::ItemText {
        kind: match item.kind {
            ItemKind::Issue { .. } => komrade_agents::ItemKind::Issue,
            ItemKind::PullRequest { .. } => komrade_agents::ItemKind::PullRequest,
        },
        host: item.repository.host(),
        text: text.as_str(),
    };
    let (message, told) = with_text(message, text, FirstMessage::LONGEST);
    if told == TextTold::Beginning {
        eprintln!(
            "The agent is told the beginning of the text of {named} at most: it is too long, or a comment in it is \
             never closed."
        );
    }
    message
}

/// The text of `item` as its forge has it now, or why it cannot be read.
async fn text_of(daemon: &ControlPlane, item: &ForgeItem) -> std::result::Result<ItemText, String> {
    let read = ReadItemText {
        repository: item.repository.clone(),
        number: item.number,
    };
    match daemon.review().read_item_text(read).await {
        Ok(read) => read.map_err(|error| error.to_string()),
        Err(error) => Err(daemon.unread_answer(&error).to_string()),
    }
}

/// Where a new workspace goes.
#[derive(Debug, PartialEq, Eq)]
struct Within<'a> {
    project: &'a Project,
    /// The folder of the project, from the top.
    folders: Vec<FolderName>,
}

/// Where the workspace goes that `words` ask for in `here`, and what it is for. The first word is the place when it
/// names a project, unless it is quoted together with what follows it.
fn read<'a>(
    words: &[String],
    fleet: &'a Directory,
    tree: &Tree,
    here: &Path,
) -> Result<(Within<'a>, String), CmdError> {
    if let [first, rest @ ..] = words
        && !first.contains(char::is_whitespace)
    {
        let path = first.trim_end_matches('/');
        let (name, folders) = match path.split_once('/') {
            Some((name, folders)) => (name, folders.split('/').collect()),
            None => (path, Vec::new()),
        };
        if let Ok(name) = ProjectName::new(name) {
            let project = fleet.projects.iter().find(|it| it.is_called(&name));
            if let Some(project) = project {
                if rest.is_empty() {
                    bail!(CmdError::failed(format!(
                        "`{first}` is where the workspace goes. Say after it what the workspace is for."
                    )));
                }
                let folders = folders.into_iter().map(folder).collect::<Result<_, _>>()?;
                return Ok((Within { project, folders }, rest.join(" ")));
            }
            // A branch stands alone, so a path with words after it is most likely a project that I mistyped.
            if !rest.is_empty() && !folders.is_empty() {
                bail!(CmdError::failed(format!(
                    "There is no project `{name}`. When `{first}` is part of the prompt, put the prompt in quotes."
                )));
            }
        }
    }
    Ok((around(here, fleet, tree)?, words.join(" ")))
}

fn folder(name: &str) -> Result<FolderName, CmdError> {
    FolderName::new(name).or_raise(|| CmdError::failed(format!("`{name}` is no name of a folder")))
}

/// The project whose directory `here` is in, and the folder of it: the one that holds the checkout I am in, or `here`
/// itself.
fn around<'a>(here: &Path, fleet: &'a Directory, tree: &Tree) -> Result<Within<'a>, CmdError> {
    let (directory, project) =
        project_around(here, fleet).ok_or_raise(|| CmdError::failed(no_project_at(here, fleet)))?;
    let checkout = directories_of(tree)
        .filter(|it| it.starts_with(directory) && here.starts_with(it))
        .min_by_key(|it| it.components().count());
    let within = checkout.map_or(Some(here), Path::parent);
    let below = within.and_then(|it| it.strip_prefix(directory).ok());
    let folders = below
        .into_iter()
        .flat_map(Path::components)
        .map(|it| folder(&it.as_os_str().to_string_lossy()))
        .collect::<Result<_, _>>()?;
    Ok(Within { project, folders })
}

fn no_project_at(here: &Path, fleet: &Directory) -> String {
    let here = here.display();
    if fleet.projects.is_empty() {
        return format!("`{here}` is in no project. {}", none_yet(fleet));
    }
    let names: Vec<&str> = fleet.projects.iter().map(|it| it.name.as_str()).collect();
    format!(
        "`{here}` is in no project. Name one before the prompt: {}.",
        names.join(", ")
    )
}

/// The repository of `project` that `wanted` names: by its name or its code, in any case, or any other in full, for the
/// daemon to say what is wrong with it.
fn repository_of(project: &Project, wanted: &str) -> Result<Repository, CmdError> {
    let is_wanted = |it: &&Repository| {
        let with_owner = format!("{}/{}", it.owner(), it.name());
        let code = project.codes.get(*it).map(|code| code.as_str().to_owned());
        [it.name().to_owned(), with_owner, it.to_string()]
            .into_iter()
            .chain(code)
            .any(|way| way.eq_ignore_ascii_case(wanted))
    };
    let found: Vec<&Repository> = project.repositories.iter().filter(is_wanted).collect();
    let listed = |repositories: &[&Repository]| -> String {
        let lines = repositories.iter().map(|it| format!("\n  {it}"));
        lines.collect()
    };
    match found[..] {
        [repository] => return Ok(repository.clone()),
        [] => {}
        _ => bail!(CmdError::failed(format!(
            "Several repositories are called `{wanted}`, by their name or their code. Name one of:{}",
            listed(&found)
        ))),
    }
    if let Ok(repository) = Repository::from_remote_url(wanted) {
        return Ok(repository);
    }
    if let Ok(repository) = wanted.parse() {
        return Ok(repository);
    }
    let own: Vec<&Repository> = project.repositories.iter().collect();
    bail!(CmdError::failed(format!(
        "`{wanted}` is no repository of the project `{}`. It has:{}",
        project.name,
        listed(&own)
    )))
}

/// What is started of what the daemon proposed: its best reading of my words, when that makes a workspace.
#[derive(Debug)]
struct Chosen<'a> {
    workspace: &'a WorkspaceAddress,
    on: StartOn,
    repositories: &'a [Repository],
    to_clone: &'a [Repository],
    /// How the branch stands that is checked out, or that the new one starts from.
    branches: &'a [BranchIn],
    /// The pull request or the issue that I named.
    item: Option<&'a ForgeItem>,
}

impl<'a> Chosen<'a> {
    fn of(proposals: &'a [Proposal]) -> Result<Self, CmdError> {
        let items: Vec<&ForgeItem> = proposals.iter().filter_map(Proposal::item).collect();
        if let [first, _, ..] = items[..] {
            let lines = items.iter().map(|it| format!("\n  {}", said(it)));
            bail!(CmdError::failed(format!(
                "Several repositories have #{}. Name one of:{}",
                first.number,
                lines.collect::<String>()
            )));
        }
        let Some(best) = proposals.first() else {
            bail!(CmdError::failed("Say what the workspace is for."));
        };
        Self::made_by(best)
    }

    fn made_by(proposal: &'a Proposal) -> Result<Self, CmdError> {
        match proposal {
            Proposal::New {
                workspace,
                branch,
                repositories,
                to_clone,
                starts_from,
            } => Ok(Self {
                workspace,
                on: StartOn::New(branch.clone()),
                repositories,
                to_clone,
                branches: starts_from,
                item: None,
            }),
            Proposal::Checkout {
                workspace,
                branch,
                repositories,
                to_clone,
                stands,
            } => Ok(Self {
                workspace,
                on: StartOn::Existing(branch.clone()),
                repositories,
                to_clone,
                branches: stands,
                item: None,
            }),
            Proposal::OfItem { item, makes } => Ok(Self {
                item: Some(item),
                ..Self::made_by(makes)?
            }),
            Proposal::Open {
                workspace,
                branch: Some(branch),
            } => bail!(CmdError::failed(format!(
                "Nothing was started: the workspace `{workspace}` has the branch `{branch}`."
            ))),
            Proposal::Open {
                workspace,
                branch: None,
            } => bail!(CmdError::failed(format!(
                "Nothing was started: the workspace `{workspace}` is there already. For another one, choose a name \
                 with `--name`."
            ))),
            Proposal::CheckedOutAt { branch, path } => bail!(CmdError::failed(format!(
                "Nothing was started: the branch `{branch}` is checked out in a worktree that is no workspace. Adopt \
                 it with `komrade workspace adopt {}`.",
                quoted(path)
            ))),
            Proposal::Refused { item, error } => {
                bail!(CmdError::failed(format!(
                    "Nothing was started from {}: {error}",
                    said(item)
                )))
            }
            // The number becomes a name only when I say so, and here nobody asks me.
            Proposal::NoneFound { error } => bail!(CmdError::failed(format!(
                "Nothing was started: {error}. Without a pull request or an issue, say in words what the workspace \
                 is for."
            ))),
        }
    }

    /// What is about to be made: where, on which branch, under which `parent`, and what the branch starts from in each
    /// repository. The daemon proposed it without the parent, which a new branch is stacked on when there is no `base`.
    fn lines(&self, parent: Option<&Workspace>, base: Option<&BranchName>) -> Vec<String> {
        let stacked_on = parent.filter(|_| base.is_none());
        let mut lines = Vec::new();
        lines.extend(self.item.map(said));
        lines.push(match &self.on {
            StartOn::New(branch) => {
                format!("Making `{}` on the new branch `{branch}`", self.workspace)
            }
            StartOn::Existing(branch) => format!(
                "Making `{}` on the branch `{branch}`, which is there",
                self.workspace
            ),
        });
        // Words may have named it, so I see which one was meant.
        lines.extend(parent.map(|it| format!("  under the workspace `{}`", it.address)));
        lines.extend(self.repositories.iter().map(|repository| {
            let of = self.branches.iter().find(|it| it.repository == *repository);
            let parent = stacked_on.and_then(|parent| {
                let mut touched = parent.repositories.iter();
                let branch = touched
                    .find(|it| it.repository == *repository)?
                    .branches
                    .last()?;
                Some(format!("from `{branch}` of `{}`", parent.address))
            });
            let says = match &self.on {
                _ if self.to_clone.contains(repository) => {
                    Some("is cloned first, which may take minutes".to_owned())
                }
                StartOn::Existing(_) => of.and_then(checked_out),
                StartOn::New(_) => parent
                    .or_else(|| of.map(|base| format!("from {}", starting_at(base))))
                    .or_else(|| Some("from its default branch".to_owned())),
            };
            match says {
                Some(says) => format!("  {repository}  {says}"),
                None => format!("  {repository}"),
            }
        }));
        lines
    }
}

/// A pull request or an issue, as `widgets#88  retry failed uploads`.
fn said(item: &ForgeItem) -> String {
    format!("{}#{}  {}", item.repository.name(), item.number, item.title)
}

/// Which of the two branches of one name a new one starts from: that of `origin`, unless mine has commits of its own.
fn starting_at(base: &BranchIn) -> String {
    let branch = &base.branch;
    match base.standing {
        Standing::OnOriginAlone | Standing::Both { ahead: 0, .. } => {
            format!("`{branch}` of origin")
        }
        Standing::NotOnOrigin => format!("your `{branch}`, which is not on origin"),
        Standing::NotFetched => format!("`{branch}`, which is fetched first"),
        Standing::Both { ahead, behind } => {
            format!("your `{branch}`, {ahead} ahead of origin and {behind} behind")
        }
    }
}

/// What there is to know of a branch that is checked out as it is.
fn checked_out(branch: &BranchIn) -> Option<String> {
    match branch.standing {
        Standing::NotFetched => Some("is fetched first".to_owned()),
        Standing::Both { behind, .. } if behind > 0 => Some(format!("{behind} behind origin")),
        Standing::Both { .. } | Standing::NotOnOrigin | Standing::OnOriginAlone => None,
    }
}

/// Why no workspace was started, with what to do about it.
fn refusal(refused: &StartWorkspaceError) -> String {
    match refused {
        StartWorkspaceError::OfOtherProject { project, .. } => {
            format!("{refused}. Name that project first: `komrade start {project} <link>`.")
        }
        StartWorkspaceError::NotFinished { workspace, .. } => {
            format!("{refused}. `komrade workspace rm {workspace}` removes what is there.")
        }
        StartWorkspaceError::InCheckout { .. } => format!(
            "{refused}. The directory of a project is one around its clones, and `komrade project set <name> --dir <path>` \
             changes it."
        ),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use komrade_kernel::ItemNumber;
    use komrade_review_client::ReadItemTextError;
    use komrade_workspaces_client::{
        Discovered, Folder, IssueState, Proposals, WorkspaceRepository,
    };
    use serde_json::{Value, json};

    use super::*;
    use crate::cmd::agent::AgentCliArg;
    use crate::cmd::workspace::list::tests::{tree_of, workspace};
    use crate::local_daemon::fake::{Answers, FakeDaemon, Terminals, empty_fleet};
    use crate::local_daemon::tests::{at, soon};

    const GIZMOS: &str = "github.com/acme/gizmos";
    const WIDGETS: &str = "github.com/acme/widgets";

    /// The project `kp` in `/git/kp`, also called `platform`.
    fn fleet() -> Directory {
        Directory {
            projects: vec![Project {
                name: "kp".parse().unwrap(),
                factory: "acme".parse().unwrap(),
                aliases: vec!["platform".parse().unwrap()],
                repositories: vec![GIZMOS.parse().unwrap(), WIDGETS.parse().unwrap()],
                default_repositories: vec![],
                codes: BTreeMap::from([(WIDGETS.parse().unwrap(), "w".parse().unwrap())]),
                directory: Some("/git/kp".into()),
            }],
            ..empty_fleet()
        }
    }

    #[test]
    fn where_nothing_is_declared_a_start_says_to_declare_a_factory_first() {
        let said = no_project_at(Path::new("/work"), &empty_fleet());
        assert!(said.starts_with("`/work` is in no project. "), "{said}");
        assert!(said.contains("`komrade factory add <name>`"), "{said}");
    }

    fn new(address: &str) -> Proposal {
        Proposal::New {
            workspace: address.parse().unwrap(),
            branch: "partition-metrics".parse().unwrap(),
            repositories: vec![WIDGETS.parse().unwrap()],
            to_clone: vec![],
            starts_from: vec![],
        }
    }

    fn issue(repository: &str) -> ForgeItem {
        ForgeItem {
            repository: repository.parse().unwrap(),
            number: ItemNumber::new(88).unwrap(),
            title: "retry failed uploads".to_owned(),
            author: "ada".to_owned(),
            kind: ItemKind::Issue {
                state: IssueState::Open,
            },
            as_of: None,
        }
    }

    fn args(prompt: &[&str]) -> WorkspaceStartArgs {
        WorkspaceStartArgs {
            prompt: prompt.iter().map(ToString::to_string).collect(),
            name: None,
            repositories: vec![],
            base: None,
            parent: None,
            on: None,
            agent: AgentArgs::default(),
            daemon: SocketArgs::default(),
        }
    }

    /// What a daemon that proposes `proposals` was asked for `args`, and how that went.
    async fn started(
        proposals: Vec<Proposal>,
        args: WorkspaceStartArgs,
    ) -> (Vec<Value>, Result<(), CmdError>) {
        let proposed = Proposals {
            proposals,
            refused: None,
        };
        started_of(proposed, Terminals::Start, args).await
    }

    async fn started_of(
        proposed: Proposals,
        terminals: Terminals,
        args: WorkspaceStartArgs,
    ) -> (Vec<Value>, Result<(), CmdError>) {
        started_with(None, proposed, terminals, args).await
    }

    async fn started_with(
        text: Option<std::result::Result<ItemText, ReadItemTextError>>,
        proposed: Proposals,
        terminals: Terminals,
        args: WorkspaceStartArgs,
    ) -> (Vec<Value>, Result<(), CmdError>) {
        let daemon = FakeDaemon::with(Answers {
            text,
            fleet: Some(fleet()),
            proposed: Ok(proposed),
            started: Some(Ok(workspace("kp/0.19/partition-metrics"))),
            tree: tree_of(vec![workspace("kp/0.19/authz")]),
            terminals,
            ..Answers::default()
        });
        let done = soon(start_from(&daemon.plane, Path::new("/elsewhere"), args)).await;
        let asked = daemon.asked();
        let asked = asked.iter().map(|it| serde_json::from_str(it).unwrap());
        (asked.collect(), done)
    }

    #[tokio::test]
    async fn just_what_the_daemon_proposed_is_started_with_a_terminal_in_it() {
        let proposals = vec![new("kp/0.19/partition-metrics"), new("kp/0.19/other")];

        let (asked, done) =
            started(proposals, args(&["platform/0.19", "partition", "metrics"])).await;

        assert!(done.is_ok(), "{done:?}");
        let [proposed, start] = &asked[..] else {
            panic!("{asked:?}")
        };
        // Words are a name here, and what else they may be is not shown: no forge is asked which titles have them.
        assert_eq!(
            *proposed,
            json!({
                "project": "kp",
                "folders": ["0.19"],
                "input": "partition metrics",
                "ask": "known",
            })
        );
        assert_eq!(
            *start,
            json!({
                "workspace": {
                    "project": "kp",
                    "folders": ["0.19"],
                    "prompt": "partition metrics",
                    "name": "partition-metrics",
                    "branch": { "new": "partition-metrics" },
                    "repositories": [WIDGETS],
                    "placement": "anywhere",
                },
                "runs": { "kind": "shell" },
            })
        );
    }

    #[tokio::test]
    async fn while_the_workspaces_are_still_being_read_it_waits_and_then_starts_where_i_am() {
        let proposed = Proposals {
            proposals: vec![new("kp/0.19/partition-metrics")],
            refused: None,
        };
        let daemon = FakeDaemon::with(Answers {
            fleet: Some(fleet()),
            proposed: Ok(proposed),
            started: Some(Ok(workspace("kp/0.19/partition-metrics"))),
            tree: tree_of(vec![workspace("kp/0.19/authz")]),
            reads_for: 2,
            ..Answers::default()
        });
        let args = WorkspaceStartArgs {
            parent: Some("authz".to_owned()),
            ..args(&["partition", "metrics"])
        };
        // Which folder this is in is not known before the workspaces are.
        let here = Path::new("/git/kp/0.19/authz/src");

        let done = soon(start_from(&daemon.plane, here, args)).await;

        assert!(done.is_ok(), "{done:?}");
        let asked = daemon.asked();
        let asked = asked
            .iter()
            .map(|it| serde_json::from_str::<Value>(it).unwrap());
        let asked: Vec<Value> = asked.collect();
        let start = asked.last().unwrap();
        let proposed = &asked[asked.len() - 2];
        assert_eq!(proposed["folders"], json!(["0.19"]));
        assert_eq!(start["workspace"]["parent"], json!("kp/0.19/authz"));
        // Refused once more after the tree was there, then answered, then started once.
        assert_eq!(asked.len(), 3);
    }

    /// `komrade start kp --repo widgets`, asked of a daemon that still reads. It knows the `named` repositories of the
    /// project from the start, and `found` ones only once it has searched.
    async fn started_with_widgets(
        named: &[&str],
        found: &[&str],
    ) -> (Result<(), CmdError>, Vec<String>) {
        let with = |repositories: &[&str]| {
            let mut fleet = fleet();
            let repositories = repositories.iter().map(|it| it.parse().unwrap());
            fleet.projects[0].repositories = repositories.collect();
            fleet
        };
        let daemon = FakeDaemon::with(Answers {
            fleet_at_first: Some(with(named)),
            fleet: Some(with(&[named, found].concat())),
            proposed: Ok(Proposals {
                proposals: vec![new("kp/partition-metrics")],
                refused: None,
            }),
            started: Some(Ok(workspace("kp/partition-metrics"))),
            tree: tree_of(vec![]),
            reads_for: 1,
            ..Answers::default()
        });
        let args = WorkspaceStartArgs {
            repositories: vec!["widgets".to_owned()],
            ..args(&["kp", "partition", "metrics"])
        };
        let done = soon(start_from(&daemon.plane, Path::new("/elsewhere"), args)).await;
        (done, daemon.asked())
    }

    #[tokio::test]
    async fn a_repository_that_the_search_finds_can_be_named_right_after_a_start_of_the_daemon() {
        let (done, asked) = started_with_widgets(&[GIZMOS], &[WIDGETS]).await;

        assert!(done.is_ok(), "{done:?}");
        let proposed: Value = serde_json::from_str(&asked[0]).unwrap();
        assert_eq!(proposed["repositories"], json!([WIDGETS]));
    }

    #[tokio::test]
    async fn two_repositories_of_one_name_are_told_apart_also_when_the_search_finds_the_second() {
        let other = "github.com/other/widgets";

        let (done, asked) = started_with_widgets(&[WIDGETS], &[other]).await;

        let refused = done.unwrap_err().to_string();
        assert!(
            refused.contains("Several repositories are called `widgets`"),
            "{refused}"
        );
        assert_eq!(asked, Vec::<String>::new());
    }

    #[tokio::test]
    async fn what_is_refused_for_another_reason_is_asked_once() {
        let daemon = FakeDaemon::with(Answers {
            fleet: Some(fleet()),
            proposed: Err(StartWorkspaceError::Unavailable {
                project: "kp".parse().unwrap(),
                reason: "its directory is gone".to_owned(),
            }),
            tree: tree_of(vec![]),
            ..Answers::default()
        });

        let args = args(&["kp", "partition", "metrics"]);
        let done = soon(start_from(&daemon.plane, Path::new("/elsewhere"), args)).await;

        assert!(done.is_err());
        assert_eq!(daemon.asked().len(), 1);
    }

    #[tokio::test]
    async fn a_repository_is_not_blamed_for_a_project_that_cannot_be_read() {
        let mut tree = tree_of(vec![]);
        let reason = "its disk is away".to_owned();
        tree.projects[0].status = ProjectStatus::Unavailable { reason };
        let daemon = FakeDaemon::with(Answers {
            fleet: Some(fleet()),
            tree,
            ..Answers::default()
        });
        let args = WorkspaceStartArgs {
            repositories: vec!["elsewhere".to_owned()],
            ..args(&["kp", "partition", "metrics"])
        };

        let done = soon(start_from(&daemon.plane, Path::new("/elsewhere"), args)).await;

        let refused = done.unwrap_err().to_string();
        assert!(refused.contains("its disk is away"), "{refused}");
    }

    fn with_claude(prompt: &[&str]) -> WorkspaceStartArgs {
        WorkspaceStartArgs {
            agent: AgentArgs {
                agent: Some(AgentCliArg::Claude),
                model: Some("opus".parse().unwrap()),
            },
            ..args(prompt)
        }
    }

    #[tokio::test]
    async fn an_agent_is_told_what_the_workspace_is_for_when_that_says_something() {
        let of_an_issue = Proposal::OfItem {
            item: issue(WIDGETS),
            makes: Box::new(new("kp/retry-failed-uploads")),
        };
        for (proposal, prompt, message) in [
            (
                new("kp/a"),
                "say \"a\"\nand $(b)",
                json!("say \"a\"\nand $(b)"),
            ),
            (new("kp/a"), "partition-metrics", Value::Null),
            (
                of_an_issue,
                "#88",
                json!("github.com/acme/widgets#88: retry failed uploads"),
            ),
        ] {
            let (asked, done) = started(vec![proposal], with_claude(&["kp", prompt])).await;

            assert!(done.is_ok(), "{done:?}");
            let agent = &asked[1]["runs"]["agent"];
            assert_eq!(agent["cli"], "claude");
            assert_eq!(agent["model"], "opus");
            assert_eq!(agent["message"], message);
        }
    }

    /// What a daemon that answers `text` was asked, to start on issue 88 with `args`.
    async fn asked_on_an_issue(
        text: std::result::Result<ItemText, ReadItemTextError>,
        args: WorkspaceStartArgs,
    ) -> Vec<Value> {
        let proposed = Proposals {
            proposals: vec![Proposal::OfItem {
                item: issue(WIDGETS),
                makes: Box::new(new("kp/retry-failed-uploads")),
            }],
            refused: None,
        };
        let (asked, done) = started_with(Some(text), proposed, Terminals::Start, args).await;
        assert!(done.is_ok(), "{done:?}");
        asked
    }

    #[tokio::test]
    async fn an_agent_that_starts_on_an_issue_is_told_its_text() {
        let text = ItemText::new("They stop after a minute.");

        let asked = asked_on_an_issue(Ok(text), with_claude(&["kp", "#88"])).await;

        let [_, read, start] = &asked[..] else {
            panic!("{asked:?}")
        };
        assert_eq!(
            *read,
            json!({ "operation": "read-item-text", "repository": WIDGETS, "number": 88 })
        );
        let message = start["runs"]["agent"]["message"].as_str().unwrap();
        assert!(
            message.starts_with("github.com/acme/widgets#88: retry failed uploads\n\nThe text")
        );
        assert!(message.ends_with("\n\nThey stop after a minute."));
    }

    #[tokio::test]
    async fn an_agent_starts_with_the_beginning_of_a_text_that_is_too_long() {
        let text = ItemText::new("é".repeat(FirstMessage::LONGEST));

        let asked = asked_on_an_issue(Ok(text), with_claude(&["kp", "#88"])).await;

        let message = asked[2]["runs"]["agent"]["message"].as_str().unwrap();
        assert!(message.len() <= FirstMessage::LONGEST);
        assert!(message.contains("Its end is missing"));
    }

    #[tokio::test]
    async fn without_a_text_the_agent_starts_with_the_number_and_the_title() {
        let error = ReadItemTextError::SwitchedOff;

        let asked = asked_on_an_issue(Err(error), with_claude(&["kp", "#88"])).await;

        assert_eq!(
            asked[2]["runs"]["agent"]["message"],
            "github.com/acme/widgets#88: retry failed uploads"
        );
    }

    #[tokio::test]
    async fn no_text_is_read_for_a_terminal() {
        let text = ItemText::new("They stop after a minute.");

        let asked = asked_on_an_issue(Ok(text), args(&["kp", "#88"])).await;

        assert_eq!(asked.len(), 2, "{asked:?}");
    }

    #[tokio::test]
    async fn a_workspace_whose_agent_did_not_start_has_a_terminal() {
        let proposed = Proposals {
            proposals: vec![new("kp/0.19/partition-metrics")],
            refused: None,
        };
        let args = with_claude(&["kp", "partition metrics"]);

        let (_, done) = started_of(proposed, Terminals::WithoutAgent, args).await;

        let said = done.unwrap_err().to_string();
        for part in [
            "is there, with a terminal: ",
            "its agent did not start: no claude. Start it with `komrade agent claude ",
        ] {
            assert!(said.contains(part), "{said}");
        }
    }

    #[tokio::test]
    async fn what_i_set_is_proposed_and_started_with() {
        let args = WorkspaceStartArgs {
            name: Some("metrics".parse().unwrap()),
            repositories: vec!["w".to_owned()],
            base: Some("release/0.19".parse().unwrap()),
            parent: Some("authz".to_owned()),
            on: Some("minipc".parse().unwrap()),
            ..args(&["kp/0.19", "partition", "metrics"])
        };

        let (asked, done) = started(vec![new("kp/0.19/metrics")], args).await;

        assert!(done.is_ok(), "{done:?}");
        assert_eq!(
            asked[0],
            json!({
                "project": "kp",
                "folders": ["0.19"],
                "input": "partition metrics",
                "ask": "known",
                "name": "metrics",
                "repositories": [WIDGETS],
                "base": "release/0.19",
            })
        );
        assert_eq!(
            asked[1]["workspace"],
            json!({
                "project": "kp",
                "folders": ["0.19"],
                "prompt": "partition metrics",
                "name": "metrics",
                "branch": { "new": "partition-metrics" },
                "repositories": [WIDGETS],
                "base": "release/0.19",
                "parent": "kp/0.19/authz",
                "placement": { "machine": "minipc" },
            })
        );
    }

    #[tokio::test]
    async fn what_is_only_like_my_words_is_not_started() {
        let like = Proposal::Checkout {
            workspace: "kp/offset".parse().unwrap(),
            branch: "hotfix/offset".parse().unwrap(),
            repositories: vec![WIDGETS.parse().unwrap()],
            to_clone: vec![],
            stands: vec![],
        };
        let refused = StartWorkspaceError::BranchInTheWay {
            branch: "fix/offset".parse().unwrap(),
            other: "fix".parse().unwrap(),
        };
        let proposed = Proposals {
            proposals: vec![like],
            refused: Some(Box::new(refused.clone())),
        };

        let (asked, done) =
            started_of(proposed, Terminals::Start, args(&["kp", "fix/offset"])).await;

        let said = done.unwrap_err().to_string();
        assert!(said.contains(&refused.to_string()), "{said}");
        assert_eq!(asked.len(), 1, "nothing is started: {asked:?}");
    }

    #[tokio::test]
    async fn a_workspace_whose_terminal_was_not_started_is_named() {
        let proposed = Proposals {
            proposals: vec![new("kp/0.19/partition-metrics")],
            refused: None,
        };
        let args = args(&["kp", "partition", "metrics"]);

        let (_, done) = started_of(proposed, Terminals::NotStarted, args).await;

        assert_eq!(
            done.unwrap_err().to_string(),
            "The workspace `kp/0.19/partition-metrics` is there, without a terminal: the session did not start: no tmux"
        );
    }

    #[tokio::test]
    async fn without_an_answer_it_is_not_known_whether_the_workspace_was_made() {
        let proposed = Proposals {
            proposals: vec![new("kp/0.19/partition-metrics")],
            refused: None,
        };
        let args = args(&["kp", "partition", "metrics"]);

        let (_, done) = started_of(proposed, Terminals::Unavailable, args).await;

        let said = done.unwrap_err().to_string();
        assert!(
            said.starts_with("The daemon does not say whether the workspace was made: "),
            "{said}"
        );
    }

    #[test]
    fn an_answer_that_cannot_be_read_does_not_say_that_nothing_was_made() {
        let socket = SocketArgs {
            socket: Some("/run/k.sock".into()),
        };
        let daemon = ControlPlane::at(socket).unwrap();

        let said = no_answer(&daemon, &SendError::Unreadable).to_string();

        assert!(
            said.contains("not known whether the workspace was made"),
            "{said}"
        );
    }

    #[test]
    fn a_session_whose_command_did_not_start_is_there_as_a_terminal() {
        let error = StartSessionError::CommandNotStarted {
            id: "a1b2c3d4".into(),
            reason: "no tmux".to_owned(),
        };

        let said = without_session(&"kp/metrics".parse().unwrap(), &error);

        assert!(said.contains("is there, with a terminal: "), "{said}");
    }

    #[test]
    fn a_command_that_may_have_started_is_looked_for_before_i_type_it() {
        let error = StartSessionError::CommandNotKnown {
            id: "a1b2c3d4".into(),
            reason: "tmux hangs".to_owned(),
        };

        let said = without_session(&"kp/metrics".parse().unwrap(), &error);

        assert_eq!(
            said,
            "The workspace `kp/metrics` is there, with a terminal: the session runs, and whether its command started is \
             not known: tmux hangs. Look in its terminal whether it ran before you type it."
        );
    }

    #[test]
    fn a_session_that_may_have_started_is_not_said_to_be_missing() {
        let error = StartSessionError::NotKnown {
            reason: "tmux hangs".to_owned(),
        };

        let said = without_session(&"kp/metrics".parse().unwrap(), &error);

        assert_eq!(
            said,
            "The workspace `kp/metrics` is there, and whether its terminal started is not known: tmux hangs. Look with \
             `komrade session list kp/metrics` before you start another."
        );
    }

    #[tokio::test]
    async fn a_workspace_without_a_directory_is_there_without_a_terminal() {
        let daemon = FakeDaemon::with(Answers {
            fleet: Some(fleet()),
            proposed: Ok(Proposals {
                proposals: vec![new("kp/metrics")],
                refused: None,
            }),
            started: Some(Ok(Workspace {
                directory: None,
                ..workspace("kp/metrics")
            })),
            ..Answers::default()
        });

        let args = args(&["kp", "metrics"]);
        let done = soon(start_from(&daemon.plane, Path::new("/elsewhere"), args)).await;

        assert_eq!(
            done.unwrap_err().to_string(),
            "the workspace `kp/metrics` is there, without a session: it has no directory on this machine"
        );
    }

    #[tokio::test]
    async fn a_workspace_that_is_not_finished_is_said_with_how_it_goes() {
        let refused = StartWorkspaceError::NotFinished {
            workspace: "kp/metrics".parse().unwrap(),
            reason: "the disk is full".to_owned(),
        };
        let daemon = FakeDaemon::with(Answers {
            fleet: Some(fleet()),
            proposed: Ok(Proposals {
                proposals: vec![new("kp/metrics")],
                refused: None,
            }),
            started: Some(Err(refused.clone())),
            ..Answers::default()
        });

        let args = args(&["kp", "metrics"]);
        let done = soon(start_from(&daemon.plane, Path::new("/elsewhere"), args)).await;

        assert_eq!(
            done.unwrap_err().to_string(),
            format!("{refused}. `komrade workspace rm kp/metrics` removes what is there.")
        );
    }

    #[tokio::test]
    async fn a_workspace_is_called_after_the_issue_that_it_is_for() {
        let proposal = Proposal::OfItem {
            item: issue(WIDGETS),
            makes: Box::new(new("kp/retry-failed-uploads")),
        };

        let (asked, done) = started(vec![proposal], args(&["kp", "#88"])).await;

        assert!(done.is_ok(), "{done:?}");
        assert_eq!(asked[1]["workspace"]["prompt"], "retry failed uploads");
    }

    #[tokio::test]
    async fn what_makes_no_workspace_starts_nothing_and_says_why() {
        let no_item = StartWorkspaceError::NoItem {
            number: ItemNumber::new(88).unwrap(),
            repositories: vec![WIDGETS.parse().unwrap()],
        };
        let of = |repository| Proposal::OfItem {
            item: issue(repository),
            makes: Box::new(new("kp/retry-failed-uploads")),
        };
        let cases = [
            (
                vec![
                    Proposal::Open {
                        workspace: "kp/authz".parse().unwrap(),
                        branch: None,
                    },
                    new("kp/authz-2"),
                ],
                "`kp/authz` is there already",
            ),
            (
                vec![Proposal::CheckedOutAt {
                    branch: "authz".parse().unwrap(),
                    path: "/git/authz".into(),
                }],
                "komrade workspace adopt '/git/authz'",
            ),
            (
                vec![
                    Proposal::NoneFound {
                        error: Box::new(no_item),
                    },
                    new("kp/88"),
                ],
                "there is no #88 in widgets",
            ),
            (
                vec![of(GIZMOS), of(WIDGETS)],
                "\n  widgets#88  retry failed uploads",
            ),
            (vec![], "Say what the workspace is for"),
        ];
        for (proposals, reason) in cases {
            let (asked, done) = started(proposals, args(&["kp", "#88"])).await;

            let said = done.unwrap_err().to_string();
            assert!(said.contains(reason), "{said}");
            assert_eq!(asked, [json!({ "project": "kp", "input": "#88" })]);
        }
    }

    #[test]
    fn the_first_word_is_the_place_when_it_names_a_project() {
        let fleet = fleet();
        let here = Path::new("/git/kp/0.20");
        let read = |words: &[&str]| {
            let words: Vec<String> = words.iter().map(ToString::to_string).collect();
            read(&words, &fleet, &Tree::default(), here)
                .map(|(within, input)| {
                    (
                        within.folders.iter().map(ToString::to_string).collect(),
                        input,
                    )
                })
                .map_err(|error| error.to_string())
        };
        let goes = |folders: &[&str], input: &str| {
            let folders: Vec<String> = folders.iter().map(ToString::to_string).collect();
            Ok((folders, input.to_owned()))
        };

        assert_eq!(read(&["kp", "fix", "it"]), goes(&[], "fix it"));
        assert_eq!(read(&["platform/0.19/", "fix"]), goes(&["0.19"], "fix"));
        assert_eq!(read(&["fix", "kp"]), goes(&["0.20"], "fix kp"));
        assert_eq!(read(&["kp is slow"]), goes(&["0.20"], "kp is slow"));
        assert_eq!(read(&["fix/offset"]), goes(&["0.20"], "fix/offset"));
        assert!(
            read(&["kp"])
                .unwrap_err()
                .contains("what the workspace is for")
        );
        assert!(
            read(&["pk/0.19", "fix"])
                .unwrap_err()
                .contains("no project `pk`")
        );
    }

    #[test]
    fn without_a_place_it_goes_next_to_the_checkout_that_i_am_in() {
        let fleet = fleet();
        let mut tree = tree_of(vec![workspace("kp/main")]);
        let discovered = Discovered {
            worktree: workspace("kp/0.19/api").worktrees.remove(0),
            proposed: None,
        };
        let mut folder = Folder {
            name: "0.19".parse().unwrap(),
            contents: Default::default(),
        };
        folder.contents.discovered.push(discovered);
        tree.projects[0].contents.folders.push(folder);
        let folders = |here: &str| {
            around(Path::new(here), &fleet, &tree).map(|within| {
                let folders = within.folders.iter().map(ToString::to_string);
                folders.collect::<Vec<_>>().join("/")
            })
        };

        assert_eq!(folders("/git/kp").unwrap(), "");
        assert_eq!(folders("/git/kp/main/src").unwrap(), "");
        assert_eq!(folders("/git/kp/0.19").unwrap(), "0.19");
        assert_eq!(folders("/git/kp/0.19/api/src/cmd").unwrap(), "0.19");
        let said = folders("/git/other").unwrap_err().to_string();
        assert!(said.ends_with("Name one before the prompt: kp."), "{said}");
    }

    #[test]
    fn a_project_that_is_a_clone_itself_is_told_which_directory_it_wants() {
        let path = "/git/gadgets".into();
        let said = refusal(&StartWorkspaceError::InCheckout { path });
        assert!(said.contains("in the checkout `/git/gadgets`"), "{said}");
        assert!(
            said.contains("`komrade project set <name> --dir <path>`"),
            "{said}"
        );
    }

    #[test]
    fn a_repository_is_named_by_its_name_its_code_or_in_full() {
        let fleet = fleet();
        let of = |wanted: &str| repository_of(&fleet.projects[0], wanted).map(|it| it.to_string());

        assert_eq!(of("Widgets").unwrap(), WIDGETS);
        assert_eq!(of("w").unwrap(), WIDGETS);
        assert_eq!(of("acme/gizmos").unwrap(), GIZMOS);
        assert_eq!(
            of("https://github.com/acme/docs").unwrap(),
            "github.com/acme/docs"
        );
        assert!(of("docs").unwrap_err().to_string().contains(GIZMOS));
    }

    #[test]
    fn what_a_branch_starts_from_is_said_for_each_repository() {
        let proposal = Proposal::New {
            workspace: "kp/0.19/authz".parse().unwrap(),
            branch: "authz".parse().unwrap(),
            repositories: vec![
                GIZMOS.parse().unwrap(),
                WIDGETS.parse().unwrap(),
                "github.com/acme/docs".parse().unwrap(),
            ],
            to_clone: vec!["github.com/acme/docs".parse().unwrap()],
            starts_from: vec![BranchIn {
                repository: GIZMOS.parse().unwrap(),
                branch: "release/0.19".parse().unwrap(),
                standing: Standing::Both {
                    ahead: 2,
                    behind: 1,
                },
            }],
        };
        let proposals = [proposal];

        assert_eq!(
            Chosen::of(&proposals).unwrap().lines(None, None),
            [
                "Making `kp/0.19/authz` on the new branch `authz`",
                "  github.com/acme/gizmos  from your `release/0.19`, 2 ahead of origin and 1 behind",
                "  github.com/acme/widgets  from its default branch",
                "  github.com/acme/docs  is cloned first, which may take minutes",
            ]
        );
    }

    #[test]
    fn a_new_branch_is_said_to_start_from_the_branch_of_the_workspace_it_is_stacked_on() {
        let mut parent = workspace("kp/authz");
        parent.repositories.push(WorkspaceRepository {
            repository: WIDGETS.parse().unwrap(),
            branches: vec!["authz".parse().unwrap(), "authz-roles".parse().unwrap()],
            base: None,
        });
        let proposals = [new("kp/partition-metrics")];

        let chosen = Chosen::of(&proposals).unwrap();
        let base = "release/0.19".parse().unwrap();

        let stacked = chosen.lines(Some(&parent), None);
        let on_a_base = chosen.lines(Some(&parent), Some(&base));

        let under = "  under the workspace `kp/authz`";
        assert_eq!(
            stacked[1..],
            [
                under,
                "  github.com/acme/widgets  from `authz-roles` of `kp/authz`"
            ]
        );
        assert_eq!(on_a_base[1], under);
    }

    #[tokio::test]
    async fn fails_clearly_when_no_daemon_is_running() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = args(&["fix", "the", "login"]);
        args.daemon = at(&dir.path().join("daemon.sock"));

        let said = workspace_start(args).await.unwrap_err().to_string();

        assert!(said.starts_with("No komrade daemon running"), "{said}");
    }
}
