//! The list of the stamps, and sending them.

use komrade_control_api::Revision;
use komrade_hq_change::{
    Agents, Fold, ListAt, ListCommand, ListRow, Mailed, OpensOn, Picked, RowPlace, RowStands,
    Since, StampList, StampRow, TreeRow, Wrote, words,
};
use komrade_hq_shell::{SessionName, StartedBy};
use komrade_kernel::SessionId;
use komrade_review_api::{
    Changed, ContentChange, FileAtHead, FileText, ResolvedBy, Sending, SendingEnded, WrittenLines,
};

use super::*;

const ROW: &str = "worktree:/work/greeting";

pub(super) fn agents(sessions: &[(&str, &str)]) -> ChangeInput {
    let sessions = sessions.iter().map(|(id, name)| SessionName {
        id: SessionId::from(*id),
        name: (*name).to_owned(),
        started_by: StartedBy::Komrade,
    });
    ChangeInput::Agents(Agents {
        row: RowId::new(ROW),
        workspace: Some(
            komrade_kernel::WorkspaceAddress::try_from("widgets/greeting".to_owned())
                .expect("an address"),
        ),
        sessions: sessions.collect(),
    })
}

/// Changes with `threads` on the greeting, in a workspace with a session.
fn with(threads: &[ThreadNow]) -> Desktop {
    let mut desktop = Desktop::in_one_column();
    desktop.change.handle(agents(&[("one", "claude")]));
    desktop.arrives(message(GREETING, threads));
    desktop
}

fn not_sent(number: u32, kind: StampKind, line: u32) -> ThreadNow {
    thread(number, kind, new(lines(line, 1)), Stands::NotSent)
}

fn list(desktop: &Desktop) -> &StampList {
    let list = desktop.change.stamps().list.as_ref();
    list.expect("the list is open")
}

fn in_the_list(desktop: &mut Desktop, command: ListCommand) -> Vec<ChangeEvent> {
    desktop.run(ChangeCommand::InTheList(command))
}

/// The numbers of the rows, with the line that is folded as 0.
fn numbers(desktop: &Desktop) -> Vec<u32> {
    let rows = list(desktop).rows.iter().filter_map(|row| match row {
        ListRow::Change(_) => None,
        ListRow::Stamp(row) => Some(row.number),
        ListRow::Resolved { .. } => Some(0),
    });
    rows.collect()
}

fn here(desktop: &Desktop) -> &StampRow {
    let list = list(desktop);
    match &list.rows[list.at.expect("I am at a row")] {
        ListRow::Stamp(row) => row,
        other => panic!("a stamp, and not {other:?}"),
    }
}

/// The key of the list, which waits for no answer.
fn key(desktop: &mut Desktop, key: &str) -> Vec<ChangeEvent> {
    let command = desktop.change.first_command_for(key, Focus::Tab);
    desktop.run(command.expect("a key of the list"))
}

fn sending(comments: &[u32], request: &str) -> Sending {
    Sending {
        request: request.to_owned(),
        address: "claude@widgets/greeting"
            .to_owned()
            .try_into()
            .expect("an address"),
        text: WrittenText::new("a stamp"),
        comments: comments.to_vec(),
        left: 0,
    }
}

pub(super) fn taken(comments: &[u32], request: &str, since: Since) -> Result<Wrote, NotWritten> {
    Ok(Wrote::Taken {
        sending: Box::new(sending(comments, request)),
        since,
    })
}

fn answer(desktop: &mut Desktop, answer: Result<Wrote, NotWritten>) -> Vec<ChangeEvent> {
    desktop.change.handle(ChangeInput::Written(answer))
}

/// The stream says `message` of the change.
fn content(message: ChangeMessage) -> ChangeInput {
    ChangeInput::Content {
        change: change_of(),
        message: Box::new(message),
    }
}

/// Who `take` is for.
fn to(take: &komrade_hq_change::Take) -> String {
    let to = take.to.as_ref().expect("it goes to somebody");
    to.to_string()
}

fn refused(error: DraftError) -> Result<Wrote, NotWritten> {
    Err(NotWritten::Refused(error))
}

#[test]
fn what_was_not_sent_goes_to_the_workspace_in_one_message() {
    let mut desktop = with(&[]);
    desktop.clicks(unified(4, 6));
    desktop.key("b");
    desktop.clicks(unified(8, 6));
    desktop.key("w");
    assert_eq!(desktop.change.stamps().not_sent, 2);
    let events = desktop.run(ChangeCommand::Send);
    let events = desktop.answered(events);
    let writes = asked(&events);
    let [Write::Take(take), Write::Mail(mail), Write::End(end)] = writes.as_slice() else {
        panic!("it is taken, mailed and ended, and not {writes:?}");
    };
    assert_eq!(to(take), "widgets/greeting");
    assert_eq!(mail.sending.comments, [1, 2]);
    assert_eq!(end.request, mail.sending.request);
    assert!(matches!(end.ended, SendingEnded::Sent { message: Some(_) }));
    assert_eq!(said(&events), None);
    assert_eq!(desktop.change.stamps().not_sent, 0);

    let events = desktop.run(ChangeCommand::Send);
    assert_eq!(asked(&events), Vec::<&Write>::new());
    let toast = said(&events).expect("I am told why");
    assert_eq!(toast.title, "Nothing was sent");
}

#[test]
fn it_waits_for_the_stamp_that_i_set_just_before() {
    let mut desktop = with(&[]);
    desktop.clicks(unified(4, 6));
    let set = desktop.run(ChangeCommand::Stamp {
        kind: StampKind::Bad,
    });
    let sent = desktop.run(ChangeCommand::Send);
    assert_eq!(asked(&sent), Vec::<&Write>::new());
    let events = desktop.answered(set);
    let writes = asked(&events);
    assert!(matches!(
        writes.as_slice(),
        [Write::Add(_), Write::Take(_), Write::Mail(_), Write::End(_)]
    ));
}

#[test]
fn nothing_is_taken_without_a_workspace_or_before_the_stamps_are_known() {
    let mut desktop = Desktop::in_one_column();
    desktop.arrives(message(GREETING, &[not_sent(1, StampKind::Bad, 5)]));
    let events = desktop.run(ChangeCommand::Send);
    assert_eq!(asked(&events), Vec::<&Write>::new());
    let toast = said(&events).expect("I am told why");
    assert!(toast.reason.starts_with("No workspace"), "{toast:?}");

    let mut early = message(GREETING, &[]);
    let StreamMessage::Snapshot(snapshot) = &mut early else {
        panic!("a snapshot");
    };
    snapshot.state.threads = Threads::Loading;
    desktop.change.handle(agents(&[]));
    desktop.arrives(early);
    let events = desktop.run(ChangeCommand::Send);
    assert_eq!(asked(&events), Vec::<&Write>::new());
    let toast = said(&events).expect("I am told why");
    assert!(
        toast.reason.starts_with("The daemon has not said"),
        "{toast:?}"
    );
}

