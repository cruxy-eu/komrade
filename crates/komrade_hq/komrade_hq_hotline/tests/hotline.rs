//! What waits for my answer, as the app hands it to the state: my mailbox and the sessions, message by message.

use chrono::TimeDelta;
use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_hotline::{
    Closer, Decided, Group, HotlineEvent, HotlineInput, HotlineState, Item, ItemId, RowView,
    Standing, fixtures,
};
use komrade_hq_shell::Timestamp;
use komrade_kernel::{MessageId, SessionId};
use komrade_sessions_api::{
    Agent, AgentCli, AgentState, BlockedOn, Place, Session, SessionList, SessionListChange,
    TerminalState,
};
use komrade_walkie_talkie_api::{
    Asks, Choice, Cut, Kind, MailText, MyMail, MyMailChange, Undoing, Waiting, WentOnWithoutMe,
};

const API: &str = "api";
const DOCS: &str = "docs";

fn at(minutes: i64) -> Timestamp {
    Timestamp::UNIX_EPOCH + TimeDelta::minutes(minutes)
}

fn message(number: u64) -> MessageId {
    format!("msg-7f3a9c-{number}").parse().unwrap()
}

/// A question that can be decided on its row, sent at the minute `number`.
fn question(number: u64, session: &str) -> Waiting {
    Waiting {
        message: message(number),
        safehouse: format!("sh-7f3a9c-{number}").parse().unwrap(),
        kind: Kind::Question,
        from: "claude@gadgets/api".parse().unwrap(),
        session: Some(SessionId::from(session)),
        subject: Some(MailText::new("One table?")),
        body: MailText::new(""),
        asks: Some(Box::new(two_answers())),
        instead_of: None,
        sent_at: at(number.try_into().unwrap()),
        cut: None,
    }
}

fn two_answers() -> Asks {
    let choice = |answer: &str| Choice {
        answer: MailText::new(answer),
        leads_to: None,
    };
    Asks {
        options: vec![choice("Yes"), choice("No")],
        ..Asks::default()
    }
}

fn asking(number: u64, session: &str, asks: Asks) -> Waiting {
    Waiting {
        asks: Some(Box::new(asks)),
        ..question(number, session)
    }
}

fn holding_up(number: u64, session: &str) -> Waiting {
    let holds_up = Some(MailText::new("The release"));
    let asks = Asks {
        holds_up,
        ..two_answers()
    };
    asking(number, session, asks)
}

fn went_on(number: u64, question: Waiting) -> WentOnWithoutMe {
    WentOnWithoutMe {
        message: message(number),
        with: MailText::new("One table."),
        took: Some(1),
        sent_at: at(number.try_into().unwrap()),
        question,
    }
}

fn session(id: &str, status: Option<AgentState>) -> Session {
    Session {
        id: SessionId::from(id),
        place: Place::Free,
        name: "claude".to_owned(),
        terminal: format!("free/{id}"),
        state: TerminalState::Live,
        directory: "/work".into(),
        branch: None,
        prompt: None,
        started_at: at(0),
        agent: status.map(|status| Agent {
            cli: AgentCli::Claude,
            status,
            since: at(3),
        }),
        conversation: None,
    }
}

fn asks_for(on: BlockedOn) -> Option<AgentState> {
    Some(AgentState::Blocked { on: Some(on) })
}

fn snapshot<S, C>(revision: u64, state: S) -> StreamMessage<S, C> {
    StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(0),
        revision: Revision::new(revision),
        state,
    })
}

fn change<S, C>(revision: u64, change: C) -> StreamMessage<S, C> {
    StreamMessage::Change(Change {
        revision: Revision::new(revision),
        change,
    })
}

fn mine(waits: Vec<Waiting>, went_on: Vec<WentOnWithoutMe>) -> HotlineInput {
    let mail = MyMail {
        me: "dev".parse().unwrap(),
        unread: 0,
        waits,
        went_on,
        safehouses: Vec::new(),
        unreadable: Vec::new(),
    };
    HotlineInput::Mine(snapshot(1, mail))
}

