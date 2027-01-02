//! Whether tmux told all that it was asked for.
//!
//! Since 3.7 tmux takes at most 100 ms for one format, which is a line of a listing. On a machine with much to do that may
//! pass, and then it leaves out the fields that it did not come to, without an error. What is missing would be taken for
//! what is not there: a session that ended, a client that is gone.
//!
//! So each command that has tmux answer with a format asks for the process of the server before and behind it: tmux always
//! has one. Text that is always the same would not do, because tmux still writes it behind a field that it had no time for.

use super::{CmdProcess, TmuxError, not_read, succeeded};

/// `format` between two fields that say that all of it was told. It is made of fields alone: what is nested in one, as in
/// `#{m:…,…}`, may be cut in a line that is whole otherwise, as in 3.7c.
pub(crate) fn framed(format: &str) -> String {
    format!("#{{pid}}\t{format}\t#{{pid}}")
}

/// What tmux says for a [`framed`] format, for each thing that it lists. None of them when one was cut: the error names
/// `what` was listed, and nothing of a line, which holds names and directories.
pub(super) fn listed(mut process: CmdProcess, what: &str) -> Result<Vec<String>, TmuxError> {
    let mut said = String::new();
    let read = process.stdout.read_to_string(&mut said);
    read.map_err(|error| not_read(error.to_string()))?;
    succeeded(process)?;
    whole(&said).ok_or_else(|| not_read(format!("it had no time to tell all of {what}")))
}

/// What stands in each frame of `said`, or `None` when one of them does not end.
///
/// The name of a directory may have line breaks in it, so a line that begins no frame goes on with the one before.
fn whole(said: &str) -> Option<Vec<String>> {
    let server = said.split('\t').next()?;
    let (begins, ends) = (format!("{server}\t"), format!("\t{server}"));
    let mut whole = Vec::new();
    let mut open: Option<String> = None;
    for line in said.split_terminator('\n') {
        let told = match (open.take(), line.strip_prefix(&begins)) {
            (None, Some(line)) => line.to_owned(),
            (Some(begun), None) => format!("{begun}\n{line}"),
            (None, None) | (Some(_), Some(_)) => return None,
        };
        match told.strip_suffix(&ends) {
            Some(all) => whole.push(all.to_owned()),
            None => open = Some(told),
        }
    }
    open.is_none().then_some(whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_in_each_frame_is_told() {
        let told = |said| whole(said).unwrap();
        assert_eq!(told("40\t1\t2\t40\n40\t3\t\t40\n"), ["1\t2", "3\t"]);
        assert_eq!(told("40\t\t40\n"), [""]);
        assert!(told("").is_empty());
    }

    #[test]
    fn a_line_that_was_cut_anywhere_makes_the_whole_listing_none() {
        let line = "40\t1\t2\t40\n";
        for cut in ["", "40\t", "40\t1\t", "40\t1\t2\t"] {
            for said in [
                format!("{cut}\n"),
                format!("{cut}\n{line}"),
                format!("{line}{cut}\n"),
                format!("{line}{cut}\n{line}"),
            ] {
                assert_eq!(whole(&said), None, "{said:?}");
            }
        }
    }

    #[test]
    fn a_name_with_line_breaks_is_told_as_it_is_and_cuts_nothing() {
        let said = "40\t1\t/a\n\nb\n\t2\t40\n40\t3\t/c\t4\t40\n";
        assert_eq!(whole(said).unwrap(), ["1\t/a\n\nb\n\t2", "3\t/c\t4"]);
    }
}