#[test]
fn only_keep_is_not_sent_and_i_am_told() {
    let mut desktop = with(&[not_sent(1, StampKind::Keep, 5)]);
    desktop.run(ChangeCommand::Send);
    let events = answer(&mut desktop, refused(DraftError::OnlyKeep));
    let toast = said(&events).expect("I am told why");
    assert!(toast.reason.starts_with("Only Keep"), "{toast:?}");
}

#[test]
fn what_was_on_its_way_ends_first_and_the_rest_goes_after_it() {
    let on_its_way = thread(1, StampKind::Bad, new(lines(5, 1)), Stands::OnItsWay);
    let mut desktop = with(&[on_its_way.clone(), not_sent(2, StampKind::Why, 6)]);
    desktop.run(ChangeCommand::Send);
    let events = answer(&mut desktop, taken(&[1], "earlier", Since::Before));
    let [Write::Mail(mail)] = asked(&events)[..] else {
        panic!("the same is mailed again");
    };
    assert_eq!(mail.sending.request, "earlier");
    assert_eq!(
        mail.sending.address.to_string(),
        "claude@widgets/greeting",
        "where it was taken for, and not where I send now"
    );
    let message = "msg-7f3a9c-1".parse().expect("the ID of a message");
    let events = answer(
        &mut desktop,
        Ok(Wrote::Mailed(Mailed::Sent {
            message,
            nobody_reads: None,
        })),
    );
    assert!(matches!(asked(&events)[..], [Write::End(_)]));
    let mut ended = on_its_way.thread;
    ended.stands = Stands::Sent { message: None };
    let events = answer(&mut desktop, Ok(Wrote::Ended(vec![ended])));
    let [Write::Take(take)] = asked(&events)[..] else {
        panic!("the rest is taken");
    };
    assert_eq!(take.request, 2, "with a request of its own");
}

#[test]
fn stamps_that_no_agent_reads_now_are_sent_and_i_am_told_once() {
    let mut desktop = with(&[not_sent(1, StampKind::Bad, 5)]);
    desktop.run(ChangeCommand::Send);
    answer(&mut desktop, taken(&[1], "first", Since::Now));
    let sent = Mailed::Sent {
        message: "msg-7f3a9c-1".parse().expect("the ID of a message"),
        nobody_reads: Some("Nobody runs there.".to_owned()),
    };
    let events = answer(&mut desktop, Ok(Wrote::Mailed(sent)));
    let [Write::End(end)] = asked(&events)[..] else {
        panic!("review is told that it was sent");
    };
    assert!(matches!(end.ended, SendingEnded::Sent { .. }));
    let toast = said(&events).expect("I am told");
    assert_eq!(toast.title, "No agent reads them now");
    assert_eq!(toast.reason, "Nobody runs there.");

    let mut ended = not_sent(1, StampKind::Bad, 5).thread;
    ended.stands = Stands::Sent { message: None };
    let events = answer(&mut desktop, Ok(Wrote::Ended(vec![ended])));
    assert_eq!(said(&events), None);
}

#[test]
fn i_am_told_how_many_had_no_room_until_the_rest_went() {
    let mut desktop = with(&[
        not_sent(1, StampKind::Bad, 5),
        not_sent(2, StampKind::Why, 6),
        not_sent(3, StampKind::Test, 7),
    ]);
    let mut sent = |comment: u32, left: u32| {
        desktop.run(ChangeCommand::Send);
        let mut sending = sending(&[comment], "one");
        sending.left = left;
        let taken = Wrote::Taken {
            sending: Box::new(sending),
            since: Since::Now,
        };
        answer(&mut desktop, Ok(taken));
        let mailed = Mailed::Sent {
            message: "msg-7f3a9c-1".parse().expect("the ID of a message"),
            nobody_reads: None,
        };
        let events = answer(&mut desktop, Ok(Wrote::Mailed(mailed)));
        let mut ended = not_sent(comment, StampKind::Bad, 5).thread;
        ended.stands = Stands::Sent { message: None };
        answer(&mut desktop, Ok(Wrote::Ended(vec![ended])));
        events
    };

    let events = sent(1, 2);
    let toast = said(&events).expect("I am told");
    assert_eq!(toast.title, "Not all of them had room");
    assert_eq!(toast.reason, "2 wait for the next ⇧T.");
    let about = toast.about.clone();
    let events = sent(2, 1);
    let reason = said(&events).map(|it| it.reason.clone());
    assert_eq!(reason.as_deref(), Some("1 waits for the next ⇧T."));
    let events = sent(3, 0);
    assert!(events.contains(&ChangeEvent::Unsay(about)), "{events:?}");
}

#[test]
fn what_is_on_its_way_goes_again_also_when_its_workspace_is_gone() {
    let on_its_way = thread(1, StampKind::Bad, new(lines(5, 1)), Stands::OnItsWay);
    let mut desktop = Desktop::in_one_column();
    desktop.arrives(message(
        GREETING,
        &[on_its_way.clone(), not_sent(2, StampKind::Why, 6)],
    ));
    let events = desktop.run(ChangeCommand::Send);
    let [Write::Take(take)] = asked(&events)[..] else {
        panic!("review says what is on its way");
    };
    assert_eq!(take.to, None, "and takes nothing more");
    answer(&mut desktop, taken(&[1], "earlier", Since::Before));
    answer(&mut desktop, Ok(Wrote::Mailed(Mailed::Damaged)));
    let mut ended = on_its_way.thread;
    ended.stands = Stands::Sent { message: None };
    let events = answer(&mut desktop, Ok(Wrote::Ended(vec![ended])));
    assert_eq!(asked(&events), Vec::<&Write>::new());
    let toast = said(&events).expect("the other one has nobody to go to");
    assert!(toast.reason.starts_with("No workspace"), "{toast:?}");
}

#[test]
fn nothing_ends_while_it_is_not_known_whether_it_was_sent() {
    let mut desktop = with(&[not_sent(1, StampKind::Bad, 5)]);
    desktop.run(ChangeCommand::Send);
    answer(&mut desktop, taken(&[1], "first", Since::Now));
    let not_known = Mailed::NotKnown {
        reason: "The daemon gave no answer.".to_owned(),
    };
    let events = answer(&mut desktop, Ok(Wrote::Mailed(not_known)));
    assert_eq!(asked(&events), Vec::<&Write>::new());
    let toast = said(&events).expect("I am told");
    assert_eq!(toast.title, "It may have been sent");

    // Also when nothing else is there to be sent.
    let events = desktop.run(ChangeCommand::Send);
    assert!(matches!(asked(&events)[..], [Write::Take(_)]));
}