fn sessions(sessions: Vec<Session>) -> HotlineInput {
    let list = SessionList {
        sessions,
        terminals: Vec::new(),
    };
    HotlineInput::Sessions(snapshot(1, list))
}

fn hotline(waits: Vec<Waiting>, runs: Vec<Session>) -> HotlineState {
    let mut hotline = HotlineState::default();
    hotline.handle(sessions(runs));
    hotline.handle(mine(waits, Vec::new()));
    hotline
}

fn ids(hotline: &HotlineState) -> Vec<ItemId> {
    let rows = hotline.view().rows.iter();
    rows.map(|it| it.item.id()).collect()
}

fn messages<const N: usize>(numbers: [u64; N]) -> Vec<ItemId> {
    numbers.map(|it| ItemId::Message(message(it))).into()
}

fn decided(waiting: Waiting) -> Decided {
    hotline(vec![waiting], Vec::new()).view().rows[0].decided
}

#[test]
fn a_question_with_answers_is_decided_on_its_row_also_when_nothing_is_said_of_undoing_it() {
    assert_eq!(decided(question(1, API)), Decided::OnTheRow);
    let can_be_undone = Asks {
        undoing: Some(Undoing::CanBeUndone),
        ..two_answers()
    };
    assert_eq!(decided(asking(1, API, can_be_undone)), Decided::OnTheRow);
}

#[test]
fn what_a_quick_key_must_not_decide_says_why() {
    let undoing = |undoing| Asks {
        undoing: Some(undoing),
        ..two_answers()
    };
    let without_a_word = Waiting {
        asks: None,
        ..question(1, API)
    };
    let of_kind = |kind| Waiting {
        kind,
        ..question(1, API)
    };
    let every = [
        (asking(1, API, undoing(Undoing::Final)), Closer::Final),
        (
            asking(1, API, undoing(Undoing::Unknown)),
            Closer::NotUnderstood,
        ),
        (asking(1, API, Asks::default()), Closer::NothingToChooseFrom),
        (without_a_word, Closer::NothingToChooseFrom),
        (of_kind(Kind::Escalation), Closer::Escalation),
        (of_kind(Kind::Unknown), Closer::NotUnderstood),
    ];
    for (waiting, why) in every {
        assert_eq!(decided(waiting), Decided::Closer(why));
    }
}

#[test]
fn what_is_decided_here_comes_before_a_closer_look_and_what_went_on_without_me_is_last() {
    let mut hotline = HotlineState::default();
    let escalation = Waiting {
        kind: Kind::Escalation,
        ..question(2, API)
    };
    let waits = vec![escalation, question(4, API)];
    hotline.handle(mine(waits, vec![went_on(5, question(1, API))]));

    assert_eq!(ids(&hotline), messages([4, 2, 1]));
    let groups: Vec<_> = hotline.view().rows.iter().map(|it| it.group).collect();
    let every = [Group::DecideHere, Group::CloserLook, Group::WentOnWithoutMe];
    assert_eq!(groups, every);
}

#[test]
fn who_stands_still_is_before_who_works_on_and_both_before_whom_nobody_knows() {
    let runs = vec![
        session("idle", Some(AgentState::Idle)),
        session("shell", None),
        session("works", Some(AgentState::Working)),
    ];
    let waits = vec![
        question(1, "nowhere"),
        question(2, "shell"),
        question(3, "works"),
        question(4, "idle"),
    ];
    let hotline = hotline(waits, runs);

    assert_eq!(ids(&hotline), messages([4, 3, 1, 2]));
    let standing: Vec<_> = hotline.view().rows.iter().map(|it| it.standing).collect();
    let every = [
        Standing::StandsStill { since: at(3) },
        Standing::WorksOn,
        Standing::NotKnown,
        Standing::NotKnown,
    ];
    assert_eq!(standing, every);
}

#[test]
fn what_holds_something_up_comes_first_and_then_what_waited_longest() {
    let waits = vec![
        question(1, API),
        question(2, API),
        holding_up(3, API),
        holding_up(4, API),
    ];
    assert_eq!(ids(&hotline(waits, Vec::new())), messages([3, 4, 1, 2]));
}

