//! Mail to a workspace, which its main session reads.

mod common;

use chrono::Utc;
use common::{
    API, MAIN, Mail, REVIEWER, agent, at, checking, handed, message_id, note, numbers, replying,
    workspace,
};
use komrade_walkie_talkie::{
    Actor, Arrived, CheckError, CheckedMail, FindAddressError, Holder, Input, KnownWorkspace,
    KnownWorkspaces, ListError, Moment, Only, Placed, Reaches, ReadError, Reference, Says,
    SendError, SendMessage, Sought, Stands, WaitsForMain,
};

const WORKSPACE: &str = "kp/0.19/main";
/// It has the session `writer`, and no main one.
const DOCS: &str = "kp/0.20/docs";
const WRITER: &str = "writer@kp/0.20/docs";

fn question(request: &str, to: &str) -> SendMessage {
    SendMessage {
        says: Says::Question {
            asks: Box::default(),
        },
        ..note(request, to, "Which base?")
    }
}

/// The workspace at `address`, to change what is known of it.
fn known<'a>(mail: &'a mut Mail, address: &str) -> &'a mut KnownWorkspace {
    let KnownWorkspaces::Read(workspaces) =
        &mut mail.addresses.as_mut().unwrap().projects[0].workspaces
    else {
        panic!("they are read")
    };
    let mut workspaces = workspaces.iter_mut();
    let found = workspaces.find(|it| it.address.to_string() == address);
    found.unwrap()
}

/// Has `session` be the main one of `workspace` from now on.
fn make_main(mail: &mut Mail, workspace: &str, session: &str) {
    let mains = &mut mail.addresses.as_mut().unwrap().mains;
    mains.insert(workspace.parse().unwrap(), session.into());
}

async fn checked(mail: &mut Mail, by: &str, request: &str) -> CheckedMail {
    mail.check(agent(by), checking(request)).await.unwrap()
}

/// Has the main session of [`WORKSPACE`] end, and the other one there be the main one.
fn end_the_main_session(mail: &mut Mail) {
    let ended = "claude".parse().unwrap();
    known(mail, WORKSPACE).sessions.remove(&ended).unwrap();
    make_main(mail, WORKSPACE, REVIEWER);
    let session = MAIN.into();
    mail.walkie_talkie
        .handle(Input::SessionEnded { session }, Utc::now());
}

/// How many safehouses of `by` have somebody who waits.
async fn waiting(mail: &mut Mail, by: Actor) -> usize {
    let listed = mail.list(by, None, &[Only::Waiting]).await;
    listed.unwrap().safehouses.len()
}

#[tokio::test]
async fn the_main_session_of_a_workspace_reads_its_mail_among_its_own_and_no_other_does() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "One")).await.unwrap();
    let sent = mail.send(agent(API), note("2", WORKSPACE, "Two")).await;
    mail.send(agent(API), note("3", MAIN, "Three"))
        .await
        .unwrap();

    let sent = sent.unwrap();
    assert_eq!(sent.to.to_string(), WORKSPACE);
    assert_eq!(sent.reaches, Reaches::Session(MAIN.parse().unwrap()));

    let two = || Reference::Message(message_id(2));
    assert_eq!(numbers(&checked(&mut mail, REVIEWER, "a").await), []);
    let read = mail.read(agent(REVIEWER), two()).await;
    assert!(matches!(read, Err(ReadError::NotFound { .. })), "{read:?}");
    let listed = mail.list(agent(REVIEWER), Some(WORKSPACE), &[]).await;
    assert!(
        matches!(listed, Err(ListError::NotYours { .. })),
        "{listed:?}"
    );

    assert!(mail.read(agent(MAIN), two()).await.is_ok());
    let of_workspace = mail.list(agent(MAIN), Some(WORKSPACE), &[]).await.unwrap();
    assert_eq!(of_workspace.safehouses.len(), 1);
    let first = checked(&mut mail, MAIN, "a").await;
    assert_eq!((numbers(&first), first.left), (vec![1, 2, 3], 0));
    assert_eq!(first.messages[1].message.to.to_string(), WORKSPACE);
    let again = checked(&mut mail, MAIN, "a").await;
    assert_eq!(numbers(&again), [1, 2, 3]);
    assert_eq!(numbers(&checked(&mut mail, MAIN, "b").await), []);
}

