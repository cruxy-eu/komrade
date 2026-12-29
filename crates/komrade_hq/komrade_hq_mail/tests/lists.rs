//! The lists of safehouses, driven as the app drives them.

mod common;

use std::collections::BTreeSet;

use common::{
    API, DOCS, Mail, at, ended, id, listed, mine, newest, of_workspace, opened, safehouse, waiting,
    workspace,
};
use komrade_control_api::{Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_mail::{Empty, Filter, MailCommand, MailEvent, MailInput, NoAnswer, Older, Shown};
use komrade_hq_shell::Within;
use komrade_walkie_talkie_api::{
    Kind, ListSafehouses, MailText, MessagesOf, MyMailChange, Waiting,
};

const ALL: MailCommand = MailCommand::Show {
    filter: Filter::All,
};

/// Two that are unread, one of which waits for me, and two that are not.
fn four() -> Mail {
    Mail::with(mine(
        &[
            safehouse(1, API, 1),
            safehouse(2, DOCS, 0),
            safehouse(3, DOCS, 2),
            safehouse(4, API, 0),
        ],
        &[waiting(1)],
    ))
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
    assert_eq!(filters.map(|it| it.count), [2, 1, 4]);
    assert_eq!(filters.map(|it| it.is_on), [true, false, false]);
    mail.does(ALL);
    let what_is_left_first = [id(3), id(1), id(4), id(2)];
    assert_eq!(mail.rows(), what_is_left_first);
    mail.does(MailCommand::Show {
        filter: Filter::WaitsForMe,
    });
    assert_eq!(mail.rows(), [id(1)]);
}

#[test]
fn what_i_read_stays_where_it_is_until_i_go_on() {
    let mut mail = four();
    mail.shows(Shown::Place);
    assert_eq!(mail.selected(), Some(id(3)));

    mail.mine_is(mine(
        &[safehouse(1, API, 1), safehouse(3, DOCS, 0)],
        &[waiting(1)],
    ));

    assert_eq!(mail.rows(), [id(3), id(1)]);
    assert_eq!(mail.list().rows[0].unread, 0);
    assert_eq!(mail.list().filters[0].count, 1);
    mail.does(MailCommand::Next);
    assert_eq!(mail.selected(), Some(id(1)));
    assert_eq!(mail.rows(), [id(1)]);
}

#[test]
fn a_question_that_i_read_stays_in_the_list_until_it_is_answered() {
    let mut mail = four();
    mail.shows(Shown::Place);

    mail.mine_is(mine(&[safehouse(1, API, 0)], &[waiting(1)]));
    assert_eq!(mail.rows(), [id(3), id(1)]);
    assert_eq!(mail.list().filters[0].count, 1);

    mail.mine_is(mine(&[safehouse(1, API, 0)], &[]));
    assert_eq!(mail.rows(), [id(3)], "I am at it");
}

#[test]
fn the_one_i_am_at_stays_when_i_search_or_choose_the_filter_again() {
    let mut mail = four();
    mail.shows(Shown::Place);
    mail.does(MailCommand::Choose { safehouse: id(3) });
    mail.mine_is(mine(&[safehouse(1, API, 1)], &[waiting(1)]));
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

    mail.mine_is(mine(&[safehouse(3, DOCS, 2)], &[]));

    assert_eq!(mail.selected(), Some(id(1)));
    let row = &mail.list().rows[1];
    assert_eq!((row.unread, row.waits), (0, false));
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
fn the_place_goes_by_the_switch_and_keeps_what_waits_for_me() {
    let mut mail = four();
    mail.shows(Shown::Place);
    mail.does(ALL);

    let gmq = BTreeSet::from(["gmq".parse().unwrap()]);
    mail.takes(MailInput::ListWithin(Within::Projects(gmq)));
    assert_eq!(mail.rows(), [id(3), id(1), id(2)]);

    let kp = BTreeSet::from(["kp".parse().unwrap()]);
    mail.takes(MailInput::ListWithin(Within::Projects(kp)));
    assert_eq!(mail.rows(), [id(1), id(4)]);
    assert_eq!(mail.selected(), Some(id(1)));
}

#[test]
fn an_empty_list_says_why() {
    let mut mail = Mail::with(mine(&[], &[]));
    mail.shows(Shown::Place);
    let mut why = vec![mail.list().empty];
    for filter in [Filter::WaitsForMe, Filter::All] {
        mail.does(MailCommand::Show { filter });
        why.push(mail.list().empty);
    }
    mail.takes(MailInput::NotServed);
    why.push(mail.list().empty);

    let expected = [
        Empty::NothingUnread,
        Empty::NothingWaits,
        Empty::NoMail,
        Empty::NotRead,
    ];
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
fn what_waits_for_me_is_said_when_it_is_something_else_wherever_i_am() {
    let mut mail = Mail::with(mine(&[], &[]));
    let one = mine(&[safehouse(1, API, 1)], &[waiting(1)]);

    assert_eq!(mail.mine_is(one), [MailEvent::WaitsForMe(vec![waiting(1)])]);
    assert_eq!(
        mail.mine_is(mine(&[safehouse(1, API, 0)], &[waiting(1)])),
        []
    );
    assert_eq!(mail.takes(MailInput::NotServed), [MailEvent::WaitsNotKnown]);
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
fn what_is_left_for_me_in_a_workspace_is_what_my_mailbox_says() {
    let mut mail = four();
    mail.shows(Shown::Workspace(workspace()));
    mail.said(of_workspace(), opened(Some(4)));
    mail.takes(answers(Ok(vec![4, 1])));
    let row = |mail: &Mail| {
        let row = mail.list().rows.iter().find(|it| it.id == id(1)).unwrap();
        (row.unread, row.waits)
    };
    assert_eq!(row(&mail), (1, true));

    mail.mine_is(mine(&[safehouse(1, API, 0)], &[]));

    assert_eq!(row(&mail), (0, false));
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
        state: mine(&[safehouse(5, API, 1)], &[]),
    })));

    mail.changes(MyMailChange::SafehouseLeft { id: id(5) });

    assert_eq!(mail.rows(), [id(5), id(3)], "the selected one stays");
}

#[test]
fn a_row_shows_the_oldest_question_where_the_list_is_about_what_waits_and_the_last_message_elsewhere()
 {
    let asks = |number: u64, subject: &str, seconds| Waiting {
        safehouse: id(1),
        subject: Some(MailText::new(subject)),
        sent_at: at(seconds),
        ..waiting(number)
    };
    let waits = [asks(3, "The later one", 9), asks(2, "Which order?", 5)];
    let mut mail = Mail::with(mine(&[safehouse(1, API, 1)], &waits));
    mail.shows(Shown::Place);
    assert_eq!(mail.list().rows[0].asks, None);

    mail.does(MailCommand::Show {
        filter: Filter::WaitsForMe,
    });

    let asks = mail.list().rows[0].asks.as_ref().expect("a question");
    let said = (asks.kind, asks.subject.as_str());
    assert_eq!(said, (Kind::Question, "Which order?"));
}
