//! What the bus of the daemon carries.

use komrade_fleet::FleetEvent;
use komrade_questions::QuestionsEvent;
use komrade_review::ReviewEvent;
use komrade_session::SessionsEvent;
use komrade_walkie_talkie::WalkieTalkieEvent;
use komrade_workspaces::WorkspacesEvent;

/// Every event that the daemon's bus carries: what each feature states, under the feature's name.
///
/// Review, the fleet, the workspaces, the sessions, the Walkie Talkie and the questions state events today.
/// What review knows comes to it through contracts, a source of rows and the feeds of forges, and not over the bus.
/// The inbox hears review's events before they are put on the bus, in review's own task: the bus may drop one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeatureEvent {
    Review(ReviewEvent),
    Fleet(FleetEvent),
    Workspaces(Box<WorkspacesEvent>),
    Sessions(Box<SessionsEvent>),
    WalkieTalkie(Box<WalkieTalkieEvent>),
    Questions(QuestionsEvent),
}