#[test]
fn what_the_mail_refuses_can_be_sent_again() {
    let mut desktop = with(&[not_sent(1, StampKind::Bad, 5)]);
    desktop.run(ChangeCommand::Send);
    answer(&mut desktop, taken(&[1], "first", Since::Now));
    let refuses = Mailed::Refused {
        reason: "The workspace is gone.".to_owned(),
    };
    let events = answer(&mut desktop, Ok(Wrote::Mailed(refuses)));
    let [Write::End(end)] = asked(&events)[..] else {
        panic!("review is told");
    };
    assert_eq!(end.ended, SendingEnded::Refused);
    let back = not_sent(1, StampKind::Bad, 5).thread;
    let events = answer(&mut desktop, Ok(Wrote::Ended(vec![back])));
    assert_eq!(asked(&events), Vec::<&Write>::new());
    let toast = said(&events).expect("I am told why");
    assert_eq!(toast.reason, "The workspace is gone.");
    assert_eq!(desktop.change.stamps().not_sent, 1);
}

#[test]
fn a_file_that_cannot_be_read_is_shown_in_the_list_when_i_press_the_button_that_says_so() {
    let threads = [
        not_sent(1, StampKind::Bad, 5),
        ThreadNow {
            sits: Sits::NotKnown,
            ..not_sent(2, StampKind::Why, 6)
        },
    ];
    let mut desktop = with(&threads);
    desktop.run(ChangeCommand::Send);
    let events = answer(&mut desktop, refused(DraftError::NotPlaced { comment: 2 }));
    assert!(!events.contains(&ChangeEvent::ListOpened));
    assert_eq!(desktop.change.stamps().list, None, "I may be typing");
    let toast = said(&events).expect("I am told");
    assert!(matches!(toast.button, Some(ToastButton::Shows { .. })));

    let press = ChangeInput::ShowWhatIsSaid(toast.about.clone());
    let events = desktop.change.handle(press);
    let change = change_of();
    assert!(events.contains(&ChangeEvent::GoesToChange { change }));
    assert!(events.contains(&ChangeEvent::ListOpened));
    let row = here(&desktop);
    assert_eq!((row.number, &row.stands), (2, &RowStands::HoldsUp));
    let events = key(&mut desktop, "backspace");
    let [Write::Delete(delete)] = asked(&events)[..] else {
        panic!("it goes");
    };
    assert_eq!(delete.comment, 2);
}

#[test]
fn what_i_wrote_can_be_read_taken_off_and_sent_while_the_diff_is_too_large_to_show() {
    let not_placed = |number, line| {
        let mut it = not_sent(number, StampKind::Bad, line);
        it.thread.written.new = Some(WrittenLines {
            span: lines(line, 1),
            text: CodeLines(vec!["    goodbye()".to_owned()]),
            before: CodeLines(Vec::new()),
            after: CodeLines(Vec::new()),
            clues: Vec::new(),
            before_stood: 0,
            after_stood: 0,
            file: String::new(),
        });
        it.sits = Sits::NotKnown;
        it
    };
    let mut desktop = with(&[
        not_sent(1, StampKind::Bad, 5),
        not_sent(2, StampKind::Bad, 6),
    ]);
    let mut grown = message(GREETING, &[not_placed(1, 5), not_placed(2, 6)]);
    if let StreamMessage::Snapshot(snapshot) = &mut grown {
        let head = "2".repeat(40);
        snapshot.state.files = ChangeFiles::TooLarge { head };
    }
    desktop.arrives(grown);
    assert_eq!(*desktop.change.view(), ChangeView::TooLarge);
    assert_eq!(desktop.change.stamps().not_sent, 2);

    let offered = |change: &ChangeState, command: ChangeCommand| {
        let mut named = komrade_hq_change::COMMANDS.iter();
        named.any(|it| it.command == command && (it.when)(change))
    };
    let toggle = ChangeCommand::InTheList(ListCommand::Toggle);
    assert!(offered(&desktop.change, toggle), "the palette opens it too");
    assert!(offered(&desktop.change, ChangeCommand::Send));

    in_the_list(&mut desktop, ListCommand::Toggle);
    assert_eq!(numbers(&desktop), [1, 2]);
    assert_eq!(here(&desktop).code, "goodbye()");
    let events = key(&mut desktop, "backspace");
    assert!(matches!(asked(&events)[..], [Write::Delete(_)]));
    desktop.answered(events);
    let events = key(&mut desktop, "shift-t");
    assert!(matches!(asked(&events)[..], [Write::Take(_)]), "{events:?}");
}

#[test]
fn another_change_goes_all_the_same_when_one_cannot() {
    let other = ChangeRef {
        repository: "example.com/acme/docs".parse().expect("a repository"),
        branch: "feature/greeting".to_owned(),
    };
    let mut desktop = with(&[not_sent(1, StampKind::Bad, 5)]);
    desktop.change.handle(ChangeInput::Show {
        subject: Subject::Changes {
            row: RowId::new(ROW),
            changes: vec![change_of(), other.clone()],
            at: Some(change_of()),
        },
        by: SelectedBy::Me,
    });
    desktop.change.handle(ChangeInput::Content {
        change: other.clone(),
        message: Box::new(message(GREETING, &[not_sent(1, StampKind::Why, 5)])),
    });
    assert_eq!(desktop.change.stamps().not_sent, 2);
    in_the_list(&mut desktop, ListCommand::Toggle);
    let names = list(&desktop).rows.iter().filter_map(|row| match row {
        ListRow::Change(name) => Some(name.as_str()),
        _ => None,
    });
    assert_eq!(names.collect::<Vec<_>>(), ["widgets", "docs"]);

    desktop.run(ChangeCommand::Send);
    let too_long = DraftError::TooLong { most: 1, given: 2 };
    let events = answer(&mut desktop, refused(too_long));
    let toast = said(&events).expect("I am told");
    assert!(toast.reason.starts_with("feature/greeting: "), "{toast:?}");
    let [Write::Take(take)] = asked(&events)[..] else {
        panic!("the next one is taken");
    };
    assert_eq!(take.change, other);
}

