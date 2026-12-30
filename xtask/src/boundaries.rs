//! The check that no feature depends on another one, as `crates.md` says under "Principles".
//!
//! A feature is a directory in `crates/` that holds crates, as `crates/komrade_review/` does.
//! Every such directory is one, but for those of [`NO_FEATURE`], so a new one is held from its first crate on.
//!
//! [`LET_OFF`] holds the dependencies of before this check. None joins it, and one that is gone fails, so that it is
//! taken off.
//!
//! What the check does not catch:
//!
//! - A crate that lives in no such directory, as `komrade_agents`, which is one of sessions by its row alone.
//! - A feature that reaches another one through a crate that is of none.
//! - A feature of the app that names another one, which `crates/hq.md` forbids: `crates/komrade_hq/` is no feature here.
//! - A feature that depends on the archive or on the app.
//! - A dev-dependency.

use std::collections::BTreeMap;
use std::fmt;

use crate::crate_names::{Place, place};
use crate::workspace::Workspace;

/// The directories in `crates/` that hold crates and are no feature: where the features keep things,
/// what they are served on, and the app that shows them.
const NO_FEATURE: [&str; 3] = ["komrade_archive", "komrade_control", "komrade_hq"];

/// The dependencies on another feature that are let off, each as the crate and what it depends on.
///
/// `komrade_machine` names the branch of a worktree that it makes, until step D6 of the plan takes that out of it.
const LET_OFF: [(&str, &str); 1] = [("komrade_machine", "komrade_workspaces")];

/// Every dependency on another feature that is not let off, and every one that is let off and is gone.
pub fn violations(workspace: &Workspace) -> Vec<BoundaryViolation> {
    let crossings = crossings(workspace);
    let gone = LET_OFF
        .iter()
        .filter(|let_off| !crossings.iter().any(|crossing| crossing.is(let_off)))
        .map(|(name, dependency)| BoundaryViolation::NoLongerThere {
            name: (*name).to_owned(),
            dependency: (*dependency).to_owned(),
        });
    crossings
        .iter()
        .filter(|crossing| !LET_OFF.iter().any(|let_off| crossing.is(let_off)))
        .map(|crossing| BoundaryViolation::DependsOnAnotherFeature {
            name: crossing.name.to_owned(),
            feature: crossing.feature.to_owned(),
            dependency: crossing.dependency.to_owned(),
            other: crossing.other.to_owned(),
        })
        .chain(gone)
        .collect()
}

/// A crate of one feature that depends on a crate of another one.
struct Crossing<'a> {
    name: &'a str,
    feature: &'a str,
    dependency: &'a str,
    other: &'a str,
}

impl Crossing<'_> {
    fn is(&self, (name, dependency): &(&str, &str)) -> bool {
        self.name == *name && self.dependency == *dependency
    }
}

fn crossings(workspace: &Workspace) -> Vec<Crossing<'_>> {
    let features: BTreeMap<&str, &str> = workspace
        .members
        .iter()
        .filter_map(|member| match place(&member.dir)? {
            Place::Group { group, .. } if !NO_FEATURE.contains(&group) => {
                Some((member.name.as_str(), group))
            }
            _ => None,
        })
        .collect();
    let mut crossings = Vec::new();
    for member in &workspace.members {
        let Some(&feature) = features.get(member.name.as_str()) else {
            continue;
        };
        for dependency in &member.dependencies {
            if let Some(&other) = features.get(dependency.as_str())
                && other != feature
            {
                crossings.push(Crossing {
                    name: &member.name,
                    feature,
                    dependency,
                    other,
                });
            }
        }
    }
    crossings
}

/// A way in which the features are not apart, or the list of what is let off is not what the workspace holds.
#[derive(Debug, PartialEq)]
pub enum BoundaryViolation {
    /// A crate of one feature needs a crate of another one to build, and is not let off.
    DependsOnAnotherFeature {
        name: String,
        feature: String,
        dependency: String,
        other: String,
    },
    /// A dependency of [`LET_OFF`] is gone from the workspace, and stays on the list.
    NoLongerThere { name: String, dependency: String },
}

