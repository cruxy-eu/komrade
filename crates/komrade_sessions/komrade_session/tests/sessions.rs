//! The sessions as a state machine, driven by plain calls.

use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::{DateTime, FixedOffset, Utc};
use komrade_agents::{AgentCli, ConversationId};
use komrade_session::{
    Answer, AskedBy, Bulletin, Called, Caller, Conversation, EndSessionError, EndShellsError,
    EnterLobby, FindSessionError, ForgetSessionsError, Input, KeepConversationError, LiveTerminal,
    LiveTerminals, Lobby, OpenSessionError, OpenShellError, OpenTerminalError, Opened, OpenedShell,
    Output, RefusedRequest, Request, Runs, SeatError, SeatName, Session, SessionStoreError,
    Sessions, SessionsEvent, Show, Sight, StartSession, StartSessionError, StartTerminal,
    StartTerminalError, StartedBy, TerminalName, TerminalState, Ticket,
};

const TICKET: Ticket = Ticket(1);

fn at(moment: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(moment).unwrap().to_utc()
}

fn now() -> DateTime<Utc> {
    at("2026-12-11T09:15:00+01:00")
}

fn session(id: &str, dir: &str) -> Session {
    Session::builder()
        .id(id)
        .path(format!("/work/{dir}"))
        .branch(format!("feat/{dir}"))
        .prompt(format!("work on {dir}"))
        .created_at(at("2026-12-10T12:00:00+01:00"))
        .build()
}

fn name(name: &str) -> TerminalName {
    TerminalName::new(name)
}

/// Sessions that hold `records`, and see the terminals `live` alive and the directories `gone` gone.
fn sessions(records: &[Session], live: &[&str], gone: &[&str]) -> Sessions {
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
                        .map(|live| (name(live), LiveTerminal::started_in("/elsewhere")))
                        .collect(),
                ),
                gone: gone.iter().map(PathBuf::from).collect(),
                ..Sight::default()
            },
        },
        now(),
    );
    sessions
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

fn saved(sessions: &mut Sessions) -> Vec<Output> {
    sessions.handle(
        Input::Saved {
            ticket: TICKET,
            result: Ok(()),
        },
        now(),
    )
}

fn removed(sessions: &mut Sessions) -> Vec<Output> {
    sessions.handle(
        Input::Removed {
            ticket: TICKET,
            result: Ok(()),
        },
        now(),
    )
}

fn started(sessions: &mut Sessions) -> Vec<Output> {
    sessions.handle(
        Input::Started {
            ticket: TICKET,
            result: Ok(()),
        },
        now(),
    )
}

fn shown(sessions: &mut Sessions) -> Vec<Output> {
    sessions.handle(
        Input::Shown {
            ticket: TICKET,
            result: Ok(()),
        },
        now(),
    )
}

fn ended(sessions: &mut Sessions) -> Vec<Output> {
    sessions.handle(
        Input::Ended {
            ticket: TICKET,
            result: Ok(()),
        },
        now(),
    )
}

fn not_ended(sessions: &mut Sessions, terminal: &str) -> Vec<Output> {
    sessions.handle(
        Input::Ended {
            ticket: TICKET,
            result: Err(komrade_session::EndTerminalError {
                name: name(terminal),
                reason: "tmux did not answer".to_owned(),
            }),
        },
        now(),
    )
}

fn answer(answer: Answer) -> Output {
    Output::Answer {
        ticket: TICKET,
        answer,
    }
}

fn open(query: &str, how: Show) -> Request {
    Request::Open {
        query: query.to_owned(),
        how,
    }
}

#[test]
fn opening_a_live_session_shows_its_terminal() {
    let fix = session("abc123", "fix-login");
    let mut sessions = sessions(std::slice::from_ref(&fix), &["fix-login"], &[]);

    assert_eq!(
        ask(&mut sessions, open("fix-login", Show::LastUsed)),
        [Output::Show {
            ticket: TICKET,
            name: name("fix-login"),
            how: Show::LastUsed,
        }]
    );
    assert_eq!(
        shown(&mut sessions),
        [answer(Answer::Opened(Ok(Opened::Shown { session: fix })))]
    );
}

#[test]
fn opening_a_session_that_is_down_starts_its_terminal_again_keeps_its_name_and_shows_it() {
    let fix = session("abc123", "fix-login");
    let mut sessions = sessions(std::slice::from_ref(&fix), &[], &[]);
    let restarted = Session {
        terminal: Some(name("fix-login")),
        ..fix
    };

    assert_eq!(
        ask(&mut sessions, open("abc", Show::Here)),
        [Output::Start {
            ticket: TICKET,
            start: StartTerminal {
                name: name("fix-login"),
                directory: PathBuf::from("/work/fix-login"),
                runs: Runs::Shell,
            },
        }]
    );
    assert_eq!(
        started(&mut sessions),
        [Output::Save {
            ticket: TICKET,
            session: restarted.clone(),
        }]
    );
    assert_eq!(
        saved(&mut sessions),
        [Output::Show {
            ticket: TICKET,
            name: name("fix-login"),
            how: Show::Here,
        }]
    );
    assert_eq!(
        shown(&mut sessions),
        [answer(Answer::Opened(Ok(Opened::Restarted {
            session: restarted.clone(),
        })))]
    );
    assert_eq!(sessions.state_of(&restarted), TerminalState::Live);
}

fn open_by_id(id: &str, show: Option<Show>) -> Request {
    Request::OpenSession {
        id: id.into(),
        show,
        first: None,
    }
}

