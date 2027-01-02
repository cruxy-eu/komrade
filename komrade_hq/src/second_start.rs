//! That komrade HQ has one window for each daemon: what a start comes to when a window is open already.

use std::fmt;

/// Which program an app is. Two that were built from the same version are still two: an update from the sources has no
/// version of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build(String);

/// What tells the file of one program from that of the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgramFile {
    /// When it was written, in nanoseconds since 1970.
    pub written_at: u128,
    pub length: u64,
}

impl Build {
    /// The program of `version` in `file`, or of a file that cannot be looked at.
    pub fn new(version: &str, file: Option<ProgramFile>) -> Self {
        Self(match file {
            Some(ProgramFile { written_at, length }) => format!("{version} {written_at} {length}"),
            None => version.to_owned(),
        })
    }

    /// The build that an open app `said` it is. Whatever it says, it is either this one or another one.
    pub fn said(said: &str) -> Self {
        Self(said.to_owned())
    }
}

impl fmt::Display for Build {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Started {
    /// The app.
    App,
    /// Only the question whether a window is open, as `komrade hq` asks it.
    Question,
}

/// What was found of an app that is open for the same daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Nothing,
    /// It brought its window to the front, and it is this build.
    Shown(Build),
    /// It answered something that is not known here.
    NotUnderstood,
    /// It is there, and did not answer in time.
    Silent,
}

/// What a start comes to. What is said of it is a line for whoever started it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    OpensAWindow,
    /// There was only the question, and no window is open.
    NoneIsOpen,
    IsInFront(&'static str),
    /// A window is open, and did not come to the front as far as is known.
    StaysWhereItIs(&'static str),
}

/// How the process ends that opens no window. `komrade hq` knows these numbers, and may be of another version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitCode(pub u8);

impl Outcome {
    /// How the process ends, or none when it goes on with a window.
    pub fn exit_code(&self) -> Option<ExitCode> {
        match self {
            Self::OpensAWindow => None,
            Self::IsInFront(_) => Some(ExitCode(0)),
            Self::NoneIsOpen => Some(ExitCode(3)),
            Self::StaysWhereItIs(_) => Some(ExitCode(4)),
        }
    }
}

const IN_FRONT: &str = "komrade HQ is open already, and its window was asked to come to the front.";
const IN_FRONT_AS_ANOTHER: &str = "komrade HQ is open already, and its window was asked to come to the front. It is another build \
     than the one you just started: quit it with \u{2318}Q and start it again to have this one.";
const NOT_UNDERSTOOD: &str = "komrade HQ is open already, and what it answered is not known to the build you just started, so \
     nothing was started. Go to its window, quit it with \u{2318}Q and start it again to have this one.";
const SILENT: &str = "komrade HQ is open and does not answer, so nothing was started. Try again in a moment. If it \
     hangs, end it with \"Force Quit\" in the Apple menu, and start it again.";

/// What comes of starting `started`, which is the build `mine`, after `found`.
pub fn outcome(started: Started, found: &Found, mine: &Build) -> Outcome {
    match (found, started) {
        (Found::Nothing, Started::App) => Outcome::OpensAWindow,
        (Found::Nothing, Started::Question) => Outcome::NoneIsOpen,
        (Found::Shown(open), _) if open == mine => Outcome::IsInFront(IN_FRONT),
        (Found::Shown(_), _) => Outcome::IsInFront(IN_FRONT_AS_ANOTHER),
        (Found::Silent, _) => Outcome::StaysWhereItIs(SILENT),
        (Found::NotUnderstood, _) => Outcome::StaysWhereItIs(NOT_UNDERSTOOD),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(written_at: u128) -> Build {
        let file = ProgramFile {
            written_at,
            length: 7,
        };
        Build::new("0.4.0", Some(file))
    }

    #[test]
    fn a_window_opens_when_none_is_there_and_the_question_opens_none() {
        let of = |started| outcome(started, &Found::Nothing, &build(1));
        assert_eq!(of(Started::App), Outcome::OpensAWindow);
        assert_eq!(of(Started::Question), Outcome::NoneIsOpen);
    }

    #[test]
    fn nothing_starts_next_to_an_open_window_whatever_was_started() {
        for started in [Started::App, Started::Question] {
            let of = |found| outcome(started, &found, &build(1));
            assert_eq!(of(Found::Shown(build(1))), Outcome::IsInFront(IN_FRONT));
            assert_eq!(of(Found::Silent), Outcome::StaysWhereItIs(SILENT));
            let not_understood = Outcome::StaysWhereItIs(NOT_UNDERSTOOD);
            assert_eq!(of(Found::NotUnderstood), not_understood);
        }
    }

    #[test]
    fn a_window_of_another_build_is_in_front_too_and_the_line_says_how_to_get_this_one() {
        let of = |open| outcome(Started::App, &Found::Shown(open), &build(1));
        let another = Outcome::IsInFront(IN_FRONT_AS_ANOTHER);
        assert_eq!(of(build(2)), another, "the same version, built later");
        assert_eq!(of(Build::new("0.4.0", None)), another);
        assert_eq!(of(Build::said("what a later one may say")), another);
    }

    #[test]
    fn komrade_hq_reads_from_the_exit_code_what_came_of_the_question() {
        let of = |outcome: Outcome| outcome.exit_code().map(|it| it.0);
        assert_eq!(of(Outcome::OpensAWindow), None);
        assert_eq!(of(Outcome::IsInFront(IN_FRONT)), Some(0));
        assert_eq!(of(Outcome::NoneIsOpen), Some(3));
        assert_eq!(of(Outcome::StaysWhereItIs(SILENT)), Some(4));
    }

    #[test]
    fn a_build_is_the_same_one_after_it_was_said() {
        assert_eq!(Build::said(&build(1).to_string()), build(1));
        assert_eq!(build(1).to_string(), "0.4.0 1 7");
    }
}
