//! Where a session lives and what it is called there, driven by plain calls.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use chrono::{DateTime, TimeDelta, Utc};
use komrade_agents::{AgentCli, ConversationId};
use komrade_kernel::{Address, WorkspaceAddress};
use komrade_session::{
    Answer, AskedBy, Called, Caller, Conversation, EndAllError, EndTerminalError, FoundTerminal,
    Input, KeepPlacesError, LiveTerminal, LiveTerminals, Lobby, OpenSessionError, Output, Place,
    PlaceNotKept, RenameSessionError, RenameTerminalError, Request, Runs, Session, SessionName,
    SessionStoreError, Sessions, SessionsEvent, SetMainSessionError, Show, Sight, StartSession,
    StartTerminal, StartTerminalError, StartedBy, TerminalName, TerminalState, TerminalWindow,
    Ticket,
};

const TICKET: Ticket = Ticket(1);
const ID: &str = "abc123";
const WORKTREE: &str = "/git/komrade/fix-inbox";

fn now() -> DateTime<Utc> {
    DateTime::UNIX_EPOCH
}

fn name(name: &str) -> SessionName {
    SessionName::new(name).unwrap()
}

fn terminal(name: &str) -> TerminalName {
    TerminalName::new(name)
}

fn workspace(address: &str) -> Place {
    let Ok(Address::Workspace { workspace }) = address.parse() else {
        panic!("`{address}` is no workspace");
    };
    let workspace: WorkspaceAddress = workspace;
    Place::Workspace { workspace }
}

/// A session in [`WORKTREE`] whose record says nothing of a place or a name, with the terminal `terminal`.
fn session(id: &str, terminal: &str) -> Session {
    Session::builder()
        .id(id)
        .path(WORKTREE)
        .branch("fix/inbox")
        .created_at(now())
        .terminal(terminal)
        .build()
}

/// Sessions that hold `records` and see the terminals `live`, each with its directory.
fn sessions(records: &[Session], live: &[(&str, &str)]) -> Sessions {
    let mut sessions = Sessions::new();
    sessions.handle(
        Input::Loaded {
            sessions: records.to_vec(),
        },
        now(),
    );
    sessions.handle(
        Input::Seen {
            sight: Sight {
                live: LiveTerminals::Listed(
                    live.iter()
                        .map(|(name, directory)| {
                            (terminal(name), LiveTerminal::started_in(directory))
                        })
                        .collect(),
                ),
                ..Sight::default()
            },
        },
        now(),
    );
    sessions
}

/// [`WORKTREE`] is the workspace `komrade/fix-inbox`.
fn adopt(sessions: &mut Sessions) {
    let places = BTreeMap::from([(PathBuf::from(WORKTREE), workspace("komrade/fix-inbox"))]);
    sessions.handle(Input::PlacesStated { places }, now());
}

fn ask(sessions: &mut Sessions, request: Request) -> Vec<Output> {
    sessions.handle(
        Input::Asked {
            ticket: TICKET,
            request,
        },
        now(),
    )
}

/// Carries out `outputs` and all that follows, each going well, and returns the answer.
fn answered(sessions: &mut Sessions, outputs: Vec<Output>) -> Answer {
    answered_saying(sessions, outputs).0
}

/// The same, with what the sessions said happened before the answer.
fn answered_saying(sessions: &mut Sessions, outputs: Vec<Output>) -> (Answer, Vec<SessionsEvent>) {
    let mut outputs = outputs;
    let mut said = Vec::new();
    loop {
        said.extend(outputs.iter().filter_map(|output| match output {
            Output::Event(event) => Some(event.clone()),
            _ => None,
        }));
        let input = outputs
            .drain(..)
            .find_map(|output| match output {
                Output::Answer { answer, .. } => Some(Err(answer)),
                Output::Save { ticket, .. } | Output::SavePlace { ticket, .. } => {
                    Some(Ok(Input::Saved {
                        ticket,
                        result: Ok(()),
                    }))
                }
                Output::Start { ticket, .. } => Some(Ok(Input::Started {
                    ticket,
                    result: Ok(()),
                })),
                Output::Remove { ticket, .. } => Some(Ok(Input::Removed {
                    ticket,
                    result: Ok(()),
                })),
                Output::End { ticket, .. } => Some(Ok(Input::Ended {
                    ticket,
                    result: Ok(()),
                })),
                Output::Show { ticket, .. } => Some(Ok(Input::Shown {
                    ticket,
                    result: Ok(()),
                })),
                Output::Rename { ticket, .. } => Some(Ok(Input::Renamed {
                    ticket,
                    result: Ok(()),
                })),
                _ => None,
            })
            .expect("a request goes on until it is answered");
        match input {
            Ok(input) => outputs = sessions.handle(input, now()),
            Err(answer) => return (answer, said),
        }
    }
}

fn start(id: &str, place: Place, called: Option<&str>) -> Request {
    Request::Start(Box::new(StartSession {
        id: id.into(),
        called: Called::In {
            place,
            name: called.map(name),
        },
        directory: PathBuf::from(WORKTREE),
        branch: String::new(),
        prompt: String::new(),
        source_path: None,
        source_branch: None,
        owner: None,
        first: None,
        show: None,
        asked_by: AskedBy::Me,
    }))
}

fn started(sessions: &mut Sessions, request: Request) -> Session {
    let outputs = ask(sessions, request);
    match answered(sessions, outputs) {
        Answer::Started(Ok(session)) => session,
        other => panic!("it did not start: {other:?}"),
    }
}

fn rename(id: &str, to: &str) -> Request {
    Request::Rename {
        id: id.into(),
        name: name(to),
    }
}

#[test]
fn a_session_gets_its_name_or_terminal_with_a_number_when_it_is_taken() {
    let mut sessions = sessions(&[], &[]);
    let place = workspace("komrade/fix-inbox");

    let names: Vec<_> = [Some("claude"), Some("claude"), None, None]
        .into_iter()
        .enumerate()
        .map(|(number, called)| {
            let request = start(&format!("id{number}"), place.clone(), called);
            started(&mut sessions, request).terminal()
        })
        .collect();

    assert_eq!(
        names,
        [
            "komrade/fix-inbox/claude",
            "komrade/fix-inbox/claude-2",
            "komrade/fix-inbox/terminal",
            "komrade/fix-inbox/terminal-2",
        ]
        .map(terminal)
    );
}

#[test]
fn a_name_is_free_in_another_place_and_a_free_session_is_named_beside_every_terminal() {
    let mut sessions = sessions(&[], &[("notes", "/home/me")]);

    let there = started(
        &mut sessions,
        start("a", workspace("komrade/other"), Some("notes")),
    );
    let free = started(&mut sessions, start("b", Place::Free, Some("notes")));

    assert_eq!(there.terminal(), terminal("komrade/other/notes"));
    assert_eq!(free.name, Some(name("notes-2")));
    assert_eq!(free.terminal(), terminal("notes-2"));
}

#[test]
fn a_name_that_is_as_long_as_it_may_be_is_cut_for_its_number() {
    let mut sessions = sessions(&[], &[]);
    let longest = "a".repeat(SessionName::LONGEST);

    started(&mut sessions, start("a", Place::Free, Some(&longest)));
    let second = started(&mut sessions, start("b", Place::Free, Some(&longest)));

    let cut = "a".repeat(SessionName::LONGEST - 2);
    assert_eq!(second.name, Some(name(&format!("{cut}-2"))));
}

