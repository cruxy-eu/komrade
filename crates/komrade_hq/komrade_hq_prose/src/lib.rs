//! What somebody wrote in Markdown, as blocks that a view draws one under the other.
//!
//! Anybody may have written it, so it is only ever text: nothing in it is loaded or run, an image is a link to it, HTML
//! is never more than its words, and a link goes to a page of the web or nowhere. The blocks hold no blocks: one says how
//! far it is set in, so no text can nest deeper than whoever draws it can follow.
//!
//! A text of a forge is read as the forge shows it, by [`read`]. One that was written for komrade, by an agent or by me,
//! is read by [`read_every_word`], which leaves nothing out.
//!
//! It is read where the window is drawn, so what it costs has to grow with the length of the text and no faster, whatever
//! that text is. The `work` of a reader counts it, and the tests hold it down for the worst texts.
//!
//! # IO
//!
//! Without the feature `ui` this crate is sans-IO. The feature adds the module `ui`, which draws the blocks with gpui.

#[cfg(all(feature = "ui", target_os = "macos"))]
pub mod ui;

use std::collections::BTreeSet;
use std::fmt;
use std::iter::{Peekable, repeat_n};
use std::ops::Range;
use std::sync::Arc;

use komrade_text::several_lines;
use pulldown_cmark::{
    CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd, TextMergeWithOffset,
};

/// How far a block is set in at most.
pub const DEEPEST: usize = 6;

/// How many columns a table has at most. The words of those past it stand in the last one.
pub const MOST_COLUMNS: usize = 32;

/// What stands for a picture that has no words of its own.
const PICTURE: &str = "picture";

/// What stands before the words of one that has some.
const PICTURE_OF: &str = "picture: ";

/// A page of the web, which a browser may open: `https://…` or `http://…`.
///
/// Its address may be what somebody wrote, so its `Debug` does not say it. A clone shares the address, which can be long
/// and is that of every span of its link.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct WebPage(Arc<str>);

