//! What the daemon says of the questions, and what the screen makes of it.

use chrono::TimeDelta;
use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_questions::{
    AnsweredWhere, Asked, ItemId, Kind, QuestionsCommand, QuestionsEvent, QuestionsInput,
    QuestionsMessage, QuestionsState, RowIs, RowView, Shown, Stands, Terminals, fixtures, words,
};
use komrade_hq_shell::{Connection, Timestamp, Zone};
use komrade_kernel::SessionId;
use komrade_questions_api as api;
use komrade_questions_api::{OpenQuestions, PartGiven, QuestionText, QuestionsChange};

fn at(seconds: i64) -> Timestamp {
    Timestamp::UNIX_EPOCH + TimeDelta::seconds(1_000 + seconds)
}

fn asker(session: &str) -> api::Asker {
    api::Asker {
        session: SessionId::from(session),
        address: "claude@gadgets/store".parse().ok(),
        helper: None,
    }
}

/// A question of this name with two answers, of which the second is recommended.
fn asked(name: &str, seconds: i64) -> api::OpenQuestion {
    let choice = |answer| api::Choice {
        answer: QuestionText::new(answer),
        leads_to: None,
    };
    let part = api::Part {
        text: QuestionText::new("Which colour?"),
        title: None,
        choices: vec![choice("Red"), choice("Blue")],
        background: None,
        advice: Some(api::Advice::Recommends {
            answer: 2,
            why: None,
        }),
        pick: api::Pick::One,
        is_cut: true,
    };
    api::OpenQuestion {
        question: api::Question {
            id: fixtures::id_of(name),
            asker: asker("a1b2c3d4"),
            refs: Vec::new(),
            standing: api::Standing::StandsStill,
            facts: api::Facts::default(),
            code: vec![],
            asked: api::Asked::Choice { parts: vec![part] },
            asked_at: at(seconds),
        },
        sent: None,
        answered: api::AnsweredWhere::Here,
    }
}

fn answered(name: &str, answered: api::AnsweredWhere) -> api::OpenQuestion {
    let given = PartGiven {
        answers: [1].into(),
        words: None,
    };
    api::OpenQuestion {
        sent: Some(api::Sent {
            given: vec![given],
            at: at(5),
        }),
        answered,
        ..asked(name, 0)
    }
}

fn all(questions: Vec<api::OpenQuestion>) -> OpenQuestions {
    OpenQuestions {
        questions,
        terminals: Terminals::Known,
        ..OpenQuestions::default()
    }
}

fn snapshot(state: OpenQuestions) -> QuestionsMessage {
    StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(1),
        revision: Revision::new(1),
        state,
    })
}

fn change(change: QuestionsChange) -> QuestionsMessage {
    StreamMessage::Change(Change {
        revision: Revision::new(2),
        change,
    })
}

/// What is said of whoever asks, two minutes later.
fn standing_of(row: &RowView) -> Option<(&'static str, String)> {
    let RowIs::Open { standing, .. } = row.is else {
        return None;
    };
    words::standing(standing, at(121))
}

/// The stream ended at `now`.
fn is_cut_off(questions: &mut QuestionsState, now: i64) {
    let stands = Stands {
        connection: Connection::Connecting,
        live_at: Some(at(now)),
    };
    questions.handle(QuestionsInput::Stands(stands), at(now));
}

/// The stream is open again at `now` and says that, as the window hands it on.
fn is_back(questions: &mut QuestionsState, state: OpenQuestions, now: i64) -> Vec<QuestionsEvent> {
    let mut events = questions.handle(QuestionsInput::Said(snapshot(state)), at(now));
    events.extend(questions.handle(fixtures::live_at(at(now)), at(now)));
    events
}

#[test]
fn only_what_i_am_told_of_the_stream_says_that_it_is_live() {
    let mut questions = with(OpenQuestions::default());
    is_cut_off(&mut questions, 1);
    let as_of = Some(at(1));
    let said = snapshot(OpenQuestions::default());
    questions.handle(QuestionsInput::Said(said), at(2));
    let connecting = Some(komrade_hq_questions::NotKnown::Connecting { as_of });
    assert_eq!(questions.view().not_known, connecting);
    questions.handle(fixtures::live_at(at(2)), at(2));
    assert_eq!(questions.view().not_known, None);
}

