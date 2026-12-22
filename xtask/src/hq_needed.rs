//! Whether a change touches something that komrade HQ uses, which is no check: the job `hq` of CI, on macOS, runs
//! only then.
//!
//! `cargo xtask hq-needed <base> --package <crate>...` compares `HEAD` with the commit `<base>`, prints `true` or
//! `false`, and says why on the standard error. The crates it is handed are the ones that the job lints and tests:
//! `just hq-needed` hands it those of `just hq-checks`.
//!
//! What those crates use comes from cargo: the workspace crates they build with, for any system and with any feature,
//! and those that their own tests need. A changed file counts as follows:
//!
//! - **The rule itself**, the files of [`RULE`]: it needs the job, so a mistake in the rule cannot skip the job on the
//!   change that makes it.
//! - **In a crate of the workspace**: it needs the job when the app uses that crate.
//! - **`Cargo.lock`**: it needs the job when a package that the app uses is another one than before.
//! - **The root `Cargo.toml`**: it needs the job, unless it differs in nothing but its members and its entries for
//!   dependencies that no crate of the app names.
//! - **Documentation**, `docs/` and Markdown outside every crate: it does not need the job.
//! - **Anything else**, such as the toolchain, a workflow or the justfile: it needs the job.
//!
//! When it cannot tell, because git or cargo failed or `<base>` is not there, the answer is `true`.
//!
//! What it does not catch: a crate of the app that reads a file of a crate that it does not depend on, or of `docs/`.

use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;
use std::process::Command;

use serde::Deserialize;

use crate::workspace::{Workspace, WorkspaceError};

/// The word that asks for the answer on the command line.
const TASK: &str = "hq-needed";

/// The argument that names a crate that the job lints or tests.
const PACKAGE: &str = "--package";

/// The versions that cargo locked, relative to the workspace root.
const LOCK: &str = "Cargo.lock";

/// The manifest of the workspace, relative to its root.
const MANIFEST: &str = "Cargo.toml";

/// The files that decide the answer, relative to the workspace root. A test holds that they are there.
///
/// The rest of `xtask/` does not count: the lists of its checks change with the crates of the workspace.
const RULE: [&str; 3] = [
    "xtask/src/hq_needed.rs",
    "xtask/src/main.rs",
    "xtask/src/workspace.rs",
];

/// The question whether the job `hq` has to run.
#[derive(Debug, PartialEq)]
pub struct HqNeeded {
    /// The commit that `HEAD` is compared with, as git reads it: `HEAD^1`.
    base: String,
    /// The crates that the job lints and tests.
    packages: BTreeSet<String>,
}

/// Why the arguments ask no question that has an answer.
#[derive(Debug, PartialEq, thiserror::Error)]
pub enum HqNeededUsageError {
    #[error("`{TASK}` needs the commit to compare with")]
    NoBase,
    #[error("`{TASK}` needs a `{PACKAGE} <crate>`")]
    NoPackage,
    #[error("`{TASK}` takes a commit and `{PACKAGE} <crate>`, not `{argument}`")]
    UnknownArgument { argument: String },
}

impl HqNeeded {
    /// The question that the arguments ask, `None` when the first is another word, or why they are wrong.
    pub fn parse(arguments: &[String]) -> Option<Result<Self, HqNeededUsageError>> {
        let (task, rest) = arguments.split_first()?;
        (task == TASK).then(|| Self::question(rest))
    }

    fn question(arguments: &[String]) -> Result<Self, HqNeededUsageError> {
        let (base, rest) = arguments
            .split_first()
            .filter(|(base, _)| !base.is_empty() && !base.starts_with('-'))
            .ok_or(HqNeededUsageError::NoBase)?;
        let mut packages = BTreeSet::new();
        let mut rest = rest.iter();
        while let Some(argument) = rest.next() {
            if argument != PACKAGE {
                return Err(HqNeededUsageError::UnknownArgument {
                    argument: argument.clone(),
                });
            }
            packages.insert(rest.next().ok_or(HqNeededUsageError::NoPackage)?.clone());
        }
        if packages.is_empty() {
            return Err(HqNeededUsageError::NoPackage);
        }
        Ok(Self {
            base: base.clone(),
            packages,
        })
    }