#[test]
fn a_session_that_is_started_free_in_the_directory_of_a_workspace_is_one_of_that_workspace() {
    let mut sessions = sessions(&[], &[]);
    adopt(&mut sessions);

    let session = started(&mut sessions, start("a", Place::Free, Some("claude")));

    assert_eq!(session.place, workspace("komrade/fix-inbox"));
    assert_eq!(session.terminal(), terminal("komrade/fix-inbox/claude"));
}

#[test]
fn no_session_takes_the_name_of_the_lobby() {
    let mut sessions = sessions(&[], &[]);

    let free = started(
        &mut sessions,
        start("a", Place::Free, Some("komrade-lobby")),
    );
    let outputs = ask(&mut sessions, rename("a", "komrade-lobby"));

    assert_eq!(free.terminal(), terminal("komrade-lobby-2"));
    assert!(matches!(
        answered(&mut sessions, outputs),
        Answer::Renamed(Err(RenameSessionError::NameTaken { .. }))
    ));
}

#[test]
fn a_session_was_made_no_worktree_when_it_was_handed_its_directory() {
    let mut sessions = sessions(&[], &[]);

    assert!(!started(&mut sessions, start("a", Place::Free, None)).made_worktree());
    assert!(session(ID, "fix-inbox").made_worktree());
}

#[test]
fn a_session_is_one_of_the_workspace_its_directory_is_or_is_below() {
    let below = Session {
        path: PathBuf::from(WORKTREE).join("crates"),
        branch: String::new(),
        ..session("below", "crates")
    };
    let nested = Session {
        path: PathBuf::from(WORKTREE).join("worktrees/other"),
        ..session("nested", "other")
    };
    let beside = Session {
        path: PathBuf::from("/git/komrade/fix-inbox-2"),
        ..session("beside", "fix-inbox-2")
    };
    let mut sessions = sessions(&[session(ID, "fix-inbox"), below, nested, beside], &[]);
    let places = |sessions: &Sessions| -> Vec<(String, Place)> {
        sessions
            .records()
            .iter()
            .map(|session| (session.id.to_string(), sessions.place_of(session)))
            .collect()
    };
    assert!(
        places(&sessions)
            .iter()
            .all(|(_, place)| *place == Place::Free)
    );

    adopt(&mut sessions);

    let inbox = workspace("komrade/fix-inbox");
    assert_eq!(
        places(&sessions),
        [
            (ID.to_owned(), inbox.clone()),
            ("below".to_owned(), inbox),
            ("nested".to_owned(), Place::Free),
            ("beside".to_owned(), Place::Free),
        ]
    );
}

#[test]
fn a_directory_behind_a_symbolic_link_is_the_one_it_leads_to() {
    let linked = Session {
        path: PathBuf::from("/link/fix-inbox"),
        ..session(ID, "fix-inbox")
    };
    let mut sessions = sessions(std::slice::from_ref(&linked), &[]);
    adopt(&mut sessions);
    assert_eq!(sessions.place_of(&linked), Place::Free);

    let resolved = BTreeMap::from([(linked.path.clone(), PathBuf::from(WORKTREE))]);
    sessions.handle(
        Input::Seen {
            sight: Sight {
                resolved,
                ..Sight::default()
            },
        },
        now(),
    );

    assert_eq!(sessions.place_of(&linked), workspace("komrade/fix-inbox"));
}

#[test]
fn a_session_keeps_the_name_of_its_running_terminal_when_its_worktree_is_adopted() {
    let running = session(ID, "fix-inbox");
    let mut sessions = sessions(std::slice::from_ref(&running), &[("fix-inbox", WORKTREE)]);
    adopt(&mut sessions);

    let outputs = ask(
        &mut sessions,
        Request::Open {
            query: ID.to_owned(),
            how: Show::LastUsed,
        },
    );

    assert_eq!(sessions.name_of(&running), "fix-inbox");
    assert_eq!(
        outputs,
        [Output::Show {
            ticket: TICKET,
            name: terminal("fix-inbox"),
            how: Show::LastUsed,
        }]
    );
}

#[test]
fn an_adopted_session_gets_the_name_of_its_place_when_its_terminal_is_started_again() {
    let mut sessions = sessions(&[session(ID, "fix-inbox")], &[]);
    adopt(&mut sessions);

    let request = Request::Open {
        query: ID.to_owned(),
        how: Show::LastUsed,
    };
    let keeps = ask(&mut sessions, request);
    assert!(matches!(&keeps[..], [Output::Save { .. }]), "{keeps:?}");
    let ticket = TICKET;
    let result = Ok(());
    let outputs = sessions.handle(Input::Saved { ticket, result }, now());

    let restarted = terminal("komrade/fix-inbox/terminal");
    assert_eq!(
        outputs,
        [Output::Start {
            ticket: TICKET,
            start: StartTerminal {
                name: restarted.clone(),
                directory: PathBuf::from(WORKTREE),
                runs: Runs::Shell,
            },
        }]
    );
    answered(&mut sessions, outputs);
    let kept = &sessions.records()[0];
    assert_eq!(kept.terminal(), restarted);
    assert_eq!(kept.name, Some(name("terminal")));
    assert_eq!(kept.place, workspace("komrade/fix-inbox"));
}

/// `fix-inbox`, which was adopted and is down, as I open it.
fn opens_adopted() -> (Sessions, Vec<Output>) {
    let mut sessions = sessions(&[session(ID, "fix-inbox")], &[]);
    adopt(&mut sessions);
    let outputs = ask(&mut sessions, open_adopted());
    (sessions, outputs)
}

fn open_adopted() -> Request {
    Request::Open {
        query: ID.to_owned(),
        how: Show::LastUsed,
    }
}

fn hears_saved(sessions: &mut Sessions, result: Result<(), SessionStoreError>) -> Vec<Output> {
    let ticket = TICKET;
    sessions.handle(Input::Saved { ticket, result }, now())
}

#[test]
fn an_adopted_session_whose_terminal_may_have_started_is_opened_in_that_one() {
    let restarted = terminal("komrade/fix-inbox/terminal");
    let not_said = StartTerminalError::Unclear {
        name: restarted.clone(),
        reason: "tmux hangs".into(),
    };
    let failed = StartTerminalError::NotStarted {
        name: restarted.clone(),
        reason: "no server".into(),
    };
    for error in [not_said, failed] {
        let (mut sessions, keeps) = opens_adopted();
        assert!(matches!(&keeps[..], [Output::Save { .. }]), "{keeps:?}");
        let starts = hears_saved(&mut sessions, Ok(()));
        assert!(matches!(&starts[..], [Output::Start { .. }]), "{starts:?}");
        let ticket = TICKET;
        let result = Err(error.clone());
        sessions.handle(Input::Started { ticket, result }, now());

        assert_eq!(sessions.records()[0].terminal(), restarted);
        let again = ask(&mut sessions, open_adopted());

        let [Output::Start { start, .. }] = &again[..] else {
            panic!("{again:?}");
        };
        assert_eq!(start.name, restarted);
        let result = Err(error);
        sessions.handle(Input::Started { ticket, result }, now());

        let late = LiveTerminal::started_in(WORKTREE);
        let sight = Sight {
            live: LiveTerminals::Listed([(restarted.clone(), late)].into()),
            ..Sight::default()
        };
        sessions.handle(Input::Seen { sight }, now());
        let shown = ask(&mut sessions, open_adopted());
        assert!(
            matches!(&shown[..], [Output::Show { name, .. }] if *name == restarted),
            "{shown:?}"
        );
    }
}

