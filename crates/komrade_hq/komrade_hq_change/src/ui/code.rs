//! The diff of one file as the lines that are drawn, each with the colours of its syntax.
//!
//! The state lays a diff out, and this colours it: colouring is drawing, and decides nothing.
//! The highlighter is the one of `gpui-component`, which reads code with tree-sitter, and its colours are the
//! tokens of the [`Theme`]. A diff has pieces of a file and never the whole of it, so each side is read as the
//! lines the diff has of it, one piece after the other: tree-sitter reads on past what it cannot place.
//! A file in a language that the app is built without is drawn in one colour.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui::{FontStyle, FontWeight, HighlightStyle, SharedString};
use gpui_component::Rope;
use gpui_component::highlighter::{Language, SyntaxHighlighter};
use gpui_component::input::HighlightStyleResolver;
use komrade_hq_theme::Theme;
use komrade_review_diff::LineKind;

use crate::view::{CodeCell, CodeRow, DiffKey, DiffView, Syntax};
use crate::words;

/// The parts of one line that have a colour of their own, by their bytes in the line.
type Colours = Vec<(Range<usize>, HighlightStyle)>;

/// One diff, ready to draw.
pub(super) struct Painted {
    /// The key of the diff this was made of: a diff under another key is painted anew.
    of: DiffKey,
    lines: Rc<[PaintedLine]>,
}

/// One line of a painted diff. Every line is as high as every other.
pub(super) enum PaintedLine {
    /// The header of a hunk: over one column, and over each of two.
    Hunk {
        both: SharedString,
        old: SharedString,
        new: SharedString,
    },
    Code {
        old: Option<PaintedCell>,
        new: Option<PaintedCell>,
    },
}

/// One line of code on one side of a row.
pub(super) struct PaintedCell {
    pub(super) number: u32,
    pub(super) kind: LineKind,
    /// Whether the line is new since my last look.
    pub(super) unseen: bool,
    pub(super) text: SharedString,
    pub(super) colours: Colours,
}

impl Painted {
    pub(super) fn of(diff: &DiffView, theme: &Theme) -> Self {
        let cells = |side: fn(&CodeRow) -> Option<&CodeCell>| {
            diff.hunks
                .iter()
                .flat_map(|hunk| &hunk.rows)
                .filter_map(side)
                .map(|cell| &*cell.text)
                .collect::<Vec<&str>>()
        };
        let language = language(diff.head.path.as_str());
        // A side that is not read has no colours to hand out, and each of its lines is drawn in one.
        let colours = |side: fn(&CodeRow) -> Option<&CodeCell>| match diff.head.syntax {
            Syntax::Coloured => coloured(&cells(side), language, theme),
            Syntax::Plain => Vec::new(),
        };
        let mut old = colours(|row| row.old.as_ref()).into_iter();
        let mut new = colours(|row| row.new.as_ref()).into_iter();
        let paint = |cell: &CodeCell, colours: Option<Colours>| PaintedCell {
            number: cell.number,
            kind: cell.kind,
            unseen: cell.unseen,
            text: SharedString::from(&cell.text),
            colours: colours.unwrap_or_default(),
        };
        let mut lines = Vec::new();
        for hunk in &diff.hunks {
            lines.push(PaintedLine::Hunk {
                both: words::hunk(hunk).into(),
                old: words::hunk_old(hunk).into(),
                new: words::hunk_new(hunk).into(),
            });
            for row in &hunk.rows {
                lines.push(PaintedLine::Code {
                    old: row.old.as_ref().map(|cell| paint(cell, old.next())),
                    new: row.new.as_ref().map(|cell| paint(cell, new.next())),
                });
            }
        }
        Self {
            of: diff.key,
            lines: lines.into(),
        }
    }

    /// A file with no lines to paint.
    pub(super) fn none() -> Self {
        Self {
            of: DiffKey::default(),
            lines: Rc::from([]),
        }
    }

    /// Whether this is `diff`, painted.
    pub(super) fn is_of(&self, diff: &DiffView) -> bool {
        self.of == diff.key
    }

    pub(super) fn lines(&self) -> Rc<[PaintedLine]> {
        Rc::clone(&self.lines)
    }
}

/// The language that the file at `path` is written in, as the highlighter names it: by what follows the last dot
/// of its name, or by its whole name when that has no dot. `text` is no language.
fn language(path: &str) -> &'static str {
    let name = path.rsplit('/').next().unwrap_or(path);
    let written_in = match name {
        "Cargo.lock" => "toml",
        _ => name
            .rsplit_once('.')
            .map_or(name, |(_, extension)| extension),
    };
    Language::from_str(&written_in.to_lowercase()).name()
}

