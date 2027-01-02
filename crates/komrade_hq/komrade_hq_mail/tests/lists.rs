//! The lists of safehouses, driven as the app drives them.

mod common;

use std::collections::BTreeSet;

use common::{
    API, DOCS, Mail, ended, id, listed, mine, newest, of_workspace, opened, safehouse, workspace,
};
use komrade_control_api::{Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_mail::{
    Empty, Filter, MailCommand, MailEvent, MailInput, NoAnswer, Older, ReplyTo, Shown, Writing,
};
use komrade_hq_shell::Within;
use komrade_walkie_talkie_api::{ListSafehouses, ListedSafehouse, MessagesOf, MyMailChange, Scope};

const ALL: MailCommand = MailCommand::Show {
    filter: Filter::All,
};

/// Two that are unread, and two that are not.
fn four() -> Mail {
    Mail::with(mine(&[
        safehouse(1, API, 1),
        safehouse(2, DOCS, 0),
        safehouse(3, DOCS, 2),
        safehouse(4, API, 0),
    ]))
}

fn search(query: &str) -> MailCommand {
    MailCommand::Search {
        query: query.to_owned(),
    }
}

fn asks() -> MailEvent {
    MailEvent::ListAsked {
        workspace: workspace(),
        list: ListSafehouses {
            of: Some(MessagesOf::Scope(of_workspace())),
            only: BTreeSet::new(),
            most: 50,
        },
    }
}

fn answers(answer: Result<Vec<u64>, NoAnswer>) -> MailInput {
    let answer = answer.map(|numbers| {
        let safehouses = numbers.into_iter().map(|it| safehouse(it, API, 0));
        listed(&safehouses.collect::<Vec<_>>())
    });
    MailInput::Listed {
        workspace: workspace(),
        answer,
    }
}

fn not_now() -> NoAnswer {
    NoAnswer::NotNow {
        reason: "it is busy".to_owned(),
    }
}

#[test]
fn the_place_opens_on_what_is_unread_and_each_filter_says_how_much_it_has() {
    let mut mail = four();
    assert_eq!(mail.state.view().list, None, "no mail is in sight");

    mail.shows(Shown::Place);

    assert_eq!(mail.rows(), [id(3), id(1)], "the newest first");
    let filters = mail.list().filters;
    assert_eq!(filters.map(|it| it.count), [2, 4]);
    assert_eq!(filters.map(|it| it.is_on), [true, false]);
    mail.does(ALL);
    let what_is_left_first = [id(3), id(1), id(4), id(2)];
    assert_eq!(mail.rows(), what_is_left_first);
}

#[test]
fn what_i_read_stays_where_it_is_until_i_go_on() {
    let mut mail = four();
    mail.shows(Shown::Place);
    assert_eq!(mail.selected(), Some(id(3)));

    mail.mine_is(mine(&[safehouse(1, API, 1), safehouse(3, DOCS, 0)]));

    assert_eq!(mail.rows(), [id(3), id(1)]);
    assert_eq!(mail.list().rows[0].unread, 0);
    assert_eq!(mail.list().filters[0].count, 1);
    mail.does(MailCommand::Next);
    assert_eq!(mail.selected(), Some(id(1)));
    assert_eq!(mail.rows(), [id(1)]);
}

#[test]
fn the_one_i_am_at_stays_when_i_search_or_choose_the_filter_again() {
    let mut mail = four();
    mail.shows(Shown::Place);
    mail.does(MailCommand::Choose { safehouse: id(3) });
    mail.mine_is(mine(&[safehouse(1, API, 1)]));
    let unread = MailCommand::Show {
        filter: Filter::Unread,
    };

    let commands = [
        MailCommand::OpenSearch,
        search("subject"),
        MailCommand::CloseSearch,
        unread,
    ];
    for command in commands {
        mail.does(command.clone());
        assert_eq!(mail.selected(), Some(id(3)), "{command:?}");
    }

    mail.does(search("subject 1"));
    assert_eq!(mail.selected(), Some(id(1)), "it has not these words");
}

#[test]
fn a_list_says_whether_there_are_older_ones_only_when_the_daemon_did() {
    let mut mail = four();
    mail.shows(Shown::Place);
    assert_eq!(mail.list().older, Older::None, "it leaves out others too");
    mail.does(MailCommand::Show {
        filter: Filter::All,
    });
    assert_eq!(mail.list().older, Older::NotKnown);

    mail.shows(Shown::Workspace(workspace()));
    assert_eq!(mail.list().older, Older::None, "it has no row yet");
    mail.said(of_workspace(), opened(Some(4)));
    mail.takes(answers(Ok(vec![4])));
    assert_eq!(mail.list().older, Older::None);
}

#[test]
fn an_old_one_that_the_daemon_lists_no_more_stays_while_i_am_at_it() {
    let mut mail = four();
    mail.shows(Shown::Place);
    mail.does(MailCommand::Choose { safehouse: id(1) });

    mail.mine_is(mine(&[safehouse(3, DOCS, 2)]));

    assert_eq!(mail.selected(), Some(id(1)));
    assert_eq!(mail.list().rows[1].unread, 0);
}

#[test]
fn the_keys_go_through_the_list_and_stop_at_its_ends() {
    let mut mail = four();
    mail.shows(Shown::Place);

    mail.does(MailCommand::Previous);
    assert_eq!(mail.selected(), Some(id(3)));
    mail.does(MailCommand::Next);
    mail.does(MailCommand::Next);
    assert_eq!(mail.selected(), Some(id(1)));

    assert!(mail.state.wakes_at().is_some(), "I may only be passing it");
    mail.wakes();
    assert_eq!(mail.state.wakes_at(), None);
}

#[test]
fn choosing_one_takes_away_what_hides_it() {
    let mut mail = four();
    mail.shows(Shown::Place);
    mail.does(search("subject 3"));

    mail.does(MailCommand::Choose { safehouse: id(2) });

    assert_eq!(mail.selected(), Some(id(2)));
    assert_eq!(mail.list().search, None);
    assert_eq!(mail.rows().len(), 4);
    mail.does(MailCommand::Choose { safehouse: id(77) });
    assert_eq!(mail.selected(), Some(id(2)), "nobody knows that one");
}

#[test]
fn a_search_finds_words_of_a_subject_an_address_and_the_last_message() {
    let mut mail = four();
    mail.shows(Shown::Place);
    mail.does(ALL);
    assert_eq!(
        mail.does(MailCommand::OpenSearch),
        [MailEvent::FieldEntered]
    );

    mail.does(search("GMQ on"));
    assert_eq!(mail.rows(), [id(3), id(2)]);
    mail.does(search("subject 2"));
    assert_eq!(mail.selected(), Some(id(2)), "the selection goes along");
    mail.does(search("nothing has this"));
    assert_eq!(mail.list().empty, Some(Empty::NotFound));

    assert_eq!(mail.does(MailCommand::KeepSearch), [MailEvent::FieldLeft]);
    assert!(mail.list().search.is_some());
    assert_eq!(mail.does(MailCommand::CloseSearch), [MailEvent::FieldLeft]);
    assert_eq!(mail.does(MailCommand::CloseSearch), []);
    assert_eq!(mail.rows().len(), 4);
}

#[test]
fn the_place_goes_by_the_switch() {
    let mut mail = four();
    mail.shows(Shown::Place);
    mail.does(ALL);

    let gmq = BTreeSet::from(["gmq".parse().unwrap()]);
    mail.takes(MailInput::ListWithin(Within::Projects(gmq)));
    assert_eq!(mail.rows(), [id(3), id(2)]);

    let kp = BTreeSet::from(["kp".parse().unwrap()]);
    mail.takes(MailInput::ListWithin(Within::Projects(kp)));
    assert_eq!(mail.rows(), [id(1), id(4)]);
    assert_eq!(mail.selected(), Some(id(1)));
}

#[test]
fn an_empty_list_says_why() {
    let mut mail = Mail::with(mine(&[]));
    mail.shows(Shown::Place);
    let mut why = vec![mail.list().empty];
    mail.does(ALL);
    why.push(mail.list().empty);
    mail.takes(MailInput::NotServed);
    why.push(mail.list().empty);

    let expected = [Empty::NothingUnread, Empty::NoMail, Empty::NotRead];
    assert_eq!(why, expected.map(Some));
}

#[test]
fn the_one_i_am_at_does_not_pass_for_current_mail_over_a_daemon_that_serves_none() {
    let mut mail = four();
    mail.shows(Shown::Place);

    mail.takes(MailInput::NotServed);

    assert_eq!(mail.rows(), [id(3)]);
    let trouble = mail.list().trouble.as_deref();
    assert_eq!(trouble, Some("the daemon does not serve mail"));

    let mut later = mail.mine.clone();
    later.safehouses.clear();
    mail.takes(MailInput::Mine(StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(2),
        revision: Revision::new(1),
        state: later,
    })));
    assert_eq!(mail.list().trouble, None);
}

