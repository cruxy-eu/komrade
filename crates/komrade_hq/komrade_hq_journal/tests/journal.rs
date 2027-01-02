//! What the journal lists and where I am in it, by plain calls.

use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_journal::words::Who;
use komrade_hq_journal::{
    Begins, Choice, Column, JournalCommand, JournalEvent, JournalInput, JournalState, JournalView,
    Kept, Older, ReadingAt, Shown, Sight, Topic, Way, Within, fixtures, words,
};
use komrade_hq_shell::{ChangeRef, Clock, Focus, Timestamp, Zone};
use komrade_journal_api::{
    Actor, AskOutcome, AskedBecause, Class, Entry, ForgeQuestion, JournalChange, Keeping, Kind,
    MessageKind, RepliesTo, Subject, Tail,
};
use komrade_kernel::{BranchName, MessageId};

const MOST: usize = 5;

fn now() -> Timestamp {
    "2026-12-29T14:02:30Z".parse().unwrap()
}

/// A fact when `number` is even, and traffic when it is odd.
fn entry(number: u64) -> Entry {
    let (class, kind) = match number % 2 {
        0 => (Class::Fact, Kind::EventsMissed { events: number }),
        _ => {
            let to = "kp/api".parse().unwrap();
            (Class::Traffic, Kind::MessageHandedOver { to })
        }
    };
    Entry {
        number: number.try_into().unwrap(),
        at: now(),
        actor: Some(Actor::Daemon),
        subject: None,
        class,
        kind,
    }
}

fn tail(numbers: impl IntoIterator<Item = u64>) -> Tail {
    Tail {
        journal: "7f3a9c".parse().unwrap(),
        started: 1.try_into().unwrap(),
        keeping: Keeping::Kept,
        most: MOST,
        entries: numbers.into_iter().map(entry).collect(),
        budgets: vec![],
        refusals: vec![],
    }
}

fn snapshot(run: u64, state: Tail) -> JournalInput {
    JournalInput::Said(StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(run),
        revision: Revision::INITIAL,
        state,
    }))
}

fn changed(change: JournalChange) -> JournalInput {
    JournalInput::Said(StreamMessage::Change(Change {
        revision: Revision::INITIAL,
        change,
    }))
}

fn happens(number: u64) -> JournalInput {
    changed(JournalChange::EntryAdded {
        entry: Box::new(entry(number)),
    })
}

/// The place in front, over a journal with these entries.
fn over(numbers: impl IntoIterator<Item = u64>) -> JournalState {
    let mut journal = JournalState::new();
    journal.handle(JournalInput::InSight(Sight::InFront));
    journal.handle(snapshot(1, tail(numbers)));
    journal
}

fn does(journal: &mut JournalState, command: JournalCommand) -> Vec<JournalEvent> {
    journal.handle(JournalInput::Command(command))
}

fn listed(view: &JournalView) -> Vec<u64> {
    let entries = view
        .entries
        .as_ref()
        .expect("the daemon said what there is");
    entries.iter().map(|it| it.number.get()).collect()
}

fn selected(view: &JournalView) -> Option<u64> {
    view.place().map(|at| listed(view)[at])
}

fn open(view: &JournalView) -> Option<u64> {
    view.open().map(|it| it.entry.number.get())
}

fn kept(view: &JournalView) -> Kept {
    view.open().expect("an entry is open").kept.clone()
}

#[test]
fn the_facts_are_listed_with_the_newest_first_and_come_in_live() {
    let mut journal = JournalState::new();
    journal.handle(JournalInput::InSight(Sight::InFront));
    assert_eq!(journal.view().entries, None, "nothing was said yet");

    journal.handle(snapshot(1, tail(1..=4)));
    assert_eq!(listed(journal.view()), [4, 2]);
    assert_eq!(journal.view().older, Older::None);

    journal.handle(happens(5));
    assert_eq!(listed(journal.view()), [4, 2], "it is traffic");
    journal.handle(happens(6));
    assert_eq!(listed(journal.view()), [6, 4, 2]);
    assert_eq!(journal.view().came, 0);
    assert_eq!(journal.view().older, Older::NotListed, "the first one went");
}

#[test]
fn what_the_daemon_says_of_an_entry_decides_whether_it_is_listed_and_not_its_kind() {
    let classes = [Class::Fact, Class::Traffic, Class::Unknown];
    let entries = classes.into_iter().zip(1..).map(|(class, number)| Entry {
        class,
        kind: Kind::Unknown,
        ..entry(number)
    });
    let tail = Tail {
        entries: entries.collect(),
        ..tail([])
    };
    let mut journal = JournalState::new();
    journal.handle(JournalInput::InSight(Sight::InFront));
    journal.handle(snapshot(1, tail));
    assert_eq!(listed(journal.view()), [3, 1], "only traffic is left out");
}

