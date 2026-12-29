//! What waits for my answer, as the app hands it to the state: my mailbox and the sessions, message by message.

use chrono::TimeDelta;
use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_hotline::{
    Closer, Decided, Group, HotlineCommand, HotlineEvent, HotlineInput, HotlineState, Item, ItemId,
    Left, NoText, NoTextYet, NotKnown, RowView, Shown, Standing, Version, fixtures,
};
use komrade_hq_shell::{Focus, SESSIONS_HOLD_FOR, SessionName, Timestamp};
use komrade_kernel::{MessageId, SessionId};
use komrade_sessions_api::{
    Agent, AgentCli, AgentState, BlockedOn, Place, Session, SessionList, SessionListChange,
    TerminalState,
};
use komrade_walkie_talkie_api::{
    Asks, Choice, Cut, KeptMessage, Kind, ListMessages, ListedMessages, MailText, Message,
    MessagesOf, MyMail, MyMailChange, Scope, Since, Undoing, Waiting, WentOnWithoutMe, Writer,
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

/// The moment of whatever happens in a test, unless it says another one.
fn now() -> Timestamp {
    at(600)
}

fn takes(hotline: &mut HotlineState, input: HotlineInput) -> Vec<HotlineEvent> {
    hotline.handle(input, now())
}

fn does(hotline: &mut HotlineState, command: HotlineCommand) -> Vec<HotlineEvent> {
    takes(hotline, HotlineInput::Command(command))
}

fn hotline(waits: Vec<Waiting>, runs: Vec<Session>) -> HotlineState {
    let mut hotline = HotlineState::default();
    takes(&mut hotline, sessions(runs));
    takes(&mut hotline, mine(waits, Vec::new()));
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
    takes(
        &mut hotline,
        mine(waits, vec![went_on(5, question(1, API))]),
    );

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
        takes(&mut hotline, mine(two.clone(), gone_on)),
        [HotlineEvent::Waits(2)]
    );
    assert_eq!(hotline.view().rows.len(), 3);

    let blocked = session(DOCS, asks_for(BlockedOn::Permission));
    let blocked = takes(&mut hotline, sessions(vec![blocked]));
    assert_eq!(blocked, [HotlineEvent::Waits(3)]);
    let works = session(API, Some(AgentState::Working));
    let works = SessionListChange::SessionChanged {
        session: Box::new(works),
    };
    let same = takes(&mut hotline, HotlineInput::Sessions(change(2, works)));
    assert_eq!(same, [], "as many wait as before");

    assert_eq!(
        takes(&mut hotline, HotlineInput::MailNotServed),
        [HotlineEvent::Waits(1)]
    );
    assert_eq!(
        takes(&mut hotline, HotlineInput::SessionsNotServed),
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
    takes(&mut hotline, HotlineInput::Mine(change(2, left)));
    let went = MyMailChange::WentOnChanged {
        went_on: Box::new(went_on(9, question(1, API))),
    };
    takes(&mut hotline, HotlineInput::Mine(change(3, went)));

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
    assert_eq!(
        takes(&mut hotline, HotlineInput::Mine(more)),
        [],
        "none is new"
    );
    assert_eq!(texts(&hotline), whole);
    let nothing = change(3, told_again(""));
    assert_eq!(takes(&mut hotline, HotlineInput::Mine(nothing)), []);
    assert_eq!(texts(&hotline), whole);

    // The daemon was away, and says all of it anew.
    takes(&mut hotline, HotlineInput::MailNotServed);
    takes(&mut hotline, mine(vec![with_text(1, "")], Vec::new()));
    assert_eq!(texts(&hotline), whole);

    let left = MyMailChange::WaitingLeft {
        message: message(1),
    };
    takes(&mut hotline, HotlineInput::Mine(change(4, left)));
    let went = MyMailChange::WentOnChanged {
        went_on: Box::new(went_on(9, with_text(1, ""))),
    };
    takes(&mut hotline, HotlineInput::Mine(change(5, went)));
    assert_eq!(texts(&hotline), whole);
}

#[test]
fn a_question_never_gets_the_text_of_another_one_that_had_its_id() {
    let mut hotline = hotline(vec![with_text(1, "0123456789")], Vec::new());

    let another = |body| Waiting {
        sent_at: at(7),
        ..with_text(1, body)
    };
    takes(&mut hotline, mine(vec![another("")], Vec::new()));
    assert_eq!(texts(&hotline), [(String::new(), Some(Cut { of: 10 }))]);

    let short_and_whole = Waiting {
        cut: None,
        ..another("abc")
    };
    takes(&mut hotline, mine(vec![short_and_whole], Vec::new()));
    assert_eq!(texts(&hotline), [("abc".to_owned(), None)]);
}

#[test]
fn a_change_that_came_before_the_snapshot_counts_no_more() {
    let mut hotline = hotline(vec![question(1, API)], Vec::new());
    let left = MyMailChange::WaitingLeft {
        message: message(1),
    };
    assert_eq!(
        takes(&mut hotline, HotlineInput::Mine(change(1, left.clone()))),
        []
    );
    assert_eq!(
        takes(&mut hotline, HotlineInput::Mine(change(2, left))),
        [HotlineEvent::Waits(0)]
    );
}

#[test]
fn the_fixtures_have_a_row_of_each_group_and_a_reason_of_each_kind_that_a_message_has() {
    let mut hotline = HotlineState::default();
    let now = at(600);
    takes(
        &mut hotline,
        mine(fixtures::waiting_at(now), fixtures::went_on_at(now)),
    );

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

/// The place over `waits`, which I am in.
fn in_the_place(waits: Vec<Waiting>) -> HotlineState {
    let mut hotline = hotline(waits, Vec::new());
    takes(&mut hotline, HotlineInput::Place(Shown::InFront));
    hotline
}

fn comes(hotline: &mut HotlineState, revision: u64, waiting: Waiting) -> Vec<HotlineEvent> {
    let waiting = Box::new(waiting);
    let waits = MyMailChange::WaitingChanged { waiting };
    takes(hotline, HotlineInput::Mine(change(revision, waits)))
}

fn goes(hotline: &mut HotlineState, revision: u64, number: u64) -> Vec<HotlineEvent> {
    let left = MyMailChange::WaitingLeft {
        message: message(number),
    };
    takes(hotline, HotlineInput::Mine(change(revision, left)))
}

fn left(hotline: &HotlineState) -> Vec<Option<Left>> {
    hotline.view().rows.iter().map(|it| it.left).collect()
}

fn groups(hotline: &HotlineState) -> Vec<Group> {
    hotline.view().rows.iter().map(|it| it.group).collect()
}

fn selected(hotline: &HotlineState) -> Option<ItemId> {
    hotline.view().selected.clone()
}

fn opens(number: u64) -> HotlineEvent {
    HotlineEvent::SafehouseAsked {
        safehouse: format!("sh-7f3a9c-{number}").parse().unwrap(),
        message: message(number),
    }
}

#[test]
fn no_row_moves_while_i_am_there_and_what_comes_joins_at_the_end_until_i_come_in_again() {
    let mut hotline = in_the_place(vec![question(1, API), question(2, API)]);

    comes(&mut hotline, 2, holding_up(3, API));
    assert_eq!(ids(&hotline), messages([1, 2, 3]));
    let every = [Group::DecideHere, Group::DecideHere, Group::JustCame];
    assert_eq!(groups(&hotline), every);

    let works = vec![session(API, Some(AgentState::Working))];
    takes(&mut hotline, sessions(works));
    assert_eq!(ids(&hotline), messages([1, 2, 3]));

    takes(&mut hotline, HotlineInput::Place(Shown::BehindAnotherPlace));
    takes(&mut hotline, HotlineInput::Place(Shown::InFront));
    assert_eq!(groups(&hotline), every, "a safehouse is no way out of it");

    takes(&mut hotline, HotlineInput::Place(Shown::Away));
    takes(&mut hotline, HotlineInput::Place(Shown::InFront));
    assert_eq!(ids(&hotline), messages([3, 1, 2]));
    assert_eq!(groups(&hotline), [Group::DecideHere; 3]);
}

#[test]
fn a_row_that_is_over_stays_where_it_is_until_i_come_in_again() {
    let mut hotline = in_the_place(vec![question(1, API), question(2, API)]);

    assert_eq!(goes(&mut hotline, 2, 1), [HotlineEvent::Waits(1)]);
    assert_eq!(ids(&hotline), messages([1, 2]));
    assert_eq!(left(&hotline), [Some(Left::WaitsNoMore), None]);

    comes(&mut hotline, 3, question(1, API));
    assert_eq!(left(&hotline), [None, None], "it waits again");

    goes(&mut hotline, 4, 1);
    takes(&mut hotline, HotlineInput::Place(Shown::Away));
    assert_eq!(ids(&hotline), messages([2]));
}

#[test]
fn nothing_can_be_done_with_a_row_that_is_over_and_the_keys_pass_it() {
    let waits = vec![question(1, API), question(2, API), question(3, API)];
    let mut hotline = in_the_place(waits);
    goes(&mut hotline, 2, 2);

    let over = ItemId::Message(message(2));
    assert_eq!(does(&mut hotline, HotlineCommand::Open(over)), [opens(1)]);
    assert_eq!(selected(&hotline), Some(ItemId::Message(message(1))));
    does(&mut hotline, HotlineCommand::Next);
    assert_eq!(selected(&hotline), Some(ItemId::Message(message(3))));

    goes(&mut hotline, 3, 3);
    assert_eq!(does(&mut hotline, HotlineCommand::OpenSelected), []);
    does(&mut hotline, HotlineCommand::Previous);
    assert_eq!(selected(&hotline), Some(ItemId::Message(message(1))));
}

#[test]
fn a_question_asked_in_the_place_of_another_one_takes_its_row_and_says_so() {
    let mut hotline = in_the_place(vec![question(1, API), question(2, API)]);
    let better = Waiting {
        instead_of: Some(message(1)),
        ..question(3, API)
    };

    // The daemon tells of the new one first, and for a moment the two wait next to one another.
    let events = comes(&mut hotline, 2, better);
    assert_eq!(events, [], "as many wait as before");
    assert_eq!(ids(&hotline), messages([3, 2]));
    assert_eq!(goes(&mut hotline, 3, 1), []);

    assert_eq!(ids(&hotline), messages([3, 2]));
    assert_eq!(selected(&hotline), Some(ItemId::Message(message(3))));
    let versions: Vec<_> = hotline.view().rows.iter().map(|it| it.version).collect();
    assert_eq!(versions, [Version::InPlaceOfAnother, Version::AsItWas]);
}

#[test]
fn a_question_whose_agent_goes_on_stays_in_its_row() {
    let mut hotline = in_the_place(vec![question(1, API), question(2, API)]);

    goes(&mut hotline, 2, 1);
    let went = MyMailChange::WentOnChanged {
        went_on: Box::new(went_on(9, question(1, API))),
    };
    takes(&mut hotline, HotlineInput::Mine(change(3, went)));

    assert_eq!(ids(&hotline), messages([1, 2]));
    assert_eq!(left(&hotline), [None, None]);
    assert!(matches!(hotline.view().rows[0].item, Item::WentOn(_)));
}

#[test]
fn an_escalation_that_i_opened_says_that_i_read_it_and_another_one_does_not() {
    let escalation = |number| Waiting {
        kind: Kind::Escalation,
        ..question(number, API)
    };
    let mut hotline = in_the_place(vec![escalation(1), escalation(2), question(3, API)]);
    let first = ItemId::Message(message(1));
    let waits = ItemId::Message(message(3));

    assert_eq!(does(&mut hotline, HotlineCommand::Open(first)), [opens(1)]);
    takes(&mut hotline, HotlineInput::Place(Shown::BehindAnotherPlace));
    takes(&mut hotline, HotlineInput::Place(Shown::InFront));
    assert_eq!(does(&mut hotline, HotlineCommand::Open(waits)), [opens(3)]);
    takes(&mut hotline, HotlineInput::Place(Shown::BehindAnotherPlace));
    for (number, revision) in [(1, 2), (2, 3), (3, 4)] {
        goes(&mut hotline, revision, number);
    }

    assert_eq!(ids(&hotline), messages([3, 1, 2]));
    let every = [Left::WaitsNoMore, Left::Read, Left::WaitsNoMore];
    assert_eq!(
        left(&hotline),
        every.map(Some),
        "a question is not over once it is read"
    );
}

#[test]
fn when_nothing_waits_enter_goes_back_and_what_comes_then_waits_behind_another_one() {
    let mut hotline = in_the_place(vec![question(1, API)]);
    assert_eq!(hotline.view().came_since_the_silence, None);
    goes(&mut hotline, 2, 1);
    assert_eq!(hotline.view().came_since_the_silence, Some(0));
    assert_eq!(
        does(&mut hotline, HotlineCommand::OpenSelected),
        [HotlineEvent::Done]
    );

    assert_eq!(
        comes(&mut hotline, 3, question(2, API)),
        [HotlineEvent::Waits(1)]
    );
    assert_eq!(hotline.view().came_since_the_silence, Some(1));
    assert_eq!(ids(&hotline), messages([1]), "it is not listed yet");

    assert_eq!(does(&mut hotline, HotlineCommand::OpenSelected), []);
    assert_eq!(ids(&hotline), messages([1, 2]));
    assert_eq!(selected(&hotline), Some(ItemId::Message(message(2))));
    assert_eq!(hotline.view().came_since_the_silence, None);
    assert_eq!(does(&mut hotline, HotlineCommand::OpenSelected), [opens(2)]);
}

#[test]
fn nothing_is_silent_while_nobody_said_what_waits() {
    let mut hotline = HotlineState::default();
    takes(&mut hotline, HotlineInput::Place(Shown::InFront));
    assert_eq!(hotline.view().came_since_the_silence, None);
    assert_eq!(does(&mut hotline, HotlineCommand::OpenSelected), []);

    assert_eq!(hotline.view().not_known, Some(NotKnown::Mail));

    takes(&mut hotline, mine(Vec::new(), Vec::new()));
    assert_eq!(hotline.view().came_since_the_silence, None);
    assert_eq!(hotline.view().not_known, Some(NotKnown::Sessions));
    takes(&mut hotline, sessions(Vec::new()));
    assert_eq!(hotline.view().came_since_the_silence, Some(0));
    assert_eq!(hotline.view().not_known, None);

    takes(&mut hotline, HotlineInput::MailNotServed);
    assert_eq!(hotline.view().came_since_the_silence, None);
    assert!(hotline.view().not_served.is_some());
}

#[test]
fn a_permission_is_not_opened_and_only_t_goes_to_its_terminal() {
    let blocked = session(API, asks_for(BlockedOn::Permission));
    let mut hotline = hotline(Vec::new(), vec![blocked]);
    takes(&mut hotline, HotlineInput::Place(Shown::InFront));

    assert_eq!(does(&mut hotline, HotlineCommand::OpenSelected), []);
    let t = hotline.command_for("t", Focus::Tab).expect("a command");
    let terminal = SessionName {
        id: SessionId::from(API),
        name: "claude".to_owned(),
    };
    assert_eq!(
        does(&mut hotline, t),
        [HotlineEvent::TerminalAsked(terminal)],
        "it is in no workspace, so it has no tab"
    );
}

#[test]
fn t_goes_to_the_session_of_a_question_in_its_workspace_and_says_when_that_is_gone() {
    let workspace = "gadgets/api".parse().unwrap();
    let asks = Session {
        place: Place::Workspace { workspace },
        ..session(API, Some(AgentState::Idle))
    };
    let mut hotline = hotline(vec![question(1, API), question(2, "gone")], vec![asks]);
    takes(&mut hotline, HotlineInput::Place(Shown::InFront));

    let there = HotlineEvent::SessionAsked {
        workspace: "gadgets/api".parse().unwrap(),
        session: SessionId::from(API),
    };
    assert_eq!(does(&mut hotline, HotlineCommand::GoToSession), [there]);
    does(&mut hotline, HotlineCommand::Next);
    assert_eq!(
        does(&mut hotline, HotlineCommand::GoToSession),
        [HotlineEvent::SessionIsGone]
    );
    let offers = hotline.commands().into_iter().map(|it| it.command);
    assert!(
        !offers
            .into_iter()
            .any(|it| it == HotlineCommand::GoToSession)
    );
}

#[test]
fn the_keys_of_the_place_work_nowhere_else() {
    let mut hotline = in_the_place(vec![question(1, API)]);
    let enter = Some(HotlineCommand::OpenSelected);
    assert_eq!(hotline.command_for("enter", Focus::Tab), enter);
    for shown in [Shown::BehindAnotherPlace, Shown::Away] {
        takes(&mut hotline, HotlineInput::Place(shown));
        assert_eq!(hotline.command_for("enter", Focus::Tab), None);
    }
}

#[test]
fn a_session_goes_on_waiting_for_ten_seconds_after_its_stream_ended() {
    let blocked = || vec![session(API, asks_for(BlockedOn::Permission))];
    let mut hotline = hotline(Vec::new(), blocked());
    takes(&mut hotline, mine(Vec::new(), Vec::new()));
    takes(&mut hotline, HotlineInput::Place(Shown::InFront));

    assert_eq!(takes(&mut hotline, HotlineInput::SessionsEnded), []);
    let until = now() + SESSIONS_HOLD_FOR;
    assert_eq!(hotline.wakes_at(), Some(until));
    takes(&mut hotline, sessions(blocked()));
    assert_eq!(hotline.wakes_at(), None, "it is back");

    takes(&mut hotline, HotlineInput::SessionsEnded);
    let let_go = hotline.handle(HotlineInput::TimePassed, until);
    assert_eq!(let_go, [HotlineEvent::Waits(0)]);
    assert_eq!(left(&hotline), [Some(Left::NotKnown)]);
    assert_eq!(hotline.wakes_at(), None);
    assert_eq!(hotline.view().came_since_the_silence, None);
    assert_eq!(hotline.view().not_known, Some(NotKnown::Sessions));
}

#[test]
fn the_place_opens_at_its_first_row_whatever_came_first_and_each_time_that_i_come_in() {
    let mut hotline = HotlineState::default();
    let blocked = session(API, asks_for(BlockedOn::Permission));
    takes(&mut hotline, sessions(vec![blocked]));
    takes(
        &mut hotline,
        mine(vec![question(1, DOCS), question(2, DOCS)], Vec::new()),
    );
    takes(&mut hotline, HotlineInput::Place(Shown::InFront));
    let first = Some(ItemId::Message(message(1)));
    assert_eq!(selected(&hotline), first);

    does(&mut hotline, HotlineCommand::Next);
    takes(&mut hotline, HotlineInput::Place(Shown::BehindAnotherPlace));
    takes(&mut hotline, HotlineInput::Place(Shown::InFront));
    assert_eq!(selected(&hotline), Some(ItemId::Message(message(2))));
    takes(&mut hotline, HotlineInput::Place(Shown::Away));
    takes(&mut hotline, HotlineInput::Place(Shown::InFront));
    assert_eq!(selected(&hotline), first);
}

#[test]
fn an_escalation_whose_safehouse_did_not_open_is_not_one_that_i_read() {
    let escalation = Waiting {
        kind: Kind::Escalation,
        ..question(1, API)
    };
    let mut hotline = in_the_place(vec![escalation, question(2, API)]);
    let id = ItemId::Message(message(1));
    assert_eq!(does(&mut hotline, HotlineCommand::Open(id)), [opens(1)]);

    goes(&mut hotline, 2, 1);
    takes(&mut hotline, HotlineInput::Place(Shown::BehindAnotherPlace));

    assert!(left(&hotline).contains(&Some(Left::WaitsNoMore)));
}

/// What the daemon lists of the safehouse of `with_text(number, body)`.
fn listed(number: u64, body: &str) -> ListedMessages {
    let question = with_text(number, body);
    let message = Message {
        id: question.message,
        safehouse: question.safehouse.clone(),
        kind: question.kind,
        from: question.from,
        written_by: Writer::Agent,
        to: "dev".parse().unwrap(),
        in_reply_to: None,
        instead_of: None,
        asked_by: None,
        subject: question.subject,
        body: question.body,
        asks: question.asks,
        sent_at: question.sent_at,
        cut: question.cut,
    };
    ListedMessages {
        scope: Scope::Safehouse {
            id: question.safehouse,
        },
        address: None,
        after: number - 1,
        messages: vec![KeptMessage {
            position: number,
            message: Some(message),
        }],
        left: 0,
        newest: Some(number),
    }
}

fn asks_for_the_text(number: u64) -> HotlineEvent {
    let id = format!("sh-7f3a9c-{number}").parse().unwrap();
    HotlineEvent::TextAsked {
        message: message(number),
        list: ListMessages {
            of: MessagesOf::Scope(Scope::Safehouse { id }),
            since: Since::After(number - 1),
            most: 1,
        },
    }
}

fn answers(number: u64, answer: Result<ListedMessages, NoText>) -> HotlineInput {
    HotlineInput::Text {
        message: message(number),
        answer,
    }
}

#[test]
fn a_text_that_my_mailbox_left_out_is_asked_for_once_i_am_there_one_at_a_time() {
    let waits = vec![with_text(1, ""), with_text(2, "")];
    let mut hotline = hotline(waits, Vec::new());
    let there = takes(&mut hotline, HotlineInput::Place(Shown::InFront));
    assert_eq!(there, [asks_for_the_text(1)]);
    assert_eq!(does(&mut hotline, HotlineCommand::Next), []);

    let next = takes(&mut hotline, answers(1, Ok(listed(1, "0123456789"))));
    assert_eq!(next, [asks_for_the_text(2)]);
    assert_eq!(texts(&hotline)[0], ("0123456789".to_owned(), None));

    // The daemon does not have it.
    assert_eq!(hotline.view().rows[1].lacks, Some(NoTextYet::OnItsWay));
    assert_eq!(takes(&mut hotline, answers(2, Err(NoText::Never))), []);
    assert_eq!(hotline.wakes_at(), None);
    assert_eq!(hotline.view().rows[1].lacks, Some(NoTextYet::NobodyHasIt));
}

#[test]
fn a_text_that_nobody_answers_for_holds_up_no_other_one() {
    let waits = vec![with_text(1, ""), with_text(2, "")];
    let mut hotline = hotline(waits, Vec::new());
    takes(&mut hotline, HotlineInput::Place(Shown::InFront));

    let next = takes(&mut hotline, answers(1, Err(NoText::NotNow)));
    assert_eq!(next, [asks_for_the_text(2)]);
    let found = takes(&mut hotline, answers(2, Ok(listed(2, "0123456789"))));
    assert_eq!(found, [], "the first one rests");

    let again = hotline.wakes_at().expect("it asks again");
    let asks = hotline.handle(HotlineInput::TimePassed, again);
    assert_eq!(asks, [asks_for_the_text(1)]);
}

#[test]
fn a_text_that_nobody_could_say_is_asked_for_again_after_a_while() {
    let mut hotline = hotline(vec![with_text(1, "")], Vec::new());
    takes(&mut hotline, HotlineInput::Place(Shown::InFront));

    assert_eq!(takes(&mut hotline, answers(1, Err(NoText::NotNow))), []);
    let again = hotline.wakes_at().expect("it asks again");
    assert!(again > now());
    let asks = hotline.handle(HotlineInput::TimePassed, again);
    assert_eq!(asks, [asks_for_the_text(1)]);
}

#[test]
fn the_fixtures_have_a_safehouse_for_each_question_with_that_question_in_it() {
    let me = "dev".parse().unwrap();
    let safehouses = fixtures::safehouses_at(now(), &me);
    let went_on = fixtures::went_on_at(now());
    let went_on = went_on.into_iter().map(|it| it.question);
    for question in fixtures::waiting_at(now()).into_iter().chain(went_on) {
        assert!(safehouses.iter().any(|it| it.id == question.safehouse));
        let messages = fixtures::messages_at(&question.safehouse, now()).unwrap();
        let mut messages = messages.messages.iter();
        assert!(messages.any(|it| it.message.as_ref().unwrap().id == question.message));
    }
}
