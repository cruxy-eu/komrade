//! The safehouse that is open: its messages, and when I am said to have read them.

mod common;

use std::collections::BTreeSet;

use common::{
    API, DOCS, Mail, ended, id, in_safehouse, listed, mine, newest, of_workspace, opened,
    safehouse, waiting, workspace,
};
use komrade_hq_mail::{Attention, Contact, MailCommand, MailEvent, MailInput, NoAnswer, Shown};
use komrade_walkie_talkie_api::{
    KeptMessage, ListMessages, ListedMessages, Mark, MarkAs, MessagesOf, Since,
};

/// Two unread safehouses, of which the newer one is selected by itself.
fn two() -> Mail {
    let mut mail = Mail::with(mine(
        &[safehouse(1, API, 1), safehouse(3, DOCS, 2)],
        &[waiting(3)],
    ));
    mail.shows(Shown::Place);
    mail
}

/// The same, with the messages at 3 and 5 of the newer one there.
fn open() -> Mail {
    let mut mail = two();
    assert_eq!(mail.said(in_safehouse(3), opened(Some(5))), [asks(0)]);
    assert_eq!(mail.takes(answers(0, &[3, 5], 5)), []);
    mail
}

fn choose(number: u64) -> MailCommand {
    MailCommand::Choose {
        safehouse: id(number),
    }
}

fn asks(after: u64) -> MailEvent {
    MailEvent::MessagesAsked {
        safehouse: id(3),
        list: ListMessages {
            of: MessagesOf::Scope(in_safehouse(3)),
            since: Since::After(after),
            most: 100,
        },
    }
}

/// Messages that the daemon cannot read, which are shown as any other.
fn answers(after: u64, positions: &[u64], newest: u64) -> MailInput {
    let messages = positions.iter().map(|position| KeptMessage {
        position: *position,
        message: None,
    });
    MailInput::Messages {
        safehouse: id(3),
        answer: Ok(ListedMessages {
            scope: in_safehouse(3),
            address: None,
            after,
            messages: messages.collect(),
            left: 0,
            newest: Some(newest),
        }),
    }
}

fn marks(up_to: u64) -> MailEvent {
    MailEvent::MarkAsked(Mark {
        safehouse: id(3),
        up_to,
        r#as: MarkAs::Read,
    })
}

fn marked(answer: Result<(), NoAnswer>) -> MailInput {
    MailInput::Marked {
        safehouse: id(3),
        answer,
    }
}

fn not_now() -> NoAnswer {
    NoAnswer::NotNow {
        reason: "it is busy".to_owned(),
    }
}

fn shown(mail: &Mail) -> Vec<u64> {
    let messages = mail.open().messages.iter();
    messages.map(|it| it.position).collect()
}

fn lost(reason: &str) -> Contact {
    Contact::Lost {
        reason: reason.to_owned(),
    }
}

#[test]
fn the_selected_safehouse_is_followed_and_shows_its_messages_as_they_come() {
    let mut mail = two();
    assert_eq!(mail.follows, BTreeSet::from([in_safehouse(3)]));
    assert_eq!(mail.open().contact, Contact::Connecting);
    assert_eq!(mail.open().subject.as_str(), "Subject 3");
    assert_eq!(mail.open().waits.len(), 1);

    assert_eq!(mail.said(in_safehouse(3), opened(Some(5))), [asks(0)]);
    assert_eq!(mail.takes(answers(0, &[3, 5], 5)), []);
    assert_eq!(mail.open().contact, Contact::Live);
    assert_eq!(shown(&mail), [3, 5]);

    assert_eq!(mail.said(in_safehouse(3), newest(8)), [asks(5)]);
    assert_eq!(
        mail.said(in_safehouse(3), newest(9)),
        [],
        "the answer may have it"
    );
    assert_eq!(mail.takes(answers(5, &[8], 8)), [asks(8)], "it has not");
    assert_eq!(mail.takes(answers(8, &[9], 9)), []);
    assert_eq!(shown(&mail), [3, 5, 8, 9]);
}

#[test]
fn a_safehouse_that_i_only_pass_is_not_followed_and_not_read() {
    let mut mail = open();

    mail.does(MailCommand::Next);
    assert_eq!(mail.selected(), Some(id(1)));
    assert_eq!(mail.follows, BTreeSet::new());
    let passed = mail.does(MailCommand::Previous);
    assert_eq!(passed, []);

    mail.wakes();
    assert_eq!(mail.follows, BTreeSet::from([in_safehouse(3)]));
    mail.said(in_safehouse(3), opened(Some(5)));
    let read = mail.takes(answers(0, &[3, 5], 5));
    assert_eq!(read, [marks(5)], "I rested there");
}

#[test]
fn what_i_chose_is_read_up_to_the_last_message_that_is_shown() {
    let mut mail = open();

    assert_eq!(mail.does(choose(3)), [marks(5)]);
    // Another one comes before the daemon answers.
    assert_eq!(mail.said(in_safehouse(3), newest(8)), [asks(5)]);
    assert_eq!(mail.takes(marked(Ok(()))), [], "it is not shown yet");
    assert_eq!(mail.takes(answers(5, &[8], 8)), [marks(8)]);
    mail.takes(marked(Ok(())));

    mail.mine_is(mine(
        &[safehouse(1, API, 1), safehouse(3, DOCS, 0)],
        &[waiting(3)],
    ));
    assert_eq!(mail.does(MailCommand::OpenSelected), []);
}

