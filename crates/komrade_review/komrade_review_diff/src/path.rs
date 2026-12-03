//! The paths of a patch, as git writes them in the header of a file.
//!
//! Git writes a path plainly, or between double quotes with escapes when it holds a character that it does not
//! write plainly: a tab, a quote, a backslash, or a byte outside ASCII.
//! Before the path of a side comes a prefix, `a/` or `b/`, which is no part of the path.

/// One side of a file, as its `---` or `+++` line names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Side {
    /// `/dev/null`: the file is not there on this side.
    Nowhere,
    Path(String),
}

const NOWHERE: &str = "/dev/null";

/// The side that the rest of a `---` or `+++` line names, without its prefix.
pub(crate) fn side(written: &str) -> Side {
    let name = name(written);
    if name == NOWHERE {
        Side::Nowhere
    } else {
        Side::Path(without_prefix(&name).to_owned())
    }
}

/// A name as a header line has it: without its quotes, and without the moment that other tools than git write
/// after a tab.
pub(crate) fn name(written: &str) -> String {
    match quoted(written) {
        Some((name, _)) => name,
        None => written.split('\t').next().unwrap_or(written).to_owned(),
    }
}

/// The path that a `diff --git` line names, when both of its sides name the same one.
///
/// A file that was moved has two paths there, and its header says each on a line of its own.
pub(crate) fn of_both_sides(sides: &str) -> Option<String> {
    if let Some((old, rest)) = quoted(sides) {
        let (new, _) = quoted(rest.trim_start())?;
        return same(&old, &new);
    }
    // A plain path may hold ` b/` itself, so the line is cut where its two halves are as long as each other.
    let half = sides.len().checked_sub(1)? / 2;
    let (old, new) = (sides.get(..half)?, sides.get(half + 1..)?);
    if sides.as_bytes().get(half) != Some(&b' ') {
        return None;
    }
    same(old, new)
}

fn same(old: &str, new: &str) -> Option<String> {
    let (old, new) = (without_prefix(old), without_prefix(new));
    (old == new).then(|| old.to_owned())
}

/// A path without what stands before its first slash: `a/src/lib.rs` is `src/lib.rs`.
fn without_prefix(path: &str) -> &str {
    path.split_once('/').map_or(path, |(_, rest)| rest)
}

/// The name between the double quotes that `written` starts with, and what follows the closing quote.
/// Nothing when `written` does not start with a quoted name.
fn quoted(written: &str) -> Option<(String, &str)> {
    let mut rest = written.strip_prefix('"')?.as_bytes();
    let mut name = Vec::new();
    loop {
        let (&byte, after) = rest.split_first()?;
        rest = after;
        match byte {
            b'"' => break,
            b'\\' => {
                let (&escaped, after) = rest.split_first()?;
                rest = after;
                match escaped {
                    b'a' => name.push(0x07),
                    b'b' => name.push(0x08),
                    b'f' => name.push(0x0c),
                    b'n' => name.push(b'\n'),
                    b'r' => name.push(b'\r'),
                    b't' => name.push(b'\t'),
                    b'v' => name.push(0x0b),
                    b'0'..=b'7' => {
                        let (digits, after) = rest.split_at_checked(2)?;
                        rest = after;
                        name.push(octal(&[escaped, digits[0], digits[1]])?);
                    }
                    other => name.push(other),
                }
            }
            other => name.push(other),
        }
    }
    // What is left starts after an ASCII quote, so it is still text.
    let rest = written.get(written.len() - rest.len()..)?;
    Some((String::from_utf8_lossy(&name).into_owned(), rest))
}

/// The byte that three octal digits write.
fn octal(digits: &[u8; 3]) -> Option<u8> {
    let written = std::str::from_utf8(digits).ok()?;
    u8::from_str_radix(written, 8).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_side_loses_its_prefix() {
        assert_eq!(side("a/src/lib.rs"), Side::Path("src/lib.rs".to_owned()));
        assert_eq!(side("b/Cargo.toml"), Side::Path("Cargo.toml".to_owned()));
    }

    #[test]
    fn dev_null_is_no_side() {
        assert_eq!(side("/dev/null"), Side::Nowhere);
    }

    #[test]
    fn a_name_ends_at_the_moment_another_tool_writes_after_it() {
        assert_eq!(
            side("a/notes.txt\t2026-01-01 09:00:00.000000000 +0000"),
            Side::Path("notes.txt".to_owned())
        );
    }

    #[test]
    fn a_quoted_name_is_read_with_its_escapes() {
        assert_eq!(name(r#""a/tab\there.txt""#), "a/tab\there.txt");
        assert_eq!(name(r#""a/say \"hi\".txt""#), "a/say \"hi\".txt");
        assert_eq!(name(r#""a/back\\slash.txt""#), "a/back\\slash.txt");
    }

    #[test]
    fn a_quoted_name_holds_the_bytes_that_its_octal_escapes_write() {
        // `é` is the two bytes 0xC3 0xA9 in UTF-8, which git writes as `\303\251`.
        assert_eq!(
            side(r#""b/caf\303\251.md""#),
            Side::Path("café.md".to_owned())
        );
    }

    #[test]
    fn a_quote_that_never_closes_is_read_as_it_is_written() {
        assert_eq!(name(r#""a/open.txt"#), r#""a/open.txt"#);
    }

    #[test]
    fn a_git_header_names_one_path_for_a_file_that_stayed_where_it_was() {
        assert_eq!(
            of_both_sides("a/src/lib.rs b/src/lib.rs"),
            Some("src/lib.rs".to_owned())
        );
    }

    #[test]
    fn a_git_header_with_a_space_in_its_path_is_cut_in_the_middle() {
        assert_eq!(
            of_both_sides("a/my notes b/x.txt b/my notes b/x.txt"),
            Some("my notes b/x.txt".to_owned())
        );
    }

    #[test]
    fn a_git_header_of_quoted_paths_names_their_path() {
        assert_eq!(
            of_both_sides(r#""a/tab\there.txt" "b/tab\there.txt""#),
            Some("tab\there.txt".to_owned())
        );
    }

    #[test]
    fn a_git_header_of_a_moved_file_names_no_single_path() {
        assert_eq!(of_both_sides("a/old.rs b/new.rs"), None);
        assert_eq!(of_both_sides("a/old.rs b/longer_new.rs"), None);
    }
}
