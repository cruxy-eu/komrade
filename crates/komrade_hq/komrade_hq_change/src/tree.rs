//! The file tree of a change: its folders nested by the parts of their paths, each with its folders and its files
//! under it, and the rows of it that no collapsed folder holds.
//!
//! A folder that holds one folder and no file is one row with that folder, as on a forge: `api/src` is one row while
//! `api` holds nothing else.
//! A tree of several repositories has each as a folder at its root, which is a row of its own whatever it holds, also
//! when that is nothing.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use komrade_hq_shell::FilePath;

use crate::view::{FileView, Fold};

/// The whole path of a folder of a change: `api/src`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FolderPath(Arc<str>);

impl FolderPath {
    pub fn new(path: impl Into<Arc<str>>) -> Self {
        Self(path.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Its path in the repository that is the folder `name` at the root of the tree, or that is the whole tree when it
    /// has no name. Empty for the folder that is the repository, and nothing when it is in another one.
    pub(crate) fn in_repository(&self, name: Option<&str>) -> Option<Self> {
        let rest = match name {
            None => self.as_str(),
            Some(name) => match self.as_str().strip_prefix(name)? {
                "" => "",
                rest => rest.strip_prefix('/')?,
            },
        };
        Some(Self::new(rest))
    }
}

impl fmt::Display for FolderPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One row of the file tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeRow {
    Folder(FolderView),
    /// A file that changed.
    File(FileView),
    /// A file that did not, which only the tree of every file has.
    Unchanged(UnchangedFile),
}

impl TreeRow {
    /// How many folders hold it.
    pub fn depth(&self) -> usize {
        match self {
            Self::Folder(folder) => folder.depth,
            Self::File(file) => file.depth,
            Self::Unchanged(file) => file.depth,
        }
    }
}

/// A file that did not change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnchangedFile {
    /// What names it in the tree. In a workspace of several repositories it starts with the name of its repository.
    pub path: FilePath,
    /// Its name in its folder.
    pub name: String,
    /// How many folders hold it.
    pub depth: usize,
}

/// One folder of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderView {
    pub path: FolderPath,
    /// What its row says: its own name, or the names of the folders it stands for, `api/src`.
    pub name: String,
    /// How many folders hold it.
    pub depth: usize,
    /// Where the rows that it holds end among the rows of the tree: they are the rows after it, up to this one. A tree
    /// that has only the rows in sight has none for what a collapsed folder holds.
    pub end: usize,
    pub holds: Holds,
}

/// What is under a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holds {
    /// It is a repository in which there is no file to list.
    Nothing,
    /// Files, and none of them changed.
    Files,
    /// A file that changed, among others or not.
    Changes,
}

/// The file tree as the window draws it: every row of the change, and the rows that are in sight.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TreeView {
    /// Every folder and file of the change, each folder followed by what it holds. It is one value for as long as
    /// nothing says again what the row changes. The tree of every file has only the rows that are in sight.
    pub rows: Arc<[TreeRow]>,
    /// The rows that no collapsed folder holds, in order, by where each is in `rows`.
    pub shown: Arc<[usize]>,
}

impl TreeView {
    /// The row that is `at` among the rows in sight, and, for a folder, whether what it holds is shown.
    pub fn in_sight(&self, at: usize) -> Option<(&TreeRow, Fold)> {
        let row = *self.shown.get(at)?;
        let drawn = self.rows.get(row)?;
        // The first row that a folder holds comes right after it when the folder is expanded.
        let is_next_in_sight = self.shown.get(at + 1) == Some(&(row + 1));
        let is_expanded = match drawn {
            // One that holds nothing hides nothing.
            TreeRow::Folder(folder) => {
                folder.holds == Holds::Nothing || (folder.end > row + 1 && is_next_in_sight)
            }
            TreeRow::File(_) | TreeRow::Unchanged(_) => true,
        };
        let fold = match is_expanded {
            true => Fold::Expanded,
            false => Fold::Collapsed,
        };
        Some((drawn, fold))
    }

    /// Where `row` is among the rows in sight, or the collapsed folder that holds it when it is not in sight.
    pub fn sight_of(&self, row: usize) -> Option<usize> {
        // What a collapsed folder holds comes after it, up to the next row in sight.
        self.shown
            .partition_point(|&shown| shown <= row)
            .checked_sub(1)
    }