#[test]
fn a_session_that_is_down_is_started_again_and_shown_to_nobody_when_nobody_asks_to_see_it() {
    let fix = session("abc123", "fix-login");
    let restarted = Session {
        terminal: Some(name("fix-login")),
        ..fix.clone()
    };
    let mut sessions = sessions(&[fix], &[], &[]);

    assert_eq!(
        ask(&mut sessions, open_by_id("abc123", None)),
        [Output::Start {
            ticket: TICKET,
            start: StartTerminal {
                name: name("fix-login"),
                directory: PathBuf::from("/work/fix-login"),
                runs: Runs::Shell,
            },
        }]
    );
    assert_eq!(
        started(&mut sessions),
        [Output::Save {
            ticket: TICKET,
            session: restarted.clone(),
        }]
    );
    assert_eq!(
        saved(&mut sessions),
        [answer(Answer::Opened(Ok(Opened::Restarted {
            session: restarted,
        })))]
    );
}

#[test]
fn a_terminal_that_starts_runs_what_is_to_run_first() {
    let first = || Some("npm run dev".to_owned());
    let again = Request::OpenSession {
        id: "abc123".into(),
        show: None,
        first: first(),
    };
    let new = Request::Start(Box::new(StartSession {
        first: first(),
        ..start("/other/new")
    }));
    for request in [again, new] {
        let mut sessions = sessions(&[session("abc123", "fix-login")], &[], &[]);

        let mut outputs = ask(&mut sessions, request);
        if let [Output::Save { .. }] = outputs[..] {
            outputs = saved(&mut sessions);
        }

        let [Output::Start { start, .. }] = &outputs[..] else {
            panic!("its terminal starts: {outputs:?}");
        };
        let line = "npm run dev".to_owned();
        assert_eq!(start.runs, Runs::ShellAfter { line });
    }
}

#[test]
fn a_session_that_is_live_has_nothing_left_to_start() {
    let fix = session("abc123", "fix-login");
    let mut sessions = sessions(std::slice::from_ref(&fix), &["fix-login"], &[]);

    assert_eq!(
        ask(&mut sessions, open_by_id("abc123", None)),
        [answer(Answer::Opened(Ok(Opened::Shown { session: fix })))]
    );
}

#[test]
fn a_session_is_opened_by_its_whole_id_alone_in_the_client_that_is_named() {
    let fix = session("abc123", "fix-login");
    let mut sessions = sessions(&[fix], &["fix-login"], &[]);
    let how = Show::At {
        seat: SeatName::new("/dev/ttys004"),
    };

    for query in ["abc", "fix-login"] {
        assert_eq!(
            ask(&mut sessions, open_by_id(query, Some(how.clone()))),
            [answer(Answer::Opened(Err(OpenSessionError::Unmatched {
                error: FindSessionError::NotFound {
                    query: query.to_owned(),
                },
            })))]
        );
    }
    assert_eq!(
        ask(&mut sessions, open_by_id("abc123", Some(how.clone()))),
        [Output::Show {
            ticket: TICKET,
            name: name("fix-login"),
            how,
        }]
    );
}

fn open_terminal(terminal: &str) -> Request {
    Request::OpenTerminal {
        name: name(terminal),
        how: Show::LastUsed,
    }
}

#[test]
fn a_terminal_that_no_session_has_is_shown() {
    let mut sessions = sessions(&[], &["notes"], &[]);

    assert_eq!(
        ask(&mut sessions, open_terminal("notes")),
        [Output::Show {
            ticket: TICKET,
            name: name("notes"),
            how: Show::LastUsed,
        }]
    );
    assert_eq!(
        shown(&mut sessions),
        [answer(Answer::TerminalOpened(Ok(())))]
    );
}

#[test]
fn a_terminal_that_is_not_there_or_not_known_to_be_or_not_shown_says_so() {
    let mut sessions = sessions(&[], &["notes"], &[]);
    let refused = |error| [answer(Answer::TerminalOpened(Err(error)))];

    let not_there = ask(&mut sessions, open_terminal("gone"));
    ask(&mut sessions, open_terminal("notes"));
    let not_shown = sessions.handle(
        Input::Shown {
            ticket: TICKET,
            result: Err(SeatError::Failed {
                reason: "no client".to_owned(),
            }),
        },
        now(),
    );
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
    let not_known = ask(&mut sessions, open_terminal("notes"));

    assert_eq!(
        not_there,
        refused(OpenTerminalError::NotThere { name: name("gone") })
    );
    assert_eq!(
        not_shown,
        refused(OpenTerminalError::NotShown {
            name: name("notes"),
            reason: "no client".to_owned(),
        })
    );
    assert_eq!(
        not_known,
        refused(OpenTerminalError::TerminalsNotListed {
            name: name("notes"),
            reason: "tmux failed".to_owned(),
        })
    );
}

#[test]
fn a_session_whose_directory_is_gone_is_not_opened() {
    let fix = session("abc123", "fix-login");
    let mut sessions = sessions(std::slice::from_ref(&fix), &[], &["/work/fix-login"]);

    assert_eq!(
        ask(&mut sessions, open("fix-login", Show::LastUsed)),
        [answer(Answer::Opened(Err(OpenSessionError::Gone {
            id: fix.id,
            path: fix.path,
        })))]
    );
}

#[test]
fn a_query_that_matches_no_session_or_several_opens_none() {
    let records = [
        session("abc123", "fix-login"),
        session("abd456", "fix-logout"),
    ];
    let mut sessions = sessions(&records, &[], &[]);

    assert_eq!(
        ask(&mut sessions, open("nothing", Show::LastUsed)),
        [answer(Answer::Opened(Err(OpenSessionError::Unmatched {
            error: FindSessionError::NotFound {
                query: "nothing".to_owned()
            }
        })))]
    );
    let outputs = sessions.handle(
        Input::Asked {
            ticket: Ticket(2),
            request: open("ab", Show::LastUsed),
        },
        now(),
    );
    assert_eq!(
        outputs,
        [Output::Answer {
            ticket: Ticket(2),
            answer: Answer::Opened(Err(OpenSessionError::Unmatched {
                error: FindSessionError::Ambiguous {
                    query: "ab".to_owned(),
                    sessions: records.to_vec(),
                },
            })),
        }]
    );
}