#[test]
fn the_messages_of_a_workspace_are_followed_while_its_tab_is_in_sight() {
    let mut mail = four();

    mail.shows(Shown::Workspace(workspace()));
    assert_eq!(mail.follows, BTreeSet::from([of_workspace()]));
    assert_eq!(mail.list().empty, Some(Empty::NotRead));
    mail.shows(Shown::Place);
    assert!(!mail.follows.contains(&of_workspace()));
}

#[test]
fn a_workspace_is_listed_again_for_a_new_message_and_once_for_a_burst() {
    let mut mail = four();
    mail.shows(Shown::Workspace(workspace()));

    assert_eq!(mail.said(of_workspace(), opened(Some(4))), [asks()]);
    assert_eq!(mail.said(of_workspace(), newest(5)), []);
    assert_eq!(mail.said(of_workspace(), newest(6)), []);
    assert_eq!(mail.takes(answers(Ok(vec![4, 1]))), [asks()]);
    assert_eq!(mail.takes(answers(Ok(vec![6, 4, 1]))), []);

    assert_eq!(mail.rows(), [id(1), id(6), id(4)]);
    assert_eq!(mail.said(of_workspace(), newest(7)), [asks()]);
}

/// A mark is no new message, so the list of the workspace is not asked for again.
#[test]
fn what_is_unread_in_a_workspace_is_what_my_mailbox_says() {
    let mut mail = four();
    mail.shows(Shown::Workspace(workspace()));
    mail.said(of_workspace(), opened(Some(4)));
    mail.takes(answers(Ok(vec![4, 1])));
    let row = |mail: &Mail| {
        let row = mail.list().rows.iter().find(|it| it.id == id(1)).unwrap();
        row.unread
    };
    assert_eq!(row(&mail), 1);

    mail.mine_is(mine(&[safehouse(1, API, 0)]));

    assert_eq!(row(&mail), 0);
}