#[test]
fn an_entry_opens_and_closes_by_a_press_and_by_the_keys() {
    let mut journal = over(1..=5);
    let press = JournalCommand::Press(2.try_into().unwrap());
    does(&mut journal, press.clone());
    assert_eq!(open(journal.view()), Some(2));
    let id = "entry-7f3a9c-2".parse().unwrap();
    assert_eq!(kept(journal.view()), Kept::As(id));
    does(&mut journal, press);
    assert_eq!(
        (open(journal.view()), selected(journal.view())),
        (None, Some(2))
    );

    does(&mut journal, JournalCommand::OpenOrClose);
    does(&mut journal, JournalCommand::Previous);
    assert_eq!(
        open(journal.view()),
        Some(4),
        "the one that I am at is open"
    );
    does(&mut journal, JournalCommand::Previous);
    assert_eq!(open(journal.view()), Some(4), "there is none above it");

    let key = |journal: &JournalState| journal.command_for("escape", Focus::Tab);
    assert_eq!(key(&journal), Some(JournalCommand::Leave));
    does(&mut journal, JournalCommand::Leave);
    assert_eq!(
        (open(journal.view()), selected(journal.view())),
        (None, Some(4))
    );
    does(&mut journal, JournalCommand::Leave);
    assert_eq!(selected(journal.view()), None);
    assert_eq!(key(&journal), None, "it leaves the place now");
    assert_eq!(journal.command_for("enter", Focus::Tab), None);
}

#[test]
fn nothing_moves_while_i_am_at_an_entry_and_what_came_is_listed_after_that() {
    let mut journal = over(1..=4);
    does(&mut journal, JournalCommand::Next);
    assert_eq!(selected(journal.view()), Some(4));
    journal.handle(happens(5));
    journal.handle(happens(6));
    assert_eq!(listed(journal.view()), [4, 2]);
    assert_eq!(journal.view().came, 1, "traffic is not counted");

    does(&mut journal, JournalCommand::Leave);
    assert_eq!(listed(journal.view()), [6, 4, 2]);
    assert_eq!(journal.view().came, 0);
}

#[test]
fn nothing_moves_while_i_read_further_down_until_i_go_to_the_newest() {
    let mut journal = over(1..=4);
    let further_down = JournalCommand::Scrolled(ReadingAt::FurtherDown);
    does(&mut journal, further_down.clone());
    journal.handle(happens(6));
    assert_eq!(listed(journal.view()), [4, 2]);
    let went = journal.view().went_to_the_newest;

    does(&mut journal, JournalCommand::GoToTheNewest);
    assert_eq!(listed(journal.view()), [6, 4, 2]);
    assert_ne!(journal.view().went_to_the_newest, went);

    does(&mut journal, further_down.clone());
    journal.handle(happens(8));
    assert_eq!(journal.view().came, 1);
    does(&mut journal, JournalCommand::Scrolled(ReadingAt::TheNewest));
    assert_eq!(listed(journal.view()), [8, 6, 4, 2]);
}

#[test]
fn an_entry_that_the_daemon_let_go_of_is_not_selected_and_the_newest_are_listed() {
    let mut journal = over(1..=2);
    does(&mut journal, JournalCommand::Next);
    does(&mut journal, JournalCommand::OpenOrClose);
    for number in 3..=8 {
        journal.handle(happens(number));
    }
    assert_eq!(
        (open(journal.view()), selected(journal.view())),
        (None, None)
    );
    assert_eq!(listed(journal.view()), [8, 6, 4]);
}

#[test]
fn a_number_that_is_given_again_does_not_select_another_entry() {
    let mut journal = over(1..=4);
    does(&mut journal, JournalCommand::Next);
    let again = Tail {
        started: 3.try_into().unwrap(),
        ..tail(1..=6)
    };
    journal.handle(snapshot(2, again));
    assert_eq!(selected(journal.view()), None);

    // What was kept is the same entry in every run.
    let mut journal = over(1..=4);
    does(&mut journal, JournalCommand::Next);
    let goes_on = Tail {
        started: 5.try_into().unwrap(),
        ..tail(2..=6)
    };
    journal.handle(snapshot(2, goes_on));
    assert_eq!(selected(journal.view()), Some(4));
    assert_eq!(journal.view().came, 1);
}

#[test]
fn another_journal_begins_at_its_newest_entry() {
    let mut journal = over(1..=4);
    does(&mut journal, JournalCommand::Next);
    let another = Tail {
        journal: "2b81e0".parse().unwrap(),
        ..tail(1..=4)
    };
    journal.handle(snapshot(1, another));
    assert_eq!(selected(journal.view()), None);
    assert_eq!(listed(journal.view()), [4, 2]);
}

#[test]
fn an_entry_of_this_run_alone_has_no_id_while_the_journal_is_not_kept() {
    let mut journal = JournalState::new();
    journal.handle(JournalInput::InSight(Sight::InFront));
    let started_later = Tail {
        started: 3.try_into().unwrap(),
        ..tail(1..=4)
    };
    journal.handle(snapshot(1, started_later));
    let press = |number: u64| JournalCommand::Press(number.try_into().unwrap());
    does(&mut journal, press(4));
    let keeping = Keeping::NotKept {
        reason: "the disk is full".to_owned(),
    };
    journal.handle(changed(JournalChange::KeepingChanged {
        keeping: keeping.clone(),
    }));
    assert_eq!(journal.view().keeping, keeping);
    assert_eq!(kept(journal.view()), Kept::PerhapsNot);

    does(&mut journal, press(2));
    let id = Kept::As("entry-7f3a9c-2".parse().unwrap());
    assert_eq!(kept(journal.view()), id, "a run before this one kept it");

    let keeping = Keeping::Unknown;
    journal.handle(changed(JournalChange::KeepingChanged { keeping }));
    assert_eq!(kept(journal.view()), id);
    does(&mut journal, press(4));
    assert_eq!(kept(journal.view()), Kept::NotKnown);
}