#[test]
fn a_terminal_that_cannot_be_shown_says_how_it_was_to_be_shown() {
    let mut sessions = sessions(&[session("abc123", "fix-login")], &["fix-login"], &[]);
    ask(&mut sessions, open("fix-login", Show::Here));

    let outputs = sessions.handle(
        Input::Shown {
            ticket: TICKET,
            result: Err(SeatError::Failed {
                reason: "no client".to_owned(),
            }),
        },
        now(),
    );

    assert_eq!(
        outputs,
        [answer(Answer::Opened(Err(OpenSessionError::NotShown {
            name: name("fix-login"),
            how: Show::Here,
            reason: "no client".to_owned(),
        })))]
    );
}

fn start(directory: &str) -> StartSession {
    StartSession {
        id: "new123".into(),
        called: Called::AfterDirectory,
        directory: PathBuf::from(directory),
        branch: "feat/fix-login".to_owned(),
        prompt: "fix the login".to_owned(),
        source_path: Some(PathBuf::from("/work/main")),
        source_branch: Some("main".to_owned()),
        owner: None,
        first: None,
        show: Some(Show::LastUsed),
        asked_by: AskedBy::Me,
    }
}

#[test]
fn a_session_in_a_worktree_takes_no_terminal_of_one_that_is_down() {
    let down = session("old", "fix-login");
    let mut sessions = sessions(std::slice::from_ref(&down), &[], &[]);

    let outputs = ask(
        &mut sessions,
        Request::Start(Box::new(start("/other/fix-login"))),
    );

    let [Output::Save { session, .. }] = &outputs[..] else {
        panic!("{outputs:?}");
    };
    assert_eq!(session.terminal(), name("fix-login-2"));
    assert_eq!(down.terminal(), name("fix-login"));
}

#[test]
fn a_worktree_does_not_go_with_a_session_while_another_one_has_it_too() {
    // I removed the first worktree by hand, and a later session was given one in the same directory.
    let old = session("old", "fix-login");
    let new = Session {
        created_at: old.created_at + chrono::TimeDelta::days(1),
        terminal: Some(name("fix-login-2")),
        ..session("new", "fix-login")
    };
    // As it was made before the names of those that are down were taken: both have one terminal.
    let twin = Session {
        terminal: Some(old.terminal()),
        ..new.clone()
    };
    let twins = [old.clone(), twin.clone()];
    let twin_runs = sessions(&twins, &["fix-login"], &[]);
    let records = [old.clone(), new.clone()];
    let both_down = sessions(&records, &[], &[]);
    let new_runs = sessions(&records, &["fix-login-2"], &[]);
    let old_runs = sessions(&records, &["fix-login"], &[]);

    assert_eq!(new_runs.guests_of(&old), [&new]);
    assert_eq!(
        both_down.guests_of(&old),
        [&new],
        "it is the worktree of that one"
    );
    assert!(
        both_down.guests_of(&new).is_empty(),
        "nothing holds up the last one"
    );
    assert!(new_runs.guests_of(&new).is_empty());
    assert_eq!(old_runs.guests_of(&new), [&old]);
    assert!(
        twin_runs.guests_of(&twin).is_empty(),
        "what runs is its own"
    );
    assert_eq!(twin_runs.guests_of(&old), [&twin]);
}

#[test]
fn starting_a_session_keeps_it_starts_its_terminal_and_shows_it() {
    let mut sessions = sessions(&[], &["fix-login", "fix-login-2"], &[]);
    let kept = Session::builder()
        .id("new123")
        .path("/other/fix-login")
        .branch("feat/fix-login")
        .prompt("fix the login")
        .created_at(now())
        .source_path("/work/main")
        .source_branch("main")
        .terminal("fix-login-3")
        .build();

    assert_eq!(
        ask(
            &mut sessions,
            Request::Start(Box::new(start("/other/fix-login")))
        ),
        [Output::Save {
            ticket: TICKET,
            session: kept.clone(),
        }]
    );
    assert_eq!(
        saved(&mut sessions),
        [Output::Start {
            ticket: TICKET,
            start: StartTerminal {
                name: name("fix-login-3"),
                directory: PathBuf::from("/other/fix-login"),
                runs: Runs::Shell,
            },
        }]
    );
    assert_eq!(
        started(&mut sessions),
        [Output::Show {
            ticket: TICKET,
            name: name("fix-login-3"),
            how: Show::LastUsed,
        }]
    );
    assert_eq!(
        shown(&mut sessions),
        [
            Output::Event(SessionsEvent::SessionStarted {
                session: kept.clone(),
                address: None,
                asked_by: AskedBy::Me,
            }),
            answer(Answer::Started(Ok(kept.clone()))),
        ]
    );
    assert_eq!(sessions.records(), [kept]);
}

#[test]
fn a_session_whose_terminal_does_not_start_stays_kept_and_says_so() {
    let mut sessions = sessions(&[], &[], &[]);
    ask(
        &mut sessions,
        Request::Start(Box::new(start("/work/fix-login"))),
    );
    saved(&mut sessions);

    let outputs = sessions.handle(
        Input::Started {
            ticket: TICKET,
            result: Err(StartTerminalError::NotStarted {
                name: name("fix-login"),
                reason: "no server".to_owned(),
            }),
        },
        now(),
    );

    assert_eq!(
        outputs,
        [answer(Answer::Started(Err(
            StartSessionError::NotStarted {
                name: name("fix-login"),
                reason: "no server".to_owned(),
            }
        )))]
    );
    assert_eq!(sessions.records().len(), 1);
}

#[test]
fn a_session_whose_terminal_may_have_started_stays_kept_and_says_that_it_is_not_known() {
    let mut sessions = sessions(&[], &[], &[]);
    ask(
        &mut sessions,
        Request::Start(Box::new(start("/work/fix-login"))),
    );
    saved(&mut sessions);
    let reason = || "tmux hangs".to_owned();

    let result = Err(StartTerminalError::Unclear {
        name: name("fix-login"),
        reason: reason(),
    });
    let ticket = TICKET;
    let outputs = sessions.handle(Input::Started { ticket, result }, now());

    let not_known = StartSessionError::StartUnclear {
        name: name("fix-login"),
        reason: reason(),
    };
    assert_eq!(outputs, [answer(Answer::Started(Err(not_known)))]);
    assert_eq!(sessions.records().len(), 1);
}

