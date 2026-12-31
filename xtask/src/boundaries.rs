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
//! The directory of each feature holds a domain crate, and the `_server` of the feature names its core.
//! The core has no mark of its own, so the server names every domain crate of the feature that no other one depends on.
//! An `_api`, a `_client` and HQ name none, but HQ may name those of [`OPEN_TO_HQ`].
//!
//! [`PUTS_TOGETHER`] is a feature of its own here, so no other one names it. It may name the `_api` of each.
//!
//! [`LET_OFF`] and [`SERVERS_LET_OFF`] hold what is older than this check. None joins them, and one that is gone fails,
//! so that it is taken off.
//!
//! What the check does not catch:
//!
//! - A crate that holds rules and does not say so, unless a domain crate names it or its feature has no other.
//! - A domain crate whose row says that it does IO: `sans-io` goes by the row alone.
//! - A server that names what stands on the core and not the core: `komrade_review_inbox` alone, for review.
//! - A server that names the core, and leaves its work to somebody else.
//! - Another client that names a domain crate, as the picker and the menu bar item could, and a client or HQ that
//!   reaches a core through a `_server`, a `_memory` or `komrade_machine`.
//! - A feature that reaches another one through a crate that is of none.
//! - A feature of the app that names another one, which `crates/hq.md` forbids: `crates/komrade_hq/` is no feature here.
//! - A feature that depends on the archive or on the app.
//! - A dev-dependency.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::crate_names::{PREFIX, Place, place};
use crate::workspace::{Member, Workspace};

/// The directory of the features of the app, and the name of its binary.
const HQ: &str = "komrade_hq";

/// The directories in `crates/` that hold crates and are no feature: where the features keep things,
/// what they are served on, and the app that shows them.
const NO_FEATURE: [&str; 3] = ["komrade_archive", "komrade_control", HQ];

/// The crate whose operation is made of operations of several features, as `crates.md` says under "Principles".
const PUTS_TOGETHER: &str = "komrade_start_api";

/// The dependencies on another feature that are let off, each as the crate and what it depends on.
///
/// `komrade_machine` names the branch of a worktree that it makes, until step D6 of the plan takes that out of it.
const LET_OFF: [(&str, &str); 1] = [("komrade_machine", "komrade_workspaces")];

/// The servers that do not name the core of their feature and are let off.
///
/// The daemon carries out the operations of the sessions, until `komrade_sessions_server` owns their core.
const SERVERS_LET_OFF: [&str; 1] = ["komrade_sessions_server"];

/// The domain crates that HQ may name, as `crates.md` says under "Layers".
const OPEN_TO_HQ: [&str; 2] = ["komrade_agents", "komrade_review_diff"];

/// What a domain crate may name besides the domain crates of its own domain: the words that every feature shares,
/// and the marks of its building blocks.
const SHARED: [&str; 4] = [
    "kibernetika_apimachinery",
    "komrade_ddd",
    "komrade_kernel",
    "komrade_text",
];

/// Every dependency on another feature that is not let off, every one that is let off and is gone,
/// everything in which a domain crate is not one, and everything above the domain crates that names them wrongly.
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
        .chain(above_the_domain_crates(workspace, &features))
        .collect()
}

/// The feature that a crate is of: the directory it lives in, or, beside those, the one of the domain it declares.
fn feature(member: &Member) -> Option<String> {
    if member.name == PUTS_TOGETHER {
        return Some(PUTS_TOGETHER.to_owned());
    }
    match place(&member.dir) {
        Some(Place::Group { group, .. }) => {
            (!NO_FEATURE.contains(&group)).then(|| group.to_owned())
        }
        _ => member.domain.as_deref().map(directory_of),
    }
}