impl WebPage {
    /// None when `address` names no page of the web: a file, a program, or nothing. Nor does one with a character that
    /// nobody sees or that turns the writing round, since it would be shown as another one than it opens.
    pub fn new(address: &str) -> Option<Self> {
        let rest = after_the_scheme(address)?;
        let is_one = !rest.is_empty()
            && !address.contains(|it: char| it.is_whitespace() || it.is_control())
            && several_lines(address) == address;
        is_one.then(|| Self(address.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What follows `https://` or `http://` when `text` begins with that.
fn after_the_scheme(text: &str) -> Option<&str> {
    ["https://", "http://"].iter().find_map(|scheme| {
        let start = text.get(..scheme.len())?;
        let is_there = start.eq_ignore_ascii_case(scheme);
        is_there.then(|| &text[scheme.len()..])
    })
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

/// Words of a text. They may be nobody's business, so their `Debug` says only how long they are.
#[derive(Clone, PartialEq, Eq)]
pub struct Words(String);

impl Words {
    /// Cleaned here, because Markdown spells characters that are not in the text that was cleaned before: `&#x202e;`.
    fn new(text: impl AsRef<str>) -> Self {
        Self(several_lines(text.as_ref()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Words {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Words({} bytes)", self.0.len())
    }
}

/// A part of a text that is drawn under the one before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// What it is set in by, from the outside in, [`DEEPEST`] steps at most.
    pub steps: Vec<Step>,
    pub from: From,
    pub what: What,
}

/// What sets a block in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// It stands below the words of a line of a list, which begin behind this.
    Below(Marker),
    /// The quote that it is of stands in another one.
    Quote,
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
    Code(Words),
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
    pub text: Words,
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

/// How much is drawn as Markdown of texts that are shown together. Each that is read takes its part of it, and what is past
/// it is plain text, as it was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub blocks: usize,
    /// Of all tables together.
    pub cells: usize,
}

impl Default for Limits {
    /// More than anybody reads at once, and little enough to draw in every frame.
    fn default() -> Self {
        Self {
            blocks: 200,
            cells: 600,
        }
    }
}

/// What a text is read as.
#[derive(Debug, Clone, Copy)]
enum Reads {
    /// As on a forge: HTML leaves the text that it stands around, and the address of a link stands nowhere.
    AsAForge,
    /// HTML was meant as words, as the `<Order>` in `Vec<Order>` is, and so is a line that only looks like an address.
    EveryWord(Limits),
}

/// Reads `text` of a forge, in which a number is one of `numbers`.
pub fn read(text: &str, numbers: &Numbers) -> Vec<Block> {
    read_all(text, numbers, Reads::AsAForge).blocks
}

/// Reads `text` that was written for komrade, and leaves nothing out. It takes what it drew from what is `left`.
///
/// Plans have paths, globs and products in them, and Markdown takes their stars for marks. So marks count only around what
/// begins and ends as words do and touches no other word. What stands between double ones is strong then, without them, and
/// what stands between single ones is slanted and keeps them: `*so*`. Two underscores and a single `~` are never marks, for
/// they are of names and numbers: `__init__`.
pub fn read_every_word(text: &str, left: &mut Limits) -> Vec<Block> {
    let numbers = Numbers::default();
    let Reader {
        blocks, cells_read, ..
    } = read_all(text, &numbers, Reads::EveryWord(*left));
    left.blocks = left.blocks.saturating_sub(blocks.len());
    left.cells = left.cells.saturating_sub(cells_read);
    blocks
}

/// The words of `text` on one line, without its marks. Its code is left out, unless it says nothing else.
pub fn on_one_line(text: &str) -> String {
    let blocks = read_every_word(text, &mut Limits::default());
    let mut said: Vec<String> = blocks.iter().filter_map(words_of).collect();
    if said.iter().all(|it| it.trim().is_empty()) {
        said = blocks.iter().filter_map(code_of).collect();
    }
    let said = said.join(" ");
    let said = if said.trim().is_empty() { text } else { &said };
    said.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn words_of(block: &Block) -> Option<String> {
    let words = |spans: &[Span]| spans.iter().map(|it| it.text.as_str()).collect::<String>();
    match &block.what {
        What::Text(text) | What::Heading(text) => Some(words(text)),
        What::Item { marker, text } => Some(match marker {
            Marker::Number(number) => format!("{number}. {}", words(text)),
            Marker::Bullet | Marker::ToDo | Marker::Done => words(text),
        }),
        What::Columns(cells) | What::Row(cells) => {
            let cells: Vec<_> = cells.iter().map(|it| words(it)).collect();
            Some(cells.join(" "))
        }
        What::Code(_) | What::Rule => None,
    }
}

fn code_of(block: &Block) -> Option<String> {
    match &block.what {
        What::Code(code) => Some(code.as_str().to_owned()),
        What::Text(_)
        | What::Heading(_)
        | What::Item { .. }
        | What::Columns(_)
        | What::Row(_)
        | What::Rule => None,
    }
}

/// `blocks` with `before` in front of their first words.
pub fn led_by(before: &str, mut blocks: Vec<Block>) -> Vec<Block> {
    if let Some(Block {
        what: What::Text(text),
        ..
    }) = blocks.first_mut()
    {
        text.insert(0, plain(before));
        return blocks;
    }
    let leads = Block {
        steps: Vec::new(),
        from: From::TheWriter,
        what: What::Text(vec![plain(before.trim_end())]),
    };
    blocks.insert(0, leads);
    blocks
}

fn read_all<'n>(text: &str, numbers: &'n Numbers, reads: Reads) -> Reader<'n> {
    let hidden = match reads {
        Reads::AsAForge => Vec::new(),
        Reads::EveryWord(_) => addresses_in_use(text),
    };
    let mut hidden = hidden.into_iter().peekable();
    let mut reader = Reader::new(numbers, reads);
    // Markdown says nothing of a line that is the address of a link. It is in none of the events, so it is what stands
    // between them, next to the marks of a list or a quote.
    let mut read_to = 0;
    let mut links = Vec::new();
    // Where the words of a link end, and the rest of it begins.
    let mut words_to = 0;
    for (event, at) in events_of(text, reads) {
        let until = match &event {
            Event::End(_) => at.end,
            _ => at.start,
        };
        if read_to < until {
            reader.show_left_out(&without(&mut hidden, text, read_to..until));
            read_to = until;
        }
        if !holds_blocks(&event) {
            read_to = read_to.max(at.end);
        }
        if begins_a_block(&event) && reader.is_full() {
            reader.show_the_rest(&text[at.start..]);
            return reader;
        }
        if let Event::Start(Tag::TableRow) = &event {
            reader.row = text[at.clone()].to_owned();
        }
        match reads {
            Reads::AsAForge => {}
            Reads::EveryWord(_) => {
                let whole = &text[at.clone()];
                let after = words_to..at.end;
                words_to = match &event {
                    Event::Start(_) => at.start,
                    _ => at.end,
                };
                match &event {
                    Event::Start(
                        tag @ (Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }),
                    ) => {
                        let opens = match tag {
                            Tag::Image { .. } => 2,
                            _ => 1,
                        };
                        words_to = at.start + opens;
                        let goes_to = match WebPage::new(dest_url) {
                            Some(_) => GoesTo::APage,
                            None => GoesTo::NoPage,
                        };
                        links.push(goes_to);
                        match goes_to {
                            GoesTo::APage => {}
                            GoesTo::NoPage => {
                                reader.push_as_written(&whole[..opens]);
                                continue;
                            }
                        }
                    }
                    Event::End(TagEnd::Link | TagEnd::Image) => match links.pop() {
                        Some(GoesTo::NoPage) => {
                            reader.push_as_written(text.get(after).unwrap_or_default());
                            continue;
                        }
                        Some(GoesTo::APage) | None => {}
                    },
                    Event::Start(Tag::Item) => reader.written = number_of(whole),
                    // A command that goes on in the next line.
                    Event::HardBreak if whole.starts_with('\\') => reader.words("\\"),
                    _ => {}
                }
                match MarksAre::of(text, &event, &at) {
                    None | Some(MarksAre::Drawn) => {}
                    Some(MarksAre::Shown(mark)) => {
                        reader.words(mark);
                        continue;
                    }
                    Some(MarksAre::Both(mark)) => {
                        match event {
                            Event::End(_) => {
                                reader.words(mark);
                                reader.take(event);
                            }
                            _ => {
                                reader.take(event);
                                reader.words(mark);
                            }
                        }
                        continue;
                    }
                }
            }
        }
        reader.take(event);
    }
    reader.show_left_out(&without(&mut hidden, text, read_to..text.len()));
    reader.end_the_block(What::Text);
    match reads {
        Reads::AsAForge => {}
        // Some marks say nothing that is drawn.
        Reads::EveryWord(_) if reader.blocks.is_empty() => reader.show_plain(text),
        Reads::EveryWord(_) => {}
    }
    reader
}

/// Where a link or an image goes.
#[derive(Clone, Copy)]
enum GoesTo {
    APage,
    /// It is shown as it was written: a file, a pattern, or the name of a container.
    NoPage,
}

const OPTIONS: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TASKLISTS);

fn events_of(text: &str, reads: Reads) -> impl Iterator<Item = (Event<'_>, Range<usize>)> {
    let mut read_to = 0;
    let events = Parser::new_ext(text, OPTIONS).into_offset_iter();
    TextMergeWithOffset::new(events.map(move |(event, at)| match (reads, event) {
        (Reads::EveryWord(_), Event::Text(words)) => {
            let before = at.start.checked_sub(1).filter(|it| *it >= read_to);
            let shown = before.filter(|it| is_a_backslash_of_the_words(text, *it));
            read_to = at.end;
            match shown {
                Some(start) => (Event::Text(format!("\\{words}").into()), start..at.end),
                None => (Event::Text(words), at),
            }
        }
        (Reads::EveryWord(_) | Reads::AsAForge, event) => (event, at),
    }))
}

/// Whether the backslash at `at`, which Markdown takes for the sign that no mark follows, is part of a path or a pattern.
fn is_a_backslash_of_the_words(text: &str, at: usize) -> bool {
    let Some(after) = text[at..].strip_prefix('\\') else {
        return false;
    };
    let before = text[..at].chars().next_back();
    let begins_a_word = before.is_none_or(|it| it.is_whitespace() || "([{<|\"'".contains(it));
    !begins_a_word || !after.starts_with(|it| "*_~#[]<>|`".contains(it))
}

/// What becomes of the marks around words that are strong, slanted or struck.
enum MarksAre<'t> {
    Drawn,
    /// They are no marks, but a part of the words.
    Shown(&'t str),
    /// The words are drawn as they say, and they are shown too.
    Both(&'t str),
}

impl<'t> MarksAre<'t> {
    /// Of the one that `event` stands for, which begins or ends what is `at` there.
    fn of(text: &'t str, event: &Event<'_>, at: &Range<usize>) -> Option<Self> {
        let whole = text.get(at.clone())?;
        let len = match event {
            Event::Start(Tag::Emphasis) | Event::End(TagEnd::Emphasis) => 1,
            Event::Start(Tag::Strong) | Event::End(TagEnd::Strong) => 2,
            Event::Start(Tag::Strikethrough) | Event::End(TagEnd::Strikethrough) => {
                if whole.starts_with("~~") { 2 } else { 1 }
            }
            _ => return None,
        };
        let end = whole.len().checked_sub(len)?;
        let (begins, words, ends) = (whole.get(..len)?, whole.get(len..end)?, whole.get(end..)?);
        let mark = match event {
            Event::End(_) => ends,
            _ => begins,
        };
        let are_marks = stands_alone(text, at) && is_of_words(words);
        Some(match begins {
            "*" | "_" if are_marks => Self::Both(mark),
            "**" | "~~" if are_marks => Self::Drawn,
            _ => Self::Shown(mark),
        })
    }
}

/// Whether what is `at` there touches no other word and no part of a path.
fn stands_alone(text: &str, at: &Range<usize>) -> bool {
    let is_of_a_word = |it: char| it.is_alphanumeric() || "/_-".contains(it);
    let (before, after) = (&text[..at.start], &text[at.end..]);
    // A dot ends a sentence, unless the end of a name follows it.
    let ends_a_name = after
        .strip_prefix('.')
        .is_some_and(|it| it.starts_with(|it: char| it.is_alphanumeric() || it == '*'));
    let goes_on_before = before.ends_with(|it| is_of_a_word(it) || "=$.".contains(it));
    !goes_on_before && !after.starts_with(is_of_a_word) && !ends_a_name
}

/// Whether `text` begins and ends as words do, or as code in them.
fn is_of_words(text: &str) -> bool {
    text.starts_with(|it: char| it.is_alphanumeric() || "([{<`".contains(it))
        && text.ends_with(|it: char| it.is_alphanumeric() || ")]}>!?%.,:;`".contains(it))
}

/// The number that `item` of a list was written with.
fn number_of(item: &str) -> Option<u64> {
    let item = item.trim_start();
    let digits = item.bytes().take(10).take_while(u8::is_ascii_digit).count();
    item[..digits].parse().ok()
}

fn begins_a_block(event: &Event<'_>) -> bool {
    match event {
        Event::Rule => true,
        Event::Start(tag) => matches!(
            tag,
            Tag::Paragraph
                | Tag::Heading { .. }
                | Tag::BlockQuote(_)
                | Tag::CodeBlock(_)
                | Tag::HtmlBlock
                | Tag::List(_)
                | Tag::Item
                | Tag::Table(_)
                | Tag::TableRow
        ),
        _ => false,
    }
}

/// Whether `event` is an end of something that has blocks in it.
fn holds_blocks(event: &Event<'_>) -> bool {
    matches!(
        event,
        Event::Start(Tag::BlockQuote(_) | Tag::List(_) | Tag::Item)
            | Event::End(TagEnd::BlockQuote(_) | TagEnd::List(_) | TagEnd::Item)
    )
}

/// Where `text` says to which page a link in it goes, as in `[docs]: https://example.com`. In the order of the text.
fn addresses_in_use(text: &str) -> Vec<Range<usize>> {
    let parser = Parser::new_ext(text, OPTIONS);
    let all = parser.reference_definitions().iter();
    let pages = all.filter(|(_, it)| WebPage::new(&it.dest).is_some());
    let pages: Vec<_> = pages
        .map(|(name, it)| (as_a_name(name), it.span.clone()))
        .collect();
    if pages.is_empty() {
        return Vec::new();
    }
    let named: BTreeSet<_> = parser.filter_map(name_of_the_address).collect();
    let in_use = pages.into_iter().filter(|(name, _)| named.contains(name));
    let mut in_use: Vec<_> = in_use.map(|(_, at)| at).collect();
    in_use.sort_by_key(|it| it.start);
    in_use
}

/// The name of the address that a link goes to, when the link does not say it itself.
fn name_of_the_address(event: Event<'_>) -> Option<String> {
    let Event::Start(Tag::Link { link_type, id, .. } | Tag::Image { link_type, id, .. }) = event
    else {
        return None;
    };
    match link_type {
        LinkType::Reference | LinkType::Collapsed | LinkType::Shortcut => Some(as_a_name(&id)),
        LinkType::Inline
        | LinkType::ReferenceUnknown
        | LinkType::CollapsedUnknown
        | LinkType::ShortcutUnknown
        | LinkType::Autolink
        | LinkType::Email
        | LinkType::WikiLink { .. } => None,
    }
}

/// A name as Markdown compares it.
fn as_a_name(text: &str) -> String {
    let words: Vec<_> = text.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// What `text` has at `at`, without what is `hidden` there.
fn without(
    hidden: &mut Peekable<impl Iterator<Item = Range<usize>>>,
    text: &str,
    at: Range<usize>,
) -> String {
    let mut shown = String::new();
    let mut from = at.start;
    while let Some(hides) = hidden.next_if(|it| it.start < at.end) {
        shown.push_str(text.get(from..hides.start).unwrap_or_default());
        from = from.max(hides.end);
    }
    shown.push_str(text.get(from..at.end).unwrap_or_default());
    shown
}

/// `line` without the marks of the lists and quotes that it stands in, and without that of a task.
fn without_marks(line: &str) -> &str {
    let mut line = line.trim();
    loop {
        let digits = line.bytes().take_while(u8::is_ascii_digit).count();
        let after = match digits {
            0 => line.strip_prefix(['-', '*', '+']),
            _ => line[digits..].strip_prefix(['.', ')']),
        };
        let after = after.filter(|it| ends_a_mark(it));
        line = match (after, line.strip_prefix('>')) {
            (Some(item), _) => without_the_mark_of_a_task(item.trim_start()),
            (None, Some(quoted)) => quoted.trim_start(),
            (None, None) => return line,
        };
    }
}

fn without_the_mark_of_a_task(item: &str) -> &str {
    let marks = ["[ ]", "[x]", "[X]"];
    let after = marks.iter().find_map(|it| item.strip_prefix(it));
    after
        .filter(|it| ends_a_mark(it))
        .map_or(item, str::trim_start)
}

fn ends_a_mark(after: &str) -> bool {
    after.is_empty() || after.starts_with(char::is_whitespace)
}

/// How many cells a `row` of a table is written with.
fn cells_in(row: &str) -> usize {
    let row = row.trim();
    let row = row.strip_prefix('|').unwrap_or(row);
    let mut cells = 1;
    let mut is_escaped = false;
    let mut rest = row.chars().peekable();
    while let Some(it) = rest.next() {
        if it == '|' && !is_escaped && rest.peek().is_some() {
            cells += 1;
        }
        is_escaped = it == '\\' && !is_escaped;
    }
    cells
}

/// A link or an image whose words are being read.
struct OpenLink {
    page: Option<WebPage>,
    /// What is said of its page, when that is shown.
    title: String,
    /// How many spans there were when its words began.
    spans: usize,
}

/// A list whose lines are being read.
struct OpenList {
    /// Its numbers, or none for one with bullets.
    counts: Option<Counts>,
    /// What the line begins with that is being read.
    marker: Marker,
}

/// The numbers of a list.
struct Counts {
    next: u64,
    /// What the line before was written with.
    written: Option<u64>,
}

impl Counts {
    /// The number of a line that was `written` with one. Who writes the same one for each leaves the counting to Markdown.
    fn number(&mut self, written: Option<u64>) -> u64 {
        let own = written.filter(|_| written != self.written);
        let number = own.unwrap_or(self.next);
        self.written = written;
        self.next = number.saturating_add(1);
        number
    }
}

struct Reader<'n> {
    numbers: &'n Numbers,
    reads: Reads,
    blocks: Vec<Block>,
    /// The words of the block that is being read.
    spans: Vec<Span>,
    /// How many of each are open.
    strong: usize,
    emphasis: usize,
    struck: usize,
    quotes: usize,
    links: Vec<OpenLink>,
    lists: Vec<OpenList>,
    /// The number that the line of a list was written with that begins now.
    written: Option<u64>,
    /// The marker of a line of a list that has no block yet.
    marker: Option<Marker>,
    code: Option<String>,
    /// What stands behind the marks that open the code.
    opens_with: String,
    html: Option<String>,
    cells: Vec<Vec<Span>>,
    /// How many cells all tables had until now.
    cells_read: usize,
    /// How many of them the row has that is being read, and the names of the columns have.
    of_the_row: usize,
    columns: usize,
    /// The row that is being read, as it was written.
    row: String,
    /// How many events it took and how many bytes it looked at or copied.
    work: usize,
}

impl<'n> Reader<'n> {
    fn new(numbers: &'n Numbers, reads: Reads) -> Self {
        Self {
            numbers,
            reads,
            blocks: Vec::new(),
            spans: Vec::new(),
            strong: 0,
            emphasis: 0,
            struck: 0,
            quotes: 0,
            links: Vec::new(),
            lists: Vec::new(),
            written: None,
            marker: None,
            code: None,
            opens_with: String::new(),
            html: None,
            cells: Vec::new(),
            cells_read: 0,
            of_the_row: 0,
            columns: 0,
            row: String::new(),
            work: 0,
        }
    }

    /// Whether what comes now is past what is drawn as Markdown.
    fn is_full(&self) -> bool {
        match self.reads {
            Reads::AsAForge => false,
            Reads::EveryWord(Limits { blocks, cells }) => {
                self.blocks.len() >= blocks || self.cells_read >= cells
            }
        }
    }

    /// Shows `text` as it was written, under what was read.
    fn show_plain(&mut self, text: &str) {
        self.work += text.len();
        self.blocks.extend(as_written(text));
    }

    /// Shows the lines of `text` that Markdown draws nothing of, where they stand. What else there is are marks.
    fn show_left_out(&mut self, text: &str) {
        match self.reads {
            Reads::AsAForge => return,
            Reads::EveryWord(_) => self.work += text.len(),
        }
        let lines = text.lines().map(without_marks);
        let lines = lines.skip_while(|it| !it.starts_with('['));
        let lines: Vec<_> = lines.filter(|it| !it.is_empty()).collect();
        if lines.is_empty() {
            return;
        }
        self.end_the_block(What::Text);
        self.spans.push(plain(&lines.join("\n")));
        self.end_the_block(What::Text);
    }

    /// Shows `text`, which is past the limits, as it was written.
    fn show_the_rest(&mut self, text: &str) {
        self.end_the_block(What::Text);
        self.show_plain(text);
    }

    fn take(&mut self, event: Event<'_>) {
        self.work += 1;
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
                None => self.html(&html),
            },
            Event::InlineHtml(tag) => match self.reads {
                Reads::AsAForge => self.tag(&tag),
                Reads::EveryWord(_) => self.words(&tag),
            },
            // A forge breaks a line where its writer did.
            Event::SoftBreak | Event::HardBreak => self.break_the_line(),
            Event::Rule => self.push_block(What::Rule),
            Event::TaskListMarker(is_done) => match (self.reads, self.marker) {
                // Somebody may speak of the step by its number.
                (Reads::EveryWord(_), Some(Marker::Number(_))) => {
                    self.push(if is_done { "☑ " } else { "☐ " }, Style::default(), None);
                }
                (Reads::EveryWord(_) | Reads::AsAForge, _) => {
                    self.begin_the_line(if is_done { Marker::Done } else { Marker::ToDo });
                }
            },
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
            Tag::CodeBlock(kind) => {
                self.end_the_block(What::Text);
                self.code = Some(String::new());
                self.opens_with = match kind {
                    CodeBlockKind::Fenced(says) => says.into_string(),
                    CodeBlockKind::Indented => String::new(),
                };
            }
            Tag::HtmlBlock => {
                self.end_the_block(What::Text);
                self.html = Some(String::new());
            }
            Tag::List(first) => {
                self.end_the_block(What::Text);
                let counts = |next| Counts {
                    next,
                    written: None,
                };
                self.lists.push(OpenList {
                    counts: first.map(counts),
                    marker: Marker::Bullet,
                });
            }
            Tag::Item => {
                self.end_the_block(What::Text);
                let written = self.written.take();
                let counts = self.lists.last_mut().and_then(|it| it.counts.as_mut());
                let number = counts.map(|it| Marker::Number(it.number(written)));
                self.begin_the_line(number.unwrap_or(Marker::Bullet));
            }
            Tag::Emphasis => self.emphasis += 1,
            Tag::Strong => self.strong += 1,
            Tag::Strikethrough => self.struck += 1,
            Tag::Link {
                dest_url, title, ..
            } => self.open_the_link(&dest_url, &title),
            Tag::Image {
                dest_url, title, ..
            } => {
                self.open_the_link(&dest_url, &title);
                // Before its words, and not once they are read: those of many pictures in each other would be moved again
                // and again.
                self.push(PICTURE_OF, self.style(), self.link());
                if let Some(link) = self.links.last_mut() {
                    link.spans = self.spans.len();
                }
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
                let opens_with = std::mem::take(&mut self.opens_with);
                // A text that was made one line has all of its code behind the marks.
                let has_words = opens_with.split_whitespace().nth(1).is_some();
                let code = match (code.trim().is_empty(), self.reads) {
                    (true, _) => opens_with,
                    // One word names the language.
                    (false, Reads::EveryWord(_)) if has_words => format!("{opens_with}\n{code}"),
                    (false, Reads::EveryWord(_) | Reads::AsAForge) => code,
                };
                self.push_block(What::Code(Words::new(code.trim_end_matches('\n'))));
            }
            TagEnd::HtmlBlock => {
                let html = self.html.take().unwrap_or_default();
                self.html(&html);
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
                self.cells_read += 1;
                self.of_the_row += 1;
                let cell = trimmed(std::mem::take(&mut self.spans));
                let columns = self.cells.len();
                match self.cells.last_mut() {
                    Some(last) if columns >= MOST_COLUMNS => {
                        if !cell.is_empty() {
                            last.push(plain(" "));
                            last.extend(cell);
                        }
                    }
                    _ => self.cells.push(cell),
                }
            }
            TagEnd::TableHead => {
                let cells = std::mem::take(&mut self.cells);
                self.columns = std::mem::take(&mut self.of_the_row);
                self.push_block(What::Columns(cells));
            }
            TagEnd::TableRow => {
                let cells = std::mem::take(&mut self.cells);
                let row = std::mem::take(&mut self.row);
                self.of_the_row = 0;
                self.work += row.len();
                // Markdown drops the cells that have no column.
                let has_more = cells_in(&row) > self.columns;
                self.push_block(match self.reads {
                    Reads::EveryWord(_) if has_more => What::Text(vec![plain(row.trim())]),
                    Reads::EveryWord(_) | Reads::AsAForge => What::Row(cells),
                });
            }
            TagEnd::Emphasis => self.emphasis = self.emphasis.saturating_sub(1),
            TagEnd::Strong => self.strong = self.strong.saturating_sub(1),
            TagEnd::Strikethrough => self.struck = self.struck.saturating_sub(1),
            TagEnd::Link => self.close_the_link(),
            TagEnd::Image => {
                let begins = self.links.last().map(|it| it.spans);
                if begins == Some(self.spans.len()) {
                    self.spans.pop();
                    self.push(PICTURE, self.style(), self.link());
                }
                self.close_the_link();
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
        self.links.last()?.page.clone()
    }

    fn open_the_link(&mut self, address: &str, title: &str) {
        self.work += address.len() + title.len();
        let title = match self.reads {
            Reads::AsAForge => "",
            Reads::EveryWord(_) => title,
        };
        self.links.push(OpenLink {
            page: WebPage::new(address),
            title: title.to_owned(),
            spans: self.spans.len(),
        });
    }

    fn close_the_link(&mut self) {
        let title = self.links.last().map(|it| it.title.trim());
        if let Some(title) = title.filter(|it| !it.is_empty()) {
            let title = format!(" ({title})");
            self.push(&title, self.style(), self.link());
        }
        self.links.pop();
    }

    /// Takes in `text` without looking for a link in it.
    fn push_as_written(&mut self, text: &str) {
        self.push(text, self.style(), self.link());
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
    fn link_at(&mut self, text: &str) -> Option<(usize, WebPage)> {
        if let Some(number) = text.strip_prefix('#') {
            let digits = number.bytes().take_while(u8::is_ascii_digit).count();
            self.work += digits;
            let ends = !number[digits..].starts_with(|it: char| it.is_alphanumeric() || it == '_');
            let is_one = (1..=10).contains(&digits) && ends;
            let page = is_one.then(|| self.numbers.page_of(&number[..digits]))?;
            return Some((1 + digits, page?));
        }
        // Before its end is looked for: a word can begin like an address at every other letter.
        after_the_scheme(text)?;
        let ends = |it: char| it.is_whitespace() || it.is_control() || "<>\"`".contains(it);
        let mut address = &text[..text.find(ends).unwrap_or(text.len())];
        self.work += address.len();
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
        self.work += text.len();
        self.spans.push(Span {
            text: Words::new(text),
            style,
            page,
        });
    }

    /// Takes in what stands between the tags of `html`, without its comments. A `<` that begins no tag is a word.
    /// Where HTML is words, all of it is taken in.
    fn html(&mut self, html: &str) {
        self.work += html.len();
        match self.reads {
            Reads::AsAForge => {}
            Reads::EveryWord(_) => return self.words(html),
        }
        let mut rest = html;
        let mut looks_from = 0;
        while let Some(found) = rest[looks_from..].find('<') {
            let start = looks_from + found;
            let after = &rest[start + 1..];
            let is_a_comment = after.starts_with("!--");
            if !is_a_comment
                && !after.starts_with(|it: char| it.is_ascii_alphabetic() || "/!?".contains(it))
            {
                looks_from = start + 1;
                continue;
            }
            let end = if is_a_comment { "-->" } else { ">" };
            let Some(len) = after.find(end) else {
                // Without an end here there is none for any that follows, so nothing looks for one again.
                if !is_a_comment {
                    break;
                }
                self.words(&rest[..start]);
                return;
            };
            self.words(&rest[..start]);
            let after_it = start + 1 + len + end.len();
            if !is_a_comment {
                self.tag(&rest[start..after_it]);
            }
            rest = &rest[after_it..];
            looks_from = 0;
        }
        self.words(rest);
    }

    /// Takes in one tag of HTML, of which a break and a picture are all that is shown.
    fn tag(&mut self, tag: &str) {
        self.work += tag.len();
        let name = tag.trim_start_matches('<');
        let name = &name[..name.bytes().take_while(u8::is_ascii_alphanumeric).count()];
        if name.eq_ignore_ascii_case("br") {
            self.break_the_line();
        } else if name.eq_ignore_ascii_case("img") {
            let page = attribute(tag, "src").map(|it| it.replace("&amp;", "&"));
            let page = page.as_deref().and_then(WebPage::new);
            let page = page.or_else(|| self.link());
            match attribute(tag, "alt").map(str::trim) {
                Some(says) if !says.is_empty() => {
                    self.push(PICTURE_OF, self.style(), page.clone());
                    self.push(&says.replace("&amp;", "&"), self.style(), page);
                }
                Some(_) | None => self.push(PICTURE, self.style(), page),
            }
        }
    }

    /// The line of a list that is read now begins with `marker`.
    fn begin_the_line(&mut self, marker: Marker) {
        self.marker = Some(marker);
        if let Some(list) = self.lists.last_mut() {
            list.marker = marker;
        }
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
        let lists = self
            .lists
            .iter()
            .take(lists)
            .map(|it| Step::Below(it.marker));
        let quotes = repeat_n(Step::Quote, self.quotes.saturating_sub(1));
        self.blocks.push(Block {
            steps: lists.chain(quotes).take(DEEPEST).collect(),
            from,
            what,
        });
    }
}

/// The lines of `text` that say something, as they were written.
fn as_written(text: &str) -> Option<Block> {
    let lines: Vec<_> = text.lines().filter(|it| !it.trim().is_empty()).collect();
    (!lines.is_empty()).then(|| Block {
        steps: Vec::new(),
        from: From::TheWriter,
        what: What::Text(vec![plain(&lines.join("\n"))]),
    })
}

/// `spans` without the empty room at both ends.
fn trimmed(mut spans: Vec<Span>) -> Vec<Span> {
    while let Some(last) = spans.last_mut() {
        let text = last.text.as_str().trim_end();
        if !text.is_empty() {
            last.text = Words::new(text);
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
        first.text = Words::new(first.text.as_str().trim_start());
    }
    spans
}

fn plain(text: &str) -> Span {
    Span {
        text: Words::new(text),
        style: Style::default(),
        page: None,
    }
}

/// The value of the attribute `name` of a `tag` of HTML, as it is written there.
fn attribute<'t>(tag: &'t str, name: &str) -> Option<&'t str> {
    let (_, mut rest) = tag.split_once(|it: char| it.is_whitespace())?;
    loop {
        rest = rest.trim_start_matches(|it: char| it.is_whitespace() || it == '/');
        let ends = |it: char| it.is_whitespace() || "=>/".contains(it);
        let (is_it, after) = rest.split_at(rest.find(ends).unwrap_or(rest.len()));
        let Some(value) = after.trim_start().strip_prefix('=') else {
            if is_it.is_empty() {
                return None;
            }
            rest = after;
            continue;
        };
        let value = value.trim_start();
        let quote = value.chars().next().filter(|it| "\"'".contains(*it));
        let (value, after) = match quote {
            Some(quote) => value[1..].split_once(quote)?,
            None => value.split_at(
                value
                    .find(|it: char| it.is_whitespace() || it == '>')
                    .unwrap_or(value.len()),
            ),
        };
        if is_it.eq_ignore_ascii_case(name) {
            return Some(value);
        }
        rest = after;
    }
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
            format!("{}{quoted}{says}", "  ".repeat(block.steps.len()))
        };
        read(text, &numbers()).into_iter().map(line).collect()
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
        let nowhere = read("#107", &Numbers::default());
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
            [
                "[picture: ](https://example.com/p.png)[a picture](https://example.com/p.png) [picture](https://example.com/q.png)"
            ]
        );
    }

    #[test]
    fn a_picture_in_html_is_a_word_with_its_link_and_a_lone_sign_loses_nothing() {
        let page = "https://example.com/p.png";
        for pasted in [
            format!("<img width=\"100\" alt=' ' src=\"{page}\" />"),
            format!("Look: <IMG src={page}>"),
        ] {
            let shown = lines(&pasted).concat();
            assert!(shown.ends_with(&format!("[picture]({page})")), "{shown}");
        }
        assert_eq!(
            lines("<img src=\"https://example.com/p?a=1&amp;b=2\">"),
            ["[picture](https://example.com/p?a=1&b=2)"]
        );
        assert_eq!(lines("<img src=\"file:///etc/passwd\">"), ["picture"]);
        assert_eq!(lines("<div>\n<img alt=\"unfinished>"), ["picture"]);
        assert_eq!(
            lines("<div>\n1 < 2 and <b>bold</b>, a <- b, and <so on\n</div>"),
            ["1 < 2 and bold, a <- b, and"]
        );
        assert_eq!(lines("<div>\nup to <here"), ["up to <here"]);
        assert_eq!(lines("<div>\nseen <!-- not seen"), ["seen"]);
    }

    #[test]
    fn a_table_has_no_more_columns_than_can_be_drawn_and_loses_no_word() {
        let row = |cell: &str| format!("|{}\n", format!("{cell}|").repeat(MOST_COLUMNS + 2));
        let table = [row("a"), row("-"), row("1")].concat();
        let blocks = read(&table, &numbers());
        let What::Row(cells) = &blocks[1].what else {
            panic!("a row");
        };
        assert_eq!(cells.len(), MOST_COLUMNS);
        assert_eq!(marked(&cells[MOST_COLUMNS - 1]), "1 1 1");
    }

    /// The texts that cost a reader the most for their length, each as long as `size`.
    fn worst(size: usize) -> Vec<String> {
        let filled = |start: &str, again: &str, end: &str| {
            let times = (size - start.len() - end.len()) / again.len();
            format!("{start}{}{end}", again.repeat(times))
        };
        let address = format!("https://example.com/{}", "a".repeat(size / 2));
        let columns = size / 8;
        let table = format!("{}\n{}\n", "|a".repeat(columns), "|-".repeat(columns));
        let nested = "- ".repeat(size / 4);
        let mut texts = vec![
            // A link of many spans, one address that many links name, and rows that are filled up to every column.
            filled("[", "*a* ", &format!("](<{address}>)")),
            filled(&format!("[a]: <{address}>\n\n"), "[a] ", ""),
            filled(&table, "|\n", ""),
            filled(&format!("{nested}a\n"), "\n", "b"),
            filled("<div>\n", "<a", ""),
            filled("<div>\n", "<a \">\"", ""),
            filled("<div>\n", "<!--", ""),
            filled("<div>\n<img ", "a=", ">"),
            filled("https://a", ")", ""),
        ];
        let again = [
            "http-",
            "http://",
            "http://.",
            "http://a ",
            "#1",
            "#1 ",
            "#",
            ">",
            "> ",
            "- ",
            "1. ",
            "*",
            "*a",
            "**a* ",
            "_a",
            "[",
            "[a](",
            "![",
            "![a](b)",
            "]",
            "<",
            "<b>",
            "<a ",
            "<!--",
            "<img>",
            "`",
            "`a",
            "``a`",
            "~~a",
            "\\",
            "&",
            "&amp;",
            "|",
            "-\n",
            "a\n",
            "# a\n",
            "\n",
            "\t",
            "[a]: b\n",
            "> - ",
            "<?",
            "<![CDATA[",
        ];
        texts.extend(again.iter().map(|it| filled("", it, "")));
        texts
    }

    #[test]
    fn what_a_text_costs_grows_with_its_length_and_no_faster_whatever_it_is() {
        let size = 64 * 1024;
        for text in worst(size) {
            let start: String = text.chars().take(24).collect();
            for reads in [Reads::AsAForge, Reads::EveryWord(Limits::default())] {
                let numbers = numbers();
                let Reader { blocks, work, .. } = read_all(&text, &numbers, reads);
                assert!(work <= 8 * size, "{start:?} took {work}");
                assert!(
                    blocks.iter().all(|it| it.steps.len() <= DEEPEST),
                    "{start:?}"
                );
                assert!(blocks.len() <= size, "{start:?}");
            }
        }
    }

    #[test]
    fn html_that_is_meant_as_words_is_all_there() {
        let shown = |text: &str| on_one_line(text);
        assert_eq!(
            shown("Return `Vec` or Vec<Order>, or a <br>?"),
            "Return Vec or Vec<Order>, or a <br>?"
        );
        assert_eq!(shown("<T> or <U>"), "<T> or <U>");
        assert_eq!(
            shown("<div>\none\n</div>\n\n<!-- two -->"),
            "<div> one </div> <!-- two -->"
        );
        assert_eq!(
            shown("[a]: https://example.com"),
            "[a]: https://example.com"
        );
    }

    #[test]
    fn a_text_on_one_line_has_no_marks_and_no_code_unless_it_is_all_code() {
        for (text, line) in [
            (
                "Which of **these**\n`two`?\n\n```\nlet a;\n```",
                "Which of these two?",
            ),
            ("```rust\nlet a;\nlet b;\n```", "let a; let b;"),
            ("1. first\n2. second\n- third", "1. first 2. second third"),
            ("| a | b |\n|---|---|\n| 1 | 2 |", "a b 1 2"),
            ("-", "-"),
            ("", ""),
        ] {
            assert_eq!(on_one_line(text), line, "{text:?}");
        }
    }

    #[test]
    fn what_leads_a_text_stands_before_its_first_words_or_over_its_code() {
        let led = |text: &str| {
            let blocks = led_by("Because ", read_every_word(text, &mut Limits::default()));
            blocks.iter().filter_map(words_of).collect::<Vec<_>>()
        };
        assert_eq!(led("it is **short**."), ["Because it is short."]);
        assert_eq!(led("```\nlet a;\n```"), ["Because"]);
    }

    /// Each block of a text that an agent wrote, as it reads.
    fn every_word(text: &str, limits: &Limits) -> Vec<String> {
        let says = |it: &Block| words_of(it).or_else(|| code_of(it));
        let blocks = read_every_word(text, &mut Limits { ..*limits });
        blocks.iter().filter_map(says).collect()
    }

    #[test]
    fn what_is_past_the_limits_of_a_text_is_plain_text_and_all_there() {
        let few = |blocks, cells| Limits { blocks, cells };
        let text = "- **one**\n- **two**\n- **three**\n\n> **four**";
        let (two, all) = (few(2, 9), few(9, 9));
        assert_eq!(
            every_word(text, &two),
            ["one", "two", "- **three**\n> **four**"]
        );
        assert_eq!(every_word(text, &all), ["one", "two", "three", "four"]);
        let table = "|a|b|\n|-|-|\n|1|2|\n|*3*|4|\n|5|6|";
        let read = every_word(table, &few(9, 4));
        assert_eq!(read, ["a b", "1 2", "|*3*|4|\n|5|6|"]);

        let Limits { blocks, cells } = Limits::default();
        let wide = format!(
            "|{}\n|{}\n{}",
            "a|".repeat(32),
            "-|".repeat(32),
            "b\n".repeat(4_000)
        );
        let drawn = read_every_word(&wide, &mut Limits::default());
        let of_a_row = |it: &Block| match &it.what {
            What::Columns(cells) | What::Row(cells) => cells.len(),
            _ => 0,
        };
        assert!(drawn.len() <= blocks + 1);
        assert!(drawn.iter().map(of_a_row).sum::<usize>() < cells + MOST_COLUMNS);
    }

    #[test]
    fn a_character_that_markdown_spells_is_cleaned_out_of_words_and_makes_an_address_no_page() {
        let read = read_every_word(
            "a&#x202e;b `c` [d](https://example.com/&#x202e;gpj.exe)",
            &mut Limits::default(),
        );
        let [
            Block {
                what: What::Text(spans),
                ..
            },
        ] = read.as_slice()
        else {
            panic!("one line")
        };
        assert_eq!(
            words_of(&read[0]).as_deref(),
            Some("ab c [d](https://example.com/&#x202e;gpj.exe)")
        );
        assert!(spans.iter().all(|it| it.page.is_none()));
    }

    #[test]
    fn code_behind_its_opening_marks_is_shown_when_there_is_no_other() {
        let all = Limits::default();
        assert_eq!(
            every_word("So: \n```rust let a; let b;", &all),
            ["So:", "rust let a; let b;"]
        );
        assert_eq!(every_word("```rust\nlet a;\n```", &all), ["let a;"]);
    }

    #[test]
    fn a_line_that_looks_like_an_address_is_shown_unless_a_link_goes_there() {
        let all = Limits::default();
        let ports = "Which one?\n\n[port]: 9100\n[port]: 9464\n\nSay it.";
        let shown = ["Which one?", "[port]: 9100\n[port]: 9464", "Say it."];
        assert_eq!(every_word(ports, &all), shown);
        let docs =
            "See [the docs][Docs].\n\n[docs]: https://example.com\n[other]: https://example.org";
        assert_eq!(
            every_word(docs, &all),
            ["See the docs.", "[other]: https://example.org"]
        );
        let quoted = every_word("> a\n>\n> [port]: 9100\n\nb", &all);
        assert_eq!(quoted, ["a", "[port]: 9100", "b"]);
        // A forge shows none of them.
        assert_eq!(read(ports, &numbers()).len(), 2);
    }

    #[test]
    fn a_row_with_more_cells_than_columns_is_shown_as_it_was_written() {
        let all = Limits::default();
        let table = "|a|b|\n|-|-|\n|x || y|2|\n|1|2|\n|x \\| y|2|\n|only|";
        let shown = ["a b", "|x || y|2|", "1 2", "x | y 2", "only "];
        assert_eq!(every_word(table, &all), shown);
    }

    #[test]
    fn words_behind_the_opening_marks_are_shown_over_the_code_and_the_language_is_not() {
        let all = Limits::default();
        let shown = ["sh rm -rf build\nls"];
        assert_eq!(every_word("```sh rm -rf build\nls\n```", &all), shown);
        assert_eq!(every_word("```sh\nls\n```", &all), ["ls"]);
        // A forge takes them for what its reader has to know.
        let code = read("```sh title=a b\nls\n```", &numbers());
        assert_eq!(code.iter().filter_map(code_of).collect::<Vec<_>>(), ["ls"]);
    }

    #[test]
    fn a_name_that_is_there_twice_is_shown_twice_in_a_list_and_a_quote() {
        let all = Limits::default();
        let list = "- [default]: 9100\n- [default]: 9464\n- else";
        assert_eq!(
            every_word(list, &all),
            ["[default]: 9100", "[default]: 9464", "else"]
        );
        let quote = "> [default]: 9100\n>\n> [default]: 9464";
        assert_eq!(
            every_word(quote, &all),
            ["[default]: 9100\n[default]: 9464"]
        );
        let steps = every_word("1. a\n2. [b]: 1\n\n   c", &all);
        assert_eq!(steps, ["1. a", "2. [b]: 1", "c"]);
    }

    #[test]
    fn tasks_with_an_empty_line_between_them_are_drawn_without_their_marks() {
        let drawn = |text: &str| {
            let blocks = read_every_word(text, &mut Limits::default());
            let lines = blocks.iter().map(|it| match &it.what {
                What::Item { marker, .. } => (Some(*marker), words_of(it).unwrap()),
                What::Text(_)
                | What::Heading(_)
                | What::Code(_)
                | What::Columns(_)
                | What::Row(_)
                | What::Rule => (None, words_of(it).unwrap_or_default()),
            });
            lines.collect::<Vec<_>>()
        };
        let task = |marker, text: &str| (Some(marker), text.to_owned());
        let both = [
            task(Marker::ToDo, "read it"),
            task(Marker::Done, "write it"),
        ];
        for text in [
            "- [ ] read it\n- [x] write it",
            "- [ ] read it\n\n- [x] write it",
            "- [ ] read it\n\n- [X] write it",
            "> - [ ] read it\n>\n> - [x] write it",
        ] {
            assert_eq!(drawn(text), both, "{text}");
        }
        for text in [
            "1. [ ] read it\n2. [x] write it",
            "1. [ ] read it\n\n2. [x] write it",
        ] {
            let both = [
                task(Marker::Number(1), "1. ☐ read it"),
                task(Marker::Number(2), "2. ☑ write it"),
            ];
            assert_eq!(drawn(text), both, "{text}");
        }
        // The name of an address is no mark.
        let port = drawn("- [x]: 9100\n\n- [ ] read it");
        assert_eq!(
            port,
            [
                task(Marker::Bullet, "[x]: 9100"),
                task(Marker::ToDo, "read it")
            ]
        );
    }

    #[test]
    fn the_steps_of_a_list_keep_the_numbers_that_they_were_written_with() {
        let all = Limits::default();
        assert_eq!(
            every_word("1. a\n3. b\n5. c", &all),
            ["1. a", "3. b", "5. c"]
        );
        // Who writes the same one each time leaves the counting to Markdown.
        assert_eq!(
            every_word("1. a\n1. b\n1. c", &all),
            ["1. a", "2. b", "3. c"]
        );
    }

    #[test]
    fn a_link_that_goes_to_no_page_is_shown_as_it_was_written() {
        let all = Limits::default();
        let as_written = [
            "[the cleanup](scripts/drop-tables.sh) runs",
            "[the cleanup](scripts/drop-tables.sh \"all of them\")",
            "[drop-tables.sh](drop-tables.sh)",
            "![plan](img/plan.png)",
            "![](img/plan.png)",
            "[]()",
            "^[a-z](foo|bar)$",
            "pull <image:tag> as <user@host>",
        ];
        let drawn = as_written.map(|it| every_word(it, &all));
        assert_eq!(drawn, as_written.map(|it| [it]));
        let strong = every_word("[**the** cleanup](drop-tables.sh)", &all);
        assert_eq!(strong, ["[the cleanup](drop-tables.sh)"]);
        let apart = every_word("[the cleanup][c]\n\n[c]: drop-tables.sh", &all);
        assert_eq!(apart, ["[the cleanup][c]", "[c]: drop-tables.sh"]);
    }

    #[test]
    fn a_link_to_a_page_is_its_words_and_its_title() {
        let all = Limits::default();
        let drawn = |text: &str| every_word(text, &all);
        assert_eq!(drawn("[docs](https://example.com)"), ["docs"]);
        assert_eq!(
            drawn("[docs](https://example.com \"of 2026\")"),
            ["docs (of 2026)"]
        );
        assert_eq!(
            drawn("![plan](https://example.com/a.png)"),
            ["picture: plan"]
        );
        assert_eq!(drawn("![](https://example.com/a.png)"), ["picture"]);
    }

    #[test]
    fn what_a_plan_says_of_paths_and_products_is_drawn_as_it_was_written() {
        let lines = [
            r#""Action": "*", "Resource": "*""#,
            r#"allow_origins=["*"], allow_methods=["*"]"#,
            "change '*' to '*'",
            "find . -name '*foo' -o -name '*'",
            r#""**", "**""#,
            "*@a.com,b@*",
            "rm -rf *cache*",
            "tar --exclude=**dist**",
            "rm **test**.rs",
            "rm **test**.*",
            "rm old_**test** old-**test** .**test**",
            "rm **test**_old **test**-old",
            "echo $**HOME**",
            "delete *foo and bar*",
            "_slanted_ and *slanted*",
            "rm -rf logs/*/old/*",
            "rm -rf **/node_modules/** and dist/**/*.map",
            "git add src/*.rs, tests/*.rs",
            "ls *_test.go and foo_*",
            "mv *.rs,*.md /tmp",
            "open *:80,*:443",
            "rm *cache.*",
            "2*3*4 and x**2**y",
            "__init__ and a_b_c and _private_ of __main__.py",
            "JAVA_HOME and _JAVA_OPTIONS, __all__",
            "git diff HEAD~1..HEAD~3",
            "cp ~/a,~/b /tmp",
            "it takes ~5~10 minutes",
            r"C:\_old and C:\*.log and D:\[new]",
            r"dir %APPDATA%\_cache",
            r"\\server\share",
            r"grep -E ^.*foo.*$ and \d+\.\d+\*",
            r"sed s/[a-z]*\(x\)*/y/g",
            "cargo test --workspace -- --nocapture",
            "FOO=$BAR_BAZ_ ./run.sh > out.txt 2>&1",
            "docker run \\\n-v /a:/b",
        ];
        let drawn = lines
            .iter()
            .map(|it| (*it, every_word(it, &Limits::default())));
        let not_whole: Vec<_> = drawn.filter(|(line, drawn)| drawn != &[*line]).collect();
        assert_eq!(not_whole, []);
    }

    #[test]
    fn double_marks_around_words_are_drawn_and_single_ones_are_shown_too() {
        let text =
            "**Back up first.** Then *slowly*, (**so**) — ***both***, and ~~not~~ \"**this**\".";
        let blocks = read_every_word(text, &mut Limits::default());
        let [
            Block {
                what: What::Text(spans),
                ..
            },
        ] = blocks.as_slice()
        else {
            panic!("{blocks:?}");
        };
        let of = |is: fn(&Style) -> bool| {
            let those = spans.iter().filter(|it| is(&it.style));
            those.map(|it| it.text.as_str()).collect::<Vec<_>>()
        };
        assert_eq!(of(|it| it.strong), ["Back up first.", "so", "both", "this"]);
        assert_eq!(of(|it| it.emphasis), ["*", "slowly", "*"]);
        assert_eq!(of(|it| it.struck), ["not"]);
        let all: String = spans.iter().map(|it| it.text.as_str()).collect();
        assert_eq!(
            all,
            "Back up first. Then *slowly*, (so) — *both*, and not \"this\"."
        );
        assert_eq!(
            every_word(r"\*not a \#1", &Limits::default()),
            ["*not a #1"]
        );
    }

    #[test]
    fn a_block_says_what_each_line_begins_with_that_it_is_below() {
        let text =
            "7. a\n   - b\n     ```\n     c\n     ```\n   - [x] d\n\n     e\n8. f\n\n   > > g";
        let blocks = read_every_word(text, &mut Limits::default());
        let steps: Vec<_> = blocks.into_iter().map(|it| it.steps).collect();
        let (seven, eight) = (
            Step::Below(Marker::Number(7)),
            Step::Below(Marker::Number(8)),
        );
        let (bullet, done) = (Step::Below(Marker::Bullet), Step::Below(Marker::Done));
        assert_eq!(
            steps,
            [
                vec![],
                vec![seven],
                vec![seven, bullet],
                vec![seven],
                vec![seven, done],
                vec![],
                vec![eight, Step::Quote],
            ]
        );
    }

    #[test]
    fn what_stands_between_loose_stars_is_plain() {
        let slanted = |text: &str| {
            let blocks = read_every_word(text, &mut Limits::default());
            let What::Text(spans) = &blocks[0].what else {
                panic!("{blocks:?}");
            };
            let those = spans.iter().filter(|it| it.style.emphasis);
            those.map(|it| it.text.as_str()).collect::<String>()
        };
        let plain = [
            "Delete target/import/*.tmp and /tmp/gadgets/**/part-*.csv once",
            r#""Action": "*" in the policy, 2 * 3 parts at once, and **/*.rs"#,
            "rm -rf *cache*/old and logs/*old*",
            "open *:80,*:443",
            "_private_.py and $_HOME_",
        ];
        assert_eq!(plain.map(slanted), [""; 5]);
        assert_eq!(slanted("Do it *slowly*."), "*slowly*");
        assert_eq!(slanted("(_slowly_), then *`a` and b*"), "_slowly_*a and b*");
    }

    #[test]
    fn code_between_double_marks_is_strong_without_them() {
        let text = "Move **`src/foo.rs`**, then **`a` and `b`**. It is **done**.";
        let blocks = read_every_word(text, &mut Limits::default());
        let drawn: Vec<_> = blocks.iter().filter_map(words_of).collect();
        assert_eq!(drawn, ["Move src/foo.rs, then a and b. It is done."]);
        let What::Text(spans) = &blocks[0].what else {
            panic!("{blocks:?}");
        };
        let strong = spans.iter().filter(|it| it.style.strong);
        let strong: Vec<_> = strong.map(|it| (it.text.as_str(), it.style.code)).collect();
        let (code, words) = (true, false);
        assert_eq!(
            strong,
            [
                ("src/foo.rs", code),
                ("a", code),
                (" and ", words),
                ("b", code),
                ("done", words)
            ]
        );
    }

    #[test]
    fn lines_that_are_left_out_count_and_several_texts_take_from_the_same_limits() {
        let text = "#\n[a]: 1\n".repeat(50);
        let mut left = Limits {
            blocks: 4,
            cells: 9,
        };
        assert_eq!(read_every_word(&text, &mut left).len(), 5);
        assert_eq!(
            left,
            Limits {
                blocks: 0,
                cells: 9
            }
        );
        let next = read_every_word("- *a*\n- *b*", &mut left);
        let next: Vec<_> = next.iter().filter_map(words_of).collect();
        assert_eq!(next, ["- *a*\n- *b*"]);

        let mut left = Limits {
            blocks: 9,
            cells: 9,
        };
        read_every_word("|a|b|\n|-|-|\n|1|2|", &mut left);
        assert_eq!(
            left,
            Limits {
                blocks: 7,
                cells: 5
            }
        );
    }

    #[test]
    fn every_span_of_a_link_shares_its_address() {
        let blocks = read("[*a* b](https://example.com/x)", &numbers());
        let What::Text(spans) = &blocks[0].what else {
            panic!("a text");
        };
        let [Some(one), Some(other)] = [&spans[0].page, &spans[1].page] else {
            panic!("both are links");
        };
        assert!(Arc::ptr_eq(&one.0, &other.0));
    }

    #[test]
    fn debug_repeats_nothing_that_somebody_wrote() {
        let text = "secret [secret](https://example.com/secret)\n\n```\nsecret\n```";
        let blocks = read(text, &numbers());
        assert!(!format!("{blocks:?}").contains("secret"));
    }
}
