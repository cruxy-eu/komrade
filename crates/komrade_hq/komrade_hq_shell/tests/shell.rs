//! The shell, driven as the app drives it: what happens to the window and its streams in, effects out.

use komrade_hq_shell::{
    COMMANDS, ChangeRef, Connection, Focus, NEXT_KEY_WITHIN, Offer, Over, Page, PaletteCommand,
    Panel, REFRESH_SHOWN_FOR, REFRESH_WITHOUT_FORGE_SHOWN_FOR, Refreshing, Refusal, Screen, Shell,
    ShellCommand, ShellEffect, ShellInput, Stream, Symbol, Then, Timestamp, UnreadCounts,
    command_for,
};

fn morning() -> Timestamp {
    "2026-01-01T09:00:00Z".parse().unwrap()
}

fn noon() -> Timestamp {
    "2026-01-01T12:00:00Z".parse().unwrap()
}

/// A shell whose inbox is live since the morning.
fn live() -> Shell {
    let mut shell = Shell::new();
    shell.handle(ShellInput::Heard(Stream::Inbox), morning());
    shell
}

#[test]
fn a_window_that_opens_follows_each_of_its_streams_and_heard_nothing_yet() {
    let mut shell = Shell::new();

    let effects = shell.handle(ShellInput::WindowOpened, morning());

    let streams = [
        Stream::Inbox,
        Stream::Sessions,
        Stream::Fleet,
        Stream::Layouts,
        Stream::Mail,
        Stream::Questions,
    ];
    assert_eq!(effects, streams.map(ShellEffect::Follow));
    assert_eq!(shell.connection(&Stream::Inbox), Connection::Connecting);
    assert_eq!(shell.live_at(&Stream::Inbox), None);
    assert_eq!(shell.front(), Screen::Workspace);
    assert_eq!(shell.focus(), Focus::Commands);
}

#[test]
fn the_stream_of_the_sessions_stands_by_itself_and_is_followed_again_when_it_ends() {
    let mut shell = live();
    shell.handle(REFRESH, morning());

    let not_served = ShellInput::Refused {
        stream: Stream::Sessions,
        refusal: Refusal::NotServed,
    };
    assert_eq!(shell.handle(not_served, morning()), []);
    assert_eq!(shell.connection(&Stream::Sessions), Connection::NotServed);
    assert_eq!(shell.connection(&Stream::Inbox), Connection::Live);
    assert_eq!(
        shell.refreshing(morning()),
        Refreshing::Asking,
        "review was asked, and not the sessions"
    );

    shell.handle(ShellInput::Heard(Stream::Sessions), noon());
    assert_eq!(shell.connection(&Stream::Sessions), Connection::Live);
    assert_eq!(shell.live_at(&Stream::Inbox), Some(morning()));

    let ended = shell.handle(ShellInput::Ended(Stream::Sessions), noon());
    assert_eq!(ended, [ShellEffect::Follow(Stream::Sessions)]);
    assert_eq!(shell.connection(&Stream::Sessions), Connection::Connecting);
}

#[test]
fn the_list_of_the_factories_has_the_keys_until_it_closes() {
    let toggle = || ShellInput::Command(ShellCommand::ToggleFactories);
    let mut shell = live();
    shell.handle(toggle(), morning());
    assert_eq!(shell.over(), &Over::Factories);
    assert_eq!(shell.focus(), Focus::Menu);
    assert_eq!(shell.command_for("\\"), None);
    assert_eq!(
        shell.command_for("escape"),
        Some(ShellCommand::ToggleFactories)
    );

    shell.handle(toggle(), morning());
    assert_eq!(shell.over(), &Over::Nothing);
    assert_eq!(shell.focus(), Focus::Commands);

    shell.handle(toggle(), morning());
    shell.handle(ShellInput::FactoriesClosed, morning());
    assert_eq!(shell.over(), &Over::Nothing);

    shell.handle(ShellInput::DialogOpened, morning());
    shell.handle(ShellInput::FactoriesClosed, morning());
    assert_eq!(shell.over(), &Over::Dialog, "it closes itself alone");
}

