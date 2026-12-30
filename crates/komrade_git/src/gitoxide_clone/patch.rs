//! The diff between two trees as one patch in the unified format, written as `git diff` writes it.
//!
//! gitoxide finds what changed between the trees, with the files that moved, and the lines that changed in each
//! file. The text around them is written here: the header of each file, and each hunk under it.
//! It follows what `gix diff tree` of gitoxide does, and adds the header lines that git writes.
//!
//! One thing is not as `git diff` has it: a hunk names no function.
//! Git writes what a hunk is in after its header, and gitoxide does not find it.

use gix::bstr::{BStr, BString, ByteSlice, ByteVec};
use gix::diff::blob::platform::prepare_diff::Operation;
use gix::diff::blob::unified_diff::{ConsumeHunk, ContextSize, DiffLineKind, HunkHeader};
use gix::diff::blob::{InternedInput, Platform, UnifiedDiff};
use gix::object::tree::EntryKind;
use gix::object::tree::diff::ChangeDetached;
use gix::objs::tree::EntryMode;
use gix::{ObjectId, Repository, Tree};

use super::{Gitoxide, said};

/// How many digits of the name of a blob the `index` line of a file writes.
const INDEX_DIGITS: usize = 7;

/// What stands in the place of a file that is not there on one side.
const NOWHERE: &str = "/dev/null";

/// What changes from the tree `old` to the tree `new`, as one patch, or `None` once that has more than `most_bytes`.
pub(super) fn between(
    repo: &Repository,
    old: &Tree<'_>,
    new: &Tree<'_>,
    most_bytes: usize,
) -> Result<Option<String>, Gitoxide> {
    let mut options = gix::diff::Options::default();
    options.track_rewrites(Some(gix::diff::Rewrites::default()));
    let changes = repo.diff_tree_to_tree(old, new, options).map_err(said)?;
    let mut files: Vec<File<'_>> = changes.iter().filter_map(File::of).collect();
    // Git lists the files of a diff by the path each has after the change.
    files.sort_by(|one, other| one.path().cmp(other.path()));

    let mut cache = repo.diff_resource_cache_for_tree_diff().map_err(said)?;
    // A diff that a program of the user's writes is not the text that this is to give.
    cache.options.skip_internal_diff_if_external_is_configured = false;
    let mut patch = Vec::new();
    for file in &files {
        file.write(repo, &mut cache, &mut patch, most_bytes)?;
        if patch.len() > most_bytes {
            return Ok(None);
        }
        cache.clear_resource_cache_keep_allocation();
    }
    Ok(Some(String::from_utf8_lossy(&patch).into_owned()))
}

/// One side of a file: where it is, what kind of entry it is, and its content by name.
#[derive(Clone, Copy)]
struct Side<'a> {
    path: &'a BStr,
    mode: EntryMode,
    id: ObjectId,
}

/// How a file got from its old side to its new one, when it is on both.
#[derive(Clone, Copy, PartialEq)]
enum Moved {
    /// It is where it was.
    No,
    /// It was moved, and this much of it stayed the same, from 0 to 1.
    Renamed(f32),
    /// It was made as a copy, and this much of it is the same, from 0 to 1.
    Copied(f32),
}

/// One file that a change touches, as the patch writes it.
struct File<'a> {
    change: &'a ChangeDetached,
    old: Option<Side<'a>>,
    new: Option<Side<'a>>,
    moved: Moved,
}