#[test]
fn an_adopted_session_whose_new_name_is_not_kept_starts_no_terminal() {
    let (mut sessions, _) = opens_adopted();

    let reason = "disk full".to_owned();
    let outputs = hears_saved(&mut sessions, Err(SessionStoreError { reason }));

    let error = OpenSessionError::NotRestarted {
        name: terminal("komrade/fix-inbox/terminal"),
        reason: "its new name could not be kept: disk full".into(),
    };
    assert_eq!(
        outputs,
        [Output::Answer {
            ticket: TICKET,
            answer: Answer::Opened(Err(error)),
        }]
    );
    assert_eq!(sessions.records()[0].terminal(), terminal("fix-inbox"));
}

#[test]
fn a_session_whose_terminal_is_started_again_takes_none_of_one_that_is_down() {
    let adopted = Session {
        name: Some(name("claude")),
        ..session(ID, "fix-inbox")
    };
    let down = Session {
        path: PathBuf::from("/elsewhere"),
        ..session("down", "komrade/fix-inbox/claude-2")
    };
    let mine = [("komrade/fix-inbox/claude", "/elsewhere")];
    let mut sessions = sessions(&[adopted, down], &mine);
    adopt(&mut sessions);

    let outputs = ask(
        &mut sessions,
        Request::Open {
            query: ID.to_owned(),
            how: Show::LastUsed,
        },
    );

    let [Output::Save { session, .. }] = &outputs[..] else {
        panic!("{outputs:?}");
    };
    assert_eq!(session.terminal(), terminal("komrade/fix-inbox/claude-3"));
}

#[test]
fn a_session_that_an_older_komrade_wrote_again_keeps_its_place_and_its_name() {
    let mut sessions = sessions(
        &[session(ID, "komrade/fix-inbox/claude")],
        &[("komrade/fix-inbox/claude", WORKTREE)],
    );
    adopt(&mut sessions);
    let kept = sessions.records()[0].clone();

    assert_eq!(kept.name, None);
    assert_eq!(sessions.name_of(&kept), "claude");
    // The name is taken, and so is its terminal's.
    let second = started(
        &mut sessions,
        start("second", workspace("komrade/fix-inbox"), Some("claude")),
    );
    assert_eq!(second.name, Some(name("claude-2")));
}

#[test]
fn a_terminal_that_i_started_is_found_with_whose_directory_it_is_in_and_the_lobby_is_not() {
    let mut sessions = sessions(
        &[session(ID, "fix-inbox")],
        &[
            ("fix-inbox", WORKTREE),
            ("Scratch", WORKTREE),
            ("elsewhere", "/home/me"),
            ("komrade-lobby", WORKTREE),
        ],
    );
    let found = |name: &str, directory: &str, place| FoundTerminal {
        terminal: terminal(name),
        directory: PathBuf::from(directory),
        place,
        started_by: StartedBy::Komrade,
        is_shell: true,
        attached: false,
        windows: Vec::new(),
    };
    let elsewhere = found("elsewhere", "/home/me", Place::Free);
    assert_eq!(
        sessions.found(),
        Some(vec![
            found("Scratch", WORKTREE, Place::Free),
            elsewhere.clone(),
        ])
    );

    adopt(&mut sessions);

    assert_eq!(
        sessions.found(),
        Some(vec![
            found("Scratch", WORKTREE, workspace("komrade/fix-inbox")),
            elsewhere,
        ])
    );
}

#[test]
fn a_terminal_that_i_started_says_whether_a_client_shows_it_and_which_windows_it_has() {
    let vim = TerminalWindow {
        index: 1,
        name: "vim".to_owned(),
        active: true,
    };
    let mut sessions = sessions(&[], &[]);
    let notes = LiveTerminal {
        directory: PathBuf::from("/home/me"),
        is_marked: false,
        started_by: StartedBy::NotKnown,
        renamed_for: None,
        last_active: 0,
        attached: true,
        windows: vec![vim.clone()],
    };
    sessions.handle(
        Input::Seen {
            sight: Sight {
                live: LiveTerminals::Listed([(terminal("notes"), notes)].into()),
                ..Sight::default()
            },
        },
        now(),
    );

    let found = sessions.found().expect("listed");

    assert!(found[0].attached);
    assert_eq!(found[0].started_by, StartedBy::NotKnown);
    assert_eq!(found[0].windows, [vim]);
}

#[test]
fn terminals_that_cannot_be_listed_are_unknown_and_not_down_or_gone() {
    let mut sessions = sessions(&[session(ID, "fix-inbox")], &[("fix-inbox", WORKTREE)]);
    sessions.handle(
        Input::Seen {
            sight: Sight {
                live: LiveTerminals::NotListed {
                    reason: "tmux failed".to_owned(),
                },
                ..Sight::default()
            },
        },
        now(),
    );

    assert_eq!(
        sessions.state_of(&sessions.records()[0]),
        TerminalState::Unknown
    );
    assert_eq!(sessions.found(), None);
}

#[test]
fn renaming_a_session_renames_its_running_terminal_and_keeps_it() {
    let mut sessions = sessions(&[session(ID, "fix-inbox")], &[("fix-inbox", WORKTREE)]);
    adopt(&mut sessions);

    let outputs = ask(&mut sessions, rename(ID, "claude"));

    assert_eq!(
        outputs,
        [Output::Rename {
            ticket: TICKET,
            of: ID.into(),
            from: terminal("fix-inbox"),
            to: terminal("komrade/fix-inbox/claude"),
        }]
    );
    let Answer::Renamed(Ok(renamed)) = answered(&mut sessions, outputs) else {
        panic!("it was not renamed");
    };
    assert_eq!(renamed.name, Some(name("claude")));
    assert_eq!(renamed.terminal(), terminal("komrade/fix-inbox/claude"));
    assert!(renamed.made_worktree());
    assert_eq!(sessions.records(), [renamed]);
}

/// The daemon was killed once the terminal of `kept` had its new name, and before its record had it.
fn cut_off_while_renaming(kept: &Session) -> Sessions {
    let mut sessions = sessions(std::slice::from_ref(kept), &[]);
    let renamed = LiveTerminal {
        renamed_for: Some(kept.id.clone()),
        ..LiveTerminal::started_in(WORKTREE)
    };
    let sight = Sight {
        live: LiveTerminals::Listed([(terminal("claude"), renamed)].into()),
        ..Sight::default()
    };
    sessions.handle(Input::Seen { sight }, now());
    sessions
}

#[test]
fn a_session_keeps_its_terminal_when_its_renaming_was_cut_off() {
    let kept = session(ID, "fix-inbox");
    let mut sessions = cut_off_while_renaming(&kept);

    let [found] = sessions.records() else {
        panic!("there is one session");
    };
    assert_eq!(sessions.state_of(found), TerminalState::Live);
    assert_eq!(found.terminal(), terminal("claude"));
    // Renaming it again only has to keep it.
    assert!(matches!(
        ask(&mut sessions, rename(ID, "claude")).as_slice(),
        [Output::Save { session, .. }] if session.name == Some(name("claude"))
    ));
}

#[test]
fn nobody_gets_the_terminal_name_that_a_cut_off_renaming_left_on_the_record() {
    let mut sessions = cut_off_while_renaming(&session(ID, "fix-inbox"));

    let Request::Start(mut another) = start("another", Place::Free, None) else {
        panic!("it starts a session");
    };
    another.called = Called::AfterDirectory;
    let outputs = ask(&mut sessions, Request::Start(another));
    let [Output::Save { session, .. }] = outputs.as_slice() else {
        panic!("it is kept first: {outputs:?}");
    };
    // On the next load the first session would take a terminal called `fix-inbox` for its own, and end it.
    assert_eq!(session.terminal(), terminal("fix-inbox-2"));
}

