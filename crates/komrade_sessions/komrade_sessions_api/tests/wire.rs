//! The JSON of every operation and every message of the sessions, fixed.

use std::collections::BTreeSet;

use komrade_control_api::{AnyOperation, ByteSubject, Feature, Operation, OperationRequest, Token};
use komrade_kernel::{Address, SessionId, SessionName};
use komrade_sessions_api::{
    Agent, AgentCli, AgentEvent, AgentStartTaken, AgentState, AgentToStart, BlockedOn, Caller,
    ClientName, CommandLine, Conversation, EndSession, EndSessionError, EndSessionWithWorktree,
    FirstMessage, Lasts, Lobby, ModelName, NestedRepository, OpenTerminal, OpenTerminalError,
    Opened, Place, PruneSessions, PruneSessionsError, Pruned, ReadTerminal, ReadTerminalError,
    RenameSession, RenameSessionError, ReportAgent, ReportAgentError, Reported, Running, Screen,
    Session, SessionList, SessionListChange, SessionTerminal, SessionTerminalName, SessionToken,
    SessionsOperation, SetMainSession, SetMainSessionError, Sizing, Speaker, StartSession,
    StartSessionError, StartSessionInWorktree, StartSessionWithAgent, StartShell, StartShellError,
    StartTerminal, StartTerminalError, StartTicket, StartedBy, StartedShell, StartedTerminal,
    TakeAgentStart, TakeAgentStartError, TakeSessionToken, TakeSessionTokenError, Terminal,
    TerminalEnd, TerminalName, TerminalOf, TerminalOutcome, TerminalSize, TerminalSizeError,
    TerminalState, TerminalView, WantsToRun, WhatRuns, WhatRunsError, WhoAmI, Window, WorkToLose,
};
use serde_json::json;

const SESSION: &str = "a1b2c3d4";

/// The name of the operation that `operation` is. A new operation does not compile until it is named here.
fn name(operation: &SessionsOperation) -> &'static str {
    match operation {
        SessionsOperation::StartSession(_) => StartSession::NAME,
        SessionsOperation::StartSessionInWorktree(_) => StartSessionInWorktree::NAME,
        SessionsOperation::StartSessionWithAgent(_) => StartSessionWithAgent::NAME,
        SessionsOperation::RenameSession(_) => RenameSession::NAME,
        SessionsOperation::SetMainSession(_) => SetMainSession::NAME,
        SessionsOperation::EndSession(_) => EndSession::NAME,
        SessionsOperation::EndSessionWithWorktree(_) => EndSessionWithWorktree::NAME,
        SessionsOperation::PruneSessions(_) => PruneSessions::NAME,
        SessionsOperation::StartTerminal(_) => StartTerminal::NAME,
        SessionsOperation::StartShell(_) => StartShell::NAME,
        SessionsOperation::OpenTerminal(_) => OpenTerminal::NAME,
        SessionsOperation::ReadTerminal(_) => ReadTerminal::NAME,
        SessionsOperation::WhatRuns(_) => WhatRuns::NAME,
        SessionsOperation::ReportAgent(_) => ReportAgent::NAME,
        SessionsOperation::TakeAgentStart(_) => TakeAgentStart::NAME,
        SessionsOperation::TakeSessionToken(_) => TakeSessionToken::NAME,
        SessionsOperation::WhoAmI(_) => WhoAmI::NAME,
    }
}

fn name_of(session: &str) -> SessionName {
    SessionName::new(session).unwrap()
}

fn workspace(address: &str) -> Place {
    match address.parse() {
        Ok(Address::Workspace { workspace }) => Place::Workspace { workspace },
        other => panic!("`{address}` is no workspace: {other:?}"),
    }
}

