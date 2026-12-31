//! The code that a question is about, as whoever asked read it then.

use std::fmt;
use std::num::NonZeroU32;

use komrade_kernel::{CommitId, Repository};
use komrade_text::{one_line, several_lines};

/// Where a file is in its repository, from the root of that, with `/` between its parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodePath(String);

/// Why a text is no [`CodePath`]. It does not repeat it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CodePathError {
    #[error("a path goes from the root of the repository to a file, with no `.` and no `..` in it")]
    NotFromTheRoot,
    #[error("the path has a character that cannot be shown")]
    NotToBeShown,
    #[error("a path has at most {most} characters, and this one has {given}")]
    TooLong { most: usize, given: usize },
}

impl CodePath {
    pub const LONGEST: usize = 1_000;

    pub fn new(path: &str) -> Result<Self, CodePathError> {
        let given = path.chars().count();
        if given > Self::LONGEST {
            return Err(CodePathError::TooLong {
                most: Self::LONGEST,
                given,
            });
        }
        if path.split('/').any(|it| matches!(it, "" | "." | "..")) {
            return Err(CodePathError::NotFromTheRoot);
        }
        // It names a file, so nothing is taken out of it.
        if one_line(path) != path {
            return Err(CodePathError::NotToBeShown);
        }
        Ok(Self(path.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Where the lines of a [`CodePiece`] were read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeFrom {
    Commit(CommitId),
    /// On the disk, where the file was not as in the last commit.
    NotCommitted,
}

/// Lines that follow one another in one file.
#[derive(Clone, PartialEq, Eq)]
pub struct CodePiece {
    repository: Option<Repository>,
    path: CodePath,
    from: CodeFrom,
    first: NonZeroU32,
    lines: Vec<String>,
}

impl CodePiece {
    /// `first` is the number of the first of `lines`. A repository without a remote has no name.
    pub fn new<'a>(
        repository: Option<Repository>,
        path: CodePath,
        from: CodeFrom,
        first: NonZeroU32,
        lines: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        Self {
            repository,
            path,
            from,
            first,
            lines: lines.into_iter().map(code_line).collect(),
        }
    }

    pub fn repository(&self) -> Option<&Repository> {
        self.repository.as_ref()
    }

    pub fn path(&self) -> &CodePath {
        &self.path
    }

    pub fn from(&self) -> &CodeFrom {
        &self.from
    }

    pub fn first(&self) -> NonZeroU32 {
        self.first
    }

    pub fn lines(&self) -> impl ExactSizeIterator<Item = &str> {
        self.lines.iter().map(String::as_str)
    }
}

impl fmt::Debug for CodePiece {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let lines = self.lines.len();
        write!(f, "CodePiece({lines} lines, {:?})", self.from)
    }
}

/// `line` cleaned, with its tabs and what it is indented by. It stays one line, so those after it keep their numbers.
fn code_line(line: &str) -> String {
    let line = several_lines(line);
    line.trim_end_matches('\n').replace('\n', " ")
}

/// All the code of one question. It is never cut: whoever asks names less.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Code(Vec<CodePiece>);

/// Why pieces are not the code of a question.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CodeError {
    #[error("the code of a question is 1 to {most} pieces, and this is {given}")]
    Pieces { most: usize, given: usize },
    #[error("piece {piece} of the code has no line")]
    Empty { piece: usize },
    #[error("the code of a question is at most {most} lines, and this is {given}")]
    Lines { most: usize, given: usize },
    #[error("the code of a question is at most {most} bytes, and this is {given}")]
    Bytes { most: usize, given: usize },
}

impl Code {
    pub const MOST_PIECES: usize = 4;
    /// Of all pieces together, as are the bytes.
    pub const MOST_LINES: usize = 200;
    pub const MOST_BYTES: usize = 16 * 1024;

    pub fn new(pieces: Vec<CodePiece>) -> Result<Self, CodeError> {
        if !(1..=Self::MOST_PIECES).contains(&pieces.len()) {
            return Err(CodeError::Pieces {
                most: Self::MOST_PIECES,
                given: pieces.len(),
            });
        }
        if let Some(at) = pieces.iter().position(|it| it.lines.is_empty()) {
            return Err(CodeError::Empty { piece: at + 1 });
        }
        let lines = || pieces.iter().flat_map(|it| &it.lines);
        let given = lines().count();
        if given > Self::MOST_LINES {
            return Err(CodeError::Lines {
                most: Self::MOST_LINES,
                given,
            });
        }
        // Each with the end of its line.
        let given = lines().map(|it| it.len() + 1).sum();
        if given > Self::MOST_BYTES {
            return Err(CodeError::Bytes {
                most: Self::MOST_BYTES,
                given,
            });
        }
        Ok(Self(pieces))
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &CodePiece> {
        self.0.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece<'a>(lines: impl IntoIterator<Item = &'a str>) -> CodePiece {
        let path = CodePath::new("src/sync.rs").unwrap();
        let first = NonZeroU32::new(88).unwrap();
        CodePiece::new(None, path, CodeFrom::NotCommitted, first, lines)
    }

    #[test]
    fn a_line_keeps_its_tabs_and_its_indent_and_stays_one_line() {
        let read = piece(["\t  if a {\r", "\u{202e}b\u{2028}c \u{1b}[0m", ""]);
        assert_eq!(
            read.lines().collect::<Vec<_>>(),
            ["\t  if a {", "b c [0m", ""]
        );
    }

    #[test]
    fn too_much_code_is_refused_and_never_cut() {
        assert_eq!(
            Code::new(Vec::new()),
            Err(CodeError::Pieces { most: 4, given: 0 })
        );
        assert_eq!(
            Code::new(vec![piece(["a"]); 5]),
            Err(CodeError::Pieces { most: 4, given: 5 })
        );
        assert_eq!(
            Code::new(vec![piece(["a"]), piece([])]),
            Err(CodeError::Empty { piece: 2 })
        );

        let hundred = piece(["a"; 100]);
        assert!(Code::new(vec![hundred.clone(), hundred.clone()]).is_ok());
        assert_eq!(
            Code::new(vec![hundred.clone(), hundred, piece(["a"])]),
            Err(CodeError::Lines {
                most: 200,
                given: 201
            })
        );

        let most = "a".repeat(Code::MOST_BYTES - 1);
        assert!(Code::new(vec![piece([most.as_str()])]).is_ok());
        assert_eq!(
            Code::new(vec![piece([most.as_str()]), piece([""])]),
            Err(CodeError::Bytes {
                most: 16_384,
                given: 16_385
            })
        );
    }

    #[test]
    fn a_path_goes_from_the_root_of_the_repository_to_a_file() {
        assert!(CodePath::new("docs/my notes.md").is_ok());
        for path in [
            "",
            "/etc/passwd",
            "../a.rs",
            "src/../../a.rs",
            "./a.rs",
            "src/",
        ] {
            assert_eq!(CodePath::new(path), Err(CodePathError::NotFromTheRoot));
        }
        for path in ["a\nb.rs", "a\u{202e}b.rs"] {
            assert_eq!(CodePath::new(path), Err(CodePathError::NotToBeShown));
        }
        let long = "a".repeat(1_001);
        assert!(matches!(
            CodePath::new(&long),
            Err(CodePathError::TooLong { given: 1_001, .. })
        ));
    }

    #[test]
    fn its_debug_says_no_line() {
        let code = Code::new(vec![piece(["let secret = 1;"])]).unwrap();
        assert!(!format!("{code:?}").contains("secret"));
    }
}
