//! What a change does to one file, as a hash: what a viewed mark keeps.

use std::fmt;
use std::str::FromStr;

use crate::patch::{HUNK, has_lost_bytes};

/// A hash of what a change does to one file, in hexadecimal digits.
///
/// Two patches of a file have the same one when they say the same of it. Where its lines are, the function that git finds
/// around them and the names of its blobs are left out. So it stays the same on a newer base, for as long as the lines
/// around each change do. A text that is no UTF-8 lost bytes when it was read, so the names of its blobs are in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PatchHash(blake3::Hash);

/// What can be wrong with a [`PatchHash`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PatchHashError {
    #[error("the hash of a patch is 64 hexadecimal digits: `{hash}`")]
    NotAHash { hash: String },
}

impl PatchHash {
    /// The hash of `patch`, the [part of a diff](crate::Patch::split) that is about one file.
    pub fn of(patch: &str) -> Self {
        let mut hasher = blake3::Hasher::new();
        // Each line of a hunk has a sign or a blank before its text, so only the header of a hunk starts like one.
        let hunks = patch
            .split_terminator('\n')
            .skip_while(|line| !line.starts_with(HUNK))
            .map(|line| match line.starts_with(HUNK) {
                true => HUNK,
                false => line,
            });
        for line in header(patch).chain(hunks) {
            hasher.update(line.as_bytes());
            hasher.update(b"\n");
        }
        Self(hasher.finalize())
    }

    pub fn new(hash: &str) -> Result<Self, PatchHashError> {
        blake3::Hash::from_hex(hash)
            .map(Self)
            .map_err(|_| PatchHashError::NotAHash {
                hash: hash.to_owned(),
            })
    }
}

/// What the patch of one file says of it before its hunks: its names, its mode, and that it is no text. The names of the
/// blobs are among them for a file that is no text and for one that lost bytes, since nothing else says that its content
/// changed.
fn header(patch: &str) -> impl Iterator<Item = &str> {
    let lines = patch
        .split_terminator('\n')
        .take_while(|line| !line.starts_with(HUNK));
    let is_whole = !has_lost_bytes(patch)
        && !lines
            .clone()
            .any(|line| line.starts_with("Binary files ") || line == "GIT binary patch");
    lines.filter(move |line| {
        let names_blobs = is_whole && line.starts_with("index ");
        let is_alike =
            line.starts_with("similarity index ") || line.starts_with("dissimilarity index ");
        !names_blobs && !is_alike
    })
}

impl FromStr for PatchHash {
    type Err = PatchHashError;

    fn from_str(hash: &str) -> Result<Self, Self::Err> {
        Self::new(hash)
    }
}

impl fmt::Display for PatchHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.to_hex())
    }
}
