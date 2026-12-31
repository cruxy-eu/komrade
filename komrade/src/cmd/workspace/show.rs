//! `komrade workspace show`: everything the daemon knows of one workspace.

use clap::Args;
use komrade_machine::prelude::*;
use komrade_review_client::{Attachment, Inbox, Row, SourceStatus, UnmergedState};
use komrade_sessions_client::{Place, Session};
use komrade_workspaces_client::{Repository, Workspace, WorkspaceRepository};

use crate::cmd::workspace::list::{state, unfinished};
use crate::cmd::workspace::{WorkspaceArg, named_in};
use crate::error::CmdError;
use crate::local_daemon::asking::as_proven;

/// Arguments for `komrade workspace show`.
#[derive(Args)]
pub struct WorkspaceShowArgs {
    #[command(flatten)]
    pub workspace: WorkspaceArg,
}

/// Print one workspace.
pub async fn workspace_show(args: WorkspaceShowArgs) -> Result<(), CmdError> {
    let daemon = as_proven(args.workspace.daemon.clone()).await?;
    let (tree, fleet) = (daemon.tree().await?, daemon.fleet_directory().await?);
    let workspace = named_in(&tree, &fleet, &args.workspace)?;
    let sessions = daemon.session_list().await?.sessions;
    // The rest is there without review.
    let inbox = daemon.inbox().await.map_err(|error| error.to_string());
    for line in lines(&workspace, &sessions, &inbox) {
        println!("{line}");
    }
    Ok(())
}

fn lines(
    workspace: &Workspace,
    sessions: &[Session],
    inbox: &std::result::Result<Inbox, String>,
) -> Vec<String> {
    let mut lines = vec![format!("{}  {}", workspace.address, workspace.title)];
    let mut say = |what: &str, value: String| lines.push(format!("  {what:<11}{value}"));
    if let Some(directory) = &workspace.directory {
        say("directory", directory.display().to_string());
    }
    say("machine", workspace.machine.to_string());
    if let Some(parent) = &workspace.parent {
        say("parent", parent.to_string());
    }
    if let Some(prompt) = &workspace.prompt {
        say("prompt", prompt.lines().collect::<Vec<_>>().join(" "));
    }
    if let Some(at) = workspace.archived_at {
        say("archived", at.format("%Y-%m-%d").to_string());
    }
    if let Some(says) = unfinished(workspace) {
        say("unfinished", says);
    }

    for touched in &workspace.repositories {
        lines.push(format!("  {}", touched.repository));
        lines.push(format!("    {}", stack(workspace, touched)));
        if let Ok(inbox) = inbox {
            let pull_requests = pull_requests(inbox, &touched.repository, &on(workspace, touched));
            lines.extend(pull_requests.into_iter().map(|it| format!("    {it}")));
        }
    }
    lines.extend(
        not_known(inbox)
            .into_iter()
            .map(|reason| format!("  the pull requests may not be complete: {reason}")),
    );

    let own = sessions.iter().filter(
        |it| matches!(&it.place, Place::Workspace { workspace: of } if *of == workspace.address),
    );
    let own: Vec<String> = own
        .map(|it| format!("    {}  {}", it.name, state(it.state)))
        .collect();
    lines.push(if own.is_empty() {
        "  no sessions".to_owned()
    } else {
        "  sessions".to_owned()
    });
    lines.extend(own);
    lines
}

/// The branches of `touched`, each on the one before it, with the one that is checked out marked.
fn stack(workspace: &Workspace, touched: &WorkspaceRepository) -> String {
    let checked_out = checked_out(workspace, touched);
    let mut branches = on(workspace, touched)
        .into_iter()
        .map(|branch| match checked_out.as_ref() == Some(&branch) {
            true => format!("{branch} (checked out)"),
            false => branch,
        })
        .collect::<Vec<_>>();
    if let Some(base) = &touched.base {
        branches.insert(0, base.to_string());
    }
    branches.join(" <- ")
}

/// The branches of `touched` in `workspace`, the lowest first: those that were kept, and the one that is checked out
/// when I switched to another by hand.
fn on(workspace: &Workspace, touched: &WorkspaceRepository) -> Vec<String> {
    let mut branches: Vec<String> = touched.branches.iter().map(ToString::to_string).collect();
    branches.extend(checked_out(workspace, touched).filter(|it| !branches.contains(it)));
    branches
}

fn checked_out(workspace: &Workspace, touched: &WorkspaceRepository) -> Option<String> {
    let mut worktrees = workspace.worktrees.iter();
    let worktree = worktrees.find(|it| it.repository.as_ref() == Some(&touched.repository))?;
    worktree.branch.as_ref().map(ToString::to_string)
}

/// A line for each pull request of `branches` in `repository`, as the rows of `inbox` name them.
fn pull_requests(inbox: &Inbox, repository: &Repository, branches: &[String]) -> Vec<String> {
    let mut rows: Vec<&Row> = inbox.groups.iter().flat_map(|group| &group.rows).collect();
    let mut found = Vec::new();
    while let Some(row) = rows.pop() {
        rows.extend(&row.children);
        let is_of_it = row.attachments.iter().any(|it| {
            matches!(it, Attachment::Branch { repository: of, branch, .. }
                if of == repository && branches.contains(branch))
        });
        if is_of_it {
            found.extend(row.attachments.iter().filter_map(pull_request));
        }
    }
    found.sort();
    found.dedup();
    found.into_iter().map(|(_, line)| line).collect()
}