#[test]
fn every_operation_reads_as_its_variant_and_every_variant_is_named() {
    let id = || SessionId::from(SESSION);
    let sent = [
        (
            StartSession::NAME,
            serde_json::to_string(&OperationRequest::new(&StartSession {
                directory: "/home/tom/notes".into(),
                place: None,
                name: None,
                prompt: None,
                command: None,
            })),
        ),
        (
            StartSessionWithAgent::NAME,
            serde_json::to_string(&OperationRequest::new(&StartSessionWithAgent {
                directory: "/git/komrade/main".into(),
                place: None,
                name: None,
                agent: AgentToStart {
                    cli: AgentCli::Claude,
                    model: None,
                    message: None,
                },
            })),
        ),
        (
            StartSessionInWorktree::NAME,
            serde_json::to_string(&OperationRequest::new(&StartSessionInWorktree {
                directory: "/git/komrade/main".into(),
                prompt: None,
                branch: None,
            })),
        ),
        (
            EndSessionWithWorktree::NAME,
            serde_json::to_string(&OperationRequest::new(&EndSessionWithWorktree {
                id: id(),
                caller: None,
                lose: None,
            })),
        ),
        (
            RenameSession::NAME,
            serde_json::to_string(&OperationRequest::new(&RenameSession {
                id: id(),
                name: name_of("login"),
            })),
        ),
        (
            SetMainSession::NAME,
            serde_json::to_string(&OperationRequest::new(&SetMainSession { id: id() })),
        ),
        (
            EndSession::NAME,
            serde_json::to_string(&OperationRequest::new(&EndSession {
                id: id(),
                caller: None,
            })),
        ),
        (
            PruneSessions::NAME,
            serde_json::to_string(&OperationRequest::new(&PruneSessions { ids: vec![id()] })),
        ),
        (
            StartTerminal::NAME,
            serde_json::to_string(&OperationRequest::new(&StartTerminal { id: id() })),
        ),
        (
            StartShell::NAME,
            serde_json::to_string(&OperationRequest::new(&StartShell {
                directory: "/git/komrade/main".into(),
            })),
        ),
        (
            OpenTerminal::NAME,
            serde_json::to_string(&OperationRequest::new(&OpenTerminal {
                of: TerminalOf::Session { id: id() },
                client: None,
            })),
        ),
        (
            ReadTerminal::NAME,
            serde_json::to_string(&OperationRequest::new(&ReadTerminal {
                terminal: terminal("notes"),
            })),
        ),
        (
            WhatRuns::NAME,
            serde_json::to_string(&OperationRequest::new(&WhatRuns { id: id() })),
        ),
        (
            ReportAgent::NAME,
            serde_json::to_string(&OperationRequest::new(&report(AgentEvent::Started))),
        ),
        (
            TakeAgentStart::NAME,
            serde_json::to_string(&OperationRequest::new(&TakeAgentStart {
                session: id(),
                ticket: StartTicket::new("5f0c"),
                cli: AgentCli::Claude,
                refused: None,
            })),
        ),
        (
            TakeSessionToken::NAME,
            serde_json::to_string(&OperationRequest::new(&TakeSessionToken { session: id() })),
        ),
        (
            WhoAmI::NAME,
            serde_json::to_string(&OperationRequest::new(&WhoAmI {})),
        ),
    ];

    for (sent, body) in &sent {
        let read: SessionsOperation = serde_json::from_str(body.as_ref().unwrap()).unwrap();
        assert_eq!(name(&read), *sent);
    }
    let sent: BTreeSet<&str> = sent.iter().map(|(name, _)| *name).collect();
    assert_eq!(sent, SessionsOperation::NAMES.iter().copied().collect());
}

fn report(event: AgentEvent) -> ReportAgent {
    ReportAgent {
        session: SessionId::from(SESSION),
        cli: AgentCli::Claude,
        run: "1f-65a0".to_owned(),
        process: Some(31),
        at: "2026-12-28T09:15:00Z".parse().unwrap(),
        order: 81_250_000,
        conversation: None,
        wants: None,
        event,
    }
}

#[test]
fn a_report_says_what_happened_to_the_agent_of_a_session() {
    is_written_as(
        report(AgentEvent::Became {
            status: AgentState::Working,
            who: Speaker::Helper("a7".to_owned()),
        }),
        json!({
            "session": SESSION,
            "cli": "claude",
            "run": "1f-65a0",
            "process": 31,
            "at": "2026-12-28T09:15:00Z",
            "order": 81_250_000,
            "event": { "kind": "became", "status": { "state": "working" }, "who": { "helper": "a7" } },
        }),
    );
    let named = ReportAgent {
        conversation: Some("7c41e0b2".to_owned()),
        ..report(AgentEvent::Opened)
    };
    is_written_as(
        named,
        json!({
            "session": SESSION,
            "cli": "claude",
            "run": "1f-65a0",
            "process": 31,
            "at": "2026-12-28T09:15:00Z",
            "order": 81_250_000,
            "conversation": "7c41e0b2",
            "event": { "kind": "opened" },
        }),
    );
    let asks = ReportAgent {
        wants: Some(WantsToRun::new("git push SECRET")),
        ..report(AgentEvent::Became {
            status: AgentState::Blocked {
                on: Some(BlockedOn::Permission),
            },
            who: Speaker::Agent,
        })
    };
    assert!(!format!("{asks:?}").contains("SECRET"));
    is_written_as(
        asks,
        json!({
            "session": SESSION,
            "cli": "claude",
            "run": "1f-65a0",
            "process": 31,
            "at": "2026-12-28T09:15:00Z",
            "order": 81_250_000,
            "wants": "git push SECRET",
            "event": { "kind": "became", "status": { "state": "blocked", "on": "permission" }, "who": "agent" },
        }),
    );
    is_written_as(Speaker::Agent, json!("agent"));
    is_written_as(Speaker::AgentAlone, json!("agent-alone"));
    is_written_as(AgentEvent::Started, json!({ "kind": "started" }));
    is_written_as(AgentEvent::Ended, json!({ "kind": "ended" }));
    is_written_as(AgentEvent::Opened, json!({ "kind": "opened" }));
    is_written_as(
        AgentEvent::Waits {
            on: BlockedOn::Permission,
        },
        json!({ "kind": "waits", "on": "permission" }),
    );
    is_written_as(Reported::Changed, json!("changed"));
    is_written_as(Reported::Unchanged, json!("unchanged"));
    is_written_as(
        ReportAgentError::NotTaken {
            reason: "it stops".to_owned(),
        },
        json!({ "error": "not-taken", "reason": "it stops" }),
    );
}

#[test]
fn an_agent_cli_of_a_newer_daemon_is_read_as_one_that_is_not_known() {
    let agent =
        json!({ "cli": "another", "status": { "state": "idle" }, "since": "2026-12-28T09:15:00Z" });
    let agent: Agent = serde_json::from_value(agent).unwrap();
    assert_eq!(agent.cli, AgentCli::Unknown);
}

