//! What somebody wrote on a forge, in Markdown, as blocks that a view draws one under the other.
//!
//! Anybody may have written it, so it is only ever text: nothing in it is loaded or run, an image is a link to it, HTML
//! leaves what it stands around, and a link goes to a page of the web or nowhere. The blocks hold no blocks: one says how
//! far it is set in, so no text can nest deeper than whoever draws it can follow.

use std::fmt;

use komrade_review_api::ItemText;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, TextMergeStream};

/// How far a block is set in at most.
pub const DEEPEST: usize = 6;

/// A page of the web, which a browser may open: `https://…` or `http://…`.
///
/// Its address may be what somebody wrote, so its `Debug` does not say it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct WebPage(String);

impl WebPage {
    /// None when `address` names no page of the web: a file, a program, or nothing.
    pub fn new(address: &str) -> Option<Self> {
        let rest = ["https://", "http://"].iter().find_map(|scheme| {
            let start = address.get(..scheme.len())?;
            start
                .eq_ignore_ascii_case(scheme)
                .then(|| &address[scheme.len()..])
        })?;
        let is_one =
            !rest.is_empty() && !address.contains(|it: char| it.is_whitespace() || it.is_control());
        is_one.then(|| Self(address.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for WebPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WebPage({} bytes)", self.0.len())
    }
}

/// Where the numbers of a repository have their pages, so that `#107` in a text is a link.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Numbers {
    /// The page of a number without that number.
    before: Option<WebPage>,
}

impl Numbers {
    /// Next to the pull request `number`, whose page is `page`. A forge leads from there to an issue of that number too.
    pub fn next_to(number: u64, page: &str) -> Self {
        let before = page.strip_suffix(&number.to_string());
        let before = before.filter(|it| it.ends_with('/'));
        Self {
            before: before.and_then(WebPage::new),
        }
    }

    fn page_of(&self, number: &str) -> Option<WebPage> {
        let before = self.before.as_ref()?;
        WebPage::new(&format!("{}{number}", before.as_str()))
    }
}

/// A part of a text that is drawn under the one before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// How many steps it is set in, [`DEEPEST`] at most.
    pub indent: usize,
    pub from: From,
    pub what: What,
}

/// Whose words they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    TheWriter,
    /// The writer quotes them.
    Quoted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    Text(Vec<Span>),
    Heading(Vec<Span>),
    /// The first block of a line of a list.
    Item {
        marker: Marker,
        text: Vec<Span>,
    },
    /// Lines whose breaks and spaces mean something.
    Code(ItemText),
    /// The names of the columns of a table.
    Columns(Vec<Vec<Span>>),
    /// A row of a table.
    Row(Vec<Vec<Span>>),
    /// A line across.
    Rule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    Bullet,
    Number(u64),
    ToDo,
    Done,
}

/// Words that are drawn alike.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub text: ItemText,
    pub style: Style,
    /// Where a click on it goes.
    pub page: Option<WebPage>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    pub strong: bool,
    pub emphasis: bool,
    pub struck: bool,
    pub code: bool,
}

/// Reads `text`, in which a number is one of `numbers`.
pub fn read(text: &ItemText, numbers: &Numbers) -> Vec<Block> {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut reader = Reader::new(numbers);
    for event in TextMergeStream::new(Parser::new_ext(text.as_str(), options)) {
        reader.take(event);
    }
    reader.end_the_block(What::Text);
    reader.blocks
}

struct Reader<'n> {
    numbers: &'n Numbers,
    blocks: Vec<Block>,
    /// The words of the block that is being read.
    spans: Vec<Span>,
    /// How many of each are open.
    strong: usize,
    emphasis: usize,
    struck: usize,
    quotes: usize,
    /// Where each open link or image goes, and how many spans there were when it began.
    links: Vec<(Option<WebPage>, usize)>,
    /// The next number of each open list, or none for one with bullets.
    lists: Vec<Option<u64>>,
    /// The marker of a line of a list that has no block yet.
    marker: Option<Marker>,
    code: Option<String>,
    html: Option<String>,
    cells: Vec<Vec<Span>>,
}

