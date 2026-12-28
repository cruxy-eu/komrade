//! Every file of one repository, by name. It stays sorted while files come and go: one that does takes a step for each
//! folder around it, however many others there are.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use komrade_hq_shell::FilePath;

use crate::tree::{FolderPath, FolderView, Holds, TreeRow, UnchangedFile};
use crate::view::{FileView, Fold};

/// The files of one repository: the ones that its worktree lists, and the ones that changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct EveryFile {
    root: Folder,
    /// The ones that changed, by their path in the repository.
    changed: BTreeMap<String, FileView>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Folder {
    folders: BTreeMap<ByName, Folder>,
    files: BTreeMap<ByName, Entry>,
    /// How many files under it changed.
    changed: usize,
}

/// Why a file is in the tree. One that is neither is not.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Entry {
    is_listed: bool,
    has_changed: bool,
}

/// A name in a folder, in the order of its letters whatever their case.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ByName(String);

impl Ord for ByName {
    fn cmp(&self, other: &Self) -> Ordering {
        #[cfg(test)]
        steps::take_one();
        by_name(&self.0, &other.0)
    }
}

impl PartialOrd for ByName {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The order in which two names are listed.
pub(crate) fn by_name(one: &str, other: &str) -> Ordering {
    let in_lowercase = other.chars().flat_map(char::to_lowercase);
    let letters = one.chars().flat_map(char::to_lowercase).cmp(in_lowercase);
    letters.then_with(|| one.cmp(other))
}

impl EveryFile {
    /// The worktree lists `paths` and nothing else. What changed stays.
    pub(crate) fn lists_only(&mut self, paths: &[String]) {
        self.root = Folder::default();
        for path in paths {
            self.lists(path);
        }
        for path in self.changed.keys() {
            self.root.edit(path, |file| file.has_changed = true);
        }
    }

    /// The worktree lists the file at `path` too.
    pub(crate) fn lists(&mut self, path: &str) {
        self.root.edit(path, |file| file.is_listed = true);
    }

    /// The worktree no longer lists the file at `path`.
    pub(crate) fn lists_no_more(&mut self, path: &str) {
        self.root.edit(path, |file| file.is_listed = false);
    }

    /// The files at the paths of `now` changed, and no other. It takes a step for each of them alone.
    pub(crate) fn changed_are(&mut self, now: BTreeMap<String, FileView>) {
        for path in self.changed.keys().filter(|path| !now.contains_key(*path)) {
            self.root.edit(path, |file| file.has_changed = false);
        }
        for path in now.keys().filter(|path| !self.changed.contains_key(*path)) {
            self.root.edit(path, |file| file.has_changed = true);
        }
        self.changed = now;
    }

    /// Whether the file at `path` is there and did not change.
    pub(crate) fn has_unchanged(&self, path: &str) -> bool {
        let mut names = path.split('/');
        let Some(name) = names.next_back() else {
            return false;
        };
        let mut around = names.map(|name| ByName(name.to_owned()));
        let folder = around.try_fold(&self.root, |folder, name| folder.folders.get(&name));
        folder
            .and_then(|folder| folder.files.get(&ByName(name.to_owned())))
            .is_some_and(|file| !file.has_changed)
    }
}

impl Folder {
    fn is_empty(&self) -> bool {
        self.folders.is_empty() && self.files.is_empty()
    }

    fn holds(&self) -> Holds {
        match self.changed {
            0 if self.is_empty() => Holds::Nothing,
            0 => Holds::Files,
            _ => Holds::Changes,
        }
    }

    /// Runs `edit` on the file at `path` below it, which is there from then on, or no longer when nothing says it is.
    fn edit(&mut self, path: &str, edit: impl FnOnce(&mut Entry)) {
        self.edited(path, edit);
    }

    /// The same, and returns whether the file had changed before and has now.
    fn edited(&mut self, path: &str, edit: impl FnOnce(&mut Entry)) -> (bool, bool) {
        let (before, now) = match path.split_once('/') {
            None => {
                let name = ByName(path.to_owned());
                let mut file = self.files.get(&name).copied().unwrap_or_default();
                let before = file.has_changed;
                edit(&mut file);
                match file == Entry::default() {
                    true => self.files.remove(&name),
                    false => self.files.insert(name, file),
                };
                (before, file.has_changed)
            }
            Some((name, rest)) => {
                let name = ByName(name.to_owned());
                let folder = self.folders.entry(name.clone()).or_default();
                let edited = folder.edited(rest, edit);
                if folder.is_empty() {
                    self.folders.remove(&name);
                }
                edited
            }
        };
        self.changed = self.changed + usize::from(now) - usize::from(before);
        (before, now)
    }

    /// The folder it holds alone, when it holds one folder and no file.
    fn only_folder(&self) -> Option<(&ByName, &Folder)> {
        let is_alone = self.files.is_empty() && self.folders.len() == 1;
        self.folders.first_key_value().filter(|_| is_alone)
    }
}

/// The rows of the tree that are in sight, as they are laid out: one step for each, and none for what a collapsed folder
/// holds.
#[derive(Debug, Default)]
pub(crate) struct Laying {
    pub(crate) rows: Vec<TreeRow>,
}

/// One repository as it is laid out.
struct Repository<'a> {
    files: &'a EveryFile,
    /// The name of the folder at the root that it is, when it is one.
    folder: Option<&'a str>,
    /// The folders that I collapsed or expanded, by their path in it.
    folds: &'a BTreeMap<&'a str, Fold>,
}

