//! Mail belongs to a session, and not to the address that it has: it follows a rename, and the next session with that
//! name has none of it.

mod common;

use common::{API, MAIN, Mail, agent, checking, message_id, note, numbers, safehouse_id};
use komrade_kernel::SessionId;
use komrade_walkie_talkie::{
    Actor, FindAddressError, KnownWorkspace, KnownWorkspaces, ListError, MailStore, Only, Reaches,
    ReadError, Reference, Says, SendError, SendMessage,
};

/// What the session at `MAIN` is called once it was renamed.
const WORKER: &str = "worker@kp/0.19/main";

fn session(id: &str, address: &str) -> Actor {
    Actor::Session {
        id: id.into(),
        address: Some(address.parse().unwrap()),
    }
}

/// The session that was at `MAIN`, by the ID that the addresses of these tests give it.
fn renamed() -> Actor {
    session(MAIN, WORKER)
}

/// The next one that is called so.
fn next() -> Actor {
    session("the next", MAIN)
}

fn main_of(mail: &mut Mail) -> &mut KnownWorkspace {
    let KnownWorkspaces::Read(workspaces) =
        &mut mail.addresses.as_mut().unwrap().projects[0].workspaces
    else {
        panic!("they are read")
    };
    let main = workspaces
        .iter_mut()
        .find(|it| it.address.to_string() == "kp/0.19/main");
    main.unwrap()
}

fn rename(mail: &mut Mail) {
    let sessions = &mut main_of(mail).sessions;
    let id = sessions.remove(&"claude".parse().unwrap()).unwrap();
    sessions.insert("worker".parse().unwrap(), id);
}

fn start_the_next(mail: &mut Mail) {
    let id = SessionId::from("the next");
    let sessions = &mut main_of(mail).sessions;
    sessions.insert("claude".parse().unwrap(), id);
}

fn end(mail: &mut Mail, name: &str) {
    let name = name.parse().unwrap();
    main_of(mail).sessions.remove(&name).unwrap();
}

fn question(request: &str, to: &str) -> SendMessage {
    SendMessage {
        says: Says::Question {
            asks: Box::default(),
        },
        ..note(request, to, "Which base?")
    }
}

#[tokio::test]
async fn unread_mail_and_open_questions_follow_a_rename() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", MAIN)).await.unwrap();
    mail.send(agent(MAIN), note("1", API, "Mine"))
        .await
        .unwrap();
    rename(&mut mail);
    start_the_next(&mut mail);

    let waiting = mail.list(renamed(), None, &[Only::Waiting]).await.unwrap();
    let all = mail.list(renamed(), None, &[]).await.unwrap();
    let checked = mail.check(renamed(), checking("a")).await.unwrap();

    assert_eq!(waiting.of.to_string(), WORKER);
    assert_eq!(waiting.safehouses.len(), 1);
    assert_eq!(waiting.safehouses[0].open_question, Some(message_id(1)));
    assert_eq!(
        all.safehouses.len(),
        2,
        "what it sent, and what it received"
    );
    assert_eq!(checked.address.to_string(), WORKER);
    assert_eq!(numbers(&checked), [1]);
    for number in [1, 2] {
        let read = mail
            .read(renamed(), Reference::Safehouse(safehouse_id(number)))
            .await;
        assert_eq!(read.unwrap().messages.len(), 1);
    }
}

#[tokio::test]
async fn a_session_has_nothing_of_the_one_that_had_its_name_before() {
    for before in ["renamed", "ended"] {
        let mut mail = Mail::new();
        mail.send(agent(API), question("1", MAIN)).await.unwrap();
        mail.send(agent(MAIN), note("1", API, "Mine"))
            .await
            .unwrap();
        match before {
            "renamed" => rename(&mut mail),
            _ => end(&mut mail, "claude"),
        }
        start_the_next(&mut mail);

        for only in [&[][..], &[Only::Unread], &[Only::Waiting]] {
            let listed = mail.list(next(), None, only).await.unwrap();
            assert_eq!(listed.safehouses, [], "{before}");
        }
        let by_address = mail.list(next(), Some("claude@."), &[]).await.unwrap();
        assert_eq!(by_address.safehouses, [], "{before}");
        let checked = mail.check(next(), checking("a")).await.unwrap();
        assert_eq!((numbers(&checked), checked.left), (vec![], 0), "{before}");
        for number in [1, 2] {
            for named in [
                Reference::Safehouse(safehouse_id(number)),
                Reference::Message(message_id(number)),
            ] {
                let read = mail.read(next(), named).await;
                assert!(matches!(read, Err(ReadError::NotFound { .. })), "{before}");
            }
            let within = SendMessage {
                within: Some(safehouse_id(number)),
                ..note(&format!("within-{number}"), API, "Go on")
            };
            let safehouse = safehouse_id(number);
            assert_eq!(
                mail.send(next(), within).await,
                Err(SendError::NoSuchSafehouse { safehouse }),
                "{before}"
            );
        }

        // Its own mail is all that it gets.
        mail.send(agent(API), note("2", MAIN, "For the next"))
            .await
            .unwrap();
        let checked = mail.check(next(), checking("b")).await.unwrap();
        assert_eq!(numbers(&checked), [3], "{before}");
    }
}