#[test]
fn an_agent_is_in_a_state_of_the_program_status_protocol() {
    let blocked = |on| AgentState::Blocked { on };
    for (state, written) in [
        (AgentState::Idle, json!({ "state": "idle" })),
        (AgentState::Working, json!({ "state": "working" })),
        (AgentState::Done, json!({ "state": "done" })),
        (AgentState::Error, json!({ "state": "error" })),
        (blocked(None), json!({ "state": "blocked" })),
        (
            blocked(Some(BlockedOn::Permission)),
            json!({ "state": "blocked", "on": "permission" }),
        ),
        (
            blocked(Some(BlockedOn::Question)),
            json!({ "state": "blocked", "on": "question" }),
        ),
        (
            blocked(Some(BlockedOn::Auth)),
            json!({ "state": "blocked", "on": "auth" }),
        ),
    ] {
        is_written_as(state, written);
    }
}

#[test]
fn open_terminal_answers_what_it_did() {
    let answers = [
        (Opened::Shown, json!("shown")),
        (Opened::Started, json!("started")),
    ];

    for (answer, written) in answers {
        assert_eq!(serde_json::to_value(answer).unwrap(), written);
        assert_eq!(serde_json::from_value::<Opened>(written).unwrap(), answer);
    }
}

#[test]
fn start_session_names_a_directory_and_what_else_is_known() {
    let plain = StartSession {
        directory: "/home/tom/notes".into(),
        place: None,
        name: None,
        prompt: None,
        command: None,
    };
    let placed = StartSession {
        directory: "/git/komrade/fix-inbox".into(),
        place: Some(workspace("komrade/fix-inbox")),
        name: Some(name_of("claude")),
        prompt: Some("fix the login".to_owned()),
        command: Some(CommandLine::new("npm run dev").unwrap()),
    };

    assert_eq!(
        serde_json::to_value(OperationRequest::new(&plain)).unwrap(),
        json!({ "operation": "start-session", "directory": "/home/tom/notes" })
    );
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&placed)).unwrap(),
        json!({
            "operation": "start-session",
            "directory": "/git/komrade/fix-inbox",
            "place": { "kind": "workspace", "workspace": "komrade/fix-inbox" },
            "name": "claude",
            "prompt": "fix the login",
            "command": "npm run dev",
        })
    );
}

#[test]
fn an_agent_to_start_has_a_model_and_a_first_message_when_i_say_them() {
    let agent = |model: Option<&str>, message: Option<&str>| AgentToStart {
        cli: AgentCli::Claude,
        model: model.map(|it| ModelName::new(it).unwrap()),
        message: message.map(|it| FirstMessage::new(it).unwrap()),
    };
    is_written_as(agent(None, None), json!({ "cli": "claude" }));
    let whole = json!({ "cli": "claude", "model": "opus", "message": "- fix\nthe \"inbox\"" });
    let agent = agent(Some("opus"), Some("- fix\nthe \"inbox\""));
    is_written_as(agent.clone(), whole.clone());
    is_written_as(
        StartSessionWithAgent {
            directory: "/work".into(),
            place: None,
            name: None,
            agent: agent.clone(),
        },
        json!({ "directory": "/work", "agent": whole }),
    );
    let agent = Some(agent);
    is_written_as(AgentStartTaken { agent }, json!({ "agent": whole }));
    is_written_as(AgentStartTaken { agent: None }, json!({ "agent": null }));
    is_written_as(
        TakeAgentStart {
            session: SessionId::from(SESSION),
            ticket: StartTicket::new("5f0c"),
            cli: AgentCli::Claude,
            refused: Some("not here".to_owned()),
        },
        json!({ "session": SESSION, "ticket": "5f0c", "cli": "claude", "refused": "not here" }),
    );
    is_written_as(
        TakeAgentStartError::NothingAsked,
        json!({ "error": "nothing-asked" }),
    );
    is_written_as(
        StartSessionError::AgentNotStarted {
            id: SessionId::from(SESSION),
            reason: "not here".to_owned(),
        },
        json!({ "error": "agent-not-started", "id": SESSION, "reason": "not here" }),
    );
}

#[test]
fn prune_sessions_names_those_that_were_seen() {
    let prune = PruneSessions {
        ids: vec![SessionId::from(SESSION)],
    };

    assert_eq!(
        serde_json::to_value(OperationRequest::new(&prune)).unwrap(),
        json!({ "operation": "prune-sessions", "ids": [SESSION] })
    );
    let none = json!({ "operation": "prune-sessions" });
    assert!(serde_json::from_value::<SessionsOperation>(none).is_err());
}

#[test]
fn rename_session_and_end_session_name_the_session_by_its_id() {
    let rename = RenameSession {
        id: SessionId::from(SESSION),
        name: name_of("login"),
    };
    let end = EndSession {
        id: SessionId::from(SESSION),
        caller: None,
    };

    assert_eq!(
        serde_json::to_value(OperationRequest::new(&rename)).unwrap(),
        json!({ "operation": "rename-session", "id": SESSION, "name": "login" })
    );
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&end)).unwrap(),
        json!({ "operation": "end-session", "id": SESSION })
    );
    let id = SessionId::from(SESSION);
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&SetMainSession { id })).unwrap(),
        json!({ "operation": "set-main-session", "id": SESSION })
    );
}

