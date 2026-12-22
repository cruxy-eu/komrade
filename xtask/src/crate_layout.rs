//! The crate tables of `crates.md`, and the check that every new crate depends on what its row lists.
//!
//! The tables of the new crates read `| `komrade_review_api` | what it holds | `komrade_control_api`, `komrade_kernel` |`,
//! under the header `| Crate | Holds | Depends on |`, and `—` lists no crate.
//! The check compares a crate's dependencies on other workspace crates with its row, both ways:
//! a dependency the row does not list fails, and so does a listed dependency the crate does not have.
//! A row for a crate that does not exist yet is a plan, and passes.
//! So does a dependency that a row lists on such a crate: a crate cannot depend on what is not there yet.
//! The planned crate has a row of its own, so a name that no row and no crate carries still fails.
//!
//! The hyphenated crates that the plan removes have no such row, as `crates.md` says under "Checks",
//! and the check passes over them.
//! The tooling in `xtask/` is not product code, and needs no row either.
//!
//! The middle cell of a row says "This crate does IO" for a crate of the IO edge.
//! Every other crate with a row is sans-IO, and the check in `sans_io` holds it to that.
//!
//! What the check does not catch:
//!
//! - A dev-dependency. Only what a crate builds with counts.
//! - A cell with a `|` in it, which splits the row; the row then has too many cells, and fails to read.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use crate::crate_names;
use crate::table::{self, Row};
use crate::workspace::Workspace;

/// Where the crate tables live, relative to the workspace root.
pub const PATH: &str = "docs/specs/architecture/crates.md";

/// The header row that starts a table of new crates.
const HEADER: &str = "| Crate | Holds | Depends on |";

/// The cell that lists no crate.
const NONE: &str = "—";

/// The words with which a row marks a crate of the IO edge.
pub const DOES_IO: &str = "This crate does IO";

/// Every row of every table of new crates, by crate name.
pub struct CrateLayout {
    rows: BTreeMap<String, CrateRow>,
}

/// What one row says about its crate.
struct CrateRow {
    /// Whether the row marks the crate as one that does IO.
    does_io: bool,
    dependencies: BTreeSet<String>,
}

impl CrateLayout {
    pub fn load(root: &Path) -> Result<Self, CrateLayoutError> {
        let text = std::fs::read_to_string(root.join(PATH)).map_err(|error| {
            CrateLayoutError::Unreadable {
                reason: error.to_string(),
            }
        })?;
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Self, CrateLayoutError> {
        let mut rows = BTreeMap::new();
        for row in table::rows(text, HEADER) {
            let (name, crate_row) = parse_row(&row)?;
            if rows.insert(name.clone(), crate_row).is_some() {
                return Err(CrateLayoutError::TwoRows {
                    line: row.line,
                    name,
                });
            }
        }
        if rows.is_empty() {
            return Err(CrateLayoutError::NoTables);
        }
        Ok(CrateLayout { rows })
    }

    /// Whether a crate has a row.
    pub fn has_row(&self, name: &str) -> bool {
        self.rows.contains_key(name)
    }

    /// Whether the row of a crate says that the crate does IO.
    /// `None` for a crate without a row.
    pub fn does_io(&self, name: &str) -> Option<bool> {
        self.rows.get(name).map(|row| row.does_io)
    }

    /// Every crate with a row, with the crates that its row lists.
    pub fn rows(&self) -> impl Iterator<Item = (&str, impl Iterator<Item = &str>)> {
        self.rows
            .iter()
            .map(|(name, row)| (name.as_str(), row.dependencies.iter().map(String::as_str)))
    }

    /// Everything in which the new crates of the workspace differ from the tables.
    pub fn violations(&self, workspace: &Workspace) -> Vec<LayoutViolation> {
        let exists = |name: &str| workspace.members.iter().any(|member| member.name == name);
        let mut violations = Vec::new();
        let new_crates = workspace
            .members
            .iter()
            .filter(|member| !member.is_tooling() && !crate_names::is_existing(&member.name));
        for member in new_crates {
            let name = &member.name;
            let Some(row) = self.rows.get(name) else {
                violations.push(LayoutViolation::NoRow { name: name.clone() });
                continue;
            };
            for dependency in member.dependencies.difference(&row.dependencies) {
                violations.push(LayoutViolation::Unlisted {
                    name: name.clone(),
                    dependency: dependency.clone(),
                });
            }
            for dependency in row.dependencies.difference(&member.dependencies) {
                // A crate that the tables plan, and the workspace does not hold yet, is a dependency to come.
                if self.has_row(dependency) && !exists(dependency) {
                    continue;
                }
                violations.push(LayoutViolation::Missing {
                    name: name.clone(),
                    dependency: dependency.clone(),
                });
            }
        }
        violations
    }
}

fn parse_row(row: &Row<'_>) -> Result<(String, CrateRow), CrateLayoutError> {
    let malformed = || CrateLayoutError::MalformedRow { line: row.line };
    let [name, holds, dependencies] = row.cells[..] else {
        return Err(malformed());
    };
    let Some(name) = table::crate_name(name) else {
        return Err(malformed());
    };
    let dependencies = if dependencies == NONE {
        BTreeSet::new()
    } else {
        let Some(names) = table::crate_names(dependencies) else {
            return Err(malformed());
        };
        names.into_iter().collect()
    };
    let crate_row = CrateRow {
        does_io: holds.contains(DOES_IO),
        dependencies,
    };
    Ok((name, crate_row))
}

/// A way in which a new crate of the workspace differs from the crate tables.
#[derive(Debug, PartialEq)]
pub enum LayoutViolation {
    /// The crate has no row.
    NoRow { name: String },
    /// The crate depends on a crate that its row does not list.
    Unlisted { name: String, dependency: String },
    /// The crate's row lists a crate that it does not depend on.
    Missing { name: String, dependency: String },
}

impl fmt::Display for LayoutViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoRow { name } => write!(f, "`{name}` has no row in {PATH}"),
            Self::Unlisted { name, dependency } => write!(
                f,
                "`{name}` depends on `{dependency}`, which its row in {PATH} does not list"
            ),
            Self::Missing { name, dependency } => write!(
                f,
                "the row of `{name}` in {PATH} lists `{dependency}`, which `{name}` does not depend on"
            ),
        }
    }
}

