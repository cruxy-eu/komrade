//! What I send to a message: which one a key goes to, what I write, and when I am done with it.

mod common;

use common::{Mail, mine, newest};
use komrade_hq_mail::replies::{Outcome, RepliesInput, ReplyCommand, Standing};
use komrade_hq_mail::{
    MailCommand, MailEvent, MailInput, ReplyAt, ReplyTo, ReplyView, Shown, Writing, fixtures,
};
use komrade_hq_shell::Focus;
use komrade_kernel::{MessageId, WorkspaceAddress};
use komrade_walkie_talkie_api::{KeptMessage, ListedMessages, MailText, MyMail, Scope};

/// The newest message to me in the safehouse at 813, in which an agent asks me something.
const TO_ME: u64 = 816;

fn message(number: u64) -> MessageId {
    format!("msg-7f3a9c-{number}").parse().unwrap()
}

/// My mailbox as the fixtures have it.
fn my_mail() -> MyMail {
    match fixtures::mine_at(fixtures::as_of()) {
        komrade_control_api::StreamMessage::Snapshot(snapshot) => snapshot.state,
        _ => unreachable!("it is the first message of a stream"),
    }
}

/// The place, with the messages of the safehouse at `opened_by` there.
fn at(opened_by: u64) -> Mail {
    let mut mail = opens(opened_by, my_mail());
    brings_the_messages(&mut mail, opened_by);
    mail
}

/// The place over `mine`, which waits for the messages of the safehouse at `opened_by`.
fn opens(opened_by: u64, mine: MyMail) -> Mail {
    let mut mail = Mail::with(mine);
    mail.shows(Shown::Place);
    let safehouse = common::id(opened_by);
    mail.does(MailCommand::Show {
        filter: komrade_hq_mail::Filter::All,
    });
    mail.does(MailCommand::Choose { safehouse });
    mail
}

/// What the fixtures have in the safehouse at `opened_by`.
fn messages_of(opened_by: u64) -> ListedMessages {
    fixtures::messages_at(&common::id(opened_by), fixtures::as_of()).unwrap()
}

/// Has the daemon say what is in the safehouse at `opened_by`, which is open.
fn brings_the_messages(mail: &mut Mail, opened_by: u64) {
    brings(mail, opened_by, messages_of(opened_by));
}

fn brings(mail: &mut Mail, opened_by: u64, messages: ListedMessages) {
    let safehouse = common::id(opened_by);
    mail.said(in_safehouse(opened_by), common::opened(messages.newest));
    mail.takes(MailInput::Messages {
        question: mail.last_asked(),
        safehouse,
        answer: Ok(messages),
    });
}

fn in_safehouse(opened_by: u64) -> Scope {
    let id = common::id(opened_by);
    Scope::Safehouse { id }
}

/// The one reply of the open safehouse.
fn reply(mail: &Mail) -> &ReplyView {
    let [reply] = mail.open().replies.as_slice() else {
        panic!("one reply: {:?}", mail.open().replies);
    };
    reply
}

/// What `key` does while the keys are in the mail, and in its field when I write.
fn press(mail: &mut Mail, key: &str) -> Vec<MailEvent> {
    let focus = match mail.state.view().writes() {
        Some(_) => Focus::TextInPlace,
        None => Focus::Tab,
    };
    let command = mail.state.command_for(key, focus);
    mail.does(command.expect("the key runs a command"))
}

fn write(mail: &mut Mail, words: &str) {
    let words = MailText::new(words);
    mail.does(MailCommand::Write { words });
}

fn sends(number: u64) -> MailEvent {
    let message = message(number);
    MailEvent::Reply(ReplyCommand::Send { message })
}

/// What a click on the button of the field does while it is for `number`.
fn clicks_send(mail: &mut Mail, number: u64) -> Vec<MailEvent> {
    let message = message(number);
    mail.does(MailCommand::SendTo { message })
}

