//! What the window says of the mail, in words.

use komrade_hq_shell::{Connection, Timestamp, Toast, ToastSubject, ToastTone, Zone, words};
use komrade_kernel::SafehouseId;
use komrade_walkie_talkie_api::{Kind, MailText, Message};

use crate::list::Filter;
use crate::view::{Empty, Older, Writing};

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
        Empty::NothingUnread => ("Nothing is unread.", ""),
        Empty::NotFound => ("No safehouse has these words.", "esc ends the search"),
    }
}

/// What stands next to a message for its type. A note has nothing, because most are one.
pub fn kind(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Note => None,
        Kind::Escalation => Some("escalation"),
        // The daemon is newer than this window, and its text is there all the same.
        Kind::Unknown => Some("message"),
    }
}

/// What begins a reply to a message, and what sends it.
pub const BEGINS: &str = "Reply";

/// What copies what was sent or may be, and what drops it.
pub const COPY: &str = "Copy";
pub const LET_GO: &str = "Let go of it";

/// What is said over the field, before I send: that it replies to the message of `name` that is about `title`.
pub fn goes_to(name: &str, title: Option<&str>) -> String {
    match title {
        Some(title) => format!("Reply to {name}: {title}"),
        None => format!("Reply to {name}"),
    }
}

/// What is over a reply to the message that is about `title`.
pub fn replies_to(title: &str) -> String {
    format!("Replies to: {title}")
}

/// What stands in place of the field while there is no message that it is for.
pub fn no_field(writing: Writing) -> &'static str {
    match writing {
        Writing::Open => "Click “Reply” at a message to write to it",
        Writing::ReadOnly => "You have no part in this safehouse. You can read it.",
        Writing::NotKnown => "Your mail is not known now, so you can only read this.",
    }
}

/// Why a safehouse that I went to does not open.
pub const NOT_THERE: &str = "The daemon does not have it.";
pub const UNREADABLE: &str = "The daemon cannot read it.";

pub fn not_opened(safehouse: &SafehouseId, reason: String) -> Toast {
    Toast {
        about: ToastSubject::new(format!("safehouse:{safehouse}")),
        tone: ToastTone::Warning,
        title: format!("`{safehouse}` was not opened"),
        reason,
        button: None,
    }
}

/// What is said under something that I wrote to a message and did not send.
pub const NOT_SENT_YET: &str = "Not sent yet";

/// What the field of a reply to `name` says while I wrote nothing.
pub fn invites(name: &str) -> String {
    format!("Reply to {name}…")
}

/// `text` on one line.
pub fn on_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The subject to show over the body of `message`, in which an agent may ask something. Nothing when it says no more than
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
            "The daemon cannot be asked for your mail now. What came since is not shown."
        }
        Connection::TooLarge => {
            "The daemon says more of your mail at once than this app takes. What came since is not shown."
        }
    };
    Some(match as_of {
        Some(as_of) => format!("{why} Your mail is as of {as_of}."),
        None => why.to_owned(),
    })
}

/// A moment in a list at `now`: its time today, its day of the week in the last six days, and its date before that.
pub fn when(at: Timestamp, now: Timestamp, zone: Zone) -> String {
    let format = match zone.days_ago(at, now) {
        ..=0 => "%H:%M",
        1..=6 => "%a",
        _ => "%-d %b",
    };
    zone.at(at).format(format).to_string()
}

/// The day of a message, which stands over the first one of it.
pub fn day(at: Timestamp, now: Timestamp, zone: Zone) -> String {
    words::day(at, now, zone, |_| {
        zone.at(at).format("%a %-d %b").to_string()
    })
}

pub fn time(at: Timestamp, zone: Zone) -> String {
    zone.at(at).format("%H:%M").to_string()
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
        let utc = Zone::new(|_| chrono::FixedOffset::east_opt(0).unwrap());
        let of = |moment| (when(at(moment), now, utc), day(at(moment), now, utc));
        let said = |when: &str, day: &str| (when.to_owned(), day.to_owned());

        assert_eq!(of("2026-12-10T08:04:00Z"), said("08:04", "Today"));
        assert_eq!(of("2026-12-09T23:59:00Z"), said("Wed", "Yesterday"));
        assert_eq!(of("2026-12-04T08:00:00Z"), said("Fri", "Fri 4 Dec"));
        assert_eq!(of("2026-12-03T08:00:00Z"), said("3 Dec", "Thu 3 Dec"));

        let two_hours_east = Zone::new(|_| chrono::FixedOffset::east_opt(2 * 60 * 60).unwrap());
        let late = at("2026-12-09T23:00:00Z");
        assert_eq!(when(late, now, two_hours_east), "01:00");
    }

    #[test]
    fn mail_from_before_the_clocks_changed_has_the_time_and_the_day_of_then() {
        let brussels = Zone::new(|moment| {
            let is_summer = moment < "2026-10-25T01:00:00Z".parse::<Timestamp>().unwrap();
            chrono::FixedOffset::east_opt(if is_summer { 7200 } else { 3600 }).unwrap()
        });
        let now = at("2026-10-26T09:00:00Z");
        assert_eq!(time(at("2026-10-24T12:00:00Z"), brussels), "14:00");
        let after_midnight = at("2026-10-24T22:30:00Z");
        assert_eq!(day(after_midnight, now, brussels), "Yesterday");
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
    fn an_escalation_has_a_tag_and_a_note_has_none() {
        assert_eq!(kind(Kind::Escalation), Some("escalation"));
        assert_eq!(kind(Kind::Note), None);
    }

    #[test]
    fn mail_that_may_be_old_says_so_and_since_when() {
        assert_eq!(notice(Connection::Live, Some("09:00")), None);
        let old = notice(Connection::NoDaemon, Some("09:00")).unwrap();
        assert!(old.ends_with("Your mail is as of 09:00."), "{old}");
        assert!(notice(Connection::Connecting, None).is_some());
    }
}
