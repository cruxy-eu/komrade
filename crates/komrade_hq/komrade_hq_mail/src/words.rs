//! What the window says of the mail, in words.

use chrono::FixedOffset;
use komrade_hq_shell::{Connection, Timestamp};
use komrade_walkie_talkie_api::{Kind, MailText, Message};

use crate::list::Filter;
use crate::view::{Empty, Older, Over, ReplyIs, ReplyView};

pub fn filter(filter: Filter) -> &'static str {
    match filter {
        Filter::Unread => "Unread",
        Filter::All => "All",
    }
}

/// Why a list has no row, and what helps, or nothing when nothing does.
pub fn empty(empty: Empty) -> (&'static str, &'static str) {
    match empty {
        Empty::NotRead => ("Reading the mail…", ""),
        Empty::NoMail => ("No mail, Komrade.", ""),
        Empty::NothingUnread => ("Nothing is unread, and nothing waits for you.", ""),
        Empty::NotFound => ("No safehouse has these words.", "esc ends the search"),
    }
}

pub fn kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Note => "note",
        Kind::Question => "question",
        Kind::TakenBack => "no answer needed",
        Kind::WentOn => "went on without an answer",
        Kind::Answer => "answer",
        Kind::Escalation => "escalation",
        // The daemon is newer than this window, and its text is there all the same.
        Kind::Unknown => "message",
    }
}

/// What the chip of a question that does not wait any more says.
pub fn over(over: Over) -> &'static str {
    match over {
        Over::Answered => "answered",
        Over::WaitsNoMore => "waits no more",
    }
}

/// What begins a reply to a message.
pub const BEGINS: &str = "Reply";

/// What copies what was sent or may be, and what drops it.
pub const COPY: &str = "Copy";
pub const LET_GO: &str = "Let go of it";

/// What is said over the field, before I send: what `reply` does, to the message of `name` that is about `title`.
pub fn goes_to(reply: &ReplyView, name: &str, title: Option<&str>) -> String {
    let does = match reply.is {
        ReplyIs::Answer => match &reply.draft.option {
            Some(option) => format!("Answers {name} with option {}", option.number),
            None => format!("Answers {name}"),
        },
        ReplyIs::MayAnswer => format!("May answer {name}, and close it"),
        ReplyIs::Reply | ReplyIs::After(_) => return format!("Reply to {name}"),
    };
    match title {
        Some(title) => format!("{does}: {title}"),
        None => does,
    }
}

/// What is over an answer to `question`.
pub fn answers(question: &str) -> String {
    format!("Answers: {question}")
}

/// What the field says while there is no message that it is for.
pub const FOR_NOTHING: &str = "Click “Reply” at a message to write to it";

/// What is said under something that I wrote to a message and did not send.
pub const NOT_SENT_YET: &str = "Not sent yet";

/// What is said under the field of `reply`, before I send it, when there is more to say than what it does.
pub fn note(reply: &ReplyView) -> Option<String> {
    let is = match reply.is {
        ReplyIs::Answer | ReplyIs::MayAnswer | ReplyIs::Reply => None,
        ReplyIs::After(Over::Answered) => {
            Some("This was answered already. What you write goes as a reply.")
        }
        ReplyIs::After(Over::WaitsNoMore) => Some("This question waits no more."),
    };
    let went = reply
        .draft
        .went
        .as_ref()
        .map(komrade_hq_replies::words::went);
    let before = reply.draft.before.as_ref();
    let before = before.map(komrade_hq_replies::words::before);
    let is = is.map(str::to_owned).into_iter();
    let parts: Vec<_> = is.chain(before).chain(went).collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// What the field of `reply`, which is to `to`, says while I wrote nothing.
pub fn invites(reply: &ReplyView, to: &str) -> String {
    match (reply.is, &reply.draft.option) {
        (ReplyIs::Answer, Some(option)) => format!(
            "Answer {to}… (option {} is chosen; add a note if you like)",
            option.number
        ),
        (ReplyIs::Answer | ReplyIs::MayAnswer, _) => format!("Answer {to}…"),
        (ReplyIs::Reply | ReplyIs::After(_), _) => format!("Reply to {to}…"),
    }
}

/// What its button says.
pub fn sends(is: ReplyIs) -> &'static str {
    match is {
        ReplyIs::Answer | ReplyIs::MayAnswer => "Answer",
        ReplyIs::Reply | ReplyIs::After(_) => "Reply",
    }
}

/// `text` on one line.
pub fn on_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The subject to show over the body of `message`, in which an agent asks its question. Nothing when it says no more than
/// that of the `safehouse`, which is over all of its messages.
pub fn subject_over<'m>(message: &'m Message, safehouse: &MailText) -> Option<&'m str> {
    let subject = message.subject.as_ref()?.as_str().trim();
    let is_new = !subject.is_empty() && without_re(subject) != without_re(safehouse.as_str());
    is_new.then_some(subject)
}