impl Laying {
    /// Adds the rows of `files`, in a folder called `folder` when there is one, with the folders as `folds` says, by
    /// their path in the repository. Any other one is expanded when something in it changed.
    pub(crate) fn add(
        &mut self,
        files: &EveryFile,
        folder: Option<&str>,
        folds: &BTreeMap<&str, Fold>,
    ) {
        let repository = Repository {
            files,
            folder,
            folds,
        };
        match folder {
            // A repository is a row of its own, whatever it holds.
            Some(name) => self.lay(&repository, &files.root, "", name.to_owned(), 0),
            None => self.lay_in(&repository, &files.root, "", 0),
        }
    }

    fn lay(
        &mut self,
        of: &Repository<'_>,
        folder: &Folder,
        path: &str,
        name: String,
        depth: usize,
    ) {
        let holds = folder.holds();
        let fold = of.folds.get(path).copied().unwrap_or(match holds {
            Holds::Changes => Fold::Expanded,
            Holds::Files | Holds::Nothing => Fold::Collapsed,
        });
        let at = self.rows.len();
        self.push(TreeRow::Folder(FolderView {
            path: FolderPath::new(of.in_the_tree(path)),
            name,
            depth,
            end: at + 1,
            holds,
        }));
        if fold == Fold::Collapsed {
            return;
        }
        self.lay_in(of, folder, path, depth + 1);
        let end = self.rows.len();
        if let TreeRow::Folder(folder) = &mut self.rows[at] {
            folder.end = end;
        }
    }

    /// The rows of what is in `folder`: its folders, and then its files.
    fn lay_in(&mut self, of: &Repository<'_>, folder: &Folder, path: &str, depth: usize) {
        let below = |name: &str| match path {
            "" => name.to_owned(),
            path => format!("{path}/{name}"),
        };
        for (ByName(name), mut inner) in &folder.folders {
            let mut name = name.clone();
            while let Some((ByName(next), only)) = inner.only_folder() {
                name.push('/');
                name.push_str(next);
                inner = only;
            }
            self.lay(of, inner, &below(&name), name, depth);
        }
        for ByName(name) in folder.files.keys() {
            let path = below(name);
            self.push(match of.files.changed.get(&path) {
                Some(file) => TreeRow::File(FileView {
                    depth,
                    ..file.clone()
                }),
                None => TreeRow::Unchanged(UnchangedFile {
                    path: FilePath::new(of.in_the_tree(&path)),
                    name: name.clone(),
                    depth,
                }),
            });
        }
    }

    fn push(&mut self, row: TreeRow) {
        #[cfg(test)]
        steps::take_one();
        self.rows.push(row);
    }
}

impl Repository<'_> {
    /// The path in the tree of what is at `path` in the repository.
    fn in_the_tree(&self, path: &str) -> String {
        match (self.folder, path) {
            (None, path) => path.to_owned(),
            (Some(folder), "") => folder.to_owned(),
            (Some(folder), path) => format!("{folder}/{path}"),
        }
    }
}

/// How much work the files of a test took: each two names that were compared, and each row that was laid out.
#[cfg(test)]
pub(crate) mod steps {
    use std::cell::Cell;

    thread_local! {
        static TAKEN: Cell<usize> = const { Cell::new(0) };
    }

    pub(crate) fn take_one() {
        TAKEN.set(TAKEN.get() + 1);
    }

    /// How many `work` takes.
    pub(crate) fn of(work: impl FnOnce()) -> usize {
        let before = TAKEN.get();
        work();
        TAKEN.get() - before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(paths: &[&str]) -> EveryFile {
        let mut files = EveryFile::default();
        let paths: Vec<String> = paths.iter().map(|path| (*path).to_owned()).collect();
        files.lists_only(&paths);
        files
    }

    /// Every row, as `depth name`, with the folders at `collapsed` collapsed and every other expanded.
    fn rows(files: &EveryFile, collapsed: &[&str]) -> Vec<String> {
        let mut laying = Laying::default();
        let expanded = ["", "docs", "src", "a/b", "a/b/c"].map(|path| (path, Fold::Expanded));
        let mut folds = BTreeMap::from(expanded);
        folds.extend(collapsed.iter().map(|path| (*path, Fold::Collapsed)));
        laying.add(files, None, &folds);
        let rows = laying.rows.iter().map(|row| match row {
            TreeRow::Folder(folder) => format!("{} {}/", folder.depth, folder.name),
            TreeRow::File(file) => format!("{} {}!", file.depth, file.name),
            TreeRow::Unchanged(file) => format!("{} {}", file.depth, file.name),
        });
        rows.collect()
    }

    #[test]
    fn files_are_by_name_whatever_its_case_with_the_folders_first() {
        let files = listing(&[
            "README.md",
            "Cargo.toml",
            "src/b.rs",
            "src/A.rs",
            "docs/guide.md",
        ]);

        assert_eq!(
            rows(&files, &["docs"]),
            [
                "0 docs/",
                "0 src/",
                "1 A.rs",
                "1 b.rs",
                "0 Cargo.toml",
                "0 README.md",
            ]
        );
    }

    #[test]
    fn a_folder_is_there_while_it_holds_a_file_and_is_one_row_with_the_only_folder_it_holds() {
        let mut files = listing(&["a/b/c/one.rs"]);
        assert_eq!(rows(&files, &[]), ["0 a/b/c/", "1 one.rs"]);

        files.lists("a/b/two.rs");
        assert_eq!(
            rows(&files, &[]),
            ["0 a/b/", "1 c/", "2 one.rs", "1 two.rs"]
        );

        files.lists_no_more("a/b/two.rs");
        files.lists_no_more("a/b/c/one.rs");
        files.lists_no_more("it was never there");
        assert_eq!(files, EveryFile::default());
    }
}
