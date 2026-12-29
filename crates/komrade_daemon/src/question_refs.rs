//! What a question refers to: the pull requests of the branches that are checked out in the workspace that it is asked in, as
//! review has them.
//!
//! No ticket is among them: nothing in komrade links a workspace to one.

use std::collections::BTreeSet;
use std::time::Duration;

use komrade_control_server::FeatureServer;
use komrade_kernel::{ItemNumber, SessionAddress, WorkspaceAddress};
use komrade_questions::QuestionRef;
use komrade_review::ChangeId;
use komrade_workspaces_api::{Contents, Tree, Workspace};

use crate::control::Mounted;

/// When the workspaces say nothing for so long, a question refers to nothing.
const WITHIN: Duration = Duration::from_secs(2);

pub(crate) async fn of(address: &SessionAddress, mounted: &Mounted) -> Vec<QuestionRef> {
    let mut refs = Vec::new();
    let (Some(workspaces), Some(review)) = (mounted.workspaces.get(), mounted.review.get()) else {
        return refs;
    };
    let tree = tokio::time::timeout(WITHIN, workspaces.snapshot()).await;
    let Ok(Ok(tree)) = tree else {
        return refs;
    };
    for change in checked_out(&tree.state, &address.workspace) {
        let repository = change.repository.clone();
        let number = review.pull_request(change).await;
        if let Some(number) = number.and_then(|it| ItemNumber::new(it.get()).ok()) {
            refs.push(QuestionRef::PullRequest { repository, number });
        }
    }
    refs
}

/// The branches in the worktrees of the workspace at `address`.
fn checked_out(tree: &Tree, address: &WorkspaceAddress) -> BTreeSet<ChangeId> {
    let mut projects = tree.projects.iter();
    let project = projects.find(|it| it.name == address.project);
    let workspace = project.and_then(|it| find(&it.contents, address));
    let worktrees = workspace.iter().flat_map(|it| &it.worktrees);
    let changes = worktrees.filter_map(|it| {
        Some(ChangeId {
            repository: it.repository.clone()?,
            branch: it.branch.clone()?,
        })
    });
    changes.collect()
}

fn find<'a>(contents: &'a Contents, address: &WorkspaceAddress) -> Option<&'a Workspace> {
    let here = contents.workspaces.iter().find(|it| it.address == *address);
    let mut folders = contents.folders.iter();
    here.or_else(|| folders.find_map(|it| find(&it.contents, address)))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn worktree(path: &str, branch: Option<&str>) -> Value {
        json!({ "path": path, "kind": "clone", "repository": "github.com/acme/widgets", "branch": branch })
    }

    fn workspace(address: &str, worktrees: &[Value]) -> Value {
        json!({
            "address": address,
            "title": address,
            "placement": "anywhere",
            "machine": "laptop",
            "repositories": [],
            "worktrees": worktrees,
        })
    }

    #[test]
    fn a_workspace_has_the_branch_of_each_of_its_worktrees_once_also_in_a_folder() {
        let both_retry = [
            worktree("/git/kp/api/one", Some("retry")),
            worktree("/git/kp/api/two", Some("retry")),
            worktree("/git/kp/api/docs", Some("docs")),
            worktree("/git/kp/api/detached", None),
        ];
        let in_a_folder = workspace("kp/0.19/api", &both_retry);
        let main = workspace("kp/main", &[worktree("/git/kp/main", Some("main"))]);
        let folder =
            json!({ "name": "0.19", "workspaces": [in_a_folder], "discovered": [], "folders": [] });
        let project = json!({
            "name": "kp",
            "status": "ready",
            "workspaces": [main],
            "discovered": [],
            "folders": [folder],
        });
        let tree: Tree =
            serde_json::from_value(json!({ "projects": [project], "outside": [] })).unwrap();
        let branches = |address: &str| {
            let all = checked_out(&tree, &address.parse().unwrap());
            let all = all.into_iter().map(|it| it.branch.to_string());
            all.collect::<Vec<_>>()
        };
        assert_eq!(branches("kp/0.19/api"), ["docs", "retry"]);
        assert_eq!(branches("kp/main"), ["main"]);
        assert_eq!(branches("kp/gone"), [""; 0]);
        assert_eq!(branches("gmq/main"), [""; 0]);
    }
}