    /// Where the row of the file at `path` is, or the one of the collapsed folder that holds it when the tree has only
    /// the rows in sight. None when it is in no row.
    pub(crate) fn row_of(&self, path: &FilePath) -> Option<usize> {
        let path = path.as_str();
        let (mut row, mut end, mut rest) = (0, self.rows.len(), path);
        while row < end {
            match &self.rows[row] {
                TreeRow::Folder(folder) => {
                    let below = path.strip_prefix(folder.path.as_str());
                    match below.and_then(|below| below.strip_prefix('/')) {
                        Some(_) if folder.end == row + 1 => return Some(row),
                        Some(below) => (row, end, rest) = (row + 1, folder.end, below),
                        None => row = folder.end,
                    }
                }
                TreeRow::File(FileView { name, .. })
                | TreeRow::Unchanged(UnchangedFile { name, .. }) => {
                    if name == rest {
                        return Some(row);
                    }
                    row += 1;
                }
            }
        }
        None
    }

    /// The folder that holds `row` itself, when a folder holds it.
    pub(crate) fn holder_of(&self, row: usize) -> Option<&FolderPath> {
        let above = self.rows.get(..row)?.iter().rev();
        above.into_iter().find_map(|it| match it {
            TreeRow::Folder(folder) if folder.end > row => Some(&folder.path),
            TreeRow::Folder(_) | TreeRow::File(_) | TreeRow::Unchanged(_) => None,
        })
    }
}

/// Every row of a tree, and which folder holds each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tree {
    rows: Arc<[TreeRow]>,
    /// Each file in the order of `rows`: where its row is, and where it is among the paths the tree grew from.
    files: Vec<(usize, usize)>,
}

/// A folder as it is grown: what it holds, in the order the paths first name each.
#[derive(Default)]
struct Growing<'a> {
    held: Vec<Held>,
    folders: Vec<(&'a str, Growing<'a>)>,
    by_name: BTreeMap<&'a str, usize>,
}

#[derive(Clone, Copy)]
enum Held {
    /// A folder, by where it is among the folders of its folder.
    Folder(usize),
    /// A file, by where it is among the paths.
    File(usize),
}

impl<'a> Growing<'a> {
    fn add(&mut self, at: usize, path: &'a str) {
        match path.split_once('/') {
            None => self.held.push(Held::File(at)),
            Some((name, rest)) => self.folder(name).add(at, rest),
        }
    }

    /// The folder `name` of this one, which it holds from now on.
    fn folder(&mut self, name: &'a str) -> &mut Growing<'a> {
        let index = match self.by_name.get(name) {
            Some(&index) => index,
            None => {
                let index = self.folders.len();
                self.folders.push((name, Growing::default()));
                self.by_name.insert(name, index);
                self.held.push(Held::Folder(index));
                index
            }
        };
        &mut self.folders[index].1
    }

    /// The folder it holds alone, when it holds one folder and no file.
    fn only_folder(&self) -> Option<&(&'a str, Growing<'a>)> {
        match self.held.as_slice() {
            [Held::Folder(index)] => self.folders.get(*index),
            _ => None,
        }
    }
}

/// What the folders at the root of a tree are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Roots {
    Folders,
    /// The repositories of a workspace of several.
    Repositories,
}

/// Where the rows of a tree go as it is laid out.
struct Laying<F> {
    roots: Roots,
    rows: Vec<TreeRow>,
    files: Vec<(usize, usize)>,
    file: F,
}

impl<F: FnMut(usize, usize) -> FileView> Laying<F> {
    fn lay(&mut self, folder: &Growing<'_>, path: &str, depth: usize) {
        for held in &folder.held {
            match *held {
                Held::File(at) => {
                    self.files.push((self.rows.len(), at));
                    self.rows.push(TreeRow::File((self.file)(at, depth)));
                }
                Held::Folder(index) => {
                    let (name, inner) = &folder.folders[index];
                    let mut inner = inner;
                    let mut name = (*name).to_owned();
                    let is_a_repository = depth == 0 && self.roots == Roots::Repositories;
                    while let Some((next, only)) = inner.only_folder().filter(|_| !is_a_repository)
                    {
                        name.push('/');
                        name.push_str(next);
                        inner = only;
                    }
                    let whole = if path.is_empty() {
                        name.clone()
                    } else {
                        format!("{path}/{name}")
                    };
                    let at = self.rows.len();
                    let folder_path = FolderPath::new(whole.as_str());
                    self.rows.push(TreeRow::Folder(FolderView {
                        path: folder_path,
                        name,
                        depth,
                        end: at,
                        holds: Holds::Nothing,
                    }));
                    self.lay(inner, &whole, depth + 1);
                    let end = self.rows.len();
                    if let TreeRow::Folder(folder) = &mut self.rows[at] {
                        folder.end = end;
                        if end > at + 1 {
                            folder.holds = Holds::Changes;
                        }
                    }
                }
            }
        }
    }
}

