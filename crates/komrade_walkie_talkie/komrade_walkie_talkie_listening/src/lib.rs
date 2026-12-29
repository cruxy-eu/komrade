//! Going through the messages of a scope as they are sent, sans-IO: for the CLI and for komrade HQ, which carry out what a
//! [`Listening`] hands out over a client of their own.
//!
//! What was shown last is a position, and everything after it is asked for. So it makes no difference why something was
//! not heard: it was sent before the stream opened, the stream fell behind, or the daemon was not there.

use komrade_walkie_talkie_api::{
    Address, KeptMessage, ListMessages, ListedMessages, MessagesOf, Scope, Since,
};

/// How many messages are asked for at once.
const AT_ONCE: usize = 100;

/// Whoever listens to a scope, and how far they are.
///
/// It hands out a [`Step`] at a time to be carried out in order. A [`Step::Ask`] is the last one, and its answer is the
/// next thing that is [heard](Self::handle).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listening {
    scope: Scope,
    address: Option<Address>,
    /// The position of the message that was shown last, or after which it started.
    shown: u64,
    contact: Contact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Contact {
    There,
    Lost,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// Where the newest message is as a new stream opens: later than all that was heard before.
    Opened(Option<u64>),
    /// The same from a stream that is open already, for each message and when it fell behind. An answer may have had later
    /// messages since.
    Newest(Option<u64>),
    /// The answer to a [`Step::Ask`].
    Messages(Box<ListedMessages>),
    /// The stream ended, or an answer did not come. The next thing to hear is that a new stream opened.
    Lost { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Show(Box<KeptMessage>),
    Say(Notice),
    Ask(ListMessages),
}

/// What there is to say next to the messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// What is sent from now on is shown once the daemon is heard again. It is said once until then.
    Lost {
        reason: String,
    },
    /// The daemon is heard again, and this many messages came meanwhile.
    Back {
        came: usize,
    },
    /// The daemon has fewer messages than were shown: its archive is one of before. What it had more is not known.
    Older,
    Renamed {
        from: Address,
        to: Address,
    },
}

impl Listening {
    /// Starts with the messages in `first`.
    pub fn start(first: ListedMessages) -> (Self, Vec<Step>) {
        let mut listening = Self {
            scope: first.scope.clone(),
            address: first.address.clone(),
            shown: first.after,
            contact: Contact::There,
        };
        let steps = listening.handle(Heard::Messages(Box::new(first)));
        (listening, steps)
    }

    /// What to follow.
    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    pub fn handle(&mut self, heard: Heard) -> Vec<Step> {
        match heard {
            Heard::Opened(newest) => self.opened(newest.unwrap_or(0)),
            Heard::Newest(newest) if newest > Some(self.shown) => vec![self.ask()],
            Heard::Newest(_) => Vec::new(),
            Heard::Messages(messages) => self.messages(*messages),
            Heard::Lost { reason } => match std::mem::replace(&mut self.contact, Contact::Lost) {
                Contact::There => vec![Step::Say(Notice::Lost { reason })],
                Contact::Lost => Vec::new(),
            },
        }
    }

    fn opened(&mut self, newest: u64) -> Vec<Step> {
        if newest > self.shown {
            return vec![self.ask()];
        }
        let mut steps = self.back(0);
        steps.extend(self.older(newest));
        steps
    }

    fn messages(&mut self, listed: ListedMessages) -> Vec<Step> {
        let mut steps = self.back(listed.messages.len() + listed.left);
        if let Some(older) = self.older(listed.newest.unwrap_or(0)) {
            steps.push(older);
            return steps;
        }
        // Nobody knows what they are called when it is missing.
        if let Some(now) = listed.address
            && let Some(before) = self.address.replace(now.clone())
            && before != now
        {
            let renamed = Notice::Renamed {
                from: before,
                to: now,
            };
            steps.push(Step::Say(renamed));
        }
        for message in listed.messages {
            if message.position > self.shown {
                self.shown = message.position;
                steps.push(Step::Show(Box::new(message)));
            }
        }
        if listed.left > 0 {
            steps.push(self.ask());
        }
        steps
    }

    fn ask(&self) -> Step {
        Step::Ask(ListMessages {
            of: MessagesOf::Scope(self.scope.clone()),
            since: Since::After(self.shown),
            most: AT_ONCE,
        })
    }

    fn back(&mut self, came: usize) -> Vec<Step> {
        match std::mem::replace(&mut self.contact, Contact::There) {
            Contact::Lost => vec![Step::Say(Notice::Back { came })],
            Contact::There => Vec::new(),
        }
    }