#[tokio::test]
async fn mail_to_a_workspace_waits_for_its_first_main_session_and_goes_to_the_one_of_now() {
    let mut mail = Mail::new();
    let sent = mail.send(agent(API), note("1", DOCS, "One")).await.unwrap();
    assert_eq!(sent.reaches, Reaches::NobodyYet);
    let without_main = checked(&mut mail, WRITER, "a").await;
    assert_eq!(numbers(&without_main), []);
    let waits = WaitsForMain {
        workspace: DOCS.parse().unwrap(),
        unread: 1,
    };
    assert_eq!(without_main.waits_for_main, Some(waits));
    let elsewhere = checked(&mut mail, API, "a").await;
    assert_eq!(elsewhere.waits_for_main, None);

    make_main(&mut mail, DOCS, WRITER);
    let again = mail.send(agent(API), note("1", DOCS, "One")).await.unwrap();
    assert_eq!(again.reaches, Reaches::Session(WRITER.parse().unwrap()));
    let now_main = checked(&mut mail, WRITER, "b").await;
    assert_eq!(numbers(&now_main), [1]);
    assert_eq!(now_main.waits_for_main, None);

    mail.send(agent(API), note("2", DOCS, "Two")).await.unwrap();
    let docs = known(&mut mail, DOCS);
    docs.sessions
        .insert("claude".parse().unwrap(), "claude@kp/0.20/docs".into());
    make_main(&mut mail, DOCS, "claude@kp/0.20/docs");

    assert_eq!(numbers(&checked(&mut mail, WRITER, "c").await), []);
    let next = checked(&mut mail, "claude@kp/0.20/docs", "a").await;
    assert_eq!(numbers(&next), [2], "what was read is not handed over anew");
}

#[tokio::test]
async fn the_main_session_answers_a_question_to_its_workspace_as_itself() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", WORKSPACE))
        .await
        .unwrap();
    assert_eq!(waiting(&mut mail, agent(MAIN)).await, 1);
    assert_eq!(waiting(&mut mail, agent(REVIEWER)).await, 0);

    let not_its = mail
        .reply(agent(REVIEWER), replying("1", 1, "On main."))
        .await;
    assert!(
        matches!(not_its, Err(SendError::NoSuchMessage { .. })),
        "{not_its:?}"
    );
    let answered = mail
        .reply(agent(MAIN), replying("1", 1, "On main."))
        .await
        .unwrap();

    assert_eq!(answered.closes, Some(message_id(1)));
    checked(&mut mail, MAIN, "a").await;
    assert_eq!(waiting(&mut mail, agent(MAIN)).await, 0);
    let answer = checked(&mut mail, API, "a").await;
    assert_eq!(numbers(&answer), [2]);
    assert_eq!(answer.messages[0].message.from.to_string(), MAIN);
}

#[tokio::test]
async fn a_question_that_a_main_session_left_open_goes_to_the_next_one_and_nothing_else_does() {
    let mut mail = Mail::new();
    let send = async |mail: &mut Mail, message| mail.send(agent(API), message).await.unwrap();
    send(&mut mail, question("1", WORKSPACE)).await;
    send(&mut mail, question("2", WORKSPACE)).await;
    send(&mut mail, note("3", WORKSPACE, "Three")).await;
    send(&mut mail, question("4", MAIN)).await;
    assert_eq!(numbers(&checked(&mut mail, MAIN, "a").await), [1, 2, 3, 4]);
    let answer = replying("1", 1, "On main.");
    mail.reply(agent(MAIN), answer).await.unwrap();

    let next_to_it = checked(&mut mail, REVIEWER, "a").await;
    assert_eq!(numbers(&next_to_it), [], "whoever read it may answer still");
    end_the_main_session(&mut mail);

    let arrived = mail.look_for(agent(REVIEWER), Sought::Unread).await;
    assert_eq!(arrived, Ok(Arrived::Yes));
    let unread = mail.list(agent(REVIEWER), None, &[Only::Unread]).await;
    assert_eq!(unread.unwrap().safehouses.len(), 1);
    let next = checked(&mut mail, REVIEWER, "b").await;
    assert_eq!(numbers(&next), [2], "only what nobody answered");
    let once = checked(&mut mail, REVIEWER, "c").await;
    assert_eq!(numbers(&once), []);
    let answer = replying("2", 2, "On main.");
    let answered = mail.reply(agent(REVIEWER), answer).await.unwrap();
    assert_eq!(answered.closes, Some(message_id(2)));
}