#[test]
fn end_session_says_where_the_caller_is_and_how_the_lobby_starts() {
    let end = EndSession {
        id: SessionId::from(SESSION),
        caller: Some(Caller {
            terminal: terminal("komrade/fix-inbox/claude"),
            lobby: Lobby {
                command: "komrade session pick".to_owned(),
                directory: "/home/tom".into(),
            },
        }),
    };

    assert_eq!(
        serde_json::to_value(OperationRequest::new(&end)).unwrap(),
        json!({
            "operation": "end-session",
            "id": SESSION,
            "caller": {
                "terminal": "komrade/fix-inbox/claude",
                "lobby": { "command": "komrade session pick", "directory": "/home/tom" },
            },
        })
    );
}

#[test]
fn open_terminal_names_a_session_or_a_tmux_session_and_the_client_when_there_is_one() {
    let session = OpenTerminal {
        of: TerminalOf::Session {
            id: SessionId::from(SESSION),
        },
        client: Some(ClientName::new("/dev/ttys004").unwrap()),
    };
    let by_hand = OpenTerminal {
        of: TerminalOf::Terminal {
            name: terminal("notes"),
        },
        client: None,
    };

    assert_eq!(
        serde_json::to_value(OperationRequest::new(&session)).unwrap(),
        json!({
            "operation": "open-terminal",
            "of": { "kind": "session", "id": SESSION },
            "client": "/dev/ttys004",
        })
    );
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&by_hand)).unwrap(),
        json!({ "operation": "open-terminal", "of": { "kind": "terminal", "name": "notes" } })
    );
}