#[test]
fn the_place_holds_nothing_once_i_left_it() {
    let mut journal = over(1..=4);
    does(&mut journal, JournalCommand::Next);
    journal.handle(JournalInput::InSight(Sight::Away));
    assert_eq!(journal.view().entries, None);
    journal.handle(snapshot(1, tail(1..=4)));
    assert_eq!(journal.view().entries, None, "it was on its way");
    assert!(journal.commands().is_empty());
}

#[test]
fn an_entry_leads_to_the_workspace_that_it_is_about() {
    let mut journal = JournalState::new();
    journal.handle(JournalInput::InSight(Sight::InFront));
    journal.handle(JournalInput::Said(fixtures::journal_at(now())));
    assert_eq!(journal.command_for("g w", Focus::Tab), None, "I am at none");

    does(&mut journal, JournalCommand::Next);
    let goes = journal.command_for("g w", Focus::Tab).unwrap();
    let workspace = "platform/0.19/fail-fetch".parse().unwrap();
    let asked = [JournalEvent::WorkspaceAsked(workspace)];
    assert_eq!(does(&mut journal, goes), asked);
}

#[test]
fn what_waited_is_listed_once_the_entry_i_am_at_falls_out_of_the_tail() {
    let mut journal = over(1..=5);
    does(&mut journal, JournalCommand::Press(2.try_into().unwrap()));
    journal.handle(happens(6));
    assert_eq!(journal.view().came, 1);
    journal.handle(happens(7));
    assert_eq!(selected(journal.view()), None);
    assert_eq!(listed(journal.view()), [6, 4]);
    assert_eq!(journal.view().came, 0);
}

#[test]
fn what_waited_is_listed_once_the_number_i_am_at_is_given_again() {
    let mut journal = over(1..=4);
    does(&mut journal, JournalCommand::Next);
    let again = Tail {
        started: 3.try_into().unwrap(),
        ..tail(1..=5)
    };
    journal.handle(snapshot(2, again));
    assert_eq!(selected(journal.view()), None);
    assert_eq!(listed(journal.view()), [4, 2]);
    assert_eq!(journal.view().came, 0);
}

#[test]
fn nothing_moves_further_down_also_once_all_that_i_read_fell_out_of_the_tail() {
    let mut journal = over(1..=4);
    let further_down = JournalCommand::Scrolled(ReadingAt::FurtherDown);
    does(&mut journal, further_down.clone());
    for number in 5..=9 {
        journal.handle(happens(number));
    }
    assert_eq!(listed(journal.view()), [8, 6]);
    journal.handle(happens(10));
    assert_eq!(listed(journal.view()), [8, 6]);
    assert_eq!(journal.view().came, 1);
}

fn presses(number: u64) -> JournalCommand {
    JournalCommand::Press(number.try_into().unwrap())
}

fn message_id(number: u64) -> MessageId {
    format!("msg-7f3a9c-{number}").parse().unwrap()
}

/// The entry `number`, of the message with that number in the safehouse that message `opened_by` opened.
fn sent(number: u64, opened_by: u64, replies_to: RepliesTo) -> Entry {
    Entry {
        actor: Some(Actor::Session {
            address: "claude@kp/api".parse().unwrap(),
        }),
        subject: Some(Subject::Message {
            id: message_id(number),
            safehouse: Some(format!("sh-7f3a9c-{opened_by}").parse().unwrap()),
        }),
        class: Class::Fact,
        kind: Kind::MessageSent {
            to: "claude@kp/docs".parse().unwrap(),
            of: MessageKind::Note,
            replies_to,
        },
        ..entry(number)
    }
}

/// The entry `number`, which says that `message` was handed over.
fn handed(number: u64, message: u64) -> Entry {
    Entry {
        subject: Some(Subject::Message {
            id: message_id(message),
            safehouse: None,
        }),
        class: Class::Traffic,
        kind: Kind::MessageHandedOver {
            to: "claude@kp/docs".parse().unwrap(),
        },
        ..entry(number)
    }
}

fn to(message: u64) -> RepliesTo {
    RepliesTo::Message {
        id: message_id(message),
    }
}

/// The place over `entries`, at the one with the number `open`, which is open.
fn reads(entries: Vec<Entry>, open: u64) -> JournalState {
    let mut journal = JournalState::new();
    journal.handle(JournalInput::InSight(Sight::InFront));
    let state = Tail {
        most: 50,
        entries: entries.into(),
        ..tail([])
    };
    journal.handle(snapshot(1, state));
    does(&mut journal, presses(open));
    journal
}

/// Each line of the open conversation as the number of its entry and how many it is under, and where that begins.
fn conversation(journal: &JournalState) -> Option<(Vec<(u64, usize)>, Begins)> {
    let conversation = journal.view().open()?.conversation.as_ref()?;
    let lines = conversation.lines.iter();
    let lines = lines.map(|it| (it.entry.number.get(), it.depth)).collect();
    Some((lines, conversation.begins))
}