    /// Prints the answer for the workspace that holds the current directory.
    pub fn run(&self) {
        let reasons = self
            .reasons()
            .unwrap_or_else(|error| vec![Reason::Undecided { error }]);
        if reasons.is_empty() {
            eprintln!("komrade HQ uses nothing that changed");
        }
        for reason in &reasons {
            eprintln!("{reason}");
        }
        println!("{}", !reasons.is_empty());
    }

    fn reasons(&self) -> Result<Vec<Reason>, UndecidedError> {
        let workspace = Workspace::load().map_err(|error| UndecidedError::Workspace { error })?;
        let change = Change::since(&workspace.root, &self.base)?;
        reasons(&workspace, &self.packages, &change)
    }
}

/// What `HEAD` changes.
struct Change {
    /// The files that are other ones than before, that are new or that are gone, relative to the workspace root.
    /// A file that moved is both the one that is gone and the one that is new.
    files: Vec<String>,
    lock: Versions,
    manifest: Versions,
}

/// The text of a file at the commit that `HEAD` is compared with, and at `HEAD`.
struct Versions {
    before: String,
    after: String,
}

impl Versions {
    fn of(root: &Path, base: &str, file: &str) -> Result<Self, UndecidedError> {
        Ok(Self {
            before: git(root, &["show", &format!("{base}:{file}")])?,
            after: git(root, &["show", &format!("HEAD:{file}")])?,
        })
    }
}

impl Change {
    /// What `HEAD` changes since the commit `base`.
    fn since(root: &Path, base: &str) -> Result<Self, UndecidedError> {
        let files = git(
            root,
            &[
                "diff",
                "--name-only",
                "--no-renames",
                "-z",
                base,
                "HEAD",
                "--",
            ],
        )?;
        Ok(Self {
            files: files
                .split('\0')
                .filter(|file| !file.is_empty())
                .map(str::to_owned)
                .collect(),
            lock: Versions::of(root, base, LOCK)?,
            manifest: Versions::of(root, base, MANIFEST)?,
        })
    }
}

/// What git prints.
fn git(root: &Path, arguments: &[&str]) -> Result<String, UndecidedError> {
    let output = Command::new("git")
        .current_dir(root)
        .args(arguments)
        .output()
        .map_err(|error| UndecidedError::GitDidNotStart {
            reason: error.to_string(),
        })?;
    if !output.status.success() {
        return Err(UndecidedError::GitFailed {
            command: arguments.join(" "),
            reason: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Every reason why `change` needs the job that lints and tests `packages`; none when it does not.
fn reasons(
    workspace: &Workspace,
    packages: &BTreeSet<String>,
    change: &Change,
) -> Result<Vec<Reason>, UndecidedError> {
    let used = used_crates(workspace, packages)?;
    let mut reasons = Vec::new();
    for file in &change.files {
        if RULE.contains(&file.as_str()) {
            reasons.push(Reason::Rule { file: file.clone() });
            continue;
        }
        let holder = workspace
            .members
            .iter()
            .find(|member| Path::new(file).starts_with(&member.dir));
        if let Some(member) = holder {
            if used.contains(member.name.as_str()) {
                reasons.push(Reason::UsedCrate {
                    file: file.clone(),
                    name: member.name.clone(),
                });
            }
        } else if file == LOCK {
            let before = locked(&change.lock.before, &used)?;
            let after = locked(&change.lock.after, &used)?;
            let names: BTreeSet<String> = before
                .symmetric_difference(&after)
                .map(|package| package.name.clone())
                .collect();
            if !names.is_empty() {
                reasons.push(Reason::UsedPackages { names });
            }
        } else if file == MANIFEST {
            let named = named_dependencies(workspace, &used);
            if reaching(&change.manifest.before, &named)?
                != reaching(&change.manifest.after, &named)?
            {
                reasons.push(Reason::RootManifest);
            }
        } else if !is_documentation(file) {
            reasons.push(Reason::OutsideCrates { file: file.clone() });
        }
    }
    Ok(reasons)
}

/// Whether a file that no crate holds is documentation.
fn is_documentation(file: &str) -> bool {
    file.starts_with("docs/") || file.ends_with(".md")
}

/// The crates of the workspace that linting and testing `packages` builds: they, what their tests need, and what any
/// of those builds with.
fn used_crates<'a>(
    workspace: &'a Workspace,
    packages: &'a BTreeSet<String>,
) -> Result<BTreeSet<&'a str>, UndecidedError> {
    let member = |name: &str| workspace.members.iter().find(|member| member.name == name);
    let mut waiting: Vec<&str> = Vec::new();
    for package in packages {
        let tested = member(package).ok_or_else(|| UndecidedError::NoSuchCrate {
            name: package.clone(),
        })?;
        waiting.push(&tested.name);
        waiting.extend(tested.dev_dependencies.iter().map(String::as_str));
    }
    let mut used = BTreeSet::new();
    while let Some(name) = waiting.pop() {
        // A package from outside the workspace is in `Cargo.lock`, and in no directory here.
        if let Some(member) = member(name)
            && used.insert(member.name.as_str())
        {
            waiting.extend(member.dependencies.iter().map(String::as_str));
        }
    }
    Ok(used)
}

/// The packages that the manifests of `crates` name as a dependency, from the workspace or from outside.
fn named_dependencies<'a>(workspace: &'a Workspace, crates: &BTreeSet<&str>) -> BTreeSet<&'a str> {
    workspace
        .members
        .iter()
        .filter(|member| crates.contains(member.name.as_str()))
        .flat_map(|member| {
            member
                .dependencies
                .iter()
                .chain(&member.outside_dependencies)
                .chain(&member.dev_dependencies)
        })
        .map(String::as_str)
        .collect()
}

