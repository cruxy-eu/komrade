//! The check that no feature depends on another one, and that a domain crate depends only on what is below it,
//! as `crates.md` says under "Principles" and "Domain crates".
//!
//! A feature is a directory in `crates/` that holds crates, as `crates/komrade_review/` does.
//! Every such directory is one, but for those of [`NO_FEATURE`], so a new one is held from its first crate on.
//!
//! A domain crate holds the rules of a feature, and says so in its manifest: `domain = "sessions"`.
//! It names the crates of [`SHARED`] and the domain crates of its own domain, and no other crate of the workspace.
//! With that line a crate that lives beside the directory of its feature is of it too, as `komrade_agents` is.
//!
//! [`LET_OFF`] holds the dependencies of before this check. None joins it, and one that is gone fails, so that it is
//! taken off.
//!
//! What the check does not catch:
//!
//! - A crate that holds rules and does not say so, unless a domain crate names it.
//! - An `_api`, a `_client` or the app that names a domain crate, and a `_server` that names none.
//! - A feature that reaches another one through a crate that is of none.
//! - A feature of the app that names another one, which `crates/hq.md` forbids: `crates/komrade_hq/` is no feature here.
//! - A feature that depends on the archive or on the app.
//! - A dev-dependency.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::crate_names::{PREFIX, Place, place};
use crate::workspace::{Member, Workspace};

/// The directories in `crates/` that hold crates and are no feature: where the features keep things,
/// what they are served on, and the app that shows them.
const NO_FEATURE: [&str; 3] = ["komrade_archive", "komrade_control", "komrade_hq"];

/// The dependencies on another feature that are let off, each as the crate and what it depends on.
///
/// `komrade_machine` names the branch of a worktree that it makes, until step D6 of the plan takes that out of it.
const LET_OFF: [(&str, &str); 1] = [("komrade_machine", "komrade_workspaces")];

/// What a domain crate may name besides the domain crates of its own domain: the words that every feature shares.
const SHARED: [&str; 3] = ["kibernetika_apimachinery", "komrade_kernel", "komrade_text"];

/// Every dependency on another feature that is not let off, every one that is let off and is gone,
/// and everything in which a domain crate is not one.
pub fn violations(workspace: &Workspace) -> Vec<BoundaryViolation> {
    let features: BTreeMap<&str, String> = workspace
        .members
        .iter()
        .filter_map(|member| Some((member.name.as_str(), feature(member)?)))
        .collect();
    let crossings = crossings(workspace, &features);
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
        .chain(of_the_domain_crates(workspace, &features))
        .collect()
}

/// The feature that a crate is of: the directory it lives in, or, beside those, the one of the domain it declares.
fn feature(member: &Member) -> Option<String> {
    match place(&member.dir) {
        Some(Place::Group { group, .. }) => {
            (!NO_FEATURE.contains(&group)).then(|| group.to_owned())
        }
        _ => member.domain.as_deref().map(directory_of),
    }
}

/// The directory of a domain: `komrade_sessions` for `sessions`.
fn directory_of(domain: &str) -> String {
    format!("{PREFIX}{domain}")
}