#[test]
fn a_message_opens_with_its_conversation_each_reply_under_what_it_replies_to() {
    let entries = vec![
        sent(1, 1, RepliesTo::Nothing),
        sent(2, 2, RepliesTo::Nothing),
        handed(3, 1),
        sent(4, 1, to(1)),
        sent(5, 1, RepliesTo::Nothing),
        sent(6, 1, to(4)),
        sent(7, 1, to(1)),
        handed(8, 4),
    ];
    let all = vec![(1, 0), (3, 1), (4, 1), (6, 2), (8, 2), (7, 1), (5, 0)];
    for open in [1, 6, 5] {
        let journal = reads(entries.clone(), open);
        let expected = Some((all.clone(), Begins::Here));
        assert_eq!(conversation(&journal), expected, "of {open}");
    }
    let alone = reads(entries, 2);
    assert_eq!(conversation(&alone), None);
}

#[test]
fn a_reply_to_what_is_not_listed_any_more_is_the_first_and_the_conversation_says_that_it_began_before()
 {
    let journal = reads(vec![sent(5, 1, to(1)), sent(6, 1, to(5))], 6);
    let expected = (vec![(5, 0), (6, 1)], Begins::Before);
    assert_eq!(conversation(&journal), Some(expected));
}

#[test]
fn a_conversation_began_before_unless_the_message_that_opened_its_safehouse_is_listed() {
    let goes_on = reads(vec![sent(5, 1, RepliesTo::Nothing), sent(6, 1, to(5))], 6);
    let expected = (vec![(5, 0), (6, 1)], Begins::Before);
    assert_eq!(conversation(&goes_on), Some(expected));

    let alone = reads(vec![sent(5, 1, to(1))], 5);
    assert_eq!(conversation(&alone), Some((vec![(5, 0)], Begins::Before)));
}

#[test]
fn a_line_that_the_tail_lets_go_of_stays_while_i_read_and_opens_nothing() {
    let mut journal = JournalState::new();
    journal.handle(JournalInput::InSight(Sight::InFront));
    let state = Tail {
        most: 2,
        entries: vec![sent(1, 1, RepliesTo::Nothing), sent(2, 1, to(1))].into(),
        ..tail([])
    };
    journal.handle(snapshot(1, state));
    does(&mut journal, presses(2));
    let entry = Box::new(sent(3, 1, to(2)));
    journal.handle(changed(JournalChange::EntryAdded { entry }));

    let as_it_opened = Some((vec![(1, 0), (2, 1)], Begins::Here));
    assert_eq!(conversation(&journal), as_it_opened);
    does(
        &mut journal,
        JournalCommand::OpenEntry(1.try_into().unwrap()),
    );
    assert_eq!(open(journal.view()), Some(2));
    assert_eq!(conversation(&journal), as_it_opened);
}

#[test]
fn what_the_filter_had_hidden_is_not_new_when_it_gives_way() {
    let entries = vec![sent(1, 1, RepliesTo::Nothing), handed(2, 1), handed(3, 1)];
    let mut journal = reads(entries, 1);
    does(
        &mut journal,
        JournalCommand::OpenEntry(2.try_into().unwrap()),
    );
    assert_eq!(listed(journal.view()), [3, 2, 1]);
    assert_eq!(journal.view().came, 0);
}

#[test]
fn a_message_of_which_nothing_says_whether_it_is_a_reply_says_so() {
    let clock = Clock {
        now: now(),
        zone: Zone::new(|_| chrono::FixedOffset::east_opt(0).unwrap()),
    };
    let replies_to = |said: RepliesTo| {
        let journal = reads(vec![sent(5, 1, said)], 5);
        let fields = words::fields(journal.view().open().unwrap(), clock);
        let mut fields = fields.into_iter();
        fields.find(|it| it.label == "Replies to").map(|it| it.says)
    };
    assert_eq!(replies_to(RepliesTo::Unknown).unwrap(), "Not known");
    assert_eq!(replies_to(to(1)).unwrap(), "msg-7f3a9c-1");
    assert_eq!(replies_to(RepliesTo::Nothing), None);
}

#[test]
fn a_conversation_holds_still_while_i_read_it_and_has_what_came_once_i_come_back() {
    let mut journal = reads(vec![sent(1, 1, RepliesTo::Nothing), sent(2, 1, to(1))], 2);
    let added = JournalChange::EntryAdded {
        entry: Box::new(sent(3, 1, to(2))),
    };
    journal.handle(changed(added));
    let before = (vec![(1, 0), (2, 1)], Begins::Here);
    assert_eq!(conversation(&journal), Some(before));

    does(&mut journal, JournalCommand::GoToTheNewest);
    does(&mut journal, presses(3));
    let after = (vec![(1, 0), (2, 1), (3, 2)], Begins::Here);
    assert_eq!(conversation(&journal), Some(after));
}

#[test]
fn a_press_on_a_line_of_the_conversation_opens_it_and_never_closes_it() {
    let mut journal = reads(vec![sent(1, 1, RepliesTo::Nothing), sent(2, 1, to(1))], 2);
    let first = 1.try_into().unwrap();
    for _ in 0..2 {
        does(&mut journal, JournalCommand::OpenEntry(first));
        assert_eq!(journal.view().open().unwrap().entry.number, first);
    }
}

