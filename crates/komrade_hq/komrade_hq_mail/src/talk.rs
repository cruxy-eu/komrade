//! The messages of a safehouse as a talk: which of them go on from the one before, what is said over the others, and what of
//! a text is code.

use chrono::{FixedOffset, TimeDelta};
use komrade_hq_shell::Timestamp;
use komrade_kernel::{Address, MessageId};
use komrade_walkie_talkie_api::{KeptMessage, Kind, Message};

use crate::names::Names;
use crate::words;

/// How long after the message before it one still goes on from it.
const GOES_ON_WITHIN: TimeDelta = TimeDelta::minutes(5);

/// What is drawn over and around a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Its day, when that is another one than the day of the message before it.
    pub day: Option<String>,
    /// Missing when it goes on from the message before it.
    pub head: Option<Head>,
    pub stands: Stands,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    /// Who the message is to, when that is not obvious.
    pub to: Option<Address>,
    /// Its type, when it is no note.
    pub kind: Option<Kind>,
    /// The question that it answers, on one line.
    pub answers: Option<String>,
}

/// How a message stands among the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    /// In a box: something is asked of me, or was.
    Apart,
    InTheTalk,
}

/// The messages of a safehouse, with what has to be known to say who talks to whom.
#[derive(Debug, Clone, Copy)]
pub struct Talk<'a> {
    pub messages: &'a [KeptMessage],
    pub names: &'a Names,
    pub me: Option<&'a Address>,
    /// Those that wait for me.
    pub waits: &'a [MessageId],
    pub now: Timestamp,
    pub zone: FixedOffset,
}

impl Talk<'_> {
    /// How `message` is drawn, which is the one at `at`.
    pub fn line(&self, at: usize, message: &Message) -> Line {
        let day = |message: &Message| words::day(message.sent_at, self.now, self.zone);
        let earlier = &self.messages[..at.min(self.messages.len())];
        let mut readable = earlier.iter().rev().filter_map(|it| it.message.as_ref());
        let day_before = readable.next().map(day);
        let day = Some(day(message)).filter(|it| day_before.as_ref() != Some(it));
        let before = earlier.last().and_then(|it| it.message.as_ref());
        let stands = self.stands(message);
        let goes_on = day.is_none()
            && stands == Stands::InTheTalk
            && before.is_some_and(|it| self.goes_on(it, message));
        Line {
            day,
            head: (!goes_on).then(|| self.head(before, message)),
            stands,
        }
    }

    fn stands(&self, message: &Message) -> Stands {
        let asks_me = message.kind == Kind::Question && self.me == Some(&message.to);
        match asks_me || self.waits.contains(&message.id) {
            true => Stands::Apart,
            false => Stands::InTheTalk,
        }
    }

    fn goes_on(&self, before: &Message, message: &Message) -> bool {
        let are_notes = before.kind == Kind::Note && message.kind == Kind::Note;
        are_notes
            && self.stands(before) == Stands::InTheTalk
            && before.from == message.from
            && before.to == message.to
            && message.sent_at - before.sent_at <= GOES_ON_WITHIN
    }

    fn head(&self, before: Option<&Message>, message: &Message) -> Head {
        let is_obvious = self.names.are_two() || before.is_some_and(|it| it.from == message.to);
        let answered = message
            .in_reply_to
            .as_ref()
            .filter(|_| message.kind == Kind::Answer);
        let answered = answered.and_then(|id| message_of(self.messages, id));
        Head {
            to: (!is_obvious).then(|| message.to.clone()),
            kind: (message.kind != Kind::Note).then_some(message.kind),
            answers: answered.map(title),
        }
    }
}

/// The message `id` among `messages`.
pub fn message_of<'m>(messages: &'m [KeptMessage], id: &MessageId) -> Option<&'m Message> {
    let mut messages = messages.iter().filter_map(|it| it.message.as_ref());
    messages.find(|it| it.id == *id)
}

/// What `message` is about, on one line: its subject, or its text when it has none.
pub fn title(message: &Message) -> String {
    let subject = message.subject.as_ref().map(|it| it.as_str().trim());
    let subject = subject.filter(|it| !it.is_empty());
    words::on_one_line(subject.unwrap_or(message.body.as_str()))
}