#[test]
fn an_operation_with_a_name_that_tmux_gives_nothing_is_not_read_and_the_reason_names_it() {
    let caller = |terminal: &str| {
        json!({
            "operation": "end-session",
            "id": SESSION,
            "caller": {
                "terminal": terminal,
                "lobby": { "command": "komrade session pick", "directory": "/home/tom" },
            },
        })
    };
    let open = |name: &str, client: &str| {
        json!({
            "operation": "open-terminal",
            "of": { "kind": "terminal", "name": name },
            "client": client,
        })
    };
    let refused = [
        (caller("a\tb"), r#""a\tb""#),
        (open("a\nb", "/dev/ttys004"), r#""a\nb""#),
        (open("notes", "/dev/ttys004\n"), r#""/dev/ttys004\n""#),
        (
            json!({ "operation": "read-terminal", "terminal": "\u{1b}[2J" }),
            r#""\u{1b}[2J""#,
        ),
        (
            json!({ "operation": "read-terminal", "terminal": "" }),
            "the name of a tmux session is not empty",
        ),
    ];

    for (request, named) in refused {
        let error = serde_json::from_value::<SessionsOperation>(request).unwrap_err();
        assert!(error.to_string().contains(named), "{error}");
    }
}

#[test]
fn starting_pruning_and_reading_answer_what_they_came_to() {
    let session = list().sessions.remove(0);
    let written = serde_json::to_value(&session).unwrap();

    is_written_as(
        StartedTerminal {
            outcome: TerminalOutcome::Started,
            session: session.clone(),
        },
        json!({ "outcome": "started", "session": written }),
    );
    is_written_as(TerminalOutcome::Ran, json!("ran"));
    is_written_as(
        Pruned {
            sessions: vec![session],
        },
        json!({ "sessions": [written] }),
    );
    is_written_as(
        Screen {
            text: "$ ls\n".to_owned(),
        },
        json!({ "text": "$ ls\n" }),
    );
}

fn terminal(name: &str) -> TerminalName {
    TerminalName::new(name).unwrap()
}

/// Checks that `error` is written as `written`, and read back.
fn is_written_as<E>(error: E, written: serde_json::Value)
where
    E: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    assert_eq!(serde_json::to_value(&error).unwrap(), written);
    assert_eq!(serde_json::from_value::<E>(written).unwrap(), error);
}

#[test]
fn a_command_of_two_lines_is_not_read() {
    let written = json!({ "directory": "/work", "command": "ls\nrm notes" });
    let refused = serde_json::from_value::<StartSession>(written).unwrap_err();
    assert!(refused.to_string().contains("one line"), "{refused}");
}

#[test]
fn every_other_error_is_named_by_its_error_key_and_says_what_it_is_about() {
    let reason = || "no server".to_owned();
    is_written_as(
        StartSessionError::DirectoryUnusable {
            directory: "/gone".into(),
            reason: reason(),
        },
        json!({ "error": "directory-unusable", "directory": "/gone", "reason": "no server" }),
    );
    is_written_as(
        StartSessionError::NotStarted { reason: reason() },
        json!({ "error": "not-started", "reason": "no server" }),
    );
    is_written_as(
        StartSessionError::NotKnown { reason: reason() },
        json!({ "error": "not-known", "reason": "no server" }),
    );
    is_written_as(
        RenameSessionError::UnknownSession,
        json!({ "error": "unknown-session" }),
    );
    is_written_as(
        RenameSessionError::NameTaken {
            name: name_of("login"),
        },
        json!({ "error": "name-taken", "name": "login" }),
    );
    is_written_as(
        RenameSessionError::NotRenamed { reason: reason() },
        json!({ "error": "not-renamed", "reason": "no server" }),
    );
    is_written_as(
        RenameSessionError::NotKnown { reason: reason() },
        json!({ "error": "not-known", "reason": "no server" }),
    );
    for (error, name) in [
        (SetMainSessionError::NotYours, "not-yours"),
        (SetMainSessionError::UnknownSession, "unknown-session"),
        (SetMainSessionError::InNoWorkspace, "in-no-workspace"),
    ] {
        is_written_as(error, json!({ "error": name }));
    }
    is_written_as(
        SetMainSessionError::NotSaved { reason: reason() },
        json!({ "error": "not-saved", "reason": "no server" }),
    );
    is_written_as(
        EndSessionError::UnknownSession,
        json!({ "error": "unknown-session" }),
    );
    is_written_as(
        EndSessionError::NotEnded { reason: reason() },
        json!({ "error": "not-ended", "reason": "no server" }),
    );
    is_written_as(
        EndSessionError::TerminalLeft {
            terminal: "notes".to_owned(),
            reason: reason(),
        },
        json!({ "error": "terminal-left", "terminal": "notes", "reason": "no server" }),
    );
}

#[test]
fn a_shell_is_named_by_its_directory_and_answered_by_what_tmux_calls_it() {
    let start = StartShell {
        directory: "/git/komrade/main".into(),
    };
    let unusable =
        json!({ "error": "directory-unusable", "directory": "/gone", "reason": "it is not there" });

    assert_eq!(
        serde_json::to_value(OperationRequest::new(&start)).unwrap(),
        json!({ "operation": "start-shell", "directory": "/git/komrade/main" })
    );
    is_written_as(
        TerminalOf::Shell {
            directory: "/git/komrade/main".into(),
        },
        json!({ "kind": "shell", "directory": "/git/komrade/main" }),
    );
    is_written_as(
        StartedShell {
            outcome: TerminalOutcome::Started,
            terminal: "main".to_owned(),
        },
        json!({ "outcome": "started", "terminal": "main" }),
    );
    is_written_as(
        StartShellError::DirectoryUnusable {
            directory: "/gone".into(),
            reason: "it is not there".to_owned(),
        },
        unusable.clone(),
    );
    is_written_as(
        OpenTerminalError::DirectoryUnusable {
            directory: "/gone".into(),
            reason: "it is not there".to_owned(),
        },
        unusable,
    );
    is_written_as(
        StartShellError::NotKnown {
            reason: "tmux hangs".to_owned(),
        },
        json!({ "error": "not-known", "reason": "tmux hangs" }),
    );
    is_written_as(
        StartShellError::NotStarted {
            reason: "no server".to_owned(),
        },
        json!({ "error": "not-started", "reason": "no server" }),
    );
}

#[test]
fn every_error_about_a_terminal_and_of_pruning_is_named_by_its_error_key() {
    let reason = || "no server".to_owned();
    let not_kept = || "komrade/fix-inbox/claude".to_owned();
    let gone = json!({ "error": "directory-gone", "directory": "/gone" });
    let unreachable = json!({
        "error": "directory-unreachable",
        "directory": "/disk/one",
        "reason": "no server",
    });
    is_written_as(
        StartTerminalError::DirectoryUnreachable {
            directory: "/disk/one".into(),
            reason: reason(),
        },
        unreachable.clone(),
    );
    is_written_as(
        OpenTerminalError::DirectoryUnreachable {
            directory: "/disk/one".into(),
            reason: reason(),
        },
        unreachable,
    );
    let started_not_kept = json!({
        "error": "started-not-kept",
        "terminal": "komrade/fix-inbox/claude",
        "reason": "no server",
    });
    is_written_as(
        PruneSessionsError::NotPruned {
            pruned: vec![SessionId::from(SESSION)],
            reason: reason(),
        },
        json!({ "error": "not-pruned", "pruned": [SESSION], "reason": "no server" }),
    );
    is_written_as(
        StartTerminalError::UnknownSession,
        json!({ "error": "unknown-session" }),
    );
    is_written_as(
        StartTerminalError::DirectoryGone {
            directory: "/gone".into(),
        },
        gone.clone(),
    );
    is_written_as(
        StartTerminalError::NotKnown {
            reason: "tmux hangs".to_owned(),
        },
        json!({ "error": "not-known", "reason": "tmux hangs" }),
    );
    is_written_as(
        StartTerminalError::NotStarted { reason: reason() },
        json!({ "error": "not-started", "reason": "no server" }),
    );
    is_written_as(
        StartTerminalError::StartedNotKept {
            terminal: not_kept(),
            reason: reason(),
        },
        started_not_kept.clone(),
    );
    is_written_as(
        OpenTerminalError::UnknownSession,
        json!({ "error": "unknown-session" }),
    );
    is_written_as(
        OpenTerminalError::UnknownTerminal,
        json!({ "error": "unknown-terminal" }),
    );
    is_written_as(
        OpenTerminalError::DirectoryGone {
            directory: "/gone".into(),
        },
        gone,
    );
    is_written_as(
        OpenTerminalError::NotKnown {
            reason: "tmux hangs".to_owned(),
        },
        json!({ "error": "not-known", "reason": "tmux hangs" }),
    );
    is_written_as(
        OpenTerminalError::NotStarted { reason: reason() },
        json!({ "error": "not-started", "reason": "no server" }),
    );
    is_written_as(
        OpenTerminalError::StartedNotKept {
            terminal: not_kept(),
            reason: reason(),
        },
        started_not_kept,
    );
    is_written_as(
        OpenTerminalError::NotShown { reason: reason() },
        json!({ "error": "not-shown", "reason": "no server" }),
    );
    is_written_as(
        ReadTerminalError::UnknownTerminal,
        json!({ "error": "unknown-terminal" }),
    );
    is_written_as(
        ReadTerminalError::NotRead { reason: reason() },
        json!({ "error": "not-read", "reason": "no server" }),
    );
    is_written_as(
        WhatRunsError::UnknownSession,
        json!({ "error": "unknown-session" }),
    );
    is_written_as(
        WhatRunsError::NotKnown { reason: reason() },
        json!({ "error": "not-known", "reason": "no server" }),
    );
}

#[test]
fn what_runs_in_a_session_is_a_word() {
    is_written_as(Running::Nothing, json!({ "running": "nothing" }));
    is_written_as(Running::AProgram, json!({ "running": "a-program" }));
}

fn list() -> SessionList {
    SessionList {
        sessions: vec![
            Session {
                id: SessionId::from(SESSION),
                place: workspace("komrade/fix-inbox"),
                name: "claude".to_owned(),
                terminal: "komrade/fix-inbox/claude".to_owned(),
                state: TerminalState::Live,
                directory: "/git/komrade/fix-inbox".into(),
                branch: Some("fix/inbox".to_owned()),
                prompt: Some("fix the inbox".to_owned()),
                started_at: "2026-12-23T09:15:00Z".parse().unwrap(),
                agent: Some(Agent {
                    cli: AgentCli::Claude,
                    status: AgentState::Blocked {
                        on: Some(BlockedOn::Permission),
                    },
                    since: "2026-12-23T09:20:00Z".parse().unwrap(),
                }),
                conversation: Some(Conversation {
                    cli: AgentCli::Claude,
                    id: "7c41e0b2".to_owned(),
                }),
                role: komrade_sessions_api::SessionRole::Main,
            },
            Session {
                id: SessionId::from("e5f6a7b8"),
                place: Place::Free,
                name: "Notes_2".to_owned(),
                terminal: "Notes_2".to_owned(),
                state: TerminalState::Down,
                directory: "/home/tom/notes".into(),
                branch: None,
                prompt: None,
                started_at: "2026-12-22T17:00:00Z".parse().unwrap(),
                agent: None,
                conversation: None,
                role: komrade_sessions_api::SessionRole::Other,
            },
        ],
        terminals: vec![Terminal {
            name: "scratch".to_owned(),
            place: Place::Home {
                komrade: "yuri".parse().unwrap(),
            },
            directory: "/home/tom/yuri".into(),
            started_by: StartedBy::NotKnown,
            is_shell: false,
            attached: true,
            windows: vec![Window {
                index: 1,
                name: "vim".to_owned(),
                active: true,
            }],
        }],
    }
}

#[test]
fn the_list_says_where_each_session_lives_what_it_is_called_and_how_its_terminal_stands() {
    is_written_as(
        list(),
        json!({
            "sessions": [
                {
                    "id": SESSION,
                    "place": { "kind": "workspace", "workspace": "komrade/fix-inbox" },
                    "name": "claude",
                    "terminal": "komrade/fix-inbox/claude",
                    "state": "live",
                    "directory": "/git/komrade/fix-inbox",
                    "branch": "fix/inbox",
                    "prompt": "fix the inbox",
                    "started_at": "2026-12-23T09:15:00Z",
                    "agent": {
                        "cli": "claude",
                        "status": { "state": "blocked", "on": "permission" },
                        "since": "2026-12-23T09:20:00Z",
                    },
                    "conversation": { "cli": "claude", "id": "7c41e0b2" },
                    "role": "main",
                },
                {
                    "id": "e5f6a7b8",
                    "place": { "kind": "free" },
                    "name": "Notes_2",
                    "terminal": "Notes_2",
                    "state": "down",
                    "directory": "/home/tom/notes",
                    "started_at": "2026-12-22T17:00:00Z",
                },
            ],
            "terminals": [{
                "name": "scratch",
                "place": { "kind": "home", "komrade": "yuri" },
                "directory": "/home/tom/yuri",
                "attached": true,
                "windows": [{ "index": 1, "name": "vim", "active": true }],
            }],
        }),
    );
    let shell = Terminal {
        started_by: StartedBy::Komrade,
        is_shell: false,
        windows: Vec::new(),
        ..list().terminals.remove(0)
    };
    is_written_as(
        shell,
        json!({
            "name": "scratch",
            "place": { "kind": "home", "komrade": "yuri" },
            "directory": "/home/tom/yuri",
            "started_by": "komrade",
            "attached": true,
            "windows": [],
        }),
    );
    is_written_as(TerminalState::Gone, json!("gone"));
    is_written_as(TerminalState::Unreachable, json!("unreachable"));
    is_written_as(TerminalState::Unknown, json!("unknown"));
}

#[test]
fn the_empty_state_of_an_older_daemon_is_no_list_without_sessions() {
    assert_eq!(
        serde_json::to_value(SessionList::default()).unwrap(),
        json!({ "sessions": [], "terminals": [] })
    );
    assert!(serde_json::from_value::<SessionList>(json!({})).is_err());
}

#[test]
fn an_address_that_is_no_workspace_is_no_place_in_one() {
    let read = serde_json::from_value::<Place>(json!({ "kind": "workspace", "workspace": "yuri" }));

    assert!(read.unwrap_err().to_string().contains("is no workspace"));
}

#[test]
fn a_change_says_what_one_part_of_the_list_is_now() {
    let SessionList {
        mut sessions,
        terminals,
    } = list();
    is_written_as(
        SessionListChange::SessionChanged {
            session: Box::new(sessions.remove(1)),
        },
        json!({
            "change": "session-changed",
            "session": {
                "id": "e5f6a7b8",
                "place": { "kind": "free" },
                "name": "Notes_2",
                "terminal": "Notes_2",
                "state": "down",
                "directory": "/home/tom/notes",
                "started_at": "2026-12-22T17:00:00Z",
            },
        }),
    );
    is_written_as(
        SessionListChange::SessionRemoved {
            id: SessionId::from(SESSION),
        },
        json!({ "change": "session-removed", "id": SESSION }),
    );
    is_written_as(
        SessionListChange::TerminalsChanged { terminals },
        json!({
            "change": "terminals-changed",
            "terminals": [{
                "name": "scratch",
                "place": { "kind": "home", "komrade": "yuri" },
                "directory": "/home/tom/yuri",
                "attached": true,
                "windows": [{ "index": 1, "name": "vim", "active": true }],
            }],
        }),
    );
}

#[test]
fn the_changes_from_one_list_to_another_make_it_that_list() {
    let earlier = list();
    let mut later = list();
    later.sessions[0].state = TerminalState::Down;
    later.sessions[1].id = SessionId::from("0099aabb");
    later.sessions.swap(0, 1);
    later.terminals.clear();

    let changes = earlier.changes_to(&later);
    let mut applied = earlier;
    for change in changes.clone() {
        applied.apply(change);
    }

    assert_eq!(changes.len(), 4);
    assert_eq!(applied, later);
    assert_eq!(later.changes_to(&later), []);
}

#[test]
fn the_worktree_of_a_session_is_made_and_removed_by_operations_of_their_own() {
    let start = |branch: Option<&str>| StartSessionInWorktree {
        directory: "/git/komrade/main".into(),
        prompt: Some("fix the inbox".to_owned()),
        branch: branch.map(Into::into),
    };
    let end = |lose| EndSessionWithWorktree {
        id: SessionId::from(SESSION),
        caller: None,
        lose,
    };
    let work = WorkToLose {
        uncommitted: 2,
        unpushed: 1,
        head: Some("1a2b3c".to_owned()),
        ..WorkToLose::default()
    };

    assert_eq!(
        serde_json::to_value(OperationRequest::new(&start(Some("fix/inbox")))).unwrap(),
        json!({
            "operation": "start-session-in-worktree",
            "directory": "/git/komrade/main",
            "prompt": "fix the inbox",
            "branch": "fix/inbox",
        })
    );
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&end(None))).unwrap(),
        json!({ "operation": "end-session-with-worktree", "id": SESSION })
    );
    let agreed = json!({
        "operation": "end-session-with-worktree",
        "id": SESSION,
        "lose": { "uncommitted": 2, "unpushed": 1, "only_tagged": 0, "head": "1a2b3c" },
    });
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&end(Some(work.clone())))).unwrap(),
        agreed
    );
    assert_eq!(
        serde_json::from_value::<SessionsOperation>(agreed).unwrap(),
        SessionsOperation::EndSessionWithWorktree(end(Some(work)))
    );
}

