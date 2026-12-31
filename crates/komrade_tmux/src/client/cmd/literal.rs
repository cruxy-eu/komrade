//! Values that tmux is to take as they are.

/// `value` for an argument that tmux reads as a format, so that it stands for itself there: a start directory, and the
/// name of a session or of a window.
///
/// The value of an option, a variable of the environment and a shell command are no formats, and are handed over as they
/// are.
pub(crate) fn literal(value: &str) -> String {
    let mut literal = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find('#') {
        let (before, from) = rest.split_at(at);
        let after = from.trim_start_matches('#');
        let hashes = &from[..from.len() - after.len()];
        literal.push_str(before);
        literal.push_str(hashes);
        // Before a `[` they begin a style, and tmux leaves all of them.
        if !after.starts_with('[') {
            literal.push_str(hashes);
        }
        rest = after;
    }
    literal.push_str(rest);
    literal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hash_is_doubled_unless_it_begins_a_style() {
        for (value, expected) in [
            ("/work/fix-login", "/work/fix-login"),
            ("fix#1", "fix##1"),
            ("a#{pid}b#", "a##{pid}b##"),
            ("a##b", "a####b"),
            ("a#[b", "a#[b"),
            ("a##[#P", "a##[##P"),
            ("é#ü", "é##ü"),
        ] {
            assert_eq!(literal(value), expected, "{value}");
        }
    }
}