#[test]
fn the_streams_of_the_fleet_of_my_mailbox_and_of_the_questions_are_followed_again_when_they_end() {
    for stream in [Stream::Fleet, Stream::Mail, Stream::Questions] {
        let mut shell = live();
        shell.handle(ShellInput::Heard(stream.clone()), noon());
        assert_eq!(shell.connection(&stream), Connection::Live);
        let ended = shell.handle(ShellInput::Ended(stream.clone()), noon());
        assert_eq!(ended, [ShellEffect::Follow(stream.clone())]);
        assert_eq!(shell.connection(&stream), Connection::Connecting);
        assert_eq!(shell.connection(&Stream::Inbox), Connection::Live);
    }
}

#[test]
fn a_message_makes_its_stream_live_as_of_the_moment_it_came() {
    let mut shell = live();
    assert_eq!(shell.connection(&Stream::Inbox), Connection::Live);
    assert_eq!(shell.live_at(&Stream::Inbox), Some(morning()));

    let effects = shell.handle(ShellInput::Heard(Stream::Inbox), noon());

    assert_eq!(effects, []);
    assert_eq!(shell.live_at(&Stream::Inbox), Some(noon()));
}

#[test]
fn a_stream_that_does_not_open_says_why_and_is_as_of_the_moment_it_ended() {
    let mut shell = live();

    let ended = shell.handle(ShellInput::Ended(Stream::Inbox), noon());
    assert_eq!(ended, [ShellEffect::Follow(Stream::Inbox)]);
    assert_eq!(shell.connection(&Stream::Inbox), Connection::Connecting);

    let unreachable = ShellInput::Refused {
        stream: Stream::Inbox,
        refusal: Refusal::Unreachable,
    };
    assert_eq!(
        shell.handle(unreachable, noon()),
        [],
        "the app tries again by itself"
    );
    assert_eq!(shell.connection(&Stream::Inbox), Connection::NoDaemon);

    let not_served = ShellInput::Refused {
        stream: Stream::Inbox,
        refusal: Refusal::NotServed,
    };
    let later = noon() + chrono::TimeDelta::hours(1);
    shell.handle(not_served, later);
    assert_eq!(shell.connection(&Stream::Inbox), Connection::NotServed);
    assert_eq!(shell.live_at(&Stream::Inbox), Some(noon()));
}

#[test]
fn a_window_that_comes_to_the_front_refreshes_while_it_is_live_and_not_before() {
    let mut shell = Shell::new();
    assert_eq!(shell.handle(ShellInput::WindowActivated, morning()), []);

    shell.handle(ShellInput::Heard(Stream::Inbox), morning());
    assert_eq!(
        shell.handle(ShellInput::WindowActivated, morning()),
        [ShellEffect::Refresh(Stream::Inbox)]
    );

    shell.handle(ShellInput::Ended(Stream::Inbox), morning());
    assert_eq!(shell.handle(ShellInput::WindowActivated, morning()), []);
}

const REFRESH: ShellInput = ShellInput::Command(ShellCommand::Refresh);

#[test]
fn command_r_refreshes_in_the_window_and_in_a_text_field() {
    assert_eq!(
        command_for(COMMANDS, "cmd-r", Focus::Commands),
        Some(ShellCommand::Refresh)
    );
    assert_eq!(
        command_for(COMMANDS, "cmd-r", Focus::Text),
        Some(ShellCommand::Refresh)
    );
    assert_eq!(
        command_for(COMMANDS, "r", Focus::Commands),
        None,
        "R alone is the seen mark"
    );
}

#[test]
fn a_refresh_asks_review_while_the_inbox_is_live_and_not_before() {
    let mut shell = Shell::new();
    assert_eq!(shell.handle(REFRESH, morning()), []);
    assert_eq!(shell.refreshing(morning()), Refreshing::Idle);

    shell.handle(ShellInput::Heard(Stream::Inbox), morning());
    assert_eq!(
        shell.handle(REFRESH, morning()),
        [ShellEffect::Refresh(Stream::Inbox)]
    );
    assert_eq!(shell.refreshing(morning()), Refreshing::Asking);
}

