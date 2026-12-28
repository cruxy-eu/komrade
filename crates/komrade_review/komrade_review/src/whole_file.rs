//! One file as a commit has it, whole.

use std::fmt;

/// What a head has at the path of a file.
///
/// Code is nobody's business but its reader's, so its `Debug` says only how long a text is.
#[derive(Clone, PartialEq, Eq)]
pub enum FileAtHead {
    /// The whole text, with its line ends as they are. What is not UTF-8 is replaced as in the patch of a change, so
    /// each line is the one that the patch has under the same number.
    Text(String),
    /// It is no text, as the patch says too.
    Binary { bytes: u64 },
    /// It is larger than [`MOST_BYTES`](Self::MOST_BYTES), and was not read.
    TooLarge { bytes: u64 },
    /// A symbolic link, which nothing follows, with what it points at as it is written.
    SymbolicLink { target: String },
    /// Another repository, at this commit.
    Submodule { commit: String },
}

impl FileAtHead {
    /// How large a file may be to be read whole.
    pub const MOST_BYTES: u64 = 4 * 1024 * 1024;

    /// How far into a file git looks for a NUL, which makes it no text.
    const LOOKED_AT: usize = 8000;

    /// The file that has this `content`.
    pub fn of(content: Vec<u8>) -> Self {
        let looked_at = &content[..content.len().min(Self::LOOKED_AT)];
        if looked_at.contains(&0) {
            return Self::Binary {
                bytes: content.len() as u64,
            };
        }
        Self::Text(match String::from_utf8(content) {
            Ok(text) => text,
            Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
        })
    }
}

impl fmt::Debug for FileAtHead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => write!(f, "Text({} bytes)", text.len()),
            Self::Binary { bytes } => write!(f, "Binary({bytes} bytes)"),
            Self::TooLarge { bytes } => write!(f, "TooLarge({bytes} bytes)"),
            Self::SymbolicLink { target } => write!(f, "SymbolicLink({target:?})"),
            Self::Submodule { commit } => write!(f, "Submodule({commit})"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_never_says_itself() {
        let file = FileAtHead::Text("a secret".to_owned());
        assert_eq!(format!("{file:?}"), "Text(8 bytes)");
    }

    #[test]
    fn a_nul_near_the_start_makes_a_file_no_text_and_other_bytes_are_replaced() {
        let mut late = vec![b'a'; FileAtHead::LOOKED_AT];
        late.push(0);

        assert_eq!(
            FileAtHead::of(vec![b'a', 0]),
            FileAtHead::Binary { bytes: 2 }
        );
        assert!(matches!(FileAtHead::of(late), FileAtHead::Text(_)));
        let text = |text: &str| FileAtHead::Text(text.to_owned());
        assert_eq!(FileAtHead::of(b"one\r\ntwo".to_vec()), text("one\r\ntwo"));
        assert_eq!(FileAtHead::of(b"caf\xe9\n".to_vec()), text("caf\u{fffd}\n"));
        assert_eq!(FileAtHead::of(Vec::new()), text(""));
    }
}
