//! The comments of a draft as the text that an agent reads. It needs nothing next to it.

use std::collections::BTreeSet;
use std::fmt::{self, Write as _};

use komrade_review_diff::{Anchor, AnchoredLines, Columns, LineRange, Placed, Sided, Span};
use komrade_text::several_lines;

use super::{
    CommentId, FinishedReview, OldLines, PlaceNow, Reply, ReplyBy, Sits, Thread, ToSend, Verdict,
};
use crate::change::ChangeId;
use crate::stamp::{AsksFor, Given, Says, StampKind, Suggestion, Words};
use crate::vocabulary::CommitId;

/// How many lines of a range are shown.
const LINES_SHOWN: usize = 10;

/// How many characters of a line are shown.
const CHARACTERS_SHOWN: usize = 200;

/// In place of the command, for a branch that has another name than the one that would be read here.
const NO_COMMAND: &str = "Mark nothing as resolved, I do that myself: the name of the branch has a character that does not show, so no command for it can stand here.";

/// What only an answer does: it is no change that I see in the code, so I resolve it when I read that.
const ANSWERS_STAY_OPEN: &str =
    "Leave those open too that ask for an answer, as WHY? and PROVE IT do: I read it first.";

fn asks_for_an_answer(thread: &Thread) -> bool {
    let kind = thread.comment.says.kind();
    kind.is_some_and(|kind| kind.asks_for() == AsksFor::AnAnswer)
}

/// The number that `thread` has in this message, which an agent resolves it by: that of what is new in it.
fn number(thread: &Thread, reply: Option<&Reply>) -> u32 {
    reply.map_or(thread.comment.id, |reply| reply.id).0
}

