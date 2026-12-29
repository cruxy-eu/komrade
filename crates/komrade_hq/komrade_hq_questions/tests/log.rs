//! What is decided, as I read it from the decision log.

use chrono::TimeDelta;
use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_questions::words::Outcome;
use komrade_hq_questions::{
    Ended, Filter, ItemId, Kept, LogSaid, QuestionsCommand, QuestionsEvent, QuestionsInput,
    QuestionsState, Reference, RowIs, Shown, fixtures, words,
};
use komrade_hq_shell::Timestamp;
use komrade_kernel::{ItemNumber, SessionId};
use komrade_questions_api as api;
use komrade_questions_api::{LogPage, QuestionsChange, ReadLog};

fn at(seconds: i64) -> Timestamp {
    Timestamp::UNIX_EPOCH + TimeDelta::seconds(1_000 + seconds)
}

fn over(name: &str, how: api::How) -> api::Over {
    api::Over {
        changes: Vec::new(),
        question: api::Question {
            id: fixtures::id_of(name),
            asker: api::Asker {
                session: SessionId::from("a1b2c3d4"),
                address: None,
                helper: None,
            },
            refs: Vec::new(),
            standing: api::Standing::StandsStill,
            facts: api::Facts::default(),
            asked: api::Asked::Choice { parts: Vec::new() },
            asked_at: at(0),
        },
        sent: None,
        how,
        at: at(1),
    }
}

/// These questions of the log, and the one before which the older ones are.
fn page(names: &[&str], older: Option<&str>) -> LogSaid {
    let questions = names.iter().map(|it| over(it, api::How::WentOn));
    LogSaid::Page(LogPage {
        questions: questions.collect(),
        older: older.map(fixtures::id_of),
        ..LogPage::default()
    })
}

fn before(name: &str) -> ReadLog {
    ReadLog {
        before: Some(fixtures::id_of(name)),
    }
}

/// What is read next.
fn asks(events: &[QuestionsEvent]) -> Option<ReadLog> {
    events.iter().find_map(|it| match it {
        QuestionsEvent::LogAsked(read) => Some(read.clone()),
        _ => None,
    })
}

fn does(state: &mut QuestionsState, command: QuestionsCommand) -> Option<ReadLog> {
    asks(&state.handle(QuestionsInput::Command(command), at(0)))
}

fn reads(state: &mut QuestionsState, read: ReadLog, said: LogSaid) -> Option<ReadLog> {
    asks(&state.handle(QuestionsInput::LogRead { read, said }, at(0)))
}

fn has(state: &QuestionsState, names: &[&str]) -> bool {
    let rows = state.view().rows.iter().map(|it| it.question.id.clone());
    let named = names.iter().map(|it| ItemId::Question(fixtures::id_of(it)));
    rows.eq(named)
}

/// `Decided` in front, whose log was asked for.
fn at_decided() -> QuestionsState {
    let mut state = QuestionsState::default();
    state.handle(QuestionsInput::Shown(Shown::List), at(0));
    let read = does(&mut state, QuestionsCommand::Show(Filter::Decided));
    assert_eq!(read, Some(ReadLog::default()));
    state
}

fn something_ends(state: &mut QuestionsState) -> Option<ReadLog> {
    let over = Box::new(over("z", api::How::WentOn));
    let left = StreamMessage::Change(Change {
        revision: Revision::new(2),
        change: QuestionsChange::QuestionLeft { over },
    });
    asks(&state.handle(QuestionsInput::Said(left), at(0)))
}

#[test]
fn the_last_one_leads_to_those_before_it_which_are_asked_for_once() {
    let mut state = at_decided();
    let next = reads(&mut state, ReadLog::default(), page(&["d", "c"], Some("c")));
    assert_eq!(next, None);
    assert!(state.view().has_older);
    let older = does(&mut state, QuestionsCommand::Next);
    assert_eq!(older, Some(before("c")));
    assert_eq!(does(&mut state, QuestionsCommand::ShowOlder), None);

    reads(&mut state, before("c"), page(&["b", "a"], None));
    assert!(has(&state, &["d", "c", "b", "a"]));
    assert!(!state.view().has_older);
    assert_eq!(does(&mut state, QuestionsCommand::ShowOlder), None);
}