impl fmt::Display for BoundaryViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DependsOnAnotherFeature {
                name,
                feature,
                dependency,
                other,
            } => write!(
                f,
                "`{name}` is of the feature `{feature}`, and depends on `{dependency}` of `{other}`: \
                 a feature hears of another one through an event, or asks through a contract of its own, \
                 and `komrade_daemon` connects them"
            ),
            Self::NoLongerThere { name, dependency } => write!(
                f,
                "`{name}` is let off depending on `{dependency}`, and does not any more: take it off the list"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::workspace::Member;

    /// A crate in `crates/<dir>` that builds with those crates.
    fn member(dir: &str, dependencies: &[&str]) -> Member {
        let name = dir.rsplit('/').next().unwrap();
        Member {
            dir: PathBuf::from("crates").join(dir),
            dependencies: dependencies.iter().map(|&name| name.to_owned()).collect(),
            ..Member::alone(name)
        }
    }

    /// A workspace with the dependency that is let off, and the crates `members`.
    fn workspace(members: Vec<Member>) -> Workspace {
        let mut all = vec![
            member("komrade_sessions/komrade_machine", &["komrade_workspaces"]),
            member("komrade_workspaces/komrade_workspaces", &[]),
        ];
        all.extend(members);
        Workspace::of(all)
    }

    #[test]
    fn the_dependency_that_is_let_off_passes() {
        assert_eq!(violations(&workspace(vec![])), []);
    }

    #[test]
    fn a_crate_that_depends_on_another_feature_fails() {
        let violations = violations(&workspace(vec![member(
            "komrade_review/komrade_review_server",
            &["komrade_workspaces"],
        )]));

        assert_eq!(
            violations,
            [BoundaryViolation::DependsOnAnotherFeature {
                name: "komrade_review_server".to_owned(),
                feature: "komrade_review".to_owned(),
                dependency: "komrade_workspaces".to_owned(),
                other: "komrade_workspaces".to_owned(),
            }]
        );
        assert_eq!(
            violations[0].to_string(),
            "`komrade_review_server` is of the feature `komrade_review`, and depends on `komrade_workspaces` of \
             `komrade_workspaces`: a feature hears of another one through an event, or asks through a contract of \
             its own, and `komrade_daemon` connects them"
        );
    }

    #[test]
    fn a_crate_that_is_let_off_one_dependency_is_held_to_every_other() {
        let mut workspace = workspace(vec![member("komrade_fleet/komrade_fleet", &[])]);
        workspace.members[0]
            .dependencies
            .insert("komrade_fleet".to_owned());

        assert_eq!(violations(&workspace).len(), 1);
    }

    #[test]
    fn a_new_directory_of_crates_is_a_feature() {
        let violations = violations(&workspace(vec![member(
            "komrade_weather/komrade_weather",
            &["komrade_workspaces"],
        )]));

        assert_eq!(violations.len(), 1);
    }

    #[test]
    fn the_crates_of_one_feature_depend_on_each_other_and_on_what_is_no_feature() {
        let workspace = workspace(vec![
            member(
                "komrade_review/komrade_review_server",
                &["komrade_review", "komrade_control_server", "komrade_kernel"],
            ),
            member("komrade_review/komrade_review", &[]),
            member("komrade_control/komrade_control_server", &[]),
            member("komrade_kernel", &[]),
        ]);

        assert_eq!(violations(&workspace), []);
    }

    #[test]
    fn what_is_no_feature_depends_on_several() {
        let both = ["komrade_machine", "komrade_workspaces"];

        let workspace = workspace(vec![
            member("komrade_archive/komrade_archive_sqlite", &both),
            member("komrade_hq/komrade_hq_start", &both),
            member("komrade_daemon", &both),
        ]);

        assert_eq!(violations(&workspace), []);
    }

    #[test]
    fn a_dependency_that_is_let_off_and_gone_fails() {
        let mut workspace = workspace(vec![]);
        workspace.members[0].dependencies.clear();

        let violations = violations(&workspace);

        assert_eq!(
            violations,
            [BoundaryViolation::NoLongerThere {
                name: "komrade_machine".to_owned(),
                dependency: "komrade_workspaces".to_owned(),
            }]
        );
        assert_eq!(
            violations[0].to_string(),
            "`komrade_machine` is let off depending on `komrade_workspaces`, and does not any more: \
             take it off the list"
        );
    }
}