    /// Goes on from `newest` when it is before what was shown: no message is ever taken away.
    fn older(&mut self, newest: u64) -> Option<Step> {
        if newest >= self.shown {
            return None;
        }
        self.shown = newest;
        Some(Step::Say(Notice::Older))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "claude@kp/api";

    /// Messages that cannot be read, which are shown as any other.
    fn listed(after: u64, positions: &[u64], left: usize, newest: Option<u64>) -> ListedMessages {
        let messages = positions.iter().map(|position| KeptMessage {
            position: *position,
            message: None,
        });
        ListedMessages {
            scope: Scope::Session {
                id: "a1b2c3d4".into(),
            },
            address: Some(NAME.parse().unwrap()),
            after,
            messages: messages.collect(),
            left,
            newest,
        }
    }

    fn answered(after: u64, positions: &[u64], left: usize, newest: Option<u64>) -> Heard {
        Heard::Messages(Box::new(listed(after, positions, left, newest)))
    }

    fn started_after(position: u64) -> Listening {
        let newest = (position > 0).then_some(position);
        let (listening, steps) = Listening::start(listed(position, &[], 0, newest));
        assert_eq!(steps, []);
        listening
    }

    fn shows(position: u64) -> Step {
        Step::Show(Box::new(KeptMessage {
            position,
            message: None,
        }))
    }

    fn asks_after(position: u64) -> Step {
        Step::Ask(ListMessages {
            of: MessagesOf::Scope(listed(0, &[], 0, None).scope),
            since: Since::After(position),
            most: AT_ONCE,
        })
    }

    fn lost() -> Heard {
        Heard::Lost {
            reason: "it stopped".to_owned(),
        }
    }

    #[test]
    fn it_goes_on_from_the_message_that_was_shown_last() {
        let (mut listening, steps) = Listening::start(listed(3, &[5, 9], 0, Some(9)));
        assert_eq!(steps, [shows(5), shows(9)]);

        // One was sent before the stream opened.
        assert_eq!(listening.handle(Heard::Opened(Some(12))), [asks_after(9)]);
        let came = answered(9, &[12, 13], 0, Some(13));
        assert_eq!(listening.handle(came), [shows(12), shows(13)]);

        // The stream says so of one that was asked for already.
        assert_eq!(listening.handle(Heard::Newest(Some(13))), []);
        assert_eq!(listening.handle(Heard::Newest(Some(20))), [asks_after(13)]);
    }

    #[test]
    fn a_burst_is_shown_once_though_the_stream_says_each_of_it_later() {
        let mut listening = started_after(11);

        assert_eq!(listening.handle(Heard::Newest(Some(12))), [asks_after(11)]);
        let came = answered(11, &[12, 13, 14], 0, Some(14));
        assert_eq!(listening.handle(came), [shows(12), shows(13), shows(14)]);

        for late in [13, 14] {
            assert_eq!(listening.handle(Heard::Newest(Some(late))), []);
        }
        assert_eq!(listening.handle(Heard::Newest(Some(15))), [asks_after(14)]);
    }

    #[test]
    fn the_first_message_ever_is_shown() {
        let mut listening = started_after(0);

        assert_eq!(listening.handle(Heard::Opened(None)), []);
        assert_eq!(listening.handle(Heard::Newest(Some(1))), [asks_after(0)]);
        let came = answered(0, &[1], 0, Some(1));
        assert_eq!(listening.handle(came), [shows(1)]);
    }

    #[test]
    fn what_does_not_come_at_once_is_asked_for_until_all_of_it_was_shown() {
        let (mut listening, steps) = Listening::start(listed(0, &[1, 2], 3, Some(5)));
        assert_eq!(steps, [shows(1), shows(2), asks_after(2)]);

        let next = listening.handle(answered(2, &[3, 4], 1, Some(5)));
        assert_eq!(next, [shows(3), shows(4), asks_after(4)]);
        let last = listening.handle(answered(4, &[5], 0, Some(5)));
        assert_eq!(last, [shows(5)]);
    }

    #[test]
    fn a_daemon_that_was_away_is_asked_for_what_came_meanwhile() {
        let mut listening = started_after(9);

        let said = listening.handle(lost());
        let again = listening.handle(lost());
        let back = listening.handle(Heard::Opened(Some(12)));
        // It goes away again before it answers.
        let away = listening.handle(lost());
        let back_again = listening.handle(Heard::Opened(Some(12)));
        let came = listening.handle(answered(9, &[10], 2, Some(12)));

        let reason = "it stopped".to_owned();
        assert_eq!(said, [Step::Say(Notice::Lost { reason })]);
        assert_eq!((again, away), (vec![], vec![]), "it is said once");
        assert_eq!(
            (back, back_again),
            (vec![asks_after(9)], vec![asks_after(9)])
        );
        let back = Step::Say(Notice::Back { came: 3 });
        assert_eq!(came, [back, shows(10), asks_after(10)]);
    }

    #[test]
    fn a_daemon_that_is_back_with_nothing_new_is_said_to_be() {
        let mut listening = started_after(9);
        listening.handle(lost());

        let back = listening.handle(Heard::Opened(Some(9)));

        assert_eq!(back, [Step::Say(Notice::Back { came: 0 })]);
        assert_eq!(listening.handle(Heard::Newest(Some(9))), []);
    }

    #[test]
    fn an_archive_of_before_is_said_and_listened_to_from_its_end() {
        let mut listening = started_after(9);
        listening.handle(lost());

        let back = listening.handle(Heard::Opened(Some(4)));

        let steps = [Notice::Back { came: 0 }, Notice::Older].map(Step::Say);
        assert_eq!(back, steps);
        assert_eq!(listening.handle(Heard::Newest(Some(5))), [asks_after(4)]);
        // It became so between the stream and the answer.
        let answer = listening.handle(answered(4, &[], 0, None));
        assert_eq!(answer, [Step::Say(Notice::Older)]);
        assert_eq!(listening.handle(Heard::Newest(Some(1))), [asks_after(0)]);
    }

    #[test]
    fn a_new_name_is_said_before_the_message_that_came_with_it() {
        let mut listening = started_after(1);
        let to: Address = "worker@kp/api".parse().unwrap();
        let called = |address: Option<&Address>, position| {
            Heard::Messages(Box::new(ListedMessages {
                address: address.cloned(),
                ..listed(position - 1, &[position], 0, Some(position))
            }))
        };

        let renamed = listening.handle(called(Some(&to), 2));
        let not_known = listening.handle(called(None, 3));
        let same = listening.handle(called(Some(&to), 4));

        let from = NAME.parse().unwrap();
        let notice = Step::Say(Notice::Renamed { from, to });
        assert_eq!(renamed, [notice, shows(2)]);
        assert_eq!(not_known, [shows(3)]);
        assert_eq!(same, [shows(4)]);
    }
}
