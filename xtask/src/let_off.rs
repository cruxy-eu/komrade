//! The crates that were written before the error rules, and that the checks of the error rules let off.
//!
//! `errors.md` says that the error rules hold for new crates, that komrade wrote its errors with `exn` until them,
//! and that the crates that still do are a list that only shrinks:
//! a crate leaves it when the plan rewrites it, and none joins it.
//! [`STILL_ON_EXN`] is that list.
//! [`OLDER_THAN_THE_RULES`] holds the other crates of before the rules that break them, without `exn`.
//!
//! A crate on either list is let off the checks of the error rules, and every other crate is held to them.
//! The `wrapped-errors` check holds the lists themselves:
//!
//! - A crate that depends on `exn` is on the first list.
//! - A crate on the first list builds with `exn`: it depends on it, or on a crate of the workspace that does.
//! - A name on either list is a crate of the workspace.
//!
//! A name that fails is taken off its list, so the lists only shrink.
//!
//! What the check does not catch:
//!
//! - A crate on the first list that no longer uses `exn` itself, and still depends on a crate that does.
//! - A crate on the second list that no longer breaks the rules.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::source::{self, SourceError, SourceFile};
use crate::workspace::{Member, Workspace};

/// The package of the error crate that the rules replace.
const EXN: &str = "exn";

/// The crates that write their errors with `exn` today. No name joins this list.
///
/// `komrade` names `exn` through the prelude of `komrade-machine`, and every other crate depends on it.
pub const STILL_ON_EXN: [&str; 25] = [
    "komrade",
    "komrade-agent",
    "komrade-daemon",
    "komrade-factory",
    "komrade-git",
    "komrade-github",
    "komrade-machine",
    "komrade-net",
    "komrade-orchestrator",
    "komrade-pty",
    "komrade-session",
    "komrade-tmux",
    "komrade_control_client",
    "komrade_control_server",
    "komrade_events",
    "komrade_hq",
    "komrade_review",
    "komrade_review_client",
    "komrade_review_git",
    "komrade_review_github",
    "komrade_review_memory",
    "komrade_review_server",
    "komrade_sessions_client",
    "komrade_sessions_server",
    "komrade_workspace_sqlite",
];

/// The crates of before the rules that break them without `exn`. No name joins this list.
///
/// The plan removes all but the last two: the API of today, the session picker and the old factory.
pub const OLDER_THAN_THE_RULES: [&str; 7] = [
    "komrade-api-client",
    "komrade-counter",
    "komrade-issue",
    "komrade-session-picker",
    "komrade-store-sqlite",
    "komrade-dev",
    "komrade-menubar",
];

/// Whether the checks of the error rules let a crate off.
pub fn is_let_off(name: &str) -> bool {
    STILL_ON_EXN.contains(&name) || OLDER_THAN_THE_RULES.contains(&name)
}

/// The crates that the checks of the error rules hold, and the ones they let off, in the order of the workspace.
pub fn held_and_let_off(workspace: &Workspace) -> (Vec<&Member>, Vec<&Member>) {
    workspace
        .members
        .iter()
        .partition(|member| !is_let_off(&member.name))
}

/// The source of some crates, one list of files per crate.
pub type Sources = Vec<Vec<SourceFile>>;

/// The source of the crates that the checks of the error rules hold, and of the ones they let off.
/// A check reads the error types of both, and holds the first alone to the rules.
pub fn sources(workspace: &Workspace) -> Result<(Sources, Sources), SourceError> {
    let (held, let_off) = held_and_let_off(workspace);
    let read = |members: Vec<&Member>| {
        members
            .into_iter()
            .map(|member| source::of(&workspace.root, member))
            .collect::<Result<Vec<_>, _>>()
    };
    Ok((read(held)?, read(let_off)?))
}

/// Every way in which the list differs from the crates that use `exn`.
pub fn violations(workspace: &Workspace) -> Vec<LetOffViolation> {
    let mut violations = Vec::new();
    for member in &workspace.members {
        if depends_on_exn(member) && !is_let_off(&member.name) {
            violations.push(LetOffViolation::NotOnTheList {
                name: member.name.clone(),
            });
        }
    }
    let building_with_exn = building_with_exn(workspace);
    for name in STILL_ON_EXN {
        if !building_with_exn.contains(name) {
            violations.push(LetOffViolation::NoLongerOnExn {
                name: name.to_owned(),
            });
        }
    }
    for name in OLDER_THAN_THE_RULES {
        if !workspace.members.iter().any(|member| member.name == name) {
            violations.push(LetOffViolation::NoLongerACrate {
                name: name.to_owned(),
            });
        }
    }
    violations
}

fn depends_on_exn(member: &Member) -> bool {
    member.outside_dependencies.contains(EXN) || member.dev_dependencies.contains(EXN)
}