#[test]
fn a_shell_and_a_terminal_that_is_started_again_may_have_started_too() {
    let mut sessions = with_terminals(&[session("abc123", "fix-login")], &[]);
    let mut unclear = |request, terminal: &str| {
        ask(&mut sessions, request);
        let result = Err(StartTerminalError::Unclear {
            name: name(terminal),
            reason: "tmux hangs".to_owned(),
        });
        let ticket = TICKET;
        sessions.handle(Input::Started { ticket, result }, now())
    };

    let shell = unclear(open_shell("/work/new", &["new"], None), "new");
    let again = unclear(open("abc123", Show::LastUsed), "fix-login");

    let reason = || "tmux hangs".to_owned();
    let of_shell = OpenShellError::StartUnclear {
        name: name("new"),
        reason: reason(),
    };
    let of_session = OpenSessionError::StartUnclear {
        name: name("fix-login"),
        reason: reason(),
    };
    assert_eq!(shell, [answer(Answer::ShellOpened(Err(of_shell)))]);
    assert_eq!(again, [answer(Answer::Opened(Err(of_session)))]);
}

#[test]
fn a_session_that_is_not_kept_starts_no_terminal() {
    let mut sessions = sessions(&[], &[], &[]);
    ask(
        &mut sessions,
        Request::Start(Box::new(start("/work/fix-login"))),
    );

    let outputs = sessions.handle(
        Input::Saved {
            ticket: TICKET,
            result: Err(SessionStoreError {
                reason: "disk full".to_owned(),
            }),
        },
        now(),
    );

    assert_eq!(
        outputs,
        [answer(Answer::Started(Err(StartSessionError::NotSaved {
            reason: "disk full".to_owned()
        })))]
    );
    assert!(sessions.records().is_empty());
}

#[test]
fn ending_a_session_ends_its_terminal_and_forgets_it_last() {
    let fix = session("abc123", "fix-login");
    let mut sessions = sessions(std::slice::from_ref(&fix), &["fix-login"], &[]);

    assert_eq!(
        ask(
            &mut sessions,
            Request::End {
                id: fix.id.clone(),
                caller: Caller::Elsewhere,
                asked_by: AskedBy::Me,
            },
        ),
        [Output::End {
            ticket: TICKET,
            name: name("fix-login"),
        }],
        "a daemon that is killed now leaves no terminal without its session"
    );
    assert_eq!(
        ended(&mut sessions),
        [Output::Remove {
            ticket: TICKET,
            id: fix.id.clone(),
        }]
    );
    assert_eq!(
        removed(&mut sessions),
        [
            Output::Event(SessionsEvent::SessionEnded {
                session: fix.clone(),
                address: None,
                asked_by: AskedBy::Me,
            }),
            answer(Answer::Ended(Ok(fix))),
        ]
    );
    assert!(sessions.records().is_empty());
}

#[test]
fn a_session_whose_terminal_does_not_end_is_not_forgotten() {
    let fix = session("abc123", "fix-login");
    let mut sessions = sessions(std::slice::from_ref(&fix), &["fix-login"], &[]);
    ask(
        &mut sessions,
        Request::End {
            id: fix.id.clone(),
            caller: Caller::Elsewhere,
            asked_by: AskedBy::Me,
        },
    );

    assert_eq!(
        not_ended(&mut sessions, "fix-login"),
        [answer(Answer::Ended(Err(EndSessionError::TerminalLeft {
            name: name("fix-login"),
            reason: "tmux did not answer".to_owned(),
        })))]
    );
    assert_eq!(sessions.records(), std::slice::from_ref(&fix));
    assert_eq!(sessions.state_of(&fix), TerminalState::Live);
}

#[test]
fn a_session_whose_terminal_does_not_end_is_not_forgotten_nor_are_those_after_it() {
    let down = session("abc123", "down");
    let left = session("def456", "left");
    let after = session("fed789", "after");
    let mut sessions = sessions(
        &[down.clone(), left.clone(), after.clone()],
        &["left", "after"],
        &["/work/down", "/work/left", "/work/after"],
    );
    ask(
        &mut sessions,
        Request::Forget {
            ids: vec![down.id.clone(), left.id.clone(), after.id.clone()],
            asked_by: AskedBy::Me,
        },
    );
    removed(&mut sessions);

    let outputs = not_ended(&mut sessions, "left");

    assert_eq!(
        outputs,
        [
            Output::Event(SessionsEvent::SessionEnded {
                session: down.clone(),
                address: None,
                asked_by: AskedBy::Me,
            }),
            answer(Answer::Forgotten(Err(ForgetSessionsError::TerminalLeft {
                name: name("left"),
                forgotten: vec![down.id],
                reason: "tmux did not answer".to_owned(),
            }))),
        ]
    );
    assert_eq!(sessions.records().len(), 2);
}

#[test]
fn a_session_whose_directory_cannot_be_reached_is_not_gone_and_not_opened() {
    let fix = session("abc123", "fix-login");
    let away = |live: &[&str]| {
        let mut sessions = sessions(std::slice::from_ref(&fix), live, &[]);
        let live = live
            .iter()
            .map(|it| (name(it), LiveTerminal::started_in("/elsewhere")))
            .collect();
        sessions.handle(
            Input::Seen {
                sight: Sight {
                    live: LiveTerminals::Listed(live),
                    unreachable: [(fix.path.clone(), "no disk".to_owned())].into(),
                    ..Sight::default()
                },
            },
            now(),
        );
        sessions
    };
    let mut down = away(&[]);

    assert_eq!(down.state_of(&fix), TerminalState::Unreachable);
    assert_eq!(away(&["fix-login"]).state_of(&fix), TerminalState::Live);
    assert!(down.gone().is_empty());
    assert!(!down.reaches_directory_of(&fix));
    assert_eq!(
        ask(&mut down, open("fix-login", Show::LastUsed)),
        [answer(Answer::Opened(Err(OpenSessionError::Unreachable {
            id: fix.id.clone(),
            path: fix.path.clone(),
            reason: "no disk".to_owned(),
        })))]
    );
}

