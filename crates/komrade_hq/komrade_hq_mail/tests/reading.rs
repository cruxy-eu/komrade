//! The safehouse that is open: its messages, and when I am said to have read them.

mod common;

use std::collections::BTreeSet;

use common::{
    API, At, DOCS, Mail, ended, id, in_safehouse, listed, mine, newest, of_workspace, opened,
    safehouse, waiting, workspace,
};
use komrade_hq_mail::{
    Contact, MailCommand, MailEvent, MailInput, NoAnswer, OpensAt, Shown, fixtures,
};
use komrade_hq_shell::Attention;
use komrade_walkie_talkie_api::{
    KeptMessage, ListMessages, ListedMessages, ListedSafehouse, Mark, MarkAs, MessagesOf, MyMail,
    Scope, Since, ToMark,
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
    assert_eq!(
        mail.said(in_safehouse(3), opened(Some(5))),
        [asks(&mail, 0)]
    );
    assert_eq!(mail.takes(answers(&mail, 0, &[3, 5], 5)), []);
    mail
}

fn choose(number: u64) -> MailCommand {
    MailCommand::Choose {
        safehouse: id(number),
    }
}

/// The last question for messages of 3, which was for those after `after`.
fn asks(mail: &Mail, after: u64) -> MailEvent {
    MailEvent::MessagesAsked {
        question: mail.last_asked(),
        safehouse: id(3),
        list: ListMessages {
            of: MessagesOf::Scope(in_safehouse(3)),
            since: Since::After(after),
            most: 100,
        },
    }
}

