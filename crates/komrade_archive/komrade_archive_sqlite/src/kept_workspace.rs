//! What the database keeps of a workspace, as a document of its own, and how it is read back.
//!
//! The document is this crate's own type: a change inside `komrade_workspaces` changes what is kept only where this
//! module says so.

use std::path::Path;

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, BranchName, MachineName, Repository, WorkspaceAddress};
use komrade_workspaces::{
    Finalizer, FirstSession, IfWorkIsLost, Layout, ObjectMeta, Placement, Unfinished, Workspace,
    WorkspaceDir, WorkspaceParts, WorkspaceRepository, WorkspaceTitle,
};
use serde::{Deserialize, Serialize};

/// What is kept is no workspace that this build reads, or a workspace could not be written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("what is kept of the workspace `{address}` is not what this build keeps of one: {reason}")]
pub(crate) struct KeptWorkspaceError {
    address: String,
    reason: String,
}

/// The document of `workspace`: everything of it but its address.
pub(crate) fn write(workspace: &Workspace) -> Result<String, KeptWorkspaceError> {
    let error = |reason: String| KeptWorkspaceError {
        address: workspace.parts().address.to_string(),
        reason,
    };
    let directory = workspace
        .parts()
        .directory
        .as_path()
        .to_str()
        .ok_or_else(|| error("its directory is not UTF-8".into()))?;
    let document = KeptWorkspace {
        placed_at: workspace.parts().placed_at,
        deletion_requested_at: workspace.parts().metadata.deletion_timestamp,
        finalizers: workspace
            .parts()
            .metadata
            .finalizers
            .iter()
            .map(ToString::to_string)
            .collect(),
        archived_at: workspace.parts().archived_at,
        unfinished: workspace
            .parts()
            .unfinished
            .as_ref()
            .map(|unfinished| match unfinished {
                Unfinished::Making => KeptUnfinished::Making,
                Unfinished::Adding { repository } => KeptUnfinished::Adding(repository.to_string()),
                Unfinished::Ending {
                    if_work_is_lost: IfWorkIsLost::Refuse,
                } => KeptUnfinished::Ending,
                Unfinished::Ending {
                    if_work_is_lost: IfWorkIsLost::LoseIt,
                } => KeptUnfinished::EndingLosingWork,
            }),
        title: workspace.parts().title.as_str().to_owned(),
        prompt: workspace.parts().prompt.clone(),
        placement: match &workspace.parts().placement {
            Placement::Anywhere => KeptPlacement::Anywhere,
            Placement::Machine { machine } => KeptPlacement::Machine(machine.to_string()),
        },
        parent: workspace.parts().parent.as_ref().map(ToString::to_string),
        first_session: workspace
            .parts()
            .first_session
            .map(|session| match session {
                FirstSession::Shell => KeptFirstSession::Shell,
            }),
        machine: workspace.parts().machine.to_string(),
        directory: directory.to_owned(),
        layout: match workspace.parts().layout {
            Layout::IsWorktree => KeptLayout::IsWorktree,
            Layout::HoldsWorktrees => KeptLayout::HoldsWorktrees,
        },
        repositories: workspace
            .parts()
            .repositories
            .iter()
            .map(|touched| KeptRepository {
                repository: touched.repository.to_string(),
                branches: touched.branches.iter().map(ToString::to_string).collect(),
                base: touched.base.as_ref().map(ToString::to_string),
            })
            .collect(),
    };
    serde_json::to_string(&document).map_err(|failed| error(failed.to_string()))
}

/// The address of a workspace that `text` is.
pub(crate) fn address(text: &str) -> Result<WorkspaceAddress, KeptWorkspaceError> {
    let error = |reason: String| KeptWorkspaceError {
        address: text.to_owned(),
        reason,
    };
    match text.parse::<Address>() {
        Ok(Address::Workspace { workspace }) => Ok(workspace),
        Ok(_) => Err(error("it is the address of no workspace".into())),
        Err(failed) => Err(error(failed.to_string())),
    }
}