#[test]
fn a_list_that_did_not_come_is_asked_for_again_and_what_was_there_stays() {
    let mut mail = four();
    mail.shows(Shown::Workspace(workspace()));
    mail.said(of_workspace(), opened(Some(4)));
    mail.takes(answers(Ok(vec![4])));

    mail.said(of_workspace(), newest(5));
    assert_eq!(mail.takes(answers(Err(not_now()))), []);
    assert_eq!(mail.list().trouble.as_deref(), Some("it is busy"));
    assert_eq!(mail.rows(), [id(4)]);
    assert_eq!(mail.wakes(), [asks()]);
    mail.takes(answers(Ok(vec![5, 4])));
    assert_eq!(mail.list().trouble, None);

    let refused = NoAnswer::Refused {
        reason: "no".to_owned(),
    };
    mail.said(of_workspace(), newest(6));
    mail.takes(answers(Err(refused)));
    assert_eq!(
        mail.state.wakes_at(),
        None,
        "it is refused the next time too"
    );
}

#[test]
fn a_workspace_is_listed_again_once_its_stream_is_back() {
    let mut mail = four();
    mail.shows(Shown::Workspace(workspace()));
    mail.said(of_workspace(), opened(Some(4)));
    mail.takes(answers(Err(not_now())));

    mail.said(of_workspace(), ended());
    assert_eq!(mail.state.wakes_at(), None, "the stream says when");
    assert_eq!(mail.list().trouble.as_deref(), Some("it stopped"));
    assert_eq!(mail.said(of_workspace(), opened(Some(4))), [asks()]);
}

#[test]
fn a_change_of_before_the_snapshot_changes_nothing() {
    let mut mail = four();
    mail.shows(Shown::Place);
    mail.takes(MailInput::Mine(StreamMessage::Resync(Snapshot {
        run: RunId::from_random_bits(1),
        revision: Revision::new(9),
        state: mine(&[safehouse(5, API, 1)]),
    })));

    mail.changes(MyMailChange::SafehouseLeft { id: id(5) });

    assert_eq!(mail.rows(), [id(5), id(3)], "the selected one stays");
}

/// The safehouse 9, which two agents have without me.
fn of_two_agents() -> ListedSafehouse {
    ListedSafehouse {
        with: vec![API.parse().unwrap(), DOCS.parse().unwrap()],
        ..safehouse(9, API, 0)
    }
}