#[test]
fn the_list_is_in_the_order_of_the_code_with_what_is_resolved_folded_at_its_end() {
    let resolved = Stands::Resolved {
        by: ResolvedBy::Session(SessionId::from("one")),
        at: Timestamp::UNIX_EPOCH,
        message: None,
    };
    let sent = Stands::Sent { message: None };
    let outdated = ThreadNow {
        sits: Sits::Outdated {
            path: PATH.to_owned(),
        },
        ..not_sent(4, StampKind::Move, 9)
    };
    let mut desktop = with(&[
        thread(1, StampKind::Bad, new(lines(21, 1)), sent),
        thread(2, StampKind::Test, new(lines(4, 1)), resolved),
        not_sent(3, StampKind::Why, 5),
        outdated,
    ]);
    let events = in_the_list(&mut desktop, ListCommand::Toggle);
    assert!(events.contains(&ChangeEvent::ListOpened));
    assert_eq!(numbers(&desktop).last(), Some(&0));
    assert_eq!(numbers(&desktop).len(), 4);
    assert_eq!(numbers(&desktop).iter().position(|it| *it == 3), Some(1));
    for _ in 0..3 {
        key(&mut desktop, "down");
    }
    key(&mut desktop, "enter");
    let list = list(&desktop);
    assert!(matches!(
        list.rows[3],
        ListRow::Resolved {
            count: 1,
            fold: Fold::Expanded
        }
    ));
    let ListRow::Stamp(row) = &list.rows[4] else {
        panic!("what is resolved is under it");
    };
    assert_eq!(row.stands, RowStands::ResolvedBy(Some("claude".to_owned())));
    let outdated = list.rows.iter().find_map(|row| match row {
        ListRow::Stamp(row) if row.number == 4 => Some(&row.place),
        _ => None,
    });
    assert_eq!(outdated, Some(&RowPlace::Outdated));
}

#[test]
fn a_row_goes_off_or_is_resolved_and_i_am_at_the_next_one() {
    let sent = Stands::Sent { message: None };
    let threads = [
        not_sent(1, StampKind::Bad, 4),
        thread(2, StampKind::Why, new(lines(5, 1)), sent),
        not_sent(3, StampKind::Test, 6),
    ];
    let mut desktop = with(&threads);
    in_the_list(&mut desktop, ListCommand::Toggle);
    assert_eq!(here(&desktop).number, 1);
    let events = key(&mut desktop, "u");
    assert!(matches!(asked(&events)[..], [Write::Delete(_)]));
    let gone = threads[0].thread.clone();
    answer(&mut desktop, Ok(Wrote::Deleted(Box::new(gone))));
    assert_eq!(here(&desktop).number, 2);
    let events = key(&mut desktop, "backspace");
    let [Write::Resolve(resolve)] = asked(&events)[..] else {
        panic!("one that was sent is resolved");
    };
    assert_eq!(resolve.named, NamedThread::Thread(2));
}

#[test]
fn what_is_resolved_is_asked_again_where_it_was() {
    let resolved = Stands::Resolved {
        by: ResolvedBy::Me,
        at: Timestamp::UNIX_EPOCH,
        message: None,
    };
    let was = thread(1, StampKind::Bad, new(lines(5, 1)), resolved);
    let mut desktop = with(std::slice::from_ref(&was));
    assert_eq!(desktop.stamps(), []);
    in_the_list(&mut desktop, ListCommand::Toggle);
    let at = ListAt::Thread {
        change: change_of(),
        thread: 1,
    };
    let events = in_the_list(&mut desktop, ListCommand::AskAgain(at));
    let [Write::Reopen(reopen)] = asked(&events)[..] else {
        panic!("it is asked again");
    };
    assert_eq!(reopen.thread, 1);
    let mut again = not_sent(2, StampKind::Bad, 5).thread;
    again.again = Some(1);
    let changed = Changed {
        thread: again,
        before: None,
    };
    answer(&mut desktop, Ok(Wrote::Changed(Box::new(changed))));
    assert_eq!(desktop.stamps(), [(2, Some(StampKind::Bad), None)]);
}

#[test]
fn choosing_a_row_selects_its_code_and_closes_the_list() {
    let place = new(part(5, 1, 9, 16));
    let mut desktop = with(&[thread(1, StampKind::Rename, place.clone(), Stands::NotSent)]);
    in_the_list(&mut desktop, ListCommand::Toggle);
    key(&mut desktop, "enter");
    assert_eq!(desktop.change.stamps().list, None);
    let selection = desktop.files().selection.expect("its code is selected");
    assert_eq!(selection.rows(), 3..4);
    assert!(desktop.files().acted.is_some(), "and in sight");
    let events = desktop.key("b");
    assert_eq!(added_at(&events), Some(place));
}

#[test]
fn a_row_whose_code_is_not_in_the_diff_opens_the_whole_file() {
    let mut desktop = with(&[not_sent(1, StampKind::Bad, 12)]);
    in_the_list(&mut desktop, ListCommand::Toggle);
    let events = key(&mut desktop, "enter");
    let asked = events.iter().find_map(|event| match event {
        ChangeEvent::WholeFileAsked { change, head, path } => Some((change, head, path)),
        _ => None,
    });
    let (change, head, path) = asked.expect("the whole file is asked for");
    let (_, whole) = whole_greeting();
    desktop.change.handle(ChangeInput::FileRead {
        change: change.clone(),
        head: head.clone(),
        path: path.clone(),
        read: Ok(FileAtHead::Text {
            text: FileText::new(whole),
        }),
    });
    let events = desktop.key("w");
    assert_eq!(added_at(&events), Some(new(lines(12, 1))));
}

#[test]
fn i_change_my_words_in_the_list() {
    let mut desktop = with(&[not_sent(1, StampKind::Bad, 5)]);
    in_the_list(&mut desktop, ListCommand::Toggle);
    let events = key(&mut desktop, "c");
    assert!(events.contains(&ChangeEvent::FieldOpened));
    assert!(list(&desktop).words.is_some());
    assert_eq!(desktop.files().words, None, "and no field is on the code");
    desktop.types("Two of these are the same");
    let command = desktop
        .change
        .first_command_for("enter", Focus::TextInPlace);
    let events = desktop.run(command.expect("it keeps them"));
    let [Write::Change(change)] = asked(&events)[..] else {
        panic!("the comment changes");
    };
    assert_eq!(change.comment, 1);
    assert_eq!(change.says.stamp, Some(StampKind::Bad));
    let words = change.says.words.as_ref().map(|it| it.text.as_str());
    assert_eq!(words, Some("Two of these are the same"));
    assert!(desktop.change.stamps().list.is_some(), "the list stays");
}

