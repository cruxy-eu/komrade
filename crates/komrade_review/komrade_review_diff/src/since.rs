//! What is new in the diff of a change since an earlier one, which is the one I looked at last.
//!
//! `docs/specs/domains/reviewing.md` has the rules, under "New since my last look".

use std::collections::{BTreeMap, BTreeSet};

use crate::patch::{FilePatch, FileStatus, HUNK, LineRange, Patch, PatchError};
use crate::place::Written;

/// What is new in the diff of a change since an earlier one.
///
/// It compares what the change does, and no commits. A line is new when the change adds or removes it now and did not
/// then, so what the base brought is not. A line that moved past others in its file is new where it is now, and where
/// nothing says whether a line moved, it counts as new.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSince {
    /// How each file of the diff stands, in the order of the diff as it is now.
    pub files: Vec<FileSince>,
    /// The path of each file that the change touched then and does not touch now.
    pub left: Vec<String>,
}

/// How a file of a diff stands next to an earlier one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileSince {
    /// The change does nothing to it that it did not do then.
    Same,
    /// The file is new. It has no new line when what is new is none: its name, which file it was made out of, its mode, that
    /// it is deleted, or its content when that is no text.
    New(NewLines),
}

/// The new lines of a file, as runs from its first to its last.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewLines {
    /// Lines that the change adds, by their numbers in the file after it.
    pub added: Vec<LineRange>,
    /// Lines that the change removes, by their numbers in the file before it.
    pub removed: Vec<LineRange>,
}

impl NewSince {
    /// What is new in the diff `now` since the diff `seen` of the same change, both in the unified format.
    ///
    /// # Errors
    ///
    /// As [`Patch::parse`], for either of them.
    pub fn read(seen: &str, now: &str) -> Result<Self, PatchError> {
        let (seen, now) = (Patch::split(seen)?, Patch::split(now)?);
        let then = then(&seen, &now);
        let stands = now.iter().zip(&then).map(|((file, patch), then)| {
            let then = then.map(|at| &seen[at]);
            let written = Written::read(file, patch);
            let lines = match then {
                Some((before, then)) => written.new_since(&Written::read(before, then)),
                None => written.all(),
            };
            let nothing_else = then.is_some_and(|(before, then)| {
                let then = beside_lines(before, then);
                before.path() == file.path()
                    && (came_from(file).is_none() || before.status() == file.status())
                    && beside_lines(file, patch).iter().all(|it| then.contains(it))
            });
            match lines == NewLines::default() && nothing_else {
                true => FileSince::Same,
                false => FileSince::New(lines),
            }
        });
        let known: BTreeSet<usize> = then.iter().flatten().copied().collect();
        let paths: BTreeSet<&str> = now.iter().map(|(file, _)| file.path()).collect();
        let left = seen.iter().enumerate().filter(|(at, (file, _))| {
            // A file that became a link is there twice under one path.
            !known.contains(at) && !paths.contains(file.path())
        });
        Ok(Self {
            files: stands.collect(),
            left: left.map(|(_, (file, _))| file.path().to_owned()).collect(),
        })
    }
}

/// Which file of `seen` each one of `now` is: the one with the same path, or else the one that the change made out of the
/// same file of the base, under another name.
fn then(seen: &[(FilePatch, &str)], now: &[(FilePatch, &str)]) -> Vec<Option<usize>> {
    let by_name: BTreeMap<_, usize> = seen
        .iter()
        .enumerate()
        .map(|(at, (file, _))| (name(file), at))
        .collect();
    let mut then: Vec<Option<usize>> = now
        .iter()
        .map(|(file, _)| by_name.get(&name(file)).copied())
        .collect();
    let known: BTreeSet<usize> = then.iter().flatten().copied().collect();
    let mut by_base: BTreeMap<&str, usize> = seen
        .iter()
        .enumerate()
        .filter(|(at, _)| !known.contains(at))
        .filter_map(|(at, (file, _))| Some((file.path_at_base()?, at)))
        .collect();
    for ((file, _), then) in now.iter().zip(&mut then) {
        if then.is_none() {
            *then = file.path_at_base().and_then(|path| by_base.remove(path));
        }
    }
    then
}

/// The path of `file`, and whether it is the old file of that path: one that became a link is taken away and made anew.
fn name(file: &FilePatch) -> (&str, bool) {
    (file.path(), *file.status() == FileStatus::Deleted)
}

/// The path of the file that the change made `file` out of, when that is another one. A copy that is a rename now says that
/// this other file is gone.
fn came_from(file: &FilePatch) -> Option<&str> {
    match file.status() {
        FileStatus::Renamed { from } | FileStatus::Copied { from } => Some(from),
        FileStatus::Added | FileStatus::Deleted | FileStatus::Modified => None,
    }
}

/// What `patch` says of `file` beside its name and its lines: its mode when the change sets it, that it is deleted, and
/// which content it has when that is no text. What the base has is left out, since a newer one makes nothing new.
fn beside_lines<'a>(file: &FilePatch, patch: &'a str) -> Vec<&'a str> {
    let header = patch.lines().take_while(|line| !line.starts_with(HUNK));
    header
        .filter_map(|line| {
            let said = ["new mode ", "new file mode ", "deleted file mode "];
            if said.iter().any(|said| line.starts_with(said)) {
                return Some(line);
            }
            let (_, now) = line.strip_prefix("index ")?.split_once("..")?;
            file.is_binary().then(|| now.split(' ').next())?
        })
        .collect()
}