/// Messages that the daemon cannot read, which are shown as any other, as the answer to the last question.
fn answers(mail: &Mail, after: u64, positions: &[u64], newest: u64) -> MailInput {
    let messages = positions.iter().map(|position| KeptMessage {
        position: *position,
        message: None,
    });
    MailInput::Messages {
        question: mail.last_asked(),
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

fn marks(mail: &Mail, up_to: u64) -> MailEvent {
    MailEvent::MarkAsked {
        question: mail.last_marked(),
        safehouse: id(3),
        mark: Mark {
            what: ToMark::Safehouse {
                safehouse: id(3),
                up_to,
            },
            r#as: MarkAs::Read,
        },
    }
}

fn marked(mail: &Mail, answer: Result<(), NoAnswer>) -> MailInput {
    MailInput::Marked {
        question: mail.last_marked(),
        safehouse: id(3),
        answer,
    }
}

fn failed(mail: &Mail) -> MailInput {
    MailInput::Messages {
        question: mail.last_asked(),
        safehouse: id(3),
        answer: Err(not_now()),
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

    assert_eq!(
        mail.said(in_safehouse(3), opened(Some(5))),
        [asks(&mail, 0)]
    );
    assert_eq!(mail.takes(answers(&mail, 0, &[3, 5], 5)), []);
    assert_eq!(mail.open().contact, Contact::Live);
    assert_eq!(shown(&mail), [3, 5]);

    assert_eq!(mail.said(in_safehouse(3), newest(8)), [asks(&mail, 5)]);
    assert_eq!(
        mail.said(in_safehouse(3), newest(9)),
        [],
        "the answer may have it"
    );
    assert_eq!(
        mail.takes(answers(&mail, 5, &[8], 8)),
        [asks(&mail, 8)],
        "it has not"
    );
    assert_eq!(mail.takes(answers(&mail, 8, &[9], 9)), []);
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
    let read = mail.takes(answers(&mail, 0, &[3, 5], 5));
    assert_eq!(read, [marks(&mail, 5)], "I rested there");
}

/// The place holds its messages while a key brings me to it in a tab.
#[test]
fn a_safehouse_whose_messages_are_there_is_not_read_when_i_only_pass_it() {
    let mut mail = open();
    mail.shows(Shown::Workspace(workspace()));
    mail.said(of_workspace(), opened(Some(5)));
    mail.takes(MailInput::Listed {
        workspace: workspace(),
        answer: Ok(listed(&[safehouse(1, API, 0), safehouse(3, DOCS, 0)])),
    });
    mail.does(choose(1));

    assert_eq!(mail.does(MailCommand::Previous), []);

    assert_eq!(mail.selected(), Some(id(3)));
    assert_eq!(shown(&mail), [3, 5]);
    assert_eq!(mail.wakes(), [marks(&mail, 5)], "I rested there");
}

#[test]
fn what_i_chose_is_read_up_to_the_last_message_that_is_there() {
    let mut mail = open();

    assert_eq!(mail.does(choose(3)), [marks(&mail, 5)]);
    // Another one comes before the daemon answers.
    assert_eq!(mail.said(in_safehouse(3), newest(8)), [asks(&mail, 5)]);
    assert_eq!(mail.takes(marked(&mail, Ok(()))), [], "it is not shown yet");
    assert_eq!(mail.takes(answers(&mail, 5, &[8], 8)), [marks(&mail, 8)]);
    mail.takes(marked(&mail, Ok(())));

    mail.mine_is(mine(
        &[safehouse(1, API, 1), safehouse(3, DOCS, 0)],
        &[waiting(3)],
    ));
    assert_eq!(mail.does(MailCommand::OpenSelected), []);
}

#[test]
fn what_was_not_on_the_screen_is_not_read() {
    let mut mail = two();
    mail.has_room_for(1, &[]);
    mail.said(in_safehouse(3), opened(Some(5)));
    mail.takes(answers(&mail, 0, &[3, 5], 5));
    assert_eq!(mail.does(choose(3)), [marks(&mail, 3)]);
    mail.takes(marked(&mail, Ok(())));
    mail.mine_is(mine(&[safehouse(3, DOCS, 1)], &[]));

    assert_eq!(mail.does(MailCommand::OpenSelected), []);
    assert_eq!(mail.scrolls_to(At::Top(1)), [marks(&mail, 5)]);
}

/// Its unread message is the third of four.
#[test]
fn a_safehouse_opens_at_the_first_message_that_i_did_not_read_and_stays_there() {
    let now = fixtures::as_of();
    let mut mail = Mail::with(mine(&[], &[]));
    mail.takes(MailInput::Mine(fixtures::mine_at(now)));
    mail.shows(Shown::Place);
    let id = mail.open().id.clone();
    let scope = Scope::Safehouse { id: id.clone() };
    mail.said(scope, opened(Some(821)));
    assert_eq!(mail.open().opens_at, None, "nothing came");

    mail.takes(MailInput::Messages {
        question: mail.last_asked(),
        safehouse: id.clone(),
        answer: Ok(fixtures::messages_at(&id, now).unwrap()),
    });

    assert_eq!(mail.open().opens_at, Some(OpensAt::Unread(2)));

    let newer = ListedMessages {
        messages: vec![KeptMessage {
            position: 830,
            message: None,
        }],
        after: 821,
        ..fixtures::messages_at(&id, now).unwrap()
    };
    let scope = Scope::Safehouse { id: id.clone() };
    mail.said(scope, newest(830));
    mail.takes(MailInput::Messages {
        question: mail.last_asked(),
        safehouse: id,
        answer: Ok(newer),
    });
    assert_eq!(mail.open().messages.len(), 5);
    assert_eq!(mail.open().opens_at, Some(OpensAt::Unread(2)), "it stays");
}

#[test]
fn a_safehouse_opens_at_its_first_message_that_may_be_unread_and_at_its_end_when_i_read_them_all() {
    let opens_at = open().open().opens_at;
    assert_eq!(opens_at, Some(OpensAt::Unread(0)), "none can be read");

    // `Unread`, which the place starts with, does not list it.
    let mut mail = Mail::with(mine(&[safehouse(3, DOCS, 0)], &[]));
    mail.shows(Shown::Place);
    mail.does(choose(3));
    mail.said(in_safehouse(3), opened(Some(5)));
    mail.takes(answers(&mail, 0, &[3, 5], 5));
    assert_eq!(mail.open().opens_at, Some(OpensAt::End));
}

/// The mailbox of before the last messages of the safehouse at 813, of which `unread` were unread then.
fn opens_with_a_mailbox_of_before(unread: usize) -> Option<OpensAt> {
    let now = fixtures::as_of();
    let id = id(813);
    let messages = fixtures::messages_at(&id, now).unwrap();
    let sent_at = |at: usize| messages.messages[at].message.as_ref().unwrap().sent_at;
    let before = ListedSafehouse {
        last_at: sent_at(1),
        ..safehouse(813, DOCS, unread)
    };
    let me = "dev".parse().unwrap();
    let mut mail = Mail::with(MyMail {
        me,
        ..mine(&[before], &[])
    });
    mail.shows(Shown::Place);
    mail.does(choose(813));
    mail.said(in_safehouse(813), opened(messages.newest));
    mail.takes(MailInput::Messages {
        question: mail.last_asked(),
        safehouse: id,
        answer: Ok(messages),
    });
    mail.open().opens_at
}

#[test]
fn a_message_that_my_mailbox_does_not_know_yet_is_unread() {
    assert_eq!(opens_with_a_mailbox_of_before(0), Some(OpensAt::Unread(2)));
}

/// The safehouse at 3, which I read to its end at 5, on a screen for two messages.
fn read_to_its_end() -> Mail {
    let mut mail = open();
    assert_eq!(mail.does(choose(3)), [marks(&mail, 5)]);
    mail.takes(marked(&mail, Ok(())));
    mail.has_room_for(2, &[]);
    mail.scrolls_to(At::End);
    mail
}

/// The mailbox says that so many messages of the safehouse at 3 are unread.
fn unread(mail: &mut Mail, unread: usize) {
    mail.mine_is(mine(&[safehouse(3, DOCS, unread)], &[]));
}

#[test]
fn what_came_while_i_was_elsewhere_starts_at_the_first_new_one_and_is_read_as_i_scroll() {
    let mut mail = read_to_its_end();
    mail.takes(MailInput::InSight(None));
    unread(&mut mail, 5);

    assert_eq!(mail.shows(Shown::Place), []);
    mail.said(in_safehouse(3), opened(Some(12)));
    let came = mail.takes(answers(&mail, 5, &[8, 9, 10, 11, 12], 12));

    assert_eq!(mail.open().goes_on_at, Some(2));
    assert_eq!(came, [marks(&mail, 9)], "two of them are on the screen");
    mail.takes(marked(&mail, Ok(())));
    unread(&mut mail, 3);
    assert_eq!(mail.scrolls_to(At::Top(5)), [marks(&mail, 12)]);
}

#[test]
fn several_that_come_as_the_stream_opens_again_start_at_the_first_of_them() {
    let mut mail = read_to_its_end();
    mail.said(in_safehouse(3), ended());
    unread(&mut mail, 3);

    mail.said(in_safehouse(3), opened(Some(10)));
    let came = mail.takes(answers(&mail, 5, &[8, 9, 10], 10));

    assert_eq!(mail.open().goes_on_at, Some(2));
    assert_eq!(came, [marks(&mail, 9)]);
}

/// The safehouse at 3, which I read to 5, and which was not drawn since its messages came.
fn opened_at_its_end_and_not_drawn() -> Mail {
    let mut mail = Mail::with(mine(&[safehouse(3, DOCS, 0)], &[]));
    mail.shows(Shown::Place);
    mail.does(choose(3));
    mail.has_room_for(2, &[]);
    mail.takes_alone(MailInput::Window(Attention::Behind));
    let scope = in_safehouse(3);
    let said = opened(Some(5));
    mail.takes_alone(MailInput::Scope { scope, said });
    mail.takes_alone(answers(&mail, 0, &[3, 5], 5));
    assert_eq!(mail.open().opens_at, Some(OpensAt::End));
    mail
}

#[test]
fn what_came_before_an_end_was_drawn_starts_at_the_first_new_one() {
    let mut mail = opened_at_its_end_and_not_drawn();
    let scope = in_safehouse(3);
    let said = newest(12);
    mail.takes_alone(MailInput::Scope { scope, said });
    mail.takes_alone(answers(&mail, 5, &[8, 9, 10, 11, 12], 12));

    mail.takes(MailInput::Window(Attention::InFront));

    assert_eq!(mail.open().goes_on_at, Some(2));
    let marks_two = mail.mine_is(mine(&[safehouse(3, DOCS, 5)], &[]));
    assert_eq!(
        marks_two,
        [marks(&mail, 9)],
        "two of them are on the screen"
    );
}

#[test]
fn a_safehouse_that_is_opened_again_has_another_number() {
    let mut mail = open();
    let before = mail.open().opened;
    assert!(before.is_some());
    let search = |words: &str| MailCommand::Search {
        query: words.to_owned(),
    };
    mail.does(search("nothing has these words"));
    assert_eq!(mail.state.view().open, None);
    mail.does(search(""));
    mail.does(choose(3));
    assert_ne!(mail.open().opened, before);
}

#[test]
fn a_message_that_is_taller_than_the_screen_is_read_once_its_end_was_there() {
    let mut mail = read_to_its_end();
    mail.has_room_for(2, &[8]);
    unread(&mut mail, 1);

    mail.said(in_safehouse(3), newest(8));
    let came = mail.takes(answers(&mail, 5, &[8], 8));

    assert_eq!(mail.open().goes_on_at, Some(2));
    assert_eq!(came, [], "its end is below");
    assert_eq!(mail.scrolls_to(At::End), [marks(&mail, 8)]);
}

#[test]
fn messages_go_on_to_each_new_one_only_while_i_am_at_their_end() {
    let mut mail = read_to_its_end();
    mail.said(in_safehouse(3), newest(8));
    mail.takes(answers(&mail, 5, &[8], 8));
    assert_eq!(mail.open().goes_on_at, Some(2));
    mail.said(in_safehouse(3), newest(9));
    mail.takes(answers(&mail, 8, &[9], 9));
    assert_eq!(mail.open().goes_on_at, Some(3));

    mail.scrolls_to(At::Top(0));
    mail.said(in_safehouse(3), newest(10));
    mail.takes(answers(&mail, 9, &[10], 10));
    assert_eq!(mail.open().goes_on_at, Some(3), "I scrolled up");
}

#[test]
fn g_w_goes_to_the_workspace_of_whoever_opened_the_safehouse() {
    let mut mail = open();
    let asked = mail.does(MailCommand::GoToWorkspace);
    let workspace = "gmq/docs".parse().unwrap();
    assert_eq!(asked, [MailEvent::WorkspaceAsked(workspace)]);
}

#[test]
fn my_mailbox_may_say_later_than_the_messages_that_something_is_unread() {
    let mut mail = open();
    mail.mine_is(mine(&[safehouse(3, DOCS, 0)], &[]));
    assert_eq!(mail.does(choose(3)), []);
    mail.said(in_safehouse(3), newest(8));
    assert_eq!(mail.takes(answers(&mail, 5, &[8], 8)), []);

    let said = mail.mine_is(mine(&[safehouse(3, DOCS, 1)], &[]));

    assert_eq!(said, [marks(&mail, 8)]);
}

#[test]
fn nothing_is_read_in_a_window_that_i_do_not_look_at_or_that_shows_something_else() {
    let mut mail = open();

    mail.takes(MailInput::Window(Attention::Behind));
    assert_eq!(mail.does(choose(3)), []);
    mail.takes(MailInput::InSight(None));
    assert_eq!(mail.takes(MailInput::Window(Attention::InFront)), []);
    assert_eq!(mail.state.view().open, None);
    assert_eq!(mail.shows(Shown::Place), [marks(&mail, 5)]);
}

#[test]
fn what_came_behind_another_window_is_read_once_it_was_on_the_screen_in_front() {
    let mut mail = open();
    assert_eq!(mail.does(choose(3)), [marks(&mail, 5)]);
    mail.takes(marked(&mail, Ok(())));

    mail.takes(MailInput::Window(Attention::Behind));
    mail.said(in_safehouse(3), newest(8));
    mail.mine_is(mine(&[safehouse(3, DOCS, 2)], &[]));
    assert_eq!(mail.takes(answers(&mail, 5, &[7, 8], 8)), []);
    assert_eq!(mail.open().window, Attention::Behind);

    mail.has_room_for(1, &[]);
    let marks_the_first = mail.takes(MailInput::Window(Attention::InFront));
    assert_eq!(mail.open().goes_on_at, Some(2));
    assert_eq!(marks_the_first, [marks(&mail, 7)]);
}

#[test]
fn a_mark_that_failed_is_tried_again_and_a_refused_one_is_not() {
    let mut mail = open();
    mail.does(choose(3));

    assert_eq!(mail.takes(marked(&mail, Err(not_now()))), []);
    assert_eq!(mail.does(choose(3)), [], "not at once");
    assert_eq!(mail.wakes(), [marks(&mail, 5)]);

    let refused = NoAnswer::Refused {
        reason: "the mailbox is damaged".to_owned(),
    };
    assert_eq!(mail.takes(marked(&mail, Err(refused))), []);
    assert_eq!(mail.state.wakes_at(), None);
    assert_eq!(mail.does(choose(3)), []);
}

#[test]
fn a_daemon_that_is_away_leaves_what_is_shown_and_is_asked_for_the_rest() {
    let mut mail = open();

    mail.said(in_safehouse(3), ended());
    assert_eq!(mail.open().contact, lost("it stopped"));
    assert_eq!(shown(&mail), [3, 5]);

    assert_eq!(
        mail.said(in_safehouse(3), opened(Some(8))),
        [asks(&mail, 5)]
    );
    mail.takes(answers(&mail, 5, &[8], 8));
    assert_eq!(mail.open().contact, Contact::Live);
    assert_eq!(shown(&mail), [3, 5, 8]);
}

#[test]
fn messages_that_did_not_come_are_asked_for_again() {
    let mut mail = two();
    mail.said(in_safehouse(3), opened(Some(5)));

    mail.takes(failed(&mail));
    assert_eq!(mail.open().contact, lost("it is busy"));
    assert_eq!(mail.wakes(), [asks(&mail, 0)], "the first ones");
    mail.takes(answers(&mail, 0, &[3, 5], 5));
    mail.said(in_safehouse(3), newest(8));
    mail.takes(failed(&mail));
    assert_eq!(mail.wakes(), [asks(&mail, 5)]);
    mail.takes(answers(&mail, 5, &[8], 8));

    assert_eq!(mail.open().contact, Contact::Live);
    assert_eq!(shown(&mail), [3, 5, 8]);
}

/// The answer to a question of before says nothing of what was asked since.
#[test]
fn a_late_answer_or_failure_leaves_the_question_that_was_asked_since() {
    let mut mail = open();
    assert_eq!(mail.takes(answers(&mail, 0, &[3, 5], 5)), [], "it came");
    mail.said(in_safehouse(3), newest(8));
    let (late, late_failure) = (answers(&mail, 5, &[6], 8), failed(&mail));

    mail.said(in_safehouse(3), ended());
    assert_eq!(
        mail.said(in_safehouse(3), opened(Some(8))),
        [asks(&mail, 5)]
    );
    assert_eq!(mail.takes(late), []);
    assert_eq!(mail.takes(late_failure), []);

    assert_eq!(shown(&mail), [3, 5]);
    assert_eq!(mail.state.wakes_at(), None, "nothing failed");
    mail.takes(answers(&mail, 5, &[6, 8], 8));
    assert_eq!(shown(&mail), [3, 5, 6, 8]);
}

#[test]
fn a_late_answer_to_a_mark_says_nothing_of_the_one_that_was_told_since() {
    let mut mail = open();
    assert_eq!(mail.does(choose(3)), [marks(&mail, 5)]);
    let late = marked(&mail, Ok(()));

    // The archive is one of before, so the safehouse is read from its start.
    mail.said(in_safehouse(3), ended());
    mail.said(in_safehouse(3), opened(Some(3)));
    let read = mail.takes(answers(&mail, 0, &[3], 3));
    assert_eq!(read, [marks(&mail, 3)]);

    mail.takes(late);
    mail.takes(marked(&mail, Err(not_now())));
    assert_eq!(mail.wakes(), [marks(&mail, 3)], "it is told again");
}

#[test]
fn an_archive_of_before_has_the_safehouse_read_from_its_start() {
    let mut mail = open();
    mail.does(choose(3));
    mail.takes(marked(&mail, Ok(())));
    mail.said(in_safehouse(3), ended());

    assert_eq!(
        mail.said(in_safehouse(3), opened(Some(3))),
        [asks(&mail, 0)]
    );
    assert!(mail.open().messages.is_empty());
    assert_eq!(mail.takes(answers(&mail, 0, &[3], 3)), [marks(&mail, 3)]);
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
