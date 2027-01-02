//! What an agent said under a stamp, open under its line.

use std::sync::Arc;

use komrade_hq_change::{
    AnswerCommand, ListCommand, OpenAnswer, RowStands, SaidBy, Strength, Talk, words,
};
use komrade_hq_prose::What;
use komrade_kernel::SessionId;
use komrade_review_api::{Reply, ReplyBy, ReplyStands, ResolvedBy, Verdict};

use super::finishing::press;
use super::list::agents;
use super::*;

const TEXT: &str = "Not yet. It is new.";

fn says(number: u32, by: ReplyBy, text: &str) -> Reply {
    Reply {
        number,
        by,
        words: Words {
            text: WrittenText::new(text),
            given: Given::Typed,
        },
        at: Timestamp::UNIX_EPOCH,
    }
}

fn by_the_agent() -> ReplyBy {
    ReplyBy::Session {
        session: SessionId::from("one"),
    }
}

fn sent(number: u32, place: Place) -> ThreadNow {
    let stands = Stands::Sent { message: None };
    thread(number, StampKind::Test, place, stands)
}

/// A stamp on `place` that was sent, and that the agent answered.
fn answered(number: u32, place: Place) -> ThreadNow {
    let mut thread = sent(number, place);
    let reply = says(number + 100, by_the_agent(), TEXT);
    thread.thread.replies.push(reply);
    thread
}

fn with(threads: &[ThreadNow]) -> Desktop {
    let mut hq = Desktop::in_one_column();
    hq.change.handle(agents(&[("one", "claude")]));
    hq.arrives(message(GREETING, threads));
    hq
}

fn open(hq: &Desktop) -> Option<&OpenAnswer> {
    hq.files().answer.as_deref()
}

/// The number of the stamp whose answer is open.
fn number(hq: &Desktop) -> Option<u32> {
    open(hq).map(|it| it.number)
}

fn toggles(hq: &mut Desktop, number: u32) {
    let change = change_of();
    let command = AnswerCommand::Toggle { change, number };
    hq.run(ChangeCommand::Answer(command));
}

/// The stamp `number` as it is on the code.
fn stamp(hq: &Desktop, number: u32) -> (Strength, Talk) {
    let mut stamps = hq.files().stamps.iter();
    let stamp = stamps.find(|it| it.number == number);
    let stamp = stamp.expect("it is on the code");
    (stamp.strength, stamp.talk)
}

#[test]
fn a_stamp_waits_for_me_while_the_agent_had_the_last_word() {
    let mut mine = answered(3, new(lines(7, 1)));
    let me = ReplyBy::Me(ReplyStands::Sent { message: None });
    mine.thread.replies.push(says(104, me, "Then do."));
    let hq = with(&[
        sent(1, new(lines(4, 1))),
        answered(2, new(lines(5, 1))),
        mine,
    ]);
    assert_eq!(stamp(&hq, 1), (Strength::Faint, Talk::Nothing));
    assert_eq!(stamp(&hq, 2), (Strength::Full, Talk::WaitsForMe));
    assert_eq!(stamp(&hq, 3), (Strength::Faint, Talk::WithTheAgent));
    assert_eq!(hq.change.stamps().answered, 1);
    assert_eq!(number(&hq), None, "the code stays what I read");
}

#[test]
fn enter_on_the_line_opens_what_the_agent_said_and_escape_closes_it_and_then_ends_the_mark() {
    let mut hq = with(&[answered(2, new(lines(5, 2)))]);
    hq.clicks(unified(3, 7));
    hq.key("enter");
    let answer = open(&hq).expect("it is open");
    assert_eq!((answer.number, answer.under.row), (2, 4));
    assert_eq!(answer.under.side, Side::Unified);
    let [said] = &answer.says[..] else {
        panic!("one thing was said");
    };
    let by = SaidBy::Agent(Some("widgets/greeting".to_owned()));
    assert_eq!((&said.by, said.number), (&by, 102));
    assert_eq!(said.text.len(), 1);

    hq.key("escape");
    assert_eq!(number(&hq), None);
    assert!(hq.files().selection.is_some());
    hq.key("escape");
    assert!(hq.files().selection.is_none());
}

#[test]
fn enter_is_no_key_of_a_line_without_an_answer() {
    let mut hq = with(&[sent(1, new(lines(4, 1))), answered(2, new(lines(5, 1)))]);
    assert_eq!(hq.change.first_command_for("enter", Focus::Tab), None);
    hq.clicks(unified(1, 7));
    assert_eq!(hq.change.first_command_for("enter", Focus::Tab), None);
}

#[test]
fn enter_goes_round_the_answers_of_a_line_and_one_is_open_at_a_time() {
    let mut hq = with(&[
        answered(1, new(lines(4, 4))),
        answered(2, new(lines(5, 1))),
        answered(3, new(lines(5, 2))),
    ]);
    hq.clicks(unified(3, 7));
    let mut opened = Vec::new();
    for _ in 0..4 {
        hq.key("enter");
        opened.push(number(&hq));
    }
    assert_eq!(opened, [Some(2), Some(3), Some(1), Some(2)]);
}