#[test]
fn what_said_too_much_is_followed_again_by_a_refresh_of_mine_alone() {
    let streams = [
        Stream::Inbox,
        Stream::Sessions,
        Stream::Fleet,
        Stream::Layouts,
        Stream::Mail,
        Stream::Questions,
    ];
    for stream in streams {
        let mut shell = Shell::new();
        shell.handle(ShellInput::Heard(stream.clone()), morning());
        let too_large = ShellInput::Refused {
            stream: stream.clone(),
            refusal: Refusal::TooLarge,
        };
        shell.handle(too_large, morning());
        assert_eq!(shell.connection(&stream), Connection::TooLarge);
        assert_eq!(shell.handle(ShellInput::WindowActivated, morning()), []);

        assert!(shell.offers_in_a_menu(&ShellCommand::Refresh), "{stream:?}");
        assert_eq!(
            shell.handle(REFRESH, morning()),
            [ShellEffect::Follow(stream.clone())]
        );
        assert_eq!(shell.connection(&stream), Connection::Connecting);
        assert_eq!(shell.handle(REFRESH, morning()), [], "it is on its way");
    }
}

#[test]
fn a_change_that_said_too_much_is_followed_again_by_a_refresh_while_i_look_at_it() {
    let mut shell = Shell::new();
    let looked = vec![change("one"), change("two")];
    shell.handle(ShellInput::Looked(looked.clone()), morning());
    shell.handle(ShellInput::Heard(Stream::Change(change("two"))), morning());
    let one = Stream::Change(change("one"));
    let too_large = ShellInput::Refused {
        stream: one.clone(),
        refusal: Refusal::TooLarge,
    };
    shell.handle(too_large.clone(), morning());
    assert_eq!(shell.handle(ShellInput::WindowActivated, morning()), []);

    assert!(shell.offers_in_a_menu(&ShellCommand::Refresh));
    assert_eq!(
        shell.handle(REFRESH, morning()),
        [ShellEffect::LookAt(looked)]
    );
    assert_eq!(shell.connection(&one), Connection::Connecting);
    let two = Stream::Change(change("two"));
    assert_eq!(shell.connection(&two), Connection::Live);
    assert_eq!(shell.handle(REFRESH, morning()), [], "it is on its way");

    shell.handle(too_large, morning());
    shell.handle(ShellInput::Looked(vec![change("two")]), morning());
    assert_eq!(shell.handle(REFRESH, morning()), [], "I look elsewhere");
}

#[test]
fn a_refresh_asks_review_too_while_another_stream_said_too_much() {
    let mut shell = Shell::new();
    shell.handle(ShellInput::Heard(Stream::Inbox), morning());
    let too_large = ShellInput::Refused {
        stream: Stream::Fleet,
        refusal: Refusal::TooLarge,
    };
    shell.handle(too_large, morning());

    assert_eq!(
        shell.handle(REFRESH, morning()),
        [
            ShellEffect::Refresh(Stream::Inbox),
            ShellEffect::Follow(Stream::Fleet)
        ]
    );
    assert_eq!(shell.refreshing(morning()), Refreshing::Asking);
}

#[test]
fn a_refresh_asks_until_the_sources_say_how_current_they_are() {
    let mut shell = live();
    shell.handle(REFRESH, morning());

    shell.handle(ShellInput::Heard(Stream::Inbox), morning());
    assert_eq!(
        shell.refreshing(morning()),
        Refreshing::Asking,
        "a message that changes no source does not answer it"
    );

    assert_eq!(shell.handle(ShellInput::RefreshAnswered, morning()), []);
    assert_eq!(shell.refreshing(morning()), Refreshing::Idle);
}

#[test]
fn a_refresh_that_the_sources_do_not_answer_stops_showing_after_a_while() {
    let mut shell = live();
    shell.handle(REFRESH, morning());

    let just_before = morning() + REFRESH_SHOWN_FOR - chrono::TimeDelta::seconds(1);
    assert_eq!(shell.refreshing(just_before), Refreshing::Asking);
    assert_eq!(
        shell.refreshing(morning() + REFRESH_SHOWN_FOR),
        Refreshing::Idle
    );
}

#[test]
fn a_window_that_comes_to_the_front_refreshes_and_says_nothing_of_it() {
    let mut shell = live();

    assert_eq!(
        shell.handle(ShellInput::WindowActivated, morning()),
        [ShellEffect::Refresh(Stream::Inbox)]
    );
    assert_eq!(shell.refreshing(morning()), Refreshing::Idle);

    shell.handle(REFRESH, morning());
    shell.handle(ShellInput::WindowActivated, morning());
    assert_eq!(
        shell.refreshing(morning()),
        Refreshing::Asking,
        "the one that I asked for still waits"
    );
}