#[test]
fn a_name_that_a_cut_off_renaming_left_is_refused_to_others_until_the_session_is_kept() {
    let kept = session(ID, "fix-inbox");
    let other = Session {
        path: PathBuf::from("/git/other"),
        ..session("other", "other")
    };
    let mut sessions = cut_off_while_renaming(&kept);
    let loaded = Input::Loaded {
        sessions: vec![kept, other],
    };
    sessions.handle(loaded, now());

    let outputs = ask(&mut sessions, rename("other", "fix-inbox"));
    assert!(matches!(
        answered(&mut sessions, outputs),
        Answer::Renamed(Err(RenameSessionError::NameTaken { .. }))
    ));
    let outputs = ask(&mut sessions, rename(ID, "claude"));
    answered(&mut sessions, outputs);
    let outputs = ask(&mut sessions, rename("other", "fix-inbox"));
    assert!(matches!(
        answered(&mut sessions, outputs),
        Answer::Renamed(Ok(_))
    ));
}

#[test]
fn a_session_that_runs_and_one_that_is_anothers_take_no_other_terminal() {
    let [kept, other] = [session(ID, "fix-inbox"), session("other", "claude")];
    let mut sessions = cut_off_while_renaming(&kept);
    let records = [kept, other];
    let loaded = Input::Loaded {
        sessions: records.to_vec(),
    };
    sessions.handle(loaded, now());

    assert_eq!(sessions.records(), records);
    let live = LiveTerminals::Listed(BTreeMap::from([
        (terminal("fix-inbox"), LiveTerminal::started_in(WORKTREE)),
        (
            terminal("free"),
            LiveTerminal {
                renamed_for: Some(ID.into()),
                ..LiveTerminal::started_in(WORKTREE)
            },
        ),
    ]));
    let sight = Sight {
        live,
        ..Sight::default()
    };
    sessions.handle(Input::Seen { sight }, now());
    assert_eq!(sessions.records(), records);
}

#[test]
fn a_name_that_is_taken_is_refused_and_its_own_is_not() {
    let mut sessions = sessions(&[], &[("busy", "/home/me")]);
    started(&mut sessions, start("a", Place::Free, Some("one")));
    started(&mut sessions, start("b", Place::Free, Some("two")));

    for taken in ["two", "busy"] {
        let outputs = ask(&mut sessions, rename("a", taken));
        assert_eq!(
            answered(&mut sessions, outputs),
            Answer::Renamed(Err(RenameSessionError::NameTaken {
                name: name(taken),
                terminal: terminal(taken),
            }))
        );
    }
    let outputs = ask(&mut sessions, rename("a", "one"));
    assert!(matches!(
        answered(&mut sessions, outputs),
        Answer::Renamed(Ok(_))
    ));
}

#[test]
fn a_terminal_that_is_not_renamed_leaves_the_session_as_it_was() {
    let running = session(ID, "fix-inbox");
    let mut sessions = sessions(std::slice::from_ref(&running), &[("fix-inbox", WORKTREE)]);
    ask(&mut sessions, rename(ID, "claude"));

    let outputs = sessions.handle(
        Input::Renamed {
            ticket: TICKET,
            result: Err(RenameTerminalError::NotRenamed {
                from: terminal("fix-inbox"),
                to: terminal("claude"),
                reason: "no server".to_owned(),
            }),
        },
        now(),
    );

    assert_eq!(
        outputs,
        [Output::Answer {
            ticket: TICKET,
            answer: Answer::Renamed(Err(RenameSessionError::TerminalNotRenamed {
                terminal: terminal("fix-inbox"),
                reason: "no server".to_owned(),
            })),
        }]
    );
    assert_eq!(sessions.records(), [running]);
}

#[test]
fn a_terminal_that_may_have_been_renamed_is_not_said_to_have_its_old_name() {
    let running = session(ID, "fix-inbox");
    let mut sessions = sessions(std::slice::from_ref(&running), &[("fix-inbox", WORKTREE)]);
    ask(&mut sessions, rename(ID, "claude"));

    let result = Err(RenameTerminalError::Unclear {
        from: terminal("fix-inbox"),
        to: terminal("claude"),
        reason: "tmux hangs".to_owned(),
    });
    let ticket = TICKET;
    let outputs = sessions.handle(Input::Renamed { ticket, result }, now());

    let unclear = RenameSessionError::RenameUnclear {
        terminal: terminal("fix-inbox"),
        reason: "tmux hangs".to_owned(),
    };
    let answer = Answer::Renamed(Err(unclear));
    assert_eq!(outputs, [Output::Answer { ticket, answer }]);
    assert_eq!(sessions.records(), [running]);
}

#[test]
fn a_new_name_that_cannot_be_kept_gives_the_terminal_its_old_one_back() {
    let mut sessions = sessions(&[session(ID, "fix-inbox")], &[("fix-inbox", WORKTREE)]);
    ask(&mut sessions, rename(ID, "claude"));
    let renamed = Input::Renamed {
        ticket: TICKET,
        result: Ok(()),
    };
    sessions.handle(renamed.clone(), now());

    let outputs = sessions.handle(
        Input::Saved {
            ticket: TICKET,
            result: Err(SessionStoreError {
                reason: "the disk is full".to_owned(),
            }),
        },
        now(),
    );

    assert_eq!(
        outputs,
        [Output::Rename {
            ticket: TICKET,
            of: ID.into(),
            from: terminal("claude"),
            to: terminal("fix-inbox"),
        }]
    );
    assert_eq!(
        sessions.handle(renamed, now()),
        [Output::Answer {
            ticket: TICKET,
            answer: Answer::Renamed(Err(RenameSessionError::NotSaved {
                id: ID.into(),
                reason: "the disk is full".to_owned(),
            })),
        }]
    );
}

/// The sessions `one` and `two` of the workspace, the second by its record, and `other` beside it. Each runs, and so
/// does a terminal that I started in the workspace by hand.
fn two_of_the_workspace() -> Sessions {
    let handed = Session {
        path: PathBuf::from("/git/komrade/fix-inbox/crates"),
        branch: String::new(),
        place: workspace("komrade/fix-inbox"),
        ..session("two", "komrade/fix-inbox/claude")
    };
    let other = Session {
        path: PathBuf::from("/git/komrade/other"),
        ..session("other", "other")
    };
    let mut sessions = sessions(
        &[session("one", "fix-inbox"), handed, other],
        &[
            ("fix-inbox", WORKTREE),
            ("komrade/fix-inbox/claude", WORKTREE),
            ("other", "/git/komrade/other"),
            ("Scratch", WORKTREE),
            ("elsewhere", "/home/me"),
        ],
    );
    adopt(&mut sessions);
    sessions
}

fn end_all() -> Request {
    let Place::Workspace { workspace } = workspace("komrade/fix-inbox") else {
        unreachable!("it is a workspace");
    };
    Request::EndAllOf {
        workspace,
        going: vec![WORKTREE.into()],
        held_back: BTreeSet::new(),
        caller: Caller::Elsewhere,
        asked_by: AskedBy::Me,
    }
}

fn ids(sessions: &Sessions) -> Vec<&str> {
    let records = sessions.records().iter();
    records.map(|session| session.id.as_str()).collect()
}