impl<'a> File<'a> {
    /// The file that `change` is about. `None` for a change to a directory: its files say what changed.
    fn of(change: &'a ChangeDetached) -> Option<Self> {
        let side = |path: &'a BString, mode: EntryMode, id: ObjectId| {
            (!mode.is_tree()).then_some(Side {
                path: path.as_bstr(),
                mode,
                id,
            })
        };
        let (old, new, moved) = match change {
            ChangeDetached::Addition {
                location,
                entry_mode,
                id,
                ..
            } => (None, side(location, *entry_mode, *id), Moved::No),
            ChangeDetached::Deletion {
                location,
                entry_mode,
                id,
                ..
            } => (side(location, *entry_mode, *id), None, Moved::No),
            ChangeDetached::Modification {
                location,
                previous_entry_mode,
                previous_id,
                entry_mode,
                id,
            } => (
                side(location, *previous_entry_mode, *previous_id),
                side(location, *entry_mode, *id),
                Moved::No,
            ),
            ChangeDetached::Rewrite {
                source_location,
                source_entry_mode,
                source_id,
                diff,
                entry_mode,
                id,
                location,
                copy,
                ..
            } => {
                let same = match diff {
                    Some(stats) => stats.similarity,
                    None if source_id == id => 1.0,
                    None => 0.0,
                };
                let moved = if *copy {
                    Moved::Copied(same)
                } else {
                    Moved::Renamed(same)
                };
                (
                    side(source_location, *source_entry_mode, *source_id),
                    side(location, *entry_mode, *id),
                    moved,
                )
            }
        };
        (old.is_some() || new.is_some()).then_some(Self {
            change,
            old,
            new,
            moved,
        })
    }

    /// The path that git lists the file by: the one it has after the change, or had before it went.
    fn path(&self) -> &BStr {
        match (self.new, self.old) {
            (Some(side), _) | (None, Some(side)) => side.path,
            (None, None) => BStr::new(""),
        }
    }

    /// Writes the header of the file, and then how its content changed. It stops once `patch` has more than `most_bytes`.
    fn write(
        &self,
        repo: &Repository,
        cache: &mut Platform,
        patch: &mut Vec<u8>,
        most_bytes: usize,
    ) -> Result<(), Gitoxide> {
        let old_path = self
            .old
            .or(self.new)
            .map_or(BStr::new(""), |side| side.path);
        let new_path = self
            .new
            .or(self.old)
            .map_or(BStr::new(""), |side| side.path);
        line(
            patch,
            &[
                b"diff --git ",
                &name("a/", old_path),
                b" ",
                &name("b/", new_path),
            ],
        );
        match (self.old, self.new) {
            (None, Some(new)) => line(patch, &[b"new file mode ", &octal(new.mode)]),
            (Some(old), None) => line(patch, &[b"deleted file mode ", &octal(old.mode)]),
            (Some(old), Some(new)) if old.mode != new.mode => {
                line(patch, &[b"old mode ", &octal(old.mode)]);
                line(patch, &[b"new mode ", &octal(new.mode)]);
            }
            _ => {}
        }
        if let (Moved::Renamed(same) | Moved::Copied(same), Some(old), Some(new)) =
            (self.moved, self.old, self.new)
        {
            let verb: &[u8] = match self.moved {
                Moved::Copied(_) => b"copy",
                _ => b"rename",
            };
            // Git writes the whole percent that was reached, and rounds none up.
            let percent = format!("{}%", (same.clamp(0.0, 1.0) * 100.0).floor());
            line(patch, &[b"similarity index ", percent.as_bytes()]);
            line(patch, &[verb, b" from ", &name("", old.path)]);
            line(patch, &[verb, b" to ", &name("", new.path)]);
        }
        let old_id = self.old.map(|side| side.id);
        let new_id = self.new.map(|side| side.id);
        if old_id == new_id {
            // Nothing of its content changed: it only moved, or only its mode did.
            return Ok(());
        }
        let hash = repo.object_hash();
        let short = |id: Option<ObjectId>| {
            id.unwrap_or_else(|| hash.null())
                .to_hex_with_len(INDEX_DIGITS)
                .to_string()
        };
        let mode = match (self.old, self.new) {
            (Some(old), Some(new)) if old.mode == new.mode => {
                format!(" {}", octal(new.mode).as_bstr())
            }
            _ => String::new(),
        };
        let index = format!("index {}..{}{mode}", short(old_id), short(new_id));
        line(patch, &[index.as_bytes()]);

        let sides = Sides {
            old: self
                .old
                .map_or_else(|| NOWHERE.into(), |side| name("a/", side.path)),
            new: self
                .new
                .map_or_else(|| NOWHERE.into(), |side| name("b/", side.path)),
        };
        let is_submodule =
            |side: Option<Side<'_>>| side.is_some_and(|side| side.mode.kind() == EntryKind::Commit);
        if is_submodule(self.old) || is_submodule(self.new) {
            sides.write_submodule(patch, self.old, self.new);
            return Ok(());
        }
        cache
            .set_resource_by_change(self.change.to_ref(), &repo.objects)
            .map_err(said)?;
        let prepared = cache.prepare_diff().map_err(said)?;
        match prepared.operation {
            Operation::InternalDiff { algorithm } => {
                // Each line is compared with its end, as git does: a last line that gains its end is a change.
                let input =
                    InternedInput::new(prepared.old.intern_source(), prepared.new.intern_source());
                let diff = gix::diff::blob::diff_with_slider_heuristics(algorithm, &input);
                let hunks = Hunks {
                    patch: &mut *patch,
                    most_bytes,
                    sides: Some(sides),
                };
                let written =
                    UnifiedDiff::new(&diff, &input, hunks, ContextSize::symmetrical(3)).consume();
                if patch.len() <= most_bytes {
                    written.map_err(said)?;
                }
            }
            Operation::SourceOrDestinationIsBinary => {
                line(
                    patch,
                    &[
                        b"Binary files ",
                        &sides.old,
                        b" and ",
                        &sides.new,
                        b" differ",
                    ],
                );
            }
            // The cache is told above never to leave a diff to a program.
            Operation::ExternalCommand { .. } => {}
        }
        Ok(())
    }
}

/// The two sides of a file as the lines before its hunks name them.
struct Sides {
    old: Vec<u8>,
    new: Vec<u8>,
}

impl Sides {
    /// Writes the `---` and the `+++` line. Git ends each with a tab when its name has a space, so that a reader
    /// knows where the name ends.
    fn write(&self, patch: &mut Vec<u8>) {
        for (marker, side) in [(&b"--- "[..], &self.old), (&b"+++ "[..], &self.new)] {
            let tab: &[u8] = if side.contains(&b' ') && !side.starts_with(b"\"") {
                b"\t"
            } else {
                b""
            };
            line(patch, &[marker, side, tab]);
        }
    }