#[test]
fn why_a_worktree_is_not_made_or_does_not_go_is_said_by_its_case() {
    let directory = || "/git/komrade/fix-inbox".into();
    is_written_as(
        StartSessionError::WorktreeNotMade {
            reason: "no repository".to_owned(),
        },
        json!({ "error": "worktree-not-made", "reason": "no repository" }),
    );
    is_written_as(
        EndSessionError::WorkWouldBeLost {
            directory: directory(),
            lose: Box::new(WorkToLose {
                nested: vec![
                    NestedRepository {
                        path: "/git/komrade/fix-inbox/vendor".into(),
                        not_read: Some("denied".to_owned()),
                        ..NestedRepository::default()
                    },
                    NestedRepository {
                        path: "/git/komrade/fix-inbox/inner".into(),
                        folder_of: Some("kp/inner".parse().unwrap()),
                        ..NestedRepository::default()
                    },
                ],
                worktrees: ["/git/elsewhere".into()].into(),
                not_read: Some("its clone is gone".to_owned()),
                ..WorkToLose::default()
            }),
        },
        json!({
            "error": "work-would-be-lost",
            "directory": "/git/komrade/fix-inbox",
            "lose": {
                "uncommitted": 0,
                "unpushed": 0,
                "only_tagged": 0,
                "nested": [{
                    "path": "/git/komrade/fix-inbox/vendor",
                    "uncommitted": 0,
                    "unpushed": 0,
                    "only_tagged": 0,
                    "not_read": "denied",
                }, {
                    "path": "/git/komrade/fix-inbox/inner",
                    "uncommitted": 0,
                    "unpushed": 0,
                    "only_tagged": 0,
                    "folder_of": "kp/inner",
                }],
                "worktrees": ["/git/elsewhere"],
                "not_read": "its clone is gone",
            },
        }),
    );
    is_written_as(
        EndSessionError::InWorkspace {
            workspace: "komrade/fix-inbox".parse().unwrap(),
        },
        json!({ "error": "in-workspace", "workspace": "komrade/fix-inbox" }),
    );
    is_written_as(
        EndSessionError::HoldsSessions {
            terminals: vec!["notes".to_owned()],
        },
        json!({ "error": "holds-sessions", "terminals": ["notes"] }),
    );
    is_written_as(
        EndSessionError::WorktreeStays {
            directory: directory(),
            reason: "somebody locked it".to_owned(),
        },
        json!({
            "error": "worktree-stays",
            "directory": "/git/komrade/fix-inbox",
            "reason": "somebody locked it",
        }),
    );
}

