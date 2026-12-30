//! The archive of `komrade-dev`: the archive context, written over stores in memory.

use std::sync::Arc;

use komrade_archive::ArchiveContext;
use komrade_fleet::{
    FleetDirectory, FleetStores, MemoryDirectoryStore, MemoryFleetStores, MemoryPollingStore,
};
use komrade_journal::{JournalStores, MemoryJournalStore};
use komrade_questions::{MemoryQuestionStore, QuestionStores};
use komrade_review::ReviewStores;
use komrade_review_memory::{
    MemoryChangeMarksStore, MemoryDiffStore, MemoryKnownContentStore, MemoryKnownPullRequestsStore,
    MemoryReviewStore, MemoryStores,
};
use komrade_session::{MemorySessionStore, MemoryTokenKeyStore, SessionStores};
use komrade_walkie_talkie::{MailStores, MemoryMailStore};
use komrade_workspaces::{MemoryWorkspaceStore, MemoryWorkspaceStores, Workspace, WorkspaceStores};

/// What `komrade-dev` keeps: a store in memory for everything a komrade keeps, gone when it stops.
///
/// `komrade daemon` writes the same context over its database. A clone is the same archive, so each feature is
/// handed it as its own stores.
#[derive(Clone, Default)]
pub struct DevArchive {
    review: Arc<MemoryStores>,
    fleet: Arc<MemoryFleetStores>,
    workspaces: Arc<MemoryWorkspaceStores>,
    sessions: Arc<MemorySessionStore>,
    token_key: Arc<MemoryTokenKeyStore>,
    mail: MemoryMailStore,
    journal: MemoryJournalStore,
    questions: MemoryQuestionStore,
}

impl DevArchive {
    /// An archive that has kept `directory` for the fleet and `workspaces` of its projects, and nothing else.
    pub fn with(
        directory: FleetDirectory,
        workspaces: impl IntoIterator<Item = Workspace>,
    ) -> Self {
        Self {
            fleet: Arc::new(MemoryFleetStores::over(MemoryDirectoryStore::with(
                directory,
            ))),
            workspaces: Arc::new(MemoryWorkspaceStores::over(MemoryWorkspaceStore::holding(
                workspaces,
            ))),
            ..Self::default()
        }
    }
}

impl ReviewStores for DevArchive {
    type KnownPullRequestsStore = MemoryKnownPullRequestsStore;
    type KnownContentStore = MemoryKnownContentStore;
    type ChangeMarksStore = MemoryChangeMarksStore;
    type ReviewStore = MemoryReviewStore;
    type DiffStore = MemoryDiffStore;

    fn known_pull_requests(&self) -> &MemoryKnownPullRequestsStore {
        self.review.known_pull_requests()
    }

    fn known_content(&self) -> &MemoryKnownContentStore {
        self.review.known_content()
    }

    fn change_marks(&self) -> &MemoryChangeMarksStore {
        self.review.change_marks()
    }

    fn review_logs(&self) -> &MemoryReviewStore {
        self.review.review_logs()
    }

    fn kept_diffs(&self) -> &MemoryDiffStore {
        self.review.kept_diffs()
    }
}

impl FleetStores for DevArchive {
    type DirectoryStore = MemoryDirectoryStore;
    type PollingStore = MemoryPollingStore;

    fn directory(&self) -> &MemoryDirectoryStore {
        self.fleet.directory()
    }

    fn polling(&self) -> &MemoryPollingStore {
        self.fleet.polling()
    }
}

impl WorkspaceStores for DevArchive {
    type WorkspaceStore = MemoryWorkspaceStore;
    type LayoutStore = MemoryWorkspaceStore;

    fn workspaces(&self) -> &MemoryWorkspaceStore {
        self.workspaces.workspaces()
    }

    fn layouts(&self) -> &MemoryWorkspaceStore {
        self.workspaces.layouts()
    }
}

impl SessionStores for DevArchive {
    type SessionStore = MemorySessionStore;
    type TokenKeyStore = MemoryTokenKeyStore;

    fn sessions(&self) -> &MemorySessionStore {
        &self.sessions
    }

    fn token_key(&self) -> &MemoryTokenKeyStore {
        &self.token_key
    }
}

impl MailStores for DevArchive {
    type MailStore = MemoryMailStore;

    fn mail(&self) -> &MemoryMailStore {
        &self.mail
    }
}

impl JournalStores for DevArchive {
    type JournalStore = MemoryJournalStore;

    fn journal(&self) -> &MemoryJournalStore {
        &self.journal
    }
}

impl QuestionStores for DevArchive {
    type QuestionStore = MemoryQuestionStore;

    fn questions(&self) -> &MemoryQuestionStore {
        &self.questions
    }
}

impl ArchiveContext for DevArchive {}