#[test]
fn a_session_that_cannot_be_forgotten_is_there_and_down() {
    let fix = session("abc123", "fix-login");
    let mut sessions = sessions(std::slice::from_ref(&fix), &["fix-login"], &[]);
    ask(
        &mut sessions,
        Request::End {
            id: fix.id.clone(),
            caller: Caller::Elsewhere,
            asked_by: AskedBy::Me,
        },
    );

    ended(&mut sessions);

    let outputs = sessions.handle(
        Input::Removed {
            ticket: TICKET,
            result: Err(SessionStoreError {
                reason: "read-only".to_owned(),
            }),
        },
        now(),
    );

    assert_eq!(
        outputs,
        [answer(Answer::Ended(Err(EndSessionError::NotForgotten {
            id: fix.id.clone(),
            reason: "read-only".to_owned(),
        })))]
    );
    assert_eq!(sessions.records(), std::slice::from_ref(&fix));
    assert_eq!(sessions.state_of(&fix), TerminalState::Down);
}

fn lobby() -> Lobby {
    Lobby {
        command: "'/bin/komrade' session pick".to_owned(),
        cwd: PathBuf::from("/home/me"),
    }
}

fn here() -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339("2026-12-11T09:15:00+01:00").unwrap()
}

#[test]
fn ending_the_session_i_am_in_sends_me_to_the_lobby_first() {
    let fix = session("abc123", "fix-login");
    let today = Session {
        created_at: now(),
        ..session("def456", "other")
    };
    let mut sessions = sessions(&[fix.clone(), today], &["fix-login"], &[]);
    let outputs = ask(
        &mut sessions,
        Request::End {
            id: fix.id.clone(),
            caller: Caller::InSession {
                terminal: name("fix-login"),
                lobby: lobby(),
                now: here(),
            },
            asked_by: AskedBy::Me,
        },
    );

    assert_eq!(
        outputs,
        [
            Output::EnterLobby(EnterLobby {
                from: name("fix-login"),
                lobby: name("komrade-lobby"),
                start: Some(StartTerminal {
                    name: name("komrade-lobby"),
                    directory: PathBuf::from("/home/me"),
                    runs: Runs::Command {
                        command: "'/bin/komrade' session pick".to_owned()
                    },
                }),
                bulletin: Bulletin::of_removal(&name("fix-login"), here(), 1),
            }),
            Output::End {
                ticket: TICKET,
                name: name("fix-login"),
            },
        ]
    );
}

#[test]
fn a_lobby_that_is_there_is_not_started_again() {
    let fix = session("abc123", "fix-login");
    let mut sessions = sessions(
        std::slice::from_ref(&fix),
        &["fix-login", "komrade-lobby"],
        &[],
    );
    let outputs = ask(
        &mut sessions,
        Request::End {
            id: fix.id.clone(),
            caller: Caller::InSession {
                terminal: name("fix-login"),
                lobby: lobby(),
                now: here(),
            },
            asked_by: AskedBy::Me,
        },
    );

    assert!(matches!(
        &outputs[0],
        Output::EnterLobby(EnterLobby { start: None, .. })
    ));
}

#[test]
fn ending_a_session_from_another_one_sends_nobody_to_the_lobby() {
    let fix = session("abc123", "fix-login");
    let mut sessions = sessions(std::slice::from_ref(&fix), &["fix-login"], &[]);
    let outputs = ask(
        &mut sessions,
        Request::End {
            id: fix.id.clone(),
            caller: Caller::InSession {
                terminal: name("elsewhere"),
                lobby: lobby(),
                now: here(),
            },
            asked_by: AskedBy::Me,
        },
    );

    assert_eq!(
        outputs,
        [Output::End {
            ticket: TICKET,
            name: name("fix-login"),
        }]
    );
}

#[test]
fn a_session_whose_terminal_is_down_ends_without_ending_a_terminal() {
    let fix = session("abc123", "fix-login");
    let mut sessions = sessions(std::slice::from_ref(&fix), &[], &[]);
    ask(
        &mut sessions,
        Request::End {
            id: fix.id.clone(),
            caller: Caller::Elsewhere,
            asked_by: AskedBy::Me,
        },
    );

    assert_eq!(
        removed(&mut sessions),
        [
            Output::Event(SessionsEvent::SessionEnded {
                session: fix.clone(),
                address: None,
                asked_by: AskedBy::Me,
            }),
            answer(Answer::Ended(Ok(fix))),
        ]
    );
}

#[test]
fn forgetting_sessions_ends_each_live_terminal_before_its_record() {
    let gone = session("abc123", "fix-login");
    let down = session("def456", "old");
    let mut sessions = sessions(
        &[gone.clone(), down.clone()],
        &["fix-login"],
        &["/work/fix-login", "/work/old"],
    );

    assert_eq!(sessions.gone(), [&gone, &down]);
    assert_eq!(
        ask(
            &mut sessions,
            Request::Forget {
                ids: vec![gone.id.clone(), down.id.clone()],
                asked_by: AskedBy::Me,
            },
        ),
        [Output::End {
            ticket: TICKET,
            name: name("fix-login"),
        }]
    );
    assert_eq!(
        ended(&mut sessions),
        [Output::Remove {
            ticket: TICKET,
            id: gone.id.clone(),
        }]
    );
    assert_eq!(
        removed(&mut sessions),
        [Output::Remove {
            ticket: TICKET,
            id: down.id.clone(),
        }]
    );
    let last = removed(&mut sessions);
    assert_eq!(
        last.last(),
        Some(&answer(Answer::Forgotten(Ok(vec![gone, down]))))
    );
    assert!(sessions.records().is_empty());
}