#[test]
fn the_terminal_of_a_session_is_named_by_the_id_of_that() {
    let name = SessionTerminalName {
        id: SessionId::from(SESSION),
    };

    assert_eq!(<SessionTerminal as ByteSubject>::Feature::NAME, "sessions");
    assert_eq!(SessionTerminal::KIND, "terminal");
    assert_eq!(serde_urlencoded::to_string(&name).unwrap(), "id=a1b2c3d4");
    assert_eq!(
        serde_urlencoded::from_str::<SessionTerminalName>("id=a1b2c3d4").unwrap(),
        name
    );
}

#[test]
fn a_view_of_a_terminal_is_its_cells_and_whether_they_count() {
    let size = TerminalSize::new(120, 40).unwrap();
    for (sizing, written) in [(Sizing::Fits, "fits"), (Sizing::GivesWay, "gives-way")] {
        let view = TerminalView { size, sizing };
        let json = json!({ "columns": 120, "rows": 40, "sizing": written });

        assert_eq!(serde_json::to_value(view).unwrap(), json);
        assert_eq!(serde_json::from_value::<TerminalView>(json).unwrap(), view);
    }
}

#[test]
fn a_terminal_without_a_column_or_a_row_is_none() {
    let none = TerminalSizeError {
        columns: 0,
        rows: 40,
    };

    assert_eq!(TerminalSize::new(0, 40), Err(none));
    assert!(TerminalSize::new(120, 0).is_err());
    for refused in [
        json!({ "columns": 0, "rows": 40, "sizing": "fits" }),
        json!({ "columns": 120, "rows": 70000, "sizing": "fits" }),
        json!({ "columns": 120, "rows": 40 }),
    ] {
        assert!(serde_json::from_value::<TerminalView>(refused).is_err());
    }
}

