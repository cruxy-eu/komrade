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
mod dyn_errors;
mod error_conversions;
mod error_fields;
mod error_messages;
mod error_types;
mod exhaustive_errors;
mod let_off;
mod manifest;
mod sans_io;
mod source;
mod table;
mod test_support;
mod workspace;
mod workspace_rules;
mod wrapped_errors;

use std::process::ExitCode;

use crate::crate_layout::CrateLayout;
use crate::let_off::Holding;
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
    /// Every new crate depends on what its row in `crates.md` lists.
    Dependencies,
    /// An error type keeps an error it holds in a field `error`, and its `source()` returns `None`,
    /// and only the crates on the list of `exn` use it.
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
    /// No crate that ships builds with a test-support crate, and every test-support crate declares itself.
    TestSupport,
    /// CI runs every check and every recipe of `just ci`, and each of its jobs blocks a merge.
    CiParity,
}

impl Check {
    const ALL: [Check; 12] = [
        Check::WorkspaceRules,
        Check::CrateNames,
        Check::SansIo,
        Check::Dependencies,
        Check::WrappedErrors,
        Check::DynErrors,
        Check::ExhaustiveErrors,
        Check::ErrorFields,
        Check::ErrorMessages,
        Check::ErrorConversions,
        Check::TestSupport,
        Check::CiParity,
    ];

    fn name(self) -> &'static str {
        match self {
            Check::WorkspaceRules => "workspace-rules",
            Check::CrateNames => "crate-names",
            Check::SansIo => "sans-io",
            Check::Dependencies => "dependencies",
            Check::WrappedErrors => "wrapped-errors",
            Check::DynErrors => "dyn-errors",
            Check::ExhaustiveErrors => "exhaustive-errors",
            Check::ErrorFields => "error-fields",
            Check::ErrorMessages => "error-messages",
            Check::ErrorConversions => "error-conversions",
            Check::TestSupport => "test-support",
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
            Check::WrappedErrors => "a held error is in a field error",
            Check::DynErrors => "no dyn Error",
            Check::ExhaustiveErrors => "no non_exhaustive error",
            Check::ErrorFields => "error fields have names",
            Check::ErrorMessages => "an error writes its error and reason once",
            Check::ErrorConversions => "no From from the error of a library",
            Check::TestSupport => "nothing that ships builds with test support",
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
            Check::WrappedErrors => {
                let mut lines = lines(&let_off::violations(workspace));
                let found_in_older = Check::error_rules(workspace, &Holding::older(workspace))?;
                lines.extend(
                    let_off::keeping_the_rules(workspace, &found_in_older)
                        .iter()
                        .map(ToString::to_string),
                );
                lines.extend(self.of_the_error_rules(workspace, &Holding::as_listed(workspace))?);
                Ok(lines)
            }
            Check::DynErrors
            | Check::ExhaustiveErrors
            | Check::ErrorFields
            | Check::ErrorMessages
            | Check::ErrorConversions => {
                self.of_the_error_rules(workspace, &Holding::as_listed(workspace))
            }
            Check::TestSupport => Ok(lines(&test_support::violations(workspace))),
            Check::CiParity => {
                let checks = Check::ALL.map(Check::name);
                let violations = ci_parity::violations(&workspace.root, &checks)
                    .map_err(|error| error.to_string())?;
                Ok(lines(&violations))
            }
        }
    }
}

impl Check {
    /// The checks of the error rules.
    const ERROR_RULES: [Check; 6] = [
        Check::WrappedErrors,
        Check::DynErrors,
        Check::ExhaustiveErrors,
        Check::ErrorFields,
        Check::ErrorMessages,
        Check::ErrorConversions,
    ];

    /// What every check of the error rules finds in the crates that `holding` holds.
    fn error_rules(workspace: &Workspace, holding: &Holding<'_>) -> Result<Vec<String>, String> {
        let mut found = Vec::new();
        for check in Check::ERROR_RULES {
            found.extend(check.of_the_error_rules(workspace, holding)?);
        }
        Ok(found)
    }

    /// What this check of the error rules finds in the crates that `holding` holds, each line starting with its path.
    /// Any other check finds nothing.
    fn of_the_error_rules(
        self,
        workspace: &Workspace,
        holding: &Holding<'_>,
    ) -> Result<Vec<String>, String> {
        let reason = |error: SourceError| error.to_string();
        Ok(match self {
            Check::WrappedErrors => {
                lines(&wrapped_errors::violations(workspace, holding).map_err(reason)?)
            }
            Check::DynErrors => lines(&dyn_errors::violations(workspace, holding).map_err(reason)?),
            Check::ExhaustiveErrors => {
                lines(&exhaustive_errors::violations(workspace, holding).map_err(reason)?)
            }
            Check::ErrorFields => {
                lines(&error_fields::violations(workspace, holding).map_err(reason)?)
            }
            Check::ErrorMessages => {
                lines(&error_messages::violations(workspace, holding).map_err(reason)?)
            }
            Check::ErrorConversions => {
                lines(&error_conversions::violations(workspace, holding).map_err(reason)?)
            }
            Check::WorkspaceRules
            | Check::CrateNames
            | Check::SansIo
            | Check::Dependencies
            | Check::TestSupport
            | Check::CiParity => Vec::new(),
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