/// The workspace that `document` is, at `address`.
pub(crate) fn read(
    address: WorkspaceAddress,
    document: &str,
) -> Result<Workspace, KeptWorkspaceError> {
    let at = address.to_string();
    let error = |reason: String| KeptWorkspaceError {
        address: at.clone(),
        reason,
    };
    let machine = |name: &str| MachineName::new(name).map_err(|failed| error(failed.to_string()));
    let document: KeptWorkspace =
        serde_json::from_str(document).map_err(|failed| error(failed.to_string()))?;
    let repositories = document
        .repositories
        .iter()
        .map(|touched| {
            let branches = touched
                .branches
                .iter()
                .map(|branch| BranchName::new(branch))
                .collect::<Result<_, _>>()
                .map_err(|failed| error(failed.to_string()))?;
            Ok(WorkspaceRepository {
                base: touched
                    .base
                    .as_deref()
                    .map(BranchName::new)
                    .transpose()
                    .map_err(|failed| error(failed.to_string()))?,
                repository: touched
                    .repository
                    .parse::<Repository>()
                    .map_err(|failed| error(failed.to_string()))?,
                branches,
            })
        })
        .collect::<Result<_, _>>()?;
    let unfinished = match document.unfinished {
        None => None,
        Some(KeptUnfinished::Making) => Some(Unfinished::Making),
        Some(KeptUnfinished::Adding(repository)) => Some(Unfinished::Adding {
            repository: repository
                .parse::<Repository>()
                .map_err(|failed| error(failed.to_string()))?,
        }),
        Some(KeptUnfinished::Ending) => Some(Unfinished::Ending {
            if_work_is_lost: IfWorkIsLost::Refuse,
        }),
        Some(KeptUnfinished::EndingLosingWork) => Some(Unfinished::Ending {
            if_work_is_lost: IfWorkIsLost::LoseIt,
        }),
    };
    let restored = Workspace::from_parts(WorkspaceParts {
        metadata: ObjectMeta {
            deletion_timestamp: document.deletion_requested_at,
            finalizers: document
                .finalizers
                .into_iter()
                .map(Finalizer::new)
                .collect(),
        },
        placed_at: document.placed_at,
        archived_at: document.archived_at,
        unfinished,
        address,
        title: WorkspaceTitle::kept(document.title),
        prompt: document.prompt,
        placement: match document.placement {
            KeptPlacement::Anywhere => Placement::Anywhere,
            KeptPlacement::Machine(name) => Placement::Machine {
                machine: machine(&name)?,
            },
        },
        parent: document
            .parent
            .as_deref()
            .map(self::address)
            .transpose()
            .map_err(|failed| error(failed.to_string()))?,
        first_session: document.first_session.map(|session| match session {
            KeptFirstSession::Shell => FirstSession::Shell,
        }),
        machine: machine(&document.machine)?,
        directory: WorkspaceDir::new(Path::new(&document.directory))
            .map_err(|failed| error(failed.to_string()))?,
        layout: match document.layout {
            KeptLayout::IsWorktree => Layout::IsWorktree,
            KeptLayout::HoldsWorktrees => Layout::HoldsWorktrees,
        },
        repositories,
    });
    restored.map_err(|failed| error(failed.to_string()))
}

/// The directory that `document` says, also when it is no workspace that this build reads.
pub(crate) fn directory(document: &str) -> Option<WorkspaceDir> {
    #[derive(Deserialize)]
    struct Placed {
        directory: String,
    }
    let placed: Placed = serde_json::from_str(document).ok()?;
    WorkspaceDir::new(Path::new(&placed.directory)).ok()
}

