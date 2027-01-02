//! What the screen lists, and where I am on it.

use chrono::TimeDelta;
use komrade_control_api::{Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_prose::{Block, Limits, WebPage, What};
use komrade_hq_questions::{
    ANSWERS_REST_FOR, AnsweredWhere, Asked, COMES_IN, Filter, ItemId, Kept, Kind, NotKnown,
    OpenQuestion, QuestionsCommand, QuestionsEvent, QuestionsInput, QuestionsState, RowIs, Section,
    Shown, Standing, Stands, fixtures, words,
};
use komrade_hq_shell::{Connection, Focus, Timestamp, Zone};
use komrade_kernel::SessionId;
use komrade_questions_api::{QuestionText, ReadLog};
use komrade_sessions_api::{Place, Session, SessionList, TerminalState};

fn at(minutes: i64) -> Timestamp {
    Timestamp::UNIX_EPOCH + TimeDelta::minutes(minutes)
}

fn id(name: &str) -> ItemId {
    ItemId::Question(fixtures::id_of(name))
}

/// A question of this name, whose agent stands still since that minute.
fn asked(name: &str, since: i64) -> OpenQuestion {
    let open = fixtures::open_at(at(0));
    let like = open.into_iter().find(|it| it.question.id == id("backup"));
    let mut question = like.expect("one to choose in");
    question.question.id = id(name);
    question.question.asked_at = at(since);
    question.standing = Standing::StandsStill { since: at(since) };
    question
}

/// The screen in front, with these.
fn with(open: Vec<OpenQuestion>) -> QuestionsState {
    let mut state = QuestionsState::default();
    state.handle(fixtures::live_at(at(0)), at(0));
    state.handle(QuestionsInput::Open(open), at(0));
    state.handle(QuestionsInput::Shown(Shown::List), at(0));
    state
}

/// The stream stands so, and was live until that minute.
fn stands(state: &mut QuestionsState, connection: Connection, until: i64) {
    let live_at = Some(at(until));
    let stands = Stands {
        connection,
        live_at,
    };
    state.handle(QuestionsInput::Stands(stands), at(until));
}

fn does(state: &mut QuestionsState, command: QuestionsCommand) -> Vec<QuestionsEvent> {
    state.handle(QuestionsInput::Command(command), at(0))
}

fn rows(state: &QuestionsState) -> Vec<ItemId> {
    let rows = state.view().rows.iter();
    rows.map(|it| it.question.id.clone()).collect()
}

fn selected(state: &QuestionsState) -> Option<ItemId> {
    state.view().selected.clone()
}

/// What the decision log of the fixtures says at first.
fn decided() -> QuestionsInput {
    let read = ReadLog::default();
    let said = fixtures::log_at(at(60 * 24 * 10), &read);
    QuestionsInput::LogRead { read, said }
}

#[test]
fn who_stands_still_longest_is_first_and_who_works_on_is_last() {
    let works_on = OpenQuestion {
        standing: Standing::WorksOn,
        ..asked("works", 1)
    };
    let nobody_knows = OpenQuestion {
        standing: Standing::NotKnown,
        ..asked("quiet", 0)
    };
    let state = with(vec![nobody_knows, asked("b", 9), works_on, asked("a", 5)]);
    let order = ["a", "b", "works", "quiet"].map(id);
    assert_eq!(rows(&state), order);
    assert_eq!(selected(&state), Some(id("a")));
}

#[test]
fn what_holds_something_up_is_the_first_group_and_one_that_comes_has_a_group_at_the_end() {
    let holds_up = |name, since| {
        let mut open = asked(name, since);
        open.question.facts.holds_up = Some(QuestionText::new("#108 cannot be merged"));
        open
    };
    let works_on = || OpenQuestion {
        standing: Standing::WorksOn,
        ..asked("w", 0)
    };
    let mut state = with(vec![works_on(), asked("a", 1), holds_up("h", 5)]);
    let sections = |state: &QuestionsState| -> Vec<_> {
        let rows = state.view().rows.iter();
        rows.map(|it| it.section.expect("it is open")).collect()
    };
    let first = [
        Section::HoldsSomethingUp,
        Section::StandsStill,
        Section::CanWait,
    ];
    assert_eq!(rows(&state), ["h", "a", "w"].map(id));
    assert_eq!(sections(&state), first);

    // Its agent stands still now, and its row stays where it is all the same.
    let now = vec![
        asked("w", 6),
        asked("a", 1),
        holds_up("h", 5),
        holds_up("n", 0),
    ];
    state.handle(QuestionsInput::Open(now), at(7));
    assert_eq!(rows(&state), ["h", "a", "w", "n"].map(id));
    assert_eq!(sections(&state)[..3], first);
    assert_eq!(sections(&state)[3], Section::CameSince);
}

#[test]
fn no_row_moves_while_i_am_there_and_the_next_time_they_are_in_order() {
    let mut state = with(vec![asked("a", 5), asked("b", 9)]);
    let events = state.handle(
        QuestionsInput::Open(vec![asked("b", 9), asked("d", 4), asked("c", 1)]),
        at(0),
    );
    assert!(events.contains(&QuestionsEvent::Waits(3)));
    assert_eq!(rows(&state), ["a", "b", "c", "d"].map(id));
    assert_eq!(state.view().rows[0].is, RowIs::Left);
    assert_eq!(selected(&state), Some(id("a")), "I am at it still");

    state.handle(QuestionsInput::Shown(Shown::BehindAnotherPlace), at(0));
    assert_eq!(rows(&state).len(), 4, "I come back to them as they were");

    state.handle(QuestionsInput::Shown(Shown::Away), at(0));
    state.handle(QuestionsInput::Shown(Shown::List), at(0));
    assert_eq!(rows(&state), ["c", "d", "b"].map(id));
    assert_eq!(selected(&state), Some(id("c")));
}

#[test]
fn the_keys_go_through_the_rows_and_stay_at_both_ends() {
    let mut state = with(vec![asked("a", 1), asked("b", 2)]);
    for (command, to) in [
        (QuestionsCommand::Previous, "a"),
        (QuestionsCommand::Next, "b"),
        (QuestionsCommand::Next, "b"),
        (QuestionsCommand::GoTo(id("a")), "a"),
        (QuestionsCommand::GoTo(id("nowhere")), "a"),
    ] {
        assert_eq!(does(&mut state, command), []);
        assert_eq!(selected(&state), Some(id(to)));
    }
}

#[test]
fn a_question_that_comes_into_the_silence_waits_until_i_ask_for_it() {
    let mut state = with(Vec::new());
    assert_eq!((selected(&state), state.view().came), (None, 0));

    state.handle(QuestionsInput::Open(vec![asked("a", 1)]), at(0));
    assert_eq!((selected(&state), state.view().came), (None, 1));
    let enter = state.command_for("enter", Focus::Tab).expect("it goes on");
    assert_eq!(does(&mut state, enter.clone()), []);
    assert_eq!(selected(&state), Some(id("a")));
    assert_eq!(does(&mut state, enter.clone()), [], "I pressed it twice");
    let later = at(0) + COMES_IN;
    let events = state.handle(QuestionsInput::Command(enter), later);
    assert_eq!(events, [QuestionsEvent::Waits(0)], "now it is answered");
    assert!(state.view().rows[0].mine.is_some());
}

#[test]
fn enter_goes_back_from_the_silence_and_not_while_nobody_says_what_is_open() {
    let go_on = || QuestionsCommand::GoOn;
    assert_eq!(does(&mut with(Vec::new()), go_on()), [QuestionsEvent::Done]);

    let mut state = QuestionsState::default();
    state.handle(fixtures::live_at(at(0)), at(0));
    state.handle(QuestionsInput::Shown(Shown::List), at(0));
    assert_eq!(state.view().not_known, Some(NotKnown::NotSaidYet));
    assert_eq!(does(&mut state, go_on()), []);
    stands(&mut state, Connection::NotServed, 0);
    assert_eq!(state.view().not_known, Some(NotKnown::NotServed));

    state.handle(QuestionsInput::Open(vec![asked("a", 1)]), at(0));
    assert_eq!(selected(&state), Some(id("a")), "nothing was silent before");
}

#[test]
fn nobody_says_that_nothing_waits_while_the_daemon_is_away() {
    let mut state = with(Vec::new());
    assert_eq!(state.view().not_known, None);

    stands(&mut state, Connection::NoDaemon, 5);
    let as_of = Some(at(5));
    let no_daemon = Some(NotKnown::NoDaemon { as_of });
    assert_eq!(state.view().instead_of_the_silence(), no_daemon);
    assert_eq!(state.view().may_be_old(), None, "it is said once");
    let enter = does(&mut state, QuestionsCommand::GoOn);
    assert_eq!(enter, [], "it is no silence to go back from");

    state.handle(QuestionsInput::Open(Vec::new()), at(9));
    stands(&mut state, Connection::Live, 9);
    assert_eq!(state.view().not_known, None);
    let enter = does(&mut state, QuestionsCommand::GoOn);
    assert_eq!(enter, [QuestionsEvent::Done]);
}

#[test]
fn questions_stay_while_the_daemon_is_away_and_say_of_when_they_are() {
    let mut state = with(vec![asked("a", 1), asked("b", 2)]);
    stands(&mut state, Connection::NoDaemon, 5);
    assert_eq!(rows(&state), ["a", "b"].map(id));
    assert_eq!(selected(&state), Some(id("a")));
    state.handle(QuestionsInput::TimePassed, at(6));
    let as_of = Some(at(5));
    assert_eq!(
        state.view().may_be_old(),
        Some(NotKnown::NoDaemon { as_of })
    );
    assert_eq!(state.view().instead_of_the_silence(), None);

    state.handle(QuestionsInput::Open(vec![asked("a", 1)]), at(9));
    stands(&mut state, Connection::Live, 9);
    assert_eq!(state.view().may_be_old(), None);
}

#[test]
fn a_click_that_the_line_over_the_question_moved_answers_nothing() {
    let mut state = with(vec![asked("a", 1)]);
    let clicks = |state: &mut QuestionsState, now: Timestamp| {
        state.handle(QuestionsInput::Command(QuestionsCommand::Choose(1)), now);
        state.view().rows[0].mine.is_some()
    };
    does(&mut state, QuestionsCommand::GoOn);
    stands(&mut state, Connection::Connecting, 5);
    let comes = state.wakes_at().expect("the line comes by itself");
    state.handle(QuestionsInput::TimePassed, comes);
    assert!(state.view().may_be_old().is_some());
    assert!(!clicks(&mut state, comes));

    stands(&mut state, Connection::NoDaemon, 5);
    state.handle(QuestionsInput::TimePassed, comes);
    assert!(
        clicks(&mut state, comes + ANSWERS_REST_FOR),
        "it is one line still"
    );
}

#[test]
fn a_stream_that_ends_and_is_back_at_once_brings_no_line_and_keeps_no_click_from_answering() {
    let mut state = with(vec![asked("a", 1)]);
    does(&mut state, QuestionsCommand::GoOn);
    for minute in 5..9 {
        stands(&mut state, Connection::Connecting, minute);
        assert_eq!(state.view().may_be_old(), None);
        state.handle(QuestionsInput::Open(vec![asked("a", 1)]), at(minute));
        stands(&mut state, Connection::Live, minute);
        assert_eq!(state.view().may_be_old(), None);
    }
    let choose = QuestionsInput::Command(QuestionsCommand::Choose(1));
    state.handle(choose, at(8));
    assert!(state.view().rows[0].mine.is_some());
}

#[test]
fn what_came_into_the_silence_can_be_gone_to_while_the_daemon_is_away() {
    let mut state = with(Vec::new());
    state.handle(QuestionsInput::Open(vec![asked("a", 1)]), at(0));
    stands(&mut state, Connection::NoDaemon, 5);
    assert_eq!((selected(&state), state.view().came), (None, 1));
    assert_eq!(state.view().instead_of_the_silence(), None);

    assert_eq!(does(&mut state, QuestionsCommand::GoOn), []);
    assert_eq!(selected(&state), Some(id("a")));
}

#[test]
fn what_is_decided_has_a_place_of_its_own_and_i_come_back_to_the_question_that_i_was_at() {
    let mut state = with(vec![asked("a", 1), asked("b", 2)]);
    does(&mut state, QuestionsCommand::Next);
    does(&mut state, QuestionsCommand::ToggleDecided);
    assert_eq!(state.view().filter, Filter::Decided);
    assert_eq!(state.view().kept, Kept::NotSaidYet);
    assert_eq!((rows(&state).len(), state.view().waits), (0, 2));

    state.handle(decided(), at(0));
    assert_eq!(state.view().kept, Kept::Kept);
    assert_eq!(selected(&state), Some(id("missed")), "the newest one");
    does(&mut state, QuestionsCommand::Next);
    assert_eq!(selected(&state), Some(id("format")));

    does(&mut state, QuestionsCommand::ToggleDecided);
    assert_eq!(selected(&state), Some(id("b")));
}

#[test]
fn a_question_that_i_answered_is_not_counted() {
    let mut state = with(vec![asked("a", 1)]);
    let mut answered = asked("a", 1);
    answered.sent = Some(komrade_hq_questions::Sent {
        given: Vec::new(),
        at: at(3),
    });
    answered.waits_for_me = false;
    let events = state.handle(QuestionsInput::Open(vec![answered]), at(0));
    assert!(events.contains(&QuestionsEvent::Waits(0)));
    assert!(!state.view().rows[0].is_open());
}

#[test]
fn whatever_is_no_choice_is_answered_in_its_terminal() {
    let state = with(fixtures::open_at(at(60)));
    for row in &state.view().rows {
        let RowIs::Open { answered, .. } = row.is else {
            panic!("each is open")
        };
        let is_a_choice = matches!(row.question.asked, Asked::Choice { .. });
        assert_eq!(answered == AnsweredWhere::Here, is_a_choice);
    }
    let has = |kind| {
        let mut rows = state.view().rows.iter();
        rows.any(|it| it.question.kind() == kind)
    };
    for kind in [
        Kind::Question,
        Kind::Final,
        Kind::Plan,
        Kind::Permission,
        Kind::Alarm,
    ] {
        assert!(has(kind), "the fixtures have one: {kind:?}");
    }
}

#[test]
fn t_goes_to_the_session_that_asks_when_it_is_there() {
    let mut state = with(vec![asked("a", 1)]);
    let go = || QuestionsCommand::GoToSession;
    assert_eq!(does(&mut state, go()), [QuestionsEvent::SessionIsGone]);

    let workspace = "platform/backup-resume".parse().unwrap();
    let session = Session {
        id: SessionId::from("0099aabb"),
        place: Place::Workspace { workspace },
        name: "claude".to_owned(),
        terminal: "platform/backup-resume/0099aabb".to_owned(),
        state: TerminalState::Live,
        directory: "/work".into(),
        branch: None,
        prompt: None,
        started_at: at(0),
        agent: None,
        conversation: None,
        role: komrade_sessions_api::SessionRole::Other,
    };
    let list = SessionList {
        sessions: vec![session],
        terminals: Vec::new(),
    };
    let snapshot = Snapshot {
        run: RunId::from_random_bits(0),
        revision: Revision::new(1),
        state: list,
    };
    state.handle(
        QuestionsInput::Sessions(StreamMessage::Snapshot(snapshot)),
        at(0),
    );
    let asked = does(&mut state, go());
    assert!(matches!(asked[..], [QuestionsEvent::SessionAsked { .. }]));
}

#[test]
fn what_a_question_is_about_is_said_when_somebody_knew_it() {
    let state = with(fixtures::open_at(at(60)));
    let said = |row: usize| -> Vec<_> {
        let references = &state.view().rows[row].question.references;
        references.iter().map(words::reference).collect()
    };
    assert_eq!(said(0), ["#108", "SHOP-41"]);
    assert!(said(1).is_empty());
}

#[test]
fn a_day_is_said_as_i_would() {
    let zone = Zone::new(|_| chrono::FixedOffset::east_opt(3600).unwrap());
    let now = "2026-12-29T14:00:00Z".parse().unwrap();
    let day = |at: &str| words::day(at.parse().unwrap(), now, zone);
    assert_eq!(
        day("2026-12-28T23:30:00Z"),
        "Today",
        "it is past midnight here"
    );
    assert_eq!(day("2026-12-28T10:00:00Z"), "Yesterday");
    assert_eq!(day("2026-12-25T10:00:00Z"), "Friday");
    assert_eq!(day("2026-12-22T10:00:00Z"), "22 December 2026");
    let time = |at: &str| words::time(at.parse().unwrap(), zone);
    assert_eq!(time("2026-12-29T07:52:00Z"), "08:52");
}

#[test]
fn a_decision_from_before_the_clocks_changed_has_the_time_and_the_day_of_then() {
    let brussels = Zone::new(|moment| {
        let is_summer = moment < "2026-10-25T01:00:00Z".parse::<Timestamp>().unwrap();
        chrono::FixedOffset::east_opt(if is_summer { 7200 } else { 3600 }).unwrap()
    });
    let now = "2026-10-26T09:00:00Z".parse().unwrap();
    let answered = "2026-10-24T12:05:00Z".parse().unwrap();
    assert_eq!(words::time(answered, brussels), "14:05");
    let after_midnight = "2026-10-24T22:30:00Z".parse().unwrap();
    assert_eq!(words::day(after_midnight, now, brussels), "Yesterday");
}

#[test]
fn a_daemon_that_is_away_since_yesterday_is_said_with_the_day() {
    let zone = Zone::new(|_| chrono::FixedOffset::east_opt(3600).unwrap());
    let now = "2026-12-29T14:00:00Z".parse().unwrap();
    let since = |at: &str| at.parse().ok();
    let no_daemon = |as_of| words::may_be_old(NotKnown::NoDaemon { as_of }, now, zone);
    assert_eq!(
        no_daemon(since("2026-12-29T07:52:00Z")),
        "No daemon answers now. What came since 08:52 is not known."
    );
    assert_eq!(
        no_daemon(since("2026-12-28T10:00:00Z")),
        "No daemon answers now. What came since 28 Dec 11:00 is not known."
    );
    assert_eq!(
        no_daemon(None),
        "No daemon answers now. What waits for you is not known."
    );
    let as_of = since("2026-12-29T07:52:00Z");
    assert_eq!(
        words::may_be_old(NotKnown::Connecting { as_of }, now, zone),
        "Connecting to the daemon. What came since 08:52 is not known."
    );
}

#[test]
fn what_an_agent_wrote_in_markdown_is_one_line_without_its_marks_in_a_list() {
    let mut question = asked("port", 0).question;
    let Asked::Choice { parts } = &mut question.asked else {
        panic!("one to choose in");
    };
    parts[0].text = QuestionText::new("Return **this** `Vec<Order>`\nor that?\n\n```\nlet a;\n```");
    for choice in &mut parts[0].choices {
        choice.answer = QuestionText::new("The `old` one.");
    }
    assert_eq!(words::asks(&question), "Return this Vec<Order> or that?");
    assert_eq!(
        words::recommended(&question).as_deref(),
        Some("The old one")
    );
}

#[test]
fn a_page_that_a_text_links_to_is_asked_for_and_nothing_is_answered() {
    let mut state = with(vec![asked("port", 0)]);
    let page = WebPage::new("https://example.com/x").expect("a page");
    let asks = does(&mut state, QuestionsCommand::OpenPage(page.clone()));
    assert_eq!(asks, [QuestionsEvent::PageAsked(page)]);
    assert!(state.view().leaves.is_none());
}

#[test]
fn a_type_that_an_agent_wrote_without_marks_is_drawn_whole() {
    let drawn = words::written(
        &QuestionText::new("Return Vec<Order>?"),
        &mut Limits::default(),
    );
    let [
        Block {
            what: What::Text(spans),
            ..
        },
    ] = drawn.as_slice()
    else {
        panic!("one line")
    };
    let says: String = spans.iter().map(|it| it.text.as_str()).collect();
    assert_eq!(says, "Return Vec<Order>?");
}

#[test]
fn what_is_asked_is_as_large_with_the_mark_of_a_heading_as_without() {
    let title =
        |text: &str| words::written_as_a_title(&QuestionText::new(text), &mut Limits::default());
    assert_eq!(title("# Which port?"), title("Which port?"));
}
