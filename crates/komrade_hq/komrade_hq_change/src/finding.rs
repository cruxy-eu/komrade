//! A file by its name: the files of the shown row that have every word I type, the ones that changed first.

use std::ops::ControlFlow;

use komrade_hq_shell::FilePath;
use komrade_review_diff::FileStatus;

use crate::every::{EveryFile, Which};
use crate::files::below;
use crate::side::SideNote;
use crate::since::FileStands;

/// How many files are listed at most. A worktree can have 100,000 of them, and nobody reads that many lines.
pub const FOUND_AT_MOST: usize = 200;

/// The files that have the words I typed, as the window lists them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoundFiles {
    /// The ones that changed first. Among each, the ones whose name has the words first, and then the order of the tree.
    pub files: Vec<FoundFile>,
    /// What there is to say under them.
    pub note: Option<FoundNote>,
}

/// A file that has them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundFile {
    /// What names it in the tree. In a workspace of several repositories it starts with the name of its repository.
    pub path: FilePath,
    pub is: Found,
}

/// Whether a file that was found changed, and so what choosing it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Changed {
        status: FileStatus,
        stands: FileStands,
    },
    Unchanged,
}

/// Why not every file that has the words is listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FoundNote {
    /// More have them than are listed.
    More,
    /// Not every file is known.
    Side(SideNote),
}

impl FoundFiles {
    /// The same, saying `note` of the files that were looked through when nothing is said of what was found.
    pub(crate) fn or_say(self, note: Option<SideNote>) -> Self {
        Self {
            note: self.note.or(note.map(FoundNote::Side)),
            ..self
        }
    }
}

impl FoundFile {
    /// Its name in its folder.
    pub fn name(&self) -> &str {
        let path = self.path.as_str();
        path.rsplit_once('/').map_or(path, |(_, name)| name)
    }

    /// The folder that holds it, which is empty for one at the root.
    pub fn folder(&self) -> &str {
        let path = self.path.as_str();
        path.rsplit_once('/').map_or("", |(folder, _)| folder)
    }
}

/// The words that I look for a file by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Words(Vec<String>);

impl Words {
    pub(crate) fn of(query: &str) -> Self {
        Self(query.split_whitespace().map(str::to_lowercase).collect())
    }

    /// Where `path` has every one of them, in any order, when it does.
    fn are_in(&self, path: &str) -> Option<FoundIn> {
        let path = path.to_lowercase();
        let has_them = |text: &str| self.0.iter().all(|word| text.contains(word.as_str()));
        let name = path.rsplit('/').next().unwrap_or(&path);
        match has_them(name) {
            true => Some(FoundIn::Name),
            false => has_them(&path).then_some(FoundIn::Path),
        }
    }
}

/// Which part of its path has every word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FoundIn {
    /// Its name alone does.
    Name,
    /// The folders around it are needed too.
    Path,
}

/// The files that have some words, while one repository after the other is looked through.
#[derive(Debug)]
pub(crate) struct Finding<'a> {
    words: &'a Words,
    files: Vec<FoundFile>,
    has_more: bool,
}

impl<'a> Finding<'a> {
    pub(crate) fn by(words: &'a Words) -> Self {
        Self {
            words,
            files: Vec::new(),
            has_more: false,
        }
    }

    /// Adds those among `which` of `files` that have the words `found_in` that part of their path. The files are in a
    /// folder called `folder` when there is one. It breaks off at the first one that there is no more room for.
    pub(crate) fn look_through(
        &mut self,
        files: &EveryFile,
        folder: Option<&str>,
        (which, found_in): (Which, FoundIn),
    ) -> ControlFlow<()> {
        files.each(which, &mut |path, changed| {
            let path = match (changed, folder) {
                (Some(file), _) => file.path.clone(),
                (None, Some(folder)) => below(folder, &FilePath::new(path)),
                (None, None) => FilePath::new(path),
            };
            if self.words.are_in(path.as_str()) != Some(found_in) {
                return ControlFlow::Continue(());
            }
            if self.files.len() == FOUND_AT_MOST {
                self.has_more = true;
                return ControlFlow::Break(());
            }
            let is = changed.map_or(Found::Unchanged, |file| Found::Changed {
                status: file.status.clone(),
                stands: file.stands,
            });
            self.files.push(FoundFile { path, is });
            ControlFlow::Continue(())
        })
    }

    pub(crate) fn found(self) -> FoundFiles {
        FoundFiles {
            files: self.files,
            note: self.has_more.then_some(FoundNote::More),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_are_found_in_any_order_and_case_over_the_whole_path() {
        let has = |query: &str| {
            let found = Words::of(query).are_in("crates/Fleet/src/Store.rs");
            found.is_some()
        };
        for query in ["", "store", "STORE fleet", "fleet/src", " rs  crates "] {
            assert!(has(query), "{query}");
        }
        for query in ["stores", "store mail", "fleet src/crates"] {
            assert!(!has(query), "{query}");
        }
    }
}
