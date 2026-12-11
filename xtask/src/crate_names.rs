//! The check that every new crate is named and placed as `crates.md` says, under "Names".
//!
//! A crate name starts with `komrade_`, or with `kibernetika_` for the Kubernetes-like crates, and uses lowercase
//! letters, digits and underscores. `komrade`, the binary of the CLI, carries the name of the product alone.
//! Its directory carries its full name: a deliverable lives at the top level, as `komrade_hq/`,
//! a library in `crates/`, as `crates/komrade_events/`, and the crates of one group share a directory
//! named after the group, as `crates/komrade_review/komrade_review_api/`.
//! A crate whose name belongs to a group, because it is the group's name or starts with it and `_`,
//! lives in that group's directory once the group has one.
//! A crate whose name does not start with the group's may still be one of it, as `komrade_machine` is of
//! `komrade_sessions`: it declares the group in its manifest, and then lives in that group's directory.
//! Only the groups of [`GROUPS_OF_OTHER_NAMES`] may be declared, and only by a crate whose name belongs to no other
//! group, so that a declaration is no way around the names.
//! No crate lives inside the directory of another crate.
//!
//! The hyphenated crates that the plan removes keep their names and their place until they go:
//! [`EXISTING`] lists them, and they pass.
//! The list only shrinks: a name on it that the workspace no longer holds fails, so that it is taken off.
//! The tooling is an exception to where a crate lives, and not to its name: `xtask/` holds `komrade_checks`,
//! and no other crate, as [`TOOLING`](crate::workspace::TOOLING) says.
//!
//! What the check does not catch:
//!
//! - A library at the top level, or a deliverable under `crates/`. The check does not read what a crate builds.
//! - A crate that belongs to a group whose directory does not exist yet. Until a group has one, its crates may
//!   live directly in `crates/`.

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Component, Path, PathBuf};

use crate::workspace::{TOOLING, TOOLING_CRATE, Workspace};

/// The prefix of the crate names of komrade.
pub const PREFIX: &str = "komrade_";

/// The prefix of the Kubernetes-like crates.
pub const KIBERNETIKA_PREFIX: &str = "kibernetika_";

/// What a crate name starts with.
pub const PREFIXES: [&str; 2] = [PREFIX, KIBERNETIKA_PREFIX];

/// The name of the product, which the binary of the CLI carries alone.
pub const PRODUCT: &str = "komrade";

/// The hyphenated crates that the plan removes, which keep their names and their place until they go.
///
/// No name joins this list: a new crate follows the rules.
pub const EXISTING: [&str; 15] = [
    "komrade-agent",
    "komrade-api-client",
    "komrade-api-server",
    "komrade-api-spec",
    "komrade-check-git",
    "komrade-counter",
    "komrade-daemon",
    "komrade-factory",
    "komrade-issue",
    "komrade-net",
    "komrade-orchestrator",
    "komrade-protocol",
    "komrade-session-picker",
    "komrade-store-sqlite",
    "komrade-workflow",
];

/// Whether a crate is one of the hyphenated crates that the plan removes, and stand outside the rules.
pub fn is_existing(name: &str) -> bool {
    EXISTING.contains(&name)
}

/// The groups that `crates.md` gives crates whose names do not start with the group's: the only groups a crate may
/// declare. `komrade_sessions` holds `komrade_session`, `komrade_session_files`, `komrade_session_conformance` and
/// `komrade_machine`, and `komrade_fleet` holds `komrade_mesh` and `komrade_mesh_protocol`.
pub const GROUPS_OF_OTHER_NAMES: [&str; 2] = ["komrade_fleet", "komrade_sessions"];

/// The directory that holds every library.
const CRATES: &str = "crates";