#[test]
fn enter_and_escape_are_of_the_strip_while_i_finish_a_review_and_the_answer_stays_open() {
    let mut hq = with(&[answered(1, new(lines(5, 2))), answered(2, new(lines(5, 1)))]);
    hq.clicks(unified(3, 7));
    hq.key("enter");
    assert_eq!(number(&hq), Some(2));

    press(&mut hq, &["shift-r", "enter"]);
    assert_eq!(number(&hq), Some(2), "no other answer opens");
    press(&mut hq, &["escape"]);
    assert_eq!(hq.change.finishing(), None);
    assert_eq!(number(&hq), Some(2), "only the strip closes");

    let events = press(&mut hq, &["shift-r", "a", "enter"]);
    let [Write::Finish(finish)] = &asked(&events)[..] else {
        panic!("the review is finished");
    };
    assert_eq!(finish.verdict, Verdict::Approve);
    assert_eq!(number(&hq), Some(2));

    press(&mut hq, &["escape", "escape"]);
    assert_eq!(number(&hq), None, "without the strip it is of the answer");
}

#[test]
fn escape_ends_a_mark_on_another_line_before_it_closes_the_answer() {
    let mut hq = with(&[answered(2, new(lines(5, 1)))]);
    toggles(&mut hq, 2);
    hq.clicks(unified(8, 7));
    hq.key("escape");
    assert_eq!(number(&hq), Some(2));
    assert!(hq.files().selection.is_none());
    hq.key("escape");
    assert_eq!(number(&hq), None);
}

#[test]
fn a_click_on_the_word_chooses_the_stamp_and_opens_the_answer_and_the_next_one_closes_it() {
    let mut hq = with(&[
        answered(2, new(lines(5, 1))),
        answered(3, new(lines(21, 1))),
    ]);
    toggles(&mut hq, 2);
    assert_eq!(number(&hq), Some(2));
    assert!(hq.files().selection.is_some());
    toggles(&mut hq, 3);
    assert_eq!(number(&hq), Some(3));
    toggles(&mut hq, 3);
    assert_eq!(number(&hq), None);
}

#[test]
fn a_click_on_the_word_or_the_letter_of_a_stamp_only_chooses_it() {
    let mut hq = with(&[answered(2, new(lines(5, 1)))]);
    let change = change_of();
    hq.run(ChangeCommand::ChooseStamp { change, number: 2 });
    assert!(hq.files().selection.is_some());
    assert_eq!(number(&hq), None);
}

#[test]
fn an_answer_closes_once_its_stamp_is_resolved_or_gone() {
    let mut resolved = answered(2, new(lines(5, 1)));
    resolved.thread.stands = Stands::Resolved {
        by: ResolvedBy::Me,
        message: None,
        at: Timestamp::UNIX_EPOCH,
    };
    for after in [vec![resolved], Vec::new()] {
        let threads = [answered(2, new(lines(5, 1)))];
        let mut hq = with(&threads);
        toggles(&mut hq, 2);
        assert_eq!(number(&hq), Some(2));
        hq.arrives(message(GREETING, &after));
        assert_eq!(number(&hq), None);
        // It does not open by itself when the stamp is back.
        hq.arrives(message(GREETING, &threads));
        assert_eq!(number(&hq), None);
    }
}

#[test]
fn an_open_answer_says_what_comes_and_is_not_made_again_for_anything_else() {
    let first = answered(2, new(lines(5, 1)));
    let mut hq = with(std::slice::from_ref(&first));
    toggles(&mut hq, 2);
    let before = open(&hq).expect("it is open").clone();

    hq.arrives(message(
        GREETING,
        &[first.clone(), sent(5, new(lines(4, 1)))],
    ));
    assert_eq!(open(&hq), Some(&before));

    let mut more = first;
    let reply = says(103, ReplyBy::Unknown, "And here.");
    more.thread.replies.push(reply);
    hq.arrives(message(GREETING, &[more]));
    let says = &open(&hq).expect("it is still open").says;
    assert_eq!(says.len(), 2);
    assert_eq!(says[1].by, SaidBy::Somebody);
}