#[test]
fn an_agent_that_works_on_comes_after_one_that_stands_still_whatever_it_holds_up() {
    let runs = vec![
        session(API, Some(AgentState::Working)),
        session(DOCS, Some(AgentState::Done)),
    ];
    let waits = vec![holding_up(1, API), question(2, DOCS)];
    assert_eq!(ids(&hotline(waits, runs)), messages([2, 1]));
}

#[test]
fn a_session_that_asks_for_a_permission_waits_for_me_and_one_blocked_on_something_else_does_not() {
    let runs = vec![
        session("asks", asks_for(BlockedOn::Question)),
        session("login", asks_for(BlockedOn::Auth)),
        session("may", asks_for(BlockedOn::Permission)),
        session("says-not", Some(AgentState::Blocked { on: None })),
    ];
    let hotline = hotline(Vec::new(), runs);

    let [row] = hotline.view().rows.as_slice() else {
        panic!("one waits: {:?}", hotline.view().rows);
    };
    assert_eq!(row.item.id(), ItemId::Session(SessionId::from("may")));
    assert_eq!(row.decided, Decided::Closer(Closer::Permission));
    assert_eq!((row.group, row.since()), (Group::CloserLook, at(3)));
}

#[test]
fn what_an_agent_did_last_says_nothing_once_its_terminal_is_gone() {
    let gone = Session {
        state: TerminalState::Down,
        ..session(API, asks_for(BlockedOn::Permission))
    };
    let hotline = hotline(vec![question(1, API)], vec![gone]);

    assert_eq!(ids(&hotline), messages([1]));
    assert_eq!(hotline.view().rows[0].standing, Standing::NotKnown);
}

#[test]
fn the_number_is_said_when_it_changes_and_counts_nothing_that_went_on_without_me() {
    let mut hotline = HotlineState::default();
    let two = vec![question(1, API), question(2, API)];
    let gone_on = vec![went_on(4, question(3, API))];
    assert_eq!(
        hotline.handle(mine(two.clone(), gone_on)),
        [HotlineEvent::Waits(2)]
    );
    assert_eq!(hotline.view().rows.len(), 3);

    let blocked = session(DOCS, asks_for(BlockedOn::Permission));
    let blocked = hotline.handle(sessions(vec![blocked]));
    assert_eq!(blocked, [HotlineEvent::Waits(3)]);
    let works = session(API, Some(AgentState::Working));
    let works = SessionListChange::SessionChanged {
        session: Box::new(works),
    };
    let same = hotline.handle(HotlineInput::Sessions(change(2, works)));
    assert_eq!(same, [], "as many wait as before");

    assert_eq!(
        hotline.handle(HotlineInput::MailNotServed),
        [HotlineEvent::Waits(1)]
    );
    assert_eq!(
        hotline.handle(HotlineInput::SessionsNotServed),
        [HotlineEvent::Waits(0)]
    );
    assert_eq!(hotline.view().rows, []);
}

#[test]
fn a_question_keeps_its_name_when_its_agent_goes_on_without_me() {
    let mut hotline = hotline(vec![question(1, API)], Vec::new());
    let before = ids(&hotline);

    let left = MyMailChange::WaitingLeft {
        message: message(1),
    };
    hotline.handle(HotlineInput::Mine(change(2, left)));
    let went = MyMailChange::WentOnChanged {
        went_on: Box::new(went_on(9, question(1, API))),
    };
    hotline.handle(HotlineInput::Mine(change(3, went)));

    assert_eq!(ids(&hotline), before);
}

/// The question `number` with this much of its text, which has ten characters.
fn with_text(number: u64, body: &str) -> Waiting {
    Waiting {
        body: MailText::new(body),
        cut: (body.len() < 10).then_some(Cut { of: 10 }),
        ..question(number, API)
    }
}