#[test]
fn a_refresh_is_not_waited_for_once_the_inbox_stream_ends() {
    let mut shell = live();
    shell.handle(REFRESH, morning());

    shell.handle(ShellInput::Ended(Stream::Inbox), morning());

    assert_eq!(shell.refreshing(morning()), Refreshing::Idle);
}

#[test]
fn the_keys_are_where_they_were_last_said_to_be() {
    let mut shell = Shell::new();

    shell.handle(ShellInput::Focused(Focus::Text), morning());
    assert_eq!(shell.focus(), Focus::Text);

    shell.handle(ShellInput::Focused(Focus::Commands), morning());
    assert_eq!(shell.focus(), Focus::Commands);
}

/// The change of `branch` of widgets.
fn change(branch: &str) -> ChangeRef {
    ChangeRef {
        repository: "example.com/acme/widgets".parse().unwrap(),
        branch: branch.to_owned(),
    }
}

#[test]
fn a_window_follows_the_change_it_looks_at_and_another_one_when_it_looks_elsewhere() {
    let mut shell = Shell::new();
    assert_eq!(shell.looking().count(), 0);

    let looked = shell.handle(ShellInput::Looked(vec![change("one")]), morning());
    assert_eq!(looked, [ShellEffect::LookAt(vec![change("one")])]);
    assert!(shell.looking().eq([&change("one")]));
    assert_eq!(
        shell.connection(&Stream::Change(change("one"))),
        Connection::Connecting
    );

    // The same change again is the same look.
    assert_eq!(
        shell.handle(ShellInput::Looked(vec![change("one")]), morning()),
        []
    );
    shell.handle(ShellInput::Heard(Stream::Change(change("one"))), morning());
    assert_eq!(
        shell.connection(&Stream::Change(change("one"))),
        Connection::Live
    );
    assert_eq!(
        shell.live_at(&Stream::Change(change("one"))),
        Some(morning())
    );

    let elsewhere = shell.handle(ShellInput::Looked(vec![change("two")]), noon());
    assert_eq!(elsewhere, [ShellEffect::LookAt(vec![change("two")])]);
    assert_eq!(
        shell.connection(&Stream::Change(change("two"))),
        Connection::Connecting
    );
    assert_eq!(shell.live_at(&Stream::Change(change("two"))), None);

    let away = shell.handle(ShellInput::Looked(Vec::new()), noon());
    assert_eq!(away, [ShellEffect::LookAt(Vec::new())]);
    assert_eq!(shell.looking().count(), 0);
}

#[test]
fn each_change_that_a_window_looks_at_stands_by_itself_and_one_that_stays_goes_on() {
    let stream = |branch: &str| Stream::Change(change(branch));
    let mut shell = Shell::new();
    let both = vec![change("one"), change("two")];
    assert_eq!(
        shell.handle(ShellInput::Looked(both.clone()), morning()),
        [ShellEffect::LookAt(both.clone())]
    );
    shell.handle(ShellInput::Heard(stream("one")), morning());
    assert_eq!(shell.connection(&stream("one")), Connection::Live);
    assert_eq!(shell.connection(&stream("two")), Connection::Connecting);

    shell.handle(ShellInput::Heard(stream("two")), morning());
    let ended = shell.handle(ShellInput::Ended(stream("two")), noon());
    assert_eq!(ended, [ShellEffect::LookAt(both)]);
    assert_eq!(shell.connection(&stream("one")), Connection::Live);
    assert_eq!(shell.connection(&stream("two")), Connection::Connecting);

    let with_another = vec![change("one"), change("three")];
    shell.handle(ShellInput::Looked(with_another), noon());
    assert_eq!(shell.connection(&stream("one")), Connection::Live);
    assert_eq!(shell.handle(ShellInput::Heard(stream("two")), noon()), []);
    assert_eq!(shell.live_at(&stream("two")), None, "nobody looks at it");
}