/// The crates that build with `exn`: each depends on it, or on a crate of the workspace that builds with it.
fn building_with_exn(workspace: &Workspace) -> BTreeSet<&str> {
    let by_name: BTreeMap<&str, &Member> = workspace
        .members
        .iter()
        .map(|member| (member.name.as_str(), member))
        .collect();
    let mut building: BTreeSet<&str> = workspace
        .members
        .iter()
        .filter(|member| depends_on_exn(member))
        .map(|member| member.name.as_str())
        .collect();
    loop {
        let more: Vec<&str> = by_name
            .values()
            .filter(|member| !building.contains(member.name.as_str()))
            .filter(|member| {
                member
                    .dependencies
                    .iter()
                    .any(|dependency| building.contains(dependency.as_str()))
            })
            .map(|member| member.name.as_str())
            .collect();
        if more.is_empty() {
            return building;
        }
        building.extend(more);
    }
}

/// A way in which the lists of the crates that the rules let off differ from the workspace.
#[derive(Debug, PartialEq)]
pub enum LetOffViolation {
    /// A crate depends on `exn`, and is not on the list.
    NotOnTheList { name: String },
    /// A crate on the list of `exn` is no crate of the workspace, or does not build with `exn` any more.
    NoLongerOnExn { name: String },
    /// A crate on the list of the crates older than the rules is no crate of the workspace.
    NoLongerACrate { name: String },
}

impl fmt::Display for LetOffViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotOnTheList { name } => write!(
                f,
                "`{name}` depends on `{EXN}`, and only the crates on the list of the checks may: \
                 write its errors as errors.md says, without `{EXN}`"
            ),
            Self::NoLongerOnExn { name } => write!(
                f,
                "`{name}` is on the list of the crates that use `{EXN}`, and does not build with it: \
                 take it off the list, so that the checks of the error rules hold it"
            ),
            Self::NoLongerACrate { name } => write!(
                f,
                "`{name}` is on the list of the crates older than the error rules, and is no crate: \
                 take it off the list"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on_exn(name: &str) -> Member {
        Member {
            outside_dependencies: BTreeSet::from([EXN.to_owned()]),
            ..Member::alone(name)
        }
    }

    /// The workspace as the lists have it: every crate on the list of `exn` depends on it.
    fn as_listed() -> Vec<Member> {
        let on_exn = STILL_ON_EXN.iter().map(|name| on_exn(name));
        let older = OLDER_THAN_THE_RULES.iter().map(|name| Member::alone(name));
        on_exn.chain(older).collect()
    }

    fn workspace(members: Vec<Member>) -> Workspace {
        Workspace {
            root: std::path::PathBuf::from("/repo"),
            members,
        }
    }

    #[test]
    fn the_crates_on_the_list_are_let_off_and_every_other_one_is_held() {
        let mut members = as_listed();
        members.push(Member::alone("komrade_fleet"));
        let workspace = workspace(members);

        let (held, let_off) = held_and_let_off(&workspace);

        let held: Vec<&str> = held.iter().map(|member| member.name.as_str()).collect();
        assert_eq!(held, ["komrade_fleet"]);
        assert_eq!(
            let_off.len(),
            STILL_ON_EXN.len() + OLDER_THAN_THE_RULES.len()
        );
    }

    #[test]
    fn the_list_as_the_workspace_has_it_passes() {
        assert_eq!(violations(&workspace(as_listed())), []);
    }

    #[test]
    fn a_new_crate_on_exn_fails() {
        let mut members = as_listed();
        members.push(on_exn("komrade_fleet"));

        assert_eq!(
            violations(&workspace(members)),
            [LetOffViolation::NotOnTheList {
                name: "komrade_fleet".to_owned()
            }]
        );
    }

    #[test]
    fn a_dev_dependency_on_exn_counts() {
        let mut members = as_listed();
        members.push(Member {
            dev_dependencies: BTreeSet::from([EXN.to_owned()]),
            ..Member::alone("komrade_fleet")
        });

        assert_eq!(violations(&workspace(members)).len(), 1);
    }

    #[test]
    fn a_crate_on_the_list_that_builds_with_exn_through_another_crate_passes() {
        let mut members = as_listed();
        members[0] = Member {
            dependencies: BTreeSet::from(["komrade-machine".to_owned()]),
            ..Member::alone("komrade")
        };

        assert_eq!(violations(&workspace(members)), []);
    }

    #[test]
    fn a_crate_on_the_list_that_left_exn_or_the_workspace_fails() {
        let mut members = as_listed();
        members.retain(|member| member.name != "komrade-agent");
        let git = members
            .iter_mut()
            .find(|member| member.name == "komrade-git")
            .unwrap();
        *git = Member::alone("komrade-git");

        let violations = violations(&workspace(members));

        assert_eq!(
            violations,
            [
                LetOffViolation::NoLongerOnExn {
                    name: "komrade-agent".to_owned()
                },
                LetOffViolation::NoLongerOnExn {
                    name: "komrade-git".to_owned()
                },
            ]
        );
        assert_eq!(
            violations[0].to_string(),
            "`komrade-agent` is on the list of the crates that use `exn`, and does not build with it: \
             take it off the list, so that the checks of the error rules hold it"
        );
    }

    #[test]
    fn an_older_crate_that_left_the_workspace_fails() {
        let mut members = as_listed();
        members.retain(|member| member.name != "komrade-counter");

        assert_eq!(
            violations(&workspace(members)),
            [LetOffViolation::NoLongerACrate {
                name: "komrade-counter".to_owned()
            }]
        );
    }
}
