mod backend;
mod clients;
mod in_front;
mod seat;
mod session;
mod sessions;
mod stream;
mod tty;

pub use backend::TmuxPtyBackend;
pub use seat::{TmuxEnvironment, TmuxSeat};
pub use session::TmuxPty;
pub use sessions::{TmuxSession, TmuxSessionWindow};
pub use stream::TmuxStream;

use komrade_pty::PtyName;

/// A tmux target for the session called `name` (`=name:`), so `fix` never matches a session called `fix-login`.
///
/// The colon ends the name: without it tmux reads what follows a `.` as a pane. A name that holds a `:` or starts with
/// a `$` is not found this way, so a session that is listed is named by its ID: [`TmuxSession::target`].
fn exact(name: &PtyName) -> String {
    format!("={name}:")
}