fn without_re(subject: &str) -> &str {
    let mut subject = subject.trim();
    while let Some((re, rest)) = subject.split_once(':')
        && re.eq_ignore_ascii_case("re")
    {
        subject = rest.trim_start();
    }
    subject
}

/// What the last line of a list says of the safehouses that it does not have.
pub fn older(older: Older) -> Option<&'static str> {
    match older {
        Older::None => None,
        Older::NotListed => Some("There are older safehouses, which are not listed."),
        Older::NotKnown => Some("These are the newest. Older safehouses may not be listed."),
    }
}

/// What the place says while the stream of my mailbox is not live, and how old the mail is, or nothing while it is. A
/// daemon that has no mail at all is said by the list itself.
pub fn notice(connection: Connection, as_of: Option<&str>) -> Option<String> {
    let why = match connection {
        Connection::Live | Connection::NotServed | Connection::NotKnown => return None,
        Connection::Connecting => "Connecting to the daemon.",
        Connection::NoDaemon => {
            "The daemon cannot be asked for your mail now. What came or was answered since is not shown."
        }
    };
    Some(match as_of {
        Some(as_of) => format!("{why} Your mail is as of {as_of}."),
        None => why.to_owned(),
    })
}

/// A moment in a list at `now`: its time today, its day of the week in the last six days, and its date before that.
pub fn when(at: Timestamp, now: Timestamp, zone: FixedOffset) -> String {
    let format = match days_ago(at, now, zone) {
        ..=0 => "%H:%M",
        1..=6 => "%a",
        _ => "%-d %b",
    };
    at.with_timezone(&zone).format(format).to_string()
}

/// The day of a message, which stands over the first one of it.
pub fn day(at: Timestamp, now: Timestamp, zone: FixedOffset) -> String {
    match days_ago(at, now, zone) {
        ..=0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        _ => at.with_timezone(&zone).format("%a %-d %b").to_string(),
    }
}

pub fn time(at: Timestamp, zone: FixedOffset) -> String {
    at.with_timezone(&zone).format("%H:%M").to_string()
}

fn days_ago(at: Timestamp, now: Timestamp, zone: FixedOffset) -> i64 {
    let day = |moment: Timestamp| moment.with_timezone(&zone).date_naive();
    (day(now) - day(at)).num_days()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(moment: &str) -> Timestamp {
        moment.parse().unwrap()
    }

    #[test]
    fn a_moment_is_written_by_how_many_days_ago_it_was_in_the_zone_of_the_window() {
        let now = at("2026-12-10T09:00:00Z");
        let utc = FixedOffset::east_opt(0).unwrap();
        let of = |moment| (when(at(moment), now, utc), day(at(moment), now, utc));
        let said = |when: &str, day: &str| (when.to_owned(), day.to_owned());

        assert_eq!(of("2026-12-10T08:04:00Z"), said("08:04", "Today"));
        assert_eq!(of("2026-12-09T23:59:00Z"), said("Wed", "Yesterday"));
        assert_eq!(of("2026-12-04T08:00:00Z"), said("Fri", "Fri 4 Dec"));
        assert_eq!(of("2026-12-03T08:00:00Z"), said("3 Dec", "Thu 3 Dec"));

        let two_hours_east = FixedOffset::east_opt(2 * 60 * 60).unwrap();
        let late = at("2026-12-09T23:00:00Z");
        assert_eq!(when(late, now, two_hours_east), "01:00");
    }

    #[test]
    fn a_message_says_its_subject_unless_the_safehouse_does() {
        let now = at("2026-12-10T09:00:00Z");
        let safehouse = "sh-7f3a9c-813".parse().unwrap();
        let listed = crate::fixtures::messages_at(&safehouse, now).unwrap();
        let mut message = listed.messages[0].message.clone().unwrap();
        let mut over = |subject: Option<&str>| {
            message.subject = subject.map(MailText::new);
            let says = subject_over(&message, &MailText::new("Offsets: which order?"));
            says.map(str::to_owned)
        };

        assert_eq!(over(Some("Which one?")).as_deref(), Some("Which one?"));
        assert_eq!(over(Some("Offsets: which order?")), None);
        assert_eq!(over(Some("Re: RE: Offsets: which order?")), None);
        assert_eq!(over(Some(" ")), None);
        assert_eq!(over(None), None);
    }

    #[test]
    fn mail_that_may_be_old_says_so_and_since_when() {
        assert_eq!(notice(Connection::Live, Some("09:00")), None);
        let old = notice(Connection::NoDaemon, Some("09:00")).unwrap();
        assert!(old.ends_with("Your mail is as of 09:00."), "{old}");
        assert!(notice(Connection::Connecting, None).is_some());
    }
}
