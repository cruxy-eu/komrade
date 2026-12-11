//! The check of the workspace rules, which `crates.md` states for every crate.
//!
//! - **Edition 2024.** Every crate builds with it.
//! - **Native async traits.** No crate depends on `async-trait`, for its code or for its tests.
//! - **Workspace dependency versions.** Every dependency in a crate's manifest says `workspace = true`,
//!   so its version, its path or its repository stands once, in `[workspace.dependencies]`.
//! - **Every crate is a member.** A directory under `crates/` that holds a `Cargo.toml`, or a directory of a group
//!   below it, is a member of the workspace. `crates/*` would take a group directory for a crate, so the workspace
//!   lists the groups by globs of their own, and a forgotten one would leave its crates out without a word.
//!
//! The rules hold for every crate, those of today included, and for the tooling in `xtask/` too.
//!
//! What the check does not catch:
//!
//! - Another package that writes async traits the way `async-trait` does. The check knows that one name.
//! - What the [reader of manifests](crate::manifest) does not read.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::manifest;
use crate::workspace::{Member, Workspace};

/// The edition every crate builds with.
const EDITION: &str = "2024";

/// The package that wrote async traits before Rust had them.
const ASYNC_TRAIT: &str = "async-trait";

/// The file name of a manifest.
const MANIFEST: &str = "Cargo.toml";

/// The directory of the libraries, which holds a crate or a group of crates in each directory.
const LIBRARIES: &str = "crates";

/// Everything in which a crate breaks the workspace rules.
pub fn violations(workspace: &Workspace) -> Result<Vec<RuleViolation>, ManifestError> {
    let mut violations = unlisted(&crate_dirs(&workspace.root)?, workspace);
    for member in &workspace.members {
        let path = member.dir.join(MANIFEST);
        let text = std::fs::read_to_string(workspace.root.join(&path)).map_err(|error| {
            ManifestError::Unreadable {
                path,
                reason: error.to_string(),
            }
        })?;
        violations.extend(of_member(member, &text));
    }
    Ok(violations)
}

/// The directories under `crates/` that hold a manifest, relative to the workspace root:
/// `crates/<crate>`, and `crates/<group>/<crate>` in a directory that holds none.
fn crate_dirs(root: &Path) -> Result<Vec<PathBuf>, ManifestError> {
    let listed = |dir: &Path| -> Result<Vec<PathBuf>, ManifestError> {
        let unlisted = |error: std::io::Error| ManifestError::Unlisted {
            path: dir.to_path_buf(),
            reason: error.to_string(),
        };
        let entries = std::fs::read_dir(root.join(dir)).map_err(unlisted)?;
        let mut dirs = Vec::new();
        for entry in entries {
            let entry = entry.map_err(unlisted)?;
            if entry.path().is_dir() {
                dirs.push(dir.join(entry.file_name()));
            }
        }
        Ok(dirs)
    };
    let mut crates = Vec::new();
    for dir in listed(Path::new(LIBRARIES))? {
        if root.join(&dir).join(MANIFEST).is_file() {
            crates.push(dir);
            continue;
        }
        for inner in listed(&dir)? {
            if root.join(&inner).join(MANIFEST).is_file() {
                crates.push(inner);
            }
        }
    }
    crates.sort();
    Ok(crates)
}

/// The crates of `crate_dirs` that the workspace does not hold.
fn unlisted(crate_dirs: &[PathBuf], workspace: &Workspace) -> Vec<RuleViolation> {
    crate_dirs
        .iter()
        .filter(|dir| !workspace.members.iter().any(|member| member.dir == **dir))
        .map(|dir| RuleViolation::NotAMember { dir: dir.clone() })
        .collect()
}

/// The rules that one crate breaks. `manifest` is the text of its `Cargo.toml`.
fn of_member(member: &Member, manifest: &str) -> Vec<RuleViolation> {
    let name = &member.name;
    let mut violations = Vec::new();
    if member.edition != EDITION {
        violations.push(RuleViolation::OtherEdition {
            name: name.clone(),
            edition: member.edition.clone(),
        });
    }
    if member.outside_dependencies.contains(ASYNC_TRAIT)
        || member.dev_dependencies.contains(ASYNC_TRAIT)
    {
        violations.push(RuleViolation::AsyncTrait { name: name.clone() });
    }
    let inline = manifest::dependencies(manifest)
        .into_iter()
        .filter(|dependency| !dependency.from_workspace)
        .map(|dependency| RuleViolation::NotFromWorkspace {
            path: member.dir.join(MANIFEST),
            line: dependency.line,
            table: dependency.table,
            dependency: dependency.name,
        });
    violations.extend(inline);
    violations
}

/// A workspace rule that a crate breaks.
#[derive(Debug, PartialEq)]
pub enum RuleViolation {
    /// The crate builds with another edition than the workspace's.
    OtherEdition { name: String, edition: String },
    /// The crate depends on `async-trait`.
    AsyncTrait { name: String },
    /// A dependency in the crate's manifest does not say `workspace = true`.
    NotFromWorkspace {
        path: PathBuf,
        line: usize,
        table: String,
        dependency: String,
    },
    /// A directory under `crates/` holds a crate that no glob of `[workspace] members` names.
    NotAMember { dir: PathBuf },
}