#[test]
fn my_mailbox_may_say_later_than_the_messages_that_something_is_unread() {
    let mut mail = open();
    mail.mine_is(mine(&[safehouse(3, DOCS, 0)], &[]));
    assert_eq!(mail.does(choose(3)), []);
    mail.said(in_safehouse(3), newest(8));
    assert_eq!(mail.takes(answers(5, &[8], 8)), []);

    let said = mail.mine_is(mine(&[safehouse(3, DOCS, 1)], &[]));

    assert_eq!(said, [marks(8)]);
}

#[test]
fn nothing_is_read_in_a_window_that_i_do_not_look_at_or_that_shows_something_else() {
    let mut mail = open();

    mail.takes(MailInput::Window(Attention::Behind));
    assert_eq!(mail.does(choose(3)), []);
    mail.takes(MailInput::InSight(None));
    assert_eq!(mail.takes(MailInput::Window(Attention::InFront)), []);
    assert_eq!(mail.state.view().open, None);
    assert_eq!(mail.shows(Shown::Place), [marks(5)]);
}

#[test]
fn a_mark_that_failed_is_tried_again_and_a_refused_one_is_not() {
    let mut mail = open();
    mail.does(choose(3));

    assert_eq!(mail.takes(marked(Err(not_now()))), []);
    assert_eq!(mail.does(choose(3)), [], "not at once");
    assert_eq!(mail.wakes(), [marks(5)]);

    let refused = NoAnswer::Refused {
        reason: "the mailbox is damaged".to_owned(),
    };
    assert_eq!(mail.takes(marked(Err(refused))), []);
    assert_eq!(mail.state.wakes_at(), None);
    assert_eq!(mail.does(choose(3)), []);
}

#[test]
fn a_daemon_that_is_away_leaves_what_is_shown_and_is_asked_for_the_rest() {
    let mut mail = open();

    mail.said(in_safehouse(3), ended());
    assert_eq!(mail.open().contact, lost("it stopped"));
    assert_eq!(shown(&mail), [3, 5]);

    assert_eq!(mail.said(in_safehouse(3), opened(Some(8))), [asks(5)]);
    mail.takes(answers(5, &[8], 8));
    assert_eq!(mail.open().contact, Contact::Live);
    assert_eq!(shown(&mail), [3, 5, 8]);
}

#[test]
fn messages_that_did_not_come_are_asked_for_again() {
    let mut mail = two();
    let failed = || MailInput::Messages {
        safehouse: id(3),
        answer: Err(not_now()),
    };
    mail.said(in_safehouse(3), opened(Some(5)));

    mail.takes(failed());
    assert_eq!(mail.open().contact, lost("it is busy"));
    assert_eq!(mail.wakes(), [asks(0)], "the first ones");
    mail.takes(answers(0, &[3, 5], 5));
    mail.said(in_safehouse(3), newest(8));
    mail.takes(failed());
    assert_eq!(mail.wakes(), [asks(5)]);
    mail.takes(answers(5, &[8], 8));

    assert_eq!(mail.open().contact, Contact::Live);
    assert_eq!(shown(&mail), [3, 5, 8]);
}

/// The answer to a question of before says nothing of what was asked since.
#[test]
fn an_answer_that_nobody_waits_for_shows_nothing() {
    let mut mail = open();
    assert_eq!(mail.takes(answers(0, &[3, 5], 5)), []);
    mail.said(in_safehouse(3), newest(8));

    assert_eq!(mail.takes(answers(7, &[8], 8)), []);

    assert_eq!(shown(&mail), [3, 5]);
    mail.takes(answers(5, &[6, 8], 8));
    assert_eq!(shown(&mail), [3, 5, 6, 8]);
}

#[test]
fn an_archive_of_before_has_the_safehouse_read_from_its_start() {
    let mut mail = open();
    mail.does(choose(3));
    mail.takes(marked(Ok(())));
    mail.said(in_safehouse(3), ended());

    assert_eq!(mail.said(in_safehouse(3), opened(Some(3))), [asks(0)]);
    assert!(mail.open().messages.is_empty());
    assert_eq!(mail.takes(answers(0, &[3], 3)), [marks(3)]);
    assert_eq!(shown(&mail), [3]);
}

#[test]
fn the_place_and_a_tab_are_each_at_a_safehouse_of_their_own() {
    let mut mail = open();
    mail.shows(Shown::Workspace(workspace()));
    mail.said(of_workspace(), opened(Some(5)));
    mail.takes(MailInput::Listed {
        workspace: workspace(),
        answer: Ok(listed(&[safehouse(1, API, 0)])),
    });
    assert_eq!(
        mail.follows,
        BTreeSet::from([of_workspace(), in_safehouse(1)])
    );
    assert_eq!(mail.open().id, id(1));

    mail.shows(Shown::Place);

    assert_eq!(mail.follows, BTreeSet::from([in_safehouse(3)]));
    assert_eq!(shown(&mail), [3, 5], "they were kept");
}
