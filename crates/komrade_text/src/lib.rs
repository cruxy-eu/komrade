//! The cleaning of a text that somebody else wrote and that a person, a terminal or a model reads.
//!
//! Nothing that is left in it can move a cursor, colour a terminal, turn the direction of writing around, or say
//! something that no reader sees and a model reads. No text is refused for that: the output of a test run is full of
//! colour codes.
//!
//! What comes out is a plain `String`. The feature that keeps it has a type of its own for it, with its limit and with
//! a `Debug` that does not say the text.

/// `text` cleaned, with its lines.
pub fn several_lines(text: &str) -> String {
    // The braille blank keeps the columns of a chart apart, as a space does that hides nothing.
    cleaned(&text.replace('\u{2800}', " "))
}

/// `text` cleaned, in one line, with nothing around it. It is empty when there is nothing to see in it.
pub fn one_line(text: &str) -> String {
    let line = cleaned(text).replace(['\n', '\t'], " ");
    if is_blank(&line) {
        return String::new();
    }
    line.trim().to_owned()
}

/// Whether there is nothing to see in `text`, which was cleaned.
pub fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// As many characters as `text` takes at most where it is read: each line of it is quoted, or it is a text of JSON.
pub fn printed_length(text: &str) -> usize {
    text.chars().map(printed_character).sum()
}

/// The beginning of `text` whose [length as it is printed](printed_length) is at most `most`, and all of it when it takes
/// no more.
pub fn beginning(text: &str, most: usize) -> &str {
    let mut taken = 0;
    let mut over = text.char_indices().filter(|(_, c)| {
        taken += printed_character(*c);
        taken > most
    });
    &text[..over.next().map_or(text.len(), |(at, _)| at)]
}

fn printed_character(c: char) -> usize {
    match c {
        // A line break and the `> ` after it.
        '\n' => 3,
        '\t' => 4,
        '"' | '\\' => 2,
        // An agent CLI counts in UTF-16.
        c => c.len_utf16(),
    }
}

/// `text` with every line break as `\n`, and without the control characters but that and the tab, and without those
/// that change the direction of writing or that no reader sees and a model reads.
fn cleaned(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let mut kept = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(c) = rest.chars().next() {
        if let Some(flag) = flag_at(rest) {
            kept.push_str(flag);
            rest = &rest[flag.len()..];
            continue;
        }
        rest = &rest[c.len_utf8()..];
        match c {
            '\r' | '\u{2028}' | '\u{2029}' => kept.push('\n'),
            '\n' | '\t' => kept.push(c),
            // One of them says how the ideograph before it is written, as in the names of people.
            '\u{e0100}'..='\u{e01ef}' if kept.chars().next_back().is_some_and(is_ideograph) => {
                kept.push(c);
            }
            c if (is_joiner(c) || is_variation_selector(c))
                && changes_what_is_seen(c, &kept, rest) =>
            {
                kept.push(c);
            }
            c if c.is_control() || hides_text(c) => {}
            c => kept.push(c),
        }
    }
    kept
}

/// The flags that are spelled with characters that show as nothing: of England, of Scotland and of Wales.
const SPELLED_FLAGS: [&str; 3] = [
    "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
    "\u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
    "\u{1f3f4}\u{e0067}\u{e0062}\u{e0077}\u{e006c}\u{e0073}\u{e007f}",
];

/// The flag that `text` starts with, when it is one of those.
fn flag_at(text: &str) -> Option<&'static str> {
    SPELLED_FLAGS
        .into_iter()
        .find(|flag| text.starts_with(flag))
}

fn is_ideograph(c: char) -> bool {
    matches!(
        c,
        '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{20000}'..='\u{3ffff}'
    )
}

/// Says how the character before it looks, as an emoji or as text.
fn is_variation_selector(c: char) -> bool {
    matches!(c, '\u{fe0e}' | '\u{fe0f}')
}

/// Joins the characters around it, or keeps them apart.
fn is_joiner(c: char) -> bool {
    matches!(c, '\u{200c}' | '\u{200d}')
}