impl<'n> Reader<'n> {
    fn new(numbers: &'n Numbers) -> Self {
        Self {
            numbers,
            blocks: Vec::new(),
            spans: Vec::new(),
            strong: 0,
            emphasis: 0,
            struck: 0,
            quotes: 0,
            links: Vec::new(),
            lists: Vec::new(),
            marker: None,
            code: None,
            html: None,
            cells: Vec::new(),
        }
    }

    fn take(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => match &mut self.code {
                Some(code) => code.push_str(&text),
                None => self.words(&text),
            },
            Event::Code(text) => {
                let style = Style {
                    code: true,
                    ..self.style()
                };
                self.push(&text, style, self.link());
            }
            Event::Html(html) => match &mut self.html {
                Some(block) => block.push_str(&html),
                None => self.words(&without_tags(&html)),
            },
            Event::InlineHtml(html) => {
                let is_a_break = html
                    .get(..3)
                    .is_some_and(|it| it.eq_ignore_ascii_case("<br"));
                if is_a_break {
                    self.break_the_line();
                }
            }
            // A forge breaks a line where its writer did.
            Event::SoftBreak | Event::HardBreak => self.break_the_line(),
            Event::Rule => self.push_block(What::Rule),
            Event::TaskListMarker(is_done) => {
                self.marker = Some(if is_done { Marker::Done } else { Marker::ToDo });
            }
            // None of the options that bring these is on.
            Event::InlineMath(text) | Event::DisplayMath(text) => self.words(&text),
            Event::FootnoteReference(_) => {}
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::BlockQuote(_) => {
                self.end_the_block(What::Text);
                self.quotes += 1;
            }
            Tag::CodeBlock(_) => {
                self.end_the_block(What::Text);
                self.code = Some(String::new());
            }
            Tag::HtmlBlock => {
                self.end_the_block(What::Text);
                self.html = Some(String::new());
            }
            Tag::List(first) => {
                self.end_the_block(What::Text);
                self.lists.push(first);
            }
            Tag::Item => {
                self.end_the_block(What::Text);
                self.marker = Some(match self.lists.last_mut() {
                    Some(Some(next)) => {
                        let number = *next;
                        *next = next.saturating_add(1);
                        Marker::Number(number)
                    }
                    Some(None) | None => Marker::Bullet,
                });
            }
            Tag::Emphasis => self.emphasis += 1,
            Tag::Strong => self.strong += 1,
            Tag::Strikethrough => self.struck += 1,
            Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => {
                self.links.push((WebPage::new(&dest_url), self.spans.len()));
            }
            Tag::Paragraph | Tag::Heading { .. } | Tag::Table(_) => {
                self.end_the_block(What::Text);
            }
            Tag::TableHead
            | Tag::TableRow
            | Tag::TableCell
            | Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Superscript
            | Tag::Subscript
            | Tag::MetadataBlock(_) => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => self.end_the_block(What::Text),
            TagEnd::Heading(_) => self.end_the_block(What::Heading),
            TagEnd::BlockQuote(_) => {
                self.end_the_block(What::Text);
                self.quotes = self.quotes.saturating_sub(1);
            }
            TagEnd::CodeBlock => {
                let code = self.code.take().unwrap_or_default();
                self.push_block(What::Code(ItemText::new(code.trim_end_matches('\n'))));
            }
            TagEnd::HtmlBlock => {
                let html = self.html.take().unwrap_or_default();
                self.words(&without_tags(&html));
                self.end_the_block(What::Text);
            }
            TagEnd::List(_) => {
                self.end_the_block(What::Text);
                self.lists.pop();
            }
            TagEnd::Item => {
                self.end_the_block(What::Text);
                if let Some(marker) = self.marker.take() {
                    self.push_plain(What::Item {
                        marker,
                        text: Vec::new(),
                    });
                }
            }
            TagEnd::TableCell => {
                let cell = trimmed(std::mem::take(&mut self.spans));
                self.cells.push(cell);
            }
            TagEnd::TableHead => {
                let cells = std::mem::take(&mut self.cells);
                self.push_block(What::Columns(cells));
            }
            TagEnd::TableRow => {
                let cells = std::mem::take(&mut self.cells);
                self.push_block(What::Row(cells));
            }
            TagEnd::Emphasis => self.emphasis = self.emphasis.saturating_sub(1),
            TagEnd::Strong => self.strong = self.strong.saturating_sub(1),
            TagEnd::Strikethrough => self.struck = self.struck.saturating_sub(1),
            TagEnd::Link => {
                self.links.pop();
            }
            TagEnd::Image => {
                if self
                    .links
                    .last()
                    .is_some_and(|(_, spans)| *spans == self.spans.len())
                {
                    self.push("image", self.style(), self.link());
                }
                self.links.pop();
            }
            TagEnd::Table
            | TagEnd::FootnoteDefinition
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::MetadataBlock(_) => {}
        }
    }

    fn style(&self) -> Style {
        Style {
            strong: self.strong > 0,
            emphasis: self.emphasis > 0,
            struck: self.struck > 0,
            code: false,
        }
    }

    /// Where the words that come now go.
    fn link(&self) -> Option<WebPage> {
        self.links.last()?.0.clone()
    }

    /// Takes in words, in which an address and a number are links unless they stand in one.
    fn words(&mut self, text: &str) {
        let style = self.style();
        if !self.links.is_empty() {
            self.push(text, style, self.link());
            return;
        }
        let mut plain = 0;
        let mut at = 0;
        while let Some(found) = text[at..].find(['h', 'H', '#']) {
            let start = at + found;
            let is_apart =
                !text[..start].ends_with(|it: char| it.is_alphanumeric() || "/&_".contains(it));
            let link = is_apart.then(|| self.link_at(&text[start..])).flatten();
            let Some((len, page)) = link else {
                at = start + 1;
                continue;
            };
            self.push(&text[plain..start], style, None);
            self.push(&text[start..start + len], style, Some(page));
            at = start + len;
            plain = at;
        }
        self.push(&text[plain..], style, None);
    }

    /// The link that `text` begins with, and how long it is there.
    fn link_at(&self, text: &str) -> Option<(usize, WebPage)> {
        if let Some(number) = text.strip_prefix('#') {
            let digits = number.bytes().take_while(u8::is_ascii_digit).count();
            let ends = !number[digits..].starts_with(|it: char| it.is_alphanumeric() || it == '_');
            let is_one = (1..=10).contains(&digits) && ends;
            let page = is_one.then(|| self.numbers.page_of(&number[..digits]))?;
            return Some((1 + digits, page?));
        }
        if !text
            .get(..4)
            .is_some_and(|it| it.eq_ignore_ascii_case("http"))
        {
            return None;
        }
        let ends = |it: char| it.is_whitespace() || it.is_control() || "<>\"`".contains(it);
        let mut address = &text[..text.find(ends).unwrap_or(text.len())];
        // What ends a sentence is not of the address, and neither is a bracket that was opened before it.
        let (opens_one, opens_a_square_one) = (address.contains('('), address.contains('['));
        while let Some(last) = address.chars().next_back() {
            let is_of_the_sentence = ".,:;!?'*_~".contains(last)
                || (last == ')' && !opens_one)
                || (last == ']' && !opens_a_square_one);
            if !is_of_the_sentence {
                break;
            }
            address = &address[..address.len() - last.len_utf8()];
        }
        Some((address.len(), WebPage::new(address)?))
    }

    fn push(&mut self, text: &str, style: Style, page: Option<WebPage>) {
        if text.is_empty() {
            return;
        }
        self.spans.push(Span {
            text: ItemText::new(text),
            style,
            page,
        });
    }

    fn break_the_line(&mut self) {
        self.push("\n", Style::default(), None);
    }

    /// The words that were read are a block, `of` them. Without any there is none.
    fn end_the_block(&mut self, of: fn(Vec<Span>) -> What) {
        let text = trimmed(std::mem::take(&mut self.spans));
        if text.is_empty() {
            return;
        }
        match self.marker.take() {
            Some(marker) => self.push_plain(What::Item { marker, text }),
            None => self.push_plain(of(text)),
        }
    }

    /// Pushes a block that is no words. The marker of its line of a list stands over it.
    fn push_block(&mut self, what: What) {
        self.end_the_block(What::Text);
        if let Some(marker) = self.marker.take() {
            self.push_plain(What::Item {
                marker,
                text: Vec::new(),
            });
        }
        self.push_plain(what);
    }

    fn push_plain(&mut self, what: What) {
        let lists = match what {
            What::Item { .. } => self.lists.len().saturating_sub(1),
            _ => self.lists.len(),
        };
        let from = match self.quotes {
            0 => From::TheWriter,
            _ => From::Quoted,
        };
        self.blocks.push(Block {
            indent: (lists + self.quotes.saturating_sub(1)).min(DEEPEST),
            from,
            what,
        });
    }
}