#[tokio::test]
async fn a_main_session_that_is_replaced_hands_its_open_question_on_and_answers_it_no_more() {
    let mut mail = Mail::new();
    let asked = question("1", WORKSPACE);
    mail.send(agent(API), asked).await.unwrap();
    checked(&mut mail, MAIN, "a").await;

    make_main(&mut mail, WORKSPACE, REVIEWER);

    let replaced = mail.reply(agent(MAIN), replying("1", 1, "On main.")).await;
    assert!(
        matches!(replaced, Err(SendError::NoSuchMessage { .. })),
        "{replaced:?}"
    );
    assert_eq!(numbers(&checked(&mut mail, MAIN, "b").await), []);
    assert_eq!(numbers(&checked(&mut mail, REVIEWER, "a").await), [1]);
    let answered = mail.reply(agent(REVIEWER), replying("1", 1, "On main."));
    assert_eq!(answered.await.unwrap().closes, Some(message_id(1)));
}

#[tokio::test]
async fn a_session_that_becomes_the_main_one_is_not_handed_what_it_asked_itself() {
    // Whether the main session before it read the question or not.
    for reads in [true, false] {
        let mut mail = Mail::new();
        let asked = question("1", ".");
        mail.send(agent(REVIEWER), asked).await.unwrap();
        if reads {
            assert_eq!(numbers(&checked(&mut mail, MAIN, "a").await), [1]);
        }
        let mains = &mut mail.addresses.as_mut().unwrap().mains;
        mains.remove(&WORKSPACE.parse().unwrap());
        let without_main = checked(&mut mail, REVIEWER, "a").await;
        assert_eq!(without_main.waits_for_main, None);
        make_main(&mut mail, WORKSPACE, REVIEWER);

        let arrived = mail.look_for(agent(REVIEWER), Sought::Unread).await;
        assert_eq!(arrived, Ok(Arrived::NotYet));
        let take = at(Moment::ToolBoundary, "p", 10);
        let given = handed(mail.take(agent(REVIEWER), take).await.unwrap());
        assert_eq!(given.messages.len(), 0);
        let main = checked(&mut mail, REVIEWER, "b").await;
        assert_eq!((numbers(&main), main.left), (vec![], 0));
        let listed = mail.list(agent(REVIEWER), None, &[]).await.unwrap();
        let [listed] = &listed.safehouses[..] else {
            panic!("it is listed: {listed:?}")
        };
        assert_eq!((listed.unread, &listed.open_question), (0, &None));
        assert_eq!(waiting(&mut mail, agent(REVIEWER)).await, 0);

        make_main(&mut mail, WORKSPACE, MAIN);
        let another = numbers(&checked(&mut mail, MAIN, "b").await);
        assert_eq!(another, if reads { vec![] } else { vec![1] });
    }
}

#[tokio::test]
async fn the_agent_of_the_next_main_session_is_handed_the_open_question_as_it_works() {
    let mut mail = Mail::new();
    let asked = question("1", WORKSPACE);
    mail.send(agent(API), asked).await.unwrap();
    checked(&mut mail, MAIN, "a").await;
    let before = at(Moment::ToolBoundary, "p", 10);
    let before = handed(mail.take(agent(REVIEWER), before).await.unwrap());
    end_the_main_session(&mut mail);

    let after = at(Moment::ToolBoundary, "p", 20);
    let after = handed(mail.take(agent(REVIEWER), after).await.unwrap());

    assert_eq!(before.messages.len(), 0);
    let given: Vec<_> = (after.messages.iter())
        .map(|it| it.message.id.clone())
        .collect();
    assert_eq!(given, [message_id(1)]);
}

#[tokio::test]
async fn while_no_main_session_is_known_a_question_that_was_left_open_waits_for_the_first() {
    let mut mail = Mail::new();
    let asked = question("1", WORKSPACE);
    mail.send(agent(API), asked).await.unwrap();
    checked(&mut mail, MAIN, "a").await;
    end_the_main_session(&mut mail);
    let mains = &mut mail.addresses.as_mut().unwrap().mains;
    mains.remove(&WORKSPACE.parse().unwrap());

    let without_main = checked(&mut mail, REVIEWER, "a").await;

    assert_eq!(numbers(&without_main), []);
    assert_eq!(without_main.waits_for_main.map(|it| it.unread), Some(1));
}