#[test]
fn what_i_write_goes_to_the_newest_message_to_me_and_stays_when_i_leave_the_field() {
    let mut mail = at(813);
    assert_eq!(mail.open().replies, []);
    assert_eq!(field_is_for(&mail), Some(message(TO_ME)));
    assert_eq!(press(&mut mail, "m"), [MailEvent::FieldEntered]);
    write(&mut mail, "Not yet");
    assert_eq!(reply(&mail).message, message(TO_ME));
    assert_eq!(reply(&mail).is_at, ReplyAt::Field);
    let in_the_field = mail.state.command_for("j", Focus::TextInPlace);
    assert_eq!(in_the_field, None, "it is text");

    assert_eq!(press(&mut mail, "escape"), [MailEvent::FieldLeft]);
    assert_eq!(reply(&mail).draft.words.as_str(), "Not yet");

    press(&mut mail, "m");
    let sent = press(&mut mail, "enter");
    assert_eq!(sent, [MailEvent::FieldLeft, sends(TO_ME)]);
    assert_eq!(reply(&mail).draft.standing, Standing::Sending);
}

/// ⏎ reads a safehouse in the list, so it sends only while I am at the reply.
#[test]
fn enter_sends_nothing_once_i_left_the_reply() {
    let read = Some(MailCommand::OpenSelected);
    let mut mail = at(813);
    press(&mut mail, "m");
    write(&mut mail, "Not yet");
    press(&mut mail, "escape");
    assert_eq!(mail.state.command_for("enter", Focus::Tab), read);

    press(&mut mail, "m");
    mail.takes(MailInput::KeysLeft);
    assert_eq!(mail.state.command_for("enter", Focus::Tab), read);
    assert_eq!(reply(&mail).draft.words.as_str(), "Not yet");
}

#[test]
fn no_key_replies_to_what_i_wrote_myself() {
    // The last one is mine.
    let mail = at(781);
    assert_eq!(field_is_for(&mail), Some(message(781)));

    let mut only_mine = opens(802, my_mail());
    let mut messages = messages_of(802);
    messages.messages.truncate(1);
    messages.newest = Some(802);
    brings(&mut only_mine, 802, messages);
    assert_eq!(only_mine.open().field, None);
    assert_eq!(only_mine.state.command_for("m", Focus::Tab), None);
    let to_mine = ReplyTo::This(message(802));
    assert_eq!(only_mine.does(MailCommand::Reply(to_mine)), []);
    assert_eq!(only_mine.state.view().writes(), None);
}

/// The next words would go to another one than I read.
#[test]
fn the_field_stays_with_the_message_that_i_write_to_when_another_one_comes() {
    let mut mail = at(813);
    press(&mut mail, "m");
    let mut newer = messages_of(813).messages.pop().unwrap();
    newer.position = 830;
    let said = newer.message.as_mut().unwrap();
    (said.id, said.to) = (message(830), my_mail().me);
    mail.said(in_safehouse(813), newest(830));
    mail.takes(MailInput::Messages {
        question: mail.last_asked(),
        safehouse: common::id(813),
        answer: Ok(ListedMessages {
            after: messages_of(813).newest.unwrap(),
            newest: Some(830),
            messages: vec![newer],
            ..messages_of(813)
        }),
    });
    assert_eq!(field_is_for(&mail), Some(message(TO_ME)));

    press(&mut mail, "escape");

    assert_eq!(field_is_for(&mail), Some(message(830)));
}

/// Has the daemon be back with an older archive, whose messages did not come yet.
fn is_older(mail: &mut Mail) -> Vec<MailEvent> {
    mail.said(in_safehouse(813), common::opened(Some(1)))
}

#[test]
fn the_field_keeps_the_keys_while_the_messages_of_an_older_archive_are_read() {
    let mut mail = at(813);
    press(&mut mail, "m");
    write(&mut mail, "Not");

    let older = is_older(&mut mail);

    assert!(!older.contains(&MailEvent::FieldLeft));
    assert_eq!(mail.open().messages.len(), 0);
    write(&mut mail, "Not yet");
    let writes = mail.state.view().writes().expect("I am still at it");
    assert_eq!(writes.draft.words.as_str(), "Not yet");
    assert_eq!(press(&mut mail, "enter"), [], "nobody sees to what");
    assert_eq!(clicks_send(&mut mail, TO_ME), [], "nor by a click");

    mail.takes(MailInput::Messages {
        question: mail.last_asked(),
        safehouse: common::id(813),
        answer: Ok(messages_of(813)),
    });
    assert_eq!(reply(&mail).is_at, ReplyAt::Field);
    assert_eq!(reply(&mail).draft.words.as_str(), "Not yet");
}