/// The colours of each of `lines`, read as code of `language`, one line after the other.
fn coloured(lines: &[&str], language: &str, theme: &Theme) -> Vec<Colours> {
    let text = lines.join("\n");
    let styles = HIGHLIGHTERS.with_borrow_mut(|highlighters| {
        // Making a highlighter reads the queries of its grammar, which takes longer than reading a file of code, so
        // each language has one, and every file comes to it after nothing: a highlighter that read another text
        // takes the next one for an edit of it.
        let highlighter = highlighters
            .entry(language.to_owned())
            .or_insert_with(|| SyntaxHighlighter::new(language));
        highlighter.update(None, &Rope::new(), None);
        highlighter.update(None, &Rope::from_str(&text), None);
        highlighter.styles(&(0..text.len()), &Tokens(theme))
    });
    let mut coloured = Vec::with_capacity(lines.len());
    let mut start = 0;
    let mut first = 0;
    for line in lines {
        let end = start + line.len();
        // The styles come in the order of the text and do not overlap, so the ones before this line are done.
        while styles
            .get(first)
            .is_some_and(|(range, _)| range.end <= start)
        {
            first += 1;
        }
        let in_line = styles[first..]
            .iter()
            .take_while(|(range, _)| range.start < end)
            .filter(|(_, style)| *style != HighlightStyle::default())
            .map(|(range, style)| {
                (
                    range.start.max(start) - start..range.end.min(end) - start,
                    *style,
                )
            })
            .filter(|(range, _)| !range.is_empty())
            .map(|(range, style)| {
                let variant = language == RUST && is_capitalised(&line[range.clone()]);
                (
                    range,
                    if variant {
                        as_a_type(style, theme)
                    } else {
                        style
                    },
                )
            })
            .collect();
        coloured.push(in_line);
        start = end + 1;
    }
    coloured
}

thread_local! {
    /// The highlighter of each language, on the thread that draws.
    static HIGHLIGHTERS: RefCell<HashMap<String, SyntaxHighlighter>> = RefCell::new(HashMap::new());
}

const RUST: &str = "rust";

fn is_capitalised(name: &str) -> bool {
    name.starts_with(char::is_uppercase)
}

/// The style of a name of Rust that starts with a capital. Such a name is a type or a variant of one, also where it
/// is called as a function, as `Message::Snapshot(snapshot)` calls one: the grammar names it a function there,
/// and it is drawn as the type it is.
fn as_a_type(style: HighlightStyle, theme: &Theme) -> HighlightStyle {
    if style.color == Some(theme.syntax_function) {
        HighlightStyle {
            color: Some(theme.syntax_type),
            ..style
        }
    } else {
        style
    }
}

/// The colours of code: what a grammar calls a part of it, as a token of the theme.
/// What the mockup gives no colour, such as the name of a field or of a method that is called, keeps the colour
/// of code.
struct Tokens<'a>(&'a Theme);