/// Why the crate tables could not be read.
#[derive(Debug, thiserror::Error)]
pub enum CrateLayoutError {
    #[error("{PATH} cannot be read: {reason}")]
    Unreadable { reason: String },
    #[error("{PATH} has no table that starts with `{HEADER}`")]
    NoTables,
    #[error(
        "{PATH}:{line}: a row of a crate table has three cells: \
         the crate in backticks, what it holds, and its dependencies in backticks or `{NONE}`"
    )]
    MalformedRow { line: usize },
    #[error("{PATH}:{line}: `{name}` has a second row")]
    TwoRows { line: usize, name: String },
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::workspace::Member;

    const TABLES: &str = "\
# Crate layout

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_kernel` | The shared kernel. | — |
| `komrade_review_diff` | The diff. | — |
| `komrade_review` | Review. | `komrade_review_diff`, `komrade_kernel` |

Some prose in between.

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_review_server` | The edge of review. This crate does IO. | `komrade_review` |
| `komrade_review_feed_webhook` | Later. This crate does IO. | `komrade_review` |

| Crate | Holds | What changes |
|---|---|---|
| `komrade-factory` | The old factory. | Not a table of new crates. |
";

    fn member(name: &str, dependencies: &[&str]) -> Member {
        Member {
            dependencies: dependencies
                .iter()
                .map(|&dependency| dependency.to_owned())
                .collect(),
            ..Member::alone(name)
        }
    }

    fn following_the_tables() -> Vec<Member> {
        vec![
            member("komrade_kernel", &[]),
            member("komrade_review_diff", &[]),
            member("komrade_review", &["komrade_review_diff", "komrade_kernel"]),
            member("komrade_review_server", &["komrade_review"]),
        ]
    }

    #[test]
    fn a_workspace_that_follows_the_tables_passes() {
        let layout = CrateLayout::parse(TABLES).unwrap();

        assert_eq!(
            layout.violations(&Workspace::of(following_the_tables())),
            []
        );
    }

    #[test]
    fn a_dependency_the_row_does_not_list_fails() {
        let layout = CrateLayout::parse(TABLES).unwrap();
        let mut members = following_the_tables();
        members[1] = member("komrade_review_diff", &["komrade_kernel"]);

        assert_eq!(
            layout.violations(&Workspace::of(members)),
            [LayoutViolation::Unlisted {
                name: "komrade_review_diff".to_owned(),
                dependency: "komrade_kernel".to_owned()
            }]
        );
    }

    #[test]
    fn a_listed_dependency_the_crate_does_not_have_fails() {
        let layout = CrateLayout::parse(TABLES).unwrap();
        let mut members = following_the_tables();
        members[2] = member("komrade_review", &["komrade_review_diff"]);

        let violations = layout.violations(&Workspace::of(members));

        assert_eq!(
            violations,
            [LayoutViolation::Missing {
                name: "komrade_review".to_owned(),
                dependency: "komrade_kernel".to_owned()
            }]
        );
        assert_eq!(
            violations[0].to_string(),
            "the row of `komrade_review` in docs/specs/architecture/crates.md lists `komrade_kernel`, \
             which `komrade_review` does not depend on"
        );
    }

    #[test]
    fn a_listed_dependency_on_a_crate_that_does_not_exist_yet_passes() {
        let layout = CrateLayout::parse(TABLES).unwrap();
        let members = vec![member("komrade_review_server", &[])];

        assert_eq!(layout.violations(&Workspace::of(members)), []);
    }

    #[test]
    fn a_listed_dependency_that_no_row_and_no_crate_carries_fails() {
        let layout = CrateLayout::parse(
            "| Crate | Holds | Depends on |\n|---|---|---|\n\
             | `komrade_review` | Review. | `komrade-kernal` |\n",
        )
        .unwrap();

        assert_eq!(
            layout.violations(&Workspace::of(vec![member("komrade_review", &[])])),
            [LayoutViolation::Missing {
                name: "komrade_review".to_owned(),
                dependency: "komrade-kernal".to_owned()
            }]
        );
    }

    #[test]
    fn a_new_crate_without_a_row_fails() {
        let layout = CrateLayout::parse(TABLES).unwrap();
        let mut members = following_the_tables();
        members.push(member("komrade_review_git", &[]));

        assert_eq!(
            layout.violations(&Workspace::of(members)),
            [LayoutViolation::NoRow {
                name: "komrade_review_git".to_owned()
            }]
        );
    }

    #[test]
    fn the_crates_of_today_and_the_tooling_need_no_row() {
        let layout = CrateLayout::parse(TABLES).unwrap();
        let mut members = following_the_tables();
        members.push(member(
            "komrade-factory",
            &["komrade_review", "komrade_git"],
        ));
        members.push(Member {
            dir: PathBuf::from("xtask"),
            ..Member::alone("komrade_checks")
        });

        assert_eq!(layout.violations(&Workspace::of(members)), []);
    }

    #[test]
    fn a_row_without_three_cells_is_malformed() {
        let text = "| Crate | Holds | Depends on |\n|---|---|---|\n| `komrade_review` | — |\n";

        let error = CrateLayout::parse(text).err().unwrap();

        assert!(matches!(error, CrateLayoutError::MalformedRow { line: 3 }));
    }

    #[test]
    fn a_dependency_outside_backticks_is_malformed() {
        let text = "| Crate | Holds | Depends on |\n|---|---|---|\n\
                    | `komrade_review` | Review. | `komrade_review_diff`, the kernel |\n";

        let error = CrateLayout::parse(text).err().unwrap();

        assert!(matches!(error, CrateLayoutError::MalformedRow { line: 3 }));
    }

    #[test]
    fn a_crate_with_two_rows_fails() {
        let text = "| Crate | Holds | Depends on |\n|---|---|---|\n\
                    | `komrade_review` | A. | — |\n| `komrade_review` | B. | — |\n";

        let error = CrateLayout::parse(text).err().unwrap();

        assert!(matches!(error, CrateLayoutError::TwoRows { line: 4, .. }));
    }

    #[test]
    fn a_text_without_crate_tables_fails() {
        let error = CrateLayout::parse("# Crate layout\n").err().unwrap();

        assert!(matches!(error, CrateLayoutError::NoTables));
    }

    #[test]
    fn a_row_marks_a_crate_that_does_io() {
        let layout = CrateLayout::parse(TABLES).unwrap();

        assert_eq!(layout.does_io("komrade_review_server"), Some(true));
        assert_eq!(layout.does_io("komrade_review"), Some(false));
        assert_eq!(layout.does_io("komrade-factory"), None);
    }

    #[test]
    fn the_crate_tables_of_this_repository_parse() {
        let layout =
            CrateLayout::parse(include_str!("../../docs/specs/architecture/crates.md")).unwrap();

        assert_eq!(layout.does_io("komrade_review"), Some(false));
        assert_eq!(layout.does_io("komrade_review_server"), Some(true));
        assert_eq!(layout.does_io("komrade_kernel"), Some(false));
        assert_eq!(layout.does_io("komrade_git"), Some(true));
        assert_eq!(layout.does_io("komrade-factory"), None);
        assert_eq!(layout.does_io("komrade_hq_inbox"), Some(false));
        assert_eq!(layout.does_io("komrade_hq_theme"), Some(true));
    }
}