#[test]
fn forgetting_a_session_that_is_not_known_forgets_none() {
    let mut sessions = sessions(&[session("abc123", "fix-login")], &[], &[]);

    assert_eq!(
        ask(
            &mut sessions,
            Request::Forget {
                ids: vec!["abc123".into(), "nope".into()],
                asked_by: AskedBy::Me,
            },
        ),
        [answer(Answer::Forgotten(Err(
            ForgetSessionsError::UnknownSession { id: "nope".into() }
        )))]
    );
}

#[test]
fn the_conversation_of_a_session_is_kept_with_it_when_it_is_another_one() {
    let plain = session("abc123", "fix-login");
    let mut sessions = sessions(std::slice::from_ref(&plain), &[], &[]);
    let conversation = Conversation {
        cli: AgentCli::Claude,
        id: ConversationId::new("7c41e0b2").unwrap(),
    };
    let keep = |id: &str| Request::KeepConversation {
        id: id.into(),
        conversation: conversation.clone(),
    };
    let kept = Session {
        conversation: Some(conversation.clone()),
        first_agent_at: Some(now()),
        ..plain
    };

    assert_eq!(
        ask(&mut sessions, keep("abc123")),
        [Output::Save {
            ticket: TICKET,
            session: kept,
        }]
    );
    assert_eq!(
        saved(&mut sessions),
        [
            Output::Event(SessionsEvent::ConversationKept {
                id: "abc123".into()
            }),
            answer(Answer::ConversationKept(Ok(())))
        ]
    );
    assert_eq!(
        ask(&mut sessions, keep("abc123")),
        [answer(Answer::ConversationKept(Ok(())))]
    );
    let unknown = KeepConversationError::UnknownSession { id: "e5f6".into() };
    assert_eq!(
        ask(&mut sessions, keep("e5f6")),
        [answer(Answer::ConversationKept(Err(unknown)))]
    );
}

#[test]
fn orphaning_a_session_lets_go_of_its_owner() {
    let owned = Session {
        owner: Some("issue/42".into()),
        ..session("abc123", "fix-login")
    };
    let mut sessions = sessions(std::slice::from_ref(&owned), &[], &[]);
    let orphaned = Session {
        owner: None,
        ..owned.clone()
    };

    assert_eq!(sessions.by_owner(&"issue/42".into()), Some(&owned));
    assert_eq!(
        ask(
            &mut sessions,
            Request::Orphan {
                id: owned.id.clone()
            }
        ),
        [Output::Save {
            ticket: TICKET,
            session: orphaned.clone(),
        }]
    );
    assert_eq!(
        saved(&mut sessions),
        [answer(Answer::Orphaned(Ok(orphaned)))]
    );
    assert_eq!(sessions.by_owner(&"issue/42".into()), None);
}

#[test]
fn the_owner_of_a_session_whose_directory_is_gone_has_none() {
    let owned = Session {
        owner: Some("issue/42".into()),
        ..session("abc123", "fix-login")
    };
    let sessions = sessions(&[owned], &[], &["/work/fix-login"]);

    assert_eq!(sessions.by_owner(&"issue/42".into()), None);
}

#[test]
fn a_session_is_found_by_its_terminal() {
    let named = Session {
        terminal: Some(name("fix-login-2")),
        ..session("abc123", "fix-login")
    };
    let sessions = sessions(std::slice::from_ref(&named), &["fix-login-2"], &[]);

    assert_eq!(sessions.of_terminal(&name("fix-login-2")), Some(&named));
    assert_eq!(sessions.of_terminal(&name("fix-login")), None);
}

#[test]
fn an_input_that_no_request_waits_for_is_unexpected() {
    let mut sessions = sessions(&[session("abc123", "fix-login")], &["fix-login"], &[]);

    assert_eq!(
        saved(&mut sessions),
        [Output::Unexpected { ticket: TICKET }]
    );

    ask(&mut sessions, open("fix-login", Show::LastUsed));
    assert_eq!(
        saved(&mut sessions),
        [Output::Unexpected { ticket: TICKET }]
    );
    assert_eq!(
        ask(&mut sessions, open("fix-login", Show::LastUsed)),
        [answer(Answer::Refused(RefusedRequest::TicketTaken {
            ticket: TICKET
        }))]
    );
}

#[test]
fn records_are_held_the_newest_first() {
    let old = session("abc123", "old");
    let new = Session {
        created_at: now(),
        ..session("def456", "new")
    };
    let sessions = sessions(&[old.clone(), new.clone()], &[], &[]);

    assert_eq!(sessions.records(), [new, old]);
}

#[test]
fn the_state_of_a_terminal_follows_what_the_machine_sees() {
    let live = session("a", "live");
    let down = session("b", "down");
    let gone = session("c", "gone");
    let sessions = sessions(
        &[live.clone(), down.clone(), gone.clone()],
        &["live", "gone"],
        &["/work/gone"],
    );

    assert_eq!(sessions.state_of(&live), TerminalState::Live);
    assert_eq!(sessions.state_of(&down), TerminalState::Down);
    assert_eq!(sessions.state_of(&gone), TerminalState::Gone);
}

/// Sessions that hold `records` and could not list the terminals.
fn not_listed(records: &[Session]) -> Sessions {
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
                live: LiveTerminals::NotListed {
                    reason: "tmux crashed".to_owned(),
                },
                gone: Default::default(),
                ..Sight::default()
            },
        },
        now(),
    );
    sessions
}

#[test]
fn a_restarted_terminal_whose_session_is_not_kept_says_that_it_runs() {
    let mut sessions = sessions(&[session("abc123", "fix-login")], &[], &[]);
    ask(&mut sessions, open("fix-login", Show::LastUsed));
    started(&mut sessions);

    let outputs = sessions.handle(
        Input::Saved {
            ticket: TICKET,
            result: Err(SessionStoreError {
                reason: "disk full".to_owned(),
            }),
        },
        now(),
    );

    let running = Session {
        terminal: Some(name("fix-login")),
        ..session("abc123", "fix-login")
    };
    assert_eq!(
        outputs,
        [answer(Answer::Opened(Err(
            OpenSessionError::RestartedNotKept {
                name: name("fix-login"),
                reason: "disk full".to_owned(),
                session: Box::new(running),
            }
        )))]
    );
}