impl HighlightStyleResolver for Tokens<'_> {
    fn style(&self, name: &str) -> Option<HighlightStyle> {
        let theme = self.0;
        let colour = |colour| HighlightStyle {
            color: Some(colour),
            ..HighlightStyle::default()
        };
        // A grammar names a part from the general to the particular: `function.method`, `comment.doc`.
        let kind = name.split('.').next().unwrap_or(name);
        match (kind, name) {
            (_, "function.method") => None,
            (_, "emphasis.strong") => Some(HighlightStyle {
                font_weight: Some(FontWeight::BOLD),
                ..HighlightStyle::default()
            }),
            ("emphasis", _) => Some(HighlightStyle {
                font_style: Some(FontStyle::Italic),
                ..HighlightStyle::default()
            }),
            ("comment", _) => Some(HighlightStyle {
                font_style: Some(FontStyle::Italic),
                ..colour(theme.syntax_comment)
            }),
            ("keyword", _) => Some(colour(theme.syntax_keyword)),
            ("type" | "constructor" | "enum" | "variant" | "link_text" | "link_uri", _) => {
                Some(colour(theme.syntax_type))
            }
            ("string" | "text", _) => Some(colour(theme.syntax_string)),
            ("function" | "title", _) => Some(colour(theme.syntax_function)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::Hsla;
    use komrade_hq_shell::FilePath;
    use komrade_review_diff::{FileStatus, Layout, LineRange};

    use crate::since::FileStands;
    use crate::view::{Extent, FileHead, Fold, Gutter, HunkView};

    use super::*;

    /// The look of the mockup, on a machine with none of its fonts: a colour does not depend on one.
    fn theme() -> Theme {
        Theme::of_the_mockup(&[])
    }

    /// The colour of `part` of `line`, when exactly that part has one.
    fn colour_of(part: &str, line: &str, colours: &Colours) -> Option<Hsla> {
        let start = line.find(part).expect("the part is in the line");
        let part = start..start + part.len();
        colours
            .iter()
            .find(|(range, _)| *range == part)
            .and_then(|(_, style)| style.color)
    }

    fn cell(number: u32, kind: LineKind, text: &str) -> CodeCell {
        CodeCell {
            number,
            kind,
            unseen: false,
            text: text.into(),
        }
    }

    #[test]
    fn a_file_is_read_in_the_language_of_its_name() {
        assert_eq!(language("src/lib.rs"), RUST);
        assert_eq!(language("Cargo.toml"), "toml");
        assert_eq!(language("Cargo.lock"), "toml");
        assert_eq!(language("docs/README.MD"), "markdown");
        assert_eq!(language(".github/workflows/ci.yml"), "yaml");
        assert_eq!(language("scripts/restore.sh"), "bash");
        assert_eq!(language("package.json"), "json");
        assert_eq!(language("src/main/java/BackupClient.java"), "java");
    }

    #[test]
    fn a_file_in_a_language_the_app_has_no_grammar_for_is_text_and_has_no_colour() {
        let theme = theme();
        let line = "fn main() {}";

        assert_eq!(language("notes.txt"), "text");
        assert_eq!(language("LICENSE"), "text");
        assert_eq!(coloured(&[line], "text", &theme), [Colours::new()]);
    }

    #[test]
    fn a_line_of_rust_has_the_colours_of_its_keyword_its_type_and_its_string() {
        let theme = theme();
        let line = "let name: String = \"world\".to_owned();";

        let coloured = coloured(&[line], RUST, &theme);

        let [colours] = &coloured[..] else {
            panic!("one line, and not {coloured:?}");
        };
        assert_eq!(colour_of("let", line, colours), Some(theme.syntax_keyword));
        assert_eq!(colour_of("String", line, colours), Some(theme.syntax_type));
        assert_eq!(
            colour_of("\"world\"", line, colours),
            Some(theme.syntax_string)
        );
        assert_eq!(
            colour_of("to_owned", line, colours),
            None,
            "a method that is called keeps the colour of code"
        );
    }

    #[test]
    fn the_name_of_a_function_has_its_colour_where_it_is_defined() {
        let theme = theme();
        let line = "fn heartbeat(&self) -> Interval { interval(self.every) }";

        let coloured = coloured(&[line], RUST, &theme);

        assert_eq!(
            colour_of("heartbeat", line, &coloured[0]),
            Some(theme.syntax_function)
        );
    }

    #[test]
    fn a_variant_of_rust_that_is_called_as_a_function_has_the_colour_of_a_type() {
        let theme = theme();
        let line = "self.send(Message::Snapshot(snapshot));";

        let coloured = coloured(&[line], RUST, &theme);

        assert_eq!(
            colour_of("Message", line, &coloured[0]),
            Some(theme.syntax_type)
        );
        assert_eq!(
            colour_of("Snapshot", line, &coloured[0]),
            Some(theme.syntax_type)
        );
    }

    #[test]
    fn a_language_read_again_after_another_text_colours_as_it_did_the_first_time() {
        let theme = theme();
        let first = ["fn main() {", "    let name = \"world\";", "}"];
        let other = ["/* a comment that is never closed", "struct Gone;"];

        let before = coloured(&first, RUST, &theme);
        coloured(&other, RUST, &theme);
        let after = coloured(&first, RUST, &theme);

        assert_eq!(after, before);
        assert_eq!(
            colour_of("let", first[1], &after[1]),
            Some(theme.syntax_keyword)
        );
    }

    #[test]
    fn a_line_of_java_has_the_colours_of_its_keyword_its_type_and_its_string() {
        let theme = theme();
        let line = "final String name = \"world\";";

        let coloured = coloured(&[line], "java", &theme);

        assert_eq!(
            colour_of("final", line, &coloured[0]),
            Some(theme.syntax_keyword)
        );
        assert_eq!(
            colour_of("String", line, &coloured[0]),
            Some(theme.syntax_type)
        );
        assert_eq!(
            colour_of("\"world\"", line, &coloured[0]),
            Some(theme.syntax_string)
        );
    }

    #[test]
    fn a_comment_over_two_lines_colours_the_whole_of_each_and_nothing_of_the_line_after() {
        let theme = theme();
        let lines = ["/* a comment", "that goes on */", "fn main() {}"];

        let coloured = coloured(&lines, RUST, &theme);

        let [first, second, third] = &coloured[..] else {
            panic!("three lines, and not {coloured:?}");
        };
        assert_eq!(
            colour_of(lines[0], lines[0], first),
            Some(theme.syntax_comment)
        );
        assert_eq!(
            colour_of(lines[1], lines[1], second),
            Some(theme.syntax_comment)
        );
        assert_eq!(colour_of("fn", lines[2], third), Some(theme.syntax_keyword));
        assert!(
            third
                .iter()
                .all(|(_, style)| style.color != Some(theme.syntax_comment))
        );
    }

    #[test]
    fn a_painted_diff_has_the_header_of_each_hunk_and_then_its_rows_with_their_colours() {
        let theme = theme();
        let unchanged = "fn greeting() -> String {";
        let removed = "    \"hello\".to_owned()";
        let added = "    \"good morning\".to_owned()";
        let diff = DiffView {
            key: DiffKey(1),
            head: FileHead {
                path: FilePath::new("src/greeting.rs"),
                path_in_repository: FilePath::new("src/greeting.rs"),
                status: FileStatus::Modified,
                added: 1,
                removed: 1,
                binary: false,
                generated: false,
                fold: Fold::Expanded,
                extent: Extent::Changes,
                syntax: Syntax::Coloured,
                gutter: Gutter {
                    old: Some(1),
                    new: Some(1),
                },
                stands: FileStands::default(),
                nth: None,
            },
            layout: Layout::Split,
            hunks: vec![HunkView {
                old: LineRange { start: 1, count: 2 },
                new: LineRange { start: 1, count: 2 },
                section: String::new(),
                rows: vec![
                    CodeRow {
                        old: Some(cell(1, LineKind::Context, unchanged)),
                        new: Some(cell(1, LineKind::Context, unchanged)),
                    },
                    CodeRow {
                        old: Some(cell(2, LineKind::Removed, removed)),
                        new: Some(cell(2, LineKind::Added, added)),
                    },
                ],
            }],
        };

        let painted = Painted::of(&diff, &theme);

        assert!(painted.is_of(&diff));
        let too_long = DiffView {
            key: DiffKey(2),
            head: FileHead {
                syntax: Syntax::Plain,
                ..diff.head.clone()
            },
            ..diff.clone()
        };
        assert!(!painted.is_of(&too_long));
        let plain = Painted::of(&too_long, &theme);
        let has_colours = |line: &PaintedLine| match line {
            PaintedLine::Hunk { .. } => false,
            PaintedLine::Code { old, new } => [old, new]
                .into_iter()
                .flatten()
                .any(|cell| !cell.colours.is_empty()),
        };
        assert_eq!(plain.lines().len(), painted.lines().len());
        assert!(!plain.lines().iter().any(has_colours));
        let lines = painted.lines();
        let [
            PaintedLine::Hunk { both, old, new },
            PaintedLine::Code {
                old: Some(old_unchanged),
                new: Some(new_unchanged),
            },
            PaintedLine::Code {
                old: Some(old_changed),
                new: Some(new_changed),
            },
        ] = &lines[..]
        else {
            panic!("a header and two rows with both sides");
        };
        assert_eq!(
            [both.as_ref(), old.as_ref(), new.as_ref()],
            ["@@ -1,2 +1,2 @@", "@@ -1,2 @@", "@@ +1,2 @@"]
        );
        for side in [old_unchanged, new_unchanged] {
            assert_eq!(side.text.as_ref(), unchanged);
            assert_eq!(
                colour_of("fn", unchanged, &side.colours),
                Some(theme.syntax_keyword)
            );
        }
        assert_eq!(
            colour_of("\"hello\"", removed, &old_changed.colours),
            Some(theme.syntax_string)
        );
        assert_eq!(
            colour_of("\"good morning\"", added, &new_changed.colours),
            Some(theme.syntax_string)
        );
    }
}