#[test]
fn words_that_i_write_in_the_list_are_kept_when_it_closes() {
    let mut desktop = with(&[not_sent(1, StampKind::Bad, 5)]);
    in_the_list(&mut desktop, ListCommand::Toggle);
    key(&mut desktop, "c");
    desktop.types("Both of them");
    let events = in_the_list(&mut desktop, ListCommand::Close);
    assert!(matches!(asked(&events)[..], [Write::Change(_)]));
    assert!(events.contains(&ChangeEvent::FieldLeft));
}

#[test]
fn a_letter_sets_no_stamp_while_the_list_is_open_and_a_key_with_command_goes_on() {
    let mut desktop = with(&[not_sent(1, StampKind::Bad, 5)]);
    desktop.clicks(unified(8, 6));
    in_the_list(&mut desktop, ListCommand::Toggle);
    for letter in ["w", "t", "k", "j", "x", "shift-x", "/"] {
        let events = key(&mut desktop, letter);
        assert_eq!(asked(&events), Vec::<&Write>::new(), "{letter}");
    }
    assert_eq!(
        desktop.change.first_command_for("shift-t", Focus::Tab),
        Some(ChangeCommand::Send)
    );
    assert_eq!(desktop.change.first_command_for("cmd-k", Focus::Tab), None);
    assert_eq!(desktop.change.first_command_for("w", Focus::Commands), None);
    key(&mut desktop, "escape");
    assert_eq!(desktop.change.stamps().list, None);
}

#[test]
fn the_list_closes_when_i_go_to_another_row() {
    let mut desktop = with(&[not_sent(1, StampKind::Bad, 5)]);
    in_the_list(&mut desktop, ListCommand::Toggle);
    desktop.change.handle(ChangeInput::Show {
        subject: Subject::one(RowId::new("worktree:/work/other"), change_of()),
        by: SelectedBy::Me,
    });
    assert_eq!(desktop.change.stamps().list, None);
}

#[test]
fn i_pick_a_session_and_the_workspace_gets_them_again_once_that_is_gone() {
    let mut desktop = with(&[not_sent(1, StampKind::Bad, 5)]);
    in_the_list(&mut desktop, ListCommand::Toggle);
    let one = Some(SessionId::from("one"));
    in_the_list(&mut desktop, ListCommand::SendTo(one));
    assert_eq!(list(&desktop).sessions[0].1, Picked::Yes);
    let events = desktop.run(ChangeCommand::Send);
    let [Write::Take(take)] = asked(&events)[..] else {
        panic!("it is taken");
    };
    assert_eq!(to(take), "claude@widgets/greeting");
    answer(&mut desktop, refused(DraftError::NoFiles));

    // The sessions of another workspace say nothing of the one that I picked here.
    let ChangeInput::Agents(mut others) = agents(&[("two", "codex")]) else {
        panic!("agents");
    };
    others.row = RowId::new("worktree:/work/other");
    desktop.change.handle(ChangeInput::Agents(others));
    desktop.change.handle(agents(&[("one", "claude")]));
    assert_eq!(list(&desktop).sessions[0].1, Picked::Yes);

    desktop.change.handle(agents(&[("two", "codex")]));
    let events = desktop.run(ChangeCommand::Send);
    let [Write::Take(take)] = asked(&events)[..] else {
        panic!("it is taken");
    };
    assert_eq!(to(take), "widgets/greeting");
}

#[test]
fn a_file_in_the_tree_says_how_many_were_not_sent() {
    let sent = Stands::Sent { message: None };
    let desktop = with(&[
        not_sent(1, StampKind::Bad, 5),
        not_sent(2, StampKind::Why, 6),
        thread(3, StampKind::Test, new(lines(4, 1)), sent),
    ]);
    let rows = desktop.files().tree.rows.iter();
    let mut counts = rows.filter_map(|row| match row {
        TreeRow::File(file) => Some(desktop.change.stamps().not_sent_in(file)),
        _ => None,
    });
    assert_eq!(counts.next(), Some(2));
}

/// Opens the field on the first row, and types `words` in it.
fn writing(desktop: &mut Desktop, words: &str) {
    in_the_list(desktop, ListCommand::Toggle);
    key(desktop, "c");
    desktop.types(words);
}

#[test]
fn my_words_are_there_to_copy_when_their_row_goes_and_the_field_is_in_no_other() {
    let threads = [
        not_sent(1, StampKind::Bad, 5),
        not_sent(2, StampKind::Why, 6),
    ];
    let mut is_sent = threads.clone();
    is_sent[0].thread.stands = Stands::Sent { message: None };
    for after in [vec![threads[1].clone()], is_sent.to_vec()] {
        let mut desktop = with(&threads);
        writing(&mut desktop, "Both of them");
        let events = desktop.change.handle(content(message(GREETING, &after)));
        let toast = said(&events).expect("I am told");
        assert_eq!(
            copies(toast.button.as_ref().expect("a button")),
            "Both of them"
        );
        assert_eq!(asked(&events), Vec::<&Write>::new());
        assert!(events.contains(&ChangeEvent::FieldLeft));
        assert_eq!(list(&desktop).words, None);

        // I go on typing for a moment, and that is no command.
        for typed in ["u", "u", "c", "space", "shift-t", "backspace", "enter"] {
            assert_eq!(key(&mut desktop, typed), [], "{typed}");
        }
        assert!(desktop.change.stamps().list.is_some());
        key(&mut desktop, "down");
        let events = key(&mut desktop, "u");
        assert_eq!(asked(&events).len(), 1, "an arrow says that I saw it");
    }
}

#[test]
fn my_words_are_there_to_copy_when_the_daemon_starts_again() {
    let mut desktop = with(&[not_sent(1, StampKind::Bad, 5)]);
    writing(&mut desktop, "Both of them");
    let mut early = message(GREETING, &[]);
    let StreamMessage::Snapshot(snapshot) = &mut early else {
        panic!("a snapshot");
    };
    snapshot.state.threads = Threads::Loading;
    let events = desktop.change.handle(content(early));
    let toast = said(&events).expect("I am told");
    assert_eq!(
        copies(toast.button.as_ref().expect("a button")),
        "Both of them"
    );
}

#[test]
fn a_key_that_was_meant_for_a_row_that_went_does_nothing_once() {
    let threads = [
        not_sent(1, StampKind::Bad, 4),
        not_sent(2, StampKind::Why, 5),
    ];
    for pressed in ["backspace", "u", "c", "enter"] {
        let mut desktop = with(&threads);
        in_the_list(&mut desktop, ListCommand::Toggle);
        desktop.arrives(message(GREETING, &threads[1..]));
        assert_eq!(here(&desktop).number, 2);
        assert_eq!(key(&mut desktop, pressed), [], "{pressed}");
        assert!(desktop.change.stamps().list.is_some(), "{pressed}");
        let events = key(&mut desktop, pressed);
        let closed = desktop.change.stamps().list.is_none();
        assert_eq!(closed, pressed == "enter", "{pressed}");
        assert_eq!(events.is_empty(), closed, "{pressed}");
    }
    let mut desktop = with(&[threads[0].clone(), threads[1].clone()]);
    in_the_list(&mut desktop, ListCommand::Toggle);
    desktop.arrives(message(GREETING, &threads[1..]));
    key(&mut desktop, "down");
    let events = key(&mut desktop, "u");
    assert!(
        matches!(asked(&events)[..], [Write::Delete(_)]),
        "I went to it myself"
    );
}