/// The directory of a feature that a crate lives in, when it lives in one.
fn feature_directory(member: &Member) -> Option<&str> {
    match place(&member.dir)? {
        Place::Group { group, .. } if !NO_FEATURE.contains(&group) => Some(group),
        _ => None,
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
        .filter_map(feature_directory)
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

/// The features without a domain crate, the servers that do not name the core of theirs,
/// and the domain crates that an `_api`, a `_client` or HQ names.
fn above_the_domain_crates(
    workspace: &Workspace,
    features: &BTreeMap<&str, String>,
) -> Vec<BoundaryViolation> {
    let domain_crates: BTreeSet<&str> = workspace
        .members
        .iter()
        .filter(|member| member.domain.is_some())
        .map(|member| member.name.as_str())
        .collect();
    // The core of each feature, or what stands on it.
    let cores: Vec<&str> = domain_crates
        .iter()
        .copied()
        .filter(|core| {
            !workspace.members.iter().any(|member| {
                member.domain.is_some()
                    && member.dependencies.contains(*core)
                    && features.get(member.name.as_str()) == features.get(core)
            })
        })
        .collect();
    // Whether the directory of each feature holds one.
    let mut directories: BTreeMap<&str, bool> = BTreeMap::new();
    let mut servers_without: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut violations = Vec::new();
    for member in &workspace.members {
        let name = member.name.as_str();
        if let Some(directory) = feature_directory(member) {
            *directories.entry(directory).or_default() |= member.domain.is_some();
        }
        let feature = features.get(name);
        let named = member
            .dependencies
            .iter()
            .map(String::as_str)
            .filter(|dependency| domain_crates.contains(dependency));
        if name.ends_with("_server") && feature.is_some() {
            let without: Vec<&str> = cores
                .iter()
                .copied()
                .filter(|core| features.get(core) == feature)
                .filter(|core| !member.dependencies.contains(*core))
                .collect();
            if !without.is_empty() {
                servers_without.insert(name, without);
            }
        } else if let Some(open) = open_to(member) {
            // One of another feature is a crossing, and not told twice.
            violations.extend(
                named
                    .filter(|dependency| !open.contains(dependency))
                    .filter(|dependency| feature.is_none() || features.get(dependency) == feature)
                    .map(|dependency| BoundaryViolation::NamesADomainCrate {
                        name: name.to_owned(),
                        dependency: dependency.to_owned(),
                    }),
            );
        }
    }
    let without = directories.into_iter().filter(|(_, holds_one)| !holds_one);
    violations.extend(
        without.map(|(feature, _)| BoundaryViolation::NoDomainCrate {
            feature: feature.to_owned(),
        }),
    );
    for (name, without) in &servers_without {
        if !SERVERS_LET_OFF.contains(name) {
            violations.extend(
                without
                    .iter()
                    .map(|core| BoundaryViolation::ServerWithoutCore {
                        name: (*name).to_owned(),
                        core: (*core).to_owned(),
                    }),
            );
        }
    }
    for name in SERVERS_LET_OFF {
        if !servers_without.contains_key(name) {
            violations.push(BoundaryViolation::ServerNoLongerLetOff {
                name: name.to_owned(),
            });
        }
    }
    violations
}

/// The domain crates that an `_api`, a `_client` or a crate of HQ may name.
/// `None` for every other crate, which may name any.
fn open_to(member: &Member) -> Option<&'static [&'static str]> {
    match place(&member.dir) {
        Some(Place::Group { group: HQ, .. } | Place::TopLevel(HQ)) => Some(&OPEN_TO_HQ),
        _ if member.name.ends_with("_api") || member.name.ends_with("_client") => Some(&[]),
        _ => None,
    }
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
                && !(member.name == PUTS_TOGETHER && dependency.ends_with("_api"))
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
    /// No crate in the directory of a feature declares a domain.
    NoDomainCrate { feature: String },
    /// The `_server` of a feature does not name `core`, a domain crate of it that no other one depends on,
    /// and is not let off.
    ServerWithoutCore { name: String, core: String },
    /// A server of [`SERVERS_LET_OFF`] names the core of its feature, or is gone, and stays on the list.
    ServerNoLongerLetOff { name: String },
    /// An `_api`, a `_client` or a crate of HQ names a domain crate that is not open to it.
    NamesADomainCrate { name: String, dependency: String },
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
            Self::NoDomainCrate { feature } => write!(
                f,
                "no crate in `crates/{feature}/` says its `domain` under `[package.metadata.komrade]`, \
                 and the core of the feature does"
            ),
            Self::ServerWithoutCore { name, core } => write!(
                f,
                "`{name}` does not depend on `{core}`, which is the core of its feature or stands on it, \
                 and a `_server` owns the core"
            ),
            Self::ServerNoLongerLetOff { name } => write!(
                f,
                "`{name}` is let off naming the core of its feature, and names it now, or is gone: \
                 take it off the list"
            ),
            Self::NamesADomainCrate { name, dependency } => write!(
                f,
                "`{name}` depends on the domain crate `{dependency}`: an `_api`, a `_client` and HQ know what travels, \
                 and no core. HQ alone may name {}",
                OPEN_TO_HQ.map(|name| format!("`{name}`")).join(" and ")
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

    /// A workspace with the dependency and the server that are let off, and the crates `members`.
    fn workspace(members: Vec<Member>) -> Workspace {
        let mut all = vec![
            member("komrade_sessions/komrade_machine", &["komrade_workspaces"]),
            domain_crate("komrade_workspaces/komrade_workspaces", "workspaces", &[]),
            domain_crate("komrade_sessions/komrade_session", "sessions", &[]),
            member("komrade_sessions/komrade_sessions_server", &[]),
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
        let violations = violations(&workspace(vec![
            domain_crate("komrade_review/komrade_review", "review", &[]),
            member(
                "komrade_review/komrade_review_server",
                &["komrade_review", "komrade_workspaces"],
            ),
        ]));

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
        let mut workspace = workspace(vec![domain_crate(
            "komrade_fleet/komrade_fleet",
            "fleet",
            &[],
        )]);
        workspace.members[0]
            .dependencies
            .insert("komrade_fleet".to_owned());

        assert_eq!(violations(&workspace).len(), 1);
    }

    #[test]
    fn a_new_directory_of_crates_is_a_feature() {
        let violations = violations(&workspace(vec![domain_crate(
            "komrade_weather/komrade_weather",
            "weather",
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
            domain_crate("komrade_review/komrade_review", "review", &[]),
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
            member("komrade_daemon", &both),
        ]);

        assert_eq!(violations(&workspace), []);
    }

    #[test]
    fn what_puts_features_together_names_their_apis_alone_and_no_feature_names_it() {
        let violations = violations(&workspace(vec![
            member("komrade_sessions/komrade_sessions_api", &[]),
            member(
                "komrade_workspaces/komrade_workspaces_api",
                &["komrade_start_api"],
            ),
            member(
                "komrade_start_api",
                &[
                    "komrade_sessions_api",
                    "komrade_workspaces_api",
                    "komrade_workspaces",
                ],
            ),
            member("komrade_daemon", &["komrade_start_api"]),
        ]));

        let names: Vec<_> = violations.iter().map(ToString::to_string).collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert!(names[0].starts_with(
            "`komrade_workspaces_api` is of the feature `komrade_workspaces`, and depends on `komrade_start_api`"
        ));
        assert!(names[1].starts_with(
            "`komrade_start_api` is of the feature `komrade_start_api`, and depends on `komrade_workspaces`"
        ));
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
                "komrade_sessions/komrade_agent_status",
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
             it may name `kibernetika_apimachinery`, `komrade_ddd`, `komrade_kernel`, `komrade_text`, and what says \
             the same `domain` in its `Cargo.toml`"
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

        assert_eq!(
            violations,
            [
                ("komrade_review", "workspaces"),
                ("komrade_agents", "session"),
                ("komrade_archive", "archive"),
            ]
            .map(|(name, domain)| BoundaryViolation::OfAnotherDomain {
                name: name.to_owned(),
                domain: domain.to_owned(),
            })
        );
        assert_eq!(
            violations[1].to_string(),
            "`komrade_agents` says `domain = \"session\"` in its `Cargo.toml`, and that is not the feature it lives in, \
             or there is no `crates/komrade_session/`"
        );
    }

    #[test]
    fn a_feature_without_a_domain_crate_fails() {
        // `komrade_agents` is one of the sessions, and does not live in their directory.
        let mut workspace = workspace(vec![domain_crate("komrade_agents", "sessions", &[])]);
        workspace.members[2].domain = None;

        assert_eq!(
            violations(&workspace),
            [BoundaryViolation::NoDomainCrate {
                feature: "komrade_sessions".to_owned()
            }]
        );
    }

    #[test]
    fn a_server_that_names_only_what_is_below_the_core_of_its_feature_fails() {
        let violations = violations(&workspace(vec![
            domain_crate(
                "komrade_review/komrade_review",
                "review",
                &["komrade_review_diff"],
            ),
            domain_crate("komrade_review/komrade_review_diff", "review", &[]),
            member(
                "komrade_review/komrade_review_server",
                &["komrade_review_diff"],
            ),
            member("komrade_control/komrade_control_server", &[]),
        ]));

        assert_eq!(
            violations,
            [BoundaryViolation::ServerWithoutCore {
                name: "komrade_review_server".to_owned(),
                core: "komrade_review".to_owned(),
            }]
        );
        assert_eq!(
            violations[0].to_string(),
            "`komrade_review_server` does not depend on `komrade_review`, which is the core of its feature or stands \
             on it, and a `_server` owns the core"
        );
    }

    #[test]
    fn a_server_that_lacks_two_is_told_both() {
        let violations = violations(&workspace(vec![
            domain_crate("komrade_review/komrade_review", "review", &[]),
            domain_crate("komrade_review/komrade_review_inbox", "review", &[]),
            member("komrade_review/komrade_review_server", &[]),
        ]));

        assert_eq!(
            violations,
            ["komrade_review", "komrade_review_inbox"].map(|core| {
                BoundaryViolation::ServerWithoutCore {
                    name: "komrade_review_server".to_owned(),
                    core: core.to_owned(),
                }
            })
        );
    }

    #[test]
    fn a_server_that_is_let_off_and_names_its_core_fails() {
        let mut workspace = workspace(vec![]);
        workspace.members[3]
            .dependencies
            .insert("komrade_session".to_owned());

        assert_eq!(
            violations(&workspace),
            [BoundaryViolation::ServerNoLongerLetOff {
                name: "komrade_sessions_server".to_owned()
            }]
        );
    }

    #[test]
    fn an_api_a_client_and_hq_name_no_domain_crate_but_those_open_to_hq() {
        let open = domain_crate("komrade_agents", "sessions", &[]);
        let both = ["komrade_agents", "komrade_session"];

        let violations = violations(&workspace(vec![
            open,
            member("komrade_sessions/komrade_sessions_api", &["komrade_agents"]),
            member(
                "komrade_sessions/komrade_sessions_client",
                &["komrade_session"],
            ),
            member("komrade_hq/komrade_hq_start", &both),
            Member {
                dir: PathBuf::from("komrade_hq"),
                ..member("komrade_hq", &both)
            },
        ]));

        assert_eq!(
            violations,
            [
                ("komrade_sessions_api", "komrade_agents"),
                ("komrade_sessions_client", "komrade_session"),
                ("komrade_hq_start", "komrade_session"),
                ("komrade_hq", "komrade_session"),
            ]
            .map(|(name, dependency)| BoundaryViolation::NamesADomainCrate {
                name: name.to_owned(),
                dependency: dependency.to_owned(),
            })
        );
    }
}