#[tokio::test]
async fn an_open_question_is_not_handed_on_when_its_reader_may_be_there_or_nobody_waits() {
    let mut mail = Mail::new();
    let asked = question("1", WORKSPACE);
    mail.send(agent(API), asked).await.unwrap();
    checked(&mut mail, MAIN, "a").await;
    end_the_main_session(&mut mail);

    let addresses = mail.addresses.as_mut().unwrap();
    addresses.not_read.insert(MAIN.into());
    assert_eq!(numbers(&checked(&mut mail, REVIEWER, "a").await), []);

    let addresses = mail.addresses.as_mut().unwrap();
    addresses.not_read.clear();
    addresses.without_address.insert(MAIN.into());
    assert_eq!(numbers(&checked(&mut mail, REVIEWER, "c").await), []);

    let addresses = mail.addresses.as_mut().unwrap();
    addresses.without_address.clear();
    let asks = "claude".parse().unwrap();
    known(&mut mail, "kp/0.19/api").sessions.remove(&asks);
    assert_eq!(numbers(&checked(&mut mail, REVIEWER, "b").await), []);
}

#[tokio::test]
async fn a_main_session_writes_no_mail_to_its_own_workspace_and_the_others_there_do() {
    let mut mail = Mail::new();

    let to_itself = mail.send(agent(MAIN), note("1", ".", "Hello")).await;
    let from_another = mail.send(agent(REVIEWER), note("1", ".", "Hello")).await;

    let address = WORKSPACE.parse().unwrap();
    assert_eq!(to_itself, Err(SendError::ToYourself { address }));
    let reaches = from_another.unwrap().reaches;
    assert_eq!(reaches, Reaches::Session(MAIN.parse().unwrap()));
}

#[tokio::test]
async fn while_the_workspaces_are_not_read_a_session_hears_so_unless_another_one_is_the_main_one() {
    let mut mail = Mail::new();
    mail.addresses.as_mut().unwrap().projects[0].workspaces = KnownWorkspaces::NotRead {
        reason: "the disk is away".to_owned(),
    };

    let without_main = checked(&mut mail, WRITER, "a").await;
    let main = checked(&mut mail, MAIN, "a").await;
    let next_to_main = checked(&mut mail, REVIEWER, "a").await;

    for told in [without_main, main] {
        let reason = told.workspace_not_known.unwrap();
        assert!(reason.contains("the disk is away"), "{reason}");
    }
    assert_eq!(next_to_main.workspace_not_known, None);
}

#[tokio::test]
async fn while_it_is_not_known_which_workspace_it_is_nothing_is_sent_there_and_its_main_session_hears_of_it()
 {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", WORKSPACE, "One"))
        .await
        .unwrap();
    mail.send(agent(API), note("2", MAIN, "Two")).await.unwrap();
    known(&mut mail, WORKSPACE).placed = Placed::NotRead {
        reason: "it is torn".to_owned(),
    };

    let refused = mail.send(agent(API), note("3", WORKSPACE, "Three")).await;
    let again = mail.send(agent(API), note("1", WORKSPACE, "One")).await;
    let own = checked(&mut mail, MAIN, "a").await;
    let others = checked(&mut mail, REVIEWER, "a").await;
    let listed = mail.list(agent(MAIN), None, &[]).await.unwrap();
    let read = mail
        .read(agent(MAIN), Reference::Message(message_id(1)))
        .await;

    assert!(
        matches!(
            refused,
            Err(SendError::Address {
                error: FindAddressError::NotKnownNow { .. }
            })
        ),
        "{refused:?}"
    );
    assert_eq!(again.unwrap().reaches, Reaches::NotKnown);
    assert_eq!(numbers(&own), [2]);
    assert!(own.workspace_not_known.unwrap().contains("it is torn"));
    assert!(listed.workspace_not_known.is_some());
    assert_eq!(others.workspace_not_known, None);
    assert!(
        matches!(read, Err(ReadError::AddressesNotKnown { .. })),
        "it is not said that there is none: {read:?}"
    );
}

/// An adopted clone keeps when it was placed while its project is not there.
#[tokio::test]
async fn a_workspace_that_is_back_with_its_project_has_its_mail_again() {
    let mut mail = Mail::new();
    mail.wait(1);
    mail.send(agent(API), note("1", WORKSPACE, "One"))
        .await
        .unwrap();
    mail.send(agent(MAIN), question("1", API)).await.unwrap();

    // Its sessions go on, with no address meanwhile.
    let addresses = mail.addresses.as_mut().unwrap();
    let kp = addresses.projects.remove(0);
    addresses.without_address = [API.into(), MAIN.into()].into();
    let meanwhile = waiting(&mut mail, agent(API)).await;
    let without = checked(&mut mail, MAIN, "without").await;
    assert_eq!(numbers(&without), []);
    assert!(
        without.workspace_not_known.is_some(),
        "it is not said to have none"
    );
    let addresses = mail.addresses.as_mut().unwrap();
    addresses.projects.insert(0, kp);
    addresses.without_address.clear();

    assert_eq!((meanwhile, waiting(&mut mail, agent(API)).await), (1, 1));
    assert_eq!(numbers(&checked(&mut mail, MAIN, "a").await), [1]);
}

