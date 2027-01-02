//! Which entry of the journal each event becomes.
//!
//! It is apart from the [routing](crate::control): that says which feature hears an event, and this whether it is kept.
//! No title, no prompt, no path and no text of a message gets into an entry.

use std::collections::BTreeSet;

use komrade_agents::{AgentState, BlockedOn};
use komrade_fleet::FleetEvent;
use komrade_journal::{
    Actor, AgentStatus, AskOutcome, AskedBecause, ForgeQuestion, Happened, Head, Kind, MessageKind,
    Points, PullRequestBecame, RepliesTo, ReviewNumber, Subject, Verdict, WaitsFor,
};
use komrade_kernel::{Address, AskedBy, ItemNumber, SessionAddress, SessionId};
use komrade_questions::QuestionsEvent;
use komrade_review::{
    self as review, ChangeHead, ChangeId, CheckCounts, ForgeAsked, KnownSince, PullRequestNews,
    PullRequestNumber, ReviewEvent,
};
use komrade_session::{Session, SessionsEvent};
use komrade_walkie_talkie::{Kind as MailKind, Moved, WalkieTalkieEvent};
use komrade_workspaces::{Placed, Workspace, WorkspacesEvent};

use crate::event::FeatureEvent;

/// What the entries need to know of the events before them.
#[derive(Debug, Default)]
pub(crate) struct Entries {
    /// The sessions that started in this run and did not end.
    started: BTreeSet<SessionId>,
    /// Whether an event was missed, which may have been the start of any session.
    missed_some: bool,
}

impl Entries {
    /// The entry that `event` becomes, or `None` when it is not kept.
    ///
    /// It names every event: a new one does not compile until it is decided here whether it is kept.
    /// `recorded` is every session that had a record as the daemon started, when that is known.
    pub(crate) fn of(
        &mut self,
        event: &FeatureEvent,
        recorded: Option<&BTreeSet<SessionId>>,
    ) -> Option<Happened> {
        match event {
            FeatureEvent::Review(event) => of_review(event),
            FeatureEvent::Workspaces(event) => of_workspaces(event),
            FeatureEvent::Sessions(event) => self.of_sessions(event, recorded),
            FeatureEvent::WalkieTalkie(event) => of_mail(event),
            // No kind of the journal is about a question of theirs yet: what I answered goes into the decision log.
            FeatureEvent::Questions(
                QuestionsEvent::QuestionAsked { .. }
                | QuestionsEvent::QuestionAnswered { .. }
                | QuestionsEvent::QuestionOver { .. },
            ) => None,
            // No kind of the journal is about a factory or a project.
            FeatureEvent::Fleet(
                FleetEvent::FactoryDeclared { .. }
                | FleetEvent::FactoryChanged { .. }
                | FleetEvent::FactoryRemoved { .. }
                | FleetEvent::ProjectDeclared { .. }
                | FleetEvent::ProjectChanged { .. }
                | FleetEvent::ProjectRemoved { .. }
                | FleetEvent::DirectoryStated { .. },
            ) => None,
        }
    }

    /// The entry that says that so many `events` did not reach the host.
    pub(crate) fn missed(&mut self, events: u64) -> Happened {
        self.missed_some = true;
        Happened {
            actor: Some(Actor::Daemon),
            subject: None,
            kind: Kind::EventsMissed { events },
        }
    }

    fn of_sessions(
        &mut self,
        event: &SessionsEvent,
        recorded: Option<&BTreeSet<SessionId>>,
    ) -> Option<Happened> {
        match event {
            SessionsEvent::SessionStarted {
                session,
                address,
                asked_by,
            } => {
                self.started.insert(session.id.clone());
                let actor = who_asked(asked_by);
                Some(about_session(actor, session, address, Kind::SessionStarted))
            }
            SessionsEvent::SessionEnded {
                session,
                address,
                asked_by,
            } => {
                // One whose terminal did not start keeps its record. It ends, and nobody said that it started.
                let had_started = self.started.remove(&session.id)
                    || self.missed_some
                    || recorded.is_none_or(|recorded| recorded.contains(&session.id));
                let actor = who_asked(asked_by);
                had_started.then(|| about_session(actor, session, address, Kind::SessionEnded))
            }
            // Which conversation it is in, and which address it has now, are states of a session that goes on.
            SessionsEvent::ConversationKept { .. }
            | SessionsEvent::SessionsPlaced { .. }
            | SessionsEvent::RecordsReadable => None,
            SessionsEvent::MainSessionNamed { session, address } => {
                let address = Some(address.clone());
                let kind = Kind::MainSessionNamed;
                Some(about_session(Some(Actor::Me), session, &address, kind))
            }
            SessionsEvent::SessionStatusChanged {
                session,
                address,
                change,
            } => {
                let became = Kind::SessionStatusChanged {
                    from: agent_status(change.from),
                    to: agent_status(change.to),
                    became_at: change.at,
                };
                Some(about_session(
                    by(address.as_ref()),
                    session,
                    address,
                    became,
                ))
            }
        }
    }
}