#[test]
fn a_terminal_says_why_it_ended() {
    let not_shown = |reason: &str, lasts| TerminalEnd::NotShown {
        reason: reason.to_owned(),
        lasts,
    };
    for (end, json) in [
        (
            TerminalEnd::SessionEnded,
            json!({ "kind": "session-ended" }),
        ),
        (TerminalEnd::Detached, json!({ "kind": "detached" })),
        (
            not_shown("tmux is not there", Lasts::ForGood),
            json!({ "kind": "not-shown", "reason": "tmux is not there", "lasts": "for-good" }),
        ),
        (
            not_shown("tmux hangs", Lasts::ForNow),
            json!({ "kind": "not-shown", "reason": "tmux hangs", "lasts": "for-now" }),
        ),
    ] {
        assert_eq!(serde_json::to_value(&end).unwrap(), json);
        assert_eq!(serde_json::from_value::<TerminalEnd>(json).unwrap(), end);
    }
    // As an older daemon says it.
    let older = json!({ "kind": "not-shown", "reason": "tmux hangs" });
    assert_eq!(
        serde_json::from_value::<TerminalEnd>(older).unwrap(),
        not_shown("tmux hangs", Lasts::ForGood)
    );
}

#[test]
fn a_session_takes_what_it_proves_with_that_it_is_the_one_who_asks() {
    is_written_as(
        TakeSessionToken {
            session: SessionId::from(SESSION),
        },
        json!({ "session": SESSION }),
    );
    let token = |address: Option<&str>| SessionToken {
        token: Token::new("a1b2c3d4.5f0c").unwrap(),
        address: address.map(|address| address.parse().unwrap()),
    };
    is_written_as(
        token(Some("claude@kp/authz")),
        json!({ "token": "a1b2c3d4.5f0c", "address": "claude@kp/authz" }),
    );
    is_written_as(token(None), json!({ "token": "a1b2c3d4.5f0c" }));
    assert!(!format!("{:?}", token(None)).contains("5f0c"));
    is_written_as(
        TakeSessionTokenError::UnknownSession,
        json!({ "error": "unknown-session" }),
    );
    is_written_as(
        TakeSessionTokenError::NotGiven {
            reason: "no key".to_owned(),
        },
        json!({ "error": "not-given", "reason": "no key" }),
    );
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&WhoAmI {})).unwrap(),
        json!({ "operation": "who-am-i" })
    );
}
