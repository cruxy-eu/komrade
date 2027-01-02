//! The code that a question is about, as it is typed: `<path>:<from>-<to>`, and its lines, read for the question.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use clap::Args;
use komrade_git::{FileRead, FileReadError, ReadAs, ReadFrom, read_file};
use komrade_kernel::{CommitId, CommitIdError, Repository};
use komrade_questions::{Code, CodeError};
use komrade_questions_client::{AskedCode, CodeFrom, CodePlace, QuestionText};

/// Of one file. The question takes far less of it.
const READS_AT_MOST: u64 = 8 * 1024 * 1024;

/// The code that a question of an agent is about.
#[derive(Args, Default)]
pub struct CodeArgs {
    #[arg(long = "code", value_name = "PATH:FROM-TO", help = code_help())]
    pub code: Vec<TypedCode>,

    /// The commit that has those lines. Without it they are read as the files are now
    #[arg(long, value_name = "COMMIT", requires = "code")]
    pub at: Option<String>,
}

fn code_help() -> String {
    let most = Code::MOST_PIECES;
    format!(
        "Lines that it is about, as `src/sync.rs:88-120`, or one line as `src/sync.rs:88`. Once for each piece, up to {most}"
    )
}

/// `src/sync.rs:88-120`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedCode {
    file: PathBuf,
    first: NonZeroU32,
    last: NonZeroU32,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TypedCodeError {
    #[error("lines are typed behind the file, as `src/sync.rs:88-120`, and counted from 1")]
    NoLines,
    #[error("line {last} is before line {first}")]
    Backwards { first: NonZeroU32, last: NonZeroU32 },
}

impl FromStr for TypedCode {
    type Err = TypedCodeError;

    fn from_str(typed: &str) -> Result<Self, Self::Err> {
        let parted = typed.rsplit_once(':').filter(|(file, _)| !file.is_empty());
        let (file, lines) = parted.ok_or(TypedCodeError::NoLines)?;
        let (first, last) = lines.split_once('-').unwrap_or((lines, lines));
        let number = |it: &str| it.parse().map_err(|_| TypedCodeError::NoLines);
        let (first, last) = (number(first)?, number(last)?);
        if last < first {
            return Err(TypedCodeError::Backwards { first, last });
        }
        Ok(Self {
            file: file.into(),
            first,
            last,
        })
    }
}

/// Why the code of a question was not read. Each names the file as it was typed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(super) enum ReadCodeError {
    #[error("`{}`: {error}", file.display())]
    NotRead { file: PathBuf, error: FileReadError },
    #[error("`{}`: git named its commit as nobody knows one: {error}", file.display())]
    NoCommit { file: PathBuf, error: CommitIdError },
    #[error("`{}` is no text", file.display())]
    NoText { file: PathBuf },
    #[error("`{}` has {has} lines, and line {last} was asked for", file.display())]
    PastTheEnd {
        file: PathBuf,
        has: usize,
        last: NonZeroU32,
    },
    #[error("{error}")]
    TooMuch { error: CodeError },
}

/// The lines that were typed, read now from git or from the disk, for a command that runs in `directory`.
pub(super) fn read(args: &CodeArgs, directory: &Path) -> Result<Vec<AskedCode>, ReadCodeError> {
    let read_as = args.at.as_deref().map_or(ReadAs::ItIs, ReadAs::At);
    let pieces = args.code.iter().map(|typed| {
        let read = read_file(&directory.join(&typed.file), read_as, READS_AT_MOST);
        let read = read.map_err(|error| ReadCodeError::NotRead {
            file: typed.file.clone(),
            error,
        })?;
        asked(typed, read)
    });
    let pieces = pieces.collect::<Result<Vec<_>, _>>()?;
    fits(&pieces)?;
    Ok(pieces)
}

/// The daemon says it too, of all that reaches it. Far more than a question takes never does.
fn fits(pieces: &[AskedCode]) -> Result<(), ReadCodeError> {
    if pieces.is_empty() {
        return Ok(());
    }
    let lines = pieces.iter().flat_map(|it| &it.lines);
    Code::may_have(pieces.len(), lines.map(QuestionText::as_str))
        .map_err(|error| ReadCodeError::TooMuch { error })
}

fn asked(typed: &TypedCode, read: FileRead) -> Result<AskedCode, ReadCodeError> {
    let file = || typed.file.clone();
    let from = match read.from {
        ReadFrom::Commit(commit) => CodeFrom::Commit {
            commit: CommitId::new(&commit).map_err(|error| ReadCodeError::NoCommit {
                file: file(),
                error,
            })?,
        },
        ReadFrom::Disk => CodeFrom::NotCommitted,
    };
    let text = String::from_utf8(read.content).ok();
    // Git takes one with a zero in it for no text too.
    let text = text.filter(|it| !it.contains('\0'));
    let text = text.ok_or_else(|| ReadCodeError::NoText { file: file() })?;
    Ok(AskedCode {
        place: CodePlace {
            // One that no forge has is named by nothing that another machine knows.
            repository: read
                .origin
                .and_then(|it| Repository::from_remote_url(&it).ok()),
            path: read.path,
            from,
            first: typed.first,
        },
        lines: lines(&text, typed)?,
    })
}