#[test]
fn an_entry_leads_to_its_session_and_to_its_changes() {
    let about = |subject, kind| Entry {
        actor: None,
        subject: Some(subject),
        kind,
        ..entry(2)
    };
    let session = Subject::Session {
        id: "a1b2c3d4".into(),
        address: Some("claude@kp/api".parse().unwrap()),
    };
    let free = Subject::Session {
        id: "a1b2c3d4".into(),
        address: None,
    };
    let change = Subject::Change {
        repository: "github.com/acme/widgets".parse().unwrap(),
        branch: BranchName::new("feat/sign-in").unwrap(),
    };
    let to_the_session = JournalEvent::SessionAsked {
        workspace: "kp/api".parse().unwrap(),
        session: "a1b2c3d4".into(),
    };
    let to_the_sender = JournalEvent::SenderAsked("claude@kp/api".parse().unwrap());
    let to_the_change = JournalEvent::ChangesAsked(ChangeRef {
        repository: "github.com/acme/widgets".parse().unwrap(),
        branch: "feat/sign-in".to_owned(),
    });
    let both = vec![Way::Session, Way::Workspace];
    for (entry, ways, key, goes) in [
        (
            about(session.clone(), Kind::SessionStarted),
            both.clone(),
            "g s",
            Some(to_the_session),
        ),
        (
            about(session, Kind::SessionEnded),
            vec![Way::Workspace],
            "g s",
            None,
        ),
        (about(free, Kind::SessionStarted), vec![], "g s", None),
        (
            sent(2, 1, RepliesTo::Nothing),
            vec![Way::Safehouse, Way::Session, Way::Workspace],
            "g m",
            Some(JournalEvent::SafehouseAsked("sh-7f3a9c-1".parse().unwrap())),
        ),
        (
            sent(2, 1, RepliesTo::Nothing),
            vec![Way::Safehouse, Way::Session, Way::Workspace],
            "g s",
            Some(to_the_sender),
        ),
        (
            about(change, Kind::ChangeAppeared),
            vec![Way::Changes],
            "g c",
            Some(to_the_change),
        ),
    ] {
        let mut journal = reads(vec![entry], 2);
        assert_eq!(journal.view().open().unwrap().ways, ways);
        let command = journal.command_for(key, Focus::Tab);
        let asked = command.map(|it| does(&mut journal, it));
        assert_eq!(asked, goes.map(|it| vec![it]));
    }
}

#[test]
fn what_keeps_a_line_of_the_conversation_out_of_the_list_gives_way_when_i_open_it() {
    let entries = vec![
        sent(1, 1, RepliesTo::Nothing),
        handed(2, 1),
        sent(3, 1, to(1)),
    ];
    let mut journal = reads(entries, 3);
    let opens = |journal: &mut JournalState, number: u64| {
        let number = number.try_into().unwrap();
        does(journal, JournalCommand::OpenEntry(number));
        assert_eq!(journal.view().open().unwrap().entry.number, number);
    };

    does(
        &mut journal,
        JournalCommand::FilterByWords("nowhere".to_owned()),
    );
    does(
        &mut journal,
        JournalCommand::FilterByWords("sent".to_owned()),
    );
    does(&mut journal, presses(3));
    opens(&mut journal, 1);
    assert_eq!(journal.view().filter.words, "sent", "it lets that one in");

    opens(&mut journal, 2);
    let filter = &journal.view().filter;
    assert_eq!(
        (filter.words.as_str(), filter.of_the_journal()),
        ("", Some(Shown::Everything))
    );
    assert_eq!(listed(journal.view()), [3, 2, 1]);
}

#[test]
fn a_line_of_the_conversation_that_came_while_i_read_can_be_opened() {
    let mut journal = reads(vec![sent(1, 1, RepliesTo::Nothing), sent(2, 1, to(1))], 1);
    for number in [3, 4] {
        let entry = Box::new(sent(number, 1, to(1)));
        journal.handle(changed(JournalChange::EntryAdded { entry }));
    }
    assert_eq!(listed(journal.view()), [2, 1]);
    // It is a line once I came to another entry.
    does(
        &mut journal,
        JournalCommand::OpenEntry(2.try_into().unwrap()),
    );
    does(
        &mut journal,
        JournalCommand::OpenEntry(3.try_into().unwrap()),
    );
    assert_eq!(open(journal.view()), Some(3));
    assert_eq!(listed(journal.view()), [3, 2, 1]);
    assert_eq!(journal.view().came, 1, "what is newer still waits");
}

#[test]
fn a_conversation_stays_after_another_run_of_the_daemon_and_opens_nothing_else_by_an_old_number() {
    let first = || vec![sent(1, 1, RepliesTo::Nothing), sent(2, 1, to(1))];
    let mut before = first();
    before.push(sent(3, 1, to(1)));
    let mut journal = reads(before, 2);
    let again = Tail {
        most: 50,
        started: 3.try_into().unwrap(),
        entries: first().into(),
        ..tail([])
    };
    journal.handle(snapshot(2, again));
    let entry = Box::new(sent(3, 1, to(2)));
    journal.handle(changed(JournalChange::EntryAdded { entry }));
    let as_it_opened = Some((vec![(1, 0), (2, 1), (3, 1)], Begins::Here));
    assert_eq!(conversation(&journal), as_it_opened);

    does(
        &mut journal,
        JournalCommand::OpenEntry(3.try_into().unwrap()),
    );
    assert_eq!(open(journal.view()), Some(2));
    does(&mut journal, JournalCommand::GoToTheNewest);
    does(&mut journal, presses(3));
    let as_it_is_now = Some((vec![(1, 0), (2, 1), (3, 2)], Begins::Here));
    assert_eq!(conversation(&journal), as_it_is_now);
}

