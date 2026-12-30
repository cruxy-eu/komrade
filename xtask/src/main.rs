//! The workspace's own checks: rules of `crates.md` and of the guidelines that the compiler and clippy cannot see.
//!
//! `cargo xtask [check ...]` runs the named checks, or every check without a name.
//! It prints one line per violation, and fails when it finds one.
//!
//! `cargo xtask --list` runs no check.
//! It prints every check as a JSON array of `{"name": …, "title": …}`, from which CI makes a job per check.
//!
//! `cargo xtask version` and `cargo xtask release-gate` are no checks either: the release workflow runs them.
//! Nor is `cargo xtask hq-needed`, by which CI decides whether its macOS job runs.

mod agents_md;
mod boundaries;
mod ci_parity;
mod core_owner;
mod crate_layout;
mod crate_names;
mod dyn_errors;
mod error_conversions;
mod error_fields;
mod error_messages;
mod error_types;
mod exhaustive_errors;
mod hq_needed;
mod let_off;
mod manifest;
mod marked_roots;
mod release;
mod sans_io;
mod source;
mod table;
mod test_support;
mod workspace;
mod workspace_rules;
mod wrapped_errors;

use std::process::ExitCode;

use crate::crate_layout::CrateLayout;
use crate::hq_needed::HqNeeded;
use crate::let_off::{Found, Holding};
use crate::release::ReleaseTask;
use crate::source::SourceError;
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
    /// Every new crate has one row in the files of the groups, and depends on what it lists.
    Dependencies,
    /// No feature depends on another one, and a domain crate only on what is below it.
    Boundaries,
    /// What a store saves is marked as an aggregate root, and every mark is true.
    MarkedRoots,
    /// `handle` alone changes a core, and only the server of its feature names it.
    CoreOwner,
    /// One of the rules of `errors.md`.
    Errors(ErrorRule),
    /// No crate that ships builds with a test-support crate, and every test-support crate declares itself.
    TestSupport,
    /// `AGENTS.md` at the root is there, and stays short.
    AgentsMd,
    /// CI runs every check and every recipe of `just ci`, and each of its jobs blocks a merge.
    CiParity,
}

/// A check of the error rules, which the crates of before the rules are let off.
#[derive(Clone, Copy, PartialEq)]
enum ErrorRule {
    /// An error type keeps an error it holds in a field `error`, and its `source()` returns `None`,
    /// and the lists of the crates that are let off are what the workspace holds.
    WrappedErrors,
    /// Nothing names `dyn Error`: no code, no test and no doc example.
    DynErrors,
    /// No error type is `#[non_exhaustive]`.
    ExhaustiveErrors,
    /// Every field of an error type has a name, and a field `error` holds an error type of the workspace.
    ErrorFields,
    /// The message of an error writes the `error` and the `reason` it holds, each once.
    ErrorMessages,
    /// No `From` makes an error type from the error of a library or of the system.
    ErrorConversions,
}

impl Check {
    const ALL: [Check; 16] = [
        Check::WorkspaceRules,
        Check::CrateNames,
        Check::SansIo,
        Check::Dependencies,
        Check::Boundaries,
        Check::MarkedRoots,
        Check::CoreOwner,
        Check::Errors(ErrorRule::WrappedErrors),
        Check::Errors(ErrorRule::DynErrors),
        Check::Errors(ErrorRule::ExhaustiveErrors),
        Check::Errors(ErrorRule::ErrorFields),
        Check::Errors(ErrorRule::ErrorMessages),
        Check::Errors(ErrorRule::ErrorConversions),
        Check::TestSupport,
        Check::AgentsMd,
        Check::CiParity,
    ];

