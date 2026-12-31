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
    /// It could not be read, so nothing is known of what is in it.
    NotRead(String),
}

/// Reads everything of the clone at `path`, and writes nothing.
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
        Err(NotWhole::NotRead(reason)) => CloneCondition::NotKnown { reason },
    }
}

fn look_over(path: &Path) -> Result<(), NotWhole> {
    if !path.join("HEAD").is_file() && !path.join("objects").is_dir() {
        let reason = "it holds something else than a clone";
        return Err(NotWhole::NotRead(reason.to_owned()));
    }
    // Every file is read before gitoxide says what it thinks of them: so an error of the disk, or a right that is
    // missing, is never taken for a clone that is spoiled.
    let mut directories = vec![path.to_owned()];
    while let Some(directory) = directories.pop() {
        let not_read = |error: io::Error| not_read(&directory, &error);
        for entry in std::fs::read_dir(&directory).map_err(not_read)? {
            let entry = entry.map_err(not_read)?;
            let kind = entry.file_type().map_err(not_read)?;
            if kind.is_dir() {
                directories.push(entry.path());
            } else if kind.is_file() {
                look_at(&entry.path())?;
            }
        }
    }
    let repo = gix::open_opts(path, gix::open::Options::isolated())
        .map_err(|error| NotWhole::Spoiled(said(error).to_string()))?;
    // It opens without a `HEAD` that can be read, and then writes no diff.
    repo.head()
        .map_err(|error| NotWhole::Spoiled(said(error).to_string()))?;
    let references = repo
        .references()
        .map_err(|error| NotWhole::Spoiled(said(error).to_string()))?;
    let all = references
        .all()
        .map_err(|error| NotWhole::Spoiled(said(error).to_string()))?;
    for reference in all {
        let reference = reference.map_err(|error| NotWhole::Spoiled(said(error).to_string()))?;
        let Some(id) = reference.target().try_id().map(ToOwned::to_owned) else {
            continue;
        };
        let name = reference.name().as_bstr();
        match repo.try_find_header(id) {
            Ok(Some(_)) => {}
            Ok(None) => {
                return Err(NotWhole::Spoiled(format!(
                    "`{name}` is at {id}, which is missing"
                )));
            }
            Err(error) => return Err(NotWhole::Spoiled(said(error).to_string())),
        }
    }
    Ok(())
}

/// Reads the file at `path` to its end, and says what is wrong with it as far as the file alone tells.
fn look_at(path: &Path) -> Result<(), NotWhole> {
    let spoiled = |what: &str| Err(NotWhole::Spoiled(format!("`{}` {what}", path.display())));
    let ends_with_its_hash = ends_with_its_hash(path).map_err(|error| not_read(path, &error))?;
    let is_of_a_pack = path
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with("pack-"));
    match path.extension().and_then(|extension| extension.to_str()) {
        // Whoever looks lets nobody write meanwhile, so nobody holds it any more, and it is in the way for good.
        Some("lock") => spoiled("is a lock that was left"),
        Some("pack" | "idx") if is_of_a_pack && !ends_with_its_hash => {
            spoiled("is not what was written")
        }
        Some("idx") if is_of_a_pack => {
            let pack: PathBuf = path.with_extension("pack");
            match std::fs::symlink_metadata(&pack) {
                Ok(_) => Ok(()),
                Err(error) if error.kind() == ErrorKind::NotFound => spoiled("has no pack"),
                Err(error) => Err(not_read(&pack, &error)),
            }
        }
        _ => Ok(()),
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
    NotWhole::NotRead(format!("`{}`: {error}", path.display()))
}