/// The place in front, over the journal of the fixtures.
fn over_the_fixtures() -> JournalState {
    let mut journal = JournalState::new();
    journal.handle(JournalInput::InSight(Sight::InFront));
    journal.handle(JournalInput::Said(fixtures::journal_at(now())));
    journal
}

fn press(journal: &mut JournalState, key: &str) -> Vec<JournalEvent> {
    let command = journal.command_for(key, Focus::Tab);
    does(journal, command.expect("the key runs a command"))
}

fn words(journal: &mut JournalState, words: &str) -> Vec<u64> {
    does(journal, JournalCommand::FilterByWords(words.to_owned()));
    listed(journal.view())
}

/// The line of the menu that chooses `choice`, or that leaves nothing out.
fn line_of(journal: &JournalState, choice: Option<&Choice>) -> usize {
    let menu = journal.view().menu.as_ref().expect("a menu is open");
    let place = menu.lines.iter().position(|it| it.as_ref() == choice);
    place.expect("it can be chosen")
}

fn chooses(journal: &mut JournalState, column: Column, choice: &Choice) -> Vec<u64> {
    does(journal, JournalCommand::OpenMenu(column));
    let line = line_of(journal, Some(choice));
    does(journal, JournalCommand::PressLine(line));
    assert_eq!(journal.view().menu, None, "it closes");
    listed(journal.view())
}

#[test]
fn a_shows_everything_and_then_the_facts_again() {
    let mut journal = over(1..=4);
    does(&mut journal, JournalCommand::Next);
    press(&mut journal, "a");
    assert_eq!(
        journal.view().filter.of_the_journal(),
        Some(Shown::Everything)
    );
    assert_eq!(listed(journal.view()), [4, 3, 2, 1]);
    assert_eq!(selected(journal.view()), None, "it begins at the newest");

    does(&mut journal, JournalCommand::Next);
    journal.handle(happens(5));
    assert_eq!(journal.view().came, 1, "traffic waits too");
    press(&mut journal, "a");
    assert_eq!(listed(journal.view()), [4, 2]);
    assert_eq!(journal.view().came, 0);
}

#[test]
fn an_entry_has_each_of_the_words_in_any_order_whichever_column_they_are_in() {
    let mut journal = over_the_fixtures();
    let all = listed(journal.view());
    let has = |journal: &JournalState, number: u64| listed(journal.view()).contains(&number);
    // What was sent, to whom, by whom and where.
    let sent = words(&mut journal, "  BACKUP note  you claude ");
    assert_eq!(sent, [] as [u64; 0], "no entry has all four");
    let sent = words(&mut journal, "NOTE  fail-fetch sent ");
    assert!(!sent.is_empty() && sent.len() < all.len(), "{sent:?}");
    assert_eq!(words(&mut journal, "sent fail-fetch note"), sent);
    words(&mut journal, "#412");
    assert!(!listed(journal.view()).is_empty());
    words(&mut journal, "pull requests");
    assert!(!listed(journal.view()).is_empty(), "what it is about");
    words(&mut journal, "asked");
    assert!(!has(&journal, 4782), "it is among the facts alone");
    does(&mut journal, JournalCommand::Show(Shown::Everything));
    assert!(has(&journal, 4782));
    assert_eq!(
        words(&mut journal, " ").len(),
        22,
        "no word leaves none out"
    );
}

#[test]
fn what_waits_is_counted_by_the_filter() {
    let mut journal = over([2]);
    words(&mut journal, "missed 2");
    does(&mut journal, JournalCommand::Next);
    journal.handle(happens(4));
    assert_eq!(journal.view().came, 0);
    journal.handle(happens(20));
    assert_eq!(journal.view().came, 1);
}

#[test]
fn who_what_and_where_each_leave_out_what_is_not_chosen() {
    let mut journal = over_the_fixtures();
    let all = listed(journal.view());
    let agents = Choice::What(Topic::Agents);
    does(&mut journal, JournalCommand::OpenMenu(Column::What));
    press(&mut journal, "j");
    press(&mut journal, "enter");
    let by_key = journal.view().filter.chosen(Column::What);
    assert_eq!(by_key.as_ref(), Some(&agents), "the first one");
    let of_agents = chooses(&mut journal, Column::What, &agents);
    assert_eq!(of_agents.len(), 4);
    assert_eq!(journal.view().filter.chosen(Column::What), Some(agents));

    does(&mut journal, JournalCommand::OpenMenu(Column::What));
    let menu = journal.view().menu.clone().expect("it is open");
    assert_eq!(
        menu.at,
        line_of(&journal, Some(&Choice::What(Topic::Agents)))
    );
    assert!(!menu.lines.contains(&Some(Choice::What(Topic::Forges))));
    let any = line_of(&journal, None);
    does(&mut journal, JournalCommand::PressLine(any));
    assert_eq!(listed(journal.view()), all);

    does(&mut journal, JournalCommand::OpenMenu(Column::Who));
    let menu = journal.view().menu.clone().expect("it is open");
    let named = |name: &str| Some(Choice::Who(Who::Named(name.to_owned())));
    let me = Choice::Who(Who::Me);
    assert_eq!(
        menu.lines,
        [None, Some(me.clone()), named("claude"), named("komrade")]
    );
    does(&mut journal, JournalCommand::CloseMenu);
    let mine = chooses(&mut journal, Column::Who, &me);
    assert!(!mine.is_empty() && mine.len() < all.len(), "{mine:?}");

    does(&mut journal, JournalCommand::Widen);
    does(&mut journal, JournalCommand::OpenMenu(Column::Where));
    let menu = journal.view().menu.clone().expect("it is open");
    let repository = Choice::Where(Within::Repository(
        "example.com/acme/gizmos".parse().unwrap(),
    ));
    let project = Choice::Where(Within::Project("platform".parse().unwrap()));
    assert_eq!(
        menu.lines,
        [None, Some(repository.clone()), Some(project.clone())]
    );
    does(&mut journal, JournalCommand::CloseMenu);
    let of_the_repository = chooses(&mut journal, Column::Where, &repository);
    let of_the_project = chooses(&mut journal, Column::Where, &project);
    assert!(
        of_the_repository
            .iter()
            .all(|it| !of_the_project.contains(it))
    );
}

