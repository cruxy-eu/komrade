//! One example or more of everything that an entry can hold.

use komrade_journal::{
    Actor, AgentStatus, AskOutcome, AskedBecause, ForgeQuestion, Happened, Head, Kind, MessageKind,
    Points, PullRequestBecame, RepliesTo, ReviewNumber, Subject, Verdict, WaitsFor,
};
use komrade_kernel::{CommitId, ItemNumber, Repository, SessionAddress};

use crate::first_moment;

/// An example of each pattern of a type. It does not compile while a value of the type has none, and it panics when one
/// is of another pattern.
macro_rules! each {
    ($type:ty: $($pattern:pat => $example:expr,)+) => {{
        let _has_an_example = |value: &$type| match value {
            $($pattern => (),)+
        };
        vec![$({
            let example: $type = $example;
            assert!(matches!(example, $pattern), "{example:?}");
            example
        }),+]
    }};
}

fn repository() -> Repository {
    "github.com/acme/widgets".parse().expect("a repository")
}

fn item(number: u64) -> ItemNumber {
    ItemNumber::new(number).expect("a number")
}

fn commit(digit: &str) -> CommitId {
    CommitId::new(&digit.repeat(40)).expect("a commit")
}

fn session() -> SessionAddress {
    "claude@kp/0.19/api".parse().expect("an address")
}

fn actors() -> Vec<Actor> {
    each![Actor:
        Actor::Me => Actor::Me,
        Actor::Daemon => Actor::Daemon,
        Actor::Session { .. } => Actor::Session { address: session() },
    ]
}

fn subjects() -> Vec<Subject> {
    each![Subject:
        Subject::Forge { .. } => Subject::Forge {
            host: "github.com".parse().expect("a host"),
        },
        Subject::Change { .. } => Subject::Change {
            repository: repository(),
            branch: "feat/sign-in".parse().expect("a branch"),
        },
        Subject::Workspace { .. } => Subject::Workspace {
            address: "kp/0.19/api".parse().expect("an address"),
        },
        Subject::Session { address: Some(_), .. } => Subject::Session {
            id: "a1b2c3d4".into(),
            address: Some(session()),
        },
        Subject::Session { address: None, .. } => Subject::Session {
            id: "a1b2c3d4".into(),
            address: None,
        },
        Subject::Message { safehouse: Some(_), .. } => Subject::Message {
            id: "msg-7f3a9c-813".parse().expect("an ID"),
            safehouse: Some("sh-7f3a9c-811".parse().expect("an ID")),
        },
        Subject::Message { safehouse: None, .. } => Subject::Message {
            id: "msg-7f3a9c-813".parse().expect("an ID"),
            safehouse: None,
        },
    ]
}

fn questions() -> Vec<ForgeQuestion> {
    each![ForgeQuestion:
        ForgeQuestion::PullRequests => ForgeQuestion::PullRequests,
        ForgeQuestion::Merges { .. } => ForgeQuestion::Merges { branches: 7 },
        ForgeQuestion::Number { .. } => ForgeQuestion::Number {
            number: item(13),
            repositories: 2,
        },
        ForgeQuestion::Titles { .. } => ForgeQuestion::Titles { repositories: 3 },
        ForgeQuestion::Text { .. } => ForgeQuestion::Text {
            number: item(14),
            repository: repository(),
        },
        ForgeQuestion::Content { .. } => ForgeQuestion::Content {
            number: item(15),
            repository: repository(),
        },
    ]
}

fn reasons() -> Vec<AskedBecause> {
    each![AskedBecause:
        AskedBecause::BeganToWork => AskedBecause::BeganToWork,
        AskedBecause::PullRequestLookedAt => AskedBecause::PullRequestLookedAt,
        AskedBecause::ToldToAsk => AskedBecause::ToldToAsk,
        AskedBecause::BranchesJoined => AskedBecause::BranchesJoined,
        AskedBecause::SomebodyWaits => AskedBecause::SomebodyWaits,
    ]
}