    fn name(self) -> &'static str {
        match self {
            Check::WorkspaceRules => "workspace-rules",
            Check::CrateNames => "crate-names",
            Check::SansIo => "sans-io",
            Check::Dependencies => "dependencies",
            Check::Boundaries => "boundaries",
            Check::MarkedRoots => "marked-roots",
            Check::CoreOwner => "core-owner",
            Check::Errors(ErrorRule::WrappedErrors) => "wrapped-errors",
            Check::Errors(ErrorRule::DynErrors) => "dyn-errors",
            Check::Errors(ErrorRule::ExhaustiveErrors) => "exhaustive-errors",
            Check::Errors(ErrorRule::ErrorFields) => "error-fields",
            Check::Errors(ErrorRule::ErrorMessages) => "error-messages",
            Check::Errors(ErrorRule::ErrorConversions) => "error-conversions",
            Check::TestSupport => "test-support",
            Check::AgentsMd => "agents-md",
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
            Check::Boundaries => "features are apart, and a domain crate names what is below it",
            Check::MarkedRoots => "what a store saves is a marked root",
            Check::CoreOwner => "a core has one owner and one way in",
            Check::Errors(ErrorRule::WrappedErrors) => "a held error is in a field error",
            Check::Errors(ErrorRule::DynErrors) => "no dyn Error",
            Check::Errors(ErrorRule::ExhaustiveErrors) => "no non_exhaustive error",
            Check::Errors(ErrorRule::ErrorFields) => "error fields have names",
            Check::Errors(ErrorRule::ErrorMessages) => "an error writes its error and reason once",
            Check::Errors(ErrorRule::ErrorConversions) => "no From from the error of a library",
            Check::TestSupport => "nothing that ships builds with test support",
            Check::AgentsMd => "AGENTS.md is 12 KB at most",
            Check::CiParity => "CI runs every check and recipe of just ci",
        }
    }

    fn named(name: &str) -> Option<Check> {
        Check::ALL.into_iter().find(|check| check.name() == name)
    }

    /// The violations it finds, one line each, or why it could not look.
    fn run(self, workspace: &Workspace) -> Result<Vec<String>, String> {
        match self {
            Check::WorkspaceRules => {
                let violations =
                    workspace_rules::violations(workspace).map_err(|error| error.to_string())?;
                Ok(lines(&violations))
            }
            Check::CrateNames => Ok(lines(&crate_names::violations(workspace))),
            Check::SansIo => {
                let layout =
                    CrateLayout::load(&workspace.root).map_err(|error| error.to_string())?;
                let violations =
                    sans_io::violations(&layout, workspace).map_err(|error| error.to_string())?;
                Ok(lines(&violations))
            }
            Check::Dependencies => {
                let layout =
                    CrateLayout::load(&workspace.root).map_err(|error| error.to_string())?;
                Ok(lines(&layout.violations(workspace)))
            }
            Check::Boundaries => Ok(lines(&boundaries::violations(workspace))),
            Check::MarkedRoots => {
                let violations =
                    marked_roots::violations(workspace).map_err(|error| error.to_string())?;
                Ok(lines(&violations))
            }
            Check::CoreOwner => {
                let violations =
                    core_owner::violations(workspace).map_err(|error| error.to_string())?;
                Ok(lines(&violations))
            }
            Check::Errors(rule) => {
                let mut lines = Vec::new();
                if rule == ErrorRule::WrappedErrors {
                    lines.extend(
                        let_off::violations(workspace)
                            .iter()
                            .map(ToString::to_string),
                    );
                    let in_older = ErrorRule::found_by_all(workspace, &Holding::older(workspace))?;
                    lines.extend(
                        let_off::keeping_the_rules(workspace, &in_older)
                            .iter()
                            .map(ToString::to_string),
                    );
                }
                let found = rule
                    .found(workspace, &Holding::as_listed(workspace))
                    .map_err(|error| error.to_string())?;
                lines.extend(found.into_iter().map(|found| found.line));
                Ok(lines)
            }
            Check::TestSupport => Ok(lines(&test_support::violations(workspace))),
            Check::AgentsMd => {
                let violations =
                    agents_md::violations(&workspace.root).map_err(|error| error.to_string())?;
                Ok(lines(&violations))
            }
            Check::CiParity => {
                let checks = Check::ALL.map(Check::name);
                let violations = ci_parity::violations(&workspace.root, &checks)
                    .map_err(|error| error.to_string())?;
                Ok(lines(&violations))
            }
        }
    }
}

impl ErrorRule {
    const ALL: [ErrorRule; 6] = [
        ErrorRule::WrappedErrors,
        ErrorRule::DynErrors,
        ErrorRule::ExhaustiveErrors,
        ErrorRule::ErrorFields,
        ErrorRule::ErrorMessages,
        ErrorRule::ErrorConversions,
    ];

    /// What every check of the error rules finds in the crates that `holding` holds.
    fn found_by_all(workspace: &Workspace, holding: &Holding<'_>) -> Result<Vec<Found>, String> {
        let mut found = Vec::new();
        for rule in ErrorRule::ALL {
            found.extend(
                rule.found(workspace, holding)
                    .map_err(|error| error.to_string())?,
            );
        }
        Ok(found)
    }

    /// What this check finds in the crates that `holding` holds, each with the file it is about.
    fn found(
        self,
        workspace: &Workspace,
        holding: &Holding<'_>,
    ) -> Result<Vec<Found>, SourceError> {
        Ok(match self {
            ErrorRule::WrappedErrors => {
                Found::all(&wrapped_errors::violations(workspace, holding)?)
            }
            ErrorRule::DynErrors => Found::all(&dyn_errors::violations(workspace, holding)?),
            ErrorRule::ExhaustiveErrors => {
                Found::all(&exhaustive_errors::violations(workspace, holding)?)
            }
            ErrorRule::ErrorFields => Found::all(&error_fields::violations(workspace, holding)?),
            ErrorRule::ErrorMessages => {
                Found::all(&error_messages::violations(workspace, holding)?)
            }
            ErrorRule::ErrorConversions => {
                Found::all(&error_conversions::violations(workspace, holding)?)
            }
        })
    }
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

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments == [LIST] {
        println!("{}", list());
        return ExitCode::SUCCESS;
    }
    match HqNeeded::parse(&arguments) {
        None => {}
        Some(Err(usage)) => {
            eprintln!("{usage}");
            return ExitCode::from(2);
        }
        Some(Ok(question)) => {
            question.run();
            return ExitCode::SUCCESS;
        }
    }
    match ReleaseTask::parse(&arguments) {
        None => {}
        Some(Err(usage)) => {
            eprintln!("{usage}");
            return ExitCode::from(2);
        }
        Some(Ok(task)) => {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap_or(std::path::Path::new("."));
            return match task.run(root) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            };
        }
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
            eprintln!("{error}");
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
            Err(reason) => {
                passed = false;
                println!("✗ {}: {reason}", check.name());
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
}