#[test]
fn what_ends_while_i_look_is_read_and_the_older_ones_stay() {
    let mut state = at_decided();
    reads(&mut state, ReadLog::default(), page(&["c", "b"], Some("b")));
    does(&mut state, QuestionsCommand::ShowOlder);
    reads(&mut state, before("b"), page(&["a"], None));

    assert_eq!(something_ends(&mut state), Some(ReadLog::default()));
    // It is on the way, so it is asked for again once that is there.
    assert_eq!(something_ends(&mut state), None);
    let again = reads(&mut state, ReadLog::default(), page(&["d", "c"], Some("c")));
    assert_eq!(again, Some(ReadLog::default()));
    assert!(has(&state, &["d", "c", "b", "a"]));
    assert!(!state.view().has_older, "the first of all is here");

    // More than one part ended since: what is between them is not here.
    reads(&mut state, ReadLog::default(), page(&["g", "f"], Some("f")));
    assert!(has(&state, &["g", "f"]) && state.view().has_older);
}

/// The daemon says of all of these that they are over.
fn are_over(state: &mut QuestionsState, over: Vec<api::Over>) -> Option<ReadLog> {
    let all = StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(0),
        revision: Revision::new(1),
        state: api::OpenQuestions {
            over,
            ..api::OpenQuestions::default()
        },
    });
    asks(&state.handle(QuestionsInput::Said(all), at(0)))
}

#[test]
fn what_ended_is_there_also_when_the_log_was_read_before_it_was_kept() {
    let mut state = at_decided();
    let ended = |name, how, seconds| api::Over {
        at: at(seconds),
        ..over(name, how)
    };
    reads(&mut state, ReadLog::default(), page(&["b", "a"], Some("a")));
    let told = vec![
        ended("old", api::How::WentOn, 0),
        ended("c", api::How::NotKnown, 5),
        ended("d", api::How::WentOn, 6),
    ];
    assert_eq!(are_over(&mut state, told), Some(ReadLog::default()));
    assert!(has(&state, &["d", "c", "b", "a"]));

    // This read was before they were kept. The one that is older than all of these comes with the older ones.
    reads(&mut state, ReadLog::default(), page(&["b", "a"], Some("a")));
    assert!(has(&state, &["d", "c", "b", "a"]));
    let last = QuestionsCommand::GoTo(ItemId::Question(fixtures::id_of("a")));
    does(&mut state, last);
    reads(&mut state, before("a"), page(&[], None));
    does(&mut state, QuestionsCommand::ShowOlder);
    reads(&mut state, before("a"), page(&["old"], None));
    assert!(has(&state, &["d", "c", "b", "a", "old"]));

    // Now they are kept.
    are_over(&mut state, vec![ended("c", api::How::NotKnown, 5)]);
    let all = page(&["d", "c", "b"], Some("b"));
    reads(&mut state, ReadLog::default(), all);
    assert!(has(&state, &["d", "c", "b", "a", "old"]));
    // The daemon knows better how it ended than what was read says.
    let better = api::How::InItsTerminal { given: None };
    are_over(&mut state, vec![ended("c", better, 5)]);
    let RowIs::Decided(ended) = &state.view().rows[1].is else {
        panic!("it is decided")
    };
    assert!(matches!(ended.how, api::How::InItsTerminal { .. }));
}

#[test]
fn what_ends_during_a_read_that_fails_is_read_all_the_same() {
    let mut state = at_decided();
    assert_eq!(something_ends(&mut state), None);
    let fails = || LogSaid::NotRead {
        reason: "the disk is gone".to_owned(),
    };
    let again = reads(&mut state, ReadLog::default(), fails());
    assert_eq!(again, Some(ReadLog::default()));
    assert_eq!(reads(&mut state, ReadLog::default(), fails()), None);
}

#[test]
fn nothing_is_read_while_i_am_at_what_is_open() {
    let mut state = QuestionsState::default();
    state.handle(QuestionsInput::Shown(Shown::List), at(0));
    assert_eq!(something_ends(&mut state), None);
}

#[test]
fn why_it_could_not_be_read_is_said_and_what_was_read_stays() {
    let mut state = at_decided();
    let fails = || LogSaid::NotRead {
        reason: "the disk is gone".to_owned(),
    };
    assert_eq!(reads(&mut state, ReadLog::default(), fails()), None);
    assert_eq!(state.view().kept, Kept::NotSaidYet);
    assert_eq!(state.view().not_read.as_deref(), Some("the disk is gone"));

    something_ends(&mut state);
    reads(&mut state, ReadLog::default(), page(&["b"], Some("b")));
    assert_eq!(state.view().not_read, None);
    does(&mut state, QuestionsCommand::ShowOlder);
    reads(&mut state, before("b"), fails());
    assert!(has(&state, &["b"]) && state.view().not_read.is_some());
    let again = does(&mut state, QuestionsCommand::ShowOlder);
    assert_eq!(again, Some(before("b")));
}