/// `threads` of `change` with where each is now.
pub(super) fn text(
    change: &ChangeId,
    send: &ToSend,
    threads: &[(&Thread, &PlaceNow<'_>)],
) -> String {
    let mut text = Text(String::new());
    let is_stamp = |(it, _): &(&Thread, &PlaceNow<'_>)| {
        it.comment.says.stamp().is_some() && it.waiting_reply().is_none()
    };
    let what = match (threads.iter().all(is_stamp), threads.len()) {
        (true, 1) => "stamp",
        (true, _) => "stamps",
        (false, 1) => "comment",
        (false, _) => "comments",
    };
    let head = short(&send.head);
    let is_one = threads.len() == 1;
    text.line(format_args!(
        "{} {what} on {}, at {head}.",
        threads.len(),
        in_one_line(&send.title)
    ));
    if !is_one {
        text.line("Read all of them before you begin. When a check shows only the start of this message, `read` has all of it.");
    }
    text.line(match is_one {
        true => "Do what it says, and change nothing else.",
        false => {
            "Do what each of them says, and change nothing else. Skip what is resolved already."
        }
    });
    let resolve = named(change).map(|it| format!("komrade stamp resolve --change {it}"));
    match (threads, resolve) {
        ([(thread, _)], _) if asks_for_an_answer(thread) => {
            text.line("Answer it in a reply, and leave it open: I read the answer first.");
        }
        ([_], None) => {
            text.line(format_args!("Commit what you change. {NO_COMMAND}"));
            text.line(
                "Reply only with what it asks you to say, or when you did not do it, with why.",
            );
        }
        (_, None) => {
            text.line(format_args!("Commit what you change. {NO_COMMAND}"));
            text.line("Reply only when there is something to say, once and at the end: what they ask you to say, and which ones you did not do, and why.");
        }
        ([(thread, _)], Some(resolve)) => {
            let number = number(thread, thread.waiting_reply());
            text.line(format_args!(
                "Commit what you change. Then mark it as resolved, and not before: `{resolve} {number}`."
            ));
            text.line("Reply only with what it asks you to say, or when you did not do it or the command was refused, with why. Leave it open when you did not do it.");
        }
        (_, Some(resolve)) => {
            text.line(format_args!(
                "Commit what you change. Then mark each one that you did as resolved, and not before: `{resolve} <number>`."
            ));
            text.line("Reply only when there is something to say, once and at the end: what they ask you to say, and which ones you did not do or could not mark, and why. Leave those open that you did not do.");
            if threads.iter().any(|(it, _)| asks_for_an_answer(it)) {
                text.line(ANSWERS_STAY_OPEN);
            }
        }
    }
    let mut words = threads.iter().flat_map(|(it, _)| {
        let reply = it.waiting_reply().map(|reply| &reply.words);
        it.comment.says.words().into_iter().chain(reply)
    });
    if words.any(|words| words.given() == Given::Spoken) {
        text.line("What follows \"I said\" was spoken, so a name in it may be spelled wrong.");
    }
    for (thread, place) in threads {
        text.line("");
        let reply = thread.waiting_reply();
        match place {
            PlaceNow::Known(sits) => {
                let why = match sits.placed {
                    Placed::At(_) => None,
                    Placed::Outdated | Placed::Gone => {
                        Some(match send.placed_at.is_behind(thread) {
                            true => "This is not in what was pushed.",
                            false => "This is not there any more.",
                        })
                    }
                };
                text.thread(thread, sits, reply, why);
            }
            PlaceNow::NotKnown => {
                let why = "The diff of this change is too large to say where this is now.";
                text.thread(thread, &as_written(thread), reply, Some(why));
            }
        }
    }
    text.0
}

/// Where `thread` was as I wrote it.
fn as_written(thread: &Thread) -> Sits {
    Sits {
        path: thread.anchor.parts().path.clone(),
        placed: Placed::At(thread.anchor.place()),
        line: None,
        old_lines: OldLines::TakenOut,
    }
}

/// `review` of the change that is called `title`, or the draft: its `comments`, each with the code that it was written
/// on. It asks for nothing by itself.
pub(super) fn review_text(
    title: &str,
    review: Option<&FinishedReview>,
    comments: &BTreeSet<CommentId>,
    threads: &[&Thread],
) -> String {
    let mut text = Text(String::new());
    let title = in_one_line(title);
    let mut written = threads
        .iter()
        .filter(|it| comments.contains(&it.comment.id));
    let head = match review {
        Some(review) => Some(&review.on.head),
        // The draft is on no commit of its own: on the one that I wrote on last.
        None => written.next_back().map(|it| &it.written_on.head),
    };
    let at = head.map(|head| format!(", at {}", short(head)));
    let at = at.unwrap_or_default();
    match review {
        Some(review) => {
            let verdict = match review.verdict {
                Verdict::Comment => "I comment on it, and decide nothing.",
                Verdict::Approve => "I approve it.",
                Verdict::RequestChanges => "I request changes.",
            };
            text.line(format_args!("My review of {title}{at}: {verdict}"));
            if let Some(words) = &review.words {
                text.said(wrote(words), words);
            }
        }
        None => text.line(format_args!(
            "What I wrote about {title}{at}. This review is not finished."
        )),
    }
    for thread in threads {
        let sits = as_written(thread);
        let replies = thread.replies.iter();
        let replies = replies.filter(|it| comments.contains(&it.id)).map(Some);
        let comment = comments.contains(&thread.comment.id).then_some(None);
        for reply in comment.into_iter().chain(replies) {
            text.line("");
            text.thread(thread, &sits, reply, None);
            if head != Some(&thread.written_on.head) {
                text.indented(format_args!(
                    "I wrote this at {}, and the lines are those of that commit.",
                    short(&thread.written_on.head)
                ));
            }
        }
    }
    text.0
}

fn short(commit: &CommitId) -> String {
    commit.as_str().chars().take(7).collect()
}

/// What stands before words of mine.
fn wrote(words: &Words) -> &'static str {
    match words.given() {
        Given::Typed => "I wrote",
        Given::Spoken => "I said",
    }
}

/// `code`, or a path, so that nothing in it begins a line of its own: that would read as a stamp of mine. Its blanks
/// stay.
fn in_one_line(code: &str) -> String {
    several_lines(code).replace('\n', " ")
}

/// `change` as the command takes it, as one word of a shell. Whoever made a branch chose its name. `None` when that
/// has something in it that does not show: without it, it would name another branch.
fn named(change: &ChangeId) -> Option<String> {
    let name = format!("{}:{}", change.repository, change.branch);
    if in_one_line(&name) != name {
        return None;
    }
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "/:._-".contains(c);
    Some(match name.chars().all(is_plain) {
        true => name,
        false => format!("'{}'", name.replace('\'', r"'\''")),
    })
}

struct Text(String);

impl Text {
    fn line(&mut self, line: impl fmt::Display) {
        // Writing into a `String` does not fail.
        let _ = writeln!(self.0, "{line}");
    }

    fn indented(&mut self, line: impl fmt::Display) {
        self.line(format_args!("    {line}"));
    }

    /// `reply` is what is new in it, when that is not its comment, and `why_as_written` why its code is not said as it is
    /// now.
    fn thread(
        &mut self,
        thread: &Thread,
        sits: &Sits,
        reply: Option<&Reply>,
        why_as_written: Option<&str>,
    ) {
        let says = &thread.comment.says;
        let name = match says {
            Says::Stamp(stamp) | Says::Both { stamp, .. } => stamp.kind.name(),
            Says::Words(_) => "COMMENT",
            Says::Suggests { .. } => "SUGGESTION",
        };
        let again = match thread.again {
            Some(again) => format!(", again: {} was resolved, and this is not done", again.0),
            None => String::new(),
        };
        let place = match sits.placed {
            Placed::At(place) => place,
            Placed::Outdated | Placed::Gone => thread.anchor.place(),
        };
        let number = number(thread, reply);
        let reply_to = match reply {
            Some(_) => format!("REPLY to {}, ", thread.comment.id.0),
            None => String::new(),
        };
        self.line(format_args!(
            "{number}. {reply_to}{name}{again}  {}, {}",
            in_one_line(&sits.path),
            Where(place)
        ));
        if let Some(why) = why_as_written {
            let commit = short(&thread.written_on.head);
            self.indented(format_args!(
                "{why} The lines and the code are those of {commit}, where I wrote this."
            ));
        }
        self.code(&thread.anchor, place, sits.line.as_deref());
        if let Some(stamp) = says.stamp() {
            self.indented(&stamp.sentence);
        }
        if let Some(suggestion) = says.suggestion() {
            self.suggestion(suggestion);
        }
        if let Some(words) = says.words() {
            self.words(words, says.kind());
        }
        if let Some(reply) = reply {
            self.replies(thread, reply);
        }
    }

    /// All of it, because the agent puts it in the file.
    fn suggestion(&mut self, suggestion: &Suggestion) {
        self.indented("Put this in place of it, each line as it stands after \"+ \":");
        for line in suggestion.lines() {
            self.indented(format_args!("+ {}", line));
        }
    }

    /// What `reply` is an answer to, and what it says. The agent that reads it may be another one than the one that
    /// answered.
    fn replies(&mut self, thread: &Thread, reply: &Reply) {
        let mut before = thread
            .replies
            .iter()
            .filter(|it| !it.waits() && it.id < reply.id);
        let last = before.next_back();
        let more = before.count();
        if more > 0 {
            self.indented(format_args!("… and {more} more replies"));
        }
        if let Some(last) = last {
            self.indented(match &last.by {
                ReplyBy::Me { .. } => "I replied before:",
                ReplyBy::Session(_) => "An agent answered, and these are no words of mine:",
            });
            // Whatever it wrote, no line of it reads as one of mine.
            for line in last.words.as_str().lines() {
                self.indented(format_args!("> {line}"));
            }
        }
        self.said(
            match reply.words.given() {
                Given::Typed => "I reply",
                Given::Spoken => "I said",
            },
            &reply.words,
        );
    }

    fn words(&mut self, words: &Words, kind: Option<StampKind>) {
        if let (Some(StampKind::Rename), Some(name)) = (kind, words.as_a_name()) {
            self.indented(format_args!("Call it: {name}"));
            return;
        }
        self.said(wrote(words), words);
    }

    fn said(&mut self, said: &str, words: &Words) {
        let mut lines = words.as_str().lines();
        self.indented(format_args!("{said}: {}", lines.next().unwrap_or_default()));
        for line in lines {
            self.indented(line);
        }
    }

    fn code(&mut self, anchor: &Anchor, place: Sided<Span>, line_now: Option<&str>) {
        match (&anchor.parts().on, place) {
            // The old lines are gone from the base.
            (Sided::Both { new, .. }, Sided::New(_)) => self.lines("|", new),
            (Sided::Both { old, new }, _) => {
                self.lines("-", old);
                self.lines("+", new);
            }
            (Sided::Old(on) | Sided::New(on), Sided::Old(span) | Sided::New(span)) => {
                match (span.columns, on.text.as_slice()) {
                    (Some(columns), [line]) => self.part(line_now.unwrap_or(line), columns),
                    _ => self.lines("|", on),
                }
            }
            (Sided::Old(on) | Sided::New(on), Sided::Both { .. }) => self.lines("|", on),
        }
    }

    fn lines(&mut self, sign: &str, on: &AnchoredLines) {
        for line in on.text.iter().take(LINES_SHOWN) {
            let characters = line.chars().count();
            let shown: String = line.chars().take(CHARACTERS_SHOWN).collect();
            let shown = in_one_line(&shown);
            match characters.saturating_sub(CHARACTERS_SHOWN) {
                0 => self.indented(format_args!("{sign} {shown}")),
                more => self.indented(format_args!("{sign} {shown} … and {more} more characters")),
            }
        }
        let more = on.text.len().saturating_sub(LINES_SHOWN);
        if more > 0 {
            self.indented(format_args!("… and {more} more lines"));
        }
    }

    /// A line with `^` under the part of it.
    fn part(&mut self, line: &str, columns: Columns) {
        let line: Vec<char> = line.chars().collect();
        let end = line.len().min(columns.last as usize);
        let start = (columns.first as usize).saturating_sub(1).min(end);
        let part = (end - start).min(CHARACTERS_SHOWN);
        // What fits around the part, as much before it as after it.
        let from = start.saturating_sub((CHARACTERS_SHOWN - part) / 2);
        let to = line.len().min(from + CHARACTERS_SHOWN);
        let from = to.saturating_sub(CHARACTERS_SHOWN).min(start);
        // Each is cleaned by itself, so the marks stay under the part.
        let text = |of: &[char]| in_one_line(&of.iter().collect::<String>());
        let before = text(&line[from..start]);
        let on = text(&line[start..start + part]);
        let after = text(&line[start + part..to]);
        self.indented(format_args!("| {before}{on}{after}"));
        // The tabs of the line keep the marks under the part.
        let under = before.chars();
        let under: String = under.map(|c| if c == '\t' { '\t' } else { ' ' }).collect();
        self.indented(format_args!("| {under}{}", "^".repeat(on.chars().count())));
        if to - from < line.len() {
            let left_out = line.len() - (to - from);
            self.indented(format_args!(
                "… {left_out} characters of this line are left out"
            ));
        }
        self.indented(format_args!("On: {on}"));
    }
}

/// A place as somebody reads it.
struct Where(Sided<Span>);

impl fmt::Display for Where {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Sided::New(new) => write!(f, "{}", Lines(new)),
            Sided::Old(old) => write!(f, "{} of the file before the change", Lines(old)),
            Sided::Both { old, new } => {
                let (new, old) = (Lines(new), Lines(old));
                write!(f, "{new}, and {old} of the file before the change")
            }
        }
    }
}

struct Lines(Span);

impl fmt::Display for Lines {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Span {
            lines: LineRange { start, count },
            columns,
        } = self.0;
        let last = start.saturating_add(count.saturating_sub(1));
        match (columns, count) {
            (None, 1) => write!(f, "line {start}"),
            (None, _) => write!(f, "lines {start} to {last}"),
            (Some(Columns { first, last }), 1) if first == last => {
                write!(f, "line {start}, column {first}")
            }
            (Some(Columns { first, last }), 1) => {
                write!(f, "line {start}, columns {first} to {last}")
            }
            (Some(columns), _) => write!(
                f,
                "line {start}, column {}, to line {last}, column {}",
                columns.first, columns.last
            ),
        }
    }
}
