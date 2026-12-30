//! The crates of the workspace, as `cargo metadata` describes them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

/// The directory of the workspace's tooling, which is not product code: the checks themselves.
///
/// Its crate needs no row in `crates.md`, and it is the one exception to the rule that a directory carries the name
/// of its crate. `crates.md` places the checks in `xtask/`, where `cargo xtask` is the usual name for such tooling;
/// the crate in it is named [`TOOLING_CRATE`], and `crate-names` fails any other.
pub const TOOLING: &str = "xtask";

/// The one crate that the directory of the tooling holds.
pub const TOOLING_CRATE: &str = "komrade_checks";

/// The crates of the workspace, and the workspace crates each one depends on.
pub struct Workspace {
    /// The directory of the workspace's `Cargo.toml`.
    pub root: PathBuf,
    pub members: Vec<Member>,
}

/// One crate of the workspace.
pub struct Member {
    /// The package name: `komrade_review`.
    pub name: String,
    /// The directory of its `Cargo.toml`, relative to the workspace root: `crates/komrade_review/komrade_review`.
    pub dir: PathBuf,
    /// The workspace crates it needs to build, without its dev-dependencies.
    pub dependencies: BTreeSet<String>,
    /// The packages from outside the workspace that it names as a dependency, without its dev-dependencies.
    /// An optional one counts, and so does one for a single target.
    pub outside_dependencies: BTreeSet<String>,
    /// The packages that only its tests, examples and benchmarks need, from the workspace or from outside.
    pub dev_dependencies: BTreeSet<String>,
    /// The Rust edition it builds with: `2024`.
    pub edition: String,
    /// The modules it declares sans-IO in its manifest, each as a path from the crate root: `schedule`.
    ///
    /// The manifest lists them as `sans_io_modules` under `[package.metadata.komrade]`.
    pub sans_io_modules: Vec<String>,
    /// The features it declares as the ones that do IO: `ui`.
    ///
    /// The manifest lists them as `io_features` under `[package.metadata.komrade]`.
    pub io_features: Vec<String>,
    /// Its features, each with what it turns on, as the manifest writes it: `dep:gpui`, `serde/derive`.
    pub features: BTreeMap<String, Vec<String>>,
    /// The optional ones among what it builds with, from the workspace or from outside: the name of each package,
    /// with the name its manifest gives it, which is what a feature turns on.
    pub optional_dependencies: BTreeMap<String, String>,
    /// Whether it declares itself test support in its manifest: only the tests of a crate depend on it.
    ///
    /// The manifest says `test_support = true` under `[package.metadata.komrade]`.
    pub test_support: bool,
    /// The group it declares in its manifest, whose directory it lives in although its name does not start with the
    /// group's: `komrade_sessions` for `komrade_machine`.
    ///
    /// The manifest says `group = "komrade_sessions"` under `[package.metadata.komrade]`.
    pub group: Option<String>,
    /// The domain whose rules it holds, when it is a domain crate: `sessions` for `komrade_session` and
    /// `komrade_agents`.
    ///
    /// The manifest says `domain = "sessions"` under `[package.metadata.komrade]`.
    pub domain: Option<String>,
}

impl Member {
    /// Whether the crate is tooling rather than product code.
    pub fn is_tooling(&self) -> bool {
        self.dir == Path::new(TOOLING)
    }
}

impl Workspace {
    /// Asks cargo for the workspace that holds the current directory.
    pub fn load() -> Result<Self, WorkspaceError> {
        // `cargo run` names the cargo that started it, which need not be the one on the `PATH`.
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let output = Command::new(cargo)
            .args(["metadata", "--no-deps", "--format-version", "1"])
            .output()
            .map_err(|error| WorkspaceError::CargoDidNotStart {
                reason: error.to_string(),
            })?;
        if !output.status.success() {
            return Err(WorkspaceError::CargoFailed {
                reason: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            });
        }
        Self::from_metadata(&String::from_utf8_lossy(&output.stdout))
    }

