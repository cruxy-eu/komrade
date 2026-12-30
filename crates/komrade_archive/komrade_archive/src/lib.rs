//! The archive context: the one place that says what a komrade keeps.
//!
//! The archive of a daemon is where komrade keeps what it must not lose.
//! Each feature declares the stores it needs as one trait of its own, next to its logic: review's is
//! [`ReviewStores`], the fleet's [`FleetStores`], that of workspaces [`WorkspaceStores`], that of the sessions
//! [`SessionStores`], that of the Walkie Talkie [`MailStores`], that of the journal [`JournalStores`], and that of the questions
//! [`QuestionStores`].
//! [`ArchiveContext`] requires the stores trait of every feature, so a context that lacks a store does not compile.
//!
//! | Part | Where |
//! |---|---|
//! | A store contract, and the stores of one feature as one trait | The sans-IO crate of the feature: `komrade_review`, `komrade_fleet`, `komrade_workspaces`, `komrade_session`, `komrade_walkie_talkie`, `komrade_journal`, `komrade_questions`. |
//! | The archive context | Here. |
//! | An implementation | `komrade_archive_sqlite` for one database, `komrade_review_memory` and the feature `memory` of `komrade_fleet`, `komrade_workspaces`, `komrade_session`, `komrade_walkie_talkie`, `komrade_journal` and `komrade_questions` for memory. |
//! | The choice | The binary, which writes the context once and names the concrete stores there. |
//!
//! A feature is handed the context as its own stores trait, so it sees its own stores, and no other feature's.
//!
//! This crate holds no store, no logic and no implementation.

use komrade_fleet::FleetStores;
use komrade_journal::JournalStores;
use komrade_questions::QuestionStores;
use komrade_review::ReviewStores;
use komrade_session::SessionStores;
use komrade_walkie_talkie::MailStores;
use komrade_workspaces::WorkspaceStores;

/// Everything a komrade keeps, as one type: the stores of every feature.
///
/// Whoever puts a daemon together writes the context once, and names the concrete stores there:
/// the stores of a database, or stores in memory.
/// A feature takes it by its own stores trait, and cannot tell which stores it works with.
///
/// ```
/// use komrade_archive::ArchiveContext;
/// use komrade_review::ReviewStores;
/// use komrade_walkie_talkie::MailStores;
///
/// /// Whoever starts a daemon hands each feature the whole archive.
/// fn start(archive: &impl ArchiveContext) {
///     start_review(archive);
///     start_mail(archive);
/// }
///
/// /// Review sees its own stores, and not those of the mail.
/// fn start_review(stores: &impl ReviewStores) {
///     let _marks = stores.change_marks();
/// }
///
/// fn start_mail(stores: &impl MailStores) {
///     let _mail = stores.mail();
/// }
/// ```
pub trait ArchiveContext:
    ReviewStores
    + FleetStores
    + WorkspaceStores
    + SessionStores
    + MailStores
    + JournalStores
    + QuestionStores
{
}