#[test]
fn every_session_of_a_workspace_ends_its_terminal_first_and_what_i_started_by_hand_goes_on() {
    let mut sessions = two_of_the_workspace();

    let mut outputs = ask(&mut sessions, end_all());
    let mut done = Vec::new();
    let answer = loop {
        let input = match outputs.pop().expect("it goes on until it is answered") {
            Output::End { ticket, name } => {
                done.push(format!("end {name}"));
                Input::Ended {
                    ticket,
                    result: Ok(()),
                }
            }
            Output::Remove { ticket, id } => {
                done.push(format!("forget {id}"));
                Input::Removed {
                    ticket,
                    result: Ok(()),
                }
            }
            Output::Answer { answer, .. } => break answer,
            other => panic!("nothing else is done: {other:?}"),
        };
        outputs = sessions.handle(input, now());
    };

    assert_eq!(
        done,
        [
            "end fix-inbox",
            "forget one",
            "end komrade/fix-inbox/claude",
            "forget two",
        ]
    );
    assert!(matches!(answer, Answer::EndedAll(Ok(ended)) if ended.len() == 2));
    assert_eq!(ids(&sessions), ["other"]);
    let by_hand = sessions.found().expect("listed").into_iter();
    assert_eq!(
        by_hand.map(|found| found.terminal).collect::<Vec<_>>(),
        ["Scratch", "elsewhere"].map(terminal)
    );
}

/// What was said to have started and ended, each by its ID with the address it was said with.
fn with_addresses(said: Vec<SessionsEvent>) -> Vec<(&'static str, String, Option<String>)> {
    let named = said.into_iter().map(|event| match event {
        SessionsEvent::SessionStarted {
            session, address, ..
        } => ("started", session, address),
        SessionsEvent::SessionEnded {
            session, address, ..
        } => ("ended", session, address),
        other => panic!("nothing else happened: {other:?}"),
    });
    named
        .map(|(what, session, address)| {
            let address = address.map(|address| address.to_string());
            (what, session.id.to_string(), address)
        })
        .collect()
}

#[test]
fn a_session_of_a_workspace_starts_and_ends_with_its_address_and_a_free_one_with_none() {
    let mut sessions = sessions(&[], &[]);
    adopt(&mut sessions);
    let there = workspace("komrade/fix-inbox");
    let mut said = Vec::new();
    let mut elsewhere = start("free", Place::Free, None);
    if let Request::Start(start) = &mut elsewhere {
        start.directory = "/git/elsewhere".into();
    }

    for request in [
        start("one", there.clone(), Some("claude")),
        // The name is taken, so it is another one.
        start("two", there, Some("claude")),
        elsewhere,
        Request::End {
            id: "one".into(),
            caller: Caller::Elsewhere,
            asked_by: AskedBy::Me,
        },
        end_all(),
        Request::Forget {
            ids: vec!["free".into()],
            asked_by: AskedBy::Me,
        },
    ] {
        let outputs = ask(&mut sessions, request);
        said.extend(answered_saying(&mut sessions, outputs).1);
    }

    let one = Some("claude@komrade/fix-inbox".to_owned());
    let two = Some("claude-2@komrade/fix-inbox".to_owned());
    assert_eq!(
        with_addresses(said),
        [
            ("started", "one".to_owned(), one.clone()),
            ("started", "two".to_owned(), two.clone()),
            ("started", "free".to_owned(), None),
            ("ended", "one".to_owned(), one),
            ("ended", "two".to_owned(), two),
            ("ended", "free".to_owned(), None),
        ]
    );
}

#[test]
fn a_session_starts_and_ends_as_whoever_asked_for_it() {
    let claude = AskedBy::Session {
        id: "a1b2c3d4".into(),
        address: Some(Box::new("claude@komrade/fix-inbox".parse().unwrap())),
    };
    let mut sessions = sessions(&[], &[]);
    adopt(&mut sessions);
    let as_asked_by = |mut request: Request, asker: &AskedBy| {
        match &mut request {
            Request::Start(start) => start.asked_by = asker.clone(),
            Request::End { asked_by, .. }
            | Request::Forget { asked_by, .. }
            | Request::EndAllOf { asked_by, .. } => *asked_by = asker.clone(),
            other => panic!("nothing starts or ends: {other:?}"),
        }
        request
    };
    let there = workspace("komrade/fix-inbox");
    let started = |id| start(id, there.clone(), None);
    let end = Request::End {
        id: "one".into(),
        caller: Caller::Elsewhere,
        asked_by: AskedBy::Me,
    };
    let forget = Request::Forget {
        ids: vec!["two".into()],
        asked_by: AskedBy::Me,
    };
    let mut said = Vec::new();

    for (request, asker) in [
        (started("one"), &claude),
        (started("two"), &AskedBy::Me),
        (started("three"), &AskedBy::Nobody),
        (end, &AskedBy::Me),
        (forget, &AskedBy::Nobody),
        (end_all(), &claude),
    ] {
        let outputs = ask(&mut sessions, as_asked_by(request, asker));
        for event in answered_saying(&mut sessions, outputs).1 {
            said.push(match event {
                SessionsEvent::SessionStarted {
                    session, asked_by, ..
                } => ("started", session.id.to_string(), asked_by),
                SessionsEvent::SessionEnded {
                    session, asked_by, ..
                } => ("ended", session.id.to_string(), asked_by),
                other => panic!("nothing else happened: {other:?}"),
            });
        }
    }

    let by = |what, id: &str, asker: &AskedBy| (what, id.to_owned(), asker.clone());
    assert_eq!(
        said,
        [
            by("started", "one", &claude),
            by("started", "two", &AskedBy::Me),
            by("started", "three", &AskedBy::Nobody),
            by("ended", "one", &AskedBy::Me),
            by("ended", "two", &AskedBy::Nobody),
            by("ended", "three", &claude),
        ]
    );
}

#[test]
fn no_session_of_a_workspace_ends_while_one_of_them_is_held_back_and_another_ones_does_not_count() {
    let holding = |id: &str| {
        let Request::EndAllOf {
            workspace, going, ..
        } = end_all()
        else {
            unreachable!("it ends all of a workspace");
        };
        let held_back = [id.into()].into();
        let request = Request::EndAllOf {
            workspace,
            going,
            held_back,
            caller: Caller::Elsewhere,
            asked_by: AskedBy::Me,
        };
        ask(&mut two_of_the_workspace(), request)
    };

    // The answer is all there is: no `End` and no `Remove`.
    let of_it = holding("two");
    let [
        Output::Answer {
            answer: Answer::EndedAll(Err(EndAllError::HeldBack { sessions })),
            ..
        },
    ] = of_it.as_slice()
    else {
        panic!("something ends: {of_it:?}");
    };
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].id.as_str(), "two");
    let of_another = holding("other");
    assert!(
        matches!(of_another.as_slice(), [Output::End { .. }]),
        "{of_another:?}"
    );
}

#[test]
fn the_session_i_am_in_ends_after_the_others_of_its_workspace_and_sends_me_to_the_lobby_first() {
    let ends = |caller_in: &str| {
        let mut sessions = two_of_the_workspace();
        let Request::EndAllOf {
            workspace, going, ..
        } = end_all()
        else {
            unreachable!("it ends all of a workspace");
        };
        let caller = Caller::InSession {
            terminal: terminal(caller_in),
            lobby: Lobby {
                command: "komrade session pick".to_owned(),
                cwd: "/home/me".into(),
            },
            now: now().fixed_offset(),
        };
        let mut outputs = ask(
            &mut sessions,
            Request::EndAllOf {
                workspace,
                going,
                held_back: BTreeSet::new(),
                caller,
                asked_by: AskedBy::Me,
            },
        );
        let mut done = Vec::new();
        loop {
            let mut next = None;
            for output in outputs {
                match output {
                    Output::EnterLobby(enter) => done.push(format!("lobby from {}", enter.from)),
                    Output::End { ticket, name } => {
                        done.push(format!("end {name}"));
                        let result = Ok(());
                        next = Some(Input::Ended { ticket, result });
                    }
                    Output::Remove { ticket, .. } => {
                        let result = Ok(());
                        next = Some(Input::Removed { ticket, result });
                    }
                    Output::Event(_) => {}
                    Output::Answer { .. } => return done,
                    other => panic!("nothing else is done: {other:?}"),
                }
            }
            outputs = sessions.handle(next.expect("it goes on until it is answered"), now());
        }
    };

    assert_eq!(
        ends("fix-inbox"),
        [
            "end komrade/fix-inbox/claude",
            "lobby from fix-inbox",
            "end fix-inbox",
        ]
    );
    // It goes on, and so do its clients.
    assert_eq!(
        ends("Scratch"),
        ["end fix-inbox", "end komrade/fix-inbox/claude"]
    );
}