#[test]
fn an_answer_leaves_out_no_word_that_the_agent_wrote() {
    let mut thread = sent(2, new(lines(5, 1)));
    let text = "Return Vec<Order>.\n\n[port]: 9100";
    thread.thread.replies.push(says(102, by_the_agent(), text));
    let mut hq = with(&[thread]);
    toggles(&mut hq, 2);
    let said = &open(&hq).expect("it is open").says[0].text;
    let words: Vec<String> = said
        .iter()
        .map(|block| match &block.what {
            What::Text(spans) => spans.iter().map(|it| it.text.as_str()).collect(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(words, ["Return Vec<Order>.", "[port]: 9100"]);
}

#[test]
fn an_answer_is_under_the_side_of_the_code_that_its_stamp_is_on() {
    let threads = [
        answered(1, old(lines(20, 1))),
        answered(2, new(lines(5, 2))),
    ];
    let mut hq = Desktop::over(DiffStyle::Split, GREETING);
    hq.arrives(message(GREETING, &threads));
    let under = |hq: &Desktop| {
        let under = &open(hq).expect("it is open").under;
        (under.row, under.side)
    };
    toggles(&mut hq, 1);
    assert_eq!(under(&hq), (6, Side::Old));
    toggles(&mut hq, 2);
    assert_eq!(under(&hq), (3, Side::New));

    let style = DiffStyle::Unified;
    hq.run(ChangeCommand::LayOut { style });
    assert_eq!(under(&hq), (4, Side::Unified), "it goes with its line");
}

#[test]
fn an_agent_goes_by_its_workspace_when_it_is_alone_there_and_by_its_own_name_among_others() {
    let mut hq = with(&[answered(2, new(lines(5, 1)))]);
    toggles(&mut hq, 2);
    let mut who = |sessions: &[(&str, &str)]| {
        hq.change.handle(agents(sessions));
        let says = &open(&hq).expect("it is open").says;
        words::said_by(&says[0].by)
    };
    assert_eq!(who(&[("one", "claude")]), "widgets/greeting");
    assert_eq!(who(&[("one", "claude"), ("two", "codex")]), "claude");
    assert_eq!(who(&[("two", "codex")]), "An agent");
}

/// The row `number` of the list: how it stands, and the answer on it.
fn row(hq: &Desktop, number: u32) -> (RowStands, Option<&str>) {
    let list = hq.change.stamps().list.as_ref().expect("it is open");
    let mut rows = list.rows.iter().filter_map(|it| match it {
        komrade_hq_change::ListRow::Stamp(row) => Some(row),
        komrade_hq_change::ListRow::Change(_) | komrade_hq_change::ListRow::Resolved { .. } => None,
    });
    let row = rows.find(|it| it.number == number).expect("it has a row");
    let answer = row.answer.as_ref().map(WrittenText::as_str);
    (row.stands.clone(), answer)
}

#[test]
fn the_list_says_which_were_answered_and_has_the_answer_where_the_code_has_no_line_for_it() {
    let mut outdated = answered(3, new(lines(7, 1)));
    outdated.sits = Sits::Gone {
        path: PATH.to_owned(),
    };
    let mut hq = with(&[
        sent(1, new(lines(4, 1))),
        answered(2, new(lines(5, 1))),
        outdated,
    ]);
    hq.run(ChangeCommand::InTheList(ListCommand::Toggle));
    assert_eq!(hq.change.stamps().answered, 2);
    assert_eq!(row(&hq, 1), (RowStands::Sent, None));
    assert_eq!(row(&hq, 2), (RowStands::Answered, None));
    assert_eq!(row(&hq, 3), (RowStands::Answered, Some(TEXT)));
}

#[test]
fn what_is_open_is_shared_between_frames() {
    let mut hq = with(&[answered(2, new(lines(5, 1)))]);
    toggles(&mut hq, 2);
    let files = hq.files().clone();
    let (one, other) = (files.answer.as_ref(), hq.files().answer.as_ref());
    assert!(
        one.zip(other)
            .is_some_and(|(one, other)| Arc::ptr_eq(one, other))
    );
}

#[test]
fn an_answer_opens_under_the_last_line_that_the_diff_shows_of_its_stamp() {
    // Set in the whole file: the diff shows its first two lines, and not the three after them.
    let mut hq = with(&[answered(2, new(lines(6, 5)))]);
    toggles(&mut hq, 2);
    let under = |hq: &Desktop| open(hq).map(|it| it.under.row);
    assert_eq!(under(&hq), Some(5));
    toggles(&mut hq, 2);
    hq.clicks(unified(4, 7));
    hq.key("enter");
    assert_eq!(under(&hq), Some(5));
}

#[test]
fn a_reply_of_mine_says_whether_it_was_sent() {
    let sent = ReplyStands::Sent { message: None };
    for (stands, talk, row_says, who) in [
        (
            ReplyStands::NotSent,
            Talk::MineNotSent,
            "reply not sent",
            "You, not sent",
        ),
        (
            ReplyStands::OnItsWay,
            Talk::MineOnItsWay,
            "reply on its way",
            "You, on its way",
        ),
        (sent, Talk::WithTheAgent, "with the agent", "You"),
    ] {
        let mut thread = answered(2, new(lines(5, 1)));
        let mine = says(103, ReplyBy::Me(stands), "Then do.");
        thread.thread.replies.push(mine);
        let mut hq = with(&[thread]);
        assert_eq!(stamp(&hq, 2), (Strength::Faint, talk));
        assert_eq!(hq.change.stamps().answered, 0);
        toggles(&mut hq, 2);
        let says = &open(&hq).expect("it is open").says;
        assert_eq!(words::said_by(&says[1].by), who);
        hq.run(ChangeCommand::InTheList(ListCommand::Toggle));
        let (stands, _) = row(&hq, 2);
        assert_eq!(words::stands(&stands).as_deref(), Some(row_says));
    }
}
