//! What a sender wrote, and the request that it came with.
//!
//! A text is cleaned where it is made, so nothing that is kept can move a cursor, colour a terminal or turn the
//! direction of writing around. It is not refused for that: the output of a test run is full of colour codes.
//! No `Debug` here says the text, so no log has it.

use std::fmt;
use std::str::FromStr;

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

/// Whether there is nothing to see in `text`, which was cleaned.
fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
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

/// The characters that Unicode has programs show as nothing (`Default_Ignorable_Code_Point`), which can spell a text to a
/// model, and the braille blank, which looks like a space and is none. Those among them that say something of the
/// characters around them are looked at first.
///
/// `is_not_seen` in the `words` of `komrade_journal_api` is a copy of this list: change both.
fn hides_text(c: char) -> bool {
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

/// As many characters as `text` takes at most where it is read: each line of it is quoted, or it is a text of JSON.
pub(crate) fn printed(text: &str) -> usize {
    text.chars().map(printed_character).sum()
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

/// `text` cleaned, in one line, with nothing around it. It is empty when there is nothing to see in it.
fn one_line(text: &str) -> String {
    let line = cleaned(text).replace(['\n', '\t'], " ");
    if is_blank(&line) {
        return String::new();
    }
    line.trim().to_owned()
}

/// What a sender calls one request, so that sending it again sends nothing twice.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(String);

/// Why a text is no [`RequestId`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the ID of a request is 8 to 64 characters of `a-z`, `0-9` and `-`")]
pub struct RequestIdError;

impl RequestId {
    pub fn new(id: &str) -> Result<Self, RequestIdError> {
        let is_known = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        if (8..=64).contains(&id.len()) && id.bytes().all(is_known) {
            Ok(Self(id.to_owned()))
        } else {
            Err(RequestIdError)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for RequestId {
    type Err = RequestIdError;

    fn from_str(id: &str) -> Result<Self, Self::Err> {
        Self::new(id)
    }
}

/// What a message is about, in one line.
#[derive(Clone, PartialEq, Eq)]
pub struct Subject(String);

/// Why a text is no [`Subject`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SubjectError {
    #[error("a message has a subject")]
    Empty,
    #[error(
        "a subject is at most {most} characters, and this one has {given}: the rest goes in the body"
    )]
    TooLong { most: usize, given: usize },
}

impl Subject {
    /// As many characters as a subject has at most.
    pub const LONGEST: usize = 200;

    pub fn new(text: &str) -> Result<Self, SubjectError> {
        let line = one_line(text);
        match line.chars().count() {
            0 => Err(SubjectError::Empty),
            given if given > Self::LONGEST => Err(SubjectError::TooLong {
                most: Self::LONGEST,
                given,
            }),
            _ => Ok(Self(line)),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A question as it was typed: what stands in its first line is the subject, and all of it is the body when it says more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub subject: Subject,
    pub body: Body,
}

/// Why a text is no [`Question`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QuestionError {
    #[error("a question has words")]
    Empty,
    #[error("{error}")]
    TooLong { error: BodyError },
}

impl Question {
    pub fn new(text: &str) -> Result<Self, QuestionError> {
        let body = Body::new(text.trim()).map_err(|error| QuestionError::TooLong { error })?;
        let mut lines = body.as_str().lines().map(one_line);
        let first = lines
            .find(|line| !line.is_empty())
            .ok_or(QuestionError::Empty)?;
        let subject: String = first.chars().take(Subject::LONGEST).collect();
        let subject = Subject::new(&subject).map_err(|_| QuestionError::Empty)?;
        let says_more = one_line(body.as_str()) != subject.as_str();
        Ok(Self {
            subject,
            body: if says_more { body } else { Body::default() },
        })
    }
}

impl fmt::Debug for Subject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Subject({} characters)", self.0.chars().count())
    }
}

/// What a message says below its subject, which may be nothing.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Body(String);

/// Why a text is no [`Body`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "a message is at most {most} bytes, and this one has {given}: write a longer text to a file, and send its path"
)]
pub struct BodyError {
    pub most: usize,
    pub given: usize,
}

impl Body {
    /// As many bytes as a body has at most.
    pub const LARGEST: usize = 64 * 1024;