#[test]
fn the_stream_of_a_change_that_ends_by_itself_is_opened_again_while_the_window_looks_at_it() {
    let mut shell = Shell::new();
    shell.handle(ShellInput::Looked(vec![change("one")]), morning());
    shell.handle(ShellInput::Heard(Stream::Change(change("one"))), morning());

    let ended = shell.handle(ShellInput::Ended(Stream::Change(change("one"))), noon());

    assert_eq!(ended, [ShellEffect::LookAt(vec![change("one")])]);
    assert_eq!(
        shell.connection(&Stream::Change(change("one"))),
        Connection::Connecting
    );
    // What it brought was as the daemon had it until then.
    assert_eq!(shell.live_at(&Stream::Change(change("one"))), Some(noon()));

    shell.handle(ShellInput::Looked(Vec::new()), noon());
    assert_eq!(
        shell.handle(ShellInput::Ended(Stream::Change(change("one"))), noon()),
        []
    );
}

#[test]
fn a_change_that_the_daemon_does_not_know_says_so_and_is_not_tried_again() {
    let mut shell = Shell::new();
    shell.handle(ShellInput::Looked(vec![change("one")]), morning());
    let not_known = ShellInput::Refused {
        stream: Stream::Change(change("one")),
        refusal: Refusal::NotKnown,
    };

    assert_eq!(shell.handle(not_known, morning()), []);

    assert_eq!(
        shell.connection(&Stream::Change(change("one"))),
        Connection::NotKnown
    );
    // The inbox is another stream, and stands as it did.
    assert_eq!(shell.connection(&Stream::Inbox), Connection::Connecting);
}

/// The daemon says that it does not know the change `one`.
fn not_known() -> ShellInput {
    ShellInput::Refused {
        stream: Stream::Change(change("one")),
        refusal: Refusal::NotKnown,
    }
}

#[test]
fn a_change_that_a_daemon_did_not_know_yet_is_asked_for_again_once_the_inbox_says_more() {
    let mut shell = live();
    let looked = vec![change("one"), change("two")];
    shell.handle(ShellInput::Looked(looked.clone()), morning());
    shell.handle(ShellInput::Heard(Stream::Change(change("two"))), morning());
    assert_eq!(shell.handle(not_known(), noon()), []);

    // The inbox is open, and says the branches that the daemon has read by now.
    let branches = shell.handle(ShellInput::Heard(Stream::Inbox), noon());

    assert_eq!(branches, [ShellEffect::LookAt(looked)]);
    let stands = |shell: &Shell, name| shell.connection(&Stream::Change(change(name)));
    assert_eq!(stands(&shell, "two"), Connection::Live);

    shell.handle(ShellInput::Heard(Stream::Change(change("one"))), noon());
    assert_eq!(stands(&shell, "one"), Connection::Live);
    assert_eq!(shell.handle(ShellInput::Heard(Stream::Inbox), noon()), []);
}

#[test]
fn a_change_that_a_daemon_did_not_serve_is_asked_for_again_once_the_inbox_is_back() {
    let mut shell = live();
    let looked = vec![change("one")];
    shell.handle(ShellInput::Looked(looked.clone()), morning());
    let not_served = ShellInput::Refused {
        stream: Stream::Change(change("one")),
        refusal: Refusal::NotServed,
    };
    shell.handle(not_served, morning());
    let more = shell.handle(ShellInput::Heard(Stream::Inbox), morning());
    assert_eq!(more, [], "it is the same daemon still");

    shell.handle(ShellInput::Ended(Stream::Inbox), noon());
    let another = shell.handle(ShellInput::Heard(Stream::Inbox), noon());

    assert_eq!(another, [ShellEffect::LookAt(looked)]);
    assert_eq!(shell.handle(ShellInput::Heard(Stream::Inbox), noon()), []);
}

#[test]
fn what_the_inbox_says_when_it_is_back_counts_for_a_change_that_is_asked_for_meanwhile() {
    let mut shell = live();
    let looked = vec![change("one"), change("two")];
    shell.handle(ShellInput::Looked(looked.clone()), morning());
    let not_served = ShellInput::Refused {
        stream: Stream::Change(change("two")),
        refusal: Refusal::NotServed,
    };
    shell.handle(not_served, morning());
    shell.handle(ShellInput::Ended(Stream::Inbox), noon());
    let back = shell.handle(ShellInput::Heard(Stream::Inbox), noon());
    assert_eq!(back, [ShellEffect::LookAt(looked.clone())]);

    // The branches may have come between the answer of the daemon and its way to here.
    let again = shell.handle(not_known(), noon());

    assert_eq!(again, [ShellEffect::LookAt(looked)]);
}

