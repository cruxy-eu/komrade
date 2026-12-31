//! Whether a clone on disk is whole. A power cut can leave a file of it empty or short, because nothing waits for the
//! disk after a fetch.

use std::fs::File;
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};

use gix::hash::{Kind, ObjectId, hasher};

use super::said;
use crate::clone::CloneCondition;

/// How long the hash is with which a pack and its index end, in bytes.
const HASH: usize = 20;

/// Why a clone is not called whole.
enum NotWhole {
    /// It was read, and what is in it is wrong.
    Spoiled(String),
    /// Something failed that says nothing of what is in it: a file could not be read, or gitoxide refused it.
    NotKnown(String),
}

/// What a look at the files came upon.
#[derive(Default)]
struct Found {
    /// The indices of the packs.
    indices: Vec<PathBuf>,
    /// The refs that are at a commit, by their files.
    named: Vec<(PathBuf, ObjectId)>,
}

/// Reads everything of the clone at `path`, in which nobody writes meanwhile, and writes nothing.
pub(super) fn condition(path: &Path) -> CloneCondition {
    let is_empty = std::fs::read_dir(path).map(|mut entries| entries.next().is_none());
    match is_empty {
        Ok(false) => {}
        Ok(true) => return CloneCondition::NotThere,
        Err(error) if error.kind() == ErrorKind::NotFound => return CloneCondition::NotThere,
        Err(error) => {
            return CloneCondition::NotKnown {
                reason: format!("`{}`: {error}", path.display()),
            };
        }
    }
    match look_over(path) {
        Ok(()) => CloneCondition::Whole,
        Err(NotWhole::Spoiled(reason)) => CloneCondition::Spoiled { reason },
        Err(NotWhole::NotKnown(reason)) => CloneCondition::NotKnown { reason },
    }
}

fn look_over(path: &Path) -> Result<(), NotWhole> {
    if !path.join("HEAD").is_file() && !path.join("objects").is_dir() {
        let reason = "it holds something else than a clone";
        return Err(NotWhole::NotKnown(reason.to_owned()));
    }
    // Every file is read before gitoxide says what it thinks of them: so an error of the disk, or a right that is
    // missing, is never taken for a clone that is spoiled.
    let mut found = Found::default();
    let refs = path.join("refs");
    let mut directories = vec![path.to_owned()];
    while let Some(directory) = directories.pop() {
        let not_read = |error: io::Error| not_read(&directory, &error);
        for entry in std::fs::read_dir(&directory).map_err(not_read)? {
            let entry = entry.map_err(not_read)?;
            let kind = entry.file_type().map_err(not_read)?;
            if kind.is_dir() {
                directories.push(entry.path());
            } else if kind.is_file() {
                let file = entry.path();
                look_at(&file, &mut found)?;
                if file == path.join("HEAD") || file.starts_with(&refs) {
                    found.named.extend(named_by(&file)?);
                } else if file == path.join("config") {
                    is_written(&file)?;
                }
            }
        }
    }
    has_what_its_refs_name(path, &found)?;
    // All that komrade can tell from the bytes is right. When gitoxide fails all the same, it may have run out of files or
    // of memory, or not know something that a later version wrote.
    let repo = gix::open_opts(path, gix::open::Options::isolated())
        .map_err(|error| NotWhole::NotKnown(said(error).to_string()))?;
    repo.head()
        .map_err(|error| NotWhole::NotKnown(said(error).to_string()))?;
    Ok(())
}