fn of_review(event: &ReviewEvent) -> Option<Happened> {
    match event {
        ReviewEvent::ChangeAppeared { change, known } => {
            is_news(*known).then(|| about_change(change, Kind::ChangeAppeared))
        }
        ReviewEvent::ChangeMoved {
            change,
            head,
            from: Some(from),
            commit,
            at: _,
        } => {
            let moved = Kind::ChangeMoved {
                head: match head {
                    ChangeHead::Local => Head::Local,
                    ChangeHead::Pushed => Head::Pushed,
                },
                from: from.clone(),
                to: commit.clone(),
            };
            Some(about_change(change, moved))
        }
        // The change has this head for the first time in this run: nothing moved.
        ReviewEvent::ChangeMoved { from: None, .. } => None,
        ReviewEvent::PullRequestChanged {
            change,
            news,
            at: _,
        } => {
            // The number is that of the news: the change may show another pull request.
            let (number, became) = match *news {
                PullRequestNews::Came { number, known } => {
                    is_news(known).then_some((number, PullRequestBecame::Came))?
                }
                PullRequestNews::Went { number } => (number, PullRequestBecame::Went),
                PullRequestNews::ChecksEnded { number, checks } => {
                    let CheckCounts {
                        passed,
                        failed,
                        running,
                    } = checks;
                    let ended = PullRequestBecame::ChecksEnded {
                        passed,
                        failed,
                        running,
                    };
                    (number, ended)
                }
                // Each comment on it makes one.
                PullRequestNews::Edited { number: _ } => return None,
            };
            Some(about_pull_request(change, number, became))
        }
        ReviewEvent::PullRequestMerged {
            change,
            pull_request,
            head,
            at,
            known,
        } => {
            let merged = PullRequestBecame::Merged {
                head: head.clone(),
                at: *at,
            };
            is_news(*known).then(|| about_pull_request(change, *pull_request, merged))
        }
        ReviewEvent::ChangeLeft { change } => Some(about_change(change, Kind::ChangeLeft)),
        ReviewEvent::ForgeAsked(asked) => Some(of_a_question(asked)),
        // More of what is an entry already, or of a pull request that the event does not name.
        ReviewEvent::MergeDescribed { .. } | ReviewEvent::UnmergedChanged { .. } => None,
        // One restack changes the base of many.
        ReviewEvent::BaseChanged { .. } => None,
        // The state that a question to the forge left.
        ReviewEvent::ForgeStatusChanged { .. } => None,
        // A fetch into review's own clone.
        ReviewEvent::HeadFetched { .. } => None,
        // Said when I look at a change.
        ReviewEvent::HeadCounted { .. } => None,
        // Said each time I look at a change.
        ReviewEvent::ChangeRead { .. } | ReviewEvent::ChangeMarkedUnread { .. } => None,
        ReviewEvent::ChangeReviewed {
            change,
            review,
            verdict,
            ..
        } => {
            let verdict = match verdict {
                review::Verdict::Comment => Verdict::Comment,
                review::Verdict::Approve => Verdict::Approve,
                review::Verdict::RequestChanges => Verdict::RequestChanges,
            };
            Some(Happened {
                actor: Some(Actor::Me),
                ..about_change(
                    change,
                    Kind::VerdictGiven {
                        review: ReviewNumber(review.0),
                        verdict,
                    },
                )
            })
        }
        // What `ChangeReviewed` said, also at a start.
        ReviewEvent::LastVerdictChanged { .. } => None,
        // How far I am in it, file by file.
        ReviewEvent::ChangeSeen { .. }
        | ReviewEvent::ChangeMarkedUnseen { .. }
        | ReviewEvent::FileViewed { .. }
        | ReviewEvent::ThreadsAnswered { .. }
        | ReviewEvent::FileMarkedUnviewed { .. } => None,
    }
}