#[test]
fn a_part_that_cannot_be_read_is_counted_and_leads_further() {
    let mut state = at_decided();
    let damaged = LogSaid::Page(LogPage {
        unreadable: vec![api::UnreadableQuestion {
            id: fixtures::id_of("x"),
            reason: "it is damaged".to_owned(),
        }],
        older: Some(fixtures::id_of("x")),
        ..LogPage::default()
    });
    let next = reads(&mut state, ReadLog::default(), damaged);
    assert_eq!(next, Some(before("x")));
    assert_eq!(state.view().unreadable, 1);
}

#[test]
fn each_end_says_what_is_known_of_my_answer() {
    let sent = Some(api::Sent {
        given: Vec::new(),
        at: at(0),
    });
    let ended = |how: api::How, sent: &Option<api::Sent>| -> Ended {
        let sent = sent.clone();
        komrade_hq_questions::DecidedQuestion::from(&api::Over {
            sent,
            ..over("a", how)
        })
        .ended
    };
    let says = |how, sent| words::without_an_answer(&ended(how, sent));
    assert_eq!(says(api::How::Answered, &sent), None);
    let hows = [
        api::How::InItsTerminal { given: None },
        api::How::WentOn,
        api::How::NotKnown,
        api::How::AskerGone,
        api::How::Unknown,
    ];
    let mut all: Vec<_> = hows.map(|how| says(how, &None).unwrap()).into();
    all.dedup();
    assert_eq!(all.len(), 5, "each says something else");
    assert!(
        says(api::How::WentOn, &sent)
            .unwrap()
            .starts_with("You answered")
    );
}

#[test]
fn a_row_tells_an_answer_from_none_and_from_one_that_is_not_known() {
    use komrade_hq_questions::DecidedQuestion;
    let now = Timestamp::UNIX_EPOCH + TimeDelta::days(10);
    let first = ReadLog::default();
    let LogSaid::Page(mut page) = fixtures::log_at(now, &first) else {
        panic!("the fixtures have a log")
    };
    let read = ReadLog { before: page.older };
    let LogSaid::Page(rest) = fixtures::log_at(now, &read) else {
        panic!("and older ones")
    };
    page.questions.extend(rest.questions);
    let of = |name: &str| {
        let mut all = page.questions.iter();
        let over = all.find(|it| it.question.id == fixtures::id_of(name));
        let decided = DecidedQuestion::from(over.expect("it is in the log"));
        words::outcome(&decided.question, &decided.ended)
    };
    assert_eq!(
        of("format"),
        Outcome::Answered("CSV · Number · Total".to_owned())
    );
    assert_eq!(of("name"), Outcome::Answered("“A stray order”".to_owned()));
    let short = Outcome::NotKnown("Answered in its terminal".to_owned());
    assert_eq!(of("examples"), short);
    let with_words =
        Outcome::Answered("Delete them · “But leave those of the last week”".to_owned());
    assert_eq!(of("branches"), with_words);
    for name in ["failures", "cache"] {
        assert!(matches!(of(name), Outcome::NotAnswered(_)), "{name}");
    }
    for name in ["examples", "retries", "colours"] {
        assert!(matches!(of(name), Outcome::NotKnown(_)), "{name}");
    }
}

#[test]
fn a_pull_request_that_it_refers_to_is_shown_and_a_kind_that_is_not_known_is_not() {
    let mut refers = over("a", api::How::WentOn);
    refers.question.refs = vec![
        api::QuestionRef::Unknown,
        api::QuestionRef::PullRequest {
            repository: "github.com/acme/gadgets".parse().unwrap(),
            number: ItemNumber::new(108).unwrap(),
        },
    ];
    let question = komrade_hq_questions::DecidedQuestion::from(&refers).question;
    let [it @ Reference::PullRequest(_)] = question.references.as_slice() else {
        panic!("one is known")
    };
    assert_eq!(words::reference(it), "#108");
}

#[test]
fn what_waits_is_the_number_of_the_pull_request_when_it_begins_with_it() {
    let says = |waits: &str| {
        let mut over = over("a", api::How::WentOn);
        over.question.facts.holds_up = Some(api::QuestionText::new(waits));
        let question = komrade_hq_questions::DecidedQuestion::from(&over).question;
        words::holds_up(&question).expect("something waits")
    };
    assert_eq!(says("#108 cannot be merged"), "#108");
    assert_eq!(says("w#1694: nobody can merge it."), "w#1694");
    for all in [
        "The release and #108",
        "#108 and #109 wait",
        "Two tasks on the board",
        "#next is a task",
    ] {
        assert_eq!(says(all), all);
    }
    assert_eq!(says("The export stands still."), "The export stands still");
}