#[test]
fn a_change_that_said_too_much_is_not_asked_for_again_when_the_inbox_is_back() {
    let mut shell = live();
    let looked = vec![change("one"), change("two")];
    shell.handle(ShellInput::Looked(looked), morning());
    let refused = |name, refusal| ShellInput::Refused {
        stream: Stream::Change(change(name)),
        refusal,
    };
    shell.handle(refused("one", Refusal::NotServed), morning());
    shell.handle(refused("two", Refusal::TooLarge), morning());

    shell.handle(ShellInput::Ended(Stream::Inbox), noon());
    let another = shell.handle(ShellInput::Heard(Stream::Inbox), noon());

    assert_eq!(another, [ShellEffect::LookAt(vec![change("one")])]);
    let two = Stream::Change(change("two"));
    assert_eq!(shell.connection(&two), Connection::TooLarge);
}

#[test]
fn a_change_that_said_too_much_is_not_asked_for_again_with_another_one() {
    let mut shell = live();
    let looked = vec![change("one"), change("two")];
    shell.handle(ShellInput::Looked(looked.clone()), morning());
    let two = Stream::Change(change("two"));
    let too_large = ShellInput::Refused {
        stream: two.clone(),
        refusal: Refusal::TooLarge,
    };
    shell.handle(too_large, morning());
    shell.handle(not_known(), morning());

    let branches = shell.handle(ShellInput::Heard(Stream::Inbox), noon());

    assert_eq!(branches, [ShellEffect::LookAt(vec![change("one")])]);
    assert_eq!(shell.connection(&two), Connection::TooLarge);
    assert_eq!(
        shell.handle(ShellInput::Looked(looked.clone()), noon()),
        [],
        "I look at both all the while"
    );
    assert!(
        shell
            .handle(REFRESH, noon())
            .contains(&ShellEffect::LookAt(looked))
    );
}

#[test]
fn a_change_that_is_gone_says_so_all_the_while_it_is_asked_for_again() {
    let mut shell = live();
    let looked = vec![change("one")];
    shell.handle(ShellInput::Looked(looked.clone()), morning());
    shell.handle(not_known(), morning());

    for _ in 0..2 {
        let asked = shell.handle(ShellInput::Heard(Stream::Inbox), noon());
        assert_eq!(asked, [ShellEffect::LookAt(looked.clone())]);
        let of_it = Stream::Change(change("one"));
        assert_eq!(shell.connection(&of_it), Connection::NotKnown);

        assert_eq!(shell.handle(not_known(), noon()), []);
        assert_eq!(shell.connection(&of_it), Connection::NotKnown);
    }
}

#[test]
fn what_the_inbox_says_while_a_change_is_asked_for_asks_nothing_and_counts_once_it_is_not_known() {
    let mut shell = live();
    let looked = vec![change("one")];
    shell.handle(ShellInput::Looked(looked.clone()), morning());

    for _ in 0..2 {
        assert_eq!(shell.handle(ShellInput::Heard(Stream::Inbox), noon()), []);
    }

    // The branches may have come between the answer of the daemon and its way to here.
    let again = shell.handle(not_known(), noon());
    assert_eq!(again, [ShellEffect::LookAt(looked)]);
    assert_eq!(shell.handle(not_known(), noon()), []);
    assert_eq!(
        shell.connection(&Stream::Change(change("one"))),
        Connection::NotKnown
    );
}

#[test]
fn coming_to_the_front_asks_once_whichever_streams_are_live() {
    let mut shell = live();
    shell.handle(ShellInput::Looked(vec![change("one")]), morning());
    shell.handle(ShellInput::Heard(Stream::Change(change("one"))), morning());

    assert_eq!(
        shell.handle(ShellInput::WindowActivated, noon()),
        [ShellEffect::Refresh(Stream::Inbox)]
    );
}