#[tokio::test]
async fn a_damaged_mailbox_of_the_workspace_is_said_and_keeps_nobody_from_their_own_mail() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", WORKSPACE, "One"))
        .await
        .unwrap();
    mail.send(agent(API), note("2", MAIN, "Two")).await.unwrap();
    mail.store.make_mailbox_unreadable(mail_holder(WORKSPACE));

    let first = checked(&mut mail, MAIN, "a").await;
    let again = checked(&mut mail, MAIN, "b").await;
    let listed = mail.list(agent(MAIN), None, &[]).await.unwrap();
    let that_one = mail.list(agent(MAIN), Some(WORKSPACE), &[]).await;

    assert_eq!((numbers(&first), numbers(&again)), (vec![2], vec![]));
    assert!(first.workspace_not_known.is_some());
    assert!(again.workspace_not_known.is_some(), "it is no silence");
    assert_eq!(listed.safehouses.len(), 1);
    assert!(listed.workspace_not_known.is_some());
    assert!(
        matches!(that_one, Err(ListError::NotRead { .. })),
        "{that_one:?}"
    );

    mail.store.make_mailbox_unreadable(mail_holder(MAIN));
    let own = mail.check(agent(MAIN), checking("c")).await;
    assert!(matches!(own, Err(CheckError::NotRead { .. })), "{own:?}");
}

/// Whose mail is sent to `address`.
fn mail_holder(address: &str) -> Holder {
    let holder = common::book().holder_at(&address.parse().unwrap());
    holder.unwrap()
}

#[tokio::test]
async fn a_message_in_a_safehouse_of_a_workspace_that_is_not_known_now_is_refused_as_that() {
    let mut mail = Mail::new();
    let sent = mail.send(agent(API), note("1", WORKSPACE, "One")).await;
    let safehouse = sent.unwrap().safehouse;
    let within = |request: &str| SendMessage {
        within: Some(safehouse.clone()),
        ..note(request, API, "And?")
    };
    known(&mut mail, WORKSPACE).placed = Placed::NotRead {
        reason: "it is torn".to_owned(),
    };

    let main = mail.send(agent(MAIN), within("1")).await;
    let other = mail.send(agent(REVIEWER), within("1")).await;

    assert!(
        matches!(main, Err(SendError::AddressesNotKnown { .. })),
        "{main:?}"
    );
    assert!(
        matches!(other, Err(SendError::NoSuchSafehouse { .. })),
        "{other:?}"
    );
}

#[tokio::test]
async fn the_next_workspace_with_an_address_has_none_of_the_mail_of_the_one_before() {
    let mut mail = Mail::new();
    let asked = question("1", WORKSPACE);
    mail.send(agent(API), asked.clone()).await.unwrap();
    mail.send(agent(MAIN), question("1", API)).await.unwrap();
    assert_eq!(waiting(&mut mail, agent(API)).await, 1);
    mail.wait(1);
    let placed = Placed::At(mail.now);
    *known(&mut mail, WORKSPACE) = KnownWorkspace {
        placed,
        ..workspace(WORKSPACE, Stands::Living, &["next"])
    };
    let next = "next@kp/0.19/main";
    make_main(&mut mail, WORKSPACE, next);

    assert_eq!(numbers(&checked(&mut mail, next, "a").await), []);
    let read = mail
        .read(agent(next), Reference::Message(message_id(1)))
        .await;
    assert!(matches!(read, Err(ReadError::NotFound { .. })), "{read:?}");
    let again = mail.send(agent(API), asked).await.unwrap();
    assert_eq!(again.reaches, Reaches::WorkspaceEnded);
    let more = mail.reply(agent(API), replying("2", 1, "And?")).await;
    assert!(matches!(more, Err(SendError::Address { .. })), "{more:?}");
    let waits = waiting(&mut mail, agent(API)).await;
    assert_eq!(waits, 0, "whoever asked is gone with their workspace");

    mail.wait(1);
    mail.send(agent(next), question("1", API)).await.unwrap();
    assert_eq!(waiting(&mut mail, agent(API)).await, 1);
}