fn lines(text: &str, typed: &TypedCode) -> Result<Vec<QuestionText>, ReadCodeError> {
    let (first, last) = (typed.first.get() as usize, typed.last.get() as usize);
    let all = || text.split_terminator('\n');
    let has = all().count();
    if last > has {
        return Err(ReadCodeError::PastTheEnd {
            file: typed.file.clone(),
            has,
            last: typed.last,
        });
    }
    let lines = all().skip(first - 1).take(last - first + 1);
    Ok(lines.map(QuestionText::new).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> TypedCode {
        text.parse().expect("code")
    }

    fn read_as(content: &[u8], from: ReadFrom) -> FileRead {
        FileRead {
            path: "src/a.rs".to_owned(),
            from,
            origin: Some("git@github.com:acme/widgets.git".to_owned()),
            content: content.to_vec(),
        }
    }

    #[test]
    fn code_is_typed_as_a_file_and_its_lines() {
        let number = |it| NonZeroU32::new(it).unwrap();
        let code = |file: &str, first, last| TypedCode {
            file: file.into(),
            first: number(first),
            last: number(last),
        };
        assert_eq!(typed("src/a.rs:88-120"), code("src/a.rs", 88, 120));
        assert_eq!(typed("a:b.rs:7"), code("a:b.rs", 7, 7));
        for text in [
            "src/a.rs", "a.rs:", ":3", "a.rs:0", "a.rs:3-", "a.rs:x", "a.rs:-3",
        ] {
            assert_eq!(text.parse::<TypedCode>(), Err(TypedCodeError::NoLines));
        }
        let (first, last) = (number(9), number(3));
        let backwards = Err(TypedCodeError::Backwards { first, last });
        assert_eq!("a.rs:9-3".parse::<TypedCode>(), backwards);
    }

    #[test]
    fn the_lines_that_were_typed_are_asked_with_where_they_are() {
        let commit = "4f2c1e9a0b3d5c7e9f1a2b4c6d8e0f1a3b5c7d9e";
        let from = ReadFrom::Commit(commit.to_owned());
        let read = read_as(b"one\n\ttwo\n\nfour", from);
        let asked = asked(&typed("../a.rs:2-4"), read).unwrap();
        assert_eq!(asked.lines, ["\ttwo", "", "four"].map(QuestionText::new));
        let place = CodePlace {
            repository: Some("github.com/acme/widgets".parse().unwrap()),
            path: "src/a.rs".to_owned(),
            from: CodeFrom::Commit {
                commit: CommitId::new(commit).unwrap(),
            },
            first: NonZeroU32::new(2).unwrap(),
        };
        assert_eq!(asked.place, place);
    }

    #[test]
    fn lines_past_the_end_and_what_is_no_text_are_refused() {
        let refused = |typed: &str, content: &[u8]| {
            let read = read_as(content, ReadFrom::Disk);
            let typed = typed.parse().unwrap();
            asked(&typed, read).unwrap_err().to_string()
        };
        let past = refused("a.rs:2-3", b"one\ntwo\n");
        assert_eq!(past, "`a.rs` has 2 lines, and line 3 was asked for");
        assert_eq!(refused("a.rs:1", b"a\0b"), "`a.rs` is no text");
        assert_eq!(refused("a.rs:1", b"\xff\xfe"), "`a.rs` is no text");
    }

    #[test]
    fn more_than_a_question_takes_is_refused_before_it_is_sent() {
        let refused = |typed: &str, content: &str| {
            let read = read_as(content.as_bytes(), ReadFrom::Disk);
            let piece = asked(&typed.parse().unwrap(), read).unwrap();
            fits(&[piece]).unwrap_err().to_string()
        };
        let lines = refused("a.rs:1-201", &"a\n".repeat(201));
        assert!(lines.contains("at most 200 lines"), "{lines}");
        let bytes = refused("a.rs:1", &"a".repeat(2 * 1024 * 1024));
        assert!(bytes.contains("at most 16384 bytes"), "{bytes}");
        assert_eq!(fits(&[]), Ok(()));
    }

    #[test]
    fn a_file_that_is_not_there_is_named_as_it_was_typed() {
        let directory = tempfile::tempdir().unwrap();
        let args = CodeArgs {
            code: vec![typed("src/a.rs:1")],
            at: None,
        };
        let refused = read(&args, directory.path()).unwrap_err().to_string();
        assert!(refused.starts_with("`src/a.rs`: "), "{refused}");
    }
}