#[test]
fn the_field_goes_once_the_older_archive_does_not_have_its_message() {
    let mut mail = at(813);
    press(&mut mail, "m");
    write(&mut mail, "Not yet");
    is_older(&mut mail);

    let mut before = messages_of(813);
    before.messages.truncate(1);
    before.newest = Some(before.messages[0].position);
    let read = mail.takes(MailInput::Messages {
        question: mail.last_asked(),
        safehouse: common::id(813),
        answer: Ok(before),
    });

    assert!(read.contains(&MailEvent::FieldLeft));
    assert_eq!(mail.state.view().writes(), None);
}

/// The message that the field under the messages is for.
fn field_is_for(mail: &Mail) -> Option<MessageId> {
    let field = mail.open().field.as_ref();
    field.map(|it| it.message.clone())
}

#[test]
fn a_message_that_i_reply_to_is_marked_until_i_leave_it() {
    let mut mail = at(781);
    assert_eq!(field_is_for(&mail), Some(message(781)));
    assert_eq!(mail.open().marked, None);
    press(&mut mail, "m");
    assert_eq!(mail.open().marked, Some(message(781)));
    press(&mut mail, "escape");
    assert_eq!(mail.open().marked, None);
}

/// What I wrote to the other one stays with that one.
#[test]
fn the_field_stays_with_the_message_that_i_write_to_and_then_goes_to_the_newest_to_me() {
    let mut mail = at(813);
    let other = message(815);
    mail.does(MailCommand::Reply(ReplyTo::This(other.clone())));
    write(&mut mail, "Good");
    assert_eq!(field_is_for(&mail), Some(other.clone()));

    press(&mut mail, "escape");

    assert_eq!(field_is_for(&mail), Some(message(TO_ME)));
    let mut replies = mail.open().replies.iter();
    let kept = replies.find(|it| it.message == other).unwrap();
    assert_eq!(kept.draft.words.as_str(), "Good");
}

/// The safehouse at 813 with the keys in the field for the message to me, and what I wrote there, on a screen that has room
/// for one message and is at the last one.
fn scrolled_away() -> Mail {
    let mut mail = at(813);
    press(&mut mail, "m");
    write(&mut mail, "Yes");
    mail.has_room_for(1, &[]);
    mail.scrolls_to(common::At::End);
    mail
}

#[test]
fn nothing_that_i_scrolled_away_is_sent_before_i_see_it_again() {
    let mut by_key = scrolled_away();
    assert_eq!(press(&mut by_key, "enter"), []);
    let brings = by_key.open().brings.as_ref().unwrap();
    assert_eq!(brings.message, message(TO_ME));
    assert!(press(&mut by_key, "enter").contains(&sends(TO_ME)));

    let mut by_click = scrolled_away();
    assert_eq!(clicks_send(&mut by_click, TO_ME), []);
    assert!(clicks_send(&mut by_click, TO_ME).contains(&sends(TO_ME)));
    assert_eq!(clicks_send(&mut by_click, TO_ME), [], "it is on its way");
}

/// Its end is in sight then, and its beginning is not.
#[test]
fn a_message_that_is_taller_than_the_screen_can_be_replied_to_at_its_end() {
    let mut mail = scrolled_away();
    mail.has_room_for(1, &[TO_ME]);
    mail.scrolls_to(common::At::Top(0));
    assert_eq!(press(&mut mail, "enter"), [], "it only comes in sight");

    // The view has its end at the bottom.
    let at_its_end = MailCommand::InView {
        safehouse: common::id(813),
        up_to: Some(TO_ME),
        whole: [TO_ME].into(),
    };
    mail.takes_alone(MailInput::Command(at_its_end));
    let sent = mail.takes_alone(MailInput::Command(MailCommand::Send));
    assert!(sent.contains(&sends(TO_ME)));
}