    pub fn new(text: &str) -> Result<Self, BodyError> {
        // The braille blank keeps the columns of a chart apart, as a space does that hides nothing.
        let text = cleaned(&text.replace('\u{2800}', " "));
        if text.len() > Self::LARGEST {
            return Err(BodyError {
                most: Self::LARGEST,
                given: text.len(),
            });
        }
        Ok(Self(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn characters(&self) -> usize {
        self.0.chars().count()
    }

    /// The beginning of it that takes `most` characters where it is read, and all of it when it takes no more.
    pub fn beginning(&self, most: usize) -> Self {
        let mut taken = 0;
        let fits = self.0.chars().take_while(|c| {
            taken += printed_character(*c);
            taken <= most
        });
        Self(fits.collect())
    }
}

impl fmt::Debug for Body {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Body({} characters)", self.characters())
    }
}

/// What a reply says, which is never nothing: a reply has no subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyBody(Body);

/// Why a text is no [`ReplyBody`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReplyBodyError {
    #[error("a reply has words")]
    Empty,
    #[error("{error}")]
    TooLong { error: BodyError },
}

impl ReplyBody {
    pub fn new(text: &str) -> Result<Self, ReplyBodyError> {
        let body = Body::new(text).map_err(|error| ReplyBodyError::TooLong { error })?;
        if is_blank(body.as_str()) {
            return Err(ReplyBodyError::Empty);
        }
        Ok(Self(body))
    }

    pub fn as_body(&self) -> &Body {
        &self.0
    }
}

impl From<ReplyBody> for Body {
    fn from(reply: ReplyBody) -> Self {
        reply.0
    }
}

/// The answers that a question gives to choose from.
#[derive(Clone, PartialEq, Eq)]
pub struct Options(Vec<String>);

/// Why some texts are no [`Options`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OptionsError {
    #[error("a question has 2 to {most} answers to choose from, and this one has {given}")]
    Count { most: usize, given: usize },
    #[error("an answer to choose from is not empty")]
    Empty,
    #[error("an answer to choose from is at most {most} characters, and one has {given}")]
    TooLong { most: usize, given: usize },
}

impl Options {
    /// As many answers as there are to choose from at most.
    pub const MOST: usize = 8;

    /// As many characters as one of them has at most.
    pub const LONGEST: usize = 80;

    pub fn new<T: AsRef<str>>(options: &[T]) -> Result<Self, OptionsError> {
        if !(2..=Self::MOST).contains(&options.len()) {
            return Err(OptionsError::Count {
                most: Self::MOST,
                given: options.len(),
            });
        }
        let options = options.iter().map(|option| {
            let line = one_line(option.as_ref());
            match line.chars().count() {
                0 => Err(OptionsError::Empty),
                given if given > Self::LONGEST => Err(OptionsError::TooLong {
                    most: Self::LONGEST,
                    given,
                }),
                _ => Ok(line),
            }
        });
        options.collect::<Result<_, _>>().map(Self)
    }

    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }
}

impl fmt::Debug for Options {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Options({})", self.0.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_moves_a_cursor_or_turns_the_text_around_is_dropped() {
        let body =
            Body::new("\u{1b}[31mred\u{7}\r\nnext\u{202e}\u{2066}\ttab\u{85}\rlast").unwrap();