impl Tree {
    /// The tree of the files at `paths`, each folder and file in the order the paths first name it.
    /// `file` makes the row of the file at a place among the paths, as deep as it is.
    pub(crate) fn grow<'a>(
        paths: impl IntoIterator<Item = &'a str>,
        file: impl FnMut(usize, usize) -> FileView,
    ) -> Self {
        let mut root = Growing::default();
        for (at, path) in paths.into_iter().enumerate() {
            root.add(at, path);
        }
        Self::laid(&root, Roots::Folders, file)
    }

    /// The same of several `repositories`, each path with the name of its repository: a repository is a folder at the
    /// root, also without any file, and the paths of its files start with its name.
    pub(crate) fn grow_in_repositories<'a>(
        repositories: impl IntoIterator<Item = &'a str>,
        paths: impl IntoIterator<Item = (&'a str, &'a str)>,
        file: impl FnMut(usize, usize) -> FileView,
    ) -> Self {
        let mut root = Growing::default();
        for repository in repositories {
            root.folder(repository);
        }
        for (at, (repository, path)) in paths.into_iter().enumerate() {
            root.folder(repository).add(at, path);
        }
        Self::laid(&root, Roots::Repositories, file)
    }

    fn laid(root: &Growing<'_>, roots: Roots, file: impl FnMut(usize, usize) -> FileView) -> Self {
        let mut laying = Laying {
            roots,
            rows: Vec::new(),
            files: Vec::new(),
            file,
        };
        laying.lay(root, "", 0);
        Self {
            rows: laying.rows.into(),
            files: laying.files,
        }
    }

    /// Each file in the order it is drawn: where its row is, and where it is among the paths the tree grew from.
    pub(crate) fn files(&self) -> &[(usize, usize)] {
        &self.files
    }

    pub(crate) fn rows(&self) -> &Arc<[TreeRow]> {
        &self.rows
    }

    /// The tree with each folder as `fold` says: it shows each row that no collapsed one holds.
    /// It costs a step for each row in sight.
    pub(crate) fn view(&self, fold: impl Fn(&FolderView) -> Fold) -> TreeView {
        let mut shown = Vec::new();
        let mut row = 0;
        while let Some(at) = self.rows.get(row) {
            shown.push(row);
            row = match at {
                TreeRow::Folder(folder) if fold(folder) == Fold::Collapsed => folder.end,
                TreeRow::Folder(_) | TreeRow::File(_) | TreeRow::Unchanged(_) => row + 1,
            };
        }
        TreeView {
            rows: Arc::clone(&self.rows),
            shown: shown.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use komrade_review_diff::FileStatus;

    use super::*;
    use crate::since::FileStands;

    fn tree(paths: &[&str]) -> Tree {
        Tree::grow(paths.iter().copied(), |at, depth| FileView {
            path: FilePath::new(paths[at]),
            path_in_repository: FilePath::new(paths[at]),
            name: paths[at].rsplit('/').next().unwrap_or_default().to_owned(),
            depth,
            status: FileStatus::Modified,
            added: 0,
            removed: 0,
            stands: FileStands::default(),
            generated: false,
        })
    }

    /// Each row as `depth name`, with a `/` after a folder.
    fn drawn(view: &TreeView) -> Vec<String> {
        (0..view.shown.len())
            .filter_map(|at| view.in_sight(at))
            .map(|(row, fold)| match row {
                TreeRow::Folder(folder) => {
                    let sign = match fold {
                        Fold::Expanded => "v",
                        Fold::Collapsed => ">",
                    };
                    format!("{} {sign} {}/", folder.depth, folder.name)
                }
                TreeRow::File(file) => format!("{} {}", file.depth, file.name),
                TreeRow::Unchanged(file) => format!("{} {} as it was", file.depth, file.name),
            })
            .collect()
    }

    /// Whether the tree has a row for the folder at `path`.
    fn has(tree: &Tree, path: &str) -> bool {
        let mut rows = tree.rows().iter();
        rows.any(|row| matches!(row, TreeRow::Folder(folder) if folder.path.as_str() == path))
    }

    /// The folders at `collapsed` collapsed, and every other expanded.
    fn as_left(collapsed: &[&str]) -> impl Fn(&FolderView) -> Fold {
        let collapsed: BTreeSet<FolderPath> = collapsed
            .iter()
            .map(|path| FolderPath::new(*path))
            .collect();
        move |folder| match collapsed.contains(&folder.path) {
            true => Fold::Collapsed,
            false => Fold::Expanded,
        }
    }

    const PATHS: [&str; 6] = [
        "Cargo.toml",
        "api/src/errors.rs",
        "api/src/revision.rs",
        "api/tests/serde.rs",
        "server/src/stream.rs",
        "api/src/lib.rs",
    ];

    #[test]
    fn folders_nest_by_the_parts_of_their_paths_in_the_order_the_paths_first_name_each() {
        let tree = tree(&PATHS);

        assert_eq!(
            drawn(&tree.view(as_left(&[]))),
            [
                "0 Cargo.toml",
                "0 v api/",
                "1 v src/",
                "2 errors.rs",
                "2 revision.rs",
                "2 lib.rs",
                "1 v tests/",
                "2 serde.rs",
                "0 v server/src/",
                "1 stream.rs",
            ]
        );
    }

    #[test]
    fn a_folder_that_holds_one_folder_and_no_file_is_one_row_with_it() {
        let alone = tree(&["a/b/c/one.rs", "a/b/c/two.rs"]);
        assert_eq!(
            drawn(&alone.view(as_left(&[]))),
            ["0 v a/b/c/", "1 one.rs", "1 two.rs"]
        );

        let split = tree(&["a/b/c/one.rs", "a/b/d/two.rs"]);
        assert_eq!(
            drawn(&split.view(as_left(&[]))),
            ["0 v a/b/", "1 v c/", "2 one.rs", "1 v d/", "2 two.rs"]
        );

        let with_a_file = tree(&["a/b/c/one.rs", "a/two.rs"]);
        assert_eq!(
            drawn(&with_a_file.view(as_left(&[]))),
            ["0 v a/", "1 v b/c/", "2 one.rs", "1 two.rs"]
        );
    }

    #[test]
    fn a_repository_is_a_folder_of_its_own_at_the_root_whatever_it_holds() {
        let paths = [
            ("api", "src/v1/one.rs"),
            ("api", "src/v1/two.rs"),
            ("web", "a.ts"),
        ];
        let tree =
            Tree::grow_in_repositories(["api", "docs", "web", "tools"], paths, |at, depth| {
                let (repository, path) = paths[at];
                FileView {
                    path: FilePath::new(format!("{repository}/{path}")),
                    path_in_repository: FilePath::new(path),
                    name: path.rsplit('/').next().unwrap_or_default().to_owned(),
                    depth,
                    status: FileStatus::Modified,
                    added: 0,
                    removed: 0,
                    stands: FileStands::default(),
                    generated: false,
                }
            });
        assert_eq!(
            drawn(&tree.view(as_left(&[]))),
            [
                "0 v api/",
                "1 v src/v1/",
                "2 one.rs",
                "2 two.rs",
                "0 v docs/",
                "0 v web/",
                "1 a.ts",
                "0 v tools/",
            ],
            "one in which nothing changed hides nothing"
        );
        assert!(has(&tree, "api/src/v1"));
    }

    #[test]
    fn a_folder_is_named_by_its_whole_path() {
        let tree = tree(&PATHS);

        assert!(has(&tree, "api/src"));
        assert!(has(&tree, "server/src"));
        assert!(!has(&tree, "server"));
    }

    #[test]
    fn a_collapsed_folder_hides_everything_it_holds_and_nothing_else() {
        let tree = tree(&PATHS);

        assert_eq!(
            drawn(&tree.view(as_left(&["api/src"]))),
            [
                "0 Cargo.toml",
                "0 v api/",
                "1 > src/",
                "1 v tests/",
                "2 serde.rs",
                "0 v server/src/",
                "1 stream.rs",
            ]
        );
        assert_eq!(
            drawn(&tree.view(as_left(&["api", "server/src"]))),
            ["0 Cargo.toml", "0 > api/", "0 > server/src/"]
        );
    }

    #[test]
    fn a_row_out_of_sight_is_at_the_collapsed_folder_that_holds_it() {
        let tree = tree(&PATHS);
        let view = tree.view(as_left(&["api"]));
        let lib = 5;
        assert!(matches!(&tree.rows()[lib], TreeRow::File(file) if file.name == "lib.rs"));

        assert_eq!(view.sight_of(lib), Some(1), "the row of api");
        assert_eq!(view.sight_of(0), Some(0));
        assert_eq!(view.sight_of(8), Some(2), "the row of server/src");
    }

    #[test]
    fn a_row_is_held_by_the_folder_that_is_closest_around_it() {
        let view = tree(&PATHS).view(as_left(&[]));

        assert_eq!(view.holder_of(5), Some(&FolderPath::new("api/src")));
        assert_eq!(view.holder_of(7), Some(&FolderPath::new("api/tests")));
        assert_eq!(view.holder_of(2), Some(&FolderPath::new("api")));
        assert_eq!(view.holder_of(0), None);
    }
}