#[test]
fn counting_another_head_follows_the_inbox_and_the_change_again_and_the_same_head_changes_nothing()
{
    let mut shell = live();
    let looked = change("feature/one");
    shell.handle(ShellInput::Looked(vec![looked.clone()]), morning());
    shell.handle(
        ShellInput::Heard(Stream::Change(change("feature/one"))),
        morning(),
    );

    let same = shell.handle(ShellInput::Counted(UnreadCounts::Pushed), noon());
    let here = shell.handle(ShellInput::Counted(UnreadCounts::Here), noon());

    assert_eq!(same, []);
    assert_eq!(
        here,
        [
            ShellEffect::Follow(Stream::Inbox),
            ShellEffect::LookAt(vec![looked]),
        ]
    );
    assert_eq!(shell.unread_counts(), UnreadCounts::Here);
    assert_eq!(shell.connection(&Stream::Inbox), Connection::Connecting);
    assert_eq!(
        shell.connection(&Stream::Change(change("feature/one"))),
        Connection::Connecting
    );
}

#[test]
fn a_window_starts_on_the_head_its_settings_count() {
    assert_eq!(Shell::new().unread_counts(), UnreadCounts::Pushed);
    assert_eq!(
        Shell::counting(UnreadCounts::Here).unread_counts(),
        UnreadCounts::Here
    );
}

/// What a feature offers, one line for each title.
fn offers(titles: &[&str]) -> Vec<Offer<String>> {
    let offer = |title: &&str| Offer {
        id: (*title).to_owned(),
        under: "Places",
        kind: None,
        symbol: Some(Symbol::Workspace),
        title: (*title).to_owned(),
        beside: String::new(),
        right: String::new(),
        mark: None,
        words: String::new(),
        command: (*title).to_owned(),
        then: if *title == "setting" {
            Then::Stays
        } else {
            Then::Closes
        },
    };
    titles.iter().map(offer).collect()
}

const OPEN: ShellInput = ShellInput::Command(ShellCommand::Open(Page::EVERYTHING));

#[test]
fn the_palette_takes_the_keys_and_gives_them_back_to_where_they_were() {
    for beneath in [Focus::Commands, Focus::Text] {
        let mut shell = Shell::new();
        shell.handle(ShellInput::Focused(beneath), morning());
        assert_eq!(
            shell.command_for("cmd-k"),
            Some(ShellCommand::Open(Page::EVERYTHING))
        );
        shell.handle(OPEN, morning());
        assert_eq!(shell.focus(), Focus::Menu);

        let shown = shell.palette_over(offers(&["one"])).expect("it is open");
        assert_eq!(shell.in_the_palette(PaletteCommand::Close, &shown), None);
        assert_eq!(shell.focus(), beneath);
        assert_eq!(shell.palette_over(offers(&["one"])), None);
    }
}

#[test]
fn a_line_that_i_choose_closes_the_palette_and_a_setting_leaves_it_open() {
    let mut shell = Shell::new();
    shell.handle(OPEN, morning());

    let shown = shell.palette_over(offers(&["setting", "one"])).unwrap();
    let chosen = shell.in_the_palette(PaletteCommand::Choose, &shown);
    assert_eq!(chosen.as_deref(), Some("setting"));
    assert_eq!(shell.focus(), Focus::Menu);

    shell.in_the_palette(PaletteCommand::Next, &shown);
    let shown = shell.palette_over(offers(&["setting", "one"])).unwrap();
    let chosen = shell.in_the_palette(PaletteCommand::Choose, &shown);
    assert_eq!(chosen.as_deref(), Some("one"));
    assert_eq!(shell.over(), &Over::Nothing);
}

#[test]
fn a_page_with_nothing_left_in_it_closes_and_one_whose_search_finds_nothing_does_not() {
    let mut shell = Shell::new();
    let open = ShellInput::Open {
        page: Page::DISPLAY_OPTIONS,
        query: "nothing like it".to_owned(),
    };
    shell.handle(open, morning());
    let shown = shell.palette_over(offers(&["one"])).expect("it is open");
    assert_eq!(shown.lines, []);
    assert_eq!(shown.query, "nothing like it");

    assert_eq!(shell.palette_over::<String>(Vec::new()), None);
    assert_eq!(shell.focus(), Focus::Commands);
}

