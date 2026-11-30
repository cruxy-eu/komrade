//! The workspace's own checks: rules of `crates.md` that the compiler and clippy cannot see.
//!
//! `cargo xtask [check ...]` runs the named checks, or every check without a name.
//! It prints one line per violation, and fails when it finds one.
//!
//! `cargo xtask --list` runs no check.
//! It prints every check as a JSON array of `{"name": …, "title": …}`, from which CI makes a job per check.

mod ci_parity;
mod crate_layout;
mod crate_names;
mod manifest;
mod sans_io;
mod source;
mod table;
mod workspace;
mod workspace_rules;

use std::error::Error;
use std::process::ExitCode;

use exn::{Exn, Result, ResultExt};

use crate::crate_layout::CrateLayout;
use crate::workspace::Workspace;

/// The argument that asks for the list of checks, instead of a check.
const LIST: &str = "--list";

/// One check, by the name it has on the command line.
#[derive(Clone, Copy)]
enum Check {
    /// Every crate builds with edition 2024, takes its dependencies from the workspace, and leaves `async-trait` out,
    /// and every crate under `crates/` is a member.
    WorkspaceRules,
    /// Every new crate name starts with `komrade_`, and its directory carries it.
    CrateNames,
    /// Sans-IO code is not async, and reaches no runtime, socket, file, process, thread, clock or randomness.
    SansIo,
    /// Every new crate depends on what its row in `crates.md` lists.
    Dependencies,
    /// CI runs every check and every recipe of `just ci`, and each of its jobs blocks a merge.
    CiParity,
}

impl Check {
    const ALL: [Check; 5] = [
        Check::WorkspaceRules,
        Check::CrateNames,
        Check::SansIo,
        Check::Dependencies,
        Check::CiParity,
    ];

    fn name(self) -> &'static str {
        match self {
            Check::WorkspaceRules => "workspace-rules",
            Check::CrateNames => "crate-names",
            Check::SansIo => "sans-io",
            Check::Dependencies => "dependencies",
            Check::CiParity => "ci-parity",
        }
    }

    /// What the check holds the workspace to, short enough for the name of a CI job.
    fn title(self) -> &'static str {
        match self {
            Check::WorkspaceRules => "edition 2024, workspace dependencies, every crate a member",
            Check::CrateNames => "new crate names start with komrade_",
            Check::SansIo => "sans-IO code does no IO",
            Check::Dependencies => "every new crate depends on what its row lists",
            Check::CiParity => "CI runs every check and recipe of just ci",
        }
    }

    fn named(name: &str) -> Option<Check> {
        Check::ALL.into_iter().find(|check| check.name() == name)
    }

    /// The violations it finds, one line each, or why it could not look.
    fn run(self, workspace: &Workspace) -> Result<Vec<String>, CheckError> {
        let could_not_look = || CheckError { check: self.name() };
        match self {
            Check::WorkspaceRules => {
                let violations = workspace_rules::violations(workspace).or_raise(could_not_look)?;
                Ok(lines(&violations))
            }
            Check::CrateNames => Ok(lines(&crate_names::violations(workspace))),
            Check::SansIo => {
                let layout = CrateLayout::load(&workspace.root).or_raise(could_not_look)?;
                let violations =
                    sans_io::violations(&layout, workspace).or_raise(could_not_look)?;
                Ok(lines(&violations))
            }
            Check::Dependencies => {
                let layout = CrateLayout::load(&workspace.root).or_raise(could_not_look)?;
                Ok(lines(&layout.violations(workspace)))
            }
            Check::CiParity => {
                let checks = Check::ALL.map(Check::name);
                let violations =
                    ci_parity::violations(&workspace.root, &checks).or_raise(could_not_look)?;
                Ok(lines(&violations))
            }
        }
    }
}

/// A check that could not read what it checks.
#[derive(Debug, thiserror::Error)]
#[error("the check `{check}` could not look")]
struct CheckError {
    check: &'static str,
}

/// Every check, as a JSON array of its name and its title.
fn list() -> serde_json::Value {
    Check::ALL
        .iter()
        .map(|check| serde_json::json!({ "name": check.name(), "title": check.title() }))
        .collect()
}

fn lines(violations: &[impl ToString]) -> Vec<String> {
    violations.iter().map(ToString::to_string).collect()
}

/// An error with what caused it, on one line: each error after the one it caused.
fn reason<E: Error + Send + Sync>(error: &Exn<E>) -> String {
    let mut frame = error.frame();
    let mut parts = vec![frame.error().to_string()];
    while let [cause, ..] = frame.children() {
        parts.push(cause.error().to_string());
        frame = cause;
    }
    parts.join(": ")
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments == [LIST] {
        println!("{}", list());
        return ExitCode::SUCCESS;
    }

    let mut checks = Vec::new();
    for name in arguments {
        let Some(check) = Check::named(&name) else {
            let names: Vec<&str> = Check::ALL.iter().map(|check| check.name()).collect();
            eprintln!(
                "there is no check `{name}`; the checks are {}",
                names.join(", ")
            );
            return ExitCode::from(2);
        };
        checks.push(check);
    }
    if checks.is_empty() {
        checks = Check::ALL.to_vec();
    }

    let workspace = match Workspace::load() {
        Ok(workspace) => workspace,
        Err(error) => {
            eprintln!("{}", reason(&error));
            return ExitCode::from(2);
        }
    };

    let mut passed = true;
    for check in checks {
        match check.run(&workspace) {
            Ok(violations) if violations.is_empty() => println!("✓ {}", check.name()),
            Ok(violations) => {
                passed = false;
                for violation in violations {
                    println!("✗ {}: {violation}", check.name());
                }
            }
            Err(error) => {
                passed = false;
                println!("✗ {}", reason(&error));
            }
        }
    }
    if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_check_has_its_own_name() {
        for check in Check::ALL {
            assert!(Check::named(check.name()).is_some_and(|named| named.name() == check.name()));
        }
    }

    #[test]
    fn the_list_names_every_check_with_its_title() {
        let list = list();

        assert_eq!(list.as_array().map(Vec::len), Some(Check::ALL.len()));
        assert_eq!(list[0]["name"], "workspace-rules");
        assert_eq!(
            list[0]["title"],
            "edition 2024, workspace dependencies, every crate a member"
        );
    }

    #[test]
    fn a_reason_names_what_caused_it() {
        let error: Result<String, CheckError> =
            std::fs::read_to_string("/no/such/file").or_raise(|| CheckError { check: "sans-io" });

        let reason = reason(&error.unwrap_err());

        assert!(
            reason.starts_with("the check `sans-io` could not look: "),
            "{reason}"
        );
    }
}