/// Every crate whose name or directory breaks the rules.
pub fn violations(workspace: &Workspace) -> Vec<NameViolation> {
    let crate_dirs: BTreeSet<&Path> = workspace
        .members
        .iter()
        .map(|member| member.dir.as_path())
        .collect();
    let groups = groups(workspace);
    let mut violations = Vec::new();
    for name in EXISTING {
        if !workspace.members.iter().any(|member| member.name == name) {
            violations.push(NameViolation::NoLongerExists {
                name: name.to_owned(),
            });
        }
    }
    for member in workspace
        .members
        .iter()
        .filter(|member| !is_existing(&member.name))
    {
        let name = &member.name;
        if name != PRODUCT && !PREFIXES.iter().any(|prefix| name.starts_with(prefix)) {
            violations.push(NameViolation::NoPrefix { name: name.clone() });
        }
        if !name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        {
            violations.push(NameViolation::NotSnakeCase { name: name.clone() });
        }
        if member.is_tooling() {
            if name != TOOLING_CRATE {
                violations.push(NameViolation::OtherTooling { name: name.clone() });
            }
            continue;
        }
        let mut declared = member.group.as_deref();
        if let Some(group) = declared {
            let own = groups
                .iter()
                .find(|own| own.as_str() != group && belongs_to(name, own));
            if let Some(own) = own {
                violations.push(NameViolation::DeclaresAnotherGroup {
                    name: name.clone(),
                    group: group.to_owned(),
                    own: own.clone(),
                });
                declared = None;
            } else if !GROUPS_OF_OTHER_NAMES.contains(&group) {
                violations.push(NameViolation::DeclaresUnknownGroup {
                    name: name.clone(),
                    group: group.to_owned(),
                });
                declared = None;
            }
        }
        match place(&member.dir) {
            Some(place) if place.carries(name, declared) => {
                if let Place::Crates(_) = place
                    && let Some(group) = declared.or_else(|| {
                        groups
                            .iter()
                            .map(String::as_str)
                            .find(|group| belongs_to(name, group))
                    })
                {
                    violations.push(NameViolation::OutsideGroup {
                        name: name.clone(),
                        dir: member.dir.clone(),
                        group: group.to_owned(),
                    });
                }
            }
            _ => violations.push(NameViolation::Elsewhere {
                name: name.clone(),
                dir: member.dir.clone(),
            }),
        }
        if let Some(outer) = member
            .dir
            .parent()
            .filter(|outer| crate_dirs.contains(outer))
        {
            violations.push(NameViolation::InsideCrate {
                name: name.clone(),
                dir: member.dir.clone(),
                outer: outer.to_path_buf(),
            });
        }
    }
    violations
}

/// The groups that have a directory: each directory under `crates/` that holds a crate one level down.
fn groups(workspace: &Workspace) -> BTreeSet<String> {
    workspace
        .members
        .iter()
        .filter_map(|member| match place(&member.dir)? {
            Place::Group { group, .. } => Some(group.to_owned()),
            _ => None,
        })
        .collect()
}

/// Whether a crate name belongs to a group: it is the group's name, or starts with it and `_`.
fn belongs_to(name: &str, group: &str) -> bool {
    name.strip_prefix(group)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('_'))
}

/// Where a directory is, for the shapes a crate may live in.
enum Place<'a> {
    /// `<name>`, at the top level.
    TopLevel(&'a str),
    /// `crates/<name>`.
    Crates(&'a str),
    /// `crates/<group>/<name>`.
    Group { group: &'a str, name: &'a str },
}

impl Place<'_> {
    /// Whether a crate of this name, which declares the group `declared` or none, may live here:
    /// the last directory is its name, and a group directory is the name of a group it belongs to or declares.
    fn carries(&self, crate_name: &str, declared: Option<&str>) -> bool {
        match *self {
            Place::TopLevel(name) | Place::Crates(name) => name == crate_name,
            Place::Group { group, name } => {
                name == crate_name && (belongs_to(crate_name, group) || declared == Some(group))
            }
        }
    }
}