/// The daemon asks a forge by itself: for whom is said in why it asked.
fn of_a_question(asked: &ForgeAsked) -> Happened {
    let ForgeAsked {
        host,
        question,
        because,
        took,
        outcome,
    } = asked;
    let question = match question {
        review::ForgeQuestion::PullRequests => ForgeQuestion::PullRequests,
        review::ForgeQuestion::Merges { branches } => ForgeQuestion::Merges {
            branches: *branches,
        },
        review::ForgeQuestion::Number {
            number,
            repositories,
        } => ForgeQuestion::Number {
            number: *number,
            repositories: *repositories,
        },
        review::ForgeQuestion::Titles { repositories } => ForgeQuestion::Titles {
            repositories: *repositories,
        },
        review::ForgeQuestion::Text { number, repository } => ForgeQuestion::Text {
            number: *number,
            repository: repository.clone(),
        },
        review::ForgeQuestion::Content { number, repository } => ForgeQuestion::Content {
            number: *number,
            repository: repository.clone(),
        },
    };
    let because = match because {
        review::AskedBecause::BeganToWork => AskedBecause::BeganToWork,
        review::AskedBecause::PullRequestLookedAt => AskedBecause::PullRequestLookedAt,
        review::AskedBecause::ToldToAsk => AskedBecause::ToldToAsk,
        review::AskedBecause::BranchesJoined => AskedBecause::BranchesJoined,
        review::AskedBecause::SomebodyWaits => AskedBecause::SomebodyWaits,
    };
    let outcome = match outcome {
        review::AskOutcome::Answered { points } => AskOutcome::Answered {
            points: points.map(spent),
        },
        review::AskOutcome::NotSignedIn => AskOutcome::NotSignedIn,
        review::AskOutcome::MustWait { until } => AskOutcome::MustWait { until: *until },
        review::AskOutcome::Unreachable { points } => AskOutcome::Unreachable {
            points: points.map(spent),
        },
    };
    Happened {
        actor: Some(Actor::Daemon),
        subject: Some(Subject::Forge { host: host.clone() }),
        kind: Kind::ForgeAsked {
            question,
            because,
            // A question takes no time at all when the clock was set back meanwhile.
            took_ms: took.num_milliseconds().try_into().unwrap_or(0),
            outcome,
        },
    }
}

fn spent(points: review::Points) -> Points {
    let review::Points {
        cost,
        remaining,
        limit,
        resets_at,
    } = points;
    Points {
        cost,
        remaining,
        limit,
        resets_at,
    }
}

fn of_workspaces(event: &WorkspacesEvent) -> Option<Happened> {
    match event {
        WorkspacesEvent::WorkspacePlaced {
            workspace,
            how,
            asked_by,
        } => {
            let placed = match how {
                Placed::Started => Kind::WorkspacePlaced,
                Placed::Adopted => Kind::WorkspaceAdopted,
            };
            Some(about_workspace(who_asked(asked_by), workspace, placed))
        }
        // An entry said that it was placed, and none changes. Whoever asked for it did not ask for this.
        WorkspacesEvent::WorkspaceWithdrawn { workspace } => {
            let actor = Some(Actor::Daemon);
            Some(about_workspace(actor, workspace, Kind::WorkspaceWithdrawn))
        }
        WorkspacesEvent::WorkspaceArchived {
            workspace,
            asked_by,
        } => {
            let actor = who_asked(asked_by);
            Some(about_workspace(actor, workspace, Kind::WorkspaceArchived))
        }
        WorkspacesEvent::WorkspaceRemoved {
            workspace,
            asked_by,
        } => {
            let actor = who_asked(asked_by);
            Some(about_workspace(actor, workspace, Kind::WorkspaceRemoved))
        }
        // It names a path and nothing else.
        WorkspacesEvent::CheckoutRemoved { .. } => None,
        // A state, and nothing that happened.
        WorkspacesEvent::TreeStated { .. } => None,
    }
}

fn of_mail(event: &WalkieTalkieEvent) -> Option<Happened> {
    match event {
        WalkieTalkieEvent::MessageSent(moved) => {
            let Moved {
                message,
                safehouse,
                from,
                to,
                kind,
                replies_to,
                at: _,
            } = moved;
            Some(Happened {
                actor: sender(from),
                subject: Some(Subject::Message {
                    id: message.clone(),
                    safehouse: Some(safehouse.clone()),
                }),
                kind: Kind::MessageSent {
                    to: to.clone(),
                    of: match kind {
                        MailKind::Note => MessageKind::Note,
                        MailKind::Escalation => MessageKind::Escalation,
                    },
                    replies_to: match replies_to {
                        Some(message) => RepliesTo::Message(message.clone()),
                        None => RepliesTo::Nothing,
                    },
                },
            })
        }
        // Both sides are this daemon, which said that it was sent.
        WalkieTalkieEvent::MessageArrived(_) | WalkieTalkieEvent::AgentWentOn { .. } => None,
        WalkieTalkieEvent::MessageHandedOver {
            message,
            to,
            session: _,
            at: _,
        } => Some(Happened {
            actor: Some(Actor::Daemon),
            subject: Some(Subject::Message {
                id: message.clone(),
                safehouse: None,
            }),
            kind: Kind::MessageHandedOver { to: to.clone() },
        }),
    }
}