#[test]
fn a_session_is_not_opened_nor_started_while_the_terminals_cannot_be_listed() {
    let fix = session("abc123", "fix-login");
    let mut sessions = not_listed(std::slice::from_ref(&fix));

    assert_eq!(sessions.state_of(&fix), TerminalState::Unknown);
    assert_eq!(
        ask(&mut sessions, open("fix-login", Show::LastUsed)),
        [answer(Answer::Opened(Err(
            OpenSessionError::TerminalsNotListed {
                name: name("fix-login"),
                reason: "tmux crashed".to_owned(),
            }
        )))]
    );
    let outputs = sessions.handle(
        Input::Asked {
            ticket: Ticket(2),
            request: Request::Start(Box::new(start("/work/other"))),
        },
        now(),
    );
    assert_eq!(
        outputs,
        [Output::Answer {
            ticket: Ticket(2),
            answer: Answer::Started(Err(StartSessionError::TerminalsNotListed {
                reason: "tmux crashed".to_owned()
            })),
        }]
    );
}

#[test]
fn a_terminal_that_may_be_alive_is_ended_with_its_session() {
    let fix = session("abc123", "fix-login");
    let mut sessions = not_listed(std::slice::from_ref(&fix));
    let outputs = ask(
        &mut sessions,
        Request::End {
            id: fix.id.clone(),
            caller: Caller::Elsewhere,
            asked_by: AskedBy::Me,
        },
    );

    assert_eq!(
        outputs,
        [Output::End {
            ticket: TICKET,
            name: name("fix-login"),
        }]
    );
}

#[test]
fn a_terminal_that_may_be_alive_is_ended_when_its_session_is_forgotten() {
    let fix = session("abc123", "fix-login");
    let mut sessions = not_listed(std::slice::from_ref(&fix));

    assert_eq!(
        ask(
            &mut sessions,
            Request::Forget {
                ids: vec![fix.id.clone()],
                asked_by: AskedBy::Me,
            },
        ),
        [Output::End {
            ticket: TICKET,
            name: name("fix-login"),
        }]
    );
}

#[test]
fn a_forgetting_that_fails_part_way_says_which_sessions_went() {
    let first = session("abc123", "first");
    let second = session("def456", "second");
    let mut sessions = sessions(&[first.clone(), second.clone()], &[], &[]);
    ask(
        &mut sessions,
        Request::Forget {
            ids: vec![first.id.clone(), second.id.clone()],
            asked_by: AskedBy::Me,
        },
    );
    removed(&mut sessions);

    let outputs = sessions.handle(
        Input::Removed {
            ticket: TICKET,
            result: Err(SessionStoreError {
                reason: "read-only".to_owned(),
            }),
        },
        now(),
    );

    assert_eq!(
        outputs,
        [
            Output::Event(SessionsEvent::SessionEnded {
                session: first.clone(),
                address: None,
                asked_by: AskedBy::Me,
            }),
            answer(Answer::Forgotten(Err(ForgetSessionsError::NotForgotten {
                id: second.id.clone(),
                forgotten: vec![first.id],
                reason: "read-only".to_owned(),
            }))),
        ]
    );
    assert_eq!(sessions.records(), [second]);
}

/// Sessions that hold `records`, with these terminals alive, each in its directory and last active then.
fn with_terminals(records: &[Session], terminals: &[(&str, &str, u64)]) -> Sessions {
    let mut sessions = sessions(records, &[], &[]);
    let live = terminals
        .iter()
        .map(|(called, directory, last_active)| {
            let terminal = LiveTerminal {
                last_active: *last_active,
                ..LiveTerminal::started_in(*directory)
            };
            (name(called), terminal)
        })
        .collect();
    sessions.handle(
        Input::Seen {
            sight: Sight {
                live: LiveTerminals::Listed(live),
                ..Sight::default()
            },
        },
        now(),
    );
    sessions
}

fn open_shell(directory: &str, names: &[&str], show: Option<Show>) -> Request {
    Request::OpenShell {
        directory: directory.into(),
        names: names.iter().map(|it| name(it)).collect(),
        show,
    }
}

#[test]
fn of_several_shells_in_a_directory_the_one_that_was_active_last_is_shown() {
    let of_a_session = session("abc123", "main");
    let terminals = [
        ("early", "/work/main", 1),
        ("late", "/work/main", 5),
        ("main", "/work/main", 9),
        ("komrade-lobby", "/work/main", 9),
        ("elsewhere", "/work", 9),
    ];
    let mut sessions = with_terminals(&[of_a_session], &terminals);

    let showing = ask(
        &mut sessions,
        open_shell("/work/main", &["main"], Some(Show::LastUsed)),
    );
    let answered = shown(&mut sessions);
    let not_shown = ask(&mut sessions, open_shell("/work/main", &["main"], None));

    assert_eq!(
        showing,
        [Output::Show {
            ticket: TICKET,
            name: name("late"),
            how: Show::LastUsed,
        }]
    );
    let ran = answer(Answer::ShellOpened(Ok(OpenedShell::Ran {
        terminal: name("late"),
    })));
    assert_eq!(answered, std::slice::from_ref(&ran));
    assert_eq!(not_shown, [ran]);
    let found = sessions.found().unwrap();
    let shells: Vec<_> = found
        .iter()
        .filter(|found| found.is_shell)
        .map(|found| found.terminal.as_str())
        .collect();
    assert_eq!(shells, ["elsewhere", "late"], "each in its own directory");
}

