mod backend;
mod session;

pub use backend::TmuxPtyBackend;
pub use session::TmuxPty;

use komrade_pty::PtyName;

/// An exact-match tmux target for a session name (`=name`), so `fix` never
/// matches a session called `fix-login`.
fn exact(name: &PtyName) -> String {
    format!("={name}")
}