fn is_news(known: KnownSince) -> bool {
    match known {
        KnownSince::BeforeTheStart => false,
        KnownSince::ThisRun => true,
    }
}

fn who_asked(asked_by: &AskedBy) -> Option<Actor> {
    match asked_by {
        AskedBy::Me => Some(Actor::Me),
        AskedBy::Session { id: _, address } => by(address.as_deref()),
        AskedBy::Nobody => Some(Actor::Daemon),
    }
}

/// The session at `address`. One in no workspace has no name that an entry could call it by.
fn by(address: Option<&SessionAddress>) -> Option<Actor> {
    address.cloned().map(|address| Actor::Session { address })
}

/// Who sent a message from `address`. A name alone is mine: no Komrade writes yet.
fn sender(address: &Address) -> Option<Actor> {
    match address {
        Address::Name { .. } => Some(Actor::Me),
        Address::Session { session, workspace } => Some(Actor::Session {
            address: SessionAddress {
                session: session.clone(),
                workspace: workspace.clone(),
            },
        }),
        // Nobody writes as a workspace.
        Address::Workspace { .. } => None,
    }
}

fn about_change(change: &ChangeId, kind: Kind) -> Happened {
    Happened {
        actor: None,
        subject: Some(Subject::Change {
            repository: change.repository.clone(),
            branch: change.branch.clone(),
        }),
        kind,
    }
}

fn about_pull_request(
    change: &ChangeId,
    number: PullRequestNumber,
    became: PullRequestBecame,
) -> Happened {
    let number = ItemNumber::new(number.get()).expect("the number of a pull request is not 0");
    about_change(change, Kind::PullRequestChanged { number, became })
}

fn about_workspace(actor: Option<Actor>, workspace: &Workspace, kind: Kind) -> Happened {
    Happened {
        actor,
        subject: Some(Subject::Workspace {
            address: workspace.parts().address.clone(),
        }),
        kind,
    }
}

fn agent_status(state: Option<AgentState>) -> AgentStatus {
    match state {
        None => AgentStatus::NoStatus,
        Some(AgentState::Idle) => AgentStatus::Idle,
        Some(AgentState::Working) => AgentStatus::Working,
        Some(AgentState::Done) => AgentStatus::Done,
        Some(AgentState::Error) => AgentStatus::Failed,
        Some(AgentState::Blocked { on }) => AgentStatus::Blocked {
            on: on.map(|on| match on {
                BlockedOn::Permission => WaitsFor::Permission,
                BlockedOn::Question => WaitsFor::Question,
                BlockedOn::Auth => WaitsFor::Login,
            }),
        },
    }
}