#[test]
fn what_is_chosen_of_the_traffic_goes_with_it() {
    let mut journal = over_the_fixtures();
    let all = listed(journal.view());
    press(&mut journal, "a");
    let forges = Choice::What(Topic::Forges);
    assert_eq!(chooses(&mut journal, Column::What, &forges).len(), 3);
    press(&mut journal, "a");
    assert_eq!(listed(journal.view()), all);
}

#[test]
fn only_what_is_listed_can_be_chosen() {
    let mut journal = over(1..=4);
    does(&mut journal, JournalCommand::OpenMenu(Column::What));
    let menu = journal.view().menu.clone().expect("it is open");
    assert_eq!(menu.lines, [None, Some(Choice::What(Topic::Daemon))]);

    does(&mut journal, JournalCommand::CloseMenu);
    press(&mut journal, "a");
    does(&mut journal, JournalCommand::OpenMenu(Column::What));
    let menu = journal.view().menu.clone().expect("it is open");
    assert_eq!(menu.lines.len(), 3, "the traffic too");
}

#[test]
fn nothing_moves_in_a_menu_and_the_keys_are_its_own() {
    let mut journal = over(1..=4);
    does(&mut journal, JournalCommand::OpenMenu(Column::What));
    let lines = journal.view().menu.clone().expect("it is open").lines;
    journal.handle(happens(6));
    assert_eq!(listed(journal.view()), [4, 2]);
    assert_eq!(journal.view().came, 1);
    assert_eq!(journal.view().menu.as_ref().unwrap().lines, lines);
    for key in ["a", "/", "g w"] {
        assert_eq!(journal.command_for(key, Focus::Tab), None, "{key}");
    }

    press(&mut journal, "k");
    press(&mut journal, "j");
    press(&mut journal, "enter");
    assert_eq!(journal.view().filter.chosen(Column::What), lines[1]);
    does(&mut journal, JournalCommand::OpenMenu(Column::What));
    press(&mut journal, "escape");
    assert_eq!(journal.view().menu, None);
    assert_eq!(journal.view().filter.chosen(Column::What), lines[1]);
}

#[test]
fn escape_leaves_the_entry_then_the_filter_and_then_the_place() {
    let mut journal = over(1..=4);
    words(&mut journal, "missed");
    does(&mut journal, JournalCommand::Next);
    press(&mut journal, "escape");
    assert_eq!(selected(journal.view()), None);
    assert!(journal.view().filter.is_narrowed());
    press(&mut journal, "escape");
    assert!(!journal.view().filter.is_narrowed());
    assert_eq!(journal.command_for("escape", Focus::Tab), None);
}

#[test]
fn the_field_gives_the_keys_back_at_the_first_entry_or_once_it_is_empty() {
    let mut journal = over(1..=4);
    assert_eq!(press(&mut journal, "/"), [JournalEvent::FieldEntered]);
    let typed = |journal: &JournalState, key: &str| journal.command_for(key, Focus::TextInPlace);
    assert_eq!(typed(&journal, "a"), None, "it is text");
    words(&mut journal, "missed 2");
    let keeps = typed(&journal, "enter").expect("it leaves the field");
    assert_eq!(does(&mut journal, keeps), [JournalEvent::FieldLeft]);
    assert_eq!(selected(journal.view()), Some(2));

    let drops = typed(&journal, "escape").expect("it empties the field");
    assert_eq!(does(&mut journal, drops.clone()), []);
    assert_eq!(listed(journal.view()), [4, 2]);
    assert_eq!(does(&mut journal, drops), [JournalEvent::FieldLeft]);
}

#[test]
fn the_filter_is_as_i_left_it_when_i_come_back() {
    let mut journal = over(1..=4);
    words(&mut journal, "missed 2");
    does(&mut journal, JournalCommand::OpenMenu(Column::Who));
    journal.handle(JournalInput::InSight(Sight::Away));
    assert_eq!(journal.view().menu, None);
    journal.handle(JournalInput::InSight(Sight::InFront));
    journal.handle(snapshot(1, tail(1..=4)));
    assert_eq!(listed(journal.view()), [2]);
}

