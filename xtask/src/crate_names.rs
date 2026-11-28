//! The check that every new crate is named and placed as `crates.md` says, under "Names".
//!
//! A crate name starts with `komrade_` and uses lowercase letters, digits and underscores.
//! Its directory carries its full name: a deliverable lives at the top level, as `komrade_desktop/`,
//! a library in `crates/`, as `crates/komrade_desktop_state/`, and the crates of one group share a directory
//! named after the group, as `crates/komrade_review/komrade_review_api/`.
//! A crate whose name belongs to a group, because it is the group's name or starts with it and `_`,
//! lives in that group's directory once the group has one.
//! No crate lives inside the directory of another crate.
//!
//! The crates that exist today keep their names and their place: [`EXISTING`] lists them, and they pass.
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

/// The prefix of every new crate name.
pub const PREFIX: &str = "komrade_";

/// The crates that exist today, which keep their hyphenated names and their place.
///
/// No name joins this list: a new crate follows the rules.
pub const EXISTING: [&str; 31] = [
    "kibernetika-apimachinery",
    "kibernetika-controller-runtime",
    "komrade",
    "komrade-agent",
    "komrade-api-client",
    "komrade-api-server",
    "komrade-api-spec",
    "komrade-check-git",
    "komrade-console",
    "komrade-counter",
    "komrade-daemon",
    "komrade-dev",
    "komrade-dirs",
    "komrade-factory",
    "komrade-git",
    "komrade-github",
    "komrade-issue",
    "komrade-kernel",
    "komrade-logging",
    "komrade-machine",
    "komrade-menubar",
    "komrade-net",
    "komrade-orchestrator",
    "komrade-protocol",
    "komrade-pty",
    "komrade-session",
    "komrade-session-picker",
    "komrade-store-sqlite",
    "komrade-tmux",
    "komrade-tmux-layout",
    "komrade-workflow",
];

/// Whether a crate is one of those that exist today, and stand outside the rules of new crates.
pub fn is_existing(name: &str) -> bool {
    EXISTING.contains(&name)
}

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
        if !name.starts_with(PREFIX) {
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
        match place(&member.dir) {
            Some(place) if place.carries(name) => {
                if let Place::Crates(_) = place
                    && let Some(group) = groups.iter().find(|group| belongs_to(name, group))
                {
                    violations.push(NameViolation::OutsideGroup {
                        name: name.clone(),
                        dir: member.dir.clone(),
                        group: group.clone(),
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
    /// Whether a crate of this name may live here: the last directory is its name,
    /// and a group directory is the name of a group it belongs to.
    fn carries(&self, crate_name: &str) -> bool {
        match *self {
            Place::TopLevel(name) | Place::Crates(name) => name == crate_name,
            Place::Group { group, name } => name == crate_name && belongs_to(crate_name, group),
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
    /// The crate lives directly in `crates/`, and belongs to a group that has a directory.
    OutsideGroup {
        name: String,
        dir: PathBuf,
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
                "`{name}` does not start with `{PREFIX}`, and is not one of the crates that exist today"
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
        Workspace {
            root: PathBuf::from("/repo"),
            members: existing
                .iter()
                .map(|(name, dir)| (*name, dir.as_str()))
                .chain(members.iter().copied())
                .map(|(name, dir)| Member {
                    dir: PathBuf::from(dir),
                    ..Member::alone(name)
                })
                .collect(),
        }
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
            .retain(|member| member.name != "komrade-console");

        assert_eq!(
            violations(&workspace),
            [NameViolation::NoLongerExists {
                name: "komrade-console".to_owned()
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
    fn a_library_in_its_own_directory_passes() {
        assert_eq!(
            violations(&workspace(&[(
                "komrade_desktop_state",
                "crates/komrade_desktop_state"
            )])),
            []
        );
    }

    #[test]
    fn a_deliverable_at_the_top_level_passes() {
        assert_eq!(
            violations(&workspace(&[("komrade_desktop", "komrade_desktop")])),
            []
        );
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
        assert!(is_existing("komrade-kernel"));
        assert!(!is_existing("komrade_review"));
    }
}
