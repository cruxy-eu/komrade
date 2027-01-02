//! The journal as the wire has it.

use komrade_journal as core;
use komrade_journal_api as api;
use komrade_kernel::{EntryId, JournalId};

pub(crate) fn tail(journal: &core::Journal) -> api::Tail {
    api::Tail {
        journal: journal.id().clone(),
        started: journal.started().get(),
        keeping: keeping(journal.keeping()),
        most: journal.config().tail.get(),
        entries: journal.tail().map(entry).collect(),
        budgets: journal.budgets().map(budget).collect(),
        refusals: journal.refusals().map(refusal).collect(),
    }
}

pub(crate) fn refusal(refusal: &core::Refusal) -> api::Refusal {
    let core::Refusal { host, until } = refusal;
    api::Refusal {
        host: host.clone(),
        until: *until,
    }
}

pub(crate) fn budget(budget: &core::Budget) -> api::Budget {
    let core::Budget {
        host,
        said_at,
        remaining,
        limit,
        resets_at,
    } = budget;
    api::Budget {
        host: host.clone(),
        said_at: *said_at,
        remaining: *remaining,
        limit: *limit,
        resets_at: *resets_at,
    }
}

pub(crate) fn entries_after(journal: &JournalId, read: core::EntriesAfter) -> api::EntriesAfter {
    let (mut entries, mut unreadable) = (Vec::new(), Vec::new());
    for kept in read.entries {
        match kept {
            core::KeptEntry::Entry(kept) => entries.push(entry(&kept)),
            core::KeptEntry::Unreadable { number, reason, .. } => {
                let number = number.get();
                unreadable.push(api::UnreadableEntry { number, reason });
            }
        }
    }
    let id = |number: core::EntryNumber| EntryId::new(journal.clone(), number.get());
    api::EntriesAfter {
        entries,
        unreadable,
        through: id(read.through),
        newest: id(read.newest),
        keeping: keeping(&read.keeping),
    }
}

/// Why nothing is read after `after`.
pub(crate) fn not_read_after(error: core::ReadAfterError, after: &EntryId) -> api::ReadAfterError {
    match error {
        core::ReadAfterError::AnotherJournal { journal, of } => {
            api::ReadAfterError::AnotherJournal { journal, of }
        }
        // It is the same journal, or it would be the other error.
        core::ReadAfterError::LaterThanNewest { newest } => {
            let id =
                |newest: core::EntryNumber| EntryId::new(after.journal().clone(), newest.get());
            let newest = newest.map(id);
            api::ReadAfterError::LaterThanNewest { newest }
        }
    }
}

pub(crate) fn keeping(keeping: &core::Keeping) -> api::Keeping {
    match keeping {
        core::Keeping::Kept => api::Keeping::Kept,
        core::Keeping::NotKept { reason } => api::Keeping::NotKept {
            reason: reason.clone(),
        },
    }
}

pub(crate) fn entry(entry: &core::Entry) -> api::Entry {
    let core::Entry {
        number,
        at,
        happened,
    } = entry;
    api::Entry {
        number: number.get(),
        at: *at,
        actor: happened.actor.as_ref().map(actor),
        subject: happened.subject.as_ref().map(subject),
        class: class(happened.kind.class()),
        kind: kind(&happened.kind),
    }
}

fn class(class: core::Class) -> api::Class {
    match class {
        core::Class::Fact => api::Class::Fact,
        core::Class::Traffic => api::Class::Traffic,
    }
}

fn actor(actor: &core::Actor) -> api::Actor {
    match actor {
        core::Actor::Me => api::Actor::Me,
        core::Actor::Daemon => api::Actor::Daemon,
        core::Actor::Session { address } => api::Actor::Session {
            address: address.clone(),
        },
    }
}

fn subject(subject: &core::Subject) -> api::Subject {
    match subject {
        core::Subject::Forge { host } => api::Subject::Forge { host: host.clone() },
        core::Subject::Change { repository, branch } => api::Subject::Change {
            repository: repository.clone(),
            branch: branch.clone(),
        },
        core::Subject::Workspace { address } => api::Subject::Workspace {
            address: address.clone(),
        },
        core::Subject::Session { id, address } => api::Subject::Session {
            id: id.clone(),
            address: address.clone(),
        },
        core::Subject::Message { id, safehouse } => api::Subject::Message {
            id: id.clone(),
            safehouse: safehouse.clone(),
        },
    }
}