/// The list in front, once the daemon said that.
fn with(state: OpenQuestions) -> QuestionsState {
    let mut questions = QuestionsState::default();
    questions.handle(fixtures::live_at(at(0)), at(0));
    questions.handle(QuestionsInput::Shown(Shown::List), at(0));
    questions.handle(QuestionsInput::Said(snapshot(state)), at(0));
    // It opens the first one.
    questions.handle(QuestionsInput::Command(QuestionsCommand::GoOn), at(0));
    questions
}

#[test]
fn a_question_of_the_daemon_has_a_row_with_all_that_it_says() {
    let questions = with(all(vec![asked("later", 9), asked("first", 1)]));
    let row = &questions.view().rows[0];
    assert_eq!(row.question.id, ItemId::Question(fixtures::id_of("first")));
    assert!(row.takes_an_answer());
    let [part] = row.question.parts() else {
        panic!("it has one part")
    };
    assert_eq!(part.recommends(), Some((2, None)), "nobody says why");
    assert!(part.is_cut);
    assert_eq!(standing_of(row).unwrap().1, "2m");
}

/// The same question as [`asked`], as `komrade ask` can say it.
fn asked_with(facts: api::Facts) -> api::OpenQuestion {
    let mut open = asked("a", 0);
    open.question.facts = facts;
    open.question.standing = api::Standing::WorksOn;
    open
}

fn undone(undoing: api::Undoing) -> api::OpenQuestion {
    asked_with(api::Facts {
        undoing: Some(undoing),
        ..api::Facts::default()
    })
}

#[test]
fn what_an_agent_says_around_its_question_is_on_the_screen() {
    let text = |it: &str| Some(QuestionText::new(it));
    let facts = api::Facts {
        holds_up: text("The release"),
        without_an_answer: text("I take red"),
        undoing: Some(api::Undoing::CanBeUndone),
    };
    let mut open = asked_with(facts.clone());
    let key = "SHOP-41".parse().unwrap();
    open.question.refs = vec![api::QuestionRef::Ticket { key }, api::QuestionRef::Unknown];
    let api::Asked::Choice { parts } = &mut open.question.asked else {
        panic!("it is a choice")
    };
    parts[0].background = text("It is for the door");
    parts[0].advice = Some(api::Advice::Recommends {
        answer: 1,
        why: text("It stands out"),
    });

    let questions = with(all(vec![open]));
    let row = &questions.view().rows[0];
    assert_eq!(row.question.facts, facts);
    assert_eq!(row.question.kind(), Kind::Question);
    let references = row.question.references.iter().map(words::reference);
    assert_eq!(references.collect::<Vec<_>>(), ["SHOP-41"]);
    let part = &row.question.parts()[0];
    assert_eq!(part.more, text("It is for the door"));
    let why = text("It stands out");
    assert_eq!(part.recommends(), Some((1, why.as_ref())));
    assert_eq!(standing_of(row).unwrap().0, "works on");
}

#[test]
fn a_final_question_of_the_daemon_is_answered_by_its_number_and_never_by_enter() {
    // One of which a newer komrade says something that this one does not know may be as final.
    for undoing in [api::Undoing::Final, api::Undoing::Unknown] {
        let mut questions = with(all(vec![undone(undoing)]));
        let row = &questions.view().rows[0];
        assert_eq!(row.question.kind(), Kind::Final);
        assert!(row.question.parts()[0].recommends().is_some());
        for command in [
            QuestionsCommand::GoOn,
            QuestionsCommand::Say(komrade_hq_questions::Saying::YouDecide),
        ] {
            questions.handle(QuestionsInput::Command(command), at(5));
            assert!(questions.view().rows[0].mine.is_none(), "{undoing:?}");
        }
        questions.handle(QuestionsInput::Command(QuestionsCommand::Choose(2)), at(6));
        assert!(questions.view().rows[0].mine.is_some(), "{undoing:?}");
    }

    let mut questions = with(all(vec![undone(api::Undoing::CanBeUndone)]));
    questions.handle(QuestionsInput::Command(QuestionsCommand::GoOn), at(5));
    assert!(questions.view().rows[0].mine.is_some());
}

