//! The crate tables of `crates.md` and of the file of each group below `crates/`, and the check that every new crate
//! has one row, and depends on what it lists.
//!
//! The tables of the new crates read `| `komrade_review_api` | what it holds | `komrade_control_api`, `komrade_kernel` |`,
//! under the header `| Crate | Holds | Depends on |`, and `—` lists no crate.
//! The check compares a crate's dependencies on other workspace crates with its row, both ways:
//! a dependency the row does not list fails, and so does a listed dependency the crate does not have.
//! A row for a crate that does not exist yet is a plan, and passes.
//! So does a dependency that a row lists on such a crate: a crate cannot depend on what is not there yet.
//! The planned crate has a row of its own, so a name that no row and no crate carries still fails.
//! A crate has one row in all of the files together: none fails, and so do two, also when they are in two files.
//! A row in `crates.md` itself fails, because the row of a crate goes in the file of its group.
//! A file of a group without a table fails too, because then its header is not the one that the check knows.
//!
//! The hyphenated crates that the plan removes have no such row, as `checks.md` says,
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

/// The directory with a file for each group of crates, relative to the workspace root.
pub const GROUPS: &str = "docs/specs/architecture/crates";

/// The rules for every crate, which have no row. It is read too, so that a row which a merge leaves there is seen.
const ENTRY: &str = "docs/specs/architecture/crates.md";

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

/// A file that may hold crate tables.
struct TableFile {
    /// Relative to the workspace root.
    path: String,
    text: String,
}

impl TableFile {
    fn read(root: &Path, path: String) -> Result<Self, CrateLayoutError> {
        match std::fs::read_to_string(root.join(&path)) {
            Ok(text) => Ok(TableFile { path, text }),
            Err(error) => Err(CrateLayoutError::Unreadable {
                path,
                reason: error.to_string(),
            }),
        }
    }
}

/// Where a row is: its file, relative to the workspace root, and its line there.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    file: String,
    line: usize,
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.file, self.line)
    }
}

/// What one row says about its crate.
struct CrateRow {
    place: Place,
    /// Whether the row marks the crate as one that does IO.
    does_io: bool,
    dependencies: BTreeSet<String>,
}

impl CrateLayout {
    pub fn load(root: &Path) -> Result<Self, CrateLayoutError> {
        let mut files = Vec::new();
        for path in group_files(root)? {
            files.push(TableFile::read(root, path)?);
        }
        let layout = Self::of(&files)?;
        layout.check_entry(&TableFile::read(root, ENTRY.to_owned())?)?;
        Ok(layout)
    }

    /// The layout that the files of the groups hold.
    fn of(files: &[TableFile]) -> Result<Self, CrateLayoutError> {
        let mut rows: BTreeMap<String, CrateRow> = BTreeMap::new();
        for file in files {
            let in_file = table::rows(&file.text, HEADER);
            if in_file.is_empty() {
                return Err(CrateLayoutError::NoTable {
                    path: file.path.clone(),
                });
            }
            for row in in_file {
                let place = Place {
                    file: file.path.clone(),
                    line: row.line,
                };
                let (name, crate_row) = parse_row(&row, place.clone())?;
                if let Some(first) = rows.get(&name) {
                    return Err(CrateLayoutError::TwoRows {
                        name,
                        first: first.place.clone(),
                        second: place,
                    });
                }
                rows.insert(name, crate_row);
            }
        }
        Ok(CrateLayout { rows })
    }

    /// Fails when `entry`, the rules for every crate, holds the row of one.
    fn check_entry(&self, entry: &TableFile) -> Result<(), CrateLayoutError> {
        let Some(row) = table::rows(&entry.text, HEADER).into_iter().next() else {
            return Ok(());
        };
        let place = Place {
            file: entry.path.clone(),
            line: row.line,
        };
        let (name, _) = parse_row(&row, place.clone())?;
        let file = self
            .group_file_of(&name)
            .map_or_else(|| format!("{GROUPS}/<group>.md"), str::to_owned);
        Err(CrateLayoutError::RowInEntry { name, place, file })
    }

    /// The file of the group that a crate belongs to: the one with its row, or else the one with the crates whose names
    /// start as its name does, `komrade_review_…`. `None` when its name does not say it.
    fn group_file_of(&self, name: &str) -> Option<&str> {
        if let Some(row) = self.rows.get(name) {
            return Some(&row.place.file);
        }
        let alike = |other: &str| {
            let parts = name.split('_').zip(other.split('_'));
            parts.take_while(|(part, other)| part == other).count()
        };
        // Almost every crate starts with `komrade`, so one part alone says nothing.
        let most = self.rows.keys().map(|other| alike(other)).max()?;
        let mut files = self
            .rows
            .iter()
            .filter(|(other, _)| most >= 2 && alike(other) == most)
            .map(|(_, row)| row.place.file.as_str());
        let file = files.next()?;
        files.all(|other| other == file).then_some(file)
    }