fn kind(kind: &core::Kind) -> api::Kind {
    match kind {
        core::Kind::ForgeAsked {
            question: asked,
            because,
            took_ms,
            outcome: ended,
        } => api::Kind::ForgeAsked {
            question: question(asked),
            because: reason(*because),
            took_ms: *took_ms,
            outcome: outcome(*ended),
        },
        core::Kind::ChangeAppeared => api::Kind::ChangeAppeared,
        core::Kind::ChangeMoved { head, from, to } => api::Kind::ChangeMoved {
            head: match head {
                core::Head::Local => api::Head::Local,
                core::Head::Pushed => api::Head::Pushed,
            },
            from: from.clone(),
            to: to.clone(),
        },
        core::Kind::ChangeLeft => api::Kind::ChangeLeft,
        core::Kind::VerdictGiven { review, verdict } => api::Kind::VerdictGiven {
            review: review.0,
            verdict: match verdict {
                core::Verdict::Comment => api::Verdict::Comment,
                core::Verdict::Approve => api::Verdict::Approve,
                core::Verdict::RequestChanges => api::Verdict::RequestChanges,
            },
        },
        core::Kind::PullRequestChanged { number, became } => api::Kind::PullRequestChanged {
            pull_request: *number,
            became: pull_request(became),
        },
        core::Kind::WorkspacePlaced => api::Kind::WorkspacePlaced,
        core::Kind::WorkspaceAdopted => api::Kind::WorkspaceAdopted,
        core::Kind::WorkspaceArchived => api::Kind::WorkspaceArchived,
        core::Kind::WorkspaceRemoved => api::Kind::WorkspaceRemoved,
        core::Kind::WorkspaceWithdrawn => api::Kind::WorkspaceWithdrawn,
        core::Kind::SessionStarted => api::Kind::SessionStarted,
        core::Kind::SessionEnded => api::Kind::SessionEnded,
        core::Kind::MainSessionNamed => api::Kind::MainSessionNamed,
        core::Kind::SessionStatusChanged {
            from,
            to,
            became_at,
        } => api::Kind::SessionStatusChanged {
            from: agent_status(*from),
            to: agent_status(*to),
            became_at: *became_at,
        },
        core::Kind::MessageSent { to, of, replies_to } => api::Kind::MessageSent {
            to: to.clone(),
            of: match of {
                core::MessageKind::Note => api::MessageKind::Note,
                core::MessageKind::Escalation => api::MessageKind::Escalation,
            },
            replies_to: match replies_to {
                core::RepliesTo::Message(id) => api::RepliesTo::Message { id: id.clone() },
                core::RepliesTo::Nothing => api::RepliesTo::Nothing,
                core::RepliesTo::NotKnown => api::RepliesTo::Unknown,
            },
        },
        core::Kind::MessageHandedOver { to } => api::Kind::MessageHandedOver { to: to.clone() },
        core::Kind::DaemonStarted { last_entry_at } => api::Kind::DaemonStarted {
            last_entry_at: *last_entry_at,
        },
        core::Kind::EventsMissed { events } => api::Kind::EventsMissed { events: *events },
    }
}

fn agent_status(status: core::AgentStatus) -> api::AgentStatus {
    match status {
        core::AgentStatus::NoStatus => api::AgentStatus::NoStatus,
        core::AgentStatus::Idle => api::AgentStatus::Idle,
        core::AgentStatus::Working => api::AgentStatus::Working,
        core::AgentStatus::Done => api::AgentStatus::Done,
        core::AgentStatus::Failed => api::AgentStatus::Failed,
        core::AgentStatus::Blocked { on } => api::AgentStatus::Blocked {
            on: on.map(|on| match on {
                core::WaitsFor::Permission => api::WaitsFor::Permission,
                core::WaitsFor::Question => api::WaitsFor::Question,
                core::WaitsFor::Login => api::WaitsFor::Login,
            }),
        },
    }
}

fn question(question: &core::ForgeQuestion) -> api::ForgeQuestion {
    match question {
        core::ForgeQuestion::PullRequests => api::ForgeQuestion::PullRequests,
        core::ForgeQuestion::Merges { branches } => api::ForgeQuestion::Merges {
            branches: *branches,
        },
        core::ForgeQuestion::Number {
            number,
            repositories,
        } => api::ForgeQuestion::Number {
            number: *number,
            repositories: *repositories,
        },
        core::ForgeQuestion::Titles { repositories } => api::ForgeQuestion::Titles {
            repositories: *repositories,
        },
        core::ForgeQuestion::Text { number, repository } => api::ForgeQuestion::Text {
            number: *number,
            repository: repository.clone(),
        },
        core::ForgeQuestion::Content { number, repository } => api::ForgeQuestion::Content {
            number: *number,
            repository: repository.clone(),
        },
    }
}

fn reason(because: core::AskedBecause) -> api::AskedBecause {
    match because {
        core::AskedBecause::BeganToWork => api::AskedBecause::BeganToWork,
        core::AskedBecause::PullRequestLookedAt => api::AskedBecause::PullRequestLookedAt,
        core::AskedBecause::ToldToAsk => api::AskedBecause::ToldToAsk,
        core::AskedBecause::BranchesJoined => api::AskedBecause::BranchesJoined,
        core::AskedBecause::SomebodyWaits => api::AskedBecause::SomebodyWaits,
    }
}

