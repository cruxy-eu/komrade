//! Whether tmux told all that it was asked for.
//!
//! Since 3.7 tmux takes at most 100 ms for one format, which is a line of a listing. On a machine with much to do that may
//! pass, and then it leaves out the fields that it did not come to, without an error. What is missing would be taken for
//! what is not there: a session that ended, a client that is gone.

use crate::TmuxError;

/// The process of the server, asked for last: tmux always has one, so a line without it was cut. Text that is always the
/// same would not do, because tmux still writes it behind a field that it had no time for.
const END: &str = "\t#{pid}";

/// `format` with the field at its end that says that all of it was told.
pub(crate) fn with_end(format: &str) -> String {
    format!("{format}{END}")
}

/// The lines that tmux says when `ask` asks it with `format`: fields alone, with tabs between them. What is nested in one,
/// as in `#{m:…,…}`, may be cut in a line that is whole otherwise, as in 3.7c. None is there when one
/// of them was cut: the error names `what` was listed, and nothing of a line, which holds names and directories.
pub fn whole_lines(
    what: &str,
    format: &str,
    ask: impl FnOnce(&str) -> Result<Vec<String>, TmuxError>,
) -> Result<Vec<String>, TmuxError> {
    let mut whole = Vec::new();
    for mut line in ask(&with_end(format))? {
        // tmux stops in front of a field, so what it cut ends in a tab, or is empty.
        let (told, end) = line.rsplit_once('\t').unwrap_or(("", &line));
        if end.is_empty() {
            return Err(TmuxError::NotRead {
                reason: format!("it had no time to tell all of {what}"),
            });
        }
        // Otherwise a directory has a line break in its name, and this is a piece of its line.
        if end.bytes().all(|it| it.is_ascii_digit()) {
            line.truncate(told.len());
            whole.push(line);
        }
    }
    Ok(whole)
}

/// As [`whole_lines`], for a command that says one line.
pub fn whole_line(
    what: &str,
    format: &str,
    ask: impl FnOnce(&str) -> Result<String, TmuxError>,
) -> Result<String, TmuxError> {
    let lines = whole_lines(what, format, |format| Ok(vec![ask(format)?]))?;
    Ok(lines.into_iter().next().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(lines: &[&str]) -> Result<Vec<String>, String> {
        let lines = lines.iter().map(|it| (*it).to_owned()).collect();
        let whole = whole_lines("the sessions", "#{a}\t#{b}", |format| {
            assert_eq!(format, "#{a}\t#{b}\t#{pid}");
            Ok(lines)
        });
        whole.map_err(|error| error.to_string())
    }

    #[test]
    fn a_line_that_was_cut_makes_the_listing_an_error_that_repeats_nothing_of_it() {
        assert_eq!(
            read(&["1\t2\t40", "3\t\t40"]),
            Ok(vec!["1\t2".into(), "3\t".into()])
        );
        assert_eq!(read(&[]), Ok(Vec::new()));
        for cut in ["", "3\t", "secret\t4\t"] {
            let said = read(&["1\t2\t40", cut]).unwrap_err();
            assert_eq!(
                said,
                "the answer of tmux could not be read: it had no time to tell all of the sessions"
            );
        }
    }

    #[test]
    fn a_piece_of_a_line_with_a_line_break_in_it_cuts_nothing() {
        let lines = read(&["1\t/a", "b\t40", "3\t4\t40"]).unwrap();
        assert_eq!(lines.last().unwrap(), "3\t4");
    }
}