#[test]
fn a_row_that_an_agent_resolves_just_then_is_not_asked_again() {
    let sent = Stands::Sent { message: None };
    let resolved = |line| Stands::Resolved {
        by: match line {
            4 => ResolvedBy::Me,
            _ => ResolvedBy::Session(SessionId::from("one")),
        },
        at: Timestamp::UNIX_EPOCH,
        message: None,
    };
    let before = thread(1, StampKind::Bad, new(lines(4, 1)), resolved(4));
    let there = |stands| thread(2, StampKind::Why, new(lines(5, 1)), stands);
    let mut desktop = with(&[before.clone(), there(sent)]);
    in_the_list(&mut desktop, ListCommand::Toggle);
    in_the_list(&mut desktop, ListCommand::ChooseAt(ListAt::Resolved));
    key(&mut desktop, "up");
    assert_eq!(here(&desktop).number, 2);
    desktop.arrives(message(GREETING, &[before, there(resolved(5))]));
    assert_eq!(here(&desktop).number, 2);
    assert_eq!(key(&mut desktop, "backspace"), []);
    let events = key(&mut desktop, "backspace");
    assert!(matches!(asked(&events)[..], [Write::Reopen(_)]));
}

#[test]
fn they_may_be_on_their_way_when_review_gives_no_answer() {
    let mut desktop = with(&[not_sent(1, StampKind::Bad, 5)]);
    desktop.run(ChangeCommand::Send);
    let reason = "The daemon gave no answer.".to_owned();
    let events = answer(&mut desktop, Err(NotWritten::NotAnswered { reason }));
    let toast = said(&events).expect("I am told");
    assert_eq!(toast.title, "They may be on their way");
    assert!(toast.reason.contains("⇧T goes on with it"), "{toast:?}");

    let on_its_way = thread(1, StampKind::Bad, new(lines(5, 1)), Stands::OnItsWay);
    desktop.arrives(message(GREETING, &[on_its_way]));
    let stamps = desktop.change.stamps();
    assert_eq!((stamps.not_sent, stamps.on_their_way), (0, 1));
}

#[test]
fn sending_twice_in_a_row_sends_once_and_says_nothing() {
    let mut desktop = with(&[not_sent(1, StampKind::Bad, 5)]);
    desktop.run(ChangeCommand::Send);
    assert_eq!(desktop.run(ChangeCommand::Send), []);
    answer(&mut desktop, taken(&[1], "first", Since::Now));
    assert_eq!(desktop.run(ChangeCommand::Send), []);
    answer(&mut desktop, Ok(Wrote::Mailed(Mailed::Damaged)));
    let mut sent = not_sent(1, StampKind::Bad, 5).thread;
    sent.stands = Stands::Sent { message: None };
    let events = answer(&mut desktop, Ok(Wrote::Ended(vec![sent])));
    assert_eq!(asked(&events), Vec::<&Write>::new());
    assert_eq!(said(&events), None);
}

#[test]
fn what_another_window_ended_is_not_said_to_be_on_its_way() {
    let mut desktop = with(&[not_sent(1, StampKind::Bad, 5)]);
    desktop.run(ChangeCommand::Send);
    answer(&mut desktop, taken(&[1], "first", Since::Now));
    answer(&mut desktop, Ok(Wrote::Mailed(Mailed::Damaged)));
    let request = "first".to_owned();
    let events = answer(&mut desktop, refused(DraftError::NoSuchRequest { request }));
    assert_eq!(said(&events), None);
}

#[test]
fn without_a_workspace_i_am_told_so_when_nothing_is_on_its_way_after_all() {
    let on_its_way = thread(1, StampKind::Bad, new(lines(5, 1)), Stands::OnItsWay);
    let mut desktop = with(&[on_its_way]);
    let ChangeInput::Agents(mut nobody) = agents(&[]) else {
        panic!("agents");
    };
    nobody.workspace = None;
    desktop.change.handle(ChangeInput::Agents(nobody));
    desktop.run(ChangeCommand::Send);
    let events = answer(&mut desktop, refused(DraftError::NothingToSend));
    let toast = said(&events).expect("I am told why");
    assert!(toast.reason.starts_with("No workspace"), "{toast:?}");
}

/// The right button goes down on the row of `thread`.
fn opens_on_the_row(desktop: &mut Desktop, thread: u32) {
    let on = RingOn::Row {
        change: change_of(),
        thread,
    };
    opens(desktop, on);
}

#[test]
fn every_way_of_the_ring_on_a_row_changes_the_stamp_of_that_row_alone() {
    let threads = [
        not_sent(1, StampKind::ProveIt, 5),
        not_sent(2, StampKind::ProveIt, 6),
    ];
    for way in Way::ALL {
        let mut desktop = with(&threads);
        // What is marked in the code has nothing to do with it.
        desktop.clicks(unified(8, 6));
        in_the_list(&mut desktop, ListCommand::Toggle);
        opens_on_the_row(&mut desktop, 2);
        assert_eq!(here(&desktop).number, 2, "I am at that row");
        let (across, down) = way.direction();
        let at = spot((across * 60.) as i32, (down * 60.) as i32);
        let events = desktop.run(ChangeCommand::Ring(RingInput::Released { at }));
        let writes = asked(&events);
        let [Write::Change(change)] = writes.as_slice() else {
            panic!("its comment changes, and not {writes:?}");
        };
        assert_eq!((change.comment, change.says.stamp), (2, Some(way.stamp())));
        assert_eq!(desktop.change.stamps().ring, None);
        assert_eq!(numbers(&desktop), [1, 2], "the list stays open");
    }
}