/// The place of a directory, or `None` for a shape no crate lives in.
fn place(dir: &Path) -> Option<Place<'_>> {
    let parts: Option<Vec<&str>> = dir
        .components()
        .map(|component| match component {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect();
    match parts?.as_slice() {
        [CRATES, name] => Some(Place::Crates(name)),
        [CRATES, group, name] => Some(Place::Group { group, name }),
        [name] if *name != CRATES => Some(Place::TopLevel(name)),
        _ => None,
    }
}

/// A crate named or placed against the rules.
#[derive(Debug, PartialEq)]
pub enum NameViolation {
    NoPrefix {
        name: String,
    },
    NotSnakeCase {
        name: String,
    },
    /// The crate lives in a directory that does not carry its name, or in a shape no crate lives in.
    Elsewhere {
        name: String,
        dir: PathBuf,
    },
    /// The crate lives directly in `crates/`, and belongs to a group that has a directory, or declares one.
    OutsideGroup {
        name: String,
        dir: PathBuf,
        group: String,
    },
    /// The crate declares a group, and its name belongs to another one.
    DeclaresAnotherGroup {
        name: String,
        group: String,
        own: String,
    },
    /// The crate declares a group that is none of [`GROUPS_OF_OTHER_NAMES`].
    DeclaresUnknownGroup {
        name: String,
        group: String,
    },
    /// The crate lives in the directory of another crate.
    InsideCrate {
        name: String,
        dir: PathBuf,
        outer: PathBuf,
    },
    /// A crate of [`EXISTING`] is gone from the workspace, and stays on the list.
    NoLongerExists {
        name: String,
    },
    /// The directory of the tooling holds a crate of another name than the one its exception names.
    OtherTooling {
        name: String,
    },
}

impl fmt::Display for NameViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoPrefix { name } => write!(
                f,
                "`{name}` starts with neither `{PREFIX}` nor `{KIBERNETIKA_PREFIX}`, \
                 and is not one of the hyphenated crates that the plan removes"
            ),
            Self::NotSnakeCase { name } => write!(
                f,
                "`{name}` holds a character other than a lowercase letter, a digit or an underscore"
            ),
            Self::Elsewhere { name, dir } => write!(
                f,
                "`{name}` lives in `{}`, and not in `{name}`, `{CRATES}/{name}` or `{CRATES}/<group>/{name}`",
                dir.display()
            ),
            Self::OutsideGroup { name, dir, group } => write!(
                f,
                "`{name}` lives in `{}`, and belongs to the group `{group}`, so it lives in `{CRATES}/{group}/{name}`",
                dir.display()
            ),
            Self::DeclaresAnotherGroup { name, group, own } => write!(
                f,
                "`{name}` declares the group `{group}`, and its name belongs to the group `{own}`"
            ),
            Self::DeclaresUnknownGroup { name, group } => write!(
                f,
                "`{name}` declares the group `{group}`, which is not one that holds crates of other names: {}",
                GROUPS_OF_OTHER_NAMES.join(", ")
            ),
            Self::InsideCrate { name, dir, outer } => write!(
                f,
                "`{name}` lives in `{}`, inside the directory of the crate in `{}`",
                dir.display(),
                outer.display()
            ),
            Self::NoLongerExists { name } => write!(
                f,
                "`{name}` is on the list of the crates that exist today, and the workspace no longer holds it; \
                 take it off the list"
            ),
            Self::OtherTooling { name } => write!(
                f,
                "`{name}` lives in `{TOOLING}`, which may hold `{TOOLING_CRATE}` alone"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Member;

    /// A workspace with the crates of today, in their places, and the crates `members`.
    fn workspace(members: &[(&str, &str)]) -> Workspace {
        let existing = EXISTING.map(|name| (name, format!("{CRATES}/{name}")));
        Workspace::of(
            existing
                .iter()
                .map(|(name, dir)| (*name, dir.as_str()))
                .chain(members.iter().copied())
                .map(|(name, dir)| Member {
                    dir: PathBuf::from(dir),
                    ..Member::alone(name)
                })
                .collect(),
        )
    }

    #[test]
    fn the_crates_of_today_pass() {
        assert_eq!(violations(&workspace(&[])), []);
    }

    #[test]
    fn a_crate_of_today_that_is_gone_fails() {
        let mut workspace = workspace(&[]);
        workspace
            .members
            .retain(|member| member.name != "komrade-counter");

        assert_eq!(
            violations(&workspace),
            [NameViolation::NoLongerExists {
                name: "komrade-counter".to_owned()
            }]
        );
    }

    #[test]
    fn a_new_crate_with_a_hyphen_fails() {
        assert_eq!(
            violations(&workspace(&[("komrade-review", "crates/komrade-review")])),
            [
                NameViolation::NoPrefix {
                    name: "komrade-review".to_owned()
                },
                NameViolation::NotSnakeCase {
                    name: "komrade-review".to_owned()
                },
            ]
        );
    }

    #[test]
    fn a_kibernetika_crate_passes() {
        assert_eq!(
            violations(&workspace(&[(
                "kibernetika_apimachinery",
                "crates/kibernetika_apimachinery"
            )])),
            []
        );
    }

    #[test]
    fn the_binary_of_the_cli_carries_the_name_of_the_product() {
        assert_eq!(violations(&workspace(&[("komrade", "komrade")])), []);
    }

    #[test]
    fn a_name_that_only_starts_like_the_product_fails() {
        assert_eq!(
            violations(&workspace(&[("komradeship", "crates/komradeship")])),
            [NameViolation::NoPrefix {
                name: "komradeship".to_owned()
            }]
        );
    }

    #[test]
    fn a_library_in_its_own_directory_passes() {
        assert_eq!(
            violations(&workspace(&[("komrade_events", "crates/komrade_events")])),
            []
        );
    }

    #[test]
    fn a_deliverable_at_the_top_level_passes() {
        assert_eq!(violations(&workspace(&[("komrade_hq", "komrade_hq")])), []);
    }

    #[test]
    fn the_crates_of_a_group_share_its_directory() {
        let workspace = workspace(&[
            ("komrade_review", "crates/komrade_review/komrade_review"),
            (
                "komrade_review_api",
                "crates/komrade_review/komrade_review_api",
            ),
            (
                "komrade_review_feed_poll",
                "crates/komrade_review/komrade_review_feed_poll",
            ),
        ]);

        assert_eq!(violations(&workspace), []);
    }

    #[test]
    fn a_crate_of_a_group_outside_its_directory_fails() {
        let workspace = workspace(&[
            ("komrade_review", "crates/komrade_review/komrade_review"),
            ("komrade_review_api", "crates/komrade_review_api"),
        ]);

        assert_eq!(
            violations(&workspace),
            [NameViolation::OutsideGroup {
                name: "komrade_review_api".to_owned(),
                dir: PathBuf::from("crates/komrade_review_api"),
                group: "komrade_review".to_owned(),
            }]
        );
    }

    #[test]
    fn a_name_that_only_starts_like_a_group_is_no_member_of_it() {
        let workspace = workspace(&[
            ("komrade_review", "crates/komrade_review/komrade_review"),
            ("komrade_reviewer", "crates/komrade_reviewer"),
        ]);

        assert_eq!(violations(&workspace), []);
    }

    /// A workspace with the crates of today and the crates `members`, each with the group it declares.
    fn declaring(members: &[(&str, &str, &str)]) -> Workspace {
        let mut workspace = workspace(&[]);
        workspace
            .members
            .extend(members.iter().map(|(name, dir, group)| Member {
                dir: PathBuf::from(dir),
                group: Some((*group).to_owned()),
                ..Member::alone(name)
            }));
        workspace
    }

    #[test]
    fn a_crate_that_declares_a_group_lives_in_its_directory() {
        let mut workspace = declaring(&[(
            "komrade_machine",
            "crates/komrade_sessions/komrade_machine",
            "komrade_sessions",
        )]);
        workspace.members.push(Member {
            dir: PathBuf::from("crates/komrade_sessions/komrade_sessions_api"),
            ..Member::alone("komrade_sessions_api")
        });

        assert_eq!(violations(&workspace), []);
    }

    #[test]
    fn a_crate_that_declares_a_group_outside_its_directory_fails() {
        let workspace = declaring(&[(
            "komrade_machine",
            "crates/komrade_machine",
            "komrade_sessions",
        )]);

        assert_eq!(
            violations(&workspace),
            [NameViolation::OutsideGroup {
                name: "komrade_machine".to_owned(),
                dir: PathBuf::from("crates/komrade_machine"),
                group: "komrade_sessions".to_owned(),
            }]
        );
    }

    #[test]
    fn a_crate_whose_name_belongs_to_another_group_cannot_declare_one() {
        let dir = "crates/komrade_sessions/komrade_review_api";
        let mut workspace = declaring(&[("komrade_review_api", dir, "komrade_sessions")]);
        workspace.members.push(Member {
            dir: PathBuf::from("crates/komrade_review/komrade_review"),
            ..Member::alone("komrade_review")
        });

        assert_eq!(
            violations(&workspace),
            [
                NameViolation::DeclaresAnotherGroup {
                    name: "komrade_review_api".to_owned(),
                    group: "komrade_sessions".to_owned(),
                    own: "komrade_review".to_owned(),
                },
                NameViolation::Elsewhere {
                    name: "komrade_review_api".to_owned(),
                    dir: PathBuf::from(dir)
                },
            ]
        );
    }

    #[test]
    fn a_group_that_holds_no_crates_of_other_names_cannot_be_declared() {
        let dir = "crates/komrade_bar/komrade_foo";
        let workspace = declaring(&[("komrade_foo", dir, "komrade_bar")]);

        assert_eq!(
            violations(&workspace),
            [
                NameViolation::DeclaresUnknownGroup {
                    name: "komrade_foo".to_owned(),
                    group: "komrade_bar".to_owned(),
                },
                NameViolation::Elsewhere {
                    name: "komrade_foo".to_owned(),
                    dir: PathBuf::from(dir)
                },
            ]
        );
    }

    #[test]
    fn a_crate_in_a_group_it_neither_belongs_to_nor_declares_fails() {
        let dir = "crates/komrade_sessions/komrade_machine";
        let workspace = declaring(&[("komrade_machine", dir, "komrade_fleet")]);

        assert_eq!(
            violations(&workspace),
            [NameViolation::Elsewhere {
                name: "komrade_machine".to_owned(),
                dir: PathBuf::from(dir)
            }]
        );
    }

    #[test]
    fn a_directory_that_does_not_carry_the_full_name_fails() {
        let dir = "crates/komrade_review/api";

        assert_eq!(
            violations(&workspace(&[("komrade_review_api", dir)])),
            [NameViolation::Elsewhere {
                name: "komrade_review_api".to_owned(),
                dir: PathBuf::from(dir)
            }]
        );
    }

    #[test]
    fn a_crate_in_the_directory_of_another_group_fails() {
        let dir = "crates/komrade_control/komrade_review_api";

        assert_eq!(
            violations(&workspace(&[("komrade_review_api", dir)])),
            [NameViolation::Elsewhere {
                name: "komrade_review_api".to_owned(),
                dir: PathBuf::from(dir)
            }]
        );
    }

    #[test]
    fn a_crate_nested_deeper_than_a_group_fails() {
        let dir = "crates/komrade_review/komrade_review_feed/komrade_review_feed_poll";

        assert_eq!(
            violations(&workspace(&[("komrade_review_feed_poll", dir)])),
            [NameViolation::Elsewhere {
                name: "komrade_review_feed_poll".to_owned(),
                dir: PathBuf::from(dir)
            }]
        );
    }

    #[test]
    fn a_crate_inside_another_crate_fails() {
        let workspace = workspace(&[
            ("komrade_review", "crates/komrade_review"),
            (
                "komrade_review_api",
                "crates/komrade_review/komrade_review_api",
            ),
        ]);

        assert_eq!(
            violations(&workspace),
            [
                NameViolation::OutsideGroup {
                    name: "komrade_review".to_owned(),
                    dir: PathBuf::from("crates/komrade_review"),
                    group: "komrade_review".to_owned(),
                },
                NameViolation::InsideCrate {
                    name: "komrade_review_api".to_owned(),
                    dir: PathBuf::from("crates/komrade_review/komrade_review_api"),
                    outer: PathBuf::from("crates/komrade_review"),
                },
            ]
        );
    }

    #[test]
    fn a_name_without_the_prefix_fails() {
        assert_eq!(
            violations(&workspace(&[("review", "crates/review")])),
            [NameViolation::NoPrefix {
                name: "review".to_owned()
            }]
        );
    }

    #[test]
    fn the_tooling_lives_in_xtask() {
        assert_eq!(violations(&workspace(&[("komrade_checks", "xtask")])), []);
    }

    #[test]
    fn xtask_holds_the_checks_and_no_other_crate() {
        assert_eq!(
            violations(&workspace(&[("komrade_lint", "xtask")])),
            [NameViolation::OtherTooling {
                name: "komrade_lint".to_owned()
            }]
        );
        assert_eq!(
            violations(&workspace(&[("checks", "xtask")])),
            [
                NameViolation::NoPrefix {
                    name: "checks".to_owned()
                },
                NameViolation::OtherTooling {
                    name: "checks".to_owned()
                },
            ]
        );
    }

    #[test]
    fn a_crate_below_xtask_is_no_tooling() {
        let dir = "xtask/komrade_checks_more";

        assert_eq!(
            violations(&workspace(&[("komrade_checks_more", dir)])),
            [NameViolation::Elsewhere {
                name: "komrade_checks_more".to_owned(),
                dir: PathBuf::from(dir)
            }]
        );
    }

    #[test]
    fn a_crate_of_today_is_known() {
        assert!(is_existing("komrade-daemon"));
        assert!(!is_existing("komrade_kernel"));
    }
}