fn asks(number: u64, forge: &str, question: ForgeQuestion) -> Entry {
    let host = forge.parse().unwrap();
    Entry {
        subject: Some(Subject::Forge { host }),
        class: Class::Traffic,
        kind: Kind::ForgeAsked {
            question,
            because: AskedBecause::SomebodyWaits,
            took_ms: 412,
            outcome: AskOutcome::NotSignedIn,
        },
        ..entry(number)
    }
}

/// A fact, and then what two forges were asked.
fn over_two_forges() -> JournalState {
    let entries = [
        entry(2),
        asks(3, "github.com", ForgeQuestion::PullRequests),
        asks(4, "git.acme.dev", ForgeQuestion::PullRequests),
        asks(5, "github.com", ForgeQuestion::Titles { repositories: 2 }),
    ];
    let mut journal = over([]);
    let entries = entries.into_iter().collect();
    journal.handle(snapshot(
        1,
        Tail {
            entries,
            ..tail([])
        },
    ));
    journal
}

#[test]
fn a_meter_lists_what_its_forge_was_asked_and_then_the_journal_again() {
    let mut journal = over_two_forges();
    let github = || JournalCommand::PressMeter("github.com".parse().unwrap());
    assert_eq!(listed(journal.view()), [2]);
    does(&mut journal, github());
    assert_eq!(listed(journal.view()), [5, 3]);
    assert_eq!(journal.view().filter.of_the_journal(), None);
    assert_eq!(journal.view().lately(now()).map(|it| it.calls), Some(2));

    let words = JournalCommand::FilterByWords("waits titles".to_owned());
    does(&mut journal, words);
    assert_eq!(listed(journal.view()), [5], "by what its line says here");

    does(&mut journal, github());
    assert_eq!(listed(journal.view()), [2], "the words went with the page");
    assert_eq!(journal.view().lately(now()), None);

    does(&mut journal, github());
    does(&mut journal, JournalCommand::Show(Shown::Everything));
    assert_eq!(listed(journal.view()), [5, 4, 3, 2]);
}

#[test]
fn words_that_narrow_the_list_of_a_forge_are_said_there_too() {
    let mut journal = over_two_forges();
    let press = JournalCommand::PressMeter("github.com".parse().unwrap());
    does(&mut journal, press);
    let last_line = |journal: &JournalState| words::older(Older::NotListed, &journal.view().filter);
    assert_eq!(
        last_line(&journal),
        Some("Older entries are not listed here.")
    );

    let titles = JournalCommand::FilterByWords("titles".to_owned());
    does(&mut journal, titles);

    assert_eq!(listed(journal.view()), [5]);
    let searched = "Only the last entries are searched, and no older ones.";
    assert_eq!(last_line(&journal), Some(searched));
}

#[test]
fn what_ends_a_filter_or_leads_back_is_offered_in_the_journal_alone() {
    let words = JournalCommand::FilterByWords("titles".to_owned());
    for (filtered_by, ends_it) in [
        (words, JournalCommand::Widen),
        (
            JournalCommand::ShowNextForge,
            JournalCommand::BackToTheJournal,
        ),
    ] {
        let mut journal = over_two_forges();
        does(&mut journal, filtered_by);
        let is_offered = |journal: &JournalState| {
            let mut offers = journal.commands().into_iter();
            offers.any(|it| it.command == ends_it)
        };
        assert!(is_offered(&journal), "{ends_it:?}");

        journal.handle(JournalInput::InSight(Sight::Away));

        assert!(!is_offered(&journal), "{ends_it:?}");
    }
}

#[test]
fn the_list_of_a_forge_has_no_menus_and_what_i_chose_in_them_ends_there() {
    let mut journal = over_two_forges();
    let offers_a_menu = |journal: &JournalState| {
        let mut offers = journal.commands().into_iter();
        offers.any(|it| matches!(it.command, JournalCommand::OpenMenu(_)))
    };
    assert!(offers_a_menu(&journal));
    does(&mut journal, JournalCommand::Show(Shown::Everything));
    chooses(&mut journal, Column::What, &Choice::What(Topic::Daemon));

    does(&mut journal, JournalCommand::ShowNextForge);

    assert_eq!(journal.view().filter.what, None);
    assert_eq!(listed(journal.view()), [4]);
    assert!(!offers_a_menu(&journal));
}

#[test]
fn the_next_forge_follows_by_name_and_the_journal_after_the_last() {
    let mut journal = over_two_forges();
    let mut next = || {
        does(&mut journal, JournalCommand::ShowNextForge);
        listed(journal.view())
    };
    assert_eq!([next(), next(), next()], [vec![4], vec![5, 3], vec![2]]);
}

#[test]
fn escape_leaves_the_entry_then_the_words_and_then_the_forge() {
    let mut journal = over_two_forges();
    let press = JournalCommand::PressMeter("github.com".parse().unwrap());
    does(&mut journal, press);
    does(
        &mut journal,
        JournalCommand::FilterByWords("titles".to_owned()),
    );
    does(&mut journal, JournalCommand::Next);
    let mut commands = Vec::new();
    while let Some(command) = journal.command_for("escape", Focus::Tab) {
        does(&mut journal, command.clone());
        commands.push(command);
    }
    let expected = [
        JournalCommand::Leave,
        JournalCommand::Widen,
        JournalCommand::BackToTheJournal,
    ];
    assert_eq!(commands, expected);
}