#[test]
fn a_clock_that_is_set_back_holds_no_number_of_a_final_question() {
    let mut questions = with(all(vec![undone(api::Undoing::Final)]));
    let choose = QuestionsInput::Command(QuestionsCommand::Choose(2));
    questions.handle(choose, at(-600));
    assert!(questions.view().rows[0].mine.is_some());
}

#[test]
fn what_a_newer_daemon_says_and_this_app_does_not_know_is_not_guessed() {
    let mut open = asked("a", 0);
    open.question.standing = api::Standing::Unknown;
    if let api::Asked::Choice { parts } = &mut open.question.asked {
        parts[0].advice = Some(api::Advice::Unknown);
    }
    let mut questions = with(all(vec![open]));
    let row = &questions.view().rows[0];
    assert_eq!(standing_of(row), None);
    assert_eq!(row.question.parts()[0].recommends(), None);
    questions.handle(QuestionsInput::Command(QuestionsCommand::GoOn), at(5));
    assert!(questions.view().rows[0].mine.is_none());
}

#[test]
fn who_stands_still_in_a_terminal_has_a_row_too_and_all_are_counted() {
    let on = |session: &str, on| api::InTerminal {
        asker: asker(session),
        on,
        wants: None,
        since: at(0),
    };
    let mut helper = on("s1", api::StandsStillOn::Permission);
    helper.asker.helper = Some("a7".to_owned());
    let in_terminals = vec![
        on("s1", api::StandsStillOn::Permission),
        helper,
        on("s2", api::StandsStillOn::Login),
        on("s3", api::StandsStillOn::Question),
        on("s4", api::StandsStillOn::Unknown),
        on("s5", api::StandsStillOn::Mail),
    ];
    let state = OpenQuestions {
        in_terminals,
        ..all(vec![asked("a", 0)])
    };
    let waiting = state.waiting().total();
    let questions = with(state);
    let view = questions.view();
    assert_eq!((view.rows.len(), view.waits), (7, waiting));
    let kinds = view.rows.iter().map(|it| it.question.kind());
    let count = |kind| kinds.clone().filter(|it| *it == kind).count();
    assert_eq!(count(Kind::Permission), 2);
    assert_eq!((count(Kind::Alarm), count(Kind::SomethingElse)), (2, 2));
}

#[test]
fn a_permission_is_shown_with_the_whole_command_that_waits_for_it() {
    let command = "cargo test \\\n  --all";
    let waits = |wants: Option<&str>| api::InTerminal {
        asker: asker("s1"),
        on: api::StandsStillOn::Permission,
        wants: wants.map(api::QuestionText::new),
        since: at(0),
    };
    for wants in [Some(command), None] {
        let state = OpenQuestions {
            in_terminals: vec![waits(wants)],
            ..all(Vec::new())
        };
        let questions = with(state);
        let expected = Asked::Permission {
            wants: wants.map(api::QuestionText::new),
        };
        assert_eq!(questions.view().rows[0].question.asked, expected);
    }
}

#[test]
fn a_command_stands_next_to_the_question_with_a_mark_where_a_line_ended_and_nobody_recommends_it() {
    let row = |wants: Option<&str>| {
        let waits = api::InTerminal {
            asker: asker("s1"),
            on: api::StandsStillOn::Permission,
            wants: wants.map(api::QuestionText::new),
            since: at(0),
        };
        with(OpenQuestions {
            in_terminals: vec![waits],
            ..all(Vec::new())
        })
        .view()
        .rows[0]
            .clone()
    };
    for (command, expected) in [
        ("echo ok\nrm -rf x\n", "echo ok ⏎ rm -rf x"),
        ("echo ok\r\n\n\t rm  -rf x", "echo ok ⏎ rm -rf x"),
        ("echo ok\rrm -rf x", "echo ok ⏎ rm -rf x"),
        ("rm -rf x", "rm -rf x"),
    ] {
        let row = row(Some(command));
        let wants = words::wants(&row.question);
        assert_eq!(wants.as_deref(), Some(expected), "{command:?}");
        let zone = Zone::new(|_| chrono::FixedOffset::east_opt(0).expect("a zone"));
        let (answer, _) = words::answer_and_when(&row, at(60), zone);
        assert_eq!(answer, words::InTheAnswer::Nothing);
    }
    assert_eq!(words::wants(&row(None).question), None);
}