fn outcomes() -> Vec<AskOutcome> {
    let points = Points {
        cost: 1,
        remaining: 4_821,
        limit: 5_000,
        resets_at: first_moment(),
    };
    each![AskOutcome:
        AskOutcome::Answered { points: Some(_) } => AskOutcome::Answered { points: Some(points) },
        AskOutcome::Answered { points: None } => AskOutcome::Answered { points: None },
        AskOutcome::NotSignedIn => AskOutcome::NotSignedIn,
        AskOutcome::MustWait { .. } => AskOutcome::MustWait { until: first_moment() },
        AskOutcome::Unreachable { points: Some(_) } => {
            AskOutcome::Unreachable { points: Some(points) }
        },
        AskOutcome::Unreachable { points: None } => AskOutcome::Unreachable { points: None },
    ]
}

fn heads() -> Vec<Head> {
    each![Head:
        Head::Local => Head::Local,
        Head::Pushed => Head::Pushed,
    ]
}

fn became() -> Vec<PullRequestBecame> {
    each![PullRequestBecame:
        PullRequestBecame::Came => PullRequestBecame::Came,
        PullRequestBecame::Went => PullRequestBecame::Went,
        PullRequestBecame::Merged { .. } => PullRequestBecame::Merged {
            head: commit("a"),
            at: first_moment(),
        },
        PullRequestBecame::ChecksEnded { .. } => PullRequestBecame::ChecksEnded {
            passed: 12,
            failed: 1,
            running: 2,
        },
    ]
}

fn statuses() -> Vec<AgentStatus> {
    let on = |on| AgentStatus::Blocked { on };
    let mut statuses = each![AgentStatus:
        AgentStatus::NoStatus => AgentStatus::NoStatus,
        AgentStatus::Idle => AgentStatus::Idle,
        AgentStatus::Working => AgentStatus::Working,
        AgentStatus::Done => AgentStatus::Done,
        AgentStatus::Failed => AgentStatus::Failed,
        AgentStatus::Blocked { .. } => on(None),
    ];
    let waits = each![WaitsFor:
        WaitsFor::Permission => WaitsFor::Permission,
        WaitsFor::Question => WaitsFor::Question,
        WaitsFor::Login => WaitsFor::Login,
    ];
    statuses.extend(waits.into_iter().map(|it| on(Some(it))));
    statuses
}

fn message_kinds() -> Vec<MessageKind> {
    each![MessageKind:
        MessageKind::Note => MessageKind::Note,
        MessageKind::Escalation => MessageKind::Escalation,
    ]
}

fn replies() -> Vec<RepliesTo> {
    each![RepliesTo:
        RepliesTo::Message(_) => {
            RepliesTo::Message("msg-7f3a9c-812".parse().expect("an ID"))
        },
        RepliesTo::Nothing => RepliesTo::Nothing,
        RepliesTo::NotKnown => RepliesTo::NotKnown,
    ]
}