fn goes_to(number: u64) -> MailInput {
    MailInput::GoTo {
        safehouse: id(number),
    }
}

fn found(number: u64, safehouses: &[ListedSafehouse]) -> MailInput {
    MailInput::Found {
        safehouse: id(number),
        answer: Ok(listed(safehouses)),
    }
}

#[test]
fn a_safehouse_that_i_have_no_part_in_opens_to_read_alone() {
    let mut mail = four();
    let asked = mail.takes(goes_to(9));
    let list = ListSafehouses {
        of: Some(MessagesOf::Scope(Scope::Safehouse { id: id(9) })),
        only: BTreeSet::new(),
        most: 1,
    };
    let safehouse = id(9);
    assert_eq!(asked, [MailEvent::SafehouseAsked { safehouse, list }]);

    mail.shows(Shown::Place);
    let mut events = mail.takes(found(9, &[of_two_agents()]));
    assert_eq!(mail.selected(), Some(id(9)));
    assert_eq!(mail.open().writing, Writing::ReadOnly);
    assert!(mail.follows.contains(&Scope::Safehouse { id: id(9) }));
    events.extend(mail.does(MailCommand::Reply(ReplyTo::TheNext)));
    let marks =
        |it: &MailEvent| matches!(it, MailEvent::MarkAsked { .. } | MailEvent::FieldEntered);
    assert!(!events.iter().any(marks), "{events:?}");

    mail.does(MailCommand::Choose { safehouse: id(1) });
    assert_eq!(mail.rows(), [id(3), id(1)], "it is not among my mail");
}

#[test]
fn a_safehouse_of_mine_opens_at_once_and_i_can_write_in_it() {
    let mut mail = four();
    assert_eq!(mail.takes(goes_to(2)), []);
    mail.shows(Shown::Place);
    assert_eq!(mail.selected(), Some(id(2)));
    assert_eq!(mail.open().writing, Writing::Open);
}

#[test]
fn without_my_mailbox_no_safehouse_says_that_i_have_no_part_in_it() {
    let mut mail = four();
    mail.takes(MailInput::NotServed);
    mail.shows(Shown::Place);
    mail.takes(goes_to(2));
    mail.takes(found(2, &[safehouse(2, DOCS, 0)]));
    assert_eq!(mail.selected(), Some(id(2)));
    assert_eq!(mail.open().writing, Writing::NotKnown);
}

#[test]
fn a_safehouse_that_comes_after_i_went_on_does_not_take_me_back() {
    let does = |command: MailCommand| vec![MailInput::Command(command)];
    let message = "msg-7f3a9c-3".parse().unwrap();
    let went_on = [
        does(MailCommand::Next),
        does(MailCommand::Previous),
        does(MailCommand::OpenSelected),
        does(MailCommand::Choose { safehouse: id(1) }),
        does(MailCommand::Reply(ReplyTo::TheNext)),
        does(MailCommand::Reply(ReplyTo::This(message))),
        does(MailCommand::OpenSearch),
        does(search("subject")),
        does(ALL),
        vec![
            MailInput::InSight(None),
            MailInput::InSight(Some(Shown::Place)),
        ],
    ];
    let mut taken_back = Vec::new();
    for went_on in went_on {
        let mut mail = four();
        mail.shows(Shown::Place);
        mail.takes(goes_to(9));
        for input in went_on.clone() {
            mail.takes(input);
        }
        let before = mail.selected();
        mail.takes(found(9, &[of_two_agents()]));
        if mail.selected() != before {
            taken_back.push(went_on);
        }
    }
    assert_eq!(taken_back, Vec::<Vec<MailInput>>::new());
}

#[test]
fn a_safehouse_that_cannot_be_opened_is_said_with_why() {
    let answers = [
        (Ok(listed(&[])), "The daemon does not have it."),
        (Err(not_now()), "it is busy"),
    ];
    for (answer, why) in answers {
        let mut mail = four();
        mail.shows(Shown::Place);
        mail.takes(goes_to(9));
        let safehouse = id(9);
        let events = mail.takes(MailInput::Found { safehouse, answer });
        let [MailEvent::Say(toast)] = events.as_slice() else {
            panic!("it says so: {events:?}")
        };
        assert_eq!(toast.reason, why);
        assert_eq!(mail.selected(), Some(id(3)), "I stay where I am");
    }
}