/// `spans` without the empty room at both ends.
fn trimmed(mut spans: Vec<Span>) -> Vec<Span> {
    while let Some(last) = spans.last_mut() {
        let text = last.text.as_str().trim_end();
        if !text.is_empty() {
            last.text = ItemText::new(text);
            break;
        }
        spans.pop();
    }
    let empty = spans
        .iter()
        .take_while(|it| it.text.as_str().trim().is_empty())
        .count();
    spans.drain(..empty);
    if let Some(first) = spans.first_mut() {
        first.text = ItemText::new(first.text.as_str().trim_start());
    }
    spans
}

/// What stands between the tags of `html`, without its comments.
fn without_tags(html: &str) -> String {
    let mut text = String::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        text.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = if rest.starts_with("<!--") { "-->" } else { ">" };
        match rest.find(end) {
            Some(at) => rest = &rest[at + end.len()..],
            None => rest = "",
        }
    }
    text.push_str(rest);
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers() -> Numbers {
        Numbers::next_to(105, "https://example.com/acme/gadgets/pull/105")
    }

    /// The spans as Markdown would mark them, a link with where it goes.
    fn marked(spans: &[Span]) -> String {
        let mark = |span: &Span| {
            let Style {
                strong,
                emphasis,
                struck,
                code,
            } = span.style;
            let marks = [(strong, "**"), (emphasis, "_"), (struck, "~"), (code, "`")];
            let marks: String = marks.iter().filter(|it| it.0).map(|it| it.1).collect();
            let text = format!("{marks}{}{marks}", span.text.as_str());
            match &span.page {
                Some(page) => format!("[{text}]({})", page.as_str()),
                None => text,
            }
        };
        spans.iter().map(mark).collect()
    }

    /// Each block of `text` on one line, set in as far as it is.
    fn lines(text: &str) -> Vec<String> {
        let cells = |cells: &[Vec<Span>]| {
            cells
                .iter()
                .map(|it| marked(it))
                .collect::<Vec<_>>()
                .join(" | ")
        };
        let line = |block: Block| {
            let says = match &block.what {
                What::Text(text) => marked(text),
                What::Heading(text) => format!("# {}", marked(text)),
                What::Item { marker, text } => {
                    let marker = match marker {
                        Marker::Bullet => "•".to_owned(),
                        Marker::Number(number) => format!("{number}."),
                        Marker::ToDo => "[ ]".to_owned(),
                        Marker::Done => "[x]".to_owned(),
                    };
                    format!("{marker} {}", marked(text))
                }
                What::Code(code) => format!("code: {}", code.as_str()),
                What::Columns(names) => format!("columns: {}", cells(names)),
                What::Row(row) => format!("row: {}", cells(row)),
                What::Rule => "---".to_owned(),
            };
            let quoted = match block.from {
                From::TheWriter => "",
                From::Quoted => "> ",
            };
            format!("{}{quoted}{says}", "  ".repeat(block.indent))
        };
        read(&ItemText::new(text), &numbers())
            .into_iter()
            .map(line)
            .collect()
    }

    #[test]
    fn a_text_keeps_its_marks_and_the_breaks_of_its_writer() {
        assert_eq!(
            lines(
                "# Why\n\nIt **stops** at _once_, ~~late~~ `now`.\nAnd again.\n\n---\n\n> Really?\n"
            ),
            [
                "# Why",
                "It **stops** at _once_, ~late~ `now`.\nAnd again.",
                "---",
                "> Really?",
            ]
        );
        assert_eq!(lines(""), [] as [&str; 0]);
    }

    #[test]
    fn a_list_says_how_far_each_line_is_set_in_and_what_marks_it() {
        assert_eq!(
            lines(
                "- one\n  - two\n\n    more of two\n- [ ] open\n- [x] done\n\n3. three\n4. four\n\n-\n"
            ),
            [
                "• one",
                "  • two",
                "    more of two",
                "[ ] open",
                "[x] done",
                "3. three",
                "4. four",
                "• ",
            ]
        );
    }

    #[test]
    fn code_keeps_its_lines_and_marks_nothing() {
        assert_eq!(
            lines("```rust\nlet a = *b;\n\n    #107\n```\n- ```\n  x\n  ```\n"),
            ["code: let a = *b;\n\n    #107", "• ", "  code: x"]
        );
    }

    #[test]
    fn a_table_is_its_columns_and_its_rows() {
        assert_eq!(
            lines("| a | b |\n|---|---|\n| 1 | `2` |\n"),
            ["columns: a | b", "row: 1 | `2`"]
        );
    }

    #[test]
    fn an_address_and_a_number_are_links_to_the_web_alone() {
        let page = "https://example.com/acme/gadgets/pull";
        assert_eq!(
            lines("See #107, (https://example.com/a_b_c). Not a#1 or #1a."),
            [format!(
                "See [#107]({page}/107), ([https://example.com/a_b_c](https://example.com/a_b_c)). Not a#1 or #1a."
            )]
        );
        assert_eq!(
            lines(
                "[here](https://example.com/x) [file](file:///etc/passwd) [run](javascript:alert) `#107`"
            ),
            ["[here](https://example.com/x) file run `#107`"]
        );
        let nowhere = read(&ItemText::new("#107"), &Numbers::default());
        assert!(matches!(&nowhere[0].what, What::Text(text) if text[0].page.is_none()));
    }

    #[test]
    fn html_leaves_its_text_and_an_image_is_a_link_to_it() {
        assert_eq!(
            lines(
                "<!-- Say\nwhat it does -->\n\n<details>\n<summary>More</summary>\n\nOne<br>two <b>three</b>\n\n</details>\n"
            ),
            ["More", "One\ntwo three"]
        );
        assert_eq!(
            lines("![a picture](https://example.com/p.png) ![](https://example.com/q.png)"),
            ["[a picture](https://example.com/p.png) [image](https://example.com/q.png)"]
        );
    }

    #[test]
    fn no_text_nests_deeper_than_can_be_drawn() {
        let closed = format!("https://a{}", ")".repeat(60_000));
        assert_eq!(read(&ItemText::new(closed), &numbers()).len(), 1);
        for mark in [">", "- ", "*", "[", "<b>", "![", "1. ", "h-", "#1 "] {
            let text = mark.repeat(64 * 1024 / mark.len());
            let blocks = read(&ItemText::new(text), &numbers());
            assert!(blocks.iter().all(|it| it.indent <= DEEPEST), "{mark}");
        }
    }

    #[test]
    fn debug_repeats_nothing_that_somebody_wrote() {
        let text = "secret [secret](https://example.com/secret)\n\n```\nsecret\n```";
        let blocks = read(&ItemText::new(text), &numbers());
        assert!(!format!("{blocks:?}").contains("secret"));
    }
}