    /// The layout of one group whose file holds `text`.
    #[cfg(test)]
    pub fn parse(text: &str) -> Result<Self, CrateLayoutError> {
        Self::of(&[TableFile {
            path: format!("{GROUPS}/review.md"),
            text: text.to_owned(),
        }])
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
                    row: row.place.clone(),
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
                    row: row.place.clone(),
                    name: name.clone(),
                    dependency: dependency.clone(),
                });
            }
        }
        violations
    }
}

/// The file of each group, relative to the workspace root, in the order of their names.
fn group_files(root: &Path) -> Result<Vec<String>, CrateLayoutError> {
    let unreadable = |error: std::io::Error| CrateLayoutError::Unreadable {
        path: GROUPS.to_owned(),
        reason: error.to_string(),
    };
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(root.join(GROUPS)).map_err(unreadable)? {
        let name = entry.map_err(unreadable)?.file_name();
        let name = name.to_string_lossy();
        if name.ends_with(".md") {
            paths.push(format!("{GROUPS}/{name}"));
        }
    }
    paths.sort();
    Ok(paths)
}

fn parse_row(row: &Row<'_>, place: Place) -> Result<(String, CrateRow), CrateLayoutError> {
    let malformed = || CrateLayoutError::MalformedRow {
        place: place.clone(),
    };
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
        place,
        does_io: holds.contains(DOES_IO),
        dependencies,
    };
    Ok((name, crate_row))
}

/// A way in which a new crate of the workspace differs from the crate tables.
#[derive(Debug, PartialEq)]
pub enum LayoutViolation {
    /// The crate has no row in any file.
    NoRow { name: String },
    /// The crate depends on a crate that its row does not list.
    Unlisted {
        row: Place,
        name: String,
        dependency: String,
    },
    /// The crate's row lists a crate that it does not depend on.
    Missing {
        row: Place,
        name: String,
        dependency: String,
    },
}

impl fmt::Display for LayoutViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoRow { name } => write!(
                f,
                "`{name}` has no row in any file of {GROUPS}/: it goes in the one of its group"
            ),
            Self::Unlisted {
                row,
                name,
                dependency,
            } => write!(
                f,
                "{row}: `{name}` depends on `{dependency}`, which its row does not list"
            ),
            Self::Missing {
                row,
                name,
                dependency,
            } => write!(
                f,
                "{row}: the row of `{name}` lists `{dependency}`, which `{name}` does not depend on"
            ),
        }
    }
}