/// One of each kind, with the first of whatever it can hold.
fn kinds() -> Vec<Kind> {
    let to = || "tom".parse().expect("an address");
    each![Kind:
        Kind::ForgeAsked { .. } => Kind::ForgeAsked {
            question: ForgeQuestion::PullRequests,
            because: AskedBecause::ToldToAsk,
            took_ms: 412,
            outcome: AskOutcome::NotSignedIn,
        },
        Kind::ChangeAppeared => Kind::ChangeAppeared,
        Kind::ChangeMoved { .. } => Kind::ChangeMoved {
            head: Head::Local,
            from: commit("a"),
            to: commit("b"),
        },
        Kind::ChangeLeft => Kind::ChangeLeft,
        Kind::VerdictGiven { .. } => Kind::VerdictGiven {
            review: ReviewNumber(2),
            verdict: Verdict::RequestChanges,
        },
        Kind::PullRequestChanged { .. } => Kind::PullRequestChanged {
            number: item(13),
            became: PullRequestBecame::Came,
        },
        Kind::WorkspacePlaced => Kind::WorkspacePlaced,
        Kind::WorkspaceAdopted => Kind::WorkspaceAdopted,
        Kind::WorkspaceArchived => Kind::WorkspaceArchived,
        Kind::WorkspaceRemoved => Kind::WorkspaceRemoved,
        Kind::WorkspaceWithdrawn => Kind::WorkspaceWithdrawn,
        Kind::SessionStarted => Kind::SessionStarted,
        Kind::SessionEnded => Kind::SessionEnded,
        Kind::MainSessionNamed => Kind::MainSessionNamed,
        Kind::SessionStatusChanged { .. } => Kind::SessionStatusChanged {
            from: AgentStatus::Working,
            to: AgentStatus::Done,
            became_at: first_moment(),
        },
        Kind::MessageSent { .. } => Kind::MessageSent {
            to: to(),
            of: MessageKind::Note,
            replies_to: RepliesTo::NotKnown,
        },
        Kind::MessageHandedOver { .. } => Kind::MessageHandedOver { to: to() },
        Kind::DaemonStarted { last_entry_at: Some(_) } => Kind::DaemonStarted {
            last_entry_at: Some(first_moment()),
        },
        Kind::DaemonStarted { last_entry_at: None } => Kind::DaemonStarted { last_entry_at: None },
        Kind::EventsMissed { .. } => Kind::EventsMissed { events: 3 },
    ]
}

/// Entries that hold everything that one can: every kind, every actor and subject, and every value in a kind.
pub fn all() -> Vec<Happened> {
    let mut all_kinds = kinds();
    for question in questions() {
        all_kinds.push(Kind::ForgeAsked {
            question,
            because: AskedBecause::ToldToAsk,
            took_ms: 0,
            outcome: AskOutcome::NotSignedIn,
        });
    }
    for because in reasons() {
        all_kinds.push(Kind::ForgeAsked {
            question: ForgeQuestion::PullRequests,
            because,
            took_ms: 0,
            outcome: AskOutcome::NotSignedIn,
        });
    }
    for outcome in outcomes() {
        all_kinds.push(Kind::ForgeAsked {
            question: ForgeQuestion::PullRequests,
            because: AskedBecause::ToldToAsk,
            took_ms: 0,
            outcome,
        });
    }
    all_kinds.extend(heads().into_iter().map(|head| Kind::ChangeMoved {
        head,
        from: commit("a"),
        to: commit("b"),
    }));
    all_kinds.extend(became().into_iter().map(|became| Kind::PullRequestChanged {
        number: item(13),
        became,
    }));
    all_kinds.extend(
        statuses()
            .into_iter()
            .map(|status| Kind::SessionStatusChanged {
                from: status,
                to: status,
                became_at: first_moment(),
            }),
    );
    all_kinds.extend(message_kinds().into_iter().map(|of| Kind::MessageSent {
        to: "claude@kp/api".parse().expect("an address"),
        of,
        replies_to: RepliesTo::NotKnown,
    }));
    all_kinds.extend(replies().into_iter().map(|replies_to| Kind::MessageSent {
        to: "kp/api".parse().expect("an address"),
        of: MessageKind::Note,
        replies_to,
    }));

    let of_kinds = all_kinds.into_iter().map(|kind| (None, None, kind));
    let of_actors = actors()
        .into_iter()
        .map(|it| (Some(it), None, Kind::ChangeLeft));
    let of_subjects = subjects()
        .into_iter()
        .map(|it| (None, Some(it), Kind::ChangeLeft));
    let all = of_kinds.chain(of_actors).chain(of_subjects);
    all.map(|(actor, subject, kind)| Happened {
        actor,
        subject,
        kind,
    })
    .collect()
}