#[derive(Serialize, Deserialize)]
struct KeptWorkspace {
    #[serde(skip_serializing_if = "Option::is_none")]
    placed_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    deletion_requested_at: Option<DateTime<Utc>>,
    finalizers: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    archived_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unfinished: Option<KeptUnfinished>,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    prompt: Option<String>,
    placement: KeptPlacement,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    first_session: Option<KeptFirstSession>,
    machine: String,
    directory: String,
    layout: KeptLayout,
    repositories: Vec<KeptRepository>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptLayout {
    IsWorktree,
    HoldsWorktrees,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptPlacement {
    Anywhere,
    Machine(String),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptFirstSession {
    Shell,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptUnfinished {
    Making,
    /// The repository that joins it.
    Adding(String),
    Ending,
    EndingLosingWork,
}

#[derive(Serialize, Deserialize)]
struct KeptRepository {
    repository: String,
    branches: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    base: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn document() -> Value {
        json!({
            "placed_at": "2026-12-20T10:00:00Z",
            "deletion_requested_at": "2026-12-22T10:00:00Z",
            "finalizers": ["komrade.io/worktrees"],
            "archived_at": "2026-12-21T10:00:00Z",
            "unfinished": "ending",
            "title": "authz for the platform",
            "prompt": "authz for the platform, as in the design",
            "placement": { "machine": "laptop" },
            "parent": "kp/0.19/users",
            "first_session": "shell",
            "machine": "laptop",
            "directory": "0.19/feat_authz",
            "layout": "holds-worktrees",
            "repositories": [
                { "repository": "github.com/acme/platform", "branches": ["feat/authz"], "base": "feat/users" }
            ]
        })
    }

    #[test]
    fn a_workspace_is_one_document_under_its_address() {
        let at = address("kp/0.19/authz").expect("an address");

        let workspace = read(at.clone(), &document().to_string()).expect("it reads");
        let written = write(&workspace).expect("it is written");

        assert_eq!(workspace.parts().address, at);
        assert_eq!(
            serde_json::from_str::<Value>(&written).expect("JSON"),
            document()
        );
    }

    #[test]
    fn a_workspace_is_written_back_as_the_same_text() {
        let whole = concat!(
            r#"{"placed_at":"2026-12-20T10:00:00.123456789Z","deletion_requested_at":"2026-12-22T10:00:00Z","#,
            r#""finalizers":["komrade.io/worktrees"],"archived_at":"2026-12-21T10:00:00Z","#,
            r#""unfinished":{"adding":"github.com/acme/docs"},"title":"authz","prompt":"authz for the platform","#,
            r#""placement":{"machine":"laptop"},"parent":"kp/0.19/users","first_session":"shell","machine":"studio","#,
            r#""directory":"0.19/feat_authz","layout":"holds-worktrees","repositories":["#,
            r#"{"repository":"github.com/acme/platform","branches":["feat/users","feat/authz"],"base":"0.19"},"#,
            r#"{"repository":"github.com/acme/docs","branches":[]}]}"#,
        );
        let least = concat!(
            r#"{"finalizers":[],"title":"main","placement":"anywhere","machine":"laptop","directory":"","#,
            r#""layout":"is-worktree","repositories":[]}"#,
        );
        for document in [whole, least] {
            let at = address("kp/0.19/authz").expect("an address");
            let workspace = read(at, document).expect("it reads");
            assert_eq!(write(&workspace).as_deref(), Ok(document));
        }
    }

    #[test]
    fn a_title_that_no_rename_takes_is_read_and_written_back_as_it_is() {
        let too_long = "é".repeat(300);
        for title in [
            "",
            " two  spaces ",
            "two\nlines",
            "\u{1b}[31mred",
            &too_long,
        ] {
            let mut kept = document();
            kept["title"] = json!(title);
            let at = address("kp/main").expect("an address");

            let workspace = read(at, &kept.to_string()).expect("it reads");
            let written = write(&workspace).expect("it is written");

            assert_eq!(serde_json::from_str::<Value>(&written).expect("JSON"), kept);
        }
    }

    #[test]
    fn what_was_cut_off_is_kept() {
        let at = address("kp/main").expect("an address");
        let ending = |if_work_is_lost| Some(Unfinished::Ending { if_work_is_lost });

        for (kept, unfinished) in [
            (json!("making"), Some(Unfinished::Making)),
            (
                json!({ "adding": "github.com/acme/platform" }),
                Some(Unfinished::Adding {
                    repository: "github.com/acme/platform".parse().expect("a repository"),
                }),
            ),
            (json!("ending"), ending(IfWorkIsLost::Refuse)),
            (json!("ending-losing-work"), ending(IfWorkIsLost::LoseIt)),
        ] {
            let mut document = document();
            document["unfinished"] = kept;
            let workspace = read(at.clone(), &document.to_string()).expect("it reads");
            assert_eq!(workspace.parts().unfinished, unfinished);
            let written = write(&workspace).expect("it is written");
            assert_eq!(
                serde_json::from_str::<Value>(&written).expect("JSON"),
                document
            );
        }
    }

    #[test]
    fn a_directory_that_is_a_worktree_is_kept_as_one() {
        let mut document = document();
        document["layout"] = json!("is-worktree");
        let at = address("kp/main").expect("an address");

        let workspace = read(at, &document.to_string()).expect("it reads");
        let written = write(&workspace).expect("it is written");

        assert_eq!(workspace.parts().layout, Layout::IsWorktree);
        assert_eq!(
            serde_json::from_str::<Value>(&written).expect("JSON"),
            document
        );
    }

    #[test]
    fn a_document_of_before_what_was_cut_off_was_kept_reads_as_finished() {
        let mut earlier = document();
        let fields = earlier.as_object_mut().expect("an object");
        for field in [
            "unfinished",
            "deletion_requested_at",
            "archived_at",
            "placed_at",
        ] {
            fields.remove(field);
        }

        let at = address("kp/main").expect("an address");
        let workspace = read(at, &earlier.to_string()).expect("it reads");

        assert_eq!(workspace.parts().unfinished, None);
        assert_eq!(workspace.parts().placed_at, None);
        assert!(!workspace.is_ending());
    }

    #[test]
    fn a_document_that_is_no_workspace_is_not_read() {
        let at = address("kp/main").expect("an address");

        for (field, value) in [
            ("machine", json!("My Laptop")),
            ("directory", json!("../kp")),
            ("layout", json!("somehow")),
            ("placement", json!("somewhere")),
            ("unfinished", json!({ "adding": "platform" })),
            ("parent", json!("yuri")),
            (
                "repositories",
                json!([{ "repository": "platform", "branches": [] }]),
            ),
        ] {
            let mut wrong = document();
            wrong[field] = value;
            assert!(read(at.clone(), &wrong.to_string()).is_err(), "{wrong}");
        }
        assert!(read(at, "not a document").is_err());
        assert!(address("yuri").is_err());
    }
}