/// Why the crate tables could not be read.
#[derive(Debug, thiserror::Error)]
pub enum CrateLayoutError {
    #[error("{path} cannot be read: {reason}")]
    Unreadable { path: String, reason: String },
    #[error("{path} has no table that starts with `{HEADER}`")]
    NoTable { path: String },
    #[error(
        "{place}: a row of a crate table has three cells: \
         the crate in backticks, what it holds, and its dependencies in backticks or `{NONE}`"
    )]
    MalformedRow { place: Place },
    #[error("{place}: the row of `{name}` goes in the file of its group, {file}")]
    RowInEntry {
        name: String,
        place: Place,
        /// The file of its group, or how its path reads when the name of the crate does not say which one that is.
        file: String,
    },
    #[error("{second}: `{name}` has a second row, next to the one at {first}")]
    TwoRows {
        name: String,
        first: Place,
        second: Place,
    },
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

    fn file(path: &str, text: &str) -> TableFile {
        TableFile {
            path: path.to_owned(),
            text: text.to_owned(),
        }
    }

    /// A line of the one file that [`CrateLayout::parse`] reads.
    fn at(line: usize) -> Place {
        Place {
            file: "docs/specs/architecture/crates/review.md".to_owned(),
            line,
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
                row: at(6),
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
                row: at(7),
                name: "komrade_review".to_owned(),
                dependency: "komrade_kernel".to_owned()
            }]
        );
        assert_eq!(
            violations[0].to_string(),
            "docs/specs/architecture/crates/review.md:7: the row of `komrade_review` lists `komrade_kernel`, \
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
                row: at(3),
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

        assert!(matches!(error, CrateLayoutError::MalformedRow { place } if place == at(3)));
    }

    #[test]
    fn a_dependency_outside_backticks_is_malformed() {
        let text = "| Crate | Holds | Depends on |\n|---|---|---|\n\
                    | `komrade_review` | Review. | `komrade_review_diff`, the kernel |\n";

        let error = CrateLayout::parse(text).err().unwrap();

        assert!(matches!(error, CrateLayoutError::MalformedRow { place } if place == at(3)));
    }

    #[test]
    fn a_crate_with_two_rows_fails() {
        let text = "| Crate | Holds | Depends on |\n|---|---|---|\n\
                    | `komrade_review` | A. | — |\n| `komrade_review` | B. | — |\n";

        let error = CrateLayout::parse(text).err().unwrap();

        assert!(matches!(
            error,
            CrateLayoutError::TwoRows { first, second, .. } if first == at(3) && second == at(4)
        ));
    }

    #[test]
    fn a_crate_with_a_row_in_two_files_fails_and_both_are_named() {
        let rows = "| Crate | Holds | Depends on |\n|---|---|---|\n| `komrade_review` | A. | — |\n";

        let error = CrateLayout::of(&[
            file("docs/specs/architecture/crates/review.md", rows),
            file("docs/specs/architecture/crates/shared.md", rows),
        ])
        .err()
        .unwrap();

        assert_eq!(
            error.to_string(),
            "docs/specs/architecture/crates/shared.md:3: `komrade_review` has a second row, \
             next to the one at docs/specs/architecture/crates/review.md:3"
        );
    }

    #[test]
    fn a_row_in_the_rules_for_every_crate_fails_and_the_file_of_its_group_is_named() {
        let layout = CrateLayout::parse(TABLES).unwrap();
        let error = |name: &str| {
            let text =
                format!("| Crate | Holds | Depends on |\n|---|---|---|\n| `{name}` | A. | — |\n");
            let error = layout.check_entry(&file(ENTRY, &text)).err().unwrap();
            error.to_string()
        };

        assert_eq!(
            error("komrade_review_conformance"),
            "docs/specs/architecture/crates.md:3: the row of `komrade_review_conformance` goes in the file of its \
             group, docs/specs/architecture/crates/review.md"
        );
        assert_eq!(
            error("komrade_kernel"),
            "docs/specs/architecture/crates.md:3: the row of `komrade_kernel` goes in the file of its group, \
             docs/specs/architecture/crates/review.md"
        );
        assert_eq!(
            error("komrade_weather"),
            "docs/specs/architecture/crates.md:3: the row of `komrade_weather` goes in the file of its group, \
             docs/specs/architecture/crates/<group>.md"
        );
    }

    #[test]
    fn the_rules_for_every_crate_need_no_table() {
        let layout = CrateLayout::parse(TABLES).unwrap();

        assert!(layout.check_entry(&file(ENTRY, "# Crate layout\n")).is_ok());
    }

    #[test]
    fn the_rows_of_every_file_count() {
        let header = "| Crate | Holds | Depends on |\n|---|---|---|\n";
        let layout = CrateLayout::of(&[
            file(
                "docs/specs/architecture/crates/review.md",
                &format!("{header}| `komrade_review` | Review. | `komrade_kernel` |\n"),
            ),
            file(
                "docs/specs/architecture/crates/shared.md",
                &format!("{header}| `komrade_kernel` | The shared kernel. | — |\n"),
            ),
        ])
        .unwrap();
        let members = vec![
            member("komrade_kernel", &["komrade_review"]),
            member("komrade_review", &["komrade_kernel"]),
        ];

        let violations = layout.violations(&Workspace::of(members));

        assert_eq!(violations.len(), 1);
        assert_eq!(
            violations[0].to_string(),
            "docs/specs/architecture/crates/shared.md:3: `komrade_kernel` depends on `komrade_review`, \
             which its row does not list"
        );
    }

    #[test]
    fn a_file_of_a_group_without_a_crate_table_fails() {
        let error = CrateLayout::parse("# The crates of review\n")
            .err()
            .unwrap();

        assert_eq!(
            error.to_string(),
            "docs/specs/architecture/crates/review.md has no table that starts with \
             `| Crate | Holds | Depends on |`"
        );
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
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();

        let layout = CrateLayout::load(root).unwrap();

        assert_eq!(layout.does_io("komrade_review"), Some(false));
        assert_eq!(layout.does_io("komrade_review_server"), Some(true));
        assert_eq!(layout.does_io("komrade_kernel"), Some(false));
        assert_eq!(layout.does_io("komrade_git"), Some(true));
        assert_eq!(layout.does_io("komrade-factory"), None);
        assert_eq!(layout.does_io("komrade_hq_inbox"), Some(false));
        assert_eq!(layout.does_io("komrade_hq_theme"), Some(true));
    }
}