fn outcome(outcome: core::AskOutcome) -> api::AskOutcome {
    match outcome {
        core::AskOutcome::Answered { points } => api::AskOutcome::Answered {
            points: points.map(self::points),
        },
        core::AskOutcome::NotSignedIn => api::AskOutcome::NotSignedIn,
        core::AskOutcome::MustWait { until } => api::AskOutcome::MustWait { until },
        core::AskOutcome::Unreachable { points } => api::AskOutcome::Unreachable {
            points: points.map(self::points),
        },
    }
}

fn points(points: core::Points) -> api::Points {
    api::Points {
        cost: points.cost,
        remaining: points.remaining,
        limit: points.limit,
        resets_at: points.resets_at,
    }
}

fn pull_request(became: &core::PullRequestBecame) -> api::PullRequestBecame {
    match became {
        core::PullRequestBecame::Came => api::PullRequestBecame::Came,
        core::PullRequestBecame::Went => api::PullRequestBecame::Went,
        core::PullRequestBecame::Merged { head, at } => api::PullRequestBecame::Merged {
            head: head.clone(),
            at: *at,
        },
        core::PullRequestBecame::ChecksEnded {
            passed,
            failed,
            running,
        } => api::PullRequestBecame::ChecksEnded {
            passed: *passed,
            failed: *failed,
            running: *running,
        },
    }
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};
    use komrade_kernel::{CommitId, ItemNumber};

    use super::*;

    fn noon() -> api::Timestamp {
        Utc.with_ymd_and_hms(2026, 12, 28, 12, 0, 0).unwrap()
    }

    fn commit(digit: &str) -> CommitId {
        CommitId::new(&digit.repeat(40)).unwrap()
    }

    #[test]
    fn a_question_to_a_forge_keeps_all_that_is_said_of_it() {
        let asked = core::Kind::ForgeAsked {
            question: core::ForgeQuestion::Merges { branches: 23 },
            because: core::AskedBecause::ToldToAsk,
            took_ms: 230,
            outcome: core::AskOutcome::Answered {
                points: Some(core::Points {
                    cost: 1,
                    remaining: 4942,
                    limit: 5000,
                    resets_at: noon(),
                }),
            },
        };
        let expected = api::Kind::ForgeAsked {
            question: api::ForgeQuestion::Merges { branches: 23 },
            because: api::AskedBecause::ToldToAsk,
            took_ms: 230,
            outcome: api::AskOutcome::Answered {
                points: Some(api::Points {
                    cost: 1,
                    remaining: 4942,
                    limit: 5000,
                    resets_at: noon(),
                }),
            },
        };

        assert_eq!(kind(&asked), expected);
    }

    #[test]
    fn each_choice_is_the_one_of_its_name() {
        for (said, expected) in [
            (core::Kind::ChangeAppeared, api::Kind::ChangeAppeared),
            (core::Kind::ChangeLeft, api::Kind::ChangeLeft),
            (
                core::Kind::VerdictGiven {
                    review: core::ReviewNumber(2),
                    verdict: core::Verdict::RequestChanges,
                },
                api::Kind::VerdictGiven {
                    review: 2,
                    verdict: api::Verdict::RequestChanges,
                },
            ),
            (core::Kind::WorkspacePlaced, api::Kind::WorkspacePlaced),
            (core::Kind::WorkspaceAdopted, api::Kind::WorkspaceAdopted),
            (core::Kind::WorkspaceArchived, api::Kind::WorkspaceArchived),
            (core::Kind::WorkspaceRemoved, api::Kind::WorkspaceRemoved),
            (
                core::Kind::WorkspaceWithdrawn,
                api::Kind::WorkspaceWithdrawn,
            ),
            (core::Kind::SessionStarted, api::Kind::SessionStarted),
            (core::Kind::SessionEnded, api::Kind::SessionEnded),
            (core::Kind::MainSessionNamed, api::Kind::MainSessionNamed),
            (
                core::Kind::SessionStatusChanged {
                    from: core::AgentStatus::Working,
                    to: core::AgentStatus::Blocked {
                        on: Some(core::WaitsFor::Login),
                    },
                    became_at: noon(),
                },
                api::Kind::SessionStatusChanged {
                    from: api::AgentStatus::Working,
                    to: api::AgentStatus::Blocked {
                        on: Some(api::WaitsFor::Login),
                    },
                    became_at: noon(),
                },
            ),
            (
                core::Kind::SessionStatusChanged {
                    from: core::AgentStatus::Idle,
                    to: core::AgentStatus::NoStatus,
                    became_at: noon(),
                },
                api::Kind::SessionStatusChanged {
                    from: api::AgentStatus::Idle,
                    to: api::AgentStatus::NoStatus,
                    became_at: noon(),
                },
            ),
        ] {
            assert_eq!(kind(&said), expected);
        }
        for (said, expected) in [
            (core::PullRequestBecame::Came, api::PullRequestBecame::Came),
            (core::PullRequestBecame::Went, api::PullRequestBecame::Went),
        ] {
            assert_eq!(pull_request(&said), expected);
        }
        for (said, expected) in [
            (
                core::AskedBecause::BeganToWork,
                api::AskedBecause::BeganToWork,
            ),
            (
                core::AskedBecause::PullRequestLookedAt,
                api::AskedBecause::PullRequestLookedAt,
            ),
            (core::AskedBecause::ToldToAsk, api::AskedBecause::ToldToAsk),
            (
                core::AskedBecause::BranchesJoined,
                api::AskedBecause::BranchesJoined,
            ),
            (
                core::AskedBecause::SomebodyWaits,
                api::AskedBecause::SomebodyWaits,
            ),
        ] {
            assert_eq!(reason(said), expected);
        }
        for (said, expected) in [
            (core::AskOutcome::NotSignedIn, api::AskOutcome::NotSignedIn),
            (
                core::AskOutcome::Unreachable { points: None },
                api::AskOutcome::Unreachable { points: None },
            ),
        ] {
            assert_eq!(outcome(said), expected);
        }
        for (said, expected) in [
            (core::Actor::Me, api::Actor::Me),
            (core::Actor::Daemon, api::Actor::Daemon),
        ] {
            assert_eq!(actor(&said), expected);
        }
        let to = || "tom".parse().unwrap();
        let id = || "msg-7f3a9c-812".parse().unwrap();
        for (of, replies_to, said_of, said_replies_to) in [
            (
                core::MessageKind::Note,
                core::RepliesTo::Message(id()),
                api::MessageKind::Note,
                api::RepliesTo::Message { id: id() },
            ),
            (
                core::MessageKind::Escalation,
                core::RepliesTo::Nothing,
                api::MessageKind::Escalation,
                api::RepliesTo::Nothing,
            ),
            (
                core::MessageKind::Note,
                core::RepliesTo::NotKnown,
                api::MessageKind::Note,
                api::RepliesTo::Unknown,
            ),
        ] {
            let sent = core::Kind::MessageSent {
                to: to(),
                of,
                replies_to,
            };
            let expected = api::Kind::MessageSent {
                to: to(),
                of: said_of,
                replies_to: said_replies_to,
            };
            assert_eq!(kind(&sent), expected);
        }
    }

    #[test]
    fn an_entry_says_whether_it_is_a_fact_or_traffic() {
        let asked = core::Kind::ForgeAsked {
            question: core::ForgeQuestion::PullRequests,
            because: core::AskedBecause::ToldToAsk,
            took_ms: 230,
            outcome: core::AskOutcome::NotSignedIn,
        };
        let to = || "tom".parse().unwrap();
        for (kind, expected) in [
            (asked, api::Class::Traffic),
            (
                core::Kind::MessageHandedOver { to: to() },
                api::Class::Traffic,
            ),
            (
                core::Kind::MessageSent {
                    to: to(),
                    of: core::MessageKind::Note,
                    replies_to: core::RepliesTo::Nothing,
                },
                api::Class::Fact,
            ),
            (core::Kind::SessionStarted, api::Class::Fact),
        ] {
            let kept = core::Entry {
                number: core::EntryNumber::FIRST,
                at: noon(),
                happened: core::Happened {
                    actor: None,
                    subject: None,
                    kind,
                },
            };
            assert_eq!(entry(&kept).class, expected, "{kept:?}");
        }
    }

    #[test]
    fn what_is_easily_mixed_up_stays_in_its_place() {
        let moved = core::Kind::ChangeMoved {
            head: core::Head::Pushed,
            from: commit("a"),
            to: commit("b"),
        };
        let ended = core::Kind::PullRequestChanged {
            number: ItemNumber::new(13).unwrap(),
            became: core::PullRequestBecame::ChecksEnded {
                passed: 12,
                failed: 2,
                running: 1,
            },
        };

        assert_eq!(
            kind(&moved),
            api::Kind::ChangeMoved {
                head: api::Head::Pushed,
                from: commit("a"),
                to: commit("b"),
            }
        );
        assert_eq!(
            kind(&ended),
            api::Kind::PullRequestChanged {
                pull_request: ItemNumber::new(13).unwrap(),
                became: api::PullRequestBecame::ChecksEnded {
                    passed: 12,
                    failed: 2,
                    running: 1,
                },
            }
        );
    }
}