impl fmt::Display for RuleViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OtherEdition { name, edition } => {
                write!(
                    f,
                    "`{name}` builds with edition {edition}, and not with {EDITION}"
                )
            }
            Self::AsyncTrait { name } => write!(
                f,
                "`{name}` depends on `{ASYNC_TRAIT}`; a trait declares its `async fn` itself"
            ),
            Self::NotFromWorkspace {
                path,
                line,
                table,
                dependency,
            } => write!(
                f,
                "{}:{line}: `{table}` names `{dependency}` without `workspace = true`; \
                 its version stands in `[workspace.dependencies]`",
                path.display()
            ),
            Self::NotAMember { dir } => write!(
                f,
                "{} holds a crate that is no member of the workspace; \
                 `[workspace] members` names its group, or its directory",
                dir.display()
            ),
        }
    }
}

/// Why a manifest could not be read.
#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("{} cannot be read: {reason}", .path.display())]
    Unreadable { path: PathBuf, reason: String },
    #[error("the directories in {} cannot be listed: {reason}", .path.display())]
    Unlisted { path: PathBuf, reason: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOLLOWING_THE_RULES: &str = "\
[package]
name = \"komrade_review\"
edition.workspace = true

[dependencies]
komrade-kernel.workspace = true
serde = { workspace = true, optional = true }

[dev-dependencies]
serde_json.workspace = true
";

    fn member() -> Member {
        Member::alone("komrade_review")
    }

    #[test]
    fn a_crate_that_follows_the_rules_passes() {
        assert_eq!(of_member(&member(), FOLLOWING_THE_RULES), []);
    }

    #[test]
    fn another_edition_fails() {
        let member = Member {
            edition: "2021".to_owned(),
            ..member()
        };

        let violations = of_member(&member, FOLLOWING_THE_RULES);

        assert_eq!(
            violations,
            [RuleViolation::OtherEdition {
                name: "komrade_review".to_owned(),
                edition: "2021".to_owned()
            }]
        );
        assert_eq!(
            violations[0].to_string(),
            "`komrade_review` builds with edition 2021, and not with 2024"
        );
    }

    #[test]
    fn async_trait_fails_in_code_and_in_tests() {
        let async_trait = || [ASYNC_TRAIT.to_owned()].into();
        let in_code = Member {
            outside_dependencies: async_trait(),
            ..member()
        };
        let in_tests = Member {
            dev_dependencies: async_trait(),
            ..member()
        };
        let expected = [RuleViolation::AsyncTrait {
            name: "komrade_review".to_owned(),
        }];

        assert_eq!(of_member(&in_code, FOLLOWING_THE_RULES), expected);
        assert_eq!(of_member(&in_tests, FOLLOWING_THE_RULES), expected);
    }

    #[test]
    fn a_dependency_with_a_version_of_its_own_fails() {
        let manifest =
            FOLLOWING_THE_RULES.replace("serde_json.workspace = true", "serde_json = \"1\"");

        let violations = of_member(&member(), &manifest);

        assert_eq!(
            violations,
            [RuleViolation::NotFromWorkspace {
                path: PathBuf::from("crates/komrade_review/Cargo.toml"),
                line: 10,
                table: "[dev-dependencies]".to_owned(),
                dependency: "serde_json".to_owned(),
            }]
        );
        assert_eq!(
            violations[0].to_string(),
            "crates/komrade_review/Cargo.toml:10: `[dev-dependencies]` names `serde_json` without \
             `workspace = true`; its version stands in `[workspace.dependencies]`"
        );
    }

    #[test]
    fn a_dependency_with_a_path_of_its_own_fails() {
        let manifest = FOLLOWING_THE_RULES.replace(
            "komrade-kernel.workspace = true",
            "komrade-kernel = { path = \"../komrade-kernel\" }",
        );

        assert_eq!(of_member(&member(), &manifest).len(), 1);
    }

    #[test]
    fn a_crate_that_is_no_member_fails() {
        let workspace = Workspace {
            root: PathBuf::from("/workspace"),
            members: vec![Member {
                dir: PathBuf::from("crates/komrade_review/komrade_review"),
                ..member()
            }],
        };
        let found = [
            PathBuf::from("crates/komrade_review/komrade_review"),
            PathBuf::from("crates/komrade_review/komrade_review_api"),
        ];

        let violations = unlisted(&found, &workspace);

        assert_eq!(
            violations,
            [RuleViolation::NotAMember {
                dir: PathBuf::from("crates/komrade_review/komrade_review_api")
            }]
        );
        assert_eq!(
            violations[0].to_string(),
            "crates/komrade_review/komrade_review_api holds a crate that is no member of the workspace; \
             `[workspace] members` names its group, or its directory"
        );
    }
}