#[test]
fn a_message_that_i_go_to_reply_to_comes_in_sight_when_it_is_not() {
    let mut mail = at(813);
    press(&mut mail, "m");
    assert_eq!(mail.open().brings, None, "it is there already");

    let mut mail = at(813);
    mail.has_room_for(1, &[]);
    mail.scrolls_to(common::At::End);
    press(&mut mail, "m");
    let brings = mail.open().brings.as_ref().unwrap();
    assert_eq!(brings.message, message(TO_ME));
}

#[test]
fn a_click_on_reply_where_mine_is_on_its_way_scrolls_nowhere() {
    let mut mail = at(813);
    press(&mut mail, "m");
    write(&mut mail, "Yes");
    press(&mut mail, "enter");
    let other = message(815);
    mail.does(MailCommand::Reply(ReplyTo::This(other.clone())));
    mail.has_room_for(1, &[]);
    mail.scrolls_to(common::At::End);

    let on_its_way = ReplyTo::This(message(TO_ME));
    assert_eq!(mail.does(MailCommand::Reply(on_its_way)), []);

    assert_eq!(mail.open().brings, None);
    assert_eq!(field_is_for(&mail), Some(other), "I still write to it");
}

/// The tab of a workspace with `messages` in the safehouse at 817, in which I have no part.
fn between_two_agents(messages: ListedMessages) -> Mail {
    let mut mail = Mail::with(my_mail());
    let workspace: WorkspaceAddress = "platform/0.19/spike".parse().unwrap();
    mail.shows(Shown::Workspace(workspace.clone()));
    let answer = Ok(fixtures::listed_at(&workspace, fixtures::as_of()));
    mail.takes(MailInput::Listed { workspace, answer });
    let safehouse = common::id(817);
    mail.does(MailCommand::Choose { safehouse });
    brings(&mut mail, 817, messages);
    mail
}

#[test]
fn what_may_be_sent_can_be_copied_and_let_go_of() {
    let mut mail = at(813);
    press(&mut mail, "m");
    write(&mut mail, "Yes");
    press(&mut mail, "enter");
    let reason = "it is slow".to_owned();
    let (request, outcome) = (mail.last_request(), Outcome::NotKnown { reason });
    mail.replies_take(RepliesInput::Answered { request, outcome });

    let message = message(TO_ME);
    let copied = mail.does(MailCommand::CopyReply {
        message: message.clone(),
    });
    let text = MailText::new("Yes");
    assert_eq!(copied, [MailEvent::Copied { text }]);
    mail.does(MailCommand::LetGoOfReply { message });
    assert_eq!(mail.open().replies, []);
    let field = mail
        .open()
        .field
        .clone()
        .expect("the field is for it again");
    assert_eq!(field.draft, komrade_hq_mail::replies::Draft::default());
}

#[test]
fn a_reply_that_was_not_sent_is_there_again_with_why() {
    let mut mail = at(813);
    press(&mut mail, "m");
    write(&mut mail, "Yes");
    press(&mut mail, "enter");
    let key = mail.state.command_for("m", Focus::Tab);
    assert_eq!(key, None, "nothing else is to me");

    let reason = "it is full".to_owned();
    let outcome = Outcome::Refused {
        reason: reason.clone(),
    };
    let request = mail.last_request();
    mail.replies_take(RepliesInput::Answered { request, outcome });

    assert_eq!(reply(&mail).draft.standing, Standing::NotSent { reason });
    assert_eq!(reply(&mail).draft.words.as_str(), "Yes");
}

#[test]
fn messages_that_come_while_i_write_wait_until_i_am_done() {
    let mut mail = at(813);
    mail.has_room_for(2, &[]);
    press(&mut mail, "m");
    mail.said(in_safehouse(813), newest(830));
    let more = ListedMessages {
        messages: vec![KeptMessage {
            position: 830,
            message: None,
        }],
        after: 821,
        newest: Some(830),
        ..fixtures::messages_at(&common::id(813), fixtures::as_of()).unwrap()
    };
    mail.takes(MailInput::Messages {
        question: mail.last_asked(),
        safehouse: common::id(813),
        answer: Ok(more),
    });
    assert_eq!(mail.open().messages.len(), 5);
    assert_eq!(mail.open().goes_on_at, None);

    press(&mut mail, "escape");
    assert_eq!(mail.open().goes_on_at, Some(4));
}