#[tokio::test]
async fn a_check_of_the_one_before_is_not_repeated_for_the_next() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "One")).await.unwrap();
    mail.check(agent(MAIN), checking("a")).await.unwrap();
    end(&mut mail, "claude");
    start_the_next(&mut mail);

    let same_request = mail.check(next(), checking("a")).await.unwrap();

    assert_eq!(numbers(&same_request), []);
}

/// Who had a name last is not kept, so nothing is sent by a name that nobody has now.
#[tokio::test]
async fn mail_to_a_name_that_nobody_has_now_reaches_nobody() {
    for before in [
        "renamed",
        "ended",
        "another one had it since, and got no mail",
    ] {
        let mut mail = Mail::new();
        let first = note("1", "claude@main", "One");
        let sent = mail.send(agent(API), first.clone()).await;
        match before {
            "ended" => end(&mut mail, "claude"),
            "renamed" => rename(&mut mail),
            _ => {
                rename(&mut mail);
                start_the_next(&mut mail);
                end(&mut mail, "claude");
            }
        }

        let refused = mail.send(agent(API), note("2", "claude@main", "Two"));
        let refused = refused.await;
        assert!(
            matches!(
                refused,
                Err(SendError::Address {
                    error: FindAddressError::Unknown { .. }
                })
            ),
            "{before}: {refused:?}"
        );
        // The first answer, with what became of its recipient since.
        let mut again = sent.unwrap();
        if before == "ended" {
            again.reaches = Reaches::SessionEnded(MAIN.parse().unwrap());
        }
        assert_eq!(mail.send(agent(API), first).await, Ok(again), "{before}");
        let book = mail.store.book().await.unwrap().unwrap();
        assert_eq!(book.last.get(), 1, "{before}: nothing more was sent");
        if before != "ended" {
            let checked = mail.check(renamed(), checking("a")).await.unwrap();
            assert_eq!(numbers(&checked), [1], "{before}");
        }
    }
}

#[tokio::test]
async fn the_next_session_with_a_name_gets_the_mail_to_it() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "One")).await.unwrap();
    rename(&mut mail);
    start_the_next(&mut mail);

    let sent = mail.send(agent(API), note("2", "claude@main", "Two")).await;

    assert_eq!(sent.unwrap().to.to_string(), MAIN);
    let of_the_renamed = mail.check(renamed(), checking("a")).await.unwrap();
    let of_the_next = mail.check(next(), checking("a")).await.unwrap();
    assert_eq!(numbers(&of_the_renamed), [1]);
    assert_eq!(numbers(&of_the_next), [2]);
}

#[tokio::test]
async fn i_see_the_mail_of_everybody_who_had_an_address() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "For the first"))
        .await
        .unwrap();
    end(&mut mail, "claude");
    let left = mail.list(Actor::Me, Some(MAIN), &[Only::Unread]).await;
    assert_eq!(left.unwrap().safehouses.len(), 1, "nobody will read it");
    start_the_next(&mut mail);
    mail.send(agent(API), note("2", MAIN, "For the next"))
        .await
        .unwrap();

    let listed = mail.list(Actor::Me, Some(MAIN), &[]).await.unwrap();
    let unread = mail.list(Actor::Me, Some(MAIN), &[Only::Unread]).await;

    let ids: Vec<_> = listed
        .safehouses
        .iter()
        .map(|it| &it.safehouse.id)
        .collect();
    assert_eq!(ids, [&safehouse_id(2), &safehouse_id(1)]);
    assert!(listed.safehouses.iter().all(|it| it.unread == 1));
    assert_eq!(unread.unwrap(), listed);
    let of_another = mail.list(next(), Some(API), &[]).await;
    assert!(matches!(of_another, Err(ListError::NotYours { .. })));
}