/// Whether every commit is there that a ref of the clone at `path` names.
///
/// gitoxide is not asked for a commit: it says that one is missing also when it could not open the index that has it.
fn has_what_its_refs_name(path: &Path, found: &Found) -> Result<(), NotWhole> {
    let indices: Result<Vec<_>, _> = found
        .indices
        .iter()
        .map(|index| gix::odb::pack::index::File::at(index, Kind::Sha1))
        .collect();
    let indices = indices.map_err(|error| NotWhole::NotKnown(said(error).to_string()))?;
    for (reference, id) in &found.named {
        if indices.iter().any(|index| index.lookup(id).is_some()) {
            continue;
        }
        let hex = id.to_string();
        let loose = path.join("objects").join(&hex[..2]).join(&hex[2..]);
        match std::fs::symlink_metadata(&loose) {
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Err(NotWhole::Spoiled(format!(
                    "`{}` is at {id}, which is missing",
                    reference.display()
                )));
            }
            Err(error) => return Err(not_read(&loose, &error)),
        }
    }
    Ok(())
}

/// Reads the file at `path` to its end, and says what is wrong with it as far as the file alone tells.
fn look_at(path: &Path, found: &mut Found) -> Result<(), NotWhole> {
    let spoiled = |what: &str| Err(NotWhole::Spoiled(format!("`{}` {what}", path.display())));
    let ends_with_its_hash = ends_with_its_hash(path).map_err(|error| not_read(path, &error))?;
    let is_of_a_pack = path
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with("pack-"));
    match path.extension().and_then(|extension| extension.to_str()) {
        // Nobody writes here now, so nobody holds it any more, and it is in the way for good.
        Some("lock") => spoiled("is a lock that was left"),
        Some("pack" | "idx") if is_of_a_pack && !ends_with_its_hash => {
            spoiled("is not what was written")
        }
        Some("idx") if is_of_a_pack => {
            let pack: PathBuf = path.with_extension("pack");
            match std::fs::symlink_metadata(&pack) {
                Ok(_) => {
                    found.indices.push(path.to_owned());
                    Ok(())
                }
                Err(error) if error.kind() == ErrorKind::NotFound => spoiled("has no pack"),
                Err(error) => Err(not_read(&pack, &error)),
            }
        }
        _ => Ok(()),
    }
}

/// The commit that the ref in the file `path` is at, and none when it names another ref.
fn named_by(path: &Path) -> Result<Option<(PathBuf, ObjectId)>, NotWhole> {
    let is_no_ref = path
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'));
    if is_no_ref {
        return Ok(None);
    }
    let content = std::fs::read(path).map_err(|error| not_read(path, &error))?;
    let content = content.trim_ascii();
    if content.starts_with(b"ref: ") {
        return Ok(None);
    }
    match ObjectId::from_hex(content) {
        Ok(id) => Ok(Some((path.to_owned(), id))),
        Err(_) => Err(NotWhole::Spoiled(format!(
            "`{}` names no commit",
            path.display()
        ))),
    }
}

/// That something is in the file at `path`, and not the zeroes of a page that never came to the disk.
fn is_written(path: &Path) -> Result<(), NotWhole> {
    let content = std::fs::read(path).map_err(|error| not_read(path, &error))?;
    match content.iter().all(|byte| *byte == 0) {
        true => Err(NotWhole::Spoiled(format!(
            "`{}` says nothing",
            path.display()
        ))),
        false => Ok(()),
    }
}

/// Whether the file at `path` ends with the hash of all that comes before it.
fn ends_with_its_hash(path: &Path) -> io::Result<bool> {
    let mut file = File::open(path)?;
    let mut hash = hasher(Kind::Sha1);
    // What was read and may be the hash at the end.
    let mut held: Vec<u8> = Vec::new();
    let mut chunk = vec![0; 128 * 1024];
    loop {
        let read = match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        held.extend_from_slice(&chunk[..read]);
        let before = held.len().saturating_sub(HASH);
        hash.update(&held[..before]);
        held.drain(..before);
    }
    let (Ok(at_the_end), Ok(hash)) = (ObjectId::try_from(held.as_slice()), hash.try_finalize())
    else {
        return Ok(false);
    };
    Ok(at_the_end == hash)
}

fn not_read(path: &Path, error: &io::Error) -> NotWhole {
    NotWhole::NotKnown(format!("`{}`: {error}", path.display()))
}