/// The root manifest without what cannot reach crates that name the packages `named` alone: the list of the members,
/// and the shared dependencies on other packages.
///
/// A shared dependency holds for the crates that name it, and all else in the manifest for every crate.
fn reaching(manifest: &str, named: &BTreeSet<&str>) -> Result<toml::Table, UndecidedError> {
    let mut manifest: toml::Table =
        toml::from_str(manifest).map_err(|error| UndecidedError::NotAManifest {
            reason: error.to_string(),
        })?;
    if let Some(workspace) = manifest
        .get_mut("workspace")
        .and_then(toml::Value::as_table_mut)
    {
        workspace.remove("members");
        if let Some(dependencies) = workspace
            .get_mut("dependencies")
            .and_then(toml::Value::as_table_mut)
        {
            dependencies.retain(|key, dependency| {
                let package = dependency.get("package").and_then(toml::Value::as_str);
                named.contains(package.unwrap_or(key))
            });
        }
    }
    Ok(manifest)
}

/// The part of `Cargo.lock` that the answer reads.
#[derive(Deserialize)]
struct Lock {
    package: Vec<LockedPackage>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
struct LockedPackage {
    name: String,
    version: String,
    source: Option<String>,
    checksum: Option<String>,
    /// Each as `name`, or as `name version` when the lock holds several versions of it.
    #[serde(default)]
    dependencies: Vec<String>,
}

/// The packages of a `Cargo.lock` that `crates` use, and they themselves.
///
/// The lock does not tell what only tests need, or one system, so there are more of them than the job builds.
fn locked(lock: &str, crates: &BTreeSet<&str>) -> Result<BTreeSet<LockedPackage>, UndecidedError> {
    let lock: Lock = toml::from_str(lock).map_err(|error| UndecidedError::NotALock {
        reason: error.to_string(),
    })?;
    let mut used = BTreeSet::new();
    let mut waiting: Vec<&str> = crates.iter().copied().collect();
    while let Some(dependency) = waiting.pop() {
        let mut words = dependency.split(' ');
        let name = words.next().unwrap_or_default();
        let version = words.next();
        for package in &lock.package {
            if package.name == name
                && version.is_none_or(|version| package.version == version)
                && used.insert(package.clone())
            {
                waiting.extend(package.dependencies.iter().map(String::as_str));
            }
        }
    }
    Ok(used)
}

/// Why the job has to run.
#[derive(Debug, PartialEq)]
enum Reason {
    /// The file decides whether the job runs.
    Rule { file: String },
    /// The file is in a crate that the app uses.
    UsedCrate { file: String, name: String },
    /// These packages, which the app uses, are other ones in `Cargo.lock`.
    UsedPackages { names: BTreeSet<String> },
    /// The root manifest differs in a dependency that a crate of the app names, or in what holds for every crate.
    RootManifest,
    /// The file is in no crate, and is no documentation.
    OutsideCrates { file: String },
    /// There is no telling what the change touches.
    Undecided { error: UndecidedError },
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rule { file } => write!(f, "{file}: it decides whether the job runs"),
            Self::UsedCrate { file, name } => write!(f, "{file}: komrade HQ uses `{name}`"),
            Self::UsedPackages { names } => {
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                write!(f, "{LOCK}: komrade HQ uses {}", names.join(", "))
            }
            Self::RootManifest => write!(
                f,
                "{MANIFEST}: it differs in a dependency that komrade HQ names, or for every crate"
            ),
            Self::OutsideCrates { file } => {
                write!(f, "{file}: it is in no crate, and may be for all of them")
            }
            Self::Undecided { error } => write!(f, "it runs to be sure: {error}"),
        }
    }
}