/// The domain crates that declare a domain they are not of, and what a domain crate names that is not below it.
/// What it names of another feature is a crossing, and not told twice.
fn of_the_domain_crates(
    workspace: &Workspace,
    features: &BTreeMap<&str, String>,
) -> Vec<BoundaryViolation> {
    let domain_crates: BTreeMap<&str, &str> = workspace
        .members
        .iter()
        .filter_map(|member| Some((member.name.as_str(), member.domain.as_deref()?)))
        .collect();
    let directories: BTreeSet<&str> = workspace
        .members
        .iter()
        .filter_map(|member| match place(&member.dir)? {
            Place::Group { group, .. } if !NO_FEATURE.contains(&group) => Some(group),
            _ => None,
        })
        .collect();
    let mut violations = Vec::new();
    for member in &workspace.members {
        let Some(domain) = member.domain.as_deref() else {
            continue;
        };
        let directory = directory_of(domain);
        let own = features.get(member.name.as_str());
        if own != Some(&directory) || !directories.contains(directory.as_str()) {
            violations.push(BoundaryViolation::OfAnotherDomain {
                name: member.name.clone(),
                domain: domain.to_owned(),
            });
        }
        for dependency in &member.dependencies {
            let other = features.get(dependency.as_str());
            if SHARED.contains(&dependency.as_str())
                || domain_crates.get(dependency.as_str()) == Some(&domain)
                || other.is_some_and(|other| Some(other) != own)
            {
                continue;
            }
            violations.push(BoundaryViolation::NotBelowADomainCrate {
                name: member.name.clone(),
                dependency: dependency.clone(),
            });
        }
    }
    violations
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

fn crossings<'a>(
    workspace: &'a Workspace,
    features: &'a BTreeMap<&str, String>,
) -> Vec<Crossing<'a>> {
    let mut crossings = Vec::new();
    for member in &workspace.members {
        let Some(feature) = features.get(member.name.as_str()) else {
            continue;
        };
        for dependency in &member.dependencies {
            if let Some(other) = features.get(dependency.as_str())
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

/// A way in which the features are not apart, or a domain crate is not one,
/// or the list of what is let off is not what the workspace holds.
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
    /// A crate declares a domain that no feature has, or lives in the directory of another one.
    OfAnotherDomain { name: String, domain: String },
    /// A domain crate names a crate that is neither shared nor a domain crate of its domain.
    NotBelowADomainCrate { name: String, dependency: String },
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
            Self::OfAnotherDomain { name, domain } => write!(
                f,
                "`{name}` says `domain = \"{domain}\"` in its `Cargo.toml`, and that is not the feature it lives in, \
                 or there is no `crates/{}/`",
                directory_of(domain)
            ),
            Self::NotBelowADomainCrate { name, dependency } => write!(
                f,
                "`{name}` is a domain crate, and depends on `{dependency}`, which is not below it: it may name {}, \
                 and what says the same `domain` in its `Cargo.toml`",
                SHARED.map(|name| format!("`{name}`")).join(", ")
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

    /// A crate of [`member`] that declares its domain.
    fn domain_crate(dir: &str, domain: &str, dependencies: &[&str]) -> Member {
        Member {
            domain: Some(domain.to_owned()),
            ..member(dir, dependencies)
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
    #[test]
    fn a_domain_crate_names_what_is_shared_and_the_domain_crates_of_its_domain() {
        let workspace = workspace(vec![
            domain_crate(
                "komrade_sessions/komrade_session",
                "sessions",
                &["komrade_agents", "komrade_kernel"],
            ),
            domain_crate("komrade_agents", "sessions", &[]),
            member("komrade_kernel", &[]),
        ]);

        assert_eq!(violations(&workspace), []);
    }

    #[test]
    fn a_domain_crate_that_names_what_is_not_below_it_fails() {
        // One of its own feature, and one of none.
        let workspace = workspace(vec![
            domain_crate(
                "komrade_review/komrade_review",
                "review",
                &["komrade_git", "komrade_review_api"],
            ),
            member("komrade_review/komrade_review_api", &[]),
            member("komrade_git", &[]),
        ]);

        let violations = violations(&workspace);

        assert_eq!(
            violations,
            ["komrade_git", "komrade_review_api"].map(|dependency| {
                BoundaryViolation::NotBelowADomainCrate {
                    name: "komrade_review".to_owned(),
                    dependency: dependency.to_owned(),
                }
            })
        );
        assert_eq!(
            violations[1].to_string(),
            "`komrade_review` is a domain crate, and depends on `komrade_review_api`, which is not below it: \
             it may name `kibernetika_apimachinery`, `komrade_kernel`, `komrade_text`, and what says the same \
             `domain` in its `Cargo.toml`"
        );
    }

    #[test]
    fn a_domain_crate_beside_its_feature_is_of_that_feature() {
        let violations = violations(&workspace(vec![
            domain_crate("komrade_agents", "sessions", &[]),
            domain_crate(
                "komrade_review/komrade_review",
                "review",
                &["komrade_agents"],
            ),
        ]));

        assert_eq!(
            violations,
            [BoundaryViolation::DependsOnAnotherFeature {
                name: "komrade_review".to_owned(),
                feature: "komrade_review".to_owned(),
                dependency: "komrade_agents".to_owned(),
                other: "komrade_sessions".to_owned(),
            }]
        );
    }

    #[test]
    fn a_domain_crate_of_another_feature_or_of_none_fails() {
        let violations = violations(&workspace(vec![
            domain_crate("komrade_review/komrade_review", "workspaces", &[]),
            domain_crate("komrade_agents", "session", &[]),
            domain_crate("komrade_archive/komrade_archive", "archive", &[]),
        ]));

        assert_eq!(violations.len(), 3);
        assert_eq!(
            violations[1].to_string(),
            "`komrade_agents` says `domain = \"session\"` in its `Cargo.toml`, and that is not the feature it lives in, \
             or there is no `crates/komrade_session/`"
        );
    }
}