#[test]
fn a_shell_that_is_marked_as_the_directory_s_goes_before_one_i_started_there_by_hand() {
    let shell = |is_marked, last_active| LiveTerminal {
        is_marked,
        last_active,
        ..LiveTerminal::started_in("/work/main")
    };
    let live = [
        (name("by-hand"), shell(false, 9)),
        (name("early"), shell(true, 1)),
        (name("late"), shell(true, 5)),
    ];
    let mut sessions = Sessions::new();
    sessions.handle(
        Input::Seen {
            sight: Sight {
                live: LiveTerminals::Listed(live.into()),
                ..Sight::default()
            },
        },
        now(),
    );

    assert_eq!(
        ask(&mut sessions, open_shell("/work/main", &["main"], None)),
        [answer(Answer::ShellOpened(Ok(OpenedShell::Ran {
            terminal: name("late"),
        })))]
    );
}

#[test]
fn of_a_directory_that_is_gone_only_the_shells_that_komrade_started_end() {
    let of_a_session = session("abc123", "main");
    let terminals = [
        ("elsewhere", "/work"),
        ("komrade-lobby", "/work/main"),
        ("main", "/work/main"),
        ("one", "/work/main"),
        ("two", "/work/main"),
    ];
    let mut sessions = sessions(&[of_a_session], &[], &[]);
    let mut live: BTreeMap<_, _> = terminals
        .map(|(called, directory)| (name(called), LiveTerminal::started_in(directory)))
        .into();
    let by_hand = LiveTerminal {
        started_by: StartedBy::NotKnown,
        ..LiveTerminal::started_in("/work/main")
    };
    live.insert(name("by-hand"), by_hand);
    let sight = Sight {
        live: LiveTerminals::Listed(live),
        ..Sight::default()
    };
    sessions.handle(Input::Seen { sight }, now());
    let ended = Input::Ended {
        ticket: TICKET,
        result: Ok(()),
    };

    let first = ask(
        &mut sessions,
        Request::EndShells {
            directory: "/work/main".into(),
        },
    );
    let second = sessions.handle(ended.clone(), now());
    let done = sessions.handle(ended, now());

    let ends = |called| Output::End {
        ticket: TICKET,
        name: name(called),
    };
    assert_eq!(first, [ends("one")]);
    assert_eq!(second, [ends("two")]);
    assert_eq!(done, [answer(Answer::ShellsEnded(Ok(())))]);
}

#[test]
fn no_shell_ends_while_the_terminals_cannot_be_listed() {
    let request = Request::EndShells {
        directory: "/work/main".into(),
    };

    assert_eq!(
        ask(&mut not_listed(&[]), request),
        [answer(Answer::ShellsEnded(Err(
            EndShellsError::TerminalsNotListed {
                reason: "tmux crashed".to_owned(),
            }
        )))]
    );
}

#[test]
fn the_owner_of_a_session_that_is_down_and_out_of_reach_has_none() {
    let owned = Session {
        owner: Some("issue/42".into()),
        ..session("abc123", "fix-login")
    };
    let mut sessions = sessions(std::slice::from_ref(&owned), &[], &[]);
    sessions.handle(
        Input::Seen {
            sight: Sight {
                unreachable: [(owned.path.clone(), "no disk".to_owned())].into(),
                ..Sight::default()
            },
        },
        now(),
    );

    assert_eq!(sessions.by_owner(&"issue/42".into()), None);
}

#[test]
fn a_shell_is_started_when_none_is_there_under_the_first_name_that_nothing_has() {
    let down = session("abc123", "main");
    let terminals = [("komrade/main", "/elsewhere", 1)];
    let names = ["main", "komrade/main", "git/komrade/main"];
    for (names, called) in [
        (&names[..], "git/komrade/main"),
        (&names[..2], "komrade/main-2"),
    ] {
        let mut sessions = with_terminals(std::slice::from_ref(&down), &terminals);

        let starting = ask(&mut sessions, open_shell("/work/main", names, None));
        let answered = started(&mut sessions);

        assert_eq!(
            starting,
            [Output::Start {
                ticket: TICKET,
                start: StartTerminal {
                    name: name(called),
                    directory: "/work/main".into(),
                    runs: Runs::Shell,
                },
            }]
        );
        assert_eq!(
            answered,
            [answer(Answer::ShellOpened(Ok(OpenedShell::Started {
                terminal: name(called),
            })))]
        );
        assert_eq!(sessions.records(), std::slice::from_ref(&down));
    }
}

#[test]
fn no_shell_is_started_while_the_terminals_cannot_be_listed() {
    let mut sessions = not_listed(&[]);

    assert_eq!(
        ask(&mut sessions, open_shell("/work/main", &["main"], None)),
        [answer(Answer::ShellOpened(Err(
            OpenShellError::TerminalsNotListed {
                reason: "tmux crashed".to_owned(),
            }
        )))]
    );
}

#[test]
fn a_shell_that_does_not_start_or_is_not_shown_says_which() {
    let mut sessions = with_terminals(&[], &[("late", "/work/main", 1)]);
    ask(&mut sessions, open_shell("/work/new", &["new"], None));
    let not_started = sessions.handle(
        Input::Started {
            ticket: TICKET,
            result: Err(komrade_session::StartTerminalError::NotStarted {
                name: name("new"),
                reason: "no server".to_owned(),
            }),
        },
        now(),
    );
    ask(
        &mut sessions,
        open_shell("/work/main", &["main"], Some(Show::LastUsed)),
    );
    let not_shown = sessions.handle(
        Input::Shown {
            ticket: TICKET,
            result: Err(SeatError::Failed {
                reason: "no client".to_owned(),
            }),
        },
        now(),
    );

    assert_eq!(
        not_started,
        [answer(Answer::ShellOpened(Err(
            OpenShellError::NotStarted {
                name: name("new"),
                reason: "no server".to_owned(),
            }
        )))]
    );
    assert_eq!(
        not_shown,
        [answer(Answer::ShellOpened(Err(OpenShellError::NotShown {
            name: name("late"),
            reason: "no client".to_owned(),
        })))]
    );
}