/// Why there is no telling what a change touches.
#[derive(Debug, PartialEq, thiserror::Error)]
enum UndecidedError {
    #[error("{error}")]
    Workspace { error: WorkspaceError },
    #[error("the workspace has no crate `{name}`")]
    NoSuchCrate { name: String },
    #[error("git cannot be started: {reason}")]
    GitDidNotStart { reason: String },
    #[error("`git {command}` failed: {reason}")]
    GitFailed { command: String, reason: String },
    #[error("{LOCK} cannot be read: {reason}")]
    NotALock { reason: String },
    #[error("{MANIFEST} cannot be read: {reason}")]
    NotAManifest { reason: String },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Member;

    const LOCK_BEFORE: &str = r#"
version = 4

[[package]]
name = "gpui"
version = "1.0.0"
dependencies = ["syn 2.0.0"]

[[package]]
name = "komrade_hq"
version = "0.1.0"
dependencies = ["gpui", "komrade_kernel"]

[[package]]
name = "komrade_kernel"
version = "0.1.0"

[[package]]
name = "komrade_tmux"
version = "0.1.0"
dependencies = ["syn 1.0.0"]

[[package]]
name = "syn"
version = "1.0.0"
checksum = "one"

[[package]]
name = "syn"
version = "2.0.0"
checksum = "two"
"#;

    const MANIFEST_BEFORE: &str = r#"
[workspace]
members = ["komrade_hq", "crates/*"]
resolver = "2"

[workspace.package]
edition = "2024"

[workspace.dependencies]
gpui = { package = "gpui-pre", version = "1" }
komrade_kernel = { path = "crates/komrade_kernel" }
komrade_tmux = { path = "crates/komrade_tmux" }
ratatui = "0.30"
tempfile = "3"

[profile.dev]
opt-level = 1
"#;