    /// Writes the commit that a submodule is at on each side, as git does for a directory that is a repository.
    fn write_submodule(&self, patch: &mut Vec<u8>, old: Option<Side<'_>>, new: Option<Side<'_>>) {
        self.write(patch);
        let range = |side: Option<Side<'_>>| if side.is_some() { "1" } else { "0,0" };
        let header = format!("@@ -{} +{} @@", range(old), range(new));
        line(patch, &[header.as_bytes()]);
        for (sign, side) in [(&b"-"[..], old), (&b"+"[..], new)] {
            if let Some(side) = side {
                line(
                    patch,
                    &[sign, b"Subproject commit ", side.id.to_string().as_bytes()],
                );
            }
        }
    }
}

/// Takes each hunk of one file, and writes it to the patch.
struct Hunks<'a> {
    patch: &'a mut Vec<u8>,
    most_bytes: usize,
    /// The sides of the file, until they are written: before its first hunk, and not at all for a file with none.
    sides: Option<Sides>,
}

impl ConsumeHunk for Hunks<'_> {
    type Out = ();

    fn consume_hunk(
        &mut self,
        header: HunkHeader,
        lines: &[(DiffLineKind, &[u8])],
    ) -> std::io::Result<()> {
        if let Some(sides) = self.sides.take() {
            sides.write(self.patch);
        }
        let ranges = format!(
            "@@ -{} +{} @@",
            range(header.before_hunk_start, header.before_hunk_len),
            range(header.after_hunk_start, header.after_hunk_len)
        );
        line(self.patch, &[ranges.as_bytes()]);
        for &(kind, content) in lines {
            if self.patch.len() > self.most_bytes {
                return Err(std::io::Error::other("the patch is long enough"));
            }
            self.patch.push(match kind {
                DiffLineKind::Context => b' ',
                DiffLineKind::Add => b'+',
                DiffLineKind::Remove => b'-',
            });
            self.patch.extend_from_slice(content);
            // A line comes with its end. Only the last line of a file can lack one, and git says so after it.
            if !content.ends_with(b"\n") {
                line(self.patch, &[b"\n\\ No newline at end of file"]);
            }
        }
        Ok(())
    }

    fn finish(self) -> Self::Out {}
}

/// A run of lines as the header of a hunk writes it: `38,14`, `38` for one line, and the line before it for none.
fn range(start: u32, lines: u32) -> String {
    match lines {
        0 => format!("{},0", start.saturating_sub(1)),
        1 => start.to_string(),
        _ => format!("{start},{lines}"),
    }
}

/// The mode of an entry as git writes it: `100644`.
fn octal(mode: EntryMode) -> Vec<u8> {
    format!("{:06o}", mode.value()).into_bytes()
}

/// Writes one line of the patch from its parts.
fn line(patch: &mut Vec<u8>, parts: &[&[u8]]) {
    for part in parts {
        patch.extend_from_slice(part);
    }
    patch.push(b'\n');
}

/// A path after `prefix`, as git writes it in a header: plainly, or between double quotes with escapes when it
/// holds a character that git does not write plainly.
fn name(prefix: &str, path: &BStr) -> Vec<u8> {
    let plain = |byte: &u8| !(byte.is_ascii_control() || matches!(byte, b'"' | b'\\'));
    let mut name = Vec::with_capacity(prefix.len() + path.len() + 2);
    if path.iter().all(plain) {
        name.push_str(prefix);
        name.push_str(path);
        return name;
    }
    name.push(b'"');
    name.push_str(prefix);
    for &byte in path.iter() {
        match byte {
            b'"' => name.push_str("\\\""),
            b'\\' => name.push_str("\\\\"),
            b'\t' => name.push_str("\\t"),
            b'\n' => name.push_str("\\n"),
            b'\r' => name.push_str("\\r"),
            byte if byte.is_ascii_control() => name.push_str(format!("\\{byte:03o}")),
            byte => name.push(byte),
        }
    }
    name.push(b'"');
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_of_lines_is_written_as_git_writes_it_in_the_header_of_a_hunk() {
        assert_eq!(range(38, 14), "38,14");
        assert_eq!(range(38, 1), "38");
        assert_eq!(range(1, 0), "0,0");
        assert_eq!(range(12, 0), "11,0");
    }

    #[test]
    fn a_path_is_written_plainly_unless_it_holds_what_git_escapes() {
        assert_eq!(
            name("a/", BStr::new("src/two words.rs")),
            b"a/src/two words.rs"
        );
        assert_eq!(
            name("b/", BStr::new("caf\u{e9}.md")),
            "b/caf\u{e9}.md".as_bytes()
        );
        assert_eq!(name("a/", BStr::new("a\tb\"c\\d")), br#""a/a\tb\"c\\d""#);
        assert_eq!(name("", BStr::new("bell\x07")), br#""bell\007""#);
    }
}