#[test]
fn the_list_of_every_key_closes_by_its_key_and_by_escape_and_the_palette_takes_its_place() {
    for key in ["?", "escape"] {
        let mut shell = Shell::new();
        shell.handle(ShellInput::Command(ShellCommand::ToggleKeys), morning());
        assert_eq!(shell.over(), &Over::Keys);
        assert_eq!(shell.command_for("cmd-r"), None, "it has the keys");
        let command = shell.command_for(key).expect("a key that closes it");
        shell.handle(ShellInput::Command(command), morning());
        assert_eq!(shell.over(), &Over::Nothing);
        assert_eq!(shell.focus(), Focus::Commands);
    }

    let mut shell = Shell::new();
    shell.handle(ShellInput::Command(ShellCommand::ToggleKeys), morning());
    let palette = shell.command_for("cmd-k").expect("it opens the palette");
    shell.handle(ShellInput::Command(palette), morning());
    let shown = shell.palette_over(offers(&["one"])).expect("it is open");
    shell.in_the_palette(PaletteCommand::Close, &shown);
    assert_eq!(shell.focus(), Focus::Commands);
}

#[test]
fn the_list_is_hidden_and_shown_by_its_key_and_a_search_shows_it_again() {
    let mut shell = Shell::new();
    assert_eq!(shell.list(), Panel::Shown);
    let toggle = shell.command_for("\\").expect("a key of the list");
    shell.handle(ShellInput::Command(toggle), morning());
    assert_eq!(shell.list(), Panel::Hidden);

    shell.handle(ShellInput::Focused(Focus::Text), morning());
    assert_eq!(shell.list(), Panel::Shown);
}

#[test]
fn a_first_key_waits_a_moment_for_the_next_one_and_is_told_once() {
    let mut shell = Shell::new();
    shell.wait_after("g", morning());
    let in_time = morning() + NEXT_KEY_WITHIN;
    assert_eq!(shell.first_key(in_time).as_deref(), Some("g"));
    assert_eq!(shell.first_key(in_time), None);

    shell.wait_after("g", morning());
    let too_late = in_time + chrono::TimeDelta::milliseconds(1);
    assert_eq!(shell.first_key(too_late), None);
}

#[test]
fn a_refresh_that_asks_no_forge_shows_for_a_moment_only() {
    let mut shell = live();
    shell.handle(ShellInput::RefreshAsksNoForge, morning());
    assert_eq!(shell.wakes_at(), None, "none was asked");

    shell.handle(REFRESH, morning());
    shell.handle(ShellInput::RefreshAsksNoForge, morning());
    let over = morning() + REFRESH_WITHOUT_FORGE_SHOWN_FOR;
    let just_before = over - chrono::TimeDelta::milliseconds(1);
    assert_eq!(shell.refreshing(just_before), Refreshing::Asking);
    assert_eq!(shell.refreshing(over), Refreshing::Idle);
    assert_eq!(shell.wakes_at(), Some(over));

    shell.handle(ShellInput::TimePassed, over);
    assert_eq!(shell.wakes_at(), None);
}

#[test]
fn a_refresh_that_nobody_answers_wakes_the_window_when_it_is_over() {
    let mut shell = live();
    assert_eq!(shell.wakes_at(), None);
    shell.handle(REFRESH, morning());
    let over = morning() + REFRESH_SHOWN_FOR;
    assert_eq!(shell.wakes_at(), Some(over));

    shell.handle(ShellInput::TimePassed, over);
    assert_eq!(shell.wakes_at(), None);
    assert_eq!(shell.refreshing(over), Refreshing::Idle);
}

#[test]
fn a_dialog_has_the_keys_until_it_closes_and_gives_them_back() {
    let mut shell = Shell::new();
    shell.handle(ShellInput::Focused(Focus::Text), morning());
    shell.handle(ShellInput::DialogOpened, morning());
    assert_eq!(shell.over(), &Over::Dialog);
    assert_eq!(shell.focus(), Focus::Menu);
    assert_eq!(shell.command_for("cmd-r"), None, "it has the keys");
    assert_eq!(shell.command_for("cmd-k"), None);

    shell.handle(ShellInput::DialogClosed, morning());
    assert_eq!(shell.over(), &Over::Nothing);
    assert_eq!(shell.focus(), Focus::Text);

    shell.handle(ShellInput::Command(ShellCommand::ToggleKeys), morning());
    shell.handle(ShellInput::DialogClosed, morning());
    assert_eq!(shell.over(), &Over::Keys, "something else is open");
}
