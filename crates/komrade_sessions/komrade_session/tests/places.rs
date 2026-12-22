//! Where a session lives and what it is called there, driven by plain calls.

use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, WorkspaceAddress};
use komrade_session::{
    Answer, Called, FoundTerminal, Input, LiveTerminals, Output, Place, RenameSessionError,
    RenameTerminalError, Request, Runs, Session, SessionName, SessionStoreError, Sessions, Show,
    Sight, StartSession, StartTerminal, TerminalName, TerminalState, Ticket,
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
                        .map(|(name, directory)| (terminal(name), PathBuf::from(directory)))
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
    let mut outputs = outputs;
    loop {
        let input = outputs
            .drain(..)
            .find_map(|output| match output {
                Output::Answer { answer, .. } => Some(Err(answer)),
                Output::Save { ticket, .. } => Some(Ok(Input::Saved {
                    ticket,
                    result: Ok(()),
                })),
                Output::Start { ticket, .. } => Some(Ok(Input::Started {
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
            Err(answer) => return answer,
        }
    }
}

fn start(id: &str, place: Place, called: Option<&str>) -> Request {
    Request::Start(StartSession {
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
        show: None,
    })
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
        ..session("below", "crates")
    };
    let beside = Session {
        path: PathBuf::from("/git/komrade/fix-inbox-2"),
        ..session("beside", "fix-inbox-2")
    };
    let mut sessions = sessions(&[session(ID, "fix-inbox"), below, beside], &[]);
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
            how: Show::Switch,
        },
    );

    assert_eq!(sessions.name_of(&running), "fix-inbox");
    assert_eq!(
        outputs,
        [Output::Show {
            ticket: TICKET,
            name: terminal("fix-inbox"),
            how: Show::Switch,
        }]
    );
}

#[test]
fn an_adopted_session_gets_the_name_of_its_place_when_its_terminal_is_started_again() {
    let mut sessions = sessions(&[session(ID, "fix-inbox")], &[]);
    adopt(&mut sessions);

    let outputs = ask(
        &mut sessions,
        Request::Open {
            query: ID.to_owned(),
            how: Show::Switch,
        },
    );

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
fn a_terminal_that_i_started_in_a_workspace_is_found_there_and_no_other() {
    let mut sessions = sessions(
        &[session(ID, "fix-inbox")],
        &[
            ("fix-inbox", WORKTREE),
            ("Scratch", WORKTREE),
            ("elsewhere", "/home/me"),
            ("komrade-lobby", WORKTREE),
        ],
    );
    assert_eq!(sessions.found(), Some(Vec::new()));

    adopt(&mut sessions);

    assert_eq!(
        sessions.found(),
        Some(vec![FoundTerminal {
            terminal: terminal("Scratch"),
            directory: PathBuf::from(WORKTREE),
            place: workspace("komrade/fix-inbox"),
        }])
    );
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
                gone: Default::default(),
                resolved: Default::default(),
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
            result: Err(RenameTerminalError {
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