    /// Reads the output of `cargo metadata --no-deps --format-version 1`.
    pub fn from_metadata(json: &str) -> Result<Self, WorkspaceError> {
        let metadata: Metadata =
            serde_json::from_str(json).map_err(|error| WorkspaceError::Unreadable {
                reason: error.to_string(),
            })?;
        let names: BTreeSet<&str> = metadata
            .packages
            .iter()
            .map(|package| package.name.as_str())
            .collect();
        let members = metadata
            .packages
            .iter()
            .map(|package| {
                let manifest_dir = package
                    .manifest_path
                    .parent()
                    .unwrap_or(&package.manifest_path);
                let dir = manifest_dir
                    .strip_prefix(&metadata.workspace_root)
                    .unwrap_or(manifest_dir);
                let (dev, built_with): (Vec<&Dependency>, Vec<&Dependency>) = package
                    .dependencies
                    .iter()
                    .partition(|dependency| dependency.kind.as_deref() == Some("dev"));
                let optional_dependencies = built_with
                    .iter()
                    .filter(|dependency| dependency.optional)
                    .map(|dependency| {
                        let key = dependency.rename.as_ref().unwrap_or(&dependency.name);
                        (dependency.name.clone(), key.clone())
                    })
                    .collect();
                let (dependencies, outside_dependencies) = built_with
                    .into_iter()
                    .map(|dependency| dependency.name.clone())
                    .partition(|name| names.contains(name.as_str()));
                let declared = package
                    .metadata
                    .as_ref()
                    .and_then(|metadata| metadata.komrade.as_ref());
                Member {
                    name: package.name.clone(),
                    dir: dir.to_path_buf(),
                    dependencies,
                    outside_dependencies,
                    dev_dependencies: dev
                        .into_iter()
                        .map(|dependency| dependency.name.clone())
                        .collect(),
                    edition: package.edition.clone(),
                    sans_io_modules: declared
                        .map_or_else(Vec::new, |declared| declared.sans_io_modules.clone()),
                    io_features: declared
                        .map_or_else(Vec::new, |declared| declared.io_features.clone()),
                    features: package.features.clone(),
                    optional_dependencies,
                    test_support: declared.is_some_and(|declared| declared.test_support),
                    group: declared.and_then(|declared| declared.group.clone()),
                    domain: declared.and_then(|declared| declared.domain.clone()),
                }
            })
            .collect();
        Ok(Workspace {
            root: metadata.workspace_root,
            members,
        })
    }
}

/// What `cargo metadata` prints, as far as the checks read it.
#[derive(Deserialize)]
struct Metadata {
    workspace_root: PathBuf,
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    manifest_path: PathBuf,
    edition: String,
    dependencies: Vec<Dependency>,
    #[serde(default)]
    features: BTreeMap<String, Vec<String>>,
    /// The `[package.metadata]` table of the manifest, which cargo leaves to tools.
    metadata: Option<PackageMetadata>,
}

/// The tables of `[package.metadata]`, of which the checks read their own.
#[derive(Deserialize)]
struct PackageMetadata {
    komrade: Option<Declared>,
}

/// What a crate declares to the checks, under `[package.metadata.komrade]`.
/// A key that the checks do not know is a slip, and fails, so that a declaration never goes unread.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Declared {
    #[serde(default)]
    sans_io_modules: Vec<String>,
    #[serde(default)]
    io_features: Vec<String>,
    #[serde(default)]
    test_support: bool,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    domain: Option<String>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
    /// `None` for a normal dependency, `"dev"` or `"build"` otherwise.
    kind: Option<String>,
    /// The name the manifest gives it, when that is another one than the name of its package.
    #[serde(default)]
    rename: Option<String>,
    #[serde(default)]
    optional: bool,
}

/// Why the checks could not learn what the workspace holds.
#[derive(Debug, PartialEq, thiserror::Error)]
pub enum WorkspaceError {
    #[error("`cargo metadata` did not start: {reason}")]
    CargoDidNotStart { reason: String },
    #[error("`cargo metadata` failed: {reason}")]
    CargoFailed { reason: String },
    #[error("`cargo metadata` printed what the checks cannot read: {reason}")]
    Unreadable { reason: String },
}