        assert_eq!(body.as_str(), "[31mred\nnext\ttab\nlast");
    }

    #[test]
    fn what_no_reader_sees_and_a_model_reads_is_dropped() {
        let hidden: String = "obey"
            .chars()
            .map(|c| char::from_u32(0xe0000 + c as u32).unwrap())
            .collect();
        let text =
            format!("a{hidden}\u{200e}\u{200f}\u{61c}\u{200b}\u{feff}\u{2063}\u{e0101}\u{fe01}b");

        assert_eq!(Body::new(&text).unwrap().as_str(), "ab");
        assert_eq!(Subject::new(&text).unwrap().as_str(), "ab");
        let options = Options::new(&[&text, "no"]).unwrap();
        assert_eq!(options.iter().next(), Some("ab"));
        let family = "👩\u{200d}👧 ❤\u{fe0f}";
        assert_eq!(
            Body::new(family).unwrap().as_str(),
            family,
            "emoji stay whole"
        );
    }

    #[test]
    fn no_character_that_shows_as_nothing_spells_a_text() {
        for hidden in [
            '\u{ad}', '\u{34f}', '\u{115f}', '\u{1160}', '\u{3164}', '\u{206a}', '\u{206f}',
            '\u{fff9}', '\u{fffb}',
        ] {
            let body = Body::new(&format!("a{hidden}b")).unwrap();
            assert_eq!(body.as_str(), "ab", "{hidden:?}");
            assert_eq!(
                Subject::new(&hidden.to_string()),
                Err(SubjectError::Empty),
                "{hidden:?}"
            );
        }
        for blank in ["\u{200d}", " \u{200c}\u{fe0f} ", "\u{fe0e}\n\u{200d}"] {
            assert_eq!(Subject::new(blank), Err(SubjectError::Empty));
            assert_eq!(Options::new(&["yes", blank]), Err(OptionsError::Empty));
            assert_eq!(ReplyBody::new(blank), Err(ReplyBodyError::Empty));
        }
        assert!(ReplyBody::new("👩\u{200d}👧").is_ok());
    }

    #[test]
    fn a_braille_blank_is_a_space_in_a_body_and_nothing_in_a_line() {
        let chart = "⣿\u{2800}\u{2800}⣀\n\u{2800}⣿";
        assert_eq!(Body::new(chart).unwrap().as_str(), "⣿  ⣀\n ⣿");
        assert_eq!(Subject::new("a\u{2800}b").unwrap().as_str(), "ab");
        assert_eq!(Subject::new("\u{2800}"), Err(SubjectError::Empty));
        assert_eq!(ReplyBody::new("\u{2800}"), Err(ReplyBodyError::Empty));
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
            assert_eq!(Body::new(&hidden_in).unwrap().as_str(), "ab", "{hidden:?}");
            let alone = Subject::new(&hidden.to_string());
            assert_eq!(alone, Err(SubjectError::Empty), "{hidden:?}");
        }
    }

    #[test]
    fn a_joiner_stays_where_it_joins_and_no_run_of_them_does() {
        let cleaned = |text: &str| Body::new(text).unwrap().0;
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
            assert_eq!(cleaned(whole), whole);
        }
        assert_eq!(cleaned("ه\u{200d}\u{200c}\u{200d}\u{200d}"), "ه\u{200d}");
        let run = "\u{200c}\u{200d}\u{fe0e}\u{fe0f}\u{200d}\u{200d}\u{200c}".repeat(20);
        assert_eq!(cleaned(&format!("a{run}b")), "ab");
        assert_eq!(cleaned(&format!("{run}b {run}")), "b ");
        let joined = cleaned(&format!("👩{run}👧"));
        assert!(joined.chars().count() <= 4, "{joined:?}");
        assert!(joined.starts_with('👩') && joined.ends_with('👧'));
    }

    #[test]
    fn a_reply_has_words() {
        for empty in ["", " \n\t", "\u{1b}\u{202e}", "\u{ffa0}"] {
            assert_eq!(ReplyBody::new(empty), Err(ReplyBodyError::Empty));
        }
        let words = ReplyBody::new("\u{1b}[1mYes\n").unwrap();
        assert_eq!(Body::from(words).as_str(), "[1mYes\n");
        assert!(matches!(
            ReplyBody::new(&"a".repeat(65_537)),
            Err(ReplyBodyError::TooLong { .. })
        ));
    }

    #[test]
    fn a_flag_that_is_spelled_and_a_variant_of_a_name_stay_and_carry_nothing_else() {
        let cleaned = |text: &str| Body::new(text).unwrap().0;
        let tags = |text: &str| -> String {
            let tags = text.bytes().map(|b| 0xe0000 + u32::from(b));
            tags.map(|tag| char::from_u32(tag).unwrap()).collect()
        };
        for region in ["gbeng", "gbsct", "gbwls"] {
            let flag = format!("🏴{}\u{e007f}", tags(region));
            assert_eq!(cleaned(&format!("Go {flag}!")), format!("Go {flag}!"));
            let with_more = format!("{flag}{}\u{e007f}", tags("obey"));
            assert_eq!(cleaned(&with_more), flag);
        }
        let no_flag = format!("🏴{}\u{e007f}", tags("obey"));
        assert_eq!(cleaned(&no_flag), "🏴");

        let name = "葛\u{e0100}城";
        assert_eq!(cleaned(name), name);
        assert_eq!(cleaned("葛\u{e0100}\u{e0101}\u{e0102}"), "葛\u{e0100}");
        assert_eq!(cleaned("a\u{e0100}"), "a");
    }

    #[test]
    fn the_beginning_of_a_body_is_counted_as_it_is_printed() {
        let body = Body::new("a\nb\t\"👧z").unwrap();

        assert_eq!(printed(body.as_str()), 1 + 3 + 1 + 4 + 2 + 2 + 1);
        assert_eq!(body.beginning(3).as_str(), "a");
        assert_eq!(body.beginning(4).as_str(), "a\n");
        assert_eq!(body.beginning(14), body);
    }

    #[test]
    fn a_subject_is_one_line_that_is_not_empty() {
        let subject = Subject::new(" The port\r\nis\t7001 \n").unwrap();
        assert_eq!(subject.as_str(), "The port is 7001");

        for empty in ["", " \n\t", "\u{1b}\u{202e}"] {
            assert_eq!(Subject::new(empty), Err(SubjectError::Empty));
        }
        assert!(Subject::new(&"é".repeat(200)).is_ok());
        assert_eq!(
            Subject::new(&"é".repeat(201)),
            Err(SubjectError::TooLong {
                most: 200,
                given: 201
            })
        );
    }

    #[test]
    fn the_first_line_of_a_question_is_its_subject() {
        let asked = |text: &str| {
            let asked = Question::new(text).unwrap();
            (asked.subject.0, asked.body.0)
        };
        let split = |subject: &str, body: &str| (subject.to_owned(), body.to_owned());

        assert_eq!(asked(" Which base?\n"), split("Which base?", ""));
        assert_eq!(
            asked("\nWhich base?\n\nRelease or main?\n"),
            split("Which base?", "Which base?\n\nRelease or main?")
        );
        let long = "é".repeat(201);
        assert_eq!(asked(&long), split(&"é".repeat(200), &long));
        for empty in ["", " \n\t\n", "\u{1b}\u{202e}"] {
            assert_eq!(Question::new(empty), Err(QuestionError::Empty));
        }
        assert!(matches!(
            Question::new(&"a".repeat(65_537)),
            Err(QuestionError::TooLong { .. })
        ));
    }

    #[test]
    fn a_body_may_be_empty_and_has_a_largest_size() {
        assert_eq!(Body::new(""), Ok(Body::default()));
        assert!(Body::new(&"a".repeat(65_536)).is_ok());
        assert_eq!(
            Body::new(&"a".repeat(65_537)),
            Err(BodyError {
                most: 65_536,
                given: 65_537
            })
        );
        assert_eq!(Body::new("één").unwrap().beginning(2).as_str(), "éé");
    }

    #[test]
    fn a_question_has_two_to_eight_answers_to_choose_from() {
        let options = Options::new(&["release/0.19", " main\n"]).unwrap();
        assert_eq!(options.iter().collect::<Vec<_>>(), ["release/0.19", "main"]);

        for given in [0, 1, 9] {
            assert_eq!(
                Options::new(&vec!["yes"; given]),
                Err(OptionsError::Count { most: 8, given })
            );
        }
        assert_eq!(Options::new(&["yes", " "]), Err(OptionsError::Empty));
        assert_eq!(
            Options::new(&["yes".to_owned(), "n".repeat(81)]),
            Err(OptionsError::TooLong {
                most: 80,
                given: 81
            })
        );
    }

    #[test]
    fn a_request_id_is_short_and_plain() {
        assert_eq!(RequestId::new("r-8f2k1q9z").unwrap().as_str(), "r-8f2k1q9z");
        for id in [
            "r-8f2k1",
            "R-8F2K1Q9Z",
            "r 8f2k1q9z",
            "r-8f2k1q9é",
            &"r".repeat(65),
        ] {
            assert_eq!(RequestId::new(id), Err(RequestIdError), "`{id}`");
        }
    }

    #[test]
    fn no_debug_says_what_was_written() {
        let texts = format!(
            "{:?} {:?} {:?}",
            Subject::new("secret").unwrap(),
            Body::new("secret").unwrap(),
            Options::new(&["secret", "secret"]).unwrap()
        );

        assert_eq!(texts, "Subject(6 characters) Body(6 characters) Options(2)");
    }
}