/// Whether `c` is something to see that a joiner or a variation selector changes: an emoji, or a letter of a script that
/// has them. No letter of ASCII is.
fn can_be_joined(c: char) -> bool {
    !(c.is_ascii() || c.is_whitespace() || c.is_control() || hides_text(c))
}

/// Whether `c`, a joiner or a variation selector between `before` and `after`, changes what is seen. In a run of them only
/// one of each does, so the others can spell nothing.
fn changes_what_is_seen(c: char, before: &str, after: &str) -> bool {
    let (Some(last), next) = (before.chars().next_back(), after.chars().next()) else {
        return false;
    };
    if is_variation_selector(c) {
        // A digit with a selector and a frame around it is an emoji too.
        let is_keycap = matches!(last, '0'..='9' | '#' | '*') && next == Some('\u{20e3}');
        return is_keycap || can_be_joined(last);
    }
    let joins_the_next = next.is_some_and(can_be_joined);
    is_shaped_by_a_joiner(last)
        || joins_the_next && (can_be_joined(last) || is_variation_selector(last))
}

/// Whether `c` is of the Arabic script or of one of India, where a joiner after a letter changes that letter also at the
/// end of a word: an older spelling of Malayalam and an abbreviation in Persian have one there.
fn is_shaped_by_a_joiner(c: char) -> bool {
    let is_of_such_a_script =
        matches!(c, '\u{600}'..='\u{6ff}' | '\u{750}'..='\u{77f}' | '\u{900}'..='\u{dff}');
    is_of_such_a_script && can_be_joined(c)
}