/// The number of the pull request that `attachment` is, and the line that says it.
fn pull_request(attachment: &Attachment) -> Option<(u64, String)> {
    let (number, is, title, url) = match attachment {
        Attachment::PullRequest(it) => {
            let is = if it.draft { "draft" } else { "open" };
            (it.number, is, Some(&it.title), Some(&it.url))
        }
        Attachment::MergedPullRequest {
            number, details, ..
        } => {
            let details = details.as_ref();
            let title = details.map(|it| &it.title);
            (*number, "merged", title, details.map(|it| &it.url))
        }
        Attachment::UnmergedPullRequest {
            number,
            state,
            title,
            url,
            ..
        } => {
            let is = match state {
                UnmergedState::Open => "open",
                UnmergedState::Draft => "draft",
                UnmergedState::Closed => "closed",
            };
            (*number, is, Some(title), Some(url))
        }
        Attachment::Session { .. }
        | Attachment::Worktree { .. }
        | Attachment::Branch { .. }
        | Attachment::Stack { .. }
        | Attachment::Unknown => return None,
    };
    let mut line = format!("#{number} {is}");
    for part in [title, url].into_iter().flatten() {
        line.push_str(&format!("  {part}"));
    }
    Some((number, line))
}

/// Why a pull request may be missing, for each source that says less than all of it.
fn not_known(inbox: &std::result::Result<Inbox, String>) -> Vec<String> {
    let inbox = match inbox {
        Ok(inbox) => inbox,
        Err(reason) => return vec![reason.clone()],
    };
    let sources = inbox.sources.iter();
    sources
        .filter_map(|source| match &source.status {
            SourceStatus::Current { .. } => None,
            SourceStatus::Waiting => Some(format!("{} has said nothing yet", source.title)),
            SourceStatus::Old { since, .. } => Some(format!(
                "what {} said is of {}",
                source.title,
                since.format("%Y-%m-%d %H:%M UTC")
            )),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use komrade_review_client::{Group, Source, SourceKind};
    use komrade_workspaces_client::{Worktree, WorktreeKind};

    use super::*;
    use crate::cmd::workspace::list::tests::workspace;
    use crate::local_daemon::fake::session_in;

    const WIDGETS: &str = "github.com/acme/widgets";

    fn row(branch: &str, number: u64) -> Row {
        Row {
            id: branch.to_owned(),
            title: branch.to_owned(),
            full_title: None,
            folders: vec![],
            state: None,
            answered: 0,
            last_verdict: None,
            adoption: None,
            can_join: vec![],
            badges: vec![],
            attachments: vec![
                Attachment::Branch {
                    repository: WIDGETS.parse().unwrap(),
                    branch: branch.to_owned(),
                    base: None,
                },
                Attachment::UnmergedPullRequest {
                    number,
                    code: None,
                    state: UnmergedState::Draft,
                    title: format!("add {branch}"),
                    base: "main".to_owned(),
                    url: format!("https://{WIDGETS}/pull/{number}"),
                },
            ],
            children: vec![],
            changed_at: None,
        }
    }

    /// The workspace `kp/authz`, with the upper one of a stack of two branches checked out.
    fn authz() -> Workspace {
        Workspace {
            title: "Add roles".to_owned(),
            parent: Some("kp/login".parse().unwrap()),
            repositories: vec![WorkspaceRepository {
                repository: WIDGETS.parse().unwrap(),
                branches: vec!["authz".parse().unwrap(), "roles".parse().unwrap()],
                base: Some("login".parse().unwrap()),
            }],
            worktrees: vec![Worktree {
                path: "/git/kp/authz".into(),
                kind: WorktreeKind::Linked,
                repository: Some(WIDGETS.parse().unwrap()),
                branch: Some("roles".parse().unwrap()),
            }],
            ..workspace("kp/authz")
        }
    }

    #[test]
    fn a_workspace_is_shown_with_its_stack_its_pull_requests_and_its_sessions() {
        let mut lower = row("authz", 7);
        lower.children.push(row("roles", 8));
        let inbox = Inbox {
            sources: vec![Source {
                id: "github.com".to_owned(),
                title: "GitHub".to_owned(),
                kind: Some(SourceKind::Forge),
                status: SourceStatus::Waiting,
            }],
            groups: vec![Group {
                id: "kp".to_owned(),
                title: Some("kp".to_owned()),
                rows: vec![lower, row("other", 9)],
            }],
        };
        let session = session_in(Place::Workspace {
            workspace: "kp/authz".parse().unwrap(),
        });

        assert_eq!(
            lines(&authz(), &[session, session_in(Place::Free)], &Ok(inbox)),
            [
                "kp/authz  Add roles",
                "  directory  /git/kp/authz",
                "  machine    laptop",
                "  parent     kp/login",
                "  github.com/acme/widgets",
                "    login <- authz <- roles (checked out)",
                "    #7 draft  add authz  https://github.com/acme/widgets/pull/7",
                "    #8 draft  add roles  https://github.com/acme/widgets/pull/8",
                "  the pull requests may not be complete: GitHub has said nothing yet",
                "  sessions",
                "    login  live",
            ]
        );
    }

    #[test]
    fn a_workspace_is_shown_without_review_too() {
        let said = lines(&authz(), &[], &Err("its review does not run".to_owned()));

        assert_eq!(
            said[said.len() - 2..],
            [
                "  the pull requests may not be complete: its review does not run",
                "  no sessions",
            ]
        );
    }
}