#[test]
fn a_question_that_nobody_took_my_answer_to_waits_for_me_again_in_its_terminal() {
    let mut questions = with(all(vec![answered("a", api::AnsweredWhere::Here)]));
    assert_eq!(questions.view().waits, 0);
    assert!(!questions.view().rows[0].is_open());

    let question = Box::new(answered("a", api::AnsweredWhere::InItsTerminal));
    let silent = change(QuestionsChange::QuestionChanged { question });
    let events = questions.handle(QuestionsInput::Said(silent), at(60));
    assert!(events.contains(&QuestionsEvent::Waits(1)));
    let row = &questions.view().rows[0];
    assert!(row.is_open() && !row.takes_an_answer());
}

#[test]
fn a_question_that_ended_stays_on_its_row_and_an_answer_to_it_names_it_also_when_i_was_away() {
    for shown in [Shown::List, Shown::Away] {
        let mut questions = with(all(vec![asked("a", 0)]));
        let give = QuestionsInput::Command(QuestionsCommand::Choose(2));
        questions.handle(give, at(2));
        questions.handle(QuestionsInput::Shown(shown), at(3));
        let over = Box::new(api::Over {
            changes: Vec::new(),
            question: asked("a", 0).question,
            sent: None,
            how: api::How::WentOn,
            at: at(4),
        });
        let left = change(QuestionsChange::QuestionLeft { over });
        let events = questions.handle(QuestionsInput::Said(left), at(4));
        let rows = &questions.view().rows;
        assert!(rows.iter().all(|it| it.is == RowIs::Left));
        assert_eq!(rows.is_empty(), shown == Shown::Away);

        let told = events.iter().find_map(|it| match it {
            QuestionsEvent::NotAnswered { reason, .. } => Some(reason),
            _ => None,
        });
        let reason = told.expect("it is told");
        assert!(reason.contains("Blue"), "{reason}");

        // What I said about it goes with the question.
        let id = asked("a", 0).question.id;
        let deleted = QuestionsChange::QuestionDeleted { id: id.clone() };
        let events = questions.handle(QuestionsInput::Said(change(deleted)), at(5));
        let over = QuestionsEvent::NotAnsweredIsOver {
            question: id,
            nth: 1,
        };
        assert!(events.contains(&over), "{events:?}");
    }
}

#[test]
fn an_answer_from_elsewhere_that_is_another_one_than_mine_is_told_with_what_counts() {
    let mut questions = with(all(vec![asked("a", 0)]));
    let give = QuestionsInput::Command(QuestionsCommand::Choose(2));
    questions.handle(give, at(2));
    let question = Box::new(answered("a", api::AnsweredWhere::Here));
    let answered = change(QuestionsChange::QuestionChanged { question });
    let events = questions.handle(QuestionsInput::Said(answered), at(3));
    let told = events.iter().find_map(|it| match it {
        QuestionsEvent::NotAnswered { reason, .. } => Some(reason),
        _ => None,
    });
    let reason = told.expect("it is told");
    assert!(
        reason.contains("Red") && reason.contains("Blue"),
        "{reason}"
    );
}

#[test]
fn an_answer_that_never_left_is_told_when_its_question_ended_while_hq_was_cut_off_for_long() {
    let mut questions = with(all(vec![asked("a", 0)]));
    let give = QuestionsInput::Command(QuestionsCommand::Choose(2));
    questions.handle(give, at(2));
    questions.handle(QuestionsInput::Shown(Shown::Away), at(3));
    is_cut_off(&mut questions, 3);
    questions.handle(QuestionsInput::TimePassed, at(10));

    // The daemon does not tell any more what ended then.
    let events = is_back(&mut questions, all(Vec::new()), 900);
    let question = fixtures::id_of("a");
    assert!(events.contains(&QuestionsEvent::LooksUp {
        question: question.clone()
    }));
    let said = komrade_hq_questions::LookedUp::IsOver { counts: None };
    let events = questions.handle(QuestionsInput::LookedUp { question, said }, at(901));
    let told = events.iter().find_map(|it| match it {
        QuestionsEvent::NotAnswered { reason, .. } => Some(reason),
        _ => None,
    });
    let reason = told.expect("it is told");
    assert!(reason.contains("Blue"), "{reason}");
}