/// A part of the text of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part<'t> {
    Text(&'t str),
    /// The lines between two fences, whose breaks mean something.
    Code(&'t str),
}

/// The parts of `text`, in their order. A block of code that nothing ends goes on to the end, as in a text that was cut.
pub fn parts(text: &str) -> Vec<Part<'_>> {
    let mut parts = Vec::new();
    let mut open: Option<Fence> = None;
    let (mut from, mut at) = (0, 0);
    for line in text.split_inclusive('\n') {
        let (start, end) = (at, at + line.len());
        at = end;
        let part = match open {
            None => match Fence::opened_by(line) {
                Some(fence) => {
                    open = Some(fence);
                    Part::Text(&text[from..start])
                }
                None => continue,
            },
            Some(fence) if fence.is_closed_by(line) => {
                open = None;
                Part::Code(&text[from..start])
            }
            Some(_) => continue,
        };
        parts.push(part);
        from = end;
    }
    parts.push(match open {
        None => Part::Text(&text[from..]),
        Some(_) => Part::Code(&text[from..]),
    });
    // The break before a fence, and an empty line on either side of it, are the room that is drawn there.
    let parts = parts.into_iter().map(|part| match part {
        Part::Text(text) => Part::Text(text.trim_matches(['\n', '\r'])),
        Part::Code(code) => Part::Code(code.trim_end_matches(['\n', '\r'])),
    });
    let is_something = |part: &Part<'_>| match part {
        Part::Text(text) | Part::Code(text) => !text.trim().is_empty(),
    };
    parts.filter(is_something).collect()
}

/// What begins and ends a block of code: three or more of a sign.
#[derive(Debug, Clone, Copy)]
struct Fence {
    sign: char,
    length: usize,
}

impl Fence {
    fn opened_by(line: &str) -> Option<Self> {
        let line = line.trim();
        let sign = line.chars().next().filter(|it| matches!(it, '`' | '~'))?;
        let rest = line.trim_start_matches(sign);
        let length = line.len() - rest.len();
        // With the sign once more, it is code within a line.
        (length >= 3 && !rest.contains(sign)).then_some(Self { sign, length })
    }

    fn is_closed_by(self, line: &str) -> bool {
        let line = line.trim();
        line.len() >= self.length && line.chars().all(|it| it == self.sign)
    }
}

#[cfg(test)]
mod tests {
    use komrade_walkie_talkie_api::MailText;

    use super::*;
    use crate::fixtures;

    const AGENT: &str = "claude@platform/fail-fetch";
    const OTHER: &str = "claude@platform/spike";

    /// A message at `minutes` after the first moment of the fixtures.
    fn said(number: u64, from: &str, to: &str, kind: Kind, minutes: i64) -> KeptMessage {
        let safehouse = "sh-7f3a9c-813".parse().unwrap();
        let listed = fixtures::messages_at(&safehouse, fixtures::as_of()).unwrap();
        let mut message = listed.messages[0].message.clone().unwrap();
        message.id = format!("msg-7f3a9c-{number}").parse().unwrap();
        message.from = from.parse().unwrap();
        message.to = to.parse().unwrap();
        message.kind = kind;
        message.subject = None;
        message.body = MailText::new(format!("Text\nof {number}"));
        message.sent_at = fixtures::as_of() + TimeDelta::minutes(minutes);
        KeptMessage {
            position: number,
            message: Some(message),
        }
    }

    /// How each of `messages` is drawn, when `dev` is me.
    fn lines(messages: &[KeptMessage]) -> Vec<Line> {
        let me: Address = "dev".parse().unwrap();
        let read = || messages.iter().filter_map(|it| it.message.as_ref());
        let names = Names::new(read().flat_map(|it| [&it.from, &it.to]), Some(&me));
        let talk = Talk {
            messages,
            names: &names,
            me: Some(&me),
            waits: &[],
            now: fixtures::as_of() + TimeDelta::days(3),
            zone: FixedOffset::east_opt(0).unwrap(),
        };
        let line = |(at, it): (usize, &KeptMessage)| Some(talk.line(at, it.message.as_ref()?));
        messages.iter().enumerate().filter_map(line).collect()
    }

    fn have_a_head(messages: &[KeptMessage]) -> Vec<bool> {
        lines(messages).iter().map(|it| it.head.is_some()).collect()
    }

    #[test]
    fn notes_of_one_writer_go_on_until_five_minutes_pass() {
        let note = |number, minutes| said(number, AGENT, "dev", Kind::Note, minutes);
        let messages = [note(1, 0), note(2, 5), note(3, 10), note(4, 16)];
        assert_eq!(have_a_head(&messages), [true, false, false, true]);
    }

    #[test]
    fn another_writer_or_recipient_has_a_head() {
        let messages = [
            said(1, AGENT, "dev", Kind::Note, 0),
            said(2, OTHER, "dev", Kind::Note, 0),
            said(3, OTHER, AGENT, Kind::Note, 0),
        ];
        assert_eq!(have_a_head(&messages), [true, true, true]);
    }

