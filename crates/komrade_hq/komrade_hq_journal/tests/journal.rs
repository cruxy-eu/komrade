//! What the journal lists and where I am in it, by plain calls.

use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_journal::words::Who;
use komrade_hq_journal::{
    Choice, Column, JournalCommand, JournalEvent, JournalInput, JournalState, JournalView, Kept,
    Older, ReadingAt, Shown, Sight, Topic, Within, fixtures,
};
use komrade_hq_shell::{Focus, Timestamp};
use komrade_journal_api::{
    Actor, AskOutcome, AskedBecause, Class, Entry, ForgeQuestion, JournalChange, Keeping, Kind,
    Subject, Tail,
};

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
        "github.com/acme/platform".parse().unwrap(),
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
    chooses(&mut journal, Column::What, &Choice::What(Topic::Sessions));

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