#[test]
fn a_letter_on_the_ring_of_a_row_is_for_the_ring_and_not_for_the_list() {
    let mut desktop = with(&[not_sent(1, StampKind::Why, 5)]);
    in_the_list(&mut desktop, ListCommand::Toggle);
    opens_on_the_row(&mut desktop, 1);
    let events = key(&mut desktop, "b");
    let [Write::Change(change)] = asked(&events)[..] else {
        panic!("its stamp changes, and not {events:?}");
    };
    assert_eq!(change.says.stamp, Some(StampKind::Bad));
    desktop.answered(events);

    opens_on_the_row(&mut desktop, 1);
    let events = key(&mut desktop, "u");
    assert!(matches!(asked(&events)[..], [Write::Delete(_)]));

    let mut desktop = with(&[not_sent(1, StampKind::Why, 5)]);
    in_the_list(&mut desktop, ListCommand::Toggle);
    opens_on_the_row(&mut desktop, 1);
    key(&mut desktop, "c");
    assert!(list(&desktop).words.is_some(), "the field is in the row");
    assert_eq!(desktop.change.stamps().ring, None);

    in_the_list(&mut desktop, ListCommand::Close);
    in_the_list(&mut desktop, ListCommand::Toggle);
    for closes in ["escape", "down", "enter", "shift-t"] {
        opens_on_the_row(&mut desktop, 1);
        assert_eq!(key(&mut desktop, closes), [], "{closes}");
        assert_eq!(desktop.change.stamps().ring, None);
        assert!(desktop.change.stamps().list.is_some(), "the list is next");
    }
}

#[test]
fn what_i_take_off_on_the_ring_of_a_row_leaves_the_keys_to_the_next_one() {
    let threads = [
        not_sent(1, StampKind::Why, 5),
        not_sent(2, StampKind::Bad, 6),
    ];
    let mut desktop = with(&threads);
    in_the_list(&mut desktop, ListCommand::Toggle);
    opens_on_the_row(&mut desktop, 1);
    key(&mut desktop, "u");
    let gone = Box::new(threads[0].thread.clone());
    answer(&mut desktop, Ok(Wrote::Deleted(gone)));
    assert_eq!(here(&desktop).number, 2);
    let events = key(&mut desktop, "u");
    assert!(
        matches!(asked(&events)[..], [Write::Delete(_)]),
        "{events:?}"
    );
}

#[test]
fn a_ring_closes_with_the_code_and_that_is_nothing_that_i_did() {
    let mut desktop = with(&[not_sent(1, StampKind::Why, 5)]);
    in_the_list(&mut desktop, ListCommand::Toggle);
    opens_on_the_row(&mut desktop, 1);
    assert_eq!(desktop.change.handle(ChangeInput::CodeLeft), []);
    assert_eq!(desktop.change.stamps().ring, None);
    assert_eq!(here(&desktop).number, 1, "the list stays as it was");
}

#[test]
fn no_ring_opens_on_a_row_whose_stamp_does_not_change() {
    let sent = Stands::Sent { message: None };
    for stands in [Stands::OnItsWay, sent] {
        let mut threads = [
            not_sent(1, StampKind::Why, 5),
            not_sent(2, StampKind::Bad, 6),
        ];
        threads[1].thread.stands = stands;
        let mut desktop = with(&threads);
        in_the_list(&mut desktop, ListCommand::Toggle);
        opens_on_the_row(&mut desktop, 2);
        assert_eq!(desktop.change.stamps().ring, None);
        assert_eq!(here(&desktop).number, 1, "I stay where I was");
    }
}

#[test]
fn the_ring_of_a_row_closes_when_that_goes_or_is_sent_and_not_with_another_one() {
    let mine = not_sent(1, StampKind::Why, 5);
    let other = not_sent(2, StampKind::Bad, 6);
    let mut on_its_way = mine.clone();
    on_its_way.thread.stands = Stands::OnItsWay;
    for (now, stays) in [
        (vec![mine.clone()], true),
        (vec![other.clone()], false),
        (vec![on_its_way, other.clone()], false),
    ] {
        let mut desktop = with(&[mine.clone(), other.clone()]);
        in_the_list(&mut desktop, ListCommand::Toggle);
        opens_on_the_row(&mut desktop, 1);
        desktop.arrives(message(GREETING, &now));
        assert_eq!(desktop.change.stamps().ring.is_some(), stays, "{now:?}");
    }
}

#[test]
fn what_may_have_been_sent_is_not_said_any_more_once_another_window_ended_it() {
    let stands = |stands| thread(1, StampKind::Bad, new(lines(5, 1)), stands);
    let mut desktop = with(&[stands(Stands::NotSent)]);
    desktop.run(ChangeCommand::Send);
    answer(&mut desktop, taken(&[1], "first", Since::Now));
    let not_known = Mailed::NotKnown {
        reason: "The daemon gave no answer.".to_owned(),
    };
    let events = answer(&mut desktop, Ok(Wrote::Mailed(not_known)));
    let about = said(&events).expect("I am told").about.clone();
    let gone = ChangeEvent::Unsay(about);

    let still = message(GREETING, &[stands(Stands::OnItsWay)]);
    let events = desktop.change.handle(content(still));
    assert!(!events.contains(&gone));
    let ended = message(GREETING, &[stands(Stands::Sent { message: None })]);
    let events = desktop.change.handle(content(ended));
    assert!(events.contains(&gone));
}

#[test]
fn nor_once_nothing_is_left_that_could_be_on_its_way() {
    let stands = |stands| thread(1, StampKind::Bad, new(lines(5, 1)), stands);
    let without_an_answer = || {
        let mut desktop = with(&[stands(Stands::NotSent)]);
        desktop.run(ChangeCommand::Send);
        let reason = "The daemon gave no answer.".to_owned();
        let events = answer(&mut desktop, Err(NotWritten::NotAnswered { reason }));
        let about = said(&events).expect("I am told").about.clone();
        (desktop, ChangeEvent::Unsay(about))
    };

    let (mut desktop, gone) = without_an_answer();
    desktop.run(ChangeCommand::Send);
    let events = answer(&mut desktop, refused(DraftError::NothingToSend));
    assert!(events.contains(&gone));
    assert!(said(&events).is_some(), "I am told why nothing went");

    let (mut desktop, gone) = without_an_answer();
    let sent = message(GREETING, &[stands(Stands::Sent { message: None })]);
    let events = desktop.change.handle(content(sent));
    assert!(events.contains(&gone));
}

#[test]
fn what_a_toast_shows_me_is_on_the_code_when_changes_open_on_the_overview() {
    let threads = [ThreadNow {
        sits: Sits::NotKnown,
        ..not_sent(2, StampKind::Why, 6)
    }];
    let mut desktop = with(&threads);
    desktop.run(ChangeCommand::Send);
    let events = answer(&mut desktop, refused(DraftError::NotPlaced { comment: 2 }));
    let toast = said(&events).expect("I am told");
    let opens_on = OpensOn::Overview;
    desktop.run(ChangeCommand::OpenChangesOn { opens_on });
    let on = desktop.change.on().cloned().expect("I am at a change");
    let show = |row: &str, change: &ChangeRef| ChangeInput::Show {
        subject: Subject::one(RowId::new(row), change.clone()),
        by: SelectedBy::Me,
    };
    let another = ChangeRef {
        branch: "another".to_owned(),
        ..on.clone()
    };
    desktop.change.handle(show("row:another", &another));
    assert!(desktop.change.overview().is_some());

    let press = ChangeInput::ShowWhatIsSaid(toast.about.clone());
    desktop.change.handle(press);
    desktop.change.handle(show("row:moved", &on));
    assert!(desktop.change.overview().is_none());
    assert!(desktop.change.stamps().list.is_some());
}

