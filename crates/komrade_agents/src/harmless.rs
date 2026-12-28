//! What others wrote, so that an agent CLI takes it for words, and the agent gets no HTML comment.
//!
//! None of it parses Markdown: what is in code is treated as all the rest is.

use crate::TextTold;

/// `text` without its control characters but line breaks and tabs.
pub fn without_control(text: &str) -> String {
    let kept = |it: &char| !it.is_control() || matches!(it, '\n' | '\t');
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(kept)
        .collect()
}

/// `text` with a space in the place of each HTML comment, and whether that is all of it: it ends where a comment opens
/// that is never closed.
///
/// No `<!--` is left: the space keeps what is around a comment from making another one.
pub fn without_comments(text: &str) -> (String, TextTold) {
    let mut shown = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, opened)) = rest.split_once("<!--") {
        shown.push_str(before);
        // `<!-->` and `<!--->` are whole comments: the dashes that open them close them too.
        let whole = ["->", ">"].iter().find_map(|it| opened.strip_prefix(it));
        let after = whole.or_else(|| Some(opened.split_once("-->")?.1));
        let Some(after) = after else {
            return (shown, TextTold::Beginning);
        };
        shown.push(' ');
        rest = after;
    }
    shown.push_str(rest);
    (shown, TextTold::Whole)
}

/// `text` with a space after each `@`, the full-width one too, so that none names a file.
///
/// Claude Code puts a file that is named as `@path` in the conversation before the model reads a word, and may ask
/// nobody. Its documentation does not say where an `@` counts, so each one does, also that of an e-mail address.
pub fn without_mentions(text: &str) -> String {
    text.replace('@', "@ ").replace('＠', "＠ ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_space_is_in_the_place_of_each_comment_in_code_too() {
        for (text, shown) in [
            ("No comment -->.", "No comment -->."),
            ("One<!-- a -->two <!-- b\n\nc -->.", "One two  ."),
            ("`<!-- a -->`", "` `"),
            ("```\n<!-- a -->\n```", "```\n \n```"),
            ("<!-->One<!--->two<!---->three", " One two three"),
            ("é<!-- é -->é", "é é"),
            ("<!-<!-- -->- x -->", "<!- - x -->"),
            ("<<!-- -->!-- x -->", "< !-- x -->"),
            ("<!-- <!-- a --> b -->", "  b -->"),
        ] {
            let told = without_comments(text);
            assert_eq!(told, (shown.to_owned(), TextTold::Whole), "{text:?}");
            assert!(!told.0.contains("<!--"));
        }
    }

    #[test]
    fn a_text_ends_where_a_comment_is_never_closed() {
        for (text, shown) in [
            ("One <!-- two\n\nthree", "One "),
            ("<!-- a --> One <!--", "  One "),
            ("<!-- a ->", ""),
        ] {
            let told = without_comments(text);
            assert_eq!(told, (shown.to_owned(), TextTold::Beginning), "{text:?}");
        }
        let many = "<!--".repeat(20_000);
        assert_eq!(without_comments(&many).1, TextTold::Beginning);
    }

    #[test]
    fn every_at_sign_gets_a_space() {
        for (text, expected) in [
            ("@.env", "@ .env"),
            ("(@~/.ssh/config)", "(@ ~/.ssh/config)"),
            ("'@.env' \"@.env\"", "'@ .env' \"@ .env\""),
            ("@\"a b\"", "@ \"a b\""),
            ("```\n@.env\n```", "```\n@ .env\n```"),
            ("@@.env", "@ @ .env"),
            ("ada@example.com", "ada@ example.com"),
            ("＠.env a＠b", "＠ .env a＠ b"),
        ] {
            assert_eq!(without_mentions(text), expected, "{text:?}");
        }
    }

    #[test]
    fn control_characters_go_but_line_breaks_and_tabs() {
        let text = "a\u{1b}[31m\0b\u{7f}\u{9b}c\r\n\td\re";

        assert_eq!(without_control(text), "a[31mbc\n\td\ne");
    }
}