fn about_session(
    actor: Option<Actor>,
    session: &Session,
    address: &Option<SessionAddress>,
    kind: Kind,
) -> Happened {
    Happened {
        actor,
        subject: Some(Subject::Session {
            id: session.id.clone(),
            address: address.clone(),
        }),
        kind,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use komrade_workspaces::{WorkspaceDir, WorkspaceTitle};
    use komrade_workspaces_conformance::a_workspace;

    use super::*;

    /// In every text that no entry may hold.
    const SECRET: &str = "zebra";

    fn change() -> ChangeId {
        ChangeId {
            repository: "github.com/acme/widgets".parse().unwrap(),
            branch: "fix-inbox".parse().unwrap(),
        }
    }

    fn commit(digit: &str) -> komrade_kernel::CommitId {
        digit.repeat(40).parse().unwrap()
    }

    fn number(number: u64) -> PullRequestNumber {
        PullRequestNumber::new(number).unwrap()
    }

    fn at() -> chrono::DateTime<chrono::Utc> {
        "2026-12-28T13:59:12Z".parse().unwrap()
    }

    fn workspace() -> Workspace {
        a_workspace("kp/api", |it| {
            it.directory = WorkspaceDir::new(Path::new(SECRET)).unwrap();
            it.title = WorkspaceTitle::new(SECRET).unwrap();
            it.prompt = Some(SECRET.to_owned());
        })
    }

    fn session(id: &str) -> Session {
        Session::builder()
            .id(id)
            .path(format!("/projects/{SECRET}"))
            .branch("fix-inbox")
            .prompt(SECRET)
            .created_at(at())
            .build()
    }

    fn started(id: &str) -> FeatureEvent {
        FeatureEvent::Sessions(Box::new(SessionsEvent::SessionStarted {
            session: session(id),
            address: None,
            asked_by: AskedBy::Me,
        }))
    }

    fn ended(id: &str) -> FeatureEvent {
        FeatureEvent::Sessions(Box::new(SessionsEvent::SessionEnded {
            session: session(id),
            address: Some("claude@kp/api".parse().unwrap()),
            asked_by: AskedBy::Me,
        }))
    }

    /// The entry of an event before which nothing happened, on a machine that had no session.
    fn entry(event: FeatureEvent) -> Option<Happened> {
        let entry = Entries::default().of(&event, Some(&BTreeSet::new()));
        assert!(!format!("{entry:?}").contains(SECRET), "{entry:?}");
        entry
    }

    fn kind(event: FeatureEvent) -> Option<Kind> {
        entry(event).map(|happened| happened.kind)
    }

    fn of_mail(event: WalkieTalkieEvent) -> FeatureEvent {
        FeatureEvent::WalkieTalkie(Box::new(event))
    }

    fn merged(known: KnownSince) -> ReviewEvent {
        ReviewEvent::PullRequestMerged {
            change: change(),
            pull_request: number(7),
            head: commit("c"),
            at: at(),
            known,
        }
    }

    fn news(news: PullRequestNews) -> ReviewEvent {
        ReviewEvent::PullRequestChanged {
            change: change(),
            news,
            at: Some(at()),
        }
    }

    #[test]
    fn what_happens_to_a_change_is_an_entry_about_that_change() {
        let subject = Subject::Change {
            repository: change().repository,
            branch: change().branch,
        };
        let moved = |head| ReviewEvent::ChangeMoved {
            change: change(),
            head,
            from: Some(commit("a")),
            commit: commit("b"),
            at: at(),
        };
        let to = |head| Kind::ChangeMoved {
            head,
            from: commit("a"),
            to: commit("b"),
        };
        for (event, kind) in [
            (
                ReviewEvent::ChangeAppeared {
                    change: change(),
                    known: KnownSince::ThisRun,
                },
                Kind::ChangeAppeared,
            ),
            (moved(ChangeHead::Local), to(Head::Local)),
            (moved(ChangeHead::Pushed), to(Head::Pushed)),
            (
                ReviewEvent::ChangeLeft { change: change() },
                Kind::ChangeLeft,
            ),
        ] {
            let expected = Happened {
                actor: None,
                subject: Some(subject.clone()),
                kind,
            };
            assert_eq!(entry(FeatureEvent::Review(event)), Some(expected));
        }
    }

    #[test]
    fn a_finished_review_is_a_verdict_that_i_gave() {
        for (given, verdict) in [
            (review::Verdict::Comment, Verdict::Comment),
            (review::Verdict::Approve, Verdict::Approve),
            (review::Verdict::RequestChanges, Verdict::RequestChanges),
        ] {
            let reviewed = ReviewEvent::ChangeReviewed {
                review: komrade_review::ReviewId(3),
                change: change(),
                head: commit("a"),
                verdict: given,
                at: at(),
            };
            let entry = entry(FeatureEvent::Review(reviewed)).unwrap();
            assert_eq!(entry.actor, Some(Actor::Me));
            assert_eq!(
                entry.kind,
                Kind::VerdictGiven {
                    review: ReviewNumber(3),
                    verdict
                }
            );
        }
    }

    #[test]
    fn the_number_of_a_pull_request_is_that_of_the_news() {
        let checks = CheckCounts {
            passed: 4,
            failed: 1,
            running: 0,
        };
        let merged = merged(KnownSince::ThisRun);
        for (event, expected, became) in [
            (
                news(PullRequestNews::Came {
                    number: number(13),
                    known: KnownSince::ThisRun,
                }),
                13,
                PullRequestBecame::Came,
            ),
            (
                news(PullRequestNews::Went { number: number(12) }),
                12,
                PullRequestBecame::Went,
            ),
            (
                news(PullRequestNews::ChecksEnded {
                    number: number(14),
                    checks,
                }),
                14,
                PullRequestBecame::ChecksEnded {
                    passed: 4,
                    failed: 1,
                    running: 0,
                },
            ),
            (
                merged,
                7,
                PullRequestBecame::Merged {
                    head: commit("c"),
                    at: at(),
                },
            ),
        ] {
            let number = ItemNumber::new(expected).unwrap();
            assert_eq!(
                kind(FeatureEvent::Review(event)),
                Some(Kind::PullRequestChanged { number, became })
            );
        }
    }

    #[test]
    fn what_was_there_before_the_start_and_what_is_only_a_state_makes_no_entry() {
        for event in [
            ReviewEvent::ChangeAppeared {
                change: change(),
                known: KnownSince::BeforeTheStart,
            },
            ReviewEvent::ChangeMoved {
                change: change(),
                head: ChangeHead::Pushed,
                from: None,
                commit: commit("b"),
                at: at(),
            },
            news(PullRequestNews::Came {
                number: number(13),
                known: KnownSince::BeforeTheStart,
            }),
            merged(KnownSince::BeforeTheStart),
            news(PullRequestNews::Edited { number: number(13) }),
            ReviewEvent::ChangeMarkedUnread { change: change() },
            ReviewEvent::FileViewed {
                change: change(),
                path: "src/lib.rs".into(),
            },
        ] {
            assert_eq!(kind(FeatureEvent::Review(event)), None);
        }
        let of_sessions = [
            SessionsEvent::RecordsReadable,
            SessionsEvent::ConversationKept {
                id: "a1b2c3d4".into(),
            },
            SessionsEvent::SessionsPlaced {
                ids: vec!["a1b2c3d4".into()],
            },
        ];
        for event in of_sessions {
            assert_eq!(kind(FeatureEvent::Sessions(Box::new(event))), None);
        }
    }

    #[test]
    fn what_happens_to_a_workspace_names_its_address_and_nothing_it_was_started_with() {
        let placed = |how| WorkspacesEvent::WorkspacePlaced {
            workspace: workspace(),
            how,
            asked_by: AskedBy::Me,
        };
        for (event, kind) in [
            (placed(Placed::Started), Kind::WorkspacePlaced),
            (placed(Placed::Adopted), Kind::WorkspaceAdopted),
            (
                WorkspacesEvent::WorkspaceWithdrawn {
                    workspace: workspace(),
                },
                Kind::WorkspaceWithdrawn,
            ),
            (
                WorkspacesEvent::WorkspaceArchived {
                    workspace: workspace(),
                    asked_by: AskedBy::Me,
                },
                Kind::WorkspaceArchived,
            ),
            (
                WorkspacesEvent::WorkspaceRemoved {
                    workspace: workspace(),
                    asked_by: AskedBy::Me,
                },
                Kind::WorkspaceRemoved,
            ),
        ] {
            // komrade withdraws one by itself, whoever asked for it.
            let actor = match kind {
                Kind::WorkspaceWithdrawn => Actor::Daemon,
                _ => Actor::Me,
            };
            let expected = Happened {
                actor: Some(actor),
                subject: Some(Subject::Workspace {
                    address: "kp/api".parse().unwrap(),
                }),
                kind,
            };
            let event = FeatureEvent::Workspaces(Box::new(event));
            assert_eq!(entry(event), Some(expected));
        }
    }

    #[test]
    fn what_an_agent_became_is_done_by_its_session_and_one_without_an_address_is_its_id() {
        let blocked = |on| Some(AgentState::Blocked { on });
        let waits = |on| AgentStatus::Blocked { on };
        for (state, status) in [
            (blocked(None), waits(None)),
            (
                blocked(Some(BlockedOn::Permission)),
                waits(Some(WaitsFor::Permission)),
            ),
            (
                blocked(Some(BlockedOn::Question)),
                waits(Some(WaitsFor::Question)),
            ),
            (blocked(Some(BlockedOn::Auth)), waits(Some(WaitsFor::Login))),
            (Some(AgentState::Done), AgentStatus::Done),
            (Some(AgentState::Error), AgentStatus::Failed),
            (None, AgentStatus::NoStatus),
        ] {
            for address in [None, Some("claude@kp/api")] {
                let address: Option<SessionAddress> = address.map(|it| it.parse().unwrap());
                let event = SessionsEvent::SessionStatusChanged {
                    session: session("a1b2c3d4"),
                    address: address.clone(),
                    change: komrade_session::AgentStatusChange {
                        from: Some(AgentState::Working),
                        to: state,
                        at: at(),
                    },
                };
                let expected = Happened {
                    actor: address.clone().map(|address| Actor::Session { address }),
                    subject: Some(Subject::Session {
                        id: "a1b2c3d4".into(),
                        address,
                    }),
                    kind: Kind::SessionStatusChanged {
                        from: AgentStatus::Working,
                        to: status,
                        became_at: at(),
                    },
                };
                let event = FeatureEvent::Sessions(Box::new(event));
                assert_eq!(entry(event), Some(expected));
            }
        }
    }

    #[test]
    fn an_entry_is_by_whoever_asked_and_by_nobody_when_that_session_has_no_name() {
        let claude: SessionAddress = "claude@kp/api".parse().unwrap();
        let session_at = |address| AskedBy::Session {
            id: "e5f6a7b8".into(),
            address,
        };
        for (asked_by, actor) in [
            (AskedBy::Me, Some(Actor::Me)),
            (AskedBy::Nobody, Some(Actor::Daemon)),
            (
                session_at(Some(Box::new(claude.clone()))),
                Some(Actor::Session { address: claude }),
            ),
            (session_at(None), None),
        ] {
            let of_session = SessionsEvent::SessionStarted {
                session: session("a1b2c3d4"),
                address: None,
                asked_by: asked_by.clone(),
            };
            let of_workspace = WorkspacesEvent::WorkspaceRemoved {
                workspace: workspace(),
                asked_by,
            };
            for event in [
                FeatureEvent::Sessions(Box::new(of_session)),
                FeatureEvent::Workspaces(Box::new(of_workspace)),
            ] {
                assert_eq!(entry(event).unwrap().actor, actor);
            }
        }
    }

    #[test]
    fn that_i_named_a_main_session_is_an_entry_of_mine() {
        let address: SessionAddress = "claude@kp/api".parse().unwrap();
        let named = SessionsEvent::MainSessionNamed {
            session: session("a1b2c3d4"),
            address: address.clone(),
        };
        let expected = Happened {
            actor: Some(Actor::Me),
            subject: Some(Subject::Session {
                id: "a1b2c3d4".into(),
                address: Some(address),
            }),
            kind: Kind::MainSessionNamed,
        };
        assert_eq!(
            entry(FeatureEvent::Sessions(Box::new(named))),
            Some(expected)
        );
    }

    #[test]
    fn a_session_that_got_its_address_later_ends_as_the_one_that_started() {
        let mut entries = Entries::default();
        let none = BTreeSet::new();

        let start = entries.of(&started("a1b2c3d4"), Some(&none)).unwrap();
        let end = entries.of(&ended("a1b2c3d4"), Some(&none)).unwrap();

        let about = |address: Option<&str>| {
            Some(Subject::Session {
                id: "a1b2c3d4".into(),
                address: address.map(|address| address.parse().unwrap()),
            })
        };
        assert_eq!(
            (start.subject, start.kind),
            (about(None), Kind::SessionStarted)
        );
        let its_address = about(Some("claude@kp/api"));
        assert_eq!((end.subject, end.kind), (its_address, Kind::SessionEnded));
    }

    #[test]
    fn an_end_is_said_only_of_a_session_that_may_have_started() {
        let none = BTreeSet::new();
        assert_eq!(kind(ended("a1b2c3d4")), None, "its terminal never started");

        let recorded = BTreeSet::from(["a1b2c3d4".into()]);
        let of = |entries: &mut Entries, recorded| entries.of(&ended("a1b2c3d4"), recorded);
        assert!(of(&mut Entries::default(), Some(&recorded)).is_some());
        assert!(of(&mut Entries::default(), None).is_some());

        let mut entries = Entries::default();
        let missed = entries.missed(9);
        assert_eq!(missed.actor, Some(Actor::Daemon));
        assert_eq!(missed.kind, Kind::EventsMissed { events: 9 });
        assert!(of(&mut entries, Some(&none)).is_some());
    }

    #[test]
    fn a_message_that_was_sent_says_who_sent_it_and_one_handed_over_is_the_daemons() {
        let first = || {
            "msg-7f3a9c-812"
                .parse::<komrade_kernel::MessageId>()
                .unwrap()
        };
        let moved = |from: &str, kind, replies_to| Moved {
            message: "msg-7f3a9c-813".parse().unwrap(),
            safehouse: "sh-7f3a9c-813".parse().unwrap(),
            from: from.parse().unwrap(),
            to: "kp/api".parse().unwrap(),
            kind,
            replies_to,
            at: at(),
        };
        let agent = Actor::Session {
            address: "claude@kp/api".parse().unwrap(),
        };
        for (from, sent_as, actor, of, before) in [
            (
                "tom",
                MailKind::Note,
                Some(Actor::Me),
                MessageKind::Note,
                Some(first()),
            ),
            (
                "claude@kp/api",
                MailKind::Escalation,
                Some(agent),
                MessageKind::Escalation,
                None,
            ),
            ("kp/api", MailKind::Note, None, MessageKind::Note, None),
        ] {
            let expected = Happened {
                actor,
                subject: Some(Subject::Message {
                    id: "msg-7f3a9c-813".parse().unwrap(),
                    safehouse: Some("sh-7f3a9c-813".parse().unwrap()),
                }),
                kind: Kind::MessageSent {
                    to: "kp/api".parse().unwrap(),
                    of,
                    replies_to: match &before {
                        Some(message) => RepliesTo::Message(message.clone()),
                        None => RepliesTo::Nothing,
                    },
                },
            };
            let sent = WalkieTalkieEvent::MessageSent(moved(from, sent_as, before));
            assert_eq!(entry(of_mail(sent)), Some(expected));
        }
        let arrived = WalkieTalkieEvent::MessageArrived(moved("tom", MailKind::Note, None));
        assert_eq!(entry(of_mail(arrived)), None);

        let handed = entry(of_mail(WalkieTalkieEvent::MessageHandedOver {
            message: "msg-7f3a9c-813".parse().unwrap(),
            to: "kp/api".parse().unwrap(),
            session: Some("a1b2c3d4".into()),
            at: at(),
        }));
        let expected = Happened {
            actor: Some(Actor::Daemon),
            subject: Some(Subject::Message {
                id: "msg-7f3a9c-813".parse().unwrap(),
                safehouse: None,
            }),
            kind: Kind::MessageHandedOver {
                to: "kp/api".parse().unwrap(),
            },
        };
        assert_eq!(handed, Some(expected));
    }

    #[test]
    fn a_question_to_a_forge_says_what_it_was_about_why_it_was_asked_and_how_it_ended() {
        let its_points = review::Points {
            cost: 1,
            remaining: 4942,
            limit: 5000,
            resets_at: at(),
        };
        let points = Some(Points {
            cost: 1,
            remaining: 4942,
            limit: 5000,
            resets_at: at(),
        });
        let thirteen = || ItemNumber::new(13).unwrap();
        for (question, because, outcome, expected) in [
            (
                review::ForgeQuestion::PullRequests,
                review::AskedBecause::BeganToWork,
                review::AskOutcome::Answered {
                    points: Some(its_points),
                },
                (
                    ForgeQuestion::PullRequests,
                    AskedBecause::BeganToWork,
                    AskOutcome::Answered { points },
                ),
            ),
            (
                review::ForgeQuestion::Merges { branches: 4 },
                review::AskedBecause::BranchesJoined,
                review::AskOutcome::Unreachable {
                    points: Some(its_points),
                },
                (
                    ForgeQuestion::Merges { branches: 4 },
                    AskedBecause::BranchesJoined,
                    AskOutcome::Unreachable { points },
                ),
            ),
            (
                review::ForgeQuestion::Number {
                    number: thirteen(),
                    repositories: 3,
                },
                review::AskedBecause::SomebodyWaits,
                review::AskOutcome::NotSignedIn,
                (
                    ForgeQuestion::Number {
                        number: thirteen(),
                        repositories: 3,
                    },
                    AskedBecause::SomebodyWaits,
                    AskOutcome::NotSignedIn,
                ),
            ),
            (
                review::ForgeQuestion::Titles { repositories: 2 },
                review::AskedBecause::ToldToAsk,
                review::AskOutcome::MustWait { until: at() },
                (
                    ForgeQuestion::Titles { repositories: 2 },
                    AskedBecause::ToldToAsk,
                    AskOutcome::MustWait { until: at() },
                ),
            ),
            (
                review::ForgeQuestion::Content {
                    number: thirteen(),
                    repository: change().repository,
                },
                review::AskedBecause::PullRequestLookedAt,
                review::AskOutcome::Answered { points: None },
                (
                    ForgeQuestion::Content {
                        number: thirteen(),
                        repository: change().repository,
                    },
                    AskedBecause::PullRequestLookedAt,
                    AskOutcome::Answered { points: None },
                ),
            ),
        ] {
            let (expected_question, expected_because, expected_outcome) = expected;
            for (took_ms, expected_ms) in [(412, 412), (-5, 0)] {
                let asked = entry(FeatureEvent::Review(ReviewEvent::ForgeAsked(ForgeAsked {
                    host: "github.com".parse().unwrap(),
                    question: question.clone(),
                    because,
                    took: chrono::TimeDelta::milliseconds(took_ms),
                    outcome: outcome.clone(),
                })));
                let expected = Happened {
                    actor: Some(Actor::Daemon),
                    subject: Some(Subject::Forge {
                        host: "github.com".parse().unwrap(),
                    }),
                    kind: Kind::ForgeAsked {
                        question: expected_question.clone(),
                        because: expected_because,
                        took_ms: expected_ms,
                        outcome: expected_outcome,
                    },
                };
                assert_eq!(asked, Some(expected));
            }
        }
    }
}