    #[test]
    fn a_question_and_an_answer_have_a_head_and_so_has_what_follows_them() {
        for kind in [Kind::Question, Kind::Answer, Kind::Escalation] {
            let messages = [
                said(1, AGENT, OTHER, Kind::Note, 0),
                said(2, AGENT, OTHER, kind, 0),
                said(3, AGENT, OTHER, Kind::Note, 0),
            ];
            assert_eq!(have_a_head(&messages), [true, true, true], "{kind:?}");
            let kinds = lines(&messages).into_iter().map(|it| it.head.unwrap().kind);
            assert_eq!(kinds.collect::<Vec<_>>(), [None, Some(kind), None]);
        }
    }

    #[test]
    fn another_day_has_a_head_and_says_its_day() {
        // The fixtures are as of 14:05.
        let late = 9 * 60 + 53;
        let messages = [
            said(1, AGENT, "dev", Kind::Note, late),
            said(2, AGENT, "dev", Kind::Note, late + 3),
        ];
        let lines = lines(&messages);
        assert!(lines[1].day.is_some());
        assert!(lines[1].head.is_some());
    }

    #[test]
    fn a_message_after_one_that_cannot_be_read_has_a_head() {
        let mut messages = [
            said(1, AGENT, "dev", Kind::Note, 0),
            said(2, AGENT, "dev", Kind::Note, 0),
            said(3, AGENT, "dev", Kind::Note, 0),
        ];
        messages[1].message = None;
        assert_eq!(have_a_head(&messages), [true, true]);
    }

    #[test]
    fn who_a_message_is_to_is_said_unless_it_is_obvious() {
        let to = |messages: &[KeptMessage]| -> Vec<Option<String>> {
            let heads = lines(messages).into_iter().filter_map(|it| it.head);
            heads.map(|it| it.to.map(|it| it.to_string())).collect()
        };
        let two = [
            said(1, AGENT, "dev", Kind::Note, 0),
            said(2, AGENT, "dev", Kind::Note, 20),
        ];
        assert_eq!(to(&two), [None, None], "there are two sides");

        let three = [
            said(1, AGENT, OTHER, Kind::Note, 0),
            said(2, OTHER, AGENT, Kind::Note, 0),
            said(3, OTHER, "dev", Kind::Note, 0),
        ];
        let (first, last) = (Some(OTHER.to_owned()), Some("dev".to_owned()));
        assert_eq!(to(&three), [first, None, last]);
    }

    #[test]
    fn an_answer_says_which_question_it_answers_on_one_line() {
        let mut messages = [
            said(1, AGENT, OTHER, Kind::Question, 0),
            said(2, OTHER, AGENT, Kind::Answer, 1),
        ];
        let asked = messages[0].message.as_ref().unwrap().id.clone();
        messages[1].message.as_mut().unwrap().in_reply_to = Some(asked);
        let answers = lines(&messages)[1].head.clone().unwrap().answers;
        assert_eq!(answers.as_deref(), Some("Text of 1"));
    }

    #[test]
    fn only_what_is_asked_of_me_stands_apart() {
        let messages = [
            said(1, AGENT, OTHER, Kind::Question, 0),
            said(2, AGENT, "dev", Kind::Question, 0),
            said(3, AGENT, "dev", Kind::Note, 0),
        ];
        let stands: Vec<_> = lines(&messages).iter().map(|it| it.stands).collect();
        let (apart, among) = (Stands::Apart, Stands::InTheTalk);
        assert_eq!(stands, [among, apart, among]);
    }

    #[test]
    fn code_between_fences_is_a_part_of_its_own() {
        let text = "Look:\n\n```rust\nfn a() {\n\n    b();\n}\n```\n\nIt works.";
        let code = "fn a() {\n\n    b();\n}";
        let wanted = [
            Part::Text("Look:"),
            Part::Code(code),
            Part::Text("It works."),
        ];
        assert_eq!(parts(text), wanted);
        assert_eq!(parts("One\n\nTwo"), [Part::Text("One\n\nTwo")]);
        assert_eq!(parts(""), []);
    }

    #[test]
    fn code_that_nothing_ends_goes_on_to_the_end_and_a_longer_fence_holds_a_shorter_one() {
        assert_eq!(parts("~~~\n  a\n  b"), [Part::Code("  a\n  b")]);
        assert_eq!(parts("````\n```\na\n````"), [Part::Code("```\na")]);
        let within = "```a``` is code within a line";
        assert_eq!(parts(within), [Part::Text(within)]);
    }
}