#[cfg(test)]
impl Workspace {
    /// A workspace in `/repo` that holds `members`, for the tests of the checks.
    pub fn of(members: Vec<Member>) -> Workspace {
        Workspace {
            root: PathBuf::from("/repo"),
            members,
        }
    }
}

#[cfg(test)]
impl Member {
    /// A crate in `crates/<name>` that depends on nothing and declares nothing, for the tests of the checks.
    pub fn alone(name: &str) -> Member {
        Member {
            name: name.to_owned(),
            dir: PathBuf::from("crates").join(name),
            dependencies: BTreeSet::new(),
            outside_dependencies: BTreeSet::new(),
            dev_dependencies: BTreeSet::new(),
            edition: "2024".to_owned(),
            sans_io_modules: Vec::new(),
            io_features: Vec::new(),
            features: BTreeMap::new(),
            optional_dependencies: BTreeMap::new(),
            test_support: false,
            group: None,
            domain: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const METADATA: &str = r#"{
        "workspace_root": "/repo",
        "packages": [
            {
                "name": "komrade_kernel",
                "manifest_path": "/repo/crates/komrade_kernel/Cargo.toml",
                "edition": "2024",
                "metadata": null,
                "dependencies": [
                    { "name": "serde", "kind": null },
                    { "name": "serde_json", "kind": "dev" }
                ]
            },
            {
                "name": "komrade_review",
                "manifest_path": "/repo/crates/komrade_review/komrade_review/Cargo.toml",
                "edition": "2021",
                "metadata": { "komrade": { "domain": "review" } },
                "dependencies": [
                    { "name": "komrade_kernel", "kind": null },
                    { "name": "komrade_review_diff", "kind": "build" },
                    { "name": "komrade_review_api", "kind": "dev" },
                    { "name": "serde", "kind": null }
                ]
            },
            {
                "name": "komrade_review_diff",
                "manifest_path": "/repo/crates/komrade_review/komrade_review_diff/Cargo.toml",
                "edition": "2024",
                "dependencies": []
            },
            {
                "name": "komrade_review_conformance",
                "manifest_path": "/repo/crates/komrade_review/komrade_review_conformance/Cargo.toml",
                "edition": "2024",
                "metadata": { "komrade": { "test_support": true } },
                "dependencies": []
            },
            {
                "name": "komrade_review_feed_poll",
                "manifest_path": "/repo/crates/komrade_review/komrade_review_feed_poll/Cargo.toml",
                "edition": "2024",
                "metadata": { "komrade": { "sans_io_modules": ["schedule", "schedule::wait"] }, "docs": { "rs": {} } },
                "dependencies": []
            },
            {
                "name": "komrade_machine",
                "manifest_path": "/repo/crates/komrade_sessions/komrade_machine/Cargo.toml",
                "edition": "2024",
                "metadata": { "komrade": { "group": "komrade_sessions" } },
                "dependencies": []
            },
            {
                "name": "komrade_hq_inbox",
                "manifest_path": "/repo/crates/komrade_hq/komrade_hq_inbox/Cargo.toml",
                "edition": "2024",
                "metadata": { "komrade": { "io_features": ["ui"] } },
                "features": { "ui": ["dep:gpui", "dep:komrade_review_diff"] },
                "dependencies": [
                    { "name": "gpui-pre", "kind": null, "rename": "gpui", "optional": true },
                    { "name": "komrade_review_diff", "kind": null, "rename": null, "optional": true },
                    { "name": "komrade_kernel", "kind": null, "rename": null, "optional": false }
                ]
            }
        ]
    }"#;

    #[test]
    fn a_member_lives_in_a_directory_relative_to_the_root() {
        let workspace = Workspace::from_metadata(METADATA).unwrap();

        assert_eq!(workspace.root, PathBuf::from("/repo"));
        assert_eq!(
            workspace.members[0].dir,
            PathBuf::from("crates/komrade_kernel")
        );
        assert_eq!(
            workspace.members[1].dir,
            PathBuf::from("crates/komrade_review/komrade_review")
        );
    }

    #[test]
    fn a_member_depends_on_the_workspace_crates_it_builds_with() {
        let workspace = Workspace::from_metadata(METADATA).unwrap();

        let review = &workspace.members[1];
        assert_eq!(review.name, "komrade_review");
        assert_eq!(
            review.dependencies,
            BTreeSet::from([
                "komrade_kernel".to_owned(),
                "komrade_review_diff".to_owned()
            ])
        );
        assert_eq!(
            review.outside_dependencies,
            BTreeSet::from(["serde".to_owned()])
        );
    }

    #[test]
    fn a_member_names_the_packages_that_only_its_tests_need() {
        let workspace = Workspace::from_metadata(METADATA).unwrap();

        assert_eq!(
            workspace.members[0].dev_dependencies,
            BTreeSet::from(["serde_json".to_owned()])
        );
        assert_eq!(
            workspace.members[1].dev_dependencies,
            BTreeSet::from(["komrade_review_api".to_owned()])
        );
    }

    #[test]
    fn a_member_has_an_edition() {
        let workspace = Workspace::from_metadata(METADATA).unwrap();

        assert_eq!(workspace.members[0].edition, "2024");
        assert_eq!(workspace.members[1].edition, "2021");
    }

    #[test]
    fn a_member_declares_its_sans_io_modules_in_its_manifest() {
        let workspace = Workspace::from_metadata(METADATA).unwrap();

        assert_eq!(workspace.members[0].sans_io_modules, [""; 0]);
        assert_eq!(
            workspace.members[4].sans_io_modules,
            ["schedule", "schedule::wait"]
        );
    }

    #[test]
    fn a_member_declares_its_io_features_and_names_what_each_feature_turns_on() {
        let workspace = Workspace::from_metadata(METADATA).unwrap();

        let inbox = &workspace.members[6];
        assert_eq!(inbox.io_features, ["ui"]);
        assert_eq!(
            inbox.features,
            BTreeMap::from([(
                "ui".to_owned(),
                vec!["dep:gpui".to_owned(), "dep:komrade_review_diff".to_owned()]
            )])
        );
        assert_eq!(
            inbox.optional_dependencies,
            BTreeMap::from([
                ("gpui-pre".to_owned(), "gpui".to_owned()),
                (
                    "komrade_review_diff".to_owned(),
                    "komrade_review_diff".to_owned()
                ),
            ])
        );
        assert_eq!(workspace.members[0].io_features, [""; 0]);
    }

    #[test]
    fn a_member_declares_itself_test_support_in_its_manifest() {
        let workspace = Workspace::from_metadata(METADATA).unwrap();

        let declared: Vec<&str> = workspace
            .members
            .iter()
            .filter(|member| member.test_support)
            .map(|member| member.name.as_str())
            .collect();
        assert_eq!(declared, ["komrade_review_conformance"]);
    }

    #[test]
    fn a_member_declares_its_group_in_its_manifest() {
        let workspace = Workspace::from_metadata(METADATA).unwrap();

        assert_eq!(
            workspace.members[5].group.as_deref(),
            Some("komrade_sessions")
        );
        assert_eq!(workspace.members[0].group, None);
    }

    #[test]
    fn a_member_declares_its_domain_in_its_manifest() {
        let workspace = Workspace::from_metadata(METADATA).unwrap();

        assert_eq!(workspace.members[1].domain.as_deref(), Some("review"));
        assert_eq!(workspace.members[0].domain, None);
    }

    #[test]
    fn a_declaration_that_the_checks_do_not_know_is_unreadable() {
        let json = METADATA.replace("sans_io_modules", "sans_io_module");

        let error = Workspace::from_metadata(&json).err().unwrap();

        assert!(matches!(error, WorkspaceError::Unreadable { .. }));
    }

    #[test]
    fn a_domain_that_is_no_text_is_unreadable() {
        let json = METADATA.replace(r#""domain": "review""#, r#""domain": ["review"]"#);

        let error = Workspace::from_metadata(&json).err().unwrap();

        assert!(matches!(error, WorkspaceError::Unreadable { .. }));
    }

    #[test]
    fn json_without_packages_is_unreadable() {
        let error = Workspace::from_metadata(r#"{ "workspace_root": "/repo" }"#)
            .err()
            .unwrap();

        assert!(matches!(error, WorkspaceError::Unreadable { .. }));
    }
}