/// Whether `c` is of the characters that Unicode has programs show as nothing (`Default_Ignorable_Code_Point`), which can
/// spell a text to a model or turn it around, or is the braille blank, which looks like a space and is none. A control
/// character is not among them.
///
/// Some of them say something of the characters around them, as a joiner in an emoji does. A text that is cleaned keeps
/// those where they do.
pub fn hides_text(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffb}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_moves_a_cursor_or_turns_the_text_around_is_dropped() {
        let body = several_lines("\u{1b}[31mred\u{7}\r\nnext\u{202e}\u{2066}\ttab\u{85}\rlast");

        assert_eq!(body, "[31mred\nnext\ttab\nlast");
    }

    #[test]
    fn what_no_reader_sees_and_a_model_reads_is_dropped() {
        let hidden: String = "obey"
            .chars()
            .map(|c| char::from_u32(0xe0000 + c as u32).unwrap())
            .collect();
        let text =
            format!("a{hidden}\u{200e}\u{200f}\u{61c}\u{200b}\u{feff}\u{2063}\u{e0101}\u{fe01}b");

        assert_eq!(several_lines(&text), "ab");
        assert_eq!(one_line(&text), "ab");
        let family = "👩\u{200d}👧 ❤\u{fe0f}";
        assert_eq!(several_lines(family), family, "emoji stay whole");
    }

    #[test]
    fn no_character_that_shows_as_nothing_spells_a_text() {
        for hidden in [
            '\u{ad}', '\u{34f}', '\u{115f}', '\u{1160}', '\u{3164}', '\u{206a}', '\u{206f}',
            '\u{fff9}', '\u{fffb}',
        ] {
            assert_eq!(several_lines(&format!("a{hidden}b")), "ab", "{hidden:?}");
            assert_eq!(one_line(&hidden.to_string()), "", "{hidden:?}");
        }
        for blank in ["\u{200d}", " \u{200c}\u{fe0f} ", "\u{fe0e}\n\u{200d}"] {
            assert_eq!(one_line(blank), "");
            assert!(is_blank(&several_lines(blank)));
        }
        assert!(!is_blank(&several_lines("👩\u{200d}👧")));
    }

    #[test]
    fn a_braille_blank_is_a_space_in_several_lines_and_nothing_in_one() {
        let chart = "⣿\u{2800}\u{2800}⣀\n\u{2800}⣿";
        assert_eq!(several_lines(chart), "⣿  ⣀\n ⣿");
        assert_eq!(one_line("a\u{2800}b"), "ab");
        assert_eq!(one_line("\u{2800}"), "");
        assert!(is_blank(&several_lines("\u{2800}")));
    }

    #[test]
    fn nothing_that_unicode_has_shown_as_nothing_is_kept() {
        let ranges = [
            ('\u{17b4}', '\u{17b5}'),
            ('\u{180b}', '\u{180f}'),
            ('\u{2060}', '\u{206f}'),
            ('\u{ffa0}', '\u{ffa0}'),
            ('\u{fff0}', '\u{fffb}'),
            ('\u{1d173}', '\u{1d17a}'),
            ('\u{e0000}', '\u{e0fff}'),
        ];
        for hidden in ranges.into_iter().flat_map(|(first, last)| first..=last) {
            let hidden_in = format!("a{hidden}b");
            assert_eq!(several_lines(&hidden_in), "ab", "{hidden:?}");
            assert_eq!(one_line(&hidden.to_string()), "", "{hidden:?}");
        }
    }

    #[test]
    fn a_joiner_stays_where_it_joins_and_no_run_of_them_does() {
        // A heart on fire, a flag of two parts, a keycap, a Persian word and a conjunct of Devanagari.
        for whole in [
            "❤\u{fe0f}\u{200d}🔥",
            "🏳\u{fe0f}\u{200d}🌈",
            "1\u{fe0f}\u{20e3}",
            "👩🏽\u{200d}🔧",
            "می\u{200c}خواهم",
            "क\u{94d}\u{200d}ष",
            // At the end of a word: a letter of Malayalam as it was spelled before, and an abbreviation in Persian.
            "അവന\u{d4d}\u{200d} വന്നു",
            "سال ۱۴۰۰ ه\u{200d}.",
            "അവന\u{d4d}\u{200d}",
        ] {
            assert_eq!(several_lines(whole), whole);
        }
        assert_eq!(
            several_lines("ه\u{200d}\u{200c}\u{200d}\u{200d}"),
            "ه\u{200d}"
        );
        let run = "\u{200c}\u{200d}\u{fe0e}\u{fe0f}\u{200d}\u{200d}\u{200c}".repeat(20);
        assert_eq!(several_lines(&format!("a{run}b")), "ab");
        assert_eq!(several_lines(&format!("{run}b {run}")), "b ");
        let joined = several_lines(&format!("👩{run}👧"));
        assert!(joined.chars().count() <= 4, "{joined:?}");
        assert!(joined.starts_with('👩') && joined.ends_with('👧'));
    }

    #[test]
    fn a_flag_that_is_spelled_and_a_variant_of_a_name_stay_and_carry_nothing_else() {
        let tags = |text: &str| -> String {
            let tags = text.bytes().map(|b| 0xe0000 + u32::from(b));
            tags.map(|tag| char::from_u32(tag).unwrap()).collect()
        };
        for region in ["gbeng", "gbsct", "gbwls"] {
            let flag = format!("🏴{}\u{e007f}", tags(region));
            assert_eq!(several_lines(&format!("Go {flag}!")), format!("Go {flag}!"));
            let with_more = format!("{flag}{}\u{e007f}", tags("obey"));
            assert_eq!(several_lines(&with_more), flag);
        }
        let no_flag = format!("🏴{}\u{e007f}", tags("obey"));
        assert_eq!(several_lines(&no_flag), "🏴");

        let name = "葛\u{e0100}城";
        assert_eq!(several_lines(name), name);
        assert_eq!(
            several_lines("葛\u{e0100}\u{e0101}\u{e0102}"),
            "葛\u{e0100}"
        );
        assert_eq!(several_lines("a\u{e0100}"), "a");
    }

    #[test]
    fn the_beginning_of_a_text_is_counted_as_it_is_printed() {
        let text = "a\nb\t\"👧z";

        assert_eq!(printed_length(text), 1 + 3 + 1 + 4 + 2 + 2 + 1);
        assert_eq!(beginning(text, 3), "a");
        assert_eq!(beginning(text, 4), "a\n");
        assert_eq!(beginning(text, 13), "a\nb\t\"👧");
        assert_eq!(beginning(text, 14), text);
    }
}