#[test]
fn a_terminal_that_does_not_end_keeps_its_session_and_those_after_it() {
    let mut sessions = two_of_the_workspace();

    let ending = ask(&mut sessions, end_all());
    let outputs = sessions.handle(
        Input::Ended {
            ticket: TICKET,
            result: Err(EndTerminalError {
                name: terminal("fix-inbox"),
                reason: "tmux did not answer".to_owned(),
            }),
        },
        now(),
    );

    assert!(matches!(ending.as_slice(), [Output::End { .. }]));
    assert_eq!(
        outputs,
        [Output::Answer {
            ticket: TICKET,
            answer: Answer::EndedAll(Err(EndAllError::TerminalLeft {
                name: terminal("fix-inbox"),
                reason: "tmux did not answer".to_owned(),
            })),
        }]
    );
    assert_eq!(ids(&sessions), ["one", "two", "other"]);
}

#[test]
fn a_refusal_says_whether_a_session_may_have_ended_before_it() {
    let reason = || "tmux failed".to_owned();
    for (error, ended_nothing) in [
        (EndAllError::OthersInside { sessions: vec![] }, true),
        (EndAllError::HeldBack { sessions: vec![] }, true),
        (EndAllError::TerminalsNotListed { reason: reason() }, true),
        (
            EndAllError::TerminalLeft {
                name: terminal("fix-inbox"),
                reason: reason(),
            },
            false,
        ),
        (
            EndAllError::NotForgotten {
                id: ID.into(),
                reason: reason(),
            },
            false,
        ),
    ] {
        assert_eq!(error.ended_nothing(), ended_nothing, "{error:?}");
    }
}

#[test]
fn no_session_of_a_workspace_ends_when_the_terminals_cannot_be_listed() {
    let mut sessions = two_of_the_workspace();
    let live = LiveTerminals::NotListed {
        reason: "tmux failed".to_owned(),
    };
    let sight = Sight {
        live,
        ..Sight::default()
    };
    sessions.handle(Input::Seen { sight }, now());

    let outputs = ask(&mut sessions, end_all());

    assert_eq!(
        outputs,
        [Output::Answer {
            ticket: TICKET,
            answer: Answer::EndedAll(Err(EndAllError::TerminalsNotListed {
                reason: "tmux failed".to_owned(),
            })),
        }]
    );
}

#[test]
fn the_place_of_an_adopted_session_is_kept_and_its_worktree_stays_with_the_workspace() {
    let running = session(ID, "fix-inbox");
    let mut sessions = sessions(std::slice::from_ref(&running), &[("fix-inbox", WORKTREE)]);
    let took_along = running.takes_worktree_along();
    adopt(&mut sessions);

    let outputs = ask(&mut sessions, Request::KeepPlaces);
    let answer = answered(&mut sessions, outputs.clone());
    let again = ask(&mut sessions, Request::KeepPlaces);

    let kept = Session {
        place: workspace("komrade/fix-inbox"),
        ..running
    };
    assert_eq!(
        outputs,
        [Output::SavePlace {
            ticket: TICKET,
            id: kept.id.clone(),
            place: kept.place.clone(),
            renamed: None,
        }]
    );
    assert_eq!(answer, Answer::PlacesKept(Ok(())));
    assert!(took_along);
    assert!(!kept.takes_worktree_along());
    assert_eq!(
        sessions.guests_in(std::path::Path::new(WORKTREE)),
        [&kept],
        "the worktree is not removed under it"
    );
    assert!(
        matches!(again.as_slice(), [Output::Answer { .. }]),
        "nothing is kept twice: {again:?}"
    );
}

#[test]
fn no_session_of_a_workspace_ends_while_one_with_a_worktree_of_its_own_is_nested_in_it() {
    let nested = Session {
        path: PathBuf::from(WORKTREE).join(".claude/worktrees/spike"),
        ..session("nested", "spike")
    };
    let of_the_workspace = session(ID, "fix-inbox");
    let mut sessions = sessions(&[of_the_workspace, nested.clone()], &[]);
    adopt(&mut sessions);

    // Its terminal is down, and it can be opened again only while its directory is there.
    let outputs = ask(&mut sessions, end_all());

    let error = EndAllError::OthersInside {
        sessions: vec![nested],
    };
    assert_eq!(
        error.to_string(),
        "sessions that are not part of the workspace would lose their directory with it, so end them first: \
         `spike` in `/git/komrade/fix-inbox/.claude/worktrees/spike`"
    );
    // The answer is all there is: no `End` and no `Remove`.
    assert_eq!(
        outputs,
        [Output::Answer {
            ticket: TICKET,
            answer: Answer::EndedAll(Err(error)),
        }]
    );
    assert_eq!(ids(&sessions), [ID, "nested"]);
}

#[test]
fn a_place_that_is_not_kept_keeps_no_other_from_it_and_is_tried_again() {
    let one = session("one", "fix-inbox");
    let two = session("two", "fix-inbox-2");
    let mut sessions = sessions(&[one.clone(), two.clone()], &[]);
    adopt(&mut sessions);
    let kept = |session: Session| Session {
        place: workspace("komrade/fix-inbox"),
        ..session
    };
    let saves = |session: &Session| Output::SavePlace {
        ticket: TICKET,
        id: session.id.clone(),
        place: workspace("komrade/fix-inbox"),
        renamed: None,
    };

    let first = ask(&mut sessions, Request::KeepPlaces);
    let second = sessions.handle(
        Input::Saved {
            ticket: TICKET,
            result: Err(SessionStoreError {
                reason: "the disk is full".to_owned(),
            }),
        },
        now(),
    );
    let removed_by_the_daemon = sessions.takes_worktree_along(&one);
    let answer = sessions.handle(
        Input::Saved {
            ticket: TICKET,
            result: Ok(()),
        },
        now(),
    );
    let again = ask(&mut sessions, Request::KeepPlaces);

    assert_eq!(first, [saves(&one)]);
    assert_eq!(second, [saves(&two)]);
    assert!(one.takes_worktree_along(), "its record says nothing of it");
    assert!(!removed_by_the_daemon, "what was stated does");
    assert_eq!(
        answer,
        [
            Output::Event(SessionsEvent::SessionsPlaced {
                ids: vec![one.id.clone(), two.id.clone()],
            }),
            Output::Answer {
                ticket: TICKET,
                answer: Answer::PlacesKept(Err(KeepPlacesError::NotSaved {
                    sessions: vec![PlaceNotKept {
                        session: kept(one.clone()),
                        reason: "the disk is full".to_owned(),
                    }],
                })),
            }
        ],
        "both have another address, also the one that is not kept"
    );
    assert_eq!(again, [saves(&one)]);
}

