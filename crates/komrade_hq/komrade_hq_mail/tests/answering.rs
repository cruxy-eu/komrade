//! What I send to a message: which one a key goes to, what I choose and write, and when I am done with it.

mod common;

use common::{Mail, mine, newest};
use komrade_control_api::{Change, Revision, StreamMessage};
use komrade_hq_mail::{
    ANSWERS_REST_FOR, MailCommand, MailEvent, MailInput, Over, ReplyAt, ReplyIs, ReplyTo,
    ReplyView, Shown, fixtures,
};
use komrade_hq_replies::{ChosenOption, Leaves, Outcome, RepliesInput, ReplyCommand, Standing};
use komrade_hq_shell::{Focus, Within};
use komrade_kernel::{MessageId, WorkspaceAddress};
use komrade_walkie_talkie_api::{
    KeptMessage, Kind, ListedMessages, MailText, MyMail, MyMailChange, Scope, Waiting,
};

/// The question to me, which has two options.
const ASKS: u64 = 816;

fn message(number: u64) -> MessageId {
    format!("msg-7f3a9c-{number}").parse().unwrap()
}

/// My mailbox as the fixtures have it.
fn my_mail() -> MyMail {
    match fixtures::mine_at(fixtures::as_of()) {
        StreamMessage::Snapshot(snapshot) => snapshot.state,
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

fn at_the_question() -> Mail {
    let mail = at(813);
    assert_eq!(reply(&mail).is, ReplyIs::Answer);
    mail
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
    MailEvent::Reply(ReplyCommand::Send {
        message,
        leaves: Leaves::AtOnce,
    })
}

/// What a click on the button of the field does while it is for `number`.
fn clicks_send(mail: &mut Mail, number: u64) -> Vec<MailEvent> {
    let message = message(number);
    mail.does(MailCommand::SendTo { message })
}

/// The mailbox once the question to me was answered.
fn without_the_question() -> MyMail {
    MyMail {
        waits: Vec::new(),
        ..my_mail()
    }
}

#[test]
fn a_key_chooses_an_option_of_the_question_and_enter_sends_it() {
    let mut mail = at_the_question();
    assert_eq!(mail.state.command_for("3", Focus::Tab), None, "it has two");

    press(&mut mail, "2");

    let option = |number, says: &str| {
        let says = MailText::new(says);
        Some(ChosenOption { number, says })
    };
    let second = option(2, "The leader hands out the numbers");
    assert_eq!(reply(&mail).draft.option, second);
    assert_eq!(reply(&mail).is_at, ReplyAt::Options);
    press(&mut mail, "1");
    let first = option(1, "A counter for each partition");
    assert_eq!(reply(&mail).draft.option, first);

    assert_eq!(press(&mut mail, "enter"), [sends(ASKS)]);
    assert_eq!(reply(&mail).draft.standing, Standing::Sending);
    assert_eq!(
        mail.state.command_for("2", Focus::Tab),
        None,
        "it is closed"
    );
}

#[test]
fn the_same_option_again_lets_go_of_it() {
    let mut mail = at_the_question();
    press(&mut mail, "1");
    press(&mut mail, "1");
    assert_eq!(reply(&mail).draft.option, None);
    assert_eq!(press(&mut mail, "enter"), [], "there is nothing to send");
}

/// ⏎ reads a safehouse in the list, so it sends only while I am at the reply.
#[test]
fn enter_sends_nothing_once_i_left_the_reply_and_what_i_chose_stays() {
    let read = Some(MailCommand::OpenSelected);
    let mut mail = at_the_question();
    press(&mut mail, "1");
    press(&mut mail, "escape");
    assert_eq!(mail.state.command_for("enter", Focus::Tab), read);

    press(&mut mail, "2");
    press(&mut mail, "j");
    press(&mut mail, "k");
    mail.wakes();
    brings_the_messages(&mut mail, 813);
    assert_eq!(mail.state.command_for("enter", Focus::Tab), read);
    assert!(reply(&mail).draft.option.is_some());
}

#[test]
fn what_i_write_goes_to_the_oldest_question_and_stays_when_i_leave_the_field() {
    let mut mail = at_the_question();
    assert_eq!(press(&mut mail, "m"), [MailEvent::FieldEntered]);
    write(&mut mail, "Not yet");
    assert_eq!(reply(&mail).message, message(ASKS));
    assert_eq!(reply(&mail).is_at, ReplyAt::Field);
    let in_the_field = mail.state.command_for("1", Focus::TextInPlace);
    assert_eq!(in_the_field, None, "it is text");

    assert_eq!(press(&mut mail, "escape"), [MailEvent::FieldLeft]);
    assert_eq!(reply(&mail).draft.words.as_str(), "Not yet");

    press(&mut mail, "m");
    let sent = press(&mut mail, "enter");
    assert_eq!(sent, [MailEvent::FieldLeft, sends(ASKS)]);
}

#[test]
fn a_reply_goes_to_the_newest_message_to_me_when_nothing_is_asked() {
    // The last one is mine.
    let mut mail = at(781);
    assert_eq!(mail.open().replies, []);

    press(&mut mail, "m");

    assert_eq!(reply(&mail).message, message(781));
    assert_eq!(reply(&mail).is, ReplyIs::Answer, "it is an escalation");
    write(&mut mail, "Thank you");
    let sent = press(&mut mail, "enter");
    assert!(sent.contains(&sends(781)));

    let mut only_mine = opens(802, my_mail());
    let mut messages = messages_of(802);
    messages.messages.truncate(1);
    messages.newest = Some(802);
    brings(&mut only_mine, 802, messages);
    assert_eq!(only_mine.open().field, None);
    assert_eq!(only_mine.state.command_for("m", Focus::Tab), None);
}

/// An answer to the question to me, by somebody else, at `position`.
fn answer_at(position: u64) -> KeptMessage {
    let mut kept = messages_of(813).messages.pop().unwrap();
    let message = kept.message.as_mut().unwrap();
    message.id = self::message(position);
    message.kind = Kind::Answer;
    message.in_reply_to = Some(self::message(ASKS));
    kept.position = position;
    kept
}

/// Has the daemon say that `kept` came to the open safehouse after the others.
fn comes(mail: &mut Mail, kept: KeptMessage) {
    let position = kept.position;
    mail.said(in_safehouse(813), newest(position));
    let more = ListedMessages {
        after: messages_of(813).newest.unwrap(),
        newest: Some(position),
        messages: vec![kept],
        ..messages_of(813)
    };
    mail.takes(MailInput::Messages {
        question: mail.last_asked(),
        safehouse: common::id(813),
        answer: Ok(more),
    });
}

#[test]
fn a_question_that_was_answered_meanwhile_says_so_and_keeps_what_i_wrote_as_a_reply() {
    let mut mail = at_the_question();
    press(&mut mail, "1");
    press(&mut mail, "m");
    write(&mut mail, "But not yet");

    comes(&mut mail, answer_at(830));
    mail.mine_is(without_the_question());

    assert_eq!(mail.open().over, [(message(ASKS), Over::Answered)]);
    assert_eq!(reply(&mail).is, ReplyIs::After(Over::Answered));
    assert_eq!(reply(&mail).is_at, ReplyAt::Field, "I still write");
    assert_eq!(reply(&mail).draft.option, None);
    let note = komrade_hq_mail::words::note(reply(&mail)).unwrap();
    assert!(note.contains("A counter for each partition"), "{note}");
    let sent = press(&mut mail, "enter");
    assert!(sent.contains(&sends(ASKS)));
}

/// What I type next would run commands.
#[test]
fn the_field_of_an_answered_question_stays_until_i_leave_it_also_when_i_wrote_nothing() {
    let mut mail = at_the_question();
    press(&mut mail, "m");
    comes(&mut mail, answer_at(830));
    let answered = mail.mine_is(without_the_question());
    assert!(!answered.contains(&MailEvent::FieldLeft));
    assert_eq!(reply(&mail).is_at, ReplyAt::Field);
    assert_eq!(reply(&mail).is, ReplyIs::After(Over::Answered));

    assert_eq!(press(&mut mail, "escape"), [MailEvent::FieldLeft]);
    assert_eq!(mail.open().replies, []);
}

/// Whoever asked may be gone.
#[test]
fn a_question_that_nobody_answered_waits_no_more_and_is_not_answered() {
    let mut mail = at_the_question();
    mail.mine_is(without_the_question());
    assert_eq!(mail.open().over, [(message(ASKS), Over::WaitsNoMore)]);
}

#[test]
fn a_question_that_my_mailbox_does_not_know_yet_is_not_over_and_its_field_keeps_the_keys() {
    let mut before = without_the_question();
    let it = before
        .safehouses
        .iter_mut()
        .find(|it| it.id == common::id(813));
    let asked = messages_of(813).messages;
    let asked = asked.iter().filter_map(|it| it.message.as_ref());
    let asked = asked.into_iter().find(|it| it.id == message(ASKS)).unwrap();
    it.unwrap().last_at = asked.sent_at - chrono::TimeDelta::seconds(1);
    let mut mail = opens(813, before);
    brings_the_messages(&mut mail, 813);
    assert_eq!(mail.open().over, []);
    assert_eq!(mail.state.command_for("1", Focus::Tab), None);

    let to = ReplyTo::This(message(ASKS));
    assert_eq!(mail.does(MailCommand::Reply(to)), [MailEvent::FieldEntered]);
    assert_eq!(reply(&mail).is, ReplyIs::MayAnswer);

    let known = mail.mine_is(my_mail());
    assert!(!known.contains(&MailEvent::FieldLeft));
    assert_eq!(reply(&mail).is, ReplyIs::Answer);
    assert_eq!(reply(&mail).is_at, ReplyAt::Field);
}

/// Has the daemon be back with an older archive, whose messages did not come yet.
fn is_older(mail: &mut Mail) -> Vec<MailEvent> {
    mail.said(in_safehouse(813), common::opened(Some(1)))
}

#[test]
fn the_field_keeps_the_keys_while_the_messages_of_an_older_archive_are_read() {
    let mut mail = at_the_question();
    press(&mut mail, "m");
    write(&mut mail, "Not");

    let older = is_older(&mut mail);

    assert!(!older.contains(&MailEvent::FieldLeft));
    assert_eq!(mail.open().messages.len(), 0);
    write(&mut mail, "Not yet");
    let writes = mail.state.view().writes().expect("I am still at it");
    assert_eq!(writes.draft.words.as_str(), "Not yet");
    assert_eq!(press(&mut mail, "enter"), [], "nobody sees to what");
    assert_eq!(clicks_send(&mut mail, ASKS), [], "nor by a click");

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
    let mut mail = at_the_question();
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

/// The place with two questions that wait for me in one safehouse, at the numbers it returns, the oldest first.
fn with_two_questions() -> (Mail, [u64; 2]) {
    let mut mine = my_mail();
    let mut messages = messages_of(813);
    let is_it = |it: &&KeptMessage| it.position == ASKS;
    let mut second = messages.messages.iter().find(is_it).unwrap().clone();
    second.position = 830;
    second.message.as_mut().unwrap().id = message(830);
    messages.messages.push(second);
    messages.newest = Some(830);
    let waits = Waiting {
        message: message(830),
        ..mine.waits[0].clone()
    };
    mine.waits.push(waits);
    let mut mail = opens(813, mine);
    mail.has_room_for(1, &[]);
    brings(&mut mail, 813, messages);
    (mail, [ASKS, 830])
}

fn chosen(mail: &Mail) -> Vec<MessageId> {
    let replies = mail.open().replies.iter();
    let chosen = replies.filter(|it| it.draft.option.is_some());
    chosen.map(|it| it.message.clone()).collect()
}

#[test]
fn a_digit_is_for_the_oldest_question_and_only_brings_it_when_it_is_not_in_sight() {
    let (mut mail, [first, second]) = with_two_questions();
    mail.scrolls_to(common::At::End);

    assert_eq!(press(&mut mail, "1"), [], "it only comes in sight");
    assert_eq!(mail.open().brings.as_ref().unwrap().message, message(first));
    assert_eq!(chosen(&mail), []);

    press(&mut mail, "1");
    assert_eq!(chosen(&mail), [message(first)]);
    let sent = press(&mut mail, "enter");
    assert_eq!(sent, [sends(first)]);

    // The next one is not in sight, so the same keys do not answer it.
    assert_eq!(press(&mut mail, "1"), []);
    assert_eq!(
        mail.open().brings.as_ref().unwrap().message,
        message(second)
    );
    assert_eq!(chosen(&mail), [message(first)], "that is on its way");
}

#[test]
fn a_digit_is_for_the_question_that_i_am_at() {
    let (mut mail, [_, second]) = with_two_questions();
    mail.scrolls_to(common::At::End);
    let message = message(second);
    mail.does(MailCommand::ChooseOptionOf { message, number: 2 });
    press(&mut mail, "1");
    assert_eq!(chosen(&mail), [self::message(second)]);
}

#[test]
fn enter_sends_nothing_that_i_scrolled_away_and_brings_it_first() {
    let (mut mail, [_, second]) = with_two_questions();
    mail.scrolls_to(common::At::End);
    let message = message(second);
    mail.does(MailCommand::ChooseOptionOf { message, number: 2 });
    mail.scrolls_to(common::At::Top(0));

    assert_eq!(press(&mut mail, "enter"), []);
    assert_eq!(press(&mut mail, "enter"), [sends(second)]);
}

/// The message that the field under the messages is for.
fn field_is_for(mail: &Mail) -> Option<MessageId> {
    let field = mail.open().field.as_ref();
    field.map(|it| it.message.clone())
}

#[test]
fn the_field_is_for_the_question_that_waits_and_says_which_one() {
    let mail = at_the_question();
    assert_eq!(field_is_for(&mail), Some(message(ASKS)));
    assert_eq!(mail.open().marked, None, "it is the only one");
    let field = mail.open().field.as_ref().unwrap();
    let says = komrade_hq_mail::words::goes_to(field, "fail-fetch", Some("How?"));
    assert_eq!(says, "Answers fail-fetch: How?");
}

#[test]
fn of_several_questions_the_one_that_the_field_is_for_is_marked() {
    let (mut mail, [first, second]) = with_two_questions();
    assert_eq!(field_is_for(&mail), Some(message(first)));
    assert_eq!(mail.open().marked, Some(message(first)));

    let message = message(second);
    mail.does(MailCommand::ChooseOptionOf { message, number: 2 });
    assert_eq!(field_is_for(&mail), Some(self::message(second)));
    assert_eq!(mail.open().marked, Some(self::message(second)));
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
fn the_field_stays_with_the_message_that_i_write_to_and_then_goes_to_the_question() {
    let mut mail = at_the_question();
    let other = message(815);
    mail.does(MailCommand::Reply(ReplyTo::This(other.clone())));
    write(&mut mail, "Good");
    assert_eq!(field_is_for(&mail), Some(other.clone()));

    press(&mut mail, "escape");

    assert_eq!(field_is_for(&mail), Some(message(ASKS)));
    let mut replies = mail.open().replies.iter();
    let kept = replies.find(|it| it.message == other).unwrap();
    assert_eq!(kept.draft.words.as_str(), "Good");
}

#[test]
fn a_message_that_i_go_to_reply_to_comes_in_sight_when_it_is_not() {
    let (mut mail, [first, _]) = with_two_questions();
    mail.scrolls_to(common::At::End);
    press(&mut mail, "m");
    assert_eq!(mail.open().brings.as_ref().unwrap().message, message(first));
    write(&mut mail, "Yes");
    let sent = press(&mut mail, "enter");
    assert!(sent.contains(&sends(first)), "I see what I answer");

    let mut mail = at_the_question();
    press(&mut mail, "m");
    assert_eq!(mail.open().brings, None, "it is there already");
}

#[test]
fn a_click_on_the_button_sends_nothing_that_i_scrolled_away_and_brings_it_first() {
    let (mut mail, [_, second]) = with_two_questions();
    mail.scrolls_to(common::At::End);
    let message = message(second);
    mail.does(MailCommand::ChooseOptionOf { message, number: 2 });
    mail.scrolls_to(common::At::Top(0));

    assert_eq!(clicks_send(&mut mail, second), []);
    let brings = mail.open().brings.as_ref().unwrap();
    assert_eq!(brings.message, self::message(second));
    assert_eq!(clicks_send(&mut mail, second), [sends(second)]);
    assert_eq!(clicks_send(&mut mail, second), [], "it is on its way");
}

#[test]
fn the_line_over_the_field_names_the_option_also_when_i_wrote_words() {
    let mut mail = at_the_question();
    press(&mut mail, "2");
    press(&mut mail, "m");
    write(&mut mail, "But not yet");
    let field = mail.open().field.as_ref().unwrap();
    let says = komrade_hq_mail::words::goes_to(field, "fail-fetch", Some("How?"));
    assert_eq!(says, "Answers fail-fetch with option 2: How?");
}

#[test]
fn a_click_on_reply_where_mine_is_on_its_way_scrolls_nowhere() {
    let mut mail = at_the_question();
    press(&mut mail, "1");
    press(&mut mail, "enter");
    let other = message(815);
    mail.does(MailCommand::Reply(ReplyTo::This(other.clone())));
    mail.has_room_for(1, &[]);
    mail.scrolls_to(common::At::End);

    let on_its_way = ReplyTo::This(message(ASKS));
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
fn a_reply_to_a_question_between_two_agents_says_that_it_may_answer_it() {
    let mut asked = messages_of(817);
    asked.messages.truncate(1);
    asked.newest = Some(817);
    let mut mail = between_two_agents(asked);
    let key = mail.state.command_for("m", Focus::Tab);
    assert_eq!(key, None, "no message is to me");

    mail.does(MailCommand::Reply(ReplyTo::This(message(817))));

    assert_eq!(reply(&mail).is, ReplyIs::MayAnswer);
    let says = komrade_hq_mail::words::goes_to(reply(&mail), "spike", None);
    assert!(says.contains("close"), "{says}");
    assert_eq!(komrade_hq_mail::words::sends(reply(&mail).is), "Answer");

    let mut answered = between_two_agents(messages_of(817));
    answered.does(MailCommand::Reply(ReplyTo::This(message(817))));
    assert_eq!(reply(&answered).is, ReplyIs::Reply);
}

/// The answer to it closes it too.
#[test]
fn a_reply_to_an_escalation_between_two_agents_may_answer_it() {
    let mut said = messages_of(817);
    said.messages.truncate(1);
    said.newest = Some(817);
    said.messages[0].message.as_mut().unwrap().kind = Kind::Escalation;
    let mut mail = between_two_agents(said);
    mail.does(MailCommand::Reply(ReplyTo::This(message(817))));
    assert_eq!(reply(&mail).is, ReplyIs::MayAnswer);
    assert_eq!(komrade_hq_mail::words::sends(reply(&mail).is), "Answer");
}

#[test]
fn a_reply_to_an_escalation_to_me_is_its_answer_until_there_is_one() {
    let mut said = messages_of(781);
    let mut mail = at(781);
    press(&mut mail, "m");
    assert_eq!(komrade_hq_mail::words::sends(reply(&mail).is), "Answer");

    let mine = said.messages[1].message.as_mut().unwrap();
    mine.kind = Kind::Answer;
    mine.in_reply_to = Some(message(781));
    let mut answered = opens(781, my_mail());
    brings(&mut answered, 781, said);
    press(&mut answered, "m");
    assert_eq!(reply(&answered).is, ReplyIs::Reply);
}

/// It is read as soon as I see it, and the text under my eyes stays where it is.
#[test]
fn an_escalation_that_i_read_keeps_its_box_for_as_long_as_the_safehouse_is_open() {
    let mut mine = my_mail();
    let read = mine.clone();
    let escalation = Waiting {
        message: message(781),
        safehouse: common::id(781),
        kind: Kind::Escalation,
        asks: None,
        ..mine.waits[0].clone()
    };
    mine.waits.insert(0, escalation);
    let mut mail = opens(781, mine);
    brings_the_messages(&mut mail, 781);
    assert_eq!(mail.open().waits, [message(781)]);

    mail.mine_is(read);

    assert_eq!(mail.open().waits, []);
    assert_eq!(mail.open().waited, [message(781)].into());
}

/// A reply to the message that says so is a note.
#[test]
fn a_reply_to_what_went_on_without_me_goes_to_the_question() {
    let mut mail = at_the_question();
    let mut went_on = answer_at(830);
    let said = went_on.message.as_mut().unwrap();
    said.kind = Kind::WentOn;
    said.to = my_mail().me;
    comes(&mut mail, went_on);
    mail.mine_is(without_the_question());

    mail.does(MailCommand::Reply(ReplyTo::This(message(830))));
    assert_eq!(reply(&mail).message, message(ASKS), "by a click");
    press(&mut mail, "escape");
    press(&mut mail, "m");

    assert_eq!(reply(&mail).message, message(ASKS));
    write(&mut mail, "The other way");
    assert!(press(&mut mail, "enter").contains(&sends(ASKS)));
    let key = mail.state.command_for("m", Focus::Tab);
    assert_eq!(key, None, "not to the message instead, while that goes out");

    // What became of mine stands at the question.
    mail.has_room_for(1, &[]);
    mail.scrolls_to(common::At::End);
    mail.does(MailCommand::Reply(ReplyTo::This(message(830))));
    let brings = mail.open().brings.as_ref().unwrap();
    assert_eq!(brings.message, message(ASKS));
}

/// Its end is in sight then, and its beginning is not.
#[test]
fn a_question_that_is_taller_than_the_screen_is_brought_once_and_then_chosen_from() {
    let mut mail = at_the_question();
    mail.has_room_for(1, &[ASKS]);
    mail.scrolls_to(common::At::Top(0));
    assert_eq!(press(&mut mail, "1"), [], "it only comes in sight");
    assert_eq!(chosen(&mail), []);

    // The view has its end at the bottom.
    let at_its_end = MailCommand::InView {
        safehouse: common::id(813),
        up_to: Some(ASKS),
        whole: [ASKS].into(),
    };
    mail.takes_alone(MailInput::Command(at_its_end));
    let choose = mail.state.command_for("1", Focus::Tab).unwrap();
    mail.takes_alone(MailInput::Command(choose));
    assert_eq!(chosen(&mail), [message(ASKS)]);
    let send = mail.state.command_for("enter", Focus::Tab).unwrap();
    let sent = mail.takes_alone(MailInput::Command(send));
    assert_eq!(sent, [sends(ASKS)]);
}

#[test]
fn what_i_chose_stays_when_the_keys_leave_the_place_and_enter_does_not_send_it() {
    let mut mail = at_the_question();
    press(&mut mail, "1");
    mail.takes(MailInput::KeysLeft);
    let read = Some(MailCommand::OpenSelected);
    assert_eq!(mail.state.command_for("enter", Focus::Tab), read);
    assert_eq!(chosen(&mail), [message(ASKS)]);
}

#[test]
fn a_daemon_that_does_not_serve_mail_for_a_moment_takes_no_option() {
    let mut mail = at_the_question();
    press(&mut mail, "1");
    let not_served = mail.takes(MailInput::NotServed);
    assert!(not_served.contains(&MailEvent::WaitsNotKnown));
    assert!(mail.replies.drafts().of(&message(ASKS)).is_some());
}

#[test]
fn what_may_be_sent_can_be_copied_and_let_go_of() {
    let mut mail = at_the_question();
    press(&mut mail, "m");
    write(&mut mail, "Yes");
    press(&mut mail, "enter");
    let reason = "it is slow".to_owned();
    let (request, outcome) = (mail.last_request(), Outcome::NotKnown { reason });
    mail.replies_take(RepliesInput::Answered { request, outcome });

    let message = message(ASKS);
    let copied = mail.does(MailCommand::CopyReply {
        message: message.clone(),
    });
    let text = MailText::new("Yes");
    assert_eq!(copied, [MailEvent::Copied { text }]);
    mail.does(MailCommand::LetGoOfReply { message });
    assert_eq!(reply(&mail).draft, komrade_hq_replies::Draft::default());
}

#[test]
fn an_answer_that_was_not_sent_is_there_again_with_why() {
    let mut mail = at_the_question();
    press(&mut mail, "m");
    write(&mut mail, "Yes");
    press(&mut mail, "enter");
    let key = mail.state.command_for("m", Focus::Tab);
    assert_eq!(key, None, "that is closed, and nothing else is to me");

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
    let mut mail = at_the_question();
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
    let mut mail = at_the_question();
    press(&mut mail, "m");
    let safehouse = common::id(820);
    let elsewhere = mail.does(MailCommand::Choose { safehouse });
    assert!(elsewhere.contains(&MailEvent::FieldLeft));

    let mut mail = at_the_question();
    mail.does(MailCommand::Reply(ReplyTo::This(message(ASKS))));
    assert_eq!(
        mail.takes(MailInput::InSight(None)),
        [],
        "the app moved them"
    );
    mail.shows(Shown::Place);
    assert_eq!(mail.state.view().writes(), None);
}

/// Nothing of it is there without mail.
#[test]
fn no_key_answers_when_no_safehouse_is_open() {
    let mut mail = Mail::with(mine(&[], &[]));
    mail.shows(Shown::Place);
    for key in ["m", "1"] {
        assert_eq!(mail.state.command_for(key, Focus::Tab), None);
    }
}

/// Has another screen open the safehouse at `opened_by` at `number`.
fn opens_at(mail: &mut Mail, opened_by: u64, number: u64) -> Vec<MailEvent> {
    mail.takes(MailInput::OpenAt {
        safehouse: common::id(opened_by),
        message: message(number),
    })
}

fn brought(mail: &Mail) -> Option<MessageId> {
    let brings = mail.open().brings.as_ref();
    brings.map(|it| it.message.clone())
}

#[test]
fn a_question_that_another_screen_opens_comes_on_the_screen_once_its_messages_are_there() {
    let mut mail = Mail::with(my_mail());
    mail.shows(Shown::Place);
    mail.does(MailCommand::Show {
        filter: komrade_hq_mail::Filter::Unread,
    });

    opens_at(&mut mail, 813, ASKS);
    assert_eq!(mail.selected(), Some(common::id(813)));
    assert_eq!(brought(&mail), None);
    if mail.open().messages.is_empty() {
        brings_the_messages(&mut mail, 813);
    }
    assert_eq!(brought(&mail), Some(message(ASKS)));
}

#[test]
fn the_keys_that_answer_rest_for_a_second_when_another_screen_opened_the_question() {
    let mut mail = at_the_question();
    opens_at(&mut mail, 813, ASKS);

    assert_eq!(press(&mut mail, "1"), []);
    assert!(reply(&mail).draft.is_empty(), "it was meant for a row");

    mail.now = common::at(1_001);
    let chosen = press(&mut mail, "1");
    assert!(matches!(
        chosen.as_slice(),
        [MailEvent::Reply(ReplyCommand::Choose { .. })]
    ));
}

#[test]
fn a_click_on_an_answer_does_not_wait_for_the_keys() {
    let mut mail = at_the_question();
    opens_at(&mut mail, 813, ASKS);

    let chosen = mail.does(MailCommand::ChooseOptionOf {
        message: message(ASKS),
        number: 1,
    });
    assert_eq!(chosen.len(), 1);
}

#[test]
fn a_safehouse_that_is_not_listed_is_said_and_what_i_am_at_stays() {
    let mut mail = at_the_question();
    assert_eq!(opens_at(&mut mail, 9, 9), [MailEvent::NotListed]);
    assert_eq!(mail.selected(), Some(common::id(813)));
}

/// My mailbox and the messages of the safehouse at 813, in which a second question waits for me.
fn two_questions() -> (MyMail, ListedMessages) {
    let mut mine = my_mail();
    let mut listed = messages_of(813);
    let is_it = |it: &&KeptMessage| it.message.as_ref().is_some_and(|it| it.id == message(ASKS));
    let mut second = listed.messages.iter().find(is_it).unwrap().clone();
    second.position = SECOND;
    let sent_at = listed.messages.last().unwrap().message.as_ref().unwrap();
    let sent_at = sent_at.sent_at + chrono::TimeDelta::seconds(1);
    if let Some(it) = &mut second.message {
        it.id = message(SECOND);
        it.sent_at = sent_at;
    }
    listed.messages.push(second);
    listed.newest = Some(SECOND);
    let first = mine.waits.iter().find(|it| it.message == message(ASKS));
    let waits = Waiting {
        message: message(SECOND),
        sent_at,
        ..first.unwrap().clone()
    };
    mine.waits.push(waits);
    (mine, listed)
}

const SECOND: u64 = 899;

#[test]
fn the_keys_answer_the_question_that_another_screen_opened_and_not_the_oldest_one() {
    let (mine, listed) = two_questions();
    let mut mail = Mail::with(mine);
    mail.shows(Shown::Place);
    opens_at(&mut mail, 813, SECOND);
    brings(&mut mail, 813, listed);
    mail.now += ANSWERS_REST_FOR;

    let field = mail.open().field.as_ref().map(|it| it.message.clone());
    assert_eq!(field, Some(message(SECOND)));
    let chosen = press(&mut mail, "1");
    let is_it = |it: &MailEvent| matches!(it, MailEvent::Reply(ReplyCommand::Choose { message: it, .. }) if *it == message(SECOND));
    assert!(chosen.iter().any(is_it), "{chosen:?}");
}

#[test]
fn a_question_that_came_since_i_had_its_safehouse_open_is_the_one_that_i_am_at_once_it_is_there() {
    let (mine, mut listed) = two_questions();
    let mut mail = at_the_question();
    mail.takes(MailInput::InSight(None));
    let waiting = mine.waits.iter().find(|it| it.message == message(SECOND));
    let waiting = Box::new(waiting.unwrap().clone());
    mail.takes(MailInput::Mine(StreamMessage::Change(Change {
        revision: Revision::new(100),
        change: MyMailChange::WaitingChanged { waiting },
    })));

    opens_at(&mut mail, 813, SECOND);
    mail.shows(Shown::Place);
    mail.now += ANSWERS_REST_FOR * 5;
    assert_eq!(press(&mut mail, "1"), [], "it is not there yet");

    let before = listed.messages.len() - 1;
    listed.after = listed.messages[before - 1].position;
    listed.messages.drain(..before);
    brings(&mut mail, 813, listed);

    assert_eq!(brought(&mail), Some(message(SECOND)));
    assert_eq!(press(&mut mail, "1"), [], "I did not read it yet");
    mail.now += ANSWERS_REST_FOR;
    let field = mail.open().field.as_ref().map(|it| it.message.clone());
    assert_eq!(field, Some(message(SECOND)));
}

#[test]
fn the_second_of_rest_begins_once_the_question_is_there() {
    let mut mail = Mail::with(my_mail());
    mail.shows(Shown::Place);
    opens_at(&mut mail, 813, ASKS);
    mail.now += ANSWERS_REST_FOR * 5;
    brings_the_messages(&mut mail, 813);

    assert_eq!(press(&mut mail, "1"), []);
    assert!(reply(&mail).draft.is_empty());
    mail.now += ANSWERS_REST_FOR;
    assert_ne!(press(&mut mail, "1"), []);
}

#[test]
fn a_safehouse_that_the_list_is_not_about_is_opened_and_the_list_is_about_everything_then() {
    let mut mail = Mail::with(common::mine(
        &[
            common::safehouse(1, common::API, 1),
            common::safehouse(2, common::DOCS, 1),
        ],
        &[],
    ));
    let gmq = std::iter::once("gmq".parse().unwrap()).collect();
    mail.takes(MailInput::ListWithin(Within::Projects(gmq)));

    let events = opens_at(&mut mail, 1, 1);

    let project = Some("kp".parse().unwrap());
    let outside = MailEvent::WentOutside { project };
    assert_eq!(events, [outside, MailEvent::PlaceAsked]);
    mail.shows(Shown::Place);
    assert_eq!(mail.selected(), Some(common::id(1)));
}

/// My mailbox tells of `change`, as the number `revision`.
fn mailbox_says(mail: &mut Mail, revision: u64, change: MyMailChange) {
    mail.takes(MailInput::Mine(StreamMessage::Change(Change {
        revision: Revision::new(revision),
        change,
    })));
}

/// The place at the second question of its safehouse, which another screen opened, with the keys awake.
fn at_the_second_question() -> Mail {
    let (mine, listed) = two_questions();
    let mut mail = Mail::with(mine);
    mail.shows(Shown::Place);
    opens_at(&mut mail, 813, SECOND);
    brings(&mut mail, 813, listed);
    mail.now += ANSWERS_REST_FOR;
    mail
}

#[test]
fn a_question_that_is_taken_back_while_i_read_it_lets_the_keys_rest_before_they_answer_another() {
    let mut mail = at_the_second_question();
    let message = message(SECOND);
    mailbox_says(&mut mail, 100, MyMailChange::WaitingLeft { message });

    for key in ["1", "1"] {
        assert_eq!(press(&mut mail, key), []);
    }
    mail.now += ANSWERS_REST_FOR;
    assert_ne!(press(&mut mail, "1"), []);
}

#[test]
fn the_keys_do_not_rest_after_an_answer_of_mine() {
    let mut mail = at_the_second_question();
    press(&mut mail, "1");
    press(&mut mail, "enter");
    let message = message(SECOND);
    mailbox_says(&mut mail, 100, MyMailChange::WaitingLeft { message });

    assert_ne!(press(&mut mail, "1"), []);
}

#[test]
fn a_question_that_is_asked_anew_while_i_read_it_hands_the_keys_to_the_new_one() {
    let mut mail = at_the_second_question();
    press(&mut mail, "1");
    let (mine, listed) = two_questions();
    let anew = message(SECOND + 1);
    let mut waiting = mine.waits.last().unwrap().clone();
    waiting.message = anew.clone();
    waiting.instead_of = Some(message(SECOND));
    let waiting = Box::new(waiting);
    mailbox_says(&mut mail, 100, MyMailChange::WaitingChanged { waiting });
    assert_eq!(press(&mut mail, "1"), [], "it is not there yet");

    let mut kept = listed.messages.last().unwrap().clone();
    kept.position = SECOND + 1;
    if let Some(it) = &mut kept.message {
        it.id = anew.clone();
        it.instead_of = Some(message(SECOND));
    }
    let answer = ListedMessages {
        after: SECOND,
        newest: Some(SECOND + 1),
        messages: vec![kept],
        ..listed
    };
    mail.said(in_safehouse(813), newest(SECOND + 1));
    mail.takes(MailInput::Messages {
        question: mail.last_asked(),
        safehouse: common::id(813),
        answer: Ok(answer),
    });

    assert_eq!(brought(&mail), Some(anew.clone()));
    assert_eq!(press(&mut mail, "1"), [], "I did not read it yet");
    mail.now += ANSWERS_REST_FOR;
    let field = mail.open().field.as_ref().map(|it| it.message.clone());
    assert_eq!(field, Some(anew));
}