#[test]
fn a_row_says_that_its_diff_is_too_large_and_not_that_its_file_was_not_read() {
    let place_of = |files: ChangeFiles| {
        let mut desktop = with(&[]);
        let not_placed = ThreadNow {
            sits: Sits::NotKnown,
            ..not_sent(1, StampKind::Bad, 5)
        };
        let mut said = message(GREETING, &[not_placed]);
        if let StreamMessage::Snapshot(snapshot) = &mut said {
            snapshot.state.files = files;
        }
        desktop.arrives(said);
        in_the_list(&mut desktop, ListCommand::Toggle);
        words::place_of_a_row(here(&desktop))
    };
    let head = "2".repeat(40);
    assert_eq!(
        place_of(ChangeFiles::TooLarge { head: head.clone() }),
        "src/greeting.rs, the diff is too large"
    );
    assert_eq!(
        place_of(ChangeFiles::Fetching { head }),
        "src/greeting.rs, its file was not read"
    );
}

/// The first message of the stream of the change while review still reads what I wrote on it.
fn still_read() -> ChangeMessage {
    let mut early = message(GREETING, &[]);
    let StreamMessage::Snapshot(snapshot) = &mut early else {
        panic!("a snapshot");
    };
    snapshot.state.threads = Threads::Loading;
    early
}

#[test]
fn a_stamp_waits_until_the_daemon_said_what_is_on_the_code_and_goes_with_what_stood_there() {
    let mut desktop = Desktop::in_one_column();
    desktop.arrives(still_read());
    desktop.clicks(unified(3, 7));
    let why = StampKind::Why;
    assert_eq!(desktop.run(ChangeCommand::Stamp { kind: why }), []);

    let there = message(GREETING, &[not_sent(1, StampKind::Bad, 5)]);
    let events = desktop.takes(content(there));
    let [Write::Add(add)] = asked(&events)[..] else {
        panic!("the stamp goes now, and not {events:?}");
    };
    assert_eq!(add.says.stamp, Some(why));
    assert!(
        matches!(&add.saw, OnThePlace::Comment { comment: 1, says } if says.stamp == Some(StampKind::Bad)),
        "{:?}",
        add.saw
    );
}

#[test]
fn what_i_send_right_after_a_stamp_that_waits_goes_after_it() {
    let mut desktop = Desktop::in_one_column();
    desktop.arrives(still_read());
    desktop.change.handle(agents(&[]));
    desktop.clicks(unified(3, 7));
    let kind = StampKind::Why;
    assert_eq!(desktop.run(ChangeCommand::Stamp { kind }), []);
    assert_eq!(desktop.run(ChangeCommand::Send), []);

    let events = desktop.takes(content(message(GREETING, &[])));
    assert!(matches!(asked(&events)[..], [Write::Add(_)]), "{events:?}");
}

/// I write "Both of them" on the code while the daemon has not said what stands there.
fn words_that_wait() -> Desktop {
    let mut desktop = Desktop::in_one_column();
    desktop.arrives(still_read());
    desktop.clicks(unified(3, 7));
    desktop.run(ChangeCommand::WriteWords);
    desktop.types("Both of them");
    let events = desktop.run(ChangeCommand::KeepWords);
    assert_eq!(asked(&events), Vec::<&Write>::new());
    desktop
}

#[test]
fn words_that_wait_are_there_to_copy_when_their_change_leaves() {
    let mut desktop = words_that_wait();
    let left = StreamMessage::Change(komrade_control_api::Change {
        revision: Revision::new(u64::MAX),
        change: ContentChange::Left,
    });
    let events = desktop.takes(content(left));
    assert!(matches!(asked(&events)[..], [Write::Add(_)]), "{events:?}");
    let change = change_of();
    let unknown = DraftError::UnknownChange {
        repository: change.repository,
        branch: change.branch,
    };
    let events = answer(&mut desktop, refused(unknown));
    let toast = said(&events).expect("I am told");
    let button = toast.button.as_ref().expect("a button");
    assert_eq!(copies(button), "Both of them");
}

#[test]
fn words_that_wait_are_asked_for_when_the_daemon_is_away() {
    let mut desktop = words_that_wait();
    let change = change_of();
    let events = desktop.takes(ChangeInput::StreamEnded { change });
    assert!(matches!(asked(&events)[..], [Write::Add(_)]), "{events:?}");
}

#[test]
fn words_that_wait_are_asked_for_when_i_go_to_another_row() {
    let mut desktop = words_that_wait();
    let events = desktop.takes(ChangeInput::Show {
        subject: Subject::one(RowId::new("worktree:/work/other"), docs()),
        by: SelectedBy::Me,
    });
    assert!(matches!(asked(&events)[..], [Write::Add(_)]), "{events:?}");
}

/// A change of another repository in the same workspace.
fn docs() -> ChangeRef {
    ChangeRef {
        repository: "example.com/acme/docs".parse().expect("a repository"),
        branch: "feature/greeting".to_owned(),
    }
}

#[test]
fn what_i_send_of_two_changes_waits_for_a_stamp_on_the_second_one() {
    let mut desktop = Desktop::in_one_column();
    desktop.change.handle(agents(&[("one", "claude")]));
    desktop.change.handle(ChangeInput::Show {
        subject: Subject::Changes {
            row: RowId::new(ROW),
            changes: vec![docs(), change_of()],
            at: Some(change_of()),
        },
        by: SelectedBy::Me,
    });
    desktop.change.handle(ChangeInput::Content {
        change: docs(),
        message: Box::new(message(GREETING, &[not_sent(1, StampKind::Bad, 5)])),
    });
    desktop.arrives(still_read());
    desktop.clicks(unified(3, 7));
    let kind = StampKind::Why;
    assert_eq!(desktop.run(ChangeCommand::Stamp { kind }), []);
    assert_eq!(desktop.run(ChangeCommand::Send), []);

    let events = desktop.takes(content(message(GREETING, &[])));
    assert!(matches!(asked(&events)[..], [Write::Add(_)]), "{events:?}");
}