#[test]
fn a_session_with_a_worktree_of_its_own_that_stays_holds_up_no_workspace() {
    // Below the directory of the workspace, and in none of the worktrees that go.
    let beside = Session {
        path: PathBuf::from(WORKTREE).join("spike"),
        ..session("beside", "spike")
    };
    let mut sessions = sessions(std::slice::from_ref(&beside), &[]);
    adopt(&mut sessions);
    let Request::EndAllOf { workspace, .. } = end_all() else {
        unreachable!("it ends all of a workspace");
    };
    let going = vec![PathBuf::from(WORKTREE).join("platform")];

    let outputs = ask(
        &mut sessions,
        Request::EndAllOf {
            workspace,
            going,
            held_back: BTreeSet::new(),
            caller: Caller::Elsewhere,
            asked_by: AskedBy::Me,
        },
    );

    assert_eq!(
        outputs,
        [Output::Answer {
            ticket: TICKET,
            answer: Answer::EndedAll(Ok(Vec::new())),
        }]
    );
}

#[test]
fn a_session_that_does_not_run_and_whose_directory_cannot_be_reached_holds_up_no_removal() {
    let nested = Session {
        path: PathBuf::from(WORKTREE).join("notes"),
        branch: String::new(),
        ..session("nested", "notes")
    };
    let of_the_workspace = session(ID, "fix-inbox");
    let records = [of_the_workspace, nested.clone()];
    let seen = |live: LiveTerminals| {
        let mut sessions = sessions(&records, &[]);
        sessions.handle(
            Input::PlacesStated {
                places: BTreeMap::from([
                    (PathBuf::from(WORKTREE), workspace("komrade/fix-inbox")),
                    (nested.path.clone(), Place::Free),
                ]),
            },
            now(),
        );
        let sight = Sight {
            live,
            unreachable: [(nested.path.clone(), "no disk".to_owned())].into(),
            ..Sight::default()
        };
        sessions.handle(Input::Seen { sight }, now());
        sessions
    };
    let running = [(terminal("notes"), LiveTerminal::started_in(&nested.path))];
    let mut down = seen(LiveTerminals::default());
    let mut live = seen(LiveTerminals::Listed(running.into()));
    let guests = |sessions: &Sessions| {
        let guests = sessions.guests_in(std::path::Path::new(WORKTREE));
        guests.iter().any(|guest| guest.id == nested.id)
    };

    assert!(!guests(&down));
    assert!(guests(&live));
    let is_refused = |outputs: &[Output]| {
        matches!(
            outputs,
            [Output::Answer {
                answer: Answer::EndedAll(Err(EndAllError::OthersInside { .. })),
                ..
            }]
        )
    };
    assert!(!is_refused(&ask(&mut down, end_all())));
    assert!(is_refused(&ask(&mut live, end_all())));
}

/// The address of the session `id`, as text.
fn address_of(sessions: &Sessions, id: &str) -> Option<String> {
    let mut records = sessions.records().iter();
    let session = records.find(|it| it.id.as_str() == id).unwrap();
    sessions.address_of(session).map(|it| it.to_string())
}

#[test]
fn a_session_that_came_along_when_its_worktree_was_adopted_has_an_address_while_its_terminal_runs()
{
    let came_along = session(ID, "by-hand");
    let mut sessions = sessions(&[came_along], &[("by-hand", WORKTREE)]);
    assert_eq!(address_of(&sessions, ID), None, "it is in no workspace");

    adopt(&mut sessions);

    let address = address_of(&sessions, ID);
    assert_eq!(address.as_deref(), Some("by-hand@komrade/fix-inbox"));
}

#[test]
fn a_session_whose_terminal_has_a_name_that_no_address_can_hold_has_none_until_it_is_given_one() {
    let mut named = session(ID, "Fix_Inbox");
    let sessions_of = |record: &Session| {
        let mut sessions = sessions(std::slice::from_ref(record), &[]);
        adopt(&mut sessions);
        address_of(&sessions, ID)
    };
    assert_eq!(sessions_of(&named), None);

    named.name = Some(name("claude"));
    let address = sessions_of(&named);
    assert_eq!(address.as_deref(), Some("claude@komrade/fix-inbox"));
}

#[test]
fn a_session_that_comes_into_a_workspace_gets_a_free_name_when_its_own_is_taken_there() {
    let claude = |id: &str, place: Place, terminal: &str| Session {
        name: Some(name("claude")),
        place,
        ..session(id, terminal)
    };
    let place = workspace("komrade/fix-inbox");
    let there = claude("there", place.clone(), "komrade/fix-inbox/claude");
    // Two were started while the daemon had no places: free sessions, each with that name.
    let one = claude("one", Place::Free, "claude");
    let two = claude("two", Place::Free, "claude-2");
    let mut sessions = sessions(&[there, one, two], &[("claude", WORKTREE)]);
    adopt(&mut sessions);
    let addresses = |sessions: &Sessions| {
        ["there", "one", "two"].map(|id| address_of(sessions, id).unwrap_or_default())
    };
    assert_eq!(addresses(&sessions), ["claude@komrade/fix-inbox", "", ""]);

    let outputs = ask(&mut sessions, Request::KeepPlaces);
    let first = outputs.clone();
    let answer = answered(&mut sessions, outputs);

    assert_eq!(
        first,
        [Output::SavePlace {
            ticket: TICKET,
            id: "one".into(),
            place,
            renamed: Some(name("claude-2")),
        }]
    );
    assert_eq!(answer, Answer::PlacesKept(Ok(())));
    assert_eq!(
        addresses(&sessions),
        [
            "claude@komrade/fix-inbox",
            "claude-2@komrade/fix-inbox",
            "claude-3@komrade/fix-inbox"
        ]
    );
    let again = ask(&mut sessions, Request::KeepPlaces);
    assert!(
        matches!(again.as_slice(), [Output::Answer { .. }]),
        "nothing is renamed twice: {again:?}"
    );
}

#[test]
fn a_session_that_comes_into_a_workspace_keeps_a_name_that_is_free_there() {
    let coming = Session {
        name: Some(name("claude")),
        ..session(ID, "claude")
    };
    let mut sessions = sessions(&[coming], &[("claude", WORKTREE)]);
    adopt(&mut sessions);

    let outputs = ask(&mut sessions, Request::KeepPlaces);
    answered(&mut sessions, outputs);

    let address = address_of(&sessions, ID);
    assert_eq!(address.as_deref(), Some("claude@komrade/fix-inbox"));
}

#[test]
fn no_two_sessions_have_one_address() {
    let mut given = session("other", "komrade/fix-inbox/by-hand");
    given.name = Some(name("by-hand"));
    let mut both = sessions(&[session(ID, "by-hand"), given], &[]);
    adopt(&mut both);
    assert_eq!(address_of(&both, ID), None);
    let address = address_of(&both, "other");
    assert_eq!(address.as_deref(), Some("by-hand@komrade/fix-inbox"));

    // Nor is another one given the name of one that came along.
    let mut second = session("other", "komrade/fix-inbox/claude");
    second.name = Some(name("claude"));
    let mut both = sessions(&[session(ID, "by-hand"), second], &[]);
    adopt(&mut both);
    let rename = Request::Rename {
        id: "other".into(),
        name: name("by-hand"),
    };
    let outputs = ask(&mut both, rename);
    assert!(
        matches!(
            &outputs[..],
            [Output::Answer {
                answer: Answer::Renamed(Err(RenameSessionError::NameTaken { .. })),
                ..
            }]
        ),
        "{outputs:?}"
    );
}

