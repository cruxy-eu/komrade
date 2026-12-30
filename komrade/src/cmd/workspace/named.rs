//! Which workspace a command means, and which repository.

use std::path::Path;

use komrade_fleet_client::{Directory, ProjectName};
use komrade_machine::prelude::*;
use komrade_workspaces_client::{
    AddRepositoryError, Contents, ProjectStatus, Repository, Tree, Workspace, WorkspaceAddress,
    Worktree,
};

use crate::error::CmdError;

/// What is in each project of `tree`, and in each of its folders.
fn contents_of(tree: &Tree) -> Vec<&Contents> {
    let mut contents: Vec<&Contents> = tree.projects.iter().map(|it| &it.contents).collect();
    let mut at = 0;
    while let Some(outer) = contents.get(at).copied() {
        contents.extend(outer.folders.iter().map(|folder| &folder.contents));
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

/// The name of the project that is called `called`, by that or by an alias. The daemon may still have workspaces of one
/// that the fleet has no more.
pub fn project_called(tree: &Tree, fleet: &Directory, called: &ProjectName) -> Option<ProjectName> {
    let mut of_tree = tree.projects.iter().map(|it| &it.name);
    of_tree
        .find(|name| *name == called)
        .or_else(|| fleet.project(called).map(|it| &it.name))
        .cloned()
}

/// `address` under the name of its project, which it may call by an alias. None where no project is called so.
pub fn address_called(
    tree: &Tree,
    fleet: &Directory,
    address: WorkspaceAddress,
) -> Option<WorkspaceAddress> {
    let project = project_called(tree, fleet, &address.project)?;
    Some(WorkspaceAddress { project, ..address })
}

/// The workspace around `here`.
pub fn workspace_around(tree: &Tree, here: &Path) -> Result<WorkspaceAddress, CmdError> {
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
    Ok(workspace.address.clone())
}

/// The workspace that `words` name, for a command that runs in `here`. An alias of a project in `fleet` works in an
/// address.
pub fn named(tree: &Tree, fleet: &Directory, words: &str, here: &Path) -> Result<Named, CmdError> {
    if words == "." {
        return workspace_around(tree, here).map(Named::Exactly);
    }
    // A branch such as `fix/offset` reads like an address, and is one only where a project is called `fix`.
    if let Ok(address) = words.parse::<WorkspaceAddress>()
        && let Some(address) = address_called(tree, fleet, address)
    {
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
mod tests {
    use komrade_fleet_client::{Mesh, Project};
    use komrade_workspaces_client::{Unfinished, UnfinishedWork, WorkspaceRepository};

    use super::*;
    use crate::cmd::workspace::list::tests::{tree_of, workspace};
    use crate::local_daemon::fake::fleet_with;

    #[test]
    fn a_workspace_is_named_by_its_address_by_where_i_am_or_by_words_that_only_it_has() {
        let mut inner = workspace("kp/authz");
        inner.directory = Some("/git/kp/main/authz".into());
        inner.prompt = Some("Add the roles".into());
        let tree = tree_of(vec![workspace("kp/main"), inner]);
        let fleet = fleet_with("kp", "platform");
        let named = |words: &str, here: &str| {
            named(&tree, &fleet, words, Path::new(here)).map_err(|error| error.to_string())
        };
        let authz: WorkspaceAddress = "kp/authz".parse().unwrap();

        assert_eq!(
            named(".", "/git/kp/main/authz/src"),
            Ok(Named::Exactly(authz.clone()))
        );
        assert!(named(".", "/git/other").is_err());
        assert_eq!(
            named("platform/gone", "/"),
            Ok(Named::Exactly("kp/gone".parse().unwrap()))
        );
        assert_eq!(
            named("web/gone", "/"),
            Err("No workspace matches `web/gone`".to_owned())
        );
        assert_eq!(named("feat/authz", "/"), Ok(Named::Loosely(authz.clone())));
        for address in ["kp/authz", "platform/authz"] {
            assert_eq!(named(address, "/"), Ok(Named::Exactly(authz.clone())));
        }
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
            workspace_around(&tree_of(vec![old]), Path::new("/git/kp/old/src")).ok()
        };
        let not_ended = Unfinished {
            work: UnfinishedWork::Archiving,
            reason: None,
        };

        assert_eq!(archived(None), None);
        assert_eq!(archived(Some(not_ended)), Some("kp/old".parse().unwrap()));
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