    fn names(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|&name| name.to_owned()).collect()
    }

    fn arguments(words: &[&str]) -> Vec<String> {
        words.iter().map(|&word| word.to_owned()).collect()
    }

    /// `komrade_hq` builds with `komrade_kernel` and tests with `komrade_server`, which builds with `komrade_wire` and
    /// tests with `komrade_fake`. Nothing of it uses `komrade_tmux`.
    fn workspace() -> Workspace {
        Workspace::of(vec![
            Member {
                dependencies: names(&["komrade_kernel"]),
                outside_dependencies: names(&["gpui-pre"]),
                dev_dependencies: names(&["komrade_server", "tempfile"]),
                dir: "komrade_hq".into(),
                ..Member::alone("komrade_hq")
            },
            Member {
                dependencies: names(&["komrade_wire"]),
                dev_dependencies: names(&["komrade_fake"]),
                ..Member::alone("komrade_server")
            },
            Member::alone("komrade_kernel"),
            Member::alone("komrade_wire"),
            Member::alone("komrade_fake"),
            Member::alone("komrade_tmux"),
            Member {
                dir: "xtask".into(),
                ..Member::alone("komrade_checks")
            },
        ])
    }

    fn reasons_for(files: &[&str], lock_after: &str) -> Result<Vec<Reason>, UndecidedError> {
        reasons_between(files, lock_after, MANIFEST_BEFORE)
    }

    fn reasons_between(
        files: &[&str],
        lock_after: &str,
        manifest_after: &str,
    ) -> Result<Vec<Reason>, UndecidedError> {
        let versions = |before: &str, after: &str| Versions {
            before: before.to_owned(),
            after: after.to_owned(),
        };
        let change = Change {
            files: arguments(files),
            lock: versions(LOCK_BEFORE, lock_after),
            manifest: versions(MANIFEST_BEFORE, manifest_after),
        };
        reasons(&workspace(), &names(&["komrade_hq"]), &change)
    }

    /// The reasons for a root manifest in which `new` takes the place of `old`.
    fn reasons_for_manifest(old: &str, new: &str) -> Result<Vec<Reason>, UndecidedError> {
        assert!(MANIFEST_BEFORE.contains(old), "{old}");
        reasons_between(&[MANIFEST], LOCK_BEFORE, &MANIFEST_BEFORE.replace(old, new))
    }

    #[test]
    fn the_app_uses_what_it_builds_with_and_what_its_own_tests_need() {
        let workspace = workspace();
        let packages = names(&["komrade_hq"]);

        let used = used_crates(&workspace, &packages).unwrap();

        assert_eq!(
            used,
            BTreeSet::from([
                "komrade_hq",
                "komrade_kernel",
                "komrade_server",
                "komrade_wire"
            ])
        );
    }

    #[test]
    fn a_file_of_a_crate_that_the_app_uses_needs_the_job() {
        let file = "crates/komrade_wire/README.md";

        assert_eq!(
            reasons_for(&[file], LOCK_BEFORE).unwrap(),
            [Reason::UsedCrate {
                file: file.to_owned(),
                name: "komrade_wire".to_owned()
            }]
        );
    }

    #[test]
    fn other_crates_and_documentation_do_not_need_the_job() {
        let files = [
            "crates/komrade_tmux/src/lib.rs",
            "crates/komrade_fake/Cargo.toml",
            "xtask/src/let_off.rs",
            "docs/specs/plan.md",
            "docs/specs/mockup.html",
            "AGENTS.md",
        ];

        assert_eq!(reasons_for(&files, LOCK_BEFORE).unwrap(), []);
    }

    #[test]
    fn a_change_to_the_rule_itself_needs_the_job() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();

        for file in RULE {
            assert!(root.join(file).is_file(), "{file} moved: name it in RULE");
            assert_eq!(
                reasons_for(&[file], LOCK_BEFORE).unwrap(),
                [Reason::Rule {
                    file: file.to_owned()
                }]
            );
        }
    }

    #[test]
    fn a_file_that_no_crate_holds_needs_the_job() {
        for file in [
            "rust-toolchain.toml",
            ".cargo/config.toml",
            ".github/workflows/ci.yml",
            "justfile",
            "clippy.toml",
            // A crate that is gone.
            "crates/komrade_tmux_layout/src/lib.rs",
        ] {
            assert_eq!(
                reasons_for(&[file], LOCK_BEFORE).unwrap(),
                [Reason::OutsideCrates {
                    file: file.to_owned()
                }]
            );
        }
    }

    #[test]
    fn a_locked_package_needs_the_job_when_the_app_uses_it() {
        let other = LOCK_BEFORE.replace(r#"checksum = "one""#, r#"checksum = "three""#);
        let used = LOCK_BEFORE.replace(r#"checksum = "two""#, r#"checksum = "three""#);

        assert_eq!(reasons_for(&[LOCK], &other).unwrap(), []);
        assert_eq!(
            reasons_for(&[LOCK], &used).unwrap(),
            [Reason::UsedPackages {
                names: names(&["syn"])
            }]
        );
    }

    #[test]
    fn a_lock_that_cannot_be_read_is_undecided() {
        assert!(matches!(
            reasons_for(&[LOCK], "<<<<<<<"),
            Err(UndecidedError::NotALock { .. })
        ));
    }

    #[test]
    fn members_and_dependencies_that_the_app_does_not_name_do_not_need_the_job() {
        for (old, new) in [
            (r#""crates/*""#, r#""crates/*", "crates/komrade_new/*""#),
            ("[profile.dev]", "# A comment\n[profile.dev]"),
            ("ratatui = \"0.30\"\n", ""),
            (
                "ratatui = \"0.30\"",
                "ratatui = \"0.31\"\nkomrade_new = { path = \"crates/komrade_new\" }",
            ),
        ] {
            assert_eq!(reasons_for_manifest(old, new).unwrap(), [], "{new}");
        }
    }

    #[test]
    fn a_dependency_that_the_app_names_needs_the_job() {
        for (old, new) in [
            // Its name in the manifest is another one than that of its package.
            (r#"version = "1""#, r#"version = "1", features = ["x"]"#),
            (r#"package = "gpui-pre""#, r#"package = "gpui-next""#),
            ("crates/komrade_kernel", "crates/komrade_core"),
            // Only its tests name it.
            (r#"tempfile = "3""#, r#"tempfile = "4""#),
        ] {
            assert_eq!(
                reasons_for_manifest(old, new).unwrap(),
                [Reason::RootManifest],
                "{new}"
            );
        }
    }

    #[test]
    fn what_holds_for_every_crate_needs_the_job() {
        for (old, new) in [
            (r#"resolver = "2""#, r#"resolver = "3""#),
            (r#"edition = "2024""#, r#"edition = "2027""#),
            ("opt-level = 1", "opt-level = 0"),
            (
                "[profile.dev]",
                "[workspace.lints.clippy]\nall = \"deny\"\n[profile.dev]",
            ),
            (
                "[profile.dev]",
                "[patch.crates-io]\nratatui = { path = \"x\" }\n[profile.dev]",
            ),
        ] {
            assert_eq!(
                reasons_for_manifest(old, new).unwrap(),
                [Reason::RootManifest],
                "{new}"
            );
        }
    }

    #[test]
    fn a_root_manifest_that_cannot_be_read_is_undecided() {
        assert!(matches!(
            reasons_for_manifest("[workspace]", "<<<<<<<"),
            Err(UndecidedError::NotAManifest { .. })
        ));
    }

    #[test]
    fn a_crate_that_is_not_there_is_undecided() {
        let workspace = workspace();

        assert_eq!(
            used_crates(&workspace, &names(&["komrade_app"])),
            Err(UndecidedError::NoSuchCrate {
                name: "komrade_app".to_owned()
            })
        );
    }

    #[test]
    fn a_commit_that_is_not_there_is_undecided() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));

        // GitHub names it as the commit before the first push of a branch.
        let change = Change::since(root, "0000000000000000000000000000000000000000");

        assert!(matches!(change, Err(UndecidedError::GitFailed { .. })));
    }

    #[test]
    fn the_arguments_name_the_commit_and_the_crates() {
        assert_eq!(HqNeeded::parse(&arguments(&["sans-io"])), None);
        assert_eq!(
            HqNeeded::parse(&arguments(&[TASK, "HEAD^1", PACKAGE, "a", PACKAGE, "b"])),
            Some(Ok(HqNeeded {
                base: "HEAD^1".to_owned(),
                packages: names(&["a", "b"])
            }))
        );
        for (wrong, error) in [
            (&[TASK][..], HqNeededUsageError::NoBase),
            (&[TASK, "", PACKAGE, "a"], HqNeededUsageError::NoBase),
            (&[TASK, PACKAGE, "a"], HqNeededUsageError::NoBase),
            (&[TASK, "HEAD^1"], HqNeededUsageError::NoPackage),
            (&[TASK, "HEAD^1", PACKAGE], HqNeededUsageError::NoPackage),
            (
                &[TASK, "HEAD^1", "a"],
                HqNeededUsageError::UnknownArgument {
                    argument: "a".to_owned(),
                },
            ),
        ] {
            assert_eq!(HqNeeded::parse(&arguments(wrong)), Some(Err(error)));
        }
    }
}