#[test]
fn the_main_session_of_a_workspace_is_the_first_one_that_an_agent_ran_in() {
    let at = |id: &str, started: i64, agent: Option<&str>| Session {
        name: Some(name(id)),
        place: workspace("komrade/fix-inbox"),
        created_at: DateTime::from_timestamp(started, 0).unwrap(),
        conversation: agent.map(|id| Conversation {
            cli: AgentCli::Claude,
            id: ConversationId::new(id).unwrap(),
        }),
        ..session(id, &format!("komrade/fix-inbox/{id}"))
    };
    let shell = at("shell", 1, None);
    let first = at("claude", 2, Some("5d1f0a6e-0000-4000-8000-000000000001"));
    let second = at("claude-2", 3, Some("5d1f0a6e-0000-4000-8000-000000000002"));
    let free = Session {
        place: Place::Free,
        path: "/tmp".into(),
        ..at("free", 0, Some("5d1f0a6e-0000-4000-8000-000000000003"))
    };
    let main = |records: &[&Session]| {
        let records: Vec<_> = records.iter().map(|it| (*it).clone()).collect();
        let mut kept: BTreeSet<_> = records.iter().map(|it| it.id.clone()).collect();
        kept.insert("damaged".into());
        let addresses = sessions(&records, &[]).addresses(kept);
        assert_eq!(addresses.of.len(), records.len(), "each one is listed");
        assert_eq!(addresses.not_read, ["damaged".into()].into());
        let mains = addresses.mains.into_iter();
        mains
            .map(|(workspace, id)| format!("{id} in {workspace}"))
            .collect::<Vec<_>>()
    };

    assert_eq!(
        main(&[&second, &free, &first, &shell]),
        ["claude in komrade/fix-inbox"]
    );
    assert_eq!(main(&[&second, &shell]), ["claude-2 in komrade/fix-inbox"]);
    assert!(main(&[&shell, &free]).is_empty());
}

/// The session `id` of `komrade/fix-inbox`, which started that many minutes after [`now`].
fn in_fix_inbox(id: &str, started: i64) -> Session {
    Session {
        name: Some(name(id)),
        place: workspace("komrade/fix-inbox"),
        created_at: now() + TimeDelta::minutes(started),
        ..session(id, &format!("komrade/fix-inbox/{id}"))
    }
}

fn main_of(records: &[Session]) -> Option<String> {
    let addresses = sessions(records, &[]).addresses(BTreeSet::new());
    addresses
        .mains
        .into_values()
        .next()
        .map(|id| id.to_string())
}

/// What `request` comes to at `at`: the record that is kept, when one is, and the answer.
fn carried_out(
    records: &[Session],
    request: Request,
    at: DateTime<Utc>,
) -> (Option<Session>, Vec<Output>) {
    let mut sessions = sessions(records, &[]);
    let ticket = Ticket(1);
    let outputs = sessions.handle(Input::Asked { ticket, request }, at);
    let [Output::Save { session, .. }] = &outputs[..] else {
        return (None, outputs);
    };
    let session = session.clone();
    let result = Ok(());
    let outputs = sessions.handle(Input::Saved { ticket, result }, at);
    (Some(session), outputs)
}

#[test]
fn an_older_shell_that_begins_its_first_agent_does_not_take_the_mail_of_its_workspace() {
    let begins = |session: &Session, conversation: &str, minutes| {
        let request = Request::KeepConversation {
            id: session.id.clone(),
            conversation: Conversation {
                cli: AgentCli::Claude,
                id: ConversationId::new(conversation).unwrap(),
            },
        };
        let at = now() + TimeDelta::minutes(minutes);
        carried_out(std::slice::from_ref(session), request, at)
            .0
            .unwrap()
    };
    let (older, newer) = (in_fix_inbox("older", 0), in_fix_inbox("newer", 1));

    let newer = begins(&newer, "5d1f0a6e-0000-4000-8000-000000000001", 2);
    let older = begins(&older, "5d1f0a6e-0000-4000-8000-000000000002", 3);
    let both = [older.clone(), newer.clone()];
    assert_eq!(main_of(&both), Some("newer".to_owned()));

    let another = begins(&newer, "5d1f0a6e-0000-4000-8000-000000000003", 4);
    assert_eq!(
        another.first_agent_at, newer.first_agent_at,
        "the first one"
    );
    // A record that does not say when: its start stands in, also once another agent runs.
    let from_before = Session {
        first_agent_at: None,
        ..newer
    };
    let again = begins(&from_before, "5d1f0a6e-0000-4000-8000-000000000004", 9);
    assert_eq!(again.first_agent_at, Some(from_before.created_at));
}

#[test]
fn the_session_that_i_named_last_is_the_main_one_also_without_an_agent() {
    let names = |records: &[Session], id: &str, at| {
        let request = Request::SetMain { id: id.into() };
        carried_out(records, request, at)
    };
    let with_an_agent = Session {
        first_agent_at: Some(now()),
        ..in_fix_inbox("claude", 0)
    };
    let mut records = [
        with_an_agent,
        in_fix_inbox("one", 1),
        in_fix_inbox("two", 2),
    ];
    assert_eq!(main_of(&records), Some("claude".to_owned()));

    let (one, outputs) = names(&records, "one", now());
    records[1] = one.unwrap();
    assert_eq!(main_of(&records), Some("one".to_owned()));
    let named = SessionsEvent::MainSessionNamed {
        session: records[1].clone(),
        address: "one@komrade/fix-inbox".parse().unwrap(),
    };
    assert_eq!(outputs[0], Output::Event(named));

    // The clock was set back meanwhile.
    let (two, _) = names(&records, "two", now() - TimeDelta::hours(1));
    records[2] = two.unwrap();
    assert_eq!(main_of(&records), Some("two".to_owned()));

    assert_eq!(main_of(&records[..2]), Some("one".to_owned()), "two ended");
    assert_eq!(main_of(&records[..1]), Some("claude".to_owned()));
}

#[test]
fn a_session_that_is_not_there_or_in_no_workspace_is_not_named() {
    let free = Session {
        place: Place::Free,
        path: "/tmp".into(),
        ..in_fix_inbox("free", 0)
    };
    for (id, refused) in [
        (
            "free",
            SetMainSessionError::InNoWorkspace { id: "free".into() },
        ),
        (
            "gone",
            SetMainSessionError::UnknownSession { id: "gone".into() },
        ),
    ] {
        let request = Request::SetMain { id: id.into() };
        let (kept, outputs) = carried_out(std::slice::from_ref(&free), request, now());
        assert_eq!(kept, None);
        let answer = Answer::MainNamed(Err(refused));
        assert_eq!(
            outputs,
            [Output::Answer {
                ticket: Ticket(1),
                answer
            }]
        );
    }
}

#[test]
fn naming_the_last_one_again_wins_over_one_whose_record_could_not_be_read_then() {
    let names = |records: &[Session], id: &str, minutes| {
        let request = Request::SetMain { id: id.into() };
        let at = now() + TimeDelta::minutes(minutes);
        carried_out(records, request, at).0.unwrap()
    };
    let (one, two) = (in_fix_inbox("one", 0), in_fix_inbox("two", 0));
    let one = names(&[one, two.clone()], "one", 1);
    let two = names(&[one.clone(), two], "two", 2);

    let again = names(std::slice::from_ref(&one), "one", 3);

    assert_eq!(main_of(&[again, two]), Some("one".to_owned()));
}

#[test]
fn the_first_agent_stays_the_first_one_when_the_clock_is_set_back() {
    let first = Session {
        first_agent_at: Some(now()),
        ..in_fix_inbox("first", 0)
    };
    let request = Request::KeepConversation {
        id: "later".into(),
        conversation: Conversation {
            cli: AgentCli::Claude,
            id: ConversationId::new("5d1f0a6e-0000-4000-8000-000000000001").unwrap(),
        },
    };
    let records = [first.clone(), in_fix_inbox("later", 0)];

    let later = carried_out(&records, request, now() - TimeDelta::hours(1));

    let both = [first, later.0.unwrap()];
    assert_eq!(main_of(&both), Some("first".to_owned()));
}