#[test]
fn the_keys_leave_the_field_with_its_safehouse() {
    let mut mail = at(813);
    press(&mut mail, "m");
    let safehouse = common::id(820);
    let elsewhere = mail.does(MailCommand::Choose { safehouse });
    assert!(elsewhere.contains(&MailEvent::FieldLeft));

    let mut mail = at(813);
    mail.does(MailCommand::Reply(ReplyTo::This(message(TO_ME))));
    assert_eq!(
        mail.takes(MailInput::InSight(None)),
        [],
        "the app moved them"
    );
    mail.shows(Shown::Place);
    assert_eq!(mail.state.view().writes(), None);
}

#[test]
fn i_can_reply_to_a_message_between_two_agents_by_a_click() {
    let mut mail = between_two_agents(messages_of(817));
    let key = mail.state.command_for("m", Focus::Tab);
    assert_eq!(key, None, "no message is to me");
    mail.does(MailCommand::Reply(ReplyTo::This(message(817))));
    assert_eq!(reply(&mail).message, message(817));
}

/// Nothing of it is there without mail.
#[test]
fn no_key_replies_when_no_safehouse_is_open() {
    let mut mail = Mail::with(mine(&[]));
    mail.shows(Shown::Place);
    assert_eq!(mail.state.command_for("m", Focus::Tab), None);
}

#[test]
fn what_i_write_stays_while_it_is_not_known_whether_i_have_a_part_in_the_safehouse() {
    let mut mail = at(813);
    press(&mut mail, "m");
    write(&mut mail, "Per partition");

    mail.takes(MailInput::NotServed);

    assert_eq!(mail.open().writing, Writing::NotKnown);
    assert_eq!(field_is_for(&mail), Some(message(TO_ME)));
    assert_eq!(reply(&mail).draft.words.as_str(), "Per partition");
    assert_eq!(press(&mut mail, "escape"), [MailEvent::FieldLeft]);
    assert_eq!(reply(&mail).draft.words.as_str(), "Per partition");
    let message = ReplyTo::This(message(TO_ME));
    assert_eq!(
        mail.does(MailCommand::Reply(message)),
        [MailEvent::FieldEntered]
    );
}

fn goes_to(opened_by: u64) -> MailInput {
    MailInput::GoTo {
        safehouse: common::id(opened_by),
    }
}

#[test]
fn a_safehouse_that_comes_late_leaves_me_in_what_i_write() {
    let mut mail = at(813);
    mail.takes(goes_to(817));
    press(&mut mail, "m");
    write(&mut mail, "Per");

    let safehouse = common::id(817);
    let answer = Ok(fixtures::found_at(&safehouse, fixtures::as_of()));
    let events = mail.takes(MailInput::Found { safehouse, answer });

    assert_eq!(events, []);
    assert_eq!(mail.selected(), Some(common::id(813)));
    assert_eq!(reply(&mail).is_at, ReplyAt::Field);
}

#[test]
fn nothing_is_read_in_the_safehouse_from_before_while_another_one_is_on_its_way() {
    let mut mail = opens(813, my_mail());
    mail.takes(goes_to(817));
    let messages = messages_of(813);
    mail.said(in_safehouse(813), common::opened(messages.newest));
    let marks = |it: &MailEvent| matches!(it, MailEvent::MarkAsked { .. });
    let events = mail.takes(MailInput::Messages {
        question: mail.last_asked(),
        safehouse: common::id(813),
        answer: Ok(messages),
    });
    assert!(!events.iter().any(marks), "{events:?}");

    let safehouse = common::id(813);
    let events = mail.does(MailCommand::Choose { safehouse });
    assert!(events.iter().any(marks), "{events:?}");
}