#[test]
fn the_number_is_the_one_of_the_daemon_less_what_i_answered_here() {
    let state = all(vec![
        asked("a", 0),
        asked("b", 1),
        answered("c", api::AnsweredWhere::InItsTerminal),
        answered("d", api::AnsweredWhere::Here),
    ]);
    assert_eq!(state.waiting().total(), 3);
    let mut questions = with(state);
    assert_eq!(questions.view().waits, 3);
    let give = QuestionsInput::Command(QuestionsCommand::GoTo(ItemId::Question(fixtures::id_of(
        "a",
    ))));
    questions.handle(give, at(1));
    questions.handle(QuestionsInput::Command(QuestionsCommand::Choose(2)), at(5));
    assert_eq!(questions.view().waits, 2);
}

#[test]
fn a_daemon_that_starts_again_with_an_empty_list_drops_no_answer_of_mine() {
    let mut questions = with(all(vec![asked("a", 0)]));
    let give = QuestionsInput::Command(QuestionsCommand::Choose(2));
    questions.handle(give, at(2));
    is_cut_off(&mut questions, 3);
    let events = is_back(&mut questions, all(Vec::new()), 4);
    let is_told = |it: &QuestionsEvent| matches!(it, QuestionsEvent::NotAnswered { .. });
    assert!(!events.iter().any(is_told));
    questions.handle(QuestionsInput::TimePassed, at(10));

    let events = is_back(&mut questions, all(vec![asked("a", 0)]), 12);
    let is_sent = |it: &QuestionsEvent| matches!(it, QuestionsEvent::Answer { .. });
    assert!(events.iter().any(is_sent));
}

#[test]
fn a_kind_that_the_app_does_not_know_is_answered_in_its_terminal() {
    let mut unknown = asked("a", 0);
    unknown.question.asked = api::Asked::Unknown;
    let questions = with(all(vec![unknown]));
    let row = &questions.view().rows[0];
    assert_eq!(row.question.asked, Asked::SomethingElse);
    let is_in_its_terminal = matches!(
        row.is,
        RowIs::Open {
            answered: AnsweredWhere::InItsTerminal,
            ..
        }
    );
    assert!(is_in_its_terminal);
}

#[test]
fn an_empty_list_says_when_it_is_not_known_of_every_agent_whether_it_waits() {
    assert_eq!(with(all(Vec::new())).view().terminals, Terminals::Known);
    let not_known = with(OpenQuestions::default());
    assert_eq!(not_known.view().terminals, Terminals::NotKnown);
}

#[test]
fn an_agent_that_could_not_be_woken_says_so_and_what_i_can_do() {
    let id = ItemId::Terminal {
        session: SessionId::from("b7b8b9c0"),
        helper: None,
    };
    let mut open = fixtures::open_at(at(0)).into_iter();
    let not_woken = open.find(|it| it.question.id == id).unwrap();

    let Asked::Alarm { title, more } = &not_woken.question.asked else {
        panic!("it is something that I have to do");
    };
    assert_eq!(title.as_str(), "Could not be woken for its mail");
    let more = more.as_ref().unwrap().as_str();
    assert_eq!(more, "Write anything to it, and it has its mail.");
    assert_eq!(not_woken.answered, AnsweredWhere::InItsTerminal);
    assert!(not_woken.waits_for_me);

    let mut questions = QuestionsState::default();
    questions.handle(fixtures::live_at(at(0)), at(0));
    let open = fixtures::open_at(at(0));
    questions.handle(QuestionsInput::Open(open), at(0));
    questions.handle(QuestionsInput::Shown(Shown::List), at(0));
    // What I have to do is no question, so its line has the name alone.
    for row in &questions.view().rows {
        let expected = match row.question.kind() {
            Kind::Alarm => None,
            _ => Some("asks"),
        };
        assert_eq!(words::asks_or_asked(row), expected);
    }
}