fn texts(hotline: &HotlineState) -> Vec<(String, Option<Cut>)> {
    let rows = hotline.view().rows.iter();
    let questions = rows.map(|row| match &row.item {
        Item::Message(waiting) => waiting.as_ref(),
        Item::WentOn(went_on) => &went_on.question,
        Item::Permission(_) => panic!("no session is blocked"),
    });
    let texts = questions.map(|it| (it.body.as_str().to_owned(), it.cut));
    texts.collect()
}

#[test]
fn a_question_keeps_the_longest_text_that_it_ever_had_whatever_my_mailbox_leaves_out_later() {
    let whole = [("0123456789".to_owned(), None)];
    let mut hotline = hotline(vec![with_text(1, "0123")], Vec::new());
    let cut = [("0123".to_owned(), Some(Cut { of: 10 }))];
    assert_eq!(texts(&hotline), cut);

    let told_again = |body| MyMailChange::WaitingChanged {
        waiting: Box::new(with_text(1, body)),
    };
    let more = change(2, told_again("0123456789"));
    assert_eq!(hotline.handle(HotlineInput::Mine(more)), [], "none is new");
    assert_eq!(texts(&hotline), whole);
    let nothing = change(3, told_again(""));
    assert_eq!(hotline.handle(HotlineInput::Mine(nothing)), []);
    assert_eq!(texts(&hotline), whole);

    // The daemon was away, and says all of it anew.
    hotline.handle(HotlineInput::MailNotServed);
    hotline.handle(mine(vec![with_text(1, "")], Vec::new()));
    assert_eq!(texts(&hotline), whole);

    let left = MyMailChange::WaitingLeft {
        message: message(1),
    };
    hotline.handle(HotlineInput::Mine(change(4, left)));
    let went = MyMailChange::WentOnChanged {
        went_on: Box::new(went_on(9, with_text(1, ""))),
    };
    hotline.handle(HotlineInput::Mine(change(5, went)));
    assert_eq!(texts(&hotline), whole);
}

#[test]
fn a_question_never_gets_the_text_of_another_one_that_had_its_id() {
    let mut hotline = hotline(vec![with_text(1, "0123456789")], Vec::new());

    let another = |body| Waiting {
        sent_at: at(7),
        ..with_text(1, body)
    };
    hotline.handle(mine(vec![another("")], Vec::new()));
    assert_eq!(texts(&hotline), [(String::new(), Some(Cut { of: 10 }))]);

    let short_and_whole = Waiting {
        cut: None,
        ..another("abc")
    };
    hotline.handle(mine(vec![short_and_whole], Vec::new()));
    assert_eq!(texts(&hotline), [("abc".to_owned(), None)]);
}

#[test]
fn a_change_that_came_before_the_snapshot_counts_no_more() {
    let mut hotline = hotline(vec![question(1, API)], Vec::new());
    let left = MyMailChange::WaitingLeft {
        message: message(1),
    };
    assert_eq!(
        hotline.handle(HotlineInput::Mine(change(1, left.clone()))),
        []
    );
    assert_eq!(
        hotline.handle(HotlineInput::Mine(change(2, left))),
        [HotlineEvent::Waits(0)]
    );
}

#[test]
fn the_fixtures_have_a_row_of_each_group_and_a_reason_of_each_kind_that_a_message_has() {
    let mut hotline = HotlineState::default();
    let now = at(600);
    hotline.handle(mine(fixtures::waiting_at(now), fixtures::went_on_at(now)));

    let rows = &hotline.view().rows;
    let of = |group| rows.iter().filter(move |it| it.group == group);
    assert_eq!(of(Group::DecideHere).count(), 2);
    let why: Vec<_> = of(Group::CloserLook).map(|it| it.decided).collect();
    let every = [
        Closer::Final,
        Closer::NothingToChooseFrom,
        Closer::Escalation,
    ];
    assert_eq!(why, every.map(Decided::Closer));
    let went_on: Vec<&RowView> = of(Group::WentOnWithoutMe).collect();
    assert!(matches!(went_on.as_slice(), [row] if matches!(row.item, Item::WentOn(_))));
    assert_eq!(hotline.view().waits, 5);
}
